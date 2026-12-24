//! How it is laid out beside NetHack, by what room there is.

use super::canvas::{Area, Canvas, Dots, Rgb};
use super::ink::{DEAD, FAINT, GAME, GRASS, GROUND, LINE, LIVE, SKY, SOFT, TEXT};
use super::scenes::{Scene, rows};
use super::stage::{FRAMED_H, FRAMED_W, Stage, window};
use super::story::{COLS, Copy, Fate, ROWS, Story, Trail};
use super::words::{self, ROUTE, WHOLE, told};

/// The least that the panel beside the game takes, and the one under it.
const SIDE: usize = 36;
const UNDER: usize = 7;
/// A copy's own small screen.
const TILE_W: usize = 14;
const TILE_H: usize = 6;
/// How deep the dungeon is drawn, and how high the planes over it.
const DEEPEST: f64 = 51.0;
const HIGHEST: f64 = -4.0;

#[derive(Default)]
pub struct View {
    /// Whether the terminal has no more than letters and the like.
    pub ascii: bool,
    /// What is said, and since when: it stands long enough to be read.
    said: Option<(&'static str, &'static str)>,
    since: f64,
    /// The set whose copies the wall shows, and since when.
    wall: (u64, f64),
    pub stage: Stage,
}

pub fn count(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", n / 1000, n % 1000)
    }
}

/// A heading in a line across.
fn heading(c: &mut Canvas, x: usize, y: usize, w: usize, text: &str) {
    (x..x + w).for_each(|x| c.put(x, y, '─', LINE));
    c.text(x + 1, y, &format!(" {text} "), SOFT);
}

/// The time in large digits, three rows high. Of letters none could be made that anybody reads.
fn clock(c: &mut Canvas, x: usize, y: usize, story: &Story, ascii: bool) {
    let seconds = story.won.unwrap_or(story.now);
    let ink = if story.won.is_some() { GAME } else { TEXT };
    if ascii {
        c.bold(x, y + 1, &format!("{seconds:.1} seconds"), ink);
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
    c.text(at, y + 2, "seconds", FAINT);
}

impl View {
    pub fn draw(&mut self, story: &Story, c: &mut Canvas) {
        self.listen(story);
        let beside = c.w >= FRAMED_W + 2 + SIDE;
        let under = c.h >= FRAMED_H + UNDER;
        // Someone may drag a window to less than the game takes.
        if c.w < COLS || c.h < ROWS || !beside && !under {
            return self.small(story, c);
        }
        let framed = c.w >= FRAMED_W && c.h >= FRAMED_H;
        // A line on top where there is one to spare.
        let top = usize::from(c.h > FRAMED_H && (!under || c.h > FRAMED_H + UNDER + 4));
        if top == 1 {
            let at = c.bold(1, 0, "ascend", GAME);
            let whole = WHOLE.iter().find(|line| at + 1 + line.len() < c.w);
            c.text(at + 1, 0, whole.unwrap_or(&""), SOFT);
        }
        self.stage.draw(c, 0, top, framed, story);
        let below = top + if framed { FRAMED_H } else { ROWS };
        let wall = if under && c.w >= 170 {
            (c.w - 140) / TILE_W * TILE_W
        } else {
            0
        };
        let w = c.w - wall;
        if beside {
            let (x, w) = (FRAMED_W + 2, w - FRAMED_W - 3);
            let h = if under { below } else { c.h } - top;
            self.panel(c, Area::new(x, top, w, h), story, !under);
        }
        if under {
            let h = c.h - below;
            if beside {
                let list = 25;
                heading(c, 0, below, list, "what it takes");
                stages(c, Area::new(1, below + 1, list - 1, h - 1), story);
                (below + 1..c.h).for_each(|y| c.put(list + 1, y, '│', LINE));
                let (x, w) = (list + 4, w - list - 5);
                if Scene::of(story) == Scene::Gear {
                    // The way is a flat line yet.
                    heading(
                        c,
                        x,
                        below,
                        w,
                        "the copies: a row for each try, ★ is the one the game went on as, the rest are let go",
                    );
                    rows(c, Area::new(x, below + 1, w, h - 1), story);
                } else {
                    route(c, Area::new(x, below, w, h), story);
                }
            } else {
                clock(c, 1, below + 1, story, self.ascii);
                self.say(c, Area::new(30, below + 1, w - 31, 2), story);
                tally(c, 30, below + 4, story);
                route(c, Area::new(1, below + 5, w - 2, h - 5), story);
            }
        }
        if wall > 0 {
            self.wall(c, w + 1, wall, story);
        }
    }

    /// Follows what is tried. A new thing is said once the last was read, however fast the sets come.
    fn listen(&mut self, story: &Story) {
        const READ: f64 = 1.3;
        const FAILED: f64 = 2.0;
        if story.won.is_some() {
            self.said = Some(words::WON);
            return;
        }
        if let Some(at) = story.restored.filter(|at| story.now - at < FAILED) {
            (self.said, self.since) = (Some(words::RESTORED), at);
            return;
        }
        let Some(set) = story.focus() else { return };
        // Only its first keys tell a fountain from a throne.
        if set.why == "fish" && set.keys.is_empty() {
            return;
        }
        let new = told(set, story);
        // The great moments are short.
        let great = !matches!(set.why, "fight" | "fish" | "armor" | "dig" | "jump") && !set.why.starts_with("a ");
        let read = if great { READ / 3.0 } else { READ };
        if self
            .said
            .is_none_or(|said| said.0 != new.0 && story.now - self.since > read)
        {
            (self.said, self.since) = (Some(new), story.now);
        }
    }

    fn say(&self, c: &mut Canvas, area: Area, story: &Story) {
        let Area { x, y, w, h } = area;
        let Some((what, how)) = self.said else {
            c.bold(x, y, "Looking at the game", TEXT);
            return;
        };
        let fresh = 1.0 - (story.now - self.since) * 2.0;
        let ink = if story.won.is_some() {
            GAME
        } else {
            TEXT.toward(GAME, fresh)
        };
        c.bold(x, y, what, ink);
        c.wrap(x, y + 1, w, h, how, SOFT);
    }

    /// What goes on, beside the game: always in the same words and places, but for the scene of the leg below them.
    fn panel(&mut self, c: &mut Canvas, area: Area, story: &Story, with_route: bool) {
        let Area { x, y, w, h } = area;
        clock(c, x, y, story, self.ascii);
        let how = if w < 48 { 4 } else { 3 };
        self.say(c, Area::new(x, y + 4, w, how), story);
        let (y, h) = (y + 5 + how, h - 5 - how);
        tally(c, x, y, story);
        if let Some((killer, at)) = &story.killer {
            let line: String = format!("killed by {killer}").chars().take(w - 2).collect();
            c.text(
                x,
                y + 1,
                &format!("✕ {line}"),
                DEAD.toward(FAINT, (story.now - at) / 3.0),
            );
        }
        let (y, h) = (y + 2, h - 2);
        let scene = Scene::of(story);
        if with_route && !matches!(scene, Scene::Gear | Scene::Keys) {
            return route(c, Area { x, y, w, h }, story);
        }
        heading(c, x, y, w, scene.title());
        scene.draw(c, Area { x, y, w, h }.below(2), story);
    }

    /// NetHack alone, and what goes on in the rows that it leaves. Where it leaves none, that takes the place of its messages,
    /// which come faster than anybody reads.
    fn small(&mut self, story: &Story, c: &mut Canvas) {
        self.stage.draw(c, 0, 0, false, story);
        let spare = c.h.saturating_sub(ROWS);
        let y = if spare == 0 { 0 } else { ROWS };
        (0..c.w).for_each(|x| c.put(x, y, ' ', TEXT));
        let at = c.bold(1, y, &format!("{:.1} s", story.won.unwrap_or(story.now)), TEXT);
        // Nobody knows yet what this is.
        let says = if story.now < 4.0 {
            format!("It {}", WHOLE[2])
        } else {
            self.said.map_or(String::new(), |s| s.0.to_owned())
        };
        let at = c.bold(at + 2, y, &says, GAME);
        if spare > 1 {
            tally(c, 1, y + 1, story);
        } else if at + 3 < c.w {
            let text = format!("● {} copies playing", story.at_play().count());
            c.text(
                (c.w - 1).saturating_sub(text.chars().count()).max(at + 2),
                y,
                &text,
                LIVE,
            );
        }
    }

    /// The screens of the copies themselves, around their heroes.
    fn wall(&mut self, c: &mut Canvas, x: usize, w: usize, story: &Story) {
        // Most sets last for less than an eye needs. The one shown stays a while, as it ended.
        const STAYS: f64 = 0.7;
        let find = |id: u64| story.sets.iter().find(|s| s.id == id);
        if let Some(new) = story.focus()
            && new.id != self.wall.0
            && (story.now - self.wall.1 > STAYS || find(self.wall.0).is_none())
        {
            self.wall = (new.id, story.now);
        }
        heading(c, x, 0, w - 1, "some of the copies, each a whole game");
        let Some(set) = find(self.wall.0) else { return };
        let (across, down) = (w / TILE_W, (c.h - 1) / TILE_H);
        // Those that play come first where there is no room for all.
        let mut shown: Vec<&Copy> = set.copies.iter().filter(|k| k.screen.is_some()).collect();
        if shown.len() > across * down {
            shown.sort_by_key(|k| k.fate == Fate::Dropped);
        }
        for (i, copy) in shown.into_iter().take(across * down).enumerate() {
            let area = Area::new(x + i % across * TILE_W, 1 + i / across * TILE_H, TILE_W - 1, TILE_H);
            window(c, area, copy, i + 1, 9.0);
        }
    }
}

/// How many copies play, died and were kept.
fn tally(c: &mut Canvas, x: usize, y: usize, story: &Story) {
    let all = [
        ('●', LIVE, story.at_play().count(), "playing"),
        ('✕', DEAD, story.died, "died"),
        ('★', GAME, story.kept, "kept"),
        (' ', SOFT, story.made, "made"),
    ];
    let mut at = x;
    for (sign, ink, n, what) in all {
        if sign != ' ' {
            c.put(at, y, sign, ink);
            at += 2;
        }
        at = c.bold(at, y, &format!("{:>2}", count(n)), TEXT);
        at = c.text(at + 1, y, what, SOFT) + 2;
    }
}

/// The goals of the route and when each was reached. With little room those round the next one.
fn stages(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let when = |goal: &str| {
        let won = story.won.filter(|_| goal == "ascension");
        story.reached.iter().find(|(r, _)| r == goal).map(|(_, t)| *t).or(won)
    };
    let next = ROUTE
        .iter()
        .position(|(goal, _)| when(goal).is_none())
        .unwrap_or(ROUTE.len());
    let from = (next + 2).saturating_sub(h).min(ROUTE.len().saturating_sub(h));
    let last = story.reached.iter().map(|(_, t)| *t).fold(0.0, f64::max);
    for (i, (goal, name)) in ROUTE.iter().enumerate().skip(from).take(h) {
        let y = y + i - from;
        let (sign, ink, name_ink, time) = match when(goal) {
            Some(t) => (
                '✓',
                GAME.toward(GROUND, 0.25),
                TEXT.toward(GROUND, 0.2),
                Some((t, SOFT)),
            ),
            None if i == next => ('▶', LIVE, TEXT, Some((story.now - last, LIVE))),
            None => ('·', FAINT, FAINT, None),
        };
        c.put(x, y, sign, ink);
        c.text(x + 2, y, name, name_ink);
        if let Some((t, ink)) = time {
            let time = format!("{t:.1}");
            c.text(x + w - 1 - time.len(), y, &time, ink);
        }
    }
}

/// The whole run from left to right, its depth from top to bottom: the game's way, and that of each copy that left its level.
pub fn route(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    heading(c, x, y, w, "the way down, and back up");
    let (y, h) = (y + 1, h - 1);
    let (left, w) = (x + 9, w - 9);
    let now = story.won.unwrap_or(story.now);
    let across = now.max(20.0) * 1.02;
    let col = |t: f64| t / across * (2 * w - 1) as f64;
    let row = |d: i16| (f64::from(d) - HIGHEST) / (DEEPEST - HIGHEST) * (4 * h - 1) as f64;
    let cell = |t: f64, d: i16| (left + col(t) as usize / 2, y + row(d) as usize / 4);
    let surface = cell(0.0, 1).1;
    (left..left + w).for_each(|x| c.put(x, surface, '╌', GRASS.toward(GROUND, 0.55)));
    for depth in [20, 40] {
        c.text(x, cell(0.0, depth).1, &format!("level {depth}"), FAINT);
    }
    if surface > y {
        c.text(x, y, "the gods", SKY.toward(GROUND, 0.25));
    }
    c.text(x, surface, "surface", GRASS);

    let mut dots = Dots::new(w, h);
    let mut way = |trail: &Trail, end: f64, ink: Rgb, weight: u8| {
        let ends = trail.last().map(|(_, d)| (end, *d));
        let points: Vec<(f64, i16)> = trail.iter().copied().chain(ends).collect();
        for two in points.windows(2) {
            let [from, to] = [two[0], two[1]].map(|(t, d)| (col(t), row(d)));
            dots.line(from, to, ink, weight);
        }
    };
    let left_level = |k: &&Copy| k.trail.iter().any(|(_, d)| *d != k.trail[0].1);
    let copies = story
        .sets
        .iter()
        .flat_map(|s| s.copies.iter().filter(left_level).map(move |k| (s, k)));
    let copies = copies.map(|(s, k)| {
        (
            &k.trail,
            k.since,
            if s.aside && k.fate == Fate::Kept {
                Fate::Back
            } else {
                k.fate
            },
        )
    });
    let old = story.paths.iter().map(|(trail, since, fate)| (trail, *since, *fate));
    let mut deaths = Vec::new();
    for (trail, since, fate) in old.chain(copies) {
        let (end, ink, weight) = match fate {
            Fate::Waiting | Fate::Playing => (now, LIVE, 3),
            Fate::Kept => (since, GAME, 4),
            Fate::Died => (since, DEAD.toward(GROUND, 0.55), 2),
            Fate::Back | Fate::Dropped => (since, LIVE.toward(GROUND, 0.6), 1),
        };
        way(trail, end, ink, weight);
        if let Some((_, depth)) = trail.last().filter(|_| fate == Fate::Died) {
            deaths.push(cell(since, *depth));
        }
    }
    way(&story.trail, now, GAME, 5);
    dots.show(c, left, y);
    deaths.into_iter().for_each(|(x, y)| c.put(x, y, '✕', DEAD));
    if let Some((_, t)) = story.reached.iter().find(|(goal, _)| goal == "amulet") {
        let depth = story.trail.iter().rev().find(|(at, _)| at <= t).map_or(1, |(_, d)| *d);
        let (at, row) = cell(*t, depth);
        let text = "the Amulet ";
        if at > left + text.len() {
            c.text(at - text.len(), row, text, GAME.toward(GROUND, 0.2));
        }
    }
    let (x, y) = cell(now, story.game.depth);
    c.put(x, y, '★', GAME);
}
