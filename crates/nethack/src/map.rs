//! The dungeon as far as it was seen: where its levels are, and each level's terrain, traps and stairs.

pub mod published;
pub mod route;
mod sight;

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::ops::RangeInclusive;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use self::sight::{CORRIDOR, Sight};
use crate::data::Kind;
use crate::geom::{Branch, CELLS, Dir, Place, Spot, Square};
use crate::state::shown::Ground;

/// One fresh game's dungeon, as far as its games have been in it. Every game descended from it has the same, and may share its
/// levels. No player knows where all of it lies: here is what the levels show that this game, another of its race or a copy stood
/// on, and what NetHack's own rules (`dungeon.lua`) say of the rest.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Dungeon {
    /// Names the fresh game.
    pub root: String,
    /// The first depth of each branch someone was in.
    first: Vec<(Branch, i16)>,
    /// Every level someone stood on, and what was seen of it.
    met: Vec<Met>,
    #[serde(with = "as_list")]
    levels: BTreeMap<Place, Arc<Level>>,
    /// What things that look alike are, as the hero has learned it, by their class and look: "Potion smoky".
    #[serde(default)]
    pub looks: BTreeMap<String, Kind>,
    /// Those of them that the game itself named, or that a wish brought.
    #[serde(default)]
    sure: BTreeSet<String>,
    /// What a look was taken for and is not.
    #[serde(default)]
    not: BTreeSet<(String, Kind)>,
}

/// The squares seen of the Wizard's Tower that take more than its outer walls, which are 82.
const MAPPED: u32 = 120;

/// What is the same of a level in every game of a dungeon, however its rooms and mazes came out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Met {
    place: Place,
    special: String,
    /// Where its stairs and portals into other branches lead.
    into: Vec<Place>,
    /// Whether it has the vibrating square.
    vibrates: bool,
    /// What was seen there of the Wizard's Tower, and against it, by the level's id. A level is made anew for each game, and each saw
    /// a little of it, but the tower is on all of them or on none.
    #[serde(default)]
    outlines: BTreeMap<String, (u32, u32)>,
}

impl Met {
    /// Whether it is one of the three with the Wizard's Tower, by all that the games saw of it.
    fn tower(&self) -> Option<bool> {
        let all = self.outlines.values();
        published::is_tower(all.fold((0, 0), |sum, seen| (sum.0 + seen.0, sum.1 + seen.1)))
    }
}

/// JSON has no keys but text.
mod as_list {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::Level;
    use crate::geom::Place;

    pub fn serialize<S: Serializer>(levels: &BTreeMap<Place, Arc<Level>>, s: S) -> Result<S::Ok, S::Error> {
        let all: Vec<&Level> = levels.values().map(Arc::as_ref).collect();
        all.serialize(s)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<BTreeMap<Place, Arc<Level>>, D::Error> {
        let all = Vec::<Level>::deserialize(d)?;
        Ok(all.into_iter().map(|l| (l.place, Arc::new(l))).collect())
    }
}

impl Dungeon {
    /// The vibrating square is on this level of Gehennom at the least (`dungeon.lua`).
    pub const LAST: u8 = 19;
    pub fn new(root: String) -> Dungeon {
        Dungeon {
            root,
            ..Dungeon::default()
        }
    }

    /// The Dlvl the status line shows there. The Planes' are below 0.
    pub fn depth(&self, p: Place) -> i16 {
        let first = |b: Branch| self.first.iter().find(|f| f.0 == b).map(|f| f.1);
        // Vlad's Tower stands three levels high on the one that leads into it.
        let tower = || Some(self.depth(self.way_into(Branch::Vlad).filter(|_| p.branch == Branch::Vlad)?.0) - 3);
        first(p.branch).or_else(tower).unwrap_or(1) + i16::from(p.level) - 1
    }

    /// Where a special level is, by the game's own name: "castle", "wizard1", "fakewiz2", "sanctum".
    pub fn special(&self, name: &str) -> Option<Place> {
        self.met.iter().find(|m| m.special == name).map(|m| m.place)
    }

    /// The last level of a branch: Gehennom's is the Sanctum, the Quest's its nemesis's.
    pub fn bottom(&self, branch: Branch) -> Option<Place> {
        let goal = |m: &&Met| m.special.ends_with("-goal");
        match branch {
            Branch::Doom => {
                let valley = || {
                    Some(Place::new(
                        branch,
                        u8::try_from(self.depth(self.special("valley")?) - 1).ok()?,
                    ))
                };
                self.special("castle").or_else(valley)
            }
            Branch::Gehennom => {
                let above = self.met.iter().find(|m| m.vibrates);
                let above = above.map(|m| Place::new(branch, m.place.level + 1));
                above.or_else(|| self.special("sanctum"))
            }
            Branch::Quest => self.met.iter().find(goal).map(|m| m.place),
            Branch::Vlad => Some(Place::new(branch, 3)),
            _ => None,
        }
    }

    /// Where the invocation is made: the level above the Sanctum.
    pub fn vibrating(&self) -> Option<Place> {
        let last = self.bottom(Branch::Gehennom)?;
        Some(Place::new(last.branch, last.level - 1))
    }

    /// The level outside `branch` that leads into it, and the level it leads to.
    pub fn way_into(&self, branch: Branch) -> Option<(Place, Place)> {
        let leads = |m: &Met| Some((m.place, *m.into.iter().find(|to| to.branch == branch)?));
        let out = |m: &Met| Some((*m.into.iter().find(|_| m.place.branch == branch)?, m.place));
        let met = self.met.iter();
        met.clone().find_map(leads).or_else(|| met.clone().find_map(out))
    }

    /// Takes in that the Quest's leader calls to the hero on a level, as the overview says: its portal stands there, and on no other.
    pub fn calls(&mut self, place: Place) {
        let home = Place::new(Branch::Quest, 1);
        for m in self.met.iter_mut().filter(|m| m.place.branch == Branch::Doom) {
            m.into.retain(|to| *to != home);
            if m.place == place {
                m.into.push(home);
            }
        }
        let false_one =
            |p: &Place, l: &Level| p.branch == Branch::Doom && *p != place && l.way_into(Branch::Quest).is_some();
        let others = self.levels.iter_mut().filter(|(p, l)| false_one(p, l));
        others.for_each(|(_, level)| Arc::make_mut(level).unleads(home));
    }

    /// The levels of a branch nobody stood on yet, of the `levels` that something may be on.
    pub fn unmet(&self, branch: Branch, levels: RangeInclusive<u8>) -> Vec<Place> {
        let all = levels.map(|l| Place::new(branch, l));
        all.filter(|p| self.met.iter().all(|m| m.place != *p)).collect()
    }

    /// Takes in which kind the game itself says a look is. Nothing else looks so, and no guess at either stands beside it.
    pub fn looks_so(&mut self, look: String, kind: Kind) {
        if self.sure.contains(&look) && self.looks.get(&look) == Some(&kind) {
            return;
        }
        self.looks.retain(|_, k| *k != kind);
        self.looks.insert(look.clone(), kind);
        self.not.retain(|(l, _)| *l != look);
        self.sure.insert(look);
        let looks = &self.looks;
        self.sure.retain(|l| looks.contains_key(l));
    }

    /// Takes in that a look is not of the kind it was taken for. Only the game itself says otherwise from then on: a Valkyrie's copies found out four times
    /// that her ring was not one of polymorph, and each time the same copies had told her the look again a request later.
    pub fn looks_not(&mut self, look: String, kind: Kind) {
        if self.looks.get(&look) == Some(&kind) {
            self.looks.remove(&look);
        }
        self.not.insert((look, kind));
    }

    /// Whether that was found out of a look.
    pub fn is_not(&self, look: &str, kind: Kind) -> bool {
        self.not.iter().any(|(l, k)| l == look && *k == kind)
    }

    /// Takes in guesses at what looks are, and forgets those that can't be: in one game each kind looks one way (`o_init.c` `shuffle`). Of two looks for
    /// one kind the one that the game named is right, and where it named neither nobody knows which. Says of which kinds there were two.
    pub fn guesses(&mut self, guessed: Vec<(String, Kind)>) -> BTreeSet<Kind> {
        let (sure, not) = (&self.sure, &self.not);
        let new = guessed
            .into_iter()
            .filter(|guess| !sure.contains(&guess.0) && !not.contains(guess));
        self.looks.extend(new);
        let twice = self.twice();
        let sure = &self.sure;
        self.looks.retain(|l, k| !twice.contains(k) || sure.contains(l));
        twice
    }

    /// The kinds that several looks are taken for.
    pub fn twice(&self) -> BTreeSet<Kind> {
        let mut once = BTreeSet::new();
        let again = self.looks.values().filter(|k| k.shuffled() && !once.insert(**k));
        again.copied().collect()
    }

    /// Takes in what a copy of the game saw, and says whether it met or could name a level that this game could not. The rooms of
    /// one this game never stood on may come out otherwise for it.
    pub fn hear(&mut self, told: &Dungeon) -> bool {
        if told.root != self.root {
            return false;
        }
        for (look, kind) in &told.looks {
            if told.sure.contains(look) {
                self.looks_so(look.clone(), *kind);
            } else if !self.is_not(look, *kind) {
                self.looks.entry(look.clone()).or_insert(*kind);
            }
        }
        for (place, depth) in told.met.iter().map(|m| (m.place, told.depth(m.place))) {
            self.enter(place, depth);
        }
        let mut any = false;
        for m in &told.met {
            let mut m = m.clone();
            // By all that was seen each game names the three levels for itself. What one took for the first by its own sight alone
            // was passed on, and two lines looked for the Wizard on levels that are not his. A map shows the rooms too, which differ.
            let mapped = m.outlines.values().any(|seen| seen.0 > MAPPED);
            if m.special.starts_with("wizard") && !mapped {
                m.special.clear();
            }
            any |= self.meet(m);
        }
        self.shares(told, false);
        self.names_towers();
        any
    }

    /// Takes in what another line of the same game saw of the levels that this one knows. They were made once, before both.
    /// Says on which of them it told of stairs that this one did not know.
    pub fn recall(&mut self, told: &Dungeon) -> Vec<Place> {
        self.shares(told, true)
    }

    /// The same of another line, or of a copy, which was made of this very moment.
    fn shares(&mut self, told: &Dungeon, line: bool) -> Vec<Place> {
        let (mut news, mut stairs) = (Vec::new(), Vec::new());
        if told.root != self.root {
            return stairs;
        }
        let last = told.vibrating();
        for (place, level) in &mut self.levels {
            // The bubbles of the Plane of Water drift, and its portal with them.
            let drifts = line && place.branch == Branch::Planes && place.level == 2;
            let of = told.levels.get(place).filter(|_| !drifts);
            let of = of.filter(|t| !Arc::ptr_eq(t, level) && t.id == level.id);
            // The ritual opened the stairs down there, and before it there are none.
            let rite = |t: &Arc<Level>| line && Some(*place) == last && t.stairs.iter().any(|w| !w.up);
            let of = of.map(|t| if rite(t) { Arc::new(t.unopened()) } else { t.clone() });
            if let Some(told) = of.filter(|t| level.lacks(t)) {
                let had = level.stairs.len();
                Arc::make_mut(level).hear(&told);
                news.push(*place);
                if level.stairs.len() > had {
                    stairs.push(*place);
                }
            }
        }
        news.into_iter().for_each(|place| self.look(place, |_| {}));
        stairs
    }

    /// Takes in that no jump goes deeper than a level: it has the vibrating square. That is on the 19th of Gehennom at the least
    /// (`dungeon.lua`): a jump that strayed up to the Valley had it there, and an Archeologist went no further for three minutes.
    pub fn deepest(&mut self, place: Place) {
        if place.level < Dungeon::LAST {
            return;
        }
        self.meet(Met {
            place,
            special: String::new(),
            into: Vec::new(),
            vibrates: true,
            outlines: BTreeMap::new(),
        });
    }

    /// Takes in that no stairs are at a square: a hero that came out beside them had taken it for theirs.
    pub fn no_stairs(&mut self, place: Place, at: Square) {
        self.look(place, |level| {
            level.stairs.retain(|s| s.at != at);
            level.ways.retain(|w| w.0 != at);
            if !level.shams.contains(&at) {
                level.shams.push(at);
            }
        });
    }

    /// Puts the stairs on a square before all others of its level, where it knows of more than one that go the same way.
    pub fn first_stairs(&mut self, place: Place, at: Square) {
        self.look(place, |level| level.stairs.sort_by_key(|s| s.at != at));
    }

    /// Forgets on which level a branch begins, but for what the stairs there themselves tell.
    pub fn unlearn(&mut self, branch: Branch) {
        for m in &mut self.met {
            m.into.retain(|to| to.branch != branch);
        }
        let known: Vec<Place> = self.levels.keys().copied().collect();
        known.into_iter().for_each(|place| self.look(place, |_| {}));
    }

    /// Takes in what is known of a level beside what was, and says whether that is more.
    fn meet(&mut self, m: Met) -> bool {
        let Some(k) = self.met.iter_mut().find(|k| k.place == m.place) else {
            self.met.push(m);
            return true;
        };
        let mut more = m.vibrates && !k.vibrates || k.special.is_empty() && !m.special.is_empty();
        k.vibrates |= m.vibrates;
        for (id, seen) in m.outlines {
            let known = k.outlines.entry(id).or_default();
            more |= seen.0 + seen.1 > known.0 + known.1;
            *known = (*known).max(seen);
        }
        if k.special.is_empty() {
            k.special = m.special;
        }
        for to in m.into {
            if !k.into.contains(&to) {
                k.into.push(to);
                more = true;
            }
        }
        more
    }

    /// Where stairs up or down from a level may lead: within its branch, and into another. NetHack draws all alike, and
    /// `dungeon.lua` says on which levels a second branch may begin.
    fn beside(&self, place: Place, up: bool) -> [Option<Place>; 2] {
        let Place { branch, level } = place;
        let doom = |depth: i16| u8::try_from(depth).ok().map(|l| Place::new(Branch::Doom, l));
        let depth = self.depth(place);
        let next = if up {
            level.checked_sub(1).filter(|l| *l > 0)
        } else {
            Some(level + 1)
        };
        let own = next.map(|l| Place::new(branch, l));
        let oracle = self.special("oracle").map(|p| p.level + 1);
        let (levels, other) = match (branch, level, up) {
            (Branch::Gehennom | Branch::Mines, 1, true) => return [None, doom(depth - 1)],
            (Branch::Sokoban, 4, false) => return [None, doom(depth + 1)],
            (Branch::Vlad, 3, false) => {
                let below = u8::try_from(depth + 2 - self.depth(Place::new(Branch::Gehennom, 1)));
                return [None, below.ok().map(|l| Place::new(Branch::Gehennom, l))];
            }
            (Branch::Doom, _, false) => (2..=4, Place::new(Branch::Mines, 1)),
            (Branch::Doom, _, true) => (oracle.map_or(6..=10, |l| l..=l), Place::new(Branch::Sokoban, 4)),
            (Branch::Gehennom, _, true) => (9..=13, Place::new(Branch::Vlad, 3)),
            _ => return [own, None],
        };
        let may = match self.way_into(other.branch) {
            Some((from, _)) => from == place,
            None => levels.contains(&level),
        };
        [own, may.then_some(other)]
    }

    /// Where a magic portal of a level leads, if that is known: the Quest's stands on Dlvl 11 to 16, Fort Ludios' on 18 or below.
    fn beyond(&self, place: Place) -> Option<Place> {
        match place {
            Place {
                branch: Branch::Doom,
                level: ..=16,
            } => {
                let known = self.way_into(Branch::Quest).is_none_or(|(from, _)| from == place);
                known.then_some(Place::new(Branch::Quest, 1))
            }
            Place {
                branch: Branch::Doom,
                level: 18..,
            } => Some(Place::new(Branch::Ludios, 1)),
            Place {
                branch: Branch::Quest, ..
            } => self.way_into(Branch::Quest).map(|(from, _)| from),
            Place {
                branch: Branch::Planes,
                level: 2..,
            } => Some(Place::new(Branch::Planes, place.level - 1)),
            _ => None,
        }
    }

    /// Takes in that the hero went by stairs or a portal: where they lead is known at both ends.
    pub fn passes(&mut self, from: Spot, to: Spot) {
        for (here, there) in [(from, to), (to, from)] {
            self.look(here.place, |level| level.may_lead(here.at, there.place));
        }
    }

    /// Takes in what the hero sees of a level, by `change`.
    fn look(&mut self, place: Place, change: impl FnOnce(&mut Level)) {
        let ways = [true, false].map(|up| self.beside(place, up));
        let portal = self.beyond(place);
        let special = self.met.iter().find(|m| m.place == place).map(|m| m.special.clone());
        let Some(level) = self.levels.get_mut(&place) else {
            return;
        };
        let level = Arc::make_mut(level);
        change(level);
        level.tell_ways(ways, portal);
        // Another game's level there is made anew, and is the same special one.
        if let Some(name) = special.filter(|n| level.special.is_empty() && !n.is_empty()) {
            level.special = name;
            level.draw();
        }
        // Of two stairs up or down one leads into another branch, though none may know yet which.
        let two = |up: bool| level.stairs.iter().filter(|s| s.up == up && !s.ladder).count() > 1;
        let other = [true, false].into_iter().zip(ways).filter(|(up, _)| two(*up));
        let other: Vec<Place> = other.filter_map(|(_, [_, other])| other).collect();
        let ways = level.stairs.iter().filter_map(|s| s.to);
        let ways = ways.chain(level.traps.iter().filter_map(|t| t.to)).chain(other);
        let met = Met {
            place,
            special: level.special.clone(),
            into: ways.filter(|to| to.branch != place.branch).collect(),
            vibrates: level.trap_of(TrapKind::VibratingSquare).is_some(),
            outlines: Some((level.id.clone(), level.outline))
                .into_iter()
                .filter(|o| o.1 != (0, 0))
                .collect(),
        };
        if self.meet(met) {
            self.names_towers();
        }
    }

    /// Whether the Wizard's Tower stands on a level, once enough was seen to tell.
    pub fn tower(&self, place: Place) -> Option<bool> {
        self.met.iter().find(|m| m.place == place)?.tower()
    }

    /// The levels of Gehennom that may be the first of the Wizard's Tower. It lies on 11 to 16 (`dungeon.lua`), two more follow it,
    /// and no other level looks like them.
    pub fn first_towers(&self) -> impl Iterator<Item = u8> {
        let known = |tower: bool| {
            let of = self.met.iter().filter(move |m| m.place.branch == Branch::Gehennom);
            of.filter(move |m| m.tower() == Some(tower)).map(|m| m.place.level)
        };
        // A map shows the rooms in it too, which differ.
        let named = ["wizard1", "wizard2", "wizard3"].map(|name| self.special(name).map(|p| p.level));
        (11..=16).filter(move |l| {
            let three = *l..l + 3;
            let as_named = (0..).zip(named).all(|(up, at)| at.is_none_or(|at| at == l + up));
            as_named && known(true).all(|k| three.contains(&k)) && !known(false).any(|k| three.contains(&k))
        })
    }

    /// How much what was seen speaks for a level as the first of them: the squares on it and on the two below it that are as the tower has them, less those
    /// against it, each of which counts for eight. Less than one look shows is no word for it or against it.
    pub fn speaks_for_tower(&self, first: u8) -> i64 {
        const LOOK: i64 = 20;
        let three = self
            .met
            .iter()
            .filter(|m| m.place.branch == Branch::Gehennom && (first..first + 3).contains(&m.place.level));
        let seen = three.flat_map(|m| m.outlines.values());
        let told: i64 = seen
            .map(|(fits, against)| i64::from(*fits) - 8 * i64::from(*against))
            .sum();
        if told.abs() < LOOK { 0 } else { told }
    }

    /// Whether a level may be one of those three, whose floors nothing opens, for all that is known of them.
    pub fn may_be_tower(&self, place: Place) -> bool {
        place.branch == Branch::Gehennom && self.first_towers().any(|f| (f..f + 3).contains(&place.level))
    }

    /// The levels to look on for the first of them: that one once it is known, else those not told yet that would rule out one or
    /// another. On one start 15 had the tower, 14 showed too little of itself, and only a look at 17 told which is the first.
    pub fn tells_towers(&self) -> Vec<u8> {
        let firsts: Vec<u8> = self.first_towers().collect();
        let (Some(least), Some(most)) = (firsts.first(), firsts.last()) else {
            return Vec::new();
        };
        let told = |l: &u8| self.tower(Place::new(Branch::Gehennom, *l)).is_some();
        let every = |l: &u8| firsts.iter().all(|f| (*f..f + 3).contains(l));
        let left: Vec<u8> = (*least..=most + 2).filter(|l| !told(l) && !every(l)).collect();
        if left.is_empty() { firsts } else { left }
    }

    /// Tells the levels of the Wizard's Tower apart by their order, once one alone can be the first.
    fn names_towers(&mut self) {
        let place = |l: u8| Place::new(Branch::Gehennom, l);
        let firsts: Vec<u8> = self.first_towers().collect();
        if let Some(named) = self.special("wizard1") {
            if firsts.contains(&named.level) {
                // The other two lie right below it. Who came to one from further down saw its ladder first, and took that for the stairs up.
                for (l, name) in (named.level + 1..).zip(["wizard2", "wizard3"]) {
                    if self.level(place(l)).is_some_and(|l| l.special.is_empty()) && self.special(name).is_none() {
                        self.names(place(l), name);
                    }
                }
                return;
            }
            // More was seen since, and it is not that one.
            self.met
                .iter_mut()
                .filter(|m| m.special.starts_with("wizard"))
                .for_each(|m| m.special.clear());
            for level in self.levels.values_mut().filter(|l| l.special.starts_with("wizard")) {
                let level = Arc::make_mut(level);
                level.unname();
            }
        }
        let [first] = firsts[..] else {
            return;
        };
        for (l, name) in (first..).zip(["wizard1", "wizard2", "wizard3"]) {
            self.meet(Met {
                place: place(l),
                special: name.to_owned(),
                into: Vec::new(),
                vibrates: false,
                outlines: BTreeMap::new(),
            });
            self.look(place(l), |_| {});
        }
    }

    /// Takes in that stairs down opened under the hero, which a blind one does not see.
    pub fn opens(&mut self, at: Spot) {
        self.look(at.place, |level| level.opens(at.at));
    }

    fn enter(&mut self, place: Place, depth: i16) {
        if self.first.iter().all(|f| f.0 != place.branch) {
            self.first.push((place.branch, depth - i16::from(place.level) + 1));
        }
    }

    pub fn level(&self, p: Place) -> Option<&Arc<Level>> {
        self.levels.get(&p)
    }

    pub fn levels(&self) -> impl Iterator<Item = &Arc<Level>> {
        self.levels.values()
    }

    /// Takes in where a shop's keeper stands.
    pub fn keeps(&mut self, place: Place, keeper: Square) {
        if let Some(shop) = self.level(place).and_then(|l| l.shop_of(keeper)) {
            self.look(place, |level| {
                level.shops.retain(|r| !r.holds(keeper));
                level.shops.push(shop);
            });
        }
    }

    /// Takes in what a special level is called.
    pub(crate) fn names(&mut self, place: Place, name: &str) {
        if self.level(place).is_some_and(|l| l.special != name) {
            self.look(place, |level| {
                name.clone_into(&mut level.special);
                level.draw();
            });
        } else if self.special(name).is_none() && self.first.iter().any(|f| f.0 == place.branch) {
            self.meet(Met {
                place,
                special: name.to_owned(),
                into: Vec::new(),
                vibrates: false,
                outlines: BTreeMap::new(),
            });
        }
    }

    /// Names a level by NetHack's own maps, once what was seen of it fits one that may be there. `code` is the role's, by which
    /// the Quest's go.
    pub(crate) fn fits(&mut self, place: Place, code: &str) {
        // The Castle is the level above the Valley (`dungeon.lua`), whatever else was noted of it. Whoever came back up from there had stairs down in
        // its notes, and forgot the name: with that went where the stairs up and the trap doors are, and that a xorn wades the moat.
        let valley = self.first.iter().find(|f| f.0 == Branch::Gehennom).map(|f| f.1);
        if place.branch == Branch::Doom && valley == Some(self.depth(place) + 1) {
            self.names(place, "castle");
            return;
        }
        let goal = format!("{code}-goal");
        let may: &[&str] = match (place.branch, place.level) {
            // The Castle ends the Dungeons, on their 25th level at the highest (`dungeon.lua`). A maze above that looked like it, and a
            // hero went about its halls for 20 minutes.
            (Branch::Doom, 21..=24) => &["medusa"],
            (Branch::Doom, 25..) => &["medusa", "castle"],
            // The stairs down of these two lie behind hidden doors: a Caveman with nothing to dig with stood four minutes in Asmodeus' lair.
            (Branch::Gehennom, 2..=5) => &["asmodeus"],
            (Branch::Gehennom, 6..=7) => &["asmodeus", "baalz"],
            (Branch::Gehennom, 8) => &["baalz"],
            (Branch::Gehennom, 9) => &["baalz", "wizard1", "wizard2", "wizard3", "fakewiz1", "fakewiz2"],
            (Branch::Gehennom, 10..=15) => &["orcus", "wizard1", "wizard2", "wizard3", "fakewiz1", "fakewiz2"],
            (Branch::Gehennom, 16..) => &["wizard1", "wizard2", "wizard3", "fakewiz1", "fakewiz2"],
            (Branch::Quest, 5..) => &[&goal],
            _ => return,
        };
        // Stairs down were seen since, and it is a maze that looked like it.
        if self
            .level(place)
            .is_some_and(|l| l.special == "castle" && !l.stairs.iter().all(|s| s.up))
        {
            self.met
                .iter_mut()
                .filter(|m| m.place == place)
                .for_each(|m| m.special.clear());
            self.look(place, Level::unname);
        }
        let Some(level) = self.level(place).filter(|l| l.special.is_empty() && l.sight.news) else {
            return;
        };
        let seen = |s: Square| level.saw(s.cell()).then(|| level.terrain(s));
        let free = |n: &&&str| self.special(n).is_none();
        // Whoever comes up into Orcus' town stands in the open on its stairs down, and has to know where to go before he is there.
        let down = level.way(false).map(|w| w.at);
        let by_stairs = |n: &str| n == "orcus" && down.is_some_and(|at| published::known_by_stairs(n, at, seen));
        let is = may
            .iter()
            .filter(free)
            .filter(|n| !n.starts_with("wizard") || self.tower(place) != Some(false))
            .filter(|n| **n != "castle" || level.may_be_castle())
            .find(|n| published::known(n, seen) == Some(true) || by_stairs(n));
        let is = is.map(|n| (*n).to_owned());
        self.look(place, |level| level.sight.news = false);
        if let Some(name) = is {
            self.names(place, &name);
        }
    }

    /// Takes in where a level has trap doors by NetHack's own map, so that no way leads over them.
    pub fn knows_trap_doors(&mut self, place: Place) {
        self.look(place, |level| {
            let doors = level.trap_doors().into_iter().map(|at| Trap {
                at,
                kind: TrapKind::TrapDoor,
                to: None,
            });
            level.heard.extend(doors.collect::<Vec<_>>());
            level.shows([]);
        });
    }

    /// Takes in where the stairs up of Medusa's level are, where her map tells it.
    pub fn knows_shore(&mut self, place: Place) {
        self.look(place, |level| {
            if let [at] = level.shores()[..] {
                level.stairs.retain(|s| s.at != at);
                level.stairs.push(Stairs {
                    at,
                    up: true,
                    ladder: false,
                    to: None,
                });
            }
        });
    }

    /// Takes in where a map showed the portal of a level that fades.
    pub fn portal(&mut self, place: Place, at: Square) {
        self.look(place, |level| {
            if level.trap_of(TrapKind::MagicPortal).is_none() {
                level.heard.push(Trap {
                    at,
                    kind: TrapKind::MagicPortal,
                    to: None,
                });
                level.shows([]);
            }
        });
    }

    /// Takes in that the pipes broke of a sink, which is a fountain from then on (`fountain.c` `breaksink`).
    pub fn broken_sink(&mut self, place: Place, at: Square) {
        if let Some(level) = self.levels.get_mut(&place).filter(|l| l.terrain(at) == Terrain::Sink) {
            Arc::make_mut(level).broken_sink(at);
        }
    }

    /// Takes in whose an altar is, as a look from beside it says: -1 for chaotic, 0 for neutral, 1 for lawful.
    pub fn altar(&mut self, place: Place, at: Square, whose: i8) {
        if let Some(level) = self.levels.get_mut(&place) {
            Arc::make_mut(level).belongs(at, whose);
        }
    }

    /// Takes in where stairs are that something lies on, as the bare map shows them. It tells which way they go too: a Rogue had those up of a level of
    /// Gehennom down as stairs that he had come by, and nothing that he saw of them was believed.
    pub fn stands(&mut self, place: Place, at: Square, up: bool) {
        let same = |l: &Level| l.stairs.iter().any(|k| k.at == at && k.up == up);
        if let Some(level) = self.levels.get_mut(&place).filter(|l| !same(l)) {
            let level = Arc::make_mut(level);
            let ladder = level.in_tower(at);
            if level.stairs.iter().any(|k| k.at == at) {
                level.stairs.retain(|k| k.at != at);
                level.ways.retain(|w| w.0 != at);
            }
            level.stairs.push(Stairs {
                at,
                up,
                ladder,
                to: None,
            });
        }
    }

    /// Takes in where the hero stands: the ladders in the Wizard's Tower are ways for one inside of it alone.
    pub fn treads(dungeon: &mut Arc<Dungeon>, place: Place, at: Square) {
        let is = |p: &Place, l: &Level| *p == place && WITHIN.holds(at) && l.in_tower(at);
        if dungeon.levels.iter().all(|(p, l)| l.within == is(p, l)) {
            return;
        }
        for (p, level) in &mut Arc::make_mut(dungeon).levels {
            let within = is(p, level);
            if level.within != within {
                Arc::make_mut(level).within = within;
            }
        }
    }

    /// Takes in that the rock there let no xorn through.
    pub fn firm(&mut self, place: Place, at: Square) {
        if let Some(level) = self.levels.get_mut(&place) {
            Arc::make_mut(level).firm.insert(at.cell() as u16);
        }
    }

    /// Takes back that of the squares with a boulder.
    pub fn loosens(&mut self, place: Place, boulders: &[Square]) {
        let stuck = |l: &Arc<Level>| boulders.iter().any(|q| l.firm.contains(&(q.cell() as u16)));
        if let Some(level) = self.levels.get_mut(&place).filter(|l| stuck(l)) {
            Arc::make_mut(level)
                .firm
                .retain(|c| boulders.iter().all(|q| q.cell() != usize::from(*c)));
        }
    }

    /// Takes in where a teleportation trap took the hero. In a room full of them (`themerms.lua`) each leads to the same square every time,
    /// and is no way anywhere else: one lay before a door, and a Knight's copies stepped onto it over and over for 300 s.
    pub fn sent(&mut self, place: Place, trap: Square, to: Square) {
        if let Some(level) = self.levels.get_mut(&place).map(Arc::make_mut) {
            if level.sent.contains(&(trap, to)) {
                level.firm.insert(trap.cell() as u16);
            } else {
                level.sent.push((trap, to));
            }
        }
    }

    /// Takes in that the game lets nobody step from there in a direction.
    pub fn refused(&mut self, place: Place, from: Square, dir: Dir) {
        if let Some(level) = self.levels.get_mut(&place) {
            Arc::make_mut(level).refused.push((from, dir));
        }
    }

    /// Takes in that the hero dug there, where the game had refused the step.
    pub fn opened(&mut self, place: Place, from: Square, dir: Dir) {
        if let Some(level) = self.levels.get_mut(&place).filter(|l| l.refuses(from, dir)) {
            Arc::make_mut(level).refused.retain(|r| *r != (from, dir));
        }
    }

    /// Takes in that the floor there is too hard to dig through.
    pub fn hard(&mut self, place: Place, at: Square) {
        if let Some(level) = self.levels.get_mut(&place) {
            Arc::make_mut(level).hard.insert(at.cell() as u16);
        }
    }

    /// Takes in that a door would not open.
    pub fn locked(&mut self, place: Place, at: Square) {
        let shut = |l: &Level| l.terrain(at) == Terrain::Door(Door::Closed);
        if let Some(level) = self.levels.get_mut(&place).filter(|l| shut(l)) {
            Arc::make_mut(level).cells[at.cell()].flags = Cell::LOCKED;
        }
    }

    /// Takes in that the game let no one dig through a square.
    pub fn holds(&mut self, place: Place, at: Square) {
        if let Some(level) = self.levels.get_mut(&place).filter(|l| l.cell(at).solid()) {
            let level = Arc::make_mut(level);
            level.cells[at.cell()].flags = Cell::HELD;
            level.ends(at);
        }
    }

    /// Takes in the player's view of a level: that the hero came to it, for one nobody was on.
    pub(crate) fn comes(&mut self, to: Spot, depth: i16, id: String) {
        let place = to.place;
        self.enter(place, depth);
        self.levels
            .entry(place)
            .or_insert_with(|| Arc::new(Level::blank(to, depth, id)));
    }

    /// Takes in what the ground shows. `finds` says that the hero found a hidden way.
    pub(crate) fn shows(&mut self, place: Place, g: Ground, finds: bool) {
        self.look(place, |level| level.ground(g, finds));
    }

    /// Takes in that the hero came from one level to another: by a portal, or by stairs, which are at both ends.
    pub(crate) fn came(&mut self, from: Spot, to: Spot) {
        let portal = |t: Trap| t.kind == TrapKind::MagicPortal;
        let by_portal = self.level(from.place).and_then(|l| l.trap(from.at)).is_some_and(portal);
        let stairs = |s: Spot, far: u8| {
            let mut all = self.level(s.place)?.stairs.iter();
            all.find(|w| w.at.dist(s.at) <= far).copied()
        };
        // Where a monster stood on them, it comes out beside them.
        let climbed = stairs(from, 0)
            .and_then(|a| Some(stairs(to, 0).or_else(|| stairs(to, 1))?).filter(|b| a.up != b.up))
            .map(|b| Spot { at: b.at, ..to });
        if let Some(to) = climbed {
            self.passes(from, to);
        } else if by_portal && from.place.branch != to.place.branch {
            self.passes(from, to);
        }
    }

    /// Ends the id of a level by what the hero saw of it first.
    pub(crate) fn met(&mut self, place: Place) {
        self.look(place, Level::met);
    }
}

/// The Wizard's Tower stands in the middle of its three levels, whichever way they are flipped.
const TOWER: Room = Room {
    low: Square::new(25, 5),
    high: Square::new(55, 17),
};

/// Where none of those levels has its stairs, whichever way it is flipped (`wizard1.lua`, `wizard2.lua`, `wizard3.lua`): what leads up or down there are
/// the ladders inside of the tower.
const LADDERS: Room = Room {
    low: Square::new(27, 5),
    high: Square::new(53, 17),
};
/// What is inside of its walls either way.
const WITHIN: Room = Room {
    low: Square::new(29, 6),
    high: Square::new(51, 16),
};

/// A level, as far as the hero has seen it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Level {
    /// The same in every game that holds this very level: its place, the turn, the HP and the square its hero came to it with, and
    /// a hash of what was in sight then. Games that make it anew come otherwise or to something else.
    pub id: String,
    sight: Sight,
    /// Whether the hero has looked about on it, which ends its id.
    looked: bool,
    /// The square the hero came to it on.
    pub entry: Square,
    pub place: Place,
    pub depth: i16,
    /// The game's name for a special level, once the hero can tell it, else empty.
    pub special: String,
    /// How much of the Wizard's Tower was seen on it, and how much against that.
    outline: (u32, u32),
    /// The first and last columns and rows a dig may open.
    inner: Room,
    #[serde(with = "as_text")]
    cells: Vec<Cell>,
    /// Those of them that nobody has seen, and that NetHack's own map of it tells: a thousand and more, shared by all copies of the level till
    /// one of them is seen.
    drawn: Arc<BTreeSet<u16>>,
    pub traps: Vec<Trap>,
    /// Those only copies found.
    heard: Vec<Trap>,
    /// By the game's number.
    pub boulders: Vec<(u32, Square)>,
    pub stairs: Vec<Stairs>,
    /// Where those that someone has taken lead, and the portals.
    ways: Vec<(Square, Place)>,
    /// The squares that passed for stairs till somebody stood there and found none. One line of a game told the next of them again.
    #[serde(default)]
    shams: Vec<Square>,
    /// Its shops, each by the floor round its keeper that was seen.
    shops: Vec<Room>,
    /// The squares of rock that would not let a xorn through.
    #[serde(default)]
    firm: BTreeSet<u16>,
    /// Its teleportation traps that the hero stepped onto, and where each took it.
    #[serde(default)]
    sent: Vec<(Square, Square)>,
    /// Steps that the game refused, whatever the map says of them.
    #[serde(default)]
    pub refused: Vec<(Square, Dir)>,
    /// Those whose floor the hero found too hard to dig through.
    #[serde(default)]
    hard: BTreeSet<u16>,
    /// Whether the hero stands inside of the Wizard's Tower there.
    #[serde(default)]
    within: bool,
}

/// Terrain as two letters a cell.
mod as_text {
    use serde::{Deserialize, Deserializer, Serializer};

    use super::Cell;

    pub fn serialize<S: Serializer>(cells: &[Cell], s: S) -> Result<S::Ok, S::Error> {
        let text: String = cells
            .iter()
            .flat_map(|c| [(b'A' + c.typ) as char, (b'A' + c.flags) as char])
            .collect();
        s.serialize_str(&text)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<Vec<Cell>, D::Error> {
        let text = String::deserialize(d)?;
        let cell = |c: &[u8; 2]| Cell {
            typ: c[0].wrapping_sub(b'A'),
            flags: c[1].wrapping_sub(b'A'),
        };
        Ok(text.as_bytes().as_chunks::<2>().0.iter().map(cell).collect())
    }
}

/// A cell's terrain, by the game's numbers (`rm.h`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Cell {
    typ: u8,
    flags: u8,
}

/// What a cell is to a hero crossing it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain {
    /// Nobody has seen it yet.
    Unseen,
    Rock,
    Wall,
    Tree,
    /// A door or corridor that a copy found, and the hero has yet to.
    SecretDoor,
    SecretCorridor,
    Water,
    /// The Plane's walls of water.
    WaterWall,
    /// Lava that stands to the ceiling: nobody flies over it (`hack.c` `swim_move_danger`).
    LavaWall,
    Lava,
    Bars,
    Door(Door),
    Floor,
    Stairs,
    Fountain,
    Throne,
    Sink,
    Altar,
    Grave,
    Ice,
    /// A drawbridge raised, with what lies under it, or lowered.
    Raised,
    Air,
    Cloud,
}

impl Terrain {
    /// Whether what keeps a xorn out there is rock, or a wall that it took the square for: not open floor, and not water.
    pub fn firms(self) -> bool {
        !matches!(
            self,
            Terrain::Floor | Terrain::Water | Terrain::WaterWall | Terrain::Raised | Terrain::Lava
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    None,
    Broken,
    Open,
    Closed,
    Locked,
}

impl Cell {
    /// Of rock, a wall or a tree that a dig was tried on.
    const HELD: u8 = 8;
    /// Of a door.
    const LOCKED: u8 = 8;
    /// No number of the game's.
    const UNSEEN: Cell = Cell { typ: 40, flags: 0 };

    /// Its flags say more than a map shows: whether rock, a wall or a tree can be dug through, a door is trapped, or a fountain was
    /// looted. Only what a door and an altar look like is kept.
    pub fn new(typ: u8, flags: u8) -> Cell {
        let shown = match typ {
            23 => 15,
            32 => 7,
            _ => 0,
        };
        Cell {
            typ,
            flags: flags & shown,
        }
    }

    /// What a map draws there, by the first of the game's numbers for it. A door may be in any state, and an altar anyone's.
    fn drawn(as_what: Option<Terrain>) -> Cell {
        let typ = match as_what {
            None => return Cell::UNSEEN,
            Some(t) => (0..40).find(|typ| Cell { typ: *typ, flags: 4 }.terrain() == t),
        };
        let locked = as_what == Some(Terrain::Door(Door::Locked));
        Cell {
            typ: if locked { 23 } else { typ.unwrap_or(25) },
            flags: match as_what {
                Some(Terrain::Door(_)) if locked => Cell::LOCKED,
                Some(Terrain::Door(_)) => 4,
                _ => 0,
            },
        }
    }

    /// Whether a hero can come through only by digging, as far as anybody has seen.
    fn solid(self) -> bool {
        self.typ <= 13 || self.typ == Cell::UNSEEN.typ
    }

    pub fn terrain(self) -> Terrain {
        match self.typ {
            40 => Terrain::Unseen,
            0 => Terrain::Rock,
            1..=12 => Terrain::Wall,
            13 => Terrain::Tree,
            14 => Terrain::SecretDoor,
            15 => Terrain::SecretCorridor,
            16 | 17 => Terrain::Water,
            18 => Terrain::WaterWall,
            19 => Terrain::Raised,
            20 => Terrain::Lava,
            21 => Terrain::LavaWall,
            22 => Terrain::Bars,
            23 => Terrain::Door(match self.flags {
                f if f & Cell::LOCKED != 0 => Door::Locked,
                f if f & 4 != 0 => Door::Closed,
                f if f & 2 != 0 => Door::Open,
                f if f & 1 != 0 => Door::Broken,
                _ => Door::None,
            }),
            26 | 27 => Terrain::Stairs,
            28 => Terrain::Fountain,
            29 => Terrain::Throne,
            30 => Terrain::Sink,
            31 => Terrain::Grave,
            32 => Terrain::Altar,
            33 => Terrain::Ice,
            35 => Terrain::Air,
            36 => Terrain::Cloud,
            _ => Terrain::Floor,
        }
    }

    /// An altar's alignment: chaotic -1, neutral 0, lawful 1, and none for Moloch's.
    pub fn altar(self) -> Option<i8> {
        match (self.typ, self.flags & 7) {
            (32, 1) => Some(-1),
            (32, 2) => Some(0),
            (32, 4) => Some(1),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trap {
    pub at: Square,
    pub kind: TrapKind,
    /// Where a portal leads.
    pub to: Option<Place>,
}

/// The game's kinds of trap (`trap.h`), from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrapKind {
    Arrow,
    Dart,
    FallingRock,
    SqueakyBoard,
    Bear,
    LandMine,
    RollingBoulder,
    SleepingGas,
    Rust,
    Fire,
    Pit,
    SpikedPit,
    Hole,
    TrapDoor,
    Teleport,
    LevelTeleport,
    MagicPortal,
    Web,
    Statue,
    Magic,
    AntiMagic,
    Polymorph,
    VibratingSquare,
    Other,
}

impl TrapKind {
    pub(crate) fn of(ttyp: u8) -> TrapKind {
        use TrapKind::*;
        const ALL: [TrapKind; 23] = [
            Arrow,
            Dart,
            FallingRock,
            SqueakyBoard,
            Bear,
            LandMine,
            RollingBoulder,
            SleepingGas,
            Rust,
            Fire,
            Pit,
            SpikedPit,
            Hole,
            TrapDoor,
            Teleport,
            LevelTeleport,
            MagicPortal,
            Web,
            Statue,
            Magic,
            AntiMagic,
            Polymorph,
            VibratingSquare,
        ];
        ALL.get(usize::from(ttyp).wrapping_sub(1)).copied().unwrap_or(Other)
    }

    /// Whether only a foot on the ground springs it.
    pub fn on_ground(self) -> bool {
        !matches!(
            self,
            TrapKind::MagicPortal
                | TrapKind::Teleport
                | TrapKind::LevelTeleport
                | TrapKind::AntiMagic
                | TrapKind::Magic
                | TrapKind::Polymorph
                | TrapKind::Web
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stairs {
    pub at: Square,
    pub up: bool,
    pub ladder: bool,
    /// Where they lead. The first level's up stairs lead out of the dungeon.
    pub to: Option<Place>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Room {
    pub low: Square,
    pub high: Square,
}

impl Room {
    pub fn middle(self) -> Square {
        Square::new((self.low.x + self.high.x) / 2, (self.low.y + self.high.y) / 2)
    }

    pub fn holds(&self, s: Square) -> bool {
        (self.low.x..=self.high.x).contains(&s.x) && (self.low.y..=self.high.y).contains(&s.y)
    }
}

/// The corners of all terrain that `is`.
fn ends(cells: &[Cell], is: fn(Terrain) -> bool) -> Option<Room> {
    let laid = cells.iter().enumerate().filter(|(_, c)| is(c.terrain()));
    laid.map(|(i, _)| Square::of_cell(i)).fold(None, |e: Option<Room>, s| {
        let (low, high) = e.map_or((s, s), |e| (e.low, e.high));
        Some(Room {
            low: Square::new(low.x.min(s.x), low.y.min(s.y)),
            high: Square::new(high.x.max(s.x), high.y.max(s.y)),
        })
    })
}

impl Level {
    /// One nobody has seen anything of yet.
    fn blank(Spot { place, at }: Spot, depth: i16, id: String) -> Level {
        Level {
            id,
            entry: at,
            looked: false,
            place,
            depth,
            special: String::new(),
            outline: (0, 0),
            cells: vec![Cell::UNSEEN; CELLS],
            drawn: Arc::default(),
            traps: Vec::new(),
            heard: Vec::new(),
            boulders: Vec::new(),
            stairs: Vec::new(),
            ways: Vec::new(),
            shams: Vec::new(),
            shops: Vec::new(),
            firm: BTreeSet::new(),
            sent: Vec::new(),
            refused: Vec::new(),
            hard: BTreeSet::new(),
            within: false,
            inner: Room {
                low: Square::new(2, 1),
                high: Square::new(77, 19),
            },
            sight: Sight::blank(),
        }
    }

    /// Whether another game saw something on it that was not seen in this one.
    fn lacks(&self, told: &Level) -> bool {
        let more = |i: usize| {
            !self.saw(i) && told.saw(i) && told.untouched(i)
                || self.hides(told, i)
                || told.resists(i) && !self.resists(i)
        };
        (0..CELLS).any(more)
            || told.found().any(|t| self.trap(t.at).is_none())
            || told.ways.iter().any(|w| !self.ways.contains(w))
            || told
                .shams
                .iter()
                .any(|at| !self.shams.contains(at) && !self.shows_stairs(*at))
            || told
                .stairs
                .iter()
                .any(|w| self.stairs.iter().all(|k| k.at != w.at) && !self.shams.contains(&w.at))
            || !told.hard.is_subset(&self.hard)
            || self.special.is_empty() && !told.special.is_empty() && !told.special.starts_with("wizard")
    }

    /// Takes in what another game saw on it that was not seen in this one.
    fn hear(&mut self, told: &Level) {
        for (i, &seen) in told.cells.iter().enumerate() {
            let new = !self.saw(i) && told.saw(i) && told.untouched(i);
            if self.hides(told, i) {
                // It is still hidden from this one, which searches where it is.
                self.cells[i] = sight::HIDDEN;
            } else if new || told.resists(i) && self.cells[i].terrain() == Terrain::Door(Door::Closed) {
                self.cells[i] = seen;
            } else {
                continue;
            }
            self.undraws(i as u16);
        }
        let new = told.found().filter(|t| self.traps.iter().all(|k| k.at != t.at));
        self.heard.extend(new.copied().collect::<Vec<_>>());
        let shams = told
            .shams
            .iter()
            .filter(|at| !self.shams.contains(at) && !self.shows_stairs(**at));
        let shams: Vec<Square> = shams.copied().collect();
        self.shams.extend(shams);
        let new = told.stairs.iter().filter(|w| self.stairs.iter().all(|k| k.at != w.at));
        let new: Vec<_> = new.copied().collect();
        self.stairs.extend(new);
        self.stairs.retain(|s| !self.shams.contains(&s.at));
        told.ways.iter().for_each(|(at, to)| self.may_lead(*at, *to));
        let new = told.shops.iter().filter(|r| !self.shops.contains(r));
        let new: Vec<_> = new.copied().collect();
        self.shops.extend(new);
        self.hard.extend(&told.hard);
        if self.special.is_empty() && !told.special.starts_with("wizard") {
            self.special.clone_from(&told.special);
        }
        // What many copies saw a part of each may be enough together to know the level by NetHack's own maps.
        self.sight.news = true;
        self.shows([]);
        self.draw();
    }

    /// Forgets a portal to a place that is not here, whoever told of it.
    fn unleads(&mut self, to: Place) {
        let there = |t: &Trap| t.kind == TrapKind::MagicPortal && t.to == Some(to);
        self.heard
            .retain(|t| !self.traps.iter().any(|k| k.at == t.at && there(k)));
        self.ways.retain(|w| w.1 != to);
        self.shows([]);
    }

    /// Takes in where the stairs or the portal of a square lead. One way alone goes from here into another branch: that is the last one told of.
    fn leads(&mut self, at: Square, to: Place) {
        let portal = self.trap(at).is_some_and(|t| t.kind == TrapKind::MagicPortal);
        if portal || self.stairs.iter().any(|s| s.at == at) {
            let ways = std::mem::take(&mut self.ways);
            self.ways = ways.into_iter().filter(|w| !self.is_way(*w, at, to)).collect();
            self.ways.push((at, to));
        }
    }

    /// The same where nothing is known of it: a copy tells what it knew when it was made, and a leap may end beside stairs.
    fn may_lead(&mut self, at: Square, to: Place) {
        if !self.ways.iter().any(|w| self.is_way(*w, at, to)) {
            self.leads(at, to);
        }
    }

    /// Whether a way is from the same square, or the one into the same other branch, or to the same level from beside it: no two stairs stand so.
    fn is_way(&self, way: (Square, Place), at: Square, to: Place) -> bool {
        way.0 == at || way.1 == to && (to.branch != self.place.branch || way.0.dist(at) <= 1)
    }

    /// Says where the stairs lead, up and down, and the portal, as far as that is known: they were taken, no others may be there,
    /// or those beside them were taken.
    fn tell_ways(&mut self, [up, down]: [[Option<Place>; 2]; 2], portal: Option<Place>) {
        let taken = |at: Square| self.ways.iter().find(|w| w.0 == at).map(|w| w.1);
        for t in self.traps.iter_mut().filter(|t| t.kind == TrapKind::MagicPortal) {
            t.to = taken(t.at).or(portal);
        }
        for s in &mut self.stairs {
            s.to = taken(s.at);
        }
        for (is_up, [own, other]) in [(true, up), (false, down)] {
            let is = |s: &&mut Stairs| s.up == is_up;
            let has = |to: Option<Place>| {
                to.is_some() && self.stairs.iter().any(|s| s.up == is_up && !s.ladder && s.to == to)
            };
            let left = match (own, other) {
                (Some(_), Some(_)) if has(other) => own,
                (Some(_), Some(_)) if has(own) => other,
                (Some(_), Some(_)) => None,
                _ => own.or(other),
            };
            for s in self.stairs.iter_mut().filter(is).filter(|s| s.to.is_none()) {
                s.to = if s.ladder { own.or(other) } else { left };
            }
        }
    }

    /// Whether a door there is known to be locked, by somebody who tried it.
    fn resists(&self, i: usize) -> bool {
        self.saw(i) && self.cells[i].terrain() == Terrain::Door(Door::Locked)
    }

    /// Whether the hero remembers nothing of it that is out of sight, as of Air and Water.
    pub fn fades(&self) -> bool {
        self.place.branch == Branch::Planes && [2, 4].contains(&self.place.level)
    }

    /// Whether somebody saw a cell.
    fn saw(&self, i: usize) -> bool {
        self.cells[i].terrain() != Terrain::Unseen && !self.drawn.contains(&(i as u16))
    }

    /// Whether a trap that nobody has seen may be on a square: on open ground, or where NetHack's own map draws rock and nobody has
    /// looked yet.
    pub fn traps_may(&self, at: Square) -> bool {
        match self.terrain(at) {
            // Clouds drift over the Plane of Air, and its portal.
            Terrain::Floor | Terrain::Air | Terrain::Cloud => true,
            Terrain::Rock | Terrain::Unseen => !self.saw(at.cell()),
            _ => false,
        }
    }

    /// The ways it may lie by NetHack's own maps, as far as was seen. A blank square tells nothing: see [`Level::fill`].
    fn fits(&self) -> Vec<published::Laid> {
        let seen = |s: Square| self.saw(s.cell()) && self.terrain(s) != Terrain::Rock;
        let mut fits = published::fitting(&self.special, self.entry, |s| seen(s).then(|| self.terrain(s)));
        // Stairs that were seen where a map has them tell how it lies. A lair fills one end of its level, and turned over it lies where nobody has
        // looked yet, with nothing against it.
        let downs: Vec<Square> = self
            .stairs
            .iter()
            .filter(|w| !w.up && self.saw(w.at.cell()))
            .map(|w| w.at)
            .collect();
        let lies = |l: &published::Laid| l.places("down").any(|q| downs.contains(&q));
        if fits.iter().any(lies) {
            fits.retain(lies);
        }
        fits
    }

    /// The squares a thing of a special level may be at, such as its "boss", by NetHack's own maps and what was seen.
    pub fn places(&self, thing: &str) -> Vec<Square> {
        published::places(&self.fits(), thing)
    }

    /// Whether it is a maze whose walls are of water: one cold maze in four of Gehennom's is (`hellfill.lua`).
    pub fn watery(&self) -> bool {
        /// The squares of such walls that are enough to tell. In the other cold mazes one stands here and there.
        const WALLS: usize = 12;
        self.walled_by(Terrain::WaterWall, WALLS)
    }

    /// The same with walls of lava, which nobody goes through, and in which a xorn has no rock to go through.
    pub fn fiery(&self) -> bool {
        const WALLS: usize = 12;
        self.walled_by(Terrain::LavaWall, WALLS)
    }

    fn walled_by(&self, what: Terrain, least: usize) -> bool {
        let walls = self.squares(what).count();
        self.place.branch == Branch::Gehennom && walls >= least && walls > self.squares(Terrain::Wall).count()
    }

    /// The columns to look in for the stairs up of the Castle's level: they lie in the ten at the drawbridge's end of it, and who comes from below arrives at
    /// the other (`castle.lua`). While nobody can tell how the level lies, both, but for one that was seen all over.
    pub fn banks(&self) -> Vec<u8> {
        /// The open squares seen at an end that has no more to show. The maze there has some seventy.
        const SEEN: usize = 40;
        if self.special != "castle" {
            return Vec::new();
        }
        let bridges = self.places("drawbridge");
        let by_bridge = |x: &u8| bridges.iter().any(|q| (q.x < 40) == (*x < 40));
        let ends: Vec<u8> = [5, 75].into_iter().filter(by_bridge).collect();
        let near = |q: &Square, x: u8| q.x.abs_diff(x) <= 4 && self.saw(q.cell());
        let dark = |x: &u8| self.known().filter(|q| near(q, *x)).count() < SEEN;
        let left: Vec<u8> = ends.iter().copied().filter(dark).collect();
        if left.is_empty() { ends } else { left }
    }

    /// Where the stairs up of Medusa's level may be by her own four maps, while nobody knows them. On two of those they are always on one square, and on
    /// two in one part at the end where a hero comes down (`medusa-3.lua`, `medusa-4.lua`).
    pub fn shores(&self) -> Vec<Square> {
        if self.special != "medusa" || self.up().is_some() {
            return Vec::new();
        }
        let all = self.places("up");
        let dark: Vec<Square> = all.iter().copied().filter(|q| !self.saw(q.cell())).collect();
        if dark.is_empty() { all } else { dark }
    }

    /// Whether it is Juiblex's, by its name or by its stairs down and its water.
    pub fn swamp(&self) -> bool {
        /// The squares of water by which it passes for the swamp.
        const WET: usize = 3;
        let at_edge = || self.way(false).is_some_and(|w| w.at.x <= 11);
        let wet = || self.squares(Terrain::Water).count() >= WET;
        self.special == "juiblex"
            || self.place.branch == Branch::Gehennom && (4..=7).contains(&self.place.level) && at_edge() && wet()
    }

    /// The column to look about for the stairs up of a lair in Gehennom, by its own file (`juiblex.lua`, `asmodeus.lua`, `baalz.lua`, `orcus.lua`), which
    /// any player can read. All but Juiblex's lie turned over as often as not. The stairs down tell it, or what was seen of the lair, or else the end at
    /// which the hero came in: whoever falls into one, or rises into it through the floor, comes down where the stairs up are. In Orcus' town copies looked
    /// for them all over, and of 481 sets one found them.
    pub fn upward(&self) -> Option<u8> {
        if self.place.branch != Branch::Gehennom {
            return None;
        }
        if self.swamp() {
            return Some(73);
        }
        let down = self.way(false).map(|w| w.at);
        let told = down.and_then(|q| match (self.place.level, q.x, q.y) {
            (6..=9, 3..=9, 9..=12) => Some(70),
            (6..=9, 69..=75, 9..=12) => Some(8),
            (2..=7, 27..=29, 8..=13) => Some(4),
            (2..=7, 51..=53, 8..=13) => Some(74),
            (10..=15, 14, 4 | 18) => Some(73),
            (10..=15, 66, 4 | 18) => Some(7),
            _ => None,
        });
        if told.is_some() {
            return told;
        }
        // Asmodeus has both stairs in the same half.
        let (same, west, east) = match self.special.as_str() {
            "asmodeus" => (true, 4, 74),
            "baalz" => (false, 8, 70),
            "orcus" => (false, 7, 73),
            _ => return None,
        };
        let downs = self.places("down");
        let of_west = downs.iter().filter(|q| q.x < 40).count();
        let in_west = match (of_west, self.entry.x) {
            (0, _) => !same,
            (n, _) if n == downs.len() => same,
            (_, 0..=15) => true,
            (_, 65..) => false,
            _ => return None,
        };
        Some(if in_west { west } else { east })
    }

    /// Where the Castle has trap doors by its own map that nobody has told the hero of yet.
    pub fn trap_doors(&self) -> Vec<Square> {
        if self.special != "castle" {
            return Vec::new();
        }
        let mut doors = self.places("trap-door");
        doors.retain(|at| self.trap(*at).is_none());
        doors
    }

    /// Whether a square of the Sanctum that looks like floor is none, by NetHack's own map: what lies on the altar hides that, and whoever
    /// stands in a wall. Copies wrote in the dust on the altar for other dice, which had none and made Moloch angry.
    pub fn veiled(&self, at: Square) -> bool {
        if self.special != "sanctum" {
            return false;
        }
        let fits = self.fits();
        published::places(&fits, "altar").contains(&at) || published::agreed(&fits, at) == Some(Terrain::Wall)
    }

    /// The level as it is if a thing of it is at a square.
    pub fn supposing(&self, thing: &str, at: Square) -> Level {
        let mut level = self.clone();
        let holds = |l: &published::Laid| l.places(thing).any(|q| q == at);
        level.fill(&self.fits().into_iter().filter(holds).collect::<Vec<_>>());
        level
    }

    /// Fills in what nobody has seen by NetHack's own map of it, as far as all the ways it may still lie agree.
    fn draw(&mut self) {
        if !self.special.is_empty() {
            self.fill(&self.fits());
        }
    }

    /// Whether it may be the Castle's by where the hero came to it and by its stairs. Whoever comes down there lands in the first ten columns, or the
    /// last where it lies the other way, and no stairs lead on (`castle.lua`). A Healer went about the towers of a maze for 700 sets of copies.
    pub fn may_be_castle(&self) -> bool {
        !(11..69).contains(&self.entry.x) && self.stairs.iter().all(|s| s.up)
    }

    /// Takes back the name of a level, with all that its map told: hidden doors too, which are wall or rock again.
    fn unname(&mut self) {
        let fits = self.fits();
        for i in 0..CELLS {
            let is = self.cells[i].terrain();
            let typ = match is {
                _ if !self.saw(i) => continue,
                Terrain::SecretDoor => 1,
                Terrain::SecretCorridor => 0,
                _ => continue,
            };
            if published::agreed(&fits, Square::of_cell(i)) == Some(is) {
                self.cells[i] = Cell { typ, flags: 0 };
            }
        }
        self.special.clear();
        self.fill(&[]);
    }

    /// Takes in that a cell is no longer known by NetHack's own map alone.
    fn undraws(&mut self, i: u16) {
        if self.drawn.contains(&i) {
            Arc::make_mut(&mut self.drawn).remove(&i);
        }
    }

    fn fill(&mut self, fits: &[published::Laid]) {
        let told: Vec<Option<Terrain>> = (0..CELLS)
            .map(|i| published::agreed(fits, Square::of_cell(i)))
            .collect();
        self.stairs.retain(|w| !self.drawn.contains(&(w.at.cell() as u16)));
        for (i, told) in told.into_iter().enumerate() {
            let hides = matches!(told, Some(Terrain::SecretDoor | Terrain::SecretCorridor));
            // Floor that nobody has seen is drawn blank, as rock is, once a mark on it is taken back. In Vlad's Tower a Monk saw no way
            // on past such a square, and two lines were given up there.
            let blank = self.cells[i].terrain() == Terrain::Rock && told.is_some_and(|t| !Cell::drawn(Some(t)).solid());
            // A copy tells of a wall now and then where the map has floor, by something that was drawn there for a moment. One such square shut a corridor of the
            // Castle that is one wide, and a Ranger's copies stood before it for ten minutes. What the hero saw itself stays.
            let walled = told == Some(Terrain::Floor) && self.cells[i].terrain() == Terrain::Wall && self.unseen(i);
            if self.saw(i) && !blank && !walled {
                // It passes for wall or rock until it is found. And what a copy broke through is no hidden way: a Caveman searched for a door in
                // the outer wall of Asmodeus' lair, where there is none.
                let secret = matches!(self.cells[i].terrain(), Terrain::SecretDoor | Terrain::SecretCorridor);
                if hides && self.cells[i].solid() || secret && told == Some(Terrain::Wall) {
                    self.cells[i] = Cell::drawn(told);
                }
                continue;
            }
            self.cells[i] = Cell::drawn(told);
            if told.is_some() {
                if !self.drawn.contains(&(i as u16)) {
                    Arc::make_mut(&mut self.drawn).insert(i as u16);
                }
            } else {
                self.undraws(i as u16);
            }
        }
        for (thing, up) in [("up", true), ("down", false)] {
            // Ground that something lies or stands on shows as floor. A Ranger in the Sanctum had seen a thing on its only stairs, and looked for them for 240 s.
            let laden = |at: Square| self.terrain(at) == Terrain::Floor;
            if let [at] = published::places(fits, thing)[..]
                && (self.drawn.contains(&(at.cell() as u16)) || laden(at))
                && self.way(up).is_none()
            {
                let level = if up { self.place.level - 1 } else { self.place.level + 1 };
                let to = (self.place.branch == Branch::Quest).then(|| Place::new(Branch::Quest, level));
                self.stairs.push(Stairs {
                    at,
                    up,
                    ladder: false,
                    to,
                });
            }
        }
    }

    /// Takes the floor round a shop's keeper, who stands inside by its door, for the shop. None if that is what it was.
    fn shop_of(&self, keeper: Square) -> Option<Room> {
        // One that went after somebody stood in a corridor, and all the level was his shop, where a hero takes nothing and digs no
        // hole. The street of Minetown was, through a doorway with no door.
        const WIDE: u8 = 18;
        const HIGH: u8 = 10;
        let walls = |s: Square, d: Dir| {
            let wall = |n| s.step(d, n).is_some_and(|q| self.terrain(q) == Terrain::Wall);
            wall(1) && wall(-1)
        };
        let doorway = |s| walls(s, Dir::K) || walls(s, Dir::L);
        let plain = |s: Square| self.cells[s.cell()].typ != CORRIDOR && !doorway(s);
        let floor = |s: Square| self.saw(s.cell()) && self.terrain(s) == Terrain::Floor && plain(s);
        let (mut inside, mut next) = (BTreeSet::new(), vec![keeper]);
        while let Some(s) = next.pop() {
            if inside.insert(s) {
                next.extend(s.around().map(|(_, q)| q).filter(|q| floor(*q)));
            }
        }
        let shop = Room {
            low: Square::new(inside.iter().map(|s| s.x).min()?, inside.iter().map(|s| s.y).min()?),
            high: Square::new(inside.iter().map(|s| s.x).max()?, inside.iter().map(|s| s.y).max()?),
        };
        let room = plain(keeper) && shop.high.x - shop.low.x < WIDE && shop.high.y - shop.low.y < HIGH;
        (room && !self.shops.contains(&shop)).then_some(shop)
    }

    /// Ends its id by what the hero saw of it first.
    fn met(&mut self) {
        if !self.looked {
            self.looked = true;
            let mut hash = DefaultHasher::new();
            let seen = |i: usize| if self.saw(i) { self.cells[i] } else { Cell::UNSEEN };
            (0..CELLS).for_each(|i| seen(i).hash(&mut hash));
            self.id += &format!("/{:x}", hash.finish());
        }
    }

    /// Takes in that a wall no one can dig through is the level's outermost, where nothing but rock is known beyond it: then none of
    /// its row or column gives way. A line tried one after another, and gave up the Book.
    fn ends(&mut self, at: Square) {
        const NEAR: u8 = 4;
        let free = |s: Square| !self.cell(s).solid();
        let all = || (0..CELLS).map(Square::of_cell);
        let Room { mut low, mut high } = self.inner;
        if at.x <= NEAR && !all().any(|s| s.x < at.x && free(s)) {
            low.x = low.x.max(at.x + 1);
        }
        if at.x >= 79 - NEAR && !all().any(|s| s.x > at.x && free(s)) {
            high.x = high.x.min(at.x - 1);
        }
        if at.y <= NEAR && !all().any(|s| s.y < at.y && free(s)) {
            low.y = low.y.max(at.y + 1);
        }
        if at.y >= 20 - NEAR && !all().any(|s| s.y > at.y && free(s)) {
            high.y = high.y.min(at.y - 1);
        }
        self.inner = Room { low, high };
    }

    /// Whether a square is in the maze about the Castle, whose walls are dug through as any maze's are.
    pub fn castle_maze(&self, s: Square) -> bool {
        /// The Castle's own map, whichever way it is turned.
        const CASTLE: Room = Room {
            low: Square::new(9, 3),
            high: Square::new(71, 19),
        };
        let tried = self.cell(s).solid() && self.cell(s).flags == Cell::HELD;
        self.special == "castle" && !CASTLE.holds(s) && self.inner.holds(s) && !tried
    }

    /// Whether the locked door there is to stay shut: a closed shop's, or one in Minetown, where the watch sees to who breaks it. The Mines
    /// have no other doors.
    pub fn guarded(&self, s: Square) -> bool {
        self.balked(s) || self.place.branch == Branch::Mines
    }

    /// Whether the hero tried in vain to step there.
    pub fn balked(&self, s: Square) -> bool {
        self.firm.contains(&(s.cell() as u16))
    }

    /// Whether the hero knows where the teleportation trap there leads.
    pub fn sent(&self, trap: Square) -> bool {
        self.sent.iter().any(|(t, _)| *t == trap)
    }

    /// Whether the game refused that step before.
    pub fn refuses(&self, from: Square, dir: Dir) -> bool {
        self.refused.contains(&(from, dir))
    }

    /// Whether the rock there is known to stop even who walks through rock: where NetHack's own maps say so, past the outermost walls of
    /// the Sanctum's rooms, and where the hero has tried.
    pub fn firm(&self, s: Square) -> bool {
        const ROOMS: Room = Room {
            low: Square::new(6, 2),
            high: Square::new(72, 19),
        };
        let sanctum = || {
            // Between the graves and the temple's half. A corridor leads past it.
            let band = match self.up() {
                Some(up) if up.x < 39 => 36..=38,
                _ => 40..=42,
            };
            !ROOMS.holds(s) || band.contains(&s.x)
        };
        self.firm.contains(&(s.cell() as u16))
            || match self.special.as_str() {
                "sanctum" => sanctum(),
                "astral" => true,
                n => TOWER.holds(s) && (n.starts_with("wizard") || self.may_be_tower()),
            }
    }

    /// Whether it is one of the three with the Wizard's Tower, or may be and nothing seen tells against it. A xorn went up to the walls of one
    /// that it had no map of for three minutes, to come through to the other side.
    fn may_be_tower(&self) -> bool {
        let deep = self.place.branch == Branch::Gehennom && (11..=18).contains(&self.place.level);
        published::is_tower(self.outline).unwrap_or(deep && self.special.is_empty() && self.outline.1 == 0)
    }

    /// Whether it is rock where nothing that stands on a floor comes beside a xorn.
    pub fn buried(&self, s: Square) -> bool {
        let rock = |q: Square| matches!(self.terrain(q), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
        rock(s) && s.around().all(|(_, q)| rock(q))
    }

    /// Whether rock, a wall or a tree there is known to stop a dig: at the level's edge, and where NetHack's own maps say so
    /// (`dat/*.lua`). Of the levels that have only some such walls the game says it when it is tried.
    pub fn undiggable(&self, s: Square) -> bool {
        const HARD: [&str; 4] = ["valley", "sanctum", "castle", "astral"];
        let n = self.special.as_str();
        // Trees grow at random in the open woods before Orion's, and one before the only gap shut out three Rangers. Those that no
        // wand fells say so.
        let quest = ["-strt", "-loca", "-goal"].iter().any(|l| n.ends_with(l)) && self.terrain(s) != Terrain::Tree;
        let branch = matches!(self.place.branch, Branch::Vlad | Branch::Sokoban);
        let tried = self.cell(s).solid() && self.cell(s).flags == Cell::HELD;
        tried
            || !self.inner.holds(s) && self.place.branch != Branch::Planes
            || quest
            || branch
            || HARD.contains(&n)
            || n.starts_with("wizard") && TOWER.holds(s)
    }

    /// Whether a dig down goes through its floor, by the special levels that have a hard one and by where a branch ends.
    pub fn digs_down(&self) -> bool {
        const HARD: [&str; 3] = ["valley", "sanctum", "castle"];
        /// One that is too hard at so many squares is so all over. At its edge a level that is not has some, too.
        const TRIED: usize = 3;
        let n = self.special.as_str();
        let quest =
            ["-strt", "-loca", "-goal"].iter().any(|l| n.ends_with(l)) && !["Mon-loca", "Rog-loca"].contains(&n);
        let tower = n.starts_with("wizard") || self.place.branch == Branch::Vlad;
        let aloft = matches!(self.place.branch, Branch::Planes | Branch::Sokoban);
        let last = self.trap_of(TrapKind::VibratingSquare).is_some();
        // Chance fills the level that Vlad's Tower stands on, and no such floor is hard: a Samurai took three squares for all of it.
        let vlads = self.ways.iter().any(|(_, to)| to.branch == Branch::Vlad) && self.place.branch == Branch::Gehennom;
        !(quest || tower || aloft || last || HARD.contains(&n) || self.hard.len() >= TRIED && !vlads)
    }

    /// Whether the hero found its floor there too hard to dig through.
    pub fn too_hard(&self, s: Square) -> bool {
        self.hard.contains(&(s.cell() as u16))
    }

    pub fn cell(&self, s: Square) -> Cell {
        self.cells.get(s.cell()).copied().unwrap_or_default()
    }

    pub fn terrain(&self, s: Square) -> Terrain {
        self.cell(s).terrain()
    }

    /// The squares someone has seen that are no rock or wall.
    pub fn known(&self) -> impl Iterator<Item = Square> {
        let open = self.cells.iter().enumerate().filter(|(_, c)| !c.solid());
        open.map(|(i, _)| Square::of_cell(i))
    }

    /// Whether a square is where the Wizard's Tower has its ladders, and the level is one of its three.
    fn in_tower(&self, at: Square) -> bool {
        LADDERS.holds(at) && (self.special.starts_with("wizard") || published::is_tower(self.outline) == Some(true))
    }

    /// Whether stairs or a ladder are a way for the hero from where it stands. Nobody digs or walks through the walls of the Wizard's Tower: a Priest
    /// whose copies had seen the ladder in there took it for the stairs up, and stood before the outer wall for ten minutes.
    pub fn leads_on(&self, way: &Stairs) -> bool {
        self.within || !self.in_tower(way.at)
    }

    /// The squares of a terrain.
    pub fn squares(&self, of: Terrain) -> impl Iterator<Item = Square> {
        self.cells
            .iter()
            .enumerate()
            .filter(move |(_, c)| c.terrain() == of)
            .map(|(i, _)| Square::of_cell(i))
    }

    /// Whether nothing solid stands on the straight line between two squares.
    pub fn clear(&self, from: Square, to: Square) -> bool {
        let far = i16::from(from.dist(to));
        // The nearest square to the line, `n` steps along it.
        let on =
            |a: u8, b: u8, n: i16| i16::from(a) + ((i16::from(b) - i16::from(a)) * n * 2 + far).div_euclid(far * 2);
        (1..far).all(|n| Square::on_map(on(from.x, to.x, n), on(from.y, to.y, n)).is_some_and(|s| self.open(s)))
    }

    /// Whether a missile or a ray flies over the square.
    pub fn open(&self, s: Square) -> bool {
        !matches!(
            self.terrain(s),
            Terrain::Unseen
                | Terrain::Rock
                | Terrain::Wall
                | Terrain::Tree
                | Terrain::SecretDoor
                | Terrain::SecretCorridor
                | Terrain::Raised
                | Terrain::Door(Door::Closed | Door::Locked)
        )
    }

    /// The square in the middle of its walls, or, with none, of all that was seen and is not rock.
    pub fn middle(&self) -> Option<Square> {
        let walls = ends(&self.cells, |t| t == Terrain::Wall);
        walls
            .or_else(|| ends(&self.cells, |t| !matches!(t, Terrain::Unseen | Terrain::Rock)))
            .map(Room::middle)
    }

    pub fn trap(&self, s: Square) -> Option<Trap> {
        self.traps.iter().copied().find(|t| t.at == s)
    }

    /// The first trap of a kind: each level has one portal, and one level the vibrating square.
    pub fn trap_of(&self, kind: TrapKind) -> Option<Trap> {
        self.traps.iter().copied().find(|t| t.kind == kind)
    }

    /// This branch's own stairs or ladder up or down, not another's that leaves it. The Wizard's Tower has ladders inside,
    /// which no way outside leads to.
    pub fn way(&self, up: bool) -> Option<Stairs> {
        self.stairs
            .iter()
            .copied()
            .filter(|s| s.up == up && s.to.is_none_or(|p| p.branch == self.place.branch) && self.leads_on(s))
            .min_by_key(|s| s.ladder)
    }

    /// What leads from where it stands to another level, stairs before a ladder.
    pub fn leading(&self, to: Place) -> Option<Stairs> {
        let there = |s: &Stairs| s.to == Some(to) && self.leads_on(s);
        self.stairs.iter().copied().filter(there).min_by_key(|s| s.ladder)
    }

    /// The stairs up on the way out of the dungeon. The Valley's and Dlvl 1's lead into another branch. Those to Sokoban are no way
    /// out: copies of the climb that had seen no others went up them.
    pub fn up(&self) -> Option<Square> {
        self.ups().first().copied()
    }

    /// Those that may be, as nobody has taken them yet, the ladders last.
    pub fn ups(&self) -> Vec<Square> {
        let aside = |p: Place| p.branch != self.place.branch && matches!(p.branch, Branch::Sokoban | Branch::Vlad);
        let out = self
            .stairs
            .iter()
            .filter(|s| s.up && !s.to.is_some_and(aside) && self.leads_on(s));
        let mut out: Vec<&Stairs> = out.collect();
        // Those known to be come before all others.
        out.sort_by_key(|s| (s.ladder, s.to.is_none()));
        let known = out.iter().take_while(|s| s.to.is_some() && !s.ladder).count();
        out.truncate(if known > 0 { known } else { out.len() });
        out.into_iter().map(|s| s.at).collect()
    }

    /// The stairs, ladder or portal into another branch.
    pub fn way_into(&self, branch: Branch) -> Option<Square> {
        let stairs = self.stairs.iter().map(|s| (s.at, s.to));
        let portals = self
            .traps
            .iter()
            .filter(|t| t.kind == TrapKind::MagicPortal)
            .map(|t| (t.at, t.to));
        stairs
            .chain(portals)
            .find(|(_, to)| to.is_some_and(|p| p.branch == branch))
            .map(|(at, _)| at)
    }

    /// Whether the square is in a shop.
    pub fn shop(&self, s: Square) -> bool {
        self.shops.iter().any(|r| r.holds(s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Monk with the Amulet knew them no more, and looked for them in all eight parts of a level that is mostly water, 126 times.
    #[test]
    fn medusas_stairs_up_are_where_her_maps_have_them() {
        let place = Place::new(Branch::Doom, 23);
        for (name, low, high) in [
            ("medusa-1", (8, 15), (8, 15)),
            ("medusa-2", (7, 10), (7, 10)),
            ("medusa-3", (35, 2), (42, 8)),
            ("medusa-4", (70, 1), (77, 20)),
        ] {
            let entry = Spot {
                place,
                at: Square::new(40, 10),
            };
            let mut level = Level::blank(entry, 23, "a level".to_owned());
            level.special = "medusa".to_owned();
            let laid = published::fitting(name, entry.at, |_| None)[0];
            for i in 0..CELLS {
                let is = laid.terrain(Square::of_cell(i));
                if is != Some(Terrain::Stairs) {
                    level.cells[i] = Cell::drawn(is);
                }
            }
            let shores = level.shores();
            let within = |q: &Square| (low.0..=high.0).contains(&q.x) && (low.1..=high.1).contains(&q.y);
            assert!(!shores.is_empty() && shores.iter().all(within), "{name}: {shores:?}");
            let mut dungeon = Dungeon::new("a dungeon".to_owned());
            dungeon.enter(place, 23);
            dungeon.levels.insert(place, Arc::new(level));
            dungeon.knows_shore(place);
            let up = dungeon.level(place).and_then(|l| l.up());
            assert_eq!(up, (low == high).then(|| Square::new(low.0, low.1)), "{name}");
        }
    }

    /// Whoever levitates kicks no door open. Heroes put the ring on for Medusa's sea and took it off before the locked door of her closet, 74 sets of
    /// copies in one game.
    #[test]
    fn the_doors_of_medusas_closet_come_before_her_sea() {
        let entry = Spot {
            place: Place::new(Branch::Doom, 23),
            at: Square::new(40, 10),
        };
        let mut level = Level::blank(entry, 23, "a level".to_owned());
        let laid = published::fitting("medusa-1", entry.at, |_| None)[0];
        for i in 0..CELLS {
            level.cells[i] = Cell::drawn(laid.terrain(Square::of_cell(i)));
        }
        let [from] = published::places(&[laid], "down")[..] else {
            panic!("one stair down");
        };
        let [to] = published::places(&[laid], "up")[..] else {
            panic!("one stair up");
        };
        let afoot = route::Way {
            secrets: true,
            ..route::Way::default()
        };
        let aloft = route::Way { floats: true, ..afoot };
        let mut shut = Vec::new();
        while let Some(Some(door)) = route::shut_off(&level, from, to, &afoot, &aloft, &[]) {
            shut.push(level.terrain(door));
            // It is broken in, and the way goes on.
            level.cells[door.cell()] = Cell { typ: 23, flags: 1 };
        }
        assert_eq!(shut, [Terrain::Door(Door::Locked), Terrain::SecretDoor]);
        assert_eq!(route::shut_off(&level, from, to, &afoot, &aloft, &[]), Some(None));
        // Nothing but the air leads there, and where its feet do it needs no ring.
        assert_eq!(route::shut_off(&level, from, to, &afoot, &afoot, &[]), None);
        assert_eq!(route::shut_off(&level, from, from, &afoot, &aloft, &[]), None);
    }

    /// A thing lay on the Sanctum's only stairs, and the ground under it shows as floor.
    #[test]
    fn the_sanctums_stairs_are_known_under_what_lies_on_them() {
        let entry = Spot {
            place: Place::new(Branch::Gehennom, 20),
            at: Square::new(66, 17),
        };
        let mut level = Level::blank(entry, 45, "a level".to_owned());
        level.special = "sanctum".to_owned();
        let laid = published::fitting("sanctum", entry.at, |_| None)[0];
        let up = published::places(&[laid], "up")[0];
        for i in 0..CELLS {
            let is = laid.terrain(Square::of_cell(i));
            let is = if is == Some(Terrain::Stairs) {
                Some(Terrain::Floor)
            } else {
                is
            };
            level.cells[i] = Cell::drawn(is);
        }
        assert_eq!(level.up(), None);
        level.draw();
        assert_eq!(level.up(), Some(up));
    }

    /// Of the four walls about the stairs of the Wizard's third Quest level one has a hidden door, any of them.
    #[test]
    fn a_door_may_be_hidden_right_beside_the_stairs() {
        let entry = Spot {
            place: Place::new(Branch::Quest, 3),
            at: Square::new(3, 17),
        };
        let mut level = Level::blank(entry, 18, "a level".to_owned());
        let laid = published::fitting("Wiz-loca", entry.at, |_| None).swap_remove(0);
        for i in 0..CELLS {
            level.cells[i] = Cell::drawn(laid.terrain(Square::of_cell(i)));
        }
        let down = published::places(&[laid], "down")[0];
        let beside = |dir| (down.step(dir, 1), down.step(dir, 2));
        let of = |s: Option<Square>, is| s.is_some_and(|s| level.terrain(s) == is);
        let sides = [Dir::H, Dir::L].map(beside);
        let side = sides.iter().find(|s| of(s.0, Terrain::Wall) && of(s.1, Terrain::Floor));
        let (Some(wall), Some(at)) = *side.expect("a wall beside the stairs") else {
            panic!("off the map");
        };
        let mut s = crate::state::State {
            ruleset: &crate::ruleset::NO_WISHSCUM,
            ..Default::default()
        };
        (s.hero.place, s.hero.at) = (entry.place, at);
        let mut dungeon = Dungeon::new("a dungeon".to_owned());
        dungeon.enter(entry.place, 18);
        dungeon.levels.insert(entry.place, Arc::new(level));
        s.dungeon = Arc::new(dungeon);
        // All the others have been searched for long.
        let mut searched = vec![200; CELLS];
        searched[wall.cell()] = 0;
        assert!(s.hides(&searched, &mut |_| 0).is_some_and(|q| q.beside(wall)));
    }

    /// A hero with the Amulet looked for the Castle's stairs up in all parts of its level, from the end where they never are, and fell through its trap
    /// doors ten times.
    #[test]
    fn the_castles_stairs_up_are_at_the_drawbridges_end() {
        let place = Place::new(Branch::Doom, 27);
        // The wall between the courtyard and the barracks, on a level as it is drawn and on one turned over.
        for (wall, banks, door) in [
            (None, vec![5, 75], 49),
            (Some(24), vec![5], 49),
            (Some(56), vec![75], 31),
        ] {
            let entry = Spot {
                place,
                at: Square::new(75, 9),
            };
            let mut level = Level::blank(entry, 27, "a level".to_owned());
            level.special = "castle".to_owned();
            if let Some(x) = wall {
                level.cells[Square::new(x, 8).cell()] = Cell::drawn(Some(Terrain::Wall));
            }
            assert_eq!(level.banks(), banks);
            let mut dungeon = Dungeon::new("a dungeon".to_owned());
            dungeon.enter(place, 27);
            dungeon.levels.insert(place, Arc::new(level));
            dungeon.knows_trap_doors(place);
            let level = dungeon.level(place).expect("the level");
            let falls = level.trap(Square::new(door, 11)).map(|t| t.kind);
            assert_eq!(falls, Some(TrapKind::TrapDoor));
            assert!(level.trap_doors().is_empty());
        }
    }

    /// A Rogue came up beside stairs that somebody stood on, on the stairs up, which were taken for the ones that he had come by.
    #[test]
    fn the_bare_map_tells_which_way_stairs_go() {
        let (place, below) = (Place::new(Branch::Gehennom, 18), Place::new(Branch::Gehennom, 19));
        let (up, down) = (Square::new(69, 14), Square::new(69, 15));
        let level = Level::blank(Spot { place, at: up }, 43, "a level".to_owned());
        let mut dungeon = Dungeon::new("a dungeon".to_owned());
        dungeon.levels.insert(place, Arc::new(level));
        dungeon.stands(place, up, false);
        dungeon.look(place, |l| l.leads(up, below));
        assert_eq!(dungeon.level(place).and_then(|l| l.up()), None);
        dungeon.stands(place, up, true);
        dungeon.stands(place, down, false);
        dungeon.look(place, |l| l.leads(down, below));
        let level = dungeon.level(place).expect("the level");
        assert_eq!((level.up(), level.way(false).map(|w| w.at)), (Some(up), Some(down)));
        assert_eq!(level.ways, [(down, below)]);
    }

    /// Whoever comes up into Orcus' town stands on one of four squares, and the stairs up are at the other end of the level.
    #[test]
    fn orcus_town_is_known_from_its_stairs_down() {
        let place = Place::new(Branch::Gehennom, 12);
        let come = |at: Square, about: Terrain| {
            let entry = Spot { place, at };
            let mut level = Level::blank(entry, 39, "a level".to_owned());
            for (_, q) in at.around() {
                level.cells[q.cell()] = Cell::drawn(Some(about));
            }
            level.cells[at.cell()] = Cell::drawn(Some(Terrain::Stairs));
            level.sight.news = true;
            let mut dungeon = Dungeon::new("a dungeon".to_owned());
            dungeon.enter(place, 39);
            dungeon.levels.insert(place, Arc::new(level));
            dungeon.stands(place, at, false);
            dungeon.fits(place, "Bar");
            dungeon
        };
        // The street that leads out of the town, and the altar.
        for (x, y, column, gate, altar) in [
            (66, 18, 7, (33, 9), (57, 10)),
            (66, 4, 7, (33, 13), (57, 12)),
            (14, 18, 73, (47, 9), (23, 10)),
            (14, 4, 73, (47, 13), (23, 12)),
        ] {
            let at = Square::new(x, y);
            let town = come(at, Terrain::Floor);
            let level = town.level(place).expect("the level");
            assert_eq!(
                (level.special.as_str(), level.upward()),
                ("orcus", Some(column)),
                "{at:?}"
            );
            assert_eq!(level.terrain(Square::new(gate.0, gate.1)), Terrain::Floor);
            assert_eq!(level.terrain(Square::new(altar.0, altar.1)), Terrain::Altar);
            // A maze may have its stairs there too, and copies look at that end first all the same.
            let maze = come(at, Terrain::Wall);
            let level = maze.level(place).expect("the level");
            assert_eq!((level.special.as_str(), level.upward()), ("", Some(column)), "{at:?}");
        }
        // Whoever falls into it comes down where the stairs up are.
        for (name, x, column) in [
            ("orcus", 9, Some(7)),
            ("orcus", 70, Some(73)),
            ("baalz", 12, Some(8)),
            ("asmodeus", 76, Some(74)),
            ("orcus", 40, None),
            ("", 9, None),
        ] {
            let entry = Spot {
                place,
                at: Square::new(x, 9),
            };
            let mut level = Level::blank(entry, 39, "a level".to_owned());
            level.special = name.to_owned();
            assert_eq!(level.upward(), column, "{name} {x}");
        }
    }

    /// Heroes with the Amulet who came up from the Valley took the Castle for a maze, as its notes had stairs down then.
    #[test]
    fn the_level_above_the_valley_is_the_castle() {
        let place = Place::new(Branch::Doom, 27);
        for (valley, name) in [(28, "castle"), (30, "")] {
            for had in ["castle", ""] {
                let entry = Spot {
                    place,
                    at: Square::new(75, 9),
                };
                let mut level = Level::blank(entry, 27, "a level".to_owned());
                level.special = had.to_owned();
                let mut dungeon = Dungeon::new("a dungeon".to_owned());
                dungeon.enter(place, 27);
                dungeon.levels.insert(place, Arc::new(level));
                dungeon.look(place, |_| {});
                dungeon.enter(Place::new(Branch::Gehennom, 1), valley);
                dungeon.stands(place, Square::new(73, 15), false);
                dungeon.fits(place, "Bar");
                assert_eq!(dungeon.level(place).map(|l| l.special.as_str()), Some(name), "{had:?}");
                assert_eq!(dungeon.special("castle"), (!name.is_empty()).then_some(place));
            }
        }
    }

    /// A hero who comes up to a level of the Wizard's Tower has seen none of its walls, and knows it by the first of the three.
    #[test]
    fn the_first_level_of_the_wizards_tower_tells_the_two_below_it() {
        let mut dungeon = Dungeon::new("a dungeon".to_owned());
        let place = |level: u8| Place::new(Branch::Gehennom, level);
        for (level, name) in [(12, "wizard1"), (15, ""), (14, ""), (13, "")] {
            let entry = Spot {
                place: place(level),
                at: Square::new(5, 5),
            };
            let depth = 26 + i16::from(level);
            let mut new = Level::blank(entry, depth, format!("level {level}"));
            new.special = name.to_owned();
            dungeon.enter(place(level), depth);
            dungeon.levels.insert(place(level), Arc::new(new));
            dungeon.look(place(level), |_| {});
        }
        let named = |l: u8| dungeon.level(place(l)).map(|l| l.special.clone());
        assert_eq!(
            [12, 13, 14, 15].map(named),
            ["wizard1", "wizard2", "wizard3", ""].map(|n| Some(n.to_owned()))
        );
        dungeon.stands(place(14), Square::new(36, 10), true);
        assert_eq!(dungeon.level(place(14)).and_then(|l| l.up()), None);
    }

    /// The ladder inside of the Wizard's Tower passed for the stairs up of its level, for a hero outside of it.
    #[test]
    fn a_ladder_in_the_wizards_tower_is_a_way_for_who_is_inside() {
        let place = Place::new(Branch::Gehennom, 12);
        // One mirrored, and one also turned over.
        for (name, ladder) in [("wizard2", Square::new(43, 6)), ("wizard3", Square::new(44, 10))] {
            let entry = Spot {
                place,
                at: Square::new(5, 5),
            };
            let mut level = Level::blank(entry, 40, "a level".to_owned());
            level.special = name.to_owned();
            let mut dungeon = Dungeon::new("a dungeon".to_owned());
            dungeon.levels.insert(place, Arc::new(level));
            let mut dungeon = Arc::new(dungeon);
            Arc::make_mut(&mut dungeon).stands(place, ladder, true);
            let up = |d: &Arc<Dungeon>| d.level(place).and_then(|l| l.up());
            assert_eq!(up(&dungeon), None);
            for (at, way) in [(40, Some(ladder)), (24, None), (56, None)] {
                Dungeon::treads(&mut dungeon, place, Square::new(at, 9));
                assert_eq!(up(&dungeon), way);
            }
            // The stairs outside are a way, and on another level so is what lies in the middle.
            let stairs = Square::new(20, 9);
            Arc::make_mut(&mut dungeon).stands(place, stairs, true);
            assert_eq!(up(&dungeon), Some(stairs));
            // Both lead to the level above. Mirrored, the tower has its outer wall at column 55: a Ranger dug at that for 249 s, for the ladder.
            let mut level = Level::clone(dungeon.level(place).expect("the tower"));
            let above = Place::new(Branch::Gehennom, 11);
            level.stairs.iter_mut().for_each(|s| s.to = Some(above));
            assert_eq!(level.leading(above).map(|s| s.at), Some(stairs));
            level.stairs.retain(|s| s.at == ladder);
            assert_eq!(level.leading(above).map(|s| s.at), None);
            assert!([25, 28, 52, 55].iter().all(|x| level.undiggable(Square::new(*x, 9))));
            assert!(!level.undiggable(Square::new(56, 9)));
            let maze = Place::new(Branch::Gehennom, 9);
            let mut level = Level::blank(
                Spot {
                    place: maze,
                    at: stairs,
                },
                37,
                "a maze".to_owned(),
            );
            level.stairs.push(Stairs {
                at: ladder,
                up: true,
                ladder: false,
                to: None,
            });
            assert_eq!(level.up(), Some(ladder));
        }
    }
}
