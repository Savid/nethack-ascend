//! What the run makes of its games' calls: turns, forks and who takes a seat.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use nethack::rules::{
    Beside, End, GameId, Keep, Kept, Line, Offer, Origin, Point, PointId, Progress, Rules, Seat, Stage,
};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::config::ROUND;
use crate::feed::Position;
use crate::rounds::{self, Verdict};
use crate::run::{Fork, Round, Run, Spot};
use crate::unit::{Boot, Decided, Turned};
use crate::vm::Vm;
use crate::watch::Event;

/// How long a game makes no more forks once one of its own never came up: its host would be asked again on every call.
const BARREN: Duration = Duration::from_secs(20);

impl<R: Rules> Run<R> {
    /// Whether a call is played: not one of a fork whose play is over, until it takes its line's seat.
    pub(crate) fn asked(&mut self, game: GameId, id: u64) -> bool {
        let Some(unit) = self.units.get_mut(&game) else {
            return false;
        };
        unit.calls += 1;
        if unit.fork.as_ref().is_some_and(|fork| fork.over.is_some()) {
            return false;
        }
        unit.in_call = Some(id);
        true
    }

    /// Ends a fork's play, and leaves its game to be adopted.
    pub(crate) fn play_over(&mut self, game: GameId, how: &'static str) {
        let Some(fork) = self.units.get_mut(&game).and_then(|unit| unit.fork.as_mut()) else {
            return;
        };
        fork.over = Some(how);
        if let Some(line) = self.archive.games.get_mut(&game) {
            line.over = true;
        }
        self.record_unit(game);
        self.settle(game);
    }

    /// Takes a turn in. None for a game that ended while it played.
    pub(crate) fn turned(&mut self, game: GameId, turned: Turned<R::State>) -> Option<Decided<R::State>> {
        let Turned {
            id,
            nth,
            more,
            plain,
            stuck,
            gone,
            turn,
        } = turned;
        let now = self.archive.now;
        let line = self
            .archive
            .games
            .get_mut(&game)
            .filter(|line| line.stage != Stage::Ended)?;
        let (seated, seat) = (line.seated, line.seat);
        line.state = Arc::new(turn.state);
        let state = line.state.clone();
        let played = turn.progress.is_some();
        if let Some(progress) = turn.progress {
            line.progress = progress;
            self.cx.watch.stands(game.0, &line.progress, &turn.text);
            self.progress(game);
        }
        for pick in &turn.picks {
            self.record(game, "pick", pick);
        }
        let mut end = turn.end;
        // A game that is over is over, whatever became of its VM after its last answer.
        if gone && !matches!(end, Some(End::Won(_) | End::Died(_))) {
            end = Some(End::Exited("its VM was lost".into()));
        }
        if let (Some(End::Restore(why)), true) = (&end, seated)
            && let Some(lost) = self.loses(game)
        {
            tracing::debug!(unit = self.cx.name(game), why, lost, "a game is not given up");
            end = None;
        }
        if let Some(end) = end {
            self.finish(game, end);
            self.after(game);
            return Some(Decided {
                state,
                on: false,
                over: true,
                fork: 0,
                keep: None,
                parting: None,
            });
        }
        if let Some(stuck) = &stuck {
            let turn = self.archive.games[&game].progress.turn;
            let row = json!({"call": id, "why": stuck.why, "goal": stuck.goal, "place": stuck.place, "turn": turn});
            self.record(game, "stuck", &row);
            self.cx.watch.tell(|at| Event::Stuck {
                at,
                game: game.0,
                goal: stuck.goal.clone(),
                why: stuck.why.clone(),
            });
        }
        // A turn that played nothing leaves nothing new to fork: before a game's first reply its rules know no dungeon.
        let plans = if seated && played {
            self.plans(game, id, turn.fork)
        } else {
            Vec::new()
        };
        let fork = plans.len();
        let keep = turn
            .keep
            .filter(|offer| seated || offer.fork)
            .and_then(|offer| self.offered(game, offer, id, now));
        let parts = self.together
            && keep.is_some()
            && game == GameId(1)
            && self
                .cx
                .opinion("parts", Some(game), |rules| rules.parts(&state))
                .unwrap_or(false);
        // At once: whoever dropped out after this was asked would be waited for.
        let parting = parts.then(|| self.units[&game].crew.part());
        if let Some((mates, _)) = &parting {
            let behind = self.units[&game].crew.behind();
            tracing::info!(
                run = self.cx.run,
                seats = mates.len(),
                behind,
                "the seats part; the hero answered so many ms behind at most"
            );
            // Those that do not part in the VM they have wait for the point as they would for a run's start.
            (self.together, self.parted, self.waited) = (false, keep, now);
            self.parting = mates.keys().copied().map(Seat).collect();
        }
        let capped = self.capped(game);
        let on = !capped;
        let unit = self.units.get_mut(&game)?;
        if fork > 0 {
            unit.forked = id;
            unit.round = Some(Round { plans, call: id });
        }
        let ends = !(more && on);
        if ends || !plain {
            unit.in_call = None;
            if capped {
                self.play_over(game, "capped");
            }
            // An adoption waits for its line to have played what it is in the middle of, and takes place before it plays on.
            self.settle(if seated { game } else { self.line_of(game) });
            if !ends && let Some(unit) = self.units.get_mut(&game) {
                unit.in_call = Some(id);
            }
        }
        tracing::debug!(
            unit = self.cx.name(game),
            seat = seat.0,
            call = id,
            nth,
            fork,
            keep = keep.is_some(),
            "a turn"
        );
        Some(Decided {
            state,
            on,
            over: false,
            fork,
            keep,
            parting,
        })
    }

    fn progress(&mut self, game: GameId) {
        let (line, unit) = (&self.archive.games[&game], self.units.get_mut(&game));
        let Some(unit) = unit else { return };
        let p = &line.progress;
        // A game may write no feed to tell it by.
        if p.turn != unit.turn {
            (unit.turn, unit.moved) = (p.turn, Instant::now());
        }
        let mut row = json!({"turn": p.turn, "number": unit.number, "rank": p.rank, "summary": p.summary, "facts": p.facts,
                "asks": unit.doing.asks()});
        if let Some(fork) = &unit.fork {
            row["capTurn"] = fork.cap.into();
        }
        let standing = (line.seated && unit.standing != p.standing.get()).then(|| p.standing.clone());
        if let Some(standing) = &standing {
            unit.standing = standing.get().into();
        }
        self.record(game, "progress", &row);
        if let Some(standing) = standing {
            self.record(game, "standing", &standing);
        }
    }

    /// Whether a fork has played all it may.
    fn capped(&self, game: GameId) -> bool {
        let unit = &self.units[&game];
        unit.fork.as_ref().is_some_and(|fork| {
            self.archive.games[&game].progress.turn >= fork.cap && !self.beside(self.line_of(game), game).uncapped
                || Instant::now() >= fork.until
                || self.cx.config.forks.calls.is_some_and(|most| unit.calls >= most)
        })
    }

    /// The game a fork was made of.
    pub(crate) fn line_of(&self, fork: GameId) -> GameId {
        match self.archive.games[&fork].origin {
            Origin::Fork { of, .. } if !self.archive.games[&fork].seated => of,
            _ => fork,
        }
    }

    /// The forks of a game that no seat has taken, those that ended included.
    pub(crate) fn forks_of(&self, of: GameId) -> impl Iterator<Item = (GameId, &Line<R::State>)> {
        let forks = self.archive.games.range(of..).map(|(id, line)| (*id, line));
        forks
            .filter(move |(_, line)| !line.seated && matches!(line.origin, Origin::Fork { of: line, .. } if line == of))
    }

    fn over(&self, fork: GameId) -> bool {
        self.units
            .get(&fork)
            .and_then(|unit| unit.fork.as_ref())
            .is_none_or(|fork| fork.over.is_some())
    }

    // ---- points ----

    fn offered(&mut self, game: GameId, offer: Offer, call: u64, at: std::time::Duration) -> Option<PointId> {
        if !self.cx.copies {
            return None;
        }
        let kept = self
            .cx
            .opinion("keep", Some(game), |rules| rules.keep(&self.archive, game, &offer));
        let kept = kept.unwrap_or(Keep {
            keep: true,
            ..Keep::default()
        });
        for release in &kept.release {
            self.release(release.point, release.why.clone());
        }
        if !kept.keep {
            return None;
        }
        let point = PointId(self.archive.points.last_key_value().map_or(1, |(last, _)| last.0 + 1));
        if offer.start {
            self.archive.start = Some(point);
        }
        let state = self.archive.games[&game].state.clone();
        let Offer { key, data, .. } = offer;
        self.archive.points.insert(
            point,
            Point {
                game,
                key,
                data,
                stage: Kept::Keeping,
                at,
                state,
            },
        );
        let feed = self.units[&game].feed;
        let spot = Spot {
            call,
            feed,
            snapshot: None,
            kept_at: None,
            released: None,
            runs: self.units[&game].crew.runs(),
        };
        self.spots.insert(point, spot);
        Some(point)
    }

    // ---- forks ----

    /// How many more games a seat may hold.
    pub(crate) fn room(&self, seat: Seat) -> usize {
        let pools = self.cx.config.pools;
        let held = |of: Option<Seat>| {
            let live = self.archive.games.values().filter(|line| line.stage != Stage::Ended);
            let live = live.filter(|line| of.is_none_or(|seat| seat == line.seat)).count();
            let coming: usize = self
                .units
                .iter()
                .filter(|(game, _)| of.is_none_or(|seat| seat == self.archive.games[game].seat))
                .filter_map(|(_, unit)| unit.round.as_ref())
                .map(|round| round.plans.len())
                .sum();
            live + coming
        };
        pools
            .seat
            .vms
            .saturating_sub(held(Some(seat)))
            .min(pools.run.vms.saturating_sub(held(None)))
    }

    /// The plans a seat's game is forked for now: those its turn asked for, or its beam's.
    fn plans(&self, game: GameId, call: u64, asked: Vec<String>) -> Vec<String> {
        let line = &self.archive.games[&game];
        let room = self.room(line.seat).min(ROUND);
        let unit = &self.units[&game];
        // Readers know a round by its game and call, so a call of many turns makes one at most.
        let barren = unit.barren.is_some_and(|at| at.elapsed() < BARREN);
        if barren || room == 0 || unit.round.is_some() || unit.forked == call || !self.cx.config.forking() {
            return Vec::new();
        }
        let mut plans = asked;
        if plans.is_empty() {
            let forks: Vec<_> = self.forks_of(game).collect();
            let live: Vec<_> = forks.iter().filter(|(_, fork)| fork.stage != Stage::Ended).collect();
            let beam = self
                .cx
                .config
                .forks
                .beam
                .max(self.cx.config.forks.plans.len())
                .saturating_sub(live.len());
            // One that has played its plan waits for the others: no new round until it is judged.
            if live.iter().any(|(fork, _)| self.over(*fork))
                || forks.iter().any(|(_, fork)| died_here(line, fork))
                || beam == 0
            {
                return Vec::new();
            }
            let plan = self.cx.opinion("plan", Some(game), |rules| rules.plan(&line.state));
            plans = plan.flatten().map_or(Vec::new(), |plan| vec![plan; room.min(beam)]);
        }
        plans.truncate(room);
        plans
    }

    /// Has each fork just made play. Their VMs, the state and the feed's place are of one moment: the game has stood still
    /// since the turn that asked for them, and does until this is said.
    pub(crate) fn forked(&mut self, game: GameId, at: Position, forks: Result<Vec<Arc<Vm>>, String>) {
        let Some(Round { plans, call }) = self.units.get_mut(&game).and_then(|unit| unit.round.take()) else {
            return;
        };
        let line = &self.archive.games[&game];
        let (seat, state, born) = (line.seat, line.state.clone(), line.progress.turn);
        let forks = match forks {
            Ok(forks) if line.stage != Stage::Ended && self.stopping.is_none() => forks,
            Ok(_) => return,
            Err(why) => {
                tracing::warn!(unit = self.cx.name(game), why, "a game's forks were not made");
                let row = json!({"call": call, "state": "failed", "children": [], "feedN": at.n, "failure": why});
                self.record(game, "round", &row);
                return;
            }
        };
        let config = &self.cx.config.forks;
        let (cap, until) = (born + config.turns(), Instant::now() + config.play());
        let mut children = Vec::new();
        for (i, (plan, vm)) in plans.into_iter().zip(forks).enumerate() {
            let forked = self
                .cx
                .opinion("forked", Some(game), |rules| rules.forked(&state, &plan, i + 1));
            let state = forked.map_or_else(|| state.clone(), Arc::new);
            let fork = Fork {
                from: at.n,
                born,
                cap,
                until,
                over: None,
            };
            let origin = Origin::Fork { of: game, call, plan };
            children.push(self.birth(seat, false, origin, state, at, Boot::Ready(vm), Some(fork)));
        }
        let children: Vec<String> = children.into_iter().map(|child| self.cx.name(child)).collect();
        let row = json!({"call": call, "state": "made", "children": children, "feedN": at.n});
        self.record(game, "round", &row);
    }

    pub(crate) fn beside(&self, line: GameId, fork: GameId) -> Beside {
        let (ended, other) = (&self.archive.games[&line], &self.archive.games[&fork]);
        let died = matches!(ended.end, Some(End::Died(_)));
        let beside = self.cx.opinion("compare", Some(fork), |rules| {
            rules.compare(&ended.state, &other.state, died)
        });
        beside.unwrap_or_default()
    }

    /// Why restoring this game's seat would lose something no point holds.
    pub(crate) fn loses(&self, game: GameId) -> Option<String> {
        let state = &self.archive.games[&game].state;
        let lost = self
            .cx
            .opinion("loses", Some(game), |rules| rules.loses(&self.archive, game, state));
        lost.flatten()
    }

    /// Judges the forks of a line that have played their plans: those that lost end, and the best takes the seat once no fork
    /// still playing stands as high and the line is not in a call, whose play it would throw away.
    pub(crate) fn settle(&mut self, game: GameId) {
        let game = self.line_of(game);
        let line = &self.archive.games[&game];
        if !line.seated || line.stage != Stage::Playing || self.stopping.is_some() {
            return;
        }
        let forks: Vec<GameId> = self.forks_of(game).map(|(id, _)| id).collect();
        // A win takes its seat at once, though its game is over.
        if let Some(won) = forks.iter().find(|fork| rounds::won(&self.archive.games[fork])) {
            return self.adopt(game, *won, "engine", "it won its game", Vec::new());
        }
        let (mut playing, mut best, mut lost): (Option<&Progress>, Option<(GameId, bool)>, Vec<_>) =
            (None, None, Vec::new());
        let progress = |fork: &GameId| &self.archive.games[fork].progress;
        for fork in forks
            .iter()
            .filter(|fork| self.archive.games[fork].stage != Stage::Ended)
        {
            if !self.over(*fork) {
                playing = playing.into_iter().chain([progress(fork)]).max_by_key(|p| &p.rank);
                continue;
            }
            match rounds::judge(&line.progress, progress(fork), &self.beside(game, *fork)) {
                Verdict::No(why) => lost.push((*fork, why)),
                Verdict::Above if best.is_none_or(|(b, rescue)| rescue || progress(fork).rank > progress(&b).rank) => {
                    best = Some((*fork, false));
                }
                Verdict::Rescue if best.is_none_or(|(b, rescue)| rescue && progress(fork).hp > progress(&b).hp) => {
                    best = Some((*fork, true));
                }
                _ => {}
            }
        }
        let best = best.filter(|(fork, rescue)| !rounds::waits(progress(fork), *rescue, playing));
        if !lost.is_empty() {
            let row = json!({"line": self.candidate(game, "kept"),
                "candidates": lost.iter().map(|(fork, why)| self.candidate(*fork, why)).collect::<Vec<_>>()});
            self.record(game, "refusal", &row);
        }
        for (fork, why) in &lost {
            self.close(*fork, "not chosen", why.clone());
        }
        if let Some((fork, rescue)) = best
            && self.units[&game].in_call.is_none()
        {
            let rule = match rescue {
                true => "it stood as high as its line, whose hero was not safe to take over, and its own was",
                false => "it ended its play standing higher than its line, and no sibling still playing stood as high",
            };
            self.adopt(game, fork, "engine", rule, lost);
        }
    }

    /// Gives a line's seat to its fork, and ends the line and its other forks.
    pub(crate) fn adopt(&mut self, line: GameId, fork: GameId, by: &str, rule: &str, verdicts: Vec<(GameId, String)>) {
        let others: Vec<GameId> = self.forks_of(line).map(|(id, _)| id).filter(|id| *id != fork).collect();
        let said = |id: &GameId| {
            verdicts
                .iter()
                .find(|(lost, _)| lost == id)
                .map_or("another took the seat", |(_, why)| why)
        };
        let mut candidates = vec![self.candidate(fork, "adopted")];
        candidates.extend(others.iter().map(|id| self.candidate(*id, said(id))));
        let row = json!({"by": by, "rule": rule, "chosen": self.cx.name(fork), "line": self.candidate(line, "replaced"),
            "candidates": candidates});
        self.record(line, "adoption", &row);
        let seat = self.archive.games[&line].seat;
        if let Some(game) = self.archive.games.get_mut(&fork) {
            (game.seated, game.over) = (true, false);
        }
        if let Some(unit) = self.units.get_mut(&fork) {
            unit.seated.store(true, Ordering::Relaxed);
            unit.fork = None;
            (unit.since, unit.moved) = (Instant::now(), Instant::now());
            unit.adopted.notify_one();
        }
        self.take(seat, fork, if by == "inherit" { "inherit" } else { "adopt" });
        for other in others {
            self.close(other, "not chosen", "its line's seat was taken".into());
        }
        if self.archive.games[&fork].stage == Stage::Ended {
            // It won: its seat plays on after it as after any game.
            return self.after(fork);
        }
        self.record_unit(fork);
    }

    /// A game as an adoption judged it.
    fn candidate(&self, game: GameId, verdict: &str) -> Value {
        let line = &self.archive.games[&game];
        let unit = self.units.get(&game);
        json!({"game": self.cx.name(game), "number": unit.map(|unit| unit.number), "rank": line.progress.rank,
            "summary": line.progress.summary, "verdict": verdict})
    }
}

/// Whether a fork ended almost as it was made, about where its line stands now: another made here would too. One line stood in a
/// poison cloud and made 31 forks, each dead on its first turn.
fn died_here<S>(line: &Line<S>, fork: &Line<S>) -> bool {
    let quick = fork
        .ended
        .is_some_and(|ended| ended - fork.born < std::time::Duration::from_secs(60));
    quick
        && matches!(fork.end, Some(End::Died(_) | End::Restore(_)))
        && (fork.progress.turn - line.progress.turn).abs() <= 10
}

/// Text on one line, so that no game's or model's words pass for the run's own lines.
pub(crate) fn one_line(text: &str, most: usize) -> String {
    let mut line = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    line.truncate(line.floor_char_boundary(most));
    line
}
