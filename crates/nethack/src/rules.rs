//! What the engine asks of the rules. The engine is written against [`Rules`], so its tests play a game of their own.
//!
//! A run's games and points are an [`Archive`], which the engine keeps in memory and lends to the rules. Methods that take
//! one are pure and quick: they run on the task that owns the run. One that panics is logged, and taken to have no opinion.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use serde::Serialize;
use serde_json::value::RawValue;

use crate::machine::{Clock, Machine, Reply};

pub trait Rules: Send + Sync + 'static {
    type State: Clone + Default + Serialize + Send + Sync + 'static;
    /// Copies' work done ahead for an ask that has not come.
    type Ready: Send + 'static;

    fn image(&self) -> &Image;
    /// Whether a run may play in copies and go back to a save at all.
    fn copies(&self) -> bool;
    /// The run's `app` event, from what [`Image::app`] printed. An error starts no game.
    fn app(&self, printed: &Reply) -> Result<Box<RawValue>, String>;
    /// A kept point's save for readers, from what [`Image::save`] printed; none for a point that gets none.
    fn save(&self, point: &str, printed: &Reply) -> Result<Option<Box<RawValue>>, String>;

    /// Plays one ask.
    fn play(&self, game: Game<Self::State>, ask: Ask, ready: Option<Self::Ready>) -> BoxFuture<'_, Turn<Self::State>>;
    /// The ask that plays a game on by the rules alone: what each game begins with.
    fn lead(&self) -> Ask;
    /// Works ahead, in copies only, on the ask a turn expects next. Dropped unless that ask comes.
    fn prepare(&self, game: Game<Self::State>, ask: Ask) -> BoxFuture<'_, Self::Ready>;

    /// The state a fork starts with, of a game that stands at `state`: the round's `nth`, from 1. All of them, and the game,
    /// go on from the same dice.
    fn forked(&self, state: &Self::State, plan: &str, nth: usize) -> Self::State;

    /// Whether a moment a turn offered is kept, and the points it replaces.
    fn keep(&self, run: &Archive<Self::State>, game: GameId, offer: &Offer) -> Keep;
    /// Points no restore will want.
    fn evict(&self, run: &Archive<Self::State>) -> Vec<Release>;
    /// What the seat of a game that ended plays on from, a point that is [`Kept::Ready`]; none is a new game from the image.
    fn restore(&self, run: &Archive<Self::State>, ended: GameId) -> Option<Restore<Self::State>>;
    /// What a seat's first game starts from, once the run's [`Archive::start`] can be restored.
    fn opening(&self, run: &Archive<Self::State>, start: PointId) -> Restore<Self::State>;
    /// Whether seats that keep one hero between them are to part at a point it is kept at.
    fn parts(&self, state: &Self::State) -> bool;
    /// Seats to move to another line's point, or whose game is as good as dead. Asked every other second, and once a point
    /// can be restored: a seat named again just after its move is moved again.
    fn moves(&self, run: &Archive<Self::State>) -> Vec<Move<Self::State>>;
    /// Why restoring this game's seat would lose something no point holds.
    fn loses(&self, run: &Archive<Self::State>, game: GameId, state: &Self::State) -> Option<String>;

    /// The plan to fork a seat's game for, as often as there is room; none where a fork does not pay.
    fn plan(&self, state: &Self::State) -> Option<String>;
    /// A fork beside the game whose seat it would take; `died` is whether that game died.
    fn compare(&self, line: &Self::State, fork: &Self::State, died: bool) -> Beside;
    /// Whether a fork may take the seat of a game that ended. Where the place itself is the trouble none may, and the seat
    /// restores a point.
    fn heir(&self, run: &Archive<Self::State>, ended: GameId) -> bool;
}

/// What a game's machine is: the snapshot it starts from, and the commands run in it.
#[derive(Clone, Debug)]
pub struct Image {
    pub snapshot: String,
    /// Starts a new game.
    pub start: Vec<String>,
    /// Prints what [`Rules::app`] reads. Run once a run, before its first game starts.
    pub app: Vec<String>,
    /// Runs in each fork and each restore before it plays.
    pub after_fork: Vec<String>,
    /// Prints what [`Rules::save`] reads, with the game as it was kept.
    pub save: Vec<String>,
    /// Ends the game, so that its feed holds its last rows.
    pub stop: Vec<String>,
    /// The directory of its feed: segments of whole rows, `0000000001.ndjson` on.
    pub feed: String,
    /// The loopback port its requests are answered on.
    pub port: u16,
}

/// A game of a run, numbered in the order they were made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GameId(pub u32);

/// A point of a run, numbered in the order they were offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PointId(pub u32);

/// A player of a run, from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Seat(pub u16);

/// A run's games and points. Times are since the run began.
#[derive(Clone, Debug)]
pub struct Archive<S> {
    pub now: Duration,
    /// A random number, new each time the archive is lent.
    pub dice: u64,
    pub seats: u16,
    pub games: BTreeMap<GameId, Line<S>>,
    pub points: BTreeMap<PointId, Point<S>>,
    /// The first view every seat's first game starts from ([`Offer::start`]).
    pub start: Option<PointId>,
}

#[derive(Clone, Debug)]
pub struct Line<S> {
    /// The seat it plays for. A fork holds none until it is adopted.
    pub seat: Seat,
    pub seated: bool,
    pub origin: Origin,
    pub stage: Stage,
    /// Whether it is a fork that has played all it may, and waits to be judged.
    pub over: bool,
    /// The game that took its seat.
    pub successor: Option<GameId>,
    pub born: Duration,
    pub ended: Option<Duration>,
    pub end: Option<End>,
    pub state: Arc<S>,
    pub progress: Progress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    /// From the image, after the seat's game before it, if any.
    Fresh {
        after: Option<GameId>,
    },
    /// From a point, in place of the seat's game before it, if any.
    Restored {
        point: PointId,
        after: Option<GameId>,
    },
    Fork {
        of: GameId,
        call: u64,
        plan: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Starting,
    Playing,
    Ended,
}

/// Where a game stands, as its last turn left it.
#[derive(Clone, Debug)]
pub struct Progress {
    pub turn: i64,
    /// Its standing beside its own forks, compared in order, higher first. The first term is the goals it reached.
    pub rank: Vec<i64>,
    /// Whether a fork that stands so may take its line's seat: its hero is in no danger.
    pub safe: bool,
    pub hp: i32,
    pub hp_max: i32,
    /// A line about it, for logs.
    pub summary: String,
    /// The facts readers are shown.
    pub facts: Box<RawValue>,
    /// The whole row of its `standing` event, written when it changes while the game holds a seat.
    pub standing: Box<RawValue>,
}

#[derive(Clone, Debug)]
pub struct Point<S> {
    pub game: GameId,
    pub key: String,
    pub data: Box<RawValue>,
    pub stage: Kept,
    pub at: Duration,
    pub state: Arc<S>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept {
    Keeping,
    /// Its snapshot is taken, and not yet stored.
    Storing,
    /// It can be restored.
    Ready,
    /// Failed, or released.
    Gone,
}

/// A game as a call finds it.
pub struct Game<S> {
    pub machine: Arc<dyn Machine>,
    pub clock: Arc<dyn Clock>,
    pub state: S,
    pub seat: Seat,
    /// Whether it is its seat's game, rather than a fork of it.
    pub seated: bool,
    /// The number of the call it plays, which its picks name.
    pub call: u64,
}

/// What a game is to play next. The rules make it, and the engine hands it back to them.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub tool: String,
    pub input: serde_json::Value,
}

/// What a call did.
pub struct Turn<S> {
    pub state: S,
    /// What it came to, for the log.
    pub text: String,
    /// None when nothing was played.
    pub progress: Option<Progress>,
    /// The rows of its `pick` events.
    pub picks: Vec<Box<RawValue>>,
    pub end: Option<End>,
    /// The game as it stands now, as a point to restore. The engine keeps it, and makes `fork`, before it plays `next`.
    pub keep: Option<Offer>,
    /// Plans to fork the game for, one fork each. With none, the engine asks for [`Rules::plan`].
    pub fork: Vec<String>,
    /// The ask expected next.
    pub next: Option<Next>,
}

/// How a game ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Won(String),
    Died(String),
    /// Its seat goes on from a point instead.
    Restore(String),
    /// Its process is gone, and no hero died.
    Exited(String),
}

pub enum Next {
    /// Plain: there is nothing to choose.
    Play(Ask),
    /// The rules' own choice, where another might do as well.
    Likely(Ask),
    /// The rules have run out of good ideas. This is the best thing left to try.
    Stuck(Ask, Stuck),
}

/// Why the rules are stuck, for the list of what they have yet to learn. It is counted by its words, so what changes from game
/// to game, such as a square, is best left out of `why`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Stuck {
    pub why: String,
    /// What the game was on the way to.
    pub goal: String,
    pub place: String,
}

/// A moment a turn offers to keep.
#[derive(Clone, Debug)]
pub struct Offer {
    pub key: String,
    /// What readers are told of it.
    pub data: Box<RawValue>,
    /// The run's first view, which every seat starts from.
    pub start: bool,
    /// Offered from a fork too: one the run must not lose.
    pub fork: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Keep {
    pub keep: bool,
    pub release: Vec<Release>,
    /// Something to say of it.
    pub line: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub point: PointId,
    pub why: String,
}

/// A point to play on from.
#[derive(Clone, Debug)]
pub struct Restore<S> {
    pub point: PointId,
    /// What the new game starts with.
    pub state: S,
    /// What is known of the point, for the log; none for one that is as good as a new game.
    pub told: Option<String>,
    /// For the record alone.
    pub short: Option<Short>,
}

/// What a point holds less of than its seat's last game, or than the best other point that could have been taken.
#[derive(Clone, Debug)]
pub struct Short {
    pub other: Option<PointId>,
    pub pieces: Vec<Piece>,
}

/// How many of a piece the point holds, the seat's last game held, and the other point holds.
#[derive(Clone, Debug)]
pub struct Piece {
    pub name: &'static str,
    pub holds: u32,
    pub line: u32,
    pub other: u32,
}

#[derive(Clone, Debug)]
pub struct Move<S> {
    pub seat: Seat,
    pub why: String,
    pub restore: Restore<S>,
}

/// A fork beside its line, as the rules compare them. The engine weighs it with where both stand ([`Progress`]).
#[derive(Clone, Debug, Default)]
pub struct Beside {
    /// What the fork lacks that its line holds: it never takes its place.
    pub trades: Option<String>,
    /// It holds something its line lacks and may not find again, so neither its turn nor its HP counts against it.
    pub gained: bool,
    /// It holds the Amulet, and is further on with it than its line: no number of turns is too many for it.
    pub uncapped: bool,
}
