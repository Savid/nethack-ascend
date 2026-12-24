//! How a seat goes on: after its game ended, onto another line's point, and at the start. And the points it goes on from.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use nethack::rules::{End, GameId, Kept, Line, Move, Origin, Piece, Point, PointId, Restore, Rules, Seat, Stage};
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};
use tokio::time::Instant;

use crate::config::Pool;
use crate::engine::Phase;
use crate::feed::Position;
use crate::rounds;
use crate::run::{Run, outcome};
use crate::unit::{self, Boot};
use crate::vm::{RENEW, Vm};
use crate::vms::Snapshot;
use crate::watch::Event;

/// How often, in seconds, the rules look over the seats, and over the points kept.
const LOOK: u64 = 2;
const EVICT: u64 = 10;
/// How long a game may stand still, with no turn passing, before readers are told what it waits for, and before its seat goes on
/// without it.
const STILL: Duration = Duration::from_secs(20);
const STUCK: Duration = Duration::from_secs(60);
/// The same while its VM comes up or copies of it answer.
const PATIENT: Duration = Duration::from_secs(180);
/// How long a seat with no game waits for the point the seats parted at to be stored before it takes a newer one of the hero's, and
/// before it takes an older one, whose hero has not all of its gear.
const APART: Duration = Duration::from_secs(30);
const LONGEST: Duration = Duration::from_secs(60);
/// How long the seats wait for the run's start before each begins a dungeon of its own.
const START: Duration = Duration::from_secs(180);

impl<R: Rules> Run<R> {
    pub(crate) fn tick(&mut self, now: Instant) {
        self.archive.now = self.cx.began.elapsed();
        self.archive.dice = rand::random();
        self.log.beat();
        if self.stopping.is_some() {
            return;
        }
        if self.archive.now >= self.cx.config.deadline {
            return self.stop("deadline".into());
        }
        // No VM is asked for before the run's first rows are written, so no clock runs for one either.
        if !self.cx.known.is_cancelled() {
            self.waited = self.archive.now;
            for unit in self.units.values_mut() {
                (unit.since, unit.moved) = (now, now);
            }
        }
        self.watch(now);
        let late: Vec<GameId> = self
            .units
            .iter()
            .filter(|(_, unit)| unit.in_call.is_none())
            .filter(|(_, unit)| {
                unit.fork
                    .as_ref()
                    .is_some_and(|fork| fork.over.is_none() && now >= fork.until)
            })
            .map(|(game, _)| *game)
            .collect();
        for fork in late {
            self.play_over(fork, "capped");
        }
        // Seats whose hero ended, or that did not part from it in the VM they had.
        if self.cx.config.together && !self.together {
            self.open();
        }
        if !self.together
            && self.late()
            && (self.seats.len() < usize::from(self.archive.seats) || !self.awaits.is_empty())
        {
            self.go_on();
            let why = "the run has no point that is stored after 180 s";
            for seat in (1..=self.archive.seats)
                .map(Seat)
                .filter(|seat| !self.seats.contains_key(seat))
                .collect::<Vec<_>>()
            {
                self.fresh(seat, None, why);
            }
        }
        if self.archive.now.as_secs().is_multiple_of(EVICT) {
            let old = self.cx.opinion("evict", None, |rules| rules.evict(&self.archive));
            for release in old.unwrap_or_default() {
                self.release(release.point, release.why);
            }
        }
        if now >= self.renew {
            self.renew = now + RENEW;
            for vm in self
                .units
                .values()
                .map(|unit| unit.vm.clone())
                .filter(|vm| !vm.is_empty())
            {
                let fleet = self.cx.fleet.clone();
                self.cx.spawn(async move { fleet.renew(&vm).await });
            }
        }
        if self.archive.now.as_secs().is_multiple_of(LOOK) {
            self.look();
        }
    }

    /// Has the rules move the seats that are better off elsewhere.
    fn look(&mut self) {
        let moves = self.cx.opinion("moves", None, |rules| rules.moves(&self.archive));
        for to in moves.unwrap_or_default() {
            self.move_seat(to);
        }
    }

    /// Tells of the games that stand still, and ends those that do for too long.
    fn watch(&mut self, now: Instant) {
        let still = |(game, unit): (&GameId, &crate::run::Unit)| {
            let line = &self.archive.games[game];
            let over = unit.fork.as_ref().is_some_and(|fork| fork.over.is_some());
            let since = unit.since.max(unit.moved);
            let long = now.saturating_duration_since(since);
            (line.stage != Stage::Ended && !over && long > STILL).then_some((*game, since, long))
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
            let (waits, limit) = match () {
                () if starts => (format!("its VM {}", unit.vm).trim_end().to_owned(), PATIENT),
                () => (unit.doing.to_string(), if landed { PATIENT } else { STUCK }),
            };
            let name = unit.name.clone();
            if unit.told.replace(since) != Some(since) {
                tracing::error!(unit = name, waits, "a game stands still");
                let row = json!({"call": unit.in_call, "why": "stood still", "waits": waits, "turn": unit.turn});
                self.record(game, "stuck", &row);
            }
            if long > limit {
                tracing::error!(
                    unit = name,
                    waits,
                    "a game stood still for too long: its seat goes on without it"
                );
                self.end(
                    game,
                    "stalled",
                    format!("stalled for {} s: it waited for {waits}", long.as_secs()),
                );
            }
        }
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
        if self.seats.get(&line.seat) != Some(&game) {
            return;
        }
        let forks: Vec<GameId> = self.forks_of(game).map(|(id, _)| id).collect();
        if rounds::won(line) {
            for fork in forks {
                self.close(fork, "not chosen", "its line won".into());
            }
            // The seat has nothing left to play for, and leaves its room to the others.
            let seats = self.seats.values();
            if seats.len() == usize::from(self.archive.seats)
                && seats.into_iter().all(|game| rounds::won(&self.archive.games[game]))
            {
                self.stop("every seat won".into());
            }
            return;
        }
        if !self.cx.copies {
            return self.stop(format!("its game ended: {}", self.outcome(game)));
        }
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

    /// Finds a seat whose game ended another: a point's, or a new one.
    fn respawn(&mut self, ended: GameId) {
        let seat = self.archive.games[&ended].seat;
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
            _ => self.newest(seat),
        };
        match restore {
            Some(restore) => self.restore(seat, ended, restore),
            None if self.coming() => {
                tracing::info!(seat = seat.0, "a seat waits for a point to be stored");
                self.awaits.push(ended);
            }
            None => {
                let why = format!("its game ended with no point to go on from: {}", self.outcome(ended));
                self.fresh(seat, Some(ended), &why);
            }
        }
    }

    /// Whether the seats have waited long enough for the run's start.
    fn late(&self) -> bool {
        self.archive.now > self.waited + START
    }

    /// Whether a point is being stored, or a seat plays on and will offer one, and is worth waiting for: every race plays the
    /// first dungeon it is given.
    fn coming(&self) -> bool {
        let coming = |point: &Point<R::State>| matches!(point.stage, Kept::Keeping | Kept::Storing);
        let plays = |line: &Line<R::State>| line.seated && line.stage == Stage::Playing;
        !self.late() && (self.archive.points.values().any(coming) || self.archive.games.values().any(plays))
    }

    /// Has the seats that wait go on as far as they can now. The oldest point that is stored stands in for a start that cannot
    /// be, or that takes too long.
    fn go_on(&mut self) {
        let points = &self.archive.points;
        let stage = self
            .archive
            .start
            .and_then(|start| points.get(&start))
            .map(|start| start.stage);
        let stored = || {
            points
                .iter()
                .find(|(_, point)| point.stage == Kept::Ready)
                .map(|(id, _)| *id)
        };
        let start = match stage {
            Some(Kept::Ready) => self.archive.start,
            Some(Kept::Keeping | Kept::Storing) if !self.late() => None,
            _ => stored(),
        };
        if let Some(start) = start
            && self.archive.start.replace(start) != Some(start)
        {
            let point = self.cx.point(start);
            tracing::warn!(point, "the oldest point that is stored stands in for the run's start");
        }
        self.open();
        for ended in std::mem::take(&mut self.awaits) {
            self.respawn(ended);
        }
    }

    /// The seat's newest point, or else the run's start: where it goes on when the rules cannot say.
    fn newest(&self, seat: Seat) -> Option<Restore<R::State>> {
        let ready = |(_, p): &(&PointId, &Point<R::State>)| p.stage == Kept::Ready;
        let own = |(_, p): &(&PointId, &Point<R::State>)| self.archive.games[&p.game].seat == seat;
        let start = self.archive.start;
        let newest = self.archive.points.iter().rev().filter(ready).find(own);
        let start = || self.archive.points.get_key_value(&start?).filter(ready);
        newest.or_else(start).map(|(id, point)| Restore {
            point: *id,
            state: (*point.state).clone(),
            told: None,
            short: None,
        })
    }

    /// Begins a new game, and with it a dungeon. `why` is told of each but the run's first.
    pub(crate) fn fresh(&mut self, seat: Seat, ended: Option<GameId>, why: &str) {
        if !self.archive.games.is_empty() {
            tracing::warn!(seat = seat.0, why, "another first dungeon is begun");
        }
        let why = if ended.is_some() { "respawn" } else { "start" };
        self.seat(
            seat,
            why,
            Origin::Fresh { after: ended },
            R::State::default(),
            Boot::Image { app: !self.app },
        );
    }

    fn outcome(&self, game: GameId) -> String {
        self.archive.games[&game]
            .end
            .as_ref()
            .map(|end| crate::calls::one_line(&outcome(end), usize::MAX))
            .unwrap_or_default()
    }

    fn restore(&mut self, seat: Seat, ended: GameId, restore: Restore<R::State>) {
        let Some(snapshot) = self.spots[&restore.point].snapshot.clone() else {
            return self.fresh(seat, Some(ended), "the point it was to go on from has no snapshot");
        };
        self.record_respawn(ended, &restore, "respawn");
        self.seat(
            seat,
            "respawn",
            Origin::Restored {
                point: restore.point,
                after: Some(ended),
            },
            restore.state,
            Boot::Point(snapshot.id),
        );
    }

    fn record_respawn(&mut self, replaced: GameId, to: &Restore<R::State>, why: &str) {
        let line = &self.archive.games[&replaced];
        let mut row = json!({"replaced": self.cx.name(replaced), "outcome": self.outcome(replaced), "turn": line.progress.turn,
            "died": matches!(line.end, Some(End::Died(_))), "point": self.cx.point(to.point), "why": why});
        if let Some(short) = &to.short {
            let piece = |p: &Piece| (p.name.to_owned(), json!([p.holds, p.line, p.other]));
            row["short"] = json!({"other": short.other.map(|other| self.cx.point(other)),
                "pieces": short.pieces.iter().map(piece).collect::<Map<_, _>>()});
        }
        self.record(replaced, "respawn", &row);
    }

    fn move_seat(&mut self, to: Move<R::State>) {
        let Move { seat, why, restore } = to;
        let Some(game) = self.seats.get(&seat).copied() else {
            return;
        };
        if self.archive.games[&game].stage != Stage::Playing {
            return;
        }
        let Some(snapshot) = self.spots.get(&restore.point).and_then(|spot| spot.snapshot.clone()) else {
            return;
        };
        tracing::info!(unit = self.cx.name(game), why, "a seat moves");
        let forks: Vec<GameId> = self.forks_of(game).map(|(id, _)| id).collect();
        self.record_respawn(game, &restore, "migrate");
        let origin = Origin::Restored {
            point: restore.point,
            after: Some(game),
        };
        self.seat(seat, "migrate", origin, restore.state, Boot::Point(snapshot.id));
        for fork in forks {
            self.close(fork, "not chosen", "its line's seat moved".into());
        }
    }

    /// What a seat's first game knows as it begins from a point.
    fn opening(&self, point: PointId) -> R::State {
        let opening = self
            .cx
            .opinion("opening", None, |rules| rules.opening(&self.archive, point));
        opening.map_or_else(|| (*self.archive.points[&point].state).clone(), |o| o.state)
    }

    /// Starts each seat that waits for the run's start.
    fn open(&mut self) {
        let ready = |start: &PointId| self.archive.points[start].stage == Kept::Ready;
        let start = self.archive.start.filter(ready);
        let apart = self.cx.config.together && !self.together;
        let Some(start) = (if apart { self.apart() } else { start }) else {
            return;
        };
        let waiting: Vec<Seat> = (1..=self.archive.seats)
            .map(Seat)
            .filter(|seat| !self.seats.contains_key(seat) && !self.parting.contains(seat))
            .collect();
        if self.together {
            return self.gather(start, waiting);
        }
        for seat in waiting {
            let state = self.opening(start);
            let Some(snapshot) = self.spots[&start].snapshot.clone() else {
                return;
            };
            self.seat(
                seat,
                "start",
                Origin::Restored {
                    point: start,
                    after: None,
                },
                state,
                Boot::Point(snapshot.id),
            );
        }
    }

    /// Where a seat begins once the seats keep no hero together: where they parted. When that cannot be restored, or is not stored in
    /// time, it is a newer point of the hero's. An older one is from before the hero had its gear, and is taken only when the hero is
    /// over, or offers nothing newer for long. None while there is nothing to begin from yet.
    fn apart(&self) -> Option<PointId> {
        let newest = self.newest(Seat(1)).map(|newest| newest.point);
        let Some(point) = self.parted else { return newest };
        let (kept, hero) = (&self.archive.points[&point], &self.archive.games[&GameId(1)]);
        let newer = newest.is_some_and(|newest| newest > point);
        let limit = match kept.stage {
            Kept::Ready => return Some(point),
            Kept::Gone if newer || hero.stage == Stage::Ended => Duration::ZERO,
            Kept::Gone => APART,
            _ if newer => APART,
            _ => LONGEST,
        };
        newest.filter(|_| self.archive.now >= self.waited + limit)
    }

    /// Has the seats that wait keep the hero of the first.
    fn gather(&mut self, start: PointId, waiting: Vec<Seat>) {
        let (spot, unit) = (&self.spots[&start], self.units.get(&self.archive.points[&start].game));
        let (Some(snapshot), Some(runs), Some(unit)) = (spot.snapshot.clone(), spot.runs, unit) else {
            return;
        };
        if std::mem::replace(&mut self.gathered, true) {
            return;
        }
        for seat in waiting {
            let (cx, berth, crew) = (self.cx.clone(), self.berths[&seat].clone(), unit.crew.clone());
            let snapshot = snapshot.id.clone();
            self.cx.spawn(async move {
                let kept = async {
                    // One that comes too late would be noted as the home of a seat that has another VM by then.
                    let vm = tokio::select! {
                        biased;
                        () = crew.over() => return Ok(()),
                        vm = unit::restore(&cx, seat, &berth, &snapshot) => vm.map_err(|e| e.to_string())?,
                    };
                    let home = vm.id.clone();
                    crew.join(seat.0, vm, runs).await.inspect_err(|_| cx.homes.leave(&home))
                };
                // It has a game again once the seats part.
                if let Err(why) = kept.await {
                    tracing::warn!(run = cx.run, seat = seat.0, why, "a seat no longer keeps the hero");
                }
            });
        }
    }

    /// Gives a seat that kept a hero a game of its own, which goes on from the point they part at in the VM it has.
    pub(crate) fn parted(&mut self, point: PointId, at: Position, seat: Seat, stands: Option<(Arc<Vm>, Position)>) {
        self.parting.remove(&seat);
        // Of a point that was not kept readers know no level: the seat goes on from another.
        let kept = self.archive.points[&point].stage != Kept::Gone;
        let free = kept && self.stopping.is_none() && !self.seats.contains_key(&seat);
        let Some((vm, feed)) = stands.filter(|_| free) else {
            return;
        };
        let Some(spot) = self.spots.get_mut(&point) else { return };
        spot.feed = at;
        let origin = Origin::Restored { point, after: None };
        // Readers are told of the point before the first game that goes on from it.
        if self.archive.games.values().all(|line| line.origin != origin) {
            self.record_point(point, None);
        }
        let state = Arc::new(self.opening(point));
        let own = self.birth(seat, true, origin, state, feed, Boot::Ready(vm), None);
        self.take(seat, own, "start");
    }

    // ---- points ----

    fn record_point(&mut self, point: PointId, memo: Option<&RawValue>) {
        let (kept, spot) = (&self.archive.points[&point], &self.spots[&point]);
        let state = match kept.stage {
            Kept::Keeping => "keeping",
            Kept::Storing | Kept::Ready => "kept",
            Kept::Gone if spot.released.is_some() => "released",
            Kept::Gone => "failed",
        };
        let mut row = json!({"id": self.cx.point(point), "unit": self.cx.name(kept.game), "call": spot.call,
            "key": kept.key, "state": state, "vms": ["game"], "ready": kept.stage == Kept::Ready, "feedN": spot.feed.n,
            "data": kept.data});
        // The rules see what a player does, and no player is told a level's id.
        let mut levels = self.levels.get(&kept.game).into_iter().flatten().rev();
        if let Some((_, level)) = levels.find(|(n, _)| *n <= spot.feed.n) {
            row["data"]["level"] = json!(level);
        }
        if let Some(at) = spot.kept_at {
            row["keptAt"] = json!(at);
        }
        if let Some((why, at)) = &spot.released {
            row["released"] = json!(why);
            row["releasedAt"] = json!(at);
        }
        if let Some(memo) = memo {
            // As text: readers refuse a row with a number above 2^53, and with it the race, and the rules' state may hold any.
            row["memo"] = json!(memo.get());
        }
        self.record(kept.game, "point", &row);
    }

    pub(crate) fn kept(
        &mut self,
        point: PointId,
        at: Position,
        memo: Option<Box<RawValue>>,
        kept: Result<Snapshot, String>,
    ) {
        let (Some(line), Some(spot)) = (self.archive.points.get_mut(&point), self.spots.get_mut(&point)) else {
            return;
        };
        spot.feed = at;
        match kept {
            Ok(snapshot) => {
                spot.snapshot = Some(snapshot);
                spot.kept_at = Some(Timestamp::now());
                if line.stage == Kept::Gone {
                    return self.drop_snapshot(point);
                }
                line.stage = Kept::Storing;
                self.record_point(point, memo.as_deref());
            }
            Err(why) => self.fail(point, why),
        }
    }

    pub(crate) fn stored(&mut self, point: PointId, stored: Result<(), String>) {
        let Some(line) = self
            .archive
            .points
            .get_mut(&point)
            .filter(|line| line.stage == Kept::Storing)
        else {
            return;
        };
        if let Err(why) = stored {
            return self.fail(point, why);
        }
        line.stage = Kept::Ready;
        self.cx.watch.tell(|at| Event::Kept {
            at,
            game: line.game.0,
            point: point.0,
            key: line.key.clone(),
        });
        self.record_point(point, None);
        if self.stopping.is_some() {
            return;
        }
        self.go_on();
        self.look();
    }

    pub(crate) fn unborn(&mut self, game: GameId, why: String) {
        match self.archive.games[&game].origin {
            // One that kept a hero had its VM before the point there was to blame.
            Origin::Restored { .. } if self.units.get(&game).is_some_and(|unit| !unit.vm.is_empty()) => {
                self.end(game, "its VM never came up", why);
            }
            Origin::Restored { point, .. } => {
                self.fail(point, format!("its snapshot is gone: {why}"));
                self.end(game, "its point could not be restored", why);
            }
            Origin::Fork { of, .. } => {
                if let Some(line) = self.units.get_mut(&of) {
                    line.barren = Some(Instant::now());
                }
                self.end(game, "its VM never came up", why);
            }
            Origin::Fresh { .. } => {}
        }
    }

    /// A point that cannot be restored.
    fn fail(&mut self, point: PointId, why: String) {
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
        if self.archive.start == Some(point) {
            // Its game plays on: every race plays the first dungeon it is given.
            tracing::error!("the run's start is lost: its next point stands in for it");
            self.archive.start = None;
        }
        if self.stopping.is_none() {
            self.go_on();
        }
    }

    pub(crate) fn release(&mut self, point: PointId, why: String) {
        // A seat that is late to part has no game yet, by which the rules would know that it needs the point.
        if self.parted == Some(point) && self.seats.len() < usize::from(self.archive.seats) {
            return;
        }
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
            spot.released = Some((why, Timestamp::now()));
        }
        self.record_point(point, None);
        self.drop_snapshot(point);
    }

    fn drop_snapshot(&self, point: PointId) {
        let Some(snapshot) = self.spots[&point].snapshot.clone() else {
            return;
        };
        let vms = self.cx.fleet.vms.clone();
        tokio::spawn(async move {
            // A service may refuse to delete a snapshot it is still storing. One that is left expires.
            let _ = vms.stored(&snapshot).await;
            if let Err(e) = vms.drop_snapshot(&snapshot.id).await {
                tracing::warn!(snapshot = snapshot.id, error = %e, "a released point's snapshot is left to expire");
            }
        });
    }

    // ---- the run's end, and its operator ----

    pub(crate) fn stop(&mut self, by: String) {
        if self.stopping.is_some() {
            return;
        }
        tracing::info!(run = self.cx.run, by, "the run stops");
        self.stopping = Some(by.clone());
        self.phase.send_replace(Phase::Stopping(by.clone()));
        self.record_owner("stopping");
        self.record_run("stopping");
        for game in self.units.keys().copied().collect::<Vec<_>>() {
            self.close(game, "the owner stopped", by.clone());
        }
    }

    /// The run as the admin API shows it.
    pub(crate) fn show(&self) -> Value {
        let show = |(game, unit): (&GameId, &crate::run::Unit)| {
            let mut row = self.unit_row(*game);
            row["id"] = json!(unit.name);
            row["seat"] = self.archive.games[game].seat.0.into();
            row["number"] = unit.number.into();
            row["turn"] = self.archive.games[game].progress.turn.into();
            row["startedAt"] = json!(unit.born_at);
            row["calls"] = unit.calls.into();
            row["inCall"] = json!(unit.in_call);
            row["stillSeconds"] = unit.moved.elapsed().as_secs().into();
            row
        };
        let units: Vec<Value> = self.units.iter().map(show).collect();
        let run = &self.cx.run;
        let keep = |unit: &crate::run::Unit| unit.crew.seats();
        let mates: Vec<Seat> = self.units.values().flat_map(keep).map(Seat).collect();
        let held = |seat: Option<Seat>| {
            let live = self.archive.games.values().filter(|line| line.stage != Stage::Ended);
            let seats = live.map(|line| line.seat).chain(mates.iter().copied());
            seats.filter(|one| seat.is_none_or(|seat| seat == *one)).count()
        };
        let pool = |name: String, cap: Pool, vms: usize, copies: usize| {
            json!({"name": name, "cap": {"vms": cap.vms, "copies": cap.copies},
                "use": {"vms": vms, "copies": copies}})
        };
        let copies = self.berths.values().map(|berth| berth.held()).sum();
        let caps = self.cx.config.pools;
        let mut pools = vec![pool(format!("run:{run}"), caps.run, held(None), copies)];
        for (seat, berth) in &self.berths {
            pools.push(pool(
                format!("seat:{run}/{}", seat.0),
                caps.seat,
                held(Some(*seat)),
                berth.held(),
            ));
        }
        let panics = &*self.cx.panics.lock().unwrap_or_else(|e| e.into_inner());
        json!({"panics": panics, "units": units, "pools": pools, "points": self.archive.points.values().filter(|p| p.stage == Kept::Ready).count()})
    }
}
