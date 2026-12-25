//! All that was told of a run, in a file: a line for each event, of which any theme draws the run again.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Error, Result, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use super::story::{COLS, Event, Glyph, Hero, Screen, Who, blank};

/// What a row of a screen shows from a column on: the characters, and the ink of each as a letter, a large one where it is reversed.
/// A number behind a letter says for how many characters it holds.
type Row = (usize, usize, String, String);

#[derive(Serialize, Deserialize)]
struct Line<E> {
    at: f64,
    event: E,
    /// The rows of the screen that differ from the last one of whoever played or, if not `own`, from the last one of all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    rows: Vec<Row>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    own: bool,
}

/// The screens that the next one is told by.
struct Last {
    any: Screen,
    own: HashMap<Option<Who>, Screen>,
}

impl Last {
    fn new() -> Last {
        Last {
            any: blank(),
            own: HashMap::new(),
        }
    }

    /// Forgets the screens of who plays no more.
    fn forget(&mut self, event: &Event) {
        if let Event::Died { who, .. } | Event::Back(who) | Event::Dropped(who) | Event::Kept(who) = event {
            self.own.remove(&Some(*who));
        }
    }
}

fn letter(glyph: &Glyph) -> char {
    char::from(if glyph.reversed { b'A' } else { b'a' } + glyph.ink)
}

/// The rows that are not as they were.
fn changed(now: &Screen, was: &Screen) -> Vec<Row> {
    let mut rows = Vec::new();
    for (y, (now, was)) in now.iter().zip(was.iter()).enumerate() {
        let differs = |x: &usize| now[*x] != was[*x];
        let Some(from) = (0..COLS).find(differs) else { continue };
        let to = (0..COLS).rfind(differs).unwrap_or(from);
        let mut inks = String::new();
        for run in now[from..=to].chunk_by(|a, b| letter(a) == letter(b)) {
            inks.push(letter(&run[0]));
            if run.len() > 1 {
                inks.push_str(&run.len().to_string());
            }
        }
        rows.push((y, from, now[from..=to].iter().map(|g| g.ch).collect(), inks));
    }
    rows
}

fn change(screen: &mut Screen, rows: &[Row]) -> Option<()> {
    for (y, from, text, inks) in rows {
        let mut inks = inks.chars().peekable();
        let mut left = (0, '\0');
        for (x, ch) in (*from..).zip(text.chars()) {
            if left.0 == 0 {
                left.1 = inks.next()?;
                while let Some(digit) = inks.peek().and_then(|c| c.to_digit(10)) {
                    left.0 = left.0 * 10 + digit;
                    inks.next();
                }
                left.0 = left.0.max(1);
            }
            left.0 -= 1;
            *screen.get_mut(*y)?.get_mut(x)? = Glyph {
                ch,
                ink: (left.1.to_ascii_lowercase() as u8)
                    .checked_sub(b'a')
                    .filter(|ink| *ink <= 16)?,
                reversed: left.1.is_ascii_uppercase(),
            };
        }
    }
    Some(())
}

pub struct Record {
    file: BufWriter<File>,
    last: Last,
    /// What was worn and what was wanted, which are told over and over.
    same: [String; 2],
}

impl Record {
    pub fn create(at: &Path, hero: &Hero) -> Result<Record> {
        let mut file = BufWriter::new(File::create(at)?);
        writeln!(file, "{}", serde_json::to_string(hero)?)?;
        Ok(Record {
            file,
            last: Last::new(),
            same: Default::default(),
        })
    }

    pub fn note(&mut self, at: f64, event: &Event) -> Result<()> {
        let again = match event {
            Event::Worn(_) => Some(0),
            Event::Wants { .. } => Some(1),
            _ => None,
        };
        if let Some(kind) = again {
            let text = serde_json::to_string(event)?;
            if self.same[kind] == text {
                return Ok(());
            }
            self.same[kind] = text;
        }
        self.last.forget(event);
        let (mut rows, mut own) = (Vec::new(), false);
        if let Event::Played { who, screen, .. } = event {
            rows = changed(screen, &self.last.any);
            if let Some(was) = self.last.own.get(who) {
                let to_own = changed(screen, was);
                let size = |rows: &[Row]| rows.iter().map(|r| 12 + r.2.len() + r.3.len()).sum::<usize>();
                if size(&to_own) < size(&rows) {
                    (rows, own) = (to_own, true);
                }
            }
            self.last.any.clone_from(screen);
            self.last.own.insert(*who, screen.clone());
        }
        let at = (at * 1000.0).round() / 1000.0;
        serde_json::to_writer(&mut self.file, &Line { at, event, rows, own })?;
        self.file.write_all(b"\n")
    }
}

/// What a record holds. It is kept for good: whoever reads one draws it, and ends.
pub fn read(text: String) -> Result<(Hero, Vec<(f64, Event)>)> {
    // The last line of a run that was killed, or whose disk was full, may be cut off.
    let whole = text.rfind('\n').map_or(text.len(), |end| end + 1);
    let mut lines = Box::leak(text.into_boxed_str())[..whole].lines();
    let hero = serde_json::from_str(lines.next().unwrap_or_default())?;
    let (mut last, mut told) = (Last::new(), Vec::new());
    for line in lines {
        let Line {
            at,
            mut event,
            rows,
            own,
        }: Line<Event> = serde_json::from_str(line)?;
        last.forget(&event);
        if let Event::Played { who, screen, .. } = &mut event {
            let was = if own { last.own.get(who) } else { None };
            screen.clone_from(was.unwrap_or(&last.any));
            change(screen, &rows).ok_or_else(|| Error::other(format!("no screen is so: {line}")))?;
            last.any.clone_from(screen);
            last.own.insert(*who, screen.clone());
        }
        told.push((at, event));
    }
    Ok((hero, told))
}
