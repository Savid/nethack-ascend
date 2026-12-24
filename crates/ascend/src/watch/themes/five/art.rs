//! The pictures that legs may have, lit by what this run has done.

use nethack::ruleset::Art;

use crate::watch::canvas::{Canvas, Colours, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GRASS, LIVE, TEXT};
use crate::watch::parts::{large, tall};
use crate::watch::story::{Fate, Slot, Story};

pub const W: usize = 14;
/// In rows of cells.
pub const H: usize = 8;

/// Each letter is what covers it.
const HERO: [&str; 16] = [
    "....HHHH......",
    "...HHHHHH...w.",
    "...HffffH...w.",
    "....ffff....w.",
    ".....NN.....w.",
    "...CBBBBC...w.",
    "..CBBBBBBC..w.",
    ".CCBBBBBBCC.w.",
    "SSSSBBBBBCGGG.",
    "SSSSBBBBB.GGG.",
    "SSSSBBBBBC..w.",
    "SSSSllllCC....",
    ".SSCl..lCC....",
    "..CCl..lCC....",
    "...OO..OO.....",
    "..OOO..OOO....",
];
const RELICS: [&str; 16] = [
    "...a....h.h.h.",
    "..aAa...i.i.i.",
    ".aAAaa..i.i.i.",
    ".aAAaa..c.c.c.",
    ".aAAaa..ccccc.",
    "aAAaaaa...c...",
    "aaaaaaa...c...",
    "...d.....ccc..",
    "..............",
    "...pppppppp...",
    "...pPPPPPPp...",
    "...pPyyyyPp...",
    "...pPPyyPPp...",
    "...pPPPPPPp...",
    "...pqqqqqqp...",
    "...pppppppp...",
];
const AMULET: [&str; 16] = [
    "....oooooo....",
    "..oo......oo..",
    ".o..........o.",
    ".o..........o.",
    ".o..........o.",
    "..o........o..",
    "...o......o...",
    "....oo..oo....",
    ".....oOOo.....",
    "...oOOOOOOo...",
    "..oOOrrrrOOo..",
    "..oOrrRRrrOo..",
    "..oOrrRRrrOo..",
    "..oOOrrrrOOo..",
    "...oOOOOOOo...",
    ".....oooo.....",
];
const CLIMB: [&str; 16] = [
    "......##......",
    ".....####.....",
    "....######....",
    "...########...",
    "..##########..",
    ".....####.....",
    "gggg.####.gggg",
    "eeee.####.eeee",
    "eeee.####.eeee",
    "eeee.####.eeee",
    "eeee.####.eeee",
    "eeee.####.eeee",
    "eeee.####.eeee",
    "eeee.####.eeee",
    "eeee.####.eeee",
    "eeeeeeeeeeeeee",
];
const GODS: [&str; 16] = [
    "......ss......",
    "..s...ss...s..",
    "...s......s...",
    ".....SSSS.....",
    "....SSSSSS....",
    "ss..SSSSSS..ss",
    "....SSSSSS....",
    ".....SSSS.....",
    "...s......s...",
    "..s........s..",
    "..............",
    "..tttttttttt..",
    "....tttttt....",
    "....tttttt....",
    "....tttttt....",
    "...tttttttt...",
];

/// A dot of a picture: what is done has its colour, and what is not yet only its shape.
#[derive(Clone, Copy)]
enum Dot {
    Done(Rgb),
    Bare(Rgb),
}

/// Draws the dots, two to a cell one over the other, each `scale` large.
fn dots(
    c: &mut Canvas,
    (x, y): (usize, usize),
    scale: usize,
    colours: Colours,
    rows: &[&str; 16],
    dot: impl Fn(u8, usize) -> Option<Dot>,
) {
    let at = |px: usize, py: usize| dot(rows[py / scale].as_bytes()[px / scale], py / scale);
    for (cy, cx) in (0..H * scale).flat_map(|cy| (0..W * scale).map(move |cx| (cy, cx))) {
        let (x, y, two) = (x + cx, y + cy, [at(cx, 2 * cy), at(cx, 2 * cy + 1)]);
        if matches!(colours, Colours::All | Colours::Many) {
            let [upper, lower] = two.map(|dot| dot.map(|(Dot::Done(ink) | Dot::Bare(ink))| ink));
            c.halves(x, y, upper, lower);
            continue;
        }
        // With few inks a shape that is not done is hinted at, and one that is done is solid.
        let done = |dot| {
            if let Some(Dot::Done(ink)) = dot {
                Some(ink)
            } else {
                None
            }
        };
        // With none at all the dark parts of it are hatched.
        let dark = |Rgb(r, g, b): Rgb| colours == Colours::None && u32::from(r) + u32::from(g) + u32::from(b) < 420;
        match two.map(done) {
            [Some(ink), Some(_)] => c.put(x, y, if dark(ink) { '▒' } else { '█' }, ink),
            [Some(ink), None] => c.put(x, y, '▀', ink),
            [None, Some(ink)] => c.put(x, y, '▄', ink),
            [None, None] if two.iter().any(Option::is_some) => c.put(x, y, '░', FAINT),
            [None, None] => {}
        }
    }
}

/// How high up the copy is that came furthest with the Amulet, or the game itself.
fn highest(story: &Story) -> i16 {
    let copies = story.away().into_iter().flat_map(|set| &set.copies);
    let living = copies.filter(|copy| copy.fate != Fate::Died);
    living
        .map(|copy| copy.stand.depth)
        .chain([story.game.depth])
        .min()
        .unwrap_or(1)
}

/// Draws the picture of a leg, or its number where there is none.
pub fn draw(c: &mut Canvas, x: usize, y: usize, scale: usize, i: usize, story: &Story, shades: Shades) {
    let colours = shades.colours;
    let (now, ended) = (story.leg() == i, story.ended(i));
    let begun = now || ended.is_some();
    let bare = Dot::Bare(if now || i == 0 {
        Rgb(66, 76, 106)
    } else {
        Rgb(42, 49, 70)
    });
    // What is new is white for a moment.
    let lit = |ink: Rgb, since: Option<f64>| {
        since.map_or(bare, |t| {
            Dot::Done(ink.toward(Rgb(255, 255, 255), 1.0 - (story.now - t) * 2.0))
        })
    };
    let (at, bell, candles, book, amulet) = (
        (x, y),
        story.when("bell"),
        story.when("candelabrum"),
        story.when("book"),
        story.when("amulet"),
    );
    let Some(art) = story.legs()[i].art else {
        let ink = match ended {
            Some(_) => GAME,
            None if now => LIVE,
            None => FAINT,
        };
        let number = (i + 1).to_string();
        let middle = (x + W * scale / 2, y + (H * scale - tall(2 * scale)) / 2);
        return large(c, shades, middle, 2 * scale, &number, ink);
    };
    match art {
        Art::Hero => dots(c, at, scale, colours, &HERO, |ch, _| {
            let (slot, ink) = match ch {
                b'.' => return None,
                // The nearest of sixteen to skin is red.
                b'f' if colours == Colours::Sixteen => return Some(Dot::Done(GAME)),
                b'f' => return Some(Dot::Done(Rgb(226, 178, 140))),
                b'l' => return Some(Dot::Done(Rgb(96, 104, 134))),
                b'H' => (Slot::Head, Rgb(170, 184, 214)),
                b'N' => (Slot::Neck, GAME),
                b'C' => (Slot::Cloak, Rgb(150, 110, 220)),
                b'B' => (Slot::Body, Rgb(120, 190, 130)),
                b'G' => (Slot::Hands, Rgb(196, 148, 82)),
                b'S' => (Slot::Shield, Rgb(128, 170, 240)),
                b'O' => (Slot::Feet, Rgb(196, 148, 82)),
                _ => (Slot::Weapon, Rgb(240, 244, 255)),
            };
            let worn = story.worn.iter().rev().find(|(t, _)| t.slot == slot);
            Some(lit(ink, worn.map(|(_, since)| *since)))
        }),
        Art::Relics => dots(c, at, scale, colours, &RELICS, |ch, _| {
            Some(match ch {
                b'a' => lit(Rgb(214, 158, 62), bell),
                b'A' => lit(Rgb(255, 214, 120), bell),
                b'd' => lit(Rgb(150, 104, 44), bell),
                b'h' => lit(Rgb(255, 150, 70), candles),
                b'i' => lit(Rgb(236, 236, 226), candles),
                b'c' => lit(Rgb(214, 158, 62), candles),
                b'p' => lit(Rgb(130, 88, 196), book),
                b'P' => lit(Rgb(86, 56, 140), book),
                b'y' => lit(Rgb(255, 214, 120), book),
                b'q' => lit(Rgb(236, 236, 226), book),
                _ => return None,
            })
        }),
        Art::Amulet => dots(c, at, scale, colours, &AMULET, |ch, _| {
            Some(match ch {
                b'o' => lit(Rgb(214, 158, 62), amulet),
                b'O' => lit(Rgb(255, 214, 120), amulet),
                b'r' => lit(DEAD, amulet),
                b'R' => lit(Rgb(255, 170, 176), amulet),
                _ => return None,
            })
        }),
        Art::Climb => {
            // As high as the copy is that came furthest, and gold once the game is there.
            let from = f64::from(story.trail.iter().map(|(_, d)| *d).max().unwrap_or(50).max(2));
            let up = match ended {
                Some(_) => 1.0,
                None if now => 1.0 - (f64::from(highest(story)).max(0.0) / from),
                None => 0.0,
            };
            let full = (16.0 * (1.0 - up)).floor().min(15.0);
            dots(c, at, scale, colours, &CLIMB, |ch, row| {
                Some(match ch {
                    b'#' if begun && row as f64 >= full => Dot::Done(if ended.is_some() { GAME } else { LIVE }),
                    b'#' => bare,
                    b'g' if begun => Dot::Done(GRASS),
                    b'g' => bare,
                    b'e' if begun => Dot::Done(Rgb(92, 72, 58)),
                    b'e' => Dot::Bare(Rgb(28, 32, 47)),
                    _ => return None,
                })
            });
        }
        Art::Gods => dots(c, at, scale, colours, &GODS, |ch, _| {
            Some(match ch {
                b'.' => return None,
                b'S' if ended.is_some() => lit(Rgb(255, 232, 150), ended),
                b's' if ended.is_some() => lit(GAME, ended),
                b't' if begun => Dot::Done(TEXT),
                _ => bare,
            })
        }),
    }
}
