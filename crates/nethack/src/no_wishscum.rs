//! The rules of no-wishscum: a hero that finds its gear. It plays in copies and goes back to saves as in any%, but no copy tries
//! for a wish or picks among versions of a new level ([`fishes`](crate::guard::fishes)). The game itself comes to each level first,
//! and copies are made of it there. From the ritual on copies may come first ([`leads`](crate::guard::leads)).
//!
//! All that is its own stands here: its goals, how good a game stands, and what it does.

pub mod brawl;
pub mod castle;
pub mod delve;
pub mod flee;
pub mod ink;
pub mod jump;
pub mod lake;
pub mod live;
pub mod loot;
pub mod past;
pub mod proof;
pub mod quest;
pub mod ready;
pub mod scribe;
pub mod shape;
pub mod shots;
pub mod sortie;
pub mod stroll;
pub mod tower;
pub mod trap;
pub mod trek;
pub mod wand;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};

use crate::call::{Decision, Move, Why};
use crate::data::{Class, Kind, Species};
use crate::geom::{Branch, Place, Spot, Square};
use crate::kit::{Goal, Wish};
use crate::legs::climb;
use crate::legs::stock;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::seen::Run;
use crate::race::trip::Trip;
use crate::state::{Alignment, Artifact, Bless, Item, Prop, State};

/// Its goals: what is its own first, and then those of the route every ruleset ends by.
pub static GOALS: [Goal; 11] = [
    Goal::Xl,
    Goal::Bell,
    Goal::Wand,
    Goal::Castle,
    Goal::Valley,
    Goal::Candelabrum,
    Goal::Book,
    Goal::Square,
    Goal::Invocation,
    Goal::Amulet,
    Goal::Ascension,
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    /// The experience its kills have earned, by the game's own count (`exper.c`). The view shows levels alone.
    pub earned: i64,
    /// When it last ate of what it killed.
    pub ate: i64,
    /// Where a trap that changes the hero into another lies, on the level it stands on: a copy stepped on it.
    #[serde(skip)]
    pub changes: Option<Square>,
    /// Such a trap that it goes to for another body.
    #[serde(default)]
    pub changer: Option<Spot>,
    /// It has given up the way back to the Quest.
    #[serde(default)]
    pub quit: bool,
    /// The spells it knows that strike a foe or heal, by their letters, once it has looked.
    #[serde(default)]
    pub spells: Vec<(char, String)>,
    #[serde(default)]
    pub studied: bool,
    /// When it last lacked the energy for a spell.
    #[serde(skip)]
    pub drained: i64,
    /// When its copies last asked a god for help in vain.
    #[serde(default)]
    pub begged: i64,
    /// Stairs down that were none: a mimic passes for them, and nobody is told where another has stood.
    #[serde(default)]
    pub sham: Vec<Spot>,
    /// The legs of the Quest in a row that brought it little nearer to where it goes.
    #[serde(default)]
    pub slow: u8,
    /// When it first came to the level of the Quest's portal, and whether it has given the Quest up since.
    #[serde(default)]
    pub quested: Option<Duration>,
    #[serde(default)]
    pub quits: bool,
    /// The chests of Vlad's that it went to, once for each time.
    #[serde(default)]
    pub shut: Vec<Square>,
    /// The level it is on on its way down to the Valley, since when, and whether it tried to leap from there.
    #[serde(default)]
    pub falls: Option<(Place, Duration, bool)>,
    /// The trip it is on, back from a wall it did not get past.
    #[serde(default)]
    pub trip: Trip,
    /// What was done on each level, for the levels it stood on.
    #[serde(with = "pairs")]
    pub levels: BTreeMap<Place, Been>,
    #[serde(default)]
    pub bridge: castle::Bridge,
    /// The depths it has looked over in vain, by what it looked for.
    #[serde(default)]
    pub vain: BTreeMap<String, Vec<i16>>,
    /// What it looked for in vain on all levels that may have it: no map rules one of them out from then on.
    #[serde(default)]
    pub missed: Vec<String>,
    /// The levels it left by a hole to come up elsewhere on them.
    #[serde(default)]
    pub rounds: Vec<Place>,
    /// Where and when no copy dug a way out of the part of the level it is shut in, and how often in a row.
    #[serde(default)]
    pub bored: Option<(Place, Square, i64, u8)>,
    /// The chests of Vlad's floor it has been to.
    #[serde(default)]
    pub niches: Vec<Square>,
    /// What its pack weighed when it was too much for a tengu, whatever it left behind.
    #[serde(default)]
    pub heavy: Option<u32>,
    /// The squares that copies stood on as they looked for the vibrating one, and the level.
    #[serde(skip)]
    pub trodden: Option<(Place, BTreeSet<u16>)>,
    /// The squares that a cursed scroll of gold detection marked, of which one is the vibrating one, and the level.
    #[serde(default)]
    pub marked: Option<(Place, Vec<Square>)>,
    /// The plane on which its copies last read a scroll of gold detection that may be cursed.
    #[serde(default)]
    pub doubted: Option<Place>,
    /// When no copy last leapt.
    #[serde(skip)]
    pub unleapt: Option<i64>,
    /// When no copy last came down from Juiblex's level.
    #[serde(skip)]
    pub mired: Option<i64>,
    /// How often it came back there for candles.
    #[serde(default)]
    pub refetched: u8,
    /// How many rings it held when no copy could make the one it wants of them.
    #[serde(default)]
    pub forged: usize,
    /// How often it sat on Vlad's throne.
    #[serde(default)]
    pub sits: u8,
    /// The wands of wishing it came to hold that are not the Castle's.
    #[serde(default)]
    pub strays: Vec<u32>,
    /// The last turn on which it put out the candles in its pack.
    #[serde(default)]
    pub snuffed: i64,
    /// The turn that throne sprayed it with grease: its rings and what it wields slip from its hands for up to 200 turns.
    #[serde(default)]
    pub greased: Option<i64>,
    /// The turn that throne granted its wish: each save tells whether a win had it.
    #[serde(default)]
    pub throned: Option<i64>,
    /// The turn before which the relic it invoked is tired.
    #[serde(default)]
    pub tired: i64,
    /// Whether its relic sets all about it at each other.
    #[serde(default)]
    pub riots: bool,
    /// How often its copies went for the relic of its own Quest.
    #[serde(default)]
    pub touched: u8,
    /// How often it charged each wand.
    #[serde(default)]
    pub refills: BTreeMap<u32, u8>,
    /// The wands of polymorph that copies counted the charges of, how often each had been charged, and whether they counted its last one.
    #[serde(default)]
    pub counted: Vec<(u32, u8, bool)>,
    /// How many times no copy had the Amulet off the high priest, or came a step nearer to him.
    #[serde(default)]
    pub balked: u8,
    /// The level where they made none.
    #[serde(default)]
    pub anvil: Option<Place>,
    /// How many tools it could spare when no copy could make what it needs of them.
    #[serde(default)]
    pub tuned: usize,
    /// The levels where no officer that its copies called had a bugle.
    #[serde(default)]
    pub called: Vec<Place>,
    /// The horn it has tried.
    #[serde(default)]
    pub blown: Option<u32>,
    /// How often its copies zapped its blank scrolls, and its water.
    #[serde(default)]
    pub scribed: u8,
    /// The level it last laid paper for charges on.
    #[serde(default)]
    pub laid: Option<Place>,
    #[serde(default)]
    pub brewed: u8,
    #[serde(default)]
    pub charted: u8,
    #[serde(default)]
    pub flown: u8,
    /// Whether it was shut in with none to dig with but a cursed pick-axe, which it takes from then on.
    #[serde(default)]
    pub grips: bool,
    /// The levels that a copy read a whole map of.
    #[serde(default)]
    pub mapped: Vec<Place>,
    #[serde(default)]
    pub cancels: u8,
    /// The turn that its copies last tried on, with the Amulet, which of its rings come off again.
    #[serde(default)]
    pub tested: Option<i64>,
    /// The turn of the last curse after which its copies tried each relic.
    #[serde(default)]
    pub proved: Option<i64>,
    /// The level that it tried to leap down Gehennom from.
    #[serde(default)]
    pub dived: Option<Place>,
    /// The level that a leap by a scroll did not take it from, though it had the say. It walks from there.
    #[serde(default)]
    pub unled: Option<Place>,
    /// Whether the body it is in has no hands to zap with, as the game told it.
    #[serde(default)]
    pub paws: bool,
    /// The turn its rules last began on, and how often in a row.
    #[serde(skip)]
    pub still: (i64, u8),
    /// It has filled its marker again, which takes ink once.
    #[serde(default)]
    pub inked: bool,
    /// How often it stepped into water to wash its scrolls blank.
    #[serde(default)]
    pub soaks: u8,
    /// The piles of old things that it tried to make arms of.
    #[serde(default)]
    pub piles: u8,
    /// Those that it tried to make a wand of teleportation of.
    #[serde(default)]
    pub wings: u8,
    /// The level with a shop whose keeper it owes more than it has and can sell him.
    #[serde(default)]
    pub debt: Option<Place>,
    /// The harps and flutes that sounded as those without magic do.
    #[serde(default)]
    pub toneless: BTreeSet<u32>,
    /// The level that it climbs over with the Amulet, and the turn it came there.
    #[serde(default)]
    pub came: Option<(Place, i64)>,
    /// The level on which a lord of demons is its enemy for the sword in its hand, whether it sees him or not.
    #[serde(default)]
    pub angered: Option<Place>,
    /// The turn it last looked in the game's journal for Medusa's end.
    #[serde(skip)]
    pub looked_up: Option<i64>,
    /// The level on which it looks for the stairs up through rock, and the middles of its parts that it stood by since they last all came round.
    #[serde(default)]
    pub combed: Option<(Place, Vec<Square>)>,
    /// The level on which a look on foot found no stairs up.
    #[serde(default)]
    pub walled: Option<Place>,
    /// Whether it went on by itself last, and not by a look of its copies, on that level.
    #[serde(default)]
    pub walks: bool,
    /// The moment at which every copy last failed at a crossing: from there they would all do the same again.
    #[serde(skip)]
    pub foiled: Option<trek::Moment>,
    /// The turn, the HP and the papers with which no copy made a map of its own.
    #[serde(skip)]
    pub untraced: Option<(i64, i32, String)>,
    /// The level on which it does not know the vibrating square, and how often its copies looked for that in vain.
    #[serde(skip)]
    pub unfelt: Option<(Place, u8)>,
    /// The level, its floor within reach and how often its copies looked over that for the Quest's portal in vain.
    #[serde(skip)]
    pub paced: Option<(Place, usize, u8)>,
    /// The turn till which it kills whom it can kill with ease as it comes, as no copy came to the end of the last such fight.
    #[serde(skip)]
    pub spoiled: i64,
    /// The turn and the square on which the best that copies did last took no turn.
    #[serde(skip)]
    pub froze: Option<(i64, Square)>,
    /// The level of Gehennom that is Orcus' town, once it was there with the Amulet.
    #[serde(default)]
    pub town: Option<u8>,
    /// It drank its last cursed potion of gain level below that town, as nothing else led on ([`State::rises_on`]).
    #[serde(default)]
    pub drunk: bool,
    /// The level whose way up was looked at last, and whether a lord of demons is about up there.
    #[serde(default)]
    pub lorded: Option<(Place, bool)>,
    /// The level from which no copy came up to look, and when that was.
    #[serde(default)]
    pub unseen: Option<(Place, i64)>,
    /// The level on which no copy of it teleported as a tengu, and till when it tries no more.
    #[serde(default)]
    pub grounded: Option<(Place, i64)>,
    /// Whether a copy teleported by what the hero has for it, and whether none did when they last tried.
    #[serde(skip)]
    pub slips: bool,
    #[serde(default)]
    pub rooted: bool,
    /// How often it teleported by itself as a tengu where copies waited for that: each save tells whether a win came by it.
    #[serde(default)]
    pub flits: u32,
    /// How often it became something else by a ring of polymorph that copies wore: a win tells of it.
    #[serde(default)]
    pub molts: u32,
    /// When no copy that wore it was changed.
    #[serde(skip)]
    pub stiff: i64,
    /// The level on which it stood before no way on, where a charge gets it the next body if the ring does not.
    #[serde(default)]
    pub penned: Option<Place>,
    /// Where that was.
    #[serde(skip)]
    pub stiff_at: Option<Spot>,
    /// When no copy came through that read a scroll of charging.
    #[serde(skip)]
    pub unfilled: Option<i64>,
    /// The turn till which it puts nothing on with the Amulet, as no copy was better for it. A new body tries at once: with 4 HP of her own none of a
    /// Valkyrie's copies came back with her helm, and the arch-lich that she was a turn later left it there.
    #[serde(skip)]
    pub undressed: i64,
    /// Its zaps at old scrolls for its way to the Quest and back down.
    #[serde(default)]
    pub hauled: u8,
    /// Its zaps at idle wands.
    #[serde(default)]
    pub rearmed: u8,
    /// How often copies zapped its cloak for the one that keeps magic off.
    #[serde(default)]
    pub coats: u8,
    /// How often copies zapped a magic piece of its armor for speed boots.
    #[serde(default)]
    pub cobbled: u8,
    /// The level at which copies no longer grew by becoming a new man, and the turn.
    #[serde(default)]
    pub settled: Option<(u8, i64)>,
    /// When it last left another body to rest in its own.
    #[serde(skip)]
    pub bared: Option<i64>,
    /// When no copy that rested in its own body came to more HP.
    #[serde(skip)]
    pub rested: Option<i64>,
    /// Where it took wings for a crossing that its own feet don't make, and when.
    #[serde(default)]
    pub ferried: Option<(Place, i64)>,
    /// When no copy that zapped without the ring found a body to live on in.
    #[serde(skip)]
    pub unsaved: Option<i64>,
    /// How often it tried to heal in its own body before the ritual.
    #[serde(skip)]
    pub healed: u8,
    /// When it last tried to free its hand of a cursed thing to dig with.
    #[serde(skip)]
    pub pried: Option<i64>,
    /// How often no copy made one of a spare ring, and where that was last.
    #[serde(default)]
    pub minted: u8,
    #[serde(default)]
    pub mint: Option<Place>,
    /// That it did not come off this copy again.
    #[serde(skip)]
    pub stuck: bool,
    /// That it changed this copy.
    #[serde(skip)]
    pub asked: bool,
    /// The turns that this copy wears that ring for.
    #[serde(skip)]
    pub waits: u8,
    /// How often it teleported on the Astral Plane as an arch-lich, which the level bars to others: a win tells of it.
    #[serde(default)]
    pub blinks: u32,
    /// How often it did so in the Sanctum, by its own will.
    #[serde(default)]
    pub crossed: u32,
    /// How often it teleported by chance as an arch-lich where the level bars that to others: a win tells of it too.
    #[serde(default)]
    pub strayed: u32,
    /// How many levels it came to as the best of copies that were there first ([`leads`](crate::guard::leads)): a win tells of it.
    #[serde(default)]
    pub led: u32,
    /// The levels whose stairs it knew only from a line before it, as it began again from a save: a win tells of them.
    #[serde(default)]
    pub recalled: u32,
    /// What its last save since the ritual had to go on by ([`State::means`]).
    #[serde(default)]
    pub means: Option<u32>,
    /// How far it has come with those by the stairs of the Sanctum.
    #[serde(default)]
    pub sorties: sortie::Sorties,
    /// It has made itself invisible, and the unknown wands that copies found not to.
    #[serde(default)]
    pub veiled: bool,
    #[serde(default)]
    pub dull: BTreeSet<u32>,
    /// The turn that the speed out of its wand of speed monster lasts to at least.
    #[serde(default)]
    pub hasted: i64,
    /// It has zapped the wand of wishing.
    #[serde(default)]
    pub wished: bool,
    /// It has charged the wand of wishing, which explodes the next time.
    #[serde(default)]
    pub charged: bool,
    /// What the scroll takes that its marker had no ink left for.
    #[serde(default)]
    pub dry: Option<u8>,
    /// The scrolls that no copy could write, though the ink did for them.
    #[serde(default)]
    pub unwritten: Vec<Kind>,
    /// Its wand of wishing grants no more.
    #[serde(default)]
    pub spent: bool,
    /// What lies about on the level it stands on, by the cell: a kind it can tell, or less the number of one that looks so.
    #[serde(skip)]
    pub things: BTreeMap<u16, i32>,
    /// Where it stood last on words that no dust covers, burned or engraved: nothing it writes there gives a copy other dice.
    #[serde(default)]
    pub scorched: Option<(Place, Square)>,
    /// The potions and scrolls whose use copies found to be none, by their numbers.
    #[serde(default)]
    pub tried: BTreeSet<u32>,
    /// How often it laid its paper down on its way to the Castle, to make scrolls of enchant armor of it.
    #[serde(default)]
    pub plated: u8,
    /// How often it made a scroll that confuses to have its armor proof, or no copy had any of it so.
    #[serde(default)]
    pub tempers: u8,
    /// Whether the scroll that confuses which it holds is for that, and not for a leap.
    #[serde(default)]
    pub dazing: bool,
    /// The turn before which it reads no scroll of enchant armor: no copy's armor was better for one.
    #[serde(default)]
    pub unread: i64,
    /// That a hero of its own body may take another one now: its life would end, or it sends out a blast ([`State::stays`]).
    #[serde(skip)]
    pub lets: bool,
    /// How often it did so to live on.
    #[serde(default)]
    pub rescues: u8,
    /// The turn it got Excalibur from a fountain that copies had dipped its sword into: a win tells of it.
    #[serde(default)]
    pub lady: Option<i64>,
    /// The fountains that it cannot come to, or where no copy got that.
    #[serde(default)]
    pub waters: Vec<(Place, Square)>,
    /// The armor that a copy put on and could not take off again, or was no better for.
    #[serde(default)]
    pub unfit: BTreeSet<u32>,
    /// The gloves or boots that it put on last.
    #[serde(default)]
    pub donned: Option<u32>,
    /// Where a body with no hands dropped the light armor that it had on, and what that was.
    #[serde(default)]
    pub shed: Option<(Place, Square, Vec<String>)>,
    /// How often no copy of it with the Amulet put its light armor on, and more than that once all of it was on.
    #[serde(default)]
    pub clad: u8,
    /// How often no copy came back with any of that.
    #[serde(default)]
    pub sought: u8,
    /// The helmets that did a copy harm.
    #[serde(default)]
    pub hats: BTreeSet<u32>,
    /// The things that are not cursed, as copies found: scrolls of teleportation that left them in the Valley, and weapons that let go of their hands.
    #[serde(default)]
    pub plain: BTreeSet<u32>,
    /// It reads a cursed one now without a say in where that takes it, as copies did.
    #[serde(default)]
    pub dares: bool,
    /// When it last waited in vain for one near it to come.
    #[serde(skip)]
    pub waited: i64,
    /// When it last read that a shop is closed.
    #[serde(skip)]
    pub closed: i64,
    /// When it last tried to clear a way that something harmless bars.
    #[serde(skip)]
    pub cleared: i64,
    /// When its copies last tried to take what a peaceful dwarf digs with.
    #[serde(skip)]
    pub robbed: i64,
    /// The turn it last left a fight by the stairs with nobody killed.
    #[serde(default)]
    pub fled: i64,
    /// How often it did so, less those it killed since.
    #[serde(default)]
    pub flights: u8,
    /// How many turns the ground about each square was searched in vain, in the game and its copies.
    #[serde(skip)]
    pub searched: Vec<u8>,
    /// Where it laid down what weighed on it before the Castle, till it has the wand.
    #[serde(default)]
    pub cache: Option<Spot>,
    /// The weight of its pack as nothing it could lay down there made it any quicker.
    #[serde(skip)]
    pub leaden: u32,
    /// Where it dropped what it had no room for.
    #[serde(skip)]
    pub dropped: BTreeSet<u16>,
    /// Where it has been to see whether what lies there hides stairs.
    #[serde(skip)]
    pub lifted: BTreeSet<u16>,
    #[serde(skip)]
    at: Place,
    /// Things it could not take up, or left.
    #[serde(skip)]
    pub left: BTreeSet<u16>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Been {
    /// Turns spent there.
    pub turns: i64,
    /// Stretches in a row that showed no new ground.
    pub dry: u8,
}

/// A map whose keys are no strings, as JSON takes it.
mod pairs {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{Been, Place};

    pub fn serialize<S: Serializer>(map: &BTreeMap<Place, Been>, s: S) -> Result<S::Ok, S::Error> {
        map.iter().collect::<Vec<_>>().serialize(s)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<BTreeMap<Place, Been>, D::Error> {
        Vec::deserialize(d).map(|all: Vec<(Place, Been)>| all.into_iter().collect())
    }
}

/// The experience that level `xl` ends at (`exper.c` `newuexp`).
pub fn ends(xl: u8) -> i64 {
    match xl {
        0 => 0,
        1..10 => 10 << xl,
        10..20 => 10_000 << (xl - 10),
        _ => 10_000_000 * (i64::from(xl) - 19),
    }
}

/// What a kill earns, about (`exper.c` `experience`): by the monster's own level, and not the one it had grown to.
fn earns(s: Species) -> i64 {
    let m = s.info();
    let level = i64::from(m.level);
    let drowns = matches!(m.names[0], "giant eel" | "kraken");
    1 + level * level
        + if m.speed > 18 {
            5
        } else if m.speed > 12 {
            3
        } else {
            0
        }
        + if level > 8 { 50 } else { 0 }
        + if drowns { 1000 } else { 0 }
}

impl Notes {
    /// Takes in what a view shows lying about.
    pub fn lies(&mut self, place: Place, whole: bool, bare: &[Square], top: &[Run]) {
        if self.at != place {
            self.lifted.clear();
            self.dropped.clear();
            self.changes = None;
        }
        if self.at != place || whole {
            self.things.clear();
            self.left.clear();
            self.at = place;
        }
        for at in bare {
            self.things.remove(&(at.cell() as u16));
        }
        for run in top {
            for cell in run.cell..run.cell + run.length {
                if run.what == 0 {
                    self.things.remove(&cell);
                    continue;
                }
                // Something else fell there since.
                if self.things.insert(cell, run.what) != Some(run.what) {
                    self.left.remove(&cell);
                }
            }
        }
    }

    pub fn earns(&mut self, who: Option<Species>) {
        self.earned += who.map_or(1, earns);
    }
}

impl State {
    /// Whether it has made what wishes the Castle's wand grants, whatever its level: in another body it grows on the way.
    pub fn grown_up(&self) -> bool {
        self.reached.contains(&Goal::Wand) && !self.grants()
    }

    /// Whether it stands at Vlad's throne with his Candelabrum.
    fn enthroned(&self) -> bool {
        self.on_level(Place::new(Branch::Vlad, 1)) && self.pack.relics().candelabrum && !self.pack.relics().book
    }

    /// Whether it holds a wand that may grant a wish yet.
    pub fn grants(&self) -> bool {
        !self.found.spent && self.granter().is_some()
    }

    /// Whether its wand of wishing is to be charged: all it had went on the scrolls for that.
    pub fn recharges(&self) -> bool {
        self.grants() && !self.found.charged && self.found.wished && self.fills_wands()
    }

    /// Whether it has the seven candles of the ritual, on the Candelabrum or off it.
    pub fn candled(&self) -> bool {
        let loose = self.pack.sum(crate::state::Item::candle);
        let on = self
            .pack
            .find(|i| i.kind == Kind::CANDELABRUM_OF_INVOCATION)
            .map_or(0, |i| i.spe);
        loose as i32 + i32::from(on) >= 7
    }

    /// Its experience: what its kills earned, within what its level says.
    pub fn experience(&self) -> i64 {
        let xl = self.hero.xl.max(1);
        self.found.earned.clamp(ends(xl - 1), ends(xl) - 1)
    }

    /// Levels of experience in hundredths.
    pub fn grown(&self) -> i64 {
        let xl = self.hero.xl.max(1);
        let (low, high) = (ends(xl - 1), ends(xl));
        100 * i64::from(xl) + 100 * (self.experience() - low) / (high - low)
    }
}

/// What it does next.
pub fn next(s: &State, last: Option<&Result<(), Halt>>) -> Decision {
    match last {
        Some(Err(Halt::Stopped(Stop::Alone))) => {}
        Some(Err(halt)) => return Decision::Stuck(Why::Stopped(halt.clone())),
        _ => {}
    }
    // It fights in copies first, but a question or a menu hides the game from them.
    let hidden = s.view.prompt.is_some() || s.view.status.is_none();
    if s.pinned() || hidden && !flee::guarded(s) {
        return Decision::Play(Move::Steady);
    }
    Decision::Play(Move::Forage)
}

/// Whether a question or a menu hides the game from a hero with the Amulet, but for one that grants a wish.
pub fn hides(s: &State) -> bool {
    let holds = s.ruleset.finds_gear && s.pack.relics().amulet;
    holds && (s.view.prompt.is_some() || s.view.status.is_none()) && !stock::asked(s)
}

/// Answers what hides the game, and no more: what comes next it finds out in copies. It fought on by itself till six tenths of its HP were left, which
/// ended the line: 20 of a Caveman's 69 lives on Air, 12 of them once a genetic engineer had asked him what to become.
pub async fn shows(g: &mut Game) -> Result<(), Halt> {
    if shape::asked(g).await? {
        return Ok(());
    }
    g.keys(r"\e").await
}

/// Whether it holds the wand out of the Castle's chest.
pub fn has_wand(s: &State) -> bool {
    s.granter().is_some()
}

/// What its cursed potions of gain level count for in [`rank`], a level each.
///
/// Below Orcus' town one without that potion is no further on than one that holds it ten levels lower: a visit there with one, drunk at once, came
/// through 45 times of 57, and one without 25 times of 1,955. Of 30 hours of lives that began there without one 12 went by while an earlier save of
/// the same climb had it.
/// One that drank it where nothing else led on would only do so again: a Ranger was moved back to the save that held hers from every level that she
/// came to by it, for 426 s.
pub fn lifts(s: &State) -> i64 {
    let held = s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed);
    let strands = s.ruleset.finds_gear && held == 0 && climb::beneath_orcus(s) && !s.found.drunk;
    10 * i64::from(held.min(4)) - 100 * i64::from(strands)
}

pub fn rank(s: &State) -> Vec<i64> {
    if s.pack.relics().amulet {
        // Past a dead Orcus and with a potion that lifts it over him a hero is further on than one some levels higher: they slew him five times
        // in a game, and each life began from before that.
        let slew = s.kills.iter().any(|k| k.species == Species::ORCUS);
        // Sokoban and Vlad's Tower stand over the level that leads there, and all of that way has to be gone back: a Samurai came to the first level of
        // the one by the wrong stairs, and it passed for a level nearer to the end.
        let level = i16::from(s.hero.place.level);
        let depth = match s.hero.place.branch {
            Branch::Sokoban => s.depth() + 2 * (5 - level),
            Branch::Vlad => s.depth() + 2 * (4 - level),
            _ => s.depth(),
        };
        let up = 10 * i64::from(60 - depth) + 30 * i64::from(slew) + lifts(s);
        return vec![s.reached.len() as i64, up];
    }
    let armor = i64::from((10 - s.hero.ac).clamp(0, 20));
    vec![s.reached.len() as i64, s.grown() / 20 + s.on_way() + armor]
}

/// What it asks for if a wish is granted.
pub fn wish(s: &State) -> Option<Wish> {
    if s.declines() {
        return None;
    }
    const ARMOR: Wish = Wish::blessed(Kind::GRAY_DRAGON_SCALE_MAIL);
    const COAT: Wish = Wish::blessed(Kind::CLOAK_OF_MAGIC_RESISTANCE);
    const CANDLES: Wish = Wish::stack(7, Bless::Blessed, Kind::WAX_CANDLE);
    const CONTROL: Wish = Wish::blessed(Kind::RIN_POLYMORPH_CONTROL);
    const SHIFTER: Wish = Wish::blessed(Kind::WAN_POLYMORPH);
    const DIG: Wish = Wish::blessed(Kind::WAN_DIGGING);
    // Another body every hundred turns or so for no charge, and sooner to copies that wear it.
    const SPIN: Wish = Wish::blessed(Kind::RIN_POLYMORPH);
    // Asked for three it is granted three half the time, asked for two it is two times in three, and else one.
    const JUMPS: Wish = Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION);
    const MAPS: Wish = Wish::stack(3, Bless::Blessed, Kind::SCR_MAGIC_MAPPING);
    const LIFE: Wish = Wish::blessed(Kind::AMULET_OF_LIFE_SAVING);
    const BOOTS: Wish = Wish::armor(Kind::SPEED_BOOTS);
    // One of them gives the wand of wishing its charge back, once in its life, and the others are 4 to 8 bodies each. The last wish of a
    // wand leaves no wand to charge.
    // One lifts it out of the Sanctum and one over Orcus. Asked for two it is granted two in four of six, and three of three in three.
    const RISES: Wish = Wish::stack(2, Bless::Cursed, Kind::POT_GAIN_LEVEL);
    const CHARGES: Wish = Wish::stack(3, Bless::Blessed, Kind::SCR_CHARGING);
    // With what to write on it writes those itself, and what shows it each level's stairs.
    const PEN: Wish = Wish::blessed(Kind::MAGIC_MARKER);
    let last = s.view.messages.iter().any(|m| m.contains("You wrest"));
    if s.ruleset.own_body {
        return Some(lasting(s, last));
    }
    // The last one waits for no zap.
    let boots = s.wants_boots() || last && s.unshod();
    let writes = s.blanks() > 2 && s.hero.favor.luck >= 0 && !s.pack.holds(Kind::MAGIC_MARKER);
    Some(match () {
        // From inside of the temple they lift it past the crowd that waits outside: of seven heroes with the Amulet four stayed down there.
        // An empty wand is no reason to ask for another one: of 31 heroes who asked for the potions with time left 29 came past Orcus' town,
        // and of 12 who asked for a wand, a ring or charges 5. Only who has neither the ring nor a charge has no body to go on in.
        _ if s.invoked()
            && s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place)
            && s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) == 0
            && (!s.lacks_spin() || s.pack.charges(Kind::WAN_POLYMORPH) > 0 || s.charges()) =>
        {
            RISES
        }
        // Below 0 Luck all that is asked for blessed or uncursed comes cursed (`objnam.c` `readobjnam`): that takes charges out of a wand, and a
        // wand of polymorph, the ring and these scrolls do what they are for all the same.
        _ if s.luck() < 0 => match () {
            _ if s.pack.relics().candelabrum && !s.candled() => CANDLES,
            _ if s.worn_wand() || !s.pack.holds(Kind::WAN_POLYMORPH) => SHIFTER,
            _ if s.strands() && !s.bears_up() => JUMPS,
            _ if !s.pack.holds(Kind::RIN_POLYMORPH_CONTROL) => CONTROL,
            _ if s.pack.charges(Kind::WAN_POLYMORPH) == 0 && !s.charges() => SHIFTER,
            _ => JUMPS,
        },
        // The Amulet grants one more. On the way up copies read a map of every level, and the hero keeps the scroll. A body lasts for a few
        // levels.
        // Of 251 hours that heroes climbed 154 went by with no charge and nothing to make one of.
        _ if s.invoked() && s.lacks_spin() => SPIN,
        // An empty wand is worth more than another one: a scroll puts as many charges into it as that holds, and there are two on the average.
        _ if s.invoked() && (s.worn_wand() || !s.pack.holds(Kind::WAN_POLYMORPH)) => SHIFTER,
        // Three scrolls of charging are a dozen bodies or more, or as many ways across a level. A Valkyrie went up with one charge and three
        // maps, and fire had burned those three levels later.
        _ if s.invoked() && s.pack.charges(Kind::WAN_POLYMORPH) < 5 && !s.charges() => CHARGES,
        _ if s.invoked() && !s.pack.holds(Kind::SCR_MAGIC_MAPPING) && !s.writes(Kind::SCR_MAGIC_MAPPING) => MAPS,
        _ if s.invoked() => CHARGES,
        _ if s.enthroned() && s.lacks_spin() => SPIN,
        // Vlad's throne grants it to one with the Candelabrum: bodies are what the way to the Book and the square takes.
        _ if s.enthroned()
            && s.pack.ring(Kind::RIN_POLYMORPH_CONTROL)
            && s.pack.holds(Kind::WAN_POLYMORPH)
            && !s.worn_wand() =>
        {
            CHARGES
        }
        _ if s.enthroned() && s.pack.ring(Kind::RIN_POLYMORPH_CONTROL) => SHIFTER,
        // Without them there is no ritual, and they are all the way back up in Vlad's Tower.
        _ if s.pack.relics().candelabrum && !s.candled() => CANDLES,
        // Its paper makes the charges, and nothing makes that ring: an Archeologist with 20 blank sheets, four charges and no ring at all wished
        // for charges, made eleven scrolls of them besides, and 37 lines of hers ended on Vlad in bodies she had no say in.
        _ if !last
            && s.pile() > 2
            && s.pack.charges(Kind::WAN_POLYMORPH) > 1
            && !s.pack.holds(Kind::RIN_POLYMORPH_CONTROL)
            && s.junk_rings().is_empty() =>
        {
            CONTROL
        }
        // A zap at its old and blank scrolls makes the charges, for one wish more.
        _ if !s.found.charged && !last && !s.fills_wands() => match () {
            _ if s.pile() > 2 && s.shifter().is_none() => SHIFTER,
            _ if writes => PEN,
            _ => CHARGES,
        },
        // Hurt, with something beside it, it has not the eight turns that a body and two written scrolls take: a Samurai died 25 times on
        // the chest. The wrested wish makes up for it.
        _ if !last && s.strands() && s.pressed(1) && s.hero.below(60) && !s.bears_up() => JUMPS,
        // The wand alone is a body at once, for a hero with soldiers about it, and may make the ring that chooses one.
        _ if !s.pack.holds(Kind::WAN_POLYMORPH) => SHIFTER,
        // A zap makes the ring of any other: of 33 heroes 28 got it so, and those with none to change did without. The last wish is the way up
        // all the same: a Ranger and a Rogue who had the ring for it went down without the Bell.
        _ if !last && !s.pack.holds(Kind::RIN_POLYMORPH_CONTROL) && s.junk_rings().is_empty() => CONTROL,
        // The Quest's Bell is still to be had, above Medusa's level.
        _ if s.strands() && !s.bears_up() => JUMPS,
        _ if s.pack.charges(Kind::WAN_POLYMORPH) == 0 && !s.charges() => SHIFTER,
        // With it and a charge, heroes brought the Bell back in 28 of 58 games, and without in 2 of 51.
        _ if !s.pack.holds(Kind::RIN_POLYMORPH_CONTROL) => CONTROL,
        // Very fast in every body, all the way up: 30 of 40 heroes with such boots came up out of Gehennom, and 15 of 40 without. Of those that held some at
        // the Castle 35 of 40 took the Amulet, and 324 of 507 without. They come before the ring that gives bodies for no charge, and before all that no
        // count has shown to help: a marker, holes, more leaps than the first, mail that the first xorn bursts.
        _ if boots => BOOTS,
        // It writes a map, what else takes it over the mazes, and the minotaurs' end.
        _ if writes => PEN,
        // Bodies for the whole way down and up again are worth more than eight holes.
        _ if s.lacks_spin() => SPIN,
        // Eight mazes lie before Vlad's Tower.
        _ if !s.pack.relics().candelabrum && s.digger().is_none() && !s.pack.all().any(|i| s.digs_with(i)) => DIG,
        // A tengu says where they take it: from Vlad to the Wizard, whom no real hero had come to through the mazes, and on to the square.
        _ if !s.pack.relics().book && s.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) < 2 => JUMPS,
        _ if !s.pack.relics().candelabrum && s.digger().is_none() => DIG,
        // What the deep casts at a hero kills one that does not resist it.
        _ if !s.has(Prop::MagicResistance) && !s.pack.holds(Kind::CLOAK_OF_MAGIC_RESISTANCE) => {
            // Eight Monks of 86 carried that mail and had it on in no save.
            if s.martial() { COAT } else { ARMOR }
        }
        _ if !s.candled() => CANDLES,
        _ => LIFE,
    })
}

impl State {
    /// The blade that a hero of its own body wishes for: Grayswandir, or Frost Brand once that slipped away. None for who fights with a named one, or with
    /// bare hands. The first is for the lawful alone: it burns all others 1 time in 4 that they take it up, for some 10 HP (`artifact.c`
    /// `touch_artifact`), and a Valkyrie died of that with the Amulet in her pack. The other burns nobody.
    pub fn blade_lacked(&self) -> Option<Wish> {
        const BLADES: [Wish; 2] = [
            Wish::artifact(Artifact::Grayswandir, Kind::SILVER_SABER),
            Wish::artifact(Artifact::FrostBrand, Kind::LONG_SWORD),
        ];
        let named = |i: &Item| i.kind.class() == Class::Weapon && i.artifact.is_some();
        let has = self.martial() || self.pack.all().any(named);
        let left = |w: &Wish| {
            w.artifact.is_some_and(|a| !self.wishes.vain.contains(&a)) && loot::blade(self.hero.role, w.kind) > 0
        };
        let burns = |w: &Wish| w.artifact == Some(Artifact::Grayswandir) && self.hero.alignment != Alignment::Lawful;
        BLADES.into_iter().filter(|w| !burns(w)).find(left).filter(|_| !has)
    }

    /// Takes in that a wish for a blade came to nothing: the game refuses one now and then where it holds others already (`objnam.c` `readobjnam`).
    pub fn hears_slip(&mut self) {
        let slipped = |m: &String| m.starts_with("For a moment, you feel") && m.contains("but it disappears");
        if self.ruleset.own_body && self.view.messages.iter().any(slipped) {
            self.wishes.vain.extend(self.blade_lacked().and_then(|w| w.artifact));
        }
    }
}

/// What a hero of its own body asks for: what stays on it, and what no zap makes. The wand of polymorph is a tool to it, which makes scrolls of its old ones.
fn lasting(s: &State, last: bool) -> Wish {
    const SHIFTER: Wish = Wish::blessed(Kind::WAN_POLYMORPH);
    const JUMPS: Wish = Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION);
    const CANDLES: Wish = Wish::stack(7, Bless::Blessed, Kind::WAX_CANDLE);
    const CHARGES: Wish = Wish::stack(3, Bless::Blessed, Kind::SCR_CHARGING);
    const BOOTS: Wish = Wish::armor(Kind::SPEED_BOOTS);
    const MAIL: Wish = Wish::armor(Kind::GRAY_DRAGON_SCALE_MAIL);
    const COAT: Wish = Wish::armor(Kind::CLOAK_OF_MAGIC_RESISTANCE);
    // Over Orcus, over Medusa's sea, and one to spare.
    const RISES: Wish = Wish::stack(3, Bless::Cursed, Kind::POT_GAIN_LEVEL);
    const FREE: Wish = Wish::blessed(Kind::RIN_FREE_ACTION);
    const CONTROL: Wish = Wish::blessed(Kind::RIN_POLYMORPH_CONTROL);
    const FLIES: Wish = Wish::blessed(Kind::RIN_LEVITATION);
    const LIFE: Wish = Wish::blessed(Kind::AMULET_OF_LIFE_SAVING);
    let has = |k| s.pack.holds(k);
    let climbs = s.strands() && !s.bears_up();
    // Below 0 Luck what it asks for blessed comes cursed. Cursed boots are as fast and cursed mail as good, for one that never takes them off, but no ring is.
    let sound = s.luck() >= 0;
    let blade = s.blade_lacked().filter(|_| sound);
    let warded = s.has(Prop::MagicResistance) || has(MAIL.kind) || has(COAT.kind);
    match () {
        _ if s.invoked() => RISES,
        _ if s.pack.relics().candelabrum && !s.candled() => CANDLES,
        // Without it no zap makes it itself again.
        _ if s.enthroned() && !has(CONTROL.kind) && sound => CONTROL,
        // Mail first, if it has none yet: that is for the way to the Amulet, and the blade for the way up with it.
        _ if s.enthroned() && !has(MAIL.kind) && !s.martial() => MAIL,
        _ if s.enthroned() && blade.is_some() => blade.unwrap_or(MAIL),
        // Levitation goes after what lasts: over water it has wings by a charge, and a Ranger spent this wish on that ring in ten lives, at AC 2.
        _ if s.enthroned() && !warded && s.martial() => COAT,
        _ if s.enthroned() && !has(FLIES.kind) && sound => FLIES,
        // One of them gives the Castle's wand its charge back. A zap at old scrolls makes them too, by a wand that it has or asks for.
        _ if !s.found.charged && !last && !s.fills_wands() && !s.enthroned() => {
            if s.pile() > 2 && s.shifter().is_none() {
                SHIFTER
            } else {
                CHARGES
            }
        }
        // Without the Bell there is no ritual, and the last wish is the way up to it.
        _ if climbs && (last || !sound || s.pressed(1) && s.hero.below(60)) => JUMPS,
        _ if !has(SHIFTER.kind) => SHIFTER,
        // By it a charge takes it into the body that saves its life, and back. A zap at another ring makes one as a rule, and where none did it comes before
        // all that lasts: a Ranger had none in 28 saves of 28, all in bodies that he had no say in.
        _ if !has(CONTROL.kind) && sound && s.forged_out() => CONTROL,
        // A zap at a magic piece makes them too, and the last wish waits for none.
        _ if !has(BOOTS.kind) && (s.leather().is_none() || last) => BOOTS,
        _ if climbs => JUMPS,
        // Eleven points of armor halve what a blow takes. Of 20,530 copies that died before the high priest three in four fell to blows, and one in fifty to
        // what magic resistance stops. Of 18 heroes that did the ritual three of five with this mail had the Amulet, and two of thirteen without.
        _ if !has(MAIL.kind) && !s.martial() => MAIL,
        _ if !warded && s.martial() => COAT,
        // Without seven of them there is no ritual: an Archeologist had no wish left for them, and 13 lives ended for it.
        _ if !s.candled() => CANDLES,
        // With a named blade it comes further on the way up. Fifteen of those 18 had a wish of Vlad's throne for it. Below 0 Luck it comes cursed, and
        // sticks to the hand.
        _ if blade.is_some() => blade.unwrap_or(MAIL),
        _ if !has(FREE.kind) && sound => FREE,
        _ if !has(FLIES.kind) && sound => FLIES,
        _ => LIFE,
    }
}

/// The turns a hero waits that was refused with nobody near.
const WAIT: u16 = 10;

/// Plays on from where the hero stands. It is on the heap, and made only for a hero that plays so: as a part of every move of any ruleset it took more
/// than the 2 MB that a thread has for its stack, in a build for tests.
pub fn play(g: &mut Game) -> BoxFuture<'_, Result<(), Halt>> {
    Box::pin(forage(g))
}

async fn forage(g: &mut Game) -> Result<(), Halt> {
    if flee::guarded(&g.state) {
        return g.keys(r"Croesus\r").await;
    }
    let turn = g.state.hero.turn;
    let went = live::on(g).await;
    if let Err(Halt::Stopped(why)) = &went {
        tracing::info!(%why, view = %g.state.view.text, "it stopped");
    }
    // What is asked for again on the same turn is refused again: a Ranger with nothing in her hands stood beside a cockatrice for minutes.
    let refused = matches!(went, Err(Halt::Refused(_))) && g.state.hero.turn == turn;
    // Nor does it go better with nobody beside it: a Priest under half HP asked for the way down for three minutes, and no turn passed.
    if refused && !g.state.pressed(1) && g.state.view.prompt.is_none() {
        tracing::info!(?went, text = %g.state.progress().summary, "refused, so it waits");
        return g.play(Request::search(WAIT)).await;
    }
    // Copies of the same moment die the same deaths: the game fights on by itself, and goes back to a save if it dies.
    if refused || matches!(went, Err(Halt::Stopped(Stop::Fight))) {
        let turn = g.state.hero.turn;
        match brawl::bout(g, turn as usize % 64, 8).await {
            // A Samurai asked for the same scroll for a quarter of an hour of her game.
            Err(Halt::Refused(_)) => {}
            fought => fought?,
        }
        return if g.state.hero.turn > turn {
            Ok(())
        } else {
            g.play(Request::search(3)).await
        };
    }
    went
}
