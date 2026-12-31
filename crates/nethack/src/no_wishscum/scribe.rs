//! What it makes for the way up out of what it has: one zap of the wand of polymorph at a pile changes each stack in it into another of its
//! class, and a stack stays a stack (`zap.c` `poly_obj`). The blank scrolls that water left it become scrolls of charging, and the water
//! that was its potions becomes potions of gain level. Cursed, each of those takes it up a level, with the Amulet too. Copies zap first
//! and read or drink one of what came of it, and the hero zaps as the copy did that has what it wants.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use super::live::shifted;
use super::{ink, jump, loot, past, shape};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Slot, Species};
use crate::dice;
use crate::geom::{Branch, Place, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::{RELICS, invoke};
use crate::look;
use crate::machine::Step;
use crate::map::route::{Reach, Way};
use crate::map::{Terrain, TrapKind};
use crate::moves::{put_on, take_out, walk};
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::push::spoils;
use crate::state::{Bless, Form, Item, State, Worn};
use crate::text::Conditions;

/// The fewest scrolls that are worth a charge.
const LEAST: u32 = 2;
/// Sets of copies in vain, after which it goes on without.
const VAIN: u8 = 3;
/// The most sheets of a cursed stack that a zap may change: a larger one always shudders, and loses some (`zap.c` `obj_shudders`).
const HEXED: u32 = 4;
/// Scrolls of its leaps laid down for one that charges. Of 76 such piles of any paper 55 came right at once, and of 50 after two in vain eight.
const LEAPS_LAID: &str = "charges for good leaps";
/// The scrolls beside those that charge which it keeps as paper for what else it lacks on its way: with so many 47 of 76 heroes did the ritual
/// within half an hour of the Quest, and 26 of 77 with fewer.
const SPARE: u32 = 5;
/// A zap makes a stack scrolls of charging 1 time in 67, and of 64 copies some 25 have dice of their own.
const SETS: usize = 8;
const COPIES: usize = 64;

/// Which scrolls or potions it lays down for a zap.
type Is = fn(&Item) -> bool;

impl Item {
    fn water(&self) -> bool {
        self.kind == Kind::POT_WATER && self.bless == Bless::Uncursed && !self.name.contains("unpaid")
    }

    /// Whether it is a scroll of no use to a hero with the wand: a zap changes it as well as a blank one. Of twenty heroes in the Valley
    /// none had more than four blank ones, and ten had such as these.
    fn old(&self) -> bool {
        const USED: [Kind; 9] = [
            Kind::SCR_BLANK_PAPER,
            Kind::SCR_CHARGING,
            Kind::SCR_TELEPORTATION,
            Kind::SCR_CONFUSE_MONSTER,
            Kind::SCR_MAGIC_MAPPING,
            Kind::SCR_REMOVE_CURSE,
            Kind::SCR_GOLD_DETECTION,
            Kind::SCR_GENOCIDE,
            Kind::SCR_TAMING,
        ];
        self.kind.class() == Class::Scroll
            && !USED.contains(&self.kind)
            && !self.cursed()
            && !self.name.contains("unpaid")
    }

    /// Whether a zap may make a scroll of it that charges: what it makes of a cursed one is cursed too.
    fn sound(&self) -> bool {
        self.old() || self.blank() && !self.cursed()
    }

    /// Whether it can do without it where the ritual hangs on the scroll that a zap makes of it.
    fn spare(&self) -> bool {
        self.kind.class() == Class::Scroll
            && ![Kind::SCR_CHARGING, Kind::SCR_REMOVE_CURSE].contains(&self.kind)
            && !self.cursed()
            && !self.name.contains("unpaid")
    }

    /// Whether it is a cursed scroll that is paper for a cursed one of teleportation.
    fn hexed(&self) -> bool {
        let other = self.kind.class() == Class::Scroll && self.kind != Kind::SCR_TELEPORTATION;
        other && self.cursed() && !self.name.contains("unpaid")
    }

    fn spoiled(&self) -> bool {
        self.blank() && self.cursed()
    }

    fn charges(&self) -> bool {
        self.kind == Kind::SCR_CHARGING && !self.cursed()
    }

    fn map(&self) -> bool {
        self.kind == Kind::SCR_MAGIC_MAPPING && !self.cursed()
    }

    fn lifts(&self) -> bool {
        self.kind == Kind::POT_GAIN_LEVEL && !self.cursed()
    }
}

impl State {
    /// Whether nothing keeps it from its papers and its potions.
    fn brews(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let sees = !self.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        // One foe strikes it for the four turns that a pile takes. A Caveman with a xorn at him wrote away the paper for it.
        let calm = !self.pressed(1) || self.foes_in(1).count() < 2 && !self.hero.below(60);
        // A mind flayer at the Castle and vampires in the mazes kept 20 sheets each, as what flies was taken for out of reach of the floor.
        shown && sees && calm && self.hero.reaches_floor() && self.hero.form.is_none_or(Form::hands)
    }
}

impl State {
    /// The scrolls of charging that charge. Five cursed ones, off cursed paper, kept a Samurai from making others, and his rules asked for one
    /// of them for a minute.
    pub fn fills(&self) -> u32 {
        self.pack.sum(|i| i.kind == Kind::SCR_CHARGING && !i.cursed())
    }

    /// How many scrolls of charging it has lost since `from`, past the Castle's wand: burnt, cursed, stolen or left behind. Each is eight bodies.
    /// What it read fills a wand, and what turned blank one zap makes anew.
    pub fn forfeits(&self, from: &State) -> i64 {
        let bodies = |s: &State| i64::from(s.pack.charges(Kind::WAN_POLYMORPH) + 8 * s.fills());
        let washed = i64::from(self.blanks()) - i64::from(from.blanks());
        if !from.reached.contains(&Goal::Wand) {
            return 0;
        }
        ((bodies(from) - bodies(self)).max(0) / 8 - washed.max(0)).max(0)
    }

    /// The scrolls of teleportation that it has for its leaps, from the Castle's wand to the ritual. In 103 games copies read or lost two of them a
    /// hero in fights, water and fire, and a scroll of charging, eight bodies, was laid under a zap for the next.
    pub fn leaps_left(&self) -> u32 {
        if self.invoked() || !self.reached.contains(&Goal::Wand) {
            return 0;
        }
        self.pack.sum(|i| i.kind == Kind::SCR_TELEPORTATION)
    }

    /// How many of those it has lost since `from`.
    pub fn leaps_lost(&self, from: &State) -> i64 {
        if self.invoked() {
            return 0;
        }
        i64::from(from.leaps_left().saturating_sub(self.leaps_left()))
    }

    /// How many of the scrolls that its leaps, its bodies and its relics hang on water has blanked since `from`. What it read leaves no blank one.
    pub fn soaked(&self, from: &State) -> u32 {
        const DEAR: [Kind; 5] = [
            Kind::SCR_TELEPORTATION,
            Kind::SCR_CONFUSE_MONSTER,
            Kind::SCR_CHARGING,
            Kind::SCR_GENOCIDE,
            Kind::SCR_REMOVE_CURSE,
        ];
        let dear = |s: &State| s.pack.sum(|i| DEAR.contains(&i.kind));
        let blank = |s: &State| s.pack.sum(Item::blank);
        let gone = dear(from).saturating_sub(dear(self));
        gone.min(blank(self).saturating_sub(blank(from)))
    }

    /// What its zaps in vain were made with: its scrolls, and its wands for that.
    fn stake(&self) -> (u32, u32) {
        let scroll = |i: &Item| i.kind.class() == Class::Scroll;
        (self.pack.sum(scroll), self.pack.count(Kind::WAN_POLYMORPH))
    }

    /// Whether it is out of Gehennom with the Amulet and has the bodies in hand that the Planes take: a scroll that charges, or three charges. The ring is
    /// none of them. Of 22 heroes that came to Earth with a scroll or a charge 17 got over the Plane of Air within the time of their game, and of 50 with
    /// none 21. A Samurai with six charges laid paper down on Dlvl 8 for 67 seconds, but in 21 games in which nothing forbade it 15 piles became such
    /// scrolls up here, for 2 seconds a game.
    pub fn bodied_for_planes(&self) -> bool {
        const BODIES: u32 = 3;
        let above = self.pack.relics().amulet && !self.in_gehennom();
        above && (self.fills() > 0 || self.pack.charges(Kind::WAN_POLYMORPH) >= BODIES)
    }

    /// Whether it is on another level than that of its last zaps in vain, and with other paper. With other paper such a zap brought a scroll that
    /// charges in 20 of 47 sets of copies, with the same in 16 of 123, a minute for each: a Monk made 36 sets, three on each level.
    fn afresh(&self) -> bool {
        self.found.laid != Some(self.hero.place) && self.found.stale.stake != Some(self.stake())
    }

    /// The scrolls that a zap may make something better of.
    pub fn pile(&self) -> u32 {
        self.pack.sum(Item::sound)
    }

    /// Its old sheets by stacks. Blank ones are one, whatever letters they are under: they merge as it lays them down.
    fn stacks(&self) -> Vec<u32> {
        let old = self
            .pack
            .items
            .iter()
            .filter(|i| i.sound() && !i.blank())
            .map(|i| i.count);
        let clean = self
            .pack
            .items
            .iter()
            .filter(|i| i.sound() && i.blank())
            .map(|i| i.count)
            .sum();
        old.chain([clean]).filter(|n| *n > 0).collect()
    }

    /// The next scroll that it makes several of by one zap at one stack, as a stack stays a stack, of how many sheets, and how many it wants for all such.
    /// First what takes it up to the Quest or down again, where its paper is all of one stack: no zap makes two kinds of that ([`haul`]). Then four of
    /// teleportation for the way down from the Castle: of 50 heroes that took the Book the 11 with two of them or more all came to the Amulet, and 18 of the
    /// 39 with fewer, and most went into the Valley with one.
    fn batch(&self) -> Option<(Kind, u32, u32)> {
        /// Of more than four one stack in four breaks under a zap, not one in eight.
        const MOST: u32 = 4;
        const FLOCK: u32 = 3;
        let zaps = self.pack.charges(Kind::WAN_POLYMORPH) > 1 || self.shifter().is_some() && self.fills() > 0;
        let stacks = self.stacks();
        let n = stacks.iter().copied().max().unwrap_or(0).min(MOST);
        // A Samurai with a xorn at him laid them down in 298 copies that died of it.
        if !zaps || n < LEAST || self.pressed(2) || self.found.flown.max(self.found.brewed) >= VAIN {
            return None;
        }
        let lacks = self.lacks_way();
        if let Some(kind) = PAIR.iter().rev().find(|k| stacks.len() == 1 && lacks.contains(k)) {
            return Some((*kind, n, if *kind == Kind::SCR_TELEPORTATION { 2 * n } else { n }));
        }
        // The way up to the Quest, out of it and down again takes three.
        let need = if self.lacks_bell() { 5 } else { 3 };
        let short = self.sets_out() && n >= FLOCK && self.pack.count(Kind::SCR_TELEPORTATION) < need;
        short.then_some((Kind::SCR_TELEPORTATION, n, n))
    }

    /// What it has more of than all its leaps take, of the two scrolls for them, and how many. The one zap for its way makes the same scroll of many
    /// sheets, and nothing counted those as paper any more: a Ranger went to the Valley with eleven that confuse, an empty wand and no scroll for it.
    fn surplus(&self) -> Option<(Is, u32)> {
        // Two leaps are little worth to one that has no body left for what comes after.
        let leaps = if self.fills() == 0 { 2 } else { 4 };
        // The way up to the Quest, out of it and down again takes three more.
        let trip = if self.lacks_bell() { 3 } else { 0 };
        let daze: Is = |i| i.kind == Kind::SCR_CONFUSE_MONSTER && i.spare();
        let leap: Is = |i| i.kind == Kind::SCR_TELEPORTATION && i.spare();
        let more = |(is, leaps): (Is, u32)| (is, self.pack.sum(is).saturating_sub(leaps));
        [(daze, leaps), (leap, leaps + trip)]
            .map(more)
            .into_iter()
            .max_by_key(|(_, n)| *n)
            .filter(|(_, n)| *n >= LEAST)
    }

    /// The sheets it keeps till it has the Book and no relic of it is cursed: the Wizard had cursed those of 18 heroes in 24, and a zap makes
    /// what frees them out of paper. One that has no other body left before Vlad does not come so far, and uses them.
    fn reserve(&self) -> u32 {
        const SHEETS: u32 = 2;
        let candelabrum = self.pack.relics().candelabrum;
        let poor = !candelabrum && self.pack.charges(Kind::WAN_POLYMORPH) < 2 && self.fills() == 0;
        if poor || self.booked() { 0 } else { SHEETS }
    }

    /// Whether it has the Book and no relic of it is cursed. What it needs from there on is charges: one swallows the high priest, and the
    /// Planes take four.
    fn booked(&self) -> bool {
        self.invoked() || self.pack.relics().book && !self.hexed()
    }

    /// What it gives for a scroll of genocide, and how many: old and blank ones, or one of three that charge, which are paper to a zap as well.
    /// Else it takes one of the reserve: one relic takes one sheet, and the minotaurs end more heroes than two cursed ones do.
    fn sheets(&self) -> Option<(Is, u32)> {
        const MANY: u32 = 3;
        // Till the ritual the last one is for a relic's curse: a map is paper for that too, and one that charges beside another.
        let bare = self.fills() < 2 && self.pack.sum(Item::map) == 0 && !self.frees();
        let last = u32::from(self.pack.relics().book && !self.invoked() && bare);
        match self.pile().saturating_sub(self.reserve().max(last)) {
            0 if self.fills() >= MANY => Some((Item::charges, 1)),
            0 if self.pile() > 1 => Some((Item::sound, 1)),
            // Copies make maps of their own, while there is paper. From the Book on there is none, and it keeps the one it has ([`atlas`]).
            0 if self.pack.sum(Item::map) > 0 && !self.pack.relics().book => Some((Item::map, 1)),
            0 => None,
            n => Some((Item::sound, n.min(LEAST))),
        }
    }

    /// Whether it stands on the stairs to the Sanctum. What lies there may change too: the relics do not (`zap.c` `obj_resists`).
    fn on_steps(&self) -> bool {
        let at = self.hero.at;
        let down = self.level().and_then(|l| l.way(false)).is_some_and(|w| w.at == at);
        self.invoked() && down
    }

    /// The nearest bare floor to lay a pile on: what else lies there would change too.
    fn spread(&self) -> Option<Square> {
        const FAR: u32 = 30;
        let at = self.hero.at;
        let free = |q: Square| {
            let clear = !self.found.things.contains_key(&(q.cell() as u16)) && self.monster_at(q).is_none();
            self.bare(q) && clear && !self.boulders().contains(&q)
        };
        // A zap down makes other words of what copies wrote there in the dust, and two times in five they are cut or burned into the floor for good
        // (`zap.c` `zap_updown`). No hand writes over those, and 63 of 64 copies walked off their next pile.
        let marred = self.found.scorched == Some((self.hero.place, at));
        if free(at) && !marred {
            return Some(at);
        }
        let level = self.level()?;
        let reach = Reach::new(level, at, &self.way(&[]));
        let floor = level.squares(Terrain::Floor).filter(|q| *q != at && free(*q));
        let near = floor.filter_map(|q| Some((reach.cost(q)?, q))).min();
        let near = near.filter(|(cost, _)| *cost < FAR).map(|(_, q)| q);
        near.or(free(at).then_some(at))
    }

    /// Marks the floor that it zapped a pile on, which the next one keeps away from.
    pub(super) fn mars(&mut self) {
        self.found.scorched = Some((self.hero.place, self.hero.at));
    }

    /// The marker, once its ink does for no scroll of charging. Ink fills it once in its life, to 50 or more however little it had
    /// (`read.c` `recharge`), and that writes about four such scrolls for the one it takes.
    pub fn dried(&self) -> Option<char> {
        let dry = self.found.dry.is_some_and(|dry| dry <= ink::costs(Kind::SCR_CHARGING));
        let pen = self.pack.find(|i| i.kind == Kind::MAGIC_MARKER);
        pen.filter(|_| dry && !self.found.inked).and_then(|i| i.letter)
    }

    /// Whether ink and paper are left to end the minotaurs with. That takes as much as a leap does, and one that leaps over the first eight
    /// levels of Gehennom meets few of them before. The last two papers are for a charge and a map: a Rogue in the Valley wrote the minotaurs
    /// away, and had one body left.
    pub fn spares_ink(&self) -> bool {
        let place = self.hero.place;
        let leapt = place.branch == Branch::Gehennom && place.level >= 8;
        let thin = self.blanks() < 3 && self.fills() == 0 && self.pack.charges(Kind::WAN_POLYMORPH) < 3;
        let held = self.pack.holds(Kind::SCR_GENOCIDE);
        held || (leapt || !self.has_say()) && (self.pack.relics().candelabrum || !thin)
    }

    /// Whether it may have cursed relics to free before the ritual.
    pub fn hexed(&self) -> bool {
        self.pack.relics().book && !self.invoked() && (self.hero.cursed_turn > self.found.proved || self.jinxed())
    }

    /// Whether it has a scroll of remove curse for something else than the relics known to be cursed, without which there is no ritual. On the level of
    /// the vibrating square a Monk made one six times for his Bell, and read each confused for the curse that a potion of gain level needs: the
    /// ritual was at 304 s, and at 16 s for another from the same save. The last one stays till then with no relic cursed yet: the Wizard and the liches on
    /// the way there curse them.
    pub fn spares_cure(&self) -> bool {
        let scrolls = self.pack.sum(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed());
        scrolls > if self.invoked() { 0 } else { self.cursed_relics().max(1) }
    }

    /// How many relics are known to be cursed. A scroll of remove curse that is not blessed frees one, taken in hand.
    pub fn cursed_relics(&self) -> u32 {
        let bound = |i: &&Item| i.cursed() && RELICS.contains(&i.kind);
        self.pack.all().filter(bound).count() as u32
    }

    /// What a copy has to make to read for the vibrating square, how many scrolls of the two, and the stacks it may lay down for them. None where
    /// there are fewer of those than it lacks, as one stack becomes one kind.
    pub fn lays_for_square(&self) -> Option<(usize, Vec<char>)> {
        /// A turn each.
        const LAID: usize = 3;
        let holds = |kind| self.pack.items.iter().any(|i| i.kind == kind && !i.cursed());
        let dazed = self.hero.is(Conditions::CONFUSED) || holds(DAZE) || holds(Kind::POT_CONFUSION);
        let lacks = usize::from(!holds(TRAPS)) + usize::from(!dazed);
        // What it reads is no paper, and what a zap makes of a cursed one is cursed.
        let paper = |i: &&Item| {
            let scroll = i.kind.class() == Class::Scroll && !i.name.contains("unpaid");
            scroll && !i.cursed() && ![TRAPS, DAZE].contains(&i.kind)
        };
        let stacks = self.pack.items.iter().filter(paper);
        let stacks: Vec<char> = stacks.filter_map(|i| i.letter).take(LAID).collect();
        (lacks <= stacks.len()).then_some((lacks, stacks))
    }

    /// Whether a relic is known to be cursed.
    pub fn jinxed(&self) -> bool {
        self.pack.all().any(|i| i.cursed() && RELICS.contains(&i.kind))
    }

    /// Whether it has what frees a relic: the scroll, or holy water to dip that into. A Wizard's own scroll was cursed as well.
    pub fn frees(&self) -> bool {
        let holy = self.pack.holy().is_some();
        holy || self.pack.sum(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed()) > 0
    }

    /// How many cursed things it can free one by one with what it holds in the open pack.
    fn cures(&self) -> u32 {
        let cure = |i: &&Item| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed() || i.is(Kind::POT_WATER, Bless::Blessed);
        self.pack.items.iter().filter(cure).map(|i| i.count).sum()
    }

    /// The stacks of scrolls of remove curse of which nothing tells whether they are cursed, since something last cursed what it carries. A Wizard gave a
    /// life up at the ritual with two in his pack.
    pub fn doubtful_cures(&self) -> Vec<(u32, char)> {
        let (when, sworn) = &self.found.stale.sworn;
        let told = |i: &Item| i.cursed() || i.name.contains("uncursed") || i.name.contains("blessed");
        let known = |i: &Item| *when == self.hero.cursed_turn && sworn.contains(&i.id);
        let all = self.pack.items.iter().filter(|i| i.kind == Kind::SCR_REMOVE_CURSE);
        let all = all.filter(|i| self.pack.relics().candelabrum && !told(i) && !known(i));
        all.filter_map(|i| Some((i.id, i.letter?))).collect()
    }

    fn cursed_horn(&self) -> Option<char> {
        self.pack.find(|i| i.kind == Kind::UNICORN_HORN && i.cursed())?.letter
    }

    /// The cursed unicorn horn that it frees, once more than its relics may need is there for that: a Ranger was poisoned 55 times by Juiblex with hers
    /// cursed in her pack.
    pub fn frees_horn(&self) -> Option<char> {
        let kept = if self.invoked() { 0 } else { self.cursed_relics().max(1) };
        self.cursed_horn().filter(|_| self.cures() > kept)
    }

    /// Whether the second of two scrolls that charge is all it has against a relic's curse, from Vlad's Tower to the vibrating square's level, and there
    /// while one is or may be cursed. It goes on no other wand and no pen then. The last one is paper only once nothing else is.
    pub fn hoards(&self) -> bool {
        let clean = self.dungeon.vibrating() == Some(self.hero.place) && !self.hexed();
        let due = self.pack.relics().candelabrum && !self.invoked() && !clean;
        due && self.fills() == 2 && !self.has_paper() && !self.frees()
    }

    /// Whether it has a scroll, beside those that charge, that a zap may make what lifts a curse of.
    pub(super) fn has_paper(&self) -> bool {
        self.pack.sum(Item::sound) + self.pack.sum(Item::spare) > 0
    }

    /// Whether it has something to lift a curse with, or to make that of.
    pub fn may_lift(&self) -> bool {
        // The last one that charges too, where the wand has the zap for it.
        let paper = self.has_paper() || self.fills() > 1 || self.fills() > 0 && self.shifter().is_some();
        let inks = self.pack.holds(Kind::MAGIC_MARKER) && self.found.dry.is_none() && self.blanks() > 0;
        let fills = self.fills() > 0 && self.takes_charge(Kind::WAN_POLYMORPH, i16::MAX).is_some();
        let zaps = self.shifter().is_some() || fills;
        // That wand takes the Bell's charges with its curse, so nobody zaps it at that. A Knight who had one and nothing else stood on the vibrating
        // square with a cursed Bell for half an hour, and no save of those was given up.
        let bell = self
            .pack
            .find(|i| i.kind == Kind::BELL_OF_OPENING && i.cursed())
            .is_some();
        let cancels = !bell && self.pack.charges(Kind::WAN_CANCELLATION) > 0;
        self.frees() || inks || paper && zaps || cancels
    }

    /// Whether it looks for any scroll that lies about: a zap makes one of remove curse of it, and it may be one. Three heroes of four stood on
    /// the vibrating square with a relic cursed and nothing to free it with.
    pub fn wants_paper(&self) -> bool {
        let frees = self
            .pack
            .find(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed())
            .is_some();
        self.hexed() && !frees && !self.writes(Kind::SCR_REMOVE_CURSE) && self.pile() == 0
    }

    /// What it makes of its old scrolls once it has the Book, where it can write no more, and of how many. A leap over the mazes below the
    /// Wizard's Tower is worth three charges: a Monk with eight of them fought there for 180 lines. And the ritual fails with a relic that the
    /// Wizard has cursed.
    pub fn barters(&self, leap: bool) -> Option<(Kind, u32)> {
        const LEAP: u32 = 3;
        let bodies = self.pack.charges(Kind::WAN_POLYMORPH);
        if self.jinxed() && !self.frees() {
            return None;
        }
        let n = self.pile();
        let bound = self.pack.relics().book && !self.invoked() && self.found.brewed < VAIN && n > 0;
        let lacks = |k: &Kind| !self.pack.holds(*k) && !self.writes(*k);
        let mut pair = [Kind::SCR_TELEPORTATION, Kind::SCR_CONFUSE_MONSTER]
            .into_iter()
            .filter(lacks);
        // One sheet is enough for each: of 512 copies some fifteen make either.
        let able = bodies >= LEAP || bodies > 0 && self.fills() > 0;
        let far = leap && able && !self.bears_up() && pair.clone().count() <= n as usize;
        let without = !self.frees() && !self.writes(Kind::SCR_REMOVE_CURSE);
        let hexed = !leap && bodies > 1 && self.hexed() && without;
        // While it is rich it makes that before it goes down, whether or not a relic is cursed yet: 20 heroes of 50 lost lives as one was and nothing was
        // left against it. On the square's level all 64 copies died of the zap, set after set.
        // One more for its horn.
        let more = self.cursed_horn().is_some() && self.cures() < 2 && !self.writes(Kind::SCR_REMOVE_CURSE);
        let ahead = leap && bodies >= LEAP && (without || more);
        let kind = pair
            .next()
            .filter(|_| far)
            .or((hexed || ahead).then_some(Kind::SCR_REMOVE_CURSE))?;
        bound.then_some((kind, if leap { 1 } else { n }))
    }

    /// What it makes for the way from the Book while it is rich, once it has the Candelabrum: a leap to the vibrating square's level, and of its old
    /// paper what takes it to the square: one scroll of confuse monster and one of gold detection, which show it where that is, and one of
    /// teleportation that is not cursed. Those made in the Valley, for a leap down Gehennom, cost six charges and brought nobody further.
    fn provides(&self) -> Option<(Is, Kind)> {
        const RICH: u32 = 3;
        let relics = self.pack.relics();
        let due = relics.candelabrum && !relics.book && !self.invoked();
        let able = self.pack.charges(Kind::WAN_POLYMORPH) >= RICH || self.shifter().is_some() && self.fills() > 1;
        if !due || !able || self.found.brewed >= VAIN {
            return None;
        }
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed);
        let plain = self.pack.count(Kind::SCR_TELEPORTATION) - cursed;
        // The Orb of Fate leaps for no scroll, tired or not.
        let need = if self.pack.items.iter().any(Item::leaps) {
            0
        } else {
            1u32.saturating_sub(cursed)
        };
        let leaps = self.leaps_held() > 0;
        // One that charges is paper to a zap as well, for the leap alone.
        let paper: Is = match () {
            () if self.pile() > 0 => Item::sound,
            () if self.fills() >= RICH && !leaps => Item::charges,
            () => return None,
        };
        let kind = match () {
            () if !leaps && plain < need => Kind::SCR_TELEPORTATION,
            () if !leaps || self.pack.count(DAZE) <= need => DAZE,
            () if plain <= need => Kind::SCR_TELEPORTATION,
            () if !self.pack.holds(TRAPS) => TRAPS,
            () => return None,
        };
        Some((paper, kind))
    }

    /// Whether it has less to write on than two leaps past the mazes take.
    fn lacks_paper(&self) -> bool {
        const LEAPS: u32 = 4;
        self.blanks() < LEAPS && self.pack.holds(Kind::MAGIC_MARKER) && !self.pack.relics().amulet
    }
}

/// Dips scrolls that are of no use to it here into plain water, which leaves them blank (`potion.c` `dip_potion_ok`, `trap.c` `water_damage`).
/// Says whether it has more to write on.
pub async fn wash(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let most = s.pack.items.iter().filter(|i| i.old()).max_by_key(|i| i.count);
    let (scroll, water) = (
        most.and_then(|i| i.letter),
        s.pack.find(Item::water).and_then(|i| i.letter),
    );
    let (Some(scroll), Some(water)) = (scroll, water) else {
        return Ok(false);
    };
    let blanks = s.blanks();
    g.keys(r"#dip\r").await?;
    g.answer("want to dip?", scroll).await?;
    // A fountain or a pool underfoot is asked about first.
    g.answer(" into the ", "n").await?;
    g.answer("into?", water).await?;
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    let washed = g.state.blanks() > blanks;
    if !washed {
        // Water that is holy or unholy blanks nothing, and nine dips in ten were into the same potion of it again.
        let blue = g.state.view.messages.iter().any(|m| m.contains("blue aura"));
        let bless = if blue { Bless::Blessed } else { Bless::Cursed };
        g.state.pack.learn(|i| {
            if i.letter == Some(water) && i.kind == Kind::POT_WATER {
                i.bless = bless;
            }
        });
    }
    tracing::info!(blanks, now = g.state.blanks(), said = ?g.state.view.messages, "washed a scroll");
    Ok(washed)
}

/// Reads the scroll that frees its relics on the vibrating square's level whoever stands about it: somebody always does there, and it takes a
/// turn or two. An Archeologist with the scroll in hand fought beside the square for two minutes. Says whether it did.
pub async fn unhex(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let last = s.in_gehennom() && s.dungeon.vibrating() == Some(s.hero.place) && !s.invoked();
    let shown = s.view.prompt.is_none() && !s.view.engulfed && s.view.status.is_some();
    let reads =
        !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0)) && s.hero.form.is_none_or(Form::hands);
    if g.copy || !last || !shown || !reads || !s.jinxed() || !s.frees() || s.hero.below(35) {
        return Ok(false);
    }
    try_cures(g).await?;
    if !g.state.frees() {
        return Ok(false);
    }
    invoke::lift(g).await
}

/// Has copies read its scrolls of remove curse, a stack each, where nothing tells whether they are cursed: such a one frees nothing, and it needs another
/// then. The hero reads none.
async fn try_cures(g: &mut Game) -> Result<(), Halt> {
    const EACH: usize = 4;
    let s = &g.state;
    let all = s.doubtful_cures();
    let reads =
        !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0)) && s.hero.form.is_none_or(Form::hands);
    if g.copy || all.is_empty() || !reads || s.view.prompt.is_some() {
        return Ok(());
    }
    let stacks = all.clone();
    let set = g.copies(EACH * all.len(), "a scroll that frees", move |i, c| {
        let (_, letter) = stacks[i % stacks.len()];
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            frees(c, letter).await
        })
    });
    let mut votes = vec![0i32; all.len()];
    let judge = |t: &Tried<Option<bool>>| {
        if let Ok(Some(sound)) = t.out {
            votes[t.index % all.len()] += if sound { 1 } else { -1 };
        }
        Verdict::Never
    };
    set.best(judge).await;
    tracing::info!(?votes, text = %g.state.progress().summary, "scrolls that free, tried");
    // Where none lived to tell it is taken for sound, and not tried again.
    let voted = all.iter().zip(&votes).map(|((id, _), n)| (*id, *n < 0));
    let (cursed, sound): (Vec<_>, Vec<_>) = voted.partition(|(_, bad)| *bad);
    let cursed: Vec<u32> = cursed.into_iter().map(|(id, _)| id).collect();
    g.state.pack.learn(|i| {
        if cursed.contains(&i.id) {
            i.bless = Bless::Cursed;
        }
    });
    let when = g.state.hero.cursed_turn;
    let sworn = &mut g.state.found.stale.sworn;
    if sworn.0 != when {
        *sworn = (when, Vec::new());
    }
    sworn.1.extend(sound.into_iter().map(|(id, _)| id));
    Ok(())
}

/// Frees its unicorn horn: by a scroll with the horn in hand, which frees its rings as well, or by holy water. Copies choose. Says whether it did.
async fn unhorn(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 8;
    let s = &g.state;
    let Some(horn) = s.frees_horn().filter(|_| !g.copy) else {
        return Ok(false);
    };
    // The horn takes both hands.
    let hands = s.wields_horn();
    let spoilt = s.pack.items.iter().any(spoils);
    let plain = |i: &Item| i.kind == Kind::SCR_REMOVE_CURSE && i.bless == Bless::Uncursed && hands;
    let whole = |i: &Item| i.is(Kind::SCR_REMOVE_CURSE, Bless::Blessed) && !spoilt;
    let scroll = s.pack.find(|i| plain(i) || whole(i)).and_then(|i| i.letter);
    if scroll.is_none() && s.pack.holy().is_none() {
        return Ok(false);
    }
    let set = g.copies(COPIES, "a cursed horn", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let Some(l) = scroll else {
                return invoke::rinse(c, horn).await;
            };
            if hands {
                c.keys(format!("w{horn}")).await?;
            }
            c.keys(format!("r{l}")).await?;
            Ok(c.state.cursed_horn().is_none())
        })
    });
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() => Verdict::Worth(t.state.hero.hp.into()),
        _ => Verdict::Never,
    };
    let best = set.best(judge).await;
    tracing::info!(freed = best.is_some(), text = %g.state.progress().summary, "a cursed horn");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    let dipped = scroll.is_none();
    g.state.pack.learn(|i| {
        if dipped && i.letter == Some(horn) {
            i.bless = Bless::Uncursed;
        }
    });
    Ok(true)
}

impl State {
    /// Whether a unicorn horn goes into its hands: it takes both, and no shield is on.
    pub fn wields_horn(&self) -> bool {
        let shield = |i: &Item| i.on() && i.slot() == Some(Slot::Shield);
        self.pack.free_hand() && self.pack.find(shield).is_none()
    }
}

/// Makes what it goes up with, a thing at a time. Says whether it did something.
pub async fn supply(g: &mut Game) -> Result<bool, Halt> {
    // Nobody lingers where Juiblex may come: what he has swallowed is deadly ill.
    if !g.state.brews() || g.state.may_be_swamp() && g.state.shifter().is_some() {
        return Ok(false);
    }
    // What takes it past the mazes comes before all else, and then the minotaurs: a Caveman whose last paper told him the portals of the
    // Planes died of four of them.
    let last = g.state.dungeon.vibrating() == Some(g.state.hero.place);
    let leap = g.state.pack.relics().candelabrum && !g.state.invoked() && !last;
    if g.state.lacks_paper() && wash(g).await? {
        return Ok(true);
    }
    if g.state.hexed() && !g.state.jinxed() && !g.copy {
        g.state.found.proved = g.state.hero.cursed_turn;
        invoke::tell(g).await?;
    }
    try_cures(g).await?;
    // Not before the vibrating square's level, where it reads it whoever stands about it ([`unhex`]): any of three relics may be cursed again on the way,
    // and the scroll is one thing. Six lines of a Monk read theirs three levels above, with liches on each.
    let calm = last && !g.state.pressed(2) && !g.state.view.engulfed && g.state.view.prompt.is_none();
    if g.state.jinxed() && !g.state.invoked() && g.state.frees() && g.state.takes_bound() && calm && !g.copy {
        return invoke::lift(g).await;
    }
    // Past the leap it has no paper and no charge left for that: a Barbarian stood on the square with fourteen candles and a cursed Candelabrum
    // for as long as he played.
    if g.state.jinxed() && !g.state.invoked() && !g.state.frees() {
        if g.state.writes(Kind::SCR_REMOVE_CURSE) {
            return ink::write(g, Kind::SCR_REMOVE_CURSE).await;
        }
        let sum = |is: fn(&Item) -> bool| g.state.pack.sum(is);
        // A Tourist and a Ranger laid down three scrolls of charging for one relic each.
        let bound = g.state.cursed_relics();
        // One that charges makes it as well as any, where the wand can do without.
        let (is, n): (fn(&Item) -> bool, u32) = match (sum(Item::sound), sum(Item::spare)) {
            (0, 0) => (
                |i| i.kind == Kind::SCR_CHARGING && !i.cursed(),
                g.state.fills().saturating_sub(1),
            ),
            (0, n) => (Item::spare, n),
            (n, _) => (Item::sound, n),
        };
        // However often a zap made nothing: without it there is no ritual, and a pile in vain tells what is cursed. A Rogue with six charges had
        // two sheets that the Wizard had cursed unseen, and stood on the square with a cursed Bell for a hundred lines.
        if n > 0 && g.state.shifter().is_some() {
            return change(g, is, n.min(bound), Kind::SCR_REMOVE_CURSE).await;
        }
        // It charges its wand where nobody is beside it, and on the last level somebody always is: a Monk stood on the square nine times with two
        // scrolls that charge, two sheets and two empty wands.
        let empty = g.state.takes_charge(Kind::WAN_POLYMORPH, 0);
        if let Some(wand) = empty.filter(|_| n > 0 && g.state.fills() > 0) {
            shape::charge(g, wand).await?;
            if g.state.shifter().is_some() {
                return Ok(true);
            }
        }
        if cancel(g).await? {
            return Ok(true);
        }
        // Eight bodies are worth less than the ritual.
        if n == 0 && g.state.fills() > 0 && g.state.shifter().is_some() {
            return change(g, Item::charges, 1, Kind::SCR_REMOVE_CURSE).await;
        }
    }
    if Box::pin(unhorn(g)).await? {
        return Ok(true);
    }
    let pair = [Kind::SCR_TELEPORTATION, Kind::SCR_CONFUSE_MONSTER];
    if let Some(kind) = pair
        .into_iter()
        .find(|k| leap && !g.state.bears_up() && !g.state.pack.holds(*k) && g.state.writes(*k))
    {
        return ink::write(g, kind).await;
    }
    if let Some((kind, n)) = g.state.barters(leap) {
        return change(g, Item::sound, n, kind).await;
    }
    if let Some((is, kind)) = g.state.provides() {
        return change(g, is, 1, kind).await;
    }
    if g.state.spares_ink() && ink::purge(g).await? {
        return Ok(true);
    }
    if Box::pin(atlas(g)).await? {
        return Ok(true);
    }
    let s = &g.state;
    let sum = |is: fn(&Item) -> bool| s.pack.items.iter().filter(|i| is(i)).map(|i| i.count).sum::<u32>();
    let bodies = s.pack.charges(Kind::WAN_POLYMORPH);
    let (water, lifts) = (sum(Item::water), sum(Item::lifts));
    let paper = s.blanks();
    if Box::pin(stock(g)).await? || chart(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    // A zap down is a hole at once, where a pick takes twenty turns for each floor of Gehennom.
    let bores = |i: &Item| i.kind == Kind::WAN_DIGGING && i.spe <= 0 && !i.name.contains("unpaid");
    let sinks = s.reached.contains(&Goal::Bell) && !s.invoked() && s.digger().is_none() && !(leap && s.bears_up());
    let wand = s.pack.find(bores).and_then(|i| i.letter);
    if let Some(l) = wand.filter(|_| sinks && s.spares_fill()) {
        return shape::charge(g, l).await.map(|()| true);
    }
    let pen = s.pack.find(|i| i.kind == Kind::MAGIC_MARKER).and_then(|i| i.letter);
    // Full again it writes three such scrolls for the one it takes, and a map tells the way to Vlad's stairs at once, where a look for
    // them took minutes.
    let kept = u32::from(if leap { paper < 2 } else { bodies < 3 });
    // With less than that to write on it is no better than another wand.
    let pays = paper > 2 || paper > 0 && s.spares_fill();
    let refills = s.fills() > kept && (leap || paper > 1) && pays;
    if let Some(l) = pen.filter(|_| s.found.dry.is_some() && !s.found.inked && refills) {
        return shape::ink(g, l).await.map(|()| true);
    }
    // What it goes up with can wait till it has the Book: at the start of the way down that took a hero half a minute.
    let up = s.pack.relics().book || s.pack.relics().amulet || s.invoked();
    if up && bodies > 1 && water >= LEAST && s.found.brewed < VAIN {
        return change(g, Item::water, water, Kind::POT_GAIN_LEVEL).await;
    }
    let lifts = lifts > 0;
    // The last paper is for a charge. Gold detection shows a confused reader the portals of the Planes.
    let spare = !leap || paper > 1 || s.charger().is_some();
    let booked = s.pack.relics().book;
    // Water washed the maps of two in three before they came to the mazes that they are for, and the paper was missing for the leaps.
    let charts = s.in_gehennom() || up || paper > 4;
    let priests = (booked || s.invoked()) && !s.pack.relics().amulet;
    let cures = 1 + u32::from(s.cursed_horn().is_some());
    let wants = [
        // The liches and the Wizard curse the relics, and the ritual fails.
        (Kind::SCR_REMOVE_CURSE, cures, booked && !s.invoked()),
        // The two that calm the priests of the Sanctum: nobody got through those without them.
        (Kind::SCR_TAMING, 1, priests),
        (Kind::SCR_CONFUSE_MONSTER, 1, priests && !leap),
        (Kind::SCR_MAGIC_MAPPING, 1, spare && charts),
        // Another two for the temple itself, where those that its priests call kill whoever came in.
        (Kind::SCR_TAMING, 2, priests && !leap),
        (Kind::SCR_CONFUSE_MONSTER, 2, priests && !leap),
        (Kind::SCR_REMOVE_CURSE, 1, up && lifts),
        (Kind::SCR_CONFUSE_MONSTER, 2, up && lifts),
        // The last paper is for the scroll of confuse monster beside the one of taming.
        (Kind::SCR_GOLD_DETECTION, 1, up && !(priests && leap)),
        (Kind::SCR_CONFUSE_MONSTER, 1, up),
    ];
    let next = wants
        .into_iter()
        .find(|(k, n, due)| *due && s.pack.count(*k) < *n && s.writes(*k));
    if let Some((kind, ..)) = next {
        return ink::write(g, kind).await;
    }
    if up { curse(g).await } else { Ok(false) }
}

/// Has one map with it on the way up, by ink or by a zap at one sheet. Copies read it on each level, and the hero keeps it. 77 of 85 heroes took the
/// Amulet with none, most as they had laid it down for a charge. Where no copy had a map either, a level of Gehennom took 43 seconds, 26 of them for
/// looks through the rock, and 10 to 15 with one: it went faster so in 17 games of 17 that had both. Says whether it did something.
async fn atlas(g: &mut Game) -> Result<bool, Halt> {
    const MAP: Kind = Kind::SCR_MAGIC_MAPPING;
    let s = &g.state;
    let relics = s.pack.relics();
    // Above Gehennom each charge is for the Planes, which take four, and copies make maps of what paper it has.
    let late = relics.amulet && !s.in_gehennom();
    // Before the Book it would be paper for the next scroll of genocide or of charging.
    let due = (relics.book || s.invoked()) && !late;
    if g.copy || !due || s.hexed() || s.in_branch(Branch::Planes) || s.pack.sum(Item::map) > 0 {
        return Ok(false);
    }
    if s.writes(MAP) {
        return ink::write(g, MAP).await;
    }
    let bodies = s.pack.charges(Kind::WAN_POLYMORPH);
    let able = bodies > 1 || bodies > 0 && s.fills() > 0;
    let paper: Is = match s.surplus() {
        _ if s.pile() > s.reserve() => Item::sound,
        Some((is, _)) => is,
        None if s.spares_fill() => Item::charges,
        None => return Ok(false),
    };
    if !able || s.found.charted >= VAIN && !s.afresh() {
        return Ok(false);
    }
    change(g, paper, 1, MAP).await
}

/// Makes scrolls of charging of its old and blank ones by one zap, the last charge too: each of them gives the wand more. Heroes came to the
/// Castle's wand with seven blank ones, went to the Quest with them, and had one left and no such scroll in the Valley. Says whether it
/// did something.
pub async fn stock(g: &mut Game) -> Result<bool, Halt> {
    if g.state.pack.holds(Kind::SCR_GENOCIDE) && ink::purge(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    // With ink a third of its paper gives charges to the Book, and the rest is to write on: a pair for each leap, to the Quest, to the
    // Valley and to Vlad, a map and the minotaurs' end. With no marker, or a dry one and no scroll of charging to fill it, all of it goes at
    // once, as a stack that charges is paper for the next zap too: heroes kept five sheets of eight, and came to the Valley with one charge.
    // Of 18 games that came out of Vlad's Tower with such a scroll 14 got the Book, and 2 of 24 without.
    let clean = s.pack.sum(|i| i.blank() && !i.cursed());
    let pen = s.pack.holds(Kind::MAGIC_MARKER) && !(s.dried().is_some() && s.charger().is_none());
    let writes = if pen {
        clean.saturating_sub((clean / 3 + 1).max(3))
    } else {
        0
    };
    // Once Vlad's stairs are found the map that led there is worth a charge or more: ten of eighteen heroes came down from him with one, and with
    // an empty wand.
    let found = s.dungeon.way_into(Branch::Vlad).is_some() && !s.pack.relics().book && s.fills() == 0;
    let is: Is = if found { |i| i.sound() || i.map() } else { Item::sound };
    let pile = s.pack.sum(is).saturating_sub(writes);
    let afresh = s.afresh();
    // One sheet is worth the charge that the zap takes, and a wand bursts before it has used up so many scrolls.
    let most = if s.booked() { 4 } else { 2 };
    let least = if s.booked() || s.fills() == 0 { 1 } else { LEAST };
    // Short of bodies it makes more of them of what it can spare: heroes left for the Quest with nine old scrolls, two that charge and an empty wand.
    let more = s.fills() >= most && s.wants_bodies();
    let pile = if more { pile.saturating_sub(SPARE) } else { pile };
    let least = if more { 1 } else { least };
    // Nor does it make any for wands that can take no more: a hero whose wand had been charged seven times had 12,664 copies burst it, for 80 of the 98
    // seconds from Sokoban to Earth.
    // Nor for ever where its marker writes one as it needs it.
    let tries = if s.writes(Kind::SCR_CHARGING) { 1 } else { VAIN };
    let done = s.bodied_for_planes();
    let takes = !done && s.shifter().is_some() && s.chargeable().is_some() && (s.found.scribed < tries || afresh);
    let due = takes && pile >= least && (s.fills() < most || more);
    if g.copy || !s.brews() || s.may_be_swamp() || s.hexed() && !s.frees() {
        return Ok(false);
    }
    // One zap may make what takes it on its way as well.
    if Box::pin(way_out(g)).await? || Box::pin(haul(g)).await? {
        return Ok(true);
    }
    // One with no scroll that charges makes that first, and keeps what its leaps take if four sheets are left for it: an Archeologist made three scrolls of
    // teleportation of his five, and had no body left.
    const PLENTY: u32 = 4;
    let batch = g.state.batch();
    let first = due && g.state.fills() == 0;
    if let Some((kind, n, _)) = batch.filter(|_| !first) {
        return change(g, Item::sound, n, kind).await;
    }
    let pile = pile - batch.map_or(0, |(.., all)| all.min(pile.saturating_sub(PLENTY)));
    let s = &g.state;
    let bare = takes && s.fills() < most;
    if let Some((of, n)) = s.surplus().filter(|(_, n)| bare && *n > pile && !s.gave_up(LEAPS_LAID)) {
        return change(g, of, n, Kind::SCR_CHARGING).await;
    }
    if due {
        return change(g, is, pile, Kind::SCR_CHARGING).await;
    }
    let s = &g.state;
    if s.wants_teleport() && s.pile() > 0 && s.shifter().is_some() && s.found.flown < VAIN {
        return change(g, Item::sound, 1, Kind::SCR_TELEPORTATION).await;
    }
    // One sheet and one charge end the minotaurs, and no ink: a zap makes a scroll of genocide as often as one that charges. With the marker
    // wished for last seven heroes in eight met them, and 171 of the 1,875 lines of those ended there.
    let above = s.pack.relics().amulet && !s.in_gehennom();
    let raging = !above && !s.hero.genocided.contains(&Species::MINOTAUR) && !s.pack.holds(Kind::SCR_GENOCIDE);
    let rich = s.pack.charges(Kind::WAN_POLYMORPH) > 1 && s.fills() > 0 && !s.pressed(1);
    if let Some((paper, n)) = s
        .sheets()
        .filter(|_| raging && rich && (s.found.charted < VAIN || afresh))
    {
        return change(g, paper, n, Kind::SCR_GENOCIDE).await;
    }
    // Cursed ones take it to another level by themselves, and a tengu says to which.
    let spoiled = s.pack.sum(Item::spoiled);
    let flies = s.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
    let spare = s.pack.charges(Kind::WAN_POLYMORPH) > 1 && s.found.flown < VAIN;
    // With the Book one of them is a leap to the vibrating square's level.
    if spoiled < (if s.pack.relics().book { 1 } else { LEAST }) || flies || !spare {
        return Ok(false);
    }
    change(g, Item::spoiled, spoiled, Kind::SCR_TELEPORTATION).await
}

/// Makes scrolls of enchant armor of its old and blank ones on its way to the Castle, by one zap of a wand of polymorph that it found: a stack
/// stays a stack, and what it does not read is paper to the next zap as before ([`loot::enchants`] keeps enough of it). Of 217 heroes 63 had
/// such a wand at Dlvl 10, with 15 scrolls in the middle and four pieces of armor. Says whether it did something.
pub async fn plate(g: &mut Game) -> Result<bool, Halt> {
    /// It keeps ten, so with fewer there is little to read.
    const PAPER: u32 = 12;
    /// The pieces that gain two or three points each.
    const PIECES: usize = 3;
    const TRIES: u8 = 2;
    /// With two left it asks the Castle's wand for no other.
    const CHARGES: u32 = 3;
    let s = &g.state;
    let plain = s
        .pack
        .items
        .iter()
        .filter(|i| i.on() && i.slot().is_some() && i.spe < 2)
        .count();
    let known = s.pack.holds(Kind::SCR_ENCHANT_ARMOR);
    let due = !s.reached.contains(&Goal::Wand) && s.found.plated < TRIES;
    let able = s.shifter().is_some() && s.brews() && s.hero.form.is_none() && !s.hero.polymorphed && !s.pressed(4);
    if g.copy || !due || !able || known || plain < PIECES || s.pile() < PAPER || s.in_shop() {
        return Ok(false);
    }
    // Nobody has counted those of a wand that it found: four to eight, as a rule (`mkobj.c`).
    shape::sound(g).await?;
    if g.state.pack.charges(Kind::WAN_POLYMORPH) < CHARGES {
        return Ok(false);
    }
    let n = g.state.pile();
    change(g, Item::sound, n, Kind::SCR_ENCHANT_ARMOR).await
}

/// The two that take it past Medusa's level together, read by one in another body.
const PAIR: [Kind; 2] = [Kind::SCR_CONFUSE_MONSTER, Kind::SCR_TELEPORTATION];

/// What a zap at all its old scrolls brought a copy: what each stack is, as far as it is good for something, and how much of the log leads there.
#[derive(Debug)]
struct Haul {
    kinds: Vec<(char, Kind, u32)>,
    steps: usize,
}

impl State {
    /// What it would wish for that a zap at old scrolls may make: the way back up to the Quest, or with the Bell the leap down to the Valley, and with
    /// that a charge for its wands.
    fn lacks_way(&self) -> Vec<Kind> {
        let up = self.strands() && !self.bears_up();
        let back =
            self.reached.contains(&Goal::Bell) && self.in_branch(Branch::Doom) && !self.pack.relics().candelabrum;
        let down = back && !self.past_medusa() && self.chooses() && self.leaps_held() == 0;
        if !up && !down {
            return Vec::new();
        }
        let mut lacks: Vec<Kind> = PAIR
            .into_iter()
            .filter(|k| !self.pack.holds(*k) && !self.writes(*k))
            .collect();
        if lacks.is_empty() {
            return lacks;
        }
        if self.fills() == 0 && self.chargeable().is_some() {
            lacks.push(Kind::SCR_CHARGING);
        }
        lacks
    }
}

impl State {
    /// The next scroll for a leap out of where it is shut in with the Bell, or for one beside that which takes it to the Quest where it may come to be shut
    /// in, and what to make it of.
    pub fn next_way_out(&self) -> Option<(Kind, bool)> {
        let penned = self.penned();
        let bound = !penned && self.may_be_penned() && self.strands() && self.sets_out();
        let least = if penned { 1 } else { 2 };
        if !(penned || bound) || self.leaps_held() >= least || self.found.flown.max(self.found.brewed) >= VAIN {
            return None;
        }
        // What a zap makes of a cursed one is cursed too, and that alone is a leap, in its own body.
        if self.pack.sum(Item::hexed) > 0 {
            return Some((Kind::SCR_TELEPORTATION, true));
        }
        let plain =
            self.pack.count(Kind::SCR_TELEPORTATION) - self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed);
        let dazes = self.pack.count(Kind::SCR_CONFUSE_MONSTER);
        let kind = if plain <= dazes {
            Kind::SCR_TELEPORTATION
        } else {
            Kind::SCR_CONFUSE_MONSTER
        };
        Some((kind, false))
    }
}

/// Makes that scroll, before any that charges: by ink, or by a zap at one sheet. Says whether it did something.
async fn way_out(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let Some((kind, hexed)) = s.next_way_out() else {
        return Ok(false);
    };
    if !hexed && s.writes(kind) {
        return ink::write(g, kind).await;
    }
    let charges = s.pack.charges(Kind::WAN_POLYMORPH);
    // On its way there it keeps what the Quest takes.
    let spare = if s.penned() { charges > 0 } else { charges > 3 };
    let paper: Is = match () {
        () if hexed => Item::hexed,
        () if s.pile() > 0 => Item::sound,
        () if s.penned() && s.fills() > 1 => Item::charges,
        () => return Ok(false),
    };
    if !spare || s.shifter().is_none() || s.pressed(1) {
        return Ok(false);
    }
    let went = change(g, paper, 1, kind).await?;
    tracing::info!(went, %kind, hexed, penned = g.state.penned(), leaps = g.state.leaps_held(), charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a leap for the way out of the Quest");
    Ok(went)
}

/// Makes the scrolls that take it back up to the Quest or down again, and one that charges, of its old ones by one zap at them all, before it wishes for any. Ten
/// become all three 1 time in 67 (`objects.h`), so of 512 copies some see that, and the hero goes on as the one that got the most. Says whether
/// it did something.
pub async fn haul(g: &mut Game) -> Result<bool, Halt> {
    /// Fewer than so many scrolls for each that it lacks bring them too seldom.
    const EACH: usize = 2;
    /// No more of one stack than it has use for: the 14 blank sheets of a Samurai became as many scrolls of teleportation, which are no paper again.
    /// And of more than four one stack in four breaks, not one in eight.
    const MOST: u32 = 3;
    /// What both that take it there are worth, and a scroll of charging beside them.
    const ALL: i64 = 40;
    const FILL: i64 = 15;
    /// Each copy reads whatever its zap made, so a set takes four seconds. Four stacks bring both in 1 copy of 41, so more sets than these find none.
    const SETS: usize = 4;
    let s = &g.state;
    let lacks = s.lacks_way();
    // Two for each way.
    let tries = if s.strands() { 2 } else { 4 };
    // What it can write on is worth more as it is.
    let pen = s.pack.holds(Kind::MAGIC_MARKER);
    let paper = s.pack.items.iter().filter(|i| i.sound() && !(pen && i.blank()));
    // Blank ones are one stack on the floor, whatever letters they were under: an Archeologist laid 14 of his 19 down, and one scroll that charges came of them.
    let (mut pile, mut clean, mut stacks, mut sheets) = (0, 0, 0, Vec::new());
    for i in paper {
        let few = i.count.min(if i.blank() { MOST - clean } else { MOST });
        let Some(l) = i.letter.filter(|_| few > 0) else {
            continue;
        };
        stacks += usize::from(!i.blank() || clean == 0);
        clean += if i.blank() { few } else { 0 };
        pile += few;
        sheets.push(if few < i.count {
            format!("d{few}{l}")
        } else {
            format!("d{l}")
        });
    }
    let unlike = stacks >= lacks.iter().filter(|k| PAIR.contains(k)).count();
    let due = !lacks.is_empty() && unlike && pile as usize >= EACH * lacks.len() && s.found.hauled < tries;
    // The last charge is a body.
    let spare = s.pack.charges(Kind::WAN_POLYMORPH) > 1;
    let able = spare && s.brews() && !s.may_be_swamp() && !s.hexed() && !s.pressed(1);
    if g.copy || !due || !able {
        return Ok(false);
    }
    if let Some(went) = to_floor(g).await? {
        return Ok(went);
    }
    g.state.found.hauled += 1;
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let all = ALL + if lacks.contains(&Kind::SCR_CHARGING) { FILL } else { 0 };
    let was = g.state.hero.polymorphed;
    // Where every copy of a set died no other dice help. A Ranger with 17 HP near a xorn laid her paper down in vain for two thirds of her time.
    let lived = AtomicBool::new(false);
    let mut judge = |t: &Tried<Option<Haul>>| {
        if !t.died() {
            lived.store(true, Ordering::Relaxed);
        }
        match &t.out {
            Ok(Some(haul)) if !t.died() && !warps(was, &t.state) => {
                let got = |k: &Kind| haul.kinds.iter().any(|(_, of, _)| of == k);
                let way = PAIR.iter().filter(|k| lacks.contains(k)).filter(|k| !got(k)).count();
                // One of the two alone takes it nowhere, and the other costs a charge more.
                let way = if way == 0 {
                    ALL
                } else {
                    ALL / 4 * i64::from(PAIR.iter().any(got))
                };
                let fills = haul.kinds.iter().filter(|(_, k, _)| *k == Kind::SCR_CHARGING);
                let more: u32 = haul.kinds.iter().map(|(.., n)| n - 1).sum();
                match way + FILL * i64::from(fills.count() > 0) {
                    0 => Verdict::Never,
                    n => Verdict::Worth(n + i64::from(more.min(9))),
                }
            }
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let (sheets, had) = (sheets.clone(), had.clone());
        let set = g.copies_from(n, COPIES, "a haul", move |i, c| {
            let (sheets, had) = (sheets.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                let writes = c.state.writes_here();
                if !writes {
                    shifted(c, i).await?;
                }
                // Past the guard, as for any other pile.
                for keys in sheets {
                    let request = Request::keys(keys).json();
                    c.replay(vec![Step { request, expect: None }]).await?;
                }
                if writes {
                    dusted(c, i).await?;
                }
                sorts(c, &had).await
            })
        });
        set.better(&mut best, &mut judge).await;
        // Two sets are enough for one that charges beside them: another zap makes that as well, and two heroes waited half a minute for all three.
        let enough = if n == 0 { all } else { ALL };
        if best.as_ref().is_some_and(|(worth, _)| *worth >= enough) || !lived.load(Ordering::Relaxed) {
            break;
        }
    }
    let Some((haul, log)) = best.and_then(|(_, t)| Some((t.out.ok()??, t.log))) else {
        tracing::info!(pile = g.state.pile(), text = %g.state.progress().summary, "no copy hauled what it lacks");
        // Another turn has other dice.
        return g.play(Request::search(1)).await.map(|()| true);
    };
    let same = g.replay(log[..haul.steps].to_vec()).await?;
    g.state.mars();
    if same {
        for (l, kind, _) in &haul.kinds {
            learn(g, &[*l], |i| i.kind = *kind);
        }
    }
    let kinds: Vec<String> = haul.kinds.iter().map(|(_, k, n)| format!("{n} {k}")).collect();
    tracing::info!(?kinds, same, lacks = g.state.lacks_way().len(), charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a haul");
    Ok(true)
}

/// A copy's zap at what lies under it, and one look at each new scroll: it reads one of each stack, and what happens tells its kind.
async fn sorts(c: &mut Game, had: &[u32]) -> Result<Option<Haul>, Halt> {
    let Some(wand) = c.state.shifter() else { return Ok(None) };
    c.keys(format!("z{wand}")).await?;
    if c.state.view.prompt.is_none() {
        return Ok(None);
    }
    c.keys(">").await?;
    take_up(c).await?;
    let mut haul = Haul {
        kinds: Vec::new(),
        steps: c.log().len(),
    };
    let new = |i: &&Item| i.kind.class() == Class::Scroll && !had.contains(&i.id);
    let new: Vec<(char, Kind, u32)> = (c.state.pack.items.iter().filter(new))
        .filter_map(|i| Some((i.letter?, i.kind, i.count)))
        .collect();
    let (told, untold): (Vec<_>, Vec<_>) = new.into_iter().partition(|(_, kind, _)| !kind.is_unknown());
    haul.kinds.extend(
        told.into_iter()
            .filter(|(_, k, _)| k == &Kind::SCR_CHARGING || PAIR.contains(k)),
    );
    for (l, _, n) in untold {
        // Read in the confusion that another brought, one of teleportation takes it off the level, and a copy that goes where the hero has not been
        // plays no further.
        match reveals(c, l, wand).await {
            Err(Halt::Refused(Refusal::Fishes)) => {
                haul.kinds.push((l, Kind::SCR_TELEPORTATION, n));
                break;
            }
            Ok(kind) => haul.kinds.extend(kind.map(|k| (l, k, n))),
            // What it knew before a scroll was the end of it is as true.
            Err(_) => break,
        }
    }
    Ok(Some(haul))
}

/// The kind of an unknown scroll by what happens as a copy reads it, where it is one of those that take the hero up, or that charge.
async fn reveals(c: &mut Game, l: char, wand: char) -> Result<Option<Kind>, Halt> {
    let from = (c.state.hero.place, c.state.hero.at);
    match c.keys(format!("r{l}")).await {
        Err(Halt::Refused(why)) if !matches!(why, Refusal::Fishes) => return Ok(None),
        // Refused so, it goes to a level where it has not been.
        read => read?,
    }
    let said = |c: &Game, what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
    let asks = |c: &Game, what: &str| c.state.view.prompt.as_deref().is_some_and(|p| p.contains(what));
    let kind = if said(c, "charging scroll") || asks(c, "want to charge") {
        let wand = c.state.chargeable().unwrap_or(wand);
        c.answer("want to charge", wand).await?;
        // A cursed one takes charges.
        said(c, " glows ").then_some(Kind::SCR_CHARGING)
    } else if said(c, "charged up") {
        // Read in the confusion that the one before brought.
        Some(Kind::SCR_CHARGING)
    } else if said(c, "begin to glow") || said(c, "glow a brilliant") || said(c, "feel confused") {
        Some(Kind::SCR_CONFUSE_MONSTER)
    } else {
        warped(c, from).await?.then_some(Kind::SCR_TELEPORTATION)
    };
    settle(c).await?;
    Ok(kind)
}

/// Has copies make a map of the level, of the hero's own paper and by its own charge or ink, and read it: both are but the copies', and what
/// they saw is told. A zap makes one of a stack 1 time in 22 (`objects.h`). A hero that made it himself paid a charge and a sheet for it, and
/// fire and water took it. Says whether one read it.
pub async fn trace(g: &mut Game) -> Result<bool, Halt> {
    const MAP: Kind = Kind::SCR_MAGIC_MAPPING;
    /// The stacks it lays down, a turn each.
    const LAID: usize = 3;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
    let able = shown && sees && s.hero.reaches_floor() && s.hero.form.is_none_or(Form::hands);
    let scrolls = s
        .pack
        .items
        .iter()
        .filter(|i| i.kind.class() == Class::Scroll && !i.name.contains("unpaid"));
    let stacks: Vec<char> = scrolls.filter_map(|i| i.letter).take(LAID).collect();
    // A copy fills an empty wand first, by the hero's scroll.
    let wand = s.shifter().or_else(|| {
        let wand = s.takes_charge(Kind::WAN_POLYMORPH, 0);
        wand.filter(|_| s.charger().is_some() && stacks.len() > 1)
    });
    let (zaps, inks) = (wand.is_some() && !stacks.is_empty(), s.writes(MAP));
    if g.copy || !able || !(zaps || inks) {
        tracing::info!(able, zaps, inks, form = ?s.hero.form, cond = ?s.hero.conditions, "no map of its own");
        return Ok(false);
    }
    let held = |s: &State, l: char| s.pack.letter(l).is_some();
    let laid: String = stacks.iter().collect();
    // The same copies would do the same again, and of 12,892 further sets with other dice 39 made one.
    let moment = (s.hero.turn, s.hero.hp, laid.clone());
    if s.found.untraced.as_ref() == Some(&moment) {
        return Ok(false);
    }
    let mut died = 0;
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let judge = |t: &Tried<bool>| {
        died += usize::from(t.died());
        let end = format!("{:?} {}", t.out, t.state.view.messages.last().map_or("", |m| m));
        *ends.entry(end.chars().take(110).collect()).or_default() += 1;
        if matches!(t.out, Ok(true)) {
            Verdict::Take
        } else {
            Verdict::Never
        }
    };
    let set = g.copies(COPIES, "a map of its own", move |i, c| {
        let stacks = stacks.clone();
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if inks && (i % 2 == 0 || !zaps) {
                let made = ink::scribe(c, MAP, 0).await?;
                return reads(c, made.into_iter().collect()).await;
            }
            match c.state.spread() {
                Some(q) if q != c.state.hero.at => walk(c, q, "floor for a pile").await?,
                Some(_) => {}
                None => return Ok(false),
            }
            let Some(wand) = wand else { return Ok(false) };
            if c.state.shifter().is_none() {
                shape::charge(c, wand).await?;
            }
            // Past the guard, which keeps what may be holy.
            for l in stacks.into_iter().filter(|l| held(&c.state, *l)).collect::<Vec<_>>() {
                let request = Request::keys(format!("d{l}")).json();
                c.replay(vec![Step { request, expect: None }]).await?;
            }
            let had: Vec<(u32, u32)> = c.state.pack.items.iter().map(|i| (i.id, i.count)).collect();
            c.keys(format!("z{wand}")).await?;
            if c.state.view.prompt.is_none() {
                return Ok(false);
            }
            c.keys(">").await?;
            take_up(c).await?;
            let may = |i: &&Item| i.kind == MAP || i.kind.class() == Class::Scroll && i.kind.is_unknown();
            let new = c.state.pack.items.iter().filter(may);
            let new = new.filter(|i| !had.contains(&(i.id, i.count))).filter_map(|i| i.letter);
            let new = new.collect();
            reads(c, new).await
        })
    });
    let best = set.best(judge).await;
    g.hear();
    let stairs = g.state.level().map(|l| l.stairs.len());
    tracing::info!(copy = ?best.as_ref().map(|t| t.index), died, ?stairs, ?ends, zaps, inks, laid, text = %g.state.progress().summary, "a map of its own");
    if best.is_none() {
        g.state.found.untraced = Some(moment);
    }
    Ok(best.is_some())
}

/// Goes to a square of its level by a scroll of teleportation, which it makes of its paper where it has none that is not cursed: seventy steps
/// through the crowd on the vibrating square's level took heroes who knew where that was their lives. With a ring of teleport control it says
/// where to, and without one some of the copies come out near. Says whether it is nearer.
pub async fn lands(g: &mut Game, to: Square) -> Result<bool, Halt> {
    const NEAR: u32 = 8;
    const TRIES: usize = 3;
    // An unknown way counts as a long one.
    const FAR: u32 = 200;
    let steps = move |s: &State| {
        let way = Way {
            secrets: true,
            ..s.way(&[])
        };
        let cost = |l: &crate::map::Level| Reach::new(l, s.hero.at, &way).cost(to);
        s.level().and_then(cost).unwrap_or(FAR)
    };
    let able = |s: &State| {
        let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
        let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        shown && sees && s.hero.form.is_none_or(Form::hands) && !s.barred.contains(&s.hero.place)
    };
    let plain = |s: &State| {
        s.pack
            .find(|i| i.kind == Kind::SCR_TELEPORTATION && !i.cursed())
            .and_then(|i| i.letter)
    };
    let (place, far) = (g.state.hero.place, steps(&g.state));
    if g.copy || far <= NEAR {
        return Ok(false);
    }
    for _ in 0..TRIES {
        let s = &g.state;
        if plain(s).is_some() || !able(s) || s.hero.place != place {
            break;
        }
        // One that charges is paper to a zap as well. The last charges are for the way on.
        let paper: Is = if s.pile() > 0 { Item::sound } else { Item::charges };
        let left = s.pack.charges(Kind::WAN_POLYMORPH) + 4 * s.fills();
        let fewest = if s.pile() > 0 { 3 } else { 7 };
        if left < fewest || s.shifter().is_none() || !s.pack.items.iter().any(paper) {
            break;
        }
        change(g, paper, 1, Kind::SCR_TELEPORTATION).await?;
    }
    let Some(l) = plain(&g.state).filter(|_| able(&g.state) && g.state.hero.place == place) else {
        return Ok(false);
    };
    let ring = Kind::RIN_TELEPORT_CONTROL;
    if g.state.pack.ring(ring) && !g.state.pack.wearing(ring) {
        match put_on(g, ring).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
            on => on?,
        }
    }
    let set = g.copies(COPIES, "a hop by scroll", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let from = c.state.hero.at;
            c.keys(format!("r{l}")).await?;
            // It asks where to with the map on the screen, and shows no status meanwhile.
            if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
                c.keys(format!("{}.", invoke::cursor(from, to))).await?;
            }
            Ok(())
        })
    });
    let judge = |t: &Tried<()>| {
        let s = &t.state;
        if t.out.is_err() || t.died() || s.hero.place != place {
            return Verdict::Never;
        }
        match steps(s) {
            n if n >= far => Verdict::Never,
            0 => Verdict::Take,
            n => Verdict::Worth(-i64::from(n)),
        }
    };
    let best = set.best(judge).await;
    let went = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    tracing::info!(went, far, left = steps(&g.state), ring = g.state.pack.wearing(ring), hp = g.state.hero.hp, said = ?g.state.view.messages, text = %g.state.progress().summary, "a hop by scroll");
    Ok(went)
}

/// What shows the vibrating square, and what confuses a monster's body for that.
const TRAPS: Kind = Kind::SCR_GOLD_DETECTION;
const DAZE: Kind = Kind::SCR_CONFUSE_MONSTER;
/// How many walks in vain copies read for the square after once more, and the hero pays for it himself.
const AGAIN: u8 = 3;

impl State {
    /// Whether it knows where the vibrating square of its level is.
    fn feels(&self) -> bool {
        let square = |l: &crate::map::Level| l.trap_of(TrapKind::VibratingSquare).is_some();
        self.level().is_some_and(square)
    }
}

/// Has copies find the vibrating square, as they make a map ([`trace`]): each makes what it lacks of the hero's paper, by his charge, and reads it. All
/// that is but the copies', and what they saw is told. Of 67 heroes 17 made the scrolls themselves there, nearly all of scrolls of charging. Says
/// whether one saw it, or marks of which it is one, as a scroll that nobody knew to be cursed shows them: 1,400 copies of a Barbarian saw it among eleven,
/// and told nothing.
async fn traps_told(g: &mut Game, vain: u8) -> Result<bool, Halt> {
    /// The sets of those that have nothing to make.
    const READS: usize = 2;
    let s = &g.state;
    let Some((lacks, stacks)) = s.lays_for_square() else {
        return Ok(false);
    };
    // Both at once are made by one copy in some 200, so a first walk is sooner.
    if g.copy || vain % AGAIN != u8::from(lacks > 1) {
        return Ok(false);
    }
    // A copy fills an empty wand first, by the hero's scroll.
    let wand = s.shifter().or_else(|| {
        let wand = s.takes_charge(Kind::WAN_POLYMORPH, 0);
        wand.filter(|_| s.charger().is_some() && stacks.len() > 1)
    });
    if lacks > 0 && (wand.is_none() || !s.hero.reaches_floor()) {
        return Ok(false);
    }
    let sets = if lacks == 0 { READS } else { SETS };
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let (mut tried, mut died, mut marked) = (0, 0, false);
    for n in 0..sets {
        let stacks = stacks.clone();
        let set = g.copies_from(n * COPIES, COPIES, "the square read", move |i, c| {
            let stacks = stacks.clone();
            Box::pin(async move {
                c.copy = true;
                c.state.found.marked = None;
                if c.state.hero.form.is_none() {
                    shape::turn(c, Form::Lich).await?;
                }
                let new = match wand.filter(|_| lacks > 0) {
                    Some(wand) => anew(c, i, wand, &stacks).await?,
                    None => {
                        shifted(c, i).await?;
                        Vec::new()
                    }
                };
                senses(c, i, new).await
            })
        });
        let judge = |t: &Tried<bool>| {
            tried += 1;
            died += usize::from(t.died());
            // What one saw counts whatever became of it.
            if t.state.feels() || t.state.found.marked.is_some() {
                return Verdict::Take;
            }
            let end = format!("{:?} {}", t.out, t.state.view.messages.last().map_or("", |m| m));
            *ends.entry(end.chars().take(80).collect()).or_default() += 1;
            Verdict::Never
        };
        let best = set.best(judge).await;
        g.hear();
        if let Some(marks) = best.and_then(|t| t.state.found.marked.clone()) {
            g.state.found.marked = Some(marks);
            marked = true;
        }
        if g.state.feels() || marked || 4 * died > 3 * tried {
            break;
        }
    }
    let found = g.state.feels() || marked;
    tracing::info!(found, marked, lacks, stacks = stacks.len(), tried, died, ?ends, text = %g.state.progress().summary, "copies read for the square");
    Ok(found)
}

/// Lays these down in a copy and zaps them, and says what scrolls they became: those that it knows for one that confuses first.
async fn anew(c: &mut Game, i: usize, wand: char, stacks: &[char]) -> Result<Vec<char>, Halt> {
    match c.state.spread() {
        Some(q) if q != c.state.hero.at => walk(c, q, "floor for a pile").await?,
        Some(_) => {}
        None => return Ok(Vec::new()),
    }
    if c.state.shifter().is_none() {
        shape::charge(c, wand).await?;
    }
    let writes = c.state.writes_here();
    if !writes {
        shifted(c, i).await?;
    }
    // Past the guard, which keeps what may be holy.
    for l in stacks
        .iter()
        .filter(|l| c.state.pack.letter(**l).is_some())
        .collect::<Vec<_>>()
    {
        let request = Request::keys(format!("d{l}")).json();
        c.replay(vec![Step { request, expect: None }]).await?;
    }
    if writes {
        dusted(c, i).await?;
    }
    let had: Vec<(u32, u32)> = c.state.pack.items.iter().map(|i| (i.id, i.count)).collect();
    c.keys(format!("z{wand}")).await?;
    if c.state.view.prompt.is_none() {
        return Ok(Vec::new());
    }
    c.keys(">").await?;
    take_up(c).await?;
    let may = |i: &&Item| {
        let kind = [TRAPS, DAZE].contains(&i.kind) || i.kind.class() == Class::Scroll && i.kind.is_unknown();
        kind && !had.contains(&(i.id, i.count))
    };
    let mut new: Vec<(bool, char)> = (c.state.pack.items.iter().filter(may))
        .filter_map(|i| Some((i.kind != DAZE, i.letter?)))
        .collect();
    // Of those that it doesn't know every copy reads another first.
    let turns = i % new.len().max(1);
    new.rotate_left(turns);
    new.sort_by_key(|(rest, _)| *rest);
    Ok(new.into_iter().map(|(_, l)| l).collect())
}

/// Confuses a copy by what it holds, and has it read these scrolls and its own of gold detection till it sees the vibrating square.
async fn senses(c: &mut Game, i: usize, new: Vec<char>) -> Result<bool, Halt> {
    let letter = |s: &State, kind: Kind| s.pack.find(|i| i.kind == kind && !i.cursed()).and_then(|i| i.letter);
    if !c.state.hero.is(Conditions::CONFUSED) {
        let drink = letter(&c.state, Kind::POT_CONFUSION).map(|l| format!("q{l}"));
        let dazer = drink.or_else(|| letter(&c.state, DAZE).map(|l| format!("r{l}")));
        if let Some(keys) = dazer {
            c.keys(keys).await?;
            settle(c).await?;
        }
    }
    // One that shows gold to a clear head may be read once more after the one that confuses.
    for _ in 0..2 {
        let own = letter(&c.state, TRAPS).filter(|l| !new.contains(l));
        for l in new.iter().copied().chain(own) {
            if c.state.pack.letter(l).is_none() || own == Some(l) && !c.state.hero.is(Conditions::CONFUSED) {
                continue;
            }
            let gold = c.state.shown('$');
            c.keys(format!("r{l}")).await?;
            let marks = look::marks_traps(&mut c.state, &gold);
            settle(c).await?;
            if marks || c.state.feels() {
                return Ok(true);
            }
        }
    }
    tracing::trace!(copy = i, "no square read");
    Ok(false)
}

/// Finds the vibrating square of the level it stands on: a scroll of gold detection shows whoever reads it confused every trap (`detect.c`), and one
/// of confuse monster confuses a monster's body. Copies do that first, and walk the maze for it: with nothing read they found it for 36 heroes of 47,
/// for 16 of these in the first set. Only where they fail for some time it makes the scrolls itself, of its own paper, for a charge and a sheet
/// each, and reads them. Says whether it saw it.
pub async fn reads_traps(g: &mut Game) -> Result<bool, Halt> {
    const TRIES: usize = 8;
    let place = g.state.hero.place;
    // To one that hallucinates every trap shows as some thing (`detect.c` `sense_trap`), and the scroll is spent.
    let able = |s: &State| {
        let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
        let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::HALLUCINATING.0));
        shown && sees && s.hero.form.is_none_or(Form::hands)
    };
    let ready = |s: &State| able(s) && !s.feels() && s.dungeon.vibrating() == Some(s.hero.place);
    if ready(&g.state) {
        let vain = g
            .state
            .found
            .unfelt
            .filter(|(at, _)| *at == place)
            .map_or(0, |(_, n)| n);
        g.state.found.unfelt = Some((place, vain.saturating_add(1)));
        if traps_told(g, vain).await? {
            return Ok(true);
        }
        if vain < AGAIN {
            return Ok(false);
        }
    }
    for _ in 0..TRIES {
        let s = &g.state;
        if !ready(s) {
            break;
        }
        let holds = |kind| s.pack.find(|i| i.kind == kind && !i.cursed()).is_some();
        let dazed = s.hero.is(Conditions::CONFUSED);
        // A cursed one marks the traps whoever reads it, confused or not.
        let marks = !holds(TRAPS) && s.pack.holds(TRAPS);
        let lacks = match () {
            () if marks => None,
            () if !holds(TRAPS) => Some(TRAPS),
            () if !dazed && !holds(DAZE) && s.dazes() == 0 => Some(DAZE),
            () => None,
        };
        match lacks {
            Some(kind) => {
                // Copies make maps of their own. One that charges is paper to a zap as well. The last charge is for the way on.
                let maps = s.pack.items.iter().any(Item::map);
                let (paper, fewest): (Is, u32) = match () {
                    () if s.pile() > 0 => (Item::sound, 2),
                    () if maps => (Item::map, 2),
                    () => (Item::charges, 6),
                };
                let left = s.pack.charges(Kind::WAN_POLYMORPH) + 4 * s.fills();
                if left < fewest || s.shifter().is_none() || !s.pack.items.iter().any(paper) {
                    break;
                }
                change(g, paper, 1, kind).await?;
            }
            None if !marks && !dazed && s.hero.form.is_none() => {
                if !shape::turn(g, Form::Lich).await? {
                    break;
                }
            }
            None => {
                look::find_traps(g).await?;
                let marks = g.state.found.marked.as_ref().map(|(_, m)| m.len());
                tracing::info!(saw = g.state.feels(), ?marks, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "read for the square itself");
                break;
            }
        }
    }
    Ok(g.state.feels())
}

/// Reads these till one is a map. Says whether one showed the whole level.
async fn reads(c: &mut Game, all: Vec<char>) -> Result<bool, Halt> {
    let said = |s: &State, what: &str| s.view.messages.iter().any(|m| m.contains(what));
    for l in all {
        c.keys(format!(r"r{l}\e")).await?;
        if said(&c.state, "map coalesces in your mind") {
            let whole = !said(&c.state, "can't grasp the details");
            past::bare(c).await?;
            return Ok(whole);
        }
    }
    Ok(false)
}

/// Makes a scroll of genocide of its paper once it is past Juiblex's water, for the minotaurs. Says whether it did something.
pub async fn chart(g: &mut Game) -> Result<bool, Halt> {
    /// The last level that Juiblex's may be (`dungeon.lua`).
    const SWAMP: u8 = 7;
    const KIND: Kind = Kind::SCR_GENOCIDE;
    let s = &g.state;
    let deep = s.in_branch(Branch::Gehennom) && s.hero.place.level > SWAMP && !s.pack.relics().candelabrum;
    let untried = s.found.charted < VAIN || s.afresh();
    let able = s.pack.charges(Kind::WAN_POLYMORPH) > 1 && s.brews() && untried;
    let raging = !s.hero.genocided.contains(&Species::MINOTAUR) && !s.pack.holds(KIND) && !s.writes(KIND);
    match s.sheets().filter(|_| !g.copy && deep && able && raging) {
        Some((paper, n)) => change(g, paper, n, KIND).await,
        None => Ok(false),
    }
}

/// Goes to the nearest bare floor to lay a pile on. Says whether it went or found none, and nothing where it stands on some.
pub(super) async fn to_floor(g: &mut Game) -> Result<Option<bool>, Halt> {
    let Some(floor) = g.state.spread() else {
        tracing::info!(at = ?g.state.hero.at, "no floor for a pile");
        return Ok(Some(false));
    };
    if floor == g.state.hero.at {
        writable(g).await?;
        return Ok(None);
    }
    let turn = g.state.hero.turn;
    match walk(g, floor, "floor for a pile").await {
        Err(Halt::Stopped(_)) => {}
        went => went?,
    }
    Ok(Some(g.state.hero.turn > turn))
}

/// Begins to write where copies are to write over a pile, and leaves off, which takes no time. Nobody tells it that its shield was cursed, and with a
/// cursed weapon in the other hand it writes nothing: the letters then ran as commands, and 63 of 64 copies of a Samurai walked off their paper, six
/// sets in a row, until it had no try left for a scroll of teleportation.
async fn writable(g: &mut Game) -> Result<(), Halt> {
    if !g.state.writes_here() {
        return Ok(());
    }
    g.keys("E-").await?;
    if g.state.view.prompt.is_some() {
        return g.keys(r"\e").await;
    }
    // What the game said of its hands or of the words there is known now. Whatever else kept it from writing, copies step aside for that first.
    if g.state.writes_here() {
        g.state.mars();
    }
    tracing::info!(said = ?g.state.view.messages, at = ?g.state.hero.at, "no writing over a pile here");
    Ok(())
}

/// Whether nearly all copies of a set that made nothing ended with the same words. Those that fell silent tell nothing.
fn one_end(ends: &BTreeMap<String, u32>) -> bool {
    const LEAST: u32 = 32;
    let all: u32 = ends.values().sum();
    let most = ends.iter().filter(|(how, _)| !how.is_empty()).map(|(_, n)| *n).max();
    all >= LEAST && 10 * most.unwrap_or(0) >= 9 * all
}

/// Lays so many of what `is` at its feet and changes them.
async fn change(g: &mut Game, is: Is, mut n: u32, to: Kind) -> Result<bool, Halt> {
    // Vlad's throne turns one in dragon scales into that dragon, which zaps nothing: 512 copies of a hero found that out every ten seconds.
    let hands = g.state.hero.form.is_some_and(Form::hands) || !g.state.hero.polymorphed;
    g.state.found.paws &= !hands;
    if g.state.found.paws || g.state.hero.form.is_some_and(|f| !f.hands()) {
        return Ok(false);
    }
    if !(n == 1 && g.state.on_steps())
        && let Some(went) = to_floor(g).await?
    {
        return Ok(went);
    }
    // Paper in its bag counts, and lies in no hand: all 512 copies of a hero whose sheets were in there zapped a bare floor, 40 times in a row.
    let loose = |s: &State| -> u32 { s.pack.items.iter().filter(|i| is(i)).map(|i| i.count).sum() };
    while loose(&g.state) < n {
        let had = loose(&g.state);
        match take_out(g, is, n - had).await {
            Err(Halt::Stopped(_)) => break,
            took => took?,
        };
        if loose(&g.state) <= had {
            break;
        }
    }
    n = n.min(loose(&g.state));
    if n == 0 {
        return Ok(false);
    }
    let here = Some(g.state.hero.place);
    if g.state.afresh() {
        let stake = Some(g.state.stake());
        let f = &mut g.state.found;
        (f.laid, f.stale.stake, f.scribed, f.charted) = (here, stake, 0, 0);
    }
    if g.state.pack.items.iter().filter(|i| is(i)).all(Item::cursed) {
        n = n.min(HEXED);
    }
    match to {
        Kind::SCR_CHARGING => g.state.found.scribed += 1,
        Kind::SCR_MAGIC_MAPPING | Kind::SCR_GENOCIDE => g.state.found.charted += 1,
        Kind::SCR_TELEPORTATION => g.state.found.flown += 1,
        Kind::SCR_ENCHANT_ARMOR => g.state.found.plated += 1,
        _ => g.state.found.brewed += 1,
    }
    // The blank ones last: those it can write on. And those that it would make again after all others.
    let laid = n;
    let mut stacks: Vec<&Item> = g.state.pack.items.iter().filter(|i| is(i)).collect();
    // Several that are for its leaps are of one stack, and each comes out right with the others. Blank ones are one stack together.
    let clean: u32 = stacks.iter().filter(|i| i.blank()).map(|i| i.count).sum();
    let whole = |i: &Item| !PAIR.contains(&to) || (if i.blank() { clean } else { i.count }) >= laid;
    let again = |i: &Item| PAIR.contains(&i.kind) || i.kind == TRAPS;
    stacks.sort_by_key(|i| (!whole(i), again(i), i.blank()));
    // What a zap makes of cursed paper is cursed, and of other paper it is not.
    let hexes = stacks.iter().all(|i| i.cursed());
    let leaps = to == Kind::SCR_CHARGING && stacks.iter().all(|i| PAIR.contains(&i.kind));
    let (mut lays, mut sheets) = (Vec::new(), Vec::new());
    // What is of one kind lies there as one stack, whatever letters it had.
    let mut heaps: BTreeMap<Kind, u32> = BTreeMap::new();
    for i in stacks {
        let few = i.count.min(n);
        n -= few;
        if !i.kind.is_unknown() {
            *heaps.entry(i.kind).or_default() += few;
        }
        if let Some(l) = i.letter.filter(|_| few > 0) {
            sheets.push((i.id, few));
            lays.push(if few == i.count {
                format!("d{l}")
            } else {
                format!("d{few}{l}")
            });
        }
    }
    let had: Vec<(u32, u32)> = g.state.pack.items.iter().map(|i| (i.id, i.count)).collect();
    let (mut empty, mut spoiled) = (false, Vec::new());
    let ends: Mutex<BTreeMap<String, u32>> = Mutex::default();
    let ended = |how: String| {
        let mut ends = ends.lock().unwrap_or_else(PoisonError::into_inner);
        *ends.entry(how).or_default() += 1;
    };
    let died = AtomicUsize::new(0);
    // Those that could make nothing whatever their dice, and whether the pile came out as the right scroll and cursed.
    let (barred, hexed) = (AtomicUsize::new(0), AtomicBool::new(false));
    // Those that took up some of the largest stack again and nothing new, and those that took up something new. Of five sheets that are not cursed one
    // copy in three does the first, of five that are all do, and as none came out as another scroll nothing told: 8 sets of a Healer's copies, and 50 of
    // a Knight's, zapped such a stack of blank ones, and 48 rounds of an Archeologist's six or seven of teleportation.
    let (faded, turned) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let (of, heap) = heaps
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .unwrap_or((Kind::SCR_BLANK_PAPER, 0));
    let kept = g.state.pack.count(of).saturating_sub(heap);
    let others = (g.state.stake().0).saturating_sub(g.state.pack.count(of) + laid - heap);
    let was = g.state.hero.polymorphed;
    let mut judge = |t: &Tried<Made>| match &t.out {
        Ok(_) if warps(was, &t.state) => Verdict::Never,
        // No other makes more.
        Ok(made) if made.count >= laid && !t.died() => Verdict::Take,
        Ok(made) if made.count > 0 && !t.died() => Verdict::Worth(made.count.into()),
        Ok(made) => {
            empty |= made.empty;
            let back = t.state.pack.count(of);
            let new = t.state.stake().0.saturating_sub(back) > others;
            faded.fetch_add(usize::from(back > kept && !new), Ordering::Relaxed);
            turned.fetch_add(usize::from(new), Ordering::Relaxed);
            hexed.fetch_or(made.spoiled.contains(&laid), Ordering::Relaxed);
            let blind = t.state.hero.is(Conditions::BLIND) || !t.state.hero.reaches_floor();
            // One stack in eight vanishes under a zap, and one in three that is cursed.
            let bare = t
                .state
                .view
                .messages
                .iter()
                .any(|m| m.contains("nothing here to pick up"));
            barred.fetch_add(usize::from(made.empty || blind || bare), Ordering::Relaxed);
            spoiled.extend(&made.spoiled);
            let new = t
                .state
                .view
                .messages
                .last()
                .map_or("", |m| m.split('.').next().unwrap_or(m));
            ended(new.to_owned());
            Verdict::Never
        }
        Err(halt) => {
            died.fetch_add(usize::from(matches!(halt, Halt::Over(_))), Ordering::Relaxed);
            ended(format!("{halt:?}").chars().take(80).collect());
            Verdict::Never
        }
    };
    let mut best = None;
    // Most copies that write for dice of their own while something strikes them die of it.
    // One stack in 16 becomes enchant armor, and one in 67 charges.
    let few = g.state.pressed(1) || to == Kind::SCR_ENCHANT_ARMOR;
    let sets = if few { 2 } else { SETS };
    /// The copies that are enough to tell a cursed stack by. In a crowd few of a set come to take anything up.
    const TOLD: usize = 16;
    let mut stuck = false;
    for n in (0..sets).map(|n| n * COPIES) {
        let (lays, had) = (lays.clone(), had.clone());
        let set = g.copies_from(n, COPIES, "another pile", move |i, c| {
            let (lays, had) = (lays.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                // What it writes in the dust comes last: each turn after that brings copies back to the same dice, and each stack that it lays
                // down takes one. Who cannot write there goes a step for other dice, so that comes first: a Samurai stood on the words that are burned
                // into the floor at the Castle's chest, and 479 of 512 copies were no longer on their pile as they zapped.
                let writes = c.state.writes_here();
                if !writes {
                    shifted(c, i).await?;
                }
                // Past the guard, which keeps what may be holy.
                for keys in lays {
                    let request = Request::keys(keys).json();
                    c.replay(vec![Step { request, expect: None }]).await?;
                }
                if writes {
                    dusted(c, i).await?;
                }
                zapped(c, &had, to).await
            })
        });
        let whole = set.better(&mut best, &mut judge).await;
        let back = faded.load(Ordering::Relaxed);
        stuck = heap > HEXED && back >= TOLD && 8 * turned.load(Ordering::Relaxed) < back;
        // Where nearly all of them ended alike they had the same dice, and no more sets come to others: 127 copies of 128 made one and the same scroll, and
        // a Samurai lost 206 seconds to 72 such sets. The next pile lies elsewhere, and its copies step aside for their dice first.
        let alike = one_end(&ends.lock().unwrap_or_else(PoisonError::into_inner));
        // A stack of one that came right is one scroll, and the whole pile lies there but once.
        if whole
            || stuck
            || best.as_ref().is_some_and(|(worth, _)| 2 * worth >= i64::from(laid))
            || 4 * died.load(Ordering::Relaxed) > 3 * (n + COPIES)
            || 2 * barred.load(Ordering::Relaxed) > n + COPIES
            || hexed.load(Ordering::Relaxed)
            || alike
        {
            break;
        }
    }
    let Some((made, log)) = best.and_then(|(_, t)| Some((t.out.ok()?, t.log))) else {
        let ends = ends.into_inner().unwrap_or_else(PoisonError::into_inner);
        tracing::info!(%to, empty, laid, stuck, ?spoiled, ?ends, "no copy made it");
        g.state.found.paws = ends
            .keys()
            .any(|e| e.contains("able to zap anything in your current form"));
        // Nobody told it which of its paper is cursed: a Monk laid the same seven sheets three times.
        // Only what is cursed alike comes back as one stack, so one of the whole pile tells of every sheet in it: a Rogue laid the same two single
        // sheets again and again for five minutes.
        let all = stuck || spoiled.contains(&laid);
        let cursed = sheets.iter().filter(|(_, few)| all || spoiled.contains(few));
        let cursed: Vec<u32> = cursed.map(|(id, _)| *id).collect();
        if !cursed.is_empty() {
            g.state.spoils(&cursed);
        }
        if leaps {
            g.state.gives_up(LEAPS_LAID, false);
        }
        if empty {
            g.state.pack.learn(|i| {
                if i.kind == Kind::WAN_POLYMORPH {
                    i.spe = 0;
                }
            });
        }
        if one_end(&ends) {
            g.state.mars();
        }
        // Another turn has other dice.
        return g.play(Request::search(1)).await.map(|()| true);
    };
    let same = g.replay(log[..made.steps].to_vec()).await?;
    g.state.mars();
    if same {
        learn(g, &made.letters, |i| {
            i.kind = to;
            if to == Kind::SCR_TELEPORTATION && hexes {
                i.bless = Bless::Cursed;
            }
        });
        learn(g, &made.cursed, |i| i.bless = Bless::Cursed);
        // Only what was in vain counts.
        let f = &mut g.state.found;
        (f.scribed, f.charted, f.brewed, f.flown) = (0, 0, 0, 0);
        if leaps {
            g.state.clears_dud(LEAPS_LAID);
        }
    }
    tracing::info!(%to, count = made.count, same, cursed = made.cursed.len(), said = ?g.state.view.messages, text = %g.state.progress().summary, "another pile");
    Ok(true)
}

/// What a copy made of its old wands and tools: what each new one is, what they are worth, and how much of the log leads there.
struct Arms {
    kinds: Vec<(char, Kind, i16)>,
    worth: i64,
    steps: usize,
}

/// Steps into water by the way and out of it, which washes most scrolls blank (`trap.c` `water_damage`), for one with ink and nothing to write on.
/// Copies step in first. Says whether it did something.
async fn soak(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const FAR: u32 = 60;
    const TRIES: u8 = 2;
    let s = &g.state;
    let inked = s.pack.holds(Kind::MAGIC_MARKER) && s.found.dry.is_none_or(|dry| dry > 20);
    let old = s
        .pack
        .find(|i| i.kind.class() == Class::Scroll && i.kind != Kind::SCR_TAMING)
        .is_some();
    let due = inked && old && s.blanks() == 0 && !s.soothes() && s.found.soaks < TRIES && !s.pressed(3);
    let Some(level) = s.level().filter(|_| due) else {
        return Ok(false);
    };
    let reach = Reach::new(level, s.hero.at, &s.way(&[]));
    let wet = |q: Square| {
        q.around()
            .find(|(_, w)| level.terrain(*w) == Terrain::Water && s.monster_at(*w).is_none())
            .map(|(d, _)| d)
    };
    let shores = level
        .squares(Terrain::Floor)
        .filter_map(|q| Some((reach.cost(q)?, q, wet(q)?.key())));
    let Some((_, shore, dir)) = shores.min().filter(|(cost, ..)| *cost < FAR) else {
        return Ok(false);
    };
    if s.hero.at != shore {
        let turn = s.hero.turn;
        return match walk(g, shore, "the water").await {
            Err(Halt::Stopped(_)) => Ok(g.state.hero.turn > turn),
            went => went.map(|()| true),
        };
    }
    g.state.found.soaks += 1;
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let judge = |t: &Tried<()>| {
        let s = &t.state;
        let (blanks, dry) = (
            s.blanks(),
            s.level().is_some_and(|l| l.terrain(s.hero.at) != Terrain::Water),
        );
        *ends
            .entry(
                format!("{:?} {blanks} {dry} {}", t.out, t.died())
                    .chars()
                    .take(80)
                    .collect(),
            )
            .or_default() += 1;
        if t.out.is_err() || t.died() || blanks == 0 || !dry {
            return Verdict::Never;
        }
        let map = i64::from(s.pack.holds(Kind::SCR_MAGIC_MAPPING));
        Verdict::Worth(100 * i64::from(blanks.min(3)) + 50 * map + i64::from(s.hero.hp))
    };
    let set = g.copies(COPIES, "a bath", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            c.keys(format!("m{dir}")).await?;
            for _ in 0..6 {
                if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
                    c.keys(r"\e").await?;
                }
                let at = c.state.hero.at;
                if c.state.level().is_some_and(|l| l.terrain(at) != Terrain::Water) {
                    break;
                }
                let Some(back) = at.toward(shore) else { break };
                c.keys(back.key()).await?;
            }
            Ok(())
        })
    });
    let best = set.best(judge).await;
    let went = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    tracing::info!(went, ?ends, blanks = g.state.blanks(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a bath for blank scrolls");
    Ok(went)
}

/// Makes arms out of wands and tools it needs no more, by one zap at all of them. Priests by the dozen stand between the stairs of the Sanctum
/// and the Amulet: a horn sends them running, a ray of death or of sleep goes through them all, and with neither no hero got past them.
/// Copies zap and try what comes of it. Says whether it did something.
pub async fn arm(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const SETS: usize = 8;
    /// A horn, four rays of sleep, or what calms a crowd.
    const LEAST: i64 = 40;
    /// The two scrolls that calm one together.
    const GOOD: i64 = 160;
    /// The piles it zaps for them.
    const PILES: u8 = 2;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
    let able = shown && sees && s.hero.reaches_floor() && s.hero.form.is_none_or(Form::hands);
    // Before the ritual its scrolls are the way there, and lift the curses that spoil it.
    let able = able && s.foes_in(1).count() < 2 && s.invoked();
    if !able || s.found.piles >= PILES || !s.chooses() || s.is_dud("arms") {
        return Ok(false);
    }
    if soak(g).await? {
        return Ok(true);
    }
    for (kind, most) in [
        (Kind::SCR_TAMING, 1),
        (Kind::SCR_CONFUSE_MONSTER, 1),
        (Kind::SCR_MAGIC_MAPPING, 1),
        (Kind::SCR_TAMING, 3),
    ] {
        if g.state.pack.count(kind) < most && ink::write(g, kind).await? {
            return Ok(true);
        }
    }
    let s = &g.state;
    if s.soothes() {
        return Ok(false);
    }
    let had = s.pack.charges(Kind::WAN_POLYMORPH);
    if had < 3 {
        let wand = s.takes_charge(Kind::WAN_POLYMORPH, i16::MAX);
        let Some(wand) = wand.filter(|_| s.charges()) else {
            return Ok(false);
        };
        shape::charge(g, wand).await?;
        return Ok(g.state.pack.charges(Kind::WAN_POLYMORPH) > had);
    }
    let s = &g.state;
    // What each of these does is worth more than what a zap may make of it.
    let holes = s.pack.all().filter(|i| s.digs_with(i)).count();
    let kept = |i: &Item| match i.kind {
        Kind::WAN_POLYMORPH
        | Kind::WAN_WISHING
        | Kind::WAN_DEATH
        | Kind::WAN_SLEEP
        | Kind::WAN_COLD
        | Kind::WAN_FIRE => true,
        Kind::WAN_DIGGING | Kind::WAN_TELEPORTATION | Kind::WAN_LIGHTNING => i.spe != 0,
        // They open the Sanctum's hidden doors.
        Kind::WAN_STRIKING | Kind::WAN_OPENING | Kind::WAN_SECRET_DOOR_DETECTION => i.spe != 0,
        Kind::MAGIC_MARKER | Kind::UNICORN_HORN | Kind::CANDELABRUM_OF_INVOCATION | Kind::BELL_OF_OPENING => true,
        k if k.digs() => holes < 2 && !s.invoked(),
        Kind::SCR_TAMING | Kind::SCR_CONFUSE_MONSTER | Kind::SCR_CHARGING | Kind::SCR_GENOCIDE => true,
        // On the way up copies read it on every level, and with none the Amulet's wish goes on that.
        Kind::SCR_MAGIC_MAPPING => true,
        Kind::SCR_TELEPORTATION => i.cursed(),
        _ => {
            loot::plays(i) || i.candle() || !i.contents.is_empty() || i.name.contains("unpaid") || i.artifact.is_some()
        }
    };
    let old = |i: &&Item| {
        let stuck = i.cursed() && i.worn.has(Worn::WIELDED);
        matches!(i.kind.class(), Class::Wand | Class::Tool | Class::Scroll) && !kept(i) && !stuck
    };
    let lays = s.pack.items.iter().filter(old).filter_map(|i| i.letter);
    let lays: Vec<String> = lays.map(|l| format!("d{l}")).collect();
    if lays.is_empty() {
        return Ok(false);
    }
    if let Some(moved) = clear_floor(g).await? {
        return Ok(moved);
    }
    let s = &g.state;
    let had: Vec<u32> = s.pack.items.iter().map(|i| i.id).collect();
    let horned = s.pack.find(loot::plays).is_some();
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let mut judge = |t: &Tried<Option<Arms>>| {
        let end = match &t.out {
            Ok(Some(a)) => format!("{} {}", a.worth, t.died()),
            Ok(None) => "no wand".to_owned(),
            Err(Halt::Over(_)) => {
                let told = t.state.view.messages.iter().rev().find(|m| !m.contains("You die"));
                format!("Over {:?}", told.map(|m| m.chars().take(70).collect::<String>()))
            }
            Err(halt) => format!("{halt:?}").chars().take(80).collect(),
        };
        *ends.entry(end).or_default() += 1;
        match &t.out {
            Ok(Some(a)) if !t.died() && a.worth >= LEAST => Verdict::Worth(a.worth),
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in 0..SETS {
        let (lays, had) = (lays.clone(), had.clone());
        let set = g.copies_from(n * COPIES, COPIES, "new arms", move |i, c| {
            let (lays, had) = (lays.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                for keys in lays {
                    let request = Request::keys(keys).json();
                    c.replay(vec![Step { request, expect: None }]).await?;
                }
                let Some(wand) = c.state.shifter() else { return Ok(None) };
                c.keys(format!("z{wand}>")).await?;
                take_up(c).await?;
                tried(c, &had, horned).await.map(Some)
            })
        });
        set.better(&mut best, &mut judge).await;
        if best.as_ref().is_some_and(|(worth, _)| *worth >= GOOD) {
            break;
        }
    }
    // Where every copy died it was no place for it.
    g.state.found.piles += u8::from(ends.keys().any(|e| !e.starts_with("Over")));
    let Some((arms, log)) = best.and_then(|(_, t)| Some((t.out.ok()??, t.log))) else {
        tracing::info!(?ends, "no copy made arms");
        g.state.notes_dud("arms");
        return Ok(true);
    };
    let same = g.replay(log[..arms.steps].to_vec()).await?;
    if same {
        for (l, kind, rays) in &arms.kinds {
            learn(g, &[*l], |i| (i.kind, i.spe) = (*kind, *rays));
        }
    }
    tracing::info!(same, worth = arms.worth, kinds = ?arms.kinds, text = %g.state.progress().summary, "new arms");
    Ok(true)
}

/// Goes to floor with nothing on it, for a pile that a zap changes. Says whether it moved, and nothing where it stands on such floor.
async fn clear_floor(g: &mut Game) -> Result<Option<bool>, Halt> {
    // The stairs may lie in a corridor.
    const FAR: u32 = 25;
    let (s, at) = (&g.state, g.state.hero.at);
    let clear = |q: Square| s.bare(q) && !s.found.things.contains_key(&(q.cell() as u16));
    if clear(at) {
        return Ok(None);
    }
    let Some(level) = s.level() else { return Ok(Some(false)) };
    let reach = Reach::new(level, at, &s.way(&[]));
    let near = level
        .squares(Terrain::Floor)
        .filter(|q| clear(*q) && s.monster_at(*q).is_none())
        .filter_map(|q| Some((reach.cost(q)?, q)));
    let Some((_, to)) = near.min().filter(|(cost, _)| *cost < FAR) else {
        tracing::info!("no floor near for a pile");
        return Ok(Some(false));
    };
    let turn = s.hero.turn;
    match walk(g, to, "a place for a pile").await {
        Err(Halt::Stopped(_)) => Ok(Some(g.state.hero.turn > turn)),
        went => went.map(|()| Some(true)),
    }
}

/// Lifts the curse from a relic with no scroll: a wand of cancellation zapped down does it to what lies there (`zap.c` `cancel_item`), and to
/// the paper that a curse spoiled. One zap at all its old wands makes such a wand in some copy. The Bell would lose its charges, so for that
/// one it cleans paper alone. Of eight heroes with the Book seven had a cursed relic, and most of those no sheet left. Says whether it did it.
async fn cancel(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const SETS: usize = 4;
    const TRIES: u8 = 3;
    let s = &g.state;
    let letters = |is: &dyn Fn(&Item) -> bool| -> Vec<char> {
        s.pack.items.iter().filter(|i| is(i)).filter_map(|i| i.letter).collect()
    };
    let has = s
        .pack
        .find(|i| i.kind == Kind::WAN_CANCELLATION && i.spe != 0)
        .is_some();
    let kept = [Kind::WAN_POLYMORPH, Kind::WAN_DEATH, Kind::WAN_SLEEP];
    let old = letters(&|i| {
        i.kind.class() == Class::Wand && !kept.contains(&i.kind) && i.spe != 0 && !i.name.contains("unpaid")
    });
    let bound: Vec<Kind> = (RELICS.into_iter())
        .filter(|k| *k != Kind::BELL_OF_OPENING && s.pack.find(|i| i.kind == *k && i.cursed()).is_some())
        .collect();
    let relics = letters(&|i| bound.contains(&i.kind));
    let sheets = letters(&|i| i.kind.class() == Class::Scroll && i.cursed() && i.kind != Kind::SCR_TELEPORTATION);
    let bodies = s.pack.charges(Kind::WAN_POLYMORPH);
    // Clean paper is of use only with a charge to make the scroll of it.
    let least = u32::from(!has) + u32::from(relics.is_empty());
    let due = (has || !old.is_empty()) && !(relics.is_empty() && sheets.is_empty()) && bodies >= least;
    if !due || s.found.cancels >= TRIES {
        return Ok(false);
    }
    if let Some(moved) = clear_floor(g).await? {
        return Ok(moved);
    }
    g.state.found.cancels += 1;
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let clean = g.state.pack.sum(|i| i.blank() && !i.cursed());
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let mut judge = |t: &Tried<Option<char>>| {
        let said = t.state.view.messages.last().map_or("", String::as_str);
        let end = format!("{:?} {}", t.out, said.chars().take(50).collect::<String>());
        *ends.entry(end.chars().take(110).collect()).or_default() += 1;
        let whole = RELICS.iter().all(|k| t.state.pack.holds(*k));
        match t.out {
            Ok(Some(_)) if whole && !t.died() => Verdict::Take,
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in 0..SETS {
        let (old, had, bound) = (old.clone(), had.clone(), bound.clone());
        let lays: Vec<char> = relics.iter().chain(&sheets).copied().collect();
        let set = g.copies_from(n * COPIES, COPIES, "a curse cancelled", move |i, c| {
            let (old, had, bound, lays) = (old.clone(), had.clone(), bound.clone(), lays.clone());
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if !has {
                    lay(c, &old).await?;
                    let Some(wand) = c.state.shifter() else { return Ok(None) };
                    c.keys(format!("z{wand}>")).await?;
                    take_up(c).await?;
                }
                let is = |i: &Item| i.kind == Kind::WAN_CANCELLATION || i.kind.is_unknown() && !had.contains(&i.id);
                let wands: Vec<char> = (c.state.pack.items.iter())
                    .filter(|i| i.kind.class() == Class::Wand && is(i))
                    .filter_map(|i| i.letter)
                    .collect();
                let Some(wand) = wands.get(i % wands.len().max(1)).copied() else {
                    return Ok(None);
                };
                lay(c, &lays).await?;
                c.keys(format!("z{wand}")).await?;
                if c.state.view.prompt.is_none() {
                    return Ok(None);
                }
                c.keys(">").await?;
                take_up(c).await?;
                for k in &bound {
                    if invoke::spoils(c, *k).await? {
                        return Ok(None);
                    }
                }
                let cleaned = c.state.pack.sum(|i| i.blank() && !i.cursed()) > clean;
                Ok((!bound.is_empty() || cleaned).then_some(wand))
            })
        });
        best = set.best(&mut judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some(best) = best else {
        tracing::info!(?ends, "no copy cancelled a curse");
        return Ok(true);
    };
    let wand = best.out.ok().flatten();
    if g.replay(best.log).await? {
        g.state.pack.learn(|i| {
            if wand.is_some() && i.letter == wand {
                i.kind = Kind::WAN_CANCELLATION;
            } else if bound.contains(&i.kind) || i.blank() {
                i.bless = Bless::Uncursed;
            }
        });
    }
    tracing::info!(?bound, said = ?g.state.view.messages, text = %g.state.progress().summary, "cancelled a curse");
    Ok(true)
}

/// Puts things down past the guard, which keeps the relics.
pub(super) async fn lay(c: &mut Game, all: &[char]) -> Result<(), Halt> {
    for l in all {
        let request = Request::keys(format!("d{l}")).json();
        c.replay(vec![Step { request, expect: None }]).await?;
    }
    Ok(())
}

/// Makes scrolls of teleportation of its old ones for the way to the temple, where no wand of it does that. Says whether it did something.
pub async fn flights(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let lich = s.hero.form == Some(Form::Lich) && !s.hero.below(50);
    let bodies = s.pack.charges(Kind::WAN_POLYMORPH);
    let n = s.pile();
    let due = s.brews() && n > 0 && s.found.flown < VAIN && !s.pack.holds(Kind::WAN_TELEPORTATION);
    if g.copy || !due || bodies < if lich { 1 } else { 2 } {
        return Ok(false);
    }
    // On the stairs one sheet by itself stays where it is laid.
    let n = if s.on_steps() { 1 } else { n };
    change(g, Item::sound, n, Kind::SCR_TELEPORTATION).await
}

/// Makes a wand of teleportation for the way up out of its old wands, by one zap at all of them: with the Amulet it still takes the hero
/// across a level two times in three (`teleport.c` `tele`), and copies choose where to. Says whether it did something.
pub async fn wing(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const SETS: usize = 3;
    const TRIES: u8 = 2;
    let s = &g.state;
    let relics = s.pack.relics();
    // One jump to the temple is worth a body, and nearly nobody comes there on foot: in 27 games from the ritual on the eight that
    // teleported there took the Amulet, and none of the others did.
    let temple = (relics.book || s.invoked()) && !relics.amulet;
    /// The charges that are worth a body on the way up.
    const LEAST: i16 = 3;
    // On the way to the square bodies come first, and it lays down no wand that it has a use for. Nobody can try one in the Wizard's Tower.
    let early = temple && !s.invoked() && s.dungeon.vibrating() != Some(s.hero.place);
    let idle = if early { s.idle_wands() } else { Vec::new() };
    let tower = ["wizard1", "wizard2", "wizard3"].iter().any(|n| s.at_special(n));
    // One early try, and one is left for the square's level and the way up.
    if early && (idle.is_empty() || tower || s.found.wings > 0) {
        return Ok(false);
    }
    // An empty one still has a last charge, which copies in there wrest.
    let worth = match temple {
        true if early => 1,
        true => 0,
        false => LEAST,
    };
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
    // After the ritual lava and traps lie about the stairs down, and no floor for a pile. On the stairs one thing in three falls down them, and
    // the next one takes with it what lies there (`dokick.c` `ship_object`): one wand by itself stays in two copies of three. A crowd
    // comes to it there that does not go away.
    let steps = temple && s.on_steps();
    let able = shown && sees && s.hero.form.is_none_or(Form::hands) && s.chooses() && (steps || !s.pressed(3));
    let at = s.hero.at;
    let bare = s.bare(at) && !s.found.things.contains_key(&(at.cell() as u16));
    // For one that is in a good body already even the last charge is well spent so.
    let whole = matches!(s.hero.form, Some(Form::Lich | Form::Vampire)) && !s.hero.below(50);
    // An arch-lich alone teleports in there.
    let least = match (temple, s.hero.form) {
        (true, Some(Form::Lich)) if whole => 0,
        (true, _) => 1,
        _ if whole => 0,
        _ => 2,
    };
    let least = if early { 2 } else { least };
    let due = s.pack.charges(Kind::WAN_POLYMORPH) > least && s.pack.charges(Kind::WAN_TELEPORTATION) == 0;
    // Where no old one has a charge, another empty one is no better than what it holds.
    let full = s
        .pack
        .items
        .iter()
        .any(|i| i.kind.class() == Class::Wand && i.spe != 0 && i.kind != Kind::WAN_POLYMORPH);
    let due = due && (full || !temple || !s.pack.holds(Kind::WAN_TELEPORTATION)) && !s.is_dud("wings");
    if able && !bare && !steps && due && temple && s.found.wings < TRIES {
        return Ok(clear_floor(g).await? == Some(true));
    }
    if !able || !bare && !steps || !due || s.found.wings >= TRIES {
        return Ok(false);
    }
    let kept = [
        Kind::WAN_POLYMORPH,
        Kind::WAN_DEATH,
        Kind::WAN_SLEEP,
        Kind::WAN_TELEPORTATION,
    ];
    let old = |i: &&Item| i.kind.class() == Class::Wand && !kept.contains(&i.kind) && !i.name.contains("unpaid");
    let fullest = s.pack.items.iter().filter(old).max_by_key(|i| i.spe).map(|i| i.id);
    let lays: Vec<String> = (s.pack.items.iter().filter(old))
        .filter(|i| !steps || Some(i.id) == fullest)
        .filter_map(|i| i.letter)
        .filter(|l| !early || idle.contains(l))
        .map(|l| format!("d{l}"))
        .collect();
    if lays.is_empty() {
        return Ok(false);
    }
    g.state.found.wings += 1;
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let died = AtomicUsize::new(0);
    let mut judge = |t: &Tried<Option<(char, i16, usize)>>| {
        died.fetch_add(usize::from(t.died()), Ordering::Relaxed);
        let said = t.state.view.messages.last().map_or("", String::as_str);
        let end = format!("{:?} {}", t.out, said.chars().take(50).collect::<String>());
        *ends.entry(end.chars().take(110).collect()).or_default() += 1;
        match t.out {
            // Half of its HP is worth two charges.
            Ok(Some((_, charges, _))) if charges >= worth => {
                Verdict::Worth(32 * i64::from(charges) + i64::from(t.state.hero.hp))
            }
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    // On the stairs one copy in three has a new wand, and one of those in fifteen is of teleportation.
    for n in 0..if steps { 4 * SETS } else { SETS } {
        let (lays, had) = (lays.clone(), had.clone());
        let set = g.copies_from(n * COPIES, COPIES, "wings", move |i, c| {
            let (lays, had) = (lays.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                for keys in lays {
                    let request = Request::keys(keys).json();
                    c.replay(vec![Step { request, expect: None }]).await?;
                }
                let Some(wand) = c.state.shifter() else { return Ok(None) };
                c.keys(format!("z{wand}>")).await?;
                take_up(c).await?;
                hopped(c, &had).await
            })
        });
        // Where most of a set die more sets do too: 162 of 293 tries in vain ended so, and a Wizard beside a gargoyle made 26 of 768 copies each, 225 seconds.
        if set.better(&mut best, &mut judge).await || 4 * died.load(Ordering::Relaxed) > 3 * (n + COPIES) {
            break;
        }
    }
    let beaten = 4 * died.load(Ordering::Relaxed) > 3 * COPIES;
    let Some(((l, charges, steps), log)) = best.and_then(|(_, t)| Some((t.out.ok()??, t.log))) else {
        tracing::info!(?lays, ?ends, beaten, "no copy made wings");
        g.state.notes_dud("wings");
        if beaten && !early {
            g.state.found.wings = TRIES;
        }
        return Ok(true);
    };
    if g.replay(log[..steps].to_vec()).await? {
        learn(g, &[l], |i| (i.kind, i.spe) = (Kind::WAN_TELEPORTATION, charges));
    }
    tracing::info!(charges, text = %g.state.progress().summary, "wings");
    Ok(true)
}

impl State {
    /// The wands that do nothing for it, with a charge left in each: a zap makes others of them, and leaves them their charges (`zap.c` `poly_obj`).
    fn idle_wands(&self) -> Vec<char> {
        const IDLE: [&str; 8] = [
            "light",
            "nothing",
            "enlightenment",
            "probing",
            "undead turning",
            "slow monster",
            "locking",
            "magic missile",
        ];
        // One of each of these opens or finds a door, or makes it fast.
        const ONE: [Kind; 4] = [
            Kind::WAN_STRIKING,
            Kind::WAN_OPENING,
            Kind::WAN_SECRET_DOOR_DETECTION,
            Kind::WAN_SPEED_MONSTER,
        ];
        let full = |i: &&Item| i.kind.class() == Class::Wand && i.spe != 0 && !i.name.contains("unpaid");
        let twin = |i: &Item| {
            let same = |o: &Item| o.kind == i.kind && o.id < i.id && o.spe != 0;
            ONE.contains(&i.kind) && self.pack.items.iter().any(same)
        };
        let idle = |i: &&Item| match i.kind {
            // Its copies zapped it and learned nothing (`loot::names_wands`), which no good one lets them do.
            k if k.is_unknown() => self.found.tried.contains(&i.id),
            Kind::WAN_MAKE_INVISIBLE => self.found.veiled || self.hero.invisible,
            k => IDLE.contains(&k.info().name) || twin(i),
        };
        let all = self.pack.items.iter().filter(full).filter(idle);
        all.filter_map(|i| i.letter).collect()
    }

    /// Whether it goes down to Vlad's Tower with no charge to dig by. A pick-axe is none: it takes twenty turns for each floor of Gehennom. Of 100 heroes
    /// 48 came to the Valley with such charges, and 81 in 100 of those had the Amulet within ten minutes; of the others, nearly all with a pick-axe, 46.
    /// Not while it holds no leap and has something to make one of ([`State::provides`]): that comes first, and takes the same charges and paper.
    pub fn lacks_bore(&self) -> bool {
        let r = self.pack.relics();
        let due = self.reached.contains(&Goal::Wand) && !r.candelabrum && !r.amulet && !self.invoked();
        let leap = self.leaps_held() > 0 || self.pile() == 0 && self.fills() < 3;
        self.ruleset.finds_gear && due && leap && self.digger().is_none()
    }
}

/// Makes wands that dig, teleport or put to sleep of its idle ones by one zap at them all, before it wishes for any: 40 in 1,000 dig, 45 teleport and 50
/// put to sleep (`objects.h`), and one in three breaks. Of heroes with the Castle's wand 22 in 47 wished for one that digs, and carried three or
/// four of no use. Copies engrave with each new one and zap it, and the hero goes on as the one that got the most. Says whether it did something.
pub async fn rearm(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    let s = &g.state;
    let old = s.idle_wands();
    // Fewer than two bring too little for the charge, but where nothing else digs: of 256 copies some ten make that of one wand. Good enough is a full
    // wand that digs and one that teleports, for a hero with neither, or with nothing that digs a wand with four charges for that.
    let (fewest, tries, good) = if s.lacks_bore() { (1, 4, 190) } else { (2, 2, 240) };
    // The next one is the ring's, and the last a body, whatever it holds to fill the wand with: a Knight spent it on a wand that digs, and the scrolls that
    // he counted on had been cursed unseen.
    let fills = if old.len() < 2 { s.fills() > 1 } else { s.charges() };
    let bodies = s.pack.charges(Kind::WAN_POLYMORPH);
    let spare = bodies > 2 || bodies > 1 && fills;
    if g.copy || !spare || old.len() < fewest || s.found.rearmed >= tries || !s.brews() || s.pressed(1) {
        return Ok(false);
    }
    if let Some(went) = to_floor(g).await? {
        return Ok(went);
    }
    g.state.found.rearmed += 1;
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let was = g.state.hero.polymorphed;
    let mut judge = |t: &Tried<Option<Arms>>| {
        let worth = match &t.out {
            Ok(Some(arms)) if !t.died() && !warps(was, &t.state) => arms.worth,
            _ => 0,
        };
        let end = match &t.out {
            Ok(Some(_)) => worth.to_string(),
            Ok(None) => "no zap".to_owned(),
            Err(Halt::Over(_)) => "died".to_owned(),
            Err(_) => "stopped".to_owned(),
        };
        *ends.entry(end).or_default() += 1;
        if worth > 0 {
            Verdict::Worth(worth)
        } else {
            Verdict::Never
        }
    };
    let mut best = None;
    for n in 0..SETS {
        let (lays, had) = (old.clone(), had.clone());
        let set = g.copies_from(n * COPIES, COPIES, "other wands", move |i, c| {
            let (lays, had) = (lays.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                // What it writes in the dust comes last, as for any other pile.
                let writes = c.state.writes_here();
                if !writes {
                    shifted(c, i).await?;
                }
                lay(c, &lays).await?;
                if writes {
                    dusted(c, i).await?;
                }
                let Some(wand) = c.state.shifter() else { return Ok(None) };
                c.keys(format!("z{wand}")).await?;
                if c.state.view.prompt.is_none() {
                    return Ok(None);
                }
                c.keys(">").await?;
                take_up(c).await?;
                armed(c, &had).await.map(Some)
            })
        });
        set.better(&mut best, &mut judge).await;
        if best.as_ref().is_some_and(|(worth, _)| *worth >= good) {
            break;
        }
    }
    let Some((arms, log)) = best.and_then(|(_, t)| Some((t.out.ok()??, t.log))) else {
        tracing::info!(old = old.len(), ?ends, text = %g.state.progress().summary, "no copy made another wand");
        return Ok(true);
    };
    let same = g.replay(log[..arms.steps].to_vec()).await?;
    g.state.mars();
    if same {
        for (l, kind, charges) in &arms.kinds {
            learn(g, &[*l], |i| (i.kind, i.spe) = (*kind, *charges));
        }
    }
    let kinds: Vec<String> = arms.kinds.iter().map(|(_, k, n)| format!("{k} {n}")).collect();
    tracing::info!(old = old.len(), ?kinds, worth = arms.worth, ?ends, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "other wands");
    Ok(true)
}

/// What a copy has of the wands that are new in its pack: it engraves with each, which tells what digs, burns or stops the bugs (`engrave.c`), zaps itself
/// with what that did not tell, for one that teleports, and counts the charges of the good ones.
async fn armed(c: &mut Game, had: &[u32]) -> Result<Arms, Halt> {
    const MOST: i16 = 8;
    let new = |i: &&Item| i.kind.class() == Class::Wand && !had.contains(&i.id);
    let new: Vec<char> = c.state.pack.items.iter().filter(new).filter_map(|i| i.letter).collect();
    let mut arms = Arms {
        kinds: Vec::new(),
        worth: 0,
        steps: c.log().len(),
    };
    let says = |c: &Game, what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
    let holds = |s: &State, kinds: &[Kind]| kinds.iter().any(|k| s.pack.charges(*k) > 0);
    let bore = if c.state.lacks_bore() { 150 } else { 60 };
    let (digs, hops, lulls) = (
        holds(&c.state, &[Kind::WAN_DIGGING]),
        holds(&c.state, &[Kind::WAN_TELEPORTATION]),
        holds(&c.state, &[Kind::WAN_SLEEP, Kind::WAN_DEATH]),
    );
    for l in new {
        let (place, at) = (c.state.hero.place, c.state.hero.at);
        let known = |c: &Game| c.state.pack.letter(l).map(|i| i.kind).filter(|k| !k.is_unknown());
        let mut kind = known(c);
        let mut used = 0;
        if kind.is_none() {
            c.keys(format!("E{l}")).await?;
            c.answer("add to the current", "n").await?;
            c.answer("What do you want to", r"x\r").await?;
            let lulls = says(c, "stop moving");
            settle(c).await?;
            kind = known(c).or(lulls.then_some(Kind::WAN_SLEEP));
            used = 1;
        }
        if kind.is_none() && !c.state.hero.is(Conditions::BLIND) {
            c.keys(format!("z{l}")).await?;
            if c.answer("In what direction", ".").await? {
                // The Castle bars it, and says so.
                let hops = warped(c, (place, at)).await?;
                kind = known(c).or(hops.then_some(Kind::WAN_TELEPORTATION));
                used += 1;
            }
            settle(c).await?;
        }
        // What a full one is worth for each charge, and what the first of its kind is besides.
        let (each, first) = match kind {
            Some(Kind::WAN_DIGGING) => (10, if digs { 0 } else { bore }),
            Some(Kind::WAN_TELEPORTATION) => (10, if hops { 0 } else { 60 }),
            Some(Kind::WAN_SLEEP | Kind::WAN_DEATH) => (6, if lulls { 0 } else { 30 }),
            Some(Kind::WAN_COLD | Kind::WAN_FIRE | Kind::WAN_LIGHTNING) => (2, 0),
            _ => continue,
        };
        let mut charges = used;
        while charges < MOST {
            c.keys(format!(r"z{l}\e")).await?;
            if !says(c, "glows and fades") {
                break;
            }
            charges += 1;
        }
        settle(c).await?;
        arms.kinds.extend(kind.map(|k| (l, k, charges)));
        arms.worth += each * i64::from(charges) + first;
    }
    Ok(arms)
}

/// A copy zaps itself with each wand that is new in its pack till one takes it elsewhere, and that one till it is empty. Its letter, its charges,
/// and how much of the log leads to before.
async fn hopped(c: &mut Game, had: &[u32]) -> Result<Option<(char, i16, usize)>, Halt> {
    const MOST: i16 = 9;
    let steps = c.log().len();
    let new = |i: &&Item| i.kind.class() == Class::Wand && !had.contains(&i.id);
    let new: Vec<char> = c.state.pack.items.iter().filter(new).filter_map(|i| i.letter).collect();
    for l in new {
        let mut charges = 0;
        while charges < MOST {
            let place = c.state.hero.place;
            c.keys(format!("z{l}")).await?;
            if !c.answer("In what direction", ".").await? {
                break;
            }
            // A lich chooses where to, and here will do (`teleport.c` `scrolltele`).
            let asked = c.answer(jump::WHERE, ".").await?;
            let says = |what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
            let took = asked || says("disoriented for a moment") || says("materialize in ");
            if c.state.hero.place != place || !took {
                break;
            }
            charges += 1;
        }
        // An empty one tells nothing but its name, if the hero knows that.
        let known = |i: &Item| i.letter == Some(l) && i.kind == Kind::WAN_TELEPORTATION;
        if charges > 0 || c.state.pack.find(known).is_some() {
            return Ok(Some((l, charges, steps)));
        }
    }
    Ok(None)
}

/// A copy tries all that is new in its pack: each wand at itself, as a lich, whom death does nothing.
async fn tried(c: &mut Game, had: &[u32], horned: bool) -> Result<Arms, Halt> {
    /// What it says as a ray strikes the hero, what wand that was, and what a charge of it is worth.
    const RAYS: [(&str, Kind, i64); 6] = [
        ("ll of a sudden", Kind::WAN_MAKE_INVISIBLE, 50),
        ("harmless beam", Kind::WAN_DEATH, 20),
        ("leep", Kind::WAN_SLEEP, 10),
        ("little chill", Kind::WAN_COLD, 3),
        ("afire", Kind::WAN_FIRE, 3),
        ("shock yourself", Kind::WAN_LIGHTNING, 2),
    ];
    const MOST: i16 = 8;
    let mut arms = Arms {
        kinds: Vec::new(),
        worth: 0,
        steps: c.log().len(),
    };
    let mut new: Vec<(char, Kind, bool, u32)> = c
        .state
        .pack
        .items
        .iter()
        .filter(|i| !had.contains(&i.id))
        .filter_map(|i| Some((i.letter?, i.kind, loot::plays(i), i.count)))
        .collect();
    // A scroll may do anything to who reads it.
    new.sort_by_key(|(_, kind, ..)| kind.class() == Class::Scroll);
    let (mut lich, mut dazes) = (false, c.state.pack.holds(Kind::SCR_CONFUSE_MONSTER));
    let mut calm = 0;
    for (l, kind, plays, count) in new {
        let mut kind = kind;
        if kind.class() == Class::Scroll {
            if kind.is_unknown() {
                lich = c.state.hero.form == Some(Form::Lich) || shape::turn(c, Form::Lich).await?;
                if !lich || c.keys(format!("r{l}")).await.is_err() {
                    continue;
                }
                const READS: [(&str, Kind); 4] = [
                    ("othing interesting", Kind::SCR_TAMING),
                    ("eighborhood", Kind::SCR_TAMING),
                    ("feel confused", Kind::SCR_CONFUSE_MONSTER),
                    ("This is a charging scroll", Kind::SCR_CHARGING),
                ];
                let said = |w: &str| c.state.view.messages.iter().any(|m| m.contains(w));
                if let Some((_, k)) = READS.iter().find(|(w, _)| said(w)) {
                    kind = *k;
                    arms.kinds.push((l, kind, 0));
                }
                for _ in 0..3 {
                    if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
                        c.keys(r"\e").await?;
                    }
                }
            }
            match kind {
                Kind::SCR_TAMING => calm += i64::from(count),
                Kind::SCR_CONFUSE_MONSTER => dazes = true,
                Kind::SCR_CHARGING => arms.worth += 30 * i64::from(count),
                _ => {}
            }
            continue;
        }
        if plays && !horned {
            c.keys(format!("a{l}")).await?;
            c.answer("Improvise", "y").await?;
            let said = |w: &str| c.state.view.messages.iter().any(|m| m.contains(w));
            if said("grave sound") || said("deafening row") {
                arms.worth += 60;
            }
        } else if kind.class() == Class::Wand && (kind.is_unknown() || RAYS.iter().any(|(_, k, _)| *k == kind)) {
            if !lich {
                lich = c.state.hero.form == Some(Form::Lich) || shape::turn(c, Form::Lich).await?;
            }
            if !lich {
                break;
            }
            // A zap at a pile leaves each wand the charges it had, and one had made two wands of sleep of empty ones.
            let mut rays = 0;
            while rays < MOST {
                c.keys(format!("z{l}")).await?;
                if !c.answer("In what direction", ".").await? {
                    break;
                }
                let said = |w: &str| c.state.view.messages.iter().any(|m| m.contains(w));
                let Some((_, k, _)) = RAYS.iter().find(|(w, ..)| said(w)) else {
                    break;
                };
                (kind, rays) = (*k, rays + 1);
            }
            if rays > 0 || !kind.is_unknown() {
                arms.kinds.push((l, kind, rays));
            }
            let each = RAYS.iter().find(|(_, k, _)| *k == kind).map_or(0, |(.., worth)| *worth);
            arms.worth += each * i64::from(rays);
        }
    }
    // Read in confusion one calms all within five squares that do not resist, and by itself those beside the hero alone.
    let calms = 60 * calm.min(3) + 100 * calm.min(1) * i64::from(dazes);
    arms.worth += calms + 20 * i64::from(dazes);
    Ok(arms)
}

impl State {
    /// Whether it holds the two scrolls that calm a crowd together.
    pub fn soothes(&self) -> bool {
        let holds = |k: Kind| self.pack.find(|i| i.kind == k && !i.cursed()).is_some();
        holds(Kind::SCR_TAMING) && holds(Kind::SCR_CONFUSE_MONSTER)
    }
}

/// Calms the crowd about it, the priests of the Sanctum too: a scroll of taming that is read in confusion makes peace with all within five
/// squares that do not resist, through rock as well, and tames most that are no humans (`read.c` `seffect_taming`). Copies read for the best
/// throw. Says whether it read.
pub async fn calm(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    /// Those that make a scroll worth its while.
    const CROWD: usize = 5;
    let s = &g.state;
    let letter = |k: Kind| s.pack.find(|i| i.kind == k && !i.cursed()).and_then(|i| i.letter);
    let shown = s.view.prompt.is_none() && !s.view.engulfed && !s.hero.is(Conditions::BLIND);
    let crowd = s.foes_in(5).count();
    let (Some(taming), true) = (letter(Kind::SCR_TAMING), shown && crowd >= CROWD) else {
        return Ok(false);
    };
    let dazer = letter(Kind::SCR_CONFUSE_MONSTER).filter(|_| !s.hero.is(Conditions::CONFUSED) && s.hero.form.is_some());
    if dazer.is_none() && !s.hero.is(Conditions::CONFUSED) {
        return Ok(false);
    }
    let set = g.copies(COPIES, "a crowd calmed", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if let Some(l) = dazer {
                c.keys(format!("r{l}")).await?;
            }
            c.keys(format!("r{taming}")).await
        })
    });
    // A marilith's six arms cost more than a bat.
    let harm = |s: &State| {
        let hits = s
            .foes_in(5)
            .filter_map(|m| m.species)
            .map(|m| 10 + i64::from(m.info().hit).min(60));
        hits.sum::<i64>()
    };
    let judge = |t: &Tried<()>| match t.out {
        Ok(()) if !t.died() => Verdict::Worth(i64::from(t.state.hero.hp) - harm(&t.state)),
        _ => Verdict::Never,
    };
    let Some(best) = set.best(judge).await else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    tracing::info!(crowd, left = g.state.foes_in(5).count(), foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a crowd calmed");
    Ok(true)
}

/// Reads the next of the two in the temple itself, where they reach the insects that its priests call and the high priest, who fails to resist
/// three times in ten. Says whether it read.
pub async fn soothe(c: &mut Game) -> Result<bool, Halt> {
    const CROWD: usize = 3;
    let s = &c.state;
    let hidden = s.view.prompt.is_some() || s.view.engulfed || s.hero.is(Conditions::BLIND);
    if hidden || !s.legs.sanctum.entered || s.foes_in(5).filter(|m| m.hostile()).count() < CROWD {
        return Ok(false);
    }
    let dazed = s.hero.is(Conditions::CONFUSED);
    let next = if dazed {
        Kind::SCR_TAMING
    } else {
        Kind::SCR_CONFUSE_MONSTER
    };
    let able = s.pack.find(|i| i.kind == Kind::SCR_TAMING && !i.cursed()).is_some() && (dazed || s.hero.form.is_some());
    let Some(l) = s
        .pack
        .find(|i| i.kind == next && !i.cursed())
        .and_then(|i| i.letter)
        .filter(|_| able)
    else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    c.keys(format!("r{l}")).await?;
    Ok(c.state.hero.turn > turn || c.state.pack.letter(l).is_none())
}

/// What a copy made of a pile: where that is in its pack, how many, and how much of the log leads there.
#[derive(Default)]
struct Made {
    letters: Vec<char>,
    count: u32,
    steps: usize,
    /// The wand it counted on had nothing left.
    empty: bool,
    /// How many are in each stack that takes charges instead.
    spoiled: Vec<u32>,
    /// Those that do their work with a curse on them.
    cursed: Vec<char>,
}

fn learn(g: &mut Game, letters: &[char], tell: impl Fn(&mut Item)) {
    g.state.pack.learn(|i| {
        if i.letter.is_some_and(|l| letters.contains(&l)) {
            tell(i);
        }
    });
    g.state.learn_looks();
}

/// Takes up all that lies under it.
pub(super) async fn take_up(g: &mut Game) -> Result<(), Halt> {
    g.keys(",").await?;
    if !g.state.view.menu().is_empty() {
        g.keys(r".\r").await?;
    }
    // So much is heavy, and it asks for each.
    for _ in 0..4 {
        let heavy = |p: &str| ["trouble", "difficulty", "Continue"].iter().any(|w| p.contains(w));
        if !g.state.view.prompt.as_deref().is_some_and(heavy) {
            break;
        }
        g.keys("y").await?;
    }
    Ok(())
}

/// Whether a copy became a monster that it did not choose. A ring of polymorph that is on asks into what on any turn, and the Escape after a line in
/// the dust answers that with a random one (`polyself.c`), which may burst its armor and have no hands.
pub fn warps(was: bool, s: &State) -> bool {
    s.hero.polymorphed && !was
}

/// Gives a copy that can write dice of its own right before a zap. Beside a foe the hand stops after a turn, so a line there is as long as one can
/// be, and each copy writes three letters more than the one before it: in lines of ten letters 512 copies had some 30 dice between them.
async fn dusted(c: &mut Game, i: usize) -> Result<(), Halt> {
    const APART: usize = 3;
    /// The most lines, a turn each.
    const LINES: usize = 5;
    if c.state.invoked() || !c.state.pressed(1) {
        return shifted(c, i).await;
    }
    let mut left = (APART * i + 13 * usize::from(c.state.course.dice % 64)) % (LINES * dice::LINE);
    while left > 0 {
        let n = left.min(dice::LINE);
        left -= n;
        let Some(keys) = c.state.strewn(n) else { break };
        c.play(Request::keys(keys)).await?;
    }
    Ok(())
}

async fn zapped(c: &mut Game, had: &[(u32, u32)], to: Kind) -> Result<Made, Halt> {
    let Some(wand) = c.state.shifter() else {
        return Ok(Made::default());
    };
    c.keys(format!("z{wand}")).await?;
    if c.state.view.prompt.is_none() {
        let empty = c.state.view.messages.iter().any(|m| m.contains("othing happens"));
        return Ok(Made {
            empty,
            ..Made::default()
        });
    }
    c.keys(">").await?;
    take_up(c).await?;
    let mut made = Made {
        steps: c.log().len(),
        ..Made::default()
    };
    // What it has of the kind already takes the new in: heroes with one such potion made more in copies again and again, and none counted.
    let more = |i: &Item| {
        i.count
            - had
                .iter()
                .find(|(id, _)| *id == i.id)
                .map_or(0, |(_, n)| *n)
                .min(i.count)
    };
    let new: Vec<(char, u32, Kind)> = c
        .state
        .pack
        .items
        .iter()
        .filter(|i| i.kind.class() == to.class() && more(i) > 0)
        .filter_map(|i| Some((i.letter?, more(i), i.kind)))
        .collect();
    for (l, count, kind) in new {
        // Cursed paper makes cursed scrolls, and those take charges.
        let right = if to == Kind::SCR_CHARGING && (kind == to || kind.is_unknown()) {
            let takes = c.state.chargeable().unwrap_or(wand);
            let gives = charges(c, l, takes).await?;
            if gives == Some(false) {
                made.spoiled.push(count);
            }
            gives == Some(true)
        } else if to == Kind::SCR_REMOVE_CURSE && (kind == to || kind.is_unknown()) {
            // Cursed paper makes a cursed one, which frees nothing.
            let frees = frees(c, l).await?;
            if frees == Some(false) {
                made.spoiled.push(count);
            }
            frees == Some(true)
        } else if to == TRAPS && (kind == to || kind.is_unknown()) {
            let cursed = detects(c, l).await?;
            if cursed == Some(true) {
                made.cursed.push(l);
            }
            // The game told this one before.
            cursed.is_some() || kind == to
        } else {
            kind == to || kind.is_unknown() && proves(c, l, to).await?
        };
        if right {
            made.letters.push(l);
            made.count += count;
        }
    }
    Ok(made)
}

/// Whether one that a copy reads charges its wand, or takes the charges out of it. `None` where it is another scroll.
async fn charges(c: &mut Game, l: char, wand: char) -> Result<Option<bool>, Halt> {
    let said = |c: &Game, what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
    c.keys(format!("r{l}")).await?;
    let is = said(c, "charging scroll")
        || c.state
            .view
            .prompt
            .as_deref()
            .is_some_and(|p| p.contains("want to charge"));
    if is {
        c.answer("want to charge", wand).await?;
        // A wand that was charged often may burst, which tells nothing of the scroll (`read.c` `recharge`).
        return Ok((!said(c, "explodes")).then(|| said(c, " glows ")));
    }
    // One that read a scroll of confuse monster in another body is confused itself, and the scroll fills it with magic (`read.c`).
    let filled = said(c, "charged up").then_some(true);
    let filled = filled.or(said(c, "discharged").then_some(false));
    settle(c).await?;
    Ok(filled)
}

/// Whether one that a copy reads lifts curses, or is cursed itself. `None` where it is another scroll.
pub async fn frees(c: &mut Game, l: char) -> Result<Option<bool>, Halt> {
    let said = |c: &Game, what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
    c.keys(format!("r{l}")).await?;
    let helps = said(c, "someone is helping you") || said(c, "Universal Oneness");
    let frees = helps.then(|| !said(c, "scroll disintegrates"));
    settle(c).await?;
    Ok(frees)
}

/// Whether one of gold detection that a copy reads is cursed. `None` where it is another scroll.
async fn detects(c: &mut Game, l: char) -> Result<Option<bool>, Halt> {
    c.keys(format!("r{l}")).await?;
    let is = ["very greedy", "materially poor", "gold between your", "entrapped"]
        .iter()
        .any(|w| look::told(&c.state, w));
    let cursed = look::greedy(&c.state);
    settle(c).await?;
    Ok(is.then_some(cursed))
}

/// Out of what a scroll asks.
async fn settle(c: &mut Game) -> Result<(), Halt> {
    for _ in 0..3 {
        if c.state.view.prompt.is_none() && c.state.view.status.is_some() {
            break;
        }
        c.keys(r"\e").await?;
    }
    Ok(())
}

/// Whether what a copy just read took it from where it was, or would have on another level. The game asks what to call a scroll that shows nothing,
/// and the cursor stands in that question then, not on the hero: an escape comes before any look at how far it went. Copies took scrolls of remove
/// curse and of confuse monster for such as teleport, and their heroes never knew them again.
async fn warped(c: &mut Game, (place, at): (Place, Square)) -> Result<bool, Halt> {
    const TELLS: [&str; 4] = [
        "You materialize",
        "prevents you from teleporting",
        "You feel disoriented for a moment",
        "You feel very disoriented",
    ];
    let told = |m: &String| TELLS.iter().any(|t| m.contains(t));
    let asks = |p: &str| p.contains("To what level") || p.contains(jump::WHERE);
    let view = &c.state.view;
    if view.messages.iter().any(told) || view.prompt.as_deref().is_some_and(asks) || c.state.hero.place != place {
        return Ok(true);
    }
    settle(c).await?;
    Ok(c.state.view.prompt.is_none() && !c.state.view.engulfed && c.state.hero.at.dist(at) > 2)
}

/// A copy's use of one, to see whether it is of that kind.
async fn proves(c: &mut Game, l: char, kind: Kind) -> Result<bool, Halt> {
    let said = |c: &Game, what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
    let is = match kind {
        Kind::SCR_TELEPORTATION => {
            let from = (c.state.hero.place, c.state.hero.at);
            match c.keys(format!("r{l}")).await {
                // To a level where it has not been.
                Err(Halt::Refused(Refusal::Fishes)) => return Ok(true),
                read => read?,
            }
            warped(c, from).await?
        }
        Kind::SCR_MAGIC_MAPPING => {
            c.keys(format!("r{l}")).await?;
            said(c, "A map coalesces in your mind")
        }
        Kind::SCR_GENOCIDE => {
            // One of cursed paper sends in more of them, and asks the same.
            ink::wipe(c, l).await?;
            c.state.hero.genocided.contains(&Species::MINOTAUR)
        }
        Kind::SCR_ENCHANT_ARMOR => {
            c.keys(format!("r{l}")).await?;
            // A piece past its best evaporates, and tells as well.
            said(c, " silver for a ")
        }
        Kind::SCR_CONFUSE_MONSTER => {
            c.keys(format!("r{l}")).await?;
            said(c, "begin to glow") || said(c, "glow a brilliant") || said(c, "feel confused")
        }
        _ => {
            c.keys(format!("q{l}")).await?;
            said(c, "more experienced")
        }
    };
    settle(c).await?;
    Ok(is)
}

/// Curses its potions of gain level: a scroll of remove curse that is read in confusion curses one thing in four of those in hand
/// (`read.c` `seffect_remove_curse`). A copy that then rises has them cursed.
async fn curse(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    if !s.spares_cure() {
        return Ok(false);
    }
    let letter = |is: &dyn Fn(&Item) -> bool| s.pack.find(is).and_then(|i| i.letter);
    let potion = letter(&Item::lifts);
    let scroll = letter(&|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed());
    let (Some(potion), Some(scroll)) = (potion, scroll) else {
        return Ok(false);
    };
    if s.dazes() == 0 {
        let sound = s.pack.holds(Kind::SCR_CONFUSE_MONSTER) && s.hero.form.is_none();
        return if sound {
            shape::turn(g, Form::Lich).await
        } else {
            Ok(false)
        };
    }
    let dazer = letter(&|i| i.kind == Kind::POT_CONFUSION).map(|l| format!("q{l}"));
    let dazer = dazer.or_else(|| letter(&|i| i.kind == Kind::SCR_CONFUSE_MONSTER).map(|l| format!("r{l}")));
    let Some(dazer) = dazer else { return Ok(false) };
    let judge = |t: &Tried<Option<usize>>| match t.out {
        Ok(Some(_)) if !t.died() => Verdict::Take,
        _ => Verdict::Never,
    };
    let set = g.copies(COPIES, "a curse", move |i, c| {
        let dazer = dazer.clone();
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            for keys in [format!("w{potion}"), dazer, format!("r{scroll}")] {
                c.keys(keys).await?;
            }
            let steps = c.log().len();
            let rose = match c.keys(format!("q{potion}")).await {
                // To a level where it has not been, or by a potion that a Priest sees the curse of.
                Err(Halt::Refused(Refusal::Fishes | Refusal::RiseKept)) => true,
                went => {
                    went?;
                    c.state.view.messages.iter().any(|m| m.contains("rise up, through"))
                }
            };
            Ok(rose.then_some(steps))
        })
    });
    let best = set.best(judge).await;
    let Some((steps, log)) = best.and_then(|t| Some((t.out.ok()??, t.log))) else {
        tracing::info!("no copy cursed them");
        return Ok(false);
    };
    let same = g.replay(log[..steps].to_vec()).await?;
    if same {
        learn(g, &[potion], |i| i.bless = Bless::Cursed);
    }
    tracing::info!(same, count = g.state.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed), said = ?g.state.view.messages, "cursed potions");
    Ok(true)
}
