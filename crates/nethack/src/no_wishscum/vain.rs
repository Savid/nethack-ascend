//! What came to nothing with the Amulet in hand: a look for the stairs up from where its copies have just looked, for this life, and being a cockatrice
//! where nobody turns to stone, for the lives after it too. Each is asked for again after some time.

use serde::{Deserialize, Serialize};

use crate::data::Kind;
use crate::geom::{Place, Square};
use crate::state::State;

/// The lives that go without being a cockatrice where it came to nothing, after which one tries it again.
const RESTS: u8 = 4;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vain {
    look: Option<Look>,
    /// The part of the level that it goes to through the rock to look for the stairs up.
    pub aim: Option<(Place, Square)>,
    duds: Vec<Dud>,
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

/// Sets of copies on a level that turned nobody to stone, and what the hero had for them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Dud {
    /// Whom they were for.
    whom: String,
    place: Place,
    /// The charges of its wands of polymorph, and the scrolls that fill one.
    had: (u32, u32),
    /// The lives that go without, and this one. None after the first time, which may be chance.
    rests: u8,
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
        let Some(look) = self.found.fruitless.look.as_mut().filter(same) else {
            return false;
        };
        look.spared += 1;
        true
    }

    /// Notes that they did.
    pub fn looks_in_vain(&mut self) {
        self.found.fruitless.look = Some(Look {
            place: self.hero.place,
            at: self.hero.at,
            seen: self.mapped(),
            spared: 0,
        });
    }

    fn stakes(&self) -> (u32, u32) {
        (self.pack.charges(Kind::WAN_POLYMORPH), self.fills())
    }

    /// Whether nobody turns to stone here on `whom`'s account, for a hero that has no more bodies than it had for that, and it is not yet time to ask
    /// again.
    pub fn stones_nobody(&self, whom: &str) -> bool {
        let (charges, fills) = self.stakes();
        let here = |d: &Dud| d.place == self.hero.place && d.whom == whom && d.rests > 0;
        let less = |d: &Dud| charges <= d.had.0 && fills <= d.had.1;
        self.found.fruitless.duds.iter().any(|d| here(d) && less(d))
    }

    /// Notes that no copy turned anybody to stone, which gives it up from now on: at once where all died, and else the second time in a row.
    pub fn stoned_nobody(&mut self, whom: &str, died: bool) {
        let before = self
            .found
            .fruitless
            .duds
            .iter()
            .find(|d| d.place == self.hero.place && d.whom == whom);
        // A save from before it spent some is no news.
        let (had, then) = (self.stakes(), before.map_or((0, 0), |d| d.had));
        let dud = Dud {
            whom: whom.to_owned(),
            place: self.hero.place,
            had: (had.0.max(then.0), had.1.max(then.1)),
            rests: if died || before.is_some() { RESTS + 1 } else { 0 },
        };
        self.stoned_some(whom);
        self.found.fruitless.duds.push(dud);
    }

    /// Forgets that nobody did, as somebody has.
    pub fn stoned_some(&mut self, whom: &str) {
        let place = self.hero.place;
        self.found.fruitless.duds.retain(|d| d.place != place || d.whom != whom);
    }

    /// Takes over whom the life before it turned to stone in vain. It looks for the stairs up anew, though the save was made after such a look: on its own
    /// dice the first look of a life found them in 47 of 287 sets where the one before had looked in vain from about there, for 0.4 s each, and a look
    /// repeated in one life in 46 of 1,107.
    pub fn learns_from(&mut self, line: &State) {
        self.found.fruitless = Vain {
            duds: line.found.fruitless.duds.clone(),
            ..Vain::default()
        };
        self.found.fruitless.duds.retain_mut(|d| {
            let once = d.rests == 0;
            d.rests = d.rests.saturating_sub(1);
            once || d.rests > 0
        });
    }
}
