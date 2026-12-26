//! How far along the route a game stands: what forks and restores are compared by, and what readers are shown.

use serde::Serialize;

use crate::data::Species;
use crate::geom::{Branch, Place};
use crate::kit::{AC, Goal, HP, Phase, Want, XL};
use crate::no_wishscum;
use crate::rules::Progress;
use crate::state::{Deed, State};
use crate::text::Hunger;

/// Turns with no gain before a goal gives way to the next, for readers.
const DECAY: i64 = 4000;

impl Goal {
    pub const ALL: [Goal; 13] = {
        use Goal::*;
        [
            Wish,
            Xl,
            Kit,
            Gear,
            Bell,
            Castle,
            Valley,
            Candelabrum,
            Book,
            Square,
            Invocation,
            Amulet,
            Ascension,
        ]
    };

    pub fn name(self) -> &'static str {
        match self {
            Goal::Wish => "the first wish",
            Goal::Xl => "XL 14",
            Goal::Kit => "the kit",
            Goal::Gear => "the gear",
            Goal::Bell => "the Quest",
            Goal::Castle => "the Castle",
            Goal::Valley => "the Valley",
            Goal::Candelabrum => "Vlad's Candelabrum",
            Goal::Book => "the Book of the Dead",
            Goal::Square => "the vibrating square",
            Goal::Invocation => "the invocation",
            Goal::Amulet => "the Amulet",
            Goal::Ascension => "ascension",
            Goal::Wand => "the Castle's wand",
        }
    }
}

/// A goal as readers see it.
#[derive(Serialize)]
struct Entry {
    key: Goal,
    name: &'static str,
    reached: bool,
    open: bool,
    priority: usize,
    decayed: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Row {
    standing: Vec<i64>,
    goals: Vec<Entry>,
    goal: Goal,
    goal_since: i64,
    goal_decay_turns: i64,
}

#[derive(Serialize)]
struct Facts<'a> {
    turn: i64,
    dlvl: i16,
    hp: i32,
    hpmax: i32,
    xl: u8,
    ac: i32,
    hunger: Hunger,
    pos: [u8; 2],
    leg: Goal,
    /// What the next wish is for, and all that is wanted where it stands: its words, how many are held, and how many wanted.
    wish: Option<String>,
    wants: Vec<(String, u32, u32)>,
    #[serde(flatten)]
    row: &'a Row,
}

impl State {
    /// Compared in order, higher first: the goals reached, how near the next is, then what is held for it.
    pub fn rank(&self) -> Vec<i64> {
        if self.ruleset.finds_gear {
            return no_wishscum::rank(self);
        }
        let way = self.along();
        let held = self.ready();
        let first = if self.phase() == Phase::Stock {
            [held, way]
        } else {
            [way, held]
        };
        [self.reached.len() as i64].into_iter().chain(first).collect()
    }

    /// How ready it is for what its phase asks, in hundredths of each thing: every part of a stack counts, and so do the HP, AC
    /// and levels its potions and scrolls went into. Counted by whole wants, a line that made 15 wishes toward 45 potions had
    /// gained nothing, and was ended for standing still.
    fn ready(&self) -> i64 {
        let share = |has: i64, of: i64| if of > 0 { 100 * has.clamp(0, of) / of } else { 100 };
        let h = &self.hero;
        let of = |w: &Want| share(self.held(w).into(), self.wanted(w).into());
        self.wants().map(of).sum::<i64>()
            + share(h.own_hp().1.into(), HP.into())
            + share((10 - h.ac).into(), (10 - AC).into())
            + share(h.xl.into(), XL.into())
    }

    /// How far along the leg to its goal it stands. Every level nearer counts one, and what cannot be walked past more.
    pub fn along(&self) -> i64 {
        let d = &self.dungeon;
        let depth = i64::from(self.depth());
        // One that knows where to go is ahead of one that has yet to look.
        // A hero that walks there has come so far as it is deep.
        let deep = if self.ruleset.finds_gear {
            3 * i64::from(self.hero.place.level.min(12))
        } else {
            0
        };
        let near = |p: Option<Place>| p.map_or(deep - 50, |p| -(i64::from(d.depth(p)) - depth).abs());
        let level = i64::from(self.hero.place.level);
        let slain = |s: Species| 10 * i64::from(self.killed(s).is_some());
        match self.goal() {
            // Up is on with the Amulet, and down before it. The Planes' depths run below 0, Earth's first.
            _ if self.pack.relics().amulet => 100 - depth,
            // One that comes back for the candles is on nearer to them, and further on than any without once it has them.
            _ if self.ruleset.finds_gear && self.climbs_back() => near(d.way_into(Branch::Vlad).map(|(from, _)| from)),
            _ if self.ruleset.finds_gear && self.pack.relics().book && self.wants_candles() => 10 - level,
            Goal::Square if self.ruleset.finds_gear && self.candled() => 100 + depth,
            Goal::Bell if self.in_branch(Branch::Quest) => 100 + level + slain(self.hero.role.info().nemesis),
            Goal::Bell => near(d.way_into(Branch::Quest).map(|(from, _)| from)),
            // The tower's levels count from its top, where Vlad is.
            Goal::Candelabrum if self.in_branch(Branch::Vlad) => 100 - level + slain(Species::VLAD_THE_IMPALER),
            Goal::Candelabrum if self.in_gehennom() => near(d.way_into(Branch::Vlad).map(|(from, _)| from)),
            Goal::Candelabrum => depth - 100,
            Goal::Book => near(d.special("wizard1")) + slain(Species::WIZARD_OF_YENDOR),
            _ => depth + i64::from(self.legs.sanctum.entered),
        }
    }

    pub fn progress(&self) -> Progress {
        let goal = self.goal();
        let entry = |(n, key): (usize, Goal)| Entry {
            key,
            name: key.name(),
            reached: self.reached.contains(&key),
            open: key == goal,
            priority: self.ruleset.goals.len() - n,
            decayed: false,
        };
        let row = Row {
            standing: self.rank(),
            goals: self.ruleset.goals.iter().copied().enumerate().map(entry).collect(),
            goal,
            goal_since: self.course.gained_turn,
            goal_decay_turns: DECAY,
        };
        let h = &self.hero;
        let facts = Facts {
            turn: h.turn,
            dlvl: self.depth(),
            hp: h.hp,
            hpmax: h.hp_max,
            xl: h.xl,
            ac: h.ac,
            hunger: h.hunger,
            pos: h.at.shown().into(),
            leg: goal,
            wish: self.next_wish().map(|wish| wish.to_string()),
            wants: self
                .wants()
                .map(|w| (w.wish.to_string(), self.held(w), self.wanted(w)))
                .collect(),
            row: &row,
        };
        let place = match h.place.branch {
            Branch::Planes => format!("plane {}", -self.depth()),
            Branch::Quest => format!("Quest {}", h.place.level),
            _ => format!("Dlvl {}", self.depth()),
        };
        let raw =
            |v: Result<Box<serde_json::value::RawValue>, _>| v.unwrap_or_else(|_: serde_json::Error| Box::default());
        Progress {
            turn: h.turn,
            rank: self.rank(),
            safe: self.fit(),
            hp: h.hp,
            hp_max: h.hp_max,
            summary: format!(
                "T{} {place} HP {}({}) AC {} XL {}, on {}",
                h.turn,
                h.hp,
                h.hp_max,
                h.ac,
                h.xl,
                goal.name()
            ),
            facts: raw(serde_json::value::to_raw_value(&facts)),
            standing: raw(serde_json::value::to_raw_value(&row)),
        }
    }

    pub fn won(&self) -> bool {
        self.hero.did(Deed::Ascended)
    }
}
