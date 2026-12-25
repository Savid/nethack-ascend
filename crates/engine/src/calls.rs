//! What the run makes of its games' calls: turns, forks and which game is the line.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use nethack::rules::{Beside, End, GameId, Keep, Kept, Line, Offer, Origin, Point, PointId, Progress, Rules, Stage};
use serde_json::{Value, json};
use tokio::time::Instant;

use crate::rounds::{self, Verdict};
use crate::run::{Fork, Round, Run, Spot};
use crate::unit::{Boot, Decided, Turned};
use crate::vm::Vm;
use crate::watch::Event;

impl<R: Rules> Run<R> {
    /// Whether a call is played: not one of a fork whose play is over, until it is adopted.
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
            more,
            plain,
            stuck,
            turn,
        } = turned;
        let line = self
            .archive
            .games
            .get_mut(&game)
            .filter(|line| line.stage != Stage::Ended)?;
        let seated = line.seated;
        line.state = Arc::new(turn.state);
        let state = line.state.clone();
        let played = turn.progress.is_some();
        if let Some(progress) = turn.progress {
            line.progress = progress;
            let facts = line.progress.facts.clone();
            self.cx.tell(Event::Stands { game: game.0, facts });
            self.progress(game);
        }
        for pick in &turn.picks {
            self.record(game, "pick", pick);
        }
        let mut end = turn.end;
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
            });
        }
        if let Some(stuck) = &stuck {
            let turn = self.archive.games[&game].progress.turn;
            let row = json!({"call": id, "why": stuck.why, "goal": stuck.goal, "place": stuck.place, "turn": turn});
            self.record(game, "stuck", &row);
        }
        // A turn that played nothing leaves nothing new to fork: before a game's first reply its rules know no dungeon.
        let plans = if seated && played {
            self.plans(game, id)
        } else {
            Vec::new()
        };
        let fork = plans.len();
        let keep = turn
            .keep
            .filter(|offer| seated || offer.fork)
            .and_then(|offer| self.offered(game, offer, id));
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
            call = id,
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
        })
    }

    fn progress(&mut self, game: GameId) {
        let (line, unit) = (&self.archive.games[&game], self.units.get_mut(&game));
        let Some(unit) = unit else { return };
        let p = &line.progress;
        if p.turn > unit.turn {
            (unit.turn, unit.moved) = (p.turn, Instant::now());
        }
        let mut row = json!({"turn": p.turn, "rank": p.rank, "summary": p.summary, "facts": p.facts});
        if let Some(fork) = &unit.fork {
            row["capTurn"] = fork.cap.into();
        }
        self.record(game, "progress", &row);
    }

    /// Whether a fork has played all it may.
    fn capped(&self, game: GameId) -> bool {
        let unit = &self.units[&game];
        unit.fork.as_ref().is_some_and(|fork| {
            self.archive.games[&game].progress.turn >= fork.cap && !self.beside(self.line_of(game), game).uncapped
                || Instant::now() >= fork.until
                || unit.calls >= self.cx.config.forks.calls
        })
    }

    /// The game a fork was made of.
    pub(crate) fn line_of(&self, fork: GameId) -> GameId {
        match self.archive.games[&fork].origin {
            Origin::Fork { of, .. } if !self.archive.games[&fork].seated => of,
            _ => fork,
        }
    }

    /// The forks of a game that are not adopted, those that ended included.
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

    fn offered(&mut self, game: GameId, offer: Offer, call: u64) -> Option<PointId> {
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
                at: self.archive.now,
                state,
            },
        );
        let spot = Spot {
            call,
            snapshot: None,
            released: None,
        };
        self.spots.insert(point, spot);
        Some(point)
    }

    // ---- forks ----

    /// The plans the line's game is forked for now: as many as its beam lacks, where the rules have one.
    fn plans(&self, game: GameId, call: u64) -> Vec<String> {
        let (line, unit) = (&self.archive.games[&game], &self.units[&game]);
        // A call of many turns makes one round at most.
        if unit.round.is_some() || unit.forked == call {
            return Vec::new();
        }
        let forks: Vec<_> = self.forks_of(game).collect();
        let live: Vec<_> = forks.iter().filter(|(_, fork)| fork.stage != Stage::Ended).collect();
        // One that has played its plan waits for the others: no new round until it is judged.
        if live.iter().any(|(fork, _)| self.over(*fork)) || forks.iter().any(|(_, fork)| died_here(line, fork)) {
            return Vec::new();
        }
        let games = self.archive.games.values().filter(|line| line.stage != Stage::Ended);
        let room = self.cx.config.games.saturating_sub(games.count());
        let more = self.cx.config.forks.beam.saturating_sub(live.len()).min(room);
        if more == 0 {
            return Vec::new();
        }
        let plan = self.cx.opinion("plan", Some(game), |rules| rules.plan(&line.state));
        plan.flatten().map_or(Vec::new(), |plan| vec![plan; more])
    }

    /// Has each fork just made play. Its VM and its state are of one moment.
    pub(crate) fn forked(&mut self, game: GameId, forks: Result<Vec<Arc<Vm>>, String>) {
        let Some(Round { plans, call }) = self.units.get_mut(&game).and_then(|unit| unit.round.take()) else {
            return;
        };
        let line = &self.archive.games[&game];
        let (state, born) = (line.state.clone(), line.progress.turn);
        let forks = match forks {
            Ok(forks) if line.stage != Stage::Ended && self.stopping.is_none() => forks,
            Ok(_) => return,
            Err(why) => {
                tracing::warn!(unit = self.cx.name(game), why, "a game's forks were not made");
                let row = json!({"call": call, "state": "failed", "children": [], "failure": why});
                self.record(game, "round", &row);
                return;
            }
        };
        let config = &self.cx.config.forks;
        let (cap, until) = (born + config.turns, Instant::now() + config.play);
        let mut children = Vec::new();
        for (i, (plan, vm)) in plans.into_iter().zip(forks).enumerate() {
            let forked = self
                .cx
                .opinion("forked", Some(game), |rules| rules.forked(&state, &plan, i + 1));
            let state = forked.map_or_else(|| state.clone(), Arc::new);
            let fork = Fork {
                born,
                cap,
                until,
                over: None,
            };
            let origin = Origin::Fork { of: game, call, plan };
            children.push(self.birth(false, origin, state, Boot::Ready(vm), Some(fork)));
        }
        let children: Vec<String> = children.into_iter().map(|child| self.cx.name(child)).collect();
        let row = json!({"call": call, "state": "made", "children": children});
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

    /// Why going back from this game would lose something no point holds.
    pub(crate) fn loses(&self, game: GameId) -> Option<String> {
        let state = &self.archive.games[&game].state;
        let lost = self
            .cx
            .opinion("loses", Some(game), |rules| rules.loses(&self.archive, game, state));
        lost.flatten()
    }

    /// Judges the forks of a line that have played their plans: those that lost end, and the best is adopted once no fork
    /// still playing stands as high and the line is not in a call, whose play it would throw away.
    pub(crate) fn settle(&mut self, game: GameId) {
        let game = self.line_of(game);
        let line = &self.archive.games[&game];
        if !line.seated || line.stage != Stage::Playing || self.stopping.is_some() {
            return;
        }
        let forks: Vec<GameId> = self.forks_of(game).map(|(id, _)| id).collect();
        // A win is adopted at once, though its game is over.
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

    /// Makes a fork the line, and ends what was the line and its other forks.
    pub(crate) fn adopt(&mut self, line: GameId, fork: GameId, by: &str, rule: &str, verdicts: Vec<(GameId, String)>) {
        let others: Vec<GameId> = self.forks_of(line).map(|(id, _)| id).filter(|id| *id != fork).collect();
        let said = |id: &GameId| {
            verdicts
                .iter()
                .find(|(lost, _)| lost == id)
                .map_or("another was adopted", |(_, why)| why)
        };
        let mut candidates = vec![self.candidate(fork, "adopted")];
        candidates.extend(others.iter().map(|id| self.candidate(*id, said(id))));
        let row = json!({"by": by, "rule": rule, "chosen": self.cx.name(fork), "line": self.candidate(line, "replaced"),
            "candidates": candidates});
        self.record(line, "adoption", &row);
        if let Some(game) = self.archive.games.get_mut(&fork) {
            (game.seated, game.over) = (true, false);
        }
        if let Some(unit) = self.units.get_mut(&fork) {
            unit.seated.store(true, Ordering::Relaxed);
            unit.fork = None;
            unit.moved = Instant::now();
            unit.adopted.notify_one();
        }
        self.take(fork, if by == "inherit" { "inherit" } else { "adopt" });
        for other in others {
            self.close(other, "not chosen", "another was adopted".into());
        }
        if self.archive.games[&fork].stage == Stage::Ended {
            // It won.
            return self.after(fork);
        }
        self.record_unit(fork);
    }

    /// A game as an adoption judged it.
    fn candidate(&self, game: GameId, verdict: &str) -> Value {
        let line = &self.archive.games[&game];
        json!({"game": self.cx.name(game), "rank": line.progress.rank,
            "summary": line.progress.summary, "verdict": verdict})
    }
}

/// Whether a fork ended almost as it was made, about where its line stands now: another made here would too. One line stood in a
/// poison cloud and made 31 forks, each dead on its first turn.
fn died_here<S>(line: &Line<S>, fork: &Line<S>) -> bool {
    let quick = fork
        .ended
        .is_some_and(|ended| ended - fork.born < Duration::from_secs(60));
    quick
        && matches!(fork.end, Some(End::Died(_) | End::Restore(_)))
        && (fork.progress.turn - line.progress.turn).abs() <= 10
}

/// Text on one line, so that no game's words pass for the run's own lines.
pub(crate) fn one_line(text: &str) -> String {
    let words = text.split(|c: char| c.is_whitespace() || c.is_control());
    words.filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
}
