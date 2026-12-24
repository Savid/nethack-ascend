//! What goes on, in words for somebody who never saw NetHack.

use super::parts::count;
use super::story::{Fate, Set, Story};

/// The goals of the route by the rules' names, and what a list of them says.
pub const ROUTE: [(&str, &str); 12] = [
    ("wish", "First wish"),
    ("xl", "Grow strong"),
    ("kit", "Armor"),
    ("gear", "Supplies"),
    ("bell", "The bell"),
    ("valley", "Into hell"),
    ("candelabrum", "Candelabrum"),
    ("book", "The book"),
    ("square", "Secret spot"),
    ("invocation", "Open the way"),
    ("amulet", "The Amulet"),
    ("ascension", "Back up"),
];

/// What is tried or came about, and what that is good for.
pub type Said = (&'static str, &'static str);

pub const WON: Said = (
    "Won: the right god has the Amulet",
    "The hero is made immortal for it, and NetHack is won.",
);
pub const RESTORED: Said = (
    "That went wrong: back to a save",
    "The game goes on from a copy that was put aside earlier.",
);

/// What the copies of a set try, and how that helps.
pub fn told(set: &Set, story: &Story) -> Said {
    match set.why {
        "fish" if set.keys.contains("#sit") => (
            "Sitting on a throne for a wish",
            "It rarely grants one, so many copies sit down at once.",
        ),
        "fish" if set.keys.ends_with("qy") => (
            "Asking a fountain for a wish",
            "A drink rarely brings one, so many copies drink at once.",
        ),
        "fish" => (
            "Opening a bottle for a djinni",
            "One that comes out may grant a wish, so many copies open it at once.",
        ),
        "armor" => (
            "Making the armor stronger",
            "The same scroll does more for some copies than for others.",
        ),
        "dig" => ("Digging down", "Copies go first, to see where they land."),
        "fight" => ("Fighting what is in the way", "Each copy fights with other luck."),
        "duel" if story.next() == Some("book") => (
            "Killing the Wizard of Yendor",
            "He has the book that opens the way to the Amulet.",
        ),
        "duel" if story.next() == Some("bell") => (
            "Fighting a boss",
            "This one has the bell that opens the way to the Amulet.",
        ),
        "duel" => ("Fighting a boss", "Each copy fights with other luck."),
        "Vlad" => (
            "Killing Vlad the Impaler",
            "He has the candle holder that opens the way to the Amulet.",
        ),
        "jump" | "amulet jump" => ("Teleporting to another level", "Each copy lands somewhere else."),
        "invocation" => (
            "Opening the way to the last level",
            "The bell, the candles and the book, used on one secret spot, break the floor open.",
        ),
        "sanctum" => (
            "Stealing the Amulet",
            "Each copy plays the whole raid on the temple that holds it.",
        ),
        "climb" | "rise" | "stairs up" => (
            "Climbing out with the Amulet",
            "Each copy plays the whole way up, and everything there wants it back.",
        ),
        "planes" | "a look for the portal" => (
            "Crossing four more worlds",
            "Earth, air, fire and water lie between the surface and the gods.",
        ),
        "astral" => (
            "Running for the right altar",
            "There are three, and only one is the right god's.",
        ),
        _ => (
            "Scouting ahead",
            "Copies go first, and the game only where one came through.",
        ),
    }
}

/// A level in a few words.
pub fn level(depth: i16) -> String {
    match depth {
        ..=-4 => "the astral plane".to_owned(),
        -3..=0 => format!("the world of {}", place(depth)),
        _ => place(depth),
    }
}

/// The same where there is hardly any room.
pub fn place(depth: i16) -> String {
    match depth {
        0 => "earth".to_owned(),
        -1 => "air".to_owned(),
        -2 => "fire".to_owned(),
        -3 => "water".to_owned(),
        ..=-4 => "astral".to_owned(),
        _ => format!("level {depth}"),
    }
}

/// What a wish asks for or a thing is, without the words that only players need.
pub fn plain(name: &str) -> String {
    const NOISE: [&str; 13] = [
        "blessed",
        "uncursed",
        "cursed",
        "fixed",
        "wet",
        "rustproof",
        "fireproof",
        "corrodeproof",
        "rotproof",
        "burnproof",
        "thoroughly",
        "very",
        "partly",
    ];
    let words = name.split(' ').skip_while(|w| matches!(*w, "a" | "an" | "the"));
    words.filter(|w| !NOISE.contains(w)).collect::<Vec<_>>().join(" ")
}

/// What all of it is for, and how it is done, each to be read at once.
pub const GOAL: &str = "NetHack: fetch the Amulet and take it up to the gods";
pub const TRICK: &str = "It copies the game, tries everything, keeps the best";

/// The five steps as somebody new reads them in passing: a name for each, and what goes on.
pub const STEPS: [Said; 5] = [
    ("GEAR UP", "Copies try for wishes: armor, weapons, magic"),
    ("3 RELICS", "Each relic is held by a boss"),
    ("THE AMULET", "It lies in a temple at the bottom"),
    ("CLIMB OUT", "Copies race the Amulet up to the surface"),
    ("THE GODS", "Three altars, and one is the right god's"),
];

/// What goes on, in a sentence for each step.
pub fn passing(story: &Story) -> &'static str {
    const FAILED: f64 = 1.5;
    if story.restored.last().is_some_and(|at| story.now - at < FAILED) {
        "That went wrong, so the game goes back to a saved moment"
    } else {
        STEPS[story.step() as usize].1
    }
}

/// What came of each step, in this run's own numbers and names.
pub fn came(story: &Story) -> [String; 5] {
    let geared = story.when("gear").unwrap_or(story.now);
    let wishes = story.wishes.iter().filter(|(_, at)| *at <= geared).count();
    let bottom = story.when("amulet").map_or(0, |at| story.depth(at));
    let mut sets = story.sets.iter().rev();
    let climb = sets.find(|s| !s.aside && s.why == "climb" && s.count(Fate::Kept) > 0);
    let climbed = climb.map_or_else(
        || "all the way up, through every level".to_owned(),
        |s| match s.count(Fate::Died) {
            0 => format!("{} copies raced, one went on", s.copies.len()),
            died => format!("{} copies raced, {died} died, one went on", s.copies.len()),
        },
    );
    // Some have no name, and are called by what they are.
    const UNNAMED: [&str; 5] = [
        "Dark One",
        "Chromatic Dragon",
        "Cyclops",
        "Minion of Huhetotl",
        "Master Assassin",
    ];
    let boss = story.hero.nemesis;
    let the = if UNNAMED.contains(&boss) { "the " } else { "" };
    let god = story.hero.god.as_deref().unwrap_or("The right god");
    [
        format!("{wishes} wishes: armor, weapons and magic"),
        format!("won from {the}{boss}, Vlad and the Wizard"),
        format!("taken from its temple on level {bottom}"),
        climbed,
        format!("{god} makes the hero immortal"),
    ]
}

/// Who won, and how fast, for who reads no large letters.
pub fn who(story: &Story) -> String {
    let took = story.won.unwrap_or(story.now);
    format!("A {} carried the Amulet to the gods in {took:.1} s.", story.hero.is)
}

pub fn how(story: &Story) -> String {
    format!(
        "{} copies of the game tried everything, and the best one always went on.",
        count(story.made)
    )
}
