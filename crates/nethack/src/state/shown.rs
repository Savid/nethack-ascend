//! The player's view, taken in: the game as it shows itself to a player.

use std::collections::{BTreeMap, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use super::hero::Skill;
use super::{Alignment, Item, State, Wished};
use crate::data::role::{Gender, Race, Role};
use crate::data::{Class, Kind, Species};
use crate::geom::{Branch, Place, Spot, Square};
use crate::map::{Cell, Dungeon, Level, Stairs, Terrain, Trap, TrapKind};
use crate::proto::seen::{Known, Row, Said, Side, Thing};
use crate::text::Conditions;

/// What a view's rows add up to that no other part of the state holds.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    /// The pack as its lines were last told, since a row holds only those that changed.
    pack: Vec<Thing>,
    /// The old numbers of what the hero lost and has again, by the new ones.
    again: BTreeMap<u32, u32>,
    /// The level whose first look is over, which ends its id.
    met: Option<Place>,
    /// The Dlvl of the status line.
    depth: i16,
    /// Whether the hero is inside a monster.
    pub(super) swallowed: bool,
    /// The last messages told, by a hash of each and its turn: a whole view repeats as many.
    said: VecDeque<u64>,
    /// The turn of the last row that told of a level come to.
    pub arrived: i64,
    /// Whether the message being heard was lost with the row that told where the hero was as it came.
    pub(super) unsure: bool,
}

/// How many messages a whole view repeats.
const REPEATED: usize = 50;

/// The marks of the ground that are no `S_` symbol of `defsym.h`.
const ALTARS: std::ops::RangeInclusive<i32> = 200..=204;
const BROKEN: i32 = 210;
const TRAPS: std::ops::RangeInclusive<i32> = 49..=71;

/// A square of the ground by the symbol it is drawn with. `None` for one no longer known, which the hero remembers all the same.
fn ground(symbol: i32) -> Option<Cell> {
    let (typ, flags) = match symbol {
        0 => (0, 0),
        1..=11 => (1, 0),
        12 => (23, 0),
        BROKEN => (23, 1),
        13 | 14 => (23, 2),
        15 | 16 => (23, 4),
        17 => (22, 0),
        18 => (13, 0),
        19..=21 => (25, 0),
        22..=24 => (24, 0),
        25 | 26 | 29 | 30 => (26, 0),
        27 | 28 | 31 | 32 => (27, 0),
        33 => (32, 0),
        201 => (32, 1),
        202 => (32, 2),
        203 => (32, 4),
        s if ALTARS.contains(&s) => (32, 0),
        34 => (31, 0),
        35 => (29, 0),
        36 => (30, 0),
        37 => (28, 0),
        38 => (16, 0),
        39 => (33, 0),
        40 => (20, 0),
        41 => (21, 0),
        42 | 43 => (34, 0),
        // The gate of a drawbridge that is up. The bridge's own square shows what lies under it. A Valkyrie took the gate for that, and
        // floated against it for 110 turns.
        44 | 45 => (12, 0),
        46 => (35, 0),
        47 => (36, 0),
        48 => (18, 0),
        _ => return None,
    };
    Some(Cell::new(typ, flags))
}

/// What came to be known of a level.
#[derive(Default)]
pub struct Ground {
    pub cells: Vec<(u16, Cell)>,
    pub traps: Vec<Trap>,
    /// The squares that show no trap.
    pub bare: Vec<Square>,
    /// All of them, when any changed.
    pub stairs: Option<Vec<Stairs>>,
    pub boulders: Vec<(u32, Square)>,
    /// The squares on which no boulder lies.
    pub clear: Vec<Square>,
    /// Those on which some other thing does, or on which a monster stands.
    pub laden: Vec<Square>,
    /// Whether this is all that is known of it.
    pub whole: bool,
}

fn message(turn: i64, text: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    (turn, text).hash(&mut hash);
    hash.finish()
}

impl Shown {
    fn note(&mut self, message: u64) {
        self.said.push_back(message);
        if self.said.len() > REPEATED {
            self.said.pop_front();
        }
    }
}

impl State {
    /// Takes in one row of it.
    pub fn take(&mut self, row: Row) {
        // A restored game tells all anew. Its state knows which dungeon it is in.
        if row.whole != 0 && self.dungeon.root.is_empty() {
            self.dungeon = Arc::new(crate::map::Dungeon::new(format!("{:x}", row.id)));
        }
        let (from, last) = (self.spot(), self.hero.turn);
        // What is said in the row of an arrival is of the new level: the hero moves before the monsters do, and a row ends before her
        // next command.
        if let Some(h) = &row.hero {
            let branch = h.dn.map_or(from.place.branch, Branch::from);
            let place = Place::new(branch, h.dl.unwrap_or(from.place.level));
            if place != from.place {
                self.hero.place = place;
                self.hero.at = Square::new(h.x.unwrap_or(from.at.x), h.y.unwrap_or(from.at.y));
                Arc::make_mut(&mut self.around).clear();
            }
        }
        let moved = self.hero.place != from.place;
        self.hears_again(&row, last, moved);
        if moved {
            self.shown.arrived = row.t;
        }
        // A cursed scroll of remove curse says first what any does, and then that it is gone: it lifted nothing (`read.c` `seffect_remove_curse`).
        let gone = |s: &Said| matches!(s, Said::Message(_, text) if text.contains("scroll disintegrates"));
        let vain = row.said.iter().any(gone);
        for said in &row.said {
            match said {
                Said::Message(turn, text) => {
                    self.welcome(text);
                    self.count(*turn);
                    if !vain || !text.contains("someone is helping you") {
                        self.hear(*turn, text);
                    }
                    if row.heard.is_empty() {
                        self.shown.note(message(*turn, text));
                    }
                }
                Said::Text { text } => self.told_at_length(&text.join(" ")),
                Said::Asked { .. } | Said::Menu { .. } | Said::Picked { .. } => {}
            }
        }
        if let Some(h) = &row.hero {
            self.hero.shows(row.t, h);
            self.shown.swallowed = h.swallowed.map_or(self.shown.swallowed, |s| s != 0);
            if let Some(cell) = h.held {
                Arc::make_mut(&mut self.around).grip = cell;
            }
        }
        let place = self.hero.place;
        self.hero.turn = row.t;
        self.lie_of_the_land(&row, from);
        if row.whole != 0 {
            Arc::make_mut(&mut self.around).clear();
        }
        for m in &row.mon {
            self.told_of(m, row.t);
        }
        Arc::make_mut(&mut self.around).change(&row.mon, &row.gone);
        // Each altar of the Astral Plane is drawn like the others, and its high priest often covers it. He stays by it till he is
        // angry, and one that comes after her tells nothing of the altar he passes.
        const BY: u8 = 2;
        for m in row.mon.iter().filter(|m| m.mnum == Some(Species::HIGH_CLERIC)) {
            let at = m.at();
            let Some(side) = m.god.and_then(Side::number) else {
                continue;
            };
            let level = self.level().filter(|_| place == Place::new(Branch::Planes, 1));
            let altar = level.and_then(|l| l.squares(Terrain::Altar).find(|a| a.dist(at) <= BY));
            if let Some(altar) = altar {
                Arc::make_mut(&mut self.dungeon).altar(place, altar, side);
            }
        }
        if row.whole != 0 || !row.inv.is_empty() || !row.less.is_empty() {
            let old = |n: u32| self.shown.again.get(&n).copied().unwrap_or(n);
            let less: Vec<u32> = row.less.iter().map(|n| old(*n)).collect();
            let mut inv = row.inv;
            // What comes of a wish is new, however like it is to what was lost. A state that was kept has only the old numbers.
            // What she drinks, reads or eats is lost too, and the next is no more that one: a scroll was taken for the cursed one read
            // before it.
            let spent = |i: &&Item| matches!(i.kind.class(), Class::Potion | Class::Scroll | Class::Food);
            let wishes = self.wished.as_ref().is_some_and(Wished::now);
            let lost = self.robbed.iter().filter(|i| !spent(i));
            let here = self.spot();
            let laid = self.laid.iter().filter(|(at, _)| *at == here).map(|(_, i)| i);
            let mut lost: Vec<Item> = lost
                .flat_map(|i| std::iter::once(i).chain(&i.contents))
                .chain(laid)
                .filter(|_| !wishes)
                .cloned()
                .collect();
            if row.whole != 0 {
                let gone = |i: &&Item| inv.iter().all(|new| new.n != i.id);
                lost.extend(self.pack.all().filter(gone).cloned());
            }
            // The Amulet comes back under the letter that it had, unless something else has that by now.
            for i in &mut lost {
                let held = self.pack.items.iter().any(|p| p.letter == i.letter && p.id != i.id);
                let taken = held || inv.iter().any(|t| t.letter == i.letter && !i.same(t));
                if !self.ruleset.finds_gear || i.kind != Kind::AMULET_OF_YENDOR || taken {
                    i.letter = None;
                }
            }
            for thing in &mut inv {
                self.knows_again(thing, &mut lost);
            }
            let pack = &mut self.shown.pack;
            if row.whole != 0 {
                pack.clear();
            }
            pack.retain(|i| !less.contains(&i.n) && inv.iter().all(|new| new.n != i.n));
            pack.extend(inv);
            // As the game itself orders it (`invent.c`).
            pack.sort_by_key(|i| i.letter.map_or(u32::MAX, |l| u32::from(l) ^ 0x20));
            let items = pack.clone();
            // "y - a pyramidal amulet."
            let letter = |said: &Said| match said {
                Said::Message(_, text) => text.chars().next().filter(|_| text.get(1..4) == Some(" - ")),
                _ => None,
            };
            if let Some(w) = &mut self.wished {
                w.came = row.said.iter().filter_map(letter).collect();
            }
            self.repack(items);
        }
        if let Some(disc) = row.disc {
            let looks = &mut Arc::make_mut(&mut self.dungeon).looks;
            for (look, known) in disc {
                if let (Known::Kind(kind), Ok(look)) = (known, u16::try_from(look))
                    && kind.shuffled()
                {
                    looks.insert(super::pack::look_of(kind.class(), Kind(look).info().look), kind);
                }
            }
        }
        for (skill, level, most, may) in row.skills.into_iter().flatten() {
            self.hero.skills.retain(|s| s.skill != skill);
            self.hero.skills.push(Skill {
                skill,
                level,
                most,
                ripe: may == 2,
            });
        }
        if let Some(d) = row.deeds {
            self.hero.achieved(d.wishes, &d.achieve, d.genocided);
        }
        for (dn, dl, _, notes) in row.over.into_iter().flatten() {
            let place = Place::new(Branch::from(dn), dl);
            let dungeon = Arc::make_mut(&mut self.dungeon);
            for (note, name) in [
                ("castle", "castle"),
                ("valley", "valley"),
                ("msanctum", "sanctum"),
                ("oracle", "oracle"),
            ] {
                if notes.contains_key(note) {
                    dungeon.names(place, name);
                }
            }
            if notes.contains_key("questing") {
                self.legs.quest.admitted = true;
            }
            if notes.contains_key("summons") {
                dungeon.calls(place);
            }
            if notes.contains_key("vibrating_square") {
                dungeon.deepest(place);
            }
        }
        // By the first row there, whatever the game waits for: every copy that comes so gets the same. Copies that came to a question
        // first ended the id apart from the hero's, and what they read of Earth's portal was not hers.
        if self.shown.met != Some(place) {
            self.shown.met = Some(place);
            Arc::make_mut(&mut self.dungeon).met(place);
        }
        crate::map::Dungeon::treads(&mut self.dungeon, self.hero.place, self.hero.at);
        self.count(row.t);
    }

    /// Hears what of the last messages a whole view repeats was never told, for the rows with it were lost. `last` is the turn of the
    /// last row told, and `moved` says that the hero is on another level than it told.
    fn hears_again(&mut self, row: &Row, last: i64, moved: bool) {
        // A state that was kept no longer knows what it was told, and one that was told nothing is new to the game.
        let kept = self.shown.said.is_empty();
        // The first view of a new game may come so late that its greeting is only repeated.
        let late = last == 0 && row.t <= 1;
        let mut told = self.shown.said.clone();
        // What is new with this row is among them.
        told.extend(row.said.iter().filter_map(|said| match said {
            Said::Message(turn, text) => Some(message(*turn, text)),
            _ => None,
        }));
        for (turn, text) in &row.heard {
            if last == 0 {
                self.welcome(text);
            }
            let this = message(*turn, text);
            if let Some(i) = told.iter().position(|m| *m == this) {
                told.remove(i);
            } else if !kept || late || last > 0 && *turn > last {
                self.shown.unsure = moved || *turn <= self.shown.arrived;
                self.count(*turn);
                self.hear(*turn, text);
            }
        }
        if !row.heard.is_empty() {
            self.shown.said = row.heard.iter().map(|(turn, text)| message(*turn, text)).collect();
        }
        self.shown.unsure = false;
    }

    /// Gives a thing its old number, if it looks to be one that a thief had, or that the hero put down here: the view counts what is
    /// picked up again as new, and the hero would neither know the Amulet from its imitations nor what is blessed.
    fn knows_again(&mut self, thing: &mut Thing, lost: &mut Vec<Item>) {
        if let Some(old) = self.shown.again.get(&thing.n) {
            thing.n = *old;
        } else if self.pack.all().all(|i| i.id != thing.n) {
            // A plastic one that a double of the Wizard left was taken for the Amulet, and carried up to stairs that led out of the dungeon with it.
            let letter = |i: &Item| i.letter.is_none() || i.letter == thing.letter;
            let is = |i: &&Item| {
                i.same(thing) && i.count == thing.quan && i.artifact.is_some() == thing.art.is_some() && letter(i)
            };
            // Some of a stack she put down, where the rest broke or was too heavy.
            let laid = |i: &Item| self.laid.iter().any(|(_, l)| l.id == i.id);
            let part = |i: &&Item| i.same(thing) && i.count > thing.quan && laid(i);
            if let Some(id) = lost.iter().find(is).or_else(|| lost.iter().find(part)).map(|i| i.id) {
                self.shown.again.insert(thing.n, id);
                thing.n = id;
                lost.retain(|i| i.id != id);
            }
        }
        for held in &mut thing.contents {
            self.knows_again(held, lost);
        }
    }

    /// Takes in the level's own part of a row, once the hero is where it says. `from` is where it was.
    fn lie_of_the_land(&mut self, row: &Row, from: Spot) {
        let to = self.spot();
        let place = to.place;
        let mut g = Ground {
            whole: row.whole != 0,
            ..Ground::default()
        };
        for run in &row.land {
            for i in run.cell..run.cell + run.length {
                let at = Square::of_cell(i.into());
                if TRAPS.contains(&run.what) {
                    // The kinds of trap come in the order of their marks.
                    let kind = TrapKind::of((run.what - TRAPS.start() + 1) as u8);
                    // A long worm's tail is drawn as that square is, and one on the 7th level of Gehennom made that the last to a hero.
                    let last = place.branch == Branch::Gehennom && place.level >= Dungeon::LAST;
                    if kind == TrapKind::VibratingSquare && !last {
                        continue;
                    }
                    g.traps.push(Trap { at, kind, to: None });
                    continue;
                }
                let Some(cell) = ground(run.what) else { continue };
                g.cells.push((i, cell));
                g.bare.push(at);
            }
        }
        // The game gives a floor for the ground under a xorn, rock or not.
        let rock = |l: &Level| matches!(l.terrain(to.at), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
        if self.burrows() && self.dungeon.level(place).is_none_or(|l| rock(l)) {
            let under = to.at.cell() as u16;
            g.cells.retain(|(i, c)| *i != under || c.terrain() != Terrain::Floor);
        }
        for run in &row.top {
            for i in run.cell..run.cell + run.length {
                let at = Square::of_cell(i.into());
                if run.what == i32::from(Kind::BOULDER.0) {
                    g.boulders.push((i.into(), at));
                } else {
                    g.clear.push(at);
                    if run.what != 0 {
                        g.laden.push(at);
                    }
                }
                // What a thief drops lies where he stood.
                if row.gone.contains(&i) {
                    self.drops(run.what, at);
                }
            }
        }
        g.laden.extend(row.mon.iter().map(|m| Square::of_cell(m.i.into())));
        g.stairs = row.ways.as_ref().map(|ways| {
            let stairs = ways.iter().map(|w| Stairs {
                at: Square::of_cell(w.i.into()),
                up: w.up != 0,
                ladder: w.ladder != 0,
                to: w.to.map(|(dn, dl)| Place::new(Branch::from(dn), dl)),
            });
            stairs.collect()
        });
        if self.ruleset.finds_gear {
            self.found.lies(place, row.whole != 0, &g.bare, &row.top);
        }
        let h = &self.hero;
        let id = format!(
            "{}/{place:?}/T{}/{}/{},{}",
            self.dungeon.root, row.t, h.hp, h.at.x, h.at.y
        );
        self.shown.depth = row.hero.as_ref().and_then(|h| h.dep).unwrap_or(self.shown.depth);
        let dungeon = Arc::make_mut(&mut self.dungeon);
        dungeon.comes(to, self.shown.depth, id);
        if self.ruleset.finds_gear {
            dungeon.walks(place);
        }
        dungeon.shows(place, g, row.finds());
        if from.place != place {
            dungeon.came(from, to);
        }
    }

    /// What a thief drops as it dies beside the hero, who sees it fall.
    fn drops(&mut self, top: i32, at: Square) {
        if self.robbed.is_empty() || self.hero.is(Conditions::BLIND) || at.dist(self.hero.at) > 1 {
            return;
        }
        let looks = |kind: Kind| match u16::try_from(top) {
            Ok(top) => kind.0 == top,
            Err(_) => kind.info().look == Kind(top.unsigned_abs() as u16).info().look,
        };
        let place = self.hero.place;
        let new = |i: &&super::Item| looks(i.kind) && self.dropped.iter().all(|(_, d)| d.id != i.id);
        if let Some(lost) = self.robbed.iter().find(new) {
            self.dropped.push((Spot { place, at }, lost.clone()));
        }
    }

    /// Who the hero is, by the game's first words: "Hello player, welcome to NetHack!  You are a lawful male human Samurai."
    fn welcome(&mut self, text: &str) {
        let Some((_, who)) = text.split_once("welcome to NetHack!  You are a ") else {
            return;
        };
        let words: Vec<&str> = who.trim_end_matches('.').split(' ').collect();
        let has = |w: &str| words.contains(&w);
        self.hero.role = words.last().and_then(|w| Role::named(w)).unwrap_or_default();
        self.hero.race = match () {
            _ if has("elven") => Race::Elf,
            _ if has("dwarven") || has("dwarvish") => Race::Dwarf,
            _ if has("gnomish") => Race::Gnome,
            _ if has("orcish") => Race::Orc,
            _ => Race::Human,
        };
        let female = has("female") || has("Priestess") || has("Cavewoman") || has("Valkyrie");
        self.hero.gender = if female { Gender::Female } else { Gender::Male };
    }

    /// The Quest's words come in a window of their own. Each role's leader lets the hero in with others (`quest.lua`).
    fn told_at_length(&mut self, text: &str) {
        // Not "you are truly ready", which he says to one he sends away.
        const LETS_IN: [&str; 11] = [
            "Grave times have befallen the college",
            "The world is in great need of your assistance",
            "You are indeed ready",
            "For the first time, you sense a smile",
            "Thou art truly ready",
            "You are truly ready now",
            "take one step backwards",
            "indeed you are ready",
            "since I last saw you",
            "my sight is limited without our relic",
            "you truly are ready for this dire task",
        ];
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.in_branch(Branch::Quest) && LETS_IN.iter().any(|w| text.contains(w)) {
            self.legs.quest.admitted = true;
        }
    }
}

impl super::Hero {
    /// Takes in what changed of it.
    fn shows(&mut self, turn: i64, h: &crate::proto::seen::Hero) {
        self.turn = turn;
        if h.poly.is_some_and(|p| p >= 0) && self.form.is_none() && !self.polymorphed {
            self.under = Some((self.hp, self.hp_max));
        }
        if let Some(dn) = h.dn {
            self.place.branch = Branch::from(dn);
        }
        self.place.level = h.dl.unwrap_or(self.place.level);
        self.at = Square::new(h.x.unwrap_or(self.at.x), h.y.unwrap_or(self.at.y));
        if let Some(hp) = h.hp {
            self.feel(hp);
        }
        self.hp_max = h.hpmax.unwrap_or(self.hp_max);
        self.ac = h.ac.unwrap_or(self.ac);
        // Another body has none, and whoever first sees her in one does not see her level.
        self.xl = h.xl.filter(|xl| *xl > 0).unwrap_or(self.xl);
        if let Some(hs) = h.hs {
            self.hunger = super::hero::hunger(hs);
        }
        if let Some(cap) = h.cap {
            self.load = super::hero::load(cap);
        }
        self.conditions = h.cond.map_or(self.conditions, Conditions);
        if let Some(p) = h.poly {
            self.takes_form(p >= 0);
        }
        self.invisible = h.invis.map_or(self.invisible, |i| i != 0);
        self.alignment = match h.align {
            Some(..0) => Alignment::Chaotic,
            Some(0) => Alignment::Neutral,
            Some(1..) => Alignment::Lawful,
            None => self.alignment,
        };
    }
}
