//! Reads a NetHack terminal and plays on it: what the screen says as facts, and what a player asks for as keys.
//!
//! A [`Wire`](link::Wire) carries keys to one game and brings back the bytes it writes to its 80×24 terminal. Over
//! it a [`Play`](play::Play) keeps the screen, remembers the levels the screen has shown, and answers JSON requests:
//! `look`, `send` keys, `go` somewhere by a known route, `rest`, `explore`, `fight`. A walk, a rest or a fight stops
//! at the first thing a player would stop for, such as a prompt, a monster coming into view or lost HP. The answer
//! is a [`Reply`](types::Reply): the view as text, and the same as facts. [`request`] says what each request takes.
//!
//! The crate does no I/O of its own: a game may be a process on a pseudoterminal, or a few bytes as here.
//!
//! ```
//! use screen::link::{Exchange, LinkError, Term, Wire};
//! use screen::play::Play;
//! use screen::request::{handle, parse_request};
//! use screen::types::Tracked;
//!
//! /// A game that shows one small room whatever is typed.
//! struct Still;
//!
//! impl Wire for Still {
//!     fn exchange(&mut self, _keys: &[u8], _wait_ms: u32) -> Result<Exchange, LinkError> {
//!         Ok(Exchange { reset: false, waiting: true })
//!     }
//!     fn output(&self) -> &[u8] {
//!         b"\x1b[H\x1b[2J\x1b[3;5H-----\x1b[4;5H|.@.|\x1b[5;5H-----\
//!           \x1b[24;1HDlvl:1 $:0 HP:12(16) Pw:2(2) AC:6 Xp:1 T:10\x1b[4;7H"
//!     }
//!     fn monsters(&mut self) -> Option<Vec<Tracked>> {
//!         None
//!     }
//! }
//!
//! let mut play = Play::new(Term::over(Still));
//! let look = parse_request(br#"{"cmd":"look"}"#)?;
//! let (reply, _) = handle(&mut play, &look);
//! assert_eq!(reply.facts.hp, Some(12));
//! assert!(reply.text.contains("you: 6,3"));
//! # Ok::<(), String>(())
//! ```
#![forbid(unsafe_code)]
#![cfg_attr(test, allow(clippy::unwrap_used))]

pub mod exec;
pub mod glyphs;
mod level;
pub mod link;
mod observe;
pub mod play;
pub mod request;
pub mod screen;
pub mod types;
mod view;
pub mod vt;

#[cfg(test)]
mod testkit;
