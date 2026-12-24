//! What a run tells whoever watches it live. Nothing waits for them: an event that finds the channel full, or nobody there, is
//! dropped, so a watcher that must not miss much gives it room for some hundreds.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nethack::machine::Step;
use nethack::rules::Progress;
use serde_json::value::RawValue;
use tokio::sync::mpsc;
use tokio::time::Instant;

/// `at` is the time since the run began, `game` a game's number, from 1 in the order they were begun, and `set` that of a set of
/// copies among its game's, from 1.
#[derive(Clone, Debug)]
pub enum Event {
    /// A game is begun, and its machine asked for. One that goes on from a point or was forked says of which game, and a fork why.
    Born {
        at: Duration,
        game: u32,
        seat: u16,
        of: Option<u32>,
        why: Option<String>,
    },
    /// A game is over, and why: how its hero died, or what the engine ended it for.
    Ended { at: Duration, game: u32, why: String },
    /// A game is won, and how. Its [`Event::Ended`] follows.
    Won { at: Duration, game: u32, how: String },
    /// Where a game stands after a turn of its rules, which may be many of the game's: its status line, and what it is on the way to
    /// in `summary` and `facts`, JSON as the rules write it. `said` is what that turn came to.
    Stands {
        at: Duration,
        game: u32,
        turn: i64,
        hp: i32,
        hp_max: i32,
        summary: String,
        facts: Box<RawValue>,
        said: String,
    },
    /// The rules have run out of good ideas on the way to `goal`.
    Stuck {
        at: Duration,
        game: u32,
        goal: String,
        why: String,
    },
    /// A game asks for `n` copies of itself to try `why` in, a word such as `fish`. A copy that asks for copies adds them to its set.
    Copies {
        at: Duration,
        game: u32,
        set: u64,
        n: usize,
        why: &'static str,
    },
    /// So many copies of a set are made, and begin to play.
    Landed {
        at: Duration,
        game: u32,
        set: u64,
        n: usize,
    },
    /// So many copies of a set are out of it. Those that played to their end and were not picked are told of as the game plays on.
    Lost {
        at: Duration,
        game: u32,
        set: u64,
        n: usize,
        how: Fate,
    },
    /// The game now plays what one copy of the set did. One that won was told of as [`Fate::Died`] before.
    Picked { at: Duration, game: u32, set: u64 },
    /// A moment of a game is saved, and can be gone back to. `key` is the rules' name for it.
    Kept {
        at: Duration,
        game: u32,
        point: u32,
        key: String,
    },
    /// A game goes on from a point that was kept, in place of a new one.
    Restored { at: Duration, game: u32, point: u32 },
}

/// How a copy was lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    /// Its game ended: its hero died, or won.
    Died,
    /// There was no room for it, or its machine failed.
    Refused,
    /// Nobody wanted it any more.
    Dropped,
}

/// The run's end of the channel.
#[derive(Clone)]
pub(crate) struct Watch {
    to: Option<mpsc::Sender<Event>>,
    began: Instant,
}

impl Watch {
    pub fn new(to: Option<mpsc::Sender<Event>>, began: Instant) -> Self {
        Self { to, began }
    }

    /// Makes an event of the time now, if there is somebody to hear it, and room.
    pub fn tell(&self, event: impl FnOnce(Duration) -> Event) {
        if let Some(Ok(place)) = self.to.as_ref().map(|to| to.try_reserve()) {
            place.send(event(self.began.elapsed()));
        }
    }

    pub fn stands(&self, game: u32, p: &Progress, text: &str) {
        self.tell(|at| Event::Stands {
            at,
            game,
            turn: p.turn,
            hp: p.hp,
            hp_max: p.hp_max,
            summary: p.summary.clone(),
            facts: p.facts.clone(),
            said: text.lines().next().unwrap_or_default().to_owned(),
        });
    }

    /// What keeps count of a game's copies; none when nobody watches.
    pub fn tries(&self, game: u32) -> Option<Arc<Tries>> {
        self.to.is_some().then(|| {
            Arc::new(Tries {
                watch: self.clone(),
                game,
                sets: AtomicU64::new(0),
                open: Mutex::default(),
            })
        })
    }
}

/// The copies made of a game since it last played.
pub(crate) struct Tries {
    watch: Watch,
    pub game: u32,
    sets: AtomicU64,
    /// Those not yet lost or picked, and whether the game is over.
    open: Mutex<(Vec<Arc<Mutex<Try>>>, bool)>,
}

/// What a copy played, itself and before it was made of another, and what became of it.
#[derive(Default)]
struct Try {
    set: u64,
    played: Vec<String>,
    /// Whether it was told of as lost or picked.
    told: bool,
    /// Whether nobody holds it any more.
    gone: bool,
    /// Whether its game has played on since.
    late: bool,
}

/// Held by whoever holds the copy.
pub(crate) struct Tried {
    tries: Arc<Tries>,
    it: Arc<Mutex<Try>>,
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Tries {
    /// The number of a new set.
    pub fn next(&self) -> u64 {
        self.sets.fetch_add(1, Ordering::Relaxed) + 1
    }

    pub fn asked(&self, set: u64, n: usize, why: &'static str) {
        let game = self.game;
        self.watch.tell(|at| Event::Copies { at, game, set, n, why });
    }

    pub fn landed(&self, set: u64, n: usize) {
        let game = self.game;
        self.watch.tell(|at| Event::Landed { at, game, set, n });
    }

    pub fn lost(&self, set: u64, n: usize, how: Fate) {
        let game = self.game;
        if n > 0 {
            self.watch.tell(|at| Event::Lost { at, game, set, n, how });
        }
    }

    /// Counts a copy that was made, `of` another or of the game itself.
    pub fn copy(self: &Arc<Self>, set: u64, of: Option<&Tried>) -> Arc<Tried> {
        let mut open = held(&self.open);
        let it = Arc::new(Mutex::new(Try {
            set,
            played: of.map(|of| held(&of.it).played.clone()).unwrap_or_default(),
            late: open.1,
            ..Try::default()
        }));
        open.0.push(it.clone());
        Arc::new(Tried {
            tries: self.clone(),
            it,
        })
    }

    /// The game itself plays `steps`: where they are what a copy played, but for what that was refused, it is the one picked.
    pub fn plays(&self, steps: &[Step]) {
        let open = std::mem::take(&mut held(&self.open).0);
        let same = |one: &Try| {
            let mut played = one.played.iter();
            steps.iter().all(|step| played.any(|p| *p == step.request))
        };
        // Steps that a copy played say what they are to show.
        let copied = steps.first().is_some_and(|step| step.expect.is_some());
        let picked = open.iter().filter(|one| copied && same(&held(one)));
        if let Some(picked) = picked.min_by_key(|one| held(one).played.len()) {
            let mut picked = held(picked);
            picked.told = true;
            let (game, set) = (self.game, picked.set);
            self.watch.tell(|at| Event::Picked { at, game, set });
        }
        let mut dropped: Vec<(u64, usize)> = Vec::new();
        for one in &open {
            let mut one = held(one);
            one.late = true;
            if one.gone && !std::mem::replace(&mut one.told, true) {
                match dropped.last_mut().filter(|(set, _)| *set == one.set) {
                    Some((_, n)) => *n += 1,
                    None => dropped.push((one.set, 1)),
                }
            }
        }
        for (set, n) in dropped {
            self.lost(set, n, Fate::Dropped);
        }
    }

    /// The game is over, and plays on as none of them.
    pub fn over(&self) {
        held(&self.open).1 = true;
        self.plays(&[]);
    }
}

impl Tried {
    pub fn played(&self, requests: impl Iterator<Item = String>) {
        held(&self.it).played.extend(requests);
    }

    pub fn lost(&self, how: Fate) {
        let mut one = held(&self.it);
        if !std::mem::replace(&mut one.told, true) {
            self.tries.lost(one.set, 1, how);
        }
    }
}

impl Drop for Tried {
    fn drop(&mut self) {
        held(&self.it).gone = true;
        if held(&self.it).late {
            self.lost(Fate::Dropped);
        }
    }
}
