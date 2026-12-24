//! The large screen: the real game with its copies over the same map or, while they are elsewhere, the copies themselves.

use super::canvas::{Area, Canvas, Rgb};
use super::ink::{DEAD, FAINT, GAME, GROUND, INKS, LINE, LIVE, SOFT, TEXT, sign};
use super::story::{COLS, Copy, Fate, ROWS, Screen, Set, Story, Who};
use super::words::{level, place};

pub const FRAMED_W: usize = COLS + 2;
pub const FRAMED_H: usize = ROWS + 2;

/// How the copies are shown while the game waits for them on levels it is not on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Cut {
    /// The real screen stays.
    Never,
    /// To the one that is furthest.
    One,
    #[default]
    Several,
}

#[derive(Default)]
pub struct Stage {
    pub cut: Cut,
    /// The copies on screen, and since when each is.
    cast: Vec<(Who, f64)>,
}

impl Stage {
    pub fn draw(&mut self, c: &mut Canvas, x: usize, y: usize, framed: bool, story: &Story) {
        let away = story
            .focus()
            .filter(|s| s.ended.is_none_or(|t| story.now - t < 1.0))
            .filter(|s| story.waits() && self.cut != Cut::Never && gone(s) > 0);
        let inner = if framed { (x + 1, y + 1) } else { (x, y) };
        let Some(set) = away else {
            self.cast.clear();
            if framed {
                real_frame(c, x, y, story);
            }
            return real(c, inner.0, inner.1, story);
        };
        self.casting(set, story);
        if framed {
            let pulse = 0.25 + 0.25 * (story.now * 4.0).sin();
            c.frame(x, y, FRAMED_W, FRAMED_H, LIVE.toward(GROUND, pulse));
            c.bold(x + 2, y, " ● COPIES AT PLAY ", LIVE);
            let text = format!(" ★ your game waits on {} ", level(story.game.depth));
            c.text(x + FRAMED_W - 2 - text.chars().count(), y, &text, GAME);
        }
        match self.cut {
            Cut::One => self.one(c, inner, set, framed),
            _ => self.several(c, inner, set, story),
        }
    }

    /// Who is on screen: those that play, the furthest first. One that ended stays for a moment, for its end to be seen.
    fn casting(&mut self, set: &Set, story: &Story) {
        const LEAVES: f64 = 1.1;
        let places = if self.cut == Cut::One { 1 } else { 6 };
        let copy = |who: &Who| set.copies.get(who.1).filter(|_| who.0 == set.id);
        self.cast
            .retain(|(who, _)| copy(who).is_some_and(|k| k.fate == Fate::Playing || story.now - k.since < LEAVES));
        let mut waiting: Vec<usize> = (0..set.copies.len())
            .filter(|i| set.copies[*i].fate == Fate::Playing)
            .collect();
        waiting.retain(|i| !self.cast.iter().any(|(who, _)| who.1 == *i));
        waiting.sort_by_key(|i| (set.copies[*i].stand.depth, *i));
        for i in waiting.into_iter().take(places - self.cast.len().min(places)) {
            self.cast.push(((set.id, i), story.now));
        }
    }

    fn one(&self, c: &mut Canvas, (x, y): (usize, usize), set: &Set, framed: bool) {
        let Some(((_, i), _)) = self.cast.first() else { return };
        let copy = &set.copies[*i];
        if let Some(screen) = &copy.screen {
            whole(c, x, y, screen, |ink| {
                if copy.fate == Fate::Died {
                    ink.toward(DEAD, 0.6)
                } else {
                    ink
                }
            });
        }
        if let Some((col, row)) = copy.stand.at {
            c.bold(x + usize::from(col), y + usize::from(row), "@", LIVE);
            c.at(x + usize::from(col), y + usize::from(row))
                .into_iter()
                .for_each(|k| k.filled = true);
        }
        let title = format!(
            " copy {} of {}, on {} ",
            i + 1,
            set.copies.len(),
            level(copy.stand.depth)
        );
        if framed {
            c.bold(x + 1, y + ROWS, &title, LIVE);
        }
        if copy.fate == Fate::Died {
            c.bold(x + 30, y + 10, &format!(" ✕ killed by {} ", copy.cause), DEAD);
        }
    }

    fn several(&self, c: &mut Canvas, (x, y): (usize, usize), set: &Set, story: &Story) {
        const ACROSS: usize = 3;
        const W: usize = 26;
        const H: usize = 11;
        let playing = set.count(Fate::Playing);
        let line = format!(
            "{} of {} copies play now, {} have died, {} still to go",
            playing,
            set.copies.len(),
            set.count(Fate::Died),
            set.count(Fate::Waiting)
        );
        c.text(x + 1, y, &line, SOFT);
        c.text(x + 1, y + 1, "The game goes on as the first that makes it.", FAINT);
        for (place, ((_, i), since)) in self.cast.iter().enumerate() {
            let copy = &set.copies[*i];
            let (x, y) = (x + 1 + place % ACROSS * W, y + 2 + place / ACROSS * H);
            window(c, Area::new(x, y, W, H), copy, *i + 1, story.now - since);
        }
    }
}

/// How many copies of a set have left the game's level.
fn gone(set: &Set) -> usize {
    set.copies.iter().filter(|k| !k.stayed).count()
}

fn real_frame(c: &mut Canvas, x: usize, y: usize, story: &Story) {
    let flash = (story.now - story.way.1) * 2.5;
    c.frame(
        x,
        y,
        FRAMED_W,
        FRAMED_H,
        GAME.toward(LINE, if story.kept > 0 { flash } else { 1.0 }),
    );
    c.bold(x + 2, y, " ★ YOUR GAME ", GAME);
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
}

/// NetHack's own screen, and over its map every copy that is still on this very level. One that came to another level is left
/// out, even where that is as deep: it has a map of its own.
fn real(c: &mut Canvas, x: usize, y: usize, story: &Story) {
    let Some(screen) = &story.screen else { return };
    let dim = if story.waits() { 0.3 } else { 0.0 };
    whole(c, x, y, screen, |ink| ink.toward(GROUND, dim));
    for (i, trace) in story.crowd.iter().enumerate().filter(|(_, t)| t.steps > 0) {
        // It fades once the crowd is gone, and the more came by, the brighter it is.
        let fresh = (1.0 - (story.now - trace.last) / 2.5).clamp(0.0, 1.0);
        let heat = (f64::from(trace.steps).ln_1p() / 4.0).min(1.0) * fresh;
        let bloody = (1.0 - (story.now - trace.died) / 2.0).clamp(0.0, 1.0) * f64::from(u8::from(trace.died > 0.0));
        let Some(cell) = c.at(x + i % COLS, y + i / COLS) else {
            continue;
        };
        if heat > 0.02 && !cell.filled {
            if cell.ch == ' ' {
                (cell.ch, cell.ink) = ('·', LIVE.toward(GROUND, 1.0 - heat));
            }
            cell.ink = cell.ink.toward(LIVE, heat * 0.6);
            cell.ground = GROUND.toward(LIVE, heat * 0.45);
        }
        if bloody > 0.0 {
            (cell.ch, cell.ink, cell.ground) = ('✕', GROUND.toward(DEAD, bloody), GROUND.toward(DEAD, bloody * 0.3));
        }
    }
    let lit = (1.0 - (story.now - story.way.1) / 1.2).clamp(0.0, 1.0);
    for (col, row) in &story.way.0 {
        if let Some(cell) = c.at(x + usize::from(*col), y + usize::from(*row)).filter(|_| lit > 0.0) {
            cell.ch = if cell.ch == ' ' { '·' } else { cell.ch };
            (cell.ink, cell.ground) = (cell.ink.toward(GAME, lit), cell.ground.toward(GAME, lit * 0.45));
        }
    }
    let open = story
        .sets
        .iter()
        .filter(|s| !s.aside && s.ended.is_none_or(|t| story.now - t < 0.25));
    let here = open
        .flat_map(|s| &s.copies)
        .filter(|k| k.stayed && k.stand.level == story.game.level);
    for copy in here {
        let ink = match copy.fate {
            Fate::Playing => LIVE.toward(TEXT, 0.35),
            Fate::Back => LIVE.toward(GROUND, 0.4),
            Fate::Kept => GAME,
            Fate::Died | Fate::Waiting | Fate::Dropped => continue,
        };
        if let Some(cell) = copy
            .stand
            .at
            .and_then(|(col, row)| c.at(x + usize::from(col), y + usize::from(row)))
        {
            (cell.ch, cell.ink, cell.bold) = ('@', ink, copy.fate != Fate::Back);
        }
    }
    if let Some((col, row)) = story.game.at {
        let (col, row) = (usize::from(col), usize::from(row));
        if screen[row][col].ch == '@' {
            c.bold(x + col, y + row, "@", GAME);
            c.at(x + col, y + row).into_iter().for_each(|cell| cell.filled = true);
        }
    }
}

fn whole(c: &mut Canvas, x: usize, y: usize, screen: &Screen, shade: impl Fn(Rgb) -> Rgb) {
    for (row, glyphs) in screen.iter().enumerate() {
        for (col, glyph) in glyphs.iter().enumerate() {
            c.put(x + col, y + row, glyph.ch, shade(INKS[usize::from(glyph.ink.min(16))]));
            if glyph.reversed {
                c.at(x + col, y + row).into_iter().for_each(|cell| cell.filled = true);
            }
        }
    }
}

/// A copy's own screen, as much of its map as fits round its hero.
pub fn window(c: &mut Canvas, area: Area, copy: &Copy, number: usize, age: f64) {
    let Area { x, y, w, h } = area;
    let (_, ink) = sign(copy.fate);
    let ink = if matches!(copy.fate, Fate::Waiting | Fate::Dropped) {
        LINE
    } else {
        ink
    };
    c.frame(x, y, w, h, ink.toward(TEXT, 0.8 - age * 2.0));
    let dim = if matches!(copy.fate, Fate::Playing | Fate::Kept) {
        0.0
    } else {
        0.55
    };
    let (mid_x, mid_y) = ((w - 2) / 2, (h - 2) / 2);
    if let (Some(screen), Some((hero_x, hero_y))) = (&copy.screen, copy.stand.at) {
        // Near an edge of the map the hero leaves the middle, for the window to show map.
        let from_x = usize::from(hero_x).saturating_sub(mid_x).min(COLS - (w - 2));
        let from_y = usize::from(hero_y).saturating_sub(mid_y).clamp(1, 22 - (h - 2));
        for (row, col) in (0..h - 2).flat_map(|row| (0..w - 2).map(move |col| (row, col))) {
            let glyph = screen[from_y + row][from_x + col];
            let own = INKS[usize::from(glyph.ink.min(16))].toward(GROUND, dim);
            c.put(
                x + 1 + col,
                y + 1 + row,
                glyph.ch,
                if copy.fate == Fate::Died {
                    own.toward(DEAD, 0.4)
                } else {
                    own
                },
            );
        }
        let at = (
            x + 1 + usize::from(hero_x) - from_x,
            y + 1 + usize::from(hero_y) - from_y,
        );
        c.bold(at.0, at.1, "@", if copy.fate == Fate::Died { DEAD } else { LIVE });
        c.at(at.0, at.1).into_iter().for_each(|cell| cell.filled = true);
    }
    // As much as fits between the corners.
    let (level, place) = (level(copy.stand.depth), place(copy.stand.depth));
    let titles = [
        format!(" copy {number}: {} ", level.trim_start_matches("the ")),
        format!(" copy {number}: {place} "),
        format!(" {place} "),
    ];
    let title = titles.iter().find(|title| title.chars().count() <= w - 2);
    c.text(x + 1, y, title.map_or("", String::as_str), ink);
    match copy.fate {
        Fate::Died => {
            let cause: String = if copy.cause.is_empty() || w < 20 {
                "died".to_owned()
            } else {
                copy.cause.clone()
            };
            let cause: String = cause.chars().take(w - 6).collect();
            c.bold(x + 1, y + h - 1, &format!(" ✕ {cause} "), DEAD);
        }
        Fate::Kept => drop(c.bold(x + 1, y + h - 1, " ★ kept ", GAME)),
        Fate::Playing if copy.stand.hp_max > 0 => {
            // Its health.
            let full = (copy.stand.hp.max(0) as usize * (w - 4)).div_ceil(copy.stand.hp_max as usize);
            (0..w - 4).for_each(|i| c.put(x + 2 + i, y + h - 1, if i < full { '━' } else { ' ' }, ink));
        }
        _ => {}
    }
}
