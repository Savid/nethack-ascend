//! What themes may share: the live map with its copies, a copy's own small screen, and the way down and back up.

use super::canvas::{Area, Canvas, Dots, Rgb};
use super::ink::{DEAD, FAINT, GAME, GRASS, GROUND, INKS, LINE, LIVE, SKY, SOFT, TEXT, sign};
use super::story::{COLS, Copy, Fate, Screen, Set, Story, Trail};
use super::words::{level, place};

/// How deep the dungeon is drawn, and how high the planes over it.
const DEEPEST: f64 = 51.0;
const HIGHEST: f64 = -4.0;

pub fn count(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", n / 1000, n % 1000)
    }
}

/// A heading in a line across.
pub fn heading(c: &mut Canvas, x: usize, y: usize, w: usize, text: &str) {
    (x..x + w).for_each(|x| c.put(x, y, '─', LINE));
    c.text(x + 1, y, &format!(" {text} "), SOFT);
}

/// How many copies of a set have left the game's level.
pub fn gone(set: &Set) -> usize {
    set.copies.iter().filter(|k| !k.stayed).count()
}

/// NetHack's own screen, and over its map every copy that is still on this very level. One that came to another level is left
/// out, even where that is as deep: it has a map of its own.
pub fn real(c: &mut Canvas, x: usize, y: usize, story: &Story) {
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
    if let Some(t) = story.when("amulet") {
        let depth = story.trail.iter().rev().find(|(at, _)| *at <= t).map_or(1, |(_, d)| *d);
        let (at, row) = cell(t, depth);
        let text = "the Amulet ";
        if at > left + text.len() {
            c.text(at - text.len(), row, text, GAME.toward(GROUND, 0.2));
        }
    }
    let (x, y) = cell(now, story.game.depth);
    c.put(x, y, '★', GAME);
}
