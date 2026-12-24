//! The few words over a picture: the time, what is tried, and how deep it is.

use super::canvas::{Canvas, QUARTERS, Rgb, Shades};
use super::ink::{FAINT, GAME, GRASS, GROUND, LIVE, SKY, SOFT, TEXT};
use super::light::{letters, width};
use super::parts::count;
use super::story::{Fate, Story};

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

pub fn draw(c: &mut Canvas, story: &Story, shades: Shades, gauge: bool) {
    let (w, h) = (c.w, c.h);
    let seconds = story.won.unwrap_or(story.now);
    // Of large digits only blocks can be read.
    let roomy = h >= 34 && shades.unicode;
    if story.won.is_none() {
        // The time.
        let end = if roomy {
            big(c, 2, 1, &format!("{seconds:.1}"), TEXT)
        } else {
            over(c, 1, 0, &format!("{seconds:.1}"), TEXT, true)
        };
        if !roomy {
            over(c, end + 1, 0, "s", SOFT, false);
        }
        let playing = story
            .sets
            .iter()
            .filter(|s| !s.aside && s.ended.is_none_or(|t| story.now - t < 0.3))
            .map(|s| {
                if s.ended.is_some() {
                    s.copies.len()
                } else {
                    s.count(Fate::Playing) + s.count(Fate::Back)
                }
            })
            .max()
            .unwrap_or(0);
        let what = story.said.map_or("Looking at the game", |(said, _)| said.0);
        let y = h - 2;
        over(c, 2, y, what, GAME, true);
        let tries = match story.said {
            Some((said, _)) if said == super::words::RESTORED => {
                "The game goes on from a copy put aside earlier".to_owned()
            }
            _ if playing > 1 => format!("{playing} copies try it at once, the best one goes on"),
            _ => String::new(),
        };
        over(c, 2, y + 1, &tries, SOFT, false);
        let made = if story.hero.rules.copies {
            format!("{} copies so far", count(story.made))
        } else {
            String::new()
        };
        over(
            c,
            w - 2 - made.len() - usize::from(gauge) * 8,
            y + 1,
            &made,
            LIVE.toward(GROUND, 0.2),
            false,
        );
    }
    if gauge {
        deep(c, story);
    }
}

/// How deep the game and its copies are, along the right edge.
fn deep(c: &mut Canvas, story: &Story) {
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
            ink.toward(GROUND, if known && y >= row(1.0) { 0.35 } else { 0.55 }),
            false,
        );
    }
    over(c, x, row(1.0), "┼", GRASS, false);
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
        over(c, x, y, if n > 3 { "●" } else { "•" }, LIVE, true);
    }
    let y = row(f64::from(story.game.depth));
    over(c, x, y, "★", GAME, true);
    let name = story.place(story.game.depth, story.game.level).full;
    over(c, x - 1 - name.chars().count(), y, &name, GAME, true);
}
