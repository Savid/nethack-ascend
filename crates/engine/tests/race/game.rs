//! The rules of the counting game. A state is the number the game stands at, and every look at a machine checks it.

use futures::future::{BoxFuture, FutureExt, join_all, select_ok};
use nethack::machine::{Lost, Machine, Reply, Seen, Step};
use nethack::rules::*;
use rand::Rng;
use rand::rngs::SmallRng;
use serde_json::value::{RawValue, to_raw_value};
use serde_json::{Value, json};

use super::world::{Fake, VIEW};
use std::time::Duration;

/// The number a new game stands at.
const START: u64 = 1;
/// The number that wins.
pub const GOAL: u64 = 260;
/// How far past its line a fork may play on for as long as it likes.
pub const AHEAD: u64 = 20;

/// What the rules name themselves.
fn play(rng: &mut SmallRng) -> Value {
    let how = [
        "walk", "stick", "search", "search", "keep", "fork", "long", "nest", "wait",
    ];
    let how = match rng.random_range(0..37) {
        0 => "die",
        1 => "restore",
        n => how[n % how.len()],
    };
    json!({"how": how, "by": rng.random_range(1..4)})
}

/// A game while it plays, or until its play is dropped.
struct Plays<'a>(&'a Fake, u16);

impl<'a> Plays<'a> {
    fn new(fake: &'a Fake, seat: u16) -> Self {
        *fake.state().playing.entry(seat).or_default() += 1;
        Self(fake, seat)
    }
}

impl Drop for Plays<'_> {
    fn drop(&mut self) {
        *self.0.state().playing.entry(self.1).or_default() -= 1;
    }
}

pub struct Counting {
    pub fake: Fake,
    image: Image,
}

fn raw(value: Value) -> Box<RawValue> {
    to_raw_value(&value).unwrap()
}

impl Counting {
    pub fn new(fake: Fake) -> Self {
        let argv = |s: &str| vec![s.to_owned()];
        let image = Image {
            snapshot: "image".into(),
            start: argv("start"),
            app: argv("app"),
            after_fork: argv("after-fork"),
            save: argv("save"),
            stop: argv("stop"),
            feed: "/feed".into(),
            port: 1,
        };
        Self { fake, image }
    }

    /// Plays steps and checks that the game went on from `from`.
    async fn run(&self, machine: &dyn Machine, from: u64, by: &[u64], expect: bool) -> Result<u64, Lost> {
        let mut at = from;
        let steps = by.iter().map(|n| {
            at += n;
            let expect = expect.then_some(Seen {
                turn: at as i64,
                hp: 0,
                x: 0,
                y: 0,
            });
            Step {
                request: n.to_string(),
                expect,
            }
        });
        let replies = machine.run(steps.collect()).await?;
        // Without the rows of its start a real game's rules never learn its dungeon.
        if expect && from == START && !replies[0].rows.starts_with(VIEW.as_bytes()) {
            self.fake
                .wrong("a new game's first reply lacks the rows of its start".into());
        }
        let stood: Vec<u64> = replies
            .iter()
            .map(|r| String::from_utf8_lossy(&r.stdout).parse().unwrap())
            .collect();
        if stood.last() != Some(&at) || stood.len() != by.len() {
            self.fake
                .wrong(format!("a game thought to stand at {from} went by {by:?} to {stood:?}"));
        }
        Ok(at)
    }

    /// Forks copies, plays each on, and goes with the first to answer.
    async fn search(&self, machine: &dyn Machine, from: u64, by: u64, why: &'static str) -> Option<u64> {
        let copies = machine.fork(machine.room(why).min(3), why).into_iter().map(|copy| {
            async move {
                let copy = copy.await?;
                let at = self.run(&*copy, from, &[by], false).await?;
                if why != "sanctum" {
                    let inner = copy.fork(2, "nest");
                    join_all(
                        inner
                            .into_iter()
                            .map(|inner| async { self.run(&*inner.await?, at, &[1], false).await }),
                    )
                    .await;
                }
                Ok::<_, Lost>(at)
            }
            .boxed()
        });
        let copies: Vec<_> = copies.collect();
        if copies.is_empty() {
            None
        } else {
            select_ok(copies).await.ok().map(|(at, _)| at)
        }
    }

    /// Waits as real rules do for a game of its seat that is ahead, which plays unless something of it went wrong. For less time
    /// than one that plays nothing goes first (`IDLE`).
    async fn waits(&self, machine: &dyn Machine, seat: Seat, why: &'static str) {
        for _ in 0..20 {
            let others = self.fake.state().playing[&seat.0] > 1 || self.fake.state().trouble > 0;
            if others || machine.room(why) > 0 || machine.room("nest") == 0 {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        self.fake
            .wrong(format!("a game of {seat:?} waits for one that does not play"));
    }

    fn turn(&self, state: Count) -> Turn<Count> {
        let at = state.0;
        let progress = Progress {
            turn: at as i64,
            rank: vec![at as i64 / 60, at as i64],
            safe: !at.is_multiple_of(5),
            hp: (at % 5) as i32,
            hp_max: 5,
            summary: format!("at {at}"),
            facts: raw(json!({"turn": at})),
            standing: raw(json!({"standing": [at / 60]})),
        };
        Turn {
            state,
            text: format!("at {at}"),
            progress: Some(progress),
            picks: Vec::new(),
            end: (at >= GOAL && self.fake.state().pace.is_none()).then(|| End::Won("it counted to the end".into())),
            keep: None,
            fork: Vec::new(),
            next: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Count(pub u64);

/// The rules may keep any number in their state.
impl serde::Serialize for Count {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        to.collect_seq([self.0, u64::MAX])
    }
}

impl Default for Count {
    fn default() -> Self {
        Self(START)
    }
}

impl Rules for Counting {
    type State = Count;
    /// The number its copies stood at.
    type Ready = u64;

    fn image(&self) -> &Image {
        &self.image
    }
    fn copies(&self) -> bool {
        !self.fake.state().alone
    }
    fn app(&self, _: &Reply) -> Result<Box<RawValue>, String> {
        self.fake.slip();
        Ok(raw(json!({"dump": ""})))
    }
    fn save(&self, point: &str, printed: &Reply) -> Result<Option<Box<RawValue>>, String> {
        self.fake.slip();
        Ok(Some(raw(
            json!({"point": point, "at": String::from_utf8_lossy(&printed.stdout)}),
        )))
    }

    fn play(&self, game: Game<Count>, ask: Ask, ready: Option<u64>) -> BoxFuture<'_, Turn<Count>> {
        async move {
            let Count(from) = game.state;
            let pace = self.fake.state().pace;
            if let Some(pace) = pace {
                tokio::time::sleep(pace).await;
            }
            if ready.is_some_and(|ready| ready != from) {
                self.fake
                    .wrong(format!("copies made ready at {ready:?} are played at {from}"));
            }
            let _plays = Plays::new(&self.fake, game.seat.0);
            let by = ask.input["by"].as_u64().unwrap();
            // A quiet race keeps its first games to the end.
            let how = match (self.fake.scripted(), ask.input["how"].as_str().unwrap()) {
                _ if self.fake.state().sixth.is_some() => {
                    if game.seated && game.seat.0 < 6 {
                        "fork"
                    } else {
                        "walk"
                    }
                }
                (Some(how), _) => how,
                (None, "die" | "restore" | "fork") if pace.is_some() => "walk",
                (None, how) => how,
            };
            let mut steps = vec![by, 1];
            let why = match how {
                "search" => Some("sanctum"),
                // A fork may be further on than its line.
                "nest" if game.seated => Some("climb"),
                "nest" => Some("planes"),
                _ => None,
            };
            if let Some(why) = why {
                self.waits(&*game.machine, game.seat, why).await;
                if self.search(&*game.machine, from, by, why).await.is_none() {
                    steps = vec![1];
                }
            }
            let at = match self.run(&*game.machine, from, &steps, true).await {
                Ok(at) => at,
                Err(Lost::Unknown(_)) => {
                    // Whether it played is not known, so the game is given up.
                    let mut turn = self.turn(Count(from));
                    turn.end = Some(End::Exited("nobody knows where it stands".into()));
                    return turn;
                }
                Err(_) => from,
            };
            let mut turn = self.turn(Count(at));
            if at == from {
                turn.progress = None;
                return turn;
            }
            let play = |how: &str| Ask {
                tool: "play".into(),
                input: json!({"how": how, "by": 1}),
            };
            match how {
                "keep" => {
                    turn.keep = Some(Offer {
                        key: format!("at {at}"),
                        data: raw(json!({"at": at})),
                        start: false,
                        fork: false,
                    });
                    turn.next = Some(Next::Play(play("fork")));
                }
                "fork" => {
                    turn.fork = vec!["left".into(), "right".into()];
                    turn.next = Some(Next::Play(play("walk")));
                }
                "long" => turn.next = Some(Next::Play(play("keep"))),
                "wait" => turn.next = Some(Next::Likely(play("search"))),
                "stick" => {
                    let stuck = Stuck {
                        why: "it lost its place".into(),
                        goal: "the end".into(),
                        place: format!("{at}"),
                    };
                    turn.next = Some(Next::Stuck(play("keep"), stuck));
                }
                "die" if turn.end.is_none() => turn.end = Some(End::Died("it lost count".into())),
                "restore" if turn.end.is_none() => turn.end = Some(End::Restore("it went the wrong way".into())),
                _ => {
                    turn.next = Some(Next::Likely(Ask {
                        tool: "play".into(),
                        input: self::play(&mut self.fake.state().dice.0),
                    }));
                }
            }
            if let Some((won, died)) = &mut self.fake.state().sixth {
                let wins = !game.seated || game.seat.0 == 6 && *died;
                if wins {
                    won.insert(game.seat.0);
                    turn.end = Some(End::Won("it was its turn".into()));
                } else if game.seat.0 == 6 && won.len() == 5 {
                    *died = true;
                    turn.end = Some(End::Died("it came last".into()));
                }
            }
            if from == START {
                turn.keep = Some(Offer {
                    key: "start".into(),
                    data: raw(json!({})),
                    start: true,
                    fork: false,
                });
            }
            turn
        }
        .boxed()
    }

    fn lead(&self) -> Ask {
        Ask {
            tool: "play".into(),
            input: json!({"how": "walk", "by": 1}),
        }
    }

    fn prepare(&self, game: Game<Count>, _: Ask) -> BoxFuture<'_, u64> {
        async move {
            self.search(&*game.machine, game.state.0, 1, "sanctum").await;
            game.state.0
        }
        .boxed()
    }

    fn forked(&self, state: &Count, _: &str, _: usize) -> Count {
        self.fake.slip();
        state.clone()
    }
    fn keep(&self, run: &Archive<Count>, _: GameId, _: &Offer) -> Keep {
        self.fake.slip();
        let ready = run
            .points
            .iter()
            .filter(|(id, p)| p.stage == Kept::Ready && Some(**id) != run.start);
        let old = ready.rev().skip(4).map(|(id, _)| Release {
            point: *id,
            why: "it is old".into(),
        });
        Keep {
            keep: true,
            release: old.collect(),
            line: Some("kept".into()),
        }
    }
    fn evict(&self, _: &Archive<Count>) -> Vec<Release> {
        self.fake.slip();
        Vec::new()
    }
    fn restore(&self, run: &Archive<Count>, _: GameId) -> Option<Restore<Count>> {
        self.fake.slip();
        let mut ready = run.points.iter().rev().filter(|(_, p)| p.stage == Kept::Ready);
        let restore = |(id, p): (&PointId, &Point<Count>)| Restore {
            point: *id,
            state: (*p.state).clone(),
            told: Some(p.key.clone()),
            short: None,
        };
        ready.next().map(restore)
    }
    fn opening(&self, run: &Archive<Count>, start: PointId) -> Restore<Count> {
        self.fake.slip();
        Restore {
            point: start,
            state: (*run.points[&start].state).clone(),
            told: None,
            short: None,
        }
    }
    fn parts(&self, state: &Count) -> bool {
        self.fake.slip();
        state.0 >= GOAL / 3
    }
    fn moves(&self, run: &Archive<Count>) -> Vec<Move<Count>> {
        self.fake.slip();
        let seat = Seat((run.now.as_secs() / 10 % 7) as u16);
        // No line has gone further than that of a hero every seat keeps.
        let alone = run.games.values().all(|line| !line.seated || line.seat == seat);
        if run.now.as_secs() % 90 < 80 || seat.0 == 0 || alone || self.fake.state().pace.is_some() {
            return Vec::new();
        }
        let to = |restore| Move {
            seat,
            why: "it fell behind".into(),
            restore,
        };
        self.restore(run, GameId(0)).map(to).into_iter().collect()
    }
    fn loses(&self, _: &Archive<Count>, _: GameId, state: &Count) -> Option<String> {
        self.fake.slip();
        state.0.is_multiple_of(11).then(|| "an eleven".into())
    }
    fn plan(&self, state: &Count) -> Option<String> {
        self.fake.slip();
        (!state.0.is_multiple_of(7) && self.fake.state().pace.is_none()).then(|| "on".into())
    }
    fn compare(&self, line: &Count, fork: &Count, _: bool) -> Beside {
        self.fake.slip();
        Beside {
            gained: line.0.is_multiple_of(3),
            uncapped: fork.0 > line.0 + AHEAD,
            ..Beside::default()
        }
    }
    fn heir(&self, _: &Archive<Count>, _: GameId) -> bool {
        self.fake.slip();
        true
    }
}
