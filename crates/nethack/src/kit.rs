//! What the route needs held, and what to wish for next.
//!
//! Eight winners left the first levels with the same things, at 84 to 92 wishes: the manifest. So the kit is that
//! list, and a shorter one for each stretch after it. The next wish is what an emergency asks for, else the first line of the
//! list where the hero stands that it is short of.

pub mod wish;

use serde::{Deserialize, Serialize};

pub use wish::Wish;

use crate::conduct::Conduct;
use crate::data::role::Role;
use crate::data::{Class, Kind, Slot};
use crate::geom::Branch;
use crate::legs::RELICS;
use crate::legs::stock::{Buy, Source};
use crate::no_wishscum;
use crate::state::{Alignment, Artifact, Bless, Deed, Item, Prop, State};
use crate::text::{Conditions, Hunger};

/// The goals of the route, in its order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Goal {
    /// The first wish, a stack of smoky potions whose djinn grant the rest.
    Wish,
    /// Experience level 14, which the Quest's leader asks.
    Xl,
    /// What no leg goes without: [`State::equipped`].
    Kit,
    /// All of the manifest: the line may leave ([`State::stocked`]).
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
    /// The wand of wishing from the Castle, which only a hero that finds its gear goes for.
    Wand,
}

/// Where on the route a line stands, for what it wants held.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    /// On the first levels, buying all it needs.
    Stock,
    /// From the Quest to the high priest.
    Below,
    /// Up to Dlvl 1 with the Amulet.
    Climb,
    Planes,
}

/// A line of a list: what to hold, how many, and the kinds that serve as well.
pub struct Want {
    pub wish: Wish,
    pub hold: u32,
    or: &'static [Kind],
}

impl Want {
    /// Whether one of `kind` meets it.
    pub fn serves(&self, kind: Kind) -> bool {
        kind == self.wish.kind || self.or.contains(&kind)
    }
}

impl Want {
    pub const fn one(wish: Wish) -> Want {
        want(wish, 1)
    }
}

pub const fn want(wish: Wish, hold: u32) -> Want {
    Want { wish, hold, or: &[] }
}

const fn either(wish: Wish, or: &'static [Kind]) -> Want {
    Want { wish, hold: 1, or }
}

use Kind as K;

const SMOKY: Wish = Wish::smoky(4);
const MEALS: Wish = Wish::stack(4, Bless::Blessed, K::LEMBAS_WAFER);
/// Holy water, for a hero that caught lycanthropy: no god hears one that wishes this much.
const PURE: Wish = Wish::stack(2, Bless::Blessed, K::POT_WATER);
const HEALING: Wish = Wish::stack(3, Bless::Blessed, K::POT_FULL_HEALING);
const LIFTS: Wish = Wish::stack(2, Bless::Blessed, K::SCR_REMOVE_CURSE);
const JUMPS: Wish = Wish::stack(3, Bless::Cursed, K::SCR_TELEPORTATION);
/// What the Sanctum and the Planes are crossed unseen with. Uncursed, as a blessed one asks to last for good.
const UNSEEN: Wish = Wish::stack(2, Bless::Uncursed, K::POT_INVISIBILITY);
/// Shows a level's stairs, and its secret doors for it is blessed. A copy reads it, and the hero keeps it.
const MAPS: Wish = Wish::blessed(K::SCR_MAGIC_MAPPING);
/// What shows the portals and the vibrating square to a hero that reads it confused, and what confuses it. Copies read for the hero, and
/// she keeps hers, but one set of copies crosses all four Planes, and what a copy reads on its way she reads after it. With three of
/// each a second set is made only for Fire and Water. In four races the Planes took 6 s with full stacks, and 33 and 48 s
/// where a wish had brought a single potion.
const DETECTS: Wish = Wish::stack(4, Bless::Uncursed, K::SCR_GOLD_DETECTION);
const CONFUSES: Wish = Wish::stack(4, Bless::Blessed, K::POT_CONFUSION);
const RISES: Wish = Wish::stack(3, Bless::Cursed, K::POT_GAIN_LEVEL);
const ARMOR: Wish = Wish::stack(3, Bless::Blessed, K::SCR_ENCHANT_ARMOR);
const LEVELS: Wish = Wish::stack(3, Bless::Blessed, K::POT_GAIN_LEVEL);

/// As many as [`State::wanted`] counts for the way still to go.
const ALL: u32 = u32::MAX;

/// What a line leaves the first levels with, beside its role's weapon. The first [`CORE`] are the kit goal.
static MANIFEST: [Want; 43] = [
    want(SMOKY, 1),
    want(MEALS, 1),
    want(PURE, 1),
    either(Wish::armor(K::CLOAK_OF_MAGIC_RESISTANCE), &[K::GRAY_DRAGON_SCALE_MAIL]),
    want(Wish::blessed(K::AMULET_OF_LIFE_SAVING), 1),
    want(Wish::blessed(K::RIN_FREE_ACTION), 1),
    want(Wish::blessed(K::RIN_LEVITATION), 1),
    want(Wish::armor(K::PICK_AXE), 1),
    want(Wish::plain(K::WAN_DIGGING), 1),
    either(Wish::stack(7, Bless::Blessed, K::WAX_CANDLE), &[K::TALLOW_CANDLE]),
    either(
        Wish::armor(K::SHIELD_OF_REFLECTION),
        &[K::SILVER_DRAGON_SCALE_MAIL, K::AMULET_OF_REFLECTION],
    ),
    want(Wish::armor(K::SPEED_BOOTS), 1),
    want(HEALING, 2),
    want(LEVELS, 1),
    want(Wish::blessed(K::WAN_DEATH), 1),
    want(Wish::armor(K::GREEN_DRAGON_SCALE_MAIL), 1),
    want(Wish::armor(K::BLACK_DRAGON_SCALE_MAIL), 1),
    want(Wish::armor(K::GAUNTLETS_OF_POWER), 1),
    want(MAPS, 1),
    want(ARMOR, 1),
    want(Wish::blessed(K::WAN_TELEPORTATION), 1),
    want(Wish::blessed(K::RIN_SEE_INVISIBLE), 1),
    want(Wish::blessed(K::BAG_OF_HOLDING), 1),
    want(Wish::armor(K::HELM_OF_TELEPATHY), 1),
    want(Wish::blessed(K::UNICORN_HORN), 1),
    want(LIFTS, 2),
    want(Wish::blessed(K::RIN_TELEPORT_CONTROL), 1),
    want(JUMPS, 8),
    want(HEALING, 9),
    want(DETECTS, 3),
    want(CONFUSES, 3),
    want(RISES, 45),
    // Nine or ten last a line that loses none, with three over at the vibrating square. Of 23 games that were lost or slow, 5 had none
    // left at the square or sooner, and nothing goes down through the Wizard's levels but a scroll or a long walk.
    want(JUMPS, 13),
    want(HEALING, 12),
    want(MEALS, 6),
    want(Wish::stack(3, Bless::Blessed, K::SCR_GENOCIDE), 4),
    // A throne may tell the hero what its whole pack is, both amulets too. The games of one moment then have nothing to slip on,
    // and once six forks were three games.
    want(Wish::plain(K::SKELETON_KEY), 1),
    want(UNSEEN, 2),
    // Slime, on either.
    either(Wish::blessed(K::WAN_FIRE), &[K::SCR_FIRE]),
    want(Wish::blessed(K::RIN_CONFLICT), 1),
    want(Wish::blessed(K::DRUM_OF_EARTHQUAKE), 1),
    want(Wish::blessed(K::WAN_DEATH), 2),
    want(RISES, ALL),
];

/// Whether a line may wish for one of a kind.
pub fn wishes_for(kind: Kind) -> bool {
    let lists = [Phase::Stock, Phase::Below, Phase::Climb, Phase::Planes].map(Phase::list);
    lists.into_iter().flatten().any(|w| w.serves(kind))
}

const CORE: usize = 18;
/// It keeps the hero's levels from what drains them, and kills at a touch one that is not lawful: a neutral Valkyrie died of it 36
/// times over.
static EXCALIBUR: Want = Want::one(Wish::artifact(Artifact::Excalibur, K::LONG_SWORD));
/// A lawful blade too, but it only burns another a little ([`State::bears`]), one time in four that it comes to hand.
static GRAYSWANDIR: Want = Want::one(Wish::artifact(Artifact::Grayswandir, K::SILVER_SABER));
/// It burns nobody, and neither Vlad nor the Wizard resists cold. The Wizard does resist fire (monsters.h).
static FROST_BRAND: Want = Want::one(Wish::artifact(Artifact::FrostBrand, K::LONG_SWORD));
static SWORD: Want = Want::one(Wish::armor(K::LONG_SWORD));
static SABER: Want = Want::one(Wish::armor(K::SILVER_SABER));
/// What the hero fights with, best first. The game makes an artifact once, and never refuses the second one that is wished for
/// (objnam.c `readobjnam`), so one that a thief has is followed by the next. A plain blade stands in once both are gone: with one,
/// 12 games of a Knight never got the better of Vlad.
static LAWFUL: [&Want; 3] = [&EXCALIBUR, &GRAYSWANDIR, &SWORD];
static OTHERS: [&Want; 3] = [&GRAYSWANDIR, &FROST_BRAND, &SABER];
/// The AC the hero first goes down to the throne rooms with. Six of eight wins went at -17 or better. One line that went at -6
/// fell to an Elvenqueen's court.
const GUARDED: i32 = -15;

/// What it makes good from the Quest to the high priest.
static BELOW: [Want; 27] = [
    want(SMOKY, 1),
    want(MEALS, 1),
    want(PURE, 1),
    want(Wish::blessed(K::AMULET_OF_LIFE_SAVING), 1),
    want(HEALING, 2),
    want(LIFTS, 2),
    want(Wish::blessed(K::WAN_DEATH), 1),
    want(Wish::blessed(K::RIN_TELEPORT_CONTROL), 1),
    want(JUMPS, 3),
    either(Wish::blessed(K::WAN_FIRE), &[K::SCR_FIRE]),
    want(Wish::armor(K::CLOAK_OF_MAGIC_RESISTANCE), 1),
    want(Wish::armor(K::SHIELD_OF_REFLECTION), 1),
    either(Wish::stack(7, Bless::Blessed, K::WAX_CANDLE), &[K::TALLOW_CANDLE]),
    either(Wish::blessed(K::WAN_DIGGING), &[K::PICK_AXE]),
    want(Wish::blessed(K::RIN_LEVITATION), 1),
    want(ARMOR, 1),
    want(HEALING, 4),
    want(MEALS, 4),
    want(Wish::blessed(K::DRUM_OF_EARTHQUAKE), 1),
    want(MAPS, 1),
    want(DETECTS, 3),
    want(CONFUSES, 3),
    want(RISES, 30),
    want(Wish::blessed(K::AMULET_OF_LIFE_SAVING), 2),
    want(UNSEEN, 2),
    want(Wish::blessed(K::UNICORN_HORN), 1),
    want(RISES, ALL),
];

/// What the climb takes: a way up from every level, then the Planes' own.
static CLIMB: [Want; 10] = [
    // The Amulet's own wish, the first time it is put on.
    want(Wish::blessed(K::AMULET_OF_MAGICAL_BREATHING), 1),
    either(Wish::blessed(K::WAN_DIGGING), &[K::PICK_AXE]),
    want(RISES, 1),
    want(MEALS, 1),
    want(HEALING, 2),
    want(Wish::blessed(K::RIN_LEVITATION), 1),
    want(UNSEEN, 1),
    want(Wish::blessed(K::WAN_TELEPORTATION), 1),
    want(MEALS, 4),
    want(RISES, ALL),
];

/// What the Planes take. Only a potion of the stack wishes there.
static PLANES: [Want; 7] = [
    want(HEALING, 2),
    want(MEALS, 1),
    want(Wish::blessed(K::AMULET_OF_MAGICAL_BREATHING), 1),
    want(Wish::blessed(K::RIN_LEVITATION), 1),
    want(Wish::blessed(K::UNICORN_HORN), 1),
    want(MEALS, 4),
    want(Wish::blessed(K::WAN_DIGGING), 1),
];

impl Phase {
    pub fn list(self) -> &'static [Want] {
        match self {
            Phase::Stock => &MANIFEST,
            Phase::Below => &BELOW,
            Phase::Climb => &CLIMB,
            Phase::Planes => &PLANES,
        }
    }
}

/// The AC the deep levels ask for, and the most HP the Sanctum does.
pub const AC: i32 = -28;
pub const HP: i32 = 220;
pub const XL: u8 = 14;

/// Djinn grow rarer as they come (1 in 13 + 2 each), 4 of 5 grant a wish, and 2 in 5 of those go to the stack itself. From
/// these odds on a throne's wish, 1 in 59 sits, is the cheaper one.
const WORN_ODDS: u32 = 28;
/// Past these a wish off the stack costs more than anything left to wish for is worth.
const LAST_ODDS: u32 = 225;

/// The potions a line may climb with at the least. With 30 at the Amulet the lines of 18 wins ascended 35 times of 36, and with
/// all they had held 34 of 35. One short of that costs a second on the stairs, and a throne's wish brings three. Below 25 it
/// walks Gehennom's mazes, and one that left with 6 never got out.
const FEWEST: u32 = 30;

impl State {
    /// Whether it holds the potions to climb from the Sanctum with.
    pub(crate) fn rises(&self) -> bool {
        self.pack.count_of(K::POT_GAIN_LEVEL, Bless::Cursed) >= FEWEST
    }

    /// The Sanctum's depth, or about what it is while no row has said.
    fn sanctum(&self) -> i16 {
        let bottom = self.dungeon.bottom(Branch::Gehennom);
        bottom.map_or(48, |p| self.dungeon.depth(p))
    }

    /// Whether it left the first levels, and must have more for its climb before it goes for the Amulet. To wish for them again
    /// takes longer than to play on from a save that has them.
    pub fn restocks(&self) -> bool {
        let below = self.reached.contains(&Goal::Gear) && !self.pack.relics().amulet && !self.invoked();
        below && !self.rises()
    }

    /// What the invocation lacks and only a wish brings: candles that burned out, charges for a Bell rung too often, or what lifts a curse
    /// from a relic. Water had blanked all scrolls of a Healer, and she tried the ritual with a cursed relic till her time was up. A line
    /// that left the first levels lacks candles before it has the Candelabrum too: its points would lead a seat no further.
    pub fn unready(&self) -> Option<Wish> {
        const CANDLES: Wish = Wish::stack(7, Bless::Blessed, K::WAX_CANDLE);
        const CHARGING: Wish = Wish::stack(2, Bless::Blessed, K::SCR_CHARGING);
        let spe = |k: Kind| self.pack.items.iter().find(|i| i.kind == k).map(|i| i.spe);
        let candles = self.pack.sum(Item::candle);
        let left = self.reached.contains(&Goal::Gear).then_some(0);
        let on = spe(K::CANDELABRUM_OF_INVOCATION).or(left);
        let dark = on.is_some_and(|on| i32::from(on) + (candles as i32) < 7);
        let mute = spe(K::BELL_OF_OPENING).is_some_and(|left| left <= 0) && self.pack.count(K::SCR_CHARGING) == 0;
        // One that finds its gear makes such scrolls.
        let lifts = self.pack.all().any(|i| i.is(K::SCR_REMOVE_CURSE, Bless::Blessed));
        let bound = self.pack.items.iter().any(|i| i.cursed() && RELICS.contains(&i.kind));
        match (self.invoked(), dark, mute, bound && !lifts && !self.ruleset.finds_gear) {
            (false, true, _, _) => Some(CANDLES),
            (false, _, true, _) => Some(CHARGING),
            (false, _, _, true) => Some(LIFTS),
            _ => None,
        }
    }

    pub fn phase(&self) -> Phase {
        // It never shops, so it stands where it goes on with what it has.
        if self.ruleset.finds_gear && !self.pack.relics().amulet && self.hero.place.branch != Branch::Planes {
            return Phase::Below;
        }
        // It grants its wish before the pack that holds it is told of. By the player's view 30 lines in 30 wished from the list of the
        // way down, and came to Water with nothing to breathe it by.
        let robbed = || self.robbed.iter().any(|i| i.kind == K::AMULET_OF_YENDOR);
        let has_it = self.pack.relics().amulet || self.hero.did(Deed::Amulet) && !robbed();
        match self.hero.place.branch {
            Branch::Planes => Phase::Planes,
            _ if has_it => Phase::Climb,
            // The Mines' stairs down look like the main ones, so a line that still shops may come to them. Two went for the Quest from
            // there with 26 wishes.
            Branch::Doom | Branch::Mines if !self.reached.contains(&Goal::Gear) => Phase::Stock,
            _ => Phase::Below,
        }
    }

    /// How many the line holds of what `w` asks for, in the pack and the bag.
    pub fn held(&self, w: &Want) -> u32 {
        let kind = w.wish.kind;
        if w.wish.smoky {
            return self.pack.smoky().map(|i| i.count).sum();
        }
        if let Some(a) = w.wish.artifact {
            return self.pack.sum(|i| i.artifact == Some(a) && i.kind == kind);
        }
        let slot = kind.info().slot;
        let serves = |i: &Item| match slot {
            // Any helm on will do: a new one would leave what the old one was enchanted to behind. So would new gloves, once a scroll
            // went into the leather pair that a Knight, a Healer and a Monk start in, at +2 at most.
            Some(Slot::Helm) => i.kind.info().slot == slot && (i.on() || w.serves(i.kind)),
            Some(Slot::Gloves) => i.kind.info().slot == slot && (i.on() && i.spe > 2 || w.serves(i.kind)),
            _ => w.serves(i.kind),
        };
        let sound = |i: &Item| match (w.wish.bless, i.kind.class()) {
            (Bless::Cursed, _) => i.cursed(),
            // The last charges are the high priest's and the Wizard's on Earth.
            _ if i.kind == K::WAN_DEATH => i.spe > 3,
            (_, Class::Wand) => i.spe > 0,
            _ => !i.cursed() || i.on(),
        };
        // A stack djinn come from keeps some, whatever its kind.
        let spare = |i: &Item| {
            if i.djinni() {
                i.count.saturating_sub(self.loop_kept())
            } else {
                i.count
            }
        };
        // Those that raise the most HP are drunk from the open pack. A Valkyrie put 30 in her bag while she was a jabberwock, had all she wished
        // for but her own HP, and stood there for 140 s.
        if kind == K::POT_FULL_HEALING && w.hold == 3 && self.hero.form.is_none() {
            return self
                .pack
                .items
                .iter()
                .filter(|i| serves(i) && sound(i))
                .map(spare)
                .sum();
        }
        self.pack.all().filter(|i| serves(i) && sound(i)).map(spare).sum()
    }

    /// How many of it the line wants as it stands.
    pub fn wanted(&self, w: &Want) -> u32 {
        let relics = self.pack.relics();
        let unless = |met: bool| if met { 0 } else { w.hold };
        let guarded = self.hero.alignment == Alignment::Lawful && !self.gone(Artifact::Excalibur);
        let black = self.pack.holds(K::BLACK_DRAGON_SCALE_MAIL);
        match w.wish.kind {
            _ if self.forswears(&w.wish) => 0,
            // Below 0 Luck a wish may come cursed.
            _ if w.wish.smoky => unless(!self.djinn_last() || self.unlucky()),
            K::WAX_CANDLE => {
                let on = |i: &Item| i.kind == K::CANDELABRUM_OF_INVOCATION && i.spe == 7;
                if self.pack.items.iter().any(on) || self.invoked() {
                    0
                } else {
                    7
                }
            }
            K::POT_WATER => unless(!self.hero.lycanthrope),
            K::POT_GAIN_LEVEL if w.wish.bless == Bless::Blessed => unless(self.hero.xl >= XL),
            // One a level up to Earth, and some over for the levels the Amulet throws the hero back.
            K::POT_GAIN_LEVEL => {
                let from = if relics.amulet {
                    self.depth().max(1)
                } else {
                    self.sanctum()
                };
                let spare = if self.in_branch(Branch::Doom) && relics.amulet {
                    2
                } else {
                    8
                };
                w.hold.min(from as u32 + spare)
            }
            // Earth alone is rock.
            K::WAN_DIGGING if self.phase() == Phase::Planes => unless(self.depth() != -1),
            K::SCR_ENCHANT_ARMOR => unless(self.hero.ac <= AC || self.armor_topped()),
            // The stack's own potions are drunk for it then, and one wished for would go to the djinn.
            // One lasts from the Sanctum to the Astral Plane.
            K::POT_SEE_INVISIBLE => unless(self.invoked()),
            K::POT_INVISIBILITY => unless(self.pack.smoky().any(|i| i.kind == K::POT_INVISIBILITY)),
            K::CLOAK_OF_MAGIC_RESISTANCE => unless(self.has(Prop::MagicResistance)),
            // Excalibur keeps a lawful hero's levels till a thief has it, and black mail the others': Vlad's bites took a Healer from
            // XL 14 to XL 4 in one hunt, and an Archeologist to XL 1. Poison kills none with more than 34 HP.
            K::GREEN_DRAGON_SCALE_MAIL => unless(!self.wears(Slot::Suit) || !guarded || black),
            K::BLACK_DRAGON_SCALE_MAIL => unless(!self.wears(Slot::Suit) || guarded),
            K::SHIELD_OF_REFLECTION => unless(self.has(Prop::Reflection)),
            // What takes a line down Gehennom is spent by the invocation.
            K::SCR_TELEPORTATION | K::RIN_TELEPORT_CONTROL if self.phase() == Phase::Below => unless(self.invoked()),
            K::SCR_GENOCIDE => self.to_genocide().count() as u32,
            // Only a line with nothing else to slip on wants it.
            K::SKELETON_KEY => unless(self.slips_on().is_some() && !self.pack.holds(K::SKELETON_KEY)),
            K::DRUM_OF_EARTHQUAKE => unless(self.drummed() || relics.book || self.invoked()),
            // The potions over those at hand are drunk for that.
            K::POT_FULL_HEALING if w.hold == 3 => unless(self.hero.own_hp().1 >= HP),
            // The leg after the invocation asks more HP than the climb down leaves, and each full potion raises it by 8.
            K::POT_FULL_HEALING if w.hold == 4 => w.hold + (HP - self.hero.own_hp().1 + 7).max(0) as u32 / 8,
            _ => w.hold,
        }
    }

    /// Whether the hero is better for armor in a slot. A Monk's blows lose 20 to hit in any body armor (uhitm.c
    /// `find_roll_to_hit`): one landed 18 of 1172, and was dead 30 times in a race.
    pub fn wears(&self, slot: Slot) -> bool {
        (slot != Slot::Suit || self.hero.role != Role::Monk) && !self.swore(Conduct::Nudist)
    }

    fn blades(&self) -> &'static [&'static Want; 3] {
        match self.hero.alignment {
            Alignment::Lawful => &LAWFUL,
            _ => &OTHERS,
        }
    }

    /// Whether an artifact is out of the hero's hands for as long as nobody gives it back.
    fn gone(&self, a: Artifact) -> bool {
        let is = |i: &Item| i.artifact == Some(a);
        !self.pack.all().any(is) && (self.robbed.iter().any(is) || self.wishes.vain.contains(&a))
    }

    /// What it wishes for to fight with.
    fn blade(&self) -> &'static Want {
        let left = |w: &&&Want| {
            w.wish
                .artifact
                .is_none_or(|a| !self.gone(a) && !self.swore(Conduct::Artiwishless))
        };
        self.blades().iter().find(left).unwrap_or(&self.blades()[2])
    }

    /// Which of the blades a thing is, the best being 0. A plain one is none while the hero may wish for an artifact.
    pub fn blade_rank(&self, i: &Item) -> Option<usize> {
        let is = |w: &&Want| w.wish.kind == i.kind && w.wish.artifact == i.artifact && !self.forswears(&w.wish);
        let rank = self.blades().iter().position(is)?;
        (i.artifact.is_some() || self.blade().wish.artifact.is_none()).then_some(rank)
    }

    /// Whether a plain blade serves a robbed hero till the next artifact comes: one fought on with bare hands beside it.
    pub fn stands_in(&self, i: &Item) -> bool {
        let robbed = self.blades()[0].wish.artifact.is_some_and(|a| self.gone(a));
        robbed
            && !self.swore(Conduct::Weaponless)
            && i.artifact.is_none()
            && self.blades().iter().any(|w| w.wish.kind == i.kind)
    }

    /// Whether the hero lives through a touch of its weapon: 4d4 off one that is not lawful, 2d4 with magic resistance
    /// (artifact.c `touch_artifact`), as a wish grants it and as it is taken in hand. Four heroes of 10 to 12 HP died of it.
    pub fn bears(&self) -> bool {
        let burn = if self.has(Prop::MagicResistance) { 8 } else { 16 };
        self.hero.alignment == Alignment::Lawful || self.hero.hp > burn
    }

    /// What the line wants where it stands, first things first.
    pub fn wants(&self) -> impl Iterator<Item = &'static Want> {
        let weapon = (self.phase() == Phase::Stock && self.bears()).then_some(self.blade());
        let (first, rest) = self.phase().list().split_at(2);
        let stock = self.phase() == Phase::Stock;
        let (instead, later) = match self.phase() {
            Phase::Stock | Phase::Below => self.instead(),
            _ => (&[][..], &[][..]),
        };
        let (core, rest) = rest.split_at(if stock { CORE - 2 } else { 0 });
        let relics = self.relics().filter(move |_| stock);
        let first = first
            .iter()
            .chain(self.fasts())
            .chain(weapon)
            .chain(instead)
            .chain(core);
        first.chain(relics).chain(later).chain(rest)
    }

    fn short_of(&self, list: impl Iterator<Item = &'static Want>) -> impl Iterator<Item = &'static Want> {
        list.filter(|w| self.held(w) < self.wanted(w))
    }

    /// What the line is short of where it stands, in the order to wish for it.
    pub fn short(&self) -> impl Iterator<Item = &'static Want> {
        self.short_of(self.wants())
    }

    /// How many potions of the stack are not drunk for what they are: four lines of a race drank their first wishes away
    /// for levels.
    pub fn loop_kept(&self) -> u32 {
        if self.reached.contains(&Goal::Kit) { 4 } else { 6 }
    }

    /// How many potions a djinni comes out of, on average.
    fn djinn_odds(&self) -> u32 {
        13 + 2 * self.wishes.djinn
    }

    /// Whether nothing grants wishes cheaper than the stack.
    pub fn djinn_cheap(&self) -> bool {
        self.djinn_odds() < WORN_ODDS
    }

    /// Whether the stack may still buy what no throne does.
    pub fn djinn_last(&self) -> bool {
        self.djinn_odds() < LAST_ODDS
    }

    /// Whether a scroll would sooner take a piece of the armor worn than better one: past +3 the next may destroy it.
    pub fn armor_topped(&self) -> bool {
        let worn = self
            .pack
            .items
            .iter()
            .filter(|i| i.on() && i.kind.class() == Class::Armor);
        worn.filter(|i| i.spe <= 3).count() < 2
    }

    /// Whether it holds what no leg goes without.
    pub fn has_core(&self) -> bool {
        self.short_of(
            [self.blade()]
                .into_iter()
                .chain(&MANIFEST[1..CORE])
                .chain(self.instead().0),
        )
        .next()
        .is_none()
    }

    /// Whether it is fit to go down for thrones: with all that, and the armor on, or HP in place of it.
    pub fn equipped(&self) -> bool {
        let guarded = if self.swore(Conduct::Nudist) {
            self.hero.own_hp().1 >= HP
        } else {
            self.hero.ac <= GUARDED || self.armor_topped()
        };
        self.has_core() && guarded
    }

    /// Whether the line may leave the first levels: all of the manifest held, and the hero up to it.
    pub fn stocked(&self) -> bool {
        self.short_of(
            [self.blade()]
                .into_iter()
                .chain(&MANIFEST[1..])
                .chain(self.instead().0)
                .chain(self.instead().1),
        )
        .next()
        .is_none()
    }

    /// Notes the goals the hero stands at now.
    pub(crate) fn reach(&mut self) {
        let r = self.pack.relics();
        let vibrating = self.dungeon.vibrating() == Some(self.hero.place);
        let now = [
            (Goal::Wish, self.wishes.djinn > 0 || self.pack.smoky().next().is_some()),
            (Goal::Xl, self.hero.xl >= XL),
            (Goal::Kit, self.equipped()),
            // With no way left to wish it goes with what it has, if that takes it back up.
            (
                Goal::Gear,
                self.equipped() && (self.stocked() || self.buy().is_none() && self.rises()),
            ),
            (Goal::Bell, r.bell),
            (Goal::Castle, self.hero.did(Deed::Gehennom)),
            (Goal::Valley, self.hero.did(Deed::Gehennom)),
            (Goal::Candelabrum, r.candelabrum),
            (Goal::Book, r.book),
            (Goal::Square, vibrating && r.invoke()),
            (Goal::Invocation, self.invoked()),
            (Goal::Amulet, r.amulet),
            (Goal::Ascension, self.hero.did(Deed::Ascended)),
            (Goal::Wand, no_wishscum::has_wand(self)),
        ];
        if r.amulet {
            self.amulet_at.get_or_insert(self.hero.turn);
        }
        let late = r.bell && !self.reached.contains(&Goal::Bell) && self.reached.contains(&Goal::Valley);
        self.legs.quest.fetched = !self.in_gehennom() && (late || self.legs.quest.fetched);
        let goals = self.ruleset.goals;
        let met = now.into_iter().filter(|(g, met)| *met && goals.contains(g));
        self.reached.extend(met.map(|(g, _)| g));
    }

    /// What the line works toward: the first goal of the route it has not reached.
    pub fn goal(&self) -> Goal {
        self.ruleset
            .goals
            .iter()
            .copied()
            .find(|g| !self.reached.contains(g))
            .unwrap_or(Goal::Ascension)
    }

    /// What to wish for if a wish came now.
    pub fn next_wish(&self) -> Option<Wish> {
        if self.ruleset.finds_gear {
            return no_wishscum::wish(self);
        }
        let first = || self.short().find(|w| !self.unlucky() || w.wish.bless == Bless::Cursed);
        self.urgent_wish().or_else(|| first().map(|w| w.wish))
    }

    /// Whether what it wishes for comes cursed, if it does not ask for that. One line was granted 28 rings of see invisible, one
    /// after another, that it could not wear.
    pub fn unlucky(&self) -> bool {
        self.luck() < 0
    }

    /// What nothing else comes before.
    fn urgent_wish(&self) -> Option<Wish> {
        // The invocation fails on a cursed one.
        let cursed = self.pack.all().any(|i| i.cursed() && RELICS.contains(&i.kind));
        let lifts = self.pack.sum(|i| i.kind == K::SCR_REMOVE_CURSE && !i.cursed());
        let smoky: u32 = self.pack.smoky().map(|i| i.count).sum();
        match self.phase() {
            _ if self.hero.is(Conditions::STONING) && !self.holds_lizard() => {
                Some(Wish::blessed(K::CORPSE).of(self.unstoner()))
            }
            _ if self.hero.hunger >= Hunger::Weak && self.pack.meal(true).is_none() => Some(MEALS),
            Phase::Stock if self.shut_throne() => Some(Wish::blessed(K::WAN_TELEPORTATION)),
            // Its last potion buys the next stack, or the loop ends with it.
            Phase::Stock if smoky == 1 && matches!(self.buy(), Some(Buy::Here(Source::Smoky(_)))) => Some(SMOKY),
            Phase::Stock | Phase::Below if cursed && !self.invoked() && lifts == 0 => Some(LIFTS),
            _ if self.hero.below(50) && self.pack.count(K::POT_FULL_HEALING) == 0 => Some(HEALING),
            Phase::Below if self.unready().is_some() => self.unready(),
            Phase::Below if self.restocks() && self.in_branch(Branch::Doom) => Some(RISES),
            _ => None,
        }
    }

    pub(crate) fn holds_lizard(&self) -> bool {
        self.pack
            .all()
            .any(|i| i.kind == K::CORPSE && i.of.is_some_and(|s| s.info().names[0] == self.unstoner()))
    }
}
