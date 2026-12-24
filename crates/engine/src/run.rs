//! A run: every decision about its games, taken by one task that holds its state in memory. The games live in tasks of their own
//! ([`crate::unit`]), which send it messages. It never waits for anything but a message.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use nethack::rules::{Archive, End, GameId, Line, Origin, PointId, Progress, Rules, Seat, Stage};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::crew::Crew;
use crate::doing::Doing;
use crate::engine::{Phase, UNFIT};
use crate::feed::Position;
use crate::log::Log;
use crate::unit::{self, Birth, Boot, Decided, Turned};
use crate::vm::{Berth, Copied, Fleet, Homes, RENEW, Vm};
use crate::vms::{Id, Snapshot};
use crate::watch::{Event, Watch};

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
    pub watch: Watch,
    pub fleet: Arc<Fleet>,
    pub homes: Homes,
    /// How many VMs of the image could not be played, until one could: none from then on.
    pub unfit: Mutex<Option<u32>>,
    pub namespace: String,
    /// The run's id.
    pub run: String,
    pub began: Instant,
    /// Cancelled once the run is over: nothing of it goes on past that, whatever it waits for.
    pub over: CancellationToken,
    /// Cancelled once readers know of the run. It has no VM before that: one of a run nobody knows of is nobody's to delete.
    pub known: CancellationToken,
    pub post: mpsc::UnboundedSender<Msg<R::State>>,
}

impl<R: Rules> Cx<R> {
    pub fn name(&self, game: GameId) -> String {
        format!("{}-{}-{}", self.namespace, self.run, game.0)
    }

    pub fn point(&self, point: PointId) -> String {
        format!("{}-{}-point-{}", self.namespace, self.run, point.0)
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
    /// The app's own lines, from the run's first game.
    App {
        row: Box<RawValue>,
    },
    Live {
        game: GameId,
        vm: Id,
    },
    /// The point it was to start from is gone.
    Unborn {
        game: GameId,
        why: String,
    },
    /// Its VM was deleted, or failed for good.
    Lost {
        game: GameId,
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
    Read {
        game: GameId,
        rows: Vec<String>,
        at: Position,
    },
    Forked {
        game: GameId,
        at: Position,
        forks: Result<Vec<Arc<Vm>>, String>,
    },
    /// A seat that kept its hero stands in a VM of its own at the point they part at, where its own feed begins; none when it could
    /// not part.
    Parted {
        point: PointId,
        at: Position,
        seat: Seat,
        stands: Option<(Arc<Vm>, Position)>,
    },
    Kept {
        point: PointId,
        at: Position,
        memo: Option<Box<RawValue>>,
        kept: Result<Snapshot, String>,
    },
    Stored {
        point: PointId,
        stored: Result<(), String>,
    },
    Saved {
        point: PointId,
        row: Box<RawValue>,
    },
    Ended {
        game: GameId,
    },
    /// The image is one these rules cannot play, by two of its VMs and none that could.
    Unfit {
        why: String,
    },
    /// Its task panicked, and has let go of its VM.
    Broken {
        game: GameId,
    },
    Show {
        reply: oneshot::Sender<Value>,
    },
    Stop {
        by: String,
    },
}

/// What the run knows of a game beside its [`Line`].
pub(crate) struct Unit {
    pub name: String,
    /// Its number among its seat's games.
    pub number: u32,
    pub kill: CancellationToken,
    pub seated: Arc<AtomicBool>,
    /// Told when it takes its line's seat.
    pub adopted: Arc<Notify>,
    pub feed: Position,
    /// Empty until it is up.
    pub vm: Id,
    pub born_at: Timestamp,
    /// Set for a round's fork.
    pub fork: Option<Fork>,
    /// The call it plays.
    pub in_call: Option<u64>,
    /// How many calls were made of it.
    pub calls: u64,
    pub doing: Arc<Doing>,
    /// The seats that keep its hero with it.
    pub crew: Arc<Crew>,
    /// When its VM was asked for, or came up, or when it took a seat.
    pub since: Instant,
    /// The last turn of its game read, and when it came.
    pub turn: i64,
    pub moved: Instant,
    /// The start of the standstill last told of.
    pub told: Option<Instant>,
    /// The forks being made of it.
    pub round: Option<Round>,
    /// When a fork of it last never came up.
    pub barren: Option<Instant>,
    /// The last call that forked it.
    pub forked: u64,
    /// The row of its last standing event.
    pub standing: String,
    /// How its end is told of when the engine ended it.
    put_out: Option<&'static str>,
    /// Whether nothing is left of it.
    gone: bool,
}

/// A fork's play, which ends before its game does.
pub(crate) struct Fork {
    /// The last row of its line's feed before its own.
    pub from: u64,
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

/// What the run knows of a point beside the rules' [`Point`].
pub(crate) struct Spot {
    /// The call it was kept in.
    pub call: u64,
    pub feed: Position,
    pub snapshot: Option<Snapshot>,
    pub kept_at: Option<Timestamp>,
    pub released: Option<(String, Timestamp)>,
    /// How many runs its game had been asked for, while other seats kept its hero.
    pub runs: Option<u64>,
}

pub struct Run<R: Rules> {
    pub(crate) cx: Arc<Cx<R>>,
    pub(crate) log: Log,
    pub(crate) archive: Archive<R::State>,
    pub(crate) units: BTreeMap<GameId, Unit>,
    pub(crate) spots: BTreeMap<PointId, Spot>,
    /// Each seat's game, the last it had if that ended.
    pub(crate) seats: BTreeMap<Seat, GameId>,
    /// The levels each game's feed has named, from which row on.
    pub(crate) levels: BTreeMap<GameId, Vec<(u64, String)>>,
    pub(crate) berths: BTreeMap<Seat, Arc<Berth>>,
    numbers: BTreeMap<Seat, u32>,
    /// Whether the seats beside the first are to have its hero, and whether they were sent to it.
    pub(crate) together: bool,
    pub(crate) gathered: bool,
    /// The point they parted at, and those that have yet to say whether they stand there.
    pub(crate) parted: Option<PointId>,
    pub(crate) parting: BTreeSet<Seat>,
    pub(crate) app: bool,
    /// When its VMs' leases are renewed next.
    pub(crate) renew: Instant,
    /// How long its first rows took to be written.
    pub(crate) waited: Duration,
    /// The last game of each seat that waits for a point to be stored, with none to go on from.
    pub(crate) awaits: Vec<GameId>,
    started: Timestamp,
    pub(crate) stopping: Option<String>,
    pub(crate) phase: Arc<watch::Sender<Phase>>,
}

impl<R: Rules> Run<R> {
    pub fn new(cx: Arc<Cx<R>>, log: Log, phase: Arc<watch::Sender<Phase>>) -> Self {
        let (seats, together) = (cx.config.players.len() as u16, cx.config.together);
        let (copies, forks) = (cx.config.pools.seat.copies, cx.config.sets.at_once);
        let archive = Archive {
            now: Duration::ZERO,
            dice: 0,
            seats,
            games: BTreeMap::new(),
            points: BTreeMap::new(),
            start: None,
        };
        Self {
            cx,
            log,
            archive,
            units: BTreeMap::new(),
            spots: BTreeMap::new(),
            seats: BTreeMap::new(),
            levels: BTreeMap::new(),
            berths: (1..=seats).map(|n| (Seat(n), Berth::new(copies, forks))).collect(),
            numbers: BTreeMap::new(),
            together,
            gathered: false,
            parted: None,
            parting: BTreeSet::new(),
            app: false,
            renew: Instant::now() + RENEW,
            waited: Duration::ZERO,
            awaits: Vec::new(),
            started: Timestamp::now(),
            stopping: None,
            phase,
        }
    }

    /// Plays the run to its end, and says who stopped it.
    pub async fn play(mut self, mut inbox: mpsc::UnboundedReceiver<Msg<R::State>>) -> String {
        self.record_owner("live");
        self.record_run("live");
        self.fresh(Seat(1), None, "");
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
        self.record_owner("stopped");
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
            Msg::App { row } => {
                if !std::mem::replace(&mut self.app, true) {
                    self.log.record("app", 0, "", &row);
                }
            }
            Msg::Live { game, vm } => self.live(game, vm),
            Msg::Unborn { game, why } => self.unborn(game, why),
            Msg::Lost { game } => {
                // One that has ended lets go by itself.
                if self.archive.games[&game].stage != Stage::Ended {
                    self.end(game, "lost", "its VM was lost".into());
                }
            }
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
            Msg::Read { game, rows, at } => {
                if let Some(unit) = self.units.get_mut(&game) {
                    if let Some(turn) = rows.last().and_then(|row| turn(row)).filter(|turn| *turn != unit.turn) {
                        (unit.turn, unit.moved) = (turn, Instant::now());
                    }
                    let first = at.n + 1 - rows.len() as u64;
                    let named = (first..).zip(&rows).filter_map(|(n, row)| Some((n, level(row)?)));
                    self.levels.entry(game).or_default().extend(named);
                    self.log.feed(&unit.name, first, rows);
                    unit.feed = at;
                }
            }
            Msg::Forked { game, at, forks } => self.forked(game, at, forks),
            Msg::Parted {
                point,
                at,
                seat,
                stands,
            } => self.parted(point, at, seat, stands),
            Msg::Kept { point, at, memo, kept } => self.kept(point, at, memo, kept),
            Msg::Stored { point, stored } => self.stored(point, stored),
            Msg::Saved { point, row } => {
                let kept = &self.archive.points[&point];
                let row = json!({"point": self.cx.point(point), "unit": self.cx.name(kept.game), "key": kept.key,
                    "call": self.spots[&point].call, "data": row});
                self.record(kept.game, "save", &row);
            }
            Msg::Ended { game } => self.ended(game),
            Msg::Unfit { why } => {
                tracing::error!(
                    run = self.cx.run,
                    image = self.cx.fleet.image.snapshot,
                    why,
                    "the game image cannot be played: no race starts by itself until somebody starts one"
                );
                self.stop(UNFIT.into());
            }
            Msg::Broken { game } => {
                self.end(game, "failed", "the engine failed in it".into());
                self.ended(game);
            }
            Msg::Show { reply } => {
                let _ = reply.send(self.show());
            }
            Msg::Stop { by } => self.stop(by),
        }
    }

    // ---- what readers are told ----

    pub(crate) fn record_owner(&mut self, state: &str) {
        let cx = &self.cx;
        let row = json!({"key": cx.run, "kind": "run", "app": cx.config.app, "state": state,
            "labels": {"app": cx.config.app, "namespace": cx.namespace}, "stopReason": self.stopping, "createdAt": self.started});
        self.log.record("owner", 0, "", &full(row));
    }

    pub(crate) fn record_run(&mut self, state: &str) {
        let config = &self.cx.config;
        let row = json!({"app": config.app, "config": config.public(), "players": config.players, "state": state,
            "stoppedBy": self.stopping, "startedAt": self.started, "deadline": self.started + config.deadline});
        self.log.record("run", 0, "", &full(row));
    }

    /// An event of a game, under the seat it holds.
    pub(crate) fn record(&mut self, game: GameId, kind: &'static str, row: &impl Serialize) {
        let line = &self.archive.games[&game];
        let seat = if line.seated { line.seat.0 } else { 0 };
        self.log.record(kind, seat, &self.cx.name(game), row);
    }

    pub(crate) fn record_unit(&mut self, game: GameId) {
        let row = self.unit_row(game);
        self.record(game, "unit", &row);
    }

    /// The game as it is now.
    pub(crate) fn unit_row(&self, game: GameId) -> Value {
        let (cx, line, unit) = (&self.cx, &self.archive.games[&game], &self.units[&game]);
        let mut row = json!({
            "state": match line.stage {
                Stage::Starting => "starting",
                Stage::Playing => "live",
                Stage::Ended if unit.gone => "ended",
                Stage::Ended => "ending",
            },
            "seat": line.seated.then_some(line.seat.0),
            "successor": line.successor.map(|game| cx.name(game)),
            "vms": (!unit.vm.is_empty()).then(|| json!({"game": unit.vm})),
            "end": line.end.as_ref().map(|end| {
                let reason = outcome(end);
                let died = line.seated && matches!(end, End::Died(_));
                json!({"outcome": unit.put_out.unwrap_or(&reason), "reason": reason, "died": died})
            }),
        });
        match &line.origin {
            Origin::Fresh { .. } => row["origin"] = "image".into(),
            Origin::Restored { point, .. } => {
                let source = cx.name(self.archive.points[point].game);
                row["origin"] = "point".into();
                row["point"] = cx.point(*point).into();
                row["from"] = json!({"unit": source, "n": self.spots[point].feed.n});
                row["parent"] = source.into();
            }
            Origin::Fork { of, call, .. } => {
                row["origin"] = "fork".into();
                row["parent"] = cx.name(*of).into();
                row["call"] = (*call).into();
            }
        }
        if let Some(fork) = &unit.fork {
            row["from"] = json!({"unit": row["parent"], "n": fork.from});
            row["born"] = fork.born.into();
            row["capTurn"] = fork.cap.into();
            if let Some(how) = fork.over {
                let finished = how == "capped";
                row["play"] = if finished { "finished" } else { how }.into();
                if finished {
                    row["finish"] = json!({"how": how});
                }
            }
        }
        full(row)
    }

    // ---- a game's life ----

    /// Puts a new game in a seat, in place of the one there.
    pub(crate) fn seat(&mut self, seat: Seat, why: &'static str, origin: Origin, state: R::State, vm: Boot) {
        let feed = match &origin {
            Origin::Restored { point, .. } => self.spots[point].feed,
            _ => Position::default(),
        };
        let game = self.birth(seat, true, origin, Arc::new(state), feed, vm, None);
        self.take(seat, game, why);
    }

    /// Gives a seat to a game, and ends the one that held it.
    pub(crate) fn take(&mut self, seat: Seat, game: GameId, why: &'static str) {
        let vm = self.units.get(&game).map(|unit| &unit.vm).filter(|vm| !vm.is_empty());
        // A fork takes a seat by its win too, and has no home then: one seat kept off the hosts of five such for good.
        let over = self.archive.games[&game].stage == Stage::Ended;
        match vm {
            Some(vm) if !over => self.cx.homes.takes(seat.0, vm),
            // What the seat had before is let go of, by a game or by a VM that was to keep a hero.
            _ => self.cx.homes.ends(seat.0),
        }
        if let Some(old) = self.seats.insert(seat, game) {
            if let Some(line) = self.archive.games.get_mut(&old) {
                line.successor = Some(game);
            }
            self.close(old, "replaced", why.into());
        }
        let row = json!({"n": seat.0, "unit": self.cx.name(game), "why": why});
        self.record(game, "seat", &row);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn birth(
        &mut self,
        seat: Seat,
        seated: bool,
        origin: Origin,
        state: Arc<R::State>,
        feed: Position,
        vm: Boot,
        fork: Option<Fork>,
    ) -> GameId {
        let game = GameId(self.archive.games.last_key_value().map_or(1, |(last, _)| last.0 + 1));
        let number = self.numbers.entry(seat).or_default();
        *number += 1;
        let progress = match &origin {
            Origin::Fork { of, .. } => self.archive.games[of].progress.clone(),
            _ => unread(),
        };
        let line = Line {
            seat,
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
        let (of, why) = match &line.origin {
            Origin::Fresh { .. } => (None, None),
            Origin::Restored { point, .. } => (Some(self.archive.points[point].game.0), None),
            Origin::Fork { of, plan, .. } => (Some(of.0), Some(plan.clone())),
        };
        self.cx.watch.tell(|at| Event::Born {
            at,
            game: game.0,
            seat: seat.0,
            of,
            why,
        });
        if let Origin::Restored { point, .. } = line.origin {
            self.cx.watch.tell(|at| Event::Restored {
                at,
                game: game.0,
                point: point.0,
            });
        }
        self.archive.games.insert(game, line);
        let adopted = Arc::new(Notify::new());
        let kill = CancellationToken::new();
        let seated = Arc::new(AtomicBool::new(seated));
        let doing = Arc::new(Doing::new(self.cx.watch.tries(game.0)));
        // Only the run's first game has seats that wait for one.
        let crew = Crew::new(self.together && game == GameId(1));
        let unit = Unit {
            name: self.cx.name(game),
            number: *number,
            kill: kill.clone(),
            seated: seated.clone(),
            adopted: adopted.clone(),
            feed,
            vm: match &vm {
                Boot::Ready(vm) => vm.id.clone(),
                _ => Id::new(),
            },
            born_at: Timestamp::now(),
            fork,
            in_call: None,
            calls: 0,
            doing: doing.clone(),
            crew: crew.clone(),
            since: Instant::now(),
            turn: 0,
            moved: Instant::now(),
            told: None,
            barren: None,
            round: None,
            forked: 0,
            standing: String::new(),
            put_out: None,
            gone: false,
        };
        self.units.insert(game, unit);
        self.record_unit(game);
        let berth = self.berths[&seat].clone();
        let birth = Birth {
            game,
            seat,
            seated,
            berth,
            state,
            feed,
            vm,
            adopted,
            kill,
            doing,
            crew,
        };
        let (cx, living) = (self.cx.clone(), tokio::spawn(unit::live(self.cx.clone(), birth)));
        tokio::spawn(async move {
            if living.await.is_err() {
                cx.post(Msg::Broken { game });
            }
        });
        game
    }

    fn live(&mut self, game: GameId, vm: Id) {
        let Some(unit) = self.units.get_mut(&game) else { return };
        unit.vm = vm;
        (unit.since, unit.moved) = (Instant::now(), Instant::now());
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

    /// Ends a game from outside, and has its seat go on.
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
        let (won, why) = (matches!(end, End::Won(_)), outcome(&end));
        line.end = Some(end);
        // Whoever kept its hero goes on without it, and has as long to find a point as at a run's start.
        if self.together && game == GameId(1) {
            (self.together, self.waited) = (false, self.archive.now);
        }
        if self.seats.get(&line.seat) == Some(&game) {
            self.cx.homes.ends(line.seat.0);
        }
        if let Some(unit) = self.units.get_mut(&game) {
            unit.in_call = None;
            unit.doing.over();
            if game == GameId(1) {
                self.parting.clear();
            }
            for mate in unit.crew.part().0.into_values() {
                self.cx.homes.leave(&mate.vm.id);
            }
            if let Some(fork) = unit.fork.as_mut().filter(|fork| fork.over.is_none()) {
                fork.over = Some(how);
            }
        }
        if won {
            let how = why.clone();
            self.cx.watch.tell(|at| Event::Won { at, game: game.0, how });
        }
        self.cx.watch.tell(|at| Event::Ended { at, game: game.0, why });
        self.record_unit(game);
        true
    }

    /// Nothing of a game is left but what is recorded of it.
    fn ended(&mut self, game: GameId) {
        let Some(unit) = self.units.get_mut(&game) else { return };
        unit.gone = true;
        self.record_unit(game);
        self.units.remove(&game);
    }
}

/// How an end is told of. Readers know a win by its first word.
pub(crate) fn outcome(end: &End) -> String {
    match end {
        End::Won(how) => format!("won: {how}"),
        End::Died(how) | End::Exited(how) => how.clone(),
        End::Restore(why) => format!("restore: {why}"),
    }
}

/// The game's turn in a row of its feed.
fn turn(row: &str) -> Option<i64> {
    #[derive(Deserialize)]
    struct Row {
        t: i64,
    }
    serde_json::from_str::<Row>(row).ok().map(|row| row.t)
}

/// The id of the level that a feed row stands on, as readers know it, from a row that tells all of the game.
fn level(row: &str) -> Option<String> {
    #[derive(Deserialize)]
    struct Row {
        level: Level,
    }
    #[derive(Deserialize)]
    struct Level {
        root: String,
        dn: i64,
        dl: i64,
        layout: String,
        fp: String,
    }
    if !row.starts_with(r#"{"k":"kf""#) {
        return None;
    }
    let Level {
        root,
        dn,
        dl,
        layout,
        fp,
    } = serde_json::from_str::<Row>(row).ok()?.level;
    Some(format!("{root}/{dn}:{dl}/{layout}/{fp}"))
}

/// A row without the members that say nothing.
fn full(mut row: Value) -> Value {
    if let Some(row) = row.as_object_mut() {
        row.retain(|_, value| !value.is_null());
    }
    row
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
