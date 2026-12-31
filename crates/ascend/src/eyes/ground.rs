//! The map of a level as the screen has shown it: its terrain by the game's numbers (`rm.h`), traps, stairs and boulders. It is told by
//! the symbols the game draws it with (`defsym.h`).

use std::collections::{BTreeMap, BTreeSet};

use nethack::data::Kind;
use nethack::geom::{Branch, CELLS, COLS, Place, Square};
use screen::glyphs::{BLIND, Base, HALLU, Shade, is_item, is_monster, is_warning};
use screen::screen::View;
use screen::types::{Pos, SquareSet};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Row;

/// Terrain by the game's numbers, 40 for a square nobody has seen.
pub const UNSEEN: u8 = 40;
const ROCK: u8 = 0;
const UPRIGHT: u8 = 1;
const LEVEL: u8 = 2;
/// The gate of a drawbridge, which spans the water before it.
const GATE: u8 = 12;
const TREE: u8 = 13;
const POOL: u8 = 16;
const WATER: u8 = 18;
const LAVA: u8 = 20;
const LAVA_WALL: u8 = 21;
const BARS: u8 = 22;
const DOOR: u8 = 23;
const CORRIDOR: u8 = 24;
const ROOM: u8 = 25;
const STAIRS: u8 = 26;
const LADDER: u8 = 27;
const FOUNTAIN: u8 = 28;
const THRONE: u8 = 29;
const SINK: u8 = 30;
const GRAVE: u8 = 31;
const ALTAR: u8 = 32;
const ICE: u8 = 33;
const LOWERED: u8 = 34;
const AIR: u8 = 35;
const CLOUD: u8 = 36;

/// A door's state, 0 for an empty doorway.
const OPEN: u8 = 2;
const CLOSED: u8 = 4;

/// What the level that is drawn as the game Rogue was shows amulets, food, gold and armor by. Its stairs are `%`, and its doorways, which
/// have no doors, `+` (`symbols.c`).
const ROGUES: &str = ",:*]";

/// The marks of the first altar, which is nobody's, and of the first kind of trap.
const ALTARS: i32 = 200;
const TRAP: i32 = 49;

pub const VIBRATING: u8 = 23;
pub const PORTAL: u8 = 17;
pub const HOLE: u8 = 13;

/// The game's kinds of trap by its numbers, from 1, as a look names them.
const TRAPS: [&str; 23] = [
    "arrow trap",
    "dart trap",
    "falling rock trap",
    "squeaky board",
    "bear trap",
    "land mine",
    "rolling boulder trap",
    "sleeping gas trap",
    "rust trap",
    "fire trap",
    "pit",
    "spiked pit",
    "hole",
    "trap door",
    "teleportation trap",
    "level teleporter",
    "magic portal",
    "web",
    "statue trap",
    "magic trap",
    "anti-magic field",
    "polymorph trap",
    "vibrating square",
];

pub fn trap_named(name: &str) -> Option<u8> {
    let exact = TRAPS.iter().position(|t| *t == name);
    let within = || TRAPS.iter().rposition(|t| name.contains(t));
    exact.or_else(within).map(|i| i as u8 + 1)
}

/// The game's square of one on the screen, and back.
pub fn square(p: Pos) -> Square {
    Square::new(p.x + 1, p.y - 1)
}

/// Whether a place on the screen is a square of the game, which has none for the map's last column.
fn on_level(p: Pos) -> bool {
    p.on_map() && usize::from(p.x) + 1 < COLS
}

/// The squares beside one on the screen, each with the key that steps there.
pub fn beside(p: Pos) -> impl Iterator<Item = (u8, Pos)> {
    p.neighbours().filter(|(_, q)| on_level(*q))
}

pub fn shown(s: Square) -> Pos {
    Pos::new(s.y + 1, s.x - 1)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trap {
    pub at: Square,
    /// 0 until a look names it.
    pub kind: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stair {
    pub at: Square,
    pub up: bool,
    pub ladder: bool,
    /// Where they lead, once the hero took them.
    pub to: Option<Place>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Ground {
    pub place: Place,
    /// The game's number for each cell's terrain, and its flags: a door's state, or whose an altar is.
    cells: Vec<(u8, u8)>,
    pub traps: Vec<Trap>,
    pub stairs: Vec<Stair>,
    boulders: Vec<Square>,
    /// What lies about, by the cell: its mark on the map and what it is by the game's number, or less than 0 how it looks. Only for
    /// rules that ask for it.
    #[serde(default)]
    pub things: BTreeMap<u16, (Mark, i32)>,
    /// Letters that a look found to be statues.
    #[serde(skip)]
    pub statues: Vec<(Pos, char, Shade)>,
}

/// How a thing is drawn: its letter and its colour.
pub type Mark = (char, u8);

/// What came of a screen: only what changed.
#[derive(Clone, Debug, Default)]
pub struct News {
    /// The cells whose ground is another.
    land: BTreeSet<u16>,
    /// Those a boulder came to or left.
    top: BTreeSet<u16>,
    ways: bool,
    /// Squares of the Rogue level that show stairs nobody has looked at yet.
    pub stairs: Vec<Square>,
    /// Things that a look told of, by their cells.
    lies: BTreeMap<u16, i32>,
}

impl News {
    /// Notes the thing on a square.
    pub fn lies(&mut self, at: Square, thing: Option<i32>) {
        if let Some(thing) = thing {
            self.lies.insert(at.cell() as u16, thing);
        }
    }
}

impl Ground {
    pub fn new(place: Place) -> Ground {
        Ground {
            place,
            cells: vec![(UNSEEN, 0); CELLS],
            traps: Vec::new(),
            stairs: Vec::new(),
            boulders: Vec::new(),
            things: BTreeMap::new(),
            statues: Vec::new(),
        }
    }

    pub fn typ(&self, s: Square) -> u8 {
        self.cells[s.cell()].0
    }

    /// The things that lie elsewhere on this map than was known. Those that are gone are forgotten.
    pub fn new_things(&mut self, view: &View, news: &mut News) -> Vec<(Square, Mark)> {
        let mut new = Vec::new();
        for i in 0..CELLS {
            let s = Square::of_cell(i);
            if s.x == 0 {
                continue;
            }
            let (p, cell) = (shown(s), i as u16);
            let ch = view.ch(p);
            if ch == ' ' || Some(p) == view.hero {
                continue;
            }
            let shade = view.shade(p);
            let web = ch == '"' && shade.base == Base::Gray;
            let lies = if view.status.rogue {
                ch != '%' && (is_item(ch) || ROGUES.contains(ch))
            } else {
                is_item(ch) && !web
            };
            if lies {
                let mark = (ch, 2 * shade.base as u8 + u8::from(shade.bright));
                if self.things.get(&cell).is_none_or(|(was, _)| *was != mark) {
                    new.push((s, mark));
                }
            } else if ch != 'I' && !is_monster(ch) && self.things.remove(&cell).is_some() {
                news.top.insert(cell);
            }
        }
        new
    }

    /// Whether the screen would show something on a square with nothing on it.
    pub fn open(&self, s: Square) -> bool {
        self.typ(s) >= DOOR && self.typ(s) != UNSEEN
    }

    pub fn stair(&self, s: Square) -> Option<Stair> {
        self.stairs.iter().copied().find(|w| w.at == s)
    }

    fn set(&mut self, news: &mut News, s: Square, typ: u8, flags: u8) {
        if std::mem::replace(&mut self.cells[s.cell()], (typ, flags)) != (typ, flags) {
            news.land.insert(s.cell() as u16);
        }
    }

    /// Takes in a screen with the map on it.
    pub fn observe(&mut self, view: &View, news: &mut News) {
        let planes = self.place.branch == Branch::Planes;
        let blind = view.cond.contains(BLIND);
        // One that hallucinates sees no thing, trap or monster as it is, but the ground: an arch-lich that saw none of the lava about
        // it dug down beside it, and burned, 17 times out of 17.
        let dazed = view.cond.contains(HALLU);
        let hero = view.hero;
        let mut boulders = Vec::new();
        let mut known = SquareSet::new();
        let ways = self.stairs.iter().map(|w| w.at);
        self.traps
            .iter()
            .map(|t| t.at)
            .chain(ways)
            .for_each(|s| known.insert(shown(s)));
        for i in 0..CELLS {
            let s = Square::of_cell(i);
            if s.x == 0 {
                continue;
            }
            let p = shown(s);
            let cell = view.grid.cell(p);
            let ch = cell.ch;
            if ch == ' ' && !planes && !dazed {
                // Nothing is there now of what lay here, but for what blind hands find.
                if known.contains(p) && !(self.traps.is_empty() && self.boulders.is_empty()) {
                    self.lift(news, s);
                }
                continue;
            }
            if Some(p) == hero || dazed && !matches!(ch, '.' | '#' | '|' | '-' | '}' | '{' | '<' | '>') {
                continue;
            }
            let shade = view.shade(p);
            let old = self.cells[i].0;
            let (base, bright) = (shade.base, shade.bright);
            let rogue = view.status.rogue;
            let look: (u8, u8) = match ch {
                // Which way they lead only a look tells.
                '%' if rogue => {
                    if self.stair(s).is_none() {
                        news.stairs.push(s);
                    }
                    continue;
                }
                '+' if rogue && self.doorway(view, p) => (DOOR, OPEN),
                _ if rogue && ROGUES.contains(ch) => (self.under(old), self.flags(i)),
                ' ' if base == Base::Cyan => (AIR, 0),
                ' ' => continue,
                '|' | '-' if base == Base::Brown && !bright => (DOOR, OPEN),
                '|' if base == Base::White => (GRAVE, 0),
                '|' => (UPRIGHT, 0),
                '-' => (LEVEL, 0),
                '+' if base == Base::Brown && !bright && self.doorway(view, p) => (DOOR, CLOSED),
                '.' => match base {
                    Base::Cyan => (ICE, 0),
                    Base::Brown => (LOWERED, 0),
                    // An empty doorway is walked as any floor.
                    _ if matches!(old, DOOR) && self.cells[i].1 != 0 => (DOOR, 0),
                    _ if matches!(old, DOOR) => continue,
                    _ => (ROOM, 0),
                },
                '#' => match base {
                    Base::Green if bright => continue,
                    Base::Green => (TREE, 0),
                    Base::Cyan => (BARS, 0),
                    Base::Brown => (GATE, 0),
                    _ if planes => (CLOUD, 0),
                    // A cloud over what is known.
                    _ if !matches!(old, UNSEEN | ROCK | CORRIDOR) && !(1..=15).contains(&old) => continue,
                    _ => (CORRIDOR, 0),
                },
                '<' | '>' => {
                    let ladder = base == Base::Brown && !bright;
                    self.steps(news, s, ch == '<', ladder);
                    // Those that leave this branch of the dungeon are yellow (`defsym.h` `S_brupstair`).
                    let aside = match self.place.branch {
                        // Those of its first level lead out.
                        _ if self.place.level == 1 => None,
                        Branch::Gehennom => Some(Place::new(Branch::Vlad, 3)),
                        Branch::Doom => Some(Place::new(Branch::Sokoban, 4)),
                        _ => None,
                    };
                    if let Some(to) = aside.filter(|_| ch == '<' && base == Base::Brown && bright)
                        && let Some(w) = self.stairs.iter_mut().find(|w| w.at == s && w.to.is_none())
                    {
                        w.to = Some(to);
                        news.ways = true;
                    }
                    (if ladder { LADDER } else { STAIRS }, 0)
                }
                '_' => (ALTAR, whose(shade)),
                '\\' => (THRONE, 0),
                '{' if base == Base::Blue => (FOUNTAIN, 0),
                '{' => (SINK, 0),
                '}' => match (base, bright) {
                    (Base::Blue, true) => (WATER, 0),
                    (Base::Red, false) => (LAVA, 0),
                    (Base::Red, true) => (LAVA_WALL, 0),
                    _ => (POOL, 0),
                },
                '^' => {
                    self.springs(news, s, if base == Base::Magenta && bright { PORTAL } else { 0 });
                    (self.under(old), self.flags(i))
                }
                '~' if base == Base::Magenta => {
                    self.springs(news, s, VIBRATING);
                    (self.under(old), self.flags(i))
                }
                '"' if base == Base::Gray => {
                    self.springs(news, s, 18);
                    (self.under(old), self.flags(i))
                }
                '`' if base == Base::Blue && bright => (ROOM, 0),
                '`' | '0' if !is_warning(ch, shade) => {
                    boulders.push(s);
                    (self.under(old), self.flags(i))
                }
                'I' => continue,
                _ if is_warning(ch, shade) => continue,
                // Nothing lies in a door that is shut.
                _ if is_item(ch) && self.shut(s) => (DOOR, OPEN),
                _ if is_item(ch) || ch == '+' => (self.under(old), self.flags(i)),
                // One in sight stands on ground that is; one felt from afar tells nothing.
                _ if is_monster(ch) => {
                    let near = hero.is_some_and(|h| h.chebyshev(p) <= 1);
                    // An earth elemental, a xorn or a ghost stands in rock too.
                    if old != UNSEEN || blind || "EX ".contains(ch) || !near && !self.lit_beside(view, p) {
                        continue;
                    }
                    (ROOM, 0)
                }
                _ => continue,
            };
            self.set(news, s, look.0, look.1);
            let lies = is_item(ch) || rogue && ROGUES.contains(ch);
            if !matches!(ch, '^' | '~' | '"') && !lies && !is_monster(ch) && ch != '`' && ch != '0' {
                self.lift(news, s);
            }
        }
        // Of what blocks the way beside it the hero is sure.
        let airy = planes && matches!(self.place.level, 2 | 4);
        if let Some(h) = hero.filter(|_| !blind && !view.engulfed && !airy) {
            for (_, p) in beside(h).filter(|(_, p)| view.ch(*p) == ' ') {
                if self.cells[square(p).cell()].0 == UNSEEN {
                    self.set(news, square(p), ROCK, 0);
                }
            }
            let at = square(h);
            if self.typ(at) == UNSEEN {
                let near = |ch: char| beside(h).filter(|(_, p)| view.ch(*p) == ch).count();
                let hall = near('#') > 0 && near('.') == 0;
                self.set(news, at, if hall { CORRIDOR } else { ROOM }, 0);
            } else if matches!(self.typ(at), ROCK | 1..=12) {
                // The hero dug its way here.
                self.set(news, at, CORRIDOR, 0);
            }
        }
        // A blind hero feels only what is beside it, and one that hallucinates sees no thing as it is.
        if dazed {
            return;
        }
        let old: Vec<Square> = self.boulders.clone();
        for b in old.iter().filter(|b| !boulders.contains(b)) {
            let ch = view.ch(shown(*b));
            // A monster may stand on it, or a thing hide it, for all the hero knows.
            if ch != ' ' && !is_monster(ch) || Some(shown(*b)) == hero {
                self.boulders.retain(|k| k != b);
                news.top.insert(b.cell() as u16);
            }
        }
        for b in boulders.into_iter().filter(|b| !old.contains(b)) {
            self.boulders.push(b);
            news.top.insert(b.cell() as u16);
        }
    }

    /// Whether a `+` is a door: one has walls or doors on two opposite sides.
    fn doorway(&self, view: &View, p: Pos) -> bool {
        let wall = |dy, dx| {
            p.step(dy, dx).is_some_and(|q| {
                on_level(q) && (matches!(view.ch(q), '|' | '-' | '+') || (1..=12).contains(&self.typ(square(q))))
            })
        };
        // From the corridor that leads to it, the walls beside it are not seen.
        let corridor = || beside(p).any(|(_, q)| view.ch(q) == '#' || self.typ(square(q)) == CORRIDOR);
        let dark = |dy, dx| {
            p.step(dy, dx)
                .is_none_or(|q| !on_level(q) || view.ch(q) == ' ' && self.typ(square(q)) == UNSEEN)
        };
        let shut_in = |dy, dx| (wall(dy, dx) || dark(dy, dx)) && (wall(-dy, -dx) || dark(-dy, -dx));
        // Of one beside another door, or at a corner of what was seen, only one wall is.
        let ends = |dy, dx| wall(dy, dx) && dark(-dy, -dx);
        wall(0, -1) && wall(0, 1)
            || wall(-1, 0) && wall(1, 0)
            || self.typ(square(p)) == DOOR
            || corridor() && (shut_in(0, 1) || shut_in(1, 0))
            || [(0, 1), (0, -1), (1, 0), (-1, 0)].iter().any(|(dy, dx)| ends(*dy, *dx))
    }

    /// Whether the ground beside a square is seen.
    fn lit_beside(&self, view: &View, p: Pos) -> bool {
        let seen = |q: Pos| matches!(view.ch(q), '.' | '#') || self.typ(square(q)) == ROOM;
        beside(p).any(|(_, q)| seen(q))
    }

    /// The ground under a thing: what was seen there before, or floor.
    fn under(&self, old: u8) -> u8 {
        if matches!(old, UNSEEN | ROCK | 1..=15) {
            ROOM
        } else {
            old
        }
    }

    fn flags(&self, i: usize) -> u8 {
        let (typ, flags) = self.cells[i];
        if self.under(typ) == typ { flags } else { 0 }
    }

    fn springs(&mut self, news: &mut News, at: Square, kind: u8) {
        match self.traps.iter_mut().find(|t| t.at == at) {
            Some(t) if kind == 0 || t.kind == kind => return,
            Some(t) => t.kind = kind,
            None => self.traps.push(Trap { at, kind }),
        }
        news.land.insert(at.cell() as u16);
    }

    /// Takes away a trap or stairs that the screen no longer shows.
    fn lift(&mut self, news: &mut News, at: Square) {
        let before = self.traps.len();
        self.traps.retain(|t| t.at != at);
        if self.traps.len() != before {
            news.land.insert(at.cell() as u16);
        }
        let before = self.stairs.len();
        self.stairs
            .retain(|w| w.at != at || matches!(self.cells[at.cell()].0, STAIRS | LADDER));
        news.ways |= self.stairs.len() != before;
    }

    /// The stairs on a square, or else beside it: no level has two that go the same way side by side.
    pub fn beside(&self, at: Square, up: bool) -> Option<Stair> {
        let near = |w: &&Stair| w.up == up && w.at.dist(at) <= 1;
        self.stair(at)
            .filter(|w| w.up == up)
            .or_else(|| self.stairs.iter().find(near).copied())
    }

    /// Takes in stairs that are seen on a square, or told of.
    pub fn steps(&mut self, news: &mut News, at: Square, up: bool, ladder: bool) {
        if self.stair(at).is_none_or(|w| (w.up, w.ladder) != (up, ladder)) {
            // The hero was taken to have come by those it stood beside.
            let taken = self.beside(at, up).filter(|w| w.at != at);
            if let Some(w) = taken {
                self.no_steps(news, w.at);
            }
            self.came_by(news, at, up, ladder, taken.and_then(|w| w.to));
        }
    }

    /// Takes in that a square has no stairs.
    pub fn no_steps(&mut self, news: &mut News, at: Square) {
        if self.stair(at).is_some() {
            self.set(news, at, ROOM, 0);
            self.lift(news, at);
        }
    }

    /// Notes the stairs on a square, as those the hero came to the level by, and where they lead.
    pub fn came_by(&mut self, news: &mut News, at: Square, up: bool, ladder: bool, to: Option<Place>) {
        self.set(news, at, if ladder { LADDER } else { STAIRS }, 0);
        self.stairs.retain(|w| w.at != at);
        // No others lead there, but for a ladder.
        let others = self.stairs.iter_mut().filter(|w| (w.up, w.ladder) == (up, ladder));
        others.filter(|w| to.is_some() && w.to == to).for_each(|w| w.to = None);
        self.stairs.push(Stair { at, up, ladder, to });
        news.land.insert(at.cell() as u16);
        news.ways = true;
    }

    /// Notes where the stairs lead that the hero left the level by, up or down. Those it stood on, or the only ones it knows: it may
    /// have walked there and climbed them in one request. `aside` says that they lead into another branch: then those it knows may be the
    /// others. A Barbarian with the Amulet had the stairs up of a level of Gehennom down as Vlad's, and looked for them for 220 minutes.
    pub fn leads(&mut self, from: Square, up: bool, to: Place, aside: bool) {
        let mut all = self.stairs.iter().filter(|w| w.up == up);
        let only = all
            .next()
            .filter(|w| all.next().is_none() && !aside && w.to.is_none())
            .map(|w| w.at);
        let at = self.stair(from).filter(|w| w.up == up).map(|w| w.at).or(only);
        if let Some(w) = self.stairs.iter_mut().find(|w| Some(w.at) == at) {
            w.to = Some(to);
        }
    }

    /// Names a trap: after a look, by what the game said of it, or one the hero dug.
    pub fn name_trap(&mut self, news: &mut News, at: Square, kind: u8) {
        self.springs(news, at, kind);
    }

    /// Notes that what looked to be a thing is a shut door.
    pub fn door(&mut self, news: &mut News, at: Square) {
        self.set(news, at, DOOR, CLOSED);
    }

    /// Notes rock where the screen shows nothing.
    pub fn rock(&mut self, news: &mut News, at: Square) {
        self.set(news, at, ROCK, 0);
    }

    /// Notes the throne the hero is on.
    pub fn throne(&mut self, news: &mut News, at: Square) {
        self.set(news, at, THRONE, 0);
    }

    /// Notes the water that the hero stands under, by the last that the game said of it (`trap.c` `drown`, `back_on_ground`): no glyph shows a hole
    /// that filled or ice that melted beneath it. A Barbarian took such water for floor, two squares from the stairs that the ritual had opened, and
    /// fought and drowned there for 270 s.
    pub fn sinks(&mut self, news: &mut News, at: Square, messages: &[String]) {
        const UNDER: [&str; 3] = ["You touch bottom", "keel hits the bottom", "write on the bottom"];
        const OUT: [&str; 5] = [
            "You are back ",
            "You fly out of",
            "You pop out of",
            "above the surface",
            "Pheew",
        ];
        let said = messages.join("  ");
        let last = |all: &[&str]| all.iter().filter_map(|m| said.rfind(m)).max();
        if last(&UNDER) > last(&OUT) {
            self.set(news, at, POOL, 0);
        }
    }

    /// Notes that a fountain or a throne is no more.
    pub fn vanish(&mut self, news: &mut News, at: Square) {
        if matches!(self.typ(at), FOUNTAIN | THRONE) {
            self.set(news, at, ROOM, 0);
        }
    }

    /// Whether there is a shut door.
    fn shut(&self, at: Square) -> bool {
        self.cells[at.cell()] == (DOOR, CLOSED)
    }

    /// The symbol of a cell's ground, or of the trap there. None for one not seen yet.
    fn mark(&self, i: u16) -> Option<i32> {
        let at = Square::of_cell(i.into());
        if let Some(t) = self.traps.iter().find(|t| t.at == at && t.kind > 0) {
            return Some(TRAP + i32::from(t.kind) - 1);
        }
        let (typ, flags) = self.cells[usize::from(i)];
        let down = || i32::from(!self.stair(at).is_some_and(|w| w.up));
        Some(match typ {
            ROCK => 0,
            UPRIGHT => 1,
            LEVEL => 2,
            GATE => 45,
            TREE => 18,
            POOL => 38,
            WATER => 48,
            LAVA => 40,
            LAVA_WALL => 41,
            BARS => 17,
            DOOR => match flags {
                OPEN => 13,
                CLOSED => 15,
                _ => 12,
            },
            CORRIDOR => 22,
            ROOM => 19,
            STAIRS => 25 + down(),
            LADDER => 27 + down(),
            FOUNTAIN => 37,
            THRONE => 35,
            SINK => 36,
            GRAVE => 34,
            ALTAR => ALTARS + i32::from(flags),
            ICE => 39,
            LOWERED => 42,
            AIR => 46,
            CLOUD => 47,
            _ => return None,
        })
    }

    /// Tells what is new, or `all` that is known of it.
    pub fn tell(&self, news: &News, all: bool, row: &mut Row) {
        let land: Vec<_> = if all {
            (0..CELLS as u16).filter_map(|i| Some((i, self.mark(i)?))).collect()
        } else {
            news.land.iter().filter_map(|i| Some((*i, self.mark(*i)?))).collect()
        };
        let mut top = news.top.clone();
        top.extend(news.lies.keys());
        if all {
            top.extend(self.boulders.iter().map(|b| b.cell() as u16));
            top.extend(self.things.keys());
        }
        let boulder = |i: u16| self.boulders.iter().any(|b| b.cell() == usize::from(i));
        let lies = |i: u16| match news.lies.get(&i) {
            _ if boulder(i) => Kind::BOULDER.0.into(),
            Some(thing) => *thing,
            None => self.things.get(&i).map_or(0, |(_, what)| *what),
        };
        for (name, cells) in [("land", land), ("top", top.into_iter().map(|i| (i, lies(i))).collect())] {
            if !cells.is_empty() {
                row.insert(name.to_owned(), runs(&cells));
            }
        }
        if news.ways || all {
            let way = |w: &Stair| {
                let to = w.to.map(|p| (u8::from(p.branch), p.level));
                json!({"i": w.at.cell(), "up": u8::from(w.up), "ladder": u8::from(w.ladder), "to": to})
            };
            row.insert("ways".to_owned(), self.stairs.iter().map(way).collect());
        }
    }
}

/// Cells of one mark side by side in a row of the map are told as one: the first, the mark and how many.
fn runs(cells: &[(u16, i32)]) -> Value {
    let mut runs: Vec<(u16, i32, u16)> = Vec::new();
    for &(i, mark) in cells {
        match runs.last_mut() {
            Some((first, m, n)) if *first + *n == i && *m == mark && !usize::from(i).is_multiple_of(COLS) => *n += 1,
            _ => runs.push((i, mark, 1)),
        }
    }
    json!(runs)
}

/// Whose an altar is by its colour: nobody's, a chaotic, a neutral or a lawful god's, or one of the Astral Plane, which are all alike.
fn whose(shade: Shade) -> u8 {
    match shade.base {
        Base::Red => 0,
        Base::Black | Base::Blue => 1,
        Base::White => 3,
        Base::Magenta => 4,
        _ => 2,
    }
}

#[cfg(test)]
mod tests {
    use nethack::geom::ROWS;
    use screen::types::{Cell, Colour, Grid};

    use super::*;

    /// A Knight stood in the corner that the map's last column makes with its last row, and each look at her ended the copy that looked.
    #[test]
    fn a_corner_has_only_the_games_own_squares_beside_it() {
        let corner = shown(Square::new(COLS as u8 - 1, ROWS as u8 - 1));
        let cells: Vec<usize> = beside(corner).map(|(_, p)| square(p).cell()).collect();
        assert_eq!(cells.len(), 3);
        assert!(cells.iter().all(|c| *c < CELLS && c % COLS != 0));
    }

    /// A monster stood on the stairs that a Tourist came up by, and he came out beside them. The second stairs were taken for the way into
    /// the Mines, and he went down and up between two levels for as long as he had food.
    #[test]
    fn stairs_the_hero_comes_out_beside_are_one() {
        let (below, mut news) = (Place::new(Branch::Doom, 3), News::default());
        let mut ground = Ground::new(Place::new(Branch::Doom, 2));
        ground.came_by(&mut news, Square::new(44, 8), false, false, Some(below));
        ground.steps(&mut news, Square::new(43, 9), false, false);
        let known: Vec<_> = ground.stairs.iter().map(|w| (w.at, w.to)).collect();
        assert_eq!(known, [(Square::new(43, 9), Some(below))]);
        assert_eq!(
            ground.beside(Square::new(42, 8), false).map(|w| w.at),
            Some(Square::new(43, 9))
        );
    }

    /// The hero knew one of two stairs up, and left by the others: the map then said that both led into Vlad's Tower, and no way led on.
    #[test]
    fn stairs_it_did_not_take_lead_nowhere_else() {
        let (tower, mut news) = (Place::new(Branch::Vlad, 3), News::default());
        let (own, others) = (Square::new(67, 13), Square::new(27, 3));
        let mut ground = Ground::new(Place::new(Branch::Gehennom, 13));
        ground.came_by(&mut news, own, true, false, None);
        ground.leads(others, true, tower, true);
        ground.came_by(&mut news, others, true, false, Some(tower));
        let known: Vec<_> = ground.stairs.iter().map(|w| (w.at, w.to)).collect();
        assert_eq!(known, [(own, None), (others, Some(tower))]);
    }

    /// The square that a Barbarian stood on beside a moat was water, and nothing but the game's words told him so.
    #[test]
    fn the_water_over_the_hero_is_known_by_what_the_game_says() {
        let at = Square::new(5, 15);
        let ground = |said: &[&str]| {
            let (mut ground, mut news) = (Ground::new(Place::new(Branch::Gehennom, 19)), News::default());
            ground.set(&mut news, at, ROOM, 0);
            ground.sinks(&mut news, at, &said.iter().map(|m| (*m).to_owned()).collect::<Vec<_>>());
            ground.typ(at)
        };
        let (falls, climbs) = (
            "You sink like a rock.  But you aren't drowning.  You touch bottom.",
            "You are back on solid ground.",
        );
        assert_eq!(ground(&["As you dig, the hole fills with water!", falls]), POOL);
        assert_eq!(ground(&[falls, climbs]), ROOM);
        assert_eq!(ground(&["It misses!"]), ROOM);
    }

    /// Heroes took the stairs there for food, and searched the walls for them until their games ended.
    #[test]
    fn the_rogue_level_is_read_by_its_own_symbols() {
        let read = |rogue: bool| {
            let mut grid = Grid::new();
            for (x, ch) in "|@.%,.+##".chars().enumerate() {
                grid.cells[8][x + 9] = Cell { ch, ..Cell::BLANK };
            }
            for x in 9..16 {
                (grid.cells[7][x].ch, grid.cells[9][x].ch) = ('-', '-');
            }
            let mut view = View::parse(&grid, Pos::new(8, 10));
            view.status.rogue = rogue;
            let (mut ground, mut news) = (Ground::new(Place::new(Branch::Doom, 17)), News::default());
            ground.observe(&view, &mut news);
            let things = ground.new_things(&view, &mut news);
            let at = |x| square(Pos::new(8, x));
            assert_eq!(news.stairs, if rogue { vec![at(12)] } else { vec![] });
            assert_eq!(
                things.iter().map(|t| t.0).collect::<Vec<_>>(),
                [at(if rogue { 13 } else { 12 })]
            );
            (ground.typ(at(13)), ground.cells[at(15).cell()])
        };
        assert_eq!(read(true), (ROOM, (DOOR, OPEN)));
        assert_eq!(read(false).0, UNSEEN);
    }

    /// The Samurai's Quest begins outside a wall with two doors, and from beside them little of the wall is seen.
    #[test]
    fn a_door_whose_wall_is_half_seen_is_no_book() {
        let mut grid = Grid::new();
        for (y, row) in ["  .+", "  .+", "  .. "].iter().enumerate() {
            for (x, ch) in row.chars().enumerate() {
                let fg = if ch == '+' { Colour::Brown } else { Colour::Default };
                grid.cells[y + 8][x + 9] = Cell { ch, fg, ..Cell::BLANK };
            }
        }
        grid.cells[7][12] = Cell { ch: '|', ..Cell::BLANK };
        grid.cells[10][12] = Cell::BLANK;
        let view = View::parse(&grid, Pos::new(9, 11));
        let mut ground = Ground::new(Place::new(Branch::Quest, 1));
        ground.observe(&view, &mut News::default());
        for y in [8, 9] {
            assert!(ground.shut(square(Pos::new(y, 12))), "row {y}");
        }
    }
}
