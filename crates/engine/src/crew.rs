//! One hero that several seats keep: each has the same game in a VM of its own, on a host of its own, so that a set's copies land
//! on all of those hosts at once. The seat that plays it waits for none of the others.

use std::collections::{BTreeMap, BTreeSet};
use std::future::pending;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nethack::machine::{Reply, Step};
use tokio::sync::watch;
use tokio::time::{Instant, sleep};

use crate::feed::Position;
use crate::vm::{Timed, Vm};

/// Ends the screen's part of a step's output.
pub const SECTION: u8 = 0x1e;

/// What a run's steps showed: the code of each, and the reply to it, with the screen, the turn and the hero's HP on it. Two games
/// are taken for the same while these are. Nothing that a player is not shown is compared, and the dice least of all.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stands(Vec<(i32, Vec<u8>)>);

impl Stands {
    pub fn of(replies: &[Timed]) -> Self {
        // Sections of the game's server come after it, and tell of more than the screen does.
        let shown = |r: &Reply| r.stdout.split(|b| *b == SECTION).next().unwrap_or_default().to_vec();
        Self(replies.iter().map(|(r, _)| (r.code, shown(r))).collect())
    }

    /// The first step that showed something else than the hero's, and both texts from just before they part.
    fn differs(&self, hero: &Self) -> Option<String> {
        let steps = self.0.len().max(hero.0.len());
        let step = (0..steps).find(|i| self.0.get(*i) != hero.0.get(*i))?;
        let shown = |of: &Self| of.0.get(step).cloned().unwrap_or_default();
        let ((code, own), (its, hero)) = (shown(self), shown(hero));
        let at = own.iter().zip(&hero).take_while(|(a, b)| a == b).count();
        let near = |text: &[u8]| {
            let text = &text[at.saturating_sub(40).min(text.len())..(at + 80).min(text.len())];
            String::from_utf8_lossy(text).into_owned()
        };
        Some(format!(
            "step {} of {steps} showed {:?} with code {code}, and the hero's {:?} with code {its}",
            step + 1,
            near(&own),
            near(&hero)
        ))
    }
}

/// A run the hero was asked for, and how it left the game: none until it has, and never if nobody knows.
struct Played {
    steps: Vec<Step>,
    stands: watch::Receiver<Option<Stands>>,
    /// When it was known how long the run takes: another seat's game had played all of it, or two had stopped at the same.
    answered: watch::Sender<Option<Instant>>,
    /// What the games showed that stopped before its end.
    short: Mutex<Vec<Stands>>,
}

impl Played {
    /// Whether a seat's answer tells how long the run takes. One that stops early may be of a game that differs, but not two that
    /// show the same: then the hero's stops there too.
    fn tells(&self, own: &Stands) -> bool {
        if own.0.len() == self.steps.len() {
            return true;
        }
        let mut short = held(&self.short);
        let again = short.contains(own);
        short.push(own.clone());
        again
    }
}

/// Another seat's game of the same hero.
pub struct Mate {
    pub vm: Arc<Vm>,
    /// How many of the hero's runs it has played, and the highest number once its game is no longer the hero's.
    done: watch::Sender<u64>,
}

impl Mate {
    /// Waits until it has played `runs` of them, and says whether it stands there.
    pub async fn stands(&self, runs: u64) -> bool {
        let mut done = self.done.subscribe();
        let done = done.wait_for(|done| *done >= runs).await;
        done.is_ok_and(|done| *done == runs)
    }

    /// Makes its VM a game of its seat's own once it has played `runs`, and says where that game's feed begins. None when it is not
    /// the hero's any more.
    pub async fn parts(&self, runs: u64) -> Option<Position> {
        if !self.stands(runs).await {
            return None;
        }
        let feed = Position::end(&self.vm).await?;
        // The feed goes on with the game as it stands, as a restored one's does.
        self.vm.exec(&self.vm.fleet.image.after_fork).await.ok()?;
        Some(feed)
    }
}

/// Seats by their numbers.
pub type Mates = BTreeMap<u16, Arc<Mate>>;

/// The seats that keep a game beside the one that plays it.
pub struct Crew {
    /// How many runs the hero was asked for while it was kept, and whether it still is.
    asked: watch::Sender<(u64, bool)>,
    /// Those runs.
    runs: Mutex<Vec<Arc<Played>>>,
    /// The longest that the hero answered a run after another seat, in ms.
    behind: Arc<AtomicU64>,
    /// When the hero last answered one.
    left: Arc<Mutex<Option<Instant>>>,
    mates: Mutex<Mates>,
    /// How many sets were made of it.
    sets: AtomicUsize,
}

/// How long the hero's VM may take over a run that another seat's has played. An answer that is lost on a fresh line is noticed after
/// 10 s, and the run asked for again.
const HANGS: Duration = Duration::from_secs(12);

/// How long after the hero the other seats may answer. In five races the slowest took 78 to 193 ms.
const SOON: Duration = Duration::from_millis(100);

/// Says how a run left the hero's game. Dropped, it says that nobody knows.
pub struct Playing {
    stands: watch::Sender<Option<Stands>>,
    answered: watch::Receiver<Option<Instant>>,
    behind: Arc<AtomicU64>,
    left: Arc<Mutex<Option<Instant>>>,
}

impl Playing {
    pub fn left(self, replies: &[Timed]) {
        let behind = self.answered.borrow().map_or(Duration::ZERO, |at| at.elapsed());
        self.behind.fetch_max(behind.as_millis() as u64, Ordering::Relaxed);
        *held(&self.left) = Some(Instant::now());
        self.stands.send_replace(Some(Stands::of(replies)));
    }

    /// Done once the hero's VM is taken to hang.
    pub async fn hangs(&self) {
        let mut answered = self.answered.clone();
        if answered.wait_for(Option::is_some).await.is_err() {
            pending::<()>().await;
        }
        sleep(HANGS).await;
    }
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Crew {
    /// Of a hero that other seats may come to, or of a game that is one seat's alone.
    pub fn new(kept: bool) -> Arc<Self> {
        Arc::new(Self {
            asked: watch::channel((0, kept)).0,
            runs: Mutex::default(),
            behind: Arc::default(),
            left: Arc::default(),
            mates: Mutex::default(),
            sets: AtomicUsize::new(0),
        })
    }

    /// How many runs the hero was asked for, for as long as it is kept.
    pub fn runs(&self) -> Option<u64> {
        let (runs, kept) = *self.asked.borrow();
        kept.then_some(runs)
    }

    /// The hero is asked for a run, which the others play as well. None once no seat may be with it.
    pub fn plays(&self, steps: &[Step]) -> Option<Playing> {
        self.runs()?;
        let ((says, stands), (tells, answered)) = (watch::channel(None), watch::channel(None));
        held(&self.runs).push(Arc::new(Played {
            steps: steps.to_vec(),
            stands,
            answered: tells,
            short: Mutex::default(),
        }));
        self.asked.send_modify(|(runs, _)| *runs += 1);
        Some(Playing {
            stands: says,
            answered,
            behind: self.behind.clone(),
            left: self.left.clone(),
        })
    }

    /// How many seats keep it beside the one that plays it.
    pub fn seats(&self) -> BTreeSet<u16> {
        held(&self.mates).keys().copied().collect()
    }

    /// The games beside the hero's that its copies may be made of now, which are a run behind at most.
    pub fn mates(&self) -> Vec<Arc<Mate>> {
        let Some(runs) = self.runs() else { return Vec::new() };
        let level = |mate: &&Arc<Mate>| *mate.done.borrow() + 1 >= runs;
        held(&self.mates).values().filter(level).cloned().collect()
    }

    /// Counts a set, so that each goes to another host first of those that are as free.
    pub fn turn(&self) -> usize {
        self.sets.fetch_add(1, Ordering::Relaxed)
    }

    /// Whether a seat's game does not stand after `runs` of the hero's when it should: the others answer some ms after the hero, and
    /// a set made in between is made as soon there.
    pub fn is_late(&self, mate: &Mate, runs: u64) -> bool {
        *mate.done.borrow() != runs && held(&self.left).is_none_or(|at| at.elapsed() >= SOON)
    }

    /// The longest that the hero's VM took over a run once another seat's had played it, in ms.
    pub fn behind(&self) -> u64 {
        self.behind.load(Ordering::Relaxed)
    }

    /// Lets no more seats come, and none play what the hero plays from here on. Answers each that kept it, and the runs it has yet
    /// to stand after ([`Mate::stands`]).
    pub fn part(&self) -> (Mates, u64) {
        self.asked.send_modify(|(_, kept)| *kept = false);
        (std::mem::take(&mut *held(&self.mates)), self.asked.borrow().0)
    }

    /// Waits until no seat may come to it any more.
    pub async fn over(&self) {
        let _ = self.asked.subscribe().wait_for(|(_, kept)| !kept).await;
    }

    /// Has a seat's VM, which stands where the hero stood after `runs`, play on with it. Done once the seats part, or it is let go of
    /// because its game is no longer the hero's: it says why.
    pub async fn join(&self, seat: u16, vm: Arc<Vm>, runs: u64) -> Result<(), String> {
        let done = watch::channel(runs).0;
        let mate = Arc::new(Mate { vm, done });
        held(&self.mates).insert(seat, mate.clone());
        if self.runs().is_none() {
            held(&self.mates).remove(&seat);
            return Ok(());
        }
        let mut asked = self.asked.subscribe();
        for at in runs.. {
            let more = asked.wait_for(|(runs, kept)| *runs > at || !kept).await;
            if !more.is_ok_and(|asked| asked.0 > at) {
                break;
            }
            let played = held(&self.runs)[at as usize].clone();
            let own = mate.vm.run(&played.steps).await;
            let own = own.map(|(replies, _)| Stands::of(&replies)).map_err(|e| e.to_string());
            if own.as_ref().is_ok_and(|own| played.tells(own)) {
                played
                    .answered
                    .send_if_modified(|at| at.is_none() && at.replace(Instant::now()).is_none());
            }
            let hero = played.stands.clone();
            if let Err(why) = same(own, hero).await {
                mate.done.send_replace(u64::MAX);
                held(&self.mates).remove(&seat);
                return Err(why);
            }
            mate.done.send_replace(at + 1);
        }
        Ok(())
    }
}

/// Whether a run left a seat's game as it left the hero's.
async fn same(own: Result<Stands, String>, mut hero: watch::Receiver<Option<Stands>>) -> Result<(), String> {
    let own = own?;
    let hero = hero.wait_for(Option::is_some).await;
    let hero = hero.map_err(|_| "nobody knows how the hero stands")?;
    hero.as_ref().and_then(|hero| own.differs(hero)).map_or(Ok(()), Err)
}
