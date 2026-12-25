//! What goes on, in words for somebody who never saw NetHack.

use nethack::conduct::{Conduct, Conducts};
use nethack::geom::Branch;
use nethack::ruleset::Art;

use super::parts::count;
use super::story::{Fate, Set, Story};

/// What all of it is, the longest first.
pub const WHOLE: [&str; 3] = [
    "wins NetHack by taking the Amulet up to the gods. It tries everything in copies of the game, and goes on as one that worked",
    "wins NetHack: it tries everything in copies of the game, and goes on as one that worked",
    "tries things in copies, keeps one that worked",
];

/// What is tried or came about, and what that is good for.
pub type Said = (&'static str, &'static str);

pub const WON: Said = (
    "Won: the right god has the Amulet",
    "The hero is made immortal for it. That is how NetHack is won.",
);
pub const RESTORED: Said = (
    "That went wrong: back to a save",
    "The game goes on from a copy that was put aside earlier.",
);

/// Who has the Bell, by the name NetHack gives it. Some have none, and are called by what they are.
pub fn boss(name: &'static str) -> &'static str {
    match name {
        "Minion of Huhetotl" => "the Minion of Huhetotl",
        "Chromatic Dragon" => "the Chromatic Dragon",
        "Cyclops" => "the Cyclops",
        "Master Assassin" => "the Master Assassin",
        "Master of Thieves" => "the Master of Thieves",
        "Dark One" => "the Dark One",
        name => name,
    }
}

/// What the copies of a set try, and how that helps.
pub fn told(set: &Set, story: &Story) -> Said {
    match set.why {
        "fish" if set.keys.contains("#sit") => (
            "Sitting on a throne for a wish",
            "A throne grants one about once in 39 sits. The game goes on as a copy that got it.",
        ),
        "fish" if set.keys.ends_with("qy") => (
            "Asking a fountain for a wish",
            "Once in a great while a drink brings one. So many copies drink, and the game goes on as one that got it.",
        ),
        "fish" => (
            "Opening a bottle for a djinni",
            "Now and then one comes out and grants a wish. So many copies open it, and the game goes on as one that got it.",
        ),
        "armor" => (
            "Making the armor stronger",
            "The same scroll does more for some. Many copies read it, and the game goes on as the luckiest.",
        ),
        "dig" => (
            "Digging down",
            "Copies dig first, and the game goes on as one that landed well.",
        ),
        "fight" => (
            "Fighting what is in the way",
            "Each copy fights with other luck. The game goes on as the one that came off best.",
        ),
        "duel" if story.when("candelabrum").is_some() => (
            "Killing the Wizard of Yendor",
            "He has the book that opens the way to the Amulet. The game goes on as a copy that killed him.",
        ),
        "duel" if story.in_quest() => (
            "Fighting a boss",
            "This one has the bell that opens the way to the Amulet. The game goes on as a copy that won.",
        ),
        "duel" => (
            "Fighting a boss",
            "Each copy fights with other luck. The game goes on as one that won.",
        ),
        "Vlad" => (
            "Killing Vlad the Impaler",
            "He has the candle holder that opens the way to the Amulet. The game goes on as a copy that killed him.",
        ),
        "jump" | "amulet jump" => (
            "Teleporting to another level",
            "Each copy lands somewhere else. The game goes on as the one that landed best.",
        ),
        "another body" => (
            "Taking the body of a monster",
            "Its claws and wings do for weapons and armor. The game goes on as the copy that came out strongest.",
        ),
        "invocation" => (
            "Opening the way to the last level",
            "The bell, the candelabrum and the book, used on one secret spot, break the floor open.",
        ),
        "sanctum" => (
            "Stealing the Amulet",
            "This is what it is all for. Each copy plays the whole raid on the temple that holds it.",
        ),
        "climb" | "rise" | "stairs up" => (
            "Climbing out with the Amulet",
            "Everything wants it back. Each copy plays the whole way up, then through four more worlds to the gods.",
        ),
        "planes" | "a look for the portal" => (
            "Crossing four more worlds",
            "Earth, air, fire and water lie between the surface and the gods. Each copy looks for the way through.",
        ),
        "astral" => (
            "Running for the right altar",
            "There are three, and one god is the right one. The copies run for all of them.",
        ),
        _ => (
            "Scouting ahead",
            "Copies look around first. The game goes only where one of them came through.",
        ),
    }
}

/// What a level is called, and the same for where there is hardly any room.
pub struct Place {
    pub full: String,
    pub short: String,
}

impl Place {
    /// The name that fits into so many columns.
    pub fn within(&self, w: usize) -> &str {
        if self.full.len() <= w { &self.full } else { &self.short }
    }
}

/// The name of a level, by its branch, its number there and its depth. One that is in no list here is told by its depth.
pub fn place(branch: Branch, number: u32, depth: i16) -> Place {
    let is = |full: &str, short: &str| Place {
        full: full.to_owned(),
        short: short.to_owned(),
    };
    let nth = |full: &str, short: &str, n: i64| Place {
        full: format!("{full} {n}"),
        short: format!("{short} {n}"),
    };
    let deep = i64::from(depth);
    match (branch, depth) {
        (_, ..=-4) => is("Astral Plane", "Astral"),
        (_, -3) => is("Plane of Water", "Water"),
        (_, -2) => is("Plane of Fire", "Fire"),
        (_, -1) => is("Plane of Air", "Air"),
        (_, 0) => is("Plane of Earth", "Earth"),
        (Branch::Doom, _) => nth("Dungeon", "Dun", deep),
        (Branch::Mines, _) => nth("Gnomish Mines", "Mines", deep),
        (Branch::Sokoban, _) => nth("Sokoban", "Soko", deep),
        (Branch::Ludios, _) => is("Fort Ludios", "Ludios"),
        // NetHack counts its levels from its own first, and not by their depth.
        (Branch::Quest, _) => nth("Quest", "Quest", number.into()),
        (Branch::Gehennom, _) if number == 1 => is("Valley of the Dead", "Valley"),
        (Branch::Gehennom, _) => nth("Gehennom", "Geh", deep),
        (Branch::Vlad, _) => nth("Vlad's Tower", "Vlad", deep),
        _ => nth("level", "lvl", deep),
    }
}

/// Something on a level, with how far down that is: no name tells that to somebody new.
pub fn down(what: &str, depth: i16) -> String {
    match depth {
        ..=0 => what.to_owned(),
        1 => format!("{what}, 1 level down"),
        _ => format!("{what}, {depth} levels down"),
    }
}

/// The two whose names no branch tells.
pub fn castle() -> Place {
    Place {
        full: "The Castle".to_owned(),
        short: "Castle".to_owned(),
    }
}

pub fn sanctum() -> Place {
    Place {
        full: "Moloch's Sanctum".to_owned(),
        short: "Sanctum".to_owned(),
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
    let words = words.filter(|w| !NOISE.contains(w)).collect::<Vec<_>>().join(" ");
    words.replace("pair of ", "").replace("piece of ", "")
}

/// What all of it is for, and how it is done, each to be read at once.
pub const GOAL: &str = "NetHack: fetch the Amulet and take it up to the gods";
const TRICK: &str = "It copies the game, tries everything, keeps the best";

/// The same of a ruleset without copies.
pub const ALONE: &str = "One hero and one life: no copies and no saves";

pub fn trick(story: &Story) -> &'static str {
    if story.hero.rules.copies { TRICK } else { ALONE }
}

/// What goes on, in a sentence for each leg, and since when that is said.
pub fn passing(story: &Story) -> (&'static str, f64) {
    const FAILED: f64 = 1.5;
    let back = story.restored.last().copied().unwrap_or(f64::NEG_INFINITY);
    if story.now - back < FAILED {
        ("That went wrong, so the game goes back to a saved moment", back)
    } else {
        let says = story.legs().get(story.leg()).map_or(WON.0, |leg| leg.says);
        (says, story.began().max(back + FAILED))
    }
}

/// The same for a theme that has no other place for what all of it is: it begins with that.
pub fn telling(story: &Story) -> (&'static str, f64) {
    match story.now {
        ..2.0 if story.leg() == 0 => (GOAL, 0.0),
        ..4.0 if story.leg() == 0 => (trick(story), 2.0),
        _ => {
            let (says, since) = passing(story);
            (says, if story.leg() == 0 { since.max(4.0) } else { since })
        }
    }
}

/// What came of a leg that has ended, in this run's own numbers and names where there are any.
pub fn came(story: &Story, leg: usize) -> String {
    let leg = &story.legs()[leg];
    match leg.art {
        Some(Art::Hero) if !story.wishes.is_empty() => {
            let geared = story.when("gear").unwrap_or(story.now);
            let wishes = story.wishes.iter().filter(|(_, at)| *at <= geared).count();
            let has = |c| !story.hero.sworn.has(c);
            let what = match (has(Conduct::Nudist), has(Conduct::Weaponless)) {
                (true, true) => "armor, weapons and magic",
                (true, false) => "armor and magic",
                (false, _) => "magic in place of armor",
            };
            format!("{wishes} wishes: {what}")
        }
        Some(Art::Relics) => {
            format!("won from {}, Vlad and the Wizard", story.hero.nemesis)
        }
        Some(Art::Amulet) if story.when("amulet").is_some() => {
            let bottom = story.when("amulet").map_or(0, |at| story.depth(at));
            down(&format!("taken from {}", story.place_at(bottom).full), bottom)
        }
        Some(Art::Climb) => {
            let mut sets = story.sets.iter().rev();
            let climb = sets.find(|s| !s.aside && s.why == "climb" && s.count(Fate::Kept) > 0);
            climb.map_or_else(
                || "all the way up, through every level".to_owned(),
                |s| match s.count(Fate::Died) {
                    0 => format!("{} copies raced, one went on", s.copies.len()),
                    died => format!("{} copies raced, {died} died, one went on", s.copies.len()),
                },
            )
        }
        Some(Art::Gods) => {
            let god = story.hero.god.as_deref().unwrap_or("The right god");
            format!("{god} makes the hero immortal")
        }
        _ => leg.says.to_owned(),
    }
}

/// What a hero did without, in no more than `w` columns: "no weapon, no armor". What goes without saying beside another is left out, and
/// what finds no room is counted. Nothing where there is nothing.
pub fn without(all: Conducts, w: usize) -> String {
    let told: Vec<&str> = all.strictest().map(|c| c.info().says).collect();
    let line = |n: usize| match told.len() - n {
        0 => told.join(", "),
        more => format!("{} and {more} more", told[..n].join(", ")),
    };
    let fits = (1..=told.len()).rev().map(line).find(|line| line.len() <= w);
    fits.unwrap_or_default()
}

/// What a hero never did, in a sentence of no more than `most` letters: "Never wore armor or prayed". What was sworn comes first, and what
/// goes without saying beside another is left out.
pub fn never(story: &Story, most: usize) -> Option<String> {
    let sworn = story.hero.sworn;
    let kept = if story.won.is_some() { story.without } else { sworn };
    let first = kept.strictest().filter(|c| sworn.has(*c));
    let rest = kept.strictest().filter(|c| !sworn.has(*c));
    let mut told: Vec<&str> = first.chain(rest).map(|c| c.info().never).collect();
    while let Some((last, others)) = told.split_last() {
        let line = match others {
            [] => format!("Never {last}"),
            _ => format!("Never {} or {last}", others.join(", ")),
        };
        if line.len() <= most {
            return Some(line);
        }
        told.pop();
    }
    None
}

/// Who won, and how fast, for who reads no large letters.
pub fn who(story: &Story) -> String {
    let took = story.time();
    format!("A {} carried the Amulet to the gods in {took:.1} s.", story.hero.is)
}

pub fn how(story: &Story) -> String {
    if !story.hero.rules.copies {
        return format!("{ALONE}.");
    }
    let made = count(story.made);
    // What a hero swore off is more to tell than how the copies do it.
    let without = without(story.hero.sworn, 45);
    if !without.is_empty() {
        return format!("Played with {without}, in {made} copies.");
    }
    format!("{made} copies of the game tried everything, and the best one always went on.")
}
