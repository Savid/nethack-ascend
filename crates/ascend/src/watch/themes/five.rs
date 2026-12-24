//! Five pictures: all that a win takes, there from the first moment on, each lit once it is done. Over them the live game.

mod art;

use super::Theme;
use crate::watch::canvas::{Area, Canvas, Shades};
use crate::watch::ink::{GAME, GROUND, LINE, LIVE, SOFT, TEXT};
use crate::watch::parts::{centred, count, large, live, middle, paragraph, steps, tall, wide};
use crate::watch::story::{COLS, Story};
use crate::watch::words::{GOAL, STEPS, came, how, level, passing, who};

pub const SAYS: &str = "five pictures of what it takes, each lit once it is done";

/// How long each picture has to itself once all is won.
const TELLS: f64 = 0.4;

#[derive(Default)]
pub struct Look;

/// How large the pictures are drawn, by what room there is beside so many rows.
fn scale(c: &Canvas, rest: usize) -> usize {
    let room = c.w >= 5 * (2 * art::W + 2) && c.h >= rest + 2 * art::H;
    if room { 2 } else { 1 }
}

/// Draws the pictures side by side, and says where the middle of each is.
fn pictures(c: &mut Canvas, y: usize, scale: usize, story: &Story, shades: Shades) -> [usize; 5] {
    let each = (c.w / 5).min(art::W * scale + 12);
    let left = (c.w - 5 * each) / 2 + each / 2;
    [0, 1, 2, 3, 4].map(|i| {
        let x = left + i * each;
        art::draw(c, x - art::W * scale / 2, y, scale, i, story, shades.colours);
        x
    })
}

/// All five with what came of the first `told` of them.
fn page(story: &Story, shades: Shades, (w, h): (usize, usize), told: usize) -> Canvas {
    let mut c = Canvas::new(w, h, TEXT, GROUND);
    let (scale, tight) = (scale(&c, 15), h < 28);
    let title = format!("WON IN {:.1} SECONDS", story.won.unwrap_or(story.now));
    let mut y = if wide(&title, 1) <= w {
        large(&mut c, shades, (w / 2, 0), 1, &title, GAME);
        tall(1) + usize::from(!tight)
    } else {
        middle(&mut c, 0, &title, GAME, true);
        2
    };
    middle(&mut c, y, &who(story), TEXT, false);
    y += 2;
    let columns = pictures(&mut c, y, scale, story, shades);
    y += art::H * scale;
    let room = (columns[1] - columns[0] - 2).min(24);
    let mut most = 0;
    for (i, (x, text)) in columns.into_iter().zip(came(story)).enumerate() {
        centred(&mut c, x, y, STEPS[i].0, GAME, true);
        let mut unseen = Canvas::new(w, h, TEXT, GROUND);
        let on = if i < told { &mut c } else { &mut unseen };
        centred(on, x, y + 1, &format!("{:.1} s", story.lengths()[i]), SOFT, false);
        most = most.max(paragraph(on, x, y + 2, room, &text, TEXT));
    }
    y += 2 + most + usize::from(!tight || most < 4);
    middle(&mut c, y, &how(story), LIVE, false);
    c.cut(y + 1)
}

/// What the signs on the map are.
fn legend(c: &mut Canvas, story: &Story) {
    let n = story.at_play().count();
    let n = if n == 0 { String::new() } else { count(n) };
    let copies = format!("{n:>3} copies try things");
    let y = c.h - 1;
    let mut x = (c.w - "@ the hero    @     the best goes on".len() - copies.len()) / 2;
    for (sign, ink, text) in [('@', GAME, "the hero"), ('@', LIVE, &copies)] {
        c.put(x, y, sign, ink);
        c.at(x, y).into_iter().for_each(|cell| cell.filled = ink == GAME);
        x = c.text(x + 2, y, text, SOFT) + 4;
    }
    c.text(x, y, "the best goes on", SOFT);
}

impl Theme for Look {
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        if let Some(won) = story.won {
            // One after the other, for each to be read. It stands where it will stay.
            let told = 1 + ((story.now - won) / TELLS) as usize;
            let page = page(story, shades, (c.w, c.h - 3), told);
            c.lay(0, 0, &page, Area::new(0, 0, page.w, page.h));
            return;
        }
        let roomy = c.h >= 34;
        let scale = if roomy { scale(c, 23) } else { 1 };
        c.text(1, 0, GOAL, SOFT);
        let clock = format!("{:.1} s", story.now);
        c.bold(c.w - 1 - clock.len(), 0, &clock, TEXT);

        let words = if roomy { 6 } else { 2 };
        // Under the pictures are their names, the times where there is room, and the signs.
        let under = art::H * scale + 2 + usize::from(roomy);
        let map = Area::new(0, 1, c.w, (c.h - 1 - words - under).min(21));
        if let Some(depth) = live(c, map, story, 0.35) {
            let on = if (-3..1).contains(&depth) { "in" } else { "on" };
            let tag = format!(" one of the copies, {on} {} ", level(depth));
            c.bold((c.w - COLS) / 2 + 1, 1, &tag, LIVE);
        }
        let y = map.y + map.h;
        if roomy {
            large(c, shades, (c.w / 2, y + 1), 1, STEPS[story.done()].0, TEXT);
            middle(c, y + 4, passing(story), SOFT, false);
        } else {
            (0..c.w).for_each(|x| c.put(x, y, '─', LINE));
            middle(c, y + 1, passing(story), TEXT, true);
        }
        let y = y + words;
        let columns = pictures(c, y, scale, story, shades);
        let y = y + art::H * scale;
        steps(c, columns, y, story);
        if roomy {
            for (x, took) in columns.into_iter().zip(story.lengths()).take(story.done()) {
                centred(c, x, y + 1, &format!("{took:.1} s"), SOFT, false);
            }
        }
        legend(c, story);
    }

    fn stands(&self) -> f64 {
        3.0
    }

    fn leaves(&mut self, story: &Story, shades: Shades, w: usize, h: usize) -> Canvas {
        page(story, shades, (w, h), 5)
    }
}
