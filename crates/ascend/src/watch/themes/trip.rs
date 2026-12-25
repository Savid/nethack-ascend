//! One picture of the whole way: the ground cut open, with the hero's way down to the Amulet and up past the surface to the gods.
//!
//! The height is the real level. From left to right go the legs of the ruleset, each as wide, however long it takes.

use nethack::ruleset::Ends;

use super::Theme;
use crate::watch::canvas::{Area, Canvas, Dots, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GRASS, GROUND, LIVE, SKY, SOFT, TEXT};
use crate::watch::parts::{centred, eased, large, live, middle, names, paragraph, tall, trying};
use crate::watch::story::{Fate, Set, Story, Trail};
use crate::watch::words::{GOAL, came, how, passing, trick, who};
use crate::watch::{art, pictures};

pub const SAYS: &str = "the way down to the Amulet and up to the gods, as one line";

const DEEPEST: f64 = 51.0;
/// About the colour of the ground, out of which what is drawn on it comes and into which it goes.
const EARTH: Rgb = Rgb(32, 24, 26);
/// What a leg takes at the end to say under its name what came of it.
const LEAST: usize = 16;
/// The rows of a small picture.
const SMALL: usize = 6;
/// The goals that are marked on the way.
const MARKS: [(&str, &str); 4] = [
    ("bell", "the bell"),
    ("candelabrum", "candelabrum"),
    ("book", "the book"),
    ("amulet", AMULET),
];
const AMULET: &str = "the Amulet";

/// A place on the way: how many legs from the left, and the level.
type Place = (f64, f64);

/// Where the way up goes, which is ever further to the right: from where the Amulet was to the surface, and so far on with each world over it.
#[derive(Clone, Copy)]
struct Climb {
    from: f64,
    to: f64,
    each: f64,
}

impl Climb {
    /// The one from there on. Legs of a ruleset may leave no leg for it.
    fn new(story: &Story, from: f64) -> Climb {
        let legs = story.legs();
        let out = legs.iter().position(|leg| matches!(leg.ends, Ends::Out));
        let end = from.floor() + 1.0;
        let to = out.map_or(from + (end - from) * 0.6, |leg| from.max(leg as f64 + 1.0));
        let left = if out.is_some() { legs.len() as f64 } else { end } - to;
        let each = (left / 7.0).clamp(0.0, 0.1);
        Climb { from, to, each }
    }

    fn at(self, depth: f64, bottom: f64) -> Place {
        if depth >= 1.0 {
            let up = (bottom - depth) / (bottom - 1.0).max(1.0);
            (self.from + (self.to - self.from) * up, depth)
        } else {
            (self.to + self.each * (1.0 - depth), depth)
        }
    }
}

/// How deep something is that went such a way. It glides from level to level.
fn sinks(trail: &Trail, now: f64) -> f64 {
    let first = trail.first().map_or(1.0, |(_, depth)| f64::from(*depth));
    let moves = trail.windows(2).map(|two| (two[1].0, f64::from(two[1].1 - two[0].1)));
    first + moves.map(|(at, by)| by * eased(now, at, 0.3)).sum::<f64>()
}

/// The hero's way, out of what the story knows of it.
#[derive(Default)]
struct Way {
    line: Vec<Place>,
    /// When it came to each.
    at: Vec<f64>,
    /// The parts that were given up for a saved moment.
    lost: Vec<Vec<Place>>,
    marks: Vec<(&'static str, Place, f64)>,
    climb: Option<Climb>,
    legs: f64,
}

impl Way {
    fn of(story: &Story) -> Way {
        enum Mark {
            Level(i16),
            Wish,
            Back,
            /// One of so many goals of a leg, and what it is called where that is marked.
            Goal(usize, usize, Option<&'static str>),
            /// So many legs are done, all before them too.
            Leg(usize),
        }
        let legs = story.legs();
        let mut marks: Vec<(f64, Mark)> = Vec::new();
        marks.extend(story.trail.iter().map(|(at, depth)| (*at, Mark::Level(*depth))));
        marks.extend(story.wishes.iter().map(|(_, at)| (*at, Mark::Wish)));
        marks.extend(story.restored.iter().map(|at| (*at, Mark::Back)));
        let mut named = MARKS.to_vec();
        for (leg, all) in legs.iter().enumerate() {
            let Ends::With(goals) = all.ends else { continue };
            for goal in goals.iter().map(|goal| format!("{goal:?}").to_lowercase()) {
                let name = named.iter().position(|(marked, _)| *marked == goal);
                let name = name.map(|i| named.remove(i).1);
                marks.extend(story.when(&goal).map(|at| (at, Mark::Goal(leg, goals.len(), name))));
            }
        }
        // Those that end no leg are marked all the same.
        let left = named.iter().filter_map(|(goal, name)| Some((story.when(goal)?, *name)));
        marks.extend(left.map(|(at, name)| (at, Mark::Goal(legs.len(), 1, Some(name)))));
        let mut last = 0.0;
        for leg in 0..story.leg() {
            last = story.ended(leg).unwrap_or(last).max(last);
            marks.push((last, Mark::Leg(leg + 1)));
        }
        marks.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut way = Way {
            legs: legs.len() as f64,
            ..Way::default()
        };
        // From where on it goes to which place next, and how much came since.
        let (mut from, mut next, mut since) = (0.06, 1.0, 0.0);
        let (mut leg, mut goals, mut deep, mut bottom, mut back) = (0, 0, 1, 1.0, false);
        // Each wish and each level lies a little further on, and never as far as the next goal.
        let on = |from: f64, next: f64, since: f64| from + (next - from) * 0.9 * since / (since + 4.0);
        for (at, mark) in marks {
            match mark {
                Mark::Wish if way.climb.is_none() => {
                    since += 1.0 / 6.0;
                    way.to(at, (on(from, next, since), f64::from(deep)));
                }
                Mark::Wish => {}
                Mark::Goal(of, all, name) => {
                    if of == leg && way.climb.is_none() {
                        goals += 1;
                        let part = |n: usize| of as f64 + n.min(all) as f64 / all as f64;
                        (from, next, since) = (part(goals), part(goals + 1), 0.0);
                    }
                    let here = (on(from, next, since), f64::from(deep));
                    if way.climb.is_none() {
                        way.to(at, here);
                    }
                    way.marks.extend(name.map(|name| (name, here, at)));
                    if name == Some(AMULET) {
                        (way.climb, bottom) = (Some(Climb::new(story, here.0)), here.1);
                    }
                }
                Mark::Leg(done) => {
                    (leg, goals, since) = (done, 0, 0.0);
                    (from, next) = (done as f64, done as f64 + 1.0);
                    if done == legs.len() {
                        let end = way.line.last().map_or(0.0, |(along, _)| *along);
                        way.to(at, (end.max(way.legs - 0.38), f64::from(deep)));
                    } else if way.climb.is_none() {
                        way.to(at, (from, f64::from(deep)));
                    }
                }
                Mark::Back => back = true,
                Mark::Level(depth) => {
                    if std::mem::take(&mut back) {
                        way.back(f64::from(depth));
                        (since, deep) = (0.0, depth);
                    }
                    let was = std::mem::replace(&mut deep, depth);
                    if let Some(climb) = way.climb {
                        // The game goes on as a copy that came all the way: it is drawn as that went.
                        let step = if depth < was { -1 } else { 1 };
                        for n in 0..=(depth - was).abs() {
                            way.to(at, climb.at(f64::from(was + n * step), bottom));
                        }
                    } else if depth != was || way.line.is_empty() {
                        since += f64::from(u8::from(depth != was));
                        way.to(at, (on(from, next, since), f64::from(depth)));
                    }
                }
            }
        }
        way
    }

    fn to(&mut self, at: f64, place: Place) {
        self.line.push(place);
        self.at.push(at);
    }

    /// What came after the last time on a level is given up, for that is where the saved moment stands.
    fn back(&mut self, depth: f64) {
        let last_mark = self.marks.last().map_or(0.0, |(_, (along, _), _)| *along);
        let saved = self
            .line
            .iter()
            .rposition(|(along, d)| *d == depth && *along >= last_mark);
        if let Some(saved) = saved {
            let lost = self.line.split_off(saved + 1);
            self.at.truncate(saved + 1);
            self.lost
                .push(self.line.last().copied().into_iter().chain(lost).collect());
        }
    }

    /// As much of it as the hero is seen to have gone: what is new is gone in a moment, and not at once.
    fn gone(&self, now: f64) -> Vec<Place> {
        // As a line looks: across is all legs, and down is all levels.
        let long = |a: Place, b: Place| ((a.0 - b.0) / self.legs).hypot((a.1 - b.1) / DEEPEST);
        let when = self.at.get(1..).unwrap_or_default();
        let parts: Vec<f64> = self.line.windows(2).map(|two| long(two[0], two[1])).collect();
        // The way up is long, and is gone as one.
        let takes = |at: f64| {
            let all: f64 = parts
                .iter()
                .zip(when)
                .filter(|(_, a)| **a == at)
                .map(|(long, _)| long)
                .sum();
            0.35 + 0.35 * all.min(1.0)
        };
        let gone = parts.iter().zip(when);
        let mut left: f64 = gone
            .map(|(long, at)| {
                if now - at > 1.0 {
                    *long
                } else {
                    long * eased(now, *at, takes(*at))
                }
            })
            .sum();
        let mut line: Vec<Place> = self.line.first().copied().into_iter().collect();
        for (two, long) in self.line.windows(2).zip(parts) {
            if left < long {
                let part = left / long;
                line.push((
                    two[0].0 + (two[1].0 - two[0].0) * part,
                    two[0].1 + (two[1].1 - two[0].1) * part,
                ));
                break;
            }
            left -= long;
            line.push(two[1]);
        }
        line
    }
}

/// The ground cut open.
struct Cut {
    area: Area,
    /// How many legs lie beside each other in it.
    legs: f64,
    /// The row of the surface.
    surface: usize,
    /// Whether there is room for pictures.
    roomy: bool,
}

impl Cut {
    fn new(story: &Story, area: Area) -> Cut {
        let roomy = area.w >= 110 && area.h >= 24;
        let surface = area.y + (area.h / 6).max(if roomy { SMALL } else { 3 });
        let legs = story.legs().len() as f64;
        Cut {
            area,
            legs,
            surface,
            roomy,
        }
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
        (along / self.legs * (2 * self.area.w - 1) as f64, row)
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

    /// The copies that carry the Amulet up, each on a line of its own. It gives where each is.
    fn copies(&self, dots: &mut Dots, story: &Story, climb: Climb) -> Vec<(Place, Fate, f64)> {
        const GOES: f64 = 0.4;
        let climbs = |set: &&Set| !set.aside && set.why == "climb";
        let mut heads = Vec::new();
        for set in story.sets.iter().filter(climbs) {
            // Once one of them made it, the others go.
            let light = 1.0 - set.ended.map_or(0.0, |ended| eased(story.now, ended, GOES));
            let n = set.copies.len();
            for (i, copy) in set.copies.iter().enumerate() {
                if light <= 0.0 || copy.stayed || copy.fate == Fate::Dropped {
                    continue;
                }
                let lane = ((i * 7 % n) as f64 / n as f64 - 0.5) * 0.5;
                let from = copy.trail.first().map_or(1.0, |(_, depth)| f64::from(*depth));
                let depth = sinks(&copy.trail, story.now);
                let line = [from, depth.max(1.0), depth].map(|depth| {
                    let (along, depth) = climb.at(depth, from);
                    (along + lane, depth)
                });
                let ink = match copy.fate {
                    Fate::Died => DEAD.toward(GROUND, 0.5),
                    Fate::Kept => GAME,
                    _ => LIVE.toward(GROUND, 0.45),
                };
                self.line(dots, &line, (EARTH.toward(ink, light), 3), false);
                heads.push((line[2], copy.fate, light));
            }
        }
        heads
    }

    /// Gives the sky, the earth and, once the hero was there, hell their colours, wherever no other is.
    fn colour(&self, c: &mut Canvas, story: &Story) {
        let entered = story.when("valley");
        let hell = entered.map_or(usize::MAX, |at| self.hell(story, at));
        let glows = entered.map_or(0.0, |at| eased(story.now, at, 0.8));
        let Area { x, y, w, h } = self.area;
        for (row, col) in (y..y + h).flat_map(|row| (x..x + w).map(move |col| (row, col))) {
            let ground = if row < self.surface {
                let up = (self.surface - row) as f64 / (self.surface - y) as f64;
                Rgb(20, 28, 52).toward(Rgb(40, 52, 100), up)
            } else {
                let down = (row - self.surface) as f64 / (y + h - self.surface) as f64;
                let earth = Rgb(34, 27, 24).toward(Rgb(20, 16, 18), down);
                earth.toward(Rgb(52, 18, 20), if row >= hell { glows } else { 0.0 })
            };
            if let Some(cell) = c.at(col, row).filter(|cell| cell.ground == GROUND) {
                cell.ground = ground;
            }
        }
    }

    /// The row on which hell begins, which the hero entered at a time.
    fn hell(&self, story: &Story, entered: f64) -> usize {
        self.cell((0.0, f64::from(story.depth(entered) - 1))).1
    }

    /// All of it but the colours. No name and no picture stands where something else is or is to come.
    fn draw(&self, c: &mut Canvas, story: &Story, shades: Shades, taken: &[Area]) {
        let Area { x: left, y: top, w, h } = self.area;
        let bottom = top + h - 1;
        let way = Way::of(story);
        let gone = way.gone(story.now);
        let hero = gone.last().copied().unwrap_or((0.06, 1.0));
        let mut dots = Dots::new(w, h);
        for lost in &way.lost {
            self.line(&mut dots, lost, (DEAD.toward(GROUND, 0.5), 1), false);
        }
        // It begins above the ground.
        let begins = [(0.06, 0.0), (0.06, 1.0)];
        self.line(&mut dots, &begins, (GAME, 5), true);
        self.line(&mut dots, &gone, (GAME, 5), true);
        let climb = way.climb.filter(|_| story.hero.rules.copies);
        let heads = climb.map_or(Vec::new(), |climb| self.copies(&mut dots, story, climb));
        dots.show(c, left, top);
        for (at, fate, light) in heads {
            let (x, y) = self.cell(at);
            let (sign, ink) = match fate {
                Fate::Died => ('✕', DEAD),
                Fate::Kept => ('●', GAME),
                _ => ('●', LIVE),
            };
            c.put(x, y, sign, EARTH.toward(ink, light));
        }
        for x in left..left + w {
            if c.at(x, self.surface).is_some_and(|cell| cell.ch == ' ') {
                c.put(x, self.surface, '▔', GRASS);
            }
        }

        let free = |c: &mut Canvas, x: usize, y: usize| {
            let taken = taken
                .iter()
                .any(|t| (t.x..t.x + t.w).contains(&x) && (t.y..t.y + t.h).contains(&y));
            !taken && c.at(x, y).is_some_and(|cell| cell.ch == ' ')
        };
        // Names stand only where nothing else does.
        let name = |c: &mut Canvas, x: usize, y: usize, text: &str, ink: Rgb| {
            let ends = x + text.chars().count();
            let free = taken
                .iter()
                .all(|t| y < t.y || y >= t.y + t.h || ends <= t.x || x >= t.x + t.w);
            let clear = free && (x..ends).all(|x| c.at(x, y).is_some_and(|cell| cell.ch == ' '));
            if clear {
                c.text(x, y, text, ink);
            }
            clear
        };
        // Who goes stands where the way begins, and where it ends is what it is all for.
        let sky = self.surface - top;
        let mut end = left + w - 1;
        if self.roomy && sky >= SMALL {
            let legs = story.legs().len();
            pictures::draw(c, Area::new(left + 5, top, 11, sky), 0, story, shades);
            if pictures::draw(c, Area::new(end - 11, top, 11, sky), legs - 1, story, shades) {
                end -= 13;
            }
        }
        let gods = "the gods";
        name(c, end - gods.len(), top, gods, SKY);
        for (text, at, when) in &way.marks {
            // Its name comes once the hero is there.
            let comes = eased(story.now, *when + 0.2, 0.4);
            if comes <= 0.0 {
                continue;
            }
            let named = EARTH.toward(TEXT, comes);
            let (x, y) = self.cell(*at);
            let amulet = *text == AMULET;
            c.put(x, y, '◆', if amulet { DEAD } else { GAME });
            let sizes = match *text {
                AMULET => art::AMULET,
                "the bell" => art::BELL,
                "the book" => art::BOOK,
                _ => art::CANDELABRUM,
            };
            // Its picture stands left of the way that goes on from there, or else over that, with its name under it.
            if let Some(piece) = art::fits(sizes, 11, SMALL).filter(|_| self.roomy) {
                let (across, high) = (piece.w.max(text.len()), piece.h + usize::from(!amulet));
                let rows = [y + 1, (y + 1).saturating_sub(high / 2), y.saturating_sub(high)];
                let columns = (2..12)
                    .step_by(3)
                    .map(|gap| x.saturating_sub(across + gap))
                    .chain([x + 2]);
                let mut places = columns.flat_map(|x| rows.map(|y| (x, y)));
                let place = places.find(|(from, y)| {
                    let mut cells = (*y..y + high).flat_map(|y| (*from..from + across).map(move |x| (x, y)));
                    *from > left && *y > self.surface && y + high <= top + h && cells.all(|(x, y)| free(c, x, y))
                });
                if let Some((from, y)) = place {
                    piece.draw(c, from + (across - piece.w) / 2, y, |_, _, dot| {
                        Some(EARTH.toward(dot.ink.toward(Rgb(255, 255, 255), 1.0 - comes), comes))
                    });
                    if !amulet {
                        name(c, from + (across - text.len()) / 2, y + piece.h, text, named);
                    }
                    continue;
                }
            }
            if amulet {
                continue;
            }
            // Left of it, or else under it on either side.
            let before = x.saturating_sub(text.len() + 1);
            let under = (y + 1).min(bottom);
            let places = [
                (before, y),
                (before.saturating_sub(1), under),
                (before.saturating_sub(4), under),
                (x + 2, y.saturating_sub(1)),
            ];
            let _ = places.into_iter().any(|(x, y)| name(c, x, y, text, named));
        }
        if story.when("amulet").is_none() {
            let text = "◆ the Amulet is down here";
            let x = left + (w - text.chars().count()) / 2;
            name(c, x, bottom, text, FAINT.toward(TEXT, 0.25));
            // It is the end of the way down, for all to see from the first moment on.
            let under = taken.iter().map(|t| t.y + t.h).max().unwrap_or(self.surface);
            let room = bottom.saturating_sub(under + 1);
            if let Some(piece) = art::fits(art::AMULET, 24, room.min(12)).filter(|_| self.roomy) {
                piece.draw(c, left + (w - piece.w) / 2, bottom - piece.h, |_, _, dot| {
                    Some(EARTH.toward(dot.ink, 0.85))
                });
            }
        }
        let (x, y) = self.cell(hero);
        c.bold(x, y, "@", GAME);
        c.at(x, y).into_iter().for_each(|cell| cell.filled = true);
        if let Some(entered) = story.when("valley") {
            let ink = EARTH.toward(DEAD.toward(GROUND, 0.2), eased(story.now, entered, 0.8));
            let y = self.hell(story, entered);
            let _ = name(c, left + 1, y, "hell (Gehennom)", ink) || name(c, left + 1, y, "hell", ink);
        }
    }
}

/// The live game in a frame.
fn window(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    if h < 3 {
        return;
    }
    let shown = story.shown();
    let copy = shown.followed().map(|copy| &copy.stand);
    let (ink, whose, stand) = copy.map_or((GAME, "live", &shown.game), |stand| (LIVE, "a copy", stand));
    let place = shown.place(stand.depth, stand.level);
    c.frame(x, y, w, h, ink.toward(GROUND, 0.35));
    live(c, Area::new(x + 1, y + 1, w - 2, h - 2), story, 0.35);
    if stand.turn > 0 {
        let title = format!(" {whose}: {} ", place.within(w - whose.len() - 8));
        c.text(x + 2, y, &title, ink);
    }
    let copies = trying(story, " trying");
    if !copies.is_empty() {
        let copies = format!(" ● {copies} ");
        c.text(x + w - 2 - copies.chars().count(), y + h - 1, &copies, LIVE);
    }
}

/// Where all is while the game goes on.
struct Plan {
    /// Whether there is room for large letters over the window.
    roomy: bool,
    cut: Cut,
    /// The live game, between the way down and the way up.
    window: Area,
}

impl Plan {
    fn of(story: &Story, w: usize, h: usize) -> Plan {
        let roomy = w >= 110 && h >= 34;
        let cut = Cut::new(story, Area::new(0, 1, w, h - 3));
        let (wide, high, y) = if roomy {
            let high = (cut.area.h - cut.surface) / 2 - 2;
            ((w * 2 / 5).min(52), high, cut.surface + 7)
        } else {
            (28, 9.min(cut.area.h / 2), cut.surface + 2)
        };
        let window = Area::new((w - wide) / 2, y, wide, high);
        Plan { roomy, cut, window }
    }
}

/// The middle of each leg's part of the way.
fn columns(story: &Story, w: usize) -> Vec<(usize, usize)> {
    let legs = story.legs().len();
    (0..legs).map(|leg| (leg, (2 * leg + 1) * w / (2 * legs))).collect()
}

/// The whole way, with what came of each leg, as it stands some seconds after the win. It comes from where it was.
fn page(story: &Story, shades: Shades, w: usize, h: usize, after: f64) -> Canvas {
    // The ground reaches a row further down while the game goes on.
    let mut c = Canvas::new(w, h + 1, TEXT, GROUND);
    let (tight, plan, columns) = (h < 28, Plan::of(story, w, h + 3), columns(story, w));
    let each = w / columns.len();
    // What came of a leg stands under its part of the way or, where that is too narrow, in a list, and there no more than its number.
    let (under, room) = (each >= LEAST, (each - 2).min(26));
    let mut unseen = Canvas::new(w, h, TEXT, GROUND);
    let lines = columns
        .iter()
        .map(|(leg, _)| paragraph(&mut unseen, w / 2, 0, room, &came(story, *leg), TEXT));
    let most = if under {
        2 + lines.max().unwrap_or(0)
    } else {
        1 + columns.len()
    };
    let rest = if tight { 1 } else { 4 };

    let chart = (h.min(44).saturating_sub(rest + most)).max(10);
    let moved = eased(after, 0.1, 0.6);
    let goes = |from: usize, to: usize| (from as f64 + (to as f64 - from as f64) * moved).round() as usize;
    let was = plan.cut.area;
    let cut = Cut::new(story, Area::new(0, goes(was.y, 0), w, goes(was.h, chart)));
    let scale = if w >= 130 { 2 } else { 1 };
    let y = cut.surface + 2;
    let shown = eased(after, 0.35, 0.4);
    let word = Area::new(w / 2 - 10 * scale, y, 20 * scale, tall(scale));
    cut.draw(&mut c, story, shades, &[word]);
    if shown > 0.0 {
        large(&mut c, shades, (w / 2, y), scale, "WON", GAME, shown);
        let took = format!("in {:.1} seconds", story.time());
        let y = y + tall(scale) + usize::from(!tight);
        middle(&mut c, y, &took, EARTH.toward(TEXT, eased(after, 0.6, 0.3)), true);
    }
    cut.colour(&mut c, story);
    // The window closes.
    let Area { x, y, w: wide, h: high } = plan.window;
    let left = (high as f64 * (1.0 - after / CLOSES)).max(0.0) as usize;
    window(&mut c, Area::new(x, y + (high - left) / 2, wide, left), story);

    for (n, (leg, x)) in columns.iter().copied().enumerate() {
        let at = TELLS + ALL * n as f64 / columns.len() as f64;
        if after <= at {
            continue;
        }
        let comes = |ink: Rgb| GROUND.toward(ink, eased(after, at, 0.3));
        let (name, took) = (story.legs()[leg].name, story.took(leg).unwrap_or_default());
        if under {
            centred(&mut c, x, chart, name, comes(GAME), true);
            centred(&mut c, x, chart + 1, &format!("{took:.1} s"), comes(SOFT), false);
            paragraph(&mut c, x, chart + 2, room, &came(story, leg), comes(TEXT));
        } else {
            let y = chart + 1 + n;
            centred(&mut c, x, chart, &(leg + 1).to_string(), comes(GAME), true);
            c.text(1, y, &format!("{:>2}", leg + 1), comes(SOFT));
            c.bold(4, y, name, comes(GAME));
            c.text(17, y, &format!("{took:>5.1} s"), comes(SOFT));
            c.text(26, y, &came(story, leg), comes(TEXT));
        }
    }
    let mut y = chart + most;
    let comes = eased(after, TELLS + ALL, 0.4);
    if comes > 0.0 {
        if !tight {
            middle(&mut c, y + 1, &who(story), GROUND.toward(TEXT, comes), false);
            y += 2;
        }
        middle(&mut c, y, &how(story), GROUND.toward(LIVE, comes), false);
    }
    c.cut(if after.is_finite() { h + 1 } else { y + 1 })
}

/// How long the window takes to close once all is won, when the first leg says what came of it, and how long after that all have.
const CLOSES: f64 = 0.25;
const TELLS: f64 = 0.7;
const ALL: f64 = 1.5;

#[derive(Default)]
pub struct Look;

impl Theme for Look {
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        if let Some(won) = story.won {
            let page = page(story, shades, c.w, c.h - 3, story.now - won);
            return c.lay(0, 0, &page, Area::new(0, 0, page.w, page.h));
        }
        let Plan {
            roomy,
            cut,
            window: area,
        } = Plan::of(story, c.w, c.h);
        c.text(1, 0, GOAL, SOFT);
        let clock = format!("{:.1} s", story.time());
        c.bold(c.w - 1 - clock.len(), 0, &clock, TEXT);
        // The words of the leg stand over the window.
        let words = Area::new(area.x, cut.surface, area.w, area.y - cut.surface);
        cut.draw(c, story, shades, &[area, words]);

        let leg = story.leg();
        const BEGINS: f64 = 2.5;
        let (says, since) = match passing(story) {
            _ if leg == 0 && story.now < BEGINS => (trick(story), 0.0),
            (says, since) => (says, if leg == 0 { since.max(BEGINS) } else { since }),
        };
        let comes = |since: f64| eased(story.now, since, 0.35);
        let y = if roomy {
            let word = comes(story.began());
            large(
                c,
                shades,
                (c.w / 2, cut.surface + 1),
                1,
                story.legs()[leg].name,
                TEXT,
                word,
            );
            cut.surface + 5
        } else {
            c.h - 2
        };
        let from = if roomy { EARTH } else { GROUND };
        middle(c, y, says, from.toward(TEXT, comes(since)), true);
        cut.colour(c, story);
        window(c, area, story);

        // The names of the steps are the last row, where for a moment the name of the theme stands on them.
        let y = if roomy { c.h - 2 } else { c.h - 1 };
        let columns = columns(story, c.w);
        names(c, &columns, y, story);
    }

    fn stands(&self) -> f64 {
        TELLS + ALL + 1.8
    }

    fn leaves(&mut self, story: &Story, shades: Shades, w: usize, h: usize) -> Canvas {
        page(story, shades, w, h, f64::INFINITY)
    }
}
