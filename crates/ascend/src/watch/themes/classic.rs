//! NetHack with its copies over the map, and beside it what goes on, how far it is and what the hero has. Under it, with room for that,
//! is the way.

mod pictures;
mod stage;

use nethack::ruleset::Art;
use stage::{FRAMED_H, FRAMED_W, Stage};

use crate::watch::canvas::{Area, Canvas, Rgb, Shades, ease};
use crate::watch::ink::{FAINT, GAME, GROUND, LIVE, SOFT, TEXT};
use crate::watch::parts::{count, route, span};
use crate::watch::story::{ROWS, Story};
use crate::watch::words::{GOAL, trick};

/// The least that the panel beside the game takes, and the way under it.
const SIDE: usize = 36;
const UNDER: usize = 7;
/// On a larger window it stands in the middle.
const WIDEST: usize = 150;
const HIGHEST: usize = 46;

pub const SAYS: &str = "the real map with the copies on it, and beside it how far it is";

#[derive(Default)]
pub struct Look {
    stage: Stage,
}

/// The time in large digits, three rows high. Of letters none could be made that anybody reads.
fn clock(c: &mut Canvas, x: usize, y: usize, story: &Story, ascii: bool) {
    let seconds = story.won.unwrap_or(story.now);
    let ink = if story.won.is_some() { GAME } else { TEXT };
    let made = if story.hero.rules.copies {
        format!("seconds, {} copies", count(story.made))
    } else {
        "seconds".to_owned()
    };
    if ascii {
        let at = c.bold(x, y + 1, &format!("{seconds:.1}"), ink);
        c.text(at + 1, y + 1, &made, FAINT);
        return;
    }
    const DIGITS: [[&str; 3]; 10] = [
        ["█▀█", "█ █", "▀▀▀"],
        ["▀█ ", " █ ", "▀▀▀"],
        ["▀▀█", "█▀▀", "▀▀▀"],
        ["▀▀█", " ▀█", "▀▀▀"],
        ["█ █", "▀▀█", "  ▀"],
        ["█▀▀", "▀▀█", "▀▀▀"],
        ["█▀▀", "█▀█", "▀▀▀"],
        ["▀▀█", "  █", "  ▀"],
        ["█▀█", "█▀█", "▀▀▀"],
        ["█▀█", "▀▀█", "▀▀▀"],
    ];
    let mut at = x;
    for ch in format!("{seconds:.1}").chars() {
        match ch.to_digit(10) {
            Some(digit) => {
                for (row, part) in DIGITS[digit as usize].iter().enumerate() {
                    c.text(at, y + row, part, ink);
                }
                at += 4;
            }
            None => at = c.text(at, y + 2, "▀", ink) + 1,
        }
    }
    c.text(at, y + 2, &made, FAINT);
}

impl super::Theme for Look {
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let beside = c.w >= FRAMED_W + 2 + SIDE;
        let under = c.h >= FRAMED_H + UNDER;
        if !beside && !under {
            return self.small(story, c);
        }
        let (w, h) = (c.w.min(WIDEST), c.h.min(HIGHEST));
        let (x, mut y) = ((c.w - w) / 2, (c.h - h) / 2);
        // A line on top where there is one to spare.
        if h > FRAMED_H && (!under || h > FRAMED_H + UNDER + 4) {
            let at = c.text(x + 1, y, GOAL, TEXT);
            if at + 3 + trick(story).len() < x + w {
                c.text(at + 3, y, trick(story), SOFT);
            }
            y += 1;
        }
        let framed = w >= FRAMED_W && h >= FRAMED_H;
        self.stage.draw(c, x, y, framed, story);
        let below = y + if framed { FRAMED_H } else { ROWS };
        let left = (c.h - h) / 2 + h - below;
        if beside {
            let area = Area::new(x + FRAMED_W + 2, y, w - FRAMED_W - 3, FRAMED_H.min(c.h - y));
            panel(c, area, story, !under, !shades.unicode);
        } else {
            clock(c, x + 1, below, story, !shades.unicode);
            say(c, Area::new(x + 40, below, w - 41, 3), story);
            legs(c, Area::new(x + 1, below + 3, w - 2, 1), story);
        }
        if under {
            // The panel says the rest.
            let taken = if beside { 0 } else { 4 };
            route(c, Area::new(x + 1, below, w - 2, left).below(taken), story);
        }
    }
}

/// What goes on, and why that helps.
fn say(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let Some(((what, how), since)) = story.said else {
        c.bold(x, y, "Looking at the game", TEXT);
        return;
    };
    let ink = if story.won.is_some() {
        GAME
    } else {
        TEXT.toward(GAME, 1.0 - ease((story.now - since) / 0.8))
    };
    c.bold(x, y, what, ink);
    c.wrap(x, y + 1, w, h - 1, how, SOFT);
}

/// The legs, one under the other or, in a single row, as many beside each other as there is room for.
fn legs(c: &mut Canvas, area: Area, story: &Story) {
    /// What a name takes with its sign.
    const WIDE: usize = 16;
    let row = area.h == 1;
    for (n, i) in span(
        story.legs().len(),
        story.leg(),
        if row { area.w / WIDE } else { area.h },
    )
    .enumerate()
    {
        let (x, y) = if row {
            (area.x + n * WIDE, area.y)
        } else {
            (area.x, area.y + n)
        };
        let name = story.legs()[i].name;
        if let Some(at) = story.ended(i) {
            let new = 1.0 - ease((story.now - at) / 1.5);
            let ink = |ink: Rgb| ink.toward(Rgb(255, 255, 255), new);
            c.put(x, y, '✓', ink(GAME));
            c.text(x + 2, y, name, ink(GAME.toward(GROUND, 0.25)));
        } else if i == story.leg() {
            c.put(x, y, '▶', LIVE);
            c.bold(x + 2, y, name, TEXT);
        } else {
            c.put(x, y, '·', FAINT);
            c.text(x + 2, y, name, FAINT);
        }
    }
}

/// What goes on beside the game, always in the same places.
fn panel(c: &mut Canvas, area: Area, story: &Story, with_route: bool, ascii: bool) {
    let Area { x, y, w, .. } = area;
    clock(c, x, y, story, ascii);
    let how = if w < 45 { 4 } else { 3 };
    say(c, Area::new(x, y + 4, w, how), story);
    // As many as leave room for the picture.
    let listed = story.legs().len().min(area.h.saturating_sub(6 + how + pictures::HIGH));
    legs(
        c,
        Area {
            h: listed,
            ..area.below(5 + how)
        },
        story,
    );
    let rest = area.below(6 + how + listed);
    let picture = story.legs().get(story.leg()).map_or(Some(Art::Amulet), |leg| leg.art);
    if with_route && !matches!(picture, Some(Art::Hero | Art::Relics)) {
        route(c, rest, story);
    } else if rest.h >= pictures::HIGH {
        pictures::draw(c, rest, story, picture);
    }
}

impl Look {
    /// NetHack alone, and what goes on in the rows that it leaves. Where it leaves none, that takes the place of its messages,
    /// which come faster than anybody reads.
    pub fn small(&mut self, story: &Story, c: &mut Canvas) {
        self.stage.draw(c, 0, 0, false, story);
        let spare = c.h.saturating_sub(ROWS);
        let y = if spare == 0 { 0 } else { ROWS };
        (0..c.w).for_each(|x| c.put(x, y, ' ', TEXT));
        let at = c.bold(1, y, &format!("{:.1} s", story.won.unwrap_or(story.now)), TEXT) + 2;
        // Nobody knows yet what this is.
        if story.now < 2.5 {
            c.bold(at, y, GOAL, GAME);
            return;
        }
        if spare > 1 {
            legs(c, Area::new(1, y + 1, c.w, 1), story);
        }
        let step = if spare > 1 || story.won.is_some() {
            ""
        } else {
            story.legs()[story.leg()].name
        };
        let at = c.text(at, y, step, SOFT) + if step.is_empty() { 0 } else { 2 };
        let at = c.bold(at, y, story.said.map_or("", |((what, _), _)| what), GAME);
        let copies = story.at_play().count();
        let text = format!("● {copies} copies");
        let x = c.w.saturating_sub(text.chars().count() + 1);
        if x > at + 1 && copies > 0 {
            c.text(x, y, &text, LIVE);
        }
    }
}
