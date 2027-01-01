//! What it makes for the way up out of what it has: one zap of the wand of polymorph at a pile changes each stack in it into another of its
//! class, and a stack stays a stack (`zap.c` `poly_obj`). The blank scrolls that water left it become scrolls of charging, and the water
//! that was its potions becomes potions of gain level. Cursed, each of those takes it up a level, with the Amulet too. Copies zap first
//! and read or drink one of what came of it, and the hero zaps as the copy did that has what it wants.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use super::live::shifted;
use super::{ink, jump, loot, past, shape};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Slot, Species};
use crate::dice;
use crate::geom::{Branch, Place, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::{RELICS, climb, invoke};
use crate::look;
use crate::machine::Step;
use crate::map::route::{Reach, Way};
use crate::map::{Terrain, TrapKind};
use crate::moves::{put_on, take_out, walk};
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Bless, Form, Item, Pack, Prop, State, Worn};
use crate::text::Conditions;

/// The fewest scrolls that are worth a charge.
const LEAST: u32 = 2;
/// What it brings each piece of its armor to before the Valley: at five the next goes up in smoke four times in five.
const BEST: i16 = 5;
/// The charges that a scroll gives a wand of polymorph, or nearly.
const EACH_FILL: u32 = 8;
/// Sets of copies in vain, after which it goes on without.
const VAIN: u8 = 3;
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
        if !zaps || n == 0 || self.pressed(2) || self.found.flown.max(self.found.brewed) >= VAIN {
            return None;
        }
        let lacks = self.lacks_way();
        if n < LEAST {
            // One sheet makes what goes with the one that it holds.
            let mut pair = PAIR.into_iter().filter(|k| lacks.contains(k));
            return pair.next().filter(|_| pair.next().is_none()).map(|k| (k, 1, 1));
        }
        if let Some(kind) = PAIR.iter().rev().find(|k| stacks.len() == 1 && lacks.contains(k)) {
            // The last sheet is for the other of the two.
            let both = PAIR.iter().all(|k| lacks.contains(k));
            let n = if both { n.min(stacks[0] - 1) } else { n };
            return Some((*kind, n, if *kind == Kind::SCR_TELEPORTATION { 2 * n } else { n }));
        }
        // The way up to the Quest, out of it and down again takes three.
        let need = if self.lacks_bell() { 5 } else { 3 };
        let short = self.sets_out() && n >= FLOCK && self.pack.count(Kind::SCR_TELEPORTATION) < need;
        // They leap for nobody who has nothing that confuses: a Barbarian made three of his three sheets, twice, and walked for 300 s.
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        let dazes = cursed || self.forgets() || self.pack.holds(DAZE);
        short.then_some(if dazes {
            (Kind::SCR_TELEPORTATION, n, n)
        } else {
            (DAZE, 1, n)
        })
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

    /// The sheets that it keeps of what would be armor, for what frees a relic, where it has no scroll that does. A lich cursed a Priest's candles once
    /// all of his paper was armor, and 17 of his 97 lives were given up for want of it.
    pub fn withholds(&self) -> u32 {
        /// With so many scrolls that charge two of them do for that as well ([`supply`]): a Ranger with 18 had two sheets, and one gave his shield five
        /// points.
        const MANY: u32 = 4;
        if self.fills() >= MANY {
            return 0;
        }
        let frees = |i: &Item| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed();
        self.reserve().saturating_sub(self.pack.sum(frees))
    }

    /// Whether it has the Castle's wand and has yet to enter Gehennom: what its paper makes of its armor there it wears all the way down and up. Winners enter
    /// the Valley at AC -24 in the middle, and it came there at -13, with four sheets in five kept for later.
    pub fn gears_up(&self) -> bool {
        let below = self.reached.contains(&Goal::Valley) || self.in_gehennom();
        self.ruleset.finds_gear && self.reached.contains(&Goal::Wand) && !below
    }

    /// The bodies, a charge each and eight for a scroll that charges, that armor leaves it. Of 527 heroes in the Valley 246 of the 325 with 21 or more
    /// took the Amulet, and 45 of the 95 with 12 or fewer. At the Book it was 233 of 258 with 13 or more, and 103 of 174 with fewer, with both rings of
    /// polymorph as well as without. The way to the Bell takes eight, and the one from there to the Valley a few.
    pub fn body_floor(&self) -> u32 {
        const QUEST: u32 = 29;
        const CASTLE: u32 = 24;
        const VALLEY: u32 = 21;
        const BOOK: u32 = 13;
        match () {
            () if self.pack.relics().book => BOOK,
            () if self.in_gehennom() => VALLEY,
            () if self.lacks_bell() => QUEST,
            () => CASTLE,
        }
    }

    /// Whether one more zap leaves it those: only then is its paper for anything but more of them.
    pub fn affords(&self) -> bool {
        let charges = self.pack.charges(Kind::WAN_POLYMORPH);
        self.fills() > 0 && charges > 0 && charges + EACH_FILL * self.fills() > self.body_floor()
    }

    /// Whether it may use a sheet for its armor that costs no charge: it has those bodies, or nothing that makes any of a sheet. A scroll of enchant armor is
    /// paper as any other till then. After the ritual none is made of paper that it still holds.
    pub fn spares_sheet(&self) -> bool {
        let charges = self.pack.charges(Kind::WAN_POLYMORPH);
        let takes = self.takes_charge(Kind::WAN_POLYMORPH, i16::MAX).is_some();
        let paper = takes && (charges > 0 || self.charges());
        self.invoked() || !paper || charges + EACH_FILL * self.fills() >= self.body_floor()
    }

    /// The pieces of light armor that it has on and one scroll gives two points or three, not one (`read.c` `seffect_enchant_armor`).
    pub fn low_pieces(&self) -> u32 {
        const LOW: i16 = 3;
        let low = |i: &&Item| i.on() && loot::clings(i) && i.spe < LOW;
        self.pack.items.iter().filter(low).count() as u32
    }

    /// The scroll that it has yet to make for its pack before the Valley: one that frees a relic, and one that finds portals.
    fn lacks_kit(&self) -> Option<Kind> {
        let good = |k: &Kind| self.pack.count(*k) > self.pack.count_of(*k, Bless::Cursed);
        let lacks = [Kind::SCR_REMOVE_CURSE, TRAPS].into_iter().find(|k| !good(k));
        lacks.filter(|_| self.gears_up() && self.found.brewed < VAIN)
    }

    /// Whether one of its old sheets becomes the scroll that frees a relic before its leaps get theirs: the first leap keeps its two. Of 71 heroes that kept
    /// sheets for one leap alone 47 came to the Valley with such a scroll, and of 39 that kept them for all 18. A sheet and a charge are half a leap, and
    /// with one cursed relic there is no ritual.
    pub fn cures_first(&self) -> bool {
        const LEAP: u32 = 2;
        self.lacks_kit() == Some(Kind::SCR_REMOVE_CURSE) && self.pile() > self.leap_sheets().min(LEAP)
    }

    /// The sheets that its leaps still take, which no armor gets: one to Vlad's Tower, one to the Wizard's and one from there to the vibrating square,
    /// each a scroll of teleportation and one that confuses, but for a cursed one, which does alone. A Monk came to Gehennom with eight sheets and
    /// made scrolls of enchant armor of them. He walked down from Dlvl 38 for 337 s and never had the Book, and with two leaps he had it after 85.
    pub fn leap_sheets(&self) -> u32 {
        let (plain, daze) = self.leap_lacks();
        plain + daze
    }

    /// The leaps that it has still to read for, whatever does alone counted off: how many scrolls of teleportation go with one that confuses.
    ///
    /// Two are for the way to the Book. While it gears up those that take it to its Quest and down from there are beside them: its armor took what
    /// they left, and of heroes with such armor half came to the Valley with no leap. Without one at the Book the ritual was at 180 s, and at 42 with it.
    pub fn leaps_due(&self) -> u32 {
        let relics = self.pack.relics();
        let leaps: u32 = match () {
            () if self.invoked() || !self.reached.contains(&Goal::Wand) => 0,
            () if self.gears_up() => {
                let up = self.strands() && self.lacks_bell();
                let down = self.lacks_bell() || !self.past_medusa();
                2 + u32::from(up) + u32::from(down)
            }
            () if relics.book => 1,
            () if relics.candelabrum => 2,
            () => 3,
        };
        // The Orb of Fate leaps for no scroll.
        let orb = if self.pack.items.iter().any(Item::leaps) { 2 } else { 0 };
        leaps.saturating_sub(orb + self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed))
    }

    /// How many scrolls of teleportation, and how many that confuse, it lacks for those.
    fn leap_lacks(&self) -> (u32, u32) {
        let due = self.leaps_due();
        let plain =
            self.pack.count(Kind::SCR_TELEPORTATION) - self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed);
        let dazes = self.pack.count(DAZE).saturating_sub(u32::from(self.found.dazing));
        let daze = if self.forgets() { 0 } else { due.saturating_sub(dazes) };
        (due.saturating_sub(plain), daze)
    }

    /// The sheets of a `pile` that become scrolls of charging while it gears up: what its leaps take stays, or the `batch` that takes it to its Quest and back,
    /// which is some of the same. Taken off one after the other they left a hero 4 of 17. Short of bodies, with one such scroll or none, four go into that all the
    /// same: a Caveman with 14 and seven sheets would have made none.
    pub fn charging_sheets(&self, pile: u32, batch: u32) -> u32 {
        const FIRST: u32 = 4;
        let short = self.fills() < 2 && !self.affords();
        let least = if short { pile.min(FIRST) } else { 0 };
        pile.saturating_sub(self.leap_sheets().max(batch)).max(least)
    }

    /// The scroll that it makes next for those leaps, and how many, once it has the Bell: what goes with one that it holds comes first. A sheet is no
    /// leap: 28 heroes of 100 came to the Valley with scrolls of teleportation and nothing that confuses.
    pub fn lacks_leap(&self) -> Option<(Kind, u32)> {
        if !self.gears_up() || self.lacks_bell() {
            return None;
        }
        match self.leap_lacks() {
            (0, 0) => None,
            (plain, daze) if daze > plain || plain == 0 => Some((DAZE, daze - plain.min(daze - 1))),
            (plain, 0) => Some((Kind::SCR_TELEPORTATION, plain)),
            // It leaves the sheets for what goes with them.
            (plain, _) => Some((Kind::SCR_TELEPORTATION, plain.min(self.pile().div_ceil(2)).max(1))),
        }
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
        match self.pile().saturating_sub(self.reserve()) {
            0 if self.fills() >= MANY => Some((Item::charges, 1)),
            0 if self.pile() > 1 => Some((Item::sound, 1)),
            // Copies make maps of their own.
            0 if self.pack.sum(Item::map) > 0 => Some((Item::map, 1)),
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
    /// ritual was at 304 s, and at 16 s for another from the same save.
    pub fn spares_cure(&self) -> bool {
        let scrolls = self.pack.sum(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed());
        scrolls > if self.invoked() { 0 } else { self.cursed_relics() }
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

    /// Whether it has the scroll that frees a relic. A Wizard's own was cursed as well.
    pub fn frees(&self) -> bool {
        self.pack.sum(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed()) > 0
    }

    /// Whether it has something to lift a curse with, or to make that of.
    pub fn may_lift(&self) -> bool {
        let sum = |is: fn(&Item) -> bool| self.pack.sum(is);
        let paper = sum(Item::sound) + sum(Item::spare) > 0 || self.fills() > 1;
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
    fn barters(&self, leap: bool) -> Option<(Kind, u32)> {
        const LEAP: u32 = 3;
        let bodies = self.pack.charges(Kind::WAN_POLYMORPH);
        if self.jinxed() {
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
        let hexed = !leap && bodies > 1 && self.hexed() && !self.frees() && !self.writes(Kind::SCR_REMOVE_CURSE);
        let kind = pair
            .next()
            .filter(|_| far)
            .or(hexed.then_some(Kind::SCR_REMOVE_CURSE))?;
        bound.then_some((kind, if far { 1 } else { n }))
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
    invoke::lift(g).await
}

impl State {
    /// Whether a cursed ring, or cursed gloves, keep the one that gives it bodies off its hand on the way up.
    pub fn bodiless(&self) -> bool {
        const BOTH: [Kind; 2] = [Kind::RIN_POLYMORPH, Kind::RIN_POLYMORPH_CONTROL];
        let ring = |i: &Item| i.kind.class() == Class::Ring && !BOTH.contains(&i.kind);
        let bars = |i: &Item| i.on() && i.cursed() && (ring(i) || i.slot() == Some(Slot::Gloves));
        let both = BOTH.into_iter().all(|k| self.pack.wearing(k));
        let has = |kind: Kind| self.pack.items.iter().any(|i| i.kind == kind);
        let climbs = self.ruleset.finds_gear && self.pack.relics().amulet;
        climbs && !both && BOTH.into_iter().all(has) && self.pack.items.iter().any(bars)
    }

    /// Whether it has what a blessed scroll of remove curse would spoil. By its curse a potion lifts it a level, and a scroll shows the portal of a plane
    /// to who has nothing to confuse itself with.
    fn dreads_cure(&self) -> bool {
        let gold = |i: &Item| i.is(Kind::SCR_GOLD_DETECTION, Bless::Cursed);
        self.pack.all().any(climb::lifts) || self.pack.all().any(gold) && self.dazes() == 0
    }

    /// The blessed scroll that frees all it carries, where a curse on the way up took two scrolls that it goes on by or a thing that it wears, or any
    /// where a cursed ring keeps the one that gives it bodies off. With the Amulet a cursed scroll of teleportation does nothing (`teleport.c`
    /// `level_tele`).
    pub fn freer(&self) -> Option<char> {
        const WORTH: u32 = 2;
        const GOES_BY: [Kind; 4] = [
            Kind::SCR_TELEPORTATION,
            Kind::SCR_MAGIC_MAPPING,
            Kind::SCR_CHARGING,
            Kind::POT_FULL_HEALING,
        ];
        let climbs = self.ruleset.finds_gear && self.pack.relics().amulet;
        let dazed = self.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        let reads = !dazed && self.hero.form.is_none_or(Form::hands);
        let bound = self.pack.sum(|i| i.cursed() && GOES_BY.contains(&i.kind));
        let on = |i: &Item| i.cursed() && (i.on() || i.worn.has(Worn::WIELDED)) && i.kind != Pack::STAYS;
        let due = climbs && reads && !self.dreads_cure() && (bound >= WORTH || self.pack.items.iter().any(on));
        let scroll = self.pack.find(|i| i.is(Kind::SCR_REMOVE_CURSE, Bless::Blessed));
        // One that is not blessed frees what is worn alone, and only its name tells that it is not.
        let tame = |i: &Item| i.name.contains("uncursed") || !self.dreads_cure();
        let plain = || {
            self.pack
                .find(|i| i.is(Kind::SCR_REMOVE_CURSE, Bless::Uncursed) && tame(i))
        };
        let frees = || plain().filter(|_| climbs && reads && self.bodiless());
        scroll.filter(|_| due).or_else(frees)?.letter
    }
}

/// Reads it. Says whether it did.
pub async fn free(g: &mut Game) -> Result<bool, Halt> {
    let shown = g.state.view.prompt.is_none() && g.state.view.status.is_some() && !g.state.view.engulfed;
    let Some(l) = g.state.freer().filter(|_| shown && !g.copy) else {
        return Ok(false);
    };
    let turn = g.state.hero.turn;
    g.keys(format!(r"r{l}\e")).await?;
    tracing::info!(said = ?g.state.view.messages, text = %g.state.progress().summary, "freed what it carries of its curses");
    Ok(g.state.hero.turn > turn)
}

/// Makes what it goes up with, a thing at a time. Says whether it did something.
pub async fn supply(g: &mut Game) -> Result<bool, Halt> {
    // Nobody lingers where Juiblex may come: what he has swallowed is deadly ill.
    if !g.state.brews() || g.state.may_be_swamp() && g.state.shifter().is_some() {
        return Ok(false);
    }
    // A scroll that frees its hand is worth any other, and a charge too: with that ring on it gets a body every hundred turns for none. A Samurai went up
    // eight levels in 148 s in his own body and the last of others, a charge and two scrolls in his pack.
    let binds = g.state.bodiless() && !g.state.dreads_cure();
    if binds && !g.state.frees() && !g.copy && g.state.found.brewed < VAIN {
        if g.state.writes(Kind::SCR_REMOVE_CURSE) && ink::write(g, Kind::SCR_REMOVE_CURSE).await? {
            return Ok(true);
        }
        let paper: Is = if g.state.pack.sum(Item::sound) > 0 {
            Item::sound
        } else {
            Item::spare
        };
        let zaps = g.state.shifter().is_some() && g.state.pack.sum(paper) > 0;
        if zaps && change(g, paper, 1, Kind::SCR_REMOVE_CURSE).await? {
            return Ok(true);
        }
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
    // At once: a Caveman set out with the scroll unread in four lines of six, and read it in none.
    let calm = !g.state.pressed(2) && !g.state.view.engulfed && g.state.view.prompt.is_none();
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
        if cancel(g).await? {
            return Ok(true);
        }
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
    let s = &g.state;
    let sum = |is: fn(&Item) -> bool| s.pack.items.iter().filter(|i| is(i)).map(|i| i.count).sum::<u32>();
    let bodies = s.pack.charges(Kind::WAN_POLYMORPH);
    let (water, lifts) = (sum(Item::water), sum(Item::lifts));
    let paper = s.blanks();
    if stock(g).await? || chart(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    // A zap down is a hole at once, where a pick takes twenty turns for each floor of Gehennom.
    let bores = |i: &Item| i.kind == Kind::WAN_DIGGING && i.spe <= 0 && !i.name.contains("unpaid");
    let sinks = s.reached.contains(&Goal::Bell) && !s.invoked() && s.digger().is_none() && !(leap && s.bears_up());
    let wand = s.pack.find(bores).and_then(|i| i.letter);
    let mapped = s.pack.holds(Kind::SCR_MAGIC_MAPPING) || !s.writes(Kind::SCR_MAGIC_MAPPING);
    let spare = s.fills() > 2 || bodies > 1 && mapped && s.charges();
    if let Some(l) = wand.filter(|_| sinks && spare) {
        return shape::charge(g, l).await.map(|()| true);
    }
    let pen = s.pack.find(|i| i.kind == Kind::MAGIC_MARKER).and_then(|i| i.letter);
    // Full again it writes three such scrolls for the one it takes, and a map tells the way to Vlad's stairs at once, where a look for
    // them took minutes.
    let kept = u32::from(if leap { paper < 2 } else { bodies < 3 });
    let refills = s.fills() > kept && (leap || paper > 1);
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
    let wants = [
        // The liches and the Wizard curse the relics, and the ritual fails.
        (Kind::SCR_REMOVE_CURSE, 1, booked && !s.invoked()),
        // The two that calm the priests of the Sanctum: nobody got through those without them.
        (Kind::SCR_TAMING, 1, priests),
        (Kind::SCR_CONFUSE_MONSTER, 1, priests && !leap),
        (Kind::SCR_MAGIC_MAPPING, 1, spare && charts),
        // Another two for the temple itself, where those that its priests call kill whoever came in.
        (Kind::SCR_TAMING, 2, priests && !leap),
        (Kind::SCR_CONFUSE_MONSTER, 2, priests && !leap),
        (Kind::SCR_REMOVE_CURSE, 1, up && lifts),
        (Kind::SCR_CONFUSE_MONSTER, 2, up && lifts),
        // The last paper is for the scroll of confuse monster beside the one of taming. With the Amulet the two wait till the sea lies behind it
        // ([`light`]).
        (TRAPS, 1, up && !(priests && leap) && !s.pack.relics().amulet),
        (DAZE, 1, up && !s.pack.relics().amulet),
    ];
    let next = wants
        .into_iter()
        .find(|(k, n, due)| *due && s.pack.count(*k) < *n && s.writes(*k));
    if let Some((kind, ..)) = next {
        return ink::write(g, kind).await;
    }
    if up { curse(g).await } else { Ok(false) }
}

impl State {
    /// Which of the two scrolls that show it the portals of the Planes it lacks and has the ink for, once no water is left on its way up: the moat
    /// of the Castle and Medusa's sea wash three scrolls in four blank (`trap.c` `water_damage`), and of 21 heroes on the Plane of Earth two held
    /// what to read there.
    pub fn lights(&self) -> Option<Kind> {
        // With bad Luck one that nobody has read is written 1 time in 570 (`rnd.c` `rnl`), and with the Amulet a point of that goes every 300 turns.
        const LAST: i16 = 4;
        /// Medusa lives no higher (`dungeon.lua`).
        const HIGHEST: u8 = 21;
        let medusa = self.dungeon.special("medusa").map_or(HIGHEST, |p| p.level);
        let above = self.in_branch(Branch::Doom) && self.hero.place.level < medusa;
        let lucky = self.luck() > -2 || self.depth() <= LAST;
        let kind = match () {
            () if !self.pack.holds(TRAPS) => TRAPS,
            // Whoever reads one that is cursed sees them (`read.c` `seffect_gold_detection`).
            () if self.pack.count_of(TRAPS, Bless::Cursed) == 0 && !self.pack.holds(DAZE) && self.dazes() == 0 => DAZE,
            () => return None,
        };
        (self.pack.relics().amulet && above && lucky && self.inks(kind)).then_some(kind)
    }

    /// The fountain that is least out of its way up.
    fn font(&self) -> Option<Square> {
        /// The squares that it goes aside for one.
        const ASIDE: u32 = 4;
        let level = self.level()?;
        let boulders = self.boulders();
        let reach = Reach::new(level, self.hero.at, &self.way(&boulders));
        let up = level.up().and_then(|up| Some((up, reach.cost(up)?)));
        let aside = |q: Square| {
            let cost = reach.cost(q)?;
            Some(up.map_or(cost, |(up, all)| (cost + u32::from(q.dist(up))).saturating_sub(all)))
        };
        let free = |q: &Square| {
            let new = !self.found.waters.contains(&(self.hero.place, *q));
            new && (*q == self.hero.at || self.monster_at(*q).is_none())
        };
        let all = level.squares(Terrain::Fountain).filter(free);
        let near = all.filter_map(|q| Some((aside(q)?, q))).min();
        near.filter(|(aside, _)| *aside <= ASIDE).map(|(_, q)| q)
    }
}

/// Writes what shows it the portals of the Planes, above Medusa's level and before all else that takes ink: of 26 heroes that came past the moat 14
/// had ink for it, and five of those a sheet. Says whether it did something.
pub async fn light(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    match s.lights().filter(|_| !g.copy && s.brews()) {
        Some(kind) if s.blanks() > 0 => ink::write(g, kind).await,
        Some(_) => rinse(g).await,
        None => Ok(false),
    }
}

/// Dips a scroll that it can do without into a fountain by the way, which leaves it blank whatever its Luck (`fountain.c` `dipfountain`). Copies
/// go there and dip first, as something may come out of the water. Says whether it has paper of it.
async fn rinse(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 16;
    let s = &g.state;
    let spare = |i: &&Item| {
        let used = i.blank() || i.charges() || [TRAPS, DAZE].contains(&i.kind);
        i.kind.class() == Class::Scroll && !used && !i.name.contains("unpaid")
    };
    // On cursed paper it writes one that wants no confused reader.
    let scroll = s.pack.items.iter().filter(spare).max_by_key(|i| (i.cursed(), i.old()));
    let Some((scroll, at)) = scroll.and_then(|i| i.letter).zip(s.font()) else {
        return Ok(false);
    };
    let (place, form) = (s.hero.place, s.hero.form);
    let set = g.copies(COPIES, "a fountain", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            walk(c, at, "a fountain").await?;
            c.keys(r"#dip\r").await?;
            c.answer("want to dip?", scroll).await?;
            c.answer(" into the fountain", "y").await?;
            Ok(())
        })
    });
    let judge = |t: &Tried<()>| {
        let s = &t.state;
        let came = t.out.is_ok() && !t.died() && s.view.prompt.is_none() && s.hero.place == place;
        if came && s.blanks() > 0 && s.pack.relics().amulet && s.hero.form == form {
            Verdict::Worth(s.hero.hp.into())
        } else {
            Verdict::Never
        }
    };
    if let Some(best) = set.best(judge).await {
        g.replay(best.log).await?;
    }
    let washed = g.state.blanks() > 0;
    if !washed {
        g.state.found.waters.push((place, at));
    }
    tracing::info!(washed, ?at, said = ?g.state.view.messages, text = %g.state.progress().summary, "a scroll into a fountain");
    Ok(washed)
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
    let found = s.dungeon.way_into(Branch::Vlad).is_some() && !s.invoked() && s.fills() == 0;
    let is: Is = if found { |i| i.sound() || i.map() } else { Item::sound };
    let sheets = s.pack.sum(is).saturating_sub(writes);
    let elsewhere = s.found.laid != Some(s.hero.place);
    // One sheet is worth the charge that the zap takes, and a wand bursts before it has used up so many scrolls.
    let most = if s.booked() { 4 } else { 2 };
    let least = if s.booked() || s.fills() == 0 { 1 } else { LEAST };
    // Short of bodies it makes more of them of what it can spare: heroes left for the Quest with nine old scrolls, two that charge and an empty wand.
    let more = s.fills() >= most && s.wants_bodies();
    // What armor left for a cursed relic goes for bodies only where no scroll is left that charges.
    let plated = s.reached.contains(&Goal::Wand) && s.found.plated > 0 && s.fills() > 0;
    let pile = match () {
        // What its armor wants of its paper it gets once there are bodies enough.
        // Nor do the scrolls that charge get what its leaps take, but for four sheets where it has one of those or none.
        () if s.gears_up() => s.charging_sheets(sheets, 0),
        () if more => sheets.saturating_sub(SPARE),
        () if plated => sheets.saturating_sub(s.withholds()),
        () => sheets,
    };
    let least = if more { 1 } else { least };
    // Nor does it make any for wands that can take no more: a hero whose wand had been charged seven times had 12,664 copies burst it, for 80 of the 98
    // seconds from Sokoban to Earth.
    let takes = s.shifter().is_some() && s.chargeable().is_some() && (s.found.scribed < VAIN || elsewhere);
    let due = takes && pile >= least && (s.fills() < most || more);
    if g.copy || !s.brews() || s.may_be_swamp() || s.hexed() && !s.frees() {
        return Ok(false);
    }
    // One zap may make what takes it on its way as well.
    if haul(g).await? {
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
    let s = &g.state;
    let all = batch.map_or(0, |(.., all)| all);
    let pile = match s.gears_up() {
        true => s.charging_sheets(sheets, all),
        false => pile - all.min(pile.saturating_sub(PLENTY)),
    };
    let bare = takes && s.fills() < most;
    if let Some((of, n)) = s.surplus().filter(|(_, n)| bare && *n > pile) {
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
    let raging = !s.hero.genocided.contains(&Species::MINOTAUR) && !s.pack.holds(Kind::SCR_GENOCIDE);
    let rich = s.pack.charges(Kind::WAN_POLYMORPH) > 1 && s.fills() > 0 && !s.pressed(1);
    if let Some((paper, n)) = s
        .sheets()
        .filter(|_| raging && rich && (s.found.charted < VAIN || elsewhere))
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

/// Makes the scroll that frees a relic, and then, from the Bell on, writes or makes those of its leaps down to the Book before its armor gets any paper. A
/// leap is worth three charges, and the last scroll that charges stays unread for it. Says whether it did something.
pub async fn outfit(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let bound = s.sets_out() || s.in_branch(Branch::Quest);
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    let calm = bound && hands && !s.pressed(2) && !s.in_shop() && s.brews();
    // With one charge left it reads the last scroll that charges.
    let least = match s.fills() {
        0 => 3,
        1 => 2,
        _ => 1,
    };
    let spare = |s: &State| s.shifter().is_some() && s.pack.charges(Kind::WAN_POLYMORPH) > least;
    // What takes it up to the Quest and back comes before that.
    let way = !s.lacks_way().is_empty() && s.batch().is_some();
    // A scroll that charges comes before all, as it is eight zaps.
    if calm && !g.copy && !way && spare(s) && s.fills() > 0 && s.cures_first() {
        return change(g, Item::sound, 1, Kind::SCR_REMOVE_CURSE).await;
    }
    let Some((kind, n)) = s.lacks_leap().filter(|_| calm && !g.copy) else {
        return Ok(false);
    };
    if haul(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    if s.writes(kind) {
        return ink::write(g, kind).await;
    }
    let tried = if kind == DAZE { s.found.brewed } else { s.found.flown };
    // A stack becomes one kind, and two stacks seldom the same.
    let n = n.min(s.stacks().into_iter().max().unwrap_or(0));
    if !spare(s) || n == 0 || tried >= VAIN {
        return Ok(false);
    }
    change(g, Item::sound, n, kind).await
}

/// On its way to the Castle it makes scrolls of enchant armor of its old and blank ones, by one zap of a wand of polymorph that it found: a stack stays a
/// stack, and what it does not read is paper to the next zap as before. [`loot::enchants`] keeps enough of it: of 217 heroes 63 had such a wand at Dlvl
/// 10, with 15 scrolls in the middle and four pieces of armor. With the Castle's wand its paper and its charges are for bodies, for leaps and for what
/// the ritual takes, and none is for points: of 80 heroes the 40 with three pieces of +3 came no further up with the Amulet than the 40 without. Says
/// whether it did something.
pub async fn plate(g: &mut Game) -> Result<bool, Halt> {
    /// It keeps ten on its way there, so with fewer there is little to read.
    const PAPER: u32 = 12;
    /// The pieces that gain two or three points each.
    const PIECES: usize = 3;
    /// Zaps on its way to the Castle.
    const TRIES: u8 = 2;
    /// With two left it asks the Castle's wand for no other.
    const CHARGES: u32 = 3;
    if Box::pin(coat(g)).await? || Box::pin(cobble(g)).await? {
        return Ok(true);
    }
    if g.state.reached.contains(&Goal::Wand) {
        return provide(g).await;
    }
    let s = &g.state;
    let plain = |i: &&Item| i.on() && i.slot().is_some() && i.spe < 2;
    let plain = s.pack.items.iter().filter(plain).count();
    // Cursed ones take away from its armor: heroes came to the Castle with one to three of them, and with nothing to read.
    let known = s.pack.sum(|i| i.kind == Kind::SCR_ENCHANT_ARMOR && !i.cursed()) > 0;
    let due = s.found.plated < TRIES && !known && !s.in_shop();
    let own = !s.hero.polymorphed && s.hero.form.is_none();
    let able = own && s.pile() >= PAPER && plain >= PIECES && !s.pressed(4);
    if g.copy || !due || !able || s.shifter().is_none() || !s.brews() {
        return Ok(false);
    }
    // Nobody has counted those of a wand that it found: four to eight, as a rule (`mkobj.c`).
    shape::sound(g).await?;
    if g.state.pack.charges(Kind::WAN_POLYMORPH) < CHARGES {
        return Ok(false);
    }
    // Ten stay unread, and are paper as before.
    let n = g.state.pile();
    change(g, Item::sound, n, Kind::SCR_ENCHANT_ARMOR).await
}

/// Makes the scrolls of its kit that it has yet to have before the Valley, one of one sheet each. Says whether it did something.
async fn provide(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let whole = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    // What takes it up to the Quest and back comes first.
    let way = !s.lacks_way().is_empty() && s.batch().is_some();
    let calm = !s.pressed(2) && !s.in_shop();
    let bound = s.sets_out() || s.in_branch(Branch::Quest);
    let rich = s.affords() && s.shifter().is_some() && s.brews();
    let due = !g.copy && whole && calm && bound && rich && !way && s.pile() > s.leap_sheets();
    match s.lacks_kit().filter(|_| due) {
        Some(kind) => change(g, Item::sound, 1, kind).await,
        None => Ok(false),
    }
}

impl State {
    /// Whether it writes scrolls of enchant armor now, for no charge: before the Valley, with its wishes granted, a piece of light armor that one does
    /// good, and more old and blank sheets than its next leap and two scrolls that charge take.
    pub fn inks_armor(&self) -> bool {
        const KIND: Kind = Kind::SCR_ENCHANT_ARMOR;
        let bound = self.sets_out() || self.in_branch(Branch::Quest);
        let short = |i: &Item| i.on() && loot::clings(i) && i.spe < BEST;
        let unread = |i: &Item| i.kind == KIND && !i.cursed();
        let kept = self.leap_sheets() + LEAST.saturating_sub(self.fills());
        let due = self.gears_up() && bound && self.affords() && self.inks(KIND) && self.pile() > kept;
        due && self.pack.items.iter().any(short) && !self.pack.items.iter().any(unread)
    }
}

/// Writes a scroll of enchant armor, which [`loot::enchants`] reads next, or washes old ones to write on. Half of all heroes hold a marker at the
/// Castle's wand, with ink for four in the middle, and wrote none: they went into the Valley with the ink, and what paper was left was not blank. Says
/// whether it did something.
pub async fn inscribe(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let reads = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    if g.copy || !reads || !s.inks_armor() || !s.brews() || s.pressed(2) || s.in_shop() {
        return Ok(false);
    }
    if s.writes(Kind::SCR_ENCHANT_ARMOR) {
        return ink::write(g, Kind::SCR_ENCHANT_ARMOR).await;
    }
    wash(g).await
}

/// Makes a scroll that confuses for the reader of those of enchant armor, of one sheet that is for nothing else, or of one of three of those. Says
/// whether it did something.
pub(super) async fn dazer(g: &mut Game) -> Result<bool, Halt> {
    const ARMOR: Kind = Kind::SCR_ENCHANT_ARMOR;
    const MANY: u32 = 3;
    let s = &g.state;
    let sheet: Is = |i| i.sound() && i.kind != ARMOR;
    let own: Is = |i| i.sound() && i.kind == ARMOR;
    let is = match () {
        () if s.pack.sum(sheet) > s.withholds() + s.leap_sheets() => sheet,
        () if s.pack.sum(own) >= MANY => own,
        () => return Ok(false),
    };
    // The last charge is a body, and in its own it takes one more to read.
    let reader = u32::from(s.hero.form.is_none() && !s.morphs());
    let spare = s.fills() > 0 || s.pack.charges(Kind::WAN_POLYMORPH) > 1 + reader;
    let spare = spare && (s.invoked() || s.affords());
    if !spare || s.shifter().is_none() || !s.brews() {
        return Ok(false);
    }
    g.state.found.tempers += 1;
    let had = g.state.pack.count(Kind::SCR_CONFUSE_MONSTER);
    let went = change(g, is, 1, Kind::SCR_CONFUSE_MONSTER).await?;
    g.state.found.dazing = g.state.pack.count(Kind::SCR_CONFUSE_MONSTER) > had;
    Ok(went)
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
    /// The one of the two scrolls of its way up that it makes next of one old sheet, by a zap each, where [`haul`] found them not in one. A leap of its
    /// own costs two sheets and two charges, and the wish that it saves brings two scrolls that charge on the average.
    pub fn makes_leap(&self) -> Option<Kind> {
        /// With fewer sheets, and fewer than two scrolls that charge, those are worth as much as the wish where it lacks both.
        const SHEETS: u32 = 4;
        /// What the zaps leave it: a body to read in, and one more.
        const LEFT: u32 = 2;
        const TRIES: u8 = 2;
        let lacks: Vec<Kind> = PAIR.into_iter().filter(|k| !self.pack.holds(*k)).collect();
        let n = lacks.len() as u32;
        let paper = if n > 1 && self.fills() < LEAST { SHEETS } else { n };
        // One of them goes into the wand of wishing.
        let fills = self.fills().saturating_sub(u32::from(self.recharges()));
        let bodies = self.pack.charges(Kind::WAN_POLYMORPH) + EACH_FILL * fills;
        let wand = self.shifter().is_some() || fills > 0 && self.takes_charge(Kind::WAN_POLYMORPH, 0).is_some();
        let able = wand && bodies >= n + LEFT;
        let vain = self.found.flown.max(self.found.brewed) >= TRIES;
        let due = self.strands() && !self.bears_up() && self.pile() >= paper && able && !vain;
        lacks.first().copied().filter(|_| due)
    }
}

/// Finds its way up past Medusa's level without a wish: among the scrolls that it does not know, by its ink, or by a zap at an old sheet for each of
/// the two that take it there. Says whether it did something.
pub async fn spares_wish(g: &mut Game) -> Result<bool, Halt> {
    if g.copy || g.state.view.prompt.is_some() || g.state.view.engulfed {
        return Ok(false);
    }
    if jump::tell(g).await? || knows(g).await? {
        return Ok(true);
    }
    if !g.state.brews() || g.state.may_be_swamp() {
        return Ok(false);
    }
    // A scroll takes some ten turns to write, and a zap four: a Healer with a xorn beside her came out of the one with 15 of her 92 HP.
    if !g.state.pressed(1) && jump::write(g).await? {
        return Ok(true);
    }
    let Some(kind) = g.state.makes_leap() else {
        return Ok(false);
    };
    if g.state.shifter().is_none()
        && let Some(wand) = g.state.takes_charge(Kind::WAN_POLYMORPH, 0)
    {
        shape::charge(g, wand).await?;
        return Ok(g.state.shifter().is_some());
    }
    change(g, Item::sound, 1, kind).await
}

/// Has copies read each scroll that it does not know, for one of the two that take it up. Says whether one is.
async fn knows(g: &mut Game) -> Result<bool, Halt> {
    const EACH: usize = 3;
    const MOST: usize = 32;
    let s = &g.state;
    let new = |i: &&Item| {
        let own = i.kind.class() == Class::Scroll && i.kind.is_unknown() && !i.name.contains("unpaid");
        own && !s.found.sampled.contains(&i.id)
    };
    let all: Vec<(u32, char)> = (s.pack.items.iter().filter(new))
        .filter_map(|i| Some((i.id, i.letter?)))
        .collect();
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    if all.is_empty() || !hands || s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0)) {
        return Ok(false);
    }
    let wand = s.chargeable().unwrap_or('-');
    let each = all.clone();
    let set = g.copies((EACH * all.len()).min(MOST), "what a scroll is", move |i, c| {
        let (_, l) = each[i % each.len()];
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            match reveals(c, l, wand).await {
                Err(Halt::Refused(Refusal::Fishes)) => Ok((l, Some(Kind::SCR_TELEPORTATION))),
                kind => Ok((l, kind?)),
            }
        })
    });
    let mut found = Vec::new();
    let _ = set
        .best(|t: &Tried<(char, Option<Kind>)>| {
            if let Ok((l, Some(kind))) = t.out {
                found.push((l, kind));
            }
            Verdict::Never
        })
        .await;
    g.state.found.sampled.extend(all.iter().map(|(id, _)| *id));
    for (l, kind) in &found {
        learn(g, &[*l], |i| i.kind = *kind);
    }
    tracing::info!(stacks = all.len(), ?found, text = %g.state.progress().summary, "what its unknown scrolls are");
    Ok(found.iter().any(|(_, k)| PAIR.contains(k)))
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
/// whether one saw it.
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
    let (mut tried, mut died) = (0, 0);
    for n in 0..sets {
        let stacks = stacks.clone();
        let set = g.copies_from(n * COPIES, COPIES, "the square read", move |i, c| {
            let stacks = stacks.clone();
            Box::pin(async move {
                c.copy = true;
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
            if t.state.feels() {
                return Verdict::Take;
            }
            let end = format!("{:?} {}", t.out, t.state.view.messages.last().map_or("", |m| m));
            *ends.entry(end.chars().take(80).collect()).or_default() += 1;
            Verdict::Never
        };
        set.best(judge).await;
        g.hear();
        if g.state.feels() || 4 * died > 3 * tried {
            break;
        }
    }
    let found = g.state.feels();
    tracing::info!(found, lacks, stacks = stacks.len(), tried, died, ?ends, text = %g.state.progress().summary, "copies read for the square");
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
            c.keys(format!("r{l}")).await?;
            settle(c).await?;
            if c.state.feels() {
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
    let ready = |s: &State| {
        let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
        let able = shown && !s.hero.is(Conditions::BLIND) && s.hero.form.is_none_or(Form::hands);
        able && !s.feels() && s.dungeon.vibrating() == Some(s.hero.place)
    };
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
        let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
        let able = shown && !s.hero.is(Conditions::BLIND) && s.hero.form.is_none_or(Form::hands);
        if !able || s.feels() || s.dungeon.vibrating() != Some(s.hero.place) {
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
    let untried = s.found.charted < VAIN || s.found.laid != Some(s.hero.place);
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
    if g.state.found.laid != here {
        let f = &mut g.state.found;
        (f.laid, f.scribed, f.charted) = (here, 0, 0);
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
    let (mut lays, mut sheets) = (Vec::new(), Vec::new());
    for i in stacks {
        let few = i.count.min(n);
        n -= few;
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
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let died = AtomicUsize::new(0);
    // Those that could make nothing whatever their dice, and whether the pile came out as the right scroll and cursed.
    let (barred, hexed) = (AtomicUsize::new(0), AtomicBool::new(false));
    let was = g.state.hero.polymorphed;
    let mut judge = |t: &Tried<Made>| match &t.out {
        Ok(_) if warps(was, &t.state) => Verdict::Never,
        // No other makes more.
        Ok(made) if made.count >= laid && !t.died() => Verdict::Take,
        Ok(made) if made.count > 0 && !t.died() => Verdict::Worth(made.count.into()),
        Ok(made) => {
            empty |= made.empty;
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
            *ends.entry(new.to_owned()).or_default() += 1;
            Verdict::Never
        }
        Err(halt) => {
            died.fetch_add(usize::from(matches!(halt, Halt::Over(_))), Ordering::Relaxed);
            *ends.entry(format!("{halt:?}").chars().take(80).collect()).or_default() += 1;
            Verdict::Never
        }
    };
    let mut best = None;
    // Most copies that write for dice of their own while something strikes them die of it.
    // One stack in 16 becomes enchant armor, and one in 67 charges.
    let few = g.state.pressed(1) || to == Kind::SCR_ENCHANT_ARMOR && !g.state.gears_up();
    let sets = if few { 2 } else { SETS };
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
        // A stack of one that came right is one scroll, and the whole pile lies there but once.
        if whole
            || best.as_ref().is_some_and(|(worth, _)| 2 * worth >= i64::from(laid))
            || 4 * died.load(Ordering::Relaxed) > 3 * (n + COPIES)
            || 2 * barred.load(Ordering::Relaxed) > n + COPIES
            || hexed.load(Ordering::Relaxed)
        {
            break;
        }
    }
    let Some((made, log)) = best.and_then(|(_, t)| Some((t.out.ok()?, t.log))) else {
        tracing::info!(%to, empty, laid, ?spoiled, ?ends, "no copy made it");
        g.state.found.paws = ends
            .keys()
            .any(|e| e.contains("able to zap anything in your current form"));
        // Nobody told it which of its paper is cursed: a Monk laid the same seven sheets three times.
        // Only what is cursed alike comes back as one stack, so one of the whole pile tells of every sheet in it: a Rogue laid the same two single
        // sheets again and again for five minutes.
        let all = spoiled.contains(&laid);
        for (id, _) in sheets.iter().filter(|(_, few)| all || spoiled.contains(few)) {
            g.state.pack.learn(|i| {
                if i.id == *id {
                    i.bless = Bless::Cursed;
                }
            });
        }
        if empty {
            g.state.pack.learn(|i| {
                if i.kind == Kind::WAN_POLYMORPH {
                    i.spe = 0;
                }
            });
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
    if !able || s.found.piles >= PILES || !s.chooses() {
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
    // An empty one gives a last charge to who wrests it, and that takes an arch-lich over the Astral Plane: a Valkyrie laid two down here, and
    // stood there for 184 s with nothing to teleport by.
    let hop = s.pack.find(|i| i.kind == Kind::WAN_TELEPORTATION).map(|i| i.id);
    let kept = |i: &Item| match i.kind {
        Kind::WAN_POLYMORPH
        | Kind::WAN_WISHING
        | Kind::WAN_DEATH
        | Kind::WAN_SLEEP
        | Kind::WAN_COLD
        | Kind::WAN_FIRE => true,
        Kind::WAN_TELEPORTATION => i.spe != 0 || hop == Some(i.id),
        Kind::WAN_DIGGING | Kind::WAN_LIGHTNING => i.spe != 0,
        Kind::WAN_SPEED_MONSTER => s.hastens_by(i),
        // They open the Sanctum's hidden doors.
        Kind::WAN_STRIKING | Kind::WAN_OPENING | Kind::WAN_SECRET_DOOR_DETECTION => i.spe != 0,
        Kind::MAGIC_MARKER | Kind::UNICORN_HORN | Kind::CANDELABRUM_OF_INVOCATION | Kind::BELL_OF_OPENING => true,
        k if k.digs() => holes < 2 && !s.invoked(),
        Kind::SCR_TAMING | Kind::SCR_CONFUSE_MONSTER | Kind::SCR_CHARGING | Kind::SCR_GENOCIDE => true,
        // On the way up copies read it on every level, and with none the Amulet's wish goes on that.
        Kind::SCR_MAGIC_MAPPING => true,
        // An arch-lich reads them in the Sanctum: a Valkyrie lost three to a pile for this right above it, and none of her next 768 copies teleported.
        Kind::SCR_TELEPORTATION => true,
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
    let any =
        |i: &Item| i.kind.class() == Class::Wand && !kept.contains(&i.kind) && i.spe != 0 && !i.name.contains("unpaid");
    // The one that makes it fast on the way up goes for this only where no other is left.
    let others = s.pack.items.iter().any(|i| any(i) && !s.hastens_by(i));
    let old = letters(&|i| any(i) && !(others && s.hastens_by(i)));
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
    // An empty one still has a last charge, which copies in there wrest.
    let worth = if temple { 0 } else { LEAST };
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
    let due = s.pack.charges(Kind::WAN_POLYMORPH) > least && s.pack.charges(Kind::WAN_TELEPORTATION) == 0;
    // Where no old one has a charge, another empty one is no better than what it holds.
    let full = s.pack.items.iter().any(|i| {
        i.kind.class() == Class::Wand && i.spe != 0 && i.kind != Kind::WAN_POLYMORPH && (temple || !s.hastens_by(i))
    });
    let due = due && (full || !temple || !s.pack.holds(Kind::WAN_TELEPORTATION));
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
    // The one that makes it fast goes for the leap into the temple alone, where no other has a charge.
    let others = s.pack.items.iter().filter(old).any(|i| i.spe != 0 && !s.hastens_by(i));
    let old = |i: &&Item| old(i) && !(s.hastens_by(i) && (others || !temple));
    let fullest = s.pack.items.iter().filter(old).max_by_key(|i| i.spe).map(|i| i.id);
    let lays: Vec<String> = (s.pack.items.iter().filter(old))
        .filter(|i| !steps || Some(i.id) == fullest)
        .filter_map(|i| i.letter)
        .map(|l| format!("d{l}"))
        .collect();
    if lays.is_empty() {
        return Ok(false);
    }
    g.state.found.wings += 1;
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let mut judge = |t: &Tried<Option<(char, i16, usize)>>| {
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
        if set.better(&mut best, &mut judge).await {
            break;
        }
    }
    let Some(((l, charges, steps), log)) = best.and_then(|(_, t)| Some((t.out.ok()??, t.log))) else {
        tracing::info!(?lays, ?ends, "no copy made wings");
        // Not a turn has passed, and the dice of the next sets are the same: a Knight's 768 copies came to the same ends twice, for 72 s.
        if steps {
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
        // One of each of these opens or finds a door. Each charge of one that makes it fast is for the way up.
        const ONE: [Kind; 3] = [Kind::WAN_STRIKING, Kind::WAN_OPENING, Kind::WAN_SECRET_DOOR_DETECTION];
        let full = |i: &&Item| i.kind.class() == Class::Wand && i.spe != 0 && !i.name.contains("unpaid");
        let twin = |i: &Item| {
            let same = |o: &Item| o.kind == i.kind && o.id < i.id && o.spe != 0;
            ONE.contains(&i.kind) && self.pack.items.iter().any(same)
        };
        let idle = |i: &&Item| match i.kind {
            // Its copies zapped it and learned nothing (`loot::names_wands`), which no good one lets them do.
            k if k.is_unknown() => self.found.tried.contains(&i.id),
            Kind::WAN_MAKE_INVISIBLE => self.found.veiled || self.hero.invisible,
            Kind::WAN_SPEED_MONSTER => !self.hastens_by(i),
            k => IDLE.contains(&k.info().name) || twin(i),
        };
        let all = self.pack.items.iter().filter(full).filter(idle);
        all.filter_map(|i| i.letter).collect()
    }
}

impl State {
    /// The magic cloak that it has on, where a zap may make the one that keeps magic off of it, and nothing it has on or carries does that. Of a plain one it
    /// becomes that next to never: a zap keeps magic armor magic (`zap.c` `poly_obj`).
    pub fn coat(&self) -> Option<&Item> {
        const MAGIC: [&str; 6] = [
            "elven cloak",
            "robe",
            "alchemy smock",
            "cloak of protection",
            "cloak of invisibility",
            "cloak of displacement",
        ];
        const FADED: [&str; 2] = ["faded pall", "apron"];
        let coat = self.pack.armor(Slot::Cloak).filter(|i| !i.cursed())?;
        let magic = MAGIC.contains(&coat.kind.info().name) || FADED.contains(&coat.look.as_str()) || coat.nameless();
        let safe = self.has(Prop::MagicResistance) || self.pack.holds(Kind::CLOAK_OF_MAGIC_RESISTANCE);
        (magic && !safe && self.gears_up()).then_some(coat)
    }
}

impl Item {
    /// Whether it is a cloak that nobody has named, and looks as the one that keeps magic off may.
    fn nameless(&self) -> bool {
        self.kind.is_unknown() && Kind::CLOAK_OF_MAGIC_RESISTANCE.may_look(&self.look)
    }
}

/// Makes the cloak that keeps magic off of the magic one that it has on, by one zap. It keeps its enchantment, falls whole off a body that is too large,
/// and goes on again. It is 6 in 1,000 of all armor and some 14 of what magic armor becomes, so copies zap, and put on what came of it. The hero zaps only
/// as one did that has it. Says whether it did something.
pub async fn coat(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    const TRIES: u8 = 2;
    let s = &g.state;
    let Some((coat, name)) = s.coat().and_then(|i| Some((i.letter?, i.name.clone()))) else {
        return Ok(false);
    };
    // The last charge is a body. At the Castle's wand the paper is there still that makes it more of them.
    let spare = s.shifter().is_some() && (s.pack.charges(Kind::WAN_POLYMORPH) > 1 || s.charges());
    let spare = spare && (s.affords() || s.pile() > s.leap_sheets() + LEAST);
    let dresses = s.hero.form.map_or(!s.hero.polymorphed, Form::dresses);
    let free = s.brews() && !s.pressed(1) && !s.in_shop() && !s.hero.below(40);
    if g.copy || !spare || !dresses || !free || s.found.coats >= TRIES {
        return Ok(false);
    }
    // The one that it has on may be it: nothing says so but that it goes on without a word.
    if s.pack.letter(coat).is_some_and(Item::nameless) {
        let set = g.copies(1, "a cloak without a name", move |_, c| {
            Box::pin(async move {
                c.copy = true;
                Ok(takes_off(c, coat).await? && goes_on(c, coat).await?)
            })
        });
        let is = |t: &Tried<bool>| match t.out {
            Ok(true) => Verdict::Take,
            _ => Verdict::Never,
        };
        if set.best(is).await.is_some() {
            learn(g, &[coat], |i| i.kind = Kind::CLOAK_OF_MAGIC_RESISTANCE);
            tracing::info!(%name, text = %g.state.progress().summary, "its cloak keeps magic off");
            return Ok(false);
        }
    }
    if let Some(went) = to_floor(g).await? {
        return Ok(went);
    }
    g.state.found.coats += 1;
    let had: Vec<u32> = (g.state.pack.items.iter().filter(|i| i.letter != Some(coat)))
        .map(|i| i.id)
        .collect();
    let (was, hp, began) = (g.state.hero.polymorphed, g.state.hero.hp, g.clock.now());
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let mut judge = |t: &Tried<Option<char>>| {
        let worn = t.state.pack.armor(Slot::Cloak);
        let end = match &t.out {
            Ok(Some(_)) => "it".to_owned(),
            Ok(None) => worn.map_or_else(|| "bare".to_owned(), |i| i.kind.to_string()),
            Err(Halt::Over(_)) => "died".to_owned(),
            Err(_) => "stopped".to_owned(),
        };
        *ends.entry(end).or_default() += 1;
        match t.out {
            Ok(Some(_)) if !t.died() && !warps(was, &t.state) && 2 * t.state.hero.hp >= hp => Verdict::Take,
            _ => Verdict::Never,
        }
    };
    let (mut best, mut sets) = (None, 0);
    while sets < SETS && best.is_none() {
        let had = had.clone();
        let set = g.copies_from(sets * COPIES, COPIES, "another cloak", move |i, c| {
            let had = had.clone();
            Box::pin(async move {
                c.copy = true;
                recut(c, i, coat, &had).await
            })
        });
        best = set.best(&mut judge).await;
        sets += 1;
    }
    let ms = g.clock.now().saturating_sub(began).as_millis();
    let Some((letter, log)) = best.and_then(|t| Some((t.out.ok()??, t.log))) else {
        tracing::info!(%name, sets, ms, ?ends, text = %g.state.progress().summary, "no copy made the cloak that keeps magic off");
        return Ok(true);
    };
    let same = g.replay(log).await?;
    g.state.mars();
    if same {
        learn(g, &[letter], |i| i.kind = Kind::CLOAK_OF_MAGIC_RESISTANCE);
    }
    let on = g.state.has(Prop::MagicResistance);
    tracing::info!(%name, same, on, sets, ms, ?ends, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a cloak that keeps magic off");
    Ok(true)
}

/// One copy's zap at its cloak, and what it puts on after that: the letter of the one that keeps magic off, if it is that.
async fn recut(c: &mut Game, i: usize, coat: char, had: &[u32]) -> Result<Option<char>, Halt> {
    if !takes_off(c, coat).await? {
        return Ok(None);
    }
    // What it writes in the dust comes last, as for any other pile.
    let writes = c.state.writes_here();
    if !writes {
        shifted(c, i).await?;
    }
    lay(c, &[coat]).await?;
    // Nor does it zap at what it could not lay down.
    if c.state.pack.letter(coat).is_some() {
        return Ok(None);
    }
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
    let new = |i: &Item| i.slot() == Some(Slot::Cloak) && !had.contains(&i.id);
    let Some(new) = c.state.pack.find(new).and_then(|i| i.letter) else {
        return Ok(None);
    };
    Ok(goes_on(c, new).await?.then_some(new))
}

/// The zaps at a magic piece for speed boots that copies try in one game.
const COBBLES: u8 = 2;

impl State {
    /// Whether it has the Castle's wand and no speed boots.
    pub fn unshod(&self) -> bool {
        self.gears_up() && !self.pack.holds(Kind::SPEED_BOOTS)
    }

    /// The magic piece of its armor that a zap may make speed boots of, 28 of 1,000 where of a plain one it is fewer than one, as a zap keeps magic armor
    /// magic (`zap.c` `poly_obj`): boots first, as they make room for those. Its cloak is for the one that keeps magic off ([`State::coat`]).
    pub fn leather(&self) -> Option<&Item> {
        const MAGIC: [&str; 15] = [
            "kicking boots",
            "jumping boots",
            "elven boots",
            "water walking boots",
            "fumble boots",
            "gauntlets of dexterity",
            "gauntlets of fumbling",
            "shield of drain resistance",
            "shield of shock resistance",
            "helm of brilliance",
            "helm of caution",
            "helm of opposite alignment",
            "helm of telepathy",
            "dunce cap",
            "cornuthaum",
        ];
        // The looks of magic boots, and those of gloves and shields of which more than half are magic. On its feet speed boots have told their name.
        const LOOKS: [&str; 12] = [
            "combat boots",
            "jungle boots",
            "hiking boots",
            "mud boots",
            "buckled boots",
            "riding boots",
            "snow boots",
            "old gloves",
            "padded gloves",
            "riding gloves",
            "fencing gloves",
            "wooden shield",
        ];
        let magic = |i: &&Item| match i.kind.is_unknown() {
            true => i.on() && LOOKS.iter().any(|l| i.look == *l || i.name.contains(l)),
            false => MAGIC.contains(&i.kind.info().name),
        };
        let free = |i: &&Item| {
            let armor = i.kind.class() == Class::Armor && i.artifact.is_none();
            armor && !i.cursed() && i.letter.is_some() && !i.name.contains("unpaid")
        };
        let bound = self.pack.armor(Slot::Boots).is_some_and(Item::cursed);
        let pieces = self.pack.items.iter().filter(free).filter(magic);
        let best = pieces.max_by_key(|i| (i.slot() == Some(Slot::Boots), !i.kind.is_unknown(), !i.on(), i.spe));
        best.filter(|_| self.unshod() && !bound && self.found.cobbled < COBBLES)
    }

    /// Whether speed boots are worth a wish: it has none, and no zap makes them.
    pub fn wants_boots(&self) -> bool {
        self.unshod() && self.leather().is_none()
    }
}

/// Makes speed boots of a magic piece of its armor, by one zap: copies zap, and put on what came of it, which tells its name as it goes on. The hero
/// zaps only as one did that has them on. Says whether it did something.
pub async fn cobble(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    let s = &g.state;
    let Some((piece, name)) = s.leather().and_then(|i| Some((i.letter?, i.name.clone()))) else {
        return Ok(false);
    };
    // The last charge is a body, and others are left above what the way to the ritual takes, or the paper that makes them.
    let spare = s.shifter().is_some() && s.pack.charges(Kind::WAN_POLYMORPH) > 1;
    let spare = spare && (s.affords() || s.pile() > s.leap_sheets() + LEAST);
    let dresses = s.hero.form.map_or(!s.hero.polymorphed, Form::dresses);
    let free = s.brews() && !s.pressed(1) && !s.in_shop() && !s.hero.below(40);
    // Under a wand's speed they say nothing as they go on (`do_wear.c` `Boots_on`).
    if g.copy || !spare || !dresses || !free || s.found.hasted > s.hero.turn {
        return Ok(false);
    }
    if let Some(went) = to_floor(g).await? {
        return Ok(went);
    }
    g.state.found.cobbled += 1;
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let (was, hp, began) = (g.state.hero.polymorphed, g.state.hero.hp, g.clock.now());
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() && !warps(was, &t.state) && 2 * t.state.hero.hp >= hp => Verdict::Take,
        _ => Verdict::Never,
    };
    let (mut best, mut sets) = (None, 0);
    while sets < SETS && best.is_none() {
        let had = had.clone();
        let set = g.copies_from(sets * COPIES, COPIES, "a zap for boots", move |i, c| {
            let had = had.clone();
            Box::pin(async move {
                c.copy = true;
                shoe(c, i, piece, &had).await
            })
        });
        best = set.best(judge).await;
        sets += 1;
    }
    let ms = g.clock.now().saturating_sub(began).as_millis();
    let made = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
        g.state.mars();
    }
    let on = g.state.pack.wearing(Kind::SPEED_BOOTS);
    tracing::info!(%name, made, on, sets, ms, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "speed boots by a zap");
    Ok(true)
}

/// One copy's zap at that piece. Says whether it has speed boots on after it.
async fn shoe(c: &mut Game, i: usize, piece: char, had: &[u32]) -> Result<bool, Halt> {
    if !takes_off(c, piece).await? {
        return Ok(false);
    }
    // What it writes in the dust comes last, as for any other pile.
    let writes = c.state.writes_here();
    if !writes {
        shifted(c, i).await?;
    }
    lay(c, &[piece]).await?;
    if c.state.pack.letter(piece).is_some() {
        return Ok(false);
    }
    if writes {
        dusted(c, i).await?;
    }
    let Some(wand) = c.state.shifter() else {
        return Ok(false);
    };
    c.keys(format!("z{wand}")).await?;
    if c.state.view.prompt.is_none() {
        return Ok(false);
    }
    c.keys(">").await?;
    take_up(c).await?;
    let new = |i: &Item| i.slot() == Some(Slot::Boots) && !had.contains(&i.id);
    let Some(new) = c.state.pack.find(new).and_then(|i| i.letter) else {
        return Ok(false);
    };
    if let Some(old) = c.state.pack.armor(Slot::Boots).and_then(|i| i.letter)
        && !takes_off(c, old).await?
    {
        return Ok(false);
    }
    goes_on(c, new).await?;
    Ok(c.state.pack.wearing(Kind::SPEED_BOOTS))
}

/// How often it begins again to take a cloak off or put it on, where somebody who comes into view breaks that off.
const CLASPS: usize = 3;

/// Takes the cloak off. Says whether it is.
async fn takes_off(c: &mut Game, l: char) -> Result<bool, Halt> {
    let on = |c: &Game| c.state.pack.letter(l).is_some_and(Item::on);
    for _ in 0..CLASPS {
        if on(c) {
            c.keys(format!(r"T{l}\e")).await?;
        }
    }
    Ok(!on(c))
}

/// Puts the cloak on, and says whether it is the one that keeps magic off. Each of the three others that look like it tells what it is as it goes on, to one that
/// sees himself (`do_wear.c` `Cloak_on`), and that one never does.
async fn goes_on(c: &mut Game, l: char) -> Result<bool, Halt> {
    let shows = !c.state.hero.invisible && !c.state.hero.is(Conditions::BLIND) && !c.state.view.engulfed;
    let on = |c: &Game| c.state.pack.letter(l).is_some_and(Item::on);
    for _ in 0..CLASPS {
        if !on(c) {
            c.keys(format!(r"W{l}\e")).await?;
        }
    }
    let is = |i: &Item| i.kind == Kind::CLOAK_OF_MAGIC_RESISTANCE || shows && i.nameless();
    Ok(on(c) && c.state.pack.letter(l).is_some_and(is))
}

/// Makes wands that dig, teleport or put to sleep of its idle ones by one zap at them all, before it wishes for any: 40 in 1,000 dig, 45 teleport and 50
/// put to sleep (`objects.h`), and one in three breaks. Of heroes with the Castle's wand 22 in 47 wished for one that digs, and carried three or
/// four of no use. Copies engrave with each new one and zap it, and the hero goes on as the one that got the most. Says whether it did something.
pub async fn rearm(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    const TRIES: u8 = 2;
    /// Fewer bring too little for the charge.
    const FEWEST: usize = 2;
    /// A full wand that digs and one that teleports, for a hero with neither.
    const GOOD: i64 = 240;
    let s = &g.state;
    let old = s.idle_wands();
    // The next one is the ring's, and the last a body.
    let spare = s.pack.charges(Kind::WAN_POLYMORPH) > 2 || s.shifter().is_some() && s.charges();
    if g.copy || !spare || old.len() < FEWEST || s.found.rearmed >= TRIES || !s.brews() || s.pressed(1) {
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
        if best.as_ref().is_some_and(|(worth, _)| *worth >= GOOD) {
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
    // Speed boots do for good what a wand of speed monster does for some 62 turns a charge.
    let shod = c.state.pack.holds(Kind::SPEED_BOOTS);
    let hasty = holds(&c.state, &[Kind::WAN_SPEED_MONSTER]);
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
                let speeds = says(c, "suddenly moving") || says(c, "get new energy");
                // The Castle bars it, and says so.
                let hops = warped(c, (place, at)).await?;
                let kinds = [(speeds, Kind::WAN_SPEED_MONSTER), (hops, Kind::WAN_TELEPORTATION)];
                let told = kinds.into_iter().find(|(is, _)| *is).map(|(_, k)| k);
                kind = known(c).or(told);
                used += 1;
            }
            settle(c).await?;
        }
        // What a full one is worth for each charge, and what the first of its kind is besides.
        let (each, first) = match kind {
            Some(Kind::WAN_DIGGING) => (10, if digs { 0 } else { 60 }),
            Some(Kind::WAN_TELEPORTATION) => (10, if hops { 0 } else { 60 }),
            // It is worth the first digging wand and more.
            Some(Kind::WAN_SPEED_MONSTER) if !shod => (10, if hasty { 0 } else { 100 }),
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
    let judge = |t: &Tried<()>| match t.out {
        Ok(()) if !t.died() => Verdict::Worth(i64::from(t.state.hero.hp) - t.state.harm()),
        _ => Verdict::Never,
    };
    let Some(best) = set.best(judge).await else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    tracing::info!(crowd, left = g.state.foes_in(5).count(), foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a crowd calmed");
    Ok(true)
}

impl State {
    /// What the crowd within five squares may cost, in HP. A marilith's six arms cost more than a bat.
    pub fn harm(&self) -> i64 {
        let hits = self
            .foes_in(5)
            .filter_map(|m| m.species)
            .map(|m| 10 + i64::from(m.info().hit).min(60));
        hits.sum()
    }

    /// The keys by which it reads the next of the two in the temple itself, where they reach the insects that its priests call and the high priest, who
    /// fails to resist three times in ten, and in Orcus' town, whose shades and zombies never resist, and he always does. There a potion confuses it as
    /// well, in its own body too.
    pub fn soothes_by(&self) -> Option<String> {
        let town = climb::in_town(self);
        let crowd = if town { 2 } else { 3 };
        let hidden = self.view.prompt.is_some() || self.view.engulfed || self.hero.is(Conditions::BLIND);
        let near = self.foes_in(5).filter(|m| !(town && m.is(&[Species::ORCUS])));
        if hidden || !self.legs.sanctum.entered && !town || near.count() < crowd {
            return None;
        }
        let letter = |k: Kind| self.pack.find(|i| i.kind == k && !i.cursed()).and_then(|i| i.letter);
        let taming = letter(Kind::SCR_TAMING)?;
        if self.hero.is(Conditions::CONFUSED) {
            return Some(format!("r{taming}"));
        }
        let drink = letter(Kind::POT_CONFUSION).filter(|_| town).map(|l| format!("q{l}"));
        let read = letter(Kind::SCR_CONFUSE_MONSTER).filter(|_| self.hero.form.is_some());
        drink.or(read.map(|l| format!("r{l}")))
    }
}

/// Makes the next move to calm a crowd by [`State::soothes_by`]. Says whether it read or drank.
pub async fn soothe(c: &mut Game) -> Result<bool, Halt> {
    let (turn, count) = (c.state.hero.turn, c.state.pack.sum(|_| true));
    let Some(keys) = c.state.soothes_by() else {
        return Ok(false);
    };
    c.keys(keys).await?;
    Ok(c.state.hero.turn > turn || c.state.pack.sum(|_| true) < count)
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
