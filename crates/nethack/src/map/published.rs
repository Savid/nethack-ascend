//! NetHack's own maps of its special levels (`dat/*.lua`), which any player can read. A level may be made turned over, left for
//! right, top for bottom or both; what the hero has seen of it tells which way it lies, and so what the rest of it is.

use std::sync::LazyLock;

use crate::geom::{CELLS, Square};
use crate::map::{Door, Terrain};

/// One map as the file draws it.
struct Map {
    name: &'static str,
    /// Where its first character is, unless the level is turned over.
    corner: (u8, u8),
    /// What the columns of a square and its mirror add up to, and the rows. Earth's differ with its edge.
    sums: [Vec<u8>; 2],
    /// Squares drawn as the first that may be the second.
    may: Vec<(u8, u8)>,
    rows: Vec<&'static [u8]>,
    /// By the map's own columns and rows. One whose name ends in `?` is at one of the squares given for it.
    things: Vec<(&'static str, (u8, u8))>,
}

/// A level's map, lying one of the ways it may.
#[derive(Clone, Copy)]
pub struct Laid {
    map: &'static Map,
    /// The sums it is mirrored by.
    across: Option<u8>,
    down: Option<u8>,
}

static MAPS: LazyLock<Vec<Map>> = LazyLock::new(|| {
    let mut maps: Vec<Map> = Vec::new();
    for line in include_str!("published.txt").lines() {
        let words: Vec<&'static str> = line.split(' ').collect();
        let number = |i: usize| words.get(i).and_then(|w| w.parse().ok()).unwrap_or(0);
        if let ["=", name, ..] = words[..] {
            maps.push(Map {
                name,
                corner: (number(2), number(3)),
                sums: Default::default(),
                may: Vec::new(),
                rows: Vec::new(),
                things: Vec::new(),
            });
        }
        let Some(map) = maps.last_mut() else { continue };
        match (line.as_bytes(), &words[..]) {
            ([b':', row @ ..], _) => map.rows.push(row),
            ([b'?', b' ', from, to], _) => map.may.push((*from, *to)),
            (_, ["/", across, down]) => {
                map.sums = [across, down].map(|s| s.split(',').filter_map(|n| n.parse().ok()).collect());
            }
            (_, [thing, _, _]) => map.things.push((thing, (number(1), number(2)))),
            _ => {}
        }
    }
    maps
});

/// What a square is by its character in the file. `None` where the map leaves what the level was filled with.
fn drawn(c: u8) -> Option<Terrain> {
    Some(match c {
        b' ' => Terrain::Rock,
        b'-' | b'|' => Terrain::Wall,
        b'T' => Terrain::Tree,
        b'S' => Terrain::SecretDoor,
        b'H' => Terrain::SecretCorridor,
        b'}' | b'P' => Terrain::Water,
        b'W' => Terrain::WaterWall,
        b'L' => Terrain::Lava,
        b'Z' => Terrain::LavaWall,
        b'F' => Terrain::Bars,
        b'+' => Terrain::Door(Door::Closed),
        b'\\' => Terrain::Throne,
        b'{' => Terrain::Fountain,
        b'I' => Terrain::Ice,
        b'A' => Terrain::Air,
        b'C' => Terrain::Cloud,
        b'.' | b'#' | b'B' => Terrain::Floor,
        _ => return None,
    })
}

/// What a thing makes of its square.
fn made(thing: &str) -> Option<Terrain> {
    Some(match thing {
        "up" | "down" => Terrain::Stairs,
        "altar" => Terrain::Altar,
        "fountain" => Terrain::Fountain,
        "locked" => Terrain::Door(Door::Locked),
        "drawbridge" => Terrain::Raised,
        _ => return None,
    })
}

/// How much it tells against a map that a square drawn as one is seen as the other. Play opens what is shut, and fills in water
/// and lava; nothing in it does the reverse.
fn against(drawn: Terrain, seen: Terrain) -> u32 {
    use Terrain::*;
    let sort = |t| match t {
        Rock | Wall | Tree | SecretDoor | SecretCorridor | Bars => 0,
        Water | WaterWall | Raised | Lava | LavaWall => 1,
        Air | Cloud => 2,
        Stairs | Altar => 3,
        _ => 4,
    };
    match (sort(drawn), sort(seen)) {
        (1, 1) if (drawn == Lava) != (seen == Lava) => Laid::OUT,
        (3, 3) if drawn != seen => Laid::OUT,
        (a, b) if a == b => 0,
        (0 | 1, 4) => 1,
        _ => Laid::OUT,
    }
}

/// The ways the level of this name may lie, by where the hero came in, if the map says where that is, and by what was seen of it:
/// more than one until something seen tells them apart. None is ruled out for squares that differ by chance. Several maps go by one
/// name, such as Medusa's.
pub fn fitting(name: &str, entry: Square, seen: impl Fn(Square) -> Option<Terrain>) -> Vec<Laid> {
    fit(name, Some(entry), seen).0
}

/// Those, and how much of what was seen tells against the best.
fn fit(name: &str, entry: Option<Square>, seen: impl Fn(Square) -> Option<Terrain>) -> (Vec<Laid>, u32) {
    let of = |m: &&Map| {
        m.name
            .strip_prefix(name)
            .is_some_and(|n| n.is_empty() || n.starts_with('-'))
    };
    let ways = |s: &'static [u8]| [None].into_iter().chain(s.iter().copied().map(Some));
    let laid = MAPS.iter().filter(of).flat_map(|map| {
        ways(&map.sums[0]).flat_map(move |across| ways(&map.sums[1]).map(move |down| Laid { map, across, down }))
    });
    let mut laid: Vec<Laid> = laid.collect();
    // Earth's open squares are few and one in twenty of its rock is open too: by those alone copies took it for turned the wrong way,
    // and ended walking at rock. She may be a step or two off by the time she looks.
    let comes = |l: &Laid| l.places("arrival").any(|q| entry.is_some_and(|e| e.dist(q) <= 2));
    if laid.iter().any(comes) {
        laid.retain(comes);
    }
    let seen: Vec<(Square, Terrain)> = (0..CELLS)
        .map(Square::of_cell)
        .filter_map(|s| Some((s, seen(s)?)))
        .collect();
    let told: Vec<(Laid, u32)> = laid
        .into_iter()
        .map(|l| (l, seen.iter().map(|(s, t)| l.against(*s, *t)).sum()))
        .collect();
    let least = told.iter().map(|t| t.1).min().unwrap_or(0);
    let fits = told.into_iter().filter(|t| t.1 < least + Laid::OUT).map(|t| t.0);
    (fits.collect(), least)
}

/// How many squares seen make a map known.
const ENOUGH: usize = 30;

/// How many make one of Gehennom's towers known. With half as many 39 of 2,700 searches took a maze for the Wizard's.
const TOWER: usize = 2 * ENOUGH;

/// How many squares of the Wizard's Tower there must be to one point against it. Its levels had 8 against 364 at the most. A plain
/// maze has as much against as for in the end, but one looked like the tower for a moment, with 3 against 30.
const SURE: usize = 40;

/// How much was seen of what the map of a name draws, but for rock, and how much of all that was seen tells against it.
fn told(name: &str, seen: impl Fn(Square) -> Option<Terrain>) -> Option<(usize, u32)> {
    let (fits, least) = fit(name, None, &seen);
    let first = fits.first()?;
    let drawn = |s: &Square| seen(*s).is_some() && first.terrain(*s).is_some_and(|t| t != Terrain::Rock);
    Some(((0..CELLS).map(Square::of_cell).filter(drawn).count(), least))
}

/// Whether a level goes by this name, by what was seen of it: enough of what the map draws, next to nothing against it, and no other
/// like it would do as well. `None` without a map.
pub fn known(name: &str, seen: impl Fn(Square) -> Option<Terrain>) -> Option<bool> {
    /// Gehennom's towers.
    const TOWERS: [&str; 5] = ["wizard1", "wizard2", "wizard3", "fakewiz1", "fakewiz2"];
    let (count, least) = told(name, &seen)?;
    let mut others = TOWERS.iter().filter(|o| TOWERS.contains(&name) && **o != name);
    let worse = |o: &&str| told(o, &seen).is_none_or(|(n, against)| n < ENOUGH || against >= least + Laid::OUT);
    // So lie the lairs of Asmodeus, Baalzebub and Orcus among mazes.
    let (enough, sure) = if TOWERS.contains(&name) || ["asmodeus", "baalz", "orcus"].contains(&name) {
        (TOWER, SURE)
    } else {
        (ENOUGH, 8)
    };
    Some(count >= enough && least as usize * sure <= count && others.all(worse))
}

/// Whether a level goes by this name by its stairs down and what was seen about them, all of which its map has there.
pub fn known_by_stairs(name: &str, down: Square, seen: impl Fn(Square) -> Option<Terrain>) -> bool {
    const FEW: usize = 6;
    let (fits, least) = fit(name, None, &seen);
    let lies = fits.iter().find(|l| l.places("down").any(|q| q == down));
    let same = |l: &Laid| {
        let all = (0..CELLS).map(Square::of_cell);
        all.filter(|s| seen(*s).is_some() && l.terrain(*s).is_some()).count()
    };
    least == 0 && lies.is_some_and(|l| same(l) >= FEW)
}

/// How much of what was seen of a level is as one of the three levels of the Wizard's Tower has it, which look the same from
/// outside, and how much tells against that.
pub fn outline(seen: impl Fn(Square) -> Option<Terrain>) -> (u32, u32) {
    let all = ["wizard1", "wizard2", "wizard3"].map(|n| told(n, &seen).unwrap_or_default());
    let best = all.into_iter().min_by_key(|(_, against)| *against).unwrap_or_default();
    (best.0 as u32, best.1)
}

/// Whether what was seen makes it one of them. `None` until enough was.
pub fn is_tower((fits, against): (u32, u32)) -> Option<bool> {
    if fits as usize >= TOWER && against as usize * SURE <= fits as usize {
        Some(true)
    } else {
        (against >= 4 * Laid::OUT && 8 * against > fits).then_some(false)
    }
}

/// Whether a square is a hidden door by one way that still fits and wall by the others, which nothing seen tells apart.
pub fn may_hide(fits: &[Laid], s: Square) -> bool {
    let hides = |l: &Laid| l.terrain(s) == Some(Terrain::SecretDoor);
    fits.iter().any(hides) && fits.iter().all(|l| hides(l) || l.terrain(s) == Some(Terrain::Wall))
}

/// What a square is by every way that still fits, if they agree. It says nothing of what play has changed since. A door that is
/// locked by one and shut by another is taken for locked: of the Astral Plane's two wings no look tells which is which.
pub fn agreed(fits: &[Laid], s: Square) -> Option<Terrain> {
    let both = |a: Terrain, b: Terrain| match (a, b) {
        _ if a == b => Some(a),
        (Terrain::Door(_), Terrain::Door(_)) => Some(Terrain::Door(Door::Locked)),
        _ => None,
    };
    let (first, rest) = fits.split_first()?;
    rest.iter().try_fold(first.terrain(s)?, |is, l| both(is, l.terrain(s)?))
}

/// The squares a thing may be at, by all the ways that still fit.
pub fn places(fits: &[Laid], thing: &str) -> Vec<Square> {
    let mut all: Vec<Square> = fits.iter().flat_map(|l| l.places(thing)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

impl Laid {
    /// What rules a way out beside a better one.
    const OUT: u32 = 4;

    /// Turns a square of the level into the map's own column and row, or one of a level turned the other way.
    fn turned(&self, x: u8, y: u8) -> (u8, u8) {
        let over = |sum: Option<u8>, n: u8| sum.map_or(n, |sum| sum.wrapping_sub(n));
        (over(self.across, x), over(self.down, y))
    }

    fn at(&self, s: Square) -> Option<(u8, u8)> {
        let (x, y) = self.turned(s.x, s.y);
        Some((x.checked_sub(self.map.corner.0)?, y.checked_sub(self.map.corner.1)?))
    }

    fn character(&self, (x, y): (u8, u8)) -> Option<u8> {
        let row = self.map.rows.get(usize::from(y))?;
        // Rows go without the blanks at their end.
        let wide = self.map.rows.iter().any(|r| r.len() > usize::from(x));
        wide.then_some(row.get(usize::from(x)).copied().unwrap_or(b' '))
    }

    /// The squares a thing may be at.
    pub fn places(&self, thing: &str) -> impl Iterator<Item = Square> {
        let at = self
            .map
            .things
            .iter()
            .filter(move |t| t.0.trim_end_matches('?') == thing);
        at.map(|t| {
            let (x, y) = t.1;
            let (x, y) = self.turned(x + self.map.corner.0, y + self.map.corner.1);
            Square::new(x, y)
        })
    }

    /// What a thing there makes of a square.
    fn made(&self, at: (u8, u8), thing: impl Fn(&str) -> bool) -> Option<Terrain> {
        let here = self.map.things.iter().filter(|t| t.1 == at && thing(t.0));
        here.filter_map(|t| made(t.0.trim_end_matches('?'))).next()
    }

    /// What the map says a square is.
    pub fn terrain(&self, s: Square) -> Option<Terrain> {
        let at = self.at(s)?;
        let c = self.character(at)?;
        self.made(at, |t| !t.ends_with('?')).or_else(|| drawn(c))
    }

    fn against(&self, s: Square, seen: Terrain) -> u32 {
        let Some(at) = self.at(s) else { return 0 };
        let Some(is) = self.terrain(s) else { return 0 };
        let c = self.character(at);
        let may = |m: &(u8, u8)| Some(m.0) == c && drawn(m.1).is_some_and(|t| against(t, seen) == 0);
        match against(is, seen) {
            0 => 0,
            _ if self.made(at, |_| true) == Some(seen) => 0,
            _ if self.map.may.iter().any(may) => 1,
            told => told,
        }
    }
}
