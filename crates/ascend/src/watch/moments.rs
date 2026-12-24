//! What themes may show of the great moments: the title at the start, a picture as each of them comes, and the hero when all is over, won or not.

use std::sync::OnceLock;

use super::art::{self, GOLD, Heroes, Piece, STEEL, lettering, lit, put};
use super::canvas::{Canvas, Rgb, Shades, ease};
use super::hud::over;
use super::ink::{DEAD, FAINT, GAME, GROUND, LIVE, SOFT, TEXT};
use super::motion::glide;
use super::parts::{count, large, middle, tall, wide};
use super::story::{Fate, Story};

/// Which pictures a theme shows of the great moments, and where: where nothing goes on.
pub struct Places {
    /// Where the hero is on the screen: what flies comes from there.
    pub heart: (usize, usize),
    pub title: (usize, usize),
    /// How many cells a dot of the title is wide.
    pub across: usize,
    pub moment: (usize, usize),
    pub amulet: &'static Piece,
    pub dive: &'static Piece,
    /// The four worlds: where, and how many beside each other. None, if there is room only for the newest.
    pub worlds: Option<((usize, usize), usize)>,
    /// Where the last of them is, and whether it takes the place of the others.
    pub altar: ((usize, usize), &'static Piece),
    pub instead: bool,
}

/// The title that the first copies make, one letter's part each.
fn title(c: &mut Canvas, story: &Story, places: &Places) {
    const FLIES: f64 = 0.35;
    const STANDS: f64 = 0.8;
    static TITLES: [OnceLock<Piece>; 2] = [const { OnceLock::new() }; 2];
    let across = places.across;
    let piece = TITLES[across - 1].get_or_init(|| lettering("ASCEND", across, GOLD));
    if !story.hero.rules.copies {
        // It comes by itself where nobody makes it.
        let (left, top) = places.title;
        let far = |x: usize| 0.4 * x as f64 / piece.w as f64;
        let shown = |x: usize| glide((story.now - 0.1 - far(x)) * 5.0).min(glide((1.6 + far(x) - story.now) * 4.0));
        return piece.draw(c, left, top, |x, _, ink| lit(ink, shown(x)));
    }
    let mut parts: Vec<usize> = (0..piece.cells.len()).filter(|i| piece.cells[*i].is_some()).collect();
    // In an order of no order, and always the same.
    parts.sort_by_key(|i| (i * 7919) % 1009);
    let last = story.lives.get(parts.len() - 1).map(|life| life.born + FLIES);
    if story.now > 6.0 || last.is_some_and(|t| story.now > t + STANDS + 0.6) {
        return;
    }
    let (left, top) = places.title;
    for (life, i) in story.lives.iter().zip(parts) {
        let Some((ch, ink)) = piece.cells[i] else { continue };
        let (x, y) = (left + i % piece.w, top + i / piece.w);
        let age = story.now - life.born;
        if age < FLIES {
            // A copy on its way.
            let part = 1.0 - (1.0 - age / FLIES).powi(3);
            let go = |a: usize, b: usize| (a as f64 + (b as f64 - a as f64) * part).round() as usize;
            over(c, go(places.heart.0, x), go(places.heart.1, y), "@", LIVE, true);
        } else {
            let leaves = last.map_or(1.0, |t| {
                1.0 - (story.now - t - STANDS - 0.3 * (i % piece.w) as f64 / piece.w as f64) / 0.3
            });
            let new = 1.0 - (age - FLIES) * 4.0;
            if leaves > 0.0 {
                put(
                    c,
                    x,
                    y,
                    ch,
                    GROUND.toward(ink.toward(Rgb(255, 255, 255), new * 0.7), leaves),
                );
            }
        }
    }
}

/// When the first copy came to each of the worlds over the dungeon: earth, air, fire, water and the gods'.
fn worlds(story: &Story, since: f64) -> [Option<f64>; 5] {
    let mut first = [None::<f64>; 5];
    for life in story.lives.iter().rev().take_while(|life| life.born >= since) {
        for (t, d) in life.trail.iter().filter(|(_, d)| (-4..=0).contains(d)) {
            let known = &mut first[usize::from(d.unsigned_abs())];
            *known = Some(known.map_or(*t, |k| k.min(*t)));
        }
    }
    first
}

/// How long the picture of a moment stands.
const MOMENT: f64 = 1.4;

#[derive(Clone, Copy, PartialEq)]
pub enum Moment {
    Amulet,
    Dive,
}

/// The moment that is shown, since when, and two lines of it.
pub fn moment(story: &Story) -> Option<(Moment, f64, [String; 2])> {
    if story.won.is_some() {
        return None;
    }
    let recent = |t: f64| (story.now - t < MOMENT).then_some(t);
    if let Some(t) = story.when("amulet").and_then(recent) {
        return Some((
            Moment::Amulet,
            t,
            ["The Amulet!".to_owned(), "Now it has to go all the way up".to_owned()],
        ));
    }
    let falls = |two: &[(f64, i16)]| two[1].1 - two[0].1 >= 8;
    let i = story.trail.windows(2).position(falls)?;
    let (t, from) = (story.trail[i + 1].0, story.trail[i].1);
    let to = story.trail[i + 1..]
        .iter()
        .take_while(|(at, _)| at - t < MOMENT)
        .map(|(_, d)| *d)
        .max()?;
    recent(t).map(|t| {
        (
            Moment::Dive,
            t,
            [
                "The dive".to_owned(),
                format!("from {} to {}", story.place_at(from).full, story.place_at(to).full),
            ],
        )
    })
}

/// All of it but for a win's.
pub fn show(c: &mut Canvas, story: &Story, places: &Places) {
    let out = story.won.map_or(1.0, |won| 1.0 - (story.now - won) * 4.0);
    if out <= 0.0 {
        return;
    }
    if story.won.is_none() {
        title(c, story, places);
    }
    let comes = |t: f64, row: usize| ((story.now - t) * 9.0 - row as f64 * 0.09).min(1.0);
    let taken = story.when("amulet");
    let first = taken.map(|t| worlds(story, t));
    let there = first.is_some_and(|f| f[0].is_some());
    // What comes next takes its place, and does not cut it off.
    let next = first.and_then(|f| f[0]).map_or(1.0, |t| 1.0 - (story.now - t) * 5.0);
    if let Some((which, t, [what, how])) = moment(story).filter(|_| next > 0.0) {
        let piece = match which {
            Moment::Amulet => places.amulet,
            Moment::Dive => places.dive,
        };
        let (x, y) = places.moment;
        let goes = ((MOMENT - (story.now - t)) * 4.0).min(1.0).min(next);
        piece.draw(c, x, y, |_, row, ink| lit(ink, comes(t, row).min(goes)));
        if c.h >= 34 {
            let mid = |text: &str| x + (piece.w.saturating_sub(text.chars().count())) / 2;
            let shown = comes(t, piece.h).min(goes).max(0.0);
            over(c, mid(&what), y + piece.h, &what, GROUND.toward(GAME, shown), true);
            over(c, mid(&how), y + piece.h + 1, &how, GROUND.toward(SOFT, shown), false);
        }
    }
    let Some(first) = first.filter(|_| there) else { return };
    let newest = first.iter().rposition(Option::is_some).unwrap_or(0);
    let worlds = [
        ("earth", &art::EARTH_20),
        ("air", &art::AIR_20),
        ("fire", &art::FIRE_20),
        ("water", &art::WATER_20),
    ];
    for (i, (name, piece)) in worlds.into_iter().enumerate() {
        let stays = match first[4].filter(|_| places.instead) {
            Some(t) => 1.0 - (story.now - t) * 5.0,
            None => 1.0,
        };
        let Some(t) = first[i].filter(|_| stays > 0.0) else {
            continue;
        };
        let (x, y) = match places.worlds {
            // The first is the lowest, as it is over the dungeon.
            Some(((x, y), across)) => (x + i % across * 21, y + (3 - i) / across * 8),
            None if i == newest.min(3) => places.moment,
            None => continue,
        };
        let still = if newest == i || newest == 4 { 1.0 } else { 0.72 };
        piece.draw(c, x, y, |_, row, ink| lit(ink, comes(t, row) * still * stays * out));
        let n = story.focus().map_or(0, |s| {
            s.copies
                .iter()
                .filter(|k| k.fate == Fate::Playing && k.stand.depth == -(i as i16))
                .count()
        });
        let at = over(c, x + 1, y + piece.h - 1, name, GROUND.toward(GAME, stays * out), true);
        if n > 0 && stays * out > 0.9 {
            over(c, at + 1, y + piece.h - 1, &format!("@{n}"), LIVE, true);
        }
    }
    if let Some(t) = first[4] {
        let ((x, y), piece) = places.altar;
        let after = if places.instead { 0.15 } else { 0.0 };
        piece.draw(c, x, y, |_, row, ink| lit(ink, comes(t + after, row) * out));
    }
}

/// Where the picture of a win stands.
pub struct Win {
    pub hero: (usize, usize),
    pub heroes: &'static Heroes,
    /// What of the hero is seen, if it stands in a ring: its middle, and how wide that is.
    pub ring: Option<(f32, f32, f32)>,
    pub words: (usize, usize),
    pub across: usize,
    /// Whether the time stands beside the word and not under it.
    pub beside: bool,
}

/// The hero, and in large letters that it won and how fast.
pub fn win(c: &mut Canvas, story: &Story, since: f64, at: &Win) {
    let (px, py) = at.hero;
    if let Some(hero) = art::hero(story, at.heroes) {
        let seen = |x: usize, y: usize| {
            at.ring.is_none_or(|(mx, my, wide)| {
                let (dx, dy) = ((px + x) as f32 + 0.5 - mx, ((py + y) * 2) as f32 + 1.0 - my);
                (dx * dx + dy * dy).sqrt() < wide - 1.0
            })
        };
        hero.draw(c, px, py, |x, y, ink| {
            // Then its light goes over it once, from the crown to the breast.
            let glint = 1.0 - (y as f64 - 1.5 - (since - 1.3) * 34.0 + x as f64 * 0.25).abs() / 2.5;
            let ink = ink.toward(Rgb(255, 255, 255), glint.max(0.0) * 0.55);
            lit(ink, glide((since - 0.25) * 2.4 - 0.9 * y as f64 / hero.h as f64)).filter(|_| seen(x, y))
        });
    }
    let ((x, y), across) = (at.words, at.across);
    let won = lettering("WON", across, GOLD);
    // From left to right, and the time after it.
    let comes = |after: f64, col: usize| glide((since - after) * 4.5 - col as f64 * 0.02);
    won.draw(c, x, y, |col, _, ink| lit(ink, comes(0.45, col)));
    let took = lettering(&format!("{:.1}s", story.time()), across, STEEL);
    let (left, top) = if at.beside { (x + won.w + 2, y) } else { (x, y + 8) };
    took.draw(c, left, top, |col, _, ink| lit(ink, comes(0.7, col)));
    let top = top + 8 + usize::from(across > 1);
    let more = across > 1;
    let (made, this) = if story.hero.rules.copies {
        (format!("{} copies made.", count(story.made)), "This one made it.")
    } else {
        ("No copies, no saves.".to_owned(), "This one made it.")
    };
    let lines = [
        (made, SOFT, false, true),
        (this.to_owned(), GAME, true, true),
        (String::new(), SOFT, false, more),
        (story.hero.is.clone(), SOFT, false, more),
        ("ascend, playing real NetHack".to_owned(), SOFT, false, more),
    ];
    for (i, (text, ink, bold, _)) in lines.into_iter().filter(|l| l.3).enumerate() {
        let part = glide((since - 1.05 - 0.10 * i as f64) * 4.0);
        if part > 0.0 {
            over(c, x, top + i, &text, GROUND.toward(ink, part), bold);
        }
    }
}

/// How many seconds the picture of a run that was not won stands. Any key ends it, but for Enter.
pub const STANDS: f64 = 12.0;

/// The hero whose colours go, how it died or why else it was over, and how far it came.
pub fn lost(c: &mut Canvas, story: &Story, shades: Shades) {
    /// What the words take, and the names of the numbers in them.
    const WORDS: usize = 46;
    const NAMES: usize = 15;
    let Some((at, why)) = &story.lost else { return };
    let since = story.now - at;
    let large_one = c.w >= 46 + 4 + WORDS + 4 && c.h >= 36;
    let heroes = if large_one { &art::HEROES_46 } else { &art::HEROES_24 };
    let portrait = art::hero(story, heroes);
    let (across, high) = portrait.map_or((0, 0), |hero| (hero.w, hero.h));
    let left = c.w.saturating_sub(across + 4 + WORDS) / 2;
    if let Some(hero) = portrait {
        // They go from the top down.
        let gone = |y: usize| ease((since - 0.6 - 1.2 * y as f64 / high as f64) / 0.8);
        let grey = |Rgb(r, g, b): Rgb| {
            let light = ((u32::from(r) * 3 + u32::from(g) * 6 + u32::from(b)) / 10) as u8;
            Rgb(light, light, light).toward(GROUND, 0.45)
        };
        hero.draw(c, left, (c.h - high) / 2, |_, y, ink| {
            Some(ink.toward(grey(ink), gone(y)))
        });
    }

    let (what, how) = match &story.fell {
        Some(how) if !how.is_empty() => ("DIED", how),
        Some(_) => ("DIED", why),
        None => ("NOT WON", why),
    };
    let legs = story.legs();
    let done = (0..legs.len()).filter(|i| story.ended(*i).is_some()).count();
    let mut numbers = vec![
        ("got down to", story.deepest().full),
        ("turns played", count(story.game.turn as usize)),
        ("steps finished", format!("{done} of {}", legs.len())),
        (
            "the next was",
            legs.get(story.leg()).map_or("", |leg| leg.name).to_owned(),
        ),
        ("in real time", format!("{:.1} seconds", story.time())),
    ];
    if story.hero.rules.copies {
        let copies = format!("{} made, {} died", count(story.made), count(story.died));
        numbers.push(("copies", copies));
        let killer = story.causes.iter().max_by_key(|(_, n)| *n);
        numbers.extend(killer.map(|(killer, n)| ("killed most", format!("{killer} ({n})"))));
    }
    let x = left + across + 4;
    let scale = if large_one { 2 } else { 1 };
    let mut y = c.h.saturating_sub(tall(scale) + 7 + numbers.len()) / 2;
    let written = ease((since - 0.2) / 0.6);
    large(c, shades, (x + wide(what, scale) / 2, y), scale, what, DEAD, written);
    y += tall(scale) + 1;
    c.bold(x, y, &story.hero.is, TEXT);
    c.wrap(x, y + 1, WORDS, 2, how, GAME);
    y += 4;
    // One after the other, for each to be read.
    for (i, (name, text)) in numbers.into_iter().enumerate() {
        let comes = ease((since - 0.5 - 0.15 * i as f64) / 0.5);
        if comes > 0.0 {
            c.text(x, y + i, name, GROUND.toward(FAINT, comes));
            let text: String = text.chars().take(WORDS - NAMES).collect();
            c.text(x + NAMES, y + i, &text, GROUND.toward(TEXT, comes));
        }
    }
    if since > 1.5 {
        middle(c, c.h - 1, "any other key ends", FAINT, false);
    }
}
