//! The seam between the rules and the world: a game's process, or a throwaway copy of it.

use std::sync::Arc;
use std::time::Duration;

use futures::future::{BoxFuture, FutureExt, ready};
use serde::{Deserialize, Serialize};

/// What the copies of a race's end are made for, stage by stage. From the climb on, the seat's game that is furthest on keeps its
/// computer to itself, and the others then make none of these. They are the words that the legs ask for their copies by.
pub const LAST: [&[&str]; 4] = [&["sanctum"], &["climb", "rise", "stairs up"], &["planes"], &["astral"]];

/// A game running somewhere, which plays one run at a time. A copy is one too, and is deleted once its last user drops it.
pub trait Machine: Send + Sync {
    /// Plays steps in order, in one request, and answers each one played. It stops after the first that shows something else
    /// than it expects or, expecting nothing, exits with any code but 0; and after any code but 0 and 2: 1 is a request with no
    /// answer or one refused, and from 3 up the game is over. A step that shows what it expects goes on past a code of 2, an
    /// action cut short: the copy it replays did too. So a replay leaves out the steps a copy had refused.
    fn run(&self, steps: Vec<Step>) -> BoxFuture<'_, Result<Vec<Reply>, Lost>>;

    /// Forks `n` copies of the game as it stands, for `why`, a word such as `fish` that readers count them by. Each lands on
    /// its own, so one that is slow or fails holds up no other. A large set lands in parts, and a part nobody waits for any
    /// more is never made. A copy may land before the game is copied: play the game on only once each copy still wanted has
    /// answered a run and the rest are dropped.
    fn fork(&self, n: usize, why: &'static str) -> Vec<BoxFuture<'static, Result<Arc<dyn Machine>, Lost>>>;

    /// One copy of the game for a whole set of `n`, which plays what the copies of that begin with and leaves them behind one after another
    /// ([`Machine::leaves`]). `None` where there is no such thing. It counts as a set of `n`, and is a copy of the game as it stands now.
    fn leads(&self, _n: usize, _why: &'static str) -> Option<BoxFuture<'static, Result<Arc<dyn Machine>, Lost>>> {
        None
    }

    /// Of such a one, the copy `i` of its set: a copy of the game as the others are, that has played what this one has.
    fn leaves(&self, _i: usize) -> BoxFuture<'static, Result<Arc<dyn Machine>, Lost>> {
        ready(Err(Lost::Short)).boxed()
    }

    /// How many copies a set for `why` may ask for now.
    fn room(&self, why: &'static str) -> usize;

    /// How many computers its copies land on.
    fn hosts(&self) -> usize {
        1
    }

    /// Tells that a copy plays no more, though somebody still holds it: another may have its place.
    fn lands(&self) {}

    /// Has a copy's play done beside what waits for it, on a core of its own where there is one. Dropping the future ends it.
    fn apart(&self, play: BoxFuture<'static, ()>) -> BoxFuture<'static, ()> {
        play
    }
}

/// One request to the reader, as JSON, and what a copy that played it saw next.
#[derive(Clone, Debug)]
pub struct Step {
    pub request: String,
    pub expect: Option<Seen>,
}

/// The little that tells a replay it has parted from the copy it replays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub turn: i64,
    pub hp: i32,
    pub x: i16,
    pub y: i16,
}

/// What one step answered.
#[derive(Clone, Debug, Default)]
pub struct Reply {
    pub code: i32,
    /// The reader's reply, and the sections added behind it.
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// The rows of the player's view since its last reply, a line each: with a game's first, all of it.
    pub rows: Vec<u8>,
}

/// A run with no answer.
#[derive(Clone, Debug)]
pub enum Lost {
    /// Nothing was played.
    Refused(String),
    /// It may have played: look before asking again.
    Unknown(String),
    /// No copy, for want of room.
    Short,
}

/// Time as the rules see it. A test's may move with what is played, so that a search ends where it did before.
pub trait Clock: Send + Sync {
    /// Since the run began.
    fn now(&self) -> Duration;
    fn sleep(&self, d: Duration) -> BoxFuture<'static, ()>;
}
