//! The player's view: a row of what the game showed its player since the row before, and nothing else.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Once;

use serde::Deserialize;
use serde::de::IgnoredAny;

use crate::data::role::Role;
use crate::data::{Class, Kind, Species};
use crate::geom::Square;

/// What changed since the row before, or with `whole` everything. Its members are taken in this order.
#[derive(Clone, Debug, Deserialize)]
pub struct Row {
    /// Tells the row from any other: a hash of its line.
    #[serde(skip)]
    pub id: u64,
    pub t: i64,
    /// Why the game waits, when it is not at the command prompt.
    pub at: Option<String>,
    #[serde(default)]
    pub whole: u8,
    #[serde(default)]
    pub said: Vec<Said>,
    /// With `whole` and not the first: the last messages, told in rows before this one, which may have been lost.
    #[serde(default)]
    pub heard: Vec<(i64, String)>,
    pub hero: Option<Hero>,
    /// Runs along a row of the map: a cell, the ground there, and how long.
    #[serde(default)]
    pub land: Vec<Run>,
    /// The same for the thing remembered on top.
    #[serde(default)]
    pub top: Vec<Run>,
    pub ways: Option<Vec<Stair>>,
    #[serde(default)]
    pub gone: Vec<u16>,
    #[serde(default)]
    pub mon: Vec<Monster>,
    #[serde(default)]
    pub less: Vec<u32>,
    #[serde(default)]
    pub inv: Vec<Thing>,
    /// All that is discovered or named, by look: its kind, or what the hero calls it.
    pub disc: Option<Vec<(i32, Known)>>,
    pub skills: Option<Vec<(u8, u8, u8, u8)>>,
    pub deeds: Option<Deeds>,
    pub over: Option<Vec<(u8, u8, i16, Overview)>>,
}

impl Row {
    /// Reads one line, `None` for one that is no row of the view.
    pub fn read(line: &[u8]) -> Option<Row> {
        // Once a process: rows the rules cannot read fail at every wait.
        static TOLD: Once = Once::new();
        if !line.starts_with(br#"{"k":"view""#) {
            return None;
        }
        let row = serde_json::from_slice::<Row>(line);
        if let Err(why) = &row {
            let row = String::from_utf8_lossy(&line[..line.len().min(200)]);
            TOLD.call_once(|| tracing::error!(%why, %row, "a row of the player's view was not read"));
        }
        let mut hash = DefaultHasher::new();
        line.hash(&mut hash);
        Some(Row {
            id: hash.finish(),
            ..row.ok()?
        })
    }

    /// Whether it tells that a search found a door or a passage.
    pub fn finds(&self) -> bool {
        let says = |s: &Said| matches!(s, Said::Message(_, text) if text.contains("You find a hidden"));
        self.said.iter().any(says)
    }
}

/// The rows in `text`, a line each.
pub fn rows(text: &[u8]) -> impl Iterator<Item = Row> {
    text.split(|b| *b == b'\n').filter_map(Row::read)
}

/// What the game said, in order.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Said {
    /// A message, and the turn of it.
    Message(i64, String),
    Asked {
        ask: String,
    },
    Menu {
        menu: IgnoredAny,
    },
    Text {
        text: Vec<String>,
    },
    /// Last, as a member that may be missing fits any.
    Picked {
        picked: Option<Vec<u32>>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(from = "RawRun")]
pub struct Run {
    pub cell: u16,
    pub what: i32,
    pub length: u16,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawRun {
    Many(u16, i32, u16),
    One(u16, i32),
}

impl From<RawRun> for Run {
    fn from(r: RawRun) -> Run {
        let (cell, what, length) = match r {
            RawRun::Many(cell, what, length) => (cell, what, length),
            RawRun::One(cell, what) => (cell, what, 1),
        };
        Run { cell, what, length }
    }
}

/// The status line, and what the hero knows of itself: only what changed of it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Hero {
    pub x: Option<u8>,
    pub y: Option<u8>,
    pub dn: Option<u8>,
    pub dl: Option<u8>,
    pub dep: Option<i16>,
    pub hp: Option<i32>,
    pub hpmax: Option<i32>,
    pub ac: Option<i32>,
    pub xl: Option<u8>,
    pub hs: Option<u8>,
    pub cap: Option<u8>,
    pub cond: Option<u32>,
    pub poly: Option<i16>,
    pub invis: Option<u8>,
    /// The cell of the monster that holds it, 0 for none or one unseen.
    pub held: Option<u16>,
    pub swallowed: Option<u8>,
    pub align: Option<i8>,
}

/// A staircase or a ladder on the map, and where it goes once that is known.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Stair {
    pub i: u16,
    #[serde(default)]
    pub up: u8,
    #[serde(default)]
    pub ladder: u8,
    pub to: Option<(u8, u8)>,
}

/// A monster on show, as a look tells it, by its cell.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Monster {
    pub i: u16,
    pub mnum: Option<Species>,
    pub tame: u8,
    pub peace: u8,
    /// It cannot move, sleeps, or meditates.
    pub stuck: u8,
    pub asleep: u8,
    pub waits: u8,
    /// It holds the hero.
    pub holds: u8,
    /// The number the hero is warned by, of one it does not see.
    pub warn: Option<u8>,
    /// Whose a priest or an Angel is, once the name tells it. A high priest's does on the Astral Plane only beside the hero.
    pub god: Option<Side>,
}

/// An alignment, by the game's word.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Chaotic,
    Neutral,
    Lawful,
    #[serde(other)]
    None,
}

impl Side {
    /// The game's number for it.
    pub fn number(self) -> Option<i8> {
        match self {
            Side::Chaotic => Some(-1),
            Side::Neutral => Some(0),
            Side::Lawful => Some(1),
            Side::None => None,
        }
    }
}

impl Monster {
    pub fn at(&self) -> Square {
        Square::of_cell(self.i.into())
    }
}

/// A thing in the pack, by the view's own count of what the hero carried.
#[derive(Clone, Debug, Deserialize)]
pub struct Thing {
    pub n: u32,
    #[serde(rename = "let")]
    pub letter: Option<char>,
    pub name: String,
    /// The symbol of its class.
    pub cls: char,
    /// What it is, once the hero knows.
    pub kind: Option<Kind>,
    /// One number for all that look alike.
    #[serde(default)]
    pub look: Option<u16>,
    #[serde(default = "one")]
    pub quan: u32,
    pub spe: Option<i16>,
    pub bless: Option<i8>,
    #[serde(default)]
    pub erode: u8,
    #[serde(default)]
    pub erode2: u8,
    #[serde(default)]
    pub worn: u32,
    #[serde(default)]
    pub lit: u8,
    #[serde(default)]
    pub greased: u8,
    /// The game's number of the artifact.
    pub art: Option<u8>,
    /// The species of a corpse.
    pub of: Option<Species>,
    #[serde(default)]
    pub contents: Vec<Thing>,
}

fn one() -> u32 {
    1
}

impl Thing {
    /// Its symbol tells it.
    pub fn class(&self) -> Class {
        if let Some(kind) = self.kind {
            return kind.class();
        }
        match self.cls {
            ')' => Class::Weapon,
            '[' => Class::Armor,
            '=' => Class::Ring,
            '"' => Class::Amulet,
            '(' => Class::Tool,
            '%' => Class::Food,
            '!' => Class::Potion,
            '?' => Class::Scroll,
            '+' => Class::Spellbook,
            '/' => Class::Wand,
            '$' => Class::Coin,
            '*' => Class::Gem,
            _ => Class::Other,
        }
    }

    /// How its kind looks: "smoky", "jeweled". Known kinds tell it in the list of discoveries. Nothing, for one not yet seen.
    pub fn looks(&self) -> &'static str {
        self.look.map_or("", |l| Kind(l).info().look)
    }

    /// The name of an artifact that a rule asks for (`artilist.h`), "another" for any other.
    pub fn artifact(&self) -> Option<&'static str> {
        let relics = Role::ALL.iter().map(|r| r.info().relic);
        let mut known = ["Excalibur", "Grayswandir", "Frost Brand"].into_iter().chain(relics);
        self.art?;
        Some(known.find(|a| self.name.contains(a)).unwrap_or("another"))
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Known {
    Kind(Kind),
    Called(String),
}

#[derive(Clone, Debug, Deserialize)]
pub struct Deeds {
    pub wishes: u32,
    pub achieve: Vec<i8>,
    pub genocided: Vec<Species>,
}

/// What the overview says of a level: its notes by name, such as `castle` or `valley`, and how many fountains, thrones and the like
/// were seen there.
pub type Overview = BTreeMap<String, serde_json::Value>;
