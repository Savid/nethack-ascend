//! One picture of the whole way: the ground cut open, with the hero's way down to the Amulet and up past the surface to the gods.
//!
//! The height is the real level. From left to right go the steps of any%, each as wide, however long it takes.

use super::Theme;
use crate::watch::canvas::{Area, Canvas, Dots, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GRASS, GROUND, LIVE, SKY, SOFT, TEXT};
use crate::watch::parts::{centred, large, live, middle, names, paragraph, span, tall, trying};
use crate::watch::story::{Fate, Set, Story};
use crate::watch::words::{GOAL, came, how, passing, trick, who};

pub const SAYS: &str = "the way down to the Amulet and up to the gods, as one line";

const DEEPEST: f64 = 51.0;
/// How far each goal is on the way, in steps.
const GOALS: [(&str, f64); 10] = [
    ("wish", 0.25),
    ("xl", 0.45),
    ("kit", 0.6),
    ("gear", 1.0),
    ("bell", 1.3),
    ("valley", 1.45),
    ("candelabrum", 1.75),
    ("book", 2.0),
    ("invocation", 2.5),
    ("amulet", 3.0),
];
/// What a leg takes in a row of them.
const LEAST: usize = 16;
/// Those that are marked on it.
const MARKS: [(&str, &str); 4] = [
    ("bell", "the bell"),
    ("candelabrum", "the candles"),
    ("book", "the book"),
    ("amulet", AMULET),
];
const AMULET: &str = "the Amulet";

/// A place on the way: how many steps from the left, and the level.
type Place = (f64, f64);

/// Where one is drawn that carries the Amulet up from a level: ever further to the right.
fn climbing(depth: f64, bottom: f64) -> Place {
    if depth >= 1.0 {
        (3.0 + (bottom - depth) / (bottom - 1.0).max(1.0), depth)
    } else {
        (4.0 + 0.1 * (1.0 - depth), depth)
    }
}

/// The hero's way, out of what the story knows of it.
#[derive(Default)]
struct Way {
    line: Vec<Place>,
    /// The parts that were given up for a saved moment.
    lost: Vec<Vec<Place>>,
    marks: Vec<(&'static str, Place)>,
}

impl Way {
    fn of(story: &Story) -> Way {
        let mut way = Way::default();
        let mut goals: Vec<(f64, &str, f64)> = GOALS
            .iter()
            .filter_map(|(goal, along)| Some((story.when(goal)?, *goal, *along)))
            .collect();
        goals.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut goals = goals.into_iter().peekable();
        let mut backs = story.restored.iter().copied().peekable();
        // The last goal, and how often the level changed since.
        let (mut along, mut changes, mut deep) = (0.06, 0, 1);
        let mut bottom = None;
        for (at, depth) in story.trail.iter().copied().chain([(story.now, story.game.depth)]) {
            while let Some((_, goal, further)) = goals.next_if(|(when, ..)| *when <= at) {
                if further > along {
                    (along, changes) = (further, 0);
                }
                let here = (along, f64::from(deep));
                way.line.push(here);
                if let Some((_, name)) = MARKS.iter().find(|(marked, _)| *marked == goal) {
                    way.marks.push((name, here));
                }
                if goal == "amulet" {
                    bottom = Some(f64::from(deep));
                }
            }
            if backs.next_if(|back| *back <= at).is_some() {
                way.back(f64::from(depth));
                (changes, deep) = (0, depth);
            }
            let from = std::mem::replace(&mut deep, depth);
            if let Some(bottom) = bottom {
                // The game goes on as a copy that came all the way: it is drawn as that went.
                let step = if depth < from { -1 } else { 1 };
                let levels = (0..=(depth - from).abs()).map(|n| from + n * step);
                way.line.extend(levels.map(|d| climbing(f64::from(d), bottom)));
                continue;
            }
            changes += i32::from(depth != from);
            // Each level lies a little further on, and never as far as the next goal.
            let next = GOALS.iter().map(|(_, a)| *a).find(|a| *a > along).unwrap_or(along);
            let on = |n: i32| along + (next - along) * 0.7 * f64::from(n) / f64::from(n + 2);
            way.line.push((on(changes), f64::from(depth)));
        }
        if story.when("gear").is_none() && story.when("bell").is_none() {
            // What is wished for is most of the first step.
            let wanted = story.wants.iter().filter(|(_, _, n)| *n > 0);
            let held = wanted.clone().filter(|(_, held, n)| held >= n).count() as f64;
            let part = held / wanted.count().max(1) as f64;
            let end = way.line.last().copied().unwrap_or((along, 1.0));
            way.line.push((end.0.max(0.06 + 0.9 * part), end.1));
        }
        if story.won.is_some() {
            way.line.push((4.62, f64::from(deep)));
        }
        way
    }

    /// What came after the last time on a level is given up, for that is where the saved moment stands.
    fn back(&mut self, depth: f64) {
        let last_mark = self.marks.last().map_or(0.0, |(_, (along, _))| *along);
        let saved = self
            .line
            .iter()
            .rposition(|(along, d)| *d == depth && *along >= last_mark);
        if let Some(saved) = saved {
            let lost = self.line.split_off(saved + 1);
            self.lost
                .push(self.line.last().copied().into_iter().chain(lost).collect());
        }
    }
}

/// The ground cut open.
struct Cut {
    area: Area,
    /// The row of the surface.
    surface: usize,
}

impl Cut {
    fn new(area: Area) -> Cut {
        let surface = area.y + (area.h / 6).max(3);
        Cut { area, surface }
    }

    /// Where a place is in dots, two to a column and four to a row.
    fn dot(&self, (along, depth): Place) -> (f64, f64) {
        let sky = (self.surface - self.area.y) as f64 * 4.0;
        let row = if depth < 1.0 {
            sky - 2.0 - (1.0 - depth) / 5.0 * (sky - 4.0)
        } else {
            let under = self.area.h as f64 * 4.0 - sky - 5.0;
            sky + 4.0 + ((depth - 1.0) / (DEEPEST - 1.0)).min(1.0) * under
        };
        // In the middle of its row, for a line of two dots to stay in that.
        let row = (row / 4.0).floor() * 4.0 + 1.0;
        (along / 5.0 * (2 * self.area.w - 1) as f64, row)
    }

    fn cell(&self, at: Place) -> (usize, usize) {
        let (x, y) = self.dot(at);
        (self.area.x + x as usize / 2, self.area.y + y as usize / 4)
    }

    fn line(&self, dots: &mut Dots, line: &[Place], (ink, weight): (Rgb, u8), thick: bool) {
        for two in line.windows(2) {
            let [(x, y), (to_x, to_y)] = [two[0], two[1]].map(|place| self.dot(place));
            dots.line((x, y), (to_x, to_y), ink, weight);
            if thick {
                dots.line((x + 1.0, y), (to_x + 1.0, to_y), ink, weight);
                dots.line((x, y + 1.0), (to_x, to_y + 1.0), ink, weight);
            }
        }
    }

    /// The copies of a set that are on other levels than the hero, each on a line of its own. It gives where each is.
    fn copies(&self, dots: &mut Dots, set: &Set, hero: Place, climbs: bool) -> Vec<(Place, Fate)> {
        let n = set.copies.len();
        let mut heads = Vec::new();
        for (i, copy) in set.copies.iter().enumerate() {
            if copy.stayed || copy.fate == Fate::Dropped {
                continue;
            }
            let lane = ((i * 7 % n) as f64 / n as f64 - 0.5) * 0.5;
            let depth = f64::from(copy.stand.depth);
            let from = copy.trail.first().map_or(hero.1, |(_, d)| f64::from(*d));
            let line = if climbs {
                [from, depth.max(1.0), depth].map(|d| {
                    let (along, depth) = climbing(d, from);
                    (along + lane, depth)
                })
            } else {
                let to = (hero.0 + lane * 0.6, depth);
                [(hero.0, from), to, to]
            };
            let ink = match copy.fate {
                Fate::Died => DEAD.toward(GROUND, 0.5),
                Fate::Kept => GAME,
                _ => LIVE.toward(GROUND, 0.45),
            };
            self.line(dots, &line, (ink, 3), false);
            heads.push((line[2], copy.fate));
        }
        heads
    }

    /// Gives the sky, the earth and, once the hero was there, hell their colours, wherever no other is.
    fn colour(&self, c: &mut Canvas, hell: usize) {
        let Area { x, y, w, h } = self.area;
        for (row, col) in (y..y + h).flat_map(|row| (x..x + w).map(move |col| (row, col))) {
            let ground = if row < self.surface {
                let up = (self.surface - row) as f64 / (self.surface - y) as f64;
                Rgb(20, 28, 52).toward(Rgb(40, 52, 100), up)
            } else if row >= hell {
                Rgb(52, 18, 20)
            } else {
                let down = (row - self.surface) as f64 / (y + h - self.surface) as f64;
                Rgb(34, 27, 24).toward(Rgb(20, 16, 18), down)
            };
            if let Some(cell) = c.at(col, row).filter(|cell| cell.ground == GROUND) {
                cell.ground = ground;
            }
        }
    }

    /// All of it but the colours. It says from which row on hell is.
    fn draw(&self, c: &mut Canvas, story: &Story) -> usize {
        let Area { x: left, y: top, w, h } = self.area;
        let bottom = top + h - 1;
        let way = Way::of(story);
        let hero = way.line.last().copied().unwrap_or((0.0, 1.0));
        let mut dots = Dots::new(w, h);
        for lost in &way.lost {
            self.line(&mut dots, lost, (DEAD.toward(GROUND, 0.5), 1), false);
        }
        // It begins above the ground.
        let begins = [(0.06, 0.0), (0.06, 1.0)];
        self.line(&mut dots, &begins, (GAME, 5), true);
        self.line(&mut dots, &way.line, (GAME, 5), true);
        let climbs = story.when("amulet").is_some();
        let heads: Vec<(Place, Fate)> = story
            .sets
            .iter()
            .filter(|s| !s.aside && story.won.is_none() && s.ended.is_none_or(|t| story.now - t < 0.4))
            .flat_map(|set| self.copies(&mut dots, set, hero, climbs))
            .collect();
        dots.show(c, left, top);
        for (at, fate) in heads {
            let (x, y) = self.cell(at);
            let (sign, ink) = match fate {
                Fate::Died => ('✕', DEAD),
                Fate::Kept => ('●', GAME),
                _ => ('●', LIVE),
            };
            c.put(x, y, sign, ink);
        }
        for x in left..left + w {
            if c.at(x, self.surface).is_some_and(|cell| cell.ch == ' ') {
                c.put(x, self.surface, '▔', GRASS);
            }
        }

        // Names stand only where nothing else does.
        let name = |c: &mut Canvas, x: usize, y: usize, text: &str, ink: Rgb| {
            let clear = (x..x + text.chars().count()).all(|x| c.at(x, y).is_some_and(|cell| cell.ch == ' '));
            if clear {
                c.text(x, y, text, ink);
            }
            clear
        };
        let gods = "the gods";
        name(c, left + w - gods.len() - 1, top, gods, SKY);
        for (text, at) in &way.marks {
            let (x, y) = self.cell(*at);
            let amulet = *text == AMULET;
            c.put(x, y, '◆', if amulet { DEAD } else { GAME });
            let before = x.saturating_sub(text.len() + 1);
            if !amulet && !name(c, before, y, text, TEXT) {
                name(c, before.saturating_sub(1), (y + 1).min(bottom), text, TEXT);
            }
        }
        if story.when("amulet").is_none() {
            let text = "◆ the Amulet is down here";
            let x = left + (w - text.chars().count()) / 2;
            name(c, x, bottom, text, FAINT.toward(TEXT, 0.25));
        }
        let (x, y) = self.cell(hero);
        c.bold(x, y, "@", GAME);
        c.at(x, y).into_iter().for_each(|cell| cell.filled = true);
        let Some(entered) = story.when("valley") else {
            return usize::MAX;
        };
        let (_, hell) = self.cell((0.0, f64::from(story.depth(entered) - 1)));
        name(c, left + 1, hell, "hell", DEAD.toward(GROUND, 0.2));
        hell
    }
}

/// The whole way, with what came of each leg.
fn page(story: &Story, shades: Shades, w: usize, h: usize) -> Canvas {
    let mut c = Canvas::new(w, h, TEXT, GROUND);
    let legs = span(story, w / LEAST);
    let (each, tight) = (w / legs.len(), h < 28);
    let room = (each - 2).min(26);
    let mut unseen = Canvas::new(w, h, TEXT, GROUND);
    let lines = legs
        .clone()
        .map(|leg| paragraph(&mut unseen, w / 2, 0, room, &came(story, leg), TEXT));
    let most = lines.max().unwrap_or(0);
    let rest = if tight { 3 } else { 6 };

    let cut = Cut::new(Area::new(0, 0, w, (h.min(44) - rest - most).max(10)));
    let hell = cut.draw(&mut c, story);
    let scale = if w >= 130 { 2 } else { 1 };
    let y = cut.surface + 2;
    large(&mut c, shades, (w / 2, y), scale, "WON", GAME);
    let took = format!("in {:.1} seconds", story.won.unwrap_or(story.now));
    middle(&mut c, y + tall(scale) + usize::from(!tight), &took, TEXT, true);
    cut.colour(&mut c, hell);

    let y = cut.area.h;
    for (n, leg) in legs.enumerate() {
        let (x, took) = (n * each + each / 2, story.took(leg).unwrap_or_default());
        centred(&mut c, x, y, story.legs()[leg].name, GAME, true);
        centred(&mut c, x, y + 1, &format!("{took:.1} s"), SOFT, false);
        paragraph(&mut c, x, y + 2, room, &came(story, leg), TEXT);
    }
    let mut y = y + 2 + most;
    if !tight {
        middle(&mut c, y + 1, &who(story), TEXT, false);
        y += 2;
    }
    middle(&mut c, y, &how(story), LIVE, false);
    c.cut(y + 1)
}

#[derive(Default)]
pub struct Look;

impl Theme for Look {
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        if story.won.is_some() {
            // It stands where it will stay.
            let page = page(story, shades, c.w, c.h - 3);
            return c.lay(0, 0, &page, Area::new(0, 0, page.w, page.h));
        }
        c.text(1, 0, GOAL, SOFT);
        let clock = format!("{:.1} s", story.now);
        c.bold(c.w - 1 - clock.len(), 0, &clock, TEXT);
        let cut = Cut::new(Area::new(0, 1, c.w, c.h - 3));
        let hell = cut.draw(c, story);

        let says = if story.now < 2.5 && story.leg() == 0 {
            trick(story)
        } else {
            passing(story)
        };
        let roomy = c.w >= 110 && c.h >= 34;
        // The live game goes between the way down and the way up.
        let (w, h, y) = if roomy {
            large(
                c,
                shades,
                (c.w / 2, cut.surface + 1),
                1,
                story.legs()[story.leg()].name,
                TEXT,
            );
            middle(c, cut.surface + 5, says, TEXT, true);
            let h = (cut.area.h - cut.surface) / 2 - 2;
            ((c.w * 2 / 5).min(52), h, cut.surface + 7)
        } else {
            middle(c, c.h - 1, says, TEXT, true);
            (28, 9.min(cut.area.h / 2), cut.surface + 2)
        };
        cut.colour(c, hell);
        let x = (c.w - w) / 2;
        c.frame(x, y, w, h, GAME);
        let copy = live(c, Area::new(x + 1, y + 1, w - 2, h - 2), story, 0.35);
        let own = || (GAME, "live", story.place(story.game.depth, story.game.level));
        let (ink, whose, place) = copy.map_or_else(own, |place| (LIVE, "a copy", place));
        for (row, col) in (y..y + h).flat_map(|row| (x..x + w).map(move |col| (row, col))) {
            if row == y || row == y + h - 1 || col == x || col == x + w - 1 {
                c.at(col, row)
                    .into_iter()
                    .for_each(|cell| cell.ink = ink.toward(GROUND, 0.35));
            }
        }
        let title = format!(" {whose}: {} ", place.within(w - whose.len() - 8));
        c.text(x + 2, y, &title, ink);
        let copies = trying(story, " trying");
        if !copies.is_empty() {
            let copies = format!(" ● {} ", copies.trim_start());
            c.text(x + w - 2 - copies.chars().count(), y + h - 1, &copies, LIVE);
        }

        let legs = span(story, c.w / LEAST);
        let each = c.w / legs.len();
        let columns: Vec<_> = legs.enumerate().map(|(n, leg)| (leg, n * each + each / 2)).collect();
        names(c, &columns, c.h - 2, story);
    }

    fn leaves(&mut self, story: &Story, shades: Shades, w: usize, h: usize) -> Canvas {
        page(story, shades, w, h)
    }
}
