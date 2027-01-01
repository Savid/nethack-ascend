//! How the line goes on after its game ended or fell behind, and the points it goes on from.

use std::time::Duration;

use nethack::rules::{End, GameId, Kept, Move, Origin, Piece, Point, PointId, Restore, Rules, Stage};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::rounds;
use crate::run::{Run, outcome};
use crate::unit::Boot;
use crate::vms::Id;

/// How many lines may be lost before any point is kept but those they began with.
const TRIES: usize = 20;
/// And how long the run must have gone on. A hero may begin beside what kills her, and get away in one line of many: a Tourist who fished for
/// wishes from her first turn on lost 21 lines in 9 s.
const TRYING: Duration = Duration::from_secs(30);
/// How often, in seconds, the rules look over the line, and over the points kept.
const LOOK: u64 = 2;
const EVICT: u64 = 10;
/// How long a game may stand still, with no turn told of, before the record tells what it waits for, and how long it may then wait for one
/// thing before the line goes on without it.
const STILL: Duration = Duration::from_secs(20);
const STUCK: Duration = Duration::from_secs(60);
/// The same while it comes up or copies of it answer.
const PATIENT: Duration = Duration::from_secs(180);
/// How many sets of copies it may make for one turn, however slow its computer is. Twelve before the Sanctum took from 30 s to 190 s, and
/// seven games were given up before that. Of 334 none told of a turn after more than 140.
const SETS: u64 = 150;
/// How long after the run began the line still waits for a point, rather than begin another dungeon.
const START: Duration = Duration::from_secs(180);

impl<R: Rules> Run<R> {
    pub(crate) fn tick(&mut self, now: Instant) {
        self.archive.now = self.cx.began.elapsed();
        self.archive.dice = rand::random();
        if self.stopping.is_some() {
            return;
        }
        if let Some(why) = self.nowhere().filter(|_| self.cx.copies) {
            return self.stop(why);
        }
        if self.archive.now >= self.cx.config.deadline {
            return self.stop("deadline".into());
        }
        self.watch(now);
        let late = |unit: &crate::run::Unit| {
            let fork = unit.fork.as_ref();
            unit.in_call.is_none() && fork.is_some_and(|fork| fork.over.is_none() && now >= fork.until)
        };
        let late: Vec<GameId> = self
            .units
            .iter()
            .filter(|(_, unit)| late(unit))
            .map(|(game, _)| *game)
            .collect();
        for fork in late {
            self.play_over(fork, "capped");
        }
        if self.late() {
            self.go_on();
        }
        if self.archive.now.as_secs().is_multiple_of(EVICT) {
            let old = self.cx.opinion("evict", None, |rules| rules.evict(&self.archive));
            for release in old.unwrap_or_default() {
                self.release(release.point, release.why);
            }
        }
        if self.archive.now.as_secs().is_multiple_of(LOOK) {
            self.look();
        }
    }

    /// Has the rules move the line where it is better off elsewhere.
    fn look(&mut self) {
        let moves = self.cx.opinion("moves", None, |rules| rules.moves(&self.archive));
        for to in moves.unwrap_or_default() {
            self.move_line(to);
        }
    }

    /// Tells of the games that stand still, and ends those that do for too long.
    fn watch(&mut self, now: Instant) {
        let still = |(game, unit): (&GameId, &crate::run::Unit)| {
            let line = &self.archive.games[game];
            let over = unit.fork.as_ref().is_some_and(|fork| fork.over.is_some());
            let long = now.saturating_duration_since(unit.moved);
            (line.stage != Stage::Ended && !over && long > STILL).then_some((*game, unit.moved, long))
        };
        let still: Vec<_> = self.units.iter().filter_map(still).collect();
        for (game, since, long) in still {
            let starts = self.archive.games[&game].stage == Stage::Starting;
            let Some(unit) = self.units.get_mut(&game) else {
                continue;
            };
            let landed = unit
                .doing
                .landed()
                .is_some_and(|at| now.saturating_duration_since(at) < STILL);
            let sets = unit.doing.sets().saturating_sub(unit.sets);
            let (waits, limit) = match () {
                () if starts => ("its VM".to_owned(), PATIENT),
                () => (
                    format!("{}, {sets} sets since its last turn", unit.doing),
                    if landed { PATIENT } else { STUCK },
                ),
            };
            // Each set it asks for is a new thing to wait for, up to a number of them.
            let waited = unit
                .doing
                .forked()
                .map_or(long, |at| long.min(now.saturating_duration_since(at)));
            let name = unit.name.clone();
            if unit.told.replace(since) != Some(since) {
                tracing::error!(unit = name, waits, "a game stands still");
                let row = json!({"call": unit.in_call, "why": "stood still", "waits": waits, "turn": unit.turn});
                self.record(game, "stuck", &row);
            }
            if waited > limit || long > PATIENT && sets > SETS {
                tracing::error!(
                    unit = name,
                    waits,
                    "a game stood still for too long: the line goes on without it"
                );
                self.end(
                    game,
                    "stalled",
                    format!("stalled for {} s: it waited for {waits}", long.as_secs()),
                );
            }
        }
    }

    /// Why the rules cannot play this game, as NetHack's options or a hero short of everything can make one: many lines are lost, and no
    /// point is kept but those they began with.
    fn nowhere(&self) -> Option<String> {
        let lines = self.archive.games.values();
        let lines: Vec<_> = lines
            .filter(|line| !matches!(line.origin, Origin::Fork { .. }))
            .collect();
        let begun = lines.iter().filter(|line| matches!(line.origin, Origin::Fresh { .. }));
        let early = lines.len() <= TRIES || self.archive.now < TRYING;
        if early || self.archive.points.len() > begun.count() {
            return None;
        }
        let last = lines.iter().rev().find_map(|line| line.end.as_ref())?;
        let last = match last {
            End::Restore(why) => why.clone(),
            end => outcome(end),
        };
        Some(format!("it gets nowhere: {}", crate::calls::one_line(&last)))
    }

    /// Whatever follows a game's end.
    pub(crate) fn after(&mut self, game: GameId) {
        if self.stopping.is_some() {
            return;
        }
        let line = &self.archive.games[&game];
        if !line.seated {
            return self.settle(self.line_of(game));
        }
        if self.line != Some(game) {
            return;
        }
        if rounds::won(line) {
            return self.stop("won".into());
        }
        if !self.cx.copies {
            return self.stop(format!("its game ended: {}", self.outcome(game)));
        }
        let forks: Vec<GameId> = self.forks_of(game).map(|(id, _)| id).collect();
        if let Some(won) = forks.iter().find(|fork| rounds::won(&self.archive.games[fork])) {
            return self.adopt(
                game,
                *won,
                "inherit",
                "it won its game, after its line ended",
                Vec::new(),
            );
        }
        let may = self
            .cx
            .opinion("heir", Some(game), |rules| rules.heir(&self.archive, game));
        if may.unwrap_or(true)
            && let Some(heir) = self.heir(game, &forks)
        {
            self.adopt(
                game,
                heir,
                "inherit",
                "the best fork by rank, one whose play ended first, after its line ended",
                Vec::new(),
            );
            return;
        }
        for fork in forks {
            self.close(fork, "not chosen", "its line ended".into());
        }
        self.respawn(game);
    }

    fn heir(&self, line: GameId, forks: &[GameId]) -> Option<GameId> {
        let ended = &self.archive.games[&line];
        let ranked = forks.iter().filter_map(|id| {
            let fork = &self.archive.games[id];
            let beside = self.beside(line, *id);
            let played = self.units.get(id)?.fork.as_ref()?.over.is_some();
            // One that is not up yet may never be.
            let up = fork.stage != Stage::Starting;
            rounds::inherits(ended, fork, &beside).then_some(((up, beside.uncapped, played, &fork.progress.rank), *id))
        });
        ranked.max_by(|(a, _), (b, _)| a.cmp(b)).map(|(_, id)| id)
    }

    /// Finds a line whose game ended another: a point's, or a new one.
    fn respawn(&mut self, ended: GameId) {
        let restore = self
            .cx
            .opinion("restore", Some(ended), |rules| rules.restore(&self.archive, ended));
        let ready = |r: &Restore<R::State>| {
            self.archive
                .points
                .get(&r.point)
                .is_some_and(|p| p.stage == Kept::Ready)
        };
        let restore = match restore {
            Some(restore) if restore.as_ref().is_none_or(ready) => restore,
            _ => self.newest(),
        };
        match restore {
            Some(restore) => self.restore(ended, restore),
            None if self.coming() => {
                tracing::info!("the line waits for a point to be kept");
                self.awaits = Some(ended);
            }
            None => {
                let why = format!("its game ended with no point to go on from: {}", self.outcome(ended));
                self.fresh(Some(ended), &why);
            }
        }
    }

    /// Whether the line has waited long enough for its first point.
    fn late(&self) -> bool {
        self.archive.now > START
    }

    /// Whether a point is being kept, and is worth waiting for: every run plays the first dungeon it is given.
    fn coming(&self) -> bool {
        !self.late() && self.archive.points.values().any(|point| point.stage == Kept::Keeping)
    }

    /// Has a line that waits go on, if it can now. The oldest point there is stands in for a start that could not be kept.
    fn go_on(&mut self) {
        let ready = |(_, p): &(&PointId, &Point<R::State>)| p.stage == Kept::Ready;
        let start = self.archive.start.and_then(|start| self.archive.points.get(&start));
        if start.is_none_or(|start| start.stage == Kept::Gone) {
            self.archive.start = self.archive.points.iter().find(ready).map(|(id, _)| *id);
        }
        if let Some(ended) = self.awaits.take() {
            self.respawn(ended);
        }
    }

    /// The newest point: where the line goes on when the rules cannot say.
    fn newest(&self) -> Option<Restore<R::State>> {
        let ready = |(_, p): &(&PointId, &Point<R::State>)| p.stage == Kept::Ready;
        let newest = self.archive.points.iter().rev().find(ready);
        newest.map(|(id, point)| Restore {
            point: *id,
            state: (*point.state).clone(),
            short: None,
        })
    }

    /// Begins a new game, and with it a dungeon. `why` is told of each but the run's first.
    pub(crate) fn fresh(&mut self, ended: Option<GameId>, why: &str) {
        if ended.is_some() {
            tracing::warn!(why, "another first dungeon is begun");
        }
        let why = if ended.is_some() { "respawn" } else { "start" };
        self.seat(why, Origin::Fresh { after: ended }, R::State::default(), Boot::New);
    }

    fn outcome(&self, game: GameId) -> String {
        self.archive.games[&game]
            .end
            .as_ref()
            .map(|end| crate::calls::one_line(&outcome(end)))
            .unwrap_or_default()
    }

    fn restore(&mut self, ended: GameId, restore: Restore<R::State>) {
        let Some(snapshot) = self.spots[&restore.point].snapshot.clone() else {
            return self.fresh(Some(ended), "the point it was to go on from has no snapshot");
        };
        self.goes_back(ended, restore, snapshot, "respawn");
    }

    /// Puts a game from a point in place of another.
    fn goes_back(&mut self, replaced: GameId, to: Restore<R::State>, snapshot: Id, why: &'static str) {
        let line = &self.archive.games[&replaced];
        let mut row = json!({"replaced": self.cx.name(replaced), "outcome": self.outcome(replaced), "turn": line.progress.turn,
            "died": matches!(line.end, Some(End::Died(_))), "point": self.cx.point(to.point), "why": why});
        if let Some(short) = &to.short {
            let piece = |p: &Piece| (p.name.to_owned(), json!([p.holds, p.line, p.other]));
            row["short"] = json!({"other": short.other.map(|other| self.cx.point(other)),
                "pieces": short.pieces.iter().map(piece).collect::<Map<_, _>>()});
        }
        self.record(replaced, "respawn", &row);
        let origin = Origin::Restored {
            point: to.point,
            after: Some(replaced),
        };
        self.seat(why, origin, to.state, Boot::Point(snapshot));
    }

    fn move_line(&mut self, to: Move<R::State>) {
        let Move { why, restore, .. } = to;
        let Some(game) = self.line else { return };
        if self.archive.games[&game].stage != Stage::Playing {
            return;
        }
        let Some(snapshot) = self.spots.get(&restore.point).and_then(|spot| spot.snapshot.clone()) else {
            return;
        };
        tracing::info!(unit = self.cx.name(game), why, "the line moves");
        let forks: Vec<GameId> = self.forks_of(game).map(|(id, _)| id).collect();
        self.goes_back(game, restore, snapshot, "migrate");
        for fork in forks {
            self.close(fork, "not chosen", "its line moved".into());
        }
    }

    // ---- points ----

    fn record_point(&self, point: PointId, memo: Option<&RawValue>) {
        let (kept, spot) = (&self.archive.points[&point], &self.spots[&point]);
        let state = match kept.stage {
            Kept::Keeping => "keeping",
            Kept::Storing | Kept::Ready => "kept",
            Kept::Gone if spot.released.is_some() => "released",
            Kept::Gone => "failed",
        };
        let mut row = json!({"id": self.cx.point(point), "unit": self.cx.name(kept.game), "call": spot.call,
            "key": kept.key, "state": state, "data": kept.data});
        if let Some(why) = &spot.released {
            row["released"] = json!(why);
        }
        if let Some(memo) = memo {
            // As text: not every reader of JSON takes a number above 2^53, and the rules' state may hold any.
            row["memo"] = Value::from(memo.get());
        }
        self.record(kept.game, "point", &row);
    }

    pub(crate) fn kept(&mut self, point: PointId, memo: Option<Box<RawValue>>, kept: Result<Id, String>) {
        let (Some(line), Some(spot)) = (self.archive.points.get_mut(&point), self.spots.get_mut(&point)) else {
            return;
        };
        match kept {
            Ok(snapshot) => {
                spot.snapshot = Some(snapshot);
                if line.stage == Kept::Gone {
                    return self.drop_snapshot(point);
                }
                line.stage = Kept::Ready;
                self.record_point(point, memo.as_deref());
                if self.stopping.is_none() {
                    self.go_on();
                    self.look();
                }
            }
            Err(why) => self.fail(point, &why),
        }
    }

    /// What a game was to be made of is gone: a point that was released as it was asked for, or whose copy the system ended. Without the
    /// first copy there is no other game either.
    pub(crate) fn unborn(&mut self, game: GameId, why: &str) {
        if let Origin::Restored { point, .. } = self.archive.games[&game].origin {
            self.fail(point, why);
            self.end(game, "its point could not be restored", why.to_owned());
        } else {
            self.stop(format!("no other game can be made: {why}"));
        }
    }

    /// A point that cannot be restored.
    fn fail(&mut self, point: PointId, why: &str) {
        let Some(line) = self
            .archive
            .points
            .get_mut(&point)
            .filter(|line| line.stage != Kept::Gone)
        else {
            return;
        };
        tracing::error!(point = self.cx.point(point), why, "a point was not kept");
        line.stage = Kept::Gone;
        self.record_point(point, None);
        if self.stopping.is_none() {
            self.go_on();
        }
    }

    pub(crate) fn release(&mut self, point: PointId, why: String) {
        let Some(line) = self
            .archive
            .points
            .get_mut(&point)
            .filter(|line| line.stage != Kept::Gone)
        else {
            return;
        };
        line.stage = Kept::Gone;
        if let Some(spot) = self.spots.get_mut(&point) {
            spot.released = Some(why);
        }
        self.record_point(point, None);
        self.drop_snapshot(point);
    }

    fn drop_snapshot(&self, point: PointId) {
        if let Some(snapshot) = self.spots[&point].snapshot.clone() {
            let vms = self.cx.fleet.vms.clone();
            tokio::spawn(async move { vms.forget(&snapshot).await });
        }
    }

    // ---- the run's end ----

    pub(crate) fn stop(&mut self, by: String) {
        if self.stopping.is_some() {
            return;
        }
        tracing::info!(by, "the run stops");
        self.stopping = Some(by.clone());
        self.record_run("stopping");
        for game in self.units.keys().copied().collect::<Vec<_>>() {
            self.close(game, "the run stopped", by.clone());
        }
    }
}
