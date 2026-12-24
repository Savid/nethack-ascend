//! The large screen: the real game with its copies over the same map or, while they are elsewhere, the copies themselves.

use crate::watch::canvas::{Area, Canvas, ease};
use crate::watch::ink::{DEAD, FAINT, GAME, GROUND, LINE, LIVE, SOFT, TEXT};
use crate::watch::parts::{gone, real, window};
use crate::watch::story::{COLS, Fate, ROWS, Set, Story, Who};

pub const FRAMED_W: usize = COLS + 2;
pub const FRAMED_H: usize = ROWS + 2;

#[derive(Default)]
pub struct Stage {
    /// The copies on screen, and since when each is.
    cast: Vec<(Who, f64)>,
    /// What it showed last, and whether that was the copies.
    last: Option<(Canvas, bool)>,
    /// What it showed before it went over to the copies or back, and when it did.
    before: Option<(Canvas, f64)>,
}

/// How the screens of the copies stand: where they begin, how many in how many rows, and how large each is.
struct Tiles {
    left: usize,
    across: usize,
    down: usize,
    w: usize,
    h: usize,
}

impl Tiles {
    fn places(&self) -> usize {
        self.across * self.down
    }
}

/// Of many copies twelve are seen, and of few the more of each.
fn tiles(set: &Set) -> Tiles {
    if set.copies.len() > 6 {
        Tiles {
            left: 0,
            across: 4,
            down: 3,
            w: 20,
            h: 7,
        }
    } else {
        Tiles {
            left: 1,
            across: 3,
            down: 2,
            w: 26,
            h: 11,
        }
    }
}

impl Stage {
    /// The game, or the copies that it waits for. One goes over into the other.
    pub fn draw(&mut self, c: &mut Canvas, x: usize, y: usize, framed: bool, story: &Story) {
        const TAKES: f64 = 0.35;
        let (w, h) = if framed { (FRAMED_W, FRAMED_H) } else { (COLS, ROWS) };
        let mut own = Canvas::new(w, h, TEXT, GROUND);
        self.show(&mut own, framed, story);
        let copies = !self.cast.is_empty();
        if let Some((last, _)) = self.last.take_if(|(_, were)| *were != copies) {
            self.before = Some((last, story.now));
        }
        self.last = Some((own.clone(), copies));
        self.before.take_if(|(_, since)| story.now - *since > TAKES);
        if let Some((before, since)) = &self.before {
            own.after(before, (story.now - since) / TAKES);
        }
        c.lay(x, y, &own, Area::new(0, 0, w, h));
    }

    fn show(&mut self, c: &mut Canvas, framed: bool, story: &Story) {
        let (x, y) = (0, 0);
        let away = story
            .focus()
            .filter(|s| s.ended.is_none_or(|t| story.now - t < 1.0))
            .filter(|s| story.waits() && gone(s) > 0);
        let inner = if framed { (x + 1, y + 1) } else { (x, y) };
        let Some(set) = away else {
            self.cast.clear();
            if framed {
                real_frame(c, x, y, story);
            }
            return real(c, inner.0, inner.1, story, 0.0);
        };
        self.casting(set, story);
        if framed {
            let pulse = 0.25 + 0.25 * (story.now * 4.0).sin();
            c.frame(x, y, FRAMED_W, FRAMED_H, LIVE.toward(GROUND, pulse));
            c.bold(x + 2, y, " ● COPIES AT PLAY ", LIVE);
            let place = story.place(story.game.depth, story.game.level).full;
            let text = format!(" ★ your game waits on {place} ");
            c.text(x + FRAMED_W - 2 - text.chars().count(), y, &text, GAME);
        }
        self.several(c, inner, set, story);
    }

    /// Who is on screen: those that play, the furthest first. One that ended stays for a moment, for its end to be seen.
    fn casting(&mut self, set: &Set, story: &Story) {
        const LEAVES: f64 = 1.1;
        let places = tiles(set).places();
        let copy = |who: &Who| set.copies.get(who.1).filter(|_| who.0 == set.id);
        self.cast
            .retain(|(who, _)| copy(who).is_some_and(|k| k.fate == Fate::Playing || story.now - k.since < LEAVES));
        let mut waiting: Vec<usize> = (0..set.copies.len())
            .filter(|i| set.copies[*i].fate == Fate::Playing)
            .collect();
        waiting.retain(|i| !self.cast.iter().any(|(who, _)| who.1 == *i));
        waiting.sort_by_key(|i| (set.copies[*i].stand.depth, *i));
        for i in waiting.into_iter().take(places.saturating_sub(self.cast.len())) {
            self.cast.push(((set.id, i), story.now));
        }
    }

    fn several(&self, c: &mut Canvas, (x, y): (usize, usize), set: &Set, story: &Story) {
        let tiles = tiles(set);
        let line = format!(
            "{} of {} copies play now, {} have died, {} still to go",
            set.count(Fate::Playing),
            set.copies.len(),
            set.count(Fate::Died),
            set.count(Fate::Waiting)
        );
        c.text(x + 1, y, &line, SOFT);
        c.text(x + 1, y + 1, "The game goes on as the first that makes it.", FAINT);
        for (place, ((_, i), since)) in self.cast.iter().enumerate() {
            let copy = &set.copies[*i];
            let (x, y) = (
                x + tiles.left + place % tiles.across * tiles.w,
                y + 2 + place / tiles.across * tiles.h,
            );
            window(
                c,
                Area::new(x, y, tiles.w, tiles.h),
                story,
                copy,
                *i + 1,
                story.now - since,
            );
        }
    }
}

fn real_frame(c: &mut Canvas, x: usize, y: usize, story: &Story) {
    // One is kept some times a second: it glows on, and does not flicker.
    let flash = ease((story.now - story.way.1) / 1.2);
    c.frame(
        x,
        y,
        FRAMED_W,
        FRAMED_H,
        GAME.toward(LINE, if story.kept > 0 { flash } else { 1.0 }),
    );
    let at = c.bold(x + 2, y, " ★ YOUR GAME ", GAME);
    let place = story.place(story.game.depth, story.game.level).full;
    c.text(at, y, &format!("{place} "), SOFT);
    let (here, left): (Vec<bool>, Vec<bool>) = story.at_play().partition(|here| *here);
    let (here, left) = (here.len(), left.len());
    if here + left > 0 && story.won.is_none() {
        let copies = if here + left == 1 { "copy" } else { "copies" };
        let told = match (here, left) {
            (_, 0) => format!("{here} {copies} on this map"),
            (0, _) => format!("{left} {copies} elsewhere"),
            _ => format!("{here} {copies} on this map, {left} elsewhere"),
        };
        let text = format!(" ● {told} ");
        c.text(x + FRAMED_W - 2 - text.chars().count(), y, &text, LIVE);
    }
    // What the signs on the map are.
    let y = y + FRAMED_H - 1;
    let mut at = x + 2;
    let signs = [
        ('@', GAME, "the hero"),
        ('@', LIVE, "a copy"),
        ('✕', DEAD, "a copy died"),
    ];
    let there_are = if story.hero.rules.copies { signs.len() } else { 1 };
    for (sign, ink, what) in signs.into_iter().take(there_are) {
        at = c.bold(at, y, &format!(" {sign}"), ink);
        c.at(at - 1, y)
            .into_iter()
            .for_each(|cell| cell.filled = sign == '@' && ink == GAME);
        at = c.text(at, y, &format!(" {what} "), SOFT);
    }
}
