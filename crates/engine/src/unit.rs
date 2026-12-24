//! One game's life: its VM made, its calls played, and the VM let go. It decides nothing: it asks the run, and carries out what
//! the run answers.

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, SystemTime};

use futures::FutureExt;
use futures::future::BoxFuture;
use nethack::machine::Clock;
use nethack::rules::{Ask, End, Game, GameId, Next, PointId, Rules, Seat, Stuck, Turn};
use serde_json::value::{RawValue, to_raw_value};
use tokio::sync::{Notify, oneshot};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::{CancellationToken, DropGuard};
use tokio_util::task::AbortOnDropHandle;

use crate::crew::{Crew, Mates};
use crate::doing::Doing;
use crate::feed::{Feed, Position};
use crate::run::{Cx, Msg};
use crate::vm::{Berth, Handle, Part, Vm, copied, own};
use crate::vms::{Id, NewSnapshot, NewVm, Snapshot, VmError};

/// The most turns one call plays.
const TURNS: usize = 50;
/// How long a game waits after a call that played nothing.
const PAUSE: Duration = Duration::from_millis(200);
/// How often a game's feed is read while it is played.
const READ: Duration = Duration::from_secs(1);
/// How many segments of the feed of a game that is over are looked for at once: a win writes some 30 in its last seconds.
const WHOLE: usize = 32;
/// How long a game whose VM is lost may still take to say what its last answer brought.
const SETTLED: Duration = Duration::from_secs(1);
/// How long a game waits, once it is to play on, for its forks to be made, and for its point to be kept. Whatever is not done
/// by then is dropped: made later, it would be of a later game.
const FORK_WAIT: Duration = Duration::from_millis(1500);
const KEEP_WAIT: Duration = Duration::from_secs(5);
/// How long a seat that kept a hero may take to part from it. One that is not there by then restores the point.
const PART: Duration = Duration::from_secs(5);
/// How long the VM of a hero that other seats keep may take over all that once it is to play on: longer than [`KEEP_WAIT`].
const HANGS: Duration = Duration::from_secs(8);
/// How many VMs of a seat's are given up in a row for having gone to another seat's host. Of five seats whose VMs all went to one,
/// one stays and is kept off from then on, so that the last has a host of its own at the fifth.
const TURNED: usize = 4;
/// How long a fork's VM may take to come up. It was made before its VM did, and holds a place meanwhile.
const UP: Duration = Duration::from_secs(10);
/// How long an ending game's last commands may take.
const LAST: Duration = Duration::from_secs(30);

/// What a new game starts from.
pub struct Birth<S> {
    pub game: GameId,
    pub seat: Seat,
    /// Whether it holds its seat, which an adopted fork comes to.
    pub seated: Arc<AtomicBool>,
    pub berth: Arc<Berth>,
    pub state: Arc<S>,
    pub feed: Position,
    pub vm: Boot,
    /// Told when it takes its line's seat.
    pub adopted: Arc<Notify>,
    /// Ends it from outside, whatever it is doing.
    pub kill: CancellationToken,
    pub doing: Arc<Doing>,
    pub crew: Arc<Crew>,
}

pub enum Boot {
    /// From the image. The run's first game says what the app is as well.
    Image {
        app: bool,
    },
    Point(Id),
    Ready(Arc<Vm>),
}

/// What the run made of a turn.
pub struct Decided<S> {
    pub state: Arc<S>,
    /// Whether the game goes on.
    pub on: bool,
    /// Whether it ended.
    pub over: bool,
    /// How many forks to make of it as it stands.
    pub fork: usize,
    pub keep: Option<PointId>,
    /// The seats that kept its hero, which part at that point, and the runs they are to stand after.
    pub parting: Option<(Mates, u64)>,
}

struct Wall(Instant);

impl Clock for Wall {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }
    fn sleep(&self, d: Duration) -> BoxFuture<'static, ()> {
        sleep(d).boxed()
    }
}

pub fn clock(began: Instant) -> Arc<dyn Clock> {
    Arc::new(Wall(began))
}

/// Lives one game, from its birth until nothing of it is left.
pub async fn live<R: Rules>(cx: Arc<Cx<R>>, birth: Birth<R::State>) {
    let (game, name, kill) = (birth.game, cx.name(birth.game), birth.kill.clone());
    let (feed, doing) = (Arc::new(Feed::new(birth.feed)), birth.doing.clone());
    let mut vm = None;
    tokio::select! {
        () = kill.cancelled() => {}
        () = play(&cx, birth, &feed, &mut vm) => {}
    }
    let body = async {
        let Some(vm) = vm.take() else { return };
        let read = async |at: &mut Position, ahead| {
            // Nobody reads the rest after this, so a trip that is lost or refused is made again.
            while let Err(VmError::Unknown(_) | VmError::Short(_)) = at
                .read(&vm, ahead, |rows, at| cx.post(Msg::Read { game, rows, at }))
                .await
            {
                sleep(READ).await;
            }
        };
        let stop = async {
            {
                // What is being made of the game is made first, and nothing after: a point was once kept of one that was stopped.
                let mut at = feed.lock().await;
                vm.over.store(true, Ordering::Relaxed);
                // A game that is over may take seconds to stop, and in one race readers waited 4 s for the first win's last rows.
                // One that still plays what it was asked is never read to its end.
                if !doing.is_asked() {
                    read(&mut at, WHOLE).await;
                }
            }
            if !vm.gone.is_cancelled()
                && let Err(e) = vm.exec(&cx.fleet.image.stop).await
            {
                tracing::warn!(unit = name, error = %e, "a game was not stopped before its VM is deleted");
            }
            read(&mut *feed.lock().await, 1).await;
        };
        let _ = timeout(LAST, stop).await;
    };
    body.await;
    cx.post(Msg::Ended { game });
}

async fn play<R: Rules>(cx: &Arc<Cx<R>>, birth: Birth<R::State>, feed: &Arc<Feed>, vm: &mut Option<Arc<Vm>>) {
    let Birth {
        game,
        seat,
        seated,
        berth,
        state,
        vm: from,
        adopted,
        doing,
        crew,
        ..
    } = birth;
    let vm = vm.insert(boot(cx, game, seat, &berth, from).await).clone();
    cx.post(Msg::Live {
        game,
        vm: vm.id.clone(),
    });
    // The rules may wait for copies of a game whose VM is lost: two such games stood still for a minute.
    let (gone, lost) = (vm.gone.clone(), cx.clone());
    let _lost = AbortOnDropHandle::new(tokio::spawn(async move {
        gone.cancelled().await;
        // A turn that was already answered comes first: it may have won.
        sleep(SETTLED).await;
        lost.post(Msg::Lost { game });
    }));
    let mut unit = Unit {
        cx: cx.clone(),
        game,
        name: cx.name(game),
        seat,
        seated,
        vm,
        state,
        feed: feed.clone(),
        doing,
        crew,
        reads: JoinSet::new(),
        held: None,
        over: false,
    };
    // Readers see a fork or a restore from its first frame, not from its first call.
    unit.read();
    unit.alone(&adopted).await;
}

/// A game's VM, ready to play. It tries for as long as it is let: whoever wants the seat back ends the game.
async fn boot<R: Rules>(cx: &Arc<Cx<R>>, game: GameId, seat: Seat, berth: &Arc<Berth>, from: Boot) -> Arc<Vm> {
    let mut wait = Duration::from_millis(250);
    loop {
        let made = match &from {
            Boot::Ready(vm) => {
                let Err(why) = up(vm).await else { return vm.clone() };
                tracing::error!(unit = cx.name(game), vm = vm.id, why, "a fork's VM never came up");
                cx.post(Msg::Unborn { game, why });
                // Until it is ended for it.
                std::future::pending().await
            }
            Boot::Image { app } => image(cx, game, seat, berth, *app).await,
            Boot::Point(snapshot) => restore(cx, seat, berth, snapshot).await,
        };
        match made {
            Ok(vm) => return vm,
            Err(e) => {
                tracing::error!(unit = cx.name(game), error = %e, "a game's VM did not come up; making another");
                if let (Boot::Point(_), VmError::Gone(why)) = (&from, e) {
                    cx.post(Msg::Unborn { game, why });
                }
            }
        }
        sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(10));
    }
}

/// Waits for a VM that is made to run.
async fn up(vm: &Vm) -> Result<(), String> {
    let runs = async {
        loop {
            match vm.exec(&["true".into()]).await {
                Ok(_) => return Ok(()),
                Err(VmError::Unknown(_)) => sleep(Duration::from_millis(250)).await,
                Err(e) => return Err(format!("{} never came up: {e}", vm.id)),
            }
        }
    };
    let late = |_| Err(format!("{} did not come up within {} s", vm.id, UP.as_secs()));
    timeout(UP, runs).await.unwrap_or_else(late)
}

async fn image<R: Rules>(
    cx: &Cx<R>,
    game: GameId,
    seat: Seat,
    berth: &Arc<Berth>,
    app: bool,
) -> Result<Arc<Vm>, VmError> {
    let image = &cx.fleet.image;
    let vm = create(cx, seat, berth, &image.snapshot).await?;
    let begun = async {
        if app {
            let out = vm.exec(&image.app).await?;
            let row = cx.opinion("app", Some(game), |rules| rules.app(&out.into()));
            let row = row.unwrap_or_else(|| Err("the rule panicked".into()));
            let row = row.map_err(|why| VmError::Refused(format!("the app's own lines: {why}")))?;
            cx.post(Msg::App { row });
        }
        begin(cx, game, &vm).await
    };
    let begun = begun.await;
    judge(cx, &begun);
    if let Err(e) = &begun {
        let why = format!("the VM of the last one failed as its game began: {e}");
        tracing::warn!(seat = seat.0, why, "another first dungeon is begun");
    }
    begun.map(|()| vm)
}

/// Starts a new game in its VM, and with it a dungeon.
async fn begin<R: Rules>(cx: &Cx<R>, game: GameId, vm: &Vm) -> Result<(), VmError> {
    let image = &cx.fleet.image;
    let started = vm.exec(&image.start).await?;
    if started.code != 0 {
        let why = String::from_utf8_lossy(&started.stderr).into_owned();
        return Err(VmError::Refused(format!(
            "{} did not start: {} {why}",
            cx.name(game),
            started.code
        )));
    }
    let first = view(vm).await?;
    *vm.opening.lock().unwrap_or_else(|e| e.into_inner()) = first;
    Ok(())
}

/// Where the first two VMs of a run say that their image is another than these rules play, the run stops. One that is slow or sick
/// says nothing of the image.
fn judge<R: Rules>(cx: &Cx<R>, begun: &Result<(), VmError>) {
    let mut unfit = cx.unfit.lock().unwrap_or_else(PoisonError::into_inner);
    match begun {
        Ok(()) => *unfit = None,
        Err(VmError::Declined(why)) => {
            if let Some(vms) = &mut *unfit {
                *vms += 1;
                if *vms == 2 {
                    cx.post(Msg::Unfit { why: why.clone() });
                }
            }
        }
        Err(_) => {}
    }
}

/// A new game's first rows of the player's view.
async fn view(vm: &Vm) -> Result<Vec<u8>, VmError> {
    let mut rows = vm.view().await?;
    // It answers without the view when its game shows none for 5 s.
    if rows.is_empty() {
        rows = vm.view().await?;
    }
    let none = || VmError::Refused("its game tells no player's view".into());
    (!rows.is_empty()).then_some(rows).ok_or_else(none)
}

/// A VM that stands where a snapshot was taken.
pub async fn restore<R: Rules>(cx: &Cx<R>, seat: Seat, berth: &Arc<Berth>, snapshot: &str) -> Result<Arc<Vm>, VmError> {
    let vm = create(cx, seat, berth, snapshot).await?;
    let tended = vm.exec(&cx.fleet.image.after_fork).await;
    tended.inspect_err(|_| cx.homes.leave(&vm.id))?;
    Ok(vm)
}

async fn create<R: Rules>(cx: &Cx<R>, seat: Seat, berth: &Arc<Berth>, snapshot: &str) -> Result<Arc<Vm>, VmError> {
    cx.known.cancelled().await;
    let (mut gone, mut anywhere, mut turned) = (Vec::new(), false, 0);
    loop {
        // In one race two seats shared a host for 30 s, and their forks took four times as long.
        let mut avoid = if anywhere { Vec::new() } else { cx.homes.others(seat.0) };
        avoid.retain(|vm| !gone.contains(vm));
        // An id is spent once its request fails: under one that had, a seat once got no VM for four hours.
        let (fleet, berth, request) = (cx.fleet.clone(), berth.clone(), cx.fleet.request("vm"));
        let labels = fleet.labels([("vm", "game".into()), ("request", request.clone())]);
        let vm = NewVm {
            request,
            snapshot: snapshot.to_owned(),
            labels: labels.clone(),
            expires: fleet.lease(),
            avoid: avoid.clone(),
        };
        let made = own(async move {
            let (id, host) = fleet.vms.create(vm).await.inspect_err(|e| fleet.doubt(e, labels))?;
            Ok((Vm::new(fleet, berth, id), host))
        });
        let up = match made.await {
            Ok((vm, host)) => {
                if host.is_empty() {
                    tracing::warn!(
                        vm = vm.id,
                        seat = seat.0,
                        "the service does not say where a seat's VM went"
                    );
                }
                // A service may spread VMs that are asked for at the same moment, but does not promise to. Of two on one host the
                // later goes elsewhere, now that it knows of the other. Not for ever: a shared host is slow, and a seat with no VM
                // stalls.
                if !cx.homes.moves(seat.0, &vm.id, host, anywhere || turned == TURNED) {
                    turned += 1;
                    tracing::warn!(vm = vm.id, seat = seat.0, "a seat's VM went to another seat's host");
                    continue;
                }
                // One that never came up is nobody's home: its host was taken for another seat's.
                let up = vm.exec(&["true".into()]).await;
                up.inspect_err(|_| cx.homes.leave(&vm.id)).map(|_| vm)
            }
            Err(e) => Err(e),
        };
        match up {
            Ok(vm) => return Ok(vm),
            // The service names the VM that is not there to be kept off any more.
            Err(VmError::Refused(why)) if avoid.iter().any(|vm| why.contains(&**vm)) => {
                let lost = avoid.into_iter().filter(|vm| why.contains(&**vm));
                gone.extend(lost.inspect(|vm| cx.homes.leave(vm)));
            }
            // The other seats hold every host: anywhere will do.
            Err(VmError::Short(why)) if !avoid.is_empty() && !why.starts_with("quota_exceeded") => {
                tracing::warn!(why, seat = seat.0, "a seat's VM finds no host of its own");
                anywhere = true;
            }
            Err(e) => return Err(e),
        }
    }
}

struct Unit<R: Rules> {
    cx: Arc<Cx<R>>,
    game: GameId,
    name: String,
    seat: Seat,
    seated: Arc<AtomicBool>,
    vm: Arc<Vm>,
    state: Arc<R::State>,
    feed: Arc<Feed>,
    doing: Arc<Doing>,
    crew: Arc<Crew>,
    /// What reads its feed as it plays. It ends with the unit, and so never holds up the read of a finished game's rest.
    reads: JoinSet<()>,
    held: Option<Held>,
    over: bool,
}

/// What is being made of a game that stands still. It must be done before the game plays on.
struct Held {
    /// Dropped, it says that the game is to play on, or is over.
    hurry: DropGuard,
    done: JoinHandle<()>,
    /// Whether other seats kept its hero then, and go on from its points at once if its VM hangs.
    kept: bool,
}

impl<R: Rules> Unit<R> {
    /// Plays the game by the rules until it is over.
    async fn alone(&mut self, adopted: &Notify) {
        let mut id = 0;
        let mut ask = self.cx.rules.lead();
        loop {
            id += 1;
            let ended = self.answer(id, ask).await;
            if self.over {
                return;
            }
            if ended.refused {
                // Its play as a fork is over. It hears when it is adopted, and then plays on.
                adopted.notified().await;
                ask = self.cx.rules.lead();
                continue;
            }
            ask = match ended.next {
                Some(Next::Play(next) | Next::Likely(next) | Next::Stuck(next, _)) => next,
                None => self.cx.rules.lead(),
            };
            if ended.idle {
                sleep(PAUSE).await;
            }
        }
    }

    /// Plays a call, turn after turn.
    async fn answer(&mut self, id: u64, mut ask: Ask) -> Ended {
        let game = self.game;
        let admitted = self.cx.ask(|reply| Msg::Asked { game, id, reply }).await;
        if admitted == Some(false) {
            self.doing.rests();
            return Ended {
                next: None,
                refused: true,
                idle: true,
            };
        }
        let _reading = self.reading();
        for nth in 1.. {
            self.let_go().await;
            let mut turn = self.turn(id, &ask).await;
            let next = turn.next.take();
            let plain = matches!(next, Some(Next::Play(_)));
            let more = plain && nth < TURNS;
            let idle = turn.progress.is_none();
            let turned = Turned {
                id,
                nth,
                more,
                plain,
                stuck: match &next {
                    Some(Next::Stuck(_, stuck)) => Some(stuck.clone()),
                    _ => None,
                },
                gone: self.vm.gone.is_cancelled(),
                turn,
            };
            let decided = self
                .cx
                .ask(|reply| Msg::Turned {
                    game,
                    turned: Box::new(turned),
                    reply,
                })
                .await;
            // The run is over, and this game with it.
            let Some(decided) = decided else {
                std::future::pending().await
            };
            self.state = decided.state;
            self.over = decided.over;
            let on = more && decided.on;
            if decided.fork > 0 || decided.keep.is_some() {
                self.hold(decided.fork, decided.keep, decided.parting);
            } else if !on {
                self.read();
            }
            match next {
                Some(Next::Play(next)) if on => ask = next,
                next => {
                    return Ended {
                        next,
                        refused: false,
                        idle,
                    };
                }
            }
        }
        unreachable!("a call ends")
    }

    async fn turn(&self, id: u64, ask: &Ask) -> Turn<R::State> {
        let played = AssertUnwindSafe(self.cx.rules.play(self.found(id, &ask.tool), ask.clone(), None));
        played.catch_unwind().await.unwrap_or_else(|_| {
            // What was played is lost with its state, so the game cannot go on.
            tracing::error!(
                unit = self.name,
                call = id,
                tool = ask.tool,
                "the rules panicked in a call"
            );
            Turn {
                state: (*self.state).clone(),
                text: "the call failed, and this game with it".into(),
                progress: None,
                picks: Vec::new(),
                end: Some(End::Exited(format!("the rules panicked in {}", ask.tool))),
                keep: None,
                fork: Vec::new(),
                next: None,
            }
        })
    }

    /// The game as a call finds it.
    fn found(&self, call: u64, tool: &str) -> Game<R::State> {
        let (cx, game, tool) = (self.cx.clone(), self.game, tool.to_owned());
        let tell = Arc::new(move |copied| {
            cx.post(Msg::Copied {
                game,
                call,
                tool: tool.clone(),
                copied,
            })
        });
        let seated = self.seated.load(Ordering::Relaxed);
        Game {
            machine: Arc::new(Handle {
                vm: self.vm.clone(),
                seated: self.seated.clone(),
                part: Part::Own {
                    tell,
                    doing: self.doing.clone(),
                    crew: self.crew.clone(),
                },
                tried: None,
            }),
            clock: clock(self.cx.began),
            state: (*self.state).clone(),
            seat: self.seat,
            seated,
            call,
        }
    }

    /// Has the feed read as far as it goes now, whether or not the game plays on.
    fn read(&mut self) {
        let (cx, game, vm, feed) = (self.cx.clone(), self.game, self.vm.clone(), self.feed.clone());
        while self.reads.try_join_next().is_some() {}
        self.reads.spawn(async move { read_on(&cx, game, &vm, &feed).await });
    }

    /// Has the feed read about once a second until the guard is dropped, however long a turn of the rules takes.
    fn reading(&mut self) -> DropGuard {
        let over = CancellationToken::new();
        let (until, vm, feed) = (over.clone(), self.vm.clone(), self.feed.clone());
        let (cx, game) = (self.cx.clone(), self.game);
        while self.reads.try_join_next().is_some() {}
        self.reads.spawn(async move {
            while until.run_until_cancelled(sleep(READ)).await.is_some() {
                read_on(&cx, game, &vm, &feed).await;
            }
        });
        over.drop_guard()
    }

    /// Reads the feed of the game as it stands, and makes its forks and its point.
    fn hold(&mut self, fork: usize, keep: Option<PointId>, parting: Option<(Mates, u64)>) {
        let hurry = CancellationToken::new();
        let still = Still {
            cx: self.cx.clone(),
            game: self.game,
            vm: self.vm.clone(),
            feed: self.feed.clone(),
            state: self.state.clone(),
            hurry: hurry.clone(),
        };
        self.held = Some(Held {
            hurry: hurry.drop_guard(),
            kept: parting.is_some() || self.crew.runs().is_some(),
            done: self.cx.spawn(still.make(fork, keep, parting)),
        });
    }

    /// Waits until the game may play on.
    async fn let_go(&mut self) {
        let Some(Held { hurry, done, kept }) = self.held.take() else {
            return;
        };
        drop(hurry);
        let hangs = if kept { HANGS } else { Duration::MAX };
        if timeout(hangs, done).await.is_err() {
            tracing::warn!(
                unit = self.name,
                "its VM hangs as its point is kept, and other seats go on without it"
            );
            self.vm.gone.cancel();
            // The run ends it for that.
            std::future::pending().await
        }
    }
}

/// Reads a feed on, and deletes what has been read of it.
async fn read_on<R: Rules>(cx: &Cx<R>, game: GameId, vm: &Vm, feed: &Feed) {
    let (from, at) = {
        let mut at = feed.lock().await;
        let from = *at;
        // The next read goes on from where this one failed.
        let _ = at.read(vm, 1, |rows, at| cx.post(Msg::Read { game, rows, at })).await;
        (from, *at)
    };
    at.forget(vm, from).await;
}

/// How a call ended.
struct Ended {
    /// What the rules name next.
    next: Option<Next>,
    /// Whether it was not played.
    refused: bool,
    /// Whether its last turn played nothing.
    idle: bool,
}

/// A turn, as the run is told of it.
pub struct Turned<S> {
    pub id: u64,
    /// Which turn of its call it is, from 1.
    pub nth: usize,
    /// Whether the call would play another.
    pub more: bool,
    /// Whether what follows it is plain, and so part of the same play.
    pub plain: bool,
    pub stuck: Option<Stuck>,
    /// Whether its VM is lost.
    pub gone: bool,
    pub turn: Turn<S>,
}

/// A game that stands still between two turns. All that is made of it here is of one moment: the state its last turn left, the
/// feed read to its end, and its VM copied before anything plays on.
struct Still<R: Rules> {
    cx: Arc<Cx<R>>,
    game: GameId,
    vm: Arc<Vm>,
    feed: Arc<Feed>,
    state: Arc<R::State>,
    hurry: CancellationToken,
}

impl<R: Rules> Still<R> {
    /// Ends this long after the game was to play on.
    async fn late(&self, by: Duration) {
        self.hurry.cancelled().await;
        sleep(by).await;
    }

    async fn make(self, fork: usize, keep: Option<PointId>, parting: Option<(Mates, u64)>) {
        let (cx, game) = (&self.cx, self.game);
        let mut held = self.feed.lock().await;
        let over = self.vm.over.load(Ordering::Relaxed);
        let read = async {
            let from = *held;
            let _ = held
                .read(&self.vm, 1, |rows, at| cx.post(Msg::Read { game, rows, at }))
                .await;
            let whole = parting.is_some() && held.is_end(&self.vm).await;
            (from, *held, whole)
        };
        let twin = async {
            keep.filter(|_| !over)?;
            tokio::select! { twin = self.vm.twin() => twin, () = self.late(FORK_WAIT) => None }
        };
        let ((from, at, whole), forks, twin) = tokio::join!(read, self.forks(fork), twin);
        if fork > 0 {
            cx.post(Msg::Forked { game, at, forks });
        }
        if let (Some(point), Some((mates, runs))) = (keep, parting) {
            for (seat, mate) in mates {
                let cx = cx.clone();
                self.cx.spawn(async move {
                    let feed = timeout(PART, mate.parts(runs)).await.ok().flatten();
                    // It counts its rows from the hero's last, so all of the hero's must have been read.
                    let stands = feed.filter(|_| whole).map(|mut feed| {
                        feed.n = at.n;
                        (mate.vm.clone(), feed)
                    });
                    if stands.is_none() {
                        cx.homes.leave(&mate.vm.id);
                    }
                    let seat = Seat(seat);
                    cx.post(Msg::Parted {
                        point,
                        at,
                        seat,
                        stands,
                    });
                });
            }
        }
        if let Some(point) = keep {
            let keeping = Keeping {
                cx: cx.clone(),
                point,
                at,
                state: self.state.clone(),
            };
            match twin {
                // The copy holds the moment, so the game may go.
                Some((twin, forked)) => {
                    cx.spawn(async move {
                        // No snapshot is taken of it before: one race lost 9 of its 276 points so.
                        let _ = twin.fleet.vms.landed(&forked).await;
                        if let Some(snapshot) = keeping.take(&twin).await {
                            tokio::join!(keeping.save(twin), keeping.store(&snapshot));
                        }
                    });
                }
                None => {
                    let lost = |why: &str| {
                        let kept = Err(why.to_owned());
                        cx.post(Msg::Kept {
                            point,
                            at,
                            memo: None,
                            kept,
                        });
                    };
                    match self.vm.storing.clone().try_acquire_owned() {
                        _ if over => lost("its game was over first"),
                        Err(_) => lost("its game's last point is still being stored"),
                        Ok(storing) => {
                            let (vm, (tell, mut told)) = (self.vm.clone(), oneshot::channel());
                            cx.spawn(async move {
                                let kept = keeping.snapshot(&vm).await;
                                drop(vm);
                                if tell.send(()).is_ok() {
                                    if let Some(snapshot) = keeping.kept(kept) {
                                        keeping.store(&snapshot).await;
                                    }
                                } else if let Ok(late) = kept {
                                    // Its game has played on, so it may be of any later moment.
                                    let vms = &keeping.cx.fleet.vms;
                                    let _ = vms.stored(&late).await;
                                    let _ = vms.drop_snapshot(&late.id).await;
                                }
                                drop(storing);
                            });
                            let taken = tokio::select! {
                                taken = &mut told => taken.is_ok(),
                                () = self.late(KEEP_WAIT) => {
                                    told.close();
                                    told.try_recv().is_ok()
                                }
                            };
                            if !taken {
                                lost("its snapshot was not taken before its game played on");
                            }
                        }
                    }
                }
            }
        }
        drop(held);
        at.forget(&self.vm, from).await;
    }

    async fn forks(&self, count: usize) -> Result<Vec<Arc<Vm>>, String> {
        if count == 0 {
            return Ok(Vec::new());
        }
        if self.vm.over.load(Ordering::Relaxed) {
            return Err("its game was over first".into());
        }
        let fleet = &self.cx.fleet;
        let made = async {
            let labels = fleet.labels([("vm", "game".into()), ("parent", self.cx.name(self.game))]);
            let after = fleet.image.after_fork.clone();
            let source = self.vm.clone();
            let forks = own(async move {
                let ids = source
                    .fork(count, labels, source.fleet.lease(), after, None, None)
                    .await?
                    .ids;
                let new = |id| Vm::new(source.fleet.clone(), source.berth.clone(), id);
                Ok(ids.into_iter().map(new).collect::<Vec<_>>())
            });
            let forks = forks.await?;
            copied(&forks).await.map(|()| forks)
        };
        tokio::select! {
            forks = made => forks.map_err(|e| e.to_string()),
            () = self.late(FORK_WAIT) => Err("they took longer than the game waits for them".into()),
        }
    }
}

/// Keeps one point, from a VM that stands at its moment.
struct Keeping<R: Rules> {
    cx: Arc<Cx<R>>,
    point: PointId,
    at: Position,
    state: Arc<R::State>,
}

impl<R: Rules> Keeping<R> {
    /// Takes the snapshot, and says so.
    async fn take(&self, vm: &Vm) -> Option<Snapshot> {
        self.kept(self.snapshot(vm).await)
    }

    fn kept(&self, kept: Result<Snapshot, VmError>) -> Option<Snapshot> {
        let kept = kept.map_err(|e| e.to_string());
        let memo: Option<Box<RawValue>> = to_raw_value(&*self.state).ok();
        let snapshot = kept.as_ref().ok().cloned();
        self.cx.post(Msg::Kept {
            point: self.point,
            at: self.at,
            memo,
            kept,
        });
        snapshot
    }

    async fn store(&self, snapshot: &Snapshot) {
        let stored = self.cx.fleet.vms.stored(snapshot).await.map_err(|e| e.to_string());
        self.cx.post(Msg::Stored {
            point: self.point,
            stored,
        });
    }

    /// Makes the game's own save, for readers. It takes the game a while, so only a copy makes one.
    async fn save(&self, twin: Arc<Vm>) {
        let id = self.cx.point(self.point);
        let saved = twin.exec(&self.cx.fleet.image.save).await.map_err(|e| e.to_string());
        let row = saved.and_then(|out| {
            let row = self.cx.opinion("save", None, |rules| rules.save(&id, &out.into()));
            row.unwrap_or_else(|| Err("the rule panicked".into()))
        });
        match row {
            Ok(Some(row)) => self.cx.post(Msg::Saved { point: self.point, row }),
            Ok(None) => {}
            Err(why) => tracing::warn!(point = id, why, "a point's save failed"),
        }
    }

    async fn snapshot(&self, vm: &Vm) -> Result<Snapshot, VmError> {
        let fleet = &self.cx.fleet;
        let name = self
            .cx
            .point(self.point)
            .to_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-");
        let request = fleet.request("snapshot");
        // It outlives the run for a day, for whoever studies the race.
        let expires = SystemTime::now() + self.cx.config.deadline + Duration::from_secs(86_400);
        fleet
            .vms
            .snapshot(NewSnapshot {
                request,
                vm: vm.id.clone(),
                name,
                expires,
            })
            .await
    }
}
