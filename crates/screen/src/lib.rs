//! Reads a NetHack terminal and plays on it: what the screen says as facts, and what a player asks for as keys.
//!
//! A [`Wire`](link::Wire) carries keys to one game and brings back the bytes it writes to its 80×24 terminal. Over
//! it a [`Play`](play::Play) keeps the screen, remembers the levels the screen has shown, and answers JSON requests:
//! `look`, `send` keys, `go` somewhere by a known route, `rest`, `explore`, `fight`. A walk, a rest or a fight stops
//! at the first thing a player would stop for, such as a prompt, a monster coming into view or lost HP. The answer
//! is a [`Reply`](types::Reply): the view as text, and the same as facts. [`request`] says what each request takes.
//!
//! What stands on the screen is all it knows: a wire has no other word on the game.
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
