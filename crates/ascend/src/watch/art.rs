//! Pictures made of characters, which any theme may draw. Each was drawn for this: every cell has the character whose shape is most
//! like what was drawn there.
//!
//! A piece is a file in `art/` and a line in the list below, one for each size. The file has the piece's colours, a letter for each,
//! then its characters and, below a line of `---`, the letters of their colours in the same places.

use std::collections::HashMap;
use std::sync::LazyLock;

use super::canvas::{Canvas, Rgb};
use super::ink::GROUND;
use super::story::Story;

pub struct Piece {
    pub w: usize,
    pub h: usize,
    /// What is in each cell, and nothing where the picture ends.
    pub cells: Vec<Option<(char, Rgb)>>,
}

macro_rules! pieces {
    ($($name:ident $file:literal,)*) => {
        $(pub static $name: LazyLock<Piece> = LazyLock::new(|| Piece::read(include_str!(concat!("art/", $file, ".txt"))));)*
    };
}

pieces! {
    AIR_20 "air-20",
    ALTAR_20 "altar-20",
    ALTAR_30 "altar-30",
    ALTAR_40 "altar-40",
    AMULET_8 "amulet-8",
    AMULET_12 "amulet-12",
    AMULET_20 "amulet-20",
    AMULET_30 "amulet-30",
    BELL_8 "bell-8",
    BELL_12 "bell-12",
    BOOK_8 "book-8",
    BOOK_12 "book-12",
    BOTTLE_16 "bottle-16",
    BOTTLE_24 "bottle-24",
    CANDELABRUM_8 "candelabrum-8",
    CANDELABRUM_12 "candelabrum-12",
    DIVE_20 "dive-20",
    DIVE_30 "dive-30",
    EARTH_20 "earth-20",
    FIRE_20 "fire-20",
    FOUNTAIN_16 "fountain-16",
    FOUNTAIN_24 "fountain-24",
    THRONE_16 "throne-16",
    THRONE_24 "throne-24",
    WATER_20 "water-20",
}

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
    HEROES_16 "16",
    HEROES_24 "24",
    HEROES_34 "34",
    HEROES_46 "46",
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
    fn read(file: &str) -> Piece {
        let part = |hex: &str, i: usize| {
            hex.get(i..i + 2)
                .and_then(|two| u8::from_str_radix(two, 16).ok())
                .unwrap_or(0)
        };
        let (colours, rest) = file.split_once("\n\n").unwrap_or_default();
        let (signs, inks) = rest.split_once("\n---\n").unwrap_or_default();
        let colours: HashMap<char, Rgb> = colours
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(letter, hex)| Some((letter.chars().next()?, Rgb(part(hex, 0), part(hex, 2), part(hex, 4)))))
            .collect();
        let (w, h) = (
            signs.lines().map(|line| line.chars().count()).max().unwrap_or(0),
            signs.lines().count(),
        );
        let mut cells = vec![None; w * h];
        for (y, (signs, inks)) in signs.lines().zip(inks.lines()).enumerate() {
            for (x, (ch, ink)) in signs.chars().zip(inks.chars()).enumerate() {
                cells[y * w + x] = colours.get(&ink).map(|ink| (ch, *ink));
            }
        }
        Piece { w, h, cells }
    }

    /// Draws it, each cell in the ink that `shows` makes of its column, its row and its own ink, or not at all.
    pub fn draw(&self, c: &mut Canvas, x: usize, y: usize, shows: impl Fn(usize, usize, Rgb) -> Option<Rgb>) {
        for (i, cell) in self.cells.iter().enumerate() {
            let (col, row) = (i % self.w, i / self.w);
            if let Some((ch, ink)) = *cell
                && let Some(ink) = shows(col, row, ink)
            {
                put(c, x + col, y + row, ch, ink);
            }
        }
    }
}

/// A character on a ground of its own colour, but darker: that makes a surface of many.
pub fn put(c: &mut Canvas, x: usize, y: usize, ch: char, ink: Rgb) {
    if let Some(at) = c.at(x, y) {
        (at.ch, at.ink, at.ground) = (ch, ink, GROUND.toward(ink, 0.30));
        (at.bold, at.filled) = (false, false);
    }
}

/// An ink as it comes out of the dark: `part` of the way, and nothing before.
pub fn lit(ink: Rgb, part: f64) -> Option<Rgb> {
    (part > 0.0).then(|| GROUND.toward(ink, part))
}

/// Large letters of characters, with a shadow: a dot is as many cells wide as `across`.
pub fn lettering(text: &str, across: usize, inks: [Rgb; 3]) -> Piece {
    let (w, h) = (super::light::width(text) * across + 1, 8);
    let mut cells = vec![None; w * h];
    let dots = || super::light::letters(text).flat_map(|(x, y)| (0..across).map(move |i| (x * across + i, y)));
    for (x, y) in dots() {
        cells[(y + 1) * w + x + 1] = Some((':', inks[2].toward(GROUND, 0.45)));
    }
    for (x, y) in dots() {
        let part = y as f64 / 6.0;
        let ink = if part < 0.5 {
            inks[0].toward(inks[1], part * 2.0)
        } else {
            inks[1].toward(inks[2], part * 2.0 - 1.0)
        };
        cells[y * w + x] = Some((['@', '@', '#', '#', '%', '%', '#'][y], ink));
    }
    Piece { w, h, cells }
}

pub const GOLD: [Rgb; 3] = [Rgb(255, 250, 214), Rgb(255, 196, 77), Rgb(232, 122, 30)];
pub const STEEL: [Rgb; 3] = [Rgb(255, 255, 255), Rgb(196, 212, 246), Rgb(122, 146, 206)];

#[cfg(test)]
mod tests {
    use super::*;

    /// They may be changed by hand: a character whose colour is missing would just not be there.
    #[test]
    #[allow(clippy::unwrap_used)]
    fn every_character_of_a_piece_has_its_colour() {
        for file in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src/watch/art")).unwrap() {
            let path = file.unwrap().path();
            let file = std::fs::read_to_string(&path).unwrap();
            let signs = file.split("\n---\n").next().unwrap().split_once("\n\n").unwrap().1;
            let drawn = |c: char| !c.is_whitespace();
            let piece = Piece::read(&file);
            assert!(signs.is_ascii(), "{}", path.display());
            assert_eq!(
                piece.cells.iter().flatten().filter(|(ch, _)| drawn(*ch)).count(),
                signs.chars().filter(|ch| drawn(*ch)).count(),
                "{}",
                path.display()
            );
        }
    }
}
