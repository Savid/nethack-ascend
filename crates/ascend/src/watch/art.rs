//! Pictures of blocks, which any theme may draw. A cell has two dots, one over the other, each about as wide as it is high and of any colour.
//!
//! A piece is a file in `art/` and a line in the list below, one for each size, which is its number of rows. The file has the piece's
//! colours, a letter for each, and then its dots, two lines to a row: the letter of a dot's colour, or `.` where the picture ends. After a
//! colour may stand which part of the picture it is of, for a theme that lights one after another.

use std::sync::LazyLock;

use super::canvas::{Canvas, Rgb};
use super::ink::GROUND;
use super::story::Story;

/// A dot of a picture: its colour, and the part it is of.
#[derive(Clone, Copy)]
pub struct Dot {
    pub ink: Rgb,
    pub of: &'static str,
}

pub struct Piece {
    pub w: usize,
    /// In rows of cells.
    pub h: usize,
    /// Two rows for each of cells, and nothing where the picture ends.
    pub dots: Vec<Option<Dot>>,
}

macro_rules! pieces {
    ($($name:ident $file:literal,)*) => {
        $(pub static $name: LazyLock<Piece> = LazyLock::new(|| Piece::read(include_str!(concat!("art/", $file, ".txt"))));)*
    };
}

pieces! {
    AIR_7 "air-7",
    ALTAR_8 "altar-8",
    ALTAR_12 "altar-12",
    ALTAR_17 "altar-17",
    AMULET_6 "amulet-6",
    AMULET_8 "amulet-8",
    AMULET_12 "amulet-12",
    AMULET_16 "amulet-16",
    AMULET_24 "amulet-24",
    AMULET_32 "amulet-32",
    BELL_6 "bell-6",
    BELL_8 "bell-8",
    BELL_12 "bell-12",
    BOOK_6 "book-6",
    BOOK_8 "book-8",
    BOOK_12 "book-12",
    BOTTLE_8 "bottle-8",
    BOTTLE_12 "bottle-12",
    BOTTLE_19 "bottle-19",
    CANDELABRUM_6 "candelabrum-6",
    CANDELABRUM_8 "candelabrum-8",
    CANDELABRUM_12 "candelabrum-12",
    CLIMB_8 "climb-8",
    CLIMB_16 "climb-16",
    CLIMB_24 "climb-24",
    CLIMB_32 "climb-32",
    DIGITS_9 "digits-9",
    DIGITS_WIDE_9 "digits-wide-9",
    DIVE_8 "dive-8",
    DIVE_12 "dive-12",
    EARTH_7 "earth-7",
    FIRE_7 "fire-7",
    FOUNTAIN_8 "fountain-8",
    FOUNTAIN_12 "fountain-12",
    FOUNTAIN_17 "fountain-17",
    GODS_6 "gods-6",
    GODS_8 "gods-8",
    GODS_16 "gods-16",
    GODS_24 "gods-24",
    GODS_32 "gods-32",
    HERO_6 "hero-6",
    HERO_8 "hero-8",
    HERO_10 "hero-10",
    HERO_16 "hero-16",
    HERO_24 "hero-24",
    HERO_32 "hero-32",
    RELICS_8 "relics-8",
    RELICS_16 "relics-16",
    RELICS_24 "relics-24",
    RELICS_32 "relics-32",
    SECONDS_3 "seconds-3",
    THRONE_8 "throne-8",
    THRONE_12 "throne-12",
    THRONE_19 "throne-19",
    WATER_7 "water-7",
}

/// The same picture in some sizes, the largest first.
pub type Sizes = [&'static LazyLock<Piece>];

/// The largest of them that fits in so many columns and rows.
pub fn fits(sizes: &Sizes, w: usize, h: usize) -> Option<&'static Piece> {
    sizes
        .iter()
        .map(|piece| &***piece)
        .find(|piece| piece.w <= w && piece.h <= h)
}

pub static BELL: &Sizes = &[&BELL_12, &BELL_8, &BELL_6];
pub static CANDELABRUM: &Sizes = &[&CANDELABRUM_12, &CANDELABRUM_8, &CANDELABRUM_6];
pub static BOOK: &Sizes = &[&BOOK_12, &BOOK_8, &BOOK_6];
pub static AMULET: &Sizes = &[&AMULET_32, &AMULET_24, &AMULET_16, &AMULET_12, &AMULET_8, &AMULET_6];
pub static THRONE: &Sizes = &[&THRONE_19, &THRONE_12, &THRONE_8];
pub static FOUNTAIN: &Sizes = &[&FOUNTAIN_17, &FOUNTAIN_12, &FOUNTAIN_8];
pub static BOTTLE: &Sizes = &[&BOTTLE_19, &BOTTLE_12, &BOTTLE_8];
pub static HERO: &Sizes = &[&HERO_32, &HERO_24, &HERO_16, &HERO_10, &HERO_8, &HERO_6];
pub static RELICS: &Sizes = &[&RELICS_32, &RELICS_24, &RELICS_16, &RELICS_8];
pub static CLIMB: &Sizes = &[&CLIMB_32, &CLIMB_24, &CLIMB_16, &CLIMB_8];
pub static GODS: &Sizes = &[&GODS_32, &GODS_24, &GODS_16, &GODS_8, &GODS_6];

/// The heroes by their role, all of one size.
pub type Heroes = [(&'static str, LazyLock<Piece>); 13];

macro_rules! heroes {
    ($($name:ident $size:literal,)*) => {
        $(pub static $name: Heroes = heroes!($size: "Archeologist" "archeologist", "Barbarian" "barbarian", "Caveman" "caveman",
            "Healer" "healer", "Knight" "knight", "Monk" "monk", "Priest" "priest", "Ranger" "ranger", "Rogue" "rogue",
            "Samurai" "samurai", "Tourist" "tourist", "Valkyrie" "valkyrie", "Wizard" "wizard");)*
    };
    ($size:literal: $($role:literal $file:literal),*) => {
        [$(($role, LazyLock::new(|| Piece::read(include_str!(concat!("art/", $file, "-", $size, ".txt")))))),*]
    };
}

heroes! {
    HEROES_11 "11",
    HEROES_17 "17",
    HEROES_24 "24",
    HEROES_32 "32",
}

/// The hero who plays, by its role.
pub fn hero(story: &Story, heroes: &'static Heroes) -> Option<&'static Piece> {
    let role = story.hero.is.rsplit(' ').next()?;
    // The game calls some by another name if they are women.
    let role = match role {
        "Priestess" => "Priest",
        "Cavewoman" => "Caveman",
        role => role,
    };
    heroes.iter().find(|(name, _)| *name == role).map(|(_, piece)| &**piece)
}

impl Piece {
    fn read(file: &'static str) -> Piece {
        let part = |hex: &str, i: usize| {
            hex.get(i..i + 2)
                .and_then(|two| u8::from_str_radix(two, 16).ok())
                .unwrap_or(0)
        };
        let (colours, rows) = file.split_once("\n\n").unwrap_or_default();
        let mut inks = [None; 128];
        for line in colours.lines() {
            let mut words = line.split(' ');
            let (letter, hex) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
            if let Some(ink) = letter
                .bytes()
                .next()
                .and_then(|letter| inks.get_mut(usize::from(letter)))
            {
                *ink = Some(Dot {
                    ink: Rgb(part(hex, 0), part(hex, 2), part(hex, 4)),
                    of: words.next().unwrap_or_default(),
                });
            }
        }
        let (w, h) = (
            rows.lines().map(str::len).max().unwrap_or(0),
            rows.lines().count().div_ceil(2),
        );
        let mut dots = vec![None; w * h * 2];
        for (y, row) in rows.lines().enumerate() {
            for (x, letter) in row.bytes().enumerate() {
                dots[y * w + x] = inks.get(usize::from(letter)).copied().flatten();
            }
        }
        Piece { w, h, dots }
    }

    /// The dot in a column and a row of dots, two of which make a row of the screen.
    pub fn dot(&self, x: usize, y: usize) -> Option<Dot> {
        self.dots[y * self.w + x]
    }

    /// Whether any of its dots is in a cell.
    pub fn covers(&self, col: usize, row: usize) -> bool {
        [2 * row, 2 * row + 1]
            .iter()
            .any(|y| self.dots[y * self.w + col].is_some())
    }

    /// Draws it, each dot in the ink that `shows` makes of its column, its row of dots and what it is, or not at all.
    pub fn draw(&self, c: &mut Canvas, x: usize, y: usize, shows: impl Fn(usize, usize, Dot) -> Option<Rgb>) {
        for (row, col) in (0..self.h).flat_map(|row| (0..self.w).map(move |col| (row, col))) {
            self.cell(c, (x + col, y + row), (col, row), &shows);
        }
    }

    /// Draws one of its cells at a place of the screen.
    pub fn cell(
        &self,
        c: &mut Canvas,
        (x, y): (usize, usize),
        (col, row): (usize, usize),
        shows: impl Fn(usize, usize, Dot) -> Option<Rgb>,
    ) {
        let dot = |y: usize| self.dots[y * self.w + col].and_then(|dot| shows(col, y, dot));
        c.halves(x, y, dot(2 * row), dot(2 * row + 1));
    }
}

/// An ink as it comes out of the dark: `part` of the way, and nothing before.
pub fn lit(ink: Rgb, part: f64) -> Option<Rgb> {
    (part > 0.0).then(|| GROUND.toward(ink, part))
}

/// What a thing looks like that is not there yet: its shape, and a little of its light.
pub fn bare(Rgb(r, g, b): Rgb, ink: Rgb) -> Rgb {
    let light = (f64::from(r) * 0.3 + f64::from(g) * 0.5 + f64::from(b) * 0.2) / 255.0;
    GROUND.toward(ink, 0.45 + 0.9 * light)
}

/// Large letters with a shadow, light on their upper edges: a dot of a letter is one row high and as many cells wide as `across`.
pub fn lettering(text: &str, across: usize, inks: [Rgb; 3]) -> Piece {
    let (w, h) = (super::light::width(text) * across + 1, 8);
    let mut dots = vec![None; w * h * 2];
    let mut set = |x: usize, y: usize, ink: Rgb| dots[y * w + x] = Some(Dot { ink, of: "" });
    let all: Vec<(usize, usize)> = super::light::letters(text).collect();
    let each = || {
        all.iter()
            .flat_map(|(x, y)| (0..2 * across).map(move |i| (x * across + i % across, y * 2 + i / across)))
    };
    for (x, y) in each() {
        set(x + 1, y + 1, inks[2].toward(GROUND, 0.78));
    }
    for (x, y) in each() {
        let part = y as f64 / 13.0;
        let ink = if part < 0.5 {
            inks[0].toward(inks[1], part * 2.0)
        } else {
            inks[1].toward(inks[2], part * 2.0 - 1.0)
        };
        let edge = y % 2 == 0 && (y == 0 || !all.contains(&(x / across, y / 2 - 1)));
        set(x, y, ink.toward(Rgb(255, 255, 255), if edge { 0.6 } else { 0.0 }));
    }
    Piece { w, h, dots }
}

pub const GOLD: [Rgb; 3] = [Rgb(255, 232, 130), Rgb(255, 190, 60), Rgb(232, 112, 30)];
pub const STEEL: [Rgb; 3] = [Rgb(236, 242, 255), Rgb(176, 198, 246), Rgb(104, 128, 206)];

#[cfg(test)]
mod tests {
    use super::*;

    /// They may be changed by hand: a dot whose colour is missing would just not be there, and a row that is too short would end early.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn every_dot_of_a_piece_has_its_colour() {
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/watch/art")).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_str().unwrap().to_owned();
            let file: &'static str = std::fs::read_to_string(&path).unwrap().leak();
            let rows = file.split_once("\n\n").unwrap().1;
            let piece = Piece::read(file);
            assert!(
                rows.is_ascii() && rows.lines().all(|row| row.len() == piece.w),
                "{name}"
            );
            assert!(name.ends_with(&format!("-{}", piece.h)), "{name} has {} rows", piece.h);
            assert_eq!(
                piece.dots.iter().flatten().count(),
                rows.bytes().filter(|dot| *dot != b'.' && *dot != b'\n').count(),
                "{name}"
            );
        }
    }
}
