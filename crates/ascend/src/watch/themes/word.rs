//! One word at a time over NetHack's own map, which is grey but for the hero and the copies. Once all is won the great moments are
//! shown again, slowly.

use std::cmp::Ordering;

use super::Theme;
use crate::watch::art::{self, lit};
use crate::watch::canvas::{Area, Canvas, Rgb, Shades};
use crate::watch::ink::{FAINT, GAME, GROUND, LIVE, SOFT, TEXT};
use crate::watch::parts::{centred, dim, eased, large, live, middle, tall, trying, wide};
use crate::watch::pictures;
use crate::watch::story::{COLS, Story};
use crate::watch::words::{Place, came, down, how, telling, who};

pub const SAYS: &str = "one word at a time, and the great moments again at the end";

/// How long the word of the win stands, and each moment that is shown again.
const WON: f64 = 1.6;
const AGAIN: f64 = 1.8;
/// How many of these there is time for.
const MOST: usize = 5;
/// How far NetHack's own colours go to grey.
const PLAIN: f64 = 0.75;

#[derive(Default)]
pub struct Look;

/// The word, and what it means, each with how much of it has come. It gives the room there is for the map.
fn heading(
    c: &mut Canvas,
    (story, shades, leg): (&Story, Shades, usize),
    ink: Rgb,
    wrote: f64,
    (says, comes): (&str, f64),
) -> Area {
    /// The room of its picture.
    const PICTURE: (usize, usize) = (15, 8);
    let word = story.legs()[leg].name;
    let scale = match (c.w, c.h) {
        (190.., 48..) => 3,
        (120.., 34..) => 2,
        _ => 1,
    };
    let gap = usize::from(scale > 1);
    let mut middle_of = c.w / 2;
    if scale > 1 && wide(word, scale) + 2 * (PICTURE.0 + 4) <= c.w {
        // It stands before the word, and both of them in the middle.
        let left = (c.w - wide(word, scale) - PICTURE.0 - 4) / 2;
        let area = Area::new(
            left,
            (tall(scale) + 4).saturating_sub(PICTURE.1) / 2,
            PICTURE.0,
            PICTURE.1,
        );
        if let Some((_, piece, (x, y))) = pictures::of(area, leg, story) {
            // From its foot to its head, as the word is written.
            piece.draw(c, x, y, |_, row, dot| {
                lit(dot.ink, wrote * 2.0 - 1.0 + row as f64 / piece.h as f64 / 2.0)
            });
            middle_of += (PICTURE.0 + 4) / 2;
        }
    }
    large(c, shades, (middle_of, gap), scale, word, ink, wrote);
    let y = gap + tall(scale) + gap;
    centred(c, middle_of, y, says, GROUND.toward(TEXT, comes), scale > 1);
    let top = y + 1 + gap;
    let h = (c.h - 1 - top).min(21);
    Area::new((c.w - COLS) / 2, top + (c.h - 1 - top - h) / 3, COLS, h)
}

/// The map, so bright from 0 to 1.
fn map(c: &mut Canvas, area: Area, story: &Story, light: f64) -> Option<Place> {
    let all = Area::new(0, 0, area.w, area.h);
    let mut own = Canvas::new(area.w, area.h, TEXT, GROUND);
    let copy = live(&mut own, all, story, PLAIN);
    dim(&mut own, light);
    c.lay(area.x, area.y, &own, all);
    copy
}

/// How far it is, as a part of a line for each leg, of which one grows from the left. It tells as much without colours.
fn line(c: &mut Canvas, story: &Story, now: usize, grown: f64) {
    let legs = story.legs().len();
    let part = (46 / legs).clamp(2, 9);
    let x = (c.w - legs * part) / 2;
    for (leg, col) in (0..legs).flat_map(|leg| (0..part - 1).map(move |col| (leg, col))) {
        let there = (col as f64) < grown * (part - 1) as f64;
        let done = leg < now || story.won.is_none() && story.ended(leg).is_some();
        let (sign, ink) = match leg {
            _ if leg == now && there => ('━', TEXT),
            _ if leg != now && done => ('━', GAME),
            _ => ('·', FAINT),
        };
        c.put(x + leg * part + col, c.h - 1, sign, ink);
    }
}

/// That it is won, as it stands so many seconds after.
fn title(c: &mut Canvas, shades: Shades, y: usize, story: &Story, after: f64) {
    let title = format!("WON IN {:.1} SECONDS", story.time());
    large(c, shades, (c.w / 2, y), 1, &title, GAME, eased(after, 0.2, 0.6));
    middle(
        c,
        y + 4,
        &who(story),
        GROUND.toward(TEXT, eased(after, 0.6, 0.4)),
        false,
    );
}

/// The legs whose last moments are shown again: where there isn't time for all, those with a picture first, and then the longest.
fn great(story: &Story) -> Vec<usize> {
    let kept = |leg: &usize| story.moments.get(*leg).is_some_and(|all| !all.is_empty());
    let mut legs: Vec<usize> = (0..story.legs().len()).filter(kept).collect();
    let worth = |leg: usize| (story.legs()[leg].art.is_some(), story.took(leg).unwrap_or_default());
    legs.sort_by(|a, b| worth(*b).partial_cmp(&worth(*a)).unwrap_or(Ordering::Equal));
    legs.truncate(MOST);
    legs.sort_unstable();
    legs
}

/// The last moments of one leg after another, slower than they were.
fn again(story: &Story, shades: Shades, c: &mut Canvas, since: f64) {
    let great = great(story);
    let last = great.len().saturating_sub(1);
    let n = ((since / AGAIN) as usize).min(last);
    let i = great.get(n).copied().unwrap_or_default();
    let since = since - n as f64 * AGAIN;
    let comes = eased(since, 0.0, 0.35);
    let area = heading(c, (story, shades, i), GAME, comes, (&came(story, i), comes));
    let moments = story.moments.get(i).map_or(&[][..], Vec::as_slice);
    if let (Some(first), Some(end)) = (moments.first(), moments.last()) {
        let at = first.now + (end.now - first.now) * (since / AGAIN / 0.8).min(1.0);
        let shown = moments.iter().rev().find(|m| m.now <= at).unwrap_or(first);
        // One goes into the dark as the next comes out of it.
        let goes = if n < last { eased(AGAIN - since, 0.0, 0.2) } else { 1.0 };
        let copy = map(c, area, shown, comes.min(goes));
        let mut tag = format!("replay {:.1} s", story.clock(shown.now));
        if let Some(place) = copy.filter(|_| c.w > 110) {
            let depth = shown.shown().followed().map_or(0, |copy| copy.stand.depth);
            tag += &format!(", {}: {}", down("a copy", depth), place.full);
        }
        c.text(1, c.h - 1, &tag, SOFT);
    }
    line(c, story, i, comes);
    let ends = "any key ends";
    c.text(c.w - 1 - ends.len(), c.h - 1, ends, FAINT);
}

impl Theme for Look {
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let leg = story.leg();
        let after = story.won.map(|won| story.now - won);
        if let Some(since) = after.map(|after| after - WON).filter(|since| *since > 0.0) {
            return again(story, shades, c, since);
        }
        // What was there stands still as it goes.
        let comes = |since: f64| after.map_or(eased(story.now, since, 0.35), |_| 1.0);
        let (says, since) = telling(story);
        let legs = story.legs();
        let on = leg.min(legs.len() - 1);
        // It is gold as it comes, and white to be read.
        let ink = GAME.toward(TEXT, comes(story.began() + 0.35));
        let area = heading(c, (story, shades, on), ink, comes(story.began()), (says, comes(since)));
        map(c, area, story, 1.0);
        if let Some(after) = after {
            // The word and the map go before that comes which stands in their middle.
            let hero = art::hero(story, &art::HEROES_17).filter(|hero| c.h > hero.h + 10);
            let over = hero.map_or(0, |hero| hero.h + 1);
            let mut own = Canvas::new(c.w, over + 6, TEXT, GROUND);
            if let Some(hero) = hero {
                hero.draw(&mut own, (c.w - hero.w) / 2, 0, |_, row, dot| {
                    lit(dot.ink, eased(after, 0.2 + row as f64 * 0.006, 0.3))
                });
            }
            title(&mut own, shades, over, story, after);
            dim(c, 1.0 - after / 0.2);
            if after >= 0.2 {
                c.lay(0, (c.h - own.h) / 2, &own, Area::new(0, 0, own.w, own.h));
            }
            return line(c, story, leg, 1.0);
        }
        let copies = trying(story, "");
        if !copies.is_empty() {
            c.bold(1, c.h - 1, "@", LIVE);
            c.text(3, c.h - 1, &copies, SOFT);
        }
        line(c, story, leg, comes(story.began()));
        let clock = format!("{:.1} s", story.time());
        c.bold(c.w - 1 - clock.len(), c.h - 1, &clock, TEXT);
    }

    fn stands(&self) -> f64 {
        WON + MOST as f64 * AGAIN
    }

    fn leaves(&mut self, story: &Story, shades: Shades, _: usize, _: usize) -> Canvas {
        let legs = story.legs();
        let mut c = Canvas::new(COLS, 8 + legs.len(), TEXT, GROUND);
        title(&mut c, shades, 0, story, f64::INFINITY);
        for (i, leg) in legs.iter().enumerate() {
            let took = story.took(i).unwrap_or_default();
            c.bold(2, 6 + i, leg.name, GAME);
            c.text(16, 6 + i, &format!("{took:>5.1} s"), SOFT);
            c.text(26, 6 + i, &came(story, i), TEXT);
        }
        c.text(2, 7 + legs.len(), &how(story), LIVE);
        c
    }
}
