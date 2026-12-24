//! NetHack with its copies over the map, and beside it what goes on: the more of it, the more room there is.

mod scenes;
mod stage;

use scenes::rows;
use stage::{FRAMED_H, FRAMED_W, Stage};

use crate::watch::canvas::{Area, Canvas, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GROUND, LINE, LIVE, SOFT, TEXT};
use crate::watch::parts::{count, heading, route, window};
use crate::watch::story::{Copy, Fate, ROWS, Step, Story};
use crate::watch::words::{ROUTE, WHOLE};

/// The least that the panel beside the game takes, and the one under it.
const SIDE: usize = 36;
const UNDER: usize = 7;
/// A copy's own small screen.
const TILE_W: usize = 14;
const TILE_H: usize = 6;
pub const SAYS: &str = "the map with its copies, and beside it all there is to know";

#[derive(Default)]
pub struct Look {
    /// The set whose copies the wall shows, and since when.
    wall: (u64, f64),
    stage: Stage,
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

impl super::Theme for Look {
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let ascii = !shades.unicode;
        let beside = c.w >= FRAMED_W + 2 + SIDE;
        let under = c.h >= FRAMED_H + UNDER;
        if !beside && !under {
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
            self.panel(c, Area::new(x, top, w, h), story, !under, ascii);
        }
        if under {
            let h = c.h - below;
            if beside {
                let list = 25;
                heading(c, 0, below, list, "what it takes");
                stages(c, Area::new(1, below + 1, list - 1, h - 1), story);
                (below + 1..c.h).for_each(|y| c.put(list + 1, y, '│', LINE));
                let (x, w) = (list + 4, w - list - 5);
                if story.step() == Step::Gear {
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
                clock(c, 1, below + 1, story, ascii);
                Self::say(c, Area::new(30, below + 1, w - 31, 2), story);
                tally(c, 30, below + 4, story);
                route(c, Area::new(1, below + 5, w - 2, h - 5), story);
            }
        }
        if wall > 0 {
            self.wall(c, w + 1, wall, story);
        }
    }
}

impl Look {
    fn say(c: &mut Canvas, area: Area, story: &Story) {
        let Area { x, y, w, h } = area;
        let Some(((what, how), since)) = story.said else {
            c.bold(x, y, "Looking at the game", TEXT);
            return;
        };
        let fresh = 1.0 - (story.now - since) * 2.0;
        let ink = if story.won.is_some() {
            GAME
        } else {
            TEXT.toward(GAME, fresh)
        };
        c.bold(x, y, what, ink);
        c.wrap(x, y + 1, w, h, how, SOFT);
    }

    /// What goes on, beside the game: always in the same words and places, but for the scene of the leg below them.
    fn panel(&mut self, c: &mut Canvas, area: Area, story: &Story, with_route: bool, ascii: bool) {
        let Area { x, y, w, h } = area;
        clock(c, x, y, story, ascii);
        let how = if w < 48 { 4 } else { 3 };
        Self::say(c, Area::new(x, y + 4, w, how), story);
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
        if with_route && story.step() > Step::Keys {
            return route(c, Area { x, y, w, h }, story);
        }
        heading(c, x, y, w, scenes::title(story));
        scenes::draw(c, Area { x, y, w, h }.below(2), story);
    }

    /// NetHack alone, and what goes on in the rows that it leaves. Where it leaves none, that takes the place of its messages,
    /// which come faster than anybody reads.
    pub fn small(&mut self, story: &Story, c: &mut Canvas) {
        self.stage.draw(c, 0, 0, false, story);
        let spare = c.h.saturating_sub(ROWS);
        let y = if spare == 0 { 0 } else { ROWS };
        (0..c.w).for_each(|x| c.put(x, y, ' ', TEXT));
        let at = c.bold(1, y, &format!("{:.1} s", story.won.unwrap_or(story.now)), TEXT);
        // Nobody knows yet what this is.
        let says = if story.now < 4.0 {
            format!("It {}", WHOLE[2])
        } else {
            story.said.map_or(String::new(), |((what, _), _)| what.to_owned())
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
        story.when(goal).or(won)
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
