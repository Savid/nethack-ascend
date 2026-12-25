//! Which level the hero stands on. The status line tells its depth and, in some branches, no more; the rest follows from how the
//! hero came, or is read from the overview (`^O`).

use nethack::geom::{Branch, Place};

/// What the overview tells.
#[derive(Clone, Debug, Default)]
pub struct Overview {
    /// The level the hero is on.
    pub here: Option<Place>,
    /// The first depth of each branch it tells of.
    pub first: Vec<(Branch, i16)>,
    /// The levels it notes something of that a row tells too, each with the note.
    pub notes: Vec<(Place, &'static str)>,
}

/// What it says of a level, and what a row calls that.
const NOTES: [(&str, &str); 7] = [
    ("Oracle of Delphi", "oracle"),
    ("The castle", "castle"),
    ("Valley of the Dead", "valley"),
    ("Moloch's Sanctum", "msanctum"),
    ("Gateway to Moloch's Sanctum", "vibrating_square"),
    ("Given quest by", "questing"),
    ("Summoned by", "summons"),
];

const NAMES: [(&str, Branch); 9] = [
    ("The Dungeons of Doom", Branch::Doom),
    ("Gehennom", Branch::Gehennom),
    ("The Gnomish Mines", Branch::Mines),
    ("The Quest", Branch::Quest),
    ("Sokoban", Branch::Sokoban),
    ("Fort Ludios", Branch::Ludios),
    ("Vlad's Tower", Branch::Vlad),
    ("The Elemental Planes", Branch::Planes),
    ("The Tutorial", Branch::Tutorial),
];

/// The number of the level a branch is entered at, from its top.
fn entry(b: Branch) -> i16 {
    match b {
        Branch::Sokoban => 4,
        Branch::Vlad => 3,
        _ => 1,
    }
}

fn branch(name: &str) -> Option<Branch> {
    let name = name.trim();
    NAMES
        .iter()
        .find(|(n, _)| *n == name || n.strip_prefix("The ") == name.strip_prefix("the ").or(Some(name)))
        .map(|(_, b)| *b)
}

fn number(words: &str) -> Option<i16> {
    let start = words.find(|c: char| c.is_ascii_digit() || c == '-')?;
    let end = words[start + 1..]
        .find(|c: char| !c.is_ascii_digit())
        .map_or(words.len(), |i| i + start + 1);
    words[start..end].parse().ok()
}

/// The level of a branch at a depth.
fn on(of: Branch, depth: i16, first: Option<i16>) -> Place {
    Place::new(of, u8::try_from(depth - first.unwrap_or(1) + 1).unwrap_or(1))
}

impl Overview {
    pub fn read(lines: &[String]) -> Overview {
        let mut all = Overview::default();
        // The branch whose levels are listed, its first depth, and the depth of the level listed last.
        let (mut of, mut first, mut depth) = (Branch::Doom, None, 0);
        for line in lines {
            let text = line.trim();
            let head = text
                .split_once(": ")
                .map_or(text.trim_end_matches(':'), |(head, _)| head);
            if let Some(b) = branch(head).filter(|_| text.contains(':') && !text.starts_with("Level ")) {
                of = b;
                let levels = text.split_once(": levels ").and_then(|(_, n)| number(n));
                first = match b {
                    // It counts these from 1.
                    Branch::Quest | Branch::Ludios => None,
                    _ => levels.map(|n| if text.contains(" up to ") { n - entry(b) + 1 } else { n }),
                };
                all.first.extend(first.map(|n| (b, n)));
                continue;
            }
            if let Some((level, rest)) = text.strip_prefix("Level ").and_then(|t| t.split_once(':')) {
                depth = level.parse().unwrap_or(0);
                if first.is_none() && !matches!(of, Branch::Quest | Branch::Ludios) {
                    // It names no range until the hero went past the level it came in by.
                    first = Some(depth - entry(of) + 1);
                    all.first.extend(first.map(|n| (of, n)));
                }
                if rest.contains("<- You are here") {
                    all.here = Some(on(of, depth, first));
                }
                continue;
            }
            if let Some((_, note)) = NOTES.iter().find(|(words, _)| text.starts_with(words)) {
                all.notes.push((on(of, depth, first), note));
            }
        }
        all
    }
}

/// What the status line calls the level.
pub enum Label {
    /// A level of a branch it names, or of a plane.
    Is(Place),
    /// Only its depth.
    Depth(i16),
}

pub fn label(location: &str) -> Option<Label> {
    let of = |b, l| Some(Label::Is(Place::new(b, l)));
    if let Some(n) = location.strip_prefix("Dlvl:") {
        return n.trim().parse().ok().map(Label::Depth);
    }
    if let Some(n) = location.strip_prefix("Home ") {
        return of(Branch::Quest, n.trim().parse().ok()?);
    }
    if let Some(n) = location.strip_prefix("Tutorial:") {
        return of(Branch::Tutorial, n.trim().parse().ok()?);
    }
    match location.trim() {
        "Fort Ludios" => of(Branch::Ludios, 1),
        "Earth" => of(Branch::Planes, 5),
        "Air" => of(Branch::Planes, 4),
        "Fire" => of(Branch::Planes, 3),
        "Water" => of(Branch::Planes, 2),
        "Astral Plane" => of(Branch::Planes, 1),
        _ => None,
    }
}
