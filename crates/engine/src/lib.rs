//! Runs one attempt at a game from its start to its win: the games that are played, the copies in which things are tried first, the
//! points a game that was lost goes on from, and a record of all of it. It knows nothing of NetHack: what to play, what to keep and
//! where to go on is asked of the rules ([`nethack::rules::Rules`]).
//!
//! A game runs in a place of its own, which can be copied as it stands and is called a VM here, though it is a process of this machine
//! ([`vms::Vms`]). An attempt is given that, a channel for its record ([`log::Row`]), and perhaps one for a display ([`watch::Event`]).
//!
//! How a run goes:
//!
//! 1. It begins with one new game, the line. The rules play it turn by turn. In a turn they may ask for copies, try something in each,
//!    and play what came out best in the game itself.
//! 2. A turn may offer a moment to keep as a point.
//! 3. The engine may fork the line's game as a whole. A fork plays on beside the line for a while, and becomes the line if it stands
//!    higher then, or wins.
//! 4. A line whose game ended goes on in a fork of it, from a point, or in a new game.
//! 5. The run is over once the line has won, at its deadline, or when it is stopped.
//!
//! With rules that allow no copies ([`nethack::rules::Rules::copies`]) none is made, and steps 2 to 4 do not happen: the run ends with
//! its one game.
//!
//! One task (`run.rs`) decides all this and never waits. Each game lives in a task of its own (`unit.rs`).
//!
//! The rules are written for several players, who are called seats there. Here there is one, and a game that is `seated` is the line's.

mod calls;
pub mod config;
mod doing;
mod engine;
mod line;
pub mod log;
mod opinion;
mod rounds;
mod run;
mod unit;
mod vm;
pub mod vms;
pub mod watch;

pub use engine::{Playing, World, start};
