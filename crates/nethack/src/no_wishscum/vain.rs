//! What came to nothing with the Amulet in hand, for the hero and for the lives after it: a look for the stairs up from where its copies have just
//! looked. It is asked for again after some time.

use serde::{Deserialize, Serialize};

use crate::geom::{Place, Square};
use crate::state::State;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vain {
    look: Option<Look>,
    /// The part of the level that it goes to through the rock to look for the stairs up.
    pub aim: Option<(Place, Square)>,
}

/// The last look of its copies through the rock of a level that found no stairs up.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Look {
    place: Place,
    at: Square,
    /// The squares of the level that were known after it.
    seen: i64,
    /// How often it was not repeated since.
    spared: u8,
}

impl State {
    /// Whether its copies looked for the stairs up in vain from about here, and next to nothing was seen since. Then the hero goes on its way first.
    /// Counts how often that was so, as other dice may do in the end.
    pub fn looked_here(&mut self) -> bool {
        const NEAR: u8 = 10;
        const NEW: i64 = 20;
        const SPARED: u8 = 6;
        let (place, at, seen) = (self.hero.place, self.hero.at, self.mapped());
        let same = |l: &&mut Look| l.place == place && l.at.dist(at) < NEAR && seen < l.seen + NEW && l.spared < SPARED;
        let Some(look) = self.found.vain.look.as_mut().filter(same) else {
            return false;
        };
        look.spared += 1;
        true
    }

    /// Notes that they did.
    pub fn looks_in_vain(&mut self) {
        self.found.vain.look = Some(Look {
            place: self.hero.place,
            at: self.hero.at,
            seen: self.mapped(),
            spared: 0,
        });
    }

    /// Takes over what the life before it found to come to nothing.
    pub fn learns_from(&mut self, line: &State) {
        self.found.vain.clone_from(&line.found.vain);
    }
}
