//! Another body, by a wand of polymorph and a ring of polymorph control. What hits the hero wears that body down first, with HP that grow
//! back, and leaves it as it was before. One zap in five makes it a new human whatever it asks for (`polyself.c`), so copies zap first.

use super::castle::DOOMED;
use super::live::shifted;
use super::{brawl, ink, loot};
use crate::copies::{Tried, Verdict};
use crate::data::role::{Race, Role};
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, Dir, Place, Spot, Square};
use crate::kit::{Goal, XL};
use crate::legs::planes::{AIR, EARTH, FIRE};
use crate::legs::vlad::DEEPEST;
use crate::legs::{climb, stock};
use crate::map::route::{Reach, Way, drowns};
use crate::map::{Level, Terrain};
use crate::moves::{drink_letter, mend, pick_up, put_on, rest, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::push::lifts;
use crate::state::{Artifact, Bless, Form, Item, Prop, State, Worn};
use crate::text::{Conditions, Hunger, Load};
use futures::future::BoxFuture;
use std::sync::Arc;
use std::time::Duration;

const COPIES: usize = 12;
/// Sets of 64 for one that has no choice: eight or so of the 280 monsters that a zap may make of it will do.
const BLIND: usize = 4;
/// The charges after which the next one always bursts a wand.
const BURSTS: u8 = 7;
/// Charges it keeps for when it is in need: one becomes the mind flayer that wakes the Wizard.
const KEPT: u32 = 2;
/// Sickness does nothing to this one, and to become it ends one that is there already.
const CURED: &str = "ghoul";
/// What burns off slime.
const BURNS: &str = "salamander";
/// The HP that a piece of light armor is worth: some four points of it.
pub const PIECE: i64 = 25;
const ILL: Conditions = Conditions(Conditions::SICK.0 | Conditions::SLIMED.0);

impl State {
    /// Whether it goes on in its own body and changes shape only in an emergency, whatever it has to take another one by. What keeps a suit on is worth more to it than the HP of a xorn. Its
    /// wand of polymorph is a tool then, for old scrolls and idle things.
    pub fn stays(&self) -> bool {
        self.minds_body() && !self.seeks_amulet()
    }

    /// The same, and on the way to the Amulet too, where it takes a fresh body before the one that it is in or its own gives out.
    fn minds_body(&self) -> bool {
        self.ruleset.own_body && !self.found.lets
    }

    /// Whether a hero of its own body may lay its suit by for the way to the Amulet: nothing cursed keeps it on, and nobody is beside it in the turns that
    /// takes.
    pub fn lays_suit_by(&self) -> bool {
        let stuck = |slot| self.pack.armor(slot).is_some_and(Item::cursed);
        let suit = self.pack.armor(Slot::Suit).is_some() && !stuck(Slot::Suit) && !stuck(Slot::Cloak);
        self.ruleset.own_body && suit && !self.pressed(1)
    }

    /// Whether it teleports in the Sanctum: it is an arch-lich or can be one, and holds a wand for that, be it for the last charge of an empty one, or a
    /// scroll that isn't cursed. A Samurai with an empty wand of polymorph sent twice as many copies down there for three cursed ones.
    pub fn leaps_as_lich(&self) -> bool {
        let lich = self.hero.form == Some(Form::Lich) || self.alters() || self.charges();
        lich && self.bears_leap()
    }

    /// Whether it holds what an arch-lich teleports by in the Sanctum.
    pub fn bears_leap(&self) -> bool {
        let jumps = |i: &Item| i.kind == Kind::WAN_TELEPORTATION || i.kind == Kind::SCR_TELEPORTATION && !i.cursed();
        self.pack.items.iter().any(jumps)
    }

    /// Whether the ritual is done and the Amulet yet to be had, and it stands above the Sanctum or in it.
    pub fn seeks_amulet(&self) -> bool {
        let here = |p: Option<Place>| p == Some(self.hero.place);
        let there = here(self.dungeon.vibrating()) || here(self.dungeon.bottom(Branch::Gehennom));
        self.ruleset.finds_gear && self.invoked() && !self.pack.relics().amulet && there
    }

    /// Whether the body that it takes above the Sanctum is an arch-lich's: that alone teleports in there (`teleport.c` `noteleport_level`), by a wand, be it
    /// for the last charge of an empty one, or by a scroll. A Caveman and a Priest spent their last charge on a vampire there, and in none of four games had
    /// they the Amulet. Where wings alone lead to the stairs down it has to have what takes it over there as it is.
    pub fn goes_as_lich(&self) -> bool {
        let sound = |i: &Item| i.kind == Kind::SCR_TELEPORTATION && !i.cursed();
        let wand = |i: &Item| i.kind == Kind::WAN_TELEPORTATION;
        let any = |is: &dyn Fn(&Item) -> bool| self.pack.items.iter().any(is);
        let above = self.dungeon.vibrating() == Some(self.hero.place);
        let crosses = || !self.wants_wings() || any(&|i| sound(i) || wand(i) && i.spe > 0);
        above && self.seeks_amulet() && any(&|i| sound(i) || wand(i)) && crosses()
    }

    /// The wand that changes it.
    pub fn shifter(&self) -> Option<char> {
        let wand = |i: &Item| i.kind == Kind::WAN_POLYMORPH && i.spe > 0;
        self.pack.find(wand).and_then(|i| i.letter)
    }

    /// A wand of polymorph that is empty, or that nobody told the charges of. One zap in 121 has one more (`zap.c` `zappable`), and where
    /// only wings lead on that is worth its turns: a Knight with the Bell stood before the stairs' own island for ten minutes. The wand is
    /// dust after it, so that is for Gehennom alone, and for a hero that cannot charge it: of forty in the Valley ten had lost theirs.
    pub fn strains(&self) -> Option<char> {
        if self.stays() {
            return None;
        }
        let empty = |i: &Item| i.kind == Kind::WAN_POLYMORPH && i.spe == 0;
        let l = self.pack.find(empty)?.letter?;
        // Few cross the Valley on foot.
        let valley = || self.dungeon.special("valley") == Some(self.hero.place) && self.chooses();
        // Out of charges with the Amulet nothing else opens the closed parts of a maze: forty of a Valkyrie's games ended in one on Dlvl 30.
        let deep = self.in_gehennom() && self.dungeon.special("valley") != Some(self.hero.place);
        // From the Valley up it is kept for the Planes: with no body there nobody came through Earth and Air.
        let climbs = || {
            let there = deep || self.depth() <= 1 || climb::beneath_medusa(self) || climb::moated(self);
            self.pack.relics().amulet && self.chooses() && there
        };
        // A Healer with the Bell walked about at the water before her Quest's portal till the line was given up.
        let leaves = || self.in_branch(Branch::Quest) && self.homeward() && self.wants_wings();
        let due = || {
            let down = || self.wants_wings() || valley() && !self.pack.relics().amulet;
            // Above the Sanctum it is for the body that teleports there.
            climbs() || leaves() || self.in_gehennom() && down() || self.chooses() && self.goes_as_lich()
        };
        // On the Planes whoever stands beside it stays there, and no other body is left.
        let calm = !self.pressed(1) || self.in_branch(Branch::Planes);
        // One that stays in its own body asks for it in an emergency alone, and each of those is worth it.
        (self.shifter().is_none() && calm && !self.charges() && (self.ruleset.own_body || due())).then_some(l)
    }

    /// Whether its armor comes off for a body that would burst it, or it gets nowhere with that on. A Ranger with the Bell took his cloak off
    /// and put it on again for three minutes, over a cursed coat.
    pub(super) fn bares(&self) -> bool {
        let stuck = |slot| self.pack.armor(slot).is_some_and(Item::cursed);
        self.found.slow >= 2 || self.invoked() || !stuck(Slot::Cloak) && !stuck(Slot::Suit)
    }

    /// Whether it can say into what. With no such ring a zap makes it any monster, and many copies look for a body that is good for it. A vampire puts
    /// none of silver on: an Archeologist's lives went on for four minutes from saves in that body, and each took the ring for his next one.
    pub fn chooses(&self) -> bool {
        const CONTROL: Kind = Kind::RIN_POLYMORPH_CONTROL;
        let sears = |i: &Item| i.kind == CONTROL && self.sears(i);
        !self.stays() && self.has_say() && (self.pack.wearing(CONTROL) || !self.pack.all().any(sears))
    }

    /// The same in any body: whether it has that ring, and nothing cursed keeps it off.
    pub fn has_say(&self) -> bool {
        const CONTROL: Kind = Kind::RIN_POLYMORPH_CONTROL;
        let p = &self.pack;
        // Nothing takes it past a cursed weapon for two hands, or a cursed ring beside a cursed weapon, but a scroll.
        let bound = |hand| {
            let both = p.wielded().is_some_and(|w| w.kind.two_handed());
            both || p.items.iter().any(|i| i.worn.has(hand) && i.cursed())
        };
        p.ring(CONTROL) && (p.wearing(CONTROL) || !p.ring_hand().is_some_and(bound) || p.all().any(lifts))
    }

    /// The body that it takes for this one. A ring of silver falls off whoever becomes a vampire (`polyself.c` `polymon`, `artifact.c`
    /// `retouch_equipment`), so one whose bodies hang on such a ring takes a flayer's, which has hands and wings as well, or a lich's where that would eat
    /// its own kind.
    pub fn takes_for(&self, form: Form) -> Form {
        const BOTH: [Kind; 2] = [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH];
        let falls = |i: &Item| BOTH.contains(&i.kind) && i.silver_ring();
        if form != Form::Vampire || !self.pack.all().any(falls) {
            return form;
        }
        let kin = self.in_branch(Branch::Quest) || self.at_castle() || self.eats_kin();
        if kin && !self.cannibal() {
            Form::Lich
        } else {
            Form::Flayer
        }
    }

    /// Whether copies find it another body for no charge: a ring of polymorph changes whoever wears it 1 turn in 100 (`allmain.c`), and with the one of
    /// polymorph control she says into what. A cursed one never comes off again, which is no harm to one that has it on by then.
    pub fn morphs(&self) -> bool {
        let items = || self.pack.items.iter();
        let goes = |i: &Item| i.kind == Kind::RIN_POLYMORPH && (i.on() || self.spins_for_good(i) && !self.sears(i));
        self.chooses() && !self.ring_bound() && items().any(goes)
    }

    /// Whether it puts that ring on though it may never come off again. With the Amulet that is all the same: in 11 of 265 games the hero took his for
    /// cursed, left it in the pack all the way up, and had no new body by it. A Barbarian's was not even cursed, by NetHack's own bytes.
    fn spins_for_good(&self, ring: &Item) -> bool {
        !ring.cursed() || self.pack.relics().amulet
    }

    /// Whether it looks for a body by that ring now. What no copy did it tries again some turns later.
    pub fn molts(&self) -> bool {
        self.molts_at(self.hero.at)
    }

    /// The same for when it stands on another square of its level.
    pub fn molts_at(&self, at: Square) -> bool {
        self.morphs() && !self.stiffened(at, AGAIN)
    }

    /// Whether no copy that wore it was changed in the last `turns`. On the shore of Medusa's sea what failed elsewhere does not count: beside her at the
    /// stairs every copy of a Samurai died that waited for it, and the next ones waded in as a xorn and never came out.
    fn stiffened(&self, at: Square, turns: i64) -> bool {
        /// The squares within which the same foes are about.
        const SAME: u8 = 3;
        let here = |s: Spot| s.place == self.hero.place && s.at.dist(at) <= SAME;
        let elsewhere = climb::by_medusa(self) && self.found.stiff_at.is_some_and(|s| !here(s));
        (self.found.stiff..self.found.stiff + turns).contains(&self.hero.turn) && !elsewhere
    }

    /// Whether a wish for a ring of polymorph would give it what no zap can: it says into what, both hands are free, and it has no ring to make one of.
    pub fn lacks_spin(&self) -> bool {
        self.chooses() && !self.pack.holds(Kind::RIN_POLYMORPH) && !self.ring_bound() && self.blank_rings().is_empty()
    }

    /// Whether a curse keeps a hand from one of those two rings, which take both.
    fn ring_bound(&self) -> bool {
        let both = [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH];
        let other = |i: &Item| i.kind.class() == Class::Ring && i.on() && !both.contains(&i.kind);
        let on = both.iter().all(|k| self.pack.wearing(*k));
        let gloves = |i: &Item| i.on() && i.slot() == Some(Slot::Gloves);
        let bars = |i: &Item| (other(i) || gloves(i)) && i.cursed();
        !on && (self.pack.ring_hand().is_some() || self.pack.items.iter().any(bars))
    }

    /// Whether it has another body at hand, by the wand or by that ring.
    pub fn alters(&self) -> bool {
        !self.stays() && self.shifter().is_some() || self.morphs()
    }

    /// The bodies that it has left, by the charges of the wand. With the ring there is always another.
    pub fn remakes(&self) -> u32 {
        const ALWAYS: u32 = 8;
        if self.stays() {
            return 0;
        }
        self.pack.charges(Kind::WAN_POLYMORPH) + if self.morphs() { ALWAYS } else { 0 }
    }

    /// Whether it stands before its Quest's leader, who has not let it in yet.
    pub fn unlet(&self) -> bool {
        self.in_branch(Branch::Quest) && self.hero.place.level == 1 && !self.legs.quest.admitted && self.quests()
    }

    /// Whether it still fetches the Bell, whose nemesis takes every charge there is: a hero that came to him with one lost it. One with
    /// no way back up past Medusa's level goes down without it.
    pub fn saves_charges(&self) -> bool {
        let quest = self.in_branch(Branch::Quest) || !self.strands() || self.grants() || self.jumps();
        // One that can choose its body takes them there from before the Castle's wand on.
        let bound = self.quests() || self.chooses() && self.lacks_bell();
        quest && bound && !self.in_gehennom()
    }

    /// The Tourists' relic, which charges a wand each time it is invoked, as a blessed scroll does for its own hero, and then is tired for a
    /// hundred turns or so (`artifact.c` `invoke_charge_obj`). No answer while it is.
    fn card(&self) -> Option<char> {
        let rested = self.hero.turn >= self.found.tired;
        let card = |i: &Item| i.artifact == Some(Artifact::Quest) && i.kind == Kind::CREDIT_CARD;
        self.pack.find(card).filter(|_| rested).and_then(|i| i.letter)
    }

    /// A scroll that charges a wand, or the card that does.
    pub fn charger(&self) -> Option<char> {
        if let Some(card) = self.card() {
            return Some(card);
        }
        let blind = self.hero.is(Conditions::BLIND);
        let scroll = |i: &Item| i.kind == Kind::SCR_CHARGING && !i.cursed();
        self.pack.find(scroll).filter(|_| !blind).and_then(|i| i.letter)
    }

    /// How often it charged a wand. The next charge bursts it `n`³ times in 343 (`read.c` `recharge`): one time in five after four, and
    /// always after seven.
    fn refilled(&self, i: &Item) -> u8 {
        self.found.refills.get(&i.id).copied().unwrap_or(0)
    }

    /// Whether its wand of polymorph was charged so often that the next charge or the one after it is the last. No zap makes another
    /// of it (`zap.c` `poly_obj`), so that takes a wish.
    pub fn worn_wand(&self) -> bool {
        self.wand_refills() >= 5
    }

    fn wand_refills(&self) -> u8 {
        let wands = self.pack.items.iter().filter(|i| i.kind == Kind::WAN_POLYMORPH);
        wands.map(|i| self.refilled(i)).min().unwrap_or(0)
    }

    /// Whether it can charge its wand of polymorph, by a scroll it holds or one it writes.
    pub fn charges(&self) -> bool {
        self.wand_refills() < BURSTS && self.fills_wands()
    }

    /// Whether it has what ends an illness: another body, a unicorn's horn or a potion of full healing.
    pub fn remedies(&self) -> bool {
        self.alters() || self.charges() || self.horn().is_some() || self.pack.count(Kind::POT_FULL_HEALING) > 0
    }

    /// Whether it is dead of an illness in 20 turns or so, with nothing at hand that ends it.
    pub fn sickens(&self) -> bool {
        self.hero.is(Conditions::SICK) && !self.remedies()
    }

    /// Whether it holds a scroll that charges, or writes one.
    pub fn fills_wands(&self) -> bool {
        self.charger().is_some() || self.writes(Kind::SCR_CHARGING)
    }

    /// The wand that it makes scrolls of charging for and that can take one: that of polymorph, or else an empty one that digs, on the way down, or that
    /// teleports, on the way up through Gehennom. The eighth charge bursts each of them (`read.c` `recharge`).
    pub fn chargeable(&self) -> Option<char> {
        let up = self.pack.relics().amulet;
        let picks = self.digger().is_some() || self.pack.all().any(|i| self.digs_with(i));
        let digs = self.reached.contains(&Goal::Wand) && !up && !picks;
        // One charge makes the scroll, and with fewer than two left none goes into that wand (`past.rs`).
        let hops = up && self.in_gehennom() && self.pack.charges(Kind::WAN_POLYMORPH) > 2;
        self.takes_charge(Kind::WAN_POLYMORPH, i16::MAX)
            .or_else(|| self.takes_charge(Kind::WAN_DIGGING, 0).filter(|_| digs))
            .or_else(|| self.takes_charge(Kind::WAN_TELEPORTATION, 0).filter(|_| hops))
    }

    /// Of its wands of a kind with `most` charges or fewer the one that the next goes to: one that does not burst for certain, first of those that are as
    /// good as empty, and then the one that was charged least often.
    pub fn takes_charge(&self, kind: Kind, most: i16) -> Option<char> {
        let wands = self.pack.items.iter().filter(|i| i.kind == kind && i.spe <= most);
        let takes = wands.filter(|i| self.refilled(i) < BURSTS);
        takes
            .min_by_key(|i| (i.spe > 1, self.refilled(i)))
            .and_then(|i| i.letter)
    }

    /// Whether the one charge it has left is the one that Vlad falls to, or makes scrolls of charging of its old ones. In the Quest it may
    /// be the way out.
    fn keeps_last(&self) -> bool {
        let bound = self.reached.contains(&Goal::Bell) && !self.in_branch(Branch::Quest) || self.in_gehennom();
        let relics = self.pack.relics();
        // With the Candelabrum it is for the scroll that takes the Wizard's curse off a relic.
        let needs = if relics.candelabrum {
            self.pile() > 0 && (!relics.book || self.hexed())
        } else {
            self.chooses() || self.pile() > 1
        };
        bound && needs && !self.charges() && !self.invoked() && self.pack.charges(Kind::WAN_POLYMORPH) == 1
    }

    /// Whether it stands on the vibrating square, where the ritual takes some turns with nobody near.
    fn on_square(&self) -> bool {
        let square = |l: &crate::map::Level| l.trap_of(crate::map::TrapKind::VibratingSquare).map(|t| t.at);
        self.level().and_then(square) == Some(self.hero.at)
    }

    /// Whether it goes on down through Gehennom whoever stands about it, in a body with HP to spare. For each that one of them killed
    /// another came, and it stood on one level for four minutes.
    pub fn presses_on(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let fit =
            self.hero.form.is_some() && !self.hero.below(50) && !self.hero.is(Conditions::ASTRAY) && !self.hero.is(ILL);
        shown
            && fit
            && self.in_branch(Branch::Gehennom)
            && !self.invoked()
            && !self.on_square()
            && self.hero.hunger < Hunger::Weak
    }

    /// Whether it gets its own HP back first, for the way to the Amulet: they are what is left when a body gives out, and come back in its own
    /// alone. One went among the priests with 49 HP as a xorn and 6 of its 129 under them.
    pub fn recovers(&self) -> bool {
        let bound = self.invoked() && !self.pack.relics().amulet;
        bound && self.hero.form.is_none() && self.hero.below(85) && !self.pressed(3)
    }

    /// Whether it would eat the brains of its own kind, and can go on in another body. Each turn of that costs 2 to 5 Luck and wakes all about
    /// it for good (`eat.c` `maybe_cannibal`): of ten heroes six came to a Luck of -9, and no god heard those.
    pub fn eats_kin(&self) -> bool {
        let h = &self.hero;
        let kin = || self.foes_in(1).filter_map(|m| m.species).any(|m| h.race.owns(m));
        let able = self.chooses() && self.pack.charges(Kind::WAN_POLYMORPH) > KEPT;
        h.form == Some(Form::Flayer) && !self.cannibal() && able && kin()
    }

    /// Whether its own kind is food like any other (`eat.c` `CANNIBAL_ALLOWED`).
    fn cannibal(&self) -> bool {
        self.hero.race == Race::Orc || self.hero.role == Role::Caveman
    }

    /// Whether it goes through rock, where few come after it: it leaves what stands beside it and fights nothing.
    pub fn burrows(&self) -> bool {
        self.hero.form == Some(Form::Xorn)
    }
}

/// The turns that a relic is tired for after it was invoked, half the time (`artifact.c` `arti_invoke_cost`).
pub const RESTS: i64 = 100;

impl State {
    /// The relic of its Quest by its name, if it can invoke it now.
    fn relic(&self, name: &str) -> Option<char> {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let rested = shown && self.hero.turn >= self.found.tired;
        let named = |i: &Item| i.artifact == Some(Artifact::Quest) && i.name.contains(name);
        self.pack.find(named).filter(|_| rested).and_then(|i| i.letter)
    }
}

/// Sets a crowd of Gehennom at each other by the Sceptre of Might, a Caveman's own, whose conflict lasts till he ends it and makes nobody hungry
/// (`artifact.c` `arti_invoke`, `eat.c` `gethungry`). In the Sanctum it is over: the priests that a scroll calms would fight again.
async fn riot(g: &mut Game) -> Result<(), Halt> {
    const MANY: usize = 2;
    let s = &g.state;
    let last = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    let due = match s.found.riots {
        true => last,
        false => s.in_gehennom() && !last && s.foes_in(3).count() >= MANY,
    };
    let Some(l) = s.relic("Sceptre of Might").filter(|_| due && !g.copy) else {
        return Ok(());
    };
    let turn = s.hero.turn;
    g.keys(format!(r"#invoke\r{l}")).await?;
    let said = |what: &str| g.state.view.messages.iter().any(|m| m.contains(what));
    let (on, off) = (said("rabble-rouser"), said("tension decrease"));
    if on || off {
        g.state.found.riots = on;
    }
    g.state.found.tired = turn + if on { 0 } else { RESTS / 3 };
    tracing::info!(on, off, said = ?g.state.view.messages, foes = %g.state.about(), "conflict by the Sceptre");
    Ok(())
}

/// Sees to the body it goes through Gehennom in, once it is in need of it. Says whether it changed.
pub async fn shift(g: &mut Game) -> Result<bool, Halt> {
    if Box::pin(rescue(g)).await? {
        return Ok(true);
    }
    // The worm that swallows the Wizard puts no ring on, and with this one it leaps as it is once it has the Book.
    let s = &g.state;
    let hunts = s.in_gehennom() && s.pack.relics().candelabrum && !s.invoked();
    let calm = !s.pressed(2) && s.view.prompt.is_none() && !s.view.engulfed && s.hero.form.is_none_or(Form::hands);
    if hunts && calm && !g.copy && s.chooses() && s.pack.ring(Kind::RIN_TELEPORT_CONTROL) {
        for kind in [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_TELEPORT_CONTROL] {
            match put_on(g, kind).await {
                Err(Halt::Stopped(_) | Halt::Refused(_)) => break,
                on => on?,
            }
        }
    }
    riot(g).await?;
    refill(g).await?;
    // Fire burns off slime too, where a body takes two charges, one for that and one for the next. With no body to be had it writes a scroll of
    // that, which takes little ink.
    if g.state.hero.is(Conditions::SLIMED) && !g.copy {
        let fire = |s: &State| s.pack.find(|i| i.kind == Kind::SCR_FIRE).and_then(|i| i.letter);
        if fire(&g.state).is_none() && g.state.shifter().is_none() {
            ink::write(g, Kind::SCR_FIRE).await?;
        }
        let sees = !g.state.hero.is(Conditions::BLIND) && !g.state.view.engulfed && g.state.view.prompt.is_none();
        if let Some(l) = fire(&g.state).filter(|_| sees) {
            g.keys(format!(r"r{l}\e")).await?;
            if !g.state.hero.is(Conditions::SLIMED) || g.state.shifter().is_none() {
                return Ok(true);
            }
        }
    }
    if physic(g).await? || cycle(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    // A worm has no hands, and is a hero again after some hundred turns or once it is beaten.
    // The one that swallowed the high priest lay shut in his temple, and searched its walls for a way out.
    let done = !s.invoked() || s.pack.relics().amulet;
    // Who is two squares away may be behind a wall and never come: a Knight sought a way out of the Wizard's Tower instead, for a minute.
    if s.hero.form == Some(Form::Worm) && done && !s.pressed(1) && s.view.prompt.is_none() {
        let (near, turn) = (if s.pressed(3) { 1 } else { 3 }, s.hero.turn);
        rest(g, 20, near).await?;
        if g.state.hero.turn > turn {
            return Ok(true);
        }
    }
    let s = &g.state;
    // Rock is the safest way through the Valley, whose walls no tool opens.
    let valley = s.dungeon.special("valley") == Some(s.hero.place) && !s.hero.is(ILL);
    // An arch-lich that is whole walks through it, and has most of its HP left below: fourteen of them spent 12 charges to two levels down, where
    // they had spent 23 as xorns, and 15 lines, not 25.
    let whole = matches!(s.hero.form, Some(Form::Lich | Form::Vampire)) && !s.hero.below(40);
    if valley && !whole && s.chooses() && turn(g, Form::Xorn).await? {
        return Ok(true);
    }
    let s = &g.state;
    // From Vlad's Tower on what comes at it comes in crowds, and a hero that changed among them had lost half its HP by then.
    // One that leaps out of the maze at once needs its charges where it lands.
    let deep = s.pack.relics().candelabrum
        && !s.in_branch(Branch::Vlad)
        && s.remakes() > KEPT
        && !(s.leaps(DEEPEST) && !s.pack.relics().book);
    // Vlad falls to one, and the zap may take two. A hero that came to him with none left fell to him again and again. The Wizard takes as
    // many: heroes stood where a blast would have woken him, without a charge for it, till the end.
    let hunts = !s.pack.relics().candelabrum || !s.pack.relics().book && !s.in_branch(Branch::Vlad);
    let spare = s.remakes() > KEPT || s.charges() || !hunts || s.hero.below(35);
    let need = if s.saves_charges() {
        s.hero.below(25) && s.pressed(2)
    } else {
        spare && (s.pressed(6) || s.hero.below(60))
    };
    // Past the Valley a xorn's 40 HP last it a level.
    let worn = s.hero.form == Some(Form::Xorn)
        && !valley
        && s.in_gehennom()
        && !s.saves_charges()
        && spare
        && s.hero.below(60);
    // The body that rids it of a sickness is none to go on in: as a ghoul of 20 HP a Rogue could not lift her pack out of Juiblex's water,
    // and starved in it twice with four charges in her wand. But where he is about it is the one body that he makes no iller.
    let stays = s.hero.polymorphed && s.may_be_swamp() && s.hero.load < Load::Strained;
    // What burned the slime off takes no more of it: an Archeologist beside a green slime went from that body to a lich's and back five times in
    // 45 turns, for ten charges.
    let burns = s.hero.polymorphed && s.hero.form.is_none() && !s.hero.below(30);
    let stays = stays || burns && s.foes_in(2).any(|m| m.is(&[Species::GREEN_SLIME]));
    let weak = s.hero.polymorphed && s.remakes() > 1;
    let bare = s.hero.form.is_none() && (need || deep || weak) && !stays || worn;
    // The Castle's soldiers are about it still when it has its wishes. The ways to the Amulet and up with it lead through rock (`past.rs`).
    let burrows = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place) || s.pack.relics().amulet;
    let due = (s.in_gehennom() || s.at_castle()) && (bare && !burrows || s.hero.is(ILL));
    if due {
        turn(
            g,
            if s.pack.relics().book {
                climb::body(s)
            } else {
                Form::Lich
            },
        )
        .await
    } else {
        Ok(false)
    }
}

impl State {
    /// Whether it is the bat, the cloud or the wolf that a vampire turns into.
    fn flits(&self) -> bool {
        let is = |t: &&str| self.view.text.contains(*t);
        self.hero.polymorphed && [" the Vampire B", " the Fog C", " the Wolf"].iter().any(is)
    }

    /// Whether a change of shape where it is loses what it has: a bat and a cloud carry no load, and the lava below takes all of that. A Priest over it
    /// lost five scrolls of charging to one.
    fn over_lava(&self) -> bool {
        self.underfoot() == Terrain::Lava
    }

    /// Whether a vampire is in need of another body, or on its way back to its own.
    pub fn wanes(&self) -> bool {
        /// The hundredths of its HP under which the next blow ends that body, and all falls in as well.
        const LAST: i32 = 10;
        // One that did so at three quarters of them before a single foe never came to a blow.
        let low = match () {
            () if self.over_lava() => LAST,
            // A bat and a cloud drop what is on its head, hands and feet, and over a sea that is gone.
            () if self.underfoot() == Terrain::Water && !self.light().is_empty() => 30,
            () if self.foes_in(3).next().is_some() => 50,
            () => 75,
        };
        let free = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        self.ruleset.finds_gear
            && free
            && (self.flits() || self.hero.form == Some(Form::Vampire) && self.hero.below(low))
    }
}

/// Turns a vampire into a bat, a cloud or a wolf, and those back into the vampire every other time. Each has all its HP (`polyself.c`
/// `polyself`, `polymon`), and it costs a turn and nothing else.
async fn flit(g: &mut Game) -> Result<(), Halt> {
    g.keys(r"#monster\r").await?;
    g.answer("Become a", "y").await.map(|_| ())
}

/// Turns on till it is a vampire again: nothing else that it is on the way can carry its pack. A bat has no hands and a cloud wears nothing, so what
/// it held and wore lies on the floor then: 14 heroes of 16 that lost their pick-axe in the mazes lost it so, and walked over the levels below
/// for their stairs. It puts away what it holds first, and takes up what fell.
pub async fn flitted(c: &mut Game) -> Result<(), Halt> {
    const TURNS: usize = 6;
    let climbs = c.state.pack.relics().amulet;
    // What falls off it on the stairs down lies on the level below, one piece in three.
    if !c.state.flits() {
        aside(c, Form::Air).await?;
    }
    let held = c
        .state
        .pack
        .wielded()
        .filter(|i| !i.cursed() && (i.kind.digs() || i.wards() || !climbs));
    if held.is_some() && !c.state.flits() {
        c.keys(r"w-\e").await?;
    }
    let had = holds(&c.state);
    let light = c.state.pack.items.iter().any(|i| i.on() && loot::lasts(i));
    for n in 0..TURNS {
        if n > 0 && !c.state.flits() {
            break;
        }
        flit(c).await?;
    }
    if c.state.flits() {
        return Ok(());
    }
    if !climbs || light {
        take_up(c, &had).await?;
    }
    // One that was still a bat after so many turns knows no more what it had on before the first of them.
    regain(c).await.map(|_| ())
}

/// What it holds, by its number and name.
pub fn holds(s: &State) -> Vec<(u32, String)> {
    s.pack.items.iter().map(|i| (i.id, i.name.clone())).collect()
}

/// Takes up again what it held before and what now lies under it.
pub async fn take_up(c: &mut Game, had: &[(u32, String)]) -> Result<(), Halt> {
    let fell = had
        .iter()
        .filter(|(id, _)| c.state.pack.items.iter().all(|i| i.id != *id));
    let fell: Vec<&str> = fell.map(|(_, name)| plain(name)).collect();
    if fell.is_empty() || c.state.view.engulfed || c.state.view.prompt.is_some() {
        return Ok(());
    }
    lift(c, &fell).await
}

/// The name of a thing as it lies there: with no article, and no word of who wore it.
fn plain(name: &str) -> &str {
    const WORN: [&str; 6] = [
        " (being ",
        " (weapon ",
        " (wielded",
        " (alternate ",
        " (on ",
        " (at the ready",
    ];
    // The game's own line has room for so many letters, and ends within that word.
    let cut = || name.rfind(" (").filter(|at| !name[*at..].contains(')'));
    let ends = WORN.iter().filter_map(|w| name.find(w)).min().or_else(cut);
    let name = &name[..ends.unwrap_or(name.len())];
    name.trim_start_matches("an ").trim_start_matches("a ")
}

/// Takes up what lies under it by these names.
async fn lift(c: &mut Game, names: &[&str]) -> Result<(), Halt> {
    pick_up(c, names).await?;
    // So much is heavy, and it asks for each.
    for _ in 0..names.len() {
        let heavy = |p: &str| ["trouble", "difficulty", "Continue"].iter().any(|w| p.contains(w));
        if !c.state.view.prompt.as_deref().is_some_and(heavy) {
            break;
        }
        c.keys("y").await?;
    }
    Ok(())
}

impl State {
    /// The light armor that it has on, by its number and name.
    pub fn light(&self) -> Vec<(u32, String)> {
        let holds = |i: &Item| i.on() || i.worn.has(Worn::WIELDED);
        let on = self
            .pack
            .items
            .iter()
            .filter(|i| i.on() && loot::lasts(i) || holds(i) && i.wards());
        on.map(|i| (i.id, plain(&i.name).to_owned())).collect()
    }

    /// Notes what of the light armor that it `had` on is gone from its pack: a worm, a cockatrice, a dragon, a bat and whatever else the ring makes
    /// of it drop that where they are (`polyself.c` `break_armor`). `stood` is where it was before, and `asked`
    /// whether it was answering a question there. Says whether something is.
    pub fn sheds(&mut self, had: &[(u32, String)], stood: (Place, Square), asked: bool) -> bool {
        const LEAVES: [&str; 3] = ["You materialize", "You rise up", "You fall through"];
        let gone = had.iter().filter(|(id, _)| self.pack.items.iter().all(|i| i.id != *id));
        let gone: Vec<String> = gone.map(|(_, name)| name.clone()).collect();
        // What a spell or a blast destroyed lies nowhere.
        let turns = |m: &String| m.contains("You turn into ");
        let turned = self.view.messages.iter().rposition(turns);
        let Some(n) = turned.filter(|_| !gone.is_empty() && self.view.status.is_some()) else {
            return false;
        };
        // That word stops a walk of several steps, so it lies on the square that the hero has come to: an Archeologist who walked back into his Quest
        // became a worm there, and looked for his armor where he had set out. One that chose its body changed where
        // it stood, and a blow may have knocked it from there since, or it left in the same breath.
        let left = |m: &String| LEAVES.iter().any(|w| m.contains(w));
        let (place, at) = match asked || self.view.messages[n..].iter().any(left) {
            true => stood,
            false => (self.hero.place, self.hero.at),
        };
        match &mut self.found.shed {
            Some((p, a, names)) if (*p, *a) == (place, at) => names.extend(gone),
            shed => *shed = Some((place, at, gone)),
        }
        self.found.sought = 0;
        true
    }
}

/// A copy's step off the stairs down before it changes into a body that drops its light armor: that would fall to the level below.
pub async fn aside(c: &mut Game, form: Form) -> Result<(), Halt> {
    let s = &c.state;
    let down = s.level().and_then(|l| l.way(false)).is_some_and(|w| w.at == s.hero.at);
    let free = |q: Square| s.bare(q) && s.monster_at(q).is_none();
    let next = s.hero.at.around().find(|(_, q)| free(*q));
    let falls = match form.hands() {
        true => !form.dresses() && s.pack.armor(Slot::Cloak).is_some(),
        false => !s.light().is_empty(),
    };
    match next.filter(|_| down && falls) {
        Some((dir, _)) => c.keys(dir.key()).await,
        None => Ok(()),
    }
}

/// Takes up the light armor that fell off it where it stands. A worm and a dragon can, and a snake that the ring made of it waits till it has hands
/// again. Says whether it tried.
pub async fn regain(c: &mut Game) -> Result<bool, Halt> {
    let s = &c.state;
    let Some((place, at, names)) = s.found.shed.clone() else {
        return Ok(false);
    };
    let whole = s.hero.form.map_or(!s.hero.polymorphed, |f| {
        f.hands() || matches!(f, Form::Worm | Form::Dragon)
    });
    let shut = s.view.engulfed || s.view.prompt.is_some();
    if (s.hero.place, s.hero.at) != (place, at) || !whole || shut {
        return Ok(false);
    }
    // Most was taken up in the turn that it fell.
    let held: Vec<&str> = s.pack.items.iter().map(|i| plain(&i.name)).collect();
    let all = names.iter().map(String::as_str);
    let fell: Vec<&str> = all.filter(|n| !held.contains(n)).collect();
    c.state.found.shed = None;
    if fell.is_empty() {
        return Ok(false);
    }
    lift(c, &fell).await?;
    Ok(true)
}

impl State {
    /// Whether it goes back for light armor in the body that it is in. As a worm it does once it has the Bell: a Wizard who had swallowed the Dark
    /// One leapt out of his Quest half a second later, and came to the Valley at AC -11, where he had been at -31.
    pub fn fetches_shed(&self) -> bool {
        let lifts = matches!(self.hero.form, Some(Form::Worm | Form::Dragon));
        let leaves = lifts && self.in_branch(Branch::Quest) && self.homeward();
        leaves || self.hero.form.map_or(!self.hero.polymorphed, Form::hands)
    }

    /// Whether the light armor that fell off it on this level is near enough to go back for. On Medusa's the way there is over her sea: whoever goes up
    /// flies on, and takes up only what lies beside it.
    pub fn nears_shed(&self) -> bool {
        const FAR: u8 = 30;
        const BESIDE: u8 = 1;
        let sea = self.dungeon.special("medusa") == Some(self.hero.place);
        let most = if sea { BESIDE } else { FAR };
        let shed = self.found.shed.as_ref();
        shed.is_some_and(|(place, at, _)| *place == self.hero.place && self.hero.at.dist(*at) <= most)
    }
}

/// Goes back for the light armor that fell off it on this level. Heroes who were a worm or a cockatrice for a few turns went on without theirs, up
/// through Gehennom too. Somebody is mostly near and may have struck it a square away from there, so copies go first. Says whether it did.
pub async fn fetch(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 32;
    /// The turns till it tries again.
    const WAIT: i64 = 15;
    /// How often it does: a Wizard went back 77 times for nothing.
    const TRIES: u8 = 3;
    let s = &g.state;
    let Some((place, at, names)) = s.found.shed.clone() else {
        return Ok(false);
    };
    let held = loot::light;
    let has = |n: &String| s.pack.items.iter().any(|i| plain(&i.name) == n.as_str());
    // It may come back to that level.
    if s.hero.place == place && names.iter().all(has) {
        g.state.found.shed = None;
        return Ok(false);
    }
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if g.copy || !s.fetches_shed() || !shown || s.hero.turn < s.found.undressed || !s.nears_shed() {
        return Ok(false);
    }
    let (had, hp, form, relics) = (held(s), s.hero.hp, s.hero.form, s.pack.relics());
    let from = s.clone();
    // Another try at the same moment has other dice by their number alone.
    let tried = usize::from(s.found.sought);
    let set = g.copies_from(tried * COPIES, COPIES, "its armor on the floor", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if c.state.hero.at != at {
                walk(c, at, "its light armor").await?;
            }
            regain(c).await
        })
    });
    let mut bare = false;
    let mut ends = std::collections::BTreeMap::new();
    let judge = |t: &Tried<bool>| {
        let s = &t.state;
        let end: String = match &t.out {
            _ if t.died() => "died".to_owned(),
            Ok(true) => format!("{} pieces more", held(s) - had),
            Ok(false) if s.hero.at != at => "not there".to_owned(),
            Ok(false) => format!("no hands for it as {:?}", s.hero.form),
            Err(halt) => format!("{halt}").chars().take(50).collect(),
        };
        *ends.entry(end).or_insert(0_u32) += 1;
        // So the game says on bare floor and on stairs.
        let empty = |m: &String| m.contains("nothing here to pick up") || m.contains("solidly affixed");
        bare |= s.hero.at == at && s.view.messages.iter().any(empty);
        // What it teleports by on the Astral Plane, and what gives it its bodies, is worth more than a helm.
        let gone = s.robbed_of(&from) / 10;
        let worth = PIECE * (held(s) - had) - i64::from(hp - s.hero.hp) - gone;
        let kept = s.hero.place == place && s.pack.relics() == relics && (form.is_none() || s.hero.form == form);
        if matches!(t.out, Ok(true)) && !t.died() && kept && held(s) > had && worth > 0 {
            Verdict::Worth(worth)
        } else {
            Verdict::Never
        }
    };
    let best = set.within(Duration::from_secs(2)).best(judge).await;
    let went = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
        g.state.found.shed = None;
    } else if bare {
        // Whoever came by had it: a Rogue who had rested there for 250 turns kept going back for nothing.
        g.state.found.shed = None;
    } else {
        g.state.found.sought += 1;
        if g.state.found.sought >= TRIES {
            g.state.found.shed = None;
        }
        g.state.found.undressed = g.state.hero.turn + WAIT;
    }
    tracing::info!(went, had, holds = held(&g.state), of = names.len(), bare, ?ends, was = hp, hp = g.state.hero.hp, ?form, text = %g.state.progress().summary, "back for its light armor");
    Ok(went)
}

/// Gives a vampire its HP back, for some two turns: copies turn till they are that again, and the hero as the one that has the most. Says
/// whether it did.
async fn cycle(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    if g.copy || !g.state.wanes() {
        return Ok(false);
    }
    let (had, begun, flits) = (g.state.hero.hp, g.state.hero.turn, g.state.flits());
    // Its HP are worth no light armor, but the last of them are.
    let (light, last) = (loot::light(&g.state), g.state.hero.below(10));
    let set = g.copies(COPIES, "a vampire's shapes", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            flitted(c).await
        })
    });
    let judge = |t: &Tried<()>| match t.out {
        Ok(())
            if !t.died()
                && t.state.hero.form == Some(Form::Vampire)
                && (t.state.hero.hp > had || flits)
                && (last || flits || loot::light(&t.state) >= light) =>
        {
            Verdict::Worth(i64::from(t.state.hero.hp) + PIECE * loot::light(&t.state))
        }
        _ => Verdict::Never,
    };
    let best = set.best(judge).await;
    let found = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    tracing::info!(found, had, hp = g.state.hero.hp, turns = g.state.hero.turn - begun, said = ?g.state.view.messages, "a vampire's shapes");
    Ok(found)
}

/// Cures an illness by its unicorn's horn, where another body would cost a charge that the Planes want: some of the turns that it leaves do,
/// and copies tell how many. Says whether it is well.
async fn physic(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const TURNS: usize = 12;
    let s = &g.state;
    let ill = s.hero.is(Conditions::SICK) && !s.hero.is(Conditions::SLIMED) && s.pack.relics().amulet;
    let able = ill && !g.copy && !s.view.engulfed && s.view.prompt.is_none() && s.hero.form.is_none_or(Form::hands);
    let Some(horn) = s.horn().filter(|_| able) else {
        return Ok(false);
    };
    let set = g.copies(COPIES, "a cure by a horn", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            for _ in 0..TURNS {
                if !c.state.hero.is(Conditions::SICK) {
                    return Ok(());
                }
                c.keys(format!("a{horn}")).await?;
            }
            Err(Stop::Stuck("a cure".to_owned()).into())
        })
    });
    let judge = |t: &Tried<()>| match t.out {
        Ok(()) if !t.died() => Verdict::Worth(i64::from(t.state.hero.hp)),
        _ => Verdict::Never,
    };
    let best = set.best(judge).await;
    tracing::info!(cured = best.is_some(), text = %g.state.progress().summary, "a cure by a horn");
    let Some(best) = best else {
        // One that helps nobody in so many turns is cursed. A Valkyrie had two of them, and asked the first one for good.
        g.state.pack.learn(|i| {
            if i.letter == Some(horn) {
                i.bless = Bless::Cursed;
            }
        });
        return Ok(false);
    };
    g.replay(best.log).await?;
    Ok(true)
}

/// The turns that a zap of a wand of speed monster at itself makes it very fast for, or some more (`zap.c` `zapyourself`): it acts five times in
/// three turns. No zap makes it fast for good.
const HASTE: i64 = 50;

/// Makes it very fast for a while, by a wand of speed monster. Says whether it zapped.
pub async fn quicken(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let Some(l) = s.quickener().filter(|_| s.found.hasted <= s.hero.turn) else {
        return Ok(false);
    };
    speed(g, l).await?;
    Ok(true)
}

async fn speed(g: &mut Game, wand: char) -> Result<(), Halt> {
    // It is not asked again soon where nothing happened. What is left of the last zap counts on (`potion.c` `speed_up`).
    let lasts = g.state.found.hasted.max(g.state.hero.turn) + HASTE;
    g.keys(format!("z{wand}.")).await?;
    g.state.found.hasted = lasts;
    Ok(())
}

impl State {
    /// The wand that makes it very fast, where it can zap that.
    fn quickener(&self) -> Option<char> {
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        let shown = !self.view.engulfed && self.view.prompt.is_none();
        let slow = !self.pack.wearing(Kind::SPEED_BOOTS);
        let wand = self.pack.find(|i| i.quickens() && !i.name.contains("unpaid"));
        wand.filter(|_| hands && shown && slow).and_then(|i| i.letter)
    }

    /// Whether it is a charged wand of speed monster that is kept for its own speed: with speed boots it is a wand like any other.
    pub fn hastens_by(&self, i: &Item) -> bool {
        i.quickens() && !self.pack.holds(Kind::SPEED_BOOTS)
    }

    /// Whether a zap of that wand pays with the Amulet, before it sets out over a level. In each turn it moves then for two thirds of a man's speed more,
    /// or a third where it is fast by itself, whatever body it is in (`allmain.c` `u_calc_moveamt`): for one move that is some forty in 62 turns, or
    /// twenty. On stairs that lead up it goes at once, and hurt with a foe beside it a move is dear.
    pub fn hurries(&self) -> bool {
        /// Less than the way over a level takes a fast one: what is left counts on.
        const LEFT: i64 = 25;
        let holds = self.ruleset.finds_gear && self.pack.relics().amulet;
        let leaves = self.level().is_some_and(|l| l.ups().contains(&self.hero.at));
        let beset = self.pressed(1) && self.hero.below(40);
        let due = self.found.hasted < self.hero.turn + LEFT;
        holds && due && !leaves && !beset && self.quickener().is_some()
    }
}

/// Makes it very fast for the way over the next level or two, with the Amulet. Says whether it zapped.
pub async fn hurry(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let Some(l) = s.quickener().filter(|_| !g.copy && s.hurries()) else {
        return Ok(false);
    };
    speed(g, l).await?;
    tracing::info!(charges = g.state.pack.charges(Kind::WAN_SPEED_MONSTER), form = ?g.state.hero.form, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "very fast by its wand");
    Ok(true)
}

/// Makes it invisible for good, by a wand of make invisible or one that copies find to be that. Whoever does not see it strikes beside it two
/// times in three as it moves (`monmove.c` `set_apparxy`), and from the Castle on that is nearly all: soldiers, minotaurs, liches, the priests
/// of the Sanctum and most demons. Only a shopkeeper minds. A wand that they find to
/// make it fast it knows from then on. Says whether it zapped.
pub async fn veil(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 16;
    let s = &g.state;
    let hands = s.hero.form.is_none_or(Form::hands) && !s.view.engulfed && s.view.prompt.is_none();
    let past = s.reached.contains(&Goal::Wand) || s.in_gehennom() || s.at_castle();
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::HALLUCINATING.0));
    let seen = !s.found.veiled && !s.hero.invisible;
    let slow = s.pack.find(|i| i.kind == Kind::WAN_SPEED_MONSTER).is_none();
    if !seen && !slow || !hands || !past || !sees || s.pressed(2) || g.copy {
        return Ok(false);
    }
    let known = |i: &&Item| seen && i.kind == Kind::WAN_MAKE_INVISIBLE && !s.found.dull.contains(&i.id);
    let odd = |i: &&Item| {
        let wand = i.kind.class() == Class::Wand && i.kind.is_unknown();
        wand && !s.found.dull.contains(&i.id) && !i.name.contains("unpaid")
    };
    let items = || s.pack.items.iter();
    let mut tries: Vec<(u32, char)> = items().filter(known).filter_map(|i| Some((i.id, i.letter?))).collect();
    if tries.is_empty() {
        tries = items().filter(odd).filter_map(|i| Some((i.id, i.letter?))).collect();
    }
    if tries.is_empty() {
        return Ok(false);
    }
    let says = |s: &State, what: &str| s.view.messages.iter().any(|m| m.contains(what));
    let vanishes = move |s: &State| seen && says(s, "ll of a sudden");
    let speeds = move |s: &State| slow && says(s, "You are suddenly moving");
    let letters: Vec<char> = tries.iter().map(|(_, l)| *l).collect();
    let set = g.copies(COPIES.max(letters.len()), "out of sight", move |i, c| {
        let l = letters[i % letters.len()];
        Box::pin(async move {
            c.copy = true;
            c.keys(format!("z{l}")).await?;
            c.answer("In what direction", ".").await.map(|_| ())
        })
    });
    let judge = |t: &Tried<()>| {
        if t.out.is_ok() && !t.died() && (vanishes(&t.state) || speeds(&t.state)) {
            Verdict::Take
        } else {
            Verdict::Never
        }
    };
    let best = set.best(judge).await;
    // With one of them found the others may still do the other thing.
    let dull = |n: usize| best.as_ref().is_none_or(|b| b.index % tries.len() == n);
    let dull = tries
        .iter()
        .enumerate()
        .filter(|(n, _)| dull(*n))
        .map(|(_, (id, _))| *id);
    g.state.found.dull.extend(dull);
    let Some(best) = best else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    g.state.found.veiled |= vanishes(&g.state);
    let fast = speeds(&g.state);
    if fast {
        g.state.found.hasted = g.state.hero.turn + HASTE;
    }
    tracing::info!(veiled = g.state.found.veiled, fast, text = %g.state.progress().summary, "out of sight");
    Ok(true)
}

/// Does what takes a hero of its own body into another one, and no more after that.
pub async fn freely<T>(
    g: &mut Game,
    act: impl for<'a> FnOnce(&'a mut Game) -> BoxFuture<'a, Result<T, Halt>>,
) -> Result<T, Halt> {
    g.state.found.lets = true;
    let done = act(g).await;
    g.state.found.lets = false;
    done
}

impl State {
    /// Whether a hero of its own body is as good as dead in it: a foe is beside it, little of its HP is left and it has nothing to drink, or an illness
    /// kills it that nothing it holds cures. Out of Gehennom a god is asked first ([`loot::beg`]).
    pub fn perishes(&self) -> bool {
        // Its own HP wait under the other body as they are, and no potion and no rest reaches them there (`allmain.c` `regen_hp`): with 19 of 137 left
        // nobody could go back.
        const LOW: i32 = 40;
        // Where those about it take half of that in a turn, the next look finds it with a few HP or dead: of 22 that were saved nine had under 13 left.
        const HALF: i32 = 50;
        const HARD: i64 = 100;
        const ASKED: i64 = 25;
        let drinks = |i: &Item| {
            let heals = [Kind::POT_FULL_HEALING, Kind::POT_EXTRA_HEALING, Kind::POT_HEALING];
            heals.contains(&i.kind) && !i.cursed()
        };
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let own = self.minds_body() && self.hero.form.is_none() && !self.hero.polymorphed;
        let deaf = self.in_gehennom() || self.hero.turn < self.found.begged + ASKED;
        let weak = self.hero.below(LOW) || self.hero.below(HALF) && self.risk() >= HARD;
        let beaten = self.pressed(1) && weak && self.pack.sum(drinks) == 0;
        let ill = self.hero.is(ILL) && (self.hero.is(Conditions::SLIMED) || self.horn().is_none());
        // Who dies anyway has nothing to lose, and one of many copies finds a body that lives on without the ring too: a Caveman whose ring was gone had
        // five charges unused through 60 lives.
        let tried = self
            .found
            .unsaved
            .is_some_and(|t| (t..t + AGAIN).contains(&self.hero.turn));
        let means = self.shifter().is_some() && (self.has_say() || !tried && !self.scaled());
        shown && own && means && deaf && (beaten || ill)
    }

    /// Whether the body that saved it is about to give out among its foes, over less of its own HP than one round of theirs may take. The blow that ends it
    /// leaves the hero there with those: a Barbarian had 2 to 8 of 166 so, and no copy of his lived to the next body.
    pub fn gives_out(&self) -> bool {
        const LOW: i32 = 35;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let borrowed = matches!(self.hero.form, Some(Form::Lich | Form::Flayer | Form::Vampire));
        let (hp, most) = self.hero.own_hp();
        let thin = 100 * hp < 40 * most;
        let tried = self.found.unsaved.is_some_and(|t| (t..t + 3).contains(&self.hero.turn));
        let means = self.shifter().is_some() && self.has_say() && !tried;
        self.minds_body() && shown && borrowed && thin && means && self.pressed(1) && self.hero.below(LOW)
    }

    /// Whether it wears the scales or the mail of a dragon: without the ring that says into what every zap makes that dragon of it, and all else that it
    /// wears falls off (`polyself.c` `polyself`). An Archeologist who starved did so three times.
    pub fn scaled(&self) -> bool {
        self.pack
            .armor(Slot::Suit)
            .is_some_and(|i| i.name.contains("dragon scale") || i.kind == Kind::GRAY_DRAGON_SCALE_MAIL)
    }

    /// Whether a hero of its own body holds what an emergency takes: the wand with a charge or what charges it, and the ring that says into what.
    pub fn bears_change(&self) -> bool {
        // An empty one has a last charge yet, one zap in 121, which copies find where it is calm (`zap.c` `zappable`): two Barbarians, one before the rock
        // and one before the ritual, held nothing else.
        let empty = |i: &Item| i.kind == Kind::WAN_POLYMORPH && i.spe == 0;
        let wand = self.shifter().is_some() || self.charges() || self.pack.items.iter().any(empty);
        self.stays() && self.has_say() && wand
    }

    /// Whether a zap can make a man of it again: it says so by the ring, and without that one zap in five does, whatever else it would become (`polyself.c`
    /// `polyself`). A dragon's mail, a vampire's body and a were's bite each settle what that is.
    fn comes_back(&self) -> bool {
        let settled = self.scaled() || self.hero.lycanthrope || self.hero.form == Some(Form::Vampire);
        self.has_say() || !settled
    }

    /// Whether something parts it from where it goes that wings cross and its feet do not: the Castle's moat and Medusa's sea with the Amulet, and water or
    /// lava before what it is after elsewhere.
    fn parted_by(&self) -> bool {
        let climbs = self.pack.relics().amulet;
        let hers = climb::by_medusa(self);
        // Earth is rock, and there is no ground on Air and Fire.
        if climbs && self.in_branch(Branch::Planes) {
            return self.crosses_in().is_some_and(|f| self.hero.form != Some(f));
        }
        let seen = || {
            self.around
                .nearest(Species::MEDUSA, self.hero.at)
                .is_some_and(|her| self.clear_to(her))
        };
        if climbs {
            let there = hers || self.dungeon.special("castle") == Some(self.hero.place);
            return there && !climb::open(self, None) && climb::open(self, Some(Form::Vampire)) && !(hers && seen());
        }
        self.hangs_over()
    }

    /// The body for a crossing: wings, which leave all its armor on, and through the rock of Earth a xorn's, with cloak and suit in the pack.
    fn crosses_in(&self) -> Option<Form> {
        match self.depth() {
            EARTH => Some(Form::Xorn),
            AIR | FIRE => Some(Form::Vampire),
            _ if self.in_branch(Branch::Planes) => None,
            _ => Some(Form::Vampire),
        }
    }

    /// The second emergency of a hero that stays in its own body, beside [`State::perishes`]: it stands before a place that it cannot pass otherwise. A
    /// Samurai with the Amulet stood on the west bank of the Castle's moat for 356 s. In the body that crosses it all armor stays on.
    pub fn ferries(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let planes = self.in_branch(Branch::Planes);
        // Out of Earth's rock it comes to Air as a xorn, which falls there.
        // Nor does an arch-lich fly there, and Earth's rock shuts it in among all that follows it: that charge is spared where few are left.
        let spare = self.depth() < EARTH || self.pack.charges(Kind::WAN_POLYMORPH) > KEPT;
        let walks = match self.hero.form {
            None => true,
            Some(Form::Xorn) => planes,
            Some(Form::Lich) => planes && spare,
            _ => false,
        };
        let own = walks && !self.hero.polymorphed && !self.hero.floats();
        let ring = self.pack.ring(Kind::RIN_LEVITATION);
        let rises = self.pack.relics().amulet && self.pack.all().any(climb::lifts);
        let calm = planes || !ring && !rises && !self.pressed(2);
        shown && own && calm && self.bears_change() && self.parted_by()
    }

    /// Whether it goes through the rock of a level that it finds no way down from, with nothing to dig with: as a xorn, cloak and suit in the pack. That
    /// body gives out at last where no charge ends it. A Barbarian in full health stood on one for 426 s, his last pick-axe gone and three wands of polymorph in the pack.
    pub fn tunnels(&self) -> bool {
        const AGAIN: i64 = 200;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let own = self.hero.form.is_none() && !self.hero.polymorphed && !self.hero.floats();
        let recent = |(place, turn): (Place, i64)| place == self.hero.place && self.hero.turn < turn + AGAIN;
        let tried = self.found.ferried.is_some_and(recent);
        // A hole that is there already is no way for one that does not come to it.
        let tool = |i: &Item| self.digs_with(i) || i.kind == Kind::WAN_DIGGING && i.spe > 0;
        let digs = self.pack.all().any(tool) && self.level().is_none_or(Level::digs_down);
        // Thrown out of that body in the rock it takes it again at once: a Monk stood shut in for 213 s.
        let shut = self.level().is_some() && self.walled();
        shown && own && !digs && self.bears_change() && self.in_gehennom() && (!tried || shut) && !self.pressed(2)
    }

    /// Whether a hero of its own body may leave the one that saved it, or that woke the Wizard, for its own again: with a charge left for the next time,
    /// and on firm ground.
    pub fn may_revert(&self) -> bool {
        /// The turns after which it tries where no copy came back: it is somewhere else by then.
        const AGAIN: i64 = 20;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        // Out of the rock it is behind it.
        let solid = matches!(self.underfoot(), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
        let borrowed = matches!(self.hero.form, Some(Form::Lich | Form::Flayer | Form::Vampire))
            || self.hero.form == Some(Form::Xorn) && !solid;
        // The one that waded the swamp carries its suit in the pack till it ends, and its last charge is for that.
        let waded = self.hero.form == Some(Form::Titan) && !self.below_swamp() && !self.may_be_swamp();
        let borrowed = borrowed || waded;
        // The Quest's nemesis takes some.
        let least = match () {
            () if waded => 0,
            () if self.saves_charges() => KEPT,
            () => 1,
        };
        let spare = self.pack.charges(Kind::WAN_POLYMORPH) > least || self.charges();
        let ill = self.hero.is(Conditions(ILL.0 | Conditions::ASTRAY.0));
        let due = self.found.bared.is_none_or(|t| self.hero.turn >= t + AGAIN);
        let means = self.comes_back() && self.shifter().is_some() && spare;
        self.stays() && shown && borrowed && means && !ill && due && !drowns(self.underfoot())
    }

    /// Whether it does so at once: nobody is near who would strike at what HP it has in its own body, which come back while it rests. In the Sanctum
    /// a lich has its teleport for the crowd, and on the Planes nobody rests.
    pub fn reverts(&self) -> bool {
        // Whoever stands further off the copies meet, or they don't.
        const NEAR: u8 = 4;
        /// The turns that a crossing on wings takes at the most.
        const CROSSES: i64 = 100;
        let over = |(place, turn): (Place, i64)| place == self.hero.place && self.hero.turn < turn + CROSSES;
        // Over the moat with the Amulet it is behind it once its feet lead to the stairs.
        let behind = || self.pack.relics().amulet && climb::open(self, None);
        if self.hero.form != Some(Form::Lich) && self.found.ferried.is_some_and(over) && !behind() || self.sees_unseen()
        {
            return false;
        }
        let crowd = self.dungeon.bottom(Branch::Gehennom) == Some(self.hero.place);
        !crowd && !self.in_branch(Branch::Planes) && !self.pressed(NEAR) && self.may_revert()
    }

    /// Whether a hero of its own body is in another one over less than half of its own HP, and has a charge for the way back, be it the last.
    pub fn hides_wounds(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let borrowed = matches!(self.hero.form, Some(Form::Lich | Form::Flayer | Form::Vampire));
        let ill = self.hero.is(Conditions(ILL.0 | Conditions::ASTRAY.0));
        let (hp, most) = self.hero.own_hp();
        let hurt = borrowed && 2 * hp < most && !ill;
        let empty = |i: &Item| i.kind == Kind::WAN_POLYMORPH && i.spe == 0 && self.has_say();
        let wand = self.shifter().is_some() || self.charges() || self.pack.items.iter().any(empty);
        self.stays() && shown && hurt && self.comes_back() && wand && !drowns(self.underfoot())
    }

    /// Whether it rests in its own body, with the Castle's wand behind it: it has lost two fifths of its HP or more, and nobody is near. It walked on with
    /// 5 to 35 of 130 till somebody met it, and then its HP waited under another body as they were.
    pub fn convalesces(&self) -> bool {
        const LOW: i32 = 70;
        const NEAR: u8 = 3;
        const AGAIN: i64 = 40;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let own = self.stays() && self.hero.form.is_none() && !self.hero.polymorphed;
        let ill = self.hero.is(Conditions(ILL.0 | Conditions::ASTRAY.0));
        let due = self.found.rested.is_none_or(|t| self.hero.turn >= t + AGAIN);
        let crowd = self.in_branch(Branch::Planes) || self.dungeon.bottom(Branch::Gehennom) == Some(self.hero.place);
        let able = !ill && !crowd && self.hero.hunger < Hunger::Weak && !drowns(self.underfoot());
        let armed = self.reached.contains(&Goal::Wand);
        shown && own && armed && able && due && self.hero.below(LOW) && !self.pressed(NEAR)
    }

    /// Whether it heals before the ritual. Three heroes began that over 10 HP of their own or fewer, and none of them had the Amulet.
    fn heals_first(&self) -> bool {
        const TRIES: u8 = 8;
        let r = self.pack.relics();
        let there = self.dungeon.vibrating() == Some(self.hero.place) && !self.invoked();
        there && r.book && r.bell && r.candelabrum && self.found.healed < TRIES && self.hides_wounds()
    }

    /// Whether it puts the ring of polymorph control on for a genetic engineer: his touch asks then what it is to be, and an arch-lich keeps on all that
    /// it wears. A Samurai without magic resistance was made a dragon twice on the way up, his mail, boots and sword gone.
    pub fn braces(&self) -> bool {
        const CONTROL: Kind = Kind::RIN_POLYMORPH_CONTROL;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let own = self.stays() && self.hero.form.is_none() && !self.hero.polymorphed;
        let worn = self
            .pack
            .items
            .iter()
            .filter(|i| i.kind.class() == Class::Ring && i.on());
        let gloves = |i: &Item| i.on() && i.slot() == Some(Slot::Gloves) && i.cursed();
        let bound = self.pack.ring_hand().is_some() || self.pack.items.iter().any(gloves);
        let free = worn.count() < 2 && !bound && !self.greasy();
        let bare = !self.has(Prop::MagicResistance);
        let tried = (self.found.stiff..self.found.stiff + AGAIN).contains(&self.hero.turn);
        let lacks = self.pack.ring(CONTROL) && !self.pack.wearing(CONTROL);
        shown && own && bare && lacks && free && !tried && self.reached.contains(&Goal::Wand)
    }
}

/// Puts that ring on ([`State::braces`]). Says whether it is on.
async fn brace(g: &mut Game) -> Result<bool, Halt> {
    if g.copy || !g.state.braces() {
        return Ok(false);
    }
    let turn = g.state.hero.turn;
    let on = match put_on(g, Kind::RIN_POLYMORPH_CONTROL).await {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => false,
        on => on.map(|()| g.state.pack.wearing(Kind::RIN_POLYMORPH_CONTROL))?,
    };
    if !on {
        g.state.found.stiff = turn;
    }
    tracing::info!(on, said = ?g.state.view.messages, "a ring for a genetic engineer's touch");
    Ok(on)
}

/// What keeps a hero of its own body alive and in its armor: another body before it dies, its own again once it is calm, and a ring for who would change
/// it. Made here and not where it is asked for, it takes no room on the stack of what goes on without it. Says whether it did something.
pub fn keeps_whole(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(async move {
        Ok(rescue(g).await?
            || ferry(g).await?
            || heal_first(g).await?
            || revert(g).await?
            || convalesce(g).await?
            || brace(g).await?)
    })
}

/// Takes another body before a place that its own does not pass ([`State::ferries`]). Says whether it changed.
async fn ferry(g: &mut Game) -> Result<bool, Halt> {
    if g.copy || !g.state.ferries() {
        return Ok(false);
    }
    let (place, turn) = (g.state.hero.place, g.state.hero.turn);
    // What no copy did it does not try again at every step.
    if g.state
        .found
        .ferried
        .is_some_and(|f| f.0 == place && turn < f.1 + AGAIN)
    {
        return Ok(false);
    }
    g.state.found.ferried = Some((place, turn));
    let Some(body) = g.state.crosses_in() else {
        return Ok(false);
    };
    let went = freely(g, move |g| Box::pin(turn_for(g, body))).await?;
    tracing::info!(went, form = ?g.state.hero.form, at = ?g.state.hero.at, ac = g.state.hero.ac, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "another body for a crossing");
    Ok(went)
}

/// Becomes a xorn before rock that it has nothing to dig with ([`State::tunnels`]). Says whether it did.
pub fn through_rock(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(async move {
        if g.copy || !g.state.stays() {
            return Ok(false);
        }
        // What a walk came to nothing over may be the last thing it was told, and that shows no status.
        if g.state.view.status.is_none() && g.state.view.prompt.is_none() {
            g.play(Request::Look).await?;
        }
        if !g.state.tunnels() {
            return Ok(false);
        }
        g.state.found.ferried = Some((g.state.hero.place, g.state.hero.turn));
        let went = freely(g, |g| Box::pin(turn_for(g, Form::Xorn))).await?;
        tracing::info!(went, form = ?g.state.hero.form, at = ?g.state.hero.at, ac = g.state.hero.ac, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a xorn for the rock");
        Ok(went)
    })
}

/// Takes the huge body that Juiblex swallows none of, for a hero that stays in its own ([`climb::wades`]). Says whether it did.
pub async fn wade(g: &mut Game, body: Form) -> Result<bool, Halt> {
    if g.copy || !g.state.stays() || !climb::wades(&g.state) {
        return Ok(false);
    }
    let went = freely(g, |g| Box::pin(turn_for(g, body))).await?;
    tracing::info!(went, form = ?g.state.hero.form, ac = g.state.hero.ac, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a body too large for the swamp");
    Ok(went)
}

async fn turn_for(g: &mut Game, body: Form) -> Result<bool, Halt> {
    refill(g).await?;
    // Whoever becomes a vampire drops the silver that it holds (`artifact.c` `retouch_equipment`), and keeps what lies in the pack.
    let silver = |i: &Item| i.kind == Kind::SILVER_SABER && !i.cursed();
    if body == Form::Vampire && g.state.pack.wielded().is_some_and(silver) {
        g.keys("w-").await?;
    }
    turn(g, body).await
}

/// Is itself again and whole before the ritual, or waits a little for copies that are ([`State::heals_first`]). Says whether it did something.
pub fn heal_first(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(heals(g))
}

async fn heals(g: &mut Game) -> Result<bool, Halt> {
    if g.copy || !g.state.heals_first() {
        return Ok(false);
    }
    g.state.found.healed += 1;
    // In the other body it first beats off who is there: a bat and a devil about the square kept a Knight in a lich with 1 of 116 HP of his own.
    if g.state.pressed(2) {
        let fought = brawl::out(g).await;
        return if let Err(halt @ (Halt::Over(_) | Halt::Lost(_))) = fought {
            Err(halt)
        } else {
            Ok(true)
        };
    }
    refill(g).await?;
    if !undoes(g, true).await? {
        g.play(Request::search(10)).await?;
    }
    Ok(true)
}

/// The HP that a charge is worth where copies of a rest are weighed.
const CHARGE: i64 = 6;

/// The hundredths of its own HP that it goes on with in its own body, well over where it needs another one at once ([`State::perishes`]).
const REVIVED: i32 = 60;

/// Rests in its own body, in copies first, as [`State::convalesces`] has it. Says whether it did.
async fn convalesce(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 32;
    const HALLOWED: usize = 128;
    /// The hundredths of its HP that it wants back at the least.
    const GAIN: i32 = 10;
    if g.copy || !g.state.convalesces() {
        return Ok(false);
    }
    let from = g.state.clone();
    let hallows = from.hallows();
    let count = if hallows { HALLOWED } else { COPIES };
    let set = g.copies(count, "a rest", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if hallows && i >= COPIES {
                hallow(c, i).await?;
            }
            recover(c, i).await
        })
    });
    let judge = |t: &Tried<()>| {
        let (s, h) = (&t.state, &t.state.hero);
        let better = 100 * (h.hp - from.hero.hp) >= GAIN * h.hp_max;
        let whole = h.form.is_none() && !h.polymorphed && h.ac <= from.hero.ac + 2 && s.robbed_of(&from) <= 0;
        if t.out.is_ok() && !t.died() && better && whole && s.view.prompt.is_none() && !s.pressed(1) {
            Verdict::Worth(i64::from(h.hp) + CHARGE * i64::from(s.pack.charges(Kind::WAN_POLYMORPH)))
        } else {
            Verdict::Never
        }
    };
    let best = set.within(Duration::from_secs(5)).best(judge).await;
    let rested = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    if !rested {
        g.state.found.rested = Some(g.state.hero.turn);
    }
    let h = &g.state.hero;
    tracing::info!(rested, hallows, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), from = from.hero.hp, hp = h.hp, hp_max = h.hp_max, turns = h.turn - from.hero.turn, foes = %g.state.about(), text = %g.state.progress().summary, "a rest in its own body");
    Ok(rested)
}

impl State {
    /// Whether it has old sheets and a charge to spare for them where it is to rest: one scroll in 28 that a zap makes is that of scare monster, on which
    /// nobody but humans, minions and the great ones of Gehennom strikes at it (`monmove.c` `onscary`), where a written Elbereth is worth nothing.
    fn hallows(&self) -> bool {
        const LEAST: u32 = 3;
        let charges = self.pack.charges(Kind::WAN_POLYMORPH) + if self.charges() { 4 } else { 0 };
        let sheets = self.pack.items.iter().any(|i| i.sound() && i.letter.is_some());
        let floor = self.hero.reaches_floor() && self.hero.form.is_none_or(Form::hands);
        charges >= LEAST && self.shifter().is_some() && sheets && floor
    }
}

/// A copy lays old sheets under its feet and zaps them. None looks at what they became: those that rest in peace on them are the ones to go on as.
async fn hallow(c: &mut Game, index: usize) -> Result<(), Halt> {
    const SHEETS: usize = 4;
    let all: Vec<char> = c
        .state
        .pack
        .items
        .iter()
        .filter(|i| i.sound())
        .filter_map(|i| i.letter)
        .collect();
    for n in 0..SHEETS.min(all.len()) {
        c.keys(format!(r"d1{}\e", all[(index + n) % all.len()])).await?;
    }
    if let Some(l) = c.state.shifter() {
        c.keys(format!("z{l}>")).await?;
    }
    Ok(())
}

/// A copy's way back to its HP in its own body: every other one drinks what heals, and then each rests and beats off who comes.
async fn recover(c: &mut Game, index: usize) -> Result<(), Halt> {
    /// The shares of its HP that the copies rest for. They come back by its level and its constitution in a hundred each turn, some one in three, and to no
    /// other body (`allmain.c` `regen_hp`).
    const FITS: [i32; 4] = [REVIVED, 70, 80, REVIVED + 5];
    let fit = FITS[index / 2 % FITS.len()];
    const DRINKS: [Kind; 3] = [Kind::POT_FULL_HEALING, Kind::POT_EXTRA_HEALING, Kind::POT_HEALING];
    const CUTS: u8 = 12;
    let ends = |went: Result<(), Halt>| match went {
        Err(halt @ (Halt::Over(_) | Halt::Lost(_))) => Err(halt),
        _ => Ok(()),
    };
    while index.is_multiple_of(2) && c.state.hero.below(fit) {
        let sound = |k: Kind| move |i: &Item| i.kind == k && !i.cursed() && !i.name.contains("unpaid");
        let Some(l) = DRINKS
            .into_iter()
            .find_map(|k| c.state.pack.find(sound(k)).and_then(|i| i.letter))
        else {
            break;
        };
        let turn = c.state.hero.turn;
        ends(drink_letter(c, l).await)?;
        if c.state.hero.turn == turn {
            break;
        }
    }
    // One in seven that it does not know heals.
    if index % 4 == 1 && c.state.hero.below(fit) {
        let new = |i: &&Item| i.kind.class() == Class::Potion && i.kind.is_unknown() && !i.name.contains("unpaid");
        let all: Vec<char> = c.state.pack.items.iter().filter(new).filter_map(|i| i.letter).collect();
        if let Some(l) = all.get(index / 4 % all.len().max(1)) {
            ends(drink_letter(c, *l).await)?;
        }
    }
    let mut cut = 0;
    while c.state.hero.below(fit) && cut < CUTS {
        // Whoever comes finds it well enough to go on: those that stayed for more died of the next one, 58 of 64 with 51 of 125 HP to begin with.
        if !c.state.hero.below(REVIVED) && !c.state.pressed(1) && c.state.pressed(4) {
            break;
        }
        // With few HP the other rests gave up as soon as somebody came, and none of them came back with more.
        if c.state.pressed(1) {
            ends(brawl::bout(c, index, 6).await)?;
        }
        let turn = c.state.hero.turn;
        let near = if c.state.pressed(3) { 1 } else { 3 };
        ends(rest(c, 200, near).await)?;
        cut += u8::from(c.state.hero.turn < turn + 20);
    }
    Ok(())
}

/// Leaves another body for its own where it is calm, and rests there in copies. Says whether it did. To rest on in the game itself cost a Samurai 72 of 95 HP,
/// as a crowd came.
async fn revert(g: &mut Game) -> Result<bool, Halt> {
    Ok(!g.copy && g.state.reverts() && leaves(g, true).await?)
}

/// Makes a man of its own kind of one in another body, by a charge: what it wears stays on, and it has its own HP again, hurt as they were (`polyself.c`
/// `newman`). Copies zap first, for one that is no weaker. Says whether it is one.
pub fn himself(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(leaves(g, false))
}

/// The same, and one that `rests` first stays where it is till it has HP to go on with, or does not change at all.
async fn leaves(g: &mut Game, rests: bool) -> Result<bool, Halt> {
    if g.copy || !g.state.may_revert() {
        return Ok(false);
    }
    undoes(g, rests).await
}

async fn undoes(g: &mut Game, rests: bool) -> Result<bool, Halt> {
    g.state.found.bared = Some(g.state.hero.turn);
    let was = g.state.hero.form;
    let done = freely(g, move |g| Box::pin(bares(g, rests))).await?;
    if done {
        g.state.found.bared = None;
    }
    let h = &g.state.hero;
    tracing::info!(done, ?was, hp = h.hp, hp_max = h.hp_max, xl = h.xl, ac = h.ac, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), foes = %g.state.about(), text = %g.state.progress().summary, "its own body again");
    Ok(done)
}

async fn bares(g: &mut Game, rests: bool) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    /// Without the ring four copies in five are something else.
    const BLINDLY: usize = 192;
    /// The least that it goes on with where nobody is near, and it can rest on.
    const ALONE: i32 = 45;
    const NEAR: u8 = 8;
    /// What it may cost: a level is some 8 HP and counts as many.
    const COST: i64 = 32;
    let from = g.state.clone();
    // It pays the sheets and one charge more where the others die.
    let hallows = rests && from.hallows();
    let count = match g.state.has_say() {
        false => BLINDLY,
        true if hallows => 3 * COPIES,
        true => COPIES,
    };
    let set = g.copies(count, "its own body", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if hallows && i >= COPIES {
                hallow(c, i).await?;
            }
            let done = become_a(c, "human", 0).await?;
            let man = c.state.hero.form.is_none() && !c.state.hero.polymorphed;
            // Whoever comes meanwhile it beats off: of those that gave up for that hardly one in Gehennom had its HP back.
            // One in eight only comes back: with nobody near and near half of its HP it rests on in sets that cost no charge ([`convalesce`]).
            if done && man && rests && i % 8 != 7 {
                recover(c, i).await?;
            }
            Ok(done && man)
        })
    });
    let mut ends: std::collections::BTreeMap<&str, u32> = std::collections::BTreeMap::new();
    let mut slain: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    let judge = |t: &Tried<bool>| {
        if let Err(Halt::Over(how)) = &t.out {
            *slain.entry(format!("{how:?}")).or_default() += 1;
        }
        let s = &t.state;
        let wears = |i: &Item| s.pack.items.iter().any(|o| o.id == i.id && o.on());
        let clad = (from.pack.items.iter()).all(|i| !i.on() || i.slot().is_none() || wears(i));
        let man = s.hero.form.is_none() && !s.hero.polymorphed && s.view.prompt.is_none();
        let fit = !rests || !s.hero.below(REVIVED) && !s.pressed(1) || !s.hero.below(ALONE) && !s.pressed(NEAR);
        let end = match t.out {
            _ if t.died() => "died",
            Err(_) => "stopped",
            Ok(false) => "something else",
            Ok(true) if !fit => "weak or pressed",
            Ok(true) if !clad => "bared",
            Ok(true) => "whole",
        };
        *ends.entry(end).or_default() += 1;
        match t.out {
            Ok(true)
                if !t.died() && man && clad && fit && s.robbed_of(&from) <= 0 && s.vigor() + COST >= from.vigor() =>
            {
                let charges = i64::from(s.pack.charges(Kind::WAN_POLYMORPH));
                Verdict::Worth(s.vigor() + i64::from(s.hero.hp) + CHARGE * charges)
            }
            _ => Verdict::Never,
        }
    };
    let best = set.within(Duration::from_secs(8)).best(judge).await;
    let mut slain: Vec<(u32, String)> = slain.into_iter().map(|(how, n)| (n, how)).collect();
    slain.sort_by(|a, b| b.cmp(a));
    slain.truncate(4);
    tracing::info!(?ends, ?slain, own = ?from.hero.own_hp(), say = from.has_say(), "copies in its own body");
    let Some(best) = best else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    Ok(g.state.hero.form.is_none() && !g.state.hero.polymorphed)
}

/// Makes an arch-lich of a hero of its own body whose life would end, for as long as that lasts: all its armor stays on. Says whether it changed.
pub async fn rescue(g: &mut Game) -> Result<bool, Halt> {
    let renews = g.state.gives_out();
    if g.copy || !renews && !g.state.perishes() {
        return Ok(false);
    }
    let (hp, charges) = (g.state.hero.own_hp().0, g.state.pack.charges(Kind::WAN_POLYMORPH));
    let went = freely(g, |g| {
        Box::pin(async move {
            if renews {
                remake(g, Form::Lich).await
            } else {
                turn(g, Form::Lich).await
            }
        })
    })
    .await?;
    g.state.found.rescues = g.state.found.rescues.saturating_add(u8::from(went));
    g.state.found.unsaved = (!went).then_some(g.state.hero.turn);
    tracing::info!(went, hp, renews, charges, form = ?g.state.hero.form, ac = g.state.hero.ac, foes = %g.state.about(), text = %g.state.progress().summary, "another body, or it is dead");
    Ok(went)
}

/// Turns it into `form`, where it has the means and is not in it. It is to be asked for again whenever the body is due: each lasts till
/// its HP are gone. What sickens or slimes the hero is cured first, by a body that ends it. Says whether it changed.
pub async fn turn(g: &mut Game, form: Form) -> Result<bool, Halt> {
    let s = &g.state;
    let winged = form == Form::Vampire;
    let form = if winged && s.remakes() < 2 && s.goes_as_lich() {
        Form::Lich
    } else {
        s.takes_for(form)
    };
    if s.hero.form == Some(form) && !s.hero.is(ILL) {
        return Ok(false);
    }
    // It comes out of the rock first.
    if winged && s.burrows() && !s.hero.is(ILL) && climb::entombed(s) {
        return Ok(false);
    }
    remake(g, form).await
}

/// Gets out from under a load with which nobody strikes a blow or zaps (`hack.c` `check_capacity`): lays down what it can do without, and
/// where nothing is left of that takes another body at once. A tengu carries a fifth of what a human does, an arch-lich less than one, and hurt legs
/// weigh on nobody that flies (`weight_cap`), as a vampire does. A Caveman in plate mail, stung in both legs, fought 199 sets of copies without a blow, and
/// a Valkyrie stood by the stairs as a tengu for 110 s, both with charges in the wand. Says whether it did something.
pub async fn unbow(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    if s.hero.load < Load::Overtaxed || s.view.prompt.is_some() {
        return Ok(false);
    }
    if loot::shed(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    // A small body that nobody chose ends by itself where it is calm.
    let waits = s.hero.polymorphed && s.hero.form.is_none() && !s.pressed(1);
    if g.copy || waits || !s.chooses() || s.in_shop() || s.view.engulfed {
        return Ok(false);
    }
    let was = s.hero.form;
    let changed = turn(g, Form::Vampire).await?;
    if changed {
        tracing::info!(?was, load = ?g.state.hero.load, foes = %g.state.about(), text = %g.state.progress().summary, "a body that bears its load");
    }
    Ok(changed)
}

/// Gets its load down to what the game lets up a stair or a ladder, which is less than Stressed (`do.c` `doup`): what is of no use to it goes, then a
/// borrowed body gives way to one that carries more, and then what it wears. A wand of make invisible made a Rogue's arch-lich too heavy, and he stood under
/// a ladder of Vlad's Tower for 60 s and 143 tries.
pub async fn unload(g: &mut Game) -> Result<(), Halt> {
    const MOST: usize = 40;
    for _ in 0..MOST {
        let s = &g.state;
        let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
        if !s.ruleset.finds_gear || s.hero.load < Load::Stressed || !shown || s.in_shop() {
            break;
        }
        let (had, borrowed) = (s.pack.weight(), s.hero.form.is_some() && s.chooses());
        if loot::shed(g).await? || loot::ease(g).await? {
            continue;
        }
        if borrowed && !g.copy && turn(g, Form::Vampire).await? {
            continue;
        }
        // One that stays in its own body lays a heavy suit down and nothing else that it wears: boots and helm are what it fights in.
        if g.state.ruleset.own_body {
            if loot::unmail(g).await? {
                continue;
            }
            break;
        }
        if !loot::pare(g, had.saturating_sub(1), true).await? {
            break;
        }
    }
    Ok(())
}

/// A copy's zaps of an empty wand of polymorph, `most` of them, for its last charge and a body of `form`, where it can say into what. Says
/// whether it has that.
pub async fn strain(c: &mut Game, form: Form, most: usize) -> Result<bool, Halt> {
    let wand = |s: &State| s.pack.find(|i| i.kind == Kind::WAN_POLYMORPH).and_then(|i| i.letter);
    let Some(body) = c.state.hero.body(form) else {
        return Ok(false);
    };
    for _ in 0..most {
        let s = &c.state;
        let able = s.chooses() && !s.hero.is(ILL) && s.hero.form.is_none_or(Form::hands) && s.view.prompt.is_none();
        let Some(l) = wand(s).filter(|_| able) else { break };
        c.keys(format!("z{l}.")).await?;
        c.answer("Become what kind of monster", format!(r"{body}\r")).await?;
        if c.state.hero.form == Some(form) {
            regain(c).await?;
            return Ok(true);
        }
    }
    Ok(false)
}

/// Has copies wear the ring of polymorph for some turns, and goes on as one that it changed into `form`, for no charge: of so many there are always
/// some, but where something kills them first. The ring is off again then, or it would change her once more. Says whether it is in that body.
async fn molt(g: &mut Game, form: Form) -> Result<bool, Halt> {
    /// The first of the copies of each set, how many they are, and the turns that they wait. Of 64 that wait 8 turns three or four change.
    const SETS: [(usize, usize, u8); 3] = [(0, 64, 8), (64, 192, 8), (256, 256, 24)];
    /// The same turns where it falls without wings, on the Planes past Earth: it has some ten to live there.
    const SOON: i64 = 2;
    let begun = g.state.hero.turn;
    let planes = g.state.in_branch(Branch::Planes);
    let falls = planes && form == Form::Air && !g.state.hero.floats();
    let again = if falls { SOON } else { AGAIN };
    if !g.state.morphs() || g.state.stiffened(g.state.hero.at, again) {
        return Ok(false);
    }
    // Whoever stands beside it kills most copies in those turns: a charge is for that, and the wait for where it is calm.
    // In the rock only what is beside it already strikes at it.
    let pressed = g.state.pressed(if g.state.walled() { 1 } else { 2 });
    if pressed && g.state.shifter().is_some() {
        return Ok(false);
    }
    // Beside a foe on Air it is no way to a body: 4 sets of 202 found one there, and 33 of 78 with nobody near. The copies that look for the portal
    // are for that turn.
    if g.state.ruleset.finds_gear && g.state.pressed(1) && planes && g.state.depth() == AIR {
        return Ok(false);
    }
    // On the Planes nothing gets calmer. Of 29 visits to Air where the first 64 copies found no wings by the ring 27 ended there, and on Earth half of
    // the heroes that found no body by it had five turns left.
    let sets = if pressed && !planes { 1 } else { SETS.len() };
    let mut ends: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    let (mut stuck, mut waited, mut asked) = (false, 0, false);
    // Whoever stands about it may have beaten the new body down again by then.
    let had = if g.state.hero.form == Some(form) {
        g.state.hero.hp
    } else {
        0
    };
    // They wait beside whoever is there, on the Planes for up to 24 turns with the Wizard of Yendor about: one that he took the Amulet from is no
    // better for its body, and what else is gone counts.
    let from = g.state.clone();
    let holds = |s: &State| s.pack.relics().amulet || !from.pack.relics().amulet;
    let mut judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() && holds(&t.state) && t.state.hero.hp > had && !t.state.hero.below(25) => {
            let gone = t.state.robbed_of(&from) / 10;
            let light = PIECE * loot::light(&t.state);
            Verdict::Worth(i64::from(t.state.hero.hp) - 5 * i64::from(t.state.hero.ac) + light - gone)
        }
        _ => {
            stuck |= t.state.found.stuck;
            waited += usize::from(t.out.is_ok() && !t.died());
            asked |= t.state.found.asked;
            let end = format!("{:?} died {}", t.out, t.died());
            *ends.entry(end.chars().take(80).collect()).or_default() += 1;
            Verdict::Never
        }
    };
    let mut best = None;
    for (from, copies, turns) in SETS.into_iter().take(sets) {
        let set = g.copies_from(from, copies, "a body by the ring", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                c.state.found.waits = turns;
                zap(c, form).await
            })
        });
        best = set.best(&mut judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some(best) = best else {
        g.state.found.stiff = begun;
        g.state.found.stiff_at = Some(Spot {
            place: g.state.hero.place,
            at: g.state.hero.at,
        });
        // So many turns with no change: it is another ring.
        const ENOUGH: usize = 128;
        /// The changes after which it is that ring for sure. A body with no hands gives its copies few dice of their own: a Samurai that sixty changes had
        /// come to took it for another ring then.
        const PROVED: u32 = 5;
        if waited >= ENOUGH && !asked && g.state.found.molts < PROVED {
            let is = |i: &&Item| i.kind == Kind::RIN_POLYMORPH;
            if let Some(look) = g.state.pack.items.iter().find(is).map(Item::known_by) {
                Arc::make_mut(&mut g.state.dungeon).looks.remove(&look);
            }
            g.state.pack.learn(|i| {
                if i.kind == Kind::RIN_POLYMORPH {
                    i.kind = Kind::unknown(Class::Ring);
                }
            });
            g.state.found.minted += 1;
            tracing::info!(waited, "no ring of polymorph after all");
        }
        g.state.pack.learn(|i| {
            if stuck && i.kind == Kind::RIN_POLYMORPH {
                i.bless = Bless::Cursed;
            }
        });
        tracing::info!(?form, ?ends, near = g.state.pressed(1), text = %g.state.progress().summary, "no copy was changed by the ring");
        return Ok(false);
    };
    g.replay(best.log).await?;
    (g.state.found.undressed, g.state.found.penned) = (0, None);
    let h = &g.state.hero;
    tracing::info!(form = ?h.form, turns = h.turn - begun, hp = h.hp, ac = h.ac, own = h.own_hp().0, molts = g.state.found.molts, hunger = ?h.hunger, text = %g.state.progress().summary, "a body by the ring");
    Ok(true)
}

/// Changes a body that is half worn for a whole one of the same kind, as that costs nothing with the ring: in a crowd every copy of a hero whose body had
/// ended was dead before the next one came. Says whether it did.
pub async fn freshen(g: &mut Game) -> Result<bool, Halt> {
    /// The hundredths of its HP under which it does, with somebody near and with nobody.
    const WORN: i32 = 50;
    const REST: i32 = 70;
    // A vampire has a way of its own to that ([`cycle`]).
    let lasts = |f: &Form| matches!(f, Form::Lich | Form::Xorn | Form::Flayer | Form::Titan);
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    match s.hero.form.filter(lasts) {
        Some(form) if !g.copy && shown && s.morphs() && s.hero.below(if s.pressed(3) { WORN } else { REST }) => {
            remake(g, form).await
        }
        _ => Ok(false),
    }
}

/// Wears both rings till the one of polymorph changes it, for so many turns at the most, and takes that off again. Says whether it did.
async fn wears(c: &mut Game, body: &str, turns: u8) -> Result<bool, Halt> {
    // It says itself what it becomes.
    c.state.found.waits = turns;
    let done = waits(c, body, turns).await;
    c.state.found.waits = 0;
    done
}

async fn waits(c: &mut Game, body: &str, turns: u8) -> Result<bool, Halt> {
    if !wear_both(c).await? {
        return Ok(false);
    }
    let mut asked = false;
    c.state.found.asked = false;
    let (had, cloak) = (holds(&c.state), c.state.pack.armor(Slot::Cloak).map(|i| i.id));
    let end = c.state.hero.turn + i64::from(turns);
    // What takes no turn is no wait.
    for _ in 0..turns {
        asked = c.answer(BECOMES, format!(r"{body}\r")).await?;
        if asked || c.state.hero.turn >= end {
            break;
        }
        bide(c, end).await?;
    }
    asked = asked || c.answer(BECOMES, format!(r"{body}\r")).await?;
    c.state.found.asked = asked;
    if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
        c.keys(r"\e").await?;
    }
    unring(c).await?;
    // The clasp of its cloak breaks open for so large a body, which can wear none: it lies there whole, and goes on again in the next one.
    let fell = cloak.is_some_and(|id| c.state.pack.items.iter().all(|i| i.id != id));
    if fell && matches!(c.state.hero.form, Some(Form::Xorn | Form::Titan)) {
        take_up(c, &had).await?;
    }
    if !c.state.keeps_ring_on() {
        let form = c.state.hero.form;
        c.state.found.stuck = c.state.pack.wearing(Kind::RIN_POLYMORPH) && form.is_none_or(Form::sheds_rings);
    }
    Ok(asked && !c.state.found.stuck)
}

/// A copy's wait till that turn, or till something comes or asks. Beside a foe the game searches only for one that insists, a turn at a time.
async fn bide(c: &mut Game, end: i64) -> Result<(), Halt> {
    let left = (end - c.state.hero.turn).clamp(1, 20) as u8;
    if left == 1 || c.state.pressed(1) {
        return c.keys("ms").await;
    }
    let turn = c.state.hero.turn;
    rest(c, left, 1).await?;
    if c.state.hero.turn == turn && c.state.view.prompt.is_none() {
        return c.keys("ms").await;
    }
    Ok(())
}

/// Says which hand a ring goes on, if the game asks.
async fn finger(g: &mut Game) -> Result<(), Halt> {
    let asked = |p: &str| p.contains("Right or Left?");
    if g.state.view.prompt.as_deref().is_some_and(asked) {
        let left = g.state.pack.ring_hand() == Some(Worn::LEFT_RING);
        g.keys(if left { "l" } else { "r" }).await?;
    }
    Ok(())
}

/// Puts the ring of polymorph and the one that chooses on, which takes both hands: what else is on them comes off. Says whether both are on.
async fn wear_both(g: &mut Game) -> Result<bool, Halt> {
    let both = [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH];
    let other = |i: &Item| i.kind.class() == Class::Ring && i.on() && !both.contains(&i.kind);
    while let Some(o) = g.state.pack.find(other).and_then(|i| i.letter) {
        g.keys(g.state.pack.takes_off(o)).await?;
        if g.state.pack.letter(o).is_some_and(Item::on) {
            let told = g.state.view.messages.iter().any(|m| m.contains("cursed"));
            g.state.pack.learn(|i| {
                if told && i.letter == Some(o) {
                    i.bless = Bless::Cursed;
                }
            });
            return Ok(false);
        }
    }
    for kind in both {
        if g.state.pack.wearing(kind) {
            continue;
        }
        let s = &g.state;
        let goes = |i: &Item| i.kind == kind && (kind == Kind::RIN_POLYMORPH_CONTROL || s.spins_for_good(i));
        // One that is not cursed comes first.
        let Some(l) = s
            .pack
            .items
            .iter()
            .filter(|i| goes(i))
            .min_by_key(|i| i.cursed())
            .and_then(|i| i.letter)
        else {
            return Ok(false);
        };
        g.keys(format!("P{l}")).await?;
        finger(g).await?;
        if !g.state.pack.wearing(kind) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Puts the ring of polymorph on for good, beside the one that chooses. Says whether it did something.
pub async fn ring_up(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    // A dragon has no hands, and claws that a ring goes on (`do_wear.c` `accessory_or_armor_on`).
    let limbs = s.hero.form.is_none_or(Form::sheds_rings);
    let on = s.pack.wearing(Kind::RIN_POLYMORPH) && s.pack.wearing(Kind::RIN_POLYMORPH_CONTROL);
    if g.copy || !shown || !limbs || on || !s.morphs() || !s.keeps_ring_on() || s.pressed(1) {
        return Ok(false);
    }
    let turn = s.hero.turn;
    if (s.found.stiff..s.found.stiff + AGAIN).contains(&turn) {
        return Ok(false);
    }
    let on = match wear_both(g).await {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => false,
        on => on?,
    };
    if !on {
        (g.state.found.stiff, g.state.found.stiff_at) = (turn, None);
    }
    tracing::info!(on, said = ?g.state.view.messages, "the ring of polymorph stays on");
    Ok(g.state.hero.turn > turn)
}

impl State {
    /// The cursed ring that keeps the one of polymorph off its hand, where it can eat that: a xorn lives on metal, and the game lets it eat a ring that it
    /// wears, cursed or not, and under cursed gloves too (`eat.c` `doeat`).
    pub fn eats_ring(&self) -> Option<char> {
        let both = [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH];
        let binds = |i: &Item| i.metal_ring() && i.on() && i.cursed() && !both.contains(&i.kind);
        let eats = self.hero.form == Some(Form::Xorn);
        // What holds it up over water goes with the ring.
        let falls = drowns(self.underfoot());
        let ring = self.pack.items.iter().find(|i| binds(i));
        ring.filter(|_| eats && !falls && self.bodiless())
            .and_then(|i| i.letter)
    }
}

/// Eats the cursed ring that keeps the one of polymorph off its hand. What is cursed is rotten as well, which may blind it or lay it out for ten turns
/// (`eat.c` `rottenfood`), so copies eat first. They choke if it is one bite too many, which a satiated one seldom does by a ring. A Ranger went up as a
/// xorn of 13 HP with such a ring on. Says whether it did something.
pub async fn eat_ring(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 16;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let (turn, place) = (s.hero.turn, s.hero.place);
    let waits = (s.found.stiff..s.found.stiff + AGAIN).contains(&turn);
    let Some(ring) = s.eats_ring().filter(|_| !g.copy && shown && !waits && !s.pressed(1)) else {
        return Ok(false);
    };
    let set = g.copies(COPIES, "a ring to eat", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            c.keys("me").await?;
            c.answer("What do you want to eat", ring).await
        })
    });
    let judge = |t: &Tried<bool>| {
        let s = &t.state;
        let ate = s.pack.letter(ring).is_none_or(|i| !i.on());
        let dazed = s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        if t.out != Ok(true) || t.died() || !ate || dazed || s.view.prompt.is_some() || s.hero.place != place {
            return Verdict::Never;
        }
        Verdict::Worth(i64::from(s.hero.hp) - 2 * (s.hero.turn - turn))
    };
    let best = set.best(judge).await;
    let ate = best.is_some();
    match best {
        Some(best) => {
            g.replay(best.log).await?;
        }
        None => (g.state.found.stiff, g.state.found.stiff_at) = (turn, None),
    }
    tracing::info!(ate, said = ?g.state.view.messages, text = %g.state.progress().summary, "a cursed ring eaten");
    Ok(ate)
}

/// Takes the ring of polymorph off, which would change it once more. What has no limbs gets no ring off (`do_wear.c` `select_off`): an elemental and
/// a worm wear it on, and say into what each time that it changes them ([`State::becomes`]).
pub async fn unring(g: &mut Game) -> Result<(), Halt> {
    let s = &g.state;
    let free = s.view.prompt.is_none() && s.view.status.is_some() && s.hero.form.is_none_or(Form::sheds_rings);
    let on = |i: &Item| i.kind == Kind::RIN_POLYMORPH && i.on();
    let stays = s.keeps_ring_on() && s.pack.wearing(Kind::RIN_POLYMORPH_CONTROL);
    if let Some(l) = s.pack.find(on).filter(|_| free && !stays).and_then(|i| i.letter) {
        return g.keys(g.state.pack.takes_off(l)).await;
    }
    let Some(l) = s.ends_conflict().filter(|_| !g.copy) else {
        return Ok(());
    };
    g.keys(s.pack.takes_off(l)).await?;
    // What is still on stays on, and is not asked for again.
    g.state.pack.learn(|i| {
        if i.letter == Some(l) && i.on() {
            i.bless = Bless::Cursed;
        }
    });
    tracing::info!(off = !g.state.pack.wearing(Kind::RIN_CONFLICT), said = ?g.state.view.messages, "the ring of conflict comes off");
    Ok(())
}

impl State {
    /// The ring of conflict that it has on once it has the Amulet, where that comes off. It was for the high priest, and the hand is for a ring that gives
    /// bodies: a Monk wore his up from the Sanctum till it was cursed, had no other body after that, and starved of it in 22 lives. In the crowd of the
    /// Sanctum it stays on, and the Planes put it on for themselves.
    pub fn ends_conflict(&self) -> Option<char> {
        let p = &self.pack;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let limbs = !self.hero.polymorphed && self.hero.form.is_none_or(Form::sheds_rings);
        let crowd = self.pressed(1) && self.dungeon.bottom(Branch::Gehennom) == Some(self.hero.place);
        let due = p.relics().amulet && shown && limbs && !crowd && !self.in_branch(Branch::Planes);
        // A cursed weapon holds the ring of its hand on, and cursed gloves hold both (`do_wear.c` `select_off`).
        let gloves = p
            .items
            .iter()
            .any(|i| i.on() && i.cursed() && i.slot() == Some(Slot::Gloves));
        let both = p.wielded().is_some_and(|w| w.cursed() && w.kind.two_handed());
        let loose = |i: &Item| !gloves && !both && p.ring_hand().is_none_or(|hand| i.worn.has(hand));
        let on = |i: &Item| i.kind == Kind::RIN_CONFLICT && i.on() && !i.cursed() && loose(i);
        p.find(on).filter(|_| due).and_then(|i| i.letter)
    }

    /// Whether it wears the ring all the time, from the Castle's wand on: it gives a whole body every hundred turns or so while the hero goes on, and
    /// sooner to the copies that walk and fight for it. From Vlad to the ritual that hand is for the ring that says where a leap goes.
    fn keeps_ring_on(&self) -> bool {
        let leaps = self.pack.relics().candelabrum && !self.invoked() && self.pack.ring(Kind::RIN_TELEPORT_CONTROL);
        self.reached.contains(&Goal::Wand) && !leaps && !self.greasy()
    }

    /// Whether the grease of Vlad's throne may still be on its hands. It lasts 100 to 200 turns, and every ring that it puts on slips off again.
    pub(super) fn greasy(&self) -> bool {
        self.found.greased.is_some_and(|t| self.hero.turn < t + 200)
    }

    /// Whether a ring of polymorph just made something else of it.
    pub fn molted(&self) -> bool {
        self.view.answered(BECOMES) && self.pack.wearing(Kind::RIN_POLYMORPH)
    }

    /// Whether the game shows it the level around it and waits with a cursor there, or did in its last step.
    pub fn browses(&self) -> bool {
        let asks = self.view.prompt.as_deref().is_some_and(|p| p.contains(BECOMES));
        // An answer to some other question plays nothing there and leaves the words in the prompt alone: 126 of 192 copies that waited for a Tourist's ring of
        // polymorph stood before that map till their turns were over.
        let said = || {
            let mut words = self.view.messages.iter().chain(&self.view.prompt);
            words.any(|m| m.contains(SENSED))
        };
        self.ruleset.finds_gear && !asks && !stock::asked(self) && said()
    }

    /// The question that a ring on its hand may ask in the middle of whatever it does, if [`State::becomes`] answers that. The one that chooses asks it
    /// too when somebody else changes the hero: a genetic engineer touched a Knight and a Monk, an Escape among their keys answered, and as a lizard or a
    /// naga they dropped helm, gloves and boots.
    pub fn may_ask(&self) -> Option<&'static str> {
        let rings = [Kind::RIN_POLYMORPH, Kind::RIN_POLYMORPH_CONTROL];
        let worn = self.ruleset.finds_gear && self.found.waits == 0 && rings.iter().any(|r| self.pack.wearing(*r));
        worn.then_some(BECOMES)
    }

    /// What it says to a ring of polymorph that it could not take off, and that changes it while it does something else.
    pub fn becomes(&self) -> Option<Request> {
        let asked = self.view.prompt.as_deref().is_some_and(|p| p.contains(BECOMES));
        let worn = self.may_ask().is_some();
        let amulet = self.pack.relics().amulet;
        let planes = amulet && (self.in_branch(Branch::Planes) || self.depth() == 1);
        // A whole one of the kind that it is in, which it chose for where it is.
        let form = match self.hero.form {
            _ if self.ruleset.own_body => Form::Lich,
            _ if planes => self.suited(),
            _ if self.veiled() => Form::Flayer,
            _ if amulet && (self.walled() || self.pocketed()) => Form::Xorn,
            Some(form) if form.hands() || form == Form::Air => form,
            // What has no hands it was for one blow.
            _ if amulet => climb::body(self),
            _ => Form::Lich,
        };
        // What is wiped out it cannot be. Its own people make a new man of it.
        let name = self
            .hero
            .body(form)
            .or_else(|| self.hero.body(Form::Lich))
            .unwrap_or("human");
        (asked && worn).then(|| Request::answer(BECOMES, format!(r"{name}\r")))
    }
}

/// The turns after which it tries again what no copy did by the ring.
const AGAIN: i64 = 15;

const BECOMES: &str = "Become what kind of monster";
/// What the game says as it opens the map of what is around the hero.
const SENSED: &str = "You sense your surroundings";

impl State {
    /// Whether it is stunned, and no body is to be had that it chooses: nothing asks into what the ring of polymorph changes it then (`polyself.c`
    /// `polyself`), and a wand that it points at itself goes off some other way (`cmd.c` `getdir`). Of 99 tries right after copies had waited in vain for
    /// a steady head 92 came to nothing, and a Tourist went from 133 HP to 5 in four turns of them.
    pub fn reels(&self) -> bool {
        self.ruleset.finds_gear && self.hero.is(Conditions::STUNNED)
    }
}

/// Turns it into `form` as [`turn`] does, though it is in one already: the new one is whole, where the HP of the old come back one in twenty
/// turns. Not while it [`State::reels`].
pub async fn remake(g: &mut Game, form: Form) -> Result<bool, Halt> {
    let s = &g.state;
    if s.stays() || s.reels() {
        return Ok(false);
    }
    let form = s.takes_for(form);
    let ill = s.hero.is(ILL);
    // Nothing can hold an elemental inside of it.
    let shut = s.view.engulfed && form != Form::Air;
    let bound = !ill && shut || s.view.prompt.is_some();
    // An elemental with the ring on has but to wait.
    let hands = s.hero.form.is_none_or(Form::hands) || s.morphs() && s.pack.wearing(Kind::RIN_POLYMORPH);
    // Where lava parts it from the only stairs it is wings or nothing: an Archeologist kept his last charge for Vlad, and stood before a
    // river of it for six minutes.
    let wakes = form == Form::Flayer && s.pack.relics().candelabrum;
    let kept = s.keeps_last() && !matches!(form, Form::Vampire | Form::Tengu) && !wakes;
    if !bound && hands && !g.copy && molt(g, form).await? {
        return Ok(true);
    }
    let s = &g.state;
    // The ring changes what has no hands too, but no wand does: a Monk tried his as a cockatrice, 96 copies for each turn, and stood for 93 s.
    let zaps = s.hero.form.is_none_or(Form::hands);
    let wand = zaps && s.shifter().or_else(|| s.strains()).is_some();
    // The ring gives that body a few turns later. The last charges are for a hero in need, and for what it cannot wait for.
    let common = matches!(form, Form::Lich | Form::Xorn | Form::Vampire);
    let few = s.pack.charges(Kind::WAN_POLYMORPH) <= KEPT && !s.charges();
    // On a floor that the rock shuts in it waits for nothing: a Valkyrie stood on one for 163 s with the last charge in her wand.
    let pocketed = form == Form::Xorn && s.pack.relics().amulet && s.pocketed();
    let penned = s.found.penned == Some(s.hero.place) || pocketed;
    let waits = !g.copy && !ill && s.morphs() && common && few && !(s.pressed(2) && s.hero.below(40)) && !penned;
    if waits || bound || !hands || !wand && !(g.copy && s.morphs()) || wand && !ill && kept {
        return Ok(false);
    }
    let chooses = s.chooses();
    // A vampire that cannot touch its ring has it again as soon as that body ends.
    if !chooses && s.has_say() {
        return Ok(false);
    }
    if g.copy {
        return if chooses { zap(g, form).await } else { Ok(false) };
    }
    let s = &g.state;
    // A xorn has 8 to 64 HP, and the walk to the Amulet takes most of them.
    // Nor does one of its own body ask before its life is at stake: 40 of 77 times no copy of a Knight out of 12 lived to it.
    let most = if s.invoked() || s.ruleset.own_body {
        4 * COPIES
    } else {
        COPIES
    };
    // Whoever is struck gets no armor off, and what a second set of copies leaves on bursts. A Samurai whom a crowd met in the Valley
    // took no xorn's body for it, and died there twelve times.
    let bursts = chooses && form == Form::Xorn && s.pressed(1) && !s.invoked();
    let (sets, copies) = match chooses {
        true => (1 + usize::from(bursts), most),
        false => (BLIND, 64),
    };
    // One that wrests the last charge from the wand has it no more, where ink or a scroll would have filled it.
    let fills = s.charges();
    let mut empty = false;
    let mut judge = |t: &Tried<bool>| {
        let held = t.state.pack.holds(Kind::WAN_POLYMORPH);
        empty |= held && t.state.shifter().is_none();
        match t.out {
            Ok(true) if !t.died() => {
                let dust = if fills && !held { 1000 } else { 0 };
                let light = PIECE * loot::light(&t.state);
                Verdict::Worth(i64::from(t.state.hero.hp) - 5 * i64::from(t.state.hero.ac) + light - dust)
            }
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in (0..sets).map(|n| n * copies) {
        let set = g.copies_from(n, copies, "another body", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if bursts && i >= copies {
                    return change(c, form, 0).await;
                }
                if i % 2 == 1 {
                    aside(c, form).await?;
                }
                zap(c, form).await
            })
        });
        best = set.best(&mut judge).await;
        if best.is_some() {
            break;
        }
    }
    let lost = best
        .as_ref()
        .is_some_and(|t| fills && !t.state.pack.holds(Kind::WAN_POLYMORPH));
    // Copies alone zapped it, and the game told them that nothing happens.
    if empty && (best.is_none() || lost) {
        g.state.pack.learn(|i| {
            if i.kind == Kind::WAN_POLYMORPH {
                i.spe = 0;
            }
        });
        // It fills an empty wand before it wrests the last charge and is left with dust and three scrolls.
        let wand = g.state.takes_charge(Kind::WAN_POLYMORPH, 0);
        if let Some(l) = wand.filter(|_| lost) {
            charge(g, l).await?;
            if g.state.shifter().is_some() {
                return Box::pin(remake(g, form)).await;
            }
        }
    }
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    (g.state.found.undressed, g.state.found.penned) = (0, None);
    let h = &g.state.hero;
    tracing::info!(form = ?h.form, hp = h.hp, ac = h.ac, said = ?g.state.view.messages.first(), "another body");
    Ok(true)
}

/// Makes a new human of a hero that starves, by a charge: whoever chooses that comes out of it fed, for 500 turns or more (`polyself.c`
/// `newman`). With no food left heroes stood weak and in a faint for thousands of turns. Says whether it is fed.
pub async fn renew(g: &mut Game) -> Result<bool, Halt> {
    // It is its own body that it has anew.
    if g.state.stays() {
        return freely(g, |g| Box::pin(renews(g))).await;
    }
    renews(g).await
}

async fn renews(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 16;
    let s = &g.state;
    let spare = s.remakes() > 1 || s.charges() || s.hero.hunger >= Hunger::Fainting;
    // After the ritual it is for the rest that a body of its own takes.
    let bound = g.copy || s.hero.polymorphed && !s.invoked() || s.view.prompt.is_some() || s.view.engulfed;
    if bound || !spare || !s.chooses() || !s.alters() {
        return Ok(false);
    }
    let set = g.copies(COPIES, "a new body", |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            become_a(c, "human", 0).await
        })
    });
    let judge = |t: &Tried<bool>| {
        let h = &t.state.hero;
        match t.out {
            Ok(true) if !t.died() && !h.polymorphed && h.hunger < Hunger::Hungry => {
                Verdict::Worth(i64::from(h.hp_max) + i64::from(h.hp))
            }
            _ => Verdict::Never,
        }
    };
    let Some(best) = set.best(judge).await else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    g.state.found.ate = g.state.hero.turn;
    tracing::info!(text = %g.state.progress().summary, "a new body with a full stomach");
    Ok(true)
}

impl State {
    /// What its own level and most HP count for where copies choose among new men. A level is some 8 HP. Past the 22nd it adds little, and makes what
    /// comes from then on stronger (`makemon.c` `adj_lev`).
    fn vigor(&self) -> i64 {
        i64::from(self.hero.own_hp().1) + 8 * i64::from(self.hero.xl.min(ENOUGH))
    }

    /// Whether it has what makes a new man of it before the Valley: the two rings, for no charge. Twice the HP brought 40 heroes no level higher with the
    /// Amulet than 40 without, and a charge is a body.
    fn remans(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        let ill = self.hero.is(Conditions(ILL.0 | Conditions::ASTRAY.0));
        let bound = self.sets_out() || self.in_branch(Branch::Quest);
        shown && hands && !ill && self.gears_up() && bound && self.morphs()
    }

    /// Whether copies look for a stronger one. Where none was they do again at another level, or `again` turns later. It gives up another body for that
    /// while it has levels to gain, and seldom.
    pub fn outgrows(&self, again: i64) -> bool {
        const SELDOM: i64 = 1000;
        let (borrowed, xl) = (self.hero.form.is_some(), self.hero.xl);
        let again = if borrowed { SELDOM.min(4 * again) } else { again };
        let settled = |(level, turn): (u8, i64)| (borrowed || xl == level) && self.hero.turn < turn + again;
        self.remans() && !(borrowed && xl >= ENOUGH) && !self.found.settled.is_some_and(settled)
    }

    /// Whether it leaves another body for its own, which is badly hurt under that: HP come back only to the body it is in.
    fn bares_wounds(&self) -> bool {
        const HURT: i32 = 70;
        const AGAIN: i64 = 300;
        let (hp, most) = self.hero.own_hp();
        let due = self.found.bared.is_none_or(|t| self.hero.turn >= t + AGAIN);
        due && self.hero.form.is_some() && 100 * hp < HURT * most && self.morphs() && self.remans()
    }
}

/// The level from which on another one is worth no more to it.
const ENOUGH: u8 = 22;

/// Becomes a new man of its own kind again and again, as the copy that gained the most: each is of two levels less to two more, with HP rolled anew for
/// every level, wears all that it wore and is fed (`polyself.c` `newman`). It ends once three sets on end brought little: one in five changes gains two
/// levels, and one vain set kept heroes at level 16 till the Valley. One that `rests` goes down next: it beats off who is near and leaves another body
/// for that, and then gets its HP back, eight times as fast as in any other. Says whether it did something.
pub async fn mature(g: &mut Game, rests: bool) -> Result<bool, Halt> {
    if g.state.stays() {
        return freely(g, move |g| Box::pin(matures(g, rests))).await;
    }
    matures(g, rests).await
}

async fn matures(g: &mut Game, rests: bool) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    /// The sets at the most.
    const SETS: usize = 12;
    /// The turns that a copy wears the rings for, in the first set and in those after vain ones: 14 of 64 change in 24, and one in five of those is of
    /// two levels more.
    const TURNS: [u8; 3] = [24, 40, 60];
    /// What a set has to bring to be worth its half a second.
    const LEAST: i64 = 8;
    /// What it may cost to have its own body back, where that is hurt.
    const COST: i64 = 24;
    const PART: i32 = 90;
    /// The turns after which it tries again, on its way and before it goes down.
    const AGAIN: i64 = 300;
    const SOON: i64 = 100;
    const NEAR: u8 = 4;
    /// The fights that it has for a calm place, and with how many at the most.
    const FIGHTS: usize = 3;
    const CROWD: usize = 3;
    let again = if rests { SOON } else { AGAIN };
    if g.copy {
        return Ok(false);
    }
    let (begun, xl, own) = (g.state.hero.turn, g.state.hero.xl, g.state.hero.own_hp());
    let mut fights = 0;
    while rests && fights < FIGHTS && g.state.pressed(NEAR) {
        let s = &g.state;
        let few = s.foes_in(NEAR).count() <= CROWD && !s.view.engulfed;
        if !few || !s.outgrows(again) && !s.bares_wounds() {
            break;
        }
        fights += 1;
        match Box::pin(brawl::out(g)).await {
            Err(Halt::Stopped(_)) => break,
            fought => fought?,
        }
    }
    let (mut sets, mut vain) = (0, 0);
    while sets < SETS && !g.state.pressed(NEAR) {
        let bares = rests && g.state.bares_wounds();
        if !bares && !g.state.outgrows(again) {
            break;
        }
        if bares {
            g.state.found.bared = Some(g.state.hero.turn);
        }
        let least = if bares { -COST } else { LEAST };
        let turns = TURNS[vain];
        let from = g.state.clone();
        // Copies of the same moment have other dice by their number alone.
        let set = g.copies_from(vain * COPIES, COPIES, "a new man", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                c.state.found.waits = turns;
                become_a(c, "human", 0).await
            })
        });
        let judge = |t: &Tried<bool>| {
            let s = &t.state;
            let wears = |i: &Item| s.pack.items.iter().any(|o| o.id == i.id && o.on());
            let clad = (from.pack.items.iter()).all(|i| !i.on() || i.slot().is_none() || wears(i));
            let whole = clad && s.robbed_of(&from) <= 0 && s.hero.load <= from.hero.load.max(Load::Burdened);
            let man = s.hero.form.is_none() && !s.hero.polymorphed && s.view.prompt.is_none();
            match t.out {
                Ok(true) if !t.died() && man && whole && s.vigor() >= from.vigor() + least => Verdict::Worth(s.vigor()),
                _ => Verdict::Never,
            }
        };
        let best = set.within(Duration::from_secs(3)).best(judge).await;
        sets += 1;
        vain = if best.is_none() { vain + 1 } else { 0 };
        if let Some(best) = best {
            g.replay(best.log).await?;
        }
        if vain >= TURNS.len() || sets >= SETS {
            g.state.found.settled = Some((g.state.hero.xl, g.state.hero.turn));
            break;
        }
    }
    let s = &g.state;
    let man = s.hero.form.is_none() && !s.hero.polymorphed && s.view.prompt.is_none() && !s.view.engulfed;
    let tired = s.hero.below(PART) && s.hero.hunger < Hunger::Hungry && !s.pressed(NEAR);
    let rested = rests && s.gears_up() && man && tired;
    if rested {
        // The ring would make something else of it meanwhile.
        let ring = |i: &Item| i.kind == Kind::RIN_POLYMORPH && i.on();
        if let Some(l) = s.pack.find(ring).and_then(|i| i.letter) {
            g.keys(g.state.pack.takes_off(l)).await?;
        }
        match mend(g, PART).await {
            Err(Halt::Stopped(_)) => {}
            done => done?,
        }
    }
    // Or why it did nothing.
    if sets > 0 || rested || rests && g.state.outgrows(again) {
        let h = &g.state.hero;
        tracing::info!(from = xl, to = h.xl, ?own, now = ?h.own_hp(), form = ?h.form, sets, vain, fights, rested, turns = h.turn - begun, foes = %g.state.about(), ac = h.ac, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a new man");
    }
    Ok(sets > 0 || rested)
}

/// Brings out one that sleeps or waits within 8 squares the straight way (`polyself.c` `domindblast`), through any wall. A blast reaches a mind 1 time in 10, and one that is hurt
/// waits no longer (`monmove.c` `m_move`), so copies send them out till it comes in sight. Says whether it did.
pub async fn rouse(g: &mut Game, foe: Species) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    // Two of the 380 bodies that a zap may give one without the ring have such a mind.
    let sets = if g.state.chooses() || g.state.hero.form == Some(Form::Flayer) {
        1
    } else {
        6
    };
    // Whoever has that body still when he comes has the most of it to come.
    let (mut shaped, mut changed) = (false, false);
    let was = (g.state.hero.form, g.state.hero.polymorphed);
    let mut ends = std::collections::BTreeMap::new();
    let mut judge = |t: &Tried<Option<bool>>| match t.out {
        Ok(Some(true)) if !t.died() => {
            let body = if t.state.hero.form == Some(Form::Flayer) {
                1000
            } else {
                0
            };
            Verdict::Worth(body + i64::from(t.state.hero.hp))
        }
        _ => {
            let out = match &t.out {
                _ if t.died() => "died".to_owned(),
                Ok(sent) => format!("{sent:?} {:?} energy {}", t.state.hero.form, t.state.energy() / 10 * 10),
                Err(halt) => format!("{halt}").chars().take(40).collect(),
            };
            *ends.entry(out).or_insert(0u32) += 1;
            shaped |= matches!(t.out, Ok(Some(_)));
            changed |= was != (t.state.hero.form, t.state.hero.polymorphed);
            Verdict::Never
        }
    };
    let mut best = None;
    for n in 0..sets {
        let set = g.copies_from(n * COPIES, COPIES, "a blast", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                blast(c, foe).await
            })
        });
        set.better(&mut best, &mut judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some((_, best)) = best else {
        tracing::info!(shaped, changed, at = ?g.state.hero.at, ?ends, text = %g.state.progress().summary, "no blast brought him");
        // The wand has nothing left, whatever it is counted on for: a Knight stood there for three minutes with it.
        if !shaped && !changed && g.state.hero.form != Some(Form::Flayer) {
            g.state.pack.learn(|i| {
                if i.kind == Kind::WAN_POLYMORPH {
                    i.spe = 0;
                }
            });
        }
        return Ok(false);
    };
    let copy = best.index;
    let same = g.replay(best.log).await?;
    tracing::info!(copy, same, hp = g.state.hero.hp, foes = %g.state.about(), "a blast");
    Ok(g.state.sees(foe, u8::MAX))
}

/// Swallows one that stands about it for what he has, where a copy does: of the Wizard's 100 HP or more a mind flayer takes a third in a turn,
/// and he is gone again before the rest. Says whether it has that.
pub async fn devour(g: &mut Game, foe: Species, relic: Kind) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    /// Sets of copies for one with no charge for a worm: the body that woke him goes on, and a few times in a hundred it has him before he is
    /// gone.
    const SETS: usize = 3;
    let worm = g.state.chooses() && g.state.alters();
    let sets = [(true, usize::from(worm)), (false, SETS)];
    for (worm, n) in sets
        .into_iter()
        .flat_map(|(worm, sets)| (0..sets).map(move |n| (worm, n)))
    {
        if !worm && g.state.hero.form != Some(Form::Flayer) || !g.state.sees(foe, 4) {
            return Ok(false);
        }
        let set = g.copies_from(n * COPIES, COPIES, "a meal", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if worm {
                    swallow(c, foe, relic, i % 4 != 1).await
                } else {
                    rend(c, foe, relic).await
                }
            })
        });
        let was = g.state.hero.form;
        let (mut changed, mut last) = (false, Vec::new());
        let judge = |t: &Tried<bool>| match t.out {
            // One that left another relic there is worse than any that did not, and then one that bit a green slime: a Samurai won the Book four times, and
            // was slime before he came to the square.
            Ok(true) if !t.died() => {
                let (r, h) = (t.state.pack.relics(), &t.state.hero);
                let doomed = DOOMED * i64::from(h.is(Conditions::DEADLY));
                Verdict::Worth(10_000 * r.of(r) as i64 + i64::from(h.hp) - doomed)
            }
            _ => {
                let h = &t.state.hero;
                changed |= t.died() || h.form != was;
                last.push((
                    h.form,
                    h.hp,
                    h.turn,
                    t.state.sees(foe, 1),
                    t.state.view.messages.last().cloned(),
                ));
                Verdict::Never
            }
        };
        if let Some(best) = set.best(judge).await {
            g.replay(best.log).await?;
            let has = g.state.pack.holds(relic);
            if has {
                g.state.slain(foe);
            }
            tracing::info!(copy = best.index, worm, has, hp = g.state.hero.hp, said = ?g.state.view.messages, "swallowed him");
            return Ok(has);
        }
        last.truncate(8);
        tracing::info!(worm, changed, turn = g.state.hero.turn, foes = %g.state.about(), ?last, "no copy swallowed him");
        // The wand was counted on for a charge that it has not.
        if worm && !changed {
            g.state.pack.learn(|i| {
                if i.kind == Kind::WAN_POLYMORPH {
                    i.spe = 0;
                }
            });
        }
    }
    Ok(false)
}

/// A copy's try at one who stands about it, as the mind flayer it is: five tentacles take a third of the Wizard's HP in a turn. Says whether
/// it has the relic.
async fn rend(c: &mut Game, foe: Species, relic: Kind) -> Result<bool, Halt> {
    const TURNS: usize = 30;
    for _ in 0..TURNS {
        if c.state.hero.form != Some(Form::Flayer) {
            break;
        }
        let me = c.state.hero.at;
        let seen = c.state.foes_in(1).find(|m| m.species == Some(foe)).map(|m| m.at);
        let unseen = || c.state.foes_in(1).find(|m| m.species.is_none()).map(|m| m.at);
        let Some(dir) = seen.or_else(unseen).and_then(|at| me.toward(at)) else {
            c.play(Request::search(1)).await?;
            continue;
        };
        c.keys(format!("F{}", dir.key())).await?;
        if !c.state.view.messages.iter().any(|m| m.contains("You kill ")) {
            continue;
        }
        c.keys(dir.key()).await?;
        // The Wizard takes them all from who meets him.
        pick_up(c, &["papyrus", "silver bell", "candelabrum"]).await?;
        if c.state.pack.holds(relic) {
            c.state.slain(foe);
            return Ok(true);
        }
    }
    Ok(false)
}

async fn blast(c: &mut Game, foe: Species) -> Result<Option<bool>, Halt> {
    /// Each takes 10 points of energy.
    const BLASTS: usize = 12;
    /// Who is awake comes beside it. A blind one with a mind like that sees him asleep in his tower, and stood before that for minutes.
    const BESIDE: u8 = 4;
    /// The turns he takes to come.
    const COMES: usize = 4;
    let said = |s: &State, what: &str| s.view.messages.iter().any(|m| m.contains(what));
    let mut shaped = false;
    for _ in 0..BLASTS {
        if c.state.sees(foe, BESIDE) {
            return Ok(Some(true));
        }
        c.keys(r"#monster\r").await?;
        if !said(&c.state, "psychic energy") {
            if shaped || said(&c.state, "lack the energy") || !zap(c, Form::Flayer).await? {
                return Ok(shaped.then_some(false));
            }
            shaped = true;
            continue;
        }
        if said(&c.state, "lock in on") {
            for _ in 0..COMES {
                if c.state.sees(foe, BESIDE) {
                    return Ok(Some(true));
                }
                c.play(Request::search(1)).await?;
            }
        }
    }
    Ok(Some(c.state.sees(foe, BESIDE)))
}

/// Takes off what a body too large or too small for it would burst or drop. Says whether it is off, or need not be.
pub async fn undress(g: &mut Game) -> Result<bool, Halt> {
    // A blow stops it. After the ritual no armor is worth what waiting for it costs, and what is left on bursts.
    let tries = if g.state.invoked() { 3 } else { 1 };
    if !g.state.bares() {
        return Ok(false);
    }
    for slot in [Slot::Cloak, Slot::Suit].repeat(tries) {
        let Some(l) = g.state.pack.armor(slot).and_then(|a| a.letter) else {
            continue;
        };
        match g.keys(format!(r"T{l}\e")).await {
            Err(Halt::Refused(_)) => {}
            off => off?,
        }
        if g.state.pack.armor(slot).is_some() && !g.state.invoked() {
            return Ok(g.state.pack.armor(slot).is_some_and(Item::cursed) && g.state.bares());
        }
    }
    Ok(true)
}

async fn zap(g: &mut Game, form: Form) -> Result<bool, Halt> {
    // On the way up no other body than a xorn is worth the turns: what is left on falls.
    // Nor does a cursed coat keep one from a body so small that it falls off.
    let falls = |s: &State| form == Form::Tengu && !s.bares();
    // But a hero of its own body climbs in its suit, and lays that by where nobody strikes it meanwhile.
    let keeps = form == Form::Xorn || g.state.ruleset.own_body && !g.state.pressed(1);
    let ready = form.dresses() || falls(&g.state) || g.state.pack.relics().amulet && !keeps;
    // That it is cursed shows as it is taken off: 64 copies of a Healer in plate mail gave their leap up there, nine times over.
    if !ready && !undress(g).await? && !falls(&g.state) {
        return Ok(false);
    }
    // Nobody zaps under such a load (`zap.c` `dozap`): the ghoul that a sickness had made of a hero stood at the stairs for five minutes with
    // five charges in its wand. It lays down what is heavy, and takes that up in the new body.
    // Other wands go too, and what a rule holds on to, as the Bell, stays: a Caveman's copies stopped at that, and his plate mail kept him a lich.
    let had = holds(&g.state);
    let mut held: Vec<u32> = Vec::new();
    while g.state.hero.load >= Load::Overtaxed {
        let zaps = |i: &Item| i.kind == Kind::WAN_POLYMORPH;
        let spare = |i: &&Item| !i.on() && !i.worn.has(Worn::WIELDED) && !zaps(i) && !held.contains(&i.id);
        let heaviest = g.state.pack.items.iter().filter(spare).max_by_key(|i| i.weight());
        let (Some((id, l)), weight) = (heaviest.and_then(|i| Some((i.id, i.letter?))), g.state.pack.weight()) else {
            return Ok(false);
        };
        match g.keys(format!(r"d{l}\e")).await {
            Err(Halt::Refused(_)) => held.push(id),
            went => went?,
        }
        if g.state.pack.weight() >= weight && !held.contains(&id) {
            return Ok(false);
        }
    }
    let changed = change(g, form, 0).await?;
    if changed && form != Form::Tengu {
        take_up(g, &had).await?;
    }
    Ok(changed)
}

/// A copy's change into `form` whatever that does to its armor. Says whether it changed.
pub async fn burst(c: &mut Game, form: Form) -> Result<bool, Halt> {
    burst_past(c, form, 0).await
}

/// The same with dice of its own at no time: it asks first for a Kop, `kops` times. None is to be had, and the game throws a die to find that out
/// before it asks again (`makemon.c` `mkclass_poly`). It asks five times at the most.
pub async fn burst_past(c: &mut Game, form: Form, kops: usize) -> Result<bool, Halt> {
    let s = &c.state;
    let form = s.takes_for(form);
    // What has no hands drops all that it holds and wears, and few of those fly.
    let falls = !form.hands() && form != Form::Air && drowns(s.underfoot());
    let able = !falls && s.alters() && s.chooses() && !s.view.engulfed && s.view.prompt.is_none();
    if !able || s.hero.form == Some(form) || !s.hero.form.is_none_or(Form::hands) {
        return Ok(false);
    }
    // What falls off is taken up again at once, in one move: the worm that swallowed the high priest left his gloves, boots, helm and shield by
    // the altar in every game.
    let had = holds(&c.state);
    let light = !c.state.light().is_empty();
    let changed = change(c, form, kops).await?;
    // A cockatrice can lift none of it. Where a blow ended the new body in the same turn all of it lies there as well: a Tourist and a Priest came
    // away with the Amulet and left nine and four points of armor on that square. And an umber hulk's hands close no cloak.
    if light && form != Form::Cockatrice {
        if changed && !form.hands() {
            take_up(c, &had).await?;
        } else {
            regain(c).await?;
        }
        let holds = c.state.pack.items.iter().filter(|i| loot::lasts(i)).count();
        tracing::debug!(holds, said = ?c.state.view.messages, prompt = ?c.state.view.prompt, "took up what fell off it");
    }
    Ok(changed)
}

impl State {
    /// The energy that the status line shows.
    pub fn energy(&self) -> i32 {
        let after = self.view.text.split("Pw:").nth(1).unwrap_or_default();
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().unwrap_or(0)
    }

    /// The way that a dragon's breath takes to a square.
    pub fn breath_to(&self, at: Square) -> Option<Dir> {
        const FAR: u8 = 7;
        let near = self.hero.at.dist(at) <= FAR && self.clear_to(at);
        self.hero.at.toward(at).filter(|_| near)
    }
}

/// What one gaze takes of an umber hulk's energy.
const GAZE: i32 = 15;

/// A copy's way through a crowd of the Sanctum: one gaze as an umber hulk confuses all that it sees, whatever they resist (`polyself.c`
/// `dogaze`), and most of those stumble about in place of striking for some fifty turns. Then it is what it was again, with `left` charges at the
/// least. Says whether it gazed.
pub async fn daze(c: &mut Game, left: u32) -> Result<bool, Halt> {
    const CROWD: usize = 4;
    let s = &c.state;
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::HALLUCINATING.0));
    let able = sees && s.energy() >= GAZE && s.remakes() >= 2 + left;
    let was = s.hero.form.unwrap_or(Form::Xorn);
    if !able || s.foes_in(6).count() < CROWD || !burst(c, Form::Hulk).await? {
        return Ok(false);
    }
    gaze(c).await?;
    burst(c, was).await?;
    Ok(true)
}

/// Gazes as an umber hulk, if it is one with the energy for that.
pub async fn gaze(c: &mut Game) -> Result<(), Halt> {
    if c.state.hero.form != Some(Form::Hulk) || c.state.energy() < GAZE {
        return Ok(());
    }
    c.keys(r"#monster\r").await?;
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    Ok(())
}

/// What one breath takes of a dragon's energy (`polyself.c` `dobreathe`).
pub const BREATH: i32 = 15;

/// Breathes at a square, as a black dragon. Says whether it did.
pub async fn breathe(c: &mut Game, at: Square) -> Result<bool, Halt> {
    let s = &c.state;
    let able = s.hero.form == Some(Form::Dragon) && s.energy() >= BREATH && s.view.prompt.is_none() && !s.view.engulfed;
    let Some(dir) = s.breath_to(at).filter(|_| able) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    c.keys(r"#monster\r").await?;
    c.answer("In what direction", dir.key()).await?;
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    Ok(c.state.hero.turn > turn)
}

/// Breathes at who stands beside it, as a black dragon: nothing is left of four in five. Says whether it did.
pub async fn scorch(c: &mut Game) -> Result<bool, Halt> {
    let s = &c.state;
    if s.hero.form != Some(Form::Dragon) || s.energy() < BREATH {
        return Ok(false);
    }
    let near = s.foes_in(1).filter(|m| m.hostile());
    let Some(at) = near.map(|m| m.at).next() else {
        return Ok(false);
    };
    breathe(c, at).await
}

/// Changes it into `form` with what it has on.
async fn change(g: &mut Game, form: Form, kops: usize) -> Result<bool, Halt> {
    let ill = g.state.hero.is(ILL);
    let body = match () {
        _ if g.state.hero.is(Conditions::SLIMED) => Some(BURNS),
        _ if ill => Some(CURED),
        _ => g.state.hero.body(form),
    };
    let Some(body) = body else { return Ok(false) };
    if !become_a(g, body, kops).await? {
        return Ok(false);
    }
    let h = &g.state.hero;
    // Among the Castle's soldiers a flayer eats men. A Ranger whom a zap had made one came to a Luck of -4 there, at which four wishes in
    // five are refused (`zap.c` `zapnodir`), and lost her last so, in four replays of sixteen.
    let eats = |f: Form| f == Form::Flayer && g.state.at_castle() && !g.state.cannibal();
    let fits = |f: Form| f == form || form == Form::Lich && f.dresses() && !eats(f);
    // A salamander is none of the bodies it goes on in, and yet what saves one that turns to slime.
    Ok(if ill { !h.is(ILL) } else { h.form.is_some_and(fits) })
}

/// What it says to be where the game asks that and nobody had a body in mind.
pub fn asked_for(s: &State) -> Form {
    match s.hero.form {
        // An arch-lich keeps on all that it wears, but falls into water.
        Some(form) if s.ruleset.own_body && s.hero.floats() && drowns(s.underfoot()) => form,
        _ if s.ruleset.own_body => Form::Lich,
        // The genetic engineers that come to a hero on the Planes ask too.
        _ if s.in_branch(Branch::Planes) => s.suited(),
        // One bite of a worm is the high priest's end.
        _ if s.invoked() && !s.pack.relics().amulet && s.foes_in(1).any(|m| m.is(&[Species::HIGH_CLERIC])) => {
            Form::Worm
        }
        Some(Form::Xorn) => Form::Xorn,
        // Over water its wings are all that bears it: vampires halfway over Medusa's sea became xorns, fell in, and lost cloak, scrolls and half of their HP.
        Some(form) if climb::soars(s) || s.hero.floats() && drowns(s.underfoot()) => form,
        // Worn down to its own body in the rock, a Monk was asked there by his ring, became an arch-lich, and stood shut in for 213 s.
        // So did a Valkyrie for 163 s on the one square of floor in the rock of Baalzebub's lair.
        _ if s.pack.relics().amulet && (s.walled() || s.pocketed()) => Form::Xorn,
        // Wings do not get out of a maze's closed part, and rock is no wall to a xorn.
        // The moat, Medusa's water and the rock of Earth lie ahead of one that has left Gehennom, and Medusa's gaze is nothing to it.
        _ if s.pack.relics().amulet && !(s.in_gehennom() && climb::open(s, Some(Form::Air))) => Form::Xorn,
        // It has the most HP, they come back, and it has hands. An elemental has 40, and a Barbarian came to Orcus as one with three charges
        // that she could not zap.
        _ => Form::Lich,
    }
}

/// A trap that changes it asks what into, with the ring on, and gives it a whole body for no charge: a Priest who said nothing went on as
/// something that lays eggs, under a pack it could not move. Says whether it was asked.
pub async fn asked(g: &mut Game) -> Result<bool, Halt> {
    const ASKS: &str = "Become what kind of monster";
    let s = &g.state;
    if !s.ruleset.finds_gear || !s.view.prompt.as_deref().is_some_and(|p| p.contains(ASKS)) {
        return Ok(false);
    }
    let form = asked_for(s);
    // It has to be something.
    let mut bodies = [form].into_iter().chain(Form::ALL);
    let body = bodies.find_map(|f| g.state.hero.body(f)).unwrap_or_default();
    g.answer(ASKS, format!(r"{body}\r")).await
}

/// Puts on the ring that lets it say what to become, if it has one. Says whether that is on, or there is none that would go on in any body.
async fn steer(g: &mut Game) -> Result<bool, Halt> {
    const CONTROL: Kind = Kind::RIN_POLYMORPH_CONTROL;
    if g.state.chooses() && !g.state.pack.wearing(CONTROL) {
        match put_on(g, CONTROL).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => return Ok(false),
            on => on?,
        }
    }
    Ok(g.state.pack.wearing(CONTROL) || !g.state.has_say())
}

/// Zaps itself and says what it is to be, after so many Kops. Says whether it zapped.
///
/// Every change by the wand comes through here, and a hero that stays in its own body makes none but by [`freely`], whatever asks for it.
async fn become_a(g: &mut Game, body: &str, kops: usize) -> Result<bool, Halt> {
    if g.state.stays() {
        return Ok(false);
    }
    const ZAPS: usize = 100;
    /// The turns that a copy of something else wears the ring for.
    const WAITS: u8 = 8;
    let waits = g.state.found.waits;
    if g.state.morphs() && (waits > 0 || g.state.shifter().is_none()) {
        return wears(g, body, if waits > 0 { waits } else { WAITS }).await;
    }
    let steers = steer(g).await?;
    let full = g.state.shifter();
    let Some(wand) = full.or_else(|| g.state.strains()).filter(|_| steers) else {
        return Ok(false);
    };
    for _ in 0..if full.is_some() { 1 } else { ZAPS } {
        // Where nothing happens it waits a turn for the dot.
        match g.keys(format!("z{wand}.")).await {
            Err(Halt::Refused(_)) => return Ok(false),
            zapped => zapped?,
        }
        if g.state.view.prompt.is_some() || g.state.pressed(1) {
            break;
        }
    }
    // Nobody told it how many charges a wished wand has: a Caveman counted one more, and met Vlad 40 times with a wand that did nothing.
    if full.is_some() && g.state.shifter().is_none() && g.state.view.prompt.is_none() {
        refill(g).await?;
        if let Some(l) = g.state.shifter() {
            g.keys(format!("z{l}.")).await?;
        }
    }
    for _ in 0..kops {
        g.answer(BECOMES, r"K\r").await?;
    }
    g.answer(BECOMES, format!(r"{body}\r")).await?;
    if g.state.view.prompt.is_some() || g.state.view.status.is_none() {
        g.keys(r"\e").await?;
    }
    Ok(true)
}

impl State {
    /// The rings it has no use for, by their letters.
    pub fn junk_rings(&self) -> Vec<char> {
        const KEPT: [Kind; 5] = [
            Kind::RIN_POLYMORPH,
            Kind::RIN_FREE_ACTION,
            Kind::RIN_LEVITATION,
            Kind::RIN_TELEPORT_CONTROL,
            Kind::RIN_POLYMORPH_CONTROL,
        ];
        let junk = |i: &&Item| {
            i.kind.class() == Class::Ring && !i.on() && !KEPT.contains(&i.kind) && !i.name.contains("unpaid")
        };
        self.pack.items.iter().filter(junk).filter_map(|i| i.letter).collect()
    }
}

impl State {
    /// The rings that may become one of polymorph: beside those of no use the one on its other hand, and a second one of polymorph control.
    fn blank_rings(&self) -> Vec<char> {
        let kept = [Kind::RIN_FREE_ACTION, Kind::RIN_LEVITATION, Kind::RIN_TELEPORT_CONTROL];
        let control = |i: &&Item| i.kind == Kind::RIN_POLYMORPH_CONTROL;
        let chooser = self
            .pack
            .items
            .iter()
            .filter(control)
            .max_by_key(|i| i.on())
            .map(|i| i.id);
        let blank = |i: &&Item| {
            let used = kept.contains(&i.kind) || Some(i.id) == chooser || i.name.contains("unpaid");
            i.kind.class() == Class::Ring && !used && !i.cursed()
        };
        self.pack.items.iter().filter(blank).filter_map(|i| i.letter).collect()
    }
}

/// Makes the ring of polymorph control of one it has no use for: a zap down turns a ring into any of the 28 kinds, and breaks one in eight
/// (`zap.c` `poly_obj`). Copies zap, put on what came of it, and learn what that is as they zap themselves: only with that ring are they
/// asked what to become. The hero plays what such a copy did up to there. Says whether it has it.
pub async fn forge(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    const COPIES: usize = 64;
    let s = &g.state;
    let rings = s.junk_rings();
    let free = |at: Square| {
        let clear = !s.found.things.contains_key(&(at.cell() as u16)) && s.monster_at(at).is_none();
        s.bare(at) && clear && !s.boulders().contains(&at)
    };
    let at = s.hero.at;
    // What else lies there would change too.
    let step = if free(at) {
        Some(None)
    } else {
        at.around().find(|(_, q)| free(*q)).map(|(dir, _)| Some(dir))
    };
    let calm = !s.pressed(4) && !s.view.engulfed && s.view.prompt.is_none() && s.hero.reaches_floor();
    let charged = s.shifter().is_some() && s.pack.charges(Kind::WAN_POLYMORPH) > 1;
    // Elsewhere the dice are others: a Barbarian whose copies failed once at the Castle went through the Quest and the Valley without it.
    let untried = s.found.forged < rings.len() || s.found.anvil != Some(s.hero.place);
    let Some(step) = step.filter(|_| calm && charged && !s.has_say() && !rings.is_empty() && untried) else {
        return Ok(false);
    };
    let judge = |t: &Tried<Option<(char, usize)>>| match t.out {
        Ok(Some(_)) if !t.died() && !t.state.hero.below(20) => Verdict::Take,
        _ => Verdict::Never,
    };
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let rings = rings.clone();
        let set = g.copies_from(n, COPIES, "a ring", move |i, c| {
            let rings = rings.clone();
            Box::pin(async move {
                c.copy = true;
                if let Some(dir) = step {
                    c.keys(dir.key()).await?;
                }
                shifted(c, i).await?;
                try_ring(c, rings[i % rings.len()]).await
            })
        });
        best = set.best(judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some((ring, log)) = best.and_then(|t| {
        let (ring, steps) = t.out.ok().flatten()?;
        let mut log = t.log;
        log.truncate(steps);
        Some((ring, log))
    }) else {
        (g.state.found.forged, g.state.found.anvil) = (rings.len(), Some(g.state.hero.place));
        tracing::info!(rings = rings.len(), "no copy made the ring");
        // Of 256 copies with two charges eight or so are asked. A Healer's wand had one less than it took it for, and it tried on every level down
        // to the Castle and lost 150 s to that.
        sound(g).await?;
        return Ok(false);
    };
    g.replay(log).await?;
    g.state.pack.learn(|i| {
        if i.letter == Some(ring) && i.kind.class() == Class::Ring {
            i.kind = Kind::RIN_POLYMORPH_CONTROL;
        }
    });
    tracing::info!(made = g.state.has_say(), charges = g.state.pack.charges(Kind::WAN_POLYMORPH), said = ?g.state.view.messages, "a ring");
    Ok(true)
}

impl State {
    /// Whether no zap makes the ring that says into what: it has no other ring for that, or copies of its zaps made none here.
    pub fn forged_out(&self) -> bool {
        let rings = self.junk_rings().len();
        rings == 0 || self.found.forged >= rings
    }
}

/// Makes a ring of polymorph of one it has no use for, as [`forge`] makes the other: one zap in 28 does, and what a ring is shows as it changes the
/// copy that has both on, 1 turn in 100. A zap leaves a curse on it (`zap.c` `poly_obj`), and one that does not come off again is none to have. It is
/// worth the last charge, as it takes the place of all that would come after. Says whether it has it.
pub async fn mint(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 8;
    const COPIES: usize = 128;
    /// The sets in vain after which it goes on without.
    const VAIN: u8 = 2;
    let s = &g.state;
    let rings = s.blank_rings();
    let calm = !s.pressed(4) && !s.view.engulfed && s.view.prompt.is_none() && s.hero.reaches_floor();
    let hands = s.hero.form.is_none_or(Form::hands) && !s.hero.is(Conditions::BLIND) && !s.in_branch(Branch::Planes);
    let due = s.chooses()
        && !s.ring_bound()
        && !s.pack.holds(Kind::RIN_POLYMORPH)
        && s.shifter().is_some()
        && !rings.is_empty();
    let untried = s.found.minted < VAIN && s.found.mint != Some(s.hero.place);
    if g.copy || !calm || !hands || !due || !untried || s.in_shop() {
        return Ok(false);
    }
    if let Some(went) = super::scribe::to_floor(g).await? {
        g.state.found.mint = (!went).then_some(g.state.hero.place);
        return Ok(went);
    }
    // A zap breaks one that is cursed 1 time in 3, and what comes of it is of no use.
    let rings = sound_rings(g, rings).await?;
    if rings.is_empty() {
        g.state.found.mint = Some(g.state.hero.place);
        tracing::info!(bound = g.state.ring_bound(), "no sound ring for one of polymorph");
        return Ok(false);
    }
    let begun = g.clock.now();
    let (mut best, mut told, mut ends) = (None, None, std::collections::BTreeMap::new());
    let mut looks = std::collections::BTreeMap::new();
    for n in (0..SETS).map(|n| n * COPIES) {
        let judge = |t: &Tried<Proof>| {
            let (end, verdict) = match &t.out {
                Ok(Proof::Is { look, sound: Some(_) }) => {
                    told = Some(look.clone());
                    ("sound", Verdict::Take)
                }
                Ok(Proof::Is { look, sound: None }) => {
                    told = Some(look.clone());
                    ("cursed", Verdict::Never)
                }
                Ok(Proof::Not(look)) => {
                    *looks.entry(look.clone()).or_insert(0u32) += 1;
                    ("no change", Verdict::Never)
                }
                Ok(Proof::Nothing) => ("no ring", Verdict::Never),
                Ok(Proof::Empty) => ("no charge", Verdict::Never),
                Err(Halt::Over(_)) => ("died", Verdict::Never),
                Err(_) => ("stopped", Verdict::Never),
            };
            *ends.entry(end).or_insert(0u32) += 1;
            verdict
        };
        let rings = rings.clone();
        let set = g.copies_from(n, COPIES, "a ring of polymorph", move |i, c| {
            let rings = rings.clone();
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                prove(c, rings[i % rings.len()]).await
            })
        });
        best = set.best(judge).await;
        // From now on the look of a ring tells, and copies need not wear each.
        if let Some(look) = told.take() {
            Arc::make_mut(&mut g.state.dungeon)
                .looks
                .insert(look, Kind::RIN_POLYMORPH);
        }
        if best.is_some() || ends.contains_key("no charge") {
            break;
        }
    }
    if best.is_none() && ends.contains_key("no charge") {
        g.state.pack.learn(|i| {
            if i.kind == Kind::WAN_POLYMORPH {
                i.spe = 0;
            }
        });
        tracing::info!(?ends, "no charge for a ring of polymorph");
        return Ok(false);
    }
    let took = (g.clock.now() - begun).as_secs();
    let Some((ring, log)) = best.and_then(|t| {
        let Ok(Proof::Is {
            sound: Some((ring, steps)),
            ..
        }) = t.out
        else {
            return None;
        };
        let mut log = t.log;
        log.truncate(steps);
        Some((ring, log))
    }) else {
        (g.state.found.minted, g.state.found.mint) = (g.state.found.minted + 1, Some(g.state.hero.place));
        tracing::info!(rings = rings.len(), ?ends, ?looks, took, foes = %g.state.about(), text = %g.state.progress().summary, "no copy made a ring of polymorph");
        return Ok(false);
    };
    let same = g.replay(log).await?;
    g.state.mars();
    if same {
        g.state.pack.learn(|i| {
            if i.letter == Some(ring) && i.kind.class() == Class::Ring {
                (i.kind, i.bless) = (Kind::RIN_POLYMORPH, Bless::Uncursed);
            }
        });
    }
    tracing::info!(made = g.state.morphs(), ?ends, ?looks, took, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), said = ?g.state.view.messages, text = %g.state.progress().summary, "a ring of polymorph");
    Ok(true)
}

/// Has copies try on the way up which of the rings that take the hand of the one that gives bodies come off again, once and after each curse that it heard
/// of since. One that was cursed in the pack went on for a hop, and there was no new body after that. It takes no turn.
pub async fn tries_rings(g: &mut Game) -> Result<(), Halt> {
    const TAKE_IT: [Kind; 2] = [Kind::RIN_TELEPORT_CONTROL, Kind::RIN_LEVITATION];
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    let due = s.found.tested.is_none_or(|t| s.hero.cursed_turn > Some(t));
    let climbs = s.ruleset.finds_gear && s.pack.relics().amulet && s.pack.gives_bodies();
    if g.copy || !climbs || !due || !shown || !hands || s.pressed(2) || s.greasy() || s.ring_bound() {
        return Ok(());
    }
    let doubtful = |i: &&Item| TAKE_IT.contains(&i.kind) && !i.on() && !i.cursed();
    let rings: Vec<char> = s.pack.items.iter().filter(doubtful).filter_map(|i| i.letter).collect();
    g.state.found.tested = Some(s.hero.turn);
    if rings.is_empty() {
        return Ok(());
    }
    let sound = sound_rings(g, rings.clone()).await?;
    tracing::info!(?rings, ?sound, text = %g.state.progress().summary, "which rings come off again");
    Ok(())
}

/// Those of the rings that come off again, as a copy for each sees that puts it on. None where the ring on its other hand does not.
pub(super) async fn sound_rings(g: &mut Game, rings: Vec<char>) -> Result<Vec<char>, Halt> {
    let all = rings.clone();
    let set = g.copies(rings.len(), "what a ring bears", move |i, c| {
        let l = all[i];
        Box::pin(async move {
            c.copy = true;
            let on = |c: &Game, l| c.state.pack.letter(l).is_some_and(Item::on);
            let worn = |i: &Item| i.kind.class() == Class::Ring && i.on() && i.kind != Kind::RIN_POLYMORPH_CONTROL;
            if let Some(o) = c.state.pack.find(worn).and_then(|i| i.letter) {
                c.keys(c.state.pack.takes_off(o)).await?;
                if on(c, o) {
                    return Ok(Some(o));
                }
            }
            c.keys(format!("P{l}")).await?;
            finger(c).await?;
            if on(c, l) {
                c.keys(c.state.pack.takes_off(l)).await?;
            }
            Ok(on(c, l).then_some(l))
        })
    });
    let mut cursed = Vec::new();
    let judge = |t: &Tried<Option<char>>| {
        cursed.extend(t.out.as_ref().ok().copied().flatten());
        Verdict::Never
    };
    set.best(judge).await;
    g.state.pack.learn(|i| {
        if i.letter.is_some_and(|l| cursed.contains(&l)) {
            i.bless = Bless::Cursed;
        }
    });
    if g.state.ring_bound() {
        return Ok(Vec::new());
    }
    Ok(rings.into_iter().filter(|l| !cursed.contains(l)).collect())
}

/// What a copy learned of the ring that it made.
enum Proof {
    /// It is one of polymorph, by its look. One that comes off again has its letter, and how much of the log leads to where it is in the pack.
    Is {
        look: String,
        sound: Option<(char, usize)>,
    },
    Not(String),
    /// The zap left none.
    Nothing,
    /// There was no charge in the wand.
    Empty,
}

/// One copy's try with one ring: changes it, and wears what came of that till it changes the copy. What kills the copy meanwhile does the hero nothing.
async fn prove(c: &mut Game, ring: char) -> Result<Proof, Halt> {
    const WAITS: i64 = 60;
    let Some(body) = c.state.hero.body(Form::Lich) else {
        return Ok(Proof::Nothing);
    };
    let had: Vec<u32> = c.state.pack.items.iter().map(|i| i.id).collect();
    if !c.state.pack.wearing(Kind::RIN_POLYMORPH_CONTROL) {
        put_on(c, Kind::RIN_POLYMORPH_CONTROL).await?;
    }
    let Some(wand) = c.state.shifter() else {
        return Ok(Proof::Nothing);
    };
    if c.state.pack.letter(ring).is_some_and(Item::on) {
        c.keys(c.state.pack.takes_off(ring)).await?;
    }
    c.keys(format!("d{ring}")).await?;
    c.keys(format!("z{wand}")).await?;
    if c.state.view.prompt.is_none() {
        return Ok(Proof::Empty);
    }
    c.keys(">").await?;
    c.keys(",").await?;
    if !c.state.view.menu().is_empty() {
        c.keys(r".\r").await?;
    }
    let steps = c.log().len();
    let made = |i: &&Item| i.kind.class() == Class::Ring && !i.on() && !had.contains(&i.id);
    let pack = &c.state.pack;
    let Some((l, look, kind)) = (pack.items.iter().find(made))
        .or_else(|| pack.letter(ring))
        .and_then(|i| Some((i.letter?, i.known_by(), i.kind)))
    else {
        return Ok(Proof::Nothing);
    };
    if !kind.is_unknown() && kind != Kind::RIN_POLYMORPH {
        return Ok(Proof::Not(look));
    }
    // The hand for it.
    let other = |i: &Item| i.kind.class() == Class::Ring && i.on() && i.kind != Kind::RIN_POLYMORPH_CONTROL;
    if let Some(o) = pack.find(other).and_then(|i| i.letter) {
        c.keys(c.state.pack.takes_off(o)).await?;
    }
    c.keys(format!("P{l}")).await?;
    finger(c).await?;
    let on = |c: &Game| c.state.pack.letter(l).is_some_and(Item::on);
    let mut is = kind == Kind::RIN_POLYMORPH;
    let end = c.state.hero.turn + WAITS;
    for _ in 0..WAITS {
        // A genetic engineer's touch does the same: a Samurai took a ring for this one with it beside her, and copies wore that in vain for two minutes.
        let touched = c.state.foes_in(2).any(|m| m.is(&[Species::GENETIC_ENGINEER]));
        is = is || c.answer(BECOMES, format!(r"{body}\r")).await? && !touched;
        if is || !on(c) || c.state.hero.turn >= end {
            break;
        }
        bide(c, end).await?;
    }
    if !is {
        return Ok(Proof::Not(look));
    }
    let worn = on(c);
    c.keys(c.state.pack.takes_off(l)).await?;
    let sound = (worn && !on(c)).then_some((l, steps));
    Ok(Proof::Is { look, sound })
}

/// A copy's zap at one of its rings: the letter of what came of that, once it has that on.
pub async fn remold(c: &mut Game, ring: char) -> Result<Option<char>, Halt> {
    // The hand for it.
    let other = |i: &Item| i.kind.class() == Class::Ring && i.on() && !i.cursed();
    if c.state
        .pack
        .items
        .iter()
        .filter(|i| i.kind.class() == Class::Ring && i.on())
        .count()
        > 1
    {
        // The one that it needs less: a cursed weapon holds what is on its hand, and all 256 copies of an Archeologist's leap took the wrong one.
        let on = c.state.pack.items.iter().filter(|i| other(i));
        let Some(l) = on
            .min_by_key(|i| i.kind == Kind::RIN_POLYMORPH_CONTROL)
            .and_then(|i| i.letter)
        else {
            return Ok(None);
        };
        c.keys(c.state.pack.takes_off(l)).await?;
    }
    rework(c, ring).await
}

/// One copy's try with one ring: its letter, and how much of the log leads to where it is on.
async fn try_ring(c: &mut Game, ring: char) -> Result<Option<(char, usize)>, Halt> {
    let Some(l) = rework(c, ring).await? else {
        return Ok(None);
    };
    let Some(wand) = c.state.shifter() else { return Ok(None) };
    let steps = c.log().len();
    c.keys(format!("z{wand}.")).await?;
    let asked = c
        .state
        .view
        .prompt
        .as_deref()
        .is_some_and(|p| p.contains("Become what kind"));
    Ok(asked.then_some((l, steps)))
}

/// Lays a ring down, zaps it and puts on what came of it: its letter.
async fn rework(c: &mut Game, ring: char) -> Result<Option<char>, Halt> {
    let had: Vec<u32> = c.state.pack.items.iter().map(|i| i.id).collect();
    c.keys(format!(r"d{ring}")).await?;
    let Some(wand) = c.state.shifter() else { return Ok(None) };
    c.keys(format!("z{wand}>")).await?;
    c.keys(",").await?;
    if !c.state.view.menu().is_empty() {
        c.keys(r".\r").await?;
    }
    let made = |i: &&Item| i.kind.class() == Class::Ring && !i.on() && !had.contains(&i.id);
    let came = c
        .state
        .pack
        .items
        .iter()
        .find(made)
        .or_else(|| c.state.pack.letter(ring));
    let Some(l) = came.filter(|i| i.kind.class() == Class::Ring).and_then(|i| i.letter) else {
        return Ok(None);
    };
    c.keys(format!("P{l}")).await?;
    if c.state
        .view
        .prompt
        .as_deref()
        .is_some_and(|p| p.contains("Right or Left?"))
    {
        c.keys("r").await?;
    }
    if c.state.view.prompt.is_some() || !c.state.pack.letter(l).is_some_and(Item::on) {
        return Ok(None);
    }
    Ok(Some(l))
}

impl State {
    /// Whether it may yet make an instrument where it stands, or have one brought.
    pub fn makes_music(&self) -> bool {
        let brings = |i: &Item| i.kind == Kind::WAN_CREATE_MONSTER && i.spe > 0;
        let calls = self.pack.find(brings).is_some() && !self.found.called.contains(&self.hero.place);
        calls || self.shifter().is_some() && !self.junk_tools().is_empty()
    }

    /// The tools it can spare, by their letters.
    fn junk_tools(&self) -> Vec<char> {
        let tools = |i: &&Item| i.kind.class() == Class::Tool;
        let picks = self.pack.items.iter().filter(|i| i.kind.digs()).count();
        let junk = |i: &&Item| {
            const KEPT: [Kind; 4] = [
                Kind::BELL_OF_OPENING,
                Kind::CANDELABRUM_OF_INVOCATION,
                Kind::UNICORN_HORN,
                Kind::MAGIC_MARKER,
            ];
            let used =
                i.on() || i.worn.has(Worn::WIELDED) || i.artifact.is_some() || i.candle() || i.kind.digs() && picks < 2;
            !KEPT.contains(&i.kind) && !used && i.contents.is_empty() && !i.name.contains("unpaid")
        };
        self.pack
            .items
            .iter()
            .filter(tools)
            .filter(junk)
            .filter_map(|i| i.letter)
            .collect()
    }
}

/// Makes what plays a tune out of tools it can spare, by a zap down: of 36 tools that are changed one plays, and of 12 that are magic. The
/// tune takes four heroes in five to the Castle's wand, and a wand of striking hardly one. Copies zap, and an empty wand too, which has
/// one more charge in one zap of 121 (`zap.c` `zappable`). Says whether it has one now.
pub async fn tune(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let tools = s.junk_tools();
    let b = &s.found.bridge;
    let needs = !s.reached.contains(&Goal::Wand) && !b.gone;
    let calm = !s.pressed(4) && !s.view.engulfed && s.view.prompt.is_none() && !s.hero.floats() && !s.hero.polymorphed;
    // One horn in six is a horn of plenty, which plays nothing.
    if let Some(horn) = s.pack.find(loot::plays) {
        let id = horn.id;
        let Some(l) = horn.letter.filter(|_| {
            let told = horn.name.contains("tooled") || horn.name.contains("frost") || horn.name.contains("fire");
            needs && calm && horn.name.contains("horn") && !told && s.found.blown != Some(id)
        }) else {
            return Ok(false);
        };
        g.keys(format!("a{l}")).await?;
        g.state.found.blown = Some(id);
        let asked = g.state.view.prompt.is_some();
        if asked {
            g.keys(r"\e").await?;
        } else {
            g.state.pack.learn(|i| {
                if i.id == id {
                    i.kind = Kind::HORN_OF_PLENTY;
                }
            });
        }
        tracing::info!(plays = asked, "a horn");
        return Ok(true);
    }
    let wand = s.pack.find(|i| i.kind == Kind::WAN_POLYMORPH).and_then(|i| i.letter);
    let bare = s.bare(s.hero.at) && !s.found.things.contains_key(&(s.hero.at.cell() as u16));
    let Some(wand) = wand.filter(|_| needs && calm && bare && !s.in_shop() && tools.len() > s.found.tuned) else {
        return Ok(false);
    };
    recast(g, "an instrument", wand, tools, |n| {
        let plays = ["horn", "flute", "harp", "bugle"].iter().any(|w| n.contains(w));
        plays && !n.contains("unicorn") && !n.contains("plenty")
    })
    .await
}

/// Makes a pick-axe of tools it can spare, for a hero in Gehennom with nothing to dig with: one tool in 50 comes out as one. It walks the
/// mazes else: a Samurai and a Rogue stood shut in one for four minutes each, with charges for ten bodies. Says whether it has one now.
pub async fn pick(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let tools = s.junk_tools();
    let digs = s
        .pack
        .all()
        .any(|i| s.digs_with(i) || i.kind == Kind::WAN_DIGGING && i.spe > 0);
    let needs =
        s.in_branch(Branch::Gehennom) && !s.pack.relics().book && !digs && s.level().is_some_and(Level::digs_down);
    let spare = s.pack.charges(Kind::WAN_POLYMORPH) > 1 || s.charges() && s.shifter().is_some();
    let calm = !s.pressed(2) && !s.view.engulfed && s.view.prompt.is_none() && s.hero.reaches_floor();
    // What clings to its hand lets it apply no other.
    let hands = s.hero.form.is_none_or(Form::hands) && !s.pack.wielded().is_some_and(Item::cursed);
    let Some(wand) = s
        .shifter()
        .filter(|_| needs && spare && calm && hands && tools.len() > s.found.tuned)
    else {
        return Ok(false);
    };
    if let Some(went) = super::scribe::to_floor(g).await? {
        return Ok(went);
    }
    recast(g, "a pick-axe", wand, tools, |n| n.contains("pick-axe")).await
}

/// Has copies change those tools by a zap down, and goes on as one that got what is `wanted`, by its name. Says whether one did.
async fn recast(
    g: &mut Game,
    what: &'static str,
    wand: char,
    tools: Vec<char>,
    wanted: fn(&str) -> bool,
) -> Result<bool, Halt> {
    const SETS: usize = 3;
    const COPIES: usize = 64;
    let spare = tools.len();
    for n in (0..SETS).map(|n| n * COPIES) {
        let tools = tools.clone();
        let set = g.copies_from(n, COPIES, what, move |i, c| {
            let tools = tools.clone();
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                try_tools(c, wand, &tools, wanted).await
            })
        });
        let judge = |t: &Tried<bool>| match t.out {
            Ok(true) if !t.died() && !t.state.hero.below(20) => Verdict::Take,
            _ => Verdict::Never,
        };
        if let Some(best) = set.best(judge).await {
            g.replay(best.log).await?;
            g.state.mars();
            tracing::info!(spare, said = ?g.state.view.messages, what, "a tool of another");
            return Ok(true);
        }
    }
    g.state.found.tuned = spare;
    tracing::info!(spare, what, "no copy made that tool");
    Ok(false)
}

/// Has a wand of create monster bring an officer with a bugle, for a hero with nothing to play the Castle's tune on. One to three of a
/// hundred that come so deep down are officers, and one in three of those has one. Each copy zaps once, and fights the officer it sees
/// then for its pack: none waits for more to come, and where no copy got one the hero does not try again on that level. Says whether it has
/// one now.
pub async fn summon(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    const COPIES: usize = 64;
    /// Where officers come from on, about.
    const DEEP: i16 = 14;
    let s = &g.state;
    let made = |i: &Item| i.kind == Kind::WAN_CREATE_MONSTER && i.spe > 0;
    let wand = s.pack.find(made).and_then(|i| i.letter);
    let needs = !s.reached.contains(&Goal::Wand) && s.pack.find(loot::plays).is_none() && !s.found.bridge.gone;
    let calm = !s.pressed(4) && !s.view.engulfed && s.view.prompt.is_none() && !s.hero.polymorphed && !s.hero.below(80);
    let due = s.depth() >= DEEP && s.in_branch(Branch::Doom) && !s.found.called.contains(&s.hero.place);
    let Some(wand) = wand.filter(|_| needs && calm && due && !s.in_shop()) else {
        return Ok(false);
    };
    for n in (0..SETS).map(|n| n * COPIES) {
        let set = g.copies_from(n, COPIES, "an officer", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                duel(c, wand, i).await
            })
        });
        let judge = |t: &Tried<bool>| match t.out {
            Ok(true) if !t.died() && !t.state.hero.below(30) => Verdict::Worth(t.state.hero.hp.into()),
            _ => Verdict::Never,
        };
        if let Some(best) = set.best(judge).await {
            g.replay(best.log).await?;
            tracing::info!(plays = g.state.pack.find(loot::plays).is_some(), text = %g.state.progress().summary, "a bugle");
            return Ok(true);
        }
    }
    let place = g.state.hero.place;
    g.state.found.called.push(place);
    tracing::info!("no copy had a bugle of an officer");
    Ok(false)
}

/// One copy's try: a zap, and a fight with the officer it brought.
async fn duel(c: &mut Game, wand: char, index: usize) -> Result<bool, Halt> {
    const STEPS: usize = 60;
    let near = |s: &State| s.foes_in(12).any(|m| m.species.is_some_and(loot::officer));
    let had = c.state.kills.len();
    c.keys(format!("z{wand}")).await?;
    for n in 0..STEPS {
        let s = &c.state;
        if s.pack.find(loot::plays).is_some() {
            return Ok(true);
        }
        let mut fell = s.kills.iter().skip(had).filter(|k| loot::officer(k.species));
        let new = fell.any(|k| !s.found.left.contains(&(k.at.at.cell() as u16)));
        if s.hero.below(30) || s.view.engulfed || !near(s) && !new {
            return Ok(false);
        }
        if s.pressed(2) || !new {
            brawl::bout(c, index + n, 3).await?;
        } else if !loot::gather(c).await? {
            return Ok(false);
        }
    }
    Ok(false)
}

/// One copy's try: drops some of the tools, changes them, and picks up what is wanted.
async fn try_tools(c: &mut Game, wand: char, tools: &[char], wanted: fn(&str) -> bool) -> Result<bool, Halt> {
    const PILE: usize = 4;
    /// The zaps of an empty wand.
    const ZAPS: usize = 40;
    super::scribe::lay(c, &tools[..tools.len().min(PILE)]).await?;
    for _ in 0..ZAPS {
        c.keys(format!("z{wand}")).await?;
        if c.state.view.prompt.is_some() {
            break;
        }
    }
    if c.state.view.prompt.is_none() {
        return Ok(false);
    }
    c.keys(">").await?;
    c.keys(",").await?;
    let menu = c.state.view.menu();
    if !menu.is_empty() {
        let keys: String = menu.iter().filter(|(_, n)| wanted(n)).map(|(k, _)| *k).collect();
        c.keys(if keys.is_empty() {
            r"\e".to_owned()
        } else {
            format!(r"{keys}\r")
        })
        .await?;
    }
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    let had = |i: &Item| wanted(&i.name) && i.kind.class() == Class::Tool;
    Ok(c.state.pack.find(had).is_some())
}

/// Makes a hero whom the Quest's leader would send away, or one that starves, a new one of its own race, by the same wand: that is of two
/// levels less to two more, and fed (`polyself.c` `newman`), and copies zap first. What its kills earn takes a hundred of them for as
/// much. With no ring to choose by one zap in five does it all the same. Says whether it became one.
pub async fn grow(g: &mut Game) -> Result<bool, Halt> {
    if g.state.stays() {
        if g.state.scaled() && !g.state.has_say() {
            return Ok(false);
        }
        return freely(g, |g| Box::pin(grows(g))).await;
    }
    grows(g).await
}

async fn grows(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let xl = s.hero.xl;
    let starves = s.hero.hunger >= Hunger::Weak && !s.has_food();
    let spare = !s.has_say() && !s.in_gehennom() && s.pack.charges(Kind::WAN_POLYMORPH) > KEPT;
    // The ring of polymorph keeps it an arch-lich that nothing there ends: a Ranger with the Castle's wand waited before the leader for 24,000 turns, and
    // grew one level by what came by. The zap ends any body and makes a new hero all the same (`polyself.c` `polyself`).
    let bare = s.hero.form.is_none() || s.unlet() && s.hero.form.is_some_and(Form::hands);
    let small = xl < XL && (s.saves_charges() || spare) && bare && !s.pressed(6);
    if !starves && !small || s.shifter().is_none() || s.view.engulfed || s.view.prompt.is_some() {
        return Ok(false);
    }
    let set = g.copies(64, "a new hero", |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            become_a(c, "human", 0).await
        })
    });
    let mut empty = false;
    let judge = |t: &Tried<bool>| {
        empty |= t.state.pack.holds(Kind::WAN_POLYMORPH) && t.state.shifter().is_none();
        match (&t.out, i64::from(t.state.hero.xl)) {
            (Ok(true), to)
                if !t.died()
                    && t.state.hero.form.is_none()
                    && !t.state.hero.polymorphed
                    && (to > xl.into() || starves && to == i64::from(xl)) =>
            {
                Verdict::Worth(1000 * to.min(XL.into()) + i64::from(t.state.hero.hp_max))
            }
            _ => Verdict::Never,
        }
    };
    let Some(best) = set.best(judge).await else {
        // The copies were told so, and to ask on would take a set for every step.
        if empty {
            g.state.pack.learn(|i| {
                if i.kind == Kind::WAN_POLYMORPH {
                    i.spe = 0;
                }
            });
        }
        return Ok(false);
    };
    g.replay(best.log).await?;
    let h = &g.state.hero;
    tracing::info!(from = xl, to = h.xl, hp = h.hp, hp_max = h.hp_max, "a new hero");
    Ok(true)
}

/// Charges the wand of a letter. One that glows blue for a moment is as full as it can be, one that glows briefly is not (`read.c`
/// `recharge`), and copies read first for the former. Where none glows, the scroll is cursed: it was written on such paper.
pub async fn charge(g: &mut Game, wand: char) -> Result<(), Halt> {
    const COPIES: usize = 64;
    /// One scroll in forty that is not blessed fills such a wand.
    const SETS: usize = 4;
    /// What a wand of polymorph or of digging holds then.
    const FULL: i16 = 8;
    // Read in confusion it charges the hero instead. A Knight fresh from a leap took his ten for cursed ones that way, and went through the
    // Quest with one body left.
    if g.state.hero.is(Conditions::ASTRAY) {
        return Ok(());
    }
    if g.state.pack.letter(wand).is_some_and(|i| g.state.refilled(i) >= BURSTS) {
        return Ok(());
    }
    if g.state.charger().is_none() {
        ink::write(g, Kind::SCR_CHARGING).await?;
    }
    let Some(l) = g.state.charger() else { return Ok(()) };
    let card = g.state.card() == Some(l);
    if g.copy || g.state.pack.letter(wand).is_some_and(|i| i.kind == Kind::WAN_WISHING) {
        read(g, l, wand).await?;
        if card {
            g.state.found.tired = g.state.hero.turn + RESTS;
        }
        // Copies whose wand burst went up the stairs, and a hero with two more scrolls was played on as one of them.
        let burst = g.copy && g.state.view.messages.iter().any(|m| m.contains("explodes"));
        return if burst { Err(Stop::Hurt.into()) } else { Ok(()) };
    }
    // Where none that read one lived it does something else first. In a crowd a Priest asked 64 copies 20 and 36 times in a row, in the same moment.
    let turn = g.state.hero.turn;
    if g.state.found.unfilled.is_some_and(|t| (t..t + AGAIN).contains(&turn)) {
        return Ok(());
    }
    let said = |s: &State, what: &str| s.view.messages.iter().any(|m| m.contains(what));
    let (mut cursed, mut burst, mut lived) = (false, false, false);
    let left = g.state.pack.letter(wand).map_or(0, |i| i.spe);
    let mut best = None;
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "a charge", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                read(c, l, wand).await
            })
        });
        let judge = |t: &Tried<()>| match t.out {
            Ok(()) if t.died() => Verdict::Never,
            // The burst of a wand of polymorph is followed by a moment as well: 33 of 61 wands that heroes charged with the Amulet were lost so.
            Ok(()) if said(&t.state, "explodes") => {
                burst = true;
                Verdict::Never
            }
            Ok(()) if said(&t.state, "for a moment") => Verdict::Take,
            Ok(()) if said(&t.state, " glows briefly") => Verdict::Worth(1),
            _ if card => Verdict::Never,
            _ => {
                cursed |= said(&t.state, "vibrates briefly") || said(&t.state, "othing happens");
                lived |= t.out.is_ok();
                Verdict::Never
            }
        };
        // Seven charges burst it for certain: a Monk found that out for sixteen seconds of each of her lives.
        if set.better(&mut best, judge).await || best.is_none() && (burst || !lived) {
            break;
        }
    }
    let Some((_, best)) = best else {
        // A cursed scroll fills nothing, and bursts a wand as often as another does. A Tourist's burst his in one copy so, and two more such wands and
        // two good scrolls were of no use to him for the rest of his game.
        let shifts = |i: &&Item| i.kind == Kind::WAN_POLYMORPH && burst && !cursed;
        if let Some(id) = g.state.pack.letter(wand).filter(shifts).map(|i| i.id) {
            g.state.found.refills.insert(id, BURSTS);
        }
        g.state.found.unfilled = (!lived).then_some(turn);
        if card {
            g.state.found.tired = g.state.hero.turn + RESTS / 2;
            tracing::info!(burst, "the card charged nothing");
        }
        g.state.pack.learn(|i| {
            if cursed && i.letter == Some(l) {
                i.bless = Bless::Cursed;
            }
        });
        return Ok(());
    };
    // A charge or two are worth no scroll while the wand has some.
    if left > 1 && !said(&best.state, "for a moment") {
        return Ok(());
    }
    g.replay(best.log).await?;
    let full = said(&g.state, "for a moment");
    if card {
        g.state.found.tired = g.state.hero.turn + RESTS;
    }
    // Its wand of polymorph is counted as the game tells of it, whoever read the scroll.
    let other = g
        .state
        .pack
        .letter(wand)
        .filter(|i| i.kind != Kind::WAN_POLYMORPH)
        .map(|i| i.id);
    if let Some(id) = other {
        *g.state.found.refills.entry(id).or_default() += 1;
    }
    g.state.pack.learn(|i| {
        if i.letter == Some(wand) && matches!(i.kind, Kind::WAN_POLYMORPH | Kind::WAN_DIGGING) {
            i.spe = if full { FULL } else { 1 };
        }
    });
    tracing::info!(wand = %wand, full, said = ?g.state.view.messages, "charged a wand");
    Ok(())
}

async fn read(g: &mut Game, scroll: char, wand: char) -> Result<(), Halt> {
    if g.state.card() == Some(scroll) {
        g.keys(format!(r"#invoke\r{scroll}")).await?;
    } else {
        g.keys(format!("r{scroll}")).await?;
    }
    g.answer("want to charge", wand).await.map(|_| ())
}

/// Fills a dry marker again, which takes ink once.
pub async fn ink(g: &mut Game, pen: char) -> Result<(), Halt> {
    charge(g, pen).await?;
    (g.state.found.inked, g.state.found.dry) = (true, None);
    Ok(())
}

/// Has copies count the charges of its wand of polymorph, after each time that it was filled and at its last one: they name no direction for a zap, which
/// spends the charge on nothing, till nothing happens (`zap.c` `dozap`). Nobody tells it that number otherwise. A Valkyrie, a Knight and a
/// Monk each stood beside the high priest with one charge by their count, and none was in the wand.
pub async fn sound(g: &mut Game) -> Result<(), Halt> {
    const COPIES: usize = 4;
    const MOST: i16 = 12;
    let said = |s: &State, what: &str| s.view.messages.iter().any(|m| m.contains(what));
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let sees = shown && !s.hero.is(Conditions::BLIND) && s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    // Of two wands each: a Healer went to Orcus with an empty one, and another had four charges by her count in one that was empty, and 128 copies
    // zapped it in vain between two dragons.
    let counted = &s.found.counted;
    // Once more at its last one: what a line did after its save is not in the count.
    let fill = |i: &Item| (i.id, s.refilled(i), i.spe == 1);
    let known = |i: &Item| counted.contains(&fill(i)) || i.spe == 0 && !counted.is_empty();
    let next = s.pack.find(|i| i.kind == Kind::WAN_POLYMORPH && !known(i));
    let Some(wand) = next.filter(|i| sees && (i.spe == 1 || s.invoked() || !s.pressed(2))) else {
        return Ok(());
    };
    let (id, held, fill) = (wand.id, wand.spe, fill(wand));
    let Some(l) = wand.letter else {
        return Ok(());
    };
    let set = g.copies(COPIES, "the charges of a wand", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            for n in 0..MOST {
                c.keys(format!(r"z{l}\e")).await?;
                if said(&c.state, "othing happens") {
                    return Ok(Some(n));
                }
                if !said(&c.state, "glows and fades") {
                    return Ok(None);
                }
            }
            Ok(Some(MOST))
        })
    });
    let mut told: Vec<i16> = Vec::new();
    let judge = |t: &Tried<Option<i16>>| {
        told.extend(t.out.as_ref().ok().copied().flatten());
        Verdict::Never
    };
    set.best(judge).await;
    let Some(n) = told.iter().copied().max() else {
        return Ok(());
    };
    g.state.found.counted.push(fill);
    g.state.pack.learn(|i| {
        if i.id == id {
            i.spe = n;
        }
    });
    tracing::info!(held, ?told, "the charges of its wand");
    Ok(())
}

/// Charges the wand of polymorph on its last charge, and once it is empty where the next charge may well burst it. With paper to write on a
/// dry marker comes first. With a scroll to spare it charges the wand of digging of one that has nothing else to dig with: a Valkyrie with
/// the Bell looked for the stairs of four levels for as long as the Quest had taken her.
pub async fn refill(g: &mut Game) -> Result<(), Halt> {
    const FEW: i16 = 1;
    let s = &g.state;
    let bound = s.view.engulfed || s.view.prompt.is_some() || s.recharges();
    let low = |kind: Kind, most: i16| {
        // Of two wands the one that it charged less often, once both are as low.
        let all = s.pack.items.iter().all(|i| i.kind != kind || i.spe <= most);
        s.takes_charge(kind, most).filter(|_| all)
    };
    const PAPER: u32 = 3;
    let calm = !g.copy && !s.pressed(1);
    // From the Book to the Amulet one beside it is no reason to go on without: copies read first, and it costs a turn.
    let bound_down = (s.pack.relics().book || s.invoked()) && !s.pack.relics().amulet;
    let reads = calm || !g.copy && bound_down && !s.hero.below(30);
    // Of heroes with seven charges on Dlvl 1 most cross the Planes, and of those with two none. So the last scroll fills the wand in the
    // Valley, before the Castle's moat and Medusa's sea wash it blank.
    let valley = s.dungeon.special("valley") == Some(s.hero.place);
    // Nobody comes past Orcus without a charge.
    let climbs = s.pack.relics().amulet && s.in_gehennom() && !valley && !climb::beneath_orcus(s);
    if climbs && s.fills() == 1 && !s.writes(Kind::SCR_CHARGING) && climb::open(s, Some(Form::Vampire)) {
        return Ok(());
    }
    if let Some(pen) = s
        .dried()
        .filter(|_| calm && !bound && s.charger().is_some() && s.blanks() >= PAPER)
    {
        return ink(g, pen).await;
    }
    // A scroll fills a wand up to 4 to 8, whatever is left in it (`read.c` `recharge`), and on the way up every charge is wanted.
    // On the Planes there is no later: a Valkyrie took it there unread with one charge left, and it caught fire on Air.
    let few = match s.pack.relics().amulet {
        true if s.depth() <= 1 => FEW,
        true if valley => 1,
        true => 0,
        // What is left in it is lost if it bursts.
        false if s.wand_refills() > 3 => 0,
        false => FEW,
    };
    let body = if reads && s.charger().is_some() && (s.fills() > 1 || !s.saves_charges()) {
        low(Kind::WAN_POLYMORPH, few)
    } else if reads && s.charges() {
        low(Kind::WAN_POLYMORPH, few.min(1))
    } else {
        low(Kind::WAN_POLYMORPH, 0).filter(|_| s.shifter().is_none() && s.charges())
    };
    let digs = s.digger().is_some() || s.pack.all().any(|i| s.digs_with(i));
    let spare = s.fills() > 1 && !s.pressed(3);
    // On the way up none is read into that wand: a Wizard's held eight charges at the Castle that he never used, and both of his wands of polymorph none.
    let bores = !digs && !s.pack.relics().amulet && spare;
    let dig = || low(Kind::WAN_DIGGING, 0).filter(|_| bores && s.reached.contains(&Goal::Wand));
    // Fire, water and curses take what lies in its pack as paper, and no charge out of a wand. Heroes with two of these wands carried an empty one
    // beside up to fourteen scrolls, and one curse took the three that a Tourist had left.
    let second = || {
        let mut wands = s.pack.items.iter().filter(|i| i.kind == Kind::WAN_POLYMORPH);
        let more = spare && wands.clone().count() > 1;
        wands.find(|i| more && i.spe == 0 && s.refilled(i) < 2)?.letter
    };
    let body = body.or_else(|| second().filter(|_| calm));
    match body.or_else(dig).filter(|_| !bound) {
        Some(wand) => charge(g, wand).await,
        None => Ok(()),
    }
}

impl State {
    /// Whether no door bars a worm's way to Vlad's throne, where he sits till he sees it. A Rogue, a Samurai and a Barbarian gave their
    /// last bodies for a worm that lay by the ladder with a shut door before it.
    fn worms_in(&self) -> bool {
        let Some(level) = self.level() else { return false };
        let way = Way {
            handless: true,
            ..self.way(&[])
        };
        let reach = Reach::new(level, self.hero.at, &way);
        let throne = level.squares(Terrain::Throne).next();
        let left = |v: &crate::state::Sighting| throne.is_none_or(|t| v.at.at != t);
        let out = self.sighting(Species::VLAD_THE_IMPALER).is_some_and(left);
        out || throne.is_some_and(|t| t.around().any(|(_, q)| reach.cost(q).is_some()))
    }
}

/// Wrests the charge that no zap shows from a wand with none left, one time in 121 (`zap.c` `zappable`), to come to Vlad as a worm, whose
/// body lasts 500 turns or more, or to send the Wizard a mind flayer's blast. The game itself zaps on for it, and no copy does.
pub async fn wrest(g: &mut Game, form: Form) -> Result<(), Halt> {
    const MOST: i64 = 700;
    const FIGHTS: usize = 40;
    let begun = g.state.hero.turn;
    let due = |s: &State| {
        // A body with no hands zaps nothing.
        let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
        let calm =
            hands && !s.pressed(3) && s.view.prompt.is_none() && !s.view.engulfed && s.hero.hunger < Hunger::Fainting;
        // Nobody tells it that the last charge it counts on is there: a Monk came to Vlad with a wand that was empty.
        // A pen that has yet to write such a scroll is none: one with a pen stood before the Wizard's Tower for minutes, and wrested nothing.
        let more = if form == Form::Flayer {
            s.charger().is_some()
        } else {
            s.charges()
        };
        let last = s.pack.charges(Kind::WAN_POLYMORPH) <= 1 && !more;
        let bare = s.chooses() && last && s.hero.form != Some(form);
        calm && bare && s.hero.turn < begun + MOST && (form != Form::Worm || s.worms_in())
    };
    let wand = |s: &State| s.pack.find(|i| i.kind == Kind::WAN_POLYMORPH).and_then(|i| i.letter);
    refill(g).await?;
    let Some(body) = g.state.hero.body(form) else {
        return Ok(());
    };
    if !due(&g.state) && form == Form::Worm || wand(&g.state).is_none() || !form.dresses() && !undress(g).await? {
        return Ok(());
    }
    // Without the ring the charge made a Valkyrie something with no hands, which was refused every zap after it.
    if !steer(g).await? {
        return Ok(());
    }
    let mut fights = 0;
    while let Some(l) = wand(&g.state) {
        // Who comes along breaks it off, and that is no reason to give it up: a Valkyrie got to five zaps at a time so.
        if !due(&g.state) && form == Form::Flayer && g.state.pressed(3) && fights < FIGHTS {
            fights += 1;
            brawl::out(g).await?;
            continue;
        }
        if !due(&g.state) {
            break;
        }
        g.keys(format!("z{l}.")).await?;
        g.answer("Become what kind of monster", format!(r"{body}\r")).await?;
    }
    if g.state.hero.form == Some(form) {
        regain(g).await?;
    }
    tracing::info!(form = ?g.state.hero.form, chooses = g.state.chooses(), charges = g.state.pack.charges(Kind::WAN_POLYMORPH), charger = ?g.state.charger(), hunger = ?g.state.hero.hunger, near = g.state.pressed(3), turns = g.state.hero.turn - begun, said = ?g.state.view.messages, "wrested the wand of polymorph");
    Ok(())
}

/// A copy's try at one who has a `relic` and comes to it, as Vlad: as a purple worm, which swallows him whole at one blow of two, whatever his
/// HP, where it is not stuffed. Then it takes up what fell off it, and what he had. One that is `hasty` lets its suit and cloak burst: the
/// Master of Thieves took 90 HP off a Tourist in the turns that they take to come off. Says whether it has the relic.
pub async fn swallow(c: &mut Game, foe: Species, relic: Kind, hasty: bool) -> Result<bool, Halt> {
    const TURNS: usize = 20;
    // Down the stairs all that falls off it would fall on.
    let aside = |s: &State| {
        let free = |q: Square| s.bare(q) && s.monster_at(q).is_none();
        s.hero.at.around().find(|(_, q)| free(*q)).map(|(dir, _)| dir)
    };
    if c.state.hero.form != Some(Form::Worm)
        && c.state.underfoot() == Terrain::Stairs
        && let Some(dir) = aside(&c.state)
    {
        c.keys(dir.key()).await?;
    }
    let changed = match c.state.hero.form {
        Some(Form::Worm) => true,
        _ if hasty => change(c, Form::Worm, 0).await?,
        _ => zap(c, Form::Worm).await?,
    };
    if !changed {
        return Ok(false);
    }
    for _ in 0..TURNS {
        if c.state.hero.form != Some(Form::Worm) {
            break;
        }
        let me = c.state.hero.at;
        let seen = c.state.foes_in(1).find(|m| m.species == Some(foe)).map(|m| m.at);
        let unseen = || c.state.foes_in(1).find(|m| m.species.is_none()).map(|m| m.at);
        let Some(dir) = seen.or_else(unseen).and_then(|at| me.toward(at)) else {
            c.play(Request::search(1)).await?;
            continue;
        };
        c.keys(format!("F{}", dir.key())).await?;
        let said = |what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
        if !said("You swallow ") || !said("You kill ") && !said("You destroy ") {
            continue;
        }
        c.keys(r",.\r\e").await?;
        regain(c).await?;
        c.keys(dir.key()).await?;
        // The Wizard takes them all from who meets him.
        pick_up(c, &["papyrus", "silver bell", "candelabrum"]).await?;
        if c.state.pack.holds(relic) {
            c.state.slain(foe);
            return Ok(true);
        }
    }
    Ok(false)
}
