//! Five pictures, or as many as the ruleset has legs: all that a win takes, there from the first moment on, each lit once it is done. Over them the live game.

use super::Theme;
use crate::watch::canvas::{Area, Canvas, Rgb, Shades};
use crate::watch::ink::{FAINT, GAME, GROUND, LINE, LIVE, SOFT, TEXT};
use crate::watch::parts::{centred, dim, eased, large, live, middle, names, paragraph, span, tall, trying, wide};
use crate::watch::pictures;
use crate::watch::story::{COLS, Story};
use crate::watch::words::{GOAL, came, down, how, passing, who};

pub const SAYS: &str = "five pictures of what it takes, each lit once it is done";

/// The rows of the smallest pictures.
const H: usize = 8;
/// When the first picture says what came of it once all is won, and how long after that all have.
const TELLS: f64 = 0.7;
const ALL: f64 = 1.75;

/// How wide a picture is at most.
fn across(scale: usize) -> usize {
    (13 * scale).max(14)
}

#[derive(Default)]
pub struct Look;

/// Where all is while the game goes on.
struct Plan {
    /// Whether there is room for large letters and for more than names.
    roomy: bool,
    map: Area,
    /// How large the pictures are drawn, and the row they begin on.
    scale: usize,
    pictures: usize,
    /// Where the row of them is seen, and how wide each is.
    left: usize,
    wide: usize,
    each: usize,
    /// How far that row has gone to the left, where there isn't room for all of it.
    gone: usize,
}

impl Plan {
    fn of(story: &Story, w: usize, h: usize) -> Plan {
        let (roomy, legs) = (h >= 34, story.legs().len());
        let has_room = |scale: &usize| h >= 23 + scale * H && w >= legs * (across(*scale) + 1);
        let scale = (2..=4).rev().find(has_room).unwrap_or(1);
        let words = if roomy { 6 } else { 2 };
        // Under the pictures are their names, the times where there is room, and the signs.
        let under = H * scale + 2 + usize::from(roomy);
        let map = Area::new(0, 1, w, (h - 1 - words - under).min(21));
        let most = w / (across(scale) + 1);
        let seen = legs.min(most);
        let each = (w / seen).min(across(scale) + 12);
        // The row moves on with the legs.
        let [was, is] = [story.before(), story.leg()].map(|leg| (span(legs, leg, most).start * each) as f64);
        let gone = was + (is - was) * eased(story.now, story.began(), 0.5);
        Plan {
            roomy,
            map,
            scale,
            pictures: map.y + map.h + words,
            left: (w - seen * each) / 2,
            wide: seen * each,
            each,
            gone: gone.round() as usize,
        }
    }

    /// The row of all legs, as high as that, for [`Plan::show`]. With it comes the middle of each.
    fn row(&self, story: &Story, h: usize) -> (Canvas, Vec<(usize, usize)>) {
        let legs = 0..story.legs().len();
        let row = Canvas::new(self.each * legs.len(), h, TEXT, GROUND);
        (row, legs.map(|leg| (leg, leg * self.each + self.each / 2)).collect())
    }

    /// Lays as much of the row on the screen as is seen.
    fn show(&self, c: &mut Canvas, y: usize, row: &Canvas) {
        c.lay(self.left, y, row, Area::new(self.gone, 0, self.wide, row.h));
    }
}

/// Draws the picture of a leg round a column, or its number where there is none.
fn picture(c: &mut Canvas, x: usize, scale: usize, leg: usize, story: &Story, shades: Shades) {
    let area = Area::new(x - across(scale) / 2, 0, across(scale), H * scale);
    if pictures::draw(c, area, leg, story, shades) {
        return;
    }
    let ink = match story.ended(leg) {
        Some(at) => LIVE.toward(GAME, eased(story.now, at, 0.4)),
        None if story.leg() == leg => FAINT.toward(LIVE, eased(story.now, story.began(), 0.4)),
        None => FAINT,
    };
    let middle = (x, (H * scale - tall(2 * scale)) / 2);
    large(c, shades, middle, 2 * scale, &(leg + 1).to_string(), ink, 1.0);
}

/// All of them with what came of each, as that stands some seconds after the win. The pictures come from where they were.
fn page(story: &Story, shades: Shades, (w, h): (usize, usize), after: f64) -> Canvas {
    let mut c = Canvas::new(w, h, TEXT, GROUND);
    let (plan, tight) = (Plan::of(story, w, h + 3), h < 28);
    let comes = |ink: Rgb, at: f64| GROUND.toward(ink, eased(after, at, 0.3));
    let title = format!("WON IN {:.1} SECONDS", story.time());
    let mut y = if wide(&title, 1) <= w {
        let shown = eased(after, 0.3, 0.5);
        large(&mut c, shades, (w / 2, 0), 1, &title, GAME, shown);
        tall(1) + usize::from(!tight)
    } else {
        middle(&mut c, 0, &title, GAME, true);
        2
    };
    middle(&mut c, y, &who(story), comes(TEXT, 0.5), false);
    y += 2;
    let was = plan.pictures as f64;
    let now = (was + (y as f64 - was) * eased(after, 0.0, 0.5)).round() as usize;

    let high = H * plan.scale;
    let (mut row, columns) = plan.row(story, high + 1);
    let (mut told, _) = plan.row(story, h);
    let room = (plan.each - 2).min(24);
    let first = plan.gone / plan.each;
    let mut most = 0;
    for (leg, x) in columns {
        picture(&mut row, x, plan.scale, leg, story, shades);
        centred(&mut row, x, high, story.legs()[leg].name, GAME, true);
        // One after the other, for each to be read.
        let at = TELLS + ALL * leg.saturating_sub(first) as f64 * plan.each as f64 / plan.wide as f64;
        let mut unseen = Canvas::new(row.w, h, TEXT, GROUND);
        let on = if after > at { &mut told } else { &mut unseen };
        let took = format!("{:.1} s", story.took(leg).unwrap_or_default());
        centred(on, x, 0, &took, comes(SOFT, at), false);
        most = most.max(paragraph(on, x, 1, room, &came(story, leg), comes(TEXT, at)));
    }
    let y = y + high + 1;
    plan.show(&mut c, y, &told.cut(most + 1));
    plan.show(&mut c, now, &row);
    let y = y + 1 + most + usize::from(!tight || most < 4);
    if after > TELLS {
        middle(&mut c, y, &how(story), comes(LIVE, TELLS + ALL), false);
    }
    c.cut(h.min((now + high).max(y) + 1))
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
        let plan = Plan::of(story, c.w, c.h);
        let copy = live(c, plan.map, story, 0.35);
        if let Some(won) = story.won {
            const FADES: f64 = 0.25;
            let after = story.now - won;
            dim(c, (1.0 - after / FADES).max(0.0));
            let mut page = page(story, shades, (c.w, c.h - 3), after);
            // Where nothing is on it yet, the map is still seen to go.
            let (w, h) = (page.w, page.h);
            for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
                let drawn = page.at(x, y).copied().filter(|cell| cell.ch != ' ');
                if let (Some(from), Some(to)) = (drawn, c.at(x, y)) {
                    *to = from;
                }
            }
            return;
        }
        c.text(1, 0, GOAL, SOFT);
        let clock = format!("{:.1} s", story.time());
        c.bold(c.w - 1 - clock.len(), 0, &clock, TEXT);
        if let Some(place) = copy {
            let depth = story.shown().followed().map_or(0, |copy| copy.stand.depth);
            let tag = format!(" {}: {} ", down("one of the copies", depth), place.full);
            c.bold((c.w - COLS) / 2 + 1, 1, &tag, LIVE);
        }
        let y = plan.map.y + plan.map.h;
        // The words of a step come as it does.
        let (says, since) = passing(story);
        let comes = |since: f64| eased(story.now, since, 0.35);
        if plan.roomy {
            large(
                c,
                shades,
                (c.w / 2, y + 1),
                1,
                story.legs()[story.leg()].name,
                TEXT,
                comes(story.began()),
            );
            middle(c, y + 4, says, GROUND.toward(SOFT, comes(since)), false);
        } else {
            (0..c.w).for_each(|x| c.put(x, y, '─', LINE));
            middle(c, y + 1, says, GROUND.toward(TEXT, comes(since)), true);
        }
        let high = H * plan.scale;
        let (mut row, columns) = plan.row(story, high + 2);
        for (leg, x) in columns.iter().copied() {
            picture(&mut row, x, plan.scale, leg, story, shades);
            if let Some(took) = story.took(leg).filter(|_| plan.roomy) {
                centred(&mut row, x, high + 1, &format!("{took:.1} s"), SOFT, false);
            }
        }
        names(&mut row, &columns, high, story);
        plan.show(c, plan.pictures, &row.cut(high + 1 + usize::from(plan.roomy)));
        legend(c, story);
    }

    fn stands(&self) -> f64 {
        TELLS + ALL + 1.5
    }

    fn leaves(&mut self, story: &Story, shades: Shades, w: usize, h: usize) -> Canvas {
        page(story, shades, (w, h), f64::INFINITY)
    }
}
