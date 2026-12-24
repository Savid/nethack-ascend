//! What the hero has: its gear, the three relics and the Amulet, each lit once it is won.

use nethack::ruleset::Art;

use crate::watch::canvas::{Area, Canvas, Rgb};
use crate::watch::ink::{DEAD, FAINT, GAME, SOFT, TEXT};
use crate::watch::story::{Slot, Story};
use crate::watch::words::plain;

/// How many rows the highest of them takes, with its words.
pub const HIGH: usize = 8;
/// What is not won yet is only a shape.
const BARE: Rgb = Rgb(36, 42, 60);

/// The hero in dots, each a letter for what covers it.
const HERO: [&str; 16] = [
    "    HHHH    ",
    "   HHHHHH   ",
    "   HffffH  w",
    "    ffff   w",
    "     NN    w",
    "  CCBNNBCC w",
    " CCBBBBBBCCw",
    " CCBBBBBBCCw",
    "SSSSBBBBCGGw",
    "SSSSBBBB GGG",
    "SSSSBBBBC  w",
    "SSSSllllCC  ",
    " SSCl  lCC  ",
    "  CCl  lCC  ",
    "   OO  OO   ",
    "  OOO  OOO  ",
];
const BELL: [&str; 10] = [
    "    oo    ",
    "   oooo   ",
    "  oOOOoo  ",
    "  oOOooo  ",
    "  oOOooo  ",
    " ooOOoooo ",
    " oOOOoooo ",
    "oooooooooo",
    "    dd    ",
    "          ",
];
const CANDLES: [&str; 10] = [
    " r   r   r",
    " y   y   y",
    " W   W   W",
    " W   W   W",
    " o   o   o",
    " oo  o  oo",
    "  oooooooo",
    "    oo    ",
    "    oo    ",
    "  oooooo  ",
];
const BOOK: [&str; 10] = [
    " pppppppp ",
    " pPPPPPPp ",
    " pPyyyyPp ",
    " pPyPPyPp ",
    " pPyyyyPp ",
    " pPPyPPPp ",
    " pPPPPPPp ",
    " pppppppp ",
    " WWWWWWWW ",
    " pppppppp ",
];
const AMULET: [&str; 10] = [
    " oo    oo ",
    "o        o",
    "o        o",
    " o      o ",
    "  oo  oo  ",
    "   oOOo   ",
    "  oOrrOo  ",
    "  oOrrOo  ",
    "   oOOo   ",
    "    oo    ",
];

/// Two dots to a cell, one over the other. What a letter stands for says in which ink, if any.
fn dots(c: &mut Canvas, x: usize, y: usize, rows: &[&str], ink: impl Fn(u8) -> Option<Rgb>) {
    for (row, two) in rows.chunks(2).enumerate() {
        for (col, (upper, lower)) in two[0].bytes().zip(two[1].bytes()).enumerate() {
            c.halves(x + col, y + row, ink(upper), ink(lower));
        }
    }
}

/// White for a moment, when it is new.
fn lit(ink: Rgb, since: Option<f64>, story: &Story) -> Rgb {
    since.map_or(BARE, |since| {
        ink.toward(Rgb(255, 255, 255), 1.0 - (story.now - since) * 1.5)
    })
}

/// What the hero wears stands where nobody drew more of a leg.
pub fn draw(c: &mut Canvas, area: Area, story: &Story, art: Option<Art>) {
    match art {
        None | Some(Art::Hero) => gear(c, area, story),
        Some(Art::Relics) => {
            let all = [
                ("bell", BELL, "bell"),
                ("candelabrum", CANDLES, "candles"),
                ("book", BOOK, "book"),
            ];
            for (i, (goal, rows, name)) in all.into_iter().enumerate() {
                let x = area.x + i * 12;
                thing(c, x, area.y, &rows, story.when(goal), story);
                let ink = if story.when(goal).is_some() { GAME } else { FAINT };
                c.text(x + (10 - name.len()) / 2, area.y + 6, name, ink);
            }
        }
        Some(Art::Amulet | Art::Climb | Art::Gods) => {
            let has = story.when("amulet");
            thing(c, area.x, area.y, &AMULET, has, story);
            let (what, ink) = if has.is_some() {
                ("The hero has it", GAME)
            } else {
                ("Not won yet", SOFT)
            };
            c.text(area.x + 14, area.y + 2, "The Amulet", TEXT);
            c.text(area.x + 14, area.y + 3, what, ink);
        }
    }
}

/// The hero with what is worn lit up, and the last wish.
fn gear(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, .. } = area;
    dots(c, x, y, &HERO, |letter| {
        let (slot, ink) = match letter {
            b' ' => return None,
            b'f' => return Some(Rgb(226, 178, 140)),
            b'l' => return Some(Rgb(74, 82, 108)),
            b'H' => (Slot::Head, Rgb(170, 184, 214)),
            b'N' => (Slot::Neck, GAME),
            b'C' => (Slot::Cloak, Rgb(150, 110, 220)),
            b'B' => (Slot::Body, Rgb(120, 190, 130)),
            b'G' => (Slot::Hands, Rgb(196, 148, 82)),
            b'S' => (Slot::Shield, Rgb(128, 170, 240)),
            b'O' => (Slot::Feet, Rgb(196, 148, 82)),
            _ => (Slot::Weapon, Rgb(240, 244, 255)),
        };
        let since = story
            .worn
            .iter()
            .rev()
            .find(|(t, _)| t.slot == slot)
            .map(|(_, since)| *since);
        Some(lit(ink, since, story))
    });
    if !story.told.1.is_empty() {
        c.text(x + 16, y + 2, "The last wish", SOFT);
        let got = plain(&story.told.1);
        c.wrap(
            x + 16,
            y + 3,
            w - 16,
            3,
            &got,
            TEXT.toward(GAME, 1.0 - (story.now - story.told.2)),
        );
    }
}

fn thing(c: &mut Canvas, x: usize, y: usize, rows: &[&str], since: Option<f64>, story: &Story) {
    dots(c, x, y, rows, |letter| {
        let ink = match letter {
            b'o' => Rgb(214, 158, 62),
            b'O' => Rgb(255, 214, 120),
            b'd' => Rgb(150, 104, 44),
            b'r' => DEAD,
            b'y' => Rgb(255, 224, 110),
            b'W' => Rgb(232, 232, 224),
            b'p' => Rgb(112, 74, 168),
            b'P' => Rgb(76, 48, 122),
            _ => return None,
        };
        Some(lit(ink, since, story))
    });
}
