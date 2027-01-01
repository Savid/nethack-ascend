//! Ways across a level by its whole map, seen or not. The reader's own `go` knows only what the screen has shown.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::geom::{Branch, CELLS, Dir, Square};
use crate::map::{Door, Level, Terrain, Trap, TrapKind};

/// What a hero can cross, and what it keeps off.
#[derive(Clone, Copy, Default)]
pub struct Way<'a> {
    /// Its pack is light enough to squeeze between two corners of rock (`hack.c` `cant_squeeze_thru`).
    pub slim: bool,
    /// It levitates or flies: water, lava and ground traps are nothing to it.
    pub floats: bool,
    /// It walks through water, and carries nothing that water spoils.
    pub wet: bool,
    /// It goes into water only where no land leads on. In Juiblex' swamp a xorn with the Amulet waded for choice, as what is in the open costs it more, and
    /// washed four scrolls of charging blank, some 24 bodies for a Tourist.
    pub dry: bool,
    /// It digs through rock and walls that can be.
    pub digs: bool,
    /// It walks through rock, walls and doors, and keeps to them where it can.
    pub phases: bool,
    /// It minds the open less, where the way through the rock is a longer one.
    pub bold: bool,
    /// It digs through the maze about the Castle too.
    pub mazes: bool,
    /// It keeps off the water's edge, where what swims there may drown it.
    pub shy: bool,
    /// It has a wand that fells trees. No pick-axe does.
    pub fells: bool,
    /// It has no hands, and opens no door.
    pub handless: bool,
    /// It searches for the doors and corridors still hidden.
    pub secrets: bool,
    /// It resists magic, so a level teleporter or a polymorph trap does nothing.
    pub resists: bool,
    /// Squares held by a boulder, a peaceful monster or a danger.
    pub avoid: &'a [Square],
    /// Squares held by a peaceful monster that the hero may swap places with.
    pub swaps: &'a [Square],
    /// Steps the game has refused, whatever the map says of them.
    pub refused: &'a [(Square, Dir)],
}

/// What a step costs, in plain steps. A trap costs the detour worth taking round it.
const PLAIN: u32 = 1;
/// A step in the open, for one that is safer in the rock, and one in the rock where what stands in the open still reaches it.
const BARE: u32 = 9;
const EDGE: u32 = 6;
const SWIM: u32 = 4;
const BATH: u32 = 500;
const WALL: u32 = 15;
const LOCKED: u32 = 4;
const DIG: u32 = 6;
const SEARCH: u32 = 12;
const SWAP: u32 = 10;
const SHORE: u32 = 5;
const TRAP: u32 = 8;
const BAD_TRAP: u32 = 40;

impl Way<'_> {
    /// Whether it goes into water there, which takes an `m` before the step: nobody steps into water that it sees without one (`hack.c`
    /// `swim_move_danger`).
    pub fn wades(&self, level: &Level, to: Square) -> bool {
        let wall = level.terrain(to) == Terrain::WaterWall;
        self.wet && (wall || !self.floats && drowns(level.terrain(to)))
    }

    /// What a trap on the way adds, `None` for one never stepped on.
    fn trap(&self, t: Trap) -> Option<u32> {
        if self.floats && t.kind.on_ground() {
            return Some(0);
        }
        match t.kind {
            // Each leaves the level.
            TrapKind::MagicPortal | TrapKind::Hole | TrapKind::TrapDoor => None,
            TrapKind::LevelTeleport | TrapKind::Polymorph if !self.resists => None,
            TrapKind::LevelTeleport | TrapKind::Polymorph | TrapKind::VibratingSquare => Some(0),
            // No fire burns a xorn.
            TrapKind::Fire if self.phases => Some(0),
            TrapKind::Web | TrapKind::SqueakyBoard | TrapKind::Bear | TrapKind::Rust => Some(TRAP),
            _ => Some(BAD_TRAP),
        }
    }

    /// What stepping onto a square costs, `None` for one it does not enter.
    fn enter(&self, level: &Level, to: Square) -> Option<u32> {
        let cell = level.cell(to);
        let shore = || to.around().any(|(_, s)| drowns(level.terrain(s)));
        let trap = level.trap(to);
        // Lava runs into the hole a mine blows beside it. One hero stood in that, and lost its cloak and a life.
        if !self.floats && trap.is_some_and(|t| t.kind == TrapKind::LandMine) && shore() {
            return None;
        }
        let step = match cell.terrain() {
            Terrain::Unseen
            | Terrain::Rock
            | Terrain::Wall
            | Terrain::SecretDoor
            | Terrain::SecretCorridor
            | Terrain::Door(_)
            | Terrain::Tree
            | Terrain::Bars
                // Nobody stands on the map's top row.
                if self.phases && to.y > 0 && !level.firm(to) =>
            {
                let open = |s| matches!(level.terrain(s), Terrain::Floor | Terrain::Door(_));
                if !self.bold && to.around().any(|(_, s)| open(s)) {
                    EDGE
                } else {
                    PLAIN
                }
            }
            Terrain::Floor if !self.phases && level.balked(to) => return None,
            Terrain::Floor if self.phases => if self.bold { 2 * PLAIN } else { BARE },
            Terrain::Tree if self.fells && !level.undiggable(to) => DIG,
            Terrain::Unseen | Terrain::Rock | Terrain::Wall | Terrain::SecretDoor | Terrain::SecretCorridor
                if self.digs
                    && (!level.undiggable(to) || self.mazes && level.castle_maze(to))
                    // A Monk stood in a hole that he had dug in the rock before the walls of what he did not know for the Wizard's Tower.
                    && !(self.mazes && level.firm(to)) =>
            {
                DIG
            }
            Terrain::SecretDoor | Terrain::SecretCorridor if self.secrets => SEARCH,
            Terrain::Water | Terrain::Raised | Terrain::Lava if self.floats => PLAIN,
            Terrain::Water | Terrain::Raised if self.wet => if self.dry { BATH } else { SWIM },
            // It stands to the ceiling: wings are no way over it, and who does not breathe walks through (`trap.c` `drown`). One whose body gives
            // out in there drowns, so it goes across and not along.
            Terrain::WaterWall if self.wet && level.place.branch != Branch::Planes => WALL,
            Terrain::Door(Door::Closed | Door::Locked) if self.handless => return None,
            // Its keeper is paid for a shop's door, or kills for it.
            Terrain::Door(Door::Locked) if level.guarded(to) || to.around().any(|(_, s)| level.shop(s)) => return None,
            Terrain::Door(Door::Locked) => LOCKED,
            Terrain::Door(_) | Terrain::Floor | Terrain::Stairs | Terrain::Fountain | Terrain::Throne => PLAIN,
            // A hero that slipped on it into a pool had all its scrolls washed blank.
            Terrain::Ice if !self.floats && !self.wet && shore() => BAD_TRAP,
            Terrain::Sink | Terrain::Altar | Terrain::Grave | Terrain::Ice | Terrain::Air | Terrain::Cloud => PLAIN,
            _ => return None,
        };
        let step = step
            // What lives in it bites a xorn too, and an eel drowns it: the Castle's took four of one Valkyrie's bodies.
            + if self.shy && !self.floats && shore() {
                SHORE
            } else {
                0
            };
        Some(step + trap.map_or(Some(0), |t| self.trap(t))?)
    }
}

/// Whether a hero that does not float goes under in it.
pub fn drowns(t: Terrain) -> bool {
    matches!(t, Terrain::Water | Terrain::Raised | Terrain::Lava)
}

/// Whether the square is a door's, which no diagonal step enters or leaves. A broken door or an empty doorway is none.
fn doorway(level: &Level, s: Square) -> bool {
    matches!(
        level.terrain(s),
        Terrain::Door(Door::Open | Door::Closed | Door::Locked) | Terrain::SecretDoor
    )
}

/// How far a hero is from every square it can come to.
pub struct Reach {
    cost: Vec<u32>,
    /// The step that came to each square.
    by: Vec<Option<Dir>>,
}

/// What a search asks of a square again and again.
#[derive(Clone, Copy)]
struct Entry {
    step: Option<u32>,
    doorway: bool,
    avoided: bool,
}

impl Reach {
    pub fn new(level: &Level, from: Square, way: &Way) -> Reach {
        Reach::until(level, from, (None, None), |_, _| false, way)
    }

    /// The same for what costs no more than `most`. Of anything further it may say too much, or that there is no way.
    pub fn within(level: &Level, from: Square, most: u32, way: &Way) -> Reach {
        Reach::until(level, from, (None, None), |cost, _| cost > most, way)
    }

    /// What it costs to come to one square, as [`Reach::new`] has it, with no look at what is further, and first at what lies nearer to it: to who walks
    /// through rock nearly each square of a level is open.
    pub fn of(level: &Level, from: Square, to: Square, way: &Way) -> Option<u32> {
        Reach::until(level, from, (None, Some(to)), |_, at| at == to, way).cost(to)
    }

    /// Goes on until it is `done` at a square, whose cost it knows then, as that of all it came to before. Where it looks `toward` a square it takes those
    /// first from which that may be come to for the least, and no step costs less than a plain one.
    fn until(
        level: &Level,
        from: Square,
        (goal, toward): (Option<Square>, Option<Square>),
        done: impl Fn(u32, Square) -> bool,
        way: &Way,
    ) -> Reach {
        let mut r = Reach {
            cost: vec![u32::MAX; CELLS],
            by: vec![None; CELLS],
        };
        let ahead = |s: Square| toward.map_or(0, |to| PLAIN * u32::from(s.dist(to)));
        let mut open = BinaryHeap::from([Reverse((ahead(from), from))]);
        r.cost[from.cell()] = 0;
        let mut entries: Vec<Option<Entry>> = vec![None; CELLS];
        // A xorn keeps off some hundred squares, those about each foe.
        let mut avoided = vec![false; CELLS];
        way.avoid.iter().for_each(|s| avoided[s.cell()] = true);
        let mut entry = |s: Square| {
            *entries[s.cell()].get_or_insert_with(|| Entry {
                step: way
                    .enter(level, s)
                    .map(|step| step + if way.swaps.contains(&s) { SWAP } else { 0 }),
                doorway: doorway(level, s),
                avoided: avoided[s.cell()],
            })
        };
        while let Some(Reverse((least, at))) = open.pop() {
            let cost = least - ahead(at);
            if done(cost, at) {
                break;
            }
            if cost > r.cost[at.cell()] {
                continue;
            }
            let doorway = doorway(level, at);
            for (dir, to) in at.around() {
                // Most squares around are come to already, and no step costs less than a plain one.
                if cost + PLAIN >= r.cost[to.cell()] {
                    continue;
                }
                let entry = entry(to);
                let step = match entry.step {
                    // The goal may be the portal or the trap door itself.
                    None if Some(to) == goal && level.trap(to).is_some() => PLAIN,
                    None => continue,
                    Some(_) if entry.avoided && Some(to) != goal => continue,
                    Some(step) => step,
                };
                let next = cost + step;
                let barred = || !way.phases && (doorway || entry.doorway || !way.slim && tight(level, at, dir));
                let refused = || way.refused.contains(&(at, dir)) || level.refuses(at, dir);
                if next < r.cost[to.cell()] && !(dir.diagonal() && barred() || refused()) {
                    r.cost[to.cell()] = next;
                    r.by[to.cell()] = Some(dir);
                    open.push(Reverse((next + ahead(to), to)));
                }
            }
        }
        r
    }

    /// What it costs to come to a square, `None` when there is no way.
    pub fn cost(&self, to: Square) -> Option<u32> {
        Some(self.cost[to.cell()]).filter(|c| *c != u32::MAX)
    }

    /// The steps to a square and the squares they enter.
    pub fn path(&self, to: Square) -> Option<Vec<(Dir, Square)>> {
        self.cost(to)?;
        let (mut path, mut at) = (Vec::new(), to);
        while let Some(dir) = self.by[at.cell()] {
            path.push((dir, at));
            at = at.step(dir, -1)?;
        }
        path.reverse();
        Some(path)
    }
}

/// Whether a diagonal step squeezes between two squares of rock or wall, which takes a light pack. What is hidden there is
/// rock until it is found.
fn tight(level: &Level, at: Square, dir: Dir) -> bool {
    let (dx, dy) = dir.delta();
    let shut = |x: i8, y: i8| {
        let side = Square::on_map(i16::from(at.x) + i16::from(x), i16::from(at.y) + i16::from(y));
        side.is_none_or(|s| {
            matches!(
                level.terrain(s),
                Terrain::Unseen
                    | Terrain::Rock
                    | Terrain::Wall
                    | Terrain::Tree
                    | Terrain::SecretDoor
                    | Terrain::SecretCorridor
            )
        })
    };
    shut(dx, 0) && shut(0, dy)
}

/// What a hero sees to on its feet before a ring lifts it, where that alone brings it to a square: the first locked or hidden door or boulder on the way
/// there, short of water and lava. Whoever levitates kicks no door open and pushes no boulder (`dokick.c`, `hack.c` `moverock`), and the stairs of all
/// four of Medusa's levels lie behind locked doors on an island. `None` where its feet lead there, or not even the ring does.
pub fn shut_off(
    level: &Level,
    from: Square,
    to: Square,
    afoot: &Way,
    aloft: &Way,
    boulders: &[Square],
) -> Option<Option<Square>> {
    if Reach::of(level, from, to, afoot).is_some() {
        return None;
    }
    let round = Way {
        avoid: boulders,
        ..*aloft
    };
    let path = route(level, from, to, &round).or_else(|| route(level, from, to, aloft))?;
    let shut = |q: &Square| {
        let door = matches!(
            level.terrain(*q),
            Terrain::Door(Door::Locked) | Terrain::SecretDoor | Terrain::SecretCorridor
        );
        door || boulders.contains(q)
    };
    let mut dry = path.iter().map(|(_, q)| *q).take_while(|q| !drowns(level.terrain(*q)));
    Some(dry.find(shut))
}

/// The cheapest way from one square to another: the steps, and the squares they enter.
pub fn route(level: &Level, from: Square, to: Square, way: &Way) -> Option<Vec<(Dir, Square)>> {
    Reach::until(level, from, (Some(to), None), |_, at| at == to, way).path(to)
}
