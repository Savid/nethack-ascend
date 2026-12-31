//! What the player's view last showed of a level, under what the rules make of it: [`Level`] keeps beside it what copies and NetHack's own
//! maps tell.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{Cell, Door, Level, Stairs, Terrain, Trap, TrapKind, as_text, published};
use crate::geom::{Branch, CELLS, Square};
use crate::state::shown::Ground;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Sight {
    #[serde(with = "as_text")]
    cells: Vec<Cell>,
    traps: Vec<Trap>,
    boulders: Vec<(u32, Square)>,
    stairs: Vec<Stairs>,
    /// Whether more was seen of it since it was last asked for its name.
    pub news: bool,
    /// The cells play has changed once they were seen, but for the doors and corridors it found.
    changed: BTreeSet<u16>,
    /// Those doors, and those corridors.
    found: BTreeSet<u16>,
}

pub(super) const CORRIDOR: u8 = 24;
/// A way somebody found that this game does not show.
pub(super) const HIDDEN: Cell = Cell { typ: 14, flags: 0 };

/// The Castle's bridge, let down.
const LOWERED: Cell = Cell { typ: 34, flags: 0 };

fn secret(t: Terrain) -> bool {
    matches!(t, Terrain::SecretDoor | Terrain::SecretCorridor)
}

impl Sight {
    pub fn blank() -> Sight {
        Sight {
            cells: vec![Cell::UNSEEN; CELLS],
            traps: Vec::new(),
            boulders: Vec::new(),
            stairs: Vec::new(),
            news: false,
            changed: BTreeSet::new(),
            found: BTreeSet::new(),
        }
    }
}

impl Cell {
    /// Whether it is a door or a corridor.
    fn way(self) -> bool {
        self.typ == CORRIDOR || matches!(self.terrain(), Terrain::Door(_))
    }
}

impl Level {
    /// Takes in whose an altar is.
    pub(super) fn belongs(&mut self, at: Square, whose: i8) {
        let altar = Cell::new(32, 1 << (whose + 1));
        (self.cells[at.cell()], self.sight.cells[at.cell()]) = (altar, altar);
    }

    pub(super) fn broken_sink(&mut self, at: Square) {
        let fountain = Cell::new(28, 0);
        (self.cells[at.cell()], self.sight.cells[at.cell()]) = (fountain, fountain);
    }

    /// Takes in what the player's view shows of the ground. `finds` says that the hero found a hidden way.
    pub(super) fn ground(&mut self, g: Ground, finds: bool) {
        let mut now: Vec<u16> = Vec::new();
        for (i, new) in g.cells {
            // The dark part of a room is drawn as rock once it is out of sight.
            if new.terrain() == Terrain::Rock && !self.sight.cells[usize::from(i)].solid() {
                continue;
            }
            // Those of the Astral Plane are drawn as nobody's. One drawn as somebody's is a mimic, always a neutral altar: a Tourist who
            // stood by one took it for her own god's, and all three others for other gods'.
            if self.place.branch == Branch::Planes && new.altar().is_some() {
                continue;
            }
            // All altars of the Astral Plane are drawn alike, whatever a look told of one.
            if new.typ == 32 && new.altar().is_none() && self.sight.cells[usize::from(i)].altar().is_some() {
                continue;
            }
            let old = std::mem::replace(&mut self.sight.cells[usize::from(i)], new);
            now.push(i);
            // No Plane has a corridor but where somebody dug, seen before or not.
            if self.place.branch == Branch::Planes && new.typ == CORRIDOR {
                self.sight.changed.insert(i);
                continue;
            }
            let door = matches!((old.terrain(), new.terrain()), (Terrain::Door(_), Terrain::Door(_)));
            if old == Cell::UNSEEN || old.typ == new.typ || door {
                continue;
            }
            // What is dug has no door.
            let found = match (old.terrain(), new.terrain()) {
                (Terrain::Wall, Terrain::Door(door)) => !matches!(door, Door::None | Door::Broken),
                (Terrain::Rock, Terrain::Floor) => finds && new.typ == CORRIDOR,
                _ => false,
            };
            let set = if found {
                &mut self.sight.found
            } else {
                &mut self.sight.changed
            };
            set.insert(i);
        }
        // The moat shows nothing that lies in it (`display.h` `covers_objects`), so what shows a thing there is the bridge let down. The game still draws the
        // water under it to who saw no bare bridge: a boulder lay on one, it passed for broken down, and a Priest stood before it for 53 s.
        if self.special == "castle" && !g.topped.is_empty() {
            let spans = self.places("drawbridge");
            for i in g.topped.iter().filter(|at| spans.contains(at)).map(|at| at.cell()) {
                if matches!(
                    self.sight.cells[i].terrain(),
                    Terrain::Unseen | Terrain::Water | Terrain::Raised
                ) {
                    self.sight.cells[i] = LOWERED;
                    now.push(i as u16);
                }
            }
        }
        // A portal goes nowhere, whatever is drawn over it: a vortex on Air had swallowed the hero, and she knew the way no more.
        // Only on Water does it drift with its bubble.
        // A Wizard knew twelve on his Quest that has one: there, ground that is seen has none.
        let stays =
            |t: &Trap| t.kind == TrapKind::MagicPortal && self.special != "water" && self.place.branch != Branch::Quest;
        let gone = |t: &Trap| g.bare.contains(&t.at) && !stays(t);
        let left = self.sight.traps.iter().filter(|t| !gone(t)).copied().collect();
        self.sight.traps = left;
        for t in g.traps {
            let i = t.at.cell();
            now.push(i as u16);
            if self.sight.cells[i] == Cell::UNSEEN {
                self.sight.cells[i] = Cell { typ: 25, flags: 0 };
            }
            if self.sight.traps.iter().any(|k| k.at == t.at && k.kind == t.kind) {
                continue;
            }
            self.sight.traps.retain(|k| k.at != t.at);
            self.sight.traps.push(t);
        }
        self.sight.boulders.retain(|b| !g.whole && !g.clear.contains(&b.1));
        self.boulders.retain(|_| !g.whole);
        for b in g.boulders {
            now.push(b.1.cell() as u16);
            self.sight.boulders.retain(|k| k.1 != b.1);
            self.sight.boulders.push(b);
        }
        now.extend(g.clear.iter().map(|s| s.cell() as u16));
        // What only a thing was seen on says nothing of its ground.
        now.retain(|i| self.sight.cells[usize::from(*i)] != Cell::UNSEEN);
        let mut taken = Vec::new();
        if let Some(stairs) = g.stairs {
            now.extend(stairs.iter().map(|s| s.at.cell() as u16));
            taken.extend(stairs.iter().filter_map(|s| Some((s.at, s.to?))));
            self.sight.stairs = stairs.into_iter().map(|s| Stairs { to: None, ..s }).collect();
        }
        // On stairs that somebody took these show for a mimic (`makemon.c` `set_mimic_sym`). A Healer took one on the ladder down from Vlad's
        // throne for an altar, and stood up there till his game was stopped. A hole that was dug is among them, and gives way to floor.
        // And the ground under a thing or a monster is told as floor. A Healer whose copies had found the only stairs down from the Wizard's first level forgot
        // them as he saw what lay there, and looked for them for nine minutes.
        let hidden = |s: &Stairs| {
            let shown = self.sight.cells[s.at.cell()].terrain();
            let turned = self.sight.stairs.iter().any(|k| k.at == s.at && k.up != s.up);
            let posed = matches!(shown, Terrain::Altar | Terrain::Grave | Terrain::Throne | Terrain::Sink);
            let laden = shown == Terrain::Floor && g.laden.contains(&s.at);
            laden || self.ways.iter().any(|w| w.0 == s.at) && (turned || posed)
        };
        let hidden: Vec<Square> = self.stairs.iter().filter(|s| hidden(s)).map(|s| s.at).collect();
        now.retain(|i| hidden.iter().all(|s| s.cell() != usize::from(*i)));
        self.shows(now);
        taken.into_iter().for_each(|(at, to)| self.leads(at, to));
    }

    /// The level as it was before the ritual, which opens stairs down on it.
    pub(super) fn unopened(&self) -> Level {
        let mut was = self.clone();
        let down = self.stairs.iter().filter(|w| !w.up).map(|w| w.at);
        let down: Vec<Square> = down.collect();
        was.sight.changed.extend(down.iter().map(|at| at.cell() as u16));
        was.stairs.retain(|w| w.up);
        was.ways.retain(|w| !down.contains(&w.0));
        was
    }

    /// Whether the game itself shows stairs on a square: the ritual may open some where somebody had found none.
    pub(super) fn shows_stairs(&self, at: Square) -> bool {
        self.sight.stairs.iter().any(|w| w.at == at)
    }

    /// Takes in stairs down on a square, whether or not the hero sees them.
    pub(super) fn opens(&mut self, at: Square) {
        self.shams.retain(|s| *s != at);
        self.sight.cells[at.cell()] = Cell { typ: 26, flags: 0 };
        self.sight.stairs.retain(|s| s.at != at);
        self.sight.stairs.push(Stairs {
            at,
            up: false,
            ladder: false,
            to: None,
        });
        self.shows([at.cell() as u16]);
    }

    /// Takes in the ground of the cells `now` told of.
    pub(super) fn shows(&mut self, now: impl IntoIterator<Item = u16>) {
        let now: BTreeSet<u16> = now.into_iter().collect();
        let news = now.iter().any(|i| !self.saw(usize::from(*i)));
        for &i in &now {
            let (i, new) = (usize::from(i), self.sight.cells[usize::from(i)]);
            let (drawn, untouched) = (self.drawn.contains(&(i as u16)), self.untouched(i));
            if let Some(old) = self.cells.get_mut(i)
                && !(old.solid() && old.typ == new.typ && old.flags == Cell::HELD)
                // Another game found a way there that this one has yet to.
                && !(secret(old.terrain()) && new.solid())
                // It was tried.
                && !(old.terrain() == Terrain::Door(Door::Locked) && new.terrain() == Terrain::Door(Door::Closed))
            {
                // A map another game read has a way where this one sees none: it is hidden. One that play has walled up is gone.
                *old = if old.way() && !drawn && untouched && new.solid() {
                    HIDDEN
                } else {
                    new
                };
            }
        }
        now.iter().for_each(|i| self.undraws(*i));
        let on = |s: Square| now.contains(&(s.cell() as u16));
        self.boulders.retain(|b| !on(b.1));
        self.boulders.extend(self.sight.boulders.iter().filter(|b| on(b.1)));
        self.stairs.retain(|w| !on(w.at));
        self.stairs.extend(self.sight.stairs.iter().filter(|w| on(w.at)));
        self.traps.clone_from(&self.sight.traps);
        self.heard.retain(|t| self.traps.iter().all(|k| k.at != t.at));
        self.traps.extend(&self.heard);
        if news {
            self.sight.news = true;
            self.draw();
            // The first of the Wizard's is Gehennom 16 at the most.
            let deep = self.place.branch == Branch::Gehennom && (10..=18).contains(&self.place.level);
            if deep {
                self.outline = published::outline(|s| self.saw(s.cell()).then(|| self.terrain(s)));
            }
        }
    }

    /// Whether another game found a way where this one has yet to: by a search, or on a map where this one sees none.
    pub(super) fn hides(&self, told: &Level, i: usize) -> bool {
        let mapped = || self.saw(i) && told.saw(i) && told.untouched(i) && told.cells[i].way();
        let old = self.cells[i];
        old.solid() && (told.sight.found.contains(&(i as u16)) || mapped())
    }

    /// Whether a square is as the level was made, so that it is the same for another game.
    pub(super) fn untouched(&self, i: usize) -> bool {
        !self.sight.changed.contains(&(i as u16))
    }

    /// The level as far as the hero itself has seen it, with nothing of what copies or a map of NetHack's told.
    pub fn own(&self) -> Level {
        let mut own = self.clone();
        for (i, cell) in own.cells.iter_mut().enumerate() {
            if self.unseen(i) {
                *cell = Cell::UNSEEN;
            }
        }
        own
    }

    /// Whether the hero itself never saw a square, whoever told of it.
    pub(super) fn unseen(&self, i: usize) -> bool {
        self.sight.cells[i] == Cell::UNSEEN
    }

    /// The traps it saw, but for pits and holes, which heroes dig and drums make.
    pub(super) fn found(&self) -> impl Iterator<Item = &Trap> {
        let made = |k: TrapKind| matches!(k, TrapKind::Pit | TrapKind::SpikedPit | TrapKind::Hole);
        self.traps.iter().filter(move |t| !made(t.kind))
    }
}
