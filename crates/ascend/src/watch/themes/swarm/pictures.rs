//! The pictures beside the numbers: what is tried, what it all is for, and the hero who won.

use nethack::kit::Goal;

use crate::watch::art::{self, Piece, lit};
use crate::watch::canvas::{Area, Canvas, Rgb, ease};
use crate::watch::ink::{DEAD, FAINT, GAME, GROUND, SOFT, TEXT, sign};
use crate::watch::parts::{count, heading};
use crate::watch::story::{Fate, Set, Story};

/// What a picture of what is tried takes, and one of all that is to be won.
pub const WIDE: usize = 26;
/// The fewest rows that any of them fits in, with its heading.
pub const LEAST: usize = 9;

/// What a set tries, in a word.
fn tried(set: &Set) -> &'static str {
    match set.why {
        "fish" if set.keys.contains("#sit") => "throne",
        "fish" if set.keys.ends_with("qy") => "fountain",
        "fish" => "bottle",
        "armor" => "armor",
        "dig" => "digging",
        "fight" | "duel" => "fight",
        "jump" => "teleport",
        _ => "scouting",
    }
}

/// Every try, from the newest on: what it was for, and a sign for each copy. They fill as many columns as have room.
pub fn tries(c: &mut Canvas, area: Area, story: &Story) {
    const NAME: usize = 9;
    /// What a column takes at least.
    const COLUMN: usize = 41;
    let Area { x, y, w, h } = area;
    let columns = (w / COLUMN).max(1);
    let wide = w / columns;
    let signs = wide.saturating_sub(NAME + 2).max(1);
    let mut row = 0;
    for set in story.sets.iter().rev().filter(|s| s.why != "count" && !s.aside) {
        let lines = set.copies.len().div_ceil(signs);
        if row % h + lines > h {
            // It begins the next column.
            row = row.next_multiple_of(h);
        }
        if row + lines > columns * h {
            break;
        }
        let (left, top) = (x + row / h * wide, y + row % h);
        let old = if set.ended.is_some() {
            0.1 + 0.55 * row as f64 / (columns * h) as f64
        } else {
            0.0
        };
        let (_, ink) = if set.count(Fate::Kept) > 0 {
            sign(Fate::Kept)
        } else if set.ended.is_none() {
            sign(Fate::Playing)
        } else {
            (' ', SOFT)
        };
        c.text(left, top, tried(set), ink.toward(GROUND, old * 0.8));
        for (i, copy) in set.copies.iter().enumerate() {
            let (ch, ink) = sign(copy.fate);
            let old = if copy.fate == Fate::Kept { 0.0 } else { old };
            c.put(left + NAME + i % signs, top + i / signs, ch, ink.toward(GROUND, old));
        }
        row += lines;
    }
}

/// The largest of some sizes of a picture that has so many rows.
fn fits(sizes: &[&'static Piece], h: usize) -> Option<&'static Piece> {
    sizes.iter().copied().find(|piece| piece.h <= h)
}

/// What is asked for wishes. `shown` is that and since when: it stays while the copies do something else in between.
pub fn wishing(c: &mut Canvas, area: Area, story: &Story, shown: &mut (&'static str, f64)) {
    const ALL: [&str; 3] = ["throne", "fountain", "bottle"];
    let Area { x, y, w, h } = area;
    let said = story.said.map_or("", |((what, _), _)| what);
    let mut new = ALL.into_iter().find(|one| said.contains(one));
    if new.is_none() && shown.0.is_empty() {
        // The words have not come to it yet.
        new = story.sets.iter().rev().map(tried).find(|one| ALL.contains(one));
    }
    if let Some(new) = new.filter(|new| *new != shown.0) {
        *shown = (new, story.now);
    }
    let (what, since) = *shown;
    let sizes: [&'static Piece; 2] = match what {
        "throne" => [&art::THRONE_24, &art::THRONE_16],
        "fountain" => [&art::FOUNTAIN_24, &art::FOUNTAIN_16],
        "bottle" => [&art::BOTTLE_24, &art::BOTTLE_16],
        _ => return,
    };
    heading(c, x, y, w, "where wishes come from");
    if let Some(piece) = fits(&sizes, h - 1) {
        let (left, top) = (x + (w - piece.w) / 2, y + 1 + (h - 1 - piece.h) / 2);
        let comes = |row: usize| (story.now - since) * 3.0 - row as f64 * 0.06;
        piece.draw(c, left, top, |_, row, ink| lit(ink, ease(comes(row))));
    }
}

/// The relics and the Amulet, dark till each is won: those that the ruleset asks for.
pub fn prizes(c: &mut Canvas, area: Area, story: &Story) {
    let Area { x, y, w, h } = area;
    let all: [(Goal, &str, [&'static Piece; 2]); 4] = [
        (Goal::Bell, "the bell", [&art::BELL_12, &art::BELL_8]),
        (
            Goal::Candelabrum,
            "candelabrum",
            [&art::CANDELABRUM_12, &art::CANDELABRUM_8],
        ),
        (Goal::Book, "the book", [&art::BOOK_12, &art::BOOK_8]),
        (Goal::Amulet, "the Amulet", [&art::AMULET_12, &art::AMULET_8]),
    ];
    let asked = |goal: Goal| story.legs().iter().any(|leg| leg.goals().any(|own| own == goal));
    let all: Vec<_> = all.into_iter().filter(|(goal, ..)| asked(*goal)).collect();
    if all.is_empty() {
        return;
    }
    heading(c, x, y, w, "what it is after");
    let room = (h - 1) / 2;
    for (i, (goal, name, sizes)) in all.into_iter().enumerate() {
        let Some(piece) = fits(&sizes, room) else { return };
        let (left, top) = (x + i % 2 * (w / 2), y + 1 + i / 2 * room);
        let won = story.reached(goal);
        let new = won.map_or(0.0, |at| 1.0 - ease((story.now - at) / 1.5));
        piece.draw(c, left + (w / 2 - piece.w) / 2, top, |_, _, ink| {
            Some(if won.is_some() {
                ink.toward(Rgb(255, 255, 255), new)
            } else {
                ink.toward(GROUND, 0.7)
            })
        });
        if room > piece.h {
            let ink = if won.is_some() { GAME } else { FAINT };
            c.text(left + (w / 2 - name.len()) / 2, top + piece.h, name, ink);
        }
    }
}

/// The hero who won, and beside or under it what that took.
pub fn winner(c: &mut Canvas, area: Area, story: &Story, since: f64) {
    /// The longest of the lines.
    const LINES: usize = 28;
    let Area { x, y, w, h } = area;
    let copies = story.hero.rules.copies;
    let line = |n: usize, what: &str| format!("{} {what}", count(n));
    let mut lines = Vec::new();
    if copies {
        lines.push(line(story.made, "copies made"));
        lines.push(line(story.died, "of them died"));
    }
    lines.push(line(story.game.turn as usize, "turns played"));
    if copies {
        lines.push(line(story.turns as usize, "turns in the copies"));
    }
    if !story.wishes.is_empty() {
        lines.push(line(story.wishes.len(), "wishes granted"));
    }
    if let Some((hp, most, ..)) = story.lowest {
        lines.push(format!("{hp} of {most} health at the worst"));
    }

    let beside = w >= 24 + 3 + LINES && h >= 17;
    let heroes = if beside { &art::HEROES_24 } else { &art::HEROES_16 };
    let hero = art::hero(story, heroes).filter(|hero| hero.h <= h);
    if let Some(hero) = hero {
        hero.draw(c, x, y, |_, row, ink| lit(ink, ease(since * 2.0 - row as f64 * 0.05)));
    }
    let (across, high) = hero.map_or((0, 0), |hero| (hero.w + 3, hero.h));
    let left = x + across;
    let who = w.saturating_sub(across);
    c.wrap(left, y + 1, who, 3, &story.hero.is, GAME);
    let god = story
        .hero
        .god
        .as_ref()
        .map_or(String::new(), |god| format!("for {god}"));
    c.text(left, y + if beside { 3 } else { 5 }, &god, SOFT);
    let (left, top) = if beside { (left, y + 6) } else { (x, y + high + 1) };
    for (i, line) in lines.into_iter().enumerate().filter(|(i, _)| top + i < y + h) {
        // One after the other, for each to be read.
        let comes = ease((since - 0.4 - 0.15 * i as f64) / 0.4);
        if comes > 0.0 {
            let ink = if line.contains("died") { DEAD } else { TEXT };
            c.text(left, top + i, &line, GROUND.toward(ink, comes));
        }
    }
}
