//! What each leg of the run has of its own to show, in the panel beside the game.

use super::canvas::{Area, Canvas, Dots, Rgb};
use super::ink::{DEAD, FAINT, GAME, GRASS, GROUND, LINE, LIVE, SKY, SOFT, TEXT, sign};
use super::story::{COLS, Copy, Fate, Set, Slot, Story};
use super::words::plain;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scene {
    Gear,
    Keys,
    Amulet,
    Climb,
    Gods,
}

impl Scene {
    pub fn of(story: &Story) -> Scene {
        let has = |goal: &str| story.reached.iter().any(|(r, _)| r == goal);
        match () {
            () if has("amulet") && story.game.depth <= 0 => Scene::Gods,
            () if has("amulet") => Scene::Climb,
            () if has("invocation") || has("square") => Scene::Amulet,
            () if has("gear") => Scene::Keys,
            () => Scene::Gear,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Scene::Gear => "1 of 5: gear up by wishing",
            Scene::Keys => "2 of 5: win the three keys",
            Scene::Amulet => "3 of 5: take the Amulet from its temple",
            Scene::Climb => "4 of 5: carry it up, out of the dungeon",
            Scene::Gods => "5 of 5: bring it to the gods",
        }
    }

    pub fn draw(self, c: &mut Canvas, area: Area, story: &Story) {
        match self {
            Scene::Gear => gear(c, area, story),
            Scene::Keys | Scene::Amulet => keys(c, area, story),
            Scene::Climb => race(c, area, story),
            Scene::Gods => gods(c, area, story),
        }
    }
}

fn cut(text: &str, w: usize) -> String {
    if text.chars().count() <= w {
        return text.to_owned();
    }
    text.chars().take(w - 1).chain(['…']).collect()
}

/// The hero in dots, each a letter for what covers it.
const HERO: [&str; 16] = [
    "    HHHH    ",
    "   HHHHHH   ",
    "   HffffH  w",
    "    ffff   w",
    "     NN    w",
    "  CCBNNBCC w",
    " CCBBBBBBCCw",
    " CCBBBBBBCCw",
    "SSSSBBBBCGGw",
    "SSSSBBBB GGG",
    "SSSSBBBBC  w",
    "SSSSllllCC  ",
    " SSCl  lCC  ",
    "  CCl  lCC  ",
    "   OO  OO   ",
    "  OOO  OOO  ",
];

/// The hero with what is worn lit up, a list of it, the wish that is next and all that are still to come.
fn gear(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let worn = |slot: Slot| story.worn.iter().rev().find(|(t, _)| t.slot == slot);
    let shade = |letter: u8| -> Option<Rgb> {
        let (slot, ink) = match letter {
            b' ' => return None,
            b'f' => return Some(Rgb(226, 178, 140)),
            b'l' => return Some(Rgb(74, 82, 108)),
            b'H' => (Slot::Head, Rgb(170, 184, 214)),
            b'N' => (Slot::Neck, GAME),
            b'C' => (Slot::Cloak, Rgb(150, 110, 220)),
            b'B' => (Slot::Body, Rgb(120, 190, 130)),
            b'G' => (Slot::Hands, Rgb(196, 148, 82)),
            b'S' => (Slot::Shield, Rgb(128, 170, 240)),
            b'O' => (Slot::Feet, Rgb(196, 148, 82)),
            _ => (Slot::Weapon, Rgb(240, 244, 255)),
        };
        let bare = Rgb(36, 42, 60);
        Some(worn(slot).map_or(bare, |(_, since)| {
            ink.toward(Rgb(255, 255, 255), 1.0 - (story.now - since) * 1.5)
        }))
    };
    for (row, two) in HERO.chunks(2).enumerate().take(h) {
        for (col, (upper, lower)) in two[0].bytes().zip(two[1].bytes()).enumerate() {
            c.halves(x + col, y + row, shade(upper), shade(lower));
        }
    }
    let slots = [
        (Slot::Head, "head"),
        (Slot::Neck, "neck"),
        (Slot::Cloak, "cloak"),
        (Slot::Body, "body"),
        (Slot::Shield, "shield"),
        (Slot::Hands, "hands"),
        (Slot::Finger, "ring"),
        (Slot::Feet, "feet"),
        (Slot::Weapon, "weapon"),
    ];
    let left = x + 14;
    for (row, (slot, name)) in slots.into_iter().enumerate().take(h) {
        c.text(left, y + row, name, FAINT);
        match worn(slot) {
            Some((thing, since)) => {
                let new = 1.0 - (story.now - since);
                c.text(
                    left + 8,
                    y + row,
                    &cut(&plain(&thing.name), w - 22),
                    TEXT.toward(GAME, new),
                );
            }
            None => drop(c.text(left + 8, y + row, "-", LINE)),
        }
    }
    let (y, h) = (y + 10, h.saturating_sub(10));
    if h < 3 || story.wants.is_empty() {
        return;
    }
    let wanted: Vec<_> = story.wants.iter().filter(|(_, _, wanted)| *wanted > 0).collect();
    let done = wanted.iter().filter(|(_, held, wanted)| held >= wanted).count();
    c.text(x, y, "wishing for", FAINT);
    c.bold(x + 14, y, &cut(&plain(&story.told.0), w - 14), GAME);
    if !story.told.1.is_empty() {
        c.text(x, y + 1, "just got", FAINT);
        c.text(x + 14, y + 1, &cut(&plain(&story.told.1), w - 14), TEXT);
    }
    let end = c.text(x, y + 2, "wish list", FAINT).max(x + 14);
    let mut at = end;
    for (_, held, wanted) in wanted.iter().take(w - 24) {
        let (ch, ink) = match held {
            0 => ('□', LINE.toward(TEXT, 0.2)),
            _ if held < wanted => ('■', LIVE.toward(GROUND, 0.45)),
            _ => ('■', GAME),
        };
        c.put(at, y + 2, ch, ink);
        at += 1;
    }
    c.text(at + 1, y + 2, &format!("{done}/{}", wanted.len()), SOFT);
}

/// The health of each copy of a set as a bar, those that died marked.
fn health(c: &mut Canvas, x: usize, y: usize, w: usize, set: &Set) {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let step = if set.copies.len() * 2 <= w { 2 } else { 1 };
    for (i, copy) in set.copies.iter().take(w).enumerate().map(|(i, copy)| (i * step, copy)) {
        let (mark, ink) = sign(copy.fate);
        let share = |rows: i32| (copy.stand.hp.max(0) * 8 * rows / copy.stand.hp_max.max(1)).min(8 * rows);
        let filled = share(2);
        let shown = !matches!(copy.fate, Fate::Waiting | Fate::Died | Fate::Dropped) && copy.stand.hp_max > 0;
        if !shown {
            c.put(x + i, y + 1, mark, ink);
            continue;
        }
        let ink = if filled <= 4 { DEAD.toward(GAME, 0.5) } else { ink };
        if filled > 8 {
            c.put(x + i, y, BARS[(filled - 9).clamp(0, 7) as usize], ink);
        }
        c.put(x + i, y + 1, BARS[(filled - 1).clamp(0, 7) as usize], ink);
        if copy.fate == Fate::Kept {
            c.put(x + i, y, '★', GAME);
        }
    }
}

const BELL: [&str; 10] = [
    "    oo    ",
    "   oooo   ",
    "  oOOOoo  ",
    "  oOOooo  ",
    "  oOOooo  ",
    " ooOOoooo ",
    " oOOOoooo ",
    "oooooooooo",
    "    dd    ",
    "          ",
];
const CANDLES: [&str; 10] = [
    " r   r   r",
    " y   y   y",
    " W   W   W",
    " W   W   W",
    " o   o   o",
    " oo  o  oo",
    "  oooooooo",
    "    oo    ",
    "    oo    ",
    "  oooooo  ",
];
const BOOK: [&str; 10] = [
    " pppppppp ",
    " pPPPPPPp ",
    " pPyyyyPp ",
    " pPyPPyPp ",
    " pPyyyyPp ",
    " pPPyPPPp ",
    " pPPPPPPp ",
    " pppppppp ",
    " WWWWWWWW ",
    " pppppppp ",
];
const AMULET: [&str; 10] = [
    " oo    oo ",
    "o        o",
    "o        o",
    " o      o ",
    "  oo  oo  ",
    "   oOOo   ",
    "  oOrrOo  ",
    "  oOrrOo  ",
    "   oOOo   ",
    "    oo    ",
];

/// The things that open the way to the Amulet, and then it: who has the next, and how the fight for it goes.
fn keys(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let has = |goal: &str| story.reached.iter().find(|(r, _)| r == goal).map(|(_, t)| *t);
    let all = [
        ("bell", BELL, "the Bell", format!("with {}", story.hero.nemesis)),
        (
            "candelabrum",
            CANDLES,
            "the Candles",
            "with Vlad the Impaler".to_owned(),
        ),
        ("book", BOOK, "the Book", "with the Wizard of Yendor".to_owned()),
        ("amulet", AMULET, "the Amulet", "in a high priest's temple".to_owned()),
    ];
    let next = all.iter().position(|(goal, ..)| has(goal).is_none()).unwrap_or(3);
    let ink = |letter: u8| match letter {
        b'o' => Some(Rgb(214, 158, 62)),
        b'O' => Some(Rgb(255, 214, 120)),
        b'd' => Some(Rgb(150, 104, 44)),
        b'r' => Some(DEAD),
        b'y' => Some(Rgb(255, 224, 110)),
        b'W' => Some(Rgb(232, 232, 224)),
        b'p' => Some(Rgb(112, 74, 168)),
        b'P' => Some(Rgb(76, 48, 122)),
        _ => None,
    };
    for (row, two) in all[next].1.chunks(2).enumerate() {
        for (col, (upper, lower)) in two[0].bytes().zip(two[1].bytes()).enumerate() {
            c.halves(x + 1 + col, y + row, ink(upper), ink(lower));
        }
    }
    let left = x + 14;
    for (row, (goal, _, name, holder)) in all.into_iter().enumerate() {
        let y = y + row;
        match has(goal) {
            Some(t) => {
                c.put(left, y, '✓', GAME);
                c.text(left + 2, y, name, TEXT.toward(GAME, 1.0 - (story.now - t)));
                c.text(left + 15, y, &format!("{t:.1} s"), SOFT);
            }
            None => {
                let (mark, name_ink, ink) = if row == next {
                    ('▶', TEXT, SOFT)
                } else {
                    ('·', FAINT, FAINT)
                };
                c.put(left, y, mark, LIVE.toward(FAINT, f64::from(u8::from(row != next))));
                c.text(left + 2, y, name, name_ink);
                if w >= 45 {
                    c.text(left + 15, y, &cut(&holder, w - 29), ink);
                }
            }
        }
    }
    let Some(set) = story.focus().filter(|_| h > 9) else {
        return;
    };
    c.text(
        x,
        y + 6,
        &format!("health of the {} copies that try", set.copies.len()),
        FAINT,
    );
    health(c, x, y + 7, w, set);
    if h > 11 {
        rows(c, area.below(10), story);
    }
}

/// Every copy on a rope of its own, from the level it was made on to where it is.
fn race(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let Some(set) = story.focus() else { return };
    let from = story.game.depth.max(10);
    let row = |d: i16| (f64::from(d) + 4.0) / f64::from(from + 4) * (4 * h - 1) as f64;
    let line = y + row(1) as usize / 4;
    (x + 8..x + w).for_each(|x| c.put(x, line, '╌', GRASS.toward(GROUND, 0.5)));
    c.text(x, line, "surface", GRASS);
    c.text(x, y, "the gods", SKY.toward(GROUND, 0.25));
    for depth in (10..from - 3).step_by(10) {
        c.text(x, y + row(depth) as usize / 4, &format!("{depth:>7}"), FAINT);
    }
    c.text(x, y + h - 1, &format!("{from:>7}"), GAME);
    let left = x + 9;
    let wide = w - 9;
    let step = (wide / set.copies.len()).clamp(1, 2);
    let mut dots = Dots::new(wide, h);
    let col = |i: usize| i * step;
    for (i, copy) in set.copies.iter().enumerate() {
        let start = copy.trail.first().map_or(from, |(_, d)| *d);
        let ink = match copy.fate {
            Fate::Died => DEAD.toward(GROUND, 0.6),
            Fate::Kept => GAME,
            _ => LIVE.toward(GROUND, 0.55),
        };
        if start != copy.stand.depth {
            let at = (2 * col(i)) as f64;
            dots.line((at, row(start)), (at, row(copy.stand.depth)), ink, 1);
        }
    }
    dots.show(c, left, y);
    for (i, copy) in set.copies.iter().enumerate() {
        let (ch, ink) = sign(copy.fate);
        c.put(left + col(i), y + row(copy.stand.depth) as usize / 4, ch, ink);
    }
}

/// The five worlds over the dungeon, and on each the copies that are there. On the last, which altar they run for.
fn gods(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let Some(set) = story.focus() else { return };
    let line = |c: &mut Canvas, y: usize, name: &str, here: bool, copies: &mut dyn Iterator<Item = &Copy>| {
        c.put(x, y, if here { '★' } else { ' ' }, GAME);
        c.text(x + 2, y, name, if here { TEXT } else { FAINT });
        for (i, copy) in copies.take(w - 16).enumerate() {
            let (ch, ink) = sign(copy.fate);
            c.put(x + 16 + i, y, ch, ink);
        }
    };
    let worlds = [(-4, "the gods"), (-3, "water"), (-2, "fire"), (-1, "air"), (0, "earth")];
    for (row, (depth, name)) in worlds.into_iter().enumerate() {
        let mut there = set.copies.iter().filter(|k| k.stand.depth == depth);
        line(c, y + row, name, story.game.depth == depth, &mut there);
    }
    if story.game.depth == -4 && h > 9 {
        c.text(x, y + 6, "three altars, and one is the right god's", FAINT);
        for (row, name) in ["left altar", "middle altar", "right altar"].into_iter().enumerate() {
            let side = |k: &&Copy| {
                k.fate != Fate::Waiting && k.stand.at.is_some_and(|(col, _)| usize::from(col) * 3 / COLS == row)
            };
            line(c, y + 7 + row, name, false, &mut set.copies.iter().filter(side));
        }
    }
    if h > 12 {
        rows(c, area.below(11), story);
    }
}

/// A row for each set, the newest last, and in it a sign for each copy.
pub fn rows(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let mut row = h;
    for set in story.sets.iter().rev().filter(|s| s.why != "count" && !s.aside) {
        let lines = set.copies.len().div_ceil(w);
        if lines > row {
            break;
        }
        row -= lines;
        let old = if set.ended.is_some() {
            0.15 + 0.5 * (h - row) as f64 / h as f64
        } else {
            0.0
        };
        for (i, copy) in set.copies.iter().enumerate() {
            let (ch, ink) = sign(copy.fate);
            let old = if copy.fate == Fate::Kept { old * 0.4 } else { old };
            c.put(x + i % w, y + row + i / w, ch, ink.toward(GROUND, old));
        }
    }
}
