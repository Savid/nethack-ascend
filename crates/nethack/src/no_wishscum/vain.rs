//! What came to nothing, for the hero and for the lives after it: a look about from where its copies have just looked, and sets of copies that no dice
//! help. Each is asked again after some time.

use serde::{Deserialize, Serialize};

use crate::data::{Class, Kind};
use crate::geom::{Place, Square};
use crate::state::State;

/// The lives that go without a kind of set that came to nothing, after which one tries it again.
const RESTS: u8 = 4;

/// What came to nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stale {
    /// The last look for a way on that found none, which the lives after it need not repeat.
    #[serde(default)]
    look: Option<Look>,
    /// The part of the level that it goes to through the rock to look for the stairs up.
    #[serde(default)]
    pub aim: Option<(Place, Square)>,
    /// The sets of copies that no copy came through, in this life or the ones before it.
    #[serde(default)]
    duds: Vec<Dud>,
}

/// The last look of its copies about a level for a way on that found none.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Look {
    place: Place,
    /// Whether it was for a way up.
    up: bool,
    at: Square,
    /// The squares of the level that were known after it.
    seen: i64,
    /// How often it was not repeated since.
    spared: u8,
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
    /// Whether that was once, and no more than chance: another time in a row it is given up.
    #[serde(default)]
    once: bool,
}

impl State {
    /// Whether its copies looked for a way up or down in vain from about here, and next to nothing was seen since. Then the hero goes on its way first.
    /// Counts how often that was so, as other dice may do in the end.
    pub fn looked_here(&mut self, up: bool) -> bool {
        const NEAR: u8 = 10;
        const NEW: i64 = 20;
        const SPARED: u8 = 6;
        let (place, at, seen) = (self.hero.place, self.hero.at, self.mapped());
        let same = |l: &&mut Look| {
            (l.place, l.up) == (place, up) && l.at.dist(at) <= NEAR && seen < l.seen + NEW && l.spared < SPARED
        };
        let Some(look) = self.found.stale.look.as_mut().filter(same) else {
            return false;
        };
        look.spared += 1;
        true
    }

    /// Notes that they did.
    pub fn looks_in_vain(&mut self, up: bool) {
        self.found.stale.look = Some(Look {
            place: self.hero.place,
            up,
            at: self.hero.at,
            seen: self.mapped(),
            spared: 0,
        });
    }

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
            once: false,
        });
    }

    /// Notes that no copy of such sets came through, which gives them up from now on, in this life too: at once where all died, and else the second time
    /// in a row.
    pub fn gives_up(&mut self, what: &str, died: bool) {
        let place = self.hero.place;
        let is = |d: &&Dud| d.what == what && d.place == place;
        let before = self.found.stale.duds.iter().find(is).cloned();
        self.notes_dud(what);
        let Some(dud) = self.found.stale.duds.last_mut() else {
            return;
        };
        dud.once = !died && before.is_none();
        dud.rests = if dud.once { 0 } else { RESTS };
        // A save from before it spent some is no news.
        for (had, then) in dud.had.iter_mut().zip(before.iter().flat_map(|d| d.had)) {
            *had = then.max(*had);
        }
    }

    /// Whether they are given up here for the lives to come.
    pub fn gave_up(&self, what: &str) -> bool {
        let is = |d: &Dud| d.what == what && d.place == self.hero.place && d.rests > 0;
        self.found.stale.duds.iter().any(is)
    }

    /// Forgets that such sets came to nothing here, as one came through.
    pub fn clears_dud(&mut self, what: &str) {
        let place = self.hero.place;
        self.found.stale.duds.retain(|d| d.what != what || d.place != place);
    }

    /// Takes over what the life before it found to come to nothing.
    pub fn learns_from(&mut self, line: &State) {
        // Where that life found the stairs up after all, the next one looks for them at once.
        let found = |l: &Look| l.up && line.dungeon.level(l.place).is_some_and(|l| l.up().is_some());
        self.found.stale.look = line.found.stale.look.clone().filter(|l| !found(l));
        let next = |d: &Dud| Dud {
            rests: match d.failed {
                _ if d.once => 0,
                Some(_) => RESTS,
                None => d.rests.saturating_sub(1),
            },
            failed: None,
            ..d.clone()
        };
        self.found.stale.duds = line
            .found
            .stale
            .duds
            .iter()
            .map(next)
            .filter(|d| d.rests > 0 || d.once)
            .collect();
    }
}
