//! What a game is waiting for, so that one that stands still can say so.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use nethack::machine::LAST;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::time::{Instant, sleep_until};

use crate::vm::Came;
use crate::vms::Id;
use crate::watch::Tries;

/// How late a task of this process woke each time in the last minute, in microseconds.
static LATE: Mutex<VecDeque<(Instant, u32)>> = Mutex::new(VecDeque::new());

/// Measures it for as long as it is polled: with every worker busy, an answer that has come waits as long to be read.
pub async fn measure_lag() {
    loop {
        let due = Instant::now() + Duration::from_millis(5);
        sleep_until(due).await;
        let mut late = LATE.lock().unwrap_or_else(PoisonError::into_inner);
        late.push_back((due, due.elapsed().as_micros() as u32));
        if late.len() > 12_000 {
            late.pop_front();
        }
    }
}

/// How late it woke since `then`: half the time at most, nine times in ten at most, and at worst.
fn lag(then: Option<Instant>) -> Option<[u32; 3]> {
    let late = LATE.lock().unwrap_or_else(PoisonError::into_inner);
    let since = late
        .iter()
        .rev()
        .take_while(|(at, _)| then.is_none_or(|then| *at > then));
    let mut since: Vec<u32> = since.map(|(_, us)| *us).collect();
    drop(late);
    since.sort_unstable();
    let at = |tenths: usize| since.get(since.len() * tenths / 10).copied();
    Some([at(5)?, at(9)?, *since.last()?])
}

/// A set of copies, held by each of them until the last is dropped.
pub struct Set {
    purpose: &'static str,
    n: usize,
    /// Its number among its game's, for who watches.
    nth: u64,
    /// How many runs its copies have answered.
    answers: AtomicUsize,
    /// How long the game stood without room for it, and for any since its last set.
    pub waited: Duration,
    doing: Arc<Doing>,
}

/// What a game was last seen to do.
#[derive(Default)]
pub struct Doing(Mutex<State>, Option<Arc<Tries>>);

#[derive(Default)]
struct State {
    set: Weak<Set>,
    /// When a copy last answered.
    landed: Option<Instant>,
    /// When the game itself was asked what it has not answered.
    asked: Option<Instant>,
    /// Since when it has found no room for a copy, and how long it had none before.
    short: Option<Instant>,
    waited: Duration,
    /// What it and its copies were asked since the last time that was told.
    own: Spent,
    copies: Spent,
    /// When that was.
    told: Option<Instant>,
    /// How long each of its copies played of that.
    each: BTreeMap<Id, Duration>,
    /// When the game itself last answered.
    moved: Option<Instant>,
    /// Whether it is over, or is not to play on until somebody has it.
    over: bool,
    rests: bool,
    /// When it first asked for copies on the Planes.
    out: Option<Instant>,
    /// The games it waited for with its sets, and how long for each. It waits for the last of them now, since `held`.
    behind: Vec<(Weak<Doing>, Duration)>,
    held: Option<Instant>,
}

/// How long a game that plays nothing still goes first on its host, and how long another waits at most, for the same one in all and
/// at a stretch for any. In 33 races 90 of 100 winners took 6.2 s or less from their first climb, and of eleven games that others
/// waited 8 s for three won.
pub const IDLE: Duration = Duration::from_secs(4);
pub const LONGEST: Duration = Duration::from_secs(6);

/// How long a game on the Planes still goes first. The climb's copies play to the end of nearly every winning line: of 311 wins in
/// one day five asked for copies before the Astral Plane, and 301 came within this of their first there. In one race the last
/// seat's own game waited for 8 s behind a fork that stood on the Plane of Fire, and then won in 5 s.
pub const LINGERS: Duration = Duration::from_secs(3);

/// The one of a seat's games that is furthest on, from the Sanctum on. Once it climbs the others, whose copies share its host, wait with
/// their [`LAST`] sets. In eleven pairs of races from the same starts the first win came 1.7 s sooner after the first Amulet with this.
#[derive(Default)]
pub struct Lead(Mutex<Option<First>>);

struct First {
    game: Weak<Doing>,
    /// Its place in [`LAST`].
    stage: usize,
    since: Instant,
}

impl Lead {
    /// Whether a game waits with a set for `why`.
    pub fn holds(&self, game: &Arc<Doing>, why: &str) -> bool {
        let Some(stage) = LAST.iter().position(|stage| stage.contains(&why)) else {
            return false;
        };
        // On the Planes and after.
        if stage >= 2 {
            game.state().out.get_or_insert_with(Instant::now);
        }
        if game.state().lingers() {
            return false;
        }
        let mut lead = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(first) = &mut *lead
            && let Some(ahead) = first.game.upgrade()
            && ahead.goes_on(first.since)
        {
            if Arc::ptr_eq(&ahead, game) {
                first.stage = first.stage.max(stage);
                return false;
            }
            if stage <= first.stage {
                return first.stage > 0 && game.waits_for(&ahead);
            }
        }
        *lead = Some(First {
            game: Arc::downgrade(game),
            stage,
            since: Instant::now(),
        });
        false
    }

    /// Whether a set for `why` is one of the two that the seat's win waits for, of the game that is furthest on: through the Sanctum and
    /// up from it.
    pub fn first(&self, game: &Arc<Doing>, why: &str) -> bool {
        let lead = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is = |first: &First| first.game.as_ptr() == Arc::as_ptr(game);
        LAST[..2].iter().any(|stage| stage.contains(&why)) && lead.as_ref().is_some_and(is)
    }
}

/// What requests cost: how many were answered, the steps in them, and the time until each was. Those given up count apart.
#[derive(Default)]
struct Spent {
    requests: u64,
    steps: u64,
    time: Duration,
    cut: (u64, Duration),
    /// By the request's command, the steps played, their time in the VM and the longest of them.
    kinds: BTreeMap<String, (u64, Duration, Duration)>,
    /// All of that time; none where the image does not say.
    inside: Option<Duration>,
    bytes: u64,
    /// How many answers told how long they took to begin, and that time.
    first: (u64, Duration),
    read: Duration,
}

/// A request on its way, of a game's own or of the copy `copy`. It counts once dropped, answered or not.
pub struct Asked {
    doing: Arc<Doing>,
    copy: Option<Id>,
    steps: usize,
    at: Instant,
    /// Each step's command and its time in the VM, once it is answered.
    played: Option<Vec<(String, Option<Duration>)>>,
    came: Option<Came>,
}

impl Asked {
    pub fn new(doing: Arc<Doing>, copy: Option<Id>, steps: usize) -> Self {
        Self {
            doing,
            copy,
            steps,
            at: Instant::now(),
            played: None,
            came: None,
        }
    }

    /// Counts it as answered: each step's request, and its microseconds in the VM.
    pub fn answered<'a>(mut self, played: impl Iterator<Item = (&'a str, Option<u64>)>, came: Came) {
        #[derive(Deserialize)]
        struct Command<'a> {
            cmd: &'a str,
        }
        let command =
            |request| serde_json::from_str::<Command>(request).map_or_else(|_| String::new(), |r| r.cmd.into());
        self.came = Some(came);
        self.played = Some(
            played
                .map(|(request, us)| (command(request), us.map(Duration::from_micros)))
                .collect(),
        );
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        let time = self.at.elapsed();
        let mut state = self.doing.state();
        let copy = self.copy.take();
        let spent = if copy.is_some() {
            &mut state.copies
        } else {
            &mut state.own
        };
        let Some(played) = self.played.take() else {
            spent.cut = (spent.cut.0 + 1, spent.cut.1 + time);
            return;
        };
        for (command, inside) in played {
            let Some(inside) = inside else { continue };
            *spent.inside.get_or_insert_default() += inside;
            let (steps, all, worst) = spent.kinds.entry(command).or_default();
            (*steps, *all, *worst) = (*steps + 1, *all + inside, inside.max(*worst));
        }
        if let Some(came) = self.came.take() {
            spent.bytes += came.bytes as u64;
            spent.read += came.read;
            if let Some(first) = came.first {
                spent.first = (spent.first.0 + 1, spent.first.1 + first);
            }
        }
        spent.requests += 1;
        spent.steps += self.steps as u64;
        spent.time += time;
        if let Some(copy) = copy {
            *state.each.entry(copy).or_default() += time;
        }
    }
}

impl State {
    /// The game goes on, with copies or without.
    fn on(&mut self) {
        self.waited += self.short.take().map_or(Duration::ZERO, |at| at.elapsed());
        self.goes();
    }

    /// Whether it has been on the Planes for too long to go first, or to wait.
    fn lingers(&self) -> bool {
        self.out.is_some_and(|at| at.elapsed() >= LINGERS)
    }

    /// It no longer waits for the last it did.
    fn goes(&mut self) {
        if let (Some(since), Some((_, all))) = (self.held.take(), self.behind.last_mut()) {
            *all += since.elapsed();
        }
    }
}

impl Set {
    /// What counts its copies, and its number there; none when nobody watches.
    pub fn tries(&self) -> Option<(&Arc<Tries>, u64)> {
        self.doing.tries().map(|tries| (tries, self.nth))
    }

    pub fn asked(&self, copy: &Id, steps: usize) -> Asked {
        Asked::new(self.doing.clone(), Some(copy.clone()), steps)
    }

    pub fn answered(&self) {
        self.answers.fetch_add(1, Ordering::Relaxed);
        self.doing.state().landed = Some(Instant::now());
    }
}

impl Doing {
    pub fn new(tries: Option<Arc<Tries>>) -> Self {
        Self(Mutex::default(), tries)
    }

    pub fn tries(&self) -> Option<&Arc<Tries>> {
        self.1.as_ref()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn forks(self: &Arc<Self>, n: usize, purpose: &'static str) -> Arc<Set> {
        let mut state = self.state();
        state.on();
        let set = Arc::new(Set {
            purpose,
            n,
            nth: self.tries().map_or(0, |tries| tries.next()),
            answers: AtomicUsize::new(0),
            waited: std::mem::take(&mut state.waited),
            doing: self.clone(),
        });
        state.set = Arc::downgrade(&set);
        set
    }

    /// Notes that the game is asked something, or has answered it.
    pub fn plays(&self, asked: bool) {
        let mut state = self.state();
        state.on();
        state.asked = asked.then(Instant::now);
        state.rests = false;
        if !asked {
            state.moved = Some(Instant::now());
        }
    }

    /// Notes that it is not to play on until somebody has it.
    pub fn rests(&self) {
        self.state().rests = true;
    }

    /// Notes that it is over, whatever it still answers.
    pub fn over(&self) {
        self.state().over = true;
        if let Some(tries) = self.tries() {
            tries.over();
        }
    }

    /// Whether it plays, and has answered `since` or lately, or a copy of it has.
    fn goes_on(&self, since: Instant) -> bool {
        let state = self.state();
        let last = [state.moved, state.landed]
            .into_iter()
            .flatten()
            .fold(since, Instant::max);
        !state.over && !state.rests && !state.lingers() && last.elapsed() < IDLE
    }

    /// Whether it is to wait for `first`, which it does for [`LONGEST`].
    fn waits_for(&self, first: &Arc<Self>) -> bool {
        let mut state = self.state();
        let is = |(game, _): &(Weak<Self>, _)| game.as_ptr() == Arc::as_ptr(first);
        if !state.behind.last().is_some_and(is) {
            state.goes();
            let known = state.behind.iter().position(is);
            let known = known.map(|at| state.behind.remove(at));
            state
                .behind
                .push(known.unwrap_or_else(|| (Arc::downgrade(first), Duration::ZERO)));
        }
        let before = state.behind.last().map_or(Duration::ZERO, |(_, all)| *all);
        let all = before + state.held.get_or_insert_with(Instant::now).elapsed();
        let stood = state.short.map_or(Duration::ZERO, |at| at.elapsed());
        all.max(stood) < LONGEST
    }

    /// Whether the game was asked something it has not answered, though nobody may wait for the answer any more.
    pub fn is_asked(&self) -> bool {
        self.state().asked.is_some()
    }

    /// What was asked since the last time, for readers: `[requests, steps, ms, ms in the VM]` of the game's own and of its copies,
    /// and before the last of these the ms of the copy that played longest. Copies play at the same time, so theirs is no time
    /// that the game waited. `cut` has the requests with no answer, and `kinds` `[steps, ms in the VM, the longest]` of each command.
    /// `bytes` is the length of the answers, `first` `[answers, ms]` until they began, without the first of each copy, and `readMs`
    /// from there to their ends. `lagUs` is how many microseconds late a task of this process woke: the median, the 90th
    /// percentile and the most.
    pub fn asks(&self) -> Value {
        let mut state = self.state();
        let (own, copies) = (std::mem::take(&mut state.own), std::mem::take(&mut state.copies));
        let longest = std::mem::take(&mut state.each).into_values().max().unwrap_or_default();
        let ms = |time: Duration| time.as_millis() as u64;
        let list = |spent: &Spent, longest: Option<Duration>| {
            let all = [Some(spent.time), longest, spent.inside];
            let times = all.into_iter().flatten().map(ms);
            [spent.requests, spent.steps]
                .into_iter()
                .chain(times)
                .collect::<Vec<_>>()
        };
        let late = lag(state.told.replace(Instant::now()));
        let mut asks = json!({"own": list(&own, None), "copies": list(&copies, Some(longest)), "lagUs": late});
        for (whose, spent) in [("own", own), ("copies", copies)] {
            asks["bytes"][whose] = spent.bytes.into();
            asks["first"][whose] = json!([spent.first.0, ms(spent.first.1)]);
            asks["readMs"][whose] = ms(spent.read).into();
            if spent.cut.0 > 0 {
                asks["cut"][whose] = json!([spent.cut.0, ms(spent.cut.1)]);
            }
            for (command, (steps, all, worst)) in spent.kinds {
                asks["kinds"][whose][command] = json!([steps, ms(all), ms(worst)]);
            }
        }
        asks
    }

    /// Notes that it asked for room and there was none.
    pub fn short(&self) {
        self.state().short.get_or_insert_with(Instant::now);
    }

    pub fn landed(&self) -> Option<Instant> {
        self.state().landed
    }
}

impl fmt::Display for Doing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.state();
        let ago = |at: Instant| at.elapsed().as_secs();
        if let Some(asked) = state.asked {
            return write!(f, "its game's own answer, asked for {} s ago", ago(asked));
        }
        if let Some(short) = state.short {
            return write!(f, "room for a copy, with none for {} s", ago(short));
        }
        let Some(set) = state.set.upgrade() else {
            return f.write_str("its rules, with nothing asked of any game");
        };
        write!(f, "a set of {} copies for {}", set.n, set.purpose)?;
        match (state.landed, set.answers.load(Ordering::Relaxed)) {
            (Some(at), n @ 1..) => write!(f, ", {n} answers so far, the last {} s ago", ago(at)),
            _ => f.write_str(", none of which has answered"),
        }
    }
}
