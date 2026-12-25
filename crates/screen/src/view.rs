//! What a reply shows of the game: its text, which is the status rows, an open prompt, a screen drawn over the map
//! and the map itself, and its facts. And the cache of farlook names.
//!
//! Coordinates are `x,y`: x the terminal column, y the terminal row.

use std::fmt::{Arguments, Write};

use crate::glyphs::{Shade, feature_name};
use crate::level::{Ground, Level, Paths};
use crate::observe::{Entity, EntityKind, Memory};
use crate::screen::{Phase, View, strip_more};
use crate::types::{
    Answered, COLS, Facts, MAP_BOTTOM, MAP_TOP, Monster, Place, Pos, ROWS, Report, SquareSet,
};

/// Most monsters named by farlook in one look.
pub const FARLOOKS: usize = 8;
/// The refusal for a map drawn with non-ASCII symbols.
pub const ASCII: &str = "the map holds non-ASCII symbols: the reader reads the default ASCII symbol set, so turn \
                         off DECgraphics, IBMgraphics and other symsets";

/// What a farlook name is kept under: the level, and the monster's square, glyph, colour and pet highlight.
type Key = (u16, Pos, char, Shade, bool);

fn key_of(level: u16, entity: &Entity) -> Key {
    (level, entity.pos, entity.glyph, entity.shade, entity.pet)
}

/// Farlook names. One lasts while its monster stays on its square looking the same.
#[derive(Clone, Default)]
pub struct Names(Vec<(Key, String)>);

/// Whether farlook names `entity`: a monster other than a long worm's tail.
fn nameable(entity: &Entity) -> bool {
    entity.kind == EntityKind::Monster && entity.glyph != '~'
}

impl Names {
    /// The kept name for `entity` on `level`.
    pub fn get(&self, level: u16, entity: &Entity) -> Option<&str> {
        let key = key_of(level, entity);
        let (_, name) = self.0.iter().find(|(k, _)| *k == key)?;
        Some(name)
    }

    /// Keeps the names whose monster is still in `entities` on `level`.
    pub fn retain_visible(&mut self, level: u16, entities: &[Entity]) {
        self.0.retain(|(key, _)| {
            entities
                .iter()
                .any(|entity| nameable(entity) && key_of(level, entity) == *key)
        });
    }

    pub fn insert(&mut self, level: u16, entity: &Entity, name: String) {
        let key = key_of(level, entity);
        self.0.retain(|(k, _)| *k != key);
        self.0.push((key, name));
    }

    /// The unnamed monsters in `entities`, nearest to `hero` first, at most `FARLOOKS`.
    pub fn unnamed(&self, level: u16, hero: Pos, entities: &[Entity]) -> Vec<Entity> {
        let mut out = entities.to_vec();
        out.retain(|entity| nameable(entity) && self.get(level, entity).is_none());
        out.sort_by_key(|entity| entity.pos.chebyshev(hero));
        out.truncate(FARLOOKS);
        out
    }
}

/// Everything a view is rendered from: the screen, memory, the kept farlook names, the messages written since the
/// last reply, how the command went and the prompts its keys passed.
pub struct Scene<'a> {
    pub view: &'a View,
    pub memory: &'a Memory,
    pub names: &'a Names,
    pub fresh: &'a [String],
    pub report: Option<Report>,
    pub answered: &'a [Answered],
}

/// Routes from the hero over `ground`: the entities in view, the squares monsters and unseen things
/// other than the pet hold, and the routes around them.
#[derive(Clone, Default)]
pub struct Routes {
    pub entities: Vec<Entity>,
    pub occupied: SquareSet,
    pub paths: Paths,
    ground: Ground,
    /// The hero the last search ran from, for a later search around more squares (see avoiding).
    hero: Option<Pos>,
    avoided: Paths,
}

impl Routes {
    /// Takes the entities of `view` and routes from its hero around them over `ground`. A route step
    /// into the highlighted pet swaps places with it, so the pet blocks nothing.
    #[allow(clippy::wrong_self_convention)] // The hero is where the routes start, not what they are made of.
    pub fn from_hero(&mut self, memory: &Memory, view: &View, ground: Ground) {
        memory.entities(view, &mut self.entities);
        self.occupied.clear();
        for entity in &self.entities {
            if matches!(entity.kind, EntityKind::Monster | EntityKind::Unseen) && !entity.pet {
                self.occupied.insert(entity.pos);
            }
        }
        self.ground = ground;
        self.hero = view.hero;
        if let (Some(level), Some(hero)) = (memory.current(), view.hero) {
            level.paths(hero, &self.occupied, ground, &mut self.paths);
        }
    }

    /// The routes of the last search from the hero around `avoid` as well as around the monsters, or `None` when
    /// `avoid` is empty, when `goal` is itself one of its squares, or when no level or hero is known. The caller
    /// names squares the reader cannot know to keep out of: a monster's reach, a row of trap doors, a crowded
    /// stair. Searched afresh each call, since the caller may name different squares each time.
    pub fn avoiding(&mut self, memory: &Memory, goal: Pos, avoid: &SquareSet) -> Option<&Paths> {
        if avoid.contains(goal) {
            return None;
        }
        self.around(memory, avoid)
    }

    /// The routes of the last search from the hero around every square of `avoid` as well as around the monsters,
    /// or `None` when `avoid` is empty or no level or hero is known.
    pub fn around(&mut self, memory: &Memory, avoid: &SquareSet) -> Option<&Paths> {
        if avoid.is_empty() {
            return None;
        }
        let (level, hero) = (memory.current()?, self.hero?);
        let mut occupied = self.occupied.clone();
        for square in avoid.iter() {
            occupied.insert(square);
        }
        level.paths(hero, &occupied, self.ground, &mut self.avoided);
        Some(&self.avoided)
    }

    /// The routes of the last search around avoided squares (see around).
    pub fn avoided(&self) -> &Paths {
        &self.avoided
    }
}

/// Renders views, reusing its route and entity buffers.
#[derive(Clone, Default)]
pub struct Renderer {
    /// The routes the last map view was rendered with.
    pub routes: Routes,
    /// The squares of `items` in the last map view, and its level.
    items: SquareSet,
    level: Option<u16>,
}

/// Starts a new line in `out`, unless it is empty, and writes `line` on it.
fn line(out: &mut String, line: Arguments) {
    if !out.is_empty() {
        out.push('\n');
    }
    let _ = out.write_fmt(line);
}

impl Renderer {
    /// Whether the last map view had an item at `p` on `level`.
    pub fn listed_item(&self, level: u16, p: Pos) -> bool {
        self.level == Some(level) && self.items.contains(p)
    }

    /// The text view and its machine form. Fails with `ASCII` when a shown map holds non-ASCII symbols.
    pub fn render(&mut self, scene: Scene) -> Result<(String, Facts), String> {
        let view = scene.view;
        let phase = view.phase();
        // Pages, menus, end-of-game and unrecognised screens print in full rather than as a map.
        let map_shown = !matches!(
            phase,
            Phase::More | Phase::Menu | Phase::Ended | Phase::Unknown
        );
        let map_rows = &view.rows[MAP_TOP as usize..=MAP_BOTTOM as usize];
        if map_shown && map_rows.iter().any(|row| !row.is_ascii()) {
            return Err(ASCII.to_owned());
        }
        let mut text = String::with_capacity(2048);
        let status = &view.status;
        if status.hp.is_some() {
            for row in [&view.rows[ROWS - 1], &view.rows[ROWS - 2]] {
                line(&mut text, format_args!(""));
                for (i, word) in row.split_whitespace().enumerate() {
                    text.push_str(if i > 0 { " " } else { "" });
                    text.push_str(word);
                }
            }
        }
        let prompt = strip_more(&view.msg).trim();
        // A prompt's text, and on a screen printed in full any line it shows, would repeat what follows. A
        // prompt the keys answered earlier in the same action is no message either.
        let repeats = |message: &String| {
            message.is_empty()
                || phase != Phase::Play && *message == prompt
                || scene.answered.iter().any(|a| a.prompt == *message)
                || !map_shown && view.rows.iter().any(|row| row.trim() == message.trim())
        };
        let mut facts = Facts {
            turn: status.turn,
            hp: status.hp,
            hpmax: status.hpmax,
            xl: status.xl,
            ac: status.ac,
            msgs: scene
                .fresh
                .iter()
                .filter(|m| !repeats(m))
                .cloned()
                .collect(),
            report: scene.report,
            answered: scene.answered.to_vec(),
            end: scene.memory.end().cloned(),
            ..Facts::default()
        };
        if !map_shown {
            line(&mut text, format_args!("screen ({}):", phase.name()));
            let rows = &view.rows[..if status.hp.is_some() { ROWS - 2 } else { ROWS }];
            for row in rows.iter().filter(|row| !row.trim().is_empty()) {
                line(&mut text, format_args!("{}", row.trim_end()));
            }
        }
        if match phase {
            Phase::Ended => view.yn.is_some(),
            Phase::Play | Phase::Menu | Phase::Unknown => false,
            _ => true,
        } {
            facts.prompt = Some(prompt.to_owned());
        }
        facts.pos = view.hero.filter(|_| phase == Phase::Play);
        if let (Some(hero), Some(level), false) = (facts.pos, scene.memory.current(), view.engulfed)
        {
            self.routes.from_hero(scene.memory, view, Ground::Dry);
            facts.here = Some(here(level, hero));
            self.surroundings(level, hero, scene.names, &mut facts);
        }
        if map_shown {
            map_lines(view, &mut text);
        }
        Ok((text, facts))
    }

    /// The monsters around the hero, nearest first, each with its kept name, and the items, nearest by route first.
    fn surroundings(&mut self, level: &Level, hero: Pos, names: &Names, facts: &mut Facts) {
        // A stable sort keeps row-then-column order among monsters at the same distance.
        let entities = &mut self.routes.entities;
        entities.sort_by_key(|entity| entity.pos.chebyshev(hero));
        self.items.clear();
        self.level = Some(level.id);
        for entity in entities.iter() {
            let (glyph, x, y) = (entity.glyph, entity.pos.x, entity.pos.y);
            match entity.kind {
                EntityKind::Monster | EntityKind::Unseen => facts.monsters.push(Monster {
                    name: names.get(level.id, entity).map(str::to_owned),
                    glyph,
                    x,
                    y,
                    pet: entity.pet,
                }),
                EntityKind::Object => {
                    self.items.insert(entity.pos);
                    facts.items.push(Place {
                        glyph,
                        label: if entity.statue { "statue" } else { "" },
                        x,
                        y,
                        steps: self.routes.paths.distance(entity.pos),
                    });
                }
                EntityKind::DoorOrObject => {}
            }
        }
        facts
            .items
            .sort_by_key(|item| (item.steps.is_none(), item.steps, item.y, item.x));
    }
}

/// Appends the column ruler for columns `left..right`: a row of labels at the first column and every tenth one
/// that fits, then a row of unit digits.
fn ruler(left: usize, right: usize, out: &mut String) {
    line(out, format_args!("   "));
    let start = out.len();
    for c in (left..right).filter(|&c| c == left || c % 10 == 0) {
        let at = start + c - left;
        // A label after the first needs a blank column before it.
        if c == left || out.len() < at {
            out.extend(std::iter::repeat_n(' ', at - out.len()));
            let _ = write!(out, "{c}");
        }
    }
    line(out, format_args!("   "));
    out.extend((left..right).map(|c| (b'0' + (c % 10) as u8) as char));
}

/// The map rows with a column ruler and row numbers, cut to the columns in use.
pub fn map_lines(view: &View, out: &mut String) {
    let rows = || {
        (MAP_TOP as usize..=MAP_BOTTOM as usize)
            .map(|r| (r, view.rows[r].trim_end()))
            .filter(|(_, text)| !text.trim_start().is_empty())
    };
    let (mut left, mut right) = (COLS, 0);
    for (_, text) in rows() {
        left = left.min(text.len() - text.trim_start().len());
        right = right.max(text.chars().count());
    }
    if right == 0 {
        return;
    }
    ruler(left, right.max(left), out);
    for (r, text) in rows() {
        let row = text.get(left..).unwrap_or("");
        line(out, format_args!("{r:>2} {row}"));
    }
}

/// What is known of the hero's square: remembered terrain and what the game said there.
pub fn here(level: &Level, hero: Pos) -> String {
    let mut out = String::new();
    if let Some(ground) = level.terrain(hero)
        && !level.inferred_floor.contains(hero)
    {
        out.push(ground);
        let name = if feature_name(ground).is_some() {
            level.kind(hero).unwrap_or("")
        } else if level.corridor(hero) {
            "corridor"
        } else if level.open_doors.contains(hero) {
            "open door"
        } else if level.engravings.contains(hero) {
            "engraving"
        } else {
            ""
        };
        if !name.is_empty() {
            let _ = write!(out, " {name}");
        }
    }
    if let Some(underfoot) = level.underfoot.get(&hero) {
        for note in underfoot.notes.iter().filter(|note| !note.is_empty()) {
            if !out.is_empty() {
                out.push_str("; ");
            }
            out.push_str(note);
        }
    }
    if out.is_empty() {
        out.push_str("unknown");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ruler_labels_the_first_column_and_every_tenth_that_fits() {
        let mut out = String::new();
        ruler(35, 78, &mut out);
        assert_eq!(
            out,
            "   35   40        50        60        70\n   5678901234567890123456789012345678901234567"
        );
        out.clear();
        ruler(9, 12, &mut out);
        assert_eq!(out, "   9\n   901");
        out.clear();
        ruler(1, 9, &mut out);
        assert_eq!(out, "   1\n   12345678");
    }
}
