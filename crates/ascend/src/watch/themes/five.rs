//! Five pictures, or as many as the ruleset has legs: all that a win takes, there from the first moment on, each lit once it is done. Over them the live game.

mod art;

use super::Theme;
use crate::watch::canvas::{Area, Canvas, Shades};
use crate::watch::ink::{GAME, GROUND, LINE, LIVE, SOFT, TEXT};
use crate::watch::parts::{centred, large, live, middle, names, paragraph, span, tall, trying, wide};
use crate::watch::story::{COLS, Story};
use crate::watch::words::{GOAL, came, how, passing, who};

pub const SAYS: &str = "five pictures of what it takes, each lit once it is done";

/// How long each picture has to itself once all is won.
const TELLS: f64 = 0.4;

#[derive(Default)]
pub struct Look;

/// How large the pictures are drawn, by what room there is beside so many rows.
fn scale(c: &Canvas, story: &Story, rest: usize) -> usize {
    let room = c.w >= story.legs().len() * (2 * art::W + 2) && c.h >= rest + 2 * art::H;
    if room { 2 } else { 1 }
}

/// Draws the pictures side by side, as many as there is room for, and says which legs they are and where the middle of each is.
fn pictures(c: &mut Canvas, y: usize, scale: usize, story: &Story, shades: Shades) -> Vec<(usize, usize)> {
    let legs = span(story, c.w / (art::W * scale + 2));
    let each = (c.w / legs.len()).min(art::W * scale + 12);
    let left = (c.w - legs.len() * each) / 2 + each / 2;
    let at = legs.enumerate().map(|(n, leg)| (leg, left + n * each));
    at.inspect(|(leg, x)| art::draw(c, x - art::W * scale / 2, y, scale, *leg, story, shades))
        .collect()
}

/// All of them with what came of the first `told` of them.
fn page(story: &Story, shades: Shades, (w, h): (usize, usize), told: usize) -> Canvas {
    let mut c = Canvas::new(w, h, TEXT, GROUND);
    let (scale, tight) = (scale(&c, story, 15), h < 28);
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
    let room = (w / columns.len() - 2).min(24);
    let mut most = 0;
    for (n, (leg, x)) in columns.into_iter().enumerate() {
        centred(&mut c, x, y, story.legs()[leg].name, GAME, true);
        let mut unseen = Canvas::new(w, h, TEXT, GROUND);
        let on = if n < told { &mut c } else { &mut unseen };
        centred(
            on,
            x,
            y + 1,
            &format!("{:.1} s", story.took(leg).unwrap_or_default()),
            SOFT,
            false,
        );
        most = most.max(paragraph(on, x, y + 2, room, &came(story, leg), TEXT));
    }
    y += 2 + most + usize::from(!tight || most < 4);
    middle(&mut c, y, &how(story), LIVE, false);
    c.cut(y + 1)
}

/// What the signs on the map are.
fn legend(c: &mut Canvas, story: &Story) {
    let copies = trying(story, " try things");
    let mut signs = vec![(GAME, "the hero")];
    signs.extend((!copies.is_empty()).then_some((LIVE, copies.as_str())));
    let ends = if copies.is_empty() { "" } else { "the best goes on" };
    let wide = signs.iter().map(|(_, text)| text.len() + 6).sum::<usize>() + ends.len();
    let y = c.h - 1;
    let mut x = (c.w - wide) / 2;
    for (ink, text) in signs {
        c.put(x, y, '@', ink);
        c.at(x, y).into_iter().for_each(|cell| cell.filled = ink == GAME);
        x = c.text(x + 2, y, text, SOFT) + 4;
    }
    c.text(x, y, ends, SOFT);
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
        let scale = if roomy { scale(c, story, 23) } else { 1 };
        c.text(1, 0, GOAL, SOFT);
        let clock = format!("{:.1} s", story.now);
        c.bold(c.w - 1 - clock.len(), 0, &clock, TEXT);

        let words = if roomy { 6 } else { 2 };
        // Under the pictures are their names, the times where there is room, and the signs.
        let under = art::H * scale + 2 + usize::from(roomy);
        let map = Area::new(0, 1, c.w, (c.h - 1 - words - under).min(21));
        if let Some(place) = live(c, map, story, 0.35) {
            let tag = format!(" one of the copies: {} ", place.full);
            c.bold((c.w - COLS) / 2 + 1, 1, &tag, LIVE);
        }
        let y = map.y + map.h;
        if roomy {
            large(c, shades, (c.w / 2, y + 1), 1, story.legs()[story.leg()].name, TEXT);
            middle(c, y + 4, passing(story), SOFT, false);
        } else {
            (0..c.w).for_each(|x| c.put(x, y, '─', LINE));
            middle(c, y + 1, passing(story), TEXT, true);
        }
        let y = y + words;
        let columns = pictures(c, y, scale, story, shades);
        let y = y + art::H * scale;
        names(c, &columns, y, story);
        if roomy {
            for (leg, x) in columns {
                let took = story.took(leg).map_or(String::new(), |took| format!("{took:.1} s"));
                centred(c, x, y + 1, &took, SOFT, false);
            }
        }
        legend(c, story);
    }

    fn stands(&self) -> f64 {
        3.0
    }

    fn leaves(&mut self, story: &Story, shades: Shades, w: usize, h: usize) -> Canvas {
        page(story, shades, (w, h), usize::MAX)
    }
}
