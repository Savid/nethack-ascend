//! What came to nothing, for the hero and for the lives after it: a look about from where its copies have just looked, and sets of copies that no dice
//! help. Each is asked again after some time.

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::data::{Class, Kind};
use crate::geom::{Branch, Place, Square};
use crate::legs::{climb, planes};
use crate::state::State;

/// The lives that go without a kind of set that came to nothing, after which one tries it again.
const RESTS: u8 = 4;

/// The copies that go down to the Sanctum before the hero does. Where some came near the altar each life sends them again, as it has dice of its own: 6 of
/// 8 such tries brought the Amulet. Where next to none did 2 of 18 were any good, and a Healer made ten in a row for 81 seconds.
pub const DOWN_FIRST: &str = "down first";

/// How near it came on a level to where it goes, how many tries in a row brought it no nearer, and how long those took.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tries {
    near: u8,
    vain: u8,
    took: Duration,
}

/// What a life may try in vain at a place before the next one does better.
enum Limit {
    Tries(u8),
    Time(Duration),
}

impl State {
    /// The places where a hero that finds its gear is worse off by another try from where it stands than by a new life from its save. In some 200 recorded
    /// games that was so nowhere else on the climb: in Orcus' town and on the levels about it both came to the same.
    fn limit(&self) -> Option<(Limit, &'static str)> {
        let bottom = self.dungeon.bottom(Branch::Gehennom);
        let below = [self.dungeon.vibrating(), bottom].contains(&Some(self.hero.place));
        let has = self.pack.relics().amulet;
        match () {
            () if !self.ruleset.finds_gear => None,
            // Of 645 tries with fewer than two in vain behind them 79 came through, and of 577 others 3, one in 470 s. New lives in the same games
            // came up once in 100 s.
            () if climb::in_valley(self) => Some((Limit::Tries(2), "the stairs up of the Valley")),
            // Of 429 looks for the portal after the second two ended with it, in 900 s, and new lives in the same games came on once in 180.
            () if has && self.in_branch(Branch::Planes) && self.depth() == planes::AIR => {
                Some((Limit::Tries(2), "the portal of the Plane of Air"))
            }
            // A Rogue three squares from the stairs that the ritual opened had 34 tries in 178 seconds, and a Barbarian in the rock above the temple 12
            // in 78, where nothing killed them. Tries tell nothing there: 13 took one hero 18 s, and then it was on those stairs.
            () if self.invoked() && !has && below => Some((Limit::Time(Duration::from_secs(20)), "the Amulet")),
            // Of 194 stays on the way to stairs down that it knew of in the Quest five had 20 s without a step nearer to them and two had 30, of which one
            // came there after 75 more and the other never, in 290. A Caveman stood before his for 429: what each try killed made up for it.
            () if self.descends().is_some() => {
                Some((Limit::Time(Duration::from_secs(30)), "the stairs down of the Quest"))
            }
            () => None,
        }
    }

    /// Takes note of a try that began at `from` to come to one of `to`, and whether it `came` there.
    pub fn tried(&mut self, from: Square, to: &[Square], took: Duration, came: bool) {
        if came || self.limit().is_none() {
            self.found.tries = None;
            return;
        }
        let off = |at: Square| to.iter().map(|q| q.dist(at)).min().unwrap_or(0);
        let now = off(self.hero.at);
        let before = self.found.tries.unwrap_or(Tries {
            near: off(from),
            vain: 0,
            took: Duration::ZERO,
        });
        let near = before.near.min(off(from));
        self.found.tries = Some(if now < near {
            Tries {
                near: now,
                vain: 0,
                took: Duration::ZERO,
            }
        } else {
            Tries {
                near,
                vain: before.vain.saturating_add(1),
                took: before.took + took,
            }
        });
    }

    /// Whether its last try brought it no nearer: a save from there is none to begin again from.
    pub fn last_in_vain(&self) -> bool {
        self.found.tries.is_some_and(|t| t.vain > 0)
    }

    /// Why it had better begin again from a save, if it tried in vain for long enough.
    pub fn in_vain(&self) -> Option<String> {
        let tries = self.found.tries?;
        let (limit, what) = self.limit()?;
        let over = match limit {
            Limit::Tries(most) => tries.vain >= most,
            Limit::Time(most) => tries.took >= most,
        };
        over.then(|| format!("nothing brings it nearer to {what}"))
    }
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
    /// Water made water of a potion of gain level.
    #[serde(default)]
    pub washed: bool,
    /// The stacks of scrolls of remove curse that copies read and found sound, and when something had last cursed its pack then.
    #[serde(default)]
    pub sworn: (Option<i64>, Vec<u32>),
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
        let next = |d: &Dud| Dud {
            rests: match d.failed {
                _ if d.once || d.what == DOWN_FIRST && d.rests == 0 => 0,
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
