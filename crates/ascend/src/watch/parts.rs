//! What themes may share: words large and small, the live map with its copies, whole or cut to a window, a copy's own small screen, and the way down and back up.

use std::ops::Range;

use super::canvas::{Area, Canvas, Dots, Rgb, Shades, ease};
use super::ink::{DEAD, FAINT, GAME, GRASS, GROUND, INKS, LINE, LIVE, SKY, SOFT, TEXT, sign};
use super::story::{COLS, Copy, Fate, ROWS, Screen, Set, Story, Trail};
use super::words::Place;

/// How deep the dungeon is drawn, and how high the planes over it.
const DEEPEST: f64 = 51.0;
const HIGHEST: f64 = -4.0;

pub fn count(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{},{:03}", count(n / 1000), n % 1000)
    }
}

/// How much is done, from 0 to 1, of a movement that began at a time and takes so long: fast at first, and gently to its end.
pub fn eased(now: f64, since: f64, takes: f64) -> f64 {
    ease((now - since) / takes)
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
/// out, even where that is as deep: it has a map of its own. NetHack's own colours go `plain` of the way to grey.
pub fn real(c: &mut Canvas, x: usize, y: usize, story: &Story, plain: f64) {
    let Some(screen) = &story.screen else { return };
    let dim = if story.waits() { 0.3 } else { 0.0 };
    whole(c, x, y, screen, |ink| ink.toward(FAINT, plain).toward(GROUND, dim));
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
pub fn window(c: &mut Canvas, area: Area, story: &Story, copy: &Copy, number: usize, age: f64) {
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
            // Water and clouds fill whole worlds, and nobody is to look at them.
            let dim = if copy.stand.depth <= 0 && matches!(glyph.ch, '}' | '#') {
                0.6
            } else {
                dim
            };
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
    let place = story.place(copy.stand.depth, copy.stand.level);
    let titles = [
        format!(" copy {number}: {} ", place.full),
        format!(" {number}: {} ", place.full),
        format!(" copy {number}: {} ", place.short),
        format!(" {} ", place.within(w - 4)),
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
    // It fills as time goes on, and does so in a win of 6 seconds too.
    let across = now.max(8.0) * 1.03;
    let col = |t: f64| t / across * (2 * w - 1) as f64;
    let row = |d: i16| (f64::from(d) - HIGHEST) / (DEEPEST - HIGHEST) * (4 * h - 1) as f64;
    let cell = |t: f64, d: i16| (left + col(t) as usize / 2, y + row(d) as usize / 4);
    let surface = cell(0.0, 1).1;
    (left..left + w).for_each(|x| c.put(x, surface, '╌', GRASS.toward(GROUND, 0.55)));
    for depth in [20, 40] {
        c.text(x, cell(0.0, depth).1, &format!("level {depth}"), FAINT);
    }
    if let Some(at) = story.when("valley") {
        // From here down it is hell.
        let hell = cell(0.0, story.depth(at)).1;
        (left..left + w).for_each(|x| c.put(x, hell, '╌', DEAD.toward(GROUND, 0.65)));
        c.text(x, hell, "Gehennom ", DEAD.toward(GROUND, 0.25));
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
    if let Some(at) = story.when("amulet") {
        let (at, row) = cell(at, story.depth(at));
        let text = "the Amulet ";
        if at > left + text.len() {
            c.text(at - text.len(), row, text, GAME.toward(GROUND, 0.2));
        }
    }
    for (goal, name) in [("bell", "bell "), ("candelabrum", "candelabrum "), ("book", "book ")] {
        let Some(at) = story.when(goal) else { continue };
        let (at, row) = cell(at, story.depth(at));
        c.put(at, row, '◆', TEXT);
        // Its name stands where nothing else does, or nowhere.
        let from = at.saturating_sub(name.len()).max(left);
        let mut free = |row: usize| (from..at).all(|x| c.at(x, row).is_some_and(|cell| matches!(cell.ch, ' ' | '╌')));
        let rows = [row + 1, row.saturating_sub(1)];
        if at >= left + name.len()
            && let Some(row) = rows.into_iter().find(|row| (y..y + h).contains(row) && free(*row))
        {
            c.text(from, row, name, TEXT);
        }
    }
    let (x, y) = cell(now, story.game.depth);
    c.put(x, y, '★', GAME);
}

/// Draws the live game in a window that may be smaller than its map: with its copies or, while it waits for those on other levels, the one
/// of them that came furthest. Then it says what the level of that is called.
pub fn live(c: &mut Canvas, area: Area, story: &Story, plain: f64) -> Option<Place> {
    /// The rows of the map on NetHack's screen, from the second on.
    const MAP: usize = 21;
    // Another map comes out of the dark.
    let light = 0.3 + 0.7 * eased(story.now, story.eye.since, 0.3);
    let story = story.shown();
    let mut screen = Canvas::new(COLS, ROWS, TEXT, GROUND);
    let copy = story.followed();
    if let Some(copy) = copy {
        if let Some(own) = &copy.screen {
            whole(&mut screen, 0, 0, own, |ink| ink.toward(FAINT, plain));
        }
        if let Some((x, y)) = copy.stand.at {
            let (x, y) = (usize::from(x), usize::from(y));
            screen.bold(x, y, "@", LIVE);
            screen.at(x, y).into_iter().for_each(|cell| cell.filled = true);
        }
    } else {
        real(&mut screen, 0, 0, story, plain);
    }
    // Water, lava and clouds fill whole maps, and nobody is to look at them.
    let all = || (1..=MAP).flat_map(|y| (0..COLS).map(move |x| (x, y)));
    let mut is = |x, y, ch| screen.at(x, y).is_some_and(|cell| cell.ch == ch);
    let clouds = all().filter(|(x, y)| is(*x, *y, '#')).count() > 500;
    for (x, y) in all() {
        if let Some(cell) = screen.at(x, y).filter(|k| k.ch == '}' || clouds && k.ch == '#') {
            cell.ink = cell.ink.toward(GROUND, 0.5);
        }
    }
    for (x, y) in all().filter(|_| light < 1.0) {
        if let Some(cell) = screen.at(x, y) {
            (cell.ink, cell.ground) = (GROUND.toward(cell.ink, light), GROUND.toward(cell.ground, light));
        }
    }
    let (w, h) = (area.w.min(COLS), area.h.min(MAP));
    let from = |middle: f64, size: usize| (middle - size as f64 / 2.0).round().max(0.0) as usize;
    let left = from(story.eye.x + 0.5, w).min(COLS - w);
    let top = from(story.eye.y + 0.5, h).clamp(1, MAP + 1 - h);
    let (x, y) = (area.x + (area.w - w) / 2, area.y + (area.h - h) / 2);
    c.lay(x, y, &screen, Area::new(left, top, w, h));
    copy.map(|copy| story.place(copy.stand.depth, copy.stand.level))
}

/// Writes in the middle of the screen.
pub fn middle(c: &mut Canvas, y: usize, text: &str, ink: Rgb, bold: bool) {
    centred(c, c.w / 2, y, text, ink, bold);
}

/// Writes round a column.
pub fn centred(c: &mut Canvas, x: usize, y: usize, text: &str, ink: Rgb, bold: bool) {
    let x = x.saturating_sub(text.chars().count() / 2);
    if bold {
        c.bold(x, y, text, ink);
    } else {
        c.text(x, y, text, ink);
    }
}

/// A text round a column in lines of no more than `w`. It says how many they are.
pub fn paragraph(c: &mut Canvas, x: usize, y: usize, w: usize, text: &str, ink: Rgb) -> usize {
    let (mut line, mut row) = (String::new(), 0);
    for word in text.split(' ') {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > w {
            centred(c, x, y + row, &line, ink, false);
            (line, row) = (String::new(), row + 1);
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    centred(c, x, y + row, &line, ink, false);
    row + 1
}

/// Which of so many legs have room beside each other: all of them or, where no more than `most` have, those round one.
pub fn span(legs: usize, leg: usize, most: usize) -> Range<usize> {
    let most = most.max(1);
    let from = leg.saturating_sub(most / 2).min(legs.saturating_sub(most));
    from..legs.min(from + most)
}

/// Darkens all that is drawn, down to nothing at 0.
pub fn dim(c: &mut Canvas, light: f64) {
    let (w, h) = (c.w, c.h);
    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
        if let Some(cell) = c.at(x, y) {
            (cell.ink, cell.ground) = (GROUND.toward(cell.ink, light), GROUND.toward(cell.ground, light));
            if light <= 0.0 {
                cell.ch = ' ';
            }
        }
    }
}

/// The names of some legs, each round a column: those that are done, the one that goes on and those to come. A bar moves from one to the
/// next. One that has no room beside those nearer to it shows no more than its sign.
pub fn names(c: &mut Canvas, columns: &[(usize, usize)], y: usize, story: &Story) {
    let (now, was) = (story.leg(), story.before());
    let moved = eased(story.now, story.began(), 0.35);
    let label = |leg: usize, x: usize| {
        let name = story.legs()[leg].name;
        let text = if story.ended(leg).is_some() {
            format!("✓ {name}")
        } else {
            name.to_owned()
        };
        let long = text.chars().count();
        // It stays on the screen, with a column on each side for the bar.
        let from = x
            .saturating_sub(long / 2)
            .clamp(1, (c.w - 1).saturating_sub(long).max(1));
        (text, from, from + long)
    };
    let mut nearest: Vec<_> = columns
        .iter()
        .copied()
        .map(|(leg, x)| (leg, x, label(leg, x)))
        .collect();
    nearest.sort_by_key(|(leg, ..)| leg.abs_diff(now));
    let mut taken: Vec<Range<usize>> = Vec::new();
    for (leg, x, (text, from, to)) in &nearest {
        let done = story.ended(*leg).map(|at| eased(story.now, at, 0.35));
        let ink = match done {
            Some(done) => TEXT.toward(GAME.toward(GROUND, 0.2), done),
            None if *leg == now => FAINT.toward(TEXT, moved),
            None => FAINT,
        };
        if taken.iter().any(|t| *from <= t.end + 1 && t.start <= to + 1) {
            let free = !taken.iter().any(|t| (t.start.saturating_sub(1)..=t.end).contains(x));
            if free {
                c.put(*x, y, if done.is_some() { '✓' } else { '·' }, ink);
            }
            continue;
        }
        taken.push(*from..*to);
        if *leg == now {
            c.bold(*from, y, text, ink);
        } else {
            c.text(*from, y, text, ink);
        }
    }
    let ends = |leg: usize| {
        let (.., (_, from, to)) = nearest.iter().find(|(there, ..)| *there == leg)?;
        Some([*from as f64 - 1.0, *to as f64 + 1.0])
    };
    let Some(is) = ends(now) else { return };
    let was = ends(was).unwrap_or(is);
    let [from, to] = [0, 1].map(|end| (was[end] + (is[end] - was[end]) * moved).round().max(0.0) as usize);
    for x in from..to {
        if let Some(cell) = c.at(x, y) {
            (cell.ink, cell.filled) = (TEXT, true);
        }
    }
}

/// How many copies there are and what they do, for a legend. Nothing where the ruleset makes none.
pub fn trying(story: &Story, does: &str) -> String {
    let n = match story.busy {
        _ if !story.hero.rules.copies => return String::new(),
        0 => String::new(),
        n => count(n),
    };
    format!("{n:>3} copies{does}")
}

/// A letter of five rows of dots.
fn letter(ch: char) -> [&'static str; 5] {
    match ch {
        'A' => [".#.", "#.#", "###", "#.#", "#.#"],
        'B' => ["##.", "#.#", "##.", "#.#", "##."],
        'C' => ["###", "#..", "#..", "#..", "###"],
        'D' => ["##.", "#.#", "#.#", "#.#", "##."],
        'E' => ["###", "#..", "##.", "#..", "###"],
        'F' => ["###", "#..", "##.", "#..", "#.."],
        'G' => ["####", "#...", "#.##", "#..#", "####"],
        'H' => ["#.#", "#.#", "###", "#.#", "#.#"],
        'I' => ["#", "#", "#", "#", "#"],
        'K' => ["#.#", "#.#", "##.", "#.#", "#.#"],
        'L' => ["#..", "#..", "#..", "#..", "###"],
        'M' => ["#...#", "##.##", "#.#.#", "#...#", "#...#"],
        'N' => ["#..#", "##.#", "#.##", "#..#", "#..#"],
        'O' | '0' => ["###", "#.#", "#.#", "#.#", "###"],
        'P' => ["###", "#.#", "###", "#..", "#.."],
        'R' => ["##.", "#.#", "##.", "#.#", "#.#"],
        'S' | '5' => ["###", "#..", "###", "..#", "###"],
        'T' => ["###", ".#.", ".#.", ".#.", ".#."],
        'U' => ["#.#", "#.#", "#.#", "#.#", "###"],
        'V' => ["#.#", "#.#", "#.#", "#.#", ".#."],
        'W' => ["#...#", "#...#", "#.#.#", "##.##", "#...#"],
        'Y' => ["#.#", "#.#", ".#.", ".#.", ".#."],
        '1' => ["##.", ".#.", ".#.", ".#.", "###"],
        '2' => ["###", "..#", "###", "#..", "###"],
        '3' => ["###", "..#", "###", "..#", "###"],
        '4' => ["#.#", "#.#", "###", "..#", "..#"],
        '6' => ["###", "#..", "###", "#.#", "###"],
        '7' => ["###", "..#", "..#", "..#", "..#"],
        '8' => ["###", "#.#", "###", "#.#", "###"],
        '9' => ["###", "#.#", "###", "..#", "###"],
        '.' => [".", ".", ".", ".", "#"],
        _ => ["..", "..", "..", "..", ".."],
    }
}

/// How wide `text` is in large letters, of so many cells to a dot.
pub fn wide(text: &str, scale: usize) -> usize {
    let dots: usize = text.chars().map(|ch| letter(ch)[0].len() + 1).sum();
    (dots * scale).saturating_sub(scale)
}

/// How many rows large letters take.
pub fn tall(scale: usize) -> usize {
    (5 * scale).div_ceil(2)
}

/// Writes in large letters round a column, so much of them from the left as `shown` says from 0 to 1. Of no more than letters none could
/// be made that anybody reads: there it stands in their middle as it is.
pub fn large(c: &mut Canvas, shades: Shades, (x, y): (usize, usize), scale: usize, text: &str, ink: Rgb, shown: f64) {
    if !shades.unicode {
        return centred(c, x, y + tall(scale) / 2, text, ink, true);
    }
    let mut left = x.saturating_sub(wide(text, scale) / 2);
    let end = left + (wide(text, scale) as f64 * shown).ceil() as usize;
    for rows in text.chars().map(letter) {
        let dot = |x: usize, y: usize| {
            let on = rows.get(y / scale).is_some_and(|row| row.as_bytes()[x / scale] == b'#');
            on.then_some(ink)
        };
        let w = rows[0].len() * scale;
        for (row, col) in (0..tall(scale)).flat_map(|row| (0..w).map(move |col| (row, col))) {
            if left + col >= end {
                continue;
            }
            c.halves(left + col, y + row, dot(col, 2 * row), dot(col, 2 * row + 1));
        }
        left += w + scale;
    }
}
