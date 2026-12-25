//! The themes: how a win may look.
//!
//! A theme is a file here and its name in the list below, and to take one away both go. It draws what the [`Story`] says and nothing
//! else: it has no clock, no dice and no terminal of its own. All that holds for each of them is kept outside it, by `watch`, and what
//! no type can hold is tried by the tests beside this, of every theme in the list. `docs/themes.md` says how to try one.

#[cfg(test)]
mod tests;

use rand::seq::IndexedRandom;

use super::canvas::{Canvas, Shades};
use super::story::{COLS, ROWS, Story};
use super::{card, ink, moments};

pub trait Theme: Send {
    /// Draws how the story stands on an empty canvas, never smaller than 80 by 24. A theme may keep what it drew before, but a window
    /// may have another size each time, and any time may lie between two pictures.
    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas);

    /// How many seconds the picture of a win stands, over which it is still drawn. Any key ends it.
    fn stands(&self) -> f64 {
        2.5
    }

    /// Draws how it ended where it was not won, for as long as `lost` is told in the story: the hero died, or the time was up.
    fn lost(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        moments::lost(c, story, shades);
    }

    /// What stays in the terminal after a win, no larger than so many columns and rows.
    fn leaves(&mut self, story: &Story, _: Shades, _w: usize, h: usize) -> Canvas {
        card::won(story, h)
    }
}

pub struct Named {
    pub name: &'static str,
    /// What it is like, for who chooses.
    pub says: &'static str,
    new: fn() -> Box<dyn Theme>,
}

/// Each file here has a `Look`, which is the theme, and `SAYS`.
macro_rules! themes {
    ($($name:ident,)*) => {
        $(mod $name;)*
        pub static ALL: &[Named] = &[$(Named {
            name: stringify!($name),
            says: $name::SAYS,
            new: || Box::new($name::Look::default()),
        }),*];
    };
}

themes! {
    swarm,
    five,
    trip,
    word,
    drop,
    river,
    bloom,
}

/// The theme of that name, or for `random` any of them.
pub fn named(name: &str) -> Option<&'static Named> {
    let name = match name {
        RANDOM => return ALL.choose(&mut rand::rng()),
        // What `swarm` was called at first.
        "classic" => "swarm",
        name => name,
    };
    ALL.iter().find(|theme| theme.name == name)
}

/// The first of the list, for who names none.
pub fn default() -> &'static Named {
    &ALL[0]
}

pub const RANDOM: &str = "random";

/// Draws a story by a theme, which may give way to the next one at any time. A window that somebody made smaller than NetHack's own is the
/// same in all of them.
pub struct Painter {
    name: &'static str,
    theme: Box<dyn Theme>,
    small: swarm::Look,
    pub shades: Shades,
    /// The last picture before this theme took over, and when it did.
    before: Option<(Canvas, f64)>,
    /// How many times faster a slow game is shown than at first, and since when.
    speed: (u32, f64),
}

impl Painter {
    pub fn new(theme: &Named, shades: Shades) -> Painter {
        Painter {
            name: theme.name,
            theme: (theme.new)(),
            small: swarm::Look::default(),
            shades,
            before: None,
            speed: (1, 0.0),
        }
    }

    /// Goes on with the next theme of the list, from the picture that is shown.
    pub fn next(&mut self, shown: Canvas, now: f64) {
        let at = ALL.iter().position(|theme| theme.name == self.name);
        let next = &ALL[at.map_or(0, |at| (at + 1) % ALL.len())];
        (self.name, self.theme, self.before) = (next.name, (next.new)(), Some((shown, now)));
    }

    /// Goes over from the picture that is shown to one that is another altogether.
    pub fn fades(&mut self, shown: Canvas, now: f64) {
        self.before = Some((shown, now));
    }

    /// Says that a slow game is shown so many times faster.
    pub fn faster(&mut self, times: u32, now: f64) {
        self.speed = (times, now);
    }

    pub fn draw(&mut self, story: &Story, w: usize, h: usize) -> Canvas {
        let mut canvas = Canvas::new(w, h, ink::TEXT, ink::GROUND);
        if fits(w, h) && story.lost.is_some() {
            self.theme.lost(story, self.shades, &mut canvas);
        } else if fits(w, h) {
            self.theme.draw(story, self.shades, &mut canvas);
        } else {
            self.small.small(story, &mut canvas);
        }
        if let Some((before, since)) = &self.before {
            const TAKES: f64 = 0.45;
            canvas.after(before, (story.now - since) / TAKES);
        }
        canvas
    }

    /// Says for a while which theme this is, and the key for the next. That a game is shown slowly, and the key to show it faster, stands
    /// there for as long as it is.
    pub fn hint(&self, story: &Story, c: &mut Canvas) {
        const STANDS: f64 = 3.0;
        let slow = !story.hero.rules.copies && story.over().is_none();
        let since = self.before.as_ref().map_or(0.0, |(_, since)| *since).max(self.speed.1);
        let begins = story.now - since <= STANDS;
        if !(begins || slow) || !fits(c.w, c.h) {
            return;
        }
        let (mut name, mut keys) = (String::new(), String::new());
        if begins {
            // In a small window it is over what the theme has there.
            (name, keys) = if c.w < 120 {
                (" Enter: ".to_owned(), "next look ".to_owned())
            } else {
                (format!(" {} ", self.name), "Enter: next theme ".to_owned())
            };
        }
        if slow {
            keys += &match self.speed.0 {
                1 => " slowed, Space: faster ".to_owned(),
                times => format!(" {times}x, Space: faster "),
            };
        }
        if begins && self.before.is_none() {
            // Which ascend this is stands there as it begins.
            keys += &format!(" ascend {} ", env!("CARGO_PKG_VERSION"));
        }
        let x = c.w - 1 - name.len() - keys.len();
        let at = c.bold(x, c.h - 1, &name, ink::TEXT);
        c.text(at, c.h - 1, &keys, ink::SOFT);
        (x..c.w - 1).for_each(|x| c.at(x, c.h - 1).into_iter().for_each(|cell| cell.ground = ink::LINE));
    }

    pub fn stands(&self) -> f64 {
        self.theme.stands()
    }

    /// What stays in a terminal of that size, with room for the lines that follow it.
    pub fn leaves(&mut self, story: &Story, w: usize, h: usize) -> Canvas {
        const FOLLOW: usize = 3;
        if fits(w, h) {
            self.theme.leaves(story, self.shades, w, h - FOLLOW)
        } else {
            card::won(story, ROWS - FOLLOW)
        }
    }
}

fn fits(w: usize, h: usize) -> bool {
    w >= COLS && h >= ROWS
}
