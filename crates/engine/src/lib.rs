//! Runs one attempt at a game from its start to its win: the games that are played, the copies in which things are tried first, the
//! points a game that was lost goes on from, and a record of all of it. It knows nothing of NetHack: what to play, what to keep and
//! where to go on is asked of the rules ([`nethack::rules::Rules`]).
//!
//! A game runs in a place of its own, which can be copied as it stands and is called a VM here, whether it is a virtual machine on
//! some host or a process of this one.
//!
//! Whoever runs an attempt gives a [`World`] of two services, and may watch it live:
//!
//! - [`vms::Vms`] is where the VMs are: it makes, copies, asks, saves and deletes them. It may be slow, fail, or lose answers.
//! - [`log::Sink`] is where the record goes: numbered events of the run, and each game's own feed.
//! - [`watch::Event`]s go to a channel, for a display. Nothing waits for it.
//!
//! How a run goes:
//!
//! 1. [`Engine::open`] ends what a crash left, and [`Engine::start`] begins a run of a [`config::Config`]. [`Races`] starts one
//!    after another.
//! 2. The first seat, which is a player, gets a new game. The rules play it turn by turn. In a turn they may ask for copies, try
//!    something in each, and play what came out best in the game itself.
//! 3. A turn may offer a moment to keep as a point. Other seats begin from the first of them.
//! 4. The engine may fork a seat's game as a whole. A fork plays on beside its line for a while, and takes its seat if it stands
//!    higher then, or wins.
//! 5. A seat whose game ended goes on in a fork of it, from a point, or in a new game.
//! 6. The run is over once every seat has won, at its deadline, or when it is stopped. Then nothing of it is left but the record.
//!
//! With rules that allow no copies ([`nethack::rules::Rules::copies`]) none is made, and steps 3 to 5 do not happen: one seat plays
//! one game, and the run ends with it.
//!
//! One task (`run.rs`) decides all this and never waits. Each game lives in a task of its own (`unit.rs`).

mod calls;
pub mod config;
mod crew;
mod doing;
mod engine;
mod feed;
pub mod log;
mod opinion;
mod races;
mod rounds;
mod run;
mod seats;
mod unit;
mod vm;
pub mod vms;
pub mod watch;

pub use doing::measure_lag;
pub use engine::{Engine, Phase, Playing, World};
pub use races::{Races, Refused};
pub use vm::length;
