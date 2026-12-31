//! What came to nothing, for the hero and for the lives after it: a look about from where its copies have just looked, and sets of copies that no dice
//! help. Each is asked again after some time.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::data::{Class, Kind};
use crate::geom::{Place, Square};
use crate::state::{Form, State};

/// The lives that go without a kind of set that came to nothing, after which one tries it again.
const RESTS: u8 = 4;

/// The copies that go down to the Sanctum before the hero does. Each life has dice of its own for them, and of 47 later tries 14 brought the Amulet, one
/// for every 70 seconds, where 6 of 80 lives that went down by themselves did, one for every 180. But 23 more in two games brought nobody there, in 125
/// seconds: from one save they are sent twice in one body.
pub const DOWN_FIRST: &str = "down first";

/// How often they came to nothing for the lives from one save, by the body that the hero had.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Downs {
    /// Where and when that save was made.
    save: Option<(Place, i64)>,
    vain: Vec<(Option<Form>, u8)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stale {
    /// The last look for a way on that found none, which the lives after it need not repeat.
    look: Option<Look>,
    /// The part of the level that it goes to through the rock to look for the stairs up.
    pub aim: Option<(Place, Square)>,
    /// The scrolls and the wands of polymorph that it had as it last laid paper for charges on a new level.
    pub stake: Option<(u32, u32)>,
    /// It drank its last cursed potion of gain level below Orcus' town, as nothing else led on ([`State::rises_on`]).
    #[serde(default)]
    pub drunk: bool,
    /// From where it looked for columns of the level that nobody had seen, and how often.
    #[serde(default)]
    pub slits: Vec<(Place, Square, u8)>,
    /// The parts of the level that it dug for, with no way known to what it was after.
    #[serde(default)]
    pub dug: Option<(Place, Vec<Square>)>,
    /// How often its copies went down to the Sanctum in vain.
    #[serde(default)]
    downs: Downs,
    /// Water made water of a potion of gain level.
    #[serde(default)]
    pub washed: bool,
    /// The sets of copies that no copy came through, in this life or the ones before it.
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

    /// Takes the boulders beside it for shut, where it pushed one in vain. Copies learn that for themselves alone, so that each new set pushed at the same
    /// one: a Monk with something behind hers stood on one square of the Valley for 121 s. Only a xorn goes through one, a giant over it, and a pack of
    /// next to nothing past it (`hack.c` `could_move_onto_boulder`).
    pub fn wedges(&mut self, said: &[String]) {
        let vain = |m: &String| m.contains("boulder, but in vain") || m.contains("why you cannot move it");
        if self.burrows() || !said.iter().any(vain) {
            return;
        }
        let (place, at, turn) = (self.hero.place, self.hero.at, self.hero.turn);
        for q in self.boulders().into_iter().filter(|q| q.beside(at)) {
            Arc::make_mut(&mut self.dungeon).firm(place, q);
            self.found.wedged.push((place, q, turn));
        }
    }

    /// Tries them again after some time, as who stood behind one may have gone.
    pub fn unwedges(&mut self) {
        const SHUT: i64 = 20;
        let turn = self.hero.turn;
        let all = std::mem::take(&mut self.found.wedged).into_iter();
        let (old, new): (Vec<_>, Vec<_>) = all.partition(|(_, _, t)| turn >= t + SHUT);
        self.found.wedged = new;
        for (place, q, _) in old {
            Arc::make_mut(&mut self.dungeon).loose(place, q);
        }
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

    /// Whether copies went down to the Sanctum in vain so often from the save that this life began from, in the body that it has, that it goes by itself.
    pub fn goes_down_itself(&self) -> bool {
        const TRIES: u8 = 2;
        let is = |(form, n): &(Option<Form>, u8)| *form == self.hero.form && *n >= TRIES;
        self.found.stale.downs.vain.iter().any(is)
    }

    /// Notes that they did once more.
    pub fn sent_down_in_vain(&mut self) {
        self.notes_dud(DOWN_FIRST);
        let form = self.hero.form;
        let vain = &mut self.found.stale.downs.vain;
        match vain.iter_mut().find(|(f, _)| *f == form) {
            Some((_, n)) => *n = n.saturating_add(1),
            None => vain.push((form, 1)),
        }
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

    /// Whether such sets came to nothing here at all, in this life or one shortly before it.
    pub fn came_to_nothing(&self, what: &str) -> bool {
        let is = |d: &Dud| d.what == what && d.place == self.hero.place;
        self.found.stale.duds.iter().any(is)
    }

    /// Whether they are given up here for the lives to come.
    pub fn gave_up(&self, what: &str) -> bool {
        self.gave_up_at(what, self.hero.place)
    }

    /// Whether they are on some level.
    pub fn gave_up_at(&self, what: &str, place: Place) -> bool {
        let is = |d: &Dud| d.what == what && d.place == place && d.rests > 0;
        self.found.stale.duds.iter().any(is)
    }

    /// Forgets that such sets came to nothing here, as one came through.
    pub fn clears_dud(&mut self, what: &str) {
        let place = self.hero.place;
        self.found.stale.duds.retain(|d| d.what != what || d.place != place);
    }

    /// Takes over what the life before it found to come to nothing.
    pub fn learns_from(&mut self, line: &State) {
        self.holds_on(line);
        self.found.stale.look.clone_from(&line.found.stale.look);
        let save = Some((self.hero.place, self.hero.turn));
        self.found.stale.downs = match &line.found.stale.downs {
            downs if downs.save == save => downs.clone(),
            _ => Downs { save, vain: Vec::new() },
        };
        let next = |d: &Dud| Dud {
            rests: match d.failed {
                _ if d.once || d.what == DOWN_FIRST => 0,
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
