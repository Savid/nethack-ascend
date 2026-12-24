//! What a step answered, read whole: the reader's reply, and the rows of the player's view.

use std::fmt;

use serde::Deserialize;

use super::seen::{self, Row};
use crate::data::Species;
use crate::geom::{CELLS, COLS, ROWS, Shown, Square};
use crate::machine;
use crate::text::{Conditions, Hunger, Load};

/// A step's answer.
#[derive(Clone, Debug)]
pub struct Answer {
    pub outcome: Outcome,
    /// The reader's version.
    pub reader: String,
    pub view: View,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// Nothing happened: the reader refused the command or it failed. The view's text says why.
    Failed,
    /// It stopped before its end.
    Short,
    /// The game is over.
    Over(Death),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Death {
    Ascended,
    /// The game's own words for it, when it gave any.
    Died(Option<String>),
    /// The terminal closed.
    Closed,
}

/// A step whose answer says nothing of the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// The reader answered nothing, or with a failure of its own. The game may have played on: look.
    Silent(String),
    /// The reader does not take such a request, so nothing was played.
    Malformed(String),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unread::Silent(why) => write!(f, "the reader gave no answer: {why}"),
            Unread::Malformed(why) => write!(f, "the reader took no such request: {why}"),
        }
    }
}

/// What the reply showed. A menu or a text drawn over the map leaves `status`, `at` and the monsters out.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// The whole of it as words.
    pub text: String,
    pub status: Option<Status>,
    pub at: Option<Square>,
    /// What lies underfoot.
    pub here: Option<String>,
    /// The question the game waits on.
    pub prompt: Option<String>,
    pub messages: Vec<String>,
    /// Nearest first.
    pub monsters: Vec<Monster>,
    pub items: Vec<Thing>,
    /// Doors, stairs, altars and other features.
    pub features: Vec<Thing>,
    /// The prompts the keys passed, each with the key that answered it.
    pub answered: Vec<(String, String)>,
    pub report: Option<Report>,
    pub engulfed: bool,
}

/// The status line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub turn: i64,
    pub hp: i32,
    pub hp_max: i32,
    pub ac: i32,
    /// None in another monster's form.
    pub xl: Option<u8>,
    pub hunger: Hunger,
    pub load: Load,
    pub conditions: Conditions,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monster {
    pub species: Option<Species>,
    /// The game's words for it: "peaceful watchman", "Vlad the Impaler, meditating".
    pub name: String,
    pub glyph: char,
    pub at: Square,
    pub mood: Mood,
    /// Asleep, meditating or held.
    pub still: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Hostile,
    Peaceful,
    Tame,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thing {
    pub glyph: char,
    pub label: String,
    pub at: Square,
    /// Steps there by the reader's own route, `None` when it knows none.
    pub steps: Option<u32>,
}

/// How a walk, rest, fight or send went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub done: bool,
    pub steps: u32,
    pub turns: Option<i64>,
    pub stops: Vec<Stop>,
}

/// Why a command stopped short.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    Message,
    Condition,
    Status,
    /// HP came to its most.
    Healed,
    Monster,
    Prompt,
    /// It passed no game time.
    NoTime,
    NoEffect,
    Terrain,
    StairsDown,
    StepLimit,
    Refused,
    Blocked,
    /// The hero is not where the route put it.
    OffRoute,
    NoRoute,
    NoFrontier,
    NoTarget,
    Engulfed,
    Released,
    LowHp,
    /// Keys were left unsent, for a guarded prompt or for want of the prompt they belong to.
    Unsent,
    Other(String),
}

impl Stop {
    fn read(why: String) -> Stop {
        const WORDS: [(&str, Stop); 28] = [
            ("a message appeared", Stop::Message),
            ("a condition changed", Stop::Condition),
            ("the status line changed", Stop::Status),
            ("HP became full", Stop::Healed),
            ("HP is full", Stop::Healed),
            ("a monster came", Stop::Monster),
            ("a prompt opened", Stop::Prompt),
            ("no time passed", Stop::NoTime),
            ("nothing changed", Stop::NoEffect),
            ("new terrain", Stop::Terrain),
            ("the corridor", Stop::Terrain),
            ("down stairs came", Stop::StairsDown),
            ("it reached its step limit", Stop::StepLimit),
            ("a leg took no step", Stop::NoEffect),
            ("step ", Stop::Refused),
            ("wet step ", Stop::Refused),
            ("the known route to", Stop::Blocked),
            ("the hero left the route", Stop::OffRoute),
            ("the hero did not arrive", Stop::OffRoute),
            ("no known route", Stop::NoRoute),
            ("no route", Stop::NoRoute),
            ("every known route", Stop::NoRoute),
            ("no frontier", Stop::NoFrontier),
            ("no monster is shown", Stop::NoTarget),
            ("another monster", Stop::NoTarget),
            ("the hero was engulfed", Stop::Engulfed),
            ("the hero was released", Stop::Released),
            ("HP ", Stop::LowHp),
        ];
        match WORDS.iter().find(|(w, _)| why.starts_with(w)) {
            Some((_, stop)) => stop.clone(),
            None if why.contains("unsent") || why.contains("not sent") => Stop::Unsent,
            None => Stop::Other(why),
        }
    }
}

#[derive(Deserialize)]
struct Raw {
    code: i32,
    text: String,
    #[serde(default)]
    facts: Facts,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Facts {
    reader: String,
    turn: Option<i64>,
    hp: Option<i32>,
    hpmax: Option<i32>,
    xl: Option<u8>,
    ac: Option<i32>,
    pos: Option<Shown>,
    here: Option<String>,
    prompt: Option<String>,
    msgs: Vec<String>,
    monsters: Vec<RawMonster>,
    items: Vec<RawThing>,
    seen: Vec<RawThing>,
    answered: Vec<RawAnswered>,
    report: Option<RawReport>,
    end: Option<RawEnd>,
}

#[derive(Deserialize)]
struct RawMonster {
    #[serde(default)]
    name: String,
    glyph: char,
    x: u8,
    y: u8,
    #[serde(default)]
    pet: bool,
}

#[derive(Deserialize)]
struct RawThing {
    glyph: char,
    label: String,
    x: u8,
    y: u8,
    steps: Option<u32>,
}

#[derive(Deserialize)]
struct RawAnswered {
    prompt: String,
    key: String,
}

#[derive(Deserialize)]
struct RawReport {
    done: bool,
    stopped: Vec<String>,
    steps: u32,
    turns: Option<i64>,
}

#[derive(Deserialize)]
struct RawEnd {
    death: Option<String>,
    lines: Vec<String>,
}

/// Leads the text of a failure of the reader's own, not the game's.
const READER: &str = "screen: ";

impl Answer {
    /// Reads a step's answer: the reader's JSON, and the rows of the player's view.
    pub fn read(r: &machine::Reply) -> Result<Answer, Unread> {
        let mut raw: Raw = serde_json::from_slice(&r.stdout).map_err(|e| {
            Unread::Silent(format!(
                "code {}, {e}: {}",
                r.code,
                String::from_utf8_lossy(&r.stderr).chars().take(300).collect::<String>()
            ))
        })?;
        if raw.text.starts_with(READER) {
            return Err(Unread::Silent(raw.text));
        }
        let outcome = match raw.code {
            0 => Outcome::Done,
            2 => Outcome::Short,
            3 => Outcome::Over(death(&raw.facts)),
            4 => Outcome::Over(Death::Closed),
            64 => return Err(Unread::Malformed(raw.text)),
            _ => Outcome::Failed,
        };
        let reader = std::mem::take(&mut raw.facts.reader);
        Ok(Answer {
            outcome,
            reader,
            view: View::read(raw.text, raw.facts),
            rows: seen::rows(&r.rows).collect(),
        })
    }
}

fn death(f: &Facts) -> Death {
    let said = |l: &String| l.starts_with("You ascend to the status of") || l.to_lowercase().contains("ascended");
    let end = f.end.as_ref();
    let lines = end.map_or(&[][..], |e| &e.lines);
    let death = end.and_then(|e| e.death.clone());
    // Stock carves no tombstone for an ascension.
    if f.msgs.iter().chain(lines).chain(&death).any(said) {
        return Death::Ascended;
    }
    Death::Died(death)
}

impl View {
    fn read(text: String, f: Facts) -> View {
        let line = crate::text::status_line(&text).unwrap_or_default();
        let conditions = Conditions::of_words(line);
        let status = f.turn.zip(f.hp).zip(f.hpmax).map(|((turn, hp), hp_max)| Status {
            turn,
            hp,
            hp_max,
            ac: f.ac.unwrap_or(10),
            xl: f.xl,
            hunger: Hunger::of_words(line),
            load: Load::of_words(line),
            conditions,
        });
        // The game then draws and names every monster as another, and highlights no pet.
        let hallucinating = conditions.has(Conditions::HALLUCINATING);
        let monsters = f
            .monsters
            .into_iter()
            .map(|m| Monster::read(m, hallucinating))
            .collect();
        let thing = |t: RawThing| Thing {
            glyph: t.glyph,
            label: t.label,
            at: Shown { x: t.x, y: t.y }.square(),
            steps: t.steps,
        };
        View {
            status,
            at: f.pos.map(Shown::square),
            here: f.here,
            prompt: f.prompt,
            messages: f.msgs,
            monsters,
            items: f.items.into_iter().map(thing).collect(),
            features: f.seen.into_iter().map(thing).collect(),
            answered: f.answered.into_iter().map(|a| (a.prompt, a.key)).collect(),
            report: f.report.map(|r| Report {
                done: r.done,
                steps: r.steps,
                turns: r.turns,
                stops: r.stopped.into_iter().map(Stop::read).collect(),
            }),
            engulfed: false,
            text,
        }
    }

    /// Whether the keys answered a prompt whose text holds `prompt`: the only proof that they reached it, rather than
    /// running as commands.
    pub fn answered(&self, prompt: &str) -> bool {
        self.answered.iter().any(|(p, _)| p.contains(prompt))
    }

    pub fn stopped(&self, by: &Stop) -> bool {
        self.report.as_ref().is_some_and(|r| r.stops.contains(by))
    }

    /// The lines of the menu drawn over the map, each with the key that picks it.
    pub fn menu(&self) -> Vec<(char, &str)> {
        // It is drawn from one column on, which its last line shows: "(end)", or "(1 of 2)".
        let lines: Vec<&str> = self
            .text
            .lines()
            .skip_while(|l| !l.starts_with("screen (menu)"))
            .collect();
        // One as tall as the screen ends on the status line, which the text sets apart. Its title is then on the top line, which
        // the map never uses.
        let title = || {
            lines
                .get(1)
                .filter(|_| lines.len() > 20)
                .map(|l| l.len() - l.trim_start().len())
        };
        // A candelabrum's "(0 of 7 candles attached)" ends its own line so.
        let end = |l: &&str| {
            let at = l.rfind('(')?;
            let pages = l[at + 1..].strip_suffix(')')?.split_once(" of ");
            let number = |n: &str| n.parse::<u8>().is_ok();
            (l[at..] == *"(end)" || pages.is_some_and(|(a, b)| number(a) && number(b))).then_some(at)
        };
        let Some(col) = lines.iter().find_map(end).or_else(title) else {
            return Vec::new();
        };
        let row = |l: &&'_ str| -> Option<(char, usize)> {
            let row = l.get(col..)?;
            let mut c = row.chars();
            let key = c.next()?;
            let mark = (c.next()? == ' ').then(|| c.next())??;
            (key != ' ' && "-+*#".contains(mark) && c.next() == Some(' ')).then_some((key, col + 4))
        };
        lines
            .into_iter()
            .filter_map(|l| row(&l).map(|(k, at)| (k, &l[at..])))
            .collect()
    }

    /// The key of the menu's line for the thing of a name. One too long for the screen is cut at its edge.
    pub fn listed(&self, name: &str) -> Option<char> {
        const WIDE: usize = 60;
        let menu = self.menu();
        let whole = menu.iter().find(|(_, n)| *n == name);
        let cut = || menu.iter().find(|(_, n)| n.len() >= WIDE && name.starts_with(n));
        whole.or_else(cut).map(|(key, _)| *key)
    }

    /// The map as drawn, a character a cell, blank where unseen or outside the part the text shows. `None` when something
    /// is drawn over it.
    pub fn map(&self) -> Option<Drawn> {
        let lines: Vec<&str> = self.text.lines().collect();
        // Two ruler lines, tens over units, come before the rows, each led by its number.
        let top = lines.windows(2).position(|w| {
            let units = w[1].strip_prefix("   ").unwrap_or_default();
            w[0].starts_with("   ") && !units.is_empty() && units.bytes().all(|b| b.is_ascii_digit())
        })?;
        let left: usize = lines[top].split_whitespace().next()?.parse().ok()?;
        let mut cells = vec![' '; CELLS];
        for line in &lines[top + 2..] {
            let Some((y, row)) = line
                .split_at_checked(3)
                .and_then(|(n, row)| Some((n.trim().parse::<usize>().ok()?, row)))
            else {
                break;
            };
            for (i, c) in row.chars().enumerate() {
                // The reader's square is the game's one to the left and one down.
                let (x, y) = (left + i + 1, y.wrapping_sub(1));
                if x < COLS && y < ROWS {
                    cells[y * COLS + x] = c;
                }
            }
        }
        Some(Drawn(cells))
    }
}

/// The map as a view draws it.
#[derive(Clone, Debug)]
pub struct Drawn(Vec<char>);

impl Drawn {
    pub fn at(&self, s: Square) -> char {
        self.0[s.cell()]
    }
}

impl Monster {
    fn read(m: RawMonster, hallucinating: bool) -> Monster {
        let at = Shown { x: m.x, y: m.y }.square();
        let (name, note) = m.name.split_once(", ").unwrap_or((&m.name, ""));
        let mut mood = if m.pet { Mood::Tame } else { Mood::Hostile };
        let mut bare = name;
        while let Some((word, rest)) = bare.split_once(' ') {
            match word {
                "peaceful" => mood = Mood::Peaceful,
                "tame" => mood = Mood::Tame,
                "invisible" | "saddled" | "leashed" => {}
                _ => break,
            }
            bare = rest;
        }
        let bare = bare
            .split(" called ")
            .next()
            .unwrap_or_default()
            .split(" named ")
            .next()
            .unwrap_or_default();
        let species = match (hallucinating, m.name.is_empty(), m.glyph) {
            (true, ..) => None,
            // An `n` no look has named yet: treat it as the thief it is.
            (_, true, 'n') => Some(Species::WATER_NYMPH),
            _ => Species::named(bare).or_else(|| Species::named(bare.split(" of ").next()?)),
        };
        Monster {
            species,
            glyph: m.glyph,
            at,
            mood: if hallucinating && !m.pet { Mood::Hostile } else { mood },
            still: ["meditating", "asleep", "can't move", "paralyzed"]
                .iter()
                .any(|w| note.contains(w)),
            name: m.name,
        }
    }
}
