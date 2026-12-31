//! What a hero may do, and what she does next: one [`Ruleset`] for each way to play the game.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::call::{self, Decision};
use crate::conduct::{Conduct, Conducts};
use crate::kit::Goal;
use crate::no_wishscum;
use crate::one_life;
use crate::play::Halt;
use crate::state::State;

pub struct Ruleset {
    pub name: &'static str,
    /// What it allows or not, for somebody who never heard of it. With the name it has no more than 43 letters. Past 25 of them the poster of
    /// a game that is over leaves it out.
    pub means: &'static str,
    /// May she play in copies, and go back to a save?
    pub copies: bool,
    /// May copies be used to try for a wish, or to pick the best of many new levels? A no-wishscum hero's may do the latter from the ritual on.
    pub wish_fishing: bool,
    /// Is the hero's gear what is found on the way, with no wish to count on?
    pub finds_gear: bool,
    /// Does the hero go in its own body, and change shape only in an emergency? There are two kinds: its life would end ([`State::perishes`]), or it stands
    /// before a place that it can't pass otherwise ([`State::ferries`]). Once nobody is near it heals and goes back to its own ([`State::reverts`]).
    pub own_body: bool,
    /// What the hero works toward, in order.
    pub goals: &'static [Goal],
    /// What of NetHack she does without.
    pub conducts: Conducts,
    /// What she does next. It is asked again before the move is played, without how the last one went: the move has to follow from the
    /// state alone, and how the last one went may only lead to [`Decision::Stuck`].
    pub next: fn(&State, Option<&Result<(), Halt>>) -> Decision,
    /// The parts of the way, for whoever watches. They may end in another order than they stand here.
    pub legs: &'static [Leg],
}

/// A part of the way, in words for somebody who never saw NetHack.
pub struct Leg {
    /// In capitals, and no more than 12 of them.
    pub name: &'static str,
    /// What goes on in it, in no more than 45 letters.
    pub says: &'static str,
    pub ends: Ends,
    /// What is reached on the way through it, for a list with room for more than its name.
    pub steps: &'static [(Goal, &'static str)],
    /// What a picture of it shows, where there is one.
    pub art: Option<Art>,
}

impl Leg {
    /// All that is reached on the way through it.
    pub fn goals(&self) -> impl Iterator<Item = Goal> {
        let ends = match self.ends {
            Ends::With(goals) => goals,
            Ends::Out => &[],
        };
        self.steps.iter().map(|(goal, _)| *goal).chain(ends.iter().copied())
    }
}

/// What ends a [`Leg`]. A win ends all of them.
pub enum Ends {
    /// All of these are reached.
    With(&'static [Goal]),
    /// The Amulet is out of the dungeon.
    Out,
}

/// What themes have pictures of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Art {
    /// The hero, in what is worn.
    Hero,
    /// The bell, the candelabrum and the book.
    Relics,
    Amulet,
    /// The way up.
    Climb,
    Gods,
}

const RELICS: Leg = Leg {
    name: "3 RELICS",
    says: "Each relic is held by a boss",
    ends: Ends::With(&[Goal::Bell, Goal::Candelabrum, Goal::Book]),
    steps: &[
        (Goal::Bell, "The bell"),
        (Goal::Candelabrum, "Candelabrum"),
        (Goal::Book, "The book"),
    ],
    art: Some(Art::Relics),
};
const AMULET: Leg = Leg {
    name: "THE AMULET",
    says: "It lies in a temple at the bottom",
    ends: Ends::With(&[Goal::Amulet]),
    steps: &[
        (Goal::Square, "Secret spot"),
        (Goal::Invocation, "Open the way"),
        (Goal::Amulet, "The Amulet"),
    ],
    art: Some(Art::Amulet),
};
const GODS: Leg = Leg {
    name: "THE GODS",
    says: "Three altars, and one is the right god's",
    ends: Ends::With(&[Goal::Ascension]),
    steps: &[],
    art: Some(Art::Gods),
};

const GEAR: Leg = Leg {
    name: "GEAR UP",
    says: "Copies try for wishes: armor, weapons, magic",
    ends: Ends::With(&[Goal::Gear]),
    steps: &[
        (Goal::Wish, "First wish"),
        (Goal::Xl, "Grow strong"),
        (Goal::Kit, "Armor"),
        (Goal::Gear, "Supplies"),
    ],
    art: Some(Art::Hero),
};
const BOSSES: Leg = Leg {
    steps: &[
        (Goal::Bell, "The bell"),
        (Goal::Valley, "Into hell"),
        (Goal::Candelabrum, "Candelabrum"),
        (Goal::Book, "The book"),
    ],
    ..RELICS
};
const CLIMB: Leg = Leg {
    name: "CLIMB OUT",
    says: "Copies race the Amulet up to the surface",
    ends: Ends::Out,
    steps: &[],
    art: Some(Art::Climb),
};

/// Everything goes: the fastest way there is.
pub const ANY: Ruleset = Ruleset {
    name: "any%",
    means: "anything goes",
    copies: true,
    wish_fishing: true,
    finds_gear: false,
    own_body: false,
    goals: &Goal::ALL,
    conducts: Conducts::of(&[]),
    next: call::next,
    legs: &[GEAR, BOSSES, AMULET, CLIMB, GODS],
};

/// The same with bare hands, bare skin and nothing to eat that comes of an animal.
pub const UNARMED_NAKED_VEGAN: Ruleset = Ruleset {
    name: "unarmed-naked-vegan",
    means: "no weapon, armor or meat",
    conducts: Conducts::of(&[Conduct::Weaponless, Conduct::Nudist, Conduct::Vegan]),
    legs: &[
        Leg {
            says: "Copies try for wishes: rings, wands, potions",
            steps: &[
                (Goal::Wish, "First wish"),
                (Goal::Xl, "Grow strong"),
                (Goal::Kit, "Magic"),
                (Goal::Gear, "Supplies"),
            ],
            ..GEAR
        },
        BOSSES,
        AMULET,
        CLIMB,
        GODS,
    ],
    ..ANY
};

/// One game, played once.
pub const ONE_LIFE: Ruleset = Ruleset {
    name: "one-life",
    means: "no second try",
    copies: false,
    wish_fishing: false,
    finds_gear: false,
    own_body: false,
    goals: &Goal::ALL,
    conducts: Conducts::of(&[]),
    next: one_life::next,
    legs: &[
        Leg {
            name: "GO DOWN",
            says: "The hero looks each level over and goes down",
            ends: Ends::With(&[Goal::Valley]),
            steps: &[],
            art: None,
        },
        RELICS,
        AMULET,
        Leg {
            name: "CLIMB OUT",
            says: "The Amulet has to go up to the surface",
            ends: Ends::Out,
            steps: &[],
            art: Some(Art::Climb),
        },
        GODS,
    ],
};

/// Copies, and no wish but what a game grants by itself. Copies may help with what pays out once in a game: the last wish of the Castle's wand,
/// Excalibur and the first gift at an altar. They never help with what can be tried again and again for more.
pub const NO_WISHSCUM: Ruleset = Ruleset {
    name: "no-wishscum",
    means: "no fishing for wishes",
    copies: true,
    wish_fishing: false,
    finds_gear: true,
    own_body: false,
    goals: &no_wishscum::GOALS,
    conducts: Conducts::of(&[]),
    next: no_wishscum::next,
    legs: &[
        Leg {
            name: "GROW STRONG",
            says: "The hero lives off what the dungeon holds",
            ends: Ends::With(&[Goal::Xl]),
            steps: &[],
            art: Some(Art::Hero),
        },
        Leg {
            name: "THE CASTLE",
            says: "A chest in one of its towers holds a wand",
            ends: Ends::With(&[Goal::Wand]),
            steps: &[],
            art: None,
        },
        RELICS,
        AMULET,
        Leg {
            name: "CLIMB OUT",
            says: "Copies race the Amulet up to the surface",
            ends: Ends::Out,
            steps: &[],
            art: Some(Art::Climb),
        },
        GODS,
    ],
};

/// The same for a hero that stays in its own body: it wishes for what lasts, and all its armor stays on.
pub const NO_WISHSCUM_OWN: Ruleset = Ruleset {
    own_body: true,
    ..NO_WISHSCUM
};

/// All there are: a state written down holds only the name of its own.
pub const ALL: [&Ruleset; 4] = [&ANY, &UNARMED_NAKED_VEGAN, &NO_WISHSCUM_OWN, &ONE_LIFE];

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
