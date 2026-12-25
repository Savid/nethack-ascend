//! NetHack with its copies over the map, and beside it what goes on: the more of it, the more room there is.

mod pictures;
mod scenes;
mod stage;

use stage::{FRAMED_H, FRAMED_W, Stage};

use nethack::ruleset::Art;

use crate::watch::canvas::{Area, Canvas, Colours, Rgb, Shades, ease};
use crate::watch::ink::{DEAD, FAINT, GAME, GROUND, LINE, LIVE, SOFT, TEXT};
use crate::watch::parts::{count, heading, large, route, wide, window};
use crate::watch::story::{Copy, Fate, ROWS, Story};
use crate::watch::words::{self, ALONE, WHOLE};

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
    /// What is asked for wishes, and since when.
    wishing: (&'static str, f64),
    stage: Stage,
}

/// The time in large digits, three rows high. Of letters none could be made that anybody reads.
fn clock(c: &mut Canvas, x: usize, y: usize, story: &Story, ascii: bool) {
    let seconds = story.time();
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

/// What a picture of the leg shows that goes on.
fn art(story: &Story) -> Option<Art> {
    story.legs().get(story.leg()).map_or(Some(Art::Gods), |leg| leg.art)
}

/// What all of it is, in so many letters.
fn whole(story: &Story, w: usize) -> &'static str {
    let all: &[&str] = if story.hero.rules.copies { &WHOLE } else { &[ALONE] };
    all.iter().find(|line| line.len() <= w).unwrap_or(&"")
}

impl super::Theme for Look {
    /// There is a hero to look at, and what it took to read.
    fn stands(&self) -> f64 {
        4.0
    }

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
            c.text(at + 1, 0, whole(story, c.w - at - 2), SOFT);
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
                // The picture has its own place at the right, however fast the way fills the rest.
                let aside = if h >= pictures::LEAST { pictures::WIDE + 2 } else { 0 };
                let (area, picture) = (
                    Area::new(x, below, w - aside, h),
                    Area::new(x + w - aside + 2, below, pictures::WIDE, h),
                );
                if art(story) == Some(Art::Hero) && story.hero.rules.copies {
                    // The way is a flat line yet.
                    let text = "every try, the newest first: ★ is the copy that the game went on as";
                    let short = "every try, the newest first";
                    heading(c, area.x, below, area.w, if area.w > text.len() { text } else { short });
                    pictures::tries(c, area.below(1), story);
                    if aside > 0 {
                        pictures::wishing(c, picture, story, &mut self.wishing);
                    }
                } else {
                    route(c, area, story);
                    if aside > 0 {
                        pictures::prizes(c, picture, story);
                    }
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
        let fresh = 1.0 - ease((story.now - since) / 0.8);
        let ink = if story.won.is_some() {
            GAME
        } else {
            TEXT.toward(GAME, fresh)
        };
        // Where nothing is tried, the leg itself is all there is to say.
        let (what, how) = match story.legs().get(story.leg()) {
            Some(leg) if how.is_empty() => (leg.name, what),
            // From the second leg on what is tried changes faster than a sentence is read.
            Some(leg) if story.leg() > 0 && (what, how) != words::RESTORED => (what, leg.says),
            _ => (what, how),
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
        if let Some(won) = story.won.filter(|_| h > 11) {
            /// What the time takes beside it.
            const TIME: usize = 24;
            let since = story.now - won;
            let word = wide("WON", 1);
            if w >= TIME + word {
                let shades = Shades {
                    colours: Colours::All,
                    unicode: !ascii,
                };
                let middle = x + w - word / 2 - 1;
                large(c, shades, (middle, area.y), 1, "WON", GAME, ease(since / 0.5));
            }
            return pictures::winner(c, Area { x, y, w, h }, story, since);
        }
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
        if with_route && !matches!(art(story), None | Some(Art::Hero | Art::Relics)) {
            return route(c, Area { x, y, w, h }, story);
        }
        heading(c, x, y, w, &scenes::title(story));
        scenes::draw(c, Area { x, y, w, h }.below(2), story);
    }

    /// NetHack alone, and what goes on in the rows that it leaves. Where it leaves none, that takes the place of its messages,
    /// which come faster than anybody reads.
    pub fn small(&mut self, story: &Story, c: &mut Canvas) {
        self.stage.draw(c, 0, 0, false, story);
        let spare = c.h.saturating_sub(ROWS);
        let y = if spare == 0 { 0 } else { ROWS };
        (0..c.w).for_each(|x| c.put(x, y, ' ', TEXT));
        let at = c.bold(1, y, &format!("{:.1} s", story.time()), TEXT);
        if let Some((_, why)) = &story.lost {
            c.bold(at + 2, y, story.fell.as_ref().unwrap_or(why), DEAD);
            return;
        }
        // Nobody knows yet what this is.
        let says = if story.now < 4.0 {
            words::telling(story).0.to_owned()
        } else {
            story.said.map_or(String::new(), |((what, _), _)| what.to_owned())
        };
        // Which leg that is, in its two or three words.
        let leg = story.legs().get(story.leg()).filter(|_| spare < 2 && story.now >= 4.0);
        let at = leg.map_or(at, |leg| c.text(at + 2, y, leg.name, SOFT));
        let at = c.bold(at + 2, y, &says, GAME);
        if spare > 1 {
            tally(c, 1, y + 1, story);
        } else if story.hero.rules.copies {
            let text = match story.won {
                Some(_) => format!("{} copies made", count(story.made)),
                None => format!("● {:>3} copies playing", story.busy),
            };
            let x = c.w.saturating_sub(1 + text.chars().count());
            if x > at + 1 {
                c.text(x, y, &text, LIVE);
            }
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
            window(c, area, story, copy, i + 1, 9.0);
        }
    }
}

/// How many copies play, died and were kept.
fn tally(c: &mut Canvas, x: usize, y: usize, story: &Story) {
    if !story.hero.rules.copies {
        return;
    }
    // This one goes up and down, and is to shove nothing.
    let playing = format!("{:>3}", if story.won.is_some() { 0 } else { story.busy });
    let all = [
        ('●', LIVE, playing, "playing"),
        ('✕', DEAD, count(story.died), "died"),
        ('★', GAME, count(story.kept), "kept"),
        (' ', SOFT, count(story.made), "made"),
    ];
    let wide =
        |(sign, _, n, what): &(char, Rgb, String, &str)| 2 * usize::from(*sign != ' ') + n.len() + 1 + what.len();
    // They stand closer where they would not fit, and what still has no room is left out.
    let gap = if x + all.iter().map(wide).sum::<usize>() + 2 * 3 <= c.w {
        2
    } else {
        1
    };
    let mut at = x;
    for one in &all {
        if at + wide(one) > c.w {
            break;
        }
        let (sign, ink, n, what) = one;
        if *sign != ' ' {
            c.put(at, y, *sign, *ink);
            at += 2;
        }
        at = c.bold(at, y, n, TEXT);
        at = c.text(at + 1, y, what, SOFT) + gap;
    }
}

/// All that is reached on the way, and when: the steps of each leg, or its name where it has none.
fn stages(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let legs = story.legs().iter().enumerate();
    let all: Vec<(String, Option<f64>)> = legs
        .flat_map(|(i, leg)| {
            let own = leg.steps.is_empty().then(|| {
                let (first, rest) = leg.name.split_at(1);
                (first.to_owned() + &rest.to_lowercase(), story.ended(i))
            });
            let steps = leg.steps.iter();
            let steps = steps.map(|(goal, name)| ((*name).to_owned(), story.reached(*goal).or(story.won)));
            steps.chain(own)
        })
        .collect();
    let next = all.iter().position(|(_, when)| when.is_none()).unwrap_or(all.len());
    // With little room those round the next one.
    let from = (next + 2).saturating_sub(h).min(all.len().saturating_sub(h));
    let last = all.iter().filter_map(|(_, when)| *when).fold(0.0, f64::max);
    for (i, (name, when)) in all.iter().enumerate().skip(from).take(h) {
        let y = y + i - from;
        let (sign, ink, name_ink, time) = match when {
            Some(at) => {
                let new = 1.0 - ease((story.now - at) / 1.5);
                let ink = |ink: Rgb, dim: f64| ink.toward(GROUND, dim).toward(Rgb(255, 255, 255), new);
                ('✓', ink(GAME, 0.25), ink(TEXT, 0.2), Some((story.clock(*at), SOFT)))
            }
            None if i == next => (
                '▶',
                LIVE,
                TEXT,
                Some((story.clock(story.now) - story.clock(last), LIVE)),
            ),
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
