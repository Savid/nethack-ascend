//! What every leg does on its way: walk, fight what is beside it, drink and eat, take things out of the bag, swap rings, and
//! leave a level by a scroll.

use std::ops::RangeInclusive;
use std::sync::Arc;

use futures::future::BoxFuture;
use futures::{FutureExt, StreamExt};

use crate::conduct::{Conduct, body};
use crate::copies::Tried;
use crate::data::{Class, Kind, Species};
use crate::fight::fight;
use crate::geom::{Branch, Dir, Place, Spot, Square};
use crate::guard::{self, Refusal, prayer_heard};
use crate::kit::{Phase, Wish};
use crate::legs::RELICS;
use crate::legs::book::by_water;
use crate::legs::climb;
use crate::legs::fit::{Chore, dress};
use crate::legs::invoke::square;
use crate::legs::stock::{self, Buy, answer, asked, dig, gamble, round};
use crate::look::{self, look_about, toward};
use crate::map::route::{Reach, Way, drowns, route};
use crate::map::{Door, Dungeon, Level, Stairs, Terrain, Trap, TrapKind};
use crate::no_wishscum::{shape, trek};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::proto::request::{STEPS, WAIT};
use crate::push::{HANDS, gloves, held, lift_curses, lifts, step, unburden, uncurse};
use crate::state::foes::RAY;
use crate::state::{Artifact, Bless, Form, Item, Pack, Prop, State, Worn};
use crate::text::{Conditions, Hunger, Load, Said};

/// The charges of its wand of digging that a hero with a pick keeps for the trees before a Ranger's leader and the rock of the Plane
/// of Earth. It takes a new wand for six where it may hold four. Three winners of five races came to Earth with none left, and dug
/// for 2 to 4 s where the others took half a second.
const KEPT: u32 = 4;
const DRINKS: [Kind; 3] = [Kind::POT_FULL_HEALING, Kind::POT_EXTRA_HEALING, Kind::POT_HEALING];

/// The most a pack weighs that squeezes between two corners of rock.
pub const SLIM: u32 = 600;

impl State {
    /// The HP under which the hero heals or leaves before it does anything else. The potions left in Gehennom must last to
    /// the Sanctum; with the Amulet there is nothing to save them for.
    pub fn low(&self) -> i32 {
        if self.hero.spends_body() {
            return 0;
        }
        let thrifty = self.in_gehennom() && !self.pack.relics().amulet;
        self.hero.hp_max * if thrifty { 34 } else { 50 } / 100
    }

    pub fn hurt(&self) -> bool {
        // As a fight's own floor stops it: at it, not under it.
        self.hero.hp <= self.low()
    }

    /// Whether it is hurt with nothing to heal by, neither a potion nor a god: all that is left is the fight, in copies.
    pub fn spent(&self) -> bool {
        let drink = |i: &Item| DRINKS.contains(&i.kind) && !i.cursed();
        let floor = self.in_branch(Branch::Doom) && self.pack.charges(Kind::WAN_DIGGING) > 0;
        self.hurt() && !self.pack.at_hand().any(drink) && !self.prays() && !floor
    }

    /// Whether its HP are so few that a god would heal it.
    fn prays(&self) -> bool {
        self.hero.hp <= self.prayer_line() && prayer_heard(self)
    }

    /// The most HP a god heals (`critically_low_hp` in pray.c). It counts no more HP than 15 a level.
    pub fn prayer_line(&self) -> i32 {
        let xl = i32::from(self.hero.xl);
        let part = match xl {
            ..=5 => 5,
            6..=13 => 6,
            14..=21 => 7,
            22..=29 => 8,
            _ => 9,
        };
        (self.hero.hp_max.min(15 * xl) / part).max(5)
    }

    /// The HP a fight stops at, to heal.
    pub fn floor(&self) -> i32 {
        if self.spent() { self.last() } else { self.low() }
    }

    /// The HP at which one that finds its gear strikes no blow but in copies.
    fn careful(&self) -> Option<i32> {
        let own = self.ruleset.finds_gear && !self.hero.spends_body();
        own.then_some(6 * self.hero.hp_max / 10)
    }

    /// The HP a fight stops at with nothing left to heal by but a god that would hear.
    pub fn last(&self) -> i32 {
        if prayer_heard(self) { self.prayer_line() } else { 0 }
    }

    /// The wand that rids it of what stands beside it and may not be struck, and the way to zap it: the last Wizard, who would
    /// come back awake, a green slime with no fire to burn its touch off by, and a cockatrice before a hero who strikes with bare hands.
    fn wards_off(&self) -> Option<(Kind, Dir)> {
        let barred = |m: &&Monster| {
            let why = guard::strikes(self, m, true);
            matches!(why, Some(Refusal::StrikesLastWizard | Refusal::TouchesSlime))
                || why == Some(Refusal::TouchesCockatrice) && self.swore(Conduct::Weaponless)
        };
        let foe = self.foes_in(1).find(barred)?;
        let deadly = !foe.is(&[Species::WIZARD_OF_YENDOR]);
        let wand = [Kind::WAN_TELEPORTATION, Kind::WAN_DEATH]
            .into_iter()
            .take(if deadly { 2 } else { 1 })
            .find(|k| self.pack.charges(*k) > 0)?;
        Some((wand, self.hero.at.toward(foe.at)?))
    }

    /// Whether it has a meal, or a god that gives one.
    pub fn fed(&self) -> bool {
        let weak = self.hero.hunger >= Hunger::Weak;
        self.pack.meal(weak).is_some() || weak && prayer_heard(self)
    }

    /// Whether it eats now. A meal takes turns, but fainting beside a monster takes more.
    pub fn eats(&self) -> bool {
        let due = if self.pressed(1) { Hunger::Weak } else { Hunger::Hungry };
        self.hero.hunger >= due && self.fed()
    }

    /// Whether it had better rest first: hurt, with nothing near. Whoever holds the Amulet is found wherever it rests.
    pub fn weary(&self) -> bool {
        self.hurt() && !self.pressed(3) && !self.pack.relics().amulet && self.hero.hunger < Hunger::Weak
    }

    /// What the hero crosses as it is.
    pub fn way<'a>(&self, avoid: &'a [Square]) -> Way<'a> {
        let way = self.gait(avoid);
        Way {
            phases: way.phases && !self.surfaces(),
            ..way
        }
    }

    /// Whether it goes through the walls of water that part some mazes where the vibrating square is. A Barbarian's copies trod the same part of
    /// one again and again, half of its squares behind such walls.
    fn wades(&self) -> bool {
        let last = self.in_gehennom() && self.dungeon.vibrating() == Some(self.hero.place) && !self.invoked();
        // In one of those already there is no other way out.
        let whole = !self.hero.below(50) || self.underfoot() == Terrain::WaterWall;
        whole && self.breathless() && (last && self.pack.relics().book && !self.soaks() || self.awash())
    }

    /// Whether it goes through the walls of water of a maze before that, whatever they wash blank, as no dry way on was found there. An arch-lich
    /// without the Book stood outside the last wall of one, whole and alone, for 270 s.
    fn awash(&self) -> bool {
        self.in_gehennom() && self.found.awash == Some(self.hero.place) && !self.pack.relics().amulet
    }

    /// Whether it goes through the Castle's moat as an arch-lich with the Amulet, on the bottom as a xorn does: it breathes as little (`trap.c` `drown`).
    /// A Barbarian stood behind that as a whole one for 130 s, and waited for a xorn's body.
    pub fn fords(&self) -> bool {
        let here = self.dungeon.special("castle") == Some(self.hero.place);
        here && self.hero.form == Some(Form::Lich) && self.pack.relics().amulet && self.ruleset.finds_gear
    }

    /// Whether it climbs through a maze with walls of water. All who do not breathe walk through those, wings or none, and wet all that they carry
    /// (`hack.c` `switch_terrain`, `trap.c` `drown`). In them each third step or so goes astray (`hack.c` `water_friction`), and a xorn finds no rock to
    /// keep to: near the stairs up of one of a Barbarian's 5 of 47 sets of copies took him up as a xorn, and 10 of 11 as an arch-lich.
    pub fn in_watery_maze(&self) -> bool {
        self.climbs_gehennom() && self.level().is_some_and(crate::map::Level::watery)
    }

    /// Whether it is on its way up through Gehennom with the Amulet.
    fn climbs_gehennom(&self) -> bool {
        self.ruleset.finds_gear && self.pack.relics().amulet && self.in_branch(Branch::Gehennom)
    }

    /// Whether it is a body that does not breathe.
    pub fn breathless(&self) -> bool {
        matches!(self.hero.form, Some(Form::Xorn | Form::Lich | Form::Vampire))
    }

    /// Whether it stands in deep water where it did not mean to go, in a body that does not breathe.
    pub fn submerged(&self) -> bool {
        let deep = match self.underfoot() {
            Terrain::Water | Terrain::Raised => !self.hero.floats() && !self.way(&[]).wet,
            // One such wall alone leads nowhere, and nobody who stands about it is seen from in there (`vision.c` `vision_recalc`). A Tourist as an
            // arch-lich stood in one two squares from the vibrating square for 361 s, with three foes that he had no name for beside him.
            Terrain::WaterWall => {
                let through = self.burrows() && (self.pack.relics().amulet || self.invoked());
                self.in_gehennom() && !through && self.level().is_some_and(|l| !l.watery())
            }
            _ => false,
        };
        self.ruleset.finds_gear && deep && self.breathless()
    }

    /// What its body crosses.
    pub fn gait<'a>(&self, avoid: &'a [Square]) -> Way<'a> {
        // Most bodies it did not choose are as large as a dragon's, which stood before a corner for good.
        let watery = self.in_watery_maze();
        let large = self.hero.polymorphed || matches!(self.hero.form, Some(Form::Titan | Form::Dragon | Form::Hulk));
        Way {
            floats: self.hero.floats(),
            phases: self.burrows(),
            handless: self.hero.form.is_some_and(|f| !f.hands()),
            // It does not breathe (`trap.c` `drown`). What the water spoils is of no more use then.
            wet: self.burrows() && (self.pack.relics().amulet || self.invoked() && !self.soaks())
                || self.wades()
                || self.fords()
                || watery && self.breathless(),
            // Water washes scrolls blank, and makes water of the potion that is kept for Orcus: the first time dilutes it, the second spoils it.
            dry: self.climbs_gehennom() || self.awash(),
            bold: watery,
            resists: self.has(Prop::MagicResistance),
            mazes: self.ruleset.finds_gear,
            shy: self.ruleset.finds_gear,
            slim: self.ruleset.finds_gear && !large && self.pack.weight() <= SLIM,
            avoid,
            ..Way::default()
        }
    }

    /// Whether a xorn with the Amulet keeps to the floor: above the Castle its own HP are whole more often than not, and three that lost the
    /// body in the middle of the rock on Dlvl 5 never came out.
    fn surfaces(&self) -> bool {
        let seen = || self.level().is_some_and(|l| l.up().is_some());
        self.pack.relics().amulet && self.in_branch(Branch::Doom) && seen() && climb::open(self, None)
    }

    /// The squares of the monsters a walk goes round: those to spare, and those that only hurt who hits them.
    pub fn spared(&self) -> Vec<Square> {
        let all = self.view.monsters.iter();
        all.filter(|m| self.spare(m) || m.quiet()).map(|m| m.at).collect()
    }

    /// The letter of a unicorn horn that cures. Under too much to apply it, its letter opened a menu that hid who stood by.
    pub fn horn(&self) -> Option<char> {
        let horn = |i: &Item| i.kind == Kind::UNICORN_HORN && !i.cursed() && self.hero.load < Load::Overtaxed;
        // One without hands applies nothing, and no turn passes: 32 copies at a time gave up so on the Plane of Fire, as elementals of air.
        let able = self.hero.form.is_none_or(Form::hands);
        self.pack.find(horn).filter(|_| able)?.letter
    }

    /// Whether a cursed weapon sticks to its hand, which can then hold no pick-axe.
    pub fn clings(&self) -> bool {
        let sticks = |i: &Item| i.cursed() && !i.kind.digs() && !self.digs_with(i);
        self.pack.wielded().is_some_and(sticks)
    }

    /// The letter of what it digs with.
    pub fn pick(&self) -> Option<char> {
        self.pack.find(|i| self.swings(i))?.letter
    }

    /// Whether it would dig with that. A cursed bow in its hands keeps the pick out of them: a Monk tried it so for minutes.
    fn swings(&self, i: &Item) -> bool {
        if self.ruleset.finds_gear {
            self.digs_with(i)
        } else {
            i.kind.digs()
        }
    }

    /// Whether it digs with that: a cursed tool sticks to the hand, and is taken only by one that finds its gear and holds it already.
    pub fn digs_with(&self, i: &Item) -> bool {
        if !self.ruleset.finds_gear {
            return i.kind.digs() && !i.cursed();
        }
        // Of two pick-axes the cursed one in its hand is the one that digs. So does a mattock that sticks there: a Ranger stood in a pocket
        // below Vlad's Tower with hers, and was told line after line that she could not swing the pick-axe.
        match self
            .pack
            .wielded()
            .filter(|w| w.cursed() || w.kind == Kind::DWARVISH_MATTOCK)
        {
            Some(w) => w.id == i.id && i.kind.picks(),
            // On its way down with the Candelabrum it needs no other weapon: a Barbarian stood shut in on the Wizard's level with a cursed pick
            // in her pack.
            None => i.kind.digs() && (!i.cursed() || self.found.grips || self.ruleset.finds_gear && self.bound_down()),
        }
    }

    /// Whether it flies over a hole, which it goes down only as if by stairs. One dug on beside its own hole till its wand was empty.
    pub fn hovers(&self) -> bool {
        let hole = |t: Trap| matches!(t.kind, TrapKind::Hole | TrapKind::TrapDoor);
        // The hero stands on it, and the map shows the hero.
        // It gets no deeper than a pit that it does not go into, either: an Archeologist with a pick-axe dug one after another for 1,800 turns.
        let told = ["dig a hole through", "over your pit", "the bottom of the pit"];
        let dug = || self.view.messages.iter().any(|m| told.iter().any(|t| m.contains(t)));
        self.hero.floats() && (self.level().and_then(|l| l.trap(self.hero.at)).is_some_and(hole) || dug())
    }

    /// The letter of a wand of digging, which opens rock and walls and fells trees. No pick-axe does that.
    pub fn digger(&self) -> Option<char> {
        self.pack.find(|i| i.kind == Kind::WAN_DIGGING && i.spe > 0)?.letter
    }

    /// The level's boulders, those under a cloud and out of sight too.
    pub fn boulders(&self) -> Vec<Square> {
        self.level()
            .map_or(Vec::new(), |l| l.boulders.iter().map(|b| b.1).collect())
    }

    /// Where the map shows a thing of a class, nearest first. An open door is drawn as a spellbook is.
    pub fn shown(&self, glyph: char) -> Vec<Square> {
        let mut lying = self.drawn(glyph);
        lying.retain(|s| {
            self.level()
                .is_none_or(|l| !matches!(l.terrain(*s), Terrain::Door(_) | Terrain::SecretDoor))
        });
        lying.sort_by_key(|s| s.dist(self.hero.at));
        lying
    }

    /// The nearest floor with nothing on it that hurts.
    pub fn ground(&self) -> Option<Square> {
        let level = self.level()?;
        let boulders = self.boulders();
        let ways = Reach::new(level, self.hero.at, &self.way(&boulders));
        let floor = level.squares(Terrain::Floor).filter(|q| level.trap(*q).is_none());
        let near = floor.filter_map(|q| Some((ways.cost(q)?, q))).min()?;
        Some(near.1)
    }

    /// The most of any weapon it may throw: one it holds many of, and not in its hand.
    pub fn missile(&self) -> Option<char> {
        // A hero that finds its gear throws what there is.
        let few = self.ruleset.finds_gear;
        let spare = |i: &&Item| i.kind.class() == Class::Weapon && !i.worn.has(Worn::WIELDED) && i.artifact.is_none();
        let all = self.pack.items.iter().filter(spare).filter(|i| few || i.count > 1);
        all.max_by_key(|i| i.count)?.letter
    }

    /// The squares the map shows nothing of.
    pub fn unseen(&self) -> Vec<Square> {
        self.drawn(' ')
    }

    /// The stairs and ladders up, or down, that are known of this level.
    pub(crate) fn stairs(&self, up: bool) -> Vec<Stairs> {
        let level = self.level().into_iter();
        let all = level.flat_map(|l| l.stairs.iter().filter(move |w| l.leads_on(w)));
        all.filter(|w| w.up == up).copied().collect()
    }

    /// Takes in that there are no stairs where it just tried them, if the game says so. Says whether it does.
    pub fn finds_none(&mut self, (place, at): (Place, Square)) -> bool {
        let says = |m: &String| m.contains("can't go up here") || m.contains("can't go down here");
        let none = (self.hero.place, self.hero.at) == (place, at) && self.view.messages.iter().any(says);
        if none {
            Arc::make_mut(&mut self.dungeon).no_stairs(place, at);
        }
        none
    }

    pub(crate) fn drawn(&self, glyph: char) -> Vec<Square> {
        let map = self.view.map();
        let all = (0..crate::geom::CELLS).map(Square::of_cell);
        map.map_or(Vec::new(), |map| all.filter(|s| map.at(*s) == glyph).collect())
    }
}

/// Walks to a square of this level by the level's own map, fighting what comes in the way.
pub async fn walk(g: &mut Game, to: Square, what: &str) -> Result<(), Halt> {
    walk_until(g, to, what, |_| false).await
}

/// Walks to a square until `done`, which is asked between two stretches of the walk.
pub async fn walk_until(g: &mut Game, to: Square, what: &str, done: impl Fn(&State) -> bool) -> Result<(), Halt> {
    let place = g.state.hero.place;
    // Each try comes to a square, or to something else on its way out of one, or beats something, or counts against the walk.
    let (mut tried, mut killed) = (Vec::new(), g.state.kills.len());
    let mut refused = Vec::new();
    // Who stands on the way, seen or not from where the hero is now. One was in sight from a single square of a corridor: a hero
    // turned back there for a long way round, and one step on, with it out of sight, came back, for 250 turns. The peaceful ones
    // that would not swap places are gone round. A long worm's tail is cut where no short way leads round it: one filled the
    // corridor to Vlad's ladder, and a hero turned back at it for 650 turns.
    let (mut calm, mut quiet, mut stubborn) = (Vec::new(), Vec::new(), Vec::new());
    while g.state.hero.at != to && !done(&g.state) {
        fight(g).await?;
        // A fight can throw the hero anywhere, and onto the square itself.
        if g.state.hero.place != place || g.state.hero.at == to || done(&g.state) {
            return Ok(());
        }
        let (spared, boulders) = (g.state.spared(), g.state.boulders());
        let left = |q: &Square| q.beside(g.state.hero.at) && g.state.monster_at(*q).is_none();
        for (held, silent) in [(&mut calm, false), (&mut quiet, true)] {
            held.retain(|q| !left(q) && !spared.contains(q));
            let still = |m: &Monster| m.quiet() && m.glyph != '~';
            let is = |q: &&Square| g.state.monster_at(**q).is_some_and(still) == silent;
            held.extend(spared.iter().filter(is));
        }
        let blocked = [&quiet[..], &stubborn, &boulders].concat();
        let level = g.state.level().ok_or_else(|| Stop::NoWay(what.to_owned()))?;
        let at = g.state.hero.at;
        let pick = g.state.pick();
        // Nor does one without hands. A worm with the Bell applied its pick to the rock round it till the hero starved.
        let hands = !g.state.ruleset.finds_gear || g.state.hero.form.is_none_or(Form::hands);
        let pick = pick.filter(|_| !g.state.clings() && hands);
        let bagged = pick.is_none() && hands && !g.state.clings() && g.state.pack.all().any(|i| g.state.swings(i));
        // Not a wand in the Quest, where the guard refuses its zap at a wall: two walks, to Neferet and to the Dark One,
        // stood at "the Quest's walls do not dig" for 112 and 138 s.
        let digger = g.state.digger().filter(|_| hands);
        // Nor its last charges where it holds a pick.
        let picks = pick.is_some() || bagged && g.state.pack.free_hand();
        let spare = !picks || g.state.pack.charges(Kind::WAN_DIGGING) > KEPT;
        let wand = digger.filter(|_| spare && !g.state.in_branch(Branch::Quest));
        let by = |way: Way| route(level, at, to, &way);
        let on_foot = Way {
            refused: &refused,
            swaps: &calm,
            ..g.state.way(&blocked)
        };
        let past = Way {
            avoid: &boulders,
            secrets: true,
            ..on_foot
        };
        // The hero swaps places with a peaceful monster that fills the only door, pushes or digs through a boulder, and digs
        // out of a pocket.
        let path = by(on_foot)
            .or_else(|| {
                by(Way {
                    secrets: true,
                    ..on_foot
                })
            })
            .or_else(|| by(past))
            .or_else(|| by(Way { avoid: &[], ..past }))
            .or_else(|| {
                by(Way {
                    avoid: &[],
                    digs: bagged || pick.or(wand).is_some(),
                    fells: digger.is_some(),
                    ..past
                })
            })
            .or_else(|| toward(level, at, to, &past))
            .ok_or_else(|| Stop::NoWay(what.to_owned()))?;
        let (dir, first) = path[0];
        // A bear trap holds a hero for tens of turns, a pit for some, and a door takes some kicks.
        let pit = level
            .trap(at)
            .is_some_and(|t| matches!(t.kind, TrapKind::Pit | TrapKind::SpikedPit));
        let caught = g.state.hero.is(Conditions::TRAPPED);
        // The tries in a trap, at a door or at a boulder are done with when it lets go, opens or falls apart.
        let holds = (at, pit || caught, level.terrain(first), boulders.contains(&first));
        if g.state.kills.len() > killed {
            killed = g.state.kills.len();
            tried.clear();
        }
        let idle = tried.iter().filter(|t| **t == holds).count();
        tried.push(holds);
        // A ghost that nobody saw broke off each stroke of a Knight's dig, which went on all the same.
        let digs_on = g.state.view.messages.iter().any(|m| m.contains("You continue digging"));
        let slow = pit || caught || digs_on || holds.2 == Terrain::Door(Door::Locked);
        if idle > if slow { 60 } else { 8 } {
            return Err(Stop::Stuck(format!("the walk to {what}")).into());
        }
        if caught
            && !pit
            && let Some(dir) = aslant(&g.state)
        {
            g.keys(dir.key()).await?;
            continue;
        }
        // A xorn walks through all of it. A Wizard that was one dug at the walls of his Quest's last level, which no pick opens, till it starved.
        let phases = on_foot.phases && g.state.ruleset.finds_gear;
        let shut = |s: Square| match level.terrain(s) {
            Terrain::Door(d @ (Door::Closed | Door::Locked)) if !phases => Some(d),
            _ => None,
        };
        let hidden = |s: Square| !phases && matches!(level.terrain(s), Terrain::SecretDoor | Terrain::SecretCorridor);
        let hard = |s: Square| {
            let rock = matches!(
                level.terrain(s),
                Terrain::Unseen | Terrain::Rock | Terrain::Wall | Terrain::Tree
            );
            rock && !phases
        };
        let solid = hard(first);
        // A leg a trap has hurt kicks nothing, nor does a hero under too much. One kicked 60 times with its pick in the bag.
        let s = &g.state;
        let fit = idle <= 6 && !s.hero.is(Conditions::WOUNDED_LEGS) && s.hero.load <= Load::Burdened;
        // Afloat it digs through a door. Three seats of a Healer landed to kick one, saw no way on foot over the water behind it,
        // and floated up to it again for 1,000 turns.
        let afloat = s.pack.wearing(Kind::RIN_LEVITATION);
        let kicks = fit && !(afloat && (bagged || pick.is_some()));
        // On bad Luck one search in 266 finds what is hidden, not one in 7, and a pick breaks through it: a hero searched before a
        // secret door for 170 turns.
        let tool = pick.or(wand).is_some() || bagged && s.pack.free_hand();
        let missed = hidden(first) && idle > 1 && !level.undiggable(first) && tool;
        // Luck opens a door, too, and none of a pick's strokes ask for it. A Knight whose Luck was bad pulled at one for 180 turns.
        let sticks = s.ruleset.finds_gear && shut(first) == Some(Door::Closed) && idle > 2 && tool;
        let digs = solid || missed || sticks || shut(first) == Some(Door::Locked) && !kicks;
        if bagged && (digs && wand.is_none() || boulders.contains(&first) && idle > 0) {
            take_out(g, |i| i.kind.digs(), 1).await?;
            continue;
        }
        // Afloat, the hero has no footing to push with.
        if boulders.contains(&first) && pick.is_none() && g.state.pack.wearing(Kind::RIN_LEVITATION) {
            land(g).await?;
            g.keys(dir.key()).await?;
            // A boulder lay on the Quest's portal, and the keys for the ring were typed at the question whether to step in there.
            step_on(g, &path).await?;
            if g.state.hero.place == place {
                put_on(g, Kind::RIN_LEVITATION).await?;
            }
            continue;
        }
        // Nor to kick with: a Healer's kicks at the door of his Quest's temple passed no time.
        if shut(first) == Some(Door::Locked) && afloat && kicks && !drowns(level.terrain(at)) {
            land(g).await?;
            continue;
        }
        // No peaceful monster swaps places with a hero on a trap. A neanderthal between a pit and a Caveman on an arrow trap, in a
        // passage one wide, stood there for 50 turns: off it, the hero lets him by.
        let sits = g.state.ruleset.finds_gear && g.state.monster_at(first).is_some_and(Monster::quiet);
        if spared.contains(&first)
            && !sits
            && !caught
            && level.trap(at).is_some()
            && let Some(back) = clear_of(&g.state, first)
        {
            g.keys(back.key()).await?;
            (g.play(Request::Rest { count: 5, near: None })).await?;
            continue;
        }
        let request = match (shut(first), level.terrain(first)) {
            // What the screen remembers there may be gone, and blows at it hit thin air. A step strikes what is there, or takes the
            // hero through.
            _ if idle > 2
                && g.state
                    .monster_at(first)
                    .is_some_and(|m| !g.state.spare(m) && (m.glyph == '~' || !m.quiet())) =>
            {
                Request::keys(dir.key())
            }
            _ if g.state.monster_at(first).is_some_and(Monster::quiet) => {
                // A hero frozen by its gaze is dead, and one without HP to spare dies of a mold.
                let s = &g.state;
                let gaze = s.monster_at(first).is_some_and(|m| m.is(&[Species::FLOATING_EYE]))
                    && !(s.has(Prop::Reflection) || s.has(Prop::FreeAction));
                // The most that a mold or an acid blob takes for a blow (`monst.c`). A young hero with nothing to throw found no way past.
                const STING: i32 = 24;
                let bears = s.ruleset.finds_gear && s.hero.hp_max > STING + 4 && !gaze;
                if bears && s.hero.hp <= STING && !s.pressed(1) {
                    (g.play(Request::Rest { count: 100, near: None })).await?;
                    continue;
                }
                if gaze || s.hero.hp < 40 && !(bears && s.hero.hp > STING) {
                    // Nothing it does reaches who throws at it. A floating eye filled the only corridor to the stairs.
                    let missile = s.missile().ok_or_else(|| Stop::NoWay(what.to_owned()))?;
                    g.keys(format!(r"t{missile}{}\e", dir.key()).repeat(3)).await?;
                    continue;
                }
                Request::Fight {
                    direction: dir,
                    count: if bears { 1 } else { 8 },
                    hp: if bears { STING } else { g.state.low() },
                }
            }
            // A shop's keeper leaves its door to a hero that has nothing to pay for and nothing to dig with. A step at a unicorn of
            // the hero's own is a blow. And a peaceful one that will not swap may be in a pit, and is out of it in some 40 turns.
            _ if spared.contains(&first)
                && (level.shop(first) || idle > 1 || g.state.monster_at(first).is_some_and(|m| m.hostile())) =>
            {
                Request::Rest { count: 20, near: None }
            }
            _ if spared.contains(&first) => Request::keys(dir.key()),
            // A long worm's tail, too, holds a door until it is cut.
            _ if g.state.monster_at(first).is_some_and(|m| m.hostile()) => Request::Fight {
                direction: dir,
                count: 8,
                hp: g.state.low(),
            },
            _ if boulders.contains(&first) => match pick {
                Some(pick) if idle > 0 => Request::keys(format!("a{pick}{}", dir.key())),
                _ => Request::keys(dir.key()),
            },
            // A tree is no wall of the Quest's.
            (_, Terrain::Tree) if let Some(wand) = digger => Request::keys(format!("z{wand}{}", dir.key())),
            _ if solid || missed => Request::keys(match (wand, pick) {
                (Some(wand), _) => format!("z{wand}{}", dir.key()),
                (_, pick) => format!("a{}{}", pick.unwrap_or_default(), dir.key()),
            }),
            (Some(Door::Locked), _) => Request::keys(match (wand, pick) {
                (Some(wand), _) if !kicks => format!("z{wand}{}", dir.key()),
                (_, Some(pick)) if !kicks => format!("a{pick}{}", dir.key()),
                _ => format!(r"\x04{}", dir.key()),
            }),
            // A kick breaks open what is hidden 3 times in 5, whatever the Luck. A Rogue whose Luck was -4 searched for the way to her
            // leader for 200 turns, where no pick breaks through.
            _ if hidden(first) && kicks && !afloat && (idle > 1 || s.unlucky()) => {
                Request::keys(format!(r"\x04{}", dir.key()))
            }
            // A rest would end at once for a foe behind the wall.
            _ if hidden(first) => Request::search(5),
            _ if sticks && let Some(tool) = pick.map(|p| format!("a{p}")).or(wand.map(|w| format!("z{w}"))) => {
                Request::keys(format!("{tool}{}", dir.key()))
            }
            // It opens as the hero walks at it, which is a turn without a step.
            (Some(_), _) => Request::keys(dir.key()),
            _ => {
                let stops = |s: Square| {
                    shut(s).is_some() || hidden(s) || hard(s) || spared.contains(&s) || boulders.contains(&s)
                };
                let open = path.iter().take(STEPS).take_while(|(_, s)| !stops(*s));
                Request::Steps {
                    keys: open.map(|(d, _)| *d).collect(),
                    near: Some(2),
                }
            }
        };
        let pushed = boulders.contains(&first) && g.state.monster_at(first).is_none();
        let turn = g.state.hero.turn;
        g.play(request).await?;
        tried_door(g, place, first);
        if phases && balks(g, (place, at, turn), first) {
            tried.pop();
            continue;
        }
        // A mimic the hero senses is not told from a statue of one until it walks into it. In three races of seven they stood in the
        // way to Vlad and to the drum's square, and the walks went into each 9 to 28 times and stopped.
        let bumped = |s: &State| s.view.messages.iter().any(|m| m.contains("You move right into"));
        if g.state.hero.at == at && g.state.monster_at(first).is_none() && bumped(&g.state) {
            let hp = g.state.low();
            (g.play(Request::Fight {
                direction: dir,
                count: 8,
                hp,
            }))
            .await?;
            continue;
        }
        let tail = g.state.monster_at(first).is_some_and(Monster::quiet);
        if g.state.hero.at == at && calm.contains(&first) && !tail {
            stubborn.push(first);
        }
        // A step that a trap held back is no wall. A line fell into a pit in the one passage to its Quest leader, and saw no way.
        let held = pit || caught;
        if g.state.hero.at == at && !held && g.state.view.refused() {
            refused.push((at, dir));
        }
        // One that will not move a second time is stuck. A hero with a pick digs through it.
        if g.state.hero.at == at && pushed && idle > 0 && pick.is_none() && !bagged {
            refused.push((at, dir));
        }
        step_on(g, &path).await?;
    }
    Ok(())
}

/// Whether rock let the hero not through that walks through it, which it does without a word and with no turn passed. That is kept in mind.
/// What lies past the edge of NetHack's own map of a level is so (`sp_lev.c` `solidify_map`).
pub fn balks(g: &mut Game, (place, at, turn): (Place, Square, i64), next: Square) -> bool {
    let h = &g.state.hero;
    // The reader stops short of whoever comes near: a Ranger with the Bell took the rock about her for firm, and stood in it for good.
    let held = (h.place, h.at, h.turn) == (place, at, turn) && !g.state.pressed(3);
    let rock = g.state.level().is_some_and(|l| l.terrain(next) != Terrain::Floor);
    if held && rock && g.state.view.prompt.is_none() {
        Arc::make_mut(&mut g.state.dungeon).firm(place, next);
        return true;
    }
    false
}

/// Answers whether to step there. The route goes round every trap that would hurt: one it crosses is meant, and so is a cloud, but
/// for one of gas that poisons, which is waited out.
async fn step_on(g: &mut Game, path: &[(Dir, Square)]) -> Result<(), Halt> {
    const ASKS: &str = "to that ";
    let asked = |s: &State, what: &str| s.view.prompt.as_deref().is_some_and(|p| p.contains(what));
    if asked(&g.state, "poison gas") && !g.state.has(Prop::PoisonResistance) {
        g.keys(r"\e").await?;
        rest(g, 5, 1).await?;
    } else if asked(&g.state, ASKS) {
        let (place, at) = (g.state.hero.place, g.state.hero.at);
        let sends = |s: &&(Dir, Square)| {
            let trap = g.state.level().and_then(|l| l.trap(s.1));
            s.1.beside(at) && trap.is_some_and(|t| t.kind == TrapKind::Teleport)
        };
        let trap = path.iter().find(sends).map(|s| s.1);
        g.answer(ASKS, "y").await?;
        if let Some(trap) = trap.filter(|_| g.state.hero.place == place && g.state.hero.at != at) {
            Arc::make_mut(&mut g.state.dungeon).sent(place, trap, g.state.hero.at);
        }
    }
    Ok(())
}

/// Makes the hero fit to go on: answers what it is asked, drinks, eats, and fights what stands beside it.
///
/// Some of that walks, and every walk begins with this. Two rules called each other so with no key sent between, till the stack ran out
/// and took every seat of the race down.
pub async fn steady(g: &mut Game) -> Result<(), Halt> {
    const DEEP: u8 = 8;
    if g.nested >= DEEP {
        return Ok(());
    }
    g.nested += 1;
    let done = Box::pin(settle(g)).await;
    g.nested -= 1;
    done
}

/// A step out of the lava it is in. Says whether it took one.
pub async fn climb(g: &mut Game) -> Result<bool, Halt> {
    match g.state.sinks() {
        Some(out) => g.keys(format!("m{}", out.key())).await.map(|()| true),
        None => Ok(false),
    }
}

impl State {
    /// Whether the Candelabrum burns down on the last level with no ritual to light: one that a curse spoiled left it lit, and a Monk that was driven off
    /// the square came back to it 119 turns later with no candle.
    fn burns_away(&self) -> bool {
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        self.ruleset.finds_gear && hands && square(self) != Some(self.hero.at)
    }
}

async fn settle(g: &mut Game) -> Result<(), Halt> {
    // Blind or stunned beside the Quest's nemesis, a line walked on under his blade.
    let (mut cures, mut bodies) = (4, 3);
    for _ in 0..12 {
        // To ask for nothing is to decline it (`zap.c` `makewish`). An Escape comes to a thing that nobody chose.
        if g.state.declines() {
            tracing::info!(id = ?g.state.zapped(), text = %g.state.progress().summary, "a wish it does not make: the wand is not the Castle's");
            g.answer(stock::ASKS, r"nothing\r").await?;
            continue;
        }
        // A potion drunk for what it is may let a djinni out too.
        if asked(&g.state)
            && let Some(wish) = g.state.next_wish()
        {
            answer(g, wish).await?;
            continue;
        }
        if shape::asked(g).await? {
            continue;
        }
        if g.state.view.prompt.is_some() || g.state.view.status.is_none() {
            g.keys(r"\e").await?;
            continue;
        }
        if g.state.lost_sword() {
            return Err(Stop::Lacks("its sword".to_owned()).into());
        }
        // One that finds its gear has nothing to heal by, and fights on in copies.
        // At six tenths too, where its blow below is refused: a Rogue at 24 of 40 HP with two wishes granted stood still for good.
        let worn = g.state.careful().is_some_and(|hp| g.state.hero.hp <= hp);
        if worn && !g.copy && g.state.pressed(1) {
            return Err(Stop::Hurt.into());
        }
        // It takes 4 to 7 steps to climb out of lava, and 12 to 15 turns to go under. Two of a Monk's lines, knocked in, fought on
        // where they stood until they were gone.
        // Zapped at itself, a wand of teleportation takes one turn. With all dry squares by it taken, by ghosts, a Monk had no step.
        let wand = |i: &Item| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0;
        if g.state.in_lava()
            && cures > 0
            && !g.state.has(Prop::TeleportControl)
            && !g.state.barred.contains(&g.state.hero.place)
            && let Some(l) = g.state.pack.find(wand).and_then(|i| i.letter)
        {
            cures -= 1;
            g.keys(format!("z{l}.")).await?;
            continue;
        }
        if climb(g).await? {
            continue;
        }
        // One came out of the portal to the Quest in her own body, too dizzy to take another, and bled for it.
        if bodies > 0 && body::ready(g).await? {
            bodies -= 1;
            continue;
        }
        // What it would drink is in the bag it cannot open.
        let sips = g.state.hurt() && g.state.pressed(3) && g.state.pack.items.iter().any(|i| DRINKS.contains(&i.kind));
        if g.state.pinned() && !sips && cures > 0 {
            cures -= 1;
            unburden(g).await?;
            continue;
        }
        if g.state.hurt() && g.state.pressed(3) && !g.state.spent() {
            heal(g).await?;
            continue;
        }
        // Ten turns make the hero a green slime, which no horn stops. Fire does. One below half her HP rested
        // till she was one.
        if g.state.hero.is(Conditions::SLIMED) && cures > 0 {
            cures -= 1;
            if burn(g).await? {
                continue;
            }
        }
        if g.state.hero.is(Conditions::SLIMED)
            && let Some(dir) = g.state.to_fire()
        {
            match dir {
                Some(dir) => {
                    g.keys(dir.key()).await?;
                    g.answer("Really step", "y").await?;
                }
                None => g.keys(r"#sit\r").await?,
            }
            continue;
        }
        if g.state.weary() {
            let count = 200;
            g.play(Request::Rest { count, near: Some(3) }).await?;
            continue;
        }
        if g.state.hero.load < Load::Overtaxed && g.state.overborne() && cures > 0 {
            cures -= 1;
            lift_curses(g).await?;
            continue;
        }
        // A flame lit it, and its candles must last to the ritual.
        let lit = |i: &Item| i.kind == Kind::CANDELABRUM_OF_INVOCATION && i.lit;
        if let Some(l) = g.state.pack.find(lit).and_then(|i| i.letter)
            && !g.state.invoked()
            && (g.state.dungeon.vibrating() != Some(g.state.hero.place) || g.state.burns_away())
        {
            g.keys(format!("a{l}")).await?;
            continue;
        }
        if let Some((kind, dir)) = g.state.wards_off() {
            let wand = |i: &Item| i.kind == kind && i.spe > 0;
            let letter = match g.state.pack.find(wand).and_then(|i| i.letter) {
                Some(l) => Some(l),
                None => take_out(g, wand, 1).await?,
            };
            if let Some(l) = letter {
                g.keys(format!("z{l}{}", dir.key())).await?;
                continue;
            }
        }
        if let Some(horn) = g
            .state
            .horn()
            .filter(|_| cures > 0 && g.state.hero.is(Conditions::CURABLE))
        {
            cures -= 1;
            g.keys(format!("a{horn}")).await?;
            continue;
        }
        // An illness kills within 20 turns or so. Without a horn full healing ends it.
        if cures > 0 && g.state.hero.is(Conditions::SICK) {
            cures -= 1;
            // With nothing for it the hero goes on: an amulet of life saving cures it too.
            match heal(g).await {
                Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
                healed => {
                    healed?;
                    continue;
                }
            }
        }
        // To put a ring on past a cursed weapon or cursed gloves with no scroll at hand it would wish for one, and meet what is near
        // first, which is this again.
        let able = !held(&g.state) || g.state.pack.all().any(lifts);
        // A hero that cannot see itself is told no monster's name, and goes by the names.
        if g.state.hero.invisible
            && !g.state.has(Prop::SeeInvisible)
            && !g.state.pack.wearing(Kind::RIN_LEVITATION)
            && able
            && see(g).await?
        {
            continue;
        }
        if g.state.eats() && eat(g).await? {
            continue;
        }
        if dress(g).await? {
            continue;
        }
        // Beside a crowd too: a Monk fought Master Kaen by the sword for 120 turns, missed him 9 times in 10, and died with 9 rays.
        if let Some(keys) = g.state.nemesis_ray() {
            g.keys(keys).await?;
            // The leg says what to do about one it does not kill.
            if !g.state.ray_proof.is_empty() {
                return Ok(());
            }
            continue;
        }
        if let Some(keys) = g.state.first_ray() {
            g.keys(keys).await?;
            continue;
        }
        // A crowd that comes at once lets no leg begin. Dragons threw a Healer into the water round the Cyclops, and 7 tries of 39
        // were lost, most to scrolls gone blank.
        if cures > 0
            && g.state.in_branch(Branch::Quest)
            && g.state.foes_in(1).nth(1).is_some()
            && !g.state.hero.floats()
            // Off a portal it would fight its way first, which comes back here too.
            && able
            && !g.state.on_portal()
        {
            cures -= 1;
            Box::pin(float_by_water(g)).await?;
            if g.state.hero.floats() {
                continue;
            }
        }
        match beside(&g.state) {
            Some(_) if g.state.disarmed().is_some_and(|q| g.state.monster_at(q).is_none()) && regain(g).await? => {}
            Some(dir) => {
                // A pick dug with stays in the hand.
                let free = g.state.pack.wielded().is_none_or(|w| w.kind.digs()) && !g.state.by_pudding();
                if let Some(Chore::Wield(l)) = g.state.arms().filter(|_| free) {
                    g.keys(format!("w{l}")).await?;
                    continue;
                }
                if g.state.view.engulfed {
                    // A `fight` does nothing at the map's top, whose row the view then does not show.
                    g.keys("FjFjFj").await?;
                    continue;
                }
                let careful = g.state.careful().filter(|_| !g.copy);
                let hp = careful.unwrap_or_else(|| g.state.floor());
                // A thief that comes up goes first, which eight blows at another would not see.
                let count = match g.state.foes().any(|m| m.steals() && !m.still) {
                    true => 1,
                    _ if careful.is_some() => 2,
                    _ => 8,
                };
                g.play(Request::Fight {
                    direction: dir,
                    count,
                    hp,
                })
                .await?;
            }
            None if regain(g).await? => {}
            None => return Ok(()),
        }
    }
    // Something keeps coming: the caller moves on, and is back here at its next step.
    Ok(())
}

/// Picks up again what a thief had when it died, by a blow beside the hero or by a ray from where she stood. Says whether there was
/// any. A Rogue's nymphs took his shield, his cloak and his sword in every race, and he left the shield a step away and was let into
/// no level of Gehennom without it. The sword is walked back to.
fn regain(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    async move {
        // Within a step of her sword she takes it up all the same, and fights with it.
        if g.fetching && g.state.disarmed().is_none() {
            return Ok(false);
        }
        let hero = g.state.spot();
        let from = hero.at;
        let near = |(q, _): &&(Spot, Item)| q.place == hero.place && q.at.dist(from) <= RAY;
        let beside = g.state.dropped.iter().rev().find(near).map(|(q, _)| q.at);
        let sword = g.state.fallen_sword().is_some();
        let Some(at) = g.state.fallen_sword().or(beside) else {
            return Ok(false);
        };
        if g.state.hero.floats() {
            // A Priest put the ring on for a crowd by water as a whip pulled her sword to her feet, and fought on above it with bare
            // hands for 65 turns.
            let level = g.state.level();
            let dry = [from, at].iter().all(|q| !by_water(level, *q));
            // To land from there she would walk off first, and the walk begins with what fights her way here.
            let dry = dry && !drowns(g.state.underfoot()) && !g.state.on_portal();
            if !(sword && dry && at.dist(from) <= 1) {
                return Ok(false);
            }
            land(g).await?;
            if g.state.hero.floats() || g.state.hero.at != from {
                return Ok(false);
            }
        }
        let was = std::mem::replace(&mut g.fetching, true);
        let came = fetch(g, at, sword).await;
        g.fetching = was;
        // Till it was looked for there it counts as had: a line is given up for a sword that is gone. Two were, a step from theirs.
        if !matches!(came, Ok(None)) {
            let here = Spot { at, ..hero };
            g.state.dropped.retain(|(q, _)| *q != here);
        }
        Ok(came?.unwrap_or(true))
    }
    .boxed()
}

/// Goes to what fell on a square and picks it up. Says whether the hero came, and nothing where she is to try again.
async fn fetch(g: &mut Game, at: Square, sword: bool) -> Result<Option<bool>, Halt> {
    let (here, from, turn) = (Spot { at, ..g.state.spot() }, g.state.hero.at, g.state.hero.turn);
    if let Some(dir) = from.toward(at).filter(|_| at.dist(from) == 1) {
        step(g, dir.key().to_string()).await?;
        // Held in a pit or a grip, it tries again.
        if sword && g.state.hero.at == from && g.state.hero.turn > turn {
            return Ok(None);
        }
    } else if at != from {
        match walk(g, at, "what was stolen").await {
            Err(Halt::Stopped(_)) => return Ok(Some(false)),
            came => came?,
        }
    }
    if g.state.hero.at == at {
        // Each search turns the marks it finds: "bag" took back what "bag of holding" had marked. An artifact the hero knows goes by
        // its own name alone.
        let mut names = Vec::new();
        // The list names a thing by its look until the game has told what it is, and looks are dealt out anew in each game.
        let fell: Vec<Item> = (g
            .state
            .dropped
            .iter()
            .filter(|(q, _)| *q == here)
            .map(|(_, i)| i.clone()))
        .collect();
        for item in &fell {
            if let Some(own) = item.artifact.and_then(Artifact::name) {
                names.push(own);
                continue;
            }
            match (item.kind.info().name, &*item.look) {
                (name, "") => names.push(name),
                (name, look) if name.contains(look) => names.push(look),
                (name, look) => names.extend([look, name]),
            }
        }
        pick_up(g, &names).await?;
    }
    Ok(Some(true))
}

impl State {
    /// Where a sword the hero lost lies within a step. A bullwhip drops it at the hero's feet or under who has the whip, 3 times
    /// in 4: of 26 in 102 races 2 had it back, and the others fought on beside it with bare hands.
    fn disarmed(&self) -> Option<Square> {
        let near = |q: &Square| q.dist(self.hero.at) <= 1 && !self.view.engulfed;
        self.fallen_sword().filter(near)
    }

    /// Whether it may be who has something of the hero's, and whether that is the sword.
    pub fn took(&self, m: &Monster) -> Option<bool> {
        let had = self.taken.iter().filter(|(thief, _)| m.is(&[*thief]));
        had.map(|(_, i)| self.is_weapon(i)).max()
    }

    /// Where one better than it holds lies on its level, till it was looked for there.
    pub fn fallen_sword(&self) -> Option<Square> {
        let held = self.pack.all().filter_map(|i| self.blade_rank(i)).min();
        let here = self.dropped.iter().filter(|(at, _)| at.place == self.hero.place);
        let better = here.filter_map(|(at, i)| Some((self.blade_rank(i)?, at.at)));
        let better = better.filter(|(rank, _)| held.is_none_or(|h| *rank < h));
        better.min_by_key(|(rank, _)| *rank).map(|(_, at)| at)
    }

    /// Whether the hero is in lava. One that pulled itself to the edge no longer sinks, and is in it all the same: a Monk came to the
    /// edge three times, fought on there, and went under.
    pub fn in_lava(&self) -> bool {
        self.hero.is(Conditions::IN_LAVA) || self.underfoot() == Terrain::Lava && !self.hero.floats()
    }

    /// The way out of it: to a square by it that is dry and free.
    fn sinks(&self) -> Option<Dir> {
        let level = self.level()?;
        let dry = |q: Square| level.terrain(q) == Terrain::Floor && self.monster_at(q).is_none();
        let mut around = self.hero.at.around().filter(|_| self.in_lava());
        around.find(|(_, q)| dry(*q)).map(|(dir, _)| dir)
    }
}

impl State {
    /// The next step to a fire trap she knows, `None` on it, for a hero with no other fire to burn slime off by. A Priest was slimed a
    /// step from one she had just come through.
    pub fn to_fire(&self) -> Option<Option<Dir>> {
        /// Slime leaves ten turns, and one step in five over a trap that is known sets it off for nothing.
        const REACH: usize = 6;
        let level = self.level().filter(|_| !self.hero.floats())?;
        let held = [self.spared(), self.foes().map(|m| m.at).collect()].concat();
        let fires = level.traps.iter().filter(|t| t.kind == TrapKind::Fire);
        let ways = fires.filter_map(|t| route(level, self.hero.at, t.at, &self.way(&held)));
        let way = ways.min_by_key(|w| w.len()).filter(|w| w.len() <= REACH)?;
        Some(way.first().map(|(dir, _)| *dir))
    }
}

/// Burns slime off the hero. Says whether it had the fire to.
async fn burn(g: &mut Game) -> Result<bool, Halt> {
    let wand = |i: &Item| i.kind == Kind::WAN_FIRE && i.spe > 0;
    let scroll = |i: &Item| i.kind == Kind::SCR_FIRE;
    for (is, verb, aim) in [
        (&wand as &(dyn Fn(&Item) -> bool + Send + Sync), 'z', "."),
        (&scroll, 'r', ""),
    ] {
        let letter = match g.state.pack.find(is).and_then(|i| i.letter) {
            Some(l) => Some(l),
            None => take_out(g, is, 1).await?,
        };
        if let Some(l) = letter {
            return g.keys(format!("{verb}{l}{aim}")).await.map(|()| true);
        }
    }
    Ok(false)
}

/// The way to the worst of what may be fought beside the hero.
pub fn beside(s: &State) -> Option<Dir> {
    let at = s.hero.at;
    if s.view.engulfed {
        return Some(Dir::J);
    }
    let sword = s.disarmed();
    let foe = s
        .foes_in(1)
        .filter(|m| !s.spare(m))
        // A thief goes first: a nymph beside a kobold took Excalibur while he was struck.
        .max_by_key(|m| {
            (
                m.steals() || s.took(m).is_some(),
                Some(m.at) == sword,
                m.species.map_or(0, |k| k.info().hit),
            )
        })?;
    at.toward(foe.at)
}

/// Clears a head that spins.
pub async fn clear_head(g: &mut Game) -> Result<(), Halt> {
    clear(g, Conditions::ASTRAY).await
}

/// Ends any of these conditions, by the unicorn horn or by waiting.
pub async fn clear(g: &mut Game, what: Conditions) -> Result<(), Halt> {
    for _ in 0..12 {
        if !g.state.hero.is(what) {
            break;
        }
        match g.state.horn() {
            Some(l) => g.keys(format!("a{l}")).await?,
            None => {
                rest(g, 10, 1).await?;
            }
        }
    }
    Ok(())
}

/// Drinks, or prays where a prayer is heard. With neither the leg stops: fighting on is no plan.
pub async fn heal(g: &mut Game) -> Result<(), Halt> {
    if g.state.prays() {
        return g.keys(r"#pray\ry").await;
    }
    // A Monk drank three weak potions among Master Kaen's xorns, for 20 HP each, with 11 of full healing in the bag. Each time
    // the bag is opened costs a turn too.
    // On the Plane of Water what is not in its sack is soon water.
    let full_out = if g.state.at_special("water") { 1 } else { 4 };
    let full = |i: &Item| i.kind == Kind::POT_FULL_HEALING && !i.cursed();
    let letter = match g.state.pack.find(full).and_then(|i| i.letter) {
        Some(l) => Some(l),
        // Under too much to open the bag, what is at hand is left.
        None => match take_out(g, full, full_out).await {
            Err(Halt::Stopped(_)) => None,
            out => out?,
        },
    };
    let weak = |k: &Kind| {
        g.state
            .pack
            .find(|i| i.kind == *k && !i.cursed())
            .and_then(|i| i.letter)
    };
    let letter = letter.or_else(|| DRINKS.iter().find_map(weak));
    if let Some(l) = letter {
        return drink_letter(g, l).await;
    }
    // With nothing to drink, it leaves through the floor.
    let wand = g
        .state
        .pack
        .find(|i| i.kind == Kind::WAN_DIGGING && i.spe > 0)
        .and_then(|i| i.letter);
    let wand = wand.filter(|_| g.state.in_branch(Branch::Doom) && !g.state.pack.relics().amulet);
    g.keys(format!("z{}>", wand.ok_or(Stop::Hurt)?)).await
}

/// Drinks the potion at a letter, past the fountain, the sink or the water round it that the game asks of first.
pub async fn drink_letter(g: &mut Game, letter: char) -> Result<(), Halt> {
    let source = g.state.over_source();
    g.keys(if source {
        format!("qn{letter}")
    } else {
        format!("q{letter}")
    })
    .await?;
    // Copies died of it on the Plane of Water, a potion in hand.
    // To it the letter n is a no.
    for (asks, keys) in [
        ("Drink the water around you", format!("n{letter}")),
        ("want to drink", letter.to_string()),
    ] {
        if g.state.view.prompt.as_deref().is_some_and(|p| p.contains(asks)) {
            g.answer(asks, keys).await?;
        }
    }
    Ok(())
}

/// Eats one lasting meal, or prays for one. Says whether it was fed.
pub async fn eat(g: &mut Game) -> Result<bool, Halt> {
    let weak = g.state.hero.hunger >= Hunger::Weak;
    // One taken off a stack in the bag is a new thing, so it is known by what it is.
    let letter = match g.state.pack.meal(weak).map(|i| (i.letter, i.kind, i.bless)) {
        Some((None, kind, bless)) => take_out(g, |i| i.is(kind, bless), 1).await?,
        Some((l, ..)) => l,
        None => None,
    };
    let Some(l) = letter else {
        // A god that hears a hero weak with hunger feeds it.
        // One that finds its gear asks in copies first.
        let asks = g.copy || !g.state.ruleset.finds_gear;
        let fed = weak && asks && prayer_heard(&g.state);
        if fed {
            g.keys(r"#pray\ry").await?;
        }
        return Ok(fed);
    };
    // So asked it passes over what lies here. It put a question of each corpse in a heap, more than were answered, and a hero
    // began its meal 1,115 times on one.
    g.keys("me").await?;
    g.answer("What do you want to eat", l).await?;
    Ok(true)
}

/// Drinks potions of gain level that are not cursed, from the pack or else the bag, till the hero is of level `xl` or none is
/// left.
pub async fn drink_to(g: &mut Game, xl: u8) -> Result<(), Halt> {
    let gain = |i: &Item| i.kind == Kind::POT_GAIN_LEVEL && !i.cursed();
    while g.state.hero.xl < xl {
        let letter = match g.state.pack.find(gain).and_then(|i| i.letter) {
            Some(l) => Some(l),
            None => take_out(g, gain, 1).await?,
        };
        let Some(l) = letter else { break };
        drink_letter(g, l).await?;
    }
    Ok(())
}

impl State {
    /// The letter of a thing in the pack that no rule asks for, an empty wand first.
    pub fn useless(&self) -> Option<char> {
        let idle = |i: &&Item| i.worn == Worn::default() && !i.smoky() && !guard::kept(self, i);
        let idle = self.pack.items.iter().filter(idle);
        let empty = |i: &Item| i.kind.class() == Class::Wand && i.spe <= 0;
        idle.min_by_key(|i| !empty(i))?.letter
    }
}

/// Takes `count` of the first item in the bag that `is` out of it. Answers the letter it came to, none when the bag has none.
pub async fn take_out(g: &mut Game, is: impl Fn(&Item) -> bool, count: u32) -> Result<Option<char>, Halt> {
    let pack = &g.state.pack;
    let held = |b: &Item| {
        let item = b.contents.iter().find(|i| is(i))?.clone();
        let mixed = b.contents.iter().any(|i| i.kind.class() != item.kind.class());
        Some((b.letter?, item, mixed))
    };
    // A body with no hands opens none: an elemental over the Plane of Air asked for the scrolls that lift a curse again and again, and never went on.
    let able = pack.free_hand() && g.state.hero.form.is_none_or(Form::hands);
    let Some((bag, item, mixed)) = pack.items.iter().find_map(held).filter(|_| able) else {
        return Ok(None);
    };
    // So laden the game lets nothing be applied, and takes the keys for commands of its own.
    if g.state.hero.load >= Load::Overtaxed {
        return Err(Stop::Stuck("a bag under a load too heavy to open it".to_owned()).into());
    }
    // Nothing comes out of it either while each of the pack's 52 letters is taken.
    const LETTERS: usize = 52;
    if g.state.pack.items.len() >= LETTERS
        && let Some(l) = g.state.useless()
    {
        g.keys(format!("d{l}")).await?;
    }
    // Two Escapes first, for a question the game left open: a quantum mechanic's teleport asks
    // where to with teleport control on, and once the bag's menu never opened. o: take out, a: of all kinds, which the
    // game asks only where there is more than one.
    let kinds = if mixed { r"a\r" } else { "" };
    g.keys(format!(r"\e\ea{bag}o{kinds}")).await?;
    // The open bag shows a thing the hero had not seen: "a ring" was then "an ivory ring", and was not found by its old name.
    let find = |s: &State| {
        let name = &s.pack.all().find(|i| i.id == item.id)?.name;
        s.view.listed(name)
    };
    if !mixed && find(&g.state).is_none() && !g.state.view.menu().is_empty() {
        g.keys(r"a\r").await?;
    }
    let mut listed = find(&g.state);
    // A full bag's list has pages.
    for _ in 0..4 {
        if listed.is_some() || g.state.view.menu().is_empty() {
            break;
        }
        g.keys(">").await?;
        listed = find(&g.state);
    }
    let Some(key) = listed else {
        g.keys(r"\e\e\e").await?;
        // Now she knows that her hands are cursed to what they hold.
        if !g.state.pack.free_hand() {
            return Ok(None);
        }
        return Err(Stop::Stuck(format!("taking {} out of the bag", item.name)).into());
    };
    let n = if count < item.count {
        count.to_string()
    } else {
        String::new()
    };
    let held = |s: &State| {
        s.pack
            .items
            .iter()
            .filter(|i| is(i))
            .map(|i| (i.letter, i.count))
            .collect::<Vec<_>>()
    };
    let before = held(&g.state);
    g.keys(format!(r"{n}{key}\r")).await?;
    const TROUBLE: &str = " removing ";
    // "You have much trouble removing 4 potions of full healing. Continue?" One so laden left it open, and took the bag out again for each
    // potion till she was dead, with 30 of them in it.
    if g.state.view.prompt.as_deref().is_some_and(|p| p.contains(TROUBLE)) {
        g.answer(TROUBLE, "y").await?;
    }
    Ok(held(&g.state)
        .into_iter()
        .find(|h| !before.contains(h))
        .and_then(|(l, _)| l))
}

pub async fn put_away(g: &mut Game, letter: char) -> Result<(), Halt> {
    let pack = &g.state.pack;
    match pack.bag().and_then(|b| b.letter) {
        Some(bag) if pack.free_hand() => g.keys(format!("a{bag}s{letter}")).await,
        _ => Ok(()),
    }
}

/// Lifts the curse on what keeps the rings as they are, with a scroll wished for if none is held.
fn free_hands(g: &mut Game) -> BoxFuture<'_, Result<(), Halt>> {
    async move {
        if !g.state.pack.all().any(lifts) {
            obtain(g, Wish::stack(2, Bless::Blessed, Kind::SCR_REMOVE_CURSE)).await?;
        }
        uncurse(g).await
    }
    .boxed()
}

/// Puts a ring on, out of the bag if need be, in place of the worn one the hero needs least. Answers that one's letter.
pub async fn ring_on(g: &mut Game, kind: Kind) -> Result<Option<char>, Halt> {
    let free = !held(&g.state);
    let slipped = slip_on(g, kind).await;
    // The last wish is not for a ring she can do without.
    let worth = kind == Kind::RIN_TELEPORT_CONTROL || g.state.pack.all().any(lifts);
    match slipped {
        // A curse cast unseen shows only when the game refuses the ring. Three lines were given up there, each with four or five
        // scrolls of remove curse in the bag.
        Err(Halt::Stopped(Stop::Stuck(_))) if free && worth && held(&g.state) => slip_on(g, kind).await,
        // The other hand's was the ring of free action, which stays on beside monsters down there. A Wizard with the Book was given up
        // with five such scrolls.
        Err(Halt::Refused(_)) if worth && g.state.pack.items.iter().any(|i| i.cursed() && i.worn.has(HANDS)) => {
            free_hands(g).await?;
            slip_on(g, kind).await
        }
        done => done,
    }
}

async fn slip_on(g: &mut Game, kind: Kind) -> Result<Option<char>, Halt> {
    if g.state.pack.wearing(kind) {
        return Ok(None);
    }
    // Taking the place of a ring of levitation over a portal, it dropped a Healer into it: all six seats of a race were back at
    // his Quest with a jump half made.
    if g.state.pack.wearing(Kind::RIN_LEVITATION) {
        off_portal(g).await?;
    }
    // Under cursed gauntlets a line typed the same two commands for 240 turns.
    if held(&g.state) {
        free_hands(g).await?;
        if g.state.pack.items.iter().any(|i| i.cursed() && gloves(i)) {
            return Err(Stop::Stuck(format!("putting on {kind} under cursed gauntlets")).into());
        }
    }
    let sound = |i: &Item| i.kind == kind && (!i.cursed() || kind == Pack::STAYS);
    let letter = match g.state.pack.find(sound).and_then(|i| i.letter) {
        Some(l) => l,
        None => take_out(g, sound, 1)
            .await?
            .ok_or_else(|| Stop::Lacks(kind.to_string()))?,
    };
    let on = |hand: Worn| g.state.pack.find(|i| i.worn.has(hand));
    let mut off = None;
    // Beside a cursed weapon only the ring of the other hand makes room: a left-handed Valkyrie with one there was refused hers of polymorph
    // control for ever.
    let hand = g.state.pack.ring_hand();
    let worn = match (hand, on(Worn::LEFT_RING), on(Worn::RIGHT_RING)) {
        (Some(hand), ..) => on(hand).map(|i| vec![i]),
        (None, Some(a), Some(b)) => Some(vec![a, b]),
        _ => None,
    };
    if let Some(mut worn) = worn {
        // Ixoth had made himself invisible, and a Knight that took off what showed him fought "it" for 900 turns.
        let hunts = g.state.in_branch(Branch::Quest) && g.state.killed(g.state.hero.role.info().nemesis).is_none();
        let fasts = g.state.fasts().map(|w| w.wish.kind);
        let worth = |i: &Item| match i.kind {
            k if fasts == Some(k) => 3,
            Kind::RIN_SEE_INVISIBLE | Kind::RIN_LEVITATION if hunts => 2,
            Kind::RIN_FREE_ACTION | Kind::RIN_LEVITATION => 1,
            // Alone, without the one that says into what, it kills.
            Kind::RIN_POLYMORPH => -1,
            _ => 0,
        };
        worn.retain(|i| !i.cursed());
        // Over water the guard lets no ring of levitation off.
        let held_up = drowns(g.state.underfoot());
        worn.sort_by_key(|i| (held_up && i.kind == Kind::RIN_LEVITATION, worth(i)));
        for l in worn.into_iter().filter_map(|i| i.letter).collect::<Vec<_>>() {
            g.keys(g.state.pack.takes_off(l)).await?;
            if g.state.pack.letter(l).is_none_or(|i| !i.on()) {
                off = Some(l);
                break;
            }
        }
        if off.is_none() {
            return Err(Stop::Stuck(format!("taking a ring off for {kind}")).into());
        }
    }
    // With both hands free the game asks which. Another body has a foreclaw where a hero has a ring-finger.
    const WHICH: &str = "Right or Left?";
    g.keys(format!("P{letter}")).await?;
    if g.state.view.prompt.as_deref().is_some_and(|p| p.contains(WHICH)) {
        let hand = if hand == Some(Worn::LEFT_RING) { "l" } else { "r" };
        g.answer(WHICH, hand).await?;
    }
    if g.state.pack.wearing(kind) {
        Ok(off)
    } else {
        Err(Stop::Stuck(format!("putting on {kind}")).into())
    }
}

/// Puts in the bag what no leg goes on without and the open pack loses: an exploding sphere turns rings to dust, and a flame
/// burns scrolls and lights the candles, which burn out.
async fn stow(g: &mut Game) -> Result<(), Halt> {
    const FRAIL: [Kind; 4] = [
        Kind::RIN_TELEPORT_CONTROL,
        Kind::SCR_TELEPORTATION,
        Kind::WAX_CANDLE,
        Kind::TALLOW_CANDLE,
    ];
    let frail = |i: &&Item| FRAIL.contains(&i.kind) && !i.on();
    let letters: Vec<char> = g
        .state
        .pack
        .items
        .iter()
        .filter(frail)
        .filter_map(|i| i.letter)
        .collect();
    for l in letters {
        put_away(g, l).await?;
    }
    Ok(())
}

/// Gambles a few times where the hero stands for something a leg cannot do without. On the first levels the stock-up's own rules
/// say what is wished for.
pub async fn obtain(g: &mut Game, wish: Wish) -> Result<(), Halt> {
    let had = g.state.pack.count_of(wish.kind, wish.bless);
    for _ in 0..6 {
        if g.state.phase() == Phase::Stock || g.copy {
            break;
        }
        if let Some(Buy::Here(from)) = g.state.buy() {
            gamble(g, from, wish, |_, _| true).await?;
        } else if let Some(from) = g.state.last_smoky() {
            round(g, from, wish).await?;
        } else {
            break;
        }
        if g.state.pack.count_of(wish.kind, wish.bless) > had {
            break;
        }
    }
    Ok(())
}

/// Puts a ring on, whatever it takes the place of.
pub async fn put_on(g: &mut Game, kind: Kind) -> Result<(), Halt> {
    ring_on(g, kind).await.map(|_| ())
}

/// Puts on what shows the invisible, and says whether it is on. That the ring does not go on, as one that was cursed, is no reason
/// to stop.
pub async fn see(g: &mut Game) -> Result<bool, Halt> {
    if !g.state.pack.ring(Kind::RIN_SEE_INVISIBLE) {
        return Ok(false);
    }
    match put_on(g, Kind::RIN_SEE_INVISIBLE).await {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => Ok(false),
        on => on.map(|()| true),
    }
}

/// Leaves for the level at a depth by a cursed scroll of teleportation, teleport control on. Down in Gehennom it lands where a
/// copy that waited some other turns landed best.
pub async fn jump(g: &mut Game, depth: i16) -> Result<(), Halt> {
    // A jump out of the Mines goes no deeper than their last level.
    if g.state.in_branch(Branch::Mines) {
        back(g).await?;
    }
    let cursed = |i: &Item| i.is(Kind::SCR_TELEPORTATION, Bless::Cursed);
    // With no wish to have scrolls by, it walks.
    let unled = g.state.found.unled == Some(g.state.hero.place);
    if g.state.ruleset.finds_gear && (unled || !(g.state.pack.all().any(cursed) && g.state.steers())) {
        return walk_to(g, depth).await;
    }
    if g.state.in_gehennom() && !g.state.pack.all().any(cursed) {
        obtain(g, Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION)).await?;
        if !g.state.pack.all().any(cursed) {
            return walk_to(g, depth).await;
        }
    }
    if g.state.in_gehennom() && !g.state.steers() {
        obtain(g, CONTROL).await?;
        if !g.state.steers() {
            return walk_to(g, depth).await;
        }
    }
    if !g.state.in_gehennom() || depth <= g.state.depth() || g.copy {
        return leap(g, depth).await;
    }
    // No copy wishes.
    if held(&g.state) && !g.state.has(Prop::TeleportControl) {
        free_hands(g).await?;
    }
    fit_down(g).await?;
    // No copy goes first to a level that nobody has seen. What one did up to there left the game at the question of the level, which the next
    // keys answered with nothing: heroes read 13 scrolls so in the Valley, one after another.
    if g.state.ruleset.finds_gear {
        let (from, had) = (g.state.hero.place, g.state.pack.sum(cursed));
        let went = leap(g, depth).await;
        let vain = g.state.hero.place == from && g.state.pack.sum(cursed) < had;
        g.state.found.unled = vain.then_some(from);
        return went;
    }
    const LANDINGS: usize = 6;
    let calm = |t: &Tried<()>| -10 * t.state.foes_in(4).count() as i64;
    g.rehearse((LANDINGS, LANDINGS), "jump", 0, calm, move |_, c| {
        Box::pin(leap(c, depth))
    })
    .await
    .map(|_| ())
}

/// Sees that the hero, and so each of its copies, which make no wish, can jump where it wants to. Says whether it can.
pub async fn steerable(g: &mut Game) -> Result<bool, Halt> {
    let cursed = |i: &Item| i.is(Kind::SCR_TELEPORTATION, Bless::Cursed);
    if !g.state.pack.all().any(cursed) {
        obtain(g, Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION)).await?;
    }
    if !g.state.steers() {
        obtain(g, CONTROL).await?;
    }
    if held(&g.state) && !g.state.has(Prop::TeleportControl) {
        free_hands(g).await?;
    }
    Ok(g.state.pack.all().any(cursed) && g.state.steers())
}

/// Finds what lies on one of some `levels` of a branch that nobody stood on yet, till it is `known`. A copy jumps to each, and
/// the game itself stays where it is and spends nothing. With no room for copies it jumps from one to the next.
pub async fn seek(
    g: &mut Game,
    branch: Branch,
    levels: RangeInclusive<u8>,
    what: &str,
    known: fn(&Dungeon) -> bool,
) -> Result<(), Halt> {
    while !known(&g.state.dungeon) {
        let left = g.state.dungeon.unmet(branch, levels.clone());
        let next = *left.first().ok_or_else(|| Stop::NoWay(what.to_owned()))?;
        steerable(g).await?;
        let depths: Vec<i16> = left.iter().map(|p| g.state.dungeon.depth(*p)).collect();
        let next = g.state.dungeon.depth(next);
        let set = g.copies(depths.len(), "a look", move |i, c| {
            let depth = depths[i];
            Box::pin(async move {
                c.copy = true;
                leap(c, depth).await
            })
        });
        let mut set = set.hurried();
        let mut news = false;
        while let Some(t) = set.next().await {
            news |= Arc::make_mut(&mut g.state.dungeon).hear(&t.state.dungeon);
            if known(&g.state.dungeon) {
                return Ok(());
            }
        }
        if !news {
            jump(g, next).await?;
        }
    }
    Ok(())
}

/// Goes to a level of Gehennom with no scroll left to jump by: down through holes it digs, else by the stairs. One line walked
/// 900 turns through a maze to its stairs, and was all but dead at them.
pub async fn walk_to(g: &mut Game, to: i16) -> Result<(), Halt> {
    let last = |s: &State| s.dungeon.vibrating() == Some(s.hero.place);
    let treks = g.state.in_branch(Branch::Gehennom) || g.state.in_branch(Branch::Doom) && to > g.state.depth();
    if g.state.ruleset.finds_gear && treks && !g.copy {
        return Box::pin(trek::to(g, to)).await;
    }
    while g.state.depth() != to {
        // No way leads on from the vibrating square before the invocation.
        if to > g.state.depth() && last(&g.state) {
            break;
        }
        let up = to < g.state.depth();
        let soft = g.state.level().is_some_and(|l| l.digs_down());
        if !up && soft && g.state.pack.all().any(|i| g.state.digs_with(i)) {
            land(g).await?;
            fit_down(g).await?;
            match dig(g).await {
                Err(Halt::Stopped(_)) if last(&g.state) => break,
                Err(Halt::Stopped(_)) => {}
                done => {
                    done?;
                    continue;
                }
            }
        }
        follow(g, up).await?;
    }
    Ok(())
}

/// Goes on by the stairs of this branch, up or down. NetHack draws those to another like them, and the hero comes back from there.
pub async fn follow(g: &mut Game, up: bool) -> Result<(), Halt> {
    let from = g.state.hero.place;
    let way = look::way(g, up).await?;
    take_stairs(g, way, up).await?;
    if g.state.in_branch(from.branch) {
        Ok(())
    } else {
        back(g).await
    }
}

/// Goes back out of the Mines, Sokoban or Vlad's Tower to the level that leads there.
pub async fn back(g: &mut Game) -> Result<(), Halt> {
    let branch = g.state.hero.place.branch;
    let up = branch == Branch::Mines;
    while g.state.in_branch(branch) {
        let way = move |s: &State| s.level()?.stairs.iter().find(|w| w.up == up).map(|w| w.at);
        look_about(g, "the way back", move |s| way(s).is_some()).await?;
        let way = way(&g.state).ok_or_else(|| Stop::NoWay("the way back".to_owned()))?;
        take_stairs(g, way, up).await?;
    }
    Ok(())
}

/// Notes a door that the game said is locked as the hero walked into it: it looks like any other that is shut.
pub fn tried_door(g: &mut Game, place: Place, at: Square) {
    let told = |m: &String| Said::read(m).any(|said| said == Said::DoorLocked);
    if g.state.view.messages.iter().any(told) {
        let dungeon = Arc::make_mut(&mut g.state.dungeon);
        dungeon.locked(place, at);
        // Its keeper kills whoever breaks it and has not 400 gold pieces for it: one Wizard died so in all of eight games.
        if g.state.ruleset.finds_gear && g.state.hero.turn <= g.state.found.closed + 1 {
            dungeon.firm(place, at);
        }
    }
}

/// What steers a jump.
pub const CONTROL: Wish = Wish::blessed(Kind::RIN_TELEPORT_CONTROL);

impl State {
    /// Whether it can say where a jump goes. A line that had lost the ring tried to jump in 17 games, and in each gave up.
    pub fn steers(&self) -> bool {
        self.has(Prop::TeleportControl) || self.pack.ring(Kind::RIN_TELEPORT_CONTROL)
    }
}

/// What the game calls the level at a depth: the Quest's are counted from its first there (`teleport.c` `level_tele`).
fn number(s: &State, depth: i16) -> i16 {
    if s.in_branch(Branch::Quest) {
        depth - s.dungeon.depth(Place::new(Branch::Quest, 1)) + 1
    } else {
        depth
    }
}

/// Takes the ring of teleport control off, puts on the one it took the place of, and puts away what burns.
pub async fn unsteer(g: &mut Game, wore: Option<char>) -> Result<(), Halt> {
    let control = |i: &Item| i.kind == Kind::RIN_TELEPORT_CONTROL && i.on();
    if let Some(c) = g.state.pack.find(control).and_then(|i| i.letter) {
        g.keys(format!("R{c}")).await?;
        if let Some(ring) = wore {
            g.keys(format!("P{ring}")).await?;
        }
    }
    stow(g).await
}

pub async fn leap(g: &mut Game, depth: i16) -> Result<(), Halt> {
    let from = g.state.hero.place;
    // No scroll takes a hero past a leader who has not let it in, nor out of the Quest. Stuck Rogues read four there.
    if from == Place::new(Branch::Quest, 1) && !g.state.legs.quest.admitted {
        return Err(Stop::NoWay("a jump from the Quest's first level".to_owned()).into());
    }
    // Under half its HP the hero is let go no deeper, and that comes at the question of the level, with the scroll spent. A line
    // read five so.
    if g.state.in_gehennom() && depth > g.state.depth() && g.state.hero.below(50) {
        match heal(g).await {
            Err(Halt::Stopped(_)) if !guard::hurt_down(&g.state) => {}
            done => done?,
        }
    }
    clear_head(g).await?;
    if g.state.hero.is(Conditions::ASTRAY) {
        return Err(Stop::Stuck("a jump with a head that spins".to_owned()).into());
    }
    let cursed = |i: &Item| i.is(Kind::SCR_TELEPORTATION, Bless::Cursed);
    if !g.state.pack.all().any(cursed) {
        obtain(g, Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION)).await?;
    }
    if !g.state.pack.all().any(cursed) {
        return Err(Stop::Lacks(Kind::SCR_TELEPORTATION.to_string()).into());
    }
    let mut wore = None;
    if !g.state.steers() {
        obtain(g, CONTROL).await?;
    }
    if !g.state.has(Prop::TeleportControl) {
        wore = match ring_on(g, Kind::RIN_TELEPORT_CONTROL).await {
            // Grease on her gloves holds it off too, but wears away.
            Err(Halt::Stopped(Stop::Stuck(_))) if held(&g.state) => return Err(Stop::Held.into()),
            done => done?,
        };
    }
    let scroll = match g.state.pack.find(cursed).and_then(|i| i.letter) {
        Some(l) => l,
        None => take_out(g, cursed, 1)
            .await?
            .ok_or_else(|| Stop::Lacks(Kind::SCR_TELEPORTATION.to_string()))?,
    };
    g.keys(format!("r{scroll}")).await?;
    const ASKS: &str = "To what level do you want to teleport";
    if !g.state.view.prompt.as_deref().is_some_and(|p| p.contains(ASKS))
        || !g.answer(ASKS, format!(r"{}\r", number(&g.state, depth))).await?
    {
        return Err(Stop::Stuck("the jump".to_owned()).into());
    }
    unsteer(g, wore).await?;
    // Before the invocation no scroll goes deeper than the vibrating square's level.
    let here = g.state.hero.place;
    if from.branch == Branch::Gehennom && here.branch == from.branch && g.state.depth() < depth && !g.state.invoked() {
        Arc::make_mut(&mut g.state.dungeon).deepest(here);
    }
    // And none goes past the Quest's last level.
    if from.branch == Branch::Quest && here.branch == from.branch && g.state.depth() < depth {
        let goal = format!("{}-goal", g.state.hero.role.code());
        Arc::make_mut(&mut g.state.dungeon).names(here, &goal);
    }
    if here == from {
        Err(Stop::Stuck("the jump".to_owned()).into())
    } else {
        Ok(())
    }
}

/// Picks up what lies underfoot under any of `names`, each of another thing, and nothing else where more than one thing lies.
pub async fn pick_up(g: &mut Game, names: &[&str]) -> Result<(), Halt> {
    // One thing alone is taken with no list.
    g.keys(",").await?;
    if g.state
        .view
        .messages
        .iter()
        .any(|m| m.contains("reach the bottom of the pit"))
    {
        // The drum's pits: a hero that kept its feet at the edge climbs down first.
        g.keys(">").await?;
        g.keys(",").await?;
    }
    if g.state.view.menu().is_empty() {
        return lift(g, names).await;
    }
    // The list's own search marks what it finds, on every page, and unmarks what was marked. A request holds 256 keys: the ten names of what fell off
    // a Priest that became a cockatrice were more, and the copies in which the Wizard turned to stone on her were given up for it.
    const MOST: usize = 200;
    let mut marks = String::new();
    for n in names {
        if marks.len() + n.len() > MOST && !marks.is_empty() {
            g.keys(std::mem::take(&mut marks)).await?;
        }
        marks += &format!(r":{n}\r");
    }
    g.keys(format!(r"{marks}\r")).await?;
    lift(g, names).await
}

/// Takes up a relic of the ritual whatever it weighs: the game asks where it is much. What else is too much is laid down after it.
async fn lift(g: &mut Game, names: &[&str]) -> Result<(), Halt> {
    let looks = RELICS.map(|r| r.info().look);
    if g.state.ruleset.finds_gear && names.iter().any(|n| looks.contains(n)) {
        for _ in RELICS {
            if !g.answer("Continue?", "y").await? {
                break;
            }
        }
    }
    Ok(())
}

/// The way to a square of bare floor beside the hero's own, and not beside `from`.
fn clear_of(s: &State, from: Square) -> Option<Dir> {
    let held = [s.spared(), s.boulders()].concat();
    let free = |(_, q): &(Dir, Square)| s.bare(*q) && !q.beside(from) && !held.contains(q);
    s.hero.at.around().find(free).map(|(d, _)| d)
}

/// The way to pull out of a trap: each pull aslant loosens a bear trap, and one in five of the others.
fn aslant(s: &State) -> Option<Dir> {
    let free = |(d, q): &(Dir, Square)| d.diagonal() && s.monster_at(*q).is_none();
    s.hero.at.around().find(free).map(|(d, _)| d)
}

/// Walks to a square, afloat where only that leads there. Water and walls shut in the stairs to Vlad's Tower on one level, and
/// a hero that would either float or dig stood before them for 300 turns.
pub async fn cross(g: &mut Game, to: Square, what: &str) -> Result<(), Halt> {
    if g.state.ruleset.finds_gear && g.state.in_gehennom() && !g.copy {
        return Box::pin(trek::over(g, to)).await;
    }
    float_to(g, to).await?;
    walk(g, to, what).await
}

impl State {
    /// Whether a blow can throw it into water or lava that it sees. A white dragon threw a Barbarian into the water that was the walls of
    /// a maze, as he fought it with no copy for all his HP: his scrolls went blank.
    pub fn by_water(&self) -> bool {
        /// How far two blows throw: a crowd of dragons strikes again before the hero can move.
        const THROWN: u8 = 4;
        let near = || self.shown('}').iter().any(|q| q.dist(self.hero.at) <= THROWN);
        !self.hero.floats() && self.phase() != Phase::Stock && near()
    }
}

/// Floats beside water or lava that the hero sees and a blow can throw it into. Dragons threw a Healer into the pool by his Quest's
/// portal while it waited there, and its potions, its scrolls and half its gear were gone. Surtur and his giants threw 7 of 94
/// Valkyries into their lava, and all the invocation takes burned.
/// Fire melts ice: a ray of it dropped a Valkyrie into the water by her Quest's portal, and 13 scrolls of teleportation went blank.
pub async fn float_by_water(g: &mut Game) -> Result<(), Halt> {
    let s = &g.state;
    let ice = |l: &Level| s.hero.at.around().any(|(_, q)| l.terrain(q) == Terrain::Ice);
    let frozen = !s.hero.floats() && s.phase() != Phase::Stock && s.level().is_some_and(ice);
    if !s.pack.ring(Kind::RIN_LEVITATION) || !frozen && !s.by_water() {
        return Ok(());
    }
    off_portal(g).await?;
    match ring_on(g, Kind::RIN_LEVITATION).await {
        // A curse on it or on the gloves is no reason not to wait.
        Err(Halt::Stopped(_)) => Ok(()),
        on => on.map(|_| ()),
    }
}

/// Puts the ring of levitation on where only that leads to a square, if it has one that will go on.
pub async fn float_to(g: &mut Game, to: Square) -> Result<(), Halt> {
    let s = &g.state;
    let boulders = s.boulders();
    let tools = s.pick().is_some() || s.pack.all().any(|i| i.kind.digs());
    let leads = |floats: bool, opens: bool| {
        let way = Way {
            floats,
            digs: opens && tools,
            fells: opens && s.digger().is_some(),
            secrets: true,
            ..s.way(&boulders)
        };
        s.level().is_some_and(|l| route(l, s.hero.at, to, &way).is_some())
    };
    let ways = [(false, false), (true, false), (false, true), (true, true)];
    if !s.hero.floats()
        && s.pack.ring(Kind::RIN_LEVITATION)
        && ways
            .into_iter()
            .find(|(f, d)| leads(*f, *d))
            .is_some_and(|(floats, _)| floats)
    {
        off_portal(g).await?;
        // What a trap holds does not rise.
        for _ in 0..60 {
            let Some(dir) = aslant(&g.state).filter(|_| g.state.hero.is(Conditions::TRAPPED)) else {
                break;
            };
            g.keys(dir.key()).await?;
        }
        ring_on(g, Kind::RIN_LEVITATION).await?;
    }
    Ok(())
}

/// Lets `turns` pass on one count of the game's own, which it breaks off for what comes near: a mold that stands there or a foe
/// behind a wall ends a [`rest`] before a turn has passed, and a key for each turn took 3 s of a race.
pub async fn sit_out(g: &mut Game, turns: i64) -> Result<(), Halt> {
    let turn = g.state.hero.turn;
    g.keys(format!("{}.", turns.max(1))).await?;
    if g.state.hero.turn == turn {
        rest(g, 5, 1).await?;
    }
    Ok(())
}

/// Searches up to `count` turns, or waits one where the rules refuse a rest.
pub async fn rest(g: &mut Game, count: u8, near: u8) -> Result<(), Halt> {
    let near = Some(near);
    match g.play(Request::Rest { count, near }).await {
        Err(Halt::Refused(_)) => g.keys(WAIT).await,
        done => done,
    }
}

/// Rests until the hero has `part` hundredths of its HP, unless something keeps coming.
pub async fn mend(g: &mut Game, part: i32) -> Result<(), Halt> {
    let mut cut = 0;
    while g.state.hero.below(part) && cut < 4 {
        fight(g).await?;
        let turn = g.state.hero.turn;
        // What is near and does not come is behind a wall, and never will.
        let near = if g.state.pressed(3) { 1 } else { 3 };
        rest(g, 200, near).await?;
        cut += usize::from(g.state.hero.turn < turn + 20);
    }
    Ok(())
}

/// Makes the hero fit to go deeper: rests, and drinks when no rest is had.
pub async fn fit_down(g: &mut Game) -> Result<(), Halt> {
    mend(g, 80).await?;
    while guard::hurt_down(&g.state) {
        heal(g).await?;
    }
    Ok(())
}

/// Takes the ring of levitation off, over firm ground: a walk may have ended above lava.
pub async fn land(g: &mut Game) -> Result<(), Halt> {
    let ring = |s: &State| s.pack.find(|i| i.kind == Kind::RIN_LEVITATION && i.on())?.letter;
    let Some(l) = ring(&g.state) else { return Ok(()) };
    if drowns(g.state.underfoot())
        && !g.state.in_branch(Branch::Planes)
        && let Some(ground) = g.state.ground()
    {
        Box::pin(walk(g, ground, "firm ground")).await?;
    }
    off_portal(g).await?;
    g.keys(format!("R{l}")).await?;
    if ring(&g.state).is_none() {
        return Ok(());
    }
    // Cursed gauntlets held it on, and the hero floated above each stair it came to.
    uncurse(g).await?;
    g.keys(format!("R{l}")).await
}

/// Sheds what the route has no use for while the load is too heavy to climb with: a curse takes the bag's blessing, and all in
/// it weighs twice as much.
async fn lighten(g: &mut Game) -> Result<(), Halt> {
    // What the guard keeps for the route is carried on.
    let mut kept: Vec<u32> = Vec::new();
    for _ in 0..12 {
        if g.state.hero.load < Load::Stressed {
            break;
        }
        // In the bag it weighs a quarter.
        let stash = g.state.chore().filter(|c| matches!(c, Chore::Stash(..)));
        if let Some(keys) = stash.and_then(|c| c.keys(&g.state)) {
            g.keys(keys).await?;
            continue;
        }
        let gain = |i: &Item| i.kind == Kind::POT_GAIN_LEVEL && !i.cursed();
        let level = match g.state.pack.find(gain).and_then(|i| i.letter) {
            Some(l) => Some(l),
            None => take_out(g, gain, 1).await?,
        };
        if let Some(l) = level {
            drink_letter(g, l).await?;
            continue;
        }
        let digs = g.state.pack.all().filter(|i| i.kind.digs()).count() > 1;
        let sword = |i: &Item| i.artifact.is_some() && i.artifact != Some(Artifact::Quest);
        let useless = |i: &Item| match i.kind.class() {
            _ if sword(i) || kept.contains(&i.id) => false,
            Class::Weapon | Class::Armor | Class::Gem => !i.on() && !i.worn.has(Worn::WIELDED),
            Class::Spellbook => i.kind != Kind::SPE_BOOK_OF_THE_DEAD,
            Class::Tool => i.kind.digs() && digs && !i.worn.has(Worn::WIELDED),
            _ => false,
        };
        let loose = match g.state.pack.find(useless).and_then(|i| i.letter) {
            Some(l) => Some(l),
            None => take_out(g, useless, 1).await?,
        };
        let Some(l) = loose else {
            if spill(g).await? {
                continue;
            }
            break;
        };
        let id = g.state.pack.letter(l).map(|i| i.id);
        match g.keys(format!("d{l}")).await {
            Err(Halt::Refused(_)) => kept.extend(id),
            done => done?,
        }
    }
    Ok(())
}

/// Drops potions over what the way still to go takes. Says whether there were any. A Priest whose bag had lost its blessing stood
/// under Vlad's stairs with 59 of gain level, 19 of full healing and 10 of invisibility in it.
async fn spill(g: &mut Game) -> Result<bool, Halt> {
    const ENOUGH: [(Kind, u32); 3] = [
        (Kind::POT_INVISIBILITY, 2),
        (Kind::POT_FULL_HEALING, 9),
        (Kind::POT_GAIN_LEVEL, 48),
    ];
    // They are what one without armor lives on. An Archeologist put down 13 of her 24 on the way to Vlad, and her 40 lines from there were lost.
    const BARE: [(Kind, u32); 4] = [ENOUGH[0], ENOUGH[2], (Kind::POT_FULL_HEALING, 20), ENOUGH[1]];
    let enough = if g.state.swore(Conduct::Nudist) {
        &BARE[..]
    } else {
        &ENOUGH
    };
    for &(kind, enough) in enough {
        let over = g.state.pack.count(kind).saturating_sub(enough);
        // The game lets go of a single one of what the route takes never.
        let is = move |i: &Item| i.kind == kind && i.count > 1;
        let pack = &g.state.pack;
        let first = pack.find(is).or_else(|| pack.all().find(|i| is(i)));
        let Some(n) = first.map(|i| over.min(i.count)).filter(|n| *n > 1) else {
            continue;
        };
        let letter = match pack.find(is).and_then(|i| i.letter) {
            Some(l) => Some(l),
            None => take_out(g, is, n).await?,
        };
        if let Some(l) = letter {
            g.keys(format!("d{n}{l}")).await?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Takes the stairs or the ladder of this level at a square.
pub async fn take_stairs(g: &mut Game, at: Square, up: bool) -> Result<(), Halt> {
    let from = g.state.hero.place;
    if up {
        lighten(g).await?;
    }
    cross(g, at, "the stairs").await?;
    // Afloat, the hero goes up stairs but not down.
    if !up {
        land(g).await?;
        // On the way out of Vlad's Tower it leaves what stands about the ladder where it is.
        let leaves = g.state.ruleset.finds_gear && from.branch == Branch::Vlad;
        if !leaves || !g.state.pressed(3) && g.state.hero.below(60) {
            fit_down(g).await?;
        }
    }
    // It carries more afloat, by all that a strong back lacks of the most there is. Ixoth's curses took the blessing off a Knight's
    // bag, whose 14 things then weighed 1,034, and six games of two races stood under Vlad's stairs.
    if up && g.state.hero.load >= Load::Stressed && g.state.pack.ring(Kind::RIN_LEVITATION) {
        match put_on(g, Kind::RIN_LEVITATION).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
            on => on?,
        }
    }
    g.keys(if up { "<" } else { ">" }).await?;
    // The Valley's stairs ask it once, at the gate of Gehennom.
    if g.state
        .view
        .prompt
        .as_deref()
        .is_some_and(|p| p.contains("sure you want to enter"))
    {
        g.keys("y").await?;
    }
    // Something else had passed for them. A Wizard's map had two stairs up side by side on Dlvl 36, and she went up the one and back to the other, where
    // there are none, 173 times.
    g.state.finds_none((from, at));
    if g.state.on_level(from) {
        Err(Stop::Stuck("the stairs".to_owned()).into())
    } else {
        land(g).await
    }
}

/// Steps off the magic portal the hero stands on, once its head is clear. Put on or taken off over it, a ring of levitation takes
/// the hero through: a Healer went to and fro for 900 turns.
fn off_portal(g: &mut Game) -> BoxFuture<'_, Result<(), Halt>> {
    Box::pin(async move {
        let here = g.state.hero.at;
        if !g.state.on_portal() {
            return Ok(());
        }
        clear_head(g).await?;
        let blocked = [g.state.spared(), g.state.boulders()].concat();
        let floor = |q: &Square| {
            let level = g.state.level();
            level.is_some_and(|l| l.terrain(*q) == Terrain::Floor && l.trap(*q).is_none())
        };
        let mut off = here.around().map(|(_, q)| q);
        if let Some(off) = off.find(|q| floor(q) && !blocked.contains(q)) {
            walk(g, off, "a step off the magic portal").await?;
        }
        Ok(())
    })
}

/// Walks onto the magic portal of this level.
pub async fn take_portal(g: &mut Game) -> Result<(), Halt> {
    let from = g.state.hero.place;
    let portal = look::trap(g, TrapKind::MagicPortal, "a magic portal").await?;
    // It takes a hero that steps onto it, not one it left there. A vortex on the other side swallowed one, and let it go upon the
    // portal, back to where it came from, eleven times.
    for n in 0..12 {
        off_portal(g).await?;
        // A crowd puts who comes by it out beside it, and that square was taken for it. The real one was in sight, and a hero stepped to and
        // fro on the other till her game was given up.
        let level = g.state.level().map_or(&[][..], |l| &l.traps);
        let all: Vec<Square> = level
            .iter()
            .filter(|t| t.kind == TrapKind::MagicPortal)
            .map(|t| t.at)
            .collect();
        let portal = all.get(n / 3 % all.len().max(1)).copied().unwrap_or(portal);
        cross(g, portal, "the magic portal").await?;
        if g.state.hero.place != from {
            return Ok(());
        }
    }
    Err(Stop::Stuck("the magic portal".to_owned()).into())
}
