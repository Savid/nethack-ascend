//! Squares, directions and places. The game counts a square's column from 1 and its row from 0; the reader counts both
//! one the other way, so the two are different types and only this file converts them.

use std::fmt;

use serde::{Deserialize, Serialize};

pub const COLS: usize = 80;
pub const ROWS: usize = 21;
pub const CELLS: usize = COLS * ROWS;

/// A square as the game numbers it: rows, levels and every rule use it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "[u8; 2]", into = "[u8; 2]")]
pub struct Square {
    pub x: u8,
    pub y: u8,
}

/// A square as the reader numbers it, in requests and replies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "[u8; 2]", into = "[u8; 2]")]
pub struct Shown {
    pub x: u8,
    pub y: u8,
}

impl Square {
    pub const fn new(x: u8, y: u8) -> Square {
        Square { x, y }
    }

    pub fn shown(self) -> Shown {
        Shown {
            x: self.x - 1,
            y: self.y + 1,
        }
    }

    /// The square `n` steps off in direction `d`, unless it is off the map.
    pub fn step(self, d: Dir, n: i16) -> Option<Square> {
        let (dx, dy) = d.delta();
        Square::on_map(
            i16::from(self.x) + n * i16::from(dx),
            i16::from(self.y) + n * i16::from(dy),
        )
    }

    pub fn on_map(x: i16, y: i16) -> Option<Square> {
        ((1..COLS as i16).contains(&x) && (0..ROWS as i16).contains(&y)).then_some(Square { x: x as u8, y: y as u8 })
    }

    /// Moves of a king between the two: 1 for beside.
    pub fn dist(self, o: Square) -> u8 {
        self.x.abs_diff(o.x).max(self.y.abs_diff(o.y))
    }

    pub fn beside(self, o: Square) -> bool {
        self.dist(o) == 1
    }

    pub fn around(self) -> impl Iterator<Item = (Dir, Square)> {
        Dir::ALL.into_iter().filter_map(move |d| Some((d, self.step(d, 1)?)))
    }

    /// The direction `o` lies in, when it is on a straight line: the way a ray, a kick or a step at it goes.
    pub fn toward(self, o: Square) -> Option<Dir> {
        let (dx, dy) = (i16::from(o.x) - i16::from(self.x), i16::from(o.y) - i16::from(self.y));
        if dx != 0 && dy != 0 && dx.abs() != dy.abs() {
            return None;
        }
        let to = (dx.signum() as i8, dy.signum() as i8);
        Dir::ALL.into_iter().find(|d| d.delta() == to)
    }

    /// The keys that move the game's cursor from here to `o`: eight squares for a capital.
    pub fn cursor_to(self, o: Square) -> String {
        let moves = |by: i16, back: [&str; 2], on: [&str; 2]| {
            let [far, one] = if by < 0 { back } else { on };
            let n = usize::from(by.unsigned_abs());
            far.repeat(n / 8) + &one.repeat(n % 8)
        };
        let (dx, dy) = (i16::from(o.x) - i16::from(self.x), i16::from(o.y) - i16::from(self.y));
        moves(dx, ["H", "h"], ["L", "l"]) + &moves(dy, ["K", "k"], ["J", "j"])
    }

    pub fn cell(self) -> usize {
        usize::from(self.y) * COLS + usize::from(self.x)
    }

    pub fn of_cell(i: usize) -> Square {
        Square {
            x: (i % COLS) as u8,
            y: (i / COLS) as u8,
        }
    }
}

impl Shown {
    pub fn square(self) -> Square {
        Square {
            x: self.x + 1,
            y: self.y.saturating_sub(1),
        }
    }
}

impl fmt::Display for Shown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{},{}", self.x, self.y)
    }
}

macro_rules! pair {
    ($($t:ident)*) => {$(
        impl From<[u8; 2]> for $t {
            fn from([x, y]: [u8; 2]) -> $t {
                $t { x, y }
            }
        }
        impl From<$t> for [u8; 2] {
            fn from(s: $t) -> [u8; 2] {
                [s.x, s.y]
            }
        }
    )*};
}
pair!(Square Shown);

/// A direction, by the key that moves in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Dir {
    H,
    J,
    K,
    L,
    Y,
    U,
    B,
    N,
}

impl Dir {
    /// Straight ones first, so a route of equal length prefers them.
    pub const ALL: [Dir; 8] = [Dir::H, Dir::J, Dir::K, Dir::L, Dir::Y, Dir::U, Dir::B, Dir::N];

    pub const fn delta(self) -> (i8, i8) {
        match self {
            Dir::H => (-1, 0),
            Dir::J => (0, 1),
            Dir::K => (0, -1),
            Dir::L => (1, 0),
            Dir::Y => (-1, -1),
            Dir::U => (1, -1),
            Dir::B => (-1, 1),
            Dir::N => (1, 1),
        }
    }

    pub const fn key(self) -> char {
        match self {
            Dir::H => 'h',
            Dir::J => 'j',
            Dir::K => 'k',
            Dir::L => 'l',
            Dir::Y => 'y',
            Dir::U => 'u',
            Dir::B => 'b',
            Dir::N => 'n',
        }
    }

    pub fn of_key(k: char) -> Option<Dir> {
        Dir::ALL.into_iter().find(|d| d.key() == k)
    }

    pub const fn diagonal(self) -> bool {
        let (dx, dy) = self.delta();
        dx != 0 && dy != 0
    }
}

/// The game's dungeons, by the numbers its rows give them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(from = "u8", into = "u8")]
#[repr(u8)]
pub enum Branch {
    #[default]
    Doom,
    Gehennom,
    Mines,
    Quest,
    Sokoban,
    Ludios,
    Vlad,
    Planes,
    Tutorial,
}

impl From<u8> for Branch {
    fn from(n: u8) -> Branch {
        use Branch::*;
        [Doom, Gehennom, Mines, Quest, Sokoban, Ludios, Vlad, Planes, Tutorial]
            .get(usize::from(n))
            .copied()
            .unwrap_or(Tutorial)
    }
}

impl From<Branch> for u8 {
    fn from(b: Branch) -> u8 {
        b as u8
    }
}

/// A level's place: its dungeon and its number there, from 1. Its depth (the Dlvl shown) is [`crate::map::Dungeon`]'s to say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Place {
    pub branch: Branch,
    pub level: u8,
}

impl Place {
    pub const fn new(branch: Branch, level: u8) -> Place {
        Place { branch, level }
    }
}

/// A square of a level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Spot {
    pub place: Place,
    pub at: Square,
}
