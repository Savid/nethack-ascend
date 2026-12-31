//! Sets of copies that came to nothing, for the hero and for the lives after it. Each is asked for again after some time.

use serde::{Deserialize, Serialize};

use crate::data::{Class, Kind};
use crate::geom::Place;
use crate::state::State;

/// What came to nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stale {
    /// The sets of copies that no copy came through, in this life or the ones before it.
    #[serde(default)]
    duds: Vec<Dud>,
}

/// A kind of set that no copy came through on a level, and what the hero had for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Dud {
    what: String,
    place: Place,
    had: [u32; 5],
    /// The lives that go without it from now on. None yet in the one that it failed in, which has rules of its own for how often it asks.
    rests: u8,
    /// The turn that it failed on in this life. Asked again on the same one all copies do the same.
    failed: Option<i64>,
}

impl State {
    /// What it has for new wands and bodies, and to teleport by.
    fn means_held(&self) -> [u32; 5] {
        let p = &self.pack;
        let wands = p.items.iter().filter(|i| i.kind.class() == Class::Wand);
        [
            p.charges(Kind::WAN_POLYMORPH),
            p.charges(Kind::WAN_TELEPORTATION),
            self.fills(),
            p.count(Kind::SCR_TELEPORTATION),
            wands.count() as u32,
        ]
    }

    /// Whether such sets came to nothing here in a life before this one, for a hero that had as much for them, and it is not yet time to ask again.
    pub fn is_dud(&self, what: &str) -> bool {
        let has = self.means_held();
        let less = |d: &Dud| has.iter().zip(&d.had).all(|(now, then)| now <= then);
        let on = |d: &&Dud| d.what == what && d.place == self.hero.place;
        let now = Some(self.hero.turn);
        let mut here = self.found.stale.duds.iter().filter(on);
        here.any(|d| less(d) && (d.rests > 0 || d.failed == now))
    }

    /// Notes that no copy of such sets came through.
    pub fn notes_dud(&mut self, what: &str) {
        let (place, turn, had) = (self.hero.place, self.hero.turn, self.means_held());
        self.found.stale.duds.retain(|d| d.what != what || d.place != place);
        self.found.stale.duds.push(Dud {
            what: what.to_owned(),
            place,
            had,
            rests: 0,
            failed: Some(turn),
        });
    }

    /// Takes over what the life before it found to come to nothing.
    pub fn learns_from(&mut self, line: &State) {
        /// The lives that go without such a set, after which one tries it again.
        const RESTS: u8 = 4;
        let next = |d: &Dud| Dud {
            rests: if d.failed.is_some() {
                RESTS
            } else {
                d.rests.saturating_sub(1)
            },
            failed: None,
            ..d.clone()
        };
        self.found.stale.duds = line.found.stale.duds.iter().map(next).filter(|d| d.rests > 0).collect();
    }
}
