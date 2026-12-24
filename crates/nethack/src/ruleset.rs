//! What a hero may do, and what she does next: one [`Ruleset`] for each way to play the game.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::call::{self, Decision};
use crate::one_life;
use crate::play::Halt;
use crate::state::State;

pub struct Ruleset {
    pub name: &'static str,
    /// May she play in copies, and go back to a save?
    pub copies: bool,
    /// May copies be used to try for a wish, or to pick the best of many new levels?
    pub wish_fishing: bool,
    /// What she does next. It is asked again before the move is played, without how the last one went: the move has to follow from the
    /// state alone, and how the last one went may only lead to [`Decision::Stuck`].
    pub next: fn(&State, Option<&Result<(), Halt>>) -> Decision,
}

/// Everything goes: the fastest way there is.
pub const ANY: Ruleset = Ruleset {
    name: "any%",
    copies: true,
    wish_fishing: true,
    next: call::next,
};

/// One game, played once.
pub const ONE_LIFE: Ruleset = Ruleset {
    name: "one-life",
    copies: false,
    wish_fishing: false,
    next: one_life::next,
};

/// All there are: a state written down holds only the name of its own.
pub const ALL: [&Ruleset; 2] = [&ANY, &ONE_LIFE];

impl Ruleset {
    pub fn named(name: &str) -> Option<&'static Ruleset> {
        ALL.into_iter().find(|r| r.name == name)
    }
}

impl Default for &'static Ruleset {
    fn default() -> Self {
        &ANY
    }
}

impl fmt::Debug for Ruleset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

pub fn write<S: Serializer>(r: &&'static Ruleset, s: S) -> Result<S::Ok, S::Error> {
    r.name.serialize(s)
}

pub fn read<'de, D: Deserializer<'de>>(d: D) -> Result<&'static Ruleset, D::Error> {
    let name = String::deserialize(d)?;
    Ruleset::named(&name).ok_or_else(|| serde::de::Error::custom(format!("no ruleset is called {name}")))
}
