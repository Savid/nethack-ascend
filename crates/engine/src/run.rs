//! A run: every decision about its games, taken by one task that holds its state in memory. The games live in tasks of their own
//! ([`crate::unit`]), which send it messages. It never waits for anything but a message.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use nethack::rules::{Archive, End, GameId, Line, Origin, PointId, Progress, Rules, Seat, Stage};
use serde::Serialize;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::doing::Doing;
use crate::log::Log;
use crate::unit::{self, Birth, Boot, Decided, Turned};
use crate::vm::{Copied, Fleet, Vm};
use crate::vms::Id;
use crate::watch::Event;

/// How long a run that is stopped waits for its games to end.
const LAST: Duration = Duration::from_secs(75);

/// What a run's tasks share.
pub struct Cx<R: Rules> {
    /// Asked on the run's task only through [`Cx::opinion`].
    pub rules: Arc<R>,
    /// How often each rule panicked.
    pub panics: Mutex<BTreeMap<&'static str, u64>>,
    pub config: Config,
    /// Whether the rules let the run make copies, keep points and go on from them.
    pub copies: bool,
    pub watch: Option<mpsc::Sender<Event>>,
    pub fleet: Arc<Fleet>,
    pub began: Instant,
    /// Cancelled once the run is over: nothing of it goes on past that, whatever it waits for.
    pub over: CancellationToken,
    pub post: mpsc::UnboundedSender<Msg<R::State>>,
}

impl<R: Rules> Cx<R> {
    pub fn name(&self, game: GameId) -> String {
        format!("game-{}", game.0)
    }

    pub fn point(&self, point: PointId) -> String {
        format!("point-{}", point.0)
    }

    pub fn tell(&self, event: Event) {
        let _ = self.watch.as_ref().map(|to| to.try_send(event));
    }

    /// Works for as long as the run plays.
    pub fn spawn(&self, work: impl Future<Output = ()> + Send + 'static) -> JoinHandle<()> {
        let over = self.over.clone();
        tokio::spawn(async move {
            over.run_until_cancelled(work).await;
        })
    }

    pub fn post(&self, msg: Msg<R::State>) {
        // A run that is over hears nothing.
        let _ = self.post.send(msg);
    }

    /// Asks the run, which answers at once, or never once it is over.
    pub async fn ask<T>(&self, msg: impl FnOnce(oneshot::Sender<T>) -> Msg<R::State>) -> Option<T> {
        let (reply, answer) = oneshot::channel();
        self.post(msg(reply));
        answer.await.ok()
    }
}

pub enum Msg<S> {
    Live {
        game: GameId,
    },
    /// The point it was to start from is gone.
    Unborn {
        game: GameId,
        why: String,
    },
    Asked {
        game: GameId,
        id: u64,
        reply: oneshot::Sender<bool>,
    },
    Turned {
        game: GameId,
        turned: Box<Turned<S>>,
        reply: oneshot::Sender<Decided<S>>,
    },
    Copied {
        game: GameId,
        call: u64,
        tool: String,
        copied: Copied,
    },
    Forked {
        game: GameId,
        forks: Result<Vec<Arc<Vm>>, String>,
    },
    Kept {
        point: PointId,
        memo: Option<Box<RawValue>>,
        kept: Result<Id, String>,
    },
    Saved {
        point: PointId,
        row: Box<RawValue>,
    },
    Ended {
        game: GameId,
    },
    /// Its process ended, and it did not play its end.
    Gone {
        game: GameId,
    },
    /// Its task panicked, and has let go of its VM.
    Broken {
        game: GameId,
    },
    Stop {
        by: String,
    },
}

/// What the run knows of a game beside its [`Line`].
pub(crate) struct Unit {
    pub name: String,
    pub kill: CancellationToken,
    pub seated: Arc<AtomicBool>,
    /// Told when it is adopted.
    pub adopted: Arc<Notify>,
    /// Set for a fork that is not adopted.
    pub fork: Option<Fork>,
    /// The call it plays.
    pub in_call: Option<u64>,
    /// How many calls were made of it.
    pub calls: u64,
    pub doing: Arc<Doing>,
    /// The last turn of its game, and when it came, or when it was made, came up or was adopted.
    pub turn: i64,
    pub moved: Instant,
    /// How many sets of copies it had asked for by then.
    pub sets: u64,
    /// The start of the standstill last told of.
    pub told: Option<Instant>,
    /// The forks being made of it.
    pub round: Option<Round>,
    /// The last call that forked it.
    pub forked: u64,
    /// How its end is told of when the engine ended it.
    put_out: Option<&'static str>,
}

impl Unit {
    /// Notes that it does not stand still.
    pub fn moves(&mut self) {
        (self.moved, self.sets) = (Instant::now(), self.doing.sets());
    }
}

/// A fork's play, which ends before its game does.
pub(crate) struct Fork {
    /// The turn it was made at, and the one it plays to.
    pub born: i64,
    pub cap: i64,
    pub until: Instant,
    /// How its play ended.
    pub over: Option<&'static str>,
}

/// Forks asked for and not yet made.
pub(crate) struct Round {
    pub plans: Vec<String>,
    pub call: u64,
}

/// What the run knows of a point beside the rules' [`Point`](nethack::rules::Point).
pub(crate) struct Spot {
    /// The call it was kept in.
    pub call: u64,
    pub snapshot: Option<Id>,
    pub released: Option<String>,
}

pub struct Run<R: Rules> {
    pub(crate) cx: Arc<Cx<R>>,
    pub(crate) log: Log,
    pub(crate) archive: Archive<R::State>,
    pub(crate) units: BTreeMap<GameId, Unit>,
    pub(crate) spots: BTreeMap<PointId, Spot>,
    /// The line's own game, the last it had if that ended.
    pub(crate) line: Option<GameId>,
    /// The line's last game, where it waits for a point to be kept with none to go on from.
    pub(crate) awaits: Option<GameId>,
    pub(crate) stopping: Option<String>,
}

impl<R: Rules> Run<R> {
    pub fn new(cx: Arc<Cx<R>>, log: Log) -> Self {
        Self {
            cx,
            log,
            archive: Archive {
                now: Duration::ZERO,
                dice: 0,
                seats: 1,
                games: BTreeMap::new(),
                points: BTreeMap::new(),
                start: None,
            },
            units: BTreeMap::new(),
            spots: BTreeMap::new(),
            line: None,
            awaits: None,
            stopping: None,
        }
    }

    /// Plays the run to its end, and says who stopped it.
    pub async fn play(mut self, mut inbox: mpsc::UnboundedReceiver<Msg<R::State>>) -> String {
        self.record_run("live");
        self.fresh(None, "");
        let mut tick = tokio::time::interval(Duration::from_secs(1));
        let mut late = None;
        while !self.is_over() {
            tokio::select! {
                Some(msg) = inbox.recv() => self.hear(msg),
                now = tick.tick() => self.tick(now),
            }
            if self.stopping.is_some() && *late.get_or_insert_with(|| Instant::now() + LAST) < Instant::now() {
                for game in self.units.keys().copied().collect::<Vec<_>>() {
                    tracing::error!(unit = self.cx.name(game), "a game did not end with its run");
                    self.ended(game);
                }
            }
        }
        self.cx.over.cancel();
        self.record_run("stopped");
        self.stopping.unwrap_or_default()
    }

    fn is_over(&self) -> bool {
        self.stopping.is_some() && self.units.is_empty()
    }

    fn hear(&mut self, msg: Msg<R::State>) {
        self.archive.now = self.cx.began.elapsed();
        self.archive.dice = rand::random();
        match msg {
            Msg::Live { game } => self.live(game),
            Msg::Unborn { game, why } => self.unborn(game, &why),
            Msg::Asked { game, id, reply } => {
                let _ = reply.send(self.asked(game, id));
            }
            Msg::Turned { game, turned, reply } => {
                if let Some(decided) = self.turned(game, *turned) {
                    let _ = reply.send(decided);
                }
            }
            Msg::Copied {
                game,
                call,
                tool,
                copied,
            } => {
                let mut row = json!(copied);
                row["call"] = call.into();
                row["op"] = tool.into();
                self.record(game, "copies", &row);
            }
            Msg::Forked { game, forks } => self.forked(game, forks),
            Msg::Kept { point, memo, kept } => self.kept(point, memo, kept),
            Msg::Saved { point, row } => {
                let kept = &self.archive.points[&point];
                let row = json!({"point": self.cx.point(point), "key": kept.key, "call": self.spots[&point].call, "data": row});
                self.record(kept.game, "save", &row);
            }
            Msg::Ended { game } => self.ended(game),
            Msg::Gone { game } => {
                let why = "something ended its process, as Linux does where memory runs out";
                self.end(game, "its process ended", why.into());
            }
            Msg::Broken { game } => {
                self.end(game, "failed", "the engine failed in it".into());
                self.ended(game);
            }
            Msg::Stop { by } => self.stop(by),
        }
    }

    // ---- the record ----

    pub(crate) fn record_run(&self, state: &str) {
        self.log
            .record("run", "", false, &json!({"state": state, "stoppedBy": self.stopping}));
    }

    pub(crate) fn record(&self, game: GameId, kind: &'static str, row: &impl Serialize) {
        let seated = self.archive.games[&game].seated;
        self.log.record(kind, &self.cx.name(game), seated, row);
    }

    /// Notes the game as it is now.
    pub(crate) fn record_unit(&self, game: GameId) {
        let (cx, line, unit) = (&self.cx, &self.archive.games[&game], &self.units[&game]);
        let mut row = json!({
            "state": match line.stage {
                Stage::Starting => "starting",
                Stage::Playing => "live",
                Stage::Ended => "ended",
            },
            "end": line.end.as_ref().map(|end| {
                let reason = outcome(end);
                json!({"outcome": unit.put_out.unwrap_or(&reason), "reason": reason, "died": matches!(end, End::Died(_))})
            }),
        });
        match &line.origin {
            Origin::Fresh { .. } => {}
            Origin::Restored { point, .. } => row["point"] = cx.point(*point).into(),
            Origin::Fork { of, call, .. } => {
                row["parent"] = cx.name(*of).into();
                row["call"] = (*call).into();
            }
        }
        if let Some(fork) = &unit.fork {
            row["born"] = fork.born.into();
            row["capTurn"] = fork.cap.into();
            row["play"] = fork.over.into();
        }
        if let Some(row) = row.as_object_mut() {
            row.retain(|_, value: &mut Value| !value.is_null());
        }
        self.record(game, "unit", &row);
    }

    // ---- a game's life ----

    /// Begins a new game of the line's own, in place of the last.
    pub(crate) fn seat(&mut self, why: &'static str, origin: Origin, state: R::State, vm: Boot) {
        let game = self.birth(true, origin, Arc::new(state), vm, None);
        self.take(game, why);
    }

    /// Makes a game the line's own, and ends the one that was.
    pub(crate) fn take(&mut self, game: GameId, why: &'static str) {
        if let Some(old) = self.line.replace(game) {
            if let Some(line) = self.archive.games.get_mut(&old) {
                line.successor = Some(game);
            }
            self.close(old, "replaced", why.into());
        }
        self.record(game, "seat", &json!({"why": why}));
    }

    pub(crate) fn birth(
        &mut self,
        seated: bool,
        origin: Origin,
        state: Arc<R::State>,
        vm: Boot,
        fork: Option<Fork>,
    ) -> GameId {
        let game = GameId(self.archive.games.last_key_value().map_or(1, |(last, _)| last.0 + 1));
        let progress = match &origin {
            Origin::Fork { of, .. } => self.archive.games[of].progress.clone(),
            _ => unread(),
        };
        let line = Line {
            seat: Seat(1),
            seated,
            origin,
            stage: Stage::Starting,
            over: false,
            successor: None,
            born: self.archive.now,
            ended: None,
            end: None,
            state: state.clone(),
            progress,
        };
        if let Origin::Restored { .. } = line.origin {
            self.cx.tell(Event::Restored);
        }
        self.archive.games.insert(game, line);
        let (adopted, kill) = (Arc::new(Notify::new()), CancellationToken::new());
        let seated = Arc::new(AtomicBool::new(seated));
        let doing = Arc::<Doing>::default();
        let unit = Unit {
            name: self.cx.name(game),
            kill: kill.clone(),
            seated: seated.clone(),
            adopted: adopted.clone(),
            fork,
            in_call: None,
            calls: 0,
            doing: doing.clone(),
            turn: 0,
            moved: Instant::now(),
            sets: 0,
            told: None,
            round: None,
            forked: 0,
            put_out: None,
        };
        self.units.insert(game, unit);
        self.record_unit(game);
        let birth = Birth {
            game,
            seated,
            state,
            vm,
            adopted,
            kill,
            doing,
        };
        let (cx, living) = (self.cx.clone(), tokio::spawn(unit::live(self.cx.clone(), birth)));
        tokio::spawn(async move {
            if living.await.is_err() {
                cx.post(Msg::Broken { game });
            }
        });
        game
    }

    fn live(&mut self, game: GameId) {
        let Some(unit) = self.units.get_mut(&game) else { return };
        unit.moves();
        if let Some(line) = self
            .archive
            .games
            .get_mut(&game)
            .filter(|line| line.stage == Stage::Starting)
        {
            line.stage = Stage::Playing;
            self.record_unit(game);
        }
    }

    /// Ends a game from outside, and has the line go on.
    pub(crate) fn end(&mut self, game: GameId, outcome: &'static str, why: String) {
        if self.close(game, outcome, why) {
            self.after(game);
        }
    }

    /// Ends a game from outside. False if it had ended.
    pub(crate) fn close(&mut self, game: GameId, outcome: &'static str, why: String) -> bool {
        let Some(unit) = self.units.get_mut(&game).filter(|unit| unit.put_out.is_none()) else {
            return false;
        };
        // Whatever it is doing is dropped.
        unit.kill.cancel();
        if self.archive.games[&game].stage == Stage::Ended {
            return false;
        }
        unit.put_out = Some(outcome);
        self.finish(game, End::Exited(why))
    }

    /// Marks a game ended. Its task lets go of it.
    pub(crate) fn finish(&mut self, game: GameId, end: End) -> bool {
        let Some(line) = self
            .archive
            .games
            .get_mut(&game)
            .filter(|line| line.stage != Stage::Ended)
        else {
            return false;
        };
        let how = if matches!(end, End::Died(_)) { "died" } else { "stopped" };
        line.stage = Stage::Ended;
        line.ended = Some(self.archive.now);
        line.end = Some(end);
        if let Some(unit) = self.units.get_mut(&game) {
            unit.in_call = None;
            unit.doing.over();
            if let Some(fork) = unit.fork.as_mut().filter(|fork| fork.over.is_none()) {
                fork.over = Some(how);
            }
        }
        self.cx.tell(Event::Ended { game: game.0 });
        self.record_unit(game);
        true
    }

    /// Nothing of a game is left but what is recorded of it.
    fn ended(&mut self, game: GameId) {
        self.units.remove(&game);
    }
}

/// How an end is told of.
pub(crate) fn outcome(end: &End) -> String {
    match end {
        End::Won(how) => format!("won: {how}"),
        End::Died(how) | End::Exited(how) => how.clone(),
        End::Restore(why) => format!("restore: {why}"),
    }
}

/// Where a game stands before its first turn.
fn unread() -> Progress {
    let none = || RawValue::from_string("null".into()).unwrap_or_default();
    Progress {
        turn: 0,
        rank: Vec::new(),
        safe: false,
        hp: 0,
        hp_max: 0,
        summary: String::new(),
        facts: none(),
        standing: none(),
    }
}
