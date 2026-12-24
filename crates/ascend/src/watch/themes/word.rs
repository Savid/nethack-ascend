//! One word at a time over NetHack's own map, which is grey but for the hero and the copies. Once all is won the five moments are shown
//! again, slowly.

use super::Theme;
use crate::watch::canvas::{Area, Canvas, Rgb, Shades};
use crate::watch::ink::{FAINT, GAME, GROUND, LIVE, SOFT, TEXT};
use crate::watch::parts::{large, live, middle, tall, trying};
use crate::watch::story::{COLS, Story};
use crate::watch::words::{GOAL, came, how, passing, trick, who};

pub const SAYS: &str = "one word at a time, and the great moments again at the end";

/// How long the word of the win stands, and each moment that is shown again.
const WON: f64 = 1.6;
const AGAIN: f64 = 9.0;
/// How far NetHack's own colours go to grey.
const PLAIN: f64 = 0.75;
#[derive(Default)]
pub struct Look;

/// The word and what it means. It gives the room there is for the map.
fn heading(c: &mut Canvas, shades: Shades, word: &str, says: &str, ink: Rgb) -> Area {
    let scale = match (c.w, c.h) {
        (190.., 48..) => 3,
        (120.., 34..) => 2,
        _ => 1,
    };
    let gap = usize::from(scale > 1);
    large(c, shades, (c.w / 2, gap), scale, word, ink);
    let y = gap + tall(scale) + gap;
    middle(c, y, says, TEXT, scale > 1);
    let top = y + 1 + gap;
    let h = (c.h - 1 - top).min(21);
    Area::new((c.w - COLS) / 2, top + (c.h - 1 - top - h) / 3, COLS, h)
}

/// How far it is, as a part of a line for each leg. It tells as much without colours.
fn line(c: &mut Canvas, story: &Story, now: usize) {
    let legs = story.legs().len();
    let part = (46 / legs).clamp(2, 9);
    let x = (c.w - legs * part) / 2;
    for (i, col) in (0..legs).flat_map(|i| (0..part - 1).map(move |col| (i, col))) {
        let (sign, ink) = match i {
            _ if i == now => ('━', TEXT),
            _ if i < now || story.won.is_none() && story.ended(i).is_some() => ('━', GAME),
            _ => ('·', FAINT),
        };
        c.put(x + i * part + col, c.h - 1, sign, ink);
    }
}

fn title(c: &mut Canvas, shades: Shades, y: usize, story: &Story) {
    let title = format!("WON IN {:.1} SECONDS", story.won.unwrap_or(story.now));
    large(c, shades, (c.w / 2, y), 1, &title, GAME);
    middle(c, y + 4, &who(story), TEXT, false);
}

/// The last moments of one step after another, slower than they were.
fn again(story: &Story, shades: Shades, c: &mut Canvas, since: f64) {
    let legs = story.legs();
    let each = AGAIN / legs.len() as f64;
    let i = ((since / each) as usize).min(legs.len() - 1);
    let part = ((since / each - i as f64) / 0.8).clamp(0.0, 1.0);
    let map = heading(c, shades, legs[i].name, &came(story, i), GAME);
    let moments = story.moments.get(i);
    if let Some((first, last)) = moments.and_then(|all| all.first().zip(all.last())) {
        let at = first.now + (last.now - first.now) * part;
        let shown = moments
            .into_iter()
            .flatten()
            .rev()
            .find(|m| m.now <= at)
            .unwrap_or(first);
        let copy = live(c, map, shown, PLAIN);
        let mut tag = format!("replay {:.1} s", shown.now);
        if let Some(place) = copy.filter(|_| c.w > 110) {
            tag += &format!(", a copy: {}", place.full);
        }
        c.text(1, c.h - 1, &tag, SOFT);
    }
    line(c, story, i);
    let ends = "any key ends";
    c.text(c.w - 1 - ends.len(), c.h - 1, ends, FAINT);
}

impl Theme for Look {
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        if let Some(won) = story.won {
            let since = story.now - won;
            if since > WON {
                return again(story, shades, c, since - WON);
            }
            title(c, shades, (c.h - 6) / 2, story);
            return line(c, story, usize::MAX);
        }
        let leg = story.leg();
        let says = match story.now {
            ..2.0 if leg == 0 => GOAL,
            ..4.0 if leg == 0 => trick(story),
            _ => passing(story),
        };
        let ends = (0..story.legs().len()).filter_map(|i| story.ended(i));
        let began = ends.fold(0.0, f64::max);
        let ink = GAME.toward(TEXT, (story.now - began) * 1.5);
        let area = heading(c, shades, story.legs()[leg].name, says, ink);
        live(c, area, story, PLAIN);

        let copies = trying(story, "");
        if !copies.is_empty() {
            c.bold(1, c.h - 1, "@", LIVE);
            c.text(3, c.h - 1, &copies, SOFT);
        }
        line(c, story, leg);
        let clock = format!("{:.1} s", story.now);
        c.bold(c.w - 1 - clock.len(), c.h - 1, &clock, TEXT);
    }

    fn stands(&self) -> f64 {
        WON + AGAIN
    }

    fn leaves(&mut self, story: &Story, shades: Shades, _: usize, _: usize) -> Canvas {
        let legs = story.legs();
        let mut c = Canvas::new(COLS, 8 + legs.len(), TEXT, GROUND);
        title(&mut c, shades, 0, story);
        for (i, leg) in legs.iter().enumerate() {
            c.bold(2, 6 + i, leg.name, GAME);
            c.text(
                16,
                6 + i,
                &format!("{:>5.1} s", story.took(i).unwrap_or_default()),
                SOFT,
            );
            c.text(26, 6 + i, &came(story, i), TEXT);
        }
        c.text(2, 7 + legs.len(), &how(story), LIVE);
        c
    }
}
