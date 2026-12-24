//! The pictures that legs may have, lit by what this run has done.

use nethack::ruleset::Art;

use crate::watch::canvas::{Canvas, Colours, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GRASS, LIVE, TEXT};
use crate::watch::parts::{eased, large, tall};
use crate::watch::story::{Slot, Story};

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

/// Draws the picture of a leg, or its number where there is none.
pub fn draw(c: &mut Canvas, x: usize, y: usize, scale: usize, i: usize, story: &Story, shades: Shades) {
    const DARK: Rgb = Rgb(42, 49, 70);
    const NEXT: Rgb = Rgb(66, 76, 106);
    const WHITE: Rgb = Rgb(255, 255, 255);
    let (colours, ended) = (shades.colours, story.ended(i));
    let few = !matches!(colours, Colours::All | Colours::Many);
    // It comes forward as its leg begins, and has its last colours once that ended.
    let ends = ended.map_or(0.0, |at| eased(story.now, at, 0.4));
    let begun = match ended {
        Some(_) => 1.0,
        None if story.leg() == i => eased(story.now, story.began(), 0.4),
        None => 0.0,
    };
    let bare = if i == 0 { NEXT } else { DARK.toward(NEXT, begun) };
    // Something gets its colour with a gleam, once that is `part` of the way.
    let gets = |ink: Rgb, part: f64| match part {
        ..=0.0 => Dot::Bare(bare),
        _ if few => Dot::Done(ink),
        _ => Dot::Done(bare.toward(ink, part).toward(WHITE, 2.4 * part * (1.0 - part))),
    };
    // A thing that is won lights up from its foot to its head.
    let lit = |ink: Rgb, since: Option<f64>, row: usize, (head, foot): (usize, usize)| {
        let gone = since.map_or(0.0, |since| eased(story.now, since, 0.6));
        let up = (foot - row.min(foot)) as f64 / (foot - head) as f64;
        gets(ink, ((gone * 1.4 - up) / 0.4).clamp(0.0, 1.0))
    };
    let at = (x, y);
    let Some(art) = story.legs()[i].art else {
        let ink = FAINT.toward(LIVE, begun).toward(GAME, ends);
        let middle = (x + W * scale / 2, y + (H * scale - tall(2 * scale)) / 2);
        return large(c, shades, middle, 2 * scale, &(i + 1).to_string(), ink, 1.0);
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
            let since = story.dressed(slot);
            Some(gets(ink, since.map_or(0.0, |since| eased(story.now, since, 0.5))))
        }),
        Art::Relics => {
            let [bell, candles, book] = ["bell", "candelabrum", "book"].map(|goal| story.when(goal));
            dots(c, at, scale, colours, &RELICS, |ch, row| {
                let (ink, since, ends) = match ch {
                    b'a' => (Rgb(214, 158, 62), bell, (0, 7)),
                    b'A' => (Rgb(255, 214, 120), bell, (0, 7)),
                    b'd' => (Rgb(150, 104, 44), bell, (0, 7)),
                    b'h' => (Rgb(255, 150, 70), candles, (0, 7)),
                    b'i' => (Rgb(236, 236, 226), candles, (0, 7)),
                    b'c' => (Rgb(214, 158, 62), candles, (0, 7)),
                    b'p' => (Rgb(130, 88, 196), book, (9, 15)),
                    b'P' => (Rgb(86, 56, 140), book, (9, 15)),
                    b'y' => (Rgb(255, 214, 120), book, (9, 15)),
                    b'q' => (Rgb(236, 236, 226), book, (9, 15)),
                    _ => return None,
                };
                Some(lit(ink, since, row, ends))
            });
        }
        Art::Amulet => dots(c, at, scale, colours, &AMULET, |ch, row| {
            let ink = match ch {
                b'o' => Rgb(214, 158, 62),
                b'O' => Rgb(255, 214, 120),
                b'r' => DEAD,
                b'R' => Rgb(255, 170, 176),
                _ => return None,
            };
            Some(lit(ink, story.when("amulet"), row, (0, 15)))
        }),
        Art::Climb => {
            // As high as the copy is that came furthest, and gold once the game is there.
            let ink = LIVE.toward(GAME, ends);
            dots(c, at, scale, colours, &CLIMB, |ch, row| {
                let part = (16.0 * story.climbed - (15 - row) as f64).clamp(0.0, 1.0);
                Some(match ch {
                    b'#' if few && part < 0.5 => Dot::Bare(bare),
                    b'#' if part > 0.0 => Dot::Done(bare.toward(ink, part)),
                    b'#' => Dot::Bare(bare),
                    b'g' if begun > 0.0 => Dot::Done(bare.toward(GRASS, begun)),
                    b'g' => Dot::Bare(bare),
                    b'e' if begun > 0.0 => Dot::Done(Rgb(28, 32, 47).toward(Rgb(92, 72, 58), begun)),
                    b'e' => Dot::Bare(Rgb(28, 32, 47)),
                    _ => return None,
                })
            });
        }
        Art::Gods => dots(c, at, scale, colours, &GODS, |ch, _| {
            // First the sun, and then its rays.
            let won = |after: f64| ended.map_or(0.0, |ended| eased(story.now, ended + after, 0.5));
            Some(match ch {
                b'S' => gets(Rgb(255, 232, 150), won(0.0)),
                b's' => gets(GAME, won(0.25)),
                b't' if begun > 0.0 => Dot::Done(bare.toward(TEXT, begun)),
                b't' => Dot::Bare(bare),
                _ => return None,
            })
        }),
    }
}
