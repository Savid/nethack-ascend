//! One game's life: its VM made, its calls played, and the VM let go. It decides nothing: it asks the run, and carries out what
//! the run answers.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use nethack::machine::Clock;
use nethack::rules::{Ask, End, Game, GameId, Next, PointId, Rules, Seat, Stuck, Turn};
use serde_json::value::{RawValue, to_raw_value};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use crate::doing::Doing;
use crate::run::{Cx, Msg};
use crate::vm::{Handle, Part, Vm, own};
use crate::vms::{Id, VmError};

/// The most turns one call plays.
const TURNS: usize = 50;
/// How long a game waits after a call that played nothing.
const PAUSE: Duration = Duration::from_millis(200);

/// What a new game starts from.
pub struct Birth<S> {
    pub game: GameId,
    /// Whether it is the line's own, which an adopted fork comes to be.
    pub seated: Arc<AtomicBool>,
    pub state: Arc<S>,
    pub vm: Boot,
    /// Told when it is adopted.
    pub adopted: Arc<Notify>,
    /// Ends it from outside, whatever it is doing.
    pub kill: CancellationToken,
    pub doing: Arc<Doing>,
}

pub enum Boot {
    New,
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

/// Lives one game, from its birth until nothing of it is left.
pub async fn live<R: Rules>(cx: Arc<Cx<R>>, birth: Birth<R::State>) {
    let (game, kill) = (birth.game, birth.kill.clone());
    kill.run_until_cancelled(play(&cx, birth)).await;
    cx.post(Msg::Ended { game });
}

async fn play<R: Rules>(cx: &Arc<Cx<R>>, birth: Birth<R::State>) {
    let (game, vm) = (birth.game, boot(cx, birth.game, birth.vm).await);
    cx.post(Msg::Live { game });
    let gone = vm.gone.clone();
    let mut unit = Unit {
        cx: cx.clone(),
        game,
        name: cx.name(game),
        seated: birth.seated,
        vm,
        state: birth.state,
        doing: birth.doing,
        over: false,
    };
    // The rules would ask it for copies till it is given up for standing still.
    tokio::select! {
        () = unit.alone(&birth.adopted) => {}
        () = gone.cancelled() => cx.post(Msg::Gone { game }),
    }
}

/// A game's VM, ready to play. It tries for as long as it is let: the run ends a game that takes too long.
async fn boot<R: Rules>(cx: &Cx<R>, game: GameId, from: Boot) -> Arc<Vm> {
    let mut wait = Duration::from_millis(250);
    let from = match from {
        Boot::Ready(vm) => return vm,
        Boot::New => None,
        Boot::Point(snapshot) => Some(snapshot),
    };
    loop {
        let (fleet, from) = (cx.fleet.clone(), from.clone());
        let made = own(async move {
            let (id, opening) = match from {
                Some(snapshot) => (fleet.vms.restore(&snapshot).await?, Vec::new()),
                None => fleet.vms.begin().await?,
            };
            Ok(Vm::new(fleet, id, opening))
        });
        match made.await {
            Ok(vm) => return vm,
            Err(e) => {
                tracing::error!(unit = cx.name(game), error = %e, "a game did not come up; making another");
                if let VmError::Gone(why) = e {
                    cx.post(Msg::Unborn { game, why });
                }
            }
        }
        sleep(wait).await;
        wait = (wait * 2).min(Duration::from_secs(10));
    }
}

struct Unit<R: Rules> {
    cx: Arc<Cx<R>>,
    game: GameId,
    name: String,
    seated: Arc<AtomicBool>,
    vm: Arc<Vm>,
    state: Arc<R::State>,
    doing: Arc<Doing>,
    over: bool,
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
    /// Whether the call would play another.
    pub more: bool,
    /// Whether what follows it is plain, and so part of the same play.
    pub plain: bool,
    pub stuck: Option<Stuck>,
    pub turn: Turn<S>,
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
                Some(Next::Play(next) | Next::Stuck(next, _)) => next,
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
        for nth in 1.. {
            let mut turn = self.turn(id, &ask).await;
            let next = turn.next.take();
            let plain = matches!(next, Some(Next::Play(_)));
            let more = plain && nth < TURNS;
            let idle = turn.progress.is_none();
            let turned = Turned {
                id,
                more,
                plain,
                stuck: match &next {
                    Some(Next::Stuck(_, stuck)) => Some(stuck.clone()),
                    _ => None,
                },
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
            (self.state, self.over) = (decided.state.clone(), decided.over);
            let on = more && decided.on;
            // Both are of the state that turn left, so the game stands still meanwhile. If it is ended, they are made all the same.
            let copied = copied(self.cx.clone(), game, self.vm.clone(), self.state.clone(), decided);
            let _ = self.cx.spawn(copied).await;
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
        let played = AssertUnwindSafe(self.cx.rules.play(self.found(id, &ask.tool), ask.clone()));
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
        Game {
            machine: Arc::new(Handle {
                vm: self.vm.clone(),
                seated: self.seated.clone(),
                part: Part::Own {
                    game: game.0,
                    tell,
                    doing: self.doing.clone(),
                },
            }),
            clock: Arc::new(Wall(self.cx.began)),
            state: (*self.state).clone(),
            seat: Seat(1),
            seated: self.seated.load(Ordering::Relaxed),
            call,
        }
    }
}

/// Makes the forks and the point of a game that stands still between two turns.
async fn copied<R: Rules>(cx: Arc<Cx<R>>, game: GameId, vm: Arc<Vm>, state: Arc<R::State>, decided: Decided<R::State>) {
    if decided.fork > 0 {
        let forks = vm.fork(decided.fork).await.map_err(|e| e.to_string());
        cx.post(Msg::Forked { game, forks });
    }
    let Some(point) = decided.keep else { return };
    let vms = cx.fleet.vms.clone();
    let kept = vms.snapshot(&vm.id).await.map_err(|e| e.to_string());
    let snapshot = kept.as_ref().ok().cloned();
    let memo: Option<Box<RawValue>> = to_raw_value(&*state).ok();
    cx.post(Msg::Kept { point, memo, kept });
    let Some(snapshot) = snapshot else { return };
    // The save takes a while, and the game plays on beside it.
    let saving = cx.clone();
    cx.spawn(async move {
        let cx = saving;
        let saved = vms.save(&snapshot).await.map_err(|e| e.to_string());
        let id = cx.point(point);
        let row = saved.and_then(|out| {
            let row = cx.opinion("save", None, |rules| rules.save(&id, &out));
            row.unwrap_or_else(|| Err("the rule panicked".into()))
        });
        match row {
            Ok(Some(row)) => cx.post(Msg::Saved { point, row }),
            Ok(None) => {}
            Err(why) => tracing::warn!(point = id, why, "a point's save failed"),
        }
    });
}
