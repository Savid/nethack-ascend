//! What a run tells whoever watches it live. Nothing waits for them: an event that finds the channel full, or nobody there, is
//! dropped, so a watcher that must not miss much gives it room for some hundreds.

use serde_json::value::RawValue;

/// Games are told by their numbers, from 1 in the order they were begun.
#[derive(Clone, Debug)]
pub enum Event {
    /// Where a game stands after a turn of its rules, which may be many of the game's: JSON as the rules write it.
    Stands {
        game: u32,
        facts: Box<RawValue>,
    },
    Ended {
        game: u32,
    },
    /// A game goes on from a point that was kept.
    Restored,
}
