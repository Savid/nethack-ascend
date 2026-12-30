//! What a game is waiting for, so that one that stands still can say so.

use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use nethack::machine::LAST;
use tokio::time::Instant;

/// A set of copies, held by each of them until the last is dropped.
pub struct Set {
    purpose: &'static str,
    n: usize,
    /// Its number among its game's, from 1.
    pub nth: u64,
    /// How many runs its copies have answered.
    answers: AtomicUsize,
    doing: Arc<Doing>,
}

/// What a game was last seen to do, and how many sets of copies it asked for.
#[derive(Default)]
pub struct Doing(Mutex<State>, AtomicU64);

#[derive(Default)]
struct State {
    set: Weak<Set>,
    /// When it asked for that.
    forked: Option<Instant>,
    /// When a copy last answered.
    landed: Option<Instant>,
    /// When the game itself was asked what it has not answered.
    asked: Option<Instant>,
    /// Since when it has found no room for a copy.
    short: Option<Instant>,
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

/// How long a game that plays nothing still goes first, and how long another waits at most, for the same one in all and
/// at a stretch for any. In 33 races 90 of 100 winners took 6.2 s or less from their first climb, and of eleven games that others
/// waited 8 s for three won.
pub const IDLE: Duration = Duration::from_secs(4);
pub const LONGEST: Duration = Duration::from_secs(6);

/// How long a game on the Planes still goes first. The climb's copies play to the end of nearly every winning line: of 311 wins in
/// one day five asked for copies before the Astral Plane, and 301 came within this of their first there. In one race the last
/// line's own game waited for 8 s behind a fork that stood on the Plane of Fire, and then won in 5 s.
pub const LINGERS: Duration = Duration::from_secs(3);

/// The game that is furthest on, from the Sanctum on. Once it climbs the others, whose copies share its cores, wait with their
/// [`LAST`] sets. In eleven pairs of races from the same starts the first win came 1.7 s sooner after the first Amulet with this.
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

    /// Whether a set for `why` is one of the two that the win waits for, of the game that is furthest on: through the Sanctum and
    /// up from it.
    pub fn first(&self, game: &Arc<Doing>, why: &str) -> bool {
        let lead = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let is = |first: &First| first.game.as_ptr() == Arc::as_ptr(game);
        LAST[..2].iter().any(|stage| stage.contains(&why)) && lead.as_ref().is_some_and(is)
    }
}

impl State {
    /// The game goes on, with copies or without.
    fn on(&mut self) {
        self.short = None;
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
    pub fn answered(&self) {
        self.answers.fetch_add(1, Ordering::Relaxed);
        self.doing.state().landed = Some(Instant::now());
    }
}

impl Doing {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn forks(self: &Arc<Self>, n: usize, purpose: &'static str) -> Arc<Set> {
        let mut state = self.state();
        state.on();
        let set = Arc::new(Set {
            purpose,
            n,
            nth: self.1.fetch_add(1, Ordering::Relaxed) + 1,
            answers: AtomicUsize::new(0),
            doing: self.clone(),
        });
        state.set = Arc::downgrade(&set);
        state.forked = Some(Instant::now());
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

    /// Notes that it asked for room and there was none.
    pub fn short(&self) {
        self.state().short.get_or_insert_with(Instant::now);
    }

    /// How many sets of copies it asked for, and when it did for the last.
    pub fn sets(&self) -> u64 {
        self.1.load(Ordering::Relaxed)
    }

    pub fn forked(&self) -> Option<Instant> {
        self.state().forked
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
