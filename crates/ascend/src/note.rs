//! What is left of a game that was not won: a short text for whoever looks into why, which its player may send on. It names nobody, and
//! ascend itself sends it nowhere.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::io::Result;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use engine::log::Row;
use serde::Deserialize;

use crate::fetch::home;
use crate::watch::cause;

#[derive(Default)]
pub struct Note(Mutex<Stood>);

/// The run's game, and what was tried since it last came further than any before.
#[derive(Default)]
struct Stood {
    unit: String,
    last: Standing,
    /// The furthest it came, and when.
    best: Standing,
    since: Duration,
    now: Duration,
    /// How many sets of copies were made, by what for, and how many copies those were.
    sets: BTreeMap<String, usize>,
    made: usize,
    /// What the copies died of.
    died: BTreeMap<String, usize>,
    /// Why the rules had no good move.
    said: BTreeMap<String, usize>,
    /// Why the system made none of the last copies that were asked of it.
    refused: Option<String>,
    /// How the games ended that were given up for an earlier moment, from the start.
    lost: BTreeMap<String, usize>,
}

/// Where a game stands. A rank tells how far on it is.
#[derive(Clone, Default, Deserialize)]
struct Standing {
    rank: Vec<i64>,
    summary: String,
}

#[derive(Deserialize)]
struct Copies {
    purpose: String,
    made: usize,
}

#[derive(Deserialize)]
struct Stuck {
    why: String,
}

#[derive(Deserialize)]
struct Back {
    outcome: String,
}

/// Puts it with the record of the attempt or, where none is kept, in the player's home in place of the last one.
pub fn keep(record: Option<&Path>, text: &str) -> Result<PathBuf> {
    let dir = record.map_or_else(home, |dir| Ok(dir.to_owned()))?;
    std::fs::create_dir_all(&dir)?;
    let at = dir.join("not-won.txt");
    std::fs::write(&at, text)?;
    Ok(at)
}

impl Note {
    fn stood(&self) -> MutexGuard<'_, Stood> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes in what the engine tells of the attempt.
    pub fn hears(&self, row: &Row) {
        let mut s = self.stood();
        s.now = row.at;
        s.hears(&row.unit, row.kind, &row.row);
    }

    /// A copy's hero died, by these words of the game.
    pub fn died(&self, end: &str) {
        *self.stood().died.entry(cause(end)).or_default() += 1;
    }

    /// The system was asked for copies, and made them or said why not.
    pub fn copies<T>(&self, made: &Result<T>) {
        self.stood().refused = made.as_ref().err().map(|e| match e.raw_os_error() {
            Some(libc::EAGAIN) => format!("no more processes may be made: {e}"),
            _ => e.to_string(),
        });
    }

    /// What kept it from making copies, up to the end.
    pub fn refused(&self) -> Option<String> {
        self.stood().refused.clone()
    }

    /// All of it, of a game that `hero` played for so many seconds, and why it ended.
    pub fn text(&self, hero: &str, took: f64, cpus: usize, why: &str) -> String {
        let s = self.stood();
        let mut text = format!(
            "ascend {} did not win this game in {took:.1} s on {cpus} CPUs: {why}\n",
            env!("CARGO_PKG_VERSION")
        );
        let mut line = |name: &str, what: String| {
            if !what.is_empty() {
                let _ = writeln!(text, "{name:<11}{what}");
            }
        };
        line("hero", hero.to_owned());
        line("stands at", s.last.summary.clone());
        line("furthest", s.best.summary.clone());
        line("no further", format!("for {} s", (s.now - s.since).as_secs()));
        line("copies", format!("{} since then, in sets{}", s.made, counted(&s.sets)));
        line("refused", s.refused.clone().unwrap_or_default());
        line(
            "died",
            format!("{}{}", s.died.values().sum::<usize>(), counted(&s.died)),
        );
        line("rules said", counted(&s.said).trim_start_matches(": ").to_owned());
        line(
            "went back",
            format!("{}{}", s.lost.values().sum::<usize>(), counted(&s.lost)),
        );
        text
    }
}

impl Stood {
    fn hears(&mut self, unit: &str, kind: &str, row: &str) {
        match kind {
            "seat" => unit.clone_into(&mut self.unit),
            "progress" if unit == self.unit => {
                let Ok(stands) = serde_json::from_str::<Standing>(row) else {
                    return;
                };
                if stands.rank > self.best.rank {
                    self.best = stands.clone();
                    self.since = self.now;
                    self.made = 0;
                    self.sets.clear();
                    self.died.clear();
                    self.said.clear();
                }
                self.last = stands;
            }
            "copies" => {
                if let Ok(copies) = serde_json::from_str::<Copies>(row) {
                    self.made += copies.made;
                    *self.sets.entry(copies.purpose).or_default() += 1;
                }
            }
            "stuck" => {
                if let Ok(stuck) = serde_json::from_str::<Stuck>(row) {
                    *self.said.entry(stuck.why).or_default() += 1;
                }
            }
            "respawn" => {
                if let Ok(back) = serde_json::from_str::<Back>(row) {
                    let how = back
                        .outcome
                        .trim_start_matches("restore: ")
                        .trim_start_matches("out of ideas: ");
                    // The rest may be a name that a player gave.
                    let how = how.split(" called ").next().unwrap_or_default();
                    *self.lost.entry(how.to_owned()).or_default() += 1;
                }
            }
            _ => {}
        }
    }
}

/// The commonest of them, each with its number.
fn counted(of: &BTreeMap<String, usize>) -> String {
    const TOLD: usize = 8;
    let mut of: Vec<_> = of.iter().filter(|(what, _)| !what.is_empty()).collect();
    of.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    let of: Vec<String> = of.iter().take(TOLD).map(|(what, n)| format!("{what} ({n})")).collect();
    if of.is_empty() {
        String::new()
    } else {
        format!(": {}", of.join("; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// It tells of the furthest a game came, and not what a player called anything.
    #[test]
    fn it_tells_how_far_it_came_and_names_nobody() {
        let note = Note::default();
        for (kind, row) in [
            ("seat", "{}"),
            ("progress", r#"{"rank":[2],"summary":"far"}"#),
            ("progress", r#"{"rank":[1],"summary":"back"}"#),
            ("respawn", r#"{"outcome":"restore: killed by a dog called Rex"}"#),
        ] {
            note.stood().hears("game-1", kind, row);
        }
        let text = note.text("a hero", 1.0, 4, "no");
        assert!(
            text.contains("stands at  back") && text.contains("furthest   far"),
            "{text}"
        );
        assert!(text.contains("killed by a dog (1)") && !text.contains("Rex"), "{text}");
    }
}
