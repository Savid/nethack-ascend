//! The few words over a picture: the time, what is tried, and how deep it is.

use super::canvas::{Canvas, QUARTERS, Rgb, Shades};
use super::ink::{FAINT, GAME, GRASS, GROUND, LIVE, SKY, SOFT, TEXT};
use super::light::{letters, width};
use super::parts::count;
use super::story::{Fate, Story};
use super::words;

/// Writes over a picture, on what it shows there made dark.
pub fn over(c: &mut Canvas, x: usize, y: usize, text: &str, ink: Rgb, bold: bool) -> usize {
    for (i, ch) in text.chars().enumerate() {
        if let Some(cell) = c.at(x + i, y) {
            let blocks = cell.ch != ' ' && QUARTERS.contains(&cell.ch);
            let under = if blocks {
                cell.ink.toward(cell.ground, 0.5)
            } else {
                cell.ground
            };
            (cell.ch, cell.ink, cell.ground, cell.bold, cell.filled) =
                (ch, ink, under.toward(GROUND, 0.75), bold, false);
        }
    }
    x + text.chars().count()
}

/// Large letters of whole dots.
fn big(c: &mut Canvas, x: usize, y: usize, text: &str, ink: Rgb) -> usize {
    let mut rows = std::collections::BTreeMap::<(usize, usize), u8>::new();
    letters(text).for_each(|(dx, dy)| *rows.entry((dy / 2, dx)).or_default() |= 1 << (dy % 2));
    for ((row, col), halves) in rows {
        let ch = ['▀', '▄', '█'][usize::from(halves) - 1];
        if let Some(cell) = c.at(x + col, y + row) {
            (cell.ch, cell.ink, cell.ground, cell.bold) = (ch, ink, GROUND, false);
        }
    }
    x + width(text)
}

/// `signs` says in a line what is what in the picture.
pub fn draw(c: &mut Canvas, story: &Story, shades: Shades, gauge: Option<f32>, signs: &str) {
    let (w, h) = (c.w, c.h);
    // Once all is won it goes, for the picture of that to come.
    let gone = story.won.map_or(0.0, |won| (story.now - won) * 4.0);
    if gone >= 1.0 {
        return;
    }
    let seconds = story.time();
    let dim = |ink: Rgb| ink.toward(GROUND, gone);
    // Of large digits only blocks can be read.
    let roomy = h >= 34 && shades.unicode;
    // The time.
    let end = if roomy {
        big(c, 2, 1, &format!("{seconds:.1}"), dim(TEXT))
    } else {
        over(c, 1, 0, &format!("{seconds:.1}"), dim(TEXT), true)
    };
    if !roomy {
        over(c, end + 1, 0, "s", dim(SOFT), false);
    }
    if let Some((said, since)) = story.said.filter(|_| story.won.is_none()) {
        // New words come out of the dark.
        let new = |ink: Rgb| GROUND.toward(ink, 0.3 + (story.now - since) * 4.0);
        let tries = match said {
            words::RESTORED => "The game goes on from a copy put aside earlier",
            _ if story.hero.rules.copies => signs,
            _ => "One hero, one life",
        };
        over(c, 2, h - 2, said.0, new(GAME), true);
        over(c, 2, h - 1, tries, SOFT, false);
    }
    if story.hero.rules.copies {
        let made = format!("{} copies so far", count(story.made));
        let left = w - 2 - made.len() - if gauge.is_some() { 8 } else { 0 };
        over(c, left, h - 1, &made, dim(LIVE.toward(GROUND, 0.2)), false);
    }
    if let Some(depth) = gauge {
        deep(c, story, depth, gone);
    }
}

/// How deep the game and its copies are, along the right edge.
fn deep(c: &mut Canvas, story: &Story, depth: f32, gone: f64) {
    let dim = |ink: Rgb| ink.toward(GROUND, gone);
    let (x, top, high) = (c.w - 3, 1, c.h - 3);
    let row = |d: f64| top + ((d + 4.0) / 55.0 * (high - 1) as f64).round() as usize;
    let lowest = story.track.iter().map(|t| t.1).max().unwrap_or(1);
    for y in top..top + high {
        let known = y <= row(f64::from(lowest));
        let ink = if y < row(1.0) {
            SKY
        } else if known {
            GAME
        } else {
            FAINT
        };
        over(
            c,
            x,
            y,
            "│",
            dim(ink).toward(GROUND, if known && y >= row(1.0) { 0.35 } else { 0.55 }),
            false,
        );
    }
    over(c, x, row(1.0), "┼", dim(GRASS), false);
    let mut there = vec![0usize; c.h];
    for copy in story
        .sets
        .iter()
        .filter(|s| !s.aside && s.ended.is_none())
        .flat_map(|s| &s.copies)
    {
        if copy.fate == Fate::Playing && copy.stand.depth != story.game.depth {
            there[row(f64::from(copy.stand.depth)).min(c.h - 1)] += 1;
        }
    }
    for (y, n) in there.into_iter().enumerate().filter(|(_, n)| *n > 0) {
        over(c, x, y, if n > 3 { "●" } else { "•" }, dim(LIVE), true);
    }
    let y = row(f64::from(depth));
    over(c, x, y, "★", dim(GAME), true);
    let name = story.place(story.game.depth, story.game.level).full;
    over(c, x - 1 - name.chars().count(), y, &name, dim(GAME), true);
}
