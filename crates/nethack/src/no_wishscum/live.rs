//! How it lives: a stretch at a time, each played in copies of the very level it stands on, and then as the best of them went.

use std::sync::Arc;
use std::time::Duration;

use super::{Been, brawl, castle, delve, flee, jump, lake, loot, past, proof, quest, scribe, shape, shots, trek, wand};
use crate::copies::{Tried, Verdict};
use crate::data::role::Race;
use crate::data::{Class, Kind, Slot, Species};
use crate::dice;
use crate::geom::{Branch, Place, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::kit::XL;
use crate::legs::fit::enhance;
use crate::legs::stock::{self, dig};
use crate::legs::vlad::DEEPEST;
use crate::look;
use crate::map::route::Reach;
use crate::map::{Level, Terrain};
use crate::moves::{back, beside, mend, steady, take_portal, take_stairs, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::state::{Form, Item, State};
use crate::text::{Conditions, Hunger, Load};
use futures::future::BoxFuture;

/// The copies of a stretch, the turns one takes at the most, and the requests.
const COPIES: usize = 32;
const TURNS: i64 = 150;
const ASKS: usize = 60;
/// A set ends after so long at the most.
const LONGEST: Duration = Duration::from_secs(8);
/// Stretches that show nothing new, after which a level is done with.
const DRY: u8 = 2;

/// How near a foe is met.
const NEAR: u8 = 4;

/// The experience level a depth asks for.
fn asks(depth: i16) -> u8 {
    match depth {
        ..=2 => 1,
        3 => 2,
        4 => 4,
        5 => 5,
        6 => 6,
        7..=9 => 7,
        10..=12 => 8,
        13..=14 => 9,
        // Heroes that stood on the levels from here on to grow to the 12th died there, or stood for half an hour.
        _ => 10,
    }
}

/// The best piece for each slot, by what it takes off AC.
fn best_of_each<'a>(items: impl Iterator<Item = &'a Item> + Clone, worth: fn(&Item) -> i32) -> i64 {
    const SLOTS: [Slot; 7] = [
        Slot::Suit,
        Slot::Cloak,
        Slot::Helm,
        Slot::Shield,
        Slot::Gloves,
        Slot::Boots,
        Slot::Shirt,
    ];
    let best = |slot: Slot| {
        let of = items.clone().filter(|i| i.slot() == Some(slot));
        of.map(worth).max().unwrap_or(0)
    };
    SLOTS.into_iter().map(|slot| i64::from(best(slot))).sum()
}

impl State {
    /// What its armor is good for, worn or not.
    pub fn wardrobe(&self) -> i64 {
        best_of_each(self.pack.items.iter(), Item::ac)
    }

    /// The same with what it laid down of its own will, and as if nothing were rusted, burnt or rotted: what it has not lost.
    pub fn armor_left(&self) -> i64 {
        let laid = self.laid.iter().map(|(_, i)| i);
        best_of_each(self.pack.items.iter().chain(laid), Item::dear)
    }

    /// What the armor it wears is good for.
    pub fn clad(&self) -> i64 {
        let worn = self.pack.items.iter().filter(|i| i.on());
        worn.map(|i| i64::from(i.ac())).sum()
    }

    /// What each part of its body that it can clothe has for it: the best that it holds there, worn or not, and nothing where it is bare. A
    /// weapon for both hands leaves none for a shield.
    fn outfit(&self) -> impl Iterator<Item = Option<i64>> {
        const SLOTS: [Slot; 6] = [
            Slot::Suit,
            Slot::Cloak,
            Slot::Helm,
            Slot::Shield,
            Slot::Gloves,
            Slot::Boots,
        ];
        let bars = |slot: Slot| match slot {
            Slot::Suit => self.martial(),
            Slot::Shield => self.martial() || self.two_handed(),
            _ => false,
        };
        let sound = |i: &&Item| {
            let left = i.cursed() || i.name.contains("unpaid") || loot::hampers(i) || self.found.unfit.contains(&i.id);
            i.on() || !left
        };
        SLOTS.into_iter().filter(move |slot| !bars(*slot)).map(move |slot| {
            let of = self.pack.items.iter().filter(|i| i.slot() == Some(slot)).filter(sound);
            of.map(|i| i64::from(i.ac().max(0))).max()
        })
    }

    /// The parts of its body that it has nothing for.
    pub fn gaps(&self) -> i64 {
        self.outfit().map(|best| i64::from(best.is_none())).sum()
    }

    /// What all that it can wear at once is good for, and as much as two points for each part of its body that this covers: a better piece may
    /// come later, and few come at all.
    pub fn dressed(&self) -> i64 {
        const PIECE: i64 = 2;
        self.outfit().flatten().map(|points| PIECE + points).sum()
    }

    /// What it holds: that armor, with a point for each thing in its pack.
    fn holds(&self) -> i64 {
        self.wardrobe() + self.pack.items.len() as i64
    }

    /// Squares of the level that are known.
    pub(super) fn mapped(&self) -> i64 {
        self.level().map_or(0, |l| l.known().count() as i64)
    }

    /// What it cost to have a god turn away: none hears the hero again, and it starves.
    pub fn wronged(&self, from: &State) -> i64 {
        let angry = self.hero.favor.angry && !from.hero.favor.angry;
        // Minetown's watch does not forget, and its captain killed two heroes of 26.
        let watch = |s: &State| {
            s.foes()
                .any(|m| m.name.contains("watchman") || m.name.contains("watch captain"))
        };
        // Nor does the keeper of a shop, who follows it to other levels: he ended ten lives in 52 games, at level 7 or 8 most of them.
        let keeper = |s: &State| s.foes().any(|m| m.is(&[Species::SHOPKEEPER]));
        3000 * i64::from(angry)
            + 2000 * i64::from(watch(self) && !watch(from))
            + 2000 * i64::from(keeper(self) && !keeper(from))
            + 150 * i64::from(from.luck() - self.luck()).max(0)
    }

    /// What it is worth to stand as it does, for a choice between copies of one moment.
    pub fn value(&self, from: &State) -> i64 {
        let h = &self.hero;
        let hp = 100 * i64::from(h.hp) / i64::from(h.hp_max.max(1));
        // Another level that it knew has nothing new for it: copies went up two levels to one that was well known, for the sake of that,
        // and the hero down again, for 250 seconds.
        let known = h.place != from.hero.place && from.dungeon.level(h.place).is_some();
        let ground = if known { 0 } else { self.mapped() - from.mapped() };
        let down = i64::from(!known && self.level().is_some_and(|l| l.way(false).is_some()));
        // Past the level that is asked of it armor does more for it than another.
        let (asked, more) = (
            self.grown().min(100 * i64::from(XL)),
            (self.grown() - 100 * i64::from(XL)).max(0),
        );
        4 * asked + more + hp.min(80) + 110 * i64::from(10 - h.ac) + ground / 3 + self.gear()
            - self.risk() / 4
            - if h.polymorphed { 400 } else { 0 }
            - match h.hunger {
                Hunger::Hungry => 150,
                h if h >= Hunger::Weak => 300,
                // It eats what lies there before it has to.
                _ => ((h.turn - self.found.ate - 400) / 8).clamp(0, 120),
            }
            + 40 * down
            // What it had not tried, as a scroll that takes it off the level, may cost it all the way there.
            - if from.in_gehennom() && !self.in_gehennom() { 5000 } else { 0 }
            - self.wronged(from)
            - self.robbed_of(from)
            - 1500 * i64::from(h.lycanthrope && !from.hero.lycanthrope)
            - (h.turn - from.hero.turn) / 10
    }
}

/// Turns on one level, after which the hero has seen enough of it.
const CAMPED: i64 = 6000;

/// Turns on one level, after which it goes on whatever its level of experience. Little comes by to grow on: heroes waited 2,000 turns of the
/// 13,000 they took to the Castle, 1,200 of them on Dlvl 1 to 4, and an Archeologist 2,600 on Dlvl 2 for three levels of experience.
const LONG: i64 = 1200;
const SHORT: i64 = 250;

/// The last level that is always above Medusa's (`dungeon.lua`).
const WAITS: u8 = 20;

/// The highest level the Castle lies on, and the lowest (`dungeon.lua`).
const LAST: u8 = 25;
pub const LOWEST: u8 = 29;

/// The levels of the Mines that are looked over for a pick-axe, those above Minetown at the least.
const MINED: u8 = 3;

/// The last level of the Mines at the most.
const MINES: u8 = 8;

/// The lowest level it goes back up to the Mines from.
const FAR: u8 = 8;

/// The experience level the Mines ask of it.
const MINER: u8 = 5;

/// Sets of copies that look for a hidden way in vain, after which a level has none it can find.
const SHUT: u8 = 5;

/// Where it goes once a level is done with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Down,
    /// Through the floor.
    Dig,
    Mines(Square),
    /// To the level above, toward the Mines.
    Up,
    /// Out of a branch it has no more use for.
    Back,
    Stay,
    /// Waits for what comes, to grow on it.
    Camp,
}

impl State {
    pub fn been(&self, place: Place) -> Been {
        self.found.levels.get(&place).copied().unwrap_or_default()
    }

    /// Whether Medusa's level lies above.
    pub fn past_medusa(&self) -> bool {
        let above = (WAITS..self.hero.place.level).map(|l| Place::new(Branch::Doom, l));
        // One that fell past her never saw her level, but the Castle and all of Gehennom are below it.
        self.at_castle()
            || self.in_gehennom()
            || self.in_branch(Branch::Doom) && above.filter_map(|p| self.dungeon.level(p)).any(|l| l.isles())
    }

    /// Whether it is fit for the Castle and holds what lets it in, unless it has been there. Without that it goes no further than above
    /// Medusa's, and soon on a trip for it ([`trip`](crate::race::trip)). Of 12 heroes that waited there to reach the 14th level 2 were
    /// below her in four minutes, and of 12 that went on from the tenth 8.
    pub fn matches_castle(&self) -> bool {
        let grown = !self.found.trip.grows || self.reached.contains(&Goal::Xl);
        self.bound() && (self.plays() && grown || self.reached.contains(&Goal::Wand))
    }

    /// Whether it is up to the way past Medusa.
    fn bound(&self) -> bool {
        const READY: u8 = 10;
        // There is little to eat from here on, so it goes fed, or with a meal.
        let fed = !self.waits() || self.provided();
        // Nothing but a hole leads off the isle it comes to there.
        let holes = !self.waits() || self.bores();
        self.hero.xl >= READY && fed && holes
    }

    /// Whether it has the Castle behind it and grows till the Quest takes it, on the portal's level or below. A Ranger that had jumped up
    /// from the Castle for the Bell dug itself all the way down again.
    fn fetches(&self) -> bool {
        let portal = self.dungeon.way_into(Branch::Quest).map(|(from, _)| from.level);
        // Its leader calls on the portal's level, which is the 16th at the most (`dungeon.lua`).
        let below = self.hero.place.level >= portal.unwrap_or(16);
        self.reached.contains(&Goal::Wand) && self.quests() && !self.strands() && below
    }

    /// Whether it goes straight down to the Castle: it has what that asks for, and each level it looks about on may be its last.
    fn dives(&self) -> bool {
        const FROM: u8 = 12;
        /// With so many scrolls it does so from any level: heroes looked about for 25 seconds a game above the 12th with all of that, and 34 of
        /// 44 came to the Castle with 15 or more, where ten are enough.
        const PAPER: u32 = 10;
        let place = self.hero.place;
        let down = place.branch == Branch::Doom && (place.level >= FROM || self.papers() >= PAPER);
        down && !self.fetches() && self.digs() && self.bound() && self.plays() && !self.starves()
    }

    /// Whether it stands where it waits to be fit for the Castle: above Medusa's. Between her and the Castle most levels are mazes, with
    /// a minotaur in two of three, which kills most heroes of the 14th level in three turns.
    fn waits(&self) -> bool {
        self.in_branch(Branch::Doom) && self.hero.place.level >= WAITS && !self.past_medusa()
    }

    /// Whether it has anything at all that makes a hole.
    pub fn bores(&self) -> bool {
        self.digs() || self.wrests().is_some()
    }

    pub fn digs(&self) -> bool {
        let pick = self.pack.all().any(|i| self.digs_with(i));
        !self.hero.polymorphed && (pick || self.digger().is_some())
    }

    /// The letter of a wand of digging that is empty. One zap in 121 has one more (`zap.c` `zappable`).
    pub fn wrests(&self) -> Option<char> {
        let empty = |i: &crate::state::Item| i.kind == Kind::WAN_DIGGING && i.spe <= 0 && !i.cursed();
        self.pack.find(empty).filter(|_| !self.hero.polymorphed)?.letter
    }

    /// Whether the Mines hold nothing more for it.
    fn mined(&self) -> bool {
        // Its dwarves carry the best armor there is on the first levels, beside the picks, and more lies at their end. Nothing is hidden on
        // its levels: one with no way down in sight ends the trip as well.
        let clad = self.hero.ac <= 4 || self.martial();
        // It goes to their end, but where their dwarves are its friends, and carry all that off in peace, only when nothing else leads
        // down.
        let friends = matches!(self.hero.race, Race::Dwarf | Race::Gnome);
        let last = if friends && !self.held_up() { MINED } else { MINES };
        let far = |(p, been): (&Place, &Been)| {
            let shut = been.dry >= 2 * DRY && self.dungeon.level(*p).is_some_and(|l| l.way(false).is_none());
            p.branch == Branch::Mines && (p.level > last || p.level == last && been.dry >= DRY || shut)
        };
        // A Rogue that saw their stairs and no way to them went about two levels for 4,000 turns.
        const VAIN: u8 = 12;
        let way = self.dungeon.way_into(Branch::Mines).map(|(from, _)| from);
        let barred = way.is_some_and(|from| self.been(from).dry > VAIN && !self.shut(from));
        // Nor does one that has the Castle's wand look for gear there: a Tourist stood in them for 13,000 turns on his way to the Quest.
        let past = self.reached.contains(&Goal::Wand);
        // Nor does one that has all that the Castle asks for, and is up to the levels down to the 12th: of 18 heroes 11 went on to their end with
        // that, for 13 seconds in the middle where the whole way to the Castle took 70, and most grew by a level or none.
        const GROWN: u8 = 8;
        let ready = self.plays() && self.digs() && clad && self.hero.xl >= GROWN;
        past || ready || friends && self.digs() && clad || barred || self.found.levels.iter().any(far)
    }

    /// Whether it is up to a depth: by its level, for which good armor stands in a little where it has the HP.
    fn up_to(&self, depth: i16) -> bool {
        let h = &self.hero;
        let hale = i32::from(depth) * 5 + 10 <= h.hp_max;
        let armor = if hale { (8 - h.ac).clamp(0, 9) / 3 } else { 0 };
        h.xl + armor as u8 >= asks(depth)
    }

    /// Whether the way into the Mines may be here, which is worth a longer look.
    fn forks(&self) -> bool {
        let place = self.hero.place;
        let may = place.branch == Branch::Doom && (2..=4).contains(&place.level);
        may && !self.mined() && self.dungeon.way_into(Branch::Mines).is_none()
    }

    /// Whether it looks behind each door though it knows the way on: it wants more scrolls, and no foe up here is its end. Heroes saw 30 to 160
    /// squares of each level from the 5th to the 12th, of the 330 of the 2nd, and came to the Castle with half of the scrolls they could use.
    fn combs(&self) -> bool {
        const LAST: u8 = 10;
        let place = self.hero.place;
        let on = place.branch == Branch::Doom && place.level <= LAST && !self.reached.contains(&Goal::Wand);
        on && self.takes_paper() && self.up_to(self.depth())
    }

    /// The nearest thing or boulder that nobody looked under yet, on a level whose stairs are not all known. The map shows what lies
    /// on a stair in its place: heroes searched the walls of a level they had seen all of for a quarter of an hour.
    fn covers(&self) -> Option<Square> {
        let level = self.level()?;
        if level.way(false).is_some() && level.up().is_some() {
            return None;
        }
        let ways = Reach::new(level, self.hero.at, &self.way(&[]));
        let things = self.found.things.keys().map(|c| Square::of_cell((*c).into()));
        let all = things.chain(self.boulders());
        let new = all.filter(|q| !self.found.lifted.contains(&(q.cell() as u16)) && *q != self.hero.at);
        new.filter_map(|q| Some((ways.cost(q)?, q))).min().map(|w| w.1)
    }

    /// Whether it still looks for the way down of a level that it has seen all it could of.
    fn seeks_way(&self) -> bool {
        let been = self.been(self.hero.place);
        let hidden = self.level().is_some_and(|l| l.way(false).is_none());
        (1..SHUT).contains(&been.dry) && hidden && (!self.digs() || self.returns()) && !self.at_castle()
    }

    /// Whether a level showed no way down for all it looked, or the one it stands on shows stairs that it finds no way to.
    fn shut(&self, place: Place) -> bool {
        let here = place == self.hero.place;
        let none = |l: &crate::map::Level| l.way(false).is_none() || here && self.cut_off(l);
        self.been(place).dry >= SHUT && self.dungeon.level(place).is_some_and(|l| none(l))
    }

    /// Whether nothing but rock and boulders lies between it and the stairs down. Two lay one behind the other in a Knight's only
    /// corridor: he looked for a hidden way for 54 seconds, and then for 100 more from saves of the same level.
    fn cut_off(&self, level: &crate::map::Level) -> bool {
        let boulders = self.boulders();
        let ways = Reach::new(level, self.hero.at, &self.way(&boulders));
        level.way(false).is_some_and(|w| ways.cost(w.at).is_none())
    }

    /// Whether some level above the Castle showed no way down.
    fn held_up(&self) -> bool {
        let mut all = self.found.levels.keys();
        all.any(|p| p.branch == Branch::Doom && self.shut(*p))
    }

    /// Whether it stands on such a level with nothing to dig with, and nothing is left to look for above.
    pub fn stranded(&self) -> bool {
        let place = self.hero.place;
        let here = place.branch == Branch::Doom && place.level < WAITS;
        here && self.shut(place) && !self.digs() && !self.for_mines()
    }

    /// Whether nothing is left to try but another level in place of the one it stands on. That may be one it does not get off though it
    /// holds a pick-axe, as a shop whose keeper stands before a door that is locked.
    pub fn walled_in(&self) -> bool {
        const TRIED: u8 = 8;
        const HELD: u8 = 40;
        let place = self.hero.place;
        let dry = self.been(place).dry;
        let held = dry >= 2 * HELD || dry >= HELD && self.up_to(self.depth() + 1);
        self.stranded() && dry >= TRIED || held && place.branch == Branch::Doom && place.level < WAITS
    }

    /// Whether it is up to the Mines: by its level, or where it has nothing to dig with past a level that is shut.
    fn mines(&self) -> bool {
        !self.mined() && (self.hero.xl >= MINER || !self.digs() && self.held_up())
    }

    /// Whether it goes back up for them, or to look for them on a level it has not looked well over.
    fn for_mines(&self) -> bool {
        let place = self.hero.place;
        if !(3..=FAR).contains(&place.level) || !self.mines() {
            return false;
        }
        match self.dungeon.way_into(Branch::Mines) {
            Some((from, _)) => from.level < place.level,
            None => {
                let looks = |l: u8| self.been(Place::new(Branch::Doom, l)).dry <= DRY;
                self.shut(place) && (2..place.level.min(5)).any(looks)
            }
        }
    }

    /// Whether it stands in the one big room that a level from the 10th to the 12th may be, with what makes a hole. All who live there see
    /// it at once: of 876 lines that ended in 71 games 87 did so there, and 23 of one Archeologist's 25.
    fn exposed(&self) -> bool {
        /// Squares of floor. Of 600 levels those of rooms had 360 at the most, and the smallest such room 494.
        const WIDE: usize = 450;
        let place = self.hero.place;
        let wide = |l: &crate::map::Level| l.squares(Terrain::Floor).nth(WIDE).is_some();
        place.branch == Branch::Doom
            && (10..=12).contains(&place.level)
            && self.digs()
            && self.level().is_some_and(wide)
    }

    fn onward(&self) -> On {
        let place = self.hero.place;
        let been = self.been(place);
        // The way into the Mines is on one of these, and worth a longer look.
        let forks = place.branch == Branch::Doom && (2..=4).contains(&place.level);
        let forks = forks && !self.mined() && self.dungeon.way_into(Branch::Mines).is_none();
        let done = been.dry >= if forks { 3 * DRY } else { DRY } || been.turns > 3000;
        let level = self.level();
        // There is nothing for it on the island it comes to at Medusa's, and what swims there drowns it.
        let isle = level.is_some_and(|l| l.isles()) && self.bores();
        // It waits for something to open the Castle with too: monsters carry wands, and officers bugles.
        let below = Place::new(place.branch, place.level + 1);
        let next = self.dungeon.special("castle") == Some(below);
        let barred = !isle && (self.waits() && !self.matches_castle() || next && !self.opens() || self.fetches());
        // Any level from here on may be the Castle's, and a dig is what tells. Below Medusa's it does not linger once it can open that.
        let leads = self
            .dungeon
            .special("castle")
            .is_none_or(|_| self.past_medusa() && self.opens());
        let last = (place.level >= LAST || self.past_medusa()) && leads && self.digs();
        let dives = self.dives();
        let exposed = self.exposed();
        let done = done || isle || last || dives || exposed;
        // Nor does it wait where it has nothing to eat: what lives below it has flesh on it.
        let returns = self.returns() && been.turns <= CAMPED && !self.starves();
        let waited = self.starves() || been.turns > if place.level < 10 { SHORT } else { LONG };
        let ready = self.waits() && self.matches_castle();
        let fit = isle || last || exposed || (dives || ready || self.up_to(self.depth() + 1) || waited) && !barred;
        match place.branch {
            Branch::Doom if self.dungeon.special("castle") == Some(place) => {
                if been.dry < DRY {
                    On::Stay
                } else {
                    On::Camp
                }
            }
            Branch::Mines if self.mined() => On::Back,
            Branch::Doom if self.for_mines() => On::Up,
            Branch::Mines if done && (place.level < MINED || fit) => On::Down,
            Branch::Mines if done => On::Camp,
            Branch::Sokoban => On::Back,
            Branch::Doom if done => {
                let mines = level.and_then(|l| l.way_into(Branch::Mines)).or_else(|| {
                    // Of two ways down one leads there, though nobody may know yet which.
                    let known = self.dungeon.way_into(Branch::Mines).is_some() || !(2..=4).contains(&place.level);
                    let downs = self
                        .stairs(false)
                        .into_iter()
                        .filter(|w| w.to.is_none_or(|to| to.branch != Branch::Doom));
                    let downs: Vec<Square> = downs.map(|w| w.at).collect();
                    downs.last().copied().filter(|_| !known && self.stairs(false).len() > 1)
                });
                match mines {
                    Some(at) if self.mines() => On::Mines(at),
                    _ if fit
                        && (isle || self.digs() && !self.clings())
                        && !returns
                        && level.is_some_and(|l| l.digs_down()) =>
                    {
                        On::Dig
                    }
                    _ if fit && returns && level.is_none_or(|l| l.way(false).is_none()) => On::Camp,
                    _ if fit => On::Down,
                    _ => On::Camp,
                }
            }
            _ => On::Stay,
        }
    }
}

/// Gives a copy dice of its own among the crowds after the ritual, where turns are dear: by names that its hand slips at, which take none, and by
/// a few short lines in the dust, where three are enough for a thousand copies ([`State::scrawl`]). Eleven letters and five waits had gone round
/// and round: of 512 copies about 50 had dice of their own, and all the others died their deaths once more. Says whether it did.
pub async fn parted(c: &mut Game, i: usize) -> Result<bool, Halt> {
    const SLIPS: usize = 64;
    const TURNS: usize = 5;
    let able = c.state.invoked() && c.state.ruleset.finds_gear && c.state.view.prompt.is_none();
    if i == 0 || !able {
        return Ok(false);
    }
    let writes = c.state.scrawl(1).is_some();
    let lines = if crate::call::slip(c, (i % SLIPS) as u16 + 1).await? {
        i / SLIPS
    } else if writes {
        i
    } else {
        return Ok(false);
    };
    if writes {
        return wrote(c, lines).await;
    }
    for _ in 0..lines % TURNS {
        c.keys("ms").await?;
    }
    Ok(true)
}

/// Writes so many letters in the dust. Says whether the game let it: in the rock nobody writes (`engrave.c` `u_can_engrave`), and what looks like a floor
/// under a hero whose xorn's body gave out there is none. 192 copies of a Tourist in the Castle's wall had the same dice so, set after set, and not one
/// was changed by its ring. There it waits for its dice.
async fn wrote(c: &mut Game, n: usize) -> Result<bool, Halt> {
    c.play(c.state.shifted(n, r"\e")).await?;
    Ok(!c.state.view.messages.iter().any(|m| m.contains("can't write here")))
}

/// Gives a copy dice of its own.
pub async fn shifted(c: &mut Game, i: usize) -> Result<(), Halt> {
    let i = i + 13 * usize::from(c.state.course.dice % 64);
    if parted(c, i).await? {
        return Ok(());
    }
    let mut left = i;
    while left > 0 {
        // A request holds no more, and a copy whose letters went beyond did nothing at all. Nor did one that could write no more after its first
        // lines, and was to wait for the rest.
        let n = if c.state.scrawl(1).is_some() {
            left.min(dice::MOST / 2)
        } else {
            // As many turns as [`dice::fidget`] is given below.
            left %= 211;
            left
        };
        left -= n;
        if c.state.fidgets() && c.state.scrawl(n).is_none() {
            // In the rock it can but wait, a turn for each.
            dice::fidget(c, n % 211).await?;
        } else if !wrote(c, n).await? {
            c.play(Request::after(n as u16, r"\e")).await?;
        }
    }
    Ok(())
}

/// Gives a copy dice of its own at no time, where something stands about it that would use that and the hero holds what its hand slips at
/// naming. Orcus took 97 HP from a lich in the turns that it wrote in the dust.
pub async fn apart(c: &mut Game, i: usize) -> Result<(), Halt> {
    let n = i + 13 * usize::from(c.state.course.dice % 8);
    // Ten names to a send: more than some sends took a set of copies a minute.
    const MOST: usize = 128;
    if n == 0 || n <= MOST && c.state.pressed(3) && crate::call::slip(c, n as u16).await? {
        return Ok(());
    }
    shifted(c, i).await
}

/// Goes on for a turn of the wheel. Hurt on a walk or at rest it looks in copies for a way out of that.
pub async fn on(g: &mut Game) -> Result<(), Halt> {
    match turn(g).await {
        Err(Halt::Stopped(Stop::Hurt)) => match brawl::out(g).await {
            Err(Halt::Stopped(_)) => stretch(g).await,
            fought => fought,
        },
        went => went,
    }
}

/// The wheel on the heap: all that a hero may do in a turn is one future, and with it in theirs whoever calls this ran over the stack of a thread.
fn turn(g: &mut Game) -> BoxFuture<'_, Result<(), Halt>> {
    Box::pin(wheel(g))
}

/// The looks about in vain after which it crosses to stairs that it knows of in copies, and those till it does so again.
const CROSSES: u8 = 4;

/// One turn of the wheel: goes on where the level is done with and the hero up to the next, and else plays a stretch.
async fn wheel(g: &mut Game) -> Result<(), Halt> {
    // The Amulet asks what for, whichever way it came to the hero. Of four that took it one let two of those wishes go with an Escape.
    if stock::asked(&g.state)
        && g.state.invoked()
        && let Some(wish) = g.state.next_wish()
    {
        let went = g.answer(stock::ASKS, format!(r"{wish}\r")).await;
        tracing::info!(%wish, said = ?g.state.view.messages, "the Amulet's wish");
        return went.map(|_| ());
    }
    g.state.hears_anger();
    shots::learn(g).await?;
    if shape::keeps_whole(g).await? {
        return Ok(());
    }
    if !g.copy && g.state.takes_arms() {
        // It goes on as before where the game or a rule keeps the other thing in its hand.
        match flee::ready(g).await {
            Err(Halt::Refused(_)) => {}
            armed => {
                if armed? {
                    return Ok(());
                }
            }
        }
    }
    if Box::pin(shape::unbow(g)).await? {
        return Ok(());
    }
    // In a small body that nobody chose it moves nowhere under its pack, and copies looked for a way on for minutes till that ended.
    let h = &g.state.hero;
    if h.load >= Load::Overtaxed && h.polymorphed && h.form.is_none() && !g.state.pressed(1) && !g.state.view.engulfed {
        let turn = h.turn;
        g.play(Request::Rest {
            count: 200,
            near: Some(1),
        })
        .await?;
        if g.state.hero.turn > turn {
            return Ok(());
        }
    }
    if g.state.hero.skills.iter().any(|k| k.ripe) && g.state.view.prompt.is_none() {
        enhance(g).await?;
    }
    Box::pin(flee::prove(g)).await?;
    if trek::surface(g).await? || trek::sink(g).await? {
        return Ok(());
    }
    shape::unring(g).await?;
    // Before it goes anywhere with its paper.
    if g.state.reached.contains(&Goal::Wand) {
        // It wishes, writes and zaps here for hundreds of turns before it comes to its meals: a Priest fainted among the Castle's soldiers with two rations
        // in the pack.
        let s = &g.state;
        let eats = s.hero.hunger >= Hunger::Weak && s.view.prompt.is_none() && !s.view.engulfed;
        if eats && loot::feed(g).await? {
            return Ok(());
        }
        if shape::mint(g).await? || shape::ring_up(g).await? || shape::freshen(g).await? || loot::hat(g).await? {
            return Ok(());
        }
        // Among the Castle's soldiers it takes a body that stands them before it fights or writes a word: a Ranger with her first wish
        // granted, a wand of polymorph, piled up old scrolls beside a xorn till she died, a line after the other. A Rogue whole but for 15
        // HP fought on two squares from a sergeant, and sergeants ended 113 of his 134 lines.
        let bare = g.state.at_castle() && g.state.hero.form.is_none() && g.state.view.prompt.is_none();
        let near = |s: &State, n: u8| s.foes_in(n).any(|m| !s.spare(m));
        if bare && near(&g.state, 3) && g.state.alters() && shape::turn(g, Form::Lich).await? {
            return Ok(());
        }
        let beset = bare && near(&g.state, 1);
        // What it holds for a bare part goes on first, a shield too: that is one more piece for the scrolls.
        if !beset && (Box::pin(loot::lace(g)).await? || g.state.gears_up() && Box::pin(loot::don(g)).await?) {
            return Ok(());
        }
        // Without that ring no body leads back to its own. It is on its way from the Castle on, and never came to where the others make one: a Ranger had
        // another ring and eight charges from there to the Book, and died in whatever a zap made of him.
        if !beset && g.state.stays() && Box::pin(shape::forge(g)).await? {
            return Ok(());
        }
        // Before the Quest and all that wears it down there.
        if !beset && Box::pin(shape::mature(g, false)).await? {
            return Ok(());
        }
        // What its leaps take comes before the rest of its paper goes for bodies. Scrolls of enchant armor that it finds it reads
        // once it has bodies enough.
        if !beset
            && (Box::pin(scribe::outfit(g)).await?
                || g.state.stays() && Box::pin(proof::harden(g)).await?
                || loot::enchants(g).await?
                || g.state.stays() && scribe::inscribe(g).await?
                || scribe::plate(g).await?
                || scribe::stock(g).await?)
        {
            return Ok(());
        }
        shape::refill(g).await?;
        shape::sound(g).await?;
    }
    // With the Book a leap to the vibrating square's level comes before all else. Heroes fought and made scrolls first, till fire or a thief
    // had what they leap by.
    let s = &g.state;
    let last = s.dungeon.vibrating() == Some(s.hero.place);
    let done = s.pack.relics().candelabrum && s.pack.relics().book && s.reached.contains(&Goal::Bell);
    if done && !last && !g.copy && !s.invoked() && s.in_gehennom() && s.candled() {
        // What fell off it here is on another level then.
        if !s.pressed(3) && Box::pin(shape::fetch(g)).await? || jump::leap(g, DEEPEST).await? {
            return Ok(());
        }
    }
    let clads = g.state.unlaced().is_some()
        || g.state.in_gehennom() && g.state.pack.relics().candelabrum
        || g.state.invoked() && !g.state.pack.relics().amulet
        || g.state.gears_up()
        || g.state.stays();
    if Box::pin(shape::fetch(g)).await? {
        return Ok(());
    }
    if Box::pin(loot::lace(g)).await? || clads && Box::pin(loot::don(g)).await? {
        return Ok(());
    }
    if scribe::unhex(g).await? {
        return Ok(());
    }
    // The first wish comes before any fight at the chest.
    let first =
        (!g.state.found.wished || g.state.recharges()) && !g.state.view.engulfed && g.state.view.prompt.is_none();
    if first && wand::wish(g).await? {
        return Ok(());
    }
    // It leaves the army behind before it fights what comes to the chest.
    let leaves = g.state.grants() && !g.state.view.engulfed && g.state.view.prompt.is_none();
    if leaves && jump::up(g).await? {
        return Ok(());
    }
    if loot::pry(g).await?
        || loot::unmail(g).await?
        || loot::beg(g).await?
        || loot::unclasp(g).await?
        || loot::thin(g).await?
    {
        return Ok(());
    }
    if g.state.eats_kin() && shape::turn(g, Form::Vampire).await? {
        return Ok(());
    }
    // A vault's portal took a Healer of level 7 there, who stood on its other end for four minutes: the fort's army is for nobody who has yet to grow.
    if g.state.in_branch(Branch::Ludios) {
        return match take_portal(g).await {
            Err(Halt::Stopped(_)) => stretch(g).await,
            went => went,
        };
    }
    if g.state.in_branch(Branch::Quest) {
        // Its zaps for a new hero came further down alone, and one that was through the portal never made any.
        if g.state.unlet() && shape::grow(g).await? {
            return Ok(());
        }
        return quest::on(g).await;
    }
    if past::dive(g).await?
        || shape::shift(g).await?
        || past::plunge(g).await?
        || Box::pin(past::climb(g)).await?
        || Box::pin(past::planes(g)).await?
    {
        return Ok(());
    }
    let calm = !g.state.pressed(4) && !g.state.view.engulfed && !g.state.hero.polymorphed && !g.state.hero.below(40);
    if calm && g.state.hampered().is_some() && loot::dress(g).await? {
        return Ok(());
    }
    // In a body with hands too it takes up what it lacks before the Valley.
    let s = &g.state;
    let handy = s.gears_up() && s.hero.form.is_some_and(Form::hands) && !s.pressed(4) && !s.view.engulfed;
    let gears = (calm || handy) && s.wants_gear();
    if (gears || calm && (s.fallen().is_some() || s.wants_paper())) && loot::gather(g).await? {
        return Ok(());
    }
    // Before it digs on or goes into the Castle: two heroes stood there with such scrolls and never came to read them.
    if calm && (loot::enchants(g).await? || scribe::plate(g).await?) {
        return Ok(());
    }
    // One that goes straight down strolls nowhere, where it would eat: a Ranger with tripe rations in her pack went from hungry to fainting on the
    // way from Dlvl 17 to 21, and died of that in eight lives. One with nothing in the pack eats whom it killed there before it has to.
    let s = &g.state;
    let sees = !s.view.engulfed && s.view.prompt.is_none();
    let bare = calm && !s.reached.contains(&Goal::Wand) && s.meal_here().is_none();
    let turn = s.hero.turn;
    if sees && (s.hero.hunger >= Hunger::Hungry || bare) && loot::feed(g).await? && g.state.hero.turn > turn {
        return Ok(());
    }
    // Medusa's flock never ends, and in the mazes below her what comes is best left behind.
    let deep = g.state.in_branch(Branch::Doom) && g.state.hero.place.level >= WAITS;
    let sinks = (deep || g.state.exposed())
        && !g.state.at_castle()
        && !g.state.jumps()
        && !(g.state.strands() && g.state.grants() && g.state.reached.contains(&Goal::Wand))
        && !g.state.hero.polymorphed
        && !g.state.view.engulfed
        && g.state.onward() == On::Dig;
    if sinks {
        match delve::through(g).await? {
            delve::Ended::Through => return Ok(()),
            delve::Ended::Hard
                if g.state.hero.place.level >= LAST && g.state.level().is_some_and(Level::may_be_castle) =>
            {
                let place = g.state.hero.place;
                Arc::make_mut(&mut g.state.dungeon).names(place, "castle");
                return Ok(());
            }
            _ => {}
        }
    }
    // What comes is met where it stands: a set of long copies for each step of it takes ten times as long.
    let down = g.state.in_branch(Branch::Doom) && g.state.reached.contains(&Goal::Bell);
    let near = if deep || down || g.state.in_gehennom() { 1 } else { NEAR };
    // In rock it leaves them all behind.
    let sieges = g.state.sieges() || g.state.burrows() || g.state.presses_on();
    let beside = !sieges && g.state.foes_in(1).any(|m| !g.state.spare(m));
    // What is near and stays where it is, asleep or shut off, is let be for a while.
    let bides = g.state.hero.turn < g.state.found.waited + 20;
    let comes = beside || !sieges && !bides && g.state.foes_in(near).any(|m| !g.state.spare(m)) && g.state.met(near);
    if comes && (near == 1 || !g.state.at_ease()) || g.state.view.engulfed || !sieges && g.state.beset() {
        let (kills, hp) = (g.state.kills.len(), g.state.hero.hp);
        let fought = brawl::out(g).await;
        if !beside && kills == g.state.kills.len() && g.state.hero.hp >= hp {
            g.state.found.waited = g.state.hero.turn;
        }
        return match fought {
            Err(Halt::Stopped(_)) => stretch(g).await,
            fought => fought,
        };
    }
    loot::names_wands(g).await?;
    if brawl::rob(g).await? {
        return Ok(());
    }
    // What it killed spoils in 40 turns, and a rest for its wounds takes hundreds. Heroes that rested or went down first ate a quarter of what
    // their kills would have fed them, and one life in six before level 10 ended in a faint.
    let settled = !g.state.pressed(4) && g.state.view.prompt.is_none();
    if settled && !deep && !g.state.reached.contains(&Goal::Wand) && loot::feed(g).await? {
        return Ok(());
    }
    if shape::tune(g).await?
        || shape::summon(g).await?
        || shape::forge(g).await?
        || shape::pick(g).await?
        || wand::wish(g).await?
        || loot::take_back(g).await?
        || shape::grow(g).await?
        || past::on(g).await?
        || castle::storm(g).await?
    {
        return Ok(());
    }
    // It finds nothing with its eyes shut and knows nobody in a dream, and in another body it opens no door and wears nothing.
    let dazed = g
        .state
        .hero
        .is(Conditions(Conditions::BLIND.0 | Conditions::HALLUCINATING.0));
    if (dazed || g.state.hero.polymorphed) && g.state.hero.hunger < Hunger::Weak {
        let turn = g.state.hero.turn;
        g.play(Request::Rest { count: 200, near: None }).await?;
        if g.state.hero.turn > turn + 3 {
            return Ok(());
        }
    }
    if !deep && loot::tries(g).await? || lake::dip(g).await? {
        return Ok(());
    }
    let place = g.state.hero.place;
    if place.branch == Branch::Doom && place.level == LOWEST && !g.state.at_castle() {
        Arc::make_mut(&mut g.state.dungeon).names(place, "castle");
    }
    let on = g.state.onward();
    let way = g.state.level().and_then(|l| l.way(false)).map(|w| w.at);
    if g.state.been(place) == Been::default() {
        let kept = |i: &&crate::state::Item| !matches!(i.kind.class(), Class::Food | Class::Weapon | Class::Gem);
        let pack: Vec<&str> = g
            .state
            .pack
            .items
            .iter()
            .filter(kept)
            .map(|i| i.name.as_str())
            .collect();
        tracing::info!(?place, pack = %pack.join("; "), text = %g.state.progress().summary, "a new level");
        let (part, ready) = (g.state.part(), g.state.ready_for(g.state.part()));
        tracing::info!(?place, ?part, share = ready.share, lacks = %ready.lacks.join(", "), turn = g.state.hero.turn, "geared");
        g.state.found.levels.entry(place).or_default().turns = 1;
    }
    tracing::debug!(?on, ?place, "on");
    // An Archeologist starved in a shop's door behind an acid blob, and a Priest stood in one behind a floating eye.
    if g.state.been(place).dry >= DRY && brawl::clear(g).await? {
        return Ok(());
    }
    match on {
        On::Down if way.is_some() => {
            mend(g, 80).await?;
            match take_stairs(g, way.unwrap_or_default(), false).await {
                // What stands in the way may move off, as a floating eye does in time, or the way is hidden.
                Err(Halt::Stopped(why @ (Stop::NoWay(_) | Stop::Stuck(_)))) => {
                    tracing::info!(%why, view = %g.state.view.text, "no way down");
                    let since = g.state.been(place).turns;
                    if (g.state.in_shop() || since > 300 && since % 3 == 0) && Box::pin(loot::settle(g)).await? {
                        g.state.found.levels.entry(place).or_default().turns += 1;
                    }
                    linger(g, 40).await?;
                    if g.state.been(place).turns % 2 == 0 {
                        search(g).await
                    } else {
                        stretch(g).await
                    }
                }
                went => went,
            }
        }
        On::Mines(at) => {
            mend(g, 80).await?;
            match take_stairs(g, at, false).await {
                Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) if g.state.been(place).dry.is_multiple_of(2) => {
                    search(g).await
                }
                Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => stretch(g).await,
                went => went,
            }
        }
        On::Dig => {
            mend(g, 80).await?;
            let dug = dig(g).await;
            // The one floor of the Dungeons that no hole goes through is the Castle's.
            let hard = g
                .state
                .view
                .messages
                .iter()
                .any(|m| m.contains("here is too hard to dig"));
            let hard = hard && g.state.level().is_some_and(Level::may_be_castle);
            if hard && place.branch == Branch::Doom && place.level >= LAST && g.state.hero.place == place {
                Arc::make_mut(&mut g.state.dungeon).names(place, "castle");
                return Ok(());
            }
            match dug {
                // A keeper stands in his door over what it ate there too.
                Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_)))
                    if (g.state.in_shop() || g.state.been(place).dry % 3 == 2) && Box::pin(loot::settle(g)).await? =>
                {
                    stretch(g).await
                }
                Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => stretch(g).await,
                dug => dug,
            }
        }
        On::Back => match back(g).await {
            // Who fell there knows of no stairs up.
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) if g.state.been(place).dry % 2 == 1 => search(g).await,
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
                // A Ranger with a pick-axe looked for hidden ways at the Mines' End for 260 s, the stairs up known. Copies cross to them as in the
                // mazes, lighter or through the rock.
                let dry = g.state.been(place).dry;
                let vain = dry > 0 && dry.is_multiple_of(CROSSES);
                let up = g
                    .state
                    .level()
                    .and_then(Level::up)
                    .filter(|_| vain && place.branch == Branch::Mines);
                let Some(up) = up else { return stretch(g).await };
                g.state.found.levels.entry(place).or_default().dry = dry.saturating_add(1);
                let went = Box::pin(trek::over(g, up)).await;
                tracing::info!(?went, at = ?g.state.hero.at, ?up, text = %g.state.progress().summary, "a crossing to the stairs up");
                match went {
                    Err(Halt::Stopped(_)) => Ok(()),
                    went => went,
                }
            }
            went => went,
        },
        On::Up => past::up(g).await,
        On::Down => search(g).await,
        On::Stay | On::Camp if g.state.seeks_way() => search(g).await,
        On::Camp => camp(g).await,
        On::Stay if g.state.been(place).dry == 0 && stroll(g).await? => Ok(()),
        On::Stay => stretch(g).await,
    }
}

impl State {
    /// Whether a stretch is but to get past what is near, on a level that it then looks over with no copies. After so many turns on the level
    /// the copies play on as long as ever.
    fn slips_by(&self) -> bool {
        const TURNS: i64 = 600;
        let been = self.been(self.hero.place);
        !self.at_ease() && been.dry == 0 && been.turns < TURNS
    }

    /// Twice what a foe takes of its HP in a turn, by how often it strikes and hits (`mhitu.c` `mattacku`, `mon.c` `mcalcmove`). By the most that a
    /// blow may take a gnome counted for 18 HP a turn, and a hero of 60 HP with AC 2 played 32 copies to get past one.
    fn toll(&self, m: &Monster) -> i32 {
        const UNKNOWN: i32 = 40;
        let Some(foe) = m.species.map(Species::info) else {
            return UNKNOWN;
        };
        // Armor below 0 counts for a throw of as much.
        let ac = if self.hero.ac < 0 {
            self.hero.ac / 2
        } else {
            self.hero.ac
        };
        let odds = (9 + i32::from(foe.level) + ac).clamp(1, 20);
        (i32::from(foe.hit) * odds * i32::from(foe.speed) + 239) / 240
    }

    /// Whether nothing in sight asks for a try in copies first: the hero is well, and could bear some rounds of all that comes.
    fn at_ease(&self) -> bool {
        const FAR: u8 = NEAR;
        const ROUNDS: i32 = 4;
        let h = &self.hero;
        let ill = h.polymorphed || h.is(Conditions::ASTRAY) || h.is(Conditions::HELD) || h.is(Conditions::BLIND);
        let hits: i32 = self.foes_in(FAR).map(|m| self.toll(m)).sum();
        let clear = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        clear && !ill && !self.danger_beside() && h.hp - ROUNDS * hits > h.hp_max / 2
    }
}

/// Looks about with no copies, which take thirty times as long, for as long as nothing asks for them. Says whether it did something.
async fn stroll(g: &mut Game) -> Result<bool, Halt> {
    let (place, begun, known) = (g.state.hero.place, g.state.hero.turn, g.state.mapped());
    if g.state.hero.below(60) && !g.state.pressed(4) && g.state.hero.hunger < Hunger::Weak {
        mend(g, 80).await?;
    }
    let (mut seen, mut over) = (Vec::new(), false);
    for _ in 0..ASKS {
        if !g.state.at_ease() || g.state.hero.place != place {
            break;
        }
        if brawl::spoil(g).await? {
            continue;
        }
        if let Some(direction) = beside(&g.state) {
            // What it thought little of may hit hard.
            let hp = 6 * g.state.hero.hp_max / 10;
            g.play(Request::Fight {
                direction,
                count: 2,
                hp,
            })
            .await?;
            continue;
        }
        steady(g).await?;
        if loot::tidy(g).await? || !g.state.pressed(4) && loot::unpack(g).await? {
            continue;
        }
        if g.state.pressed(2) {
            g.play(Request::search(1)).await?;
            continue;
        }
        let (at, turn) = (g.state.hero.at, g.state.hero.turn);
        g.play(Request::Explore {
            count: 4,
            near: Some(2),
        })
        .await?;
        if (g.state.hero.at, g.state.hero.turn) != (at, turn) {
            continue;
        }
        // Once it knows the way on, the corners of dark rooms are not worth the turns.
        let on = g.state.level().is_some_and(|l| l.way(false).is_some()) || g.state.digs();
        let Some(next) = g
            .state
            .unwalked()
            .filter(|q| !seen.contains(q) && (!on || g.state.forks() || g.state.combs()))
        else {
            over = true;
            break;
        };
        seen.push(next);
        match walk(g, next, "what is unseen").await {
            Err(Halt::Stopped(_)) => {}
            went => went?,
        }
    }
    let (turns, gained) = (g.state.hero.turn - begun, g.state.mapped() - known);
    tracing::info!(turns, gained, ?place, text = %g.state.progress().summary, "a stroll");
    if g.state.on_level(place) {
        let down = g.state.level().is_some_and(|l| l.way(false).is_some()) || g.state.digs();
        let been = g.state.found.levels.entry(place).or_default();
        been.turns += turns;
        been.dry = match gained {
            ..5 if over && down => DRY,
            ..5 if over => been.dry.saturating_add(1),
            ..5 => been.dry,
            _ => 0,
        };
    }
    Ok(turns > 0 || over)
}

/// Waits some turns, a few at a time, till something is at it. The keys of one long wait went on while a hero was bitten to death.
pub async fn linger(g: &mut Game, turns: i64) -> Result<(), Halt> {
    let (until, hp) = (g.state.hero.turn + turns, g.state.hero.hp);
    while g.state.hero.turn < until && g.state.hero.hp >= hp && !g.state.pressed(1) {
        let turn = g.state.hero.turn;
        g.play(Request::search(3)).await?;
        if g.state.hero.turn == turn {
            break;
        }
    }
    Ok(())
}

/// Waits where it stands. What comes is fought in copies.
async fn camp(g: &mut Game) -> Result<(), Halt> {
    let (place, turn) = (g.state.hero.place, g.state.hero.turn);
    let starved = g.state.hero.hunger >= Hunger::Hungry;
    if loot::tidy(g).await? {
        return Ok(());
    }
    if g.state.pressed(2) && g.state.at_ease() {
        return stroll(g).await.map(|_| ());
    }
    let idle = !g.state.eats() && !g.state.pressed(2);
    // On the stairs, which are its way out of a fight that goes badly.
    if let Some(up) = g.state.refuge().filter(|up| idle && *up != g.state.hero.at) {
        match walk(g, up, "the stairs up").await {
            Err(Halt::Stopped(_)) => {}
            went => went?,
        }
    }
    if idle {
        g.play(Request::Rest {
            count: 200,
            near: Some(2),
        })
        .await?;
        // What is near and behind a wall never comes.
        if g.state.hero.turn < turn + 5 && !g.state.pressed(1) {
            linger(g, 20).await?;
        }
    }
    let turns = g.state.hero.turn - turn;
    // A god may have fed it.
    if starved && g.state.hero.hunger < Hunger::Hungry {
        g.state.found.ate = g.state.hero.turn;
    }
    if turns < 5 {
        return stretch(g).await;
    }
    g.state.found.levels.entry(place).or_default().turns += turns;
    Ok(())
}

/// Zaps a wand it does not know at the floor, the `nth` of them. Says which of them goes through: the game itself falls first.
async fn bore(c: &mut Game, nth: usize) -> Result<char, Halt> {
    let none = || Stop::NoWay("a floor to zap".to_owned());
    let place = c.state.hero.place;
    let new = |i: &&crate::state::Item| i.kind.class() == Class::Wand && i.kind.is_unknown();
    let all: Vec<char> = c.state.pack.items.iter().filter(new).filter_map(|i| i.letter).collect();
    let l = *all.get(nth % all.len().max(1)).ok_or_else(none)?;
    c.keys(format!("z{l}")).await?;
    if c.state.view.prompt.as_deref().is_some_and(|p| p.contains("direction")) {
        match c.keys(">").await {
            Err(Halt::Refused(Refusal::Fishes)) => return Ok(l),
            zapped => zapped?,
        }
        if c.state.hero.place != place {
            return Ok(l);
        }
    }
    Err(none().into())
}

/// Zaps an empty wand of digging till its last charge comes, and stops at the question which way.
async fn wrest(c: &mut Game) -> Result<(), Halt> {
    const ZAPS: usize = 100;
    let none = || Stop::NoWay("a charge to wrest".to_owned());
    let l = c.state.wrests().ok_or_else(none)?;
    for _ in 0..ZAPS {
        c.keys(format!("z{l}")).await?;
        if c.state.view.prompt.as_deref().is_some_and(|p| p.contains("direction")) {
            return Ok(());
        }
        if c.state.pressed(3) || c.state.hero.hunger >= Hunger::Weak {
            break;
        }
    }
    Err(none().into())
}

/// How a copy's look about went.
enum Looked {
    /// It found more of the level, or by a zap a way through the floor.
    Found,
    Bored,
    /// Nothing yet. So many turns it searched what lies about each square.
    Nothing(Vec<u8>),
}

/// Looks for hidden ways in copies, and goes with the first that found more of the level. Where none did, the game stays as it is and
/// knows where they all searched in vain.
pub async fn search(g: &mut Game) -> Result<(), Halt> {
    let map = |i: &crate::state::Item| i.kind == Kind::SCR_MAGIC_MAPPING && !i.cursed() && !i.name.contains("unpaid");
    let reads = !g
        .state
        .hero
        .is(Conditions(Conditions::BLIND.0 | Conditions::CONFUSED.0))
        && !g.state.pressed(2);
    // On the way up copies read it (`past.rs`), one for every level.
    let reads = reads && !g.state.pack.relics().amulet;
    let map = g.state.pack.find(map).and_then(|i| i.letter);
    if let Some(l) = map.filter(|_| reads && g.state.level().is_some_and(|l| l.way(false).is_none())) {
        return g.keys(format!("r{l}")).await;
    }
    if let Some(at) = g.state.covers() {
        g.state.found.lifted.insert(at.cell() as u16);
        let went = walk(g, at, "what may lie on the stairs").await;
        tracing::info!(?at, stood = g.state.hero.at == at, "a look under a thing");
        return match went {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => Ok(()),
            went => went,
        };
    }
    let (before, known) = (g.state.clone(), g.state.mapped());
    let tried = usize::from(g.state.been(before.hero.place).dry);
    // Nor does one that is on its way up, or will be, want to fall.
    let stays = before.hero.polymorphed || before.errand().is_some() || before.returns();
    let digs = !stays && before.level().is_some_and(crate::map::Level::digs_down);
    let vain = g.state.found.searched.clone();
    let set = g.copies(COPIES, "a search", move |i, c| {
        let vain = vain.clone();
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if i % 8 == 7
                && let Ok(_) = bore(c, i / 8).await
            {
                return Ok(Looked::Bored);
            }
            if i % 8 == 5 && digs && wrest(c).await.is_ok() {
                return Ok(Looked::Bored);
            }
            if i % 8 == 6 {
                reveal(c).await?;
            }
            look_on(c, i + COPIES * tried, known, vain).await
        })
    });
    let mut all: Vec<Vec<u8>> = Vec::new();
    let judge = |t: &Tried<Looked>| match (&t.out, t.state.hero.below(40)) {
        (Ok(Looked::Found | Looked::Bored), false) if t.state.holds() + 2 > before.holds() => Verdict::Take,
        // It was robbed on its way, or is badly hurt.
        (Ok(Looked::Found | Looked::Bored), _) => Verdict::Worth(i64::from(t.state.hero.hp) + 20 * t.state.holds()),
        (Ok(Looked::Nothing(searched)), _) => {
            all.push(searched.clone());
            Verdict::Never
        }
        _ => Verdict::Never,
    };
    let best = set.within(3 * LOOKS).best(judge).await;
    let found = best.is_some();
    let bored = best.as_ref().is_some_and(|b| matches!(b.out, Ok(Looked::Bored)));
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    let turns = g.state.hero.turn - before.hero.turn;
    let searched = std::mem::take(&mut g.state.found.searched);
    g.state.found.searched = (0..crate::geom::CELLS)
        .map(|c| {
            let had = searched.get(c).copied().unwrap_or(0);
            all.iter()
                .fold(had, |sum, s| sum.saturating_add(s[c].saturating_sub(had)))
        })
        .collect();
    let been = g.state.found.levels.entry(before.hero.place).or_default();
    been.turns += turns.max(1);
    been.dry = if found { 0 } else { been.dry.saturating_add(1) };
    tracing::info!(found, bored, turns, tried, copies = all.len(), "a search");
    if bored && g.state.view.prompt.is_some() {
        return g.keys(">").await;
    }
    if found {
        return Ok(());
    }
    // It may hold something it does not know that gets it out.
    if tried % 3 == 2 {
        stretch(g).await
    } else {
        g.play(Request::search(1)).await
    }
}

/// How long a copy looks for a hidden way: of 409 ways found 381 took their set no longer than this. The next set looks elsewhere.
const LOOKS: Duration = Duration::from_secs(1);

/// One copy's look about.
async fn look_on(c: &mut Game, index: usize, known: i64, mut searched: Vec<u8>) -> Result<Looked, Halt> {
    let began = c.clock.now();
    searched.resize(crate::geom::CELLS, 0);
    let place = c.state.hero.place;
    // It eats and prays with no copies alone: a Valkyrie went with one that had looked for 1,989 turns, and was fainting as she had found the way.
    let least = c.state.hero.hunger.max(Hunger::Hungry);
    // The map of some levels is known before anyone walks there, and grows by nothing that is found.
    let shut = c.state.walled_off();
    for n in 0..100 {
        let more = move |s: &State| s.mapped() > known + 8 || shut && s.hero.place == place && !s.walled_off();
        match look::roam_on(c, index + 7 * n, 6, None, more, |_| false, &mut searched).await {
            Ok(()) => return Ok(Looked::Found),
            Err(Halt::Over(_) | Halt::Lost(_)) => break,
            Err(_) if shut && index % 8 == 6 => reveal(c).await?,
            Err(_) => brawl::unbars(c, index).await?,
        }
        let faints = c.state.hero.hunger > least || c.state.hero.hunger >= Hunger::Fainting;
        if c.past(began, LOOKS) || c.state.hero.place != place || faints {
            break;
        }
    }
    Ok(Looked::Nothing(searched))
}

/// Whether it is a wand that shows hidden doors. Its name doesn't always tell that it is empty: a Healer's copies asked for one 508 times, and
/// were refused.
pub(super) fn shows(i: &crate::state::Item) -> bool {
    i.kind == Kind::WAN_SECRET_DOOR_DETECTION && i.spe > 0
}

/// Zaps a wand that shows hidden doors, where it holds one.
pub(super) async fn reveal(c: &mut Game) -> Result<(), Halt> {
    match c.state.pack.find(shows).and_then(|i| i.letter) {
        Some(l) => c.keys(format!("z{l}")).await,
        None => Ok(()),
    }
}

pub async fn stretch(g: &mut Game) -> Result<(), Halt> {
    let before = g.state.clone();
    let from = before.clone();
    let count = if before.hero.below(60) || before.pressed(NEAR) {
        COPIES
    } else {
        COPIES / 2
    };
    let set = g.copies(count, "a stretch", move |i, c| {
        let from = from.clone();
        Box::pin(async move {
            c.copy = true;
            // To write takes a turn that a fight has no room for.
            if !c.state.pressed(2) {
                shifted(c, i).await?;
            }
            Ok(live(c, i, &from).await)
        })
    });
    // The best moment of the best copy.
    let (mut changes, slips) = (None, before.slips_by());
    let judge = |t: &Tried<(i64, usize)>| {
        changes = changes.or(t.state.found.changes);
        match t.out {
            // Whoever was near is dead at next to no cost, and the hero goes on alone from there.
            Ok((_, steps)) if steps > 0 && slips && t.state.at_ease() && t.state.cleared(&before) => Verdict::Take,
            Ok((worth, steps)) if steps > 0 => Verdict::Worth(worth),
            _ => Verdict::Never,
        }
    };
    let Some(best) = set.within(LONGEST).best(judge).await else {
        if before.hero.below(60) || before.pressed(NEAR) || before.beset() {
            return Err(Stop::Fight.into());
        }
        // Nothing is wrong, and nothing any of them did was better than to stand there. An Archeologist stood so for 200 seconds, on a
        // level that never came to count as done with.
        let been = g.state.found.levels.entry(before.hero.place).or_default();
        been.dry = been.dry.saturating_add(1);
        return g.play(Request::search(3)).await;
    };
    let (worth, steps) = best.out.unwrap_or_default();
    // On the way up it is a body for no charge, of the kind that it asks for.
    if changes.is_some() && before.pack.relics().amulet && before.chooses() && !before.hero.polymorphed {
        g.state.found.changes = changes;
        return Ok(());
    }
    // A trap that changes a hero bursts what it wears.
    if let Some(at) = changes.filter(|at| !before.found.left.contains(&(at.cell() as u16))) {
        if loot::undressed(g, at).await? {
            return Ok(());
        }
        g.state.found.left.insert(at.cell() as u16);
    }
    let mut log = best.log;
    log.truncate(steps);
    g.replay(log).await?;
    g.state.found.ate = best.state.found.ate.min(g.state.hero.turn);
    let gained = g.state.mapped() - before.mapped();
    let turns = g.state.hero.turn - before.hero.turn;
    let eased = slips && g.state.at_ease();
    tracing::info!(worth, turns, gained, eased, copy = best.index, foes = %before.about(), text = %g.state.progress().summary, "a stretch");
    if tracing::enabled!(tracing::Level::DEBUG) {
        tracing::debug!(items = ?g.state.view.items, here = ?g.state.view.here, text = %g.state.view.text, "view");
    }
    // Where every copy that did something died the best did nothing, and the game stood still: a worm, and a lich that was held. One word more
    // on its screen each time hid that, and heroes stood on one turn for three minutes.
    let here = (g.state.hero.turn, g.state.hero.at);
    let froze = turns == 0 && g.state.found.froze.replace(here) == Some(here);
    if froze || turns == 0 && g.state.view.same(&before.view) {
        match beside(&g.state) {
            Some(direction) => {
                let fight = Request::Fight {
                    direction,
                    count: 1,
                    hp: 0,
                };
                g.play(fight).await?;
            }
            None => g.play(Request::search(1)).await?,
        }
    }
    if g.state.on_level(before.hero.place) {
        let been = g.state.found.levels.entry(before.hero.place).or_default();
        been.turns += turns;
        been.dry = match gained {
            // One that was eased past a foe looks on by itself.
            ..5 if eased && turns > 0 => 0,
            ..5 => been.dry.saturating_add(1),
            _ => 0,
        };
    }
    // Where every copy did best before its first turn, none will ever do better: a Knight in a worm's body stood so for a minute.
    if turns == 0 && gained == 0 && !g.state.pressed(3) && g.state.view.prompt.is_none() {
        g.play(Request::search(10)).await?;
    }
    Ok(())
}

/// Plays on in a copy, and says how good its best moment was and how much of its log leads there.
async fn live(c: &mut Game, index: usize, from: &State) -> (i64, usize) {
    /// The turns after which one that has got past what was near is done.
    const PAST: i64 = 10;
    let slips = from.slips_by();
    let mut marks: Vec<(i64, i64, usize)> = Vec::new();
    let mut died = None;
    for n in 0..ASKS {
        let mut done = step(c, index, n).await;
        // What ends before a key is played is no try at all: heroes stood where every copy's did.
        if matches!(done, Err(Halt::Stopped(_))) && c.log().is_empty() {
            done = c.play(Request::search(10)).await.map(|()| true);
        }
        match done {
            Err(Halt::Over(_)) => {
                died = Some(c.state.hero.turn);
                break;
            }
            Err(Halt::Lost(_)) => break,
            _ => {}
        }
        marks.push((c.state.hero.turn, c.state.value(from), c.log().len()));
        let turns = c.state.hero.turn - from.hero.turn;
        // From there it goes on alone, at a thirtieth of the time: half of the time of all stretches went into copies that looked over a new
        // level, since a foe was near as they began.
        let eased = slips && turns >= PAST && c.state.on_level(from.hero.place) && c.state.at_ease();
        if eased && c.state.cleared(from) {
            return (c.state.value(from), c.log().len());
        }
        if eased || turns >= TURNS || n > 8 && turns == 0 || matches!(done, Err(_) | Ok(false)) {
            break;
        }
    }
    // A moment soon before a death is a bad one, however good it looked.
    let worth = |(turn, worth, steps): &(i64, i64, usize)| {
        let doomed = died.is_some_and(|end| end - turn < 25);
        let short = (10 - (turn - from.hero.turn)).max(0);
        (worth - 4 * short - if doomed { 1000 } else { 0 }, *steps)
    };
    let latest = |a: &(i64, usize)| (a.0, a.1);
    marks.iter().map(worth).max_by_key(latest).unwrap_or((i64::MIN, 0))
}

/// One thing after another. Says whether there is more to do on this level.
async fn step(c: &mut Game, index: usize, n: usize) -> Result<bool, Halt> {
    if n < 3 && index % 4 == 1 && flee::zap(c, index / 4 + n).await? {
        return Ok(true);
    }
    // One blow kills most floating eyes, and a copy that is frozen by one's gaze is not played.
    if n < 4
        && index.is_multiple_of(2)
        && let Some(at) = c.state.around.nearest(Species::FLOATING_EYE, c.state.hero.at)
        && let Some(dir) = c.state.hero.at.toward(at).filter(|_| at.beside(c.state.hero.at))
    {
        let turn = c.state.hero.turn;
        c.keys(format!("F{}", dir.key())).await?;
        if c.state.hero.turn > turn {
            return Ok(true);
        }
    }
    if index % 4 < 2 && c.state.hero.below(60) && shots::mend(c).await? {
        return Ok(true);
    }
    // Who comes is struck before it is there.
    if index.is_multiple_of(2) && shots::shoot(c, index / 2 + n / 8).await? {
        return Ok(true);
    }
    if flee::stand(c).await? {
        return Ok(true);
    }
    if loot::give_back(c).await? {
        return Ok(true);
    }
    if n == 0 && index % 4 == 3 && loot::try_out(c, index / 4).await? {
        return Ok(true);
    }
    // What it took up to wear goes on before it is held to weigh too much.
    if loot::feed(c).await?
        || loot::dress(c).await?
        || loot::shed(c).await?
        || !c.state.pressed(3) && loot::gather(c).await?
    {
        return Ok(true);
    }
    let (at, turn) = (c.state.hero.at, c.state.hero.turn);
    let draw = (index * 7 + n * 13) % 4;
    if index.is_multiple_of(4) || draw < 2 {
        let count = 1 + (index % 3) as u8;
        c.play(Request::Explore { count, near: Some(2) }).await?;
        if (c.state.hero.at, c.state.hero.turn) != (at, turn) {
            return Ok(true);
        }
    }
    let any = Square::new(
        1 + ((index * 31 + n * 17) % 78) as u8,
        1 + ((index * 11 + n * 7) % 20) as u8,
    );
    match c.state.brink(any, 1) {
        Some(next) => match walk(c, next, "what is unseen").await {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => c.play(Request::search(5)).await.map(|()| true),
            went => went.map(|()| true),
        },
        None => c.play(Request::search(10)).await.map(|()| true),
    }
}
