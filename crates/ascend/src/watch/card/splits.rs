//! The hero, how long it took, and how long each leg did, as stairs. It reads as well without colours.

use super::super::art;
use super::super::canvas::{Canvas, Colours, Shades};
use super::super::ink::{DEAD, FAINT, GAME, GROUND, LIVE, SOFT, TEXT};
use super::super::parts::{count, large, wide};
use super::super::story::Story;
use super::super::words::never;
use super::{W, deepest, several, who, wrapped};

/// The column round which the hero stands, and the rows that takes with its name and an empty one on each side.
const HERO: usize = 11;
const HIGH: usize = 14;
/// Where the words begin, and beside the name of a leg what is told of it.
const WORDS: usize = 27;
const TELLS: usize = WORDS + 13;
/// How wide the lines at the end are.
const ENDS: usize = W - WORDS;
/// The row of the first leg.
const LEGS: usize = 5;

/// The last page of a run that is over, with an empty row over it and one under it.
pub fn page(story: &Story, shades: Shades) -> Canvas {
    let (won, died) = (story.won.is_some(), story.fell.is_some());
    let (legs, copies) = (story.legs(), story.hero.rules.copies);
    let turns = several(story.game.turn.max(0) as usize, "turn");
    let mut ends = Vec::new();
    if copies {
        ends.push(format!("{} copies of the game tried everything.", count(story.made)));
        let died = count(story.died);
        ends.push(format!("{died} died, and the best one always went on."));
    }
    if !won {
        let deep = several(deepest(story), "level");
        ends.push(format!("The hero got {deep} down in {turns}."));
    } else if !copies {
        ends.push(format!("The hero lived only once, for {turns}."));
    }
    ends.extend(
        never(story, 2 * ENDS - 6)
            .into_iter()
            .flat_map(|never| wrapped(&(never + "."), ENDS)),
    );
    let from = LEGS + legs.len() + 1;
    let mut c = Canvas::new(W, (from + ends.len() + 2).max(HIGH), TEXT, GROUND);

    let hero = art::hero(story, &art::HEROES_11);
    if let Some(hero) = hero {
        // Few colours or none are left to make out who it is by: one that has fallen keeps those.
        hero.draw(&mut c, HERO - hero.w / 2, 1, |_, _, dot| Some(dot.ink));
        let name = who(story);
        c.text(HERO - name.chars().count() / 2, 1 + hero.h, &name, TEXT);
    }

    let ink = match shades.colours {
        // By its light a red one would be made of shade.
        Colours::None => TEXT,
        _ if won => GAME,
        _ => DEAD,
    };
    let took = format!("{:.1}", story.time());
    /// The room that the words beside the time take.
    const BESIDE: usize = 34;
    let beside = WORDS + wide(&took, 1) + 2;
    let x = if shades.unicode && beside + BESIDE <= W {
        large(&mut c, shades, (WORDS + wide(&took, 1) / 2, 1), 1, &took, ink, 1.0);
        c.bold(beside, 1, "seconds", ink);
        beside
    } else {
        c.bold(WORDS, 1, &format!("{took} seconds"), ink);
        WORDS
    };
    let what = match (won, died) {
        (true, _) => ["to win NetHack, a dungeon game", "that few players ever win"],
        (_, true) if !copies => ["was all this hero had in NetHack,", "which gives you only one life"],
        (_, true) => ["was all this hero had in NetHack,", "a game that few players ever win"],
        _ => ["and NetHack was not won,", "a game that few players ever win"],
    };
    for (y, line) in (2..).zip(what) {
        c.bold(x, y, line, TEXT);
    }

    // Each leg has its part of the time, and stands under it.
    let across = W - TELLS - " 100.0 s".len();
    let col = |at: f64| (at / story.time().max(0.1) * across as f64).round() as usize;
    for (i, leg) in legs.iter().enumerate() {
        let (y, done) = (LEGS + i, story.ended(i).zip(story.took(i)));
        let goes_on = i == story.leg();
        c.text(
            WORDS,
            y,
            &titled(leg.name),
            if done.is_some() || goes_on { TEXT } else { FAINT },
        );
        if let Some((ended, took)) = done {
            let to = story.clock(ended);
            let from = col(to - took).min(across - 1);
            let to = col(to).clamp(from + 1, across);
            let part = i as f64 / (legs.len() - 1).max(1) as f64;
            (from..to).for_each(|x| c.put(TELLS + x, y, '█', LIVE.toward(GAME, part)));
            c.text(TELLS + to + 1, y, &format!("{took:.1} s"), SOFT);
        } else if goes_on {
            c.put(TELLS, y, '✕', DEAD);
            // It may need the rows of the legs that never came.
            c.wrap(TELLS + 2, y, W - TELLS - 2, from - y, &why(story), DEAD);
        } else if c.at(TELLS + 2, y).is_some_and(|cell| cell.ch == ' ') {
            c.put(TELLS, y, '·', FAINT);
        }
    }
    for (y, line) in (from..).zip(ends) {
        c.text(WORDS, y, &line, SOFT);
    }
    let rules = story.hero.rules;
    let y = c.h - 2;
    let x = c.text(WORDS, y, "Rules: ", SOFT);
    let x = c.text(x, y, rules.name, TEXT);
    c.text(x, y, &format!(" ({})", rules.means), SOFT);
    c
}

/// How the hero died or, if it did not, why else all was over.
fn why(story: &Story) -> String {
    let over = story.lost.as_ref().map_or("", |(_, why)| why);
    let how = story.fell.as_deref().filter(|how| !how.is_empty());
    how.unwrap_or(over).to_owned()
}

/// The name of a leg as it stands in a text.
fn titled(name: &str) -> String {
    let name = name.to_lowercase().replace("amulet", "Amulet");
    let mut letters = name.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    first.chain(letters).collect()
}
