//! What it takes up, wears and eats of what it finds.

use std::cell::LazyCell;
use std::time::Duration;

use crate::copies::{Tried, Verdict};
use crate::data::role::{Race, Role};
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, Dir, Spot, Square};
use crate::guard::{self, kept};
use crate::kit::Goal;
use crate::map::Terrain;
use crate::map::route::Reach;
use crate::moves::{SLIM, walk, walk_until};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Artifact, Bless, Form, Item, State, Worn};
use crate::text::{Conditions, Hunger, Load};
use futures::future::BoxFuture;

/// How far it goes for a thing.
const FAR: u32 = 40;

/// How many scrolls it wants by the Castle, where each may become one of charging, and how far it goes for one. Of 32 heroes with the wand
/// those with 14 came eight levels deeper in the same time than those with 3. With 16 for the most 38 of 48 had them all a quarter into their way, after
/// 139 s of 524, and copies chose no scroll any more of what 130 later kills left.
const PAPERS: u32 = 32;
/// And where its pack is short of letters. A Healer took up scrolls till all were taken, and threw 35 stacks of them away again.
const PAPERS_SHORT: u32 = 16;
const PAPER_FAR: u32 = 120;
/// The scrolls of teleportation that count in the choice between copies from the Castle's wand to the ritual, and what each is worth: as much as
/// three tenths of its HP, so that it reads one only where every other way out of a fight costs more than that.
const LEAPS: u32 = 4;
const LEAP: i64 = 300;
/// The meals that it carries under a burden too, and lays down for nothing: a ration lasts 800 turns, and the way to the Castle's wand is some 10,000.
/// Of 71 lives that ended in hunger before the Valley 59 had none in the pack as they were last saved, and one ration would have outlasted 59.
const MEALS: u32 = 3;

/// The gold it goes for a shop's goods with: what a wand of striking or of opening is asked for at the least, and what most scrolls are.
const CHEAP: u32 = 150;
const PAPER_CHEAP: u32 = 80;
/// How far it goes for the one instrument it needs: of 215 heroes that came to Dlvl 20 101 of the 105 with one were at the Castle soon, and 71 of
/// the 110 without.
const MUSIC_FAR: u32 = 600;
/// And with for an instrument, which only the Castle's bridge asks for: a horn, a flute or a bugle is 5 to 20.
const MUSIC_CHEAP: u32 = 10;

/// What may open a drawbridge: any instrument that plays a tune.
pub const PLAYS: [Kind; 8] = [
    Kind::TOOLED_HORN,
    Kind::FROST_HORN,
    Kind::FIRE_HORN,
    Kind::WOODEN_FLUTE,
    Kind::MAGIC_FLUTE,
    Kind::WOODEN_HARP,
    Kind::MAGIC_HARP,
    Kind::BUGLE,
];

/// Whether it is food that keeps, is light and lasts for some hundred turns. Soldiers carry two of these kinds.
fn ration(kind: Kind) -> bool {
    const RATIONS: [&str; 5] = ["lembas wafer", "cram ration", "food ration", "K-ration", "C-ration"];
    RATIONS.contains(&kind.info().name)
}

/// Whether it is one of the soldiers that may have a bugle.
pub fn officer(species: Species) -> bool {
    [Species::SERGEANT, Species::LIEUTENANT, Species::CAPTAIN].contains(&species)
}

/// Whether an item plays a tune, as far as its look tells. A real hero blew an empty horn of plenty before the Castle till its time was up.
pub fn plays(i: &Item) -> bool {
    i.kind != Kind::HORN_OF_PLENTY && (PLAYS.contains(&i.kind) || tuneful(&i.name))
}

/// Whether a name is an instrument's. A horn may be one of plenty, which only a tune tells.
fn tuneful(name: &str) -> bool {
    let named = |w: &str| name.contains(w);
    ["horn", "flute", "harp", "bugle"].iter().any(|w| named(w)) && !named("unicorn") && !named("plenty")
}

/// The kind a mark on the map stands for, as far as its look tells.
fn of(what: i32) -> Option<Kind> {
    const LAST: u16 = 480;
    Some(Kind(u16::try_from(what.unsigned_abs()).ok()?)).filter(|k| k.0 < LAST)
}

/// The kind a name in a list tells, or one that looks so.
fn told(name: &str) -> Option<Kind> {
    let is = |k: &Kind| {
        let i = k.info();
        let word = |w: &str| w.len() > 3 && w != "NONE" && name.contains(w);
        matches!(i.class, Class::Weapon | Class::Armor | Class::Tool | Class::Food) && (word(i.name) || word(i.look))
    };
    (18..480).map(Kind).filter(is).max_by_key(|k| k.info().name.len())
}

/// How well a role hits with a weapon, about: what a blow does, and a third of that where it can learn nothing of it (`u_init.c`). A
/// pick-axe ranks below all that are meant for a fight, but for those who are born to it.
pub fn blade(role: Role, kind: Kind) -> i64 {
    use Role::{
        Archeologist, Barbarian, Caveman, Healer, Knight, Priest, Ranger, Rogue, Samurai, Tourist, Valkyrie, Wizard,
    };
    if kind.digs() {
        return if role == Archeologist { 6 } else { 3 };
    }
    if kind.class() != Class::Weapon {
        return 0;
    }
    let most: &[Role] = &[Barbarian, Knight, Rogue, Samurai, Tourist, Valkyrie];
    let (blow, taught): (i64, &[Role]) = match kind.info().name {
        "two-handed sword" | "tsurugi" => (12, most),
        "battle-axe" => (11, &[Barbarian, Caveman, Knight, Ranger, Tourist, Valkyrie, Wizard]),
        "dwarvish mattock" => (
            11,
            &[Archeologist, Barbarian, Caveman, Knight, Ranger, Tourist, Valkyrie],
        ),
        "broadsword" | "elven broadsword" | "runesword" => (8, most),
        "long sword" | "katana" => (7, most),
        "axe" => (6, &[Barbarian, Caveman, Knight, Ranger, Tourist, Valkyrie, Wizard]),
        "morning star" => (6, &[Barbarian, Caveman, Knight, Priest, Ranger, Rogue, Tourist]),
        "trident" => (
            6,
            &[
                Barbarian, Caveman, Healer, Knight, Priest, Ranger, Tourist, Valkyrie, Wizard,
            ],
        ),
        "scimitar" | "silver saber" => (
            6,
            &[
                Archeologist,
                Barbarian,
                Healer,
                Knight,
                Rogue,
                Samurai,
                Tourist,
                Valkyrie,
            ],
        ),
        "mace" | "silver mace" => (6, &[Barbarian, Caveman, Healer, Knight, Priest, Rogue, Tourist, Wizard]),
        "flail" => (
            6,
            &[Barbarian, Caveman, Knight, Priest, Ranger, Rogue, Samurai, Tourist],
        ),
        "crysknife" => (7, &[]),
        "short sword" | "elven short sword" | "dwarvish short sword" | "orcish short sword" => (
            5,
            &[
                Archeologist,
                Barbarian,
                Healer,
                Knight,
                Ranger,
                Rogue,
                Samurai,
                Tourist,
                Valkyrie,
                Wizard,
            ],
        ),
        "spear" | "elven spear" | "dwarvish spear" | "orcish spear" | "silver spear" => (
            5,
            &[
                Barbarian, Caveman, Healer, Knight, Priest, Ranger, Rogue, Samurai, Tourist, Valkyrie, Wizard,
            ],
        ),
        "war hammer" => (
            4,
            &[Barbarian, Caveman, Knight, Priest, Ranger, Rogue, Tourist, Valkyrie],
        ),
        "club" | "aklys" => (
            4,
            &[Archeologist, Barbarian, Caveman, Healer, Knight, Priest, Rogue, Wizard],
        ),
        "quarterstaff" => (
            4,
            &[
                Archeologist,
                Barbarian,
                Caveman,
                Healer,
                Priest,
                Ranger,
                Samurai,
                Tourist,
                Valkyrie,
                Wizard,
            ],
        ),
        name if name.contains("dagger") => (3, &[]),
        "knife" | "scalpel" | "stiletto" => (2, &[]),
        "bullwhip" => (1, &[]),
        _ => return 0,
    };
    // A priest's god minds an edge.
    let blunt = ["mace", "morning star", "flail", "hammer", "club", "aklys", "staff"];
    match role {
        Priest if !blunt.iter().any(|w| kind.info().name.contains(w)) => 0,
        _ if taught.is_empty() || taught.contains(&role) => blow,
        _ => (blow / 3).max(1),
    }
}

/// Whether it is made to fight with, and not to dig. A pick-axe counts for as much as a dagger, and in the hand for more.
fn real(i: &Item) -> bool {
    i.kind.class() == Class::Weapon && !i.kind.digs()
}

impl State {
    /// The best weapon it holds to fight with.
    pub fn weapon(&self) -> Option<&Item> {
        self.weapon_of(|_| true)
    }

    /// The same of those that split no pudding, where one is beside it.
    pub fn weapon_now(&self) -> Option<&Item> {
        let by = self.by_pudding();
        self.weapon_of(|i| !(by && i.iron()))
    }

    /// Whether a lord of demons who takes gold to let it by may come to it, and is an enemy at once for what this is: whoever wields Excalibur or
    /// Demonbane he asks for none (`minion.c` `demon_talk`). A Samurai with 208 gold pieces died of Asmodeus 36 times. With no gold, or once one of
    /// them strikes at it, that is no matter.
    pub fn provokes(&self, i: &Item) -> bool {
        // From the level below on, as he may stand where the stairs lead.
        let near = |name: &str, first: u8, last: u8, lord: Species| {
            let level = self.hero.place.level;
            let there = match self.dungeon.special(name) {
                Some(p) => (p.level..=p.level + 1).contains(&level),
                None => (first..=last + 1).contains(&level),
            };
            there && self.killed(lord).is_none()
        };
        let sword = i.artifact == Some(Artifact::Excalibur) || i.name.contains("Demonbane");
        let gold = || self.pack.sum(|i| i.kind == Kind::GOLD_PIECE) > 0;
        let lords = [Species::ASMODEUS, Species::BAALZEBUB];
        let due =
            || near("asmodeus", 2, 7, Species::ASMODEUS) && !self.shunned() || near("baalz", 6, 9, Species::BAALZEBUB);
        let angry = || {
            let unseen = self.found.angered == Some(self.hero.place);
            unseen || self.view.monsters.iter().any(|m| m.hostile() && m.is(&lords))
        };
        // One that fights in its own body gives the sword out of its hand where such a lord is known to live or stands in sight, and elsewhere only for
        // another weapon: a Samurai with none but a pick-axe beside hers went up with that.
        let lives = |name: &str| {
            let lair = self.dungeon.special(name);
            lair.is_some_and(|p| (p.level..=p.level + 1).contains(&self.hero.place.level))
        };
        let surely = || lives("asmodeus") || lives("baalz") || self.view.monsters.iter().any(|m| m.is(&lords));
        let other = || {
            let sound = |o: &&Item| o.id != i.id && real(o) && !o.cursed() && !o.name.contains("unpaid");
            self.pack.items.iter().filter(sound).any(|o| self.cuts(o) > 1)
        };
        let gives = || !self.ruleset.own_body || surely() || other();
        self.ruleset.finds_gear && sword && self.in_gehennom() && gold() && due() && !angry() && gives()
    }

    /// The same of the level above for a hero of its own body, where it doesn't know the lair of one of them: he is beside the Amulet as it arrives. A
    /// Samurai who put it away six turns later died of him nine times.
    pub fn provokes_above(&self, i: &Item) -> bool {
        let above = self.hero.place.level.saturating_sub(1);
        let may = |name: &str, first: u8, last: u8, lord: Species| {
            let unknown = self.dungeon.special(name).is_none() && self.killed(lord).is_none();
            unknown && (first..=last).contains(&above)
        };
        let sword = i.artifact == Some(Artifact::Excalibur) || i.name.contains("Demonbane");
        let lives = may("asmodeus", 2, 7, Species::ASMODEUS) || may("baalz", 6, 9, Species::BAALZEBUB);
        let pays = self.pack.sum(|i| i.kind == Kind::GOLD_PIECE) > 0;
        self.ruleset.own_body && sword && self.in_gehennom() && lives && pays
    }

    /// Takes in that a lord of demons it may not see took offence at its sword (`minion.c` `demon_talk`): to put that away is too late then.
    pub fn hears_anger(&mut self) {
        let told = |m: &String| m.contains("You feel tension building") || m.contains("looks very angry");
        if self.ruleset.own_body && self.in_gehennom() && self.view.messages.iter().any(told) {
            self.found.angered = Some(self.hero.place);
        }
    }

    /// Whether this is the weapon that a hero of its own body fights with, in its hand or laid by for a lord of demons: it lays that down for no weight.
    pub fn fights_with(&self, i: &Item) -> bool {
        let cuts = |o: &Item| {
            if o.cursed() && !o.worn.has(Worn::WIELDED) {
                0
            } else {
                self.cuts(o)
            }
        };
        let mine = cuts(i);
        let sound = real(i) && !i.name.contains("unpaid") && mine > 1;
        self.ruleset.own_body
            && !self.martial()
            && sound
            && self
                .pack
                .items
                .iter()
                .all(|o| o.id == i.id || !real(o) || cuts(o) <= mine)
    }

    /// Whether a hero of its own body is to take its weapon in hand: somebody is near, or it is on its way up with the Amulet. In between a pick-axe may stay
    /// there, which each dig takes up again.
    pub fn takes_arms(&self) -> bool {
        const NEAR: u8 = 5;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let climbs = self.pack.relics().amulet && !self.in_branch(Branch::Planes);
        let own = self.ruleset.own_body && self.hero.form.is_none() && !self.hero.polymorphed;
        shown && own && (climbs || self.pressed(NEAR))
    }

    /// Whether Asmodeus is gone from his lair. He stands beside its stairs down (`asmodeus.lua`), and comes to the Amulet wherever it is on his level
    /// (`wizard.c` `tactics`). A Valkyrie fought the crowd in there with an elven spear, her Excalibur in the pack for him, in 82 sets of copies that
    /// never saw him.
    fn shunned(&self) -> bool {
        const COMES: i64 = 10;
        let place = self.hero.place;
        let since = self.found.came.filter(|c| c.0 == place).map(|c| c.1);
        let seen = self.view.monsters.iter().any(|m| m.is(&[Species::ASMODEUS]));
        let his = self.dungeon.special("asmodeus") == Some(place) && self.pack.relics().amulet;
        his && !seen && since.is_some_and(|turn| self.hero.turn > turn + COMES)
    }

    fn weapon_of(&self, may: impl Fn(&Item) -> bool) -> Option<&Item> {
        if self.martial() {
            return None;
        }
        let one = self.pack.armor(Slot::Shield).is_some_and(Item::cursed) || self.shielded();
        let fit =
            |i: &&Item| self.cuts(i) > 0 && !i.cursed() && !i.name.contains("unpaid") && may(i) && !self.provokes(i);
        // Nor does it hold silver in a body that this burns.
        let own = self
            .pack
            .items
            .iter()
            .filter(fit)
            .filter(|i| !(self.ruleset.own_body && self.sears(i)));
        own.filter(|i| !(one && i.kind.two_handed())).max_by_key(|i| {
            (
                self.ruleset.own_body && real(i) && self.cuts(i) > 1,
                self.cuts(i),
                i.worn.has(Worn::WIELDED),
            )
        })
    }

    /// Whether a light shield of its own keeps both its hands from one weapon: from the Castle's wand on it strikes in bodies that need none.
    fn shielded(&self) -> bool {
        let armed = self.ruleset.finds_gear && self.reached.contains(&Goal::Wand) && !self.martial();
        let shield = |i: &Item| i.slot() == Some(Slot::Shield) && lasts(i) && !self.found.unfit.contains(&i.id);
        armed
            && self
                .pack
                .items
                .iter()
                .any(|i| shield(i) && (i.on() || !i.cursed() && !i.name.contains("unpaid")))
    }

    /// The parts of it that light armor clothes and that it has nothing for, while its paper goes into that ([`State::gears_up`]).
    fn lacks_piece(&self, slot: Slot) -> bool {
        const PARTS: [Slot; 5] = [Slot::Helm, Slot::Gloves, Slot::Boots, Slot::Shield, Slot::Cloak];
        let has = |i: &Item| i.slot() == Some(slot) && (i.on() || !i.cursed() && !self.found.unfit.contains(&i.id));
        let bars = slot == Slot::Shield && self.martial();
        self.gears_up() && PARTS.contains(&slot) && !bars && !self.pack.items.iter().any(has)
    }

    /// Those parts.
    pub fn lacking(&self) -> Vec<Slot> {
        let parts = [Slot::Helm, Slot::Gloves, Slot::Boots, Slot::Shield, Slot::Cloak];
        parts.into_iter().filter(|s| self.lacks_piece(*s)).collect()
    }

    /// Whether it looks for a piece, or for food to have in the Valley, among what fell at the Castle and lies about.
    pub fn wants_gear(&self) -> bool {
        !self.lacking().is_empty() || self.gears_up() && (self.larder() < MEALS || self.rations() == 0)
    }

    /// How hard it hits with a weapon as that is: rust eats what a blow does, down to nothing.
    pub fn cuts(&self, i: &Item) -> i64 {
        match blade(self.hero.role, i.kind) {
            0 => 0,
            // Up to 5 more to hit, and 10 more to a blow (`artilist.h`).
            hits if i.artifact == Some(Artifact::Excalibur) => hits + i64::from(i.spe) + 8,
            // Both strike twice as hard as others of their kind.
            hits if self.ruleset.own_body
                && matches!(i.artifact, Some(Artifact::Grayswandir | Artifact::FrostBrand)) =>
            {
                hits + i64::from(i.spe) + 8
            }
            hits => (hits + i64::from(i.spe) - i64::from(i.eroded)).max(1),
        }
    }

    /// Whether it fights best with nothing in its hands, on its body or on its arm, as a Monk does.
    pub fn martial(&self) -> bool {
        self.hero.role == Role::Monk
    }

    /// How well it is armed.
    pub fn edge(&self) -> i64 {
        if self.martial() {
            return 12;
        }
        self.weapon().map_or(0, |i| self.cuts(i))
    }

    /// Whether one that can be a tengu could not go up a stair as that with so much more in its pack, and throws things out for it.
    pub fn too_heavy_with(&self, more: u32) -> bool {
        let flies = self.chooses() && self.in_gehennom() && (self.pack.holds(Kind::WAN_POLYMORPH) || self.morphs());
        flies && self.pack.weight() + more > self.climbs_under()
    }

    /// What taking a thing up is worth, 0 for nothing.
    fn wants_kind(&self, kind: Kind) -> u32 {
        let pack = &self.pack;
        let info = kind.info();
        // A Barbarian laid his pick-axe down for the climb and took it up again 16 times on one level.
        if kind.picks() && pack.relics().amulet && self.too_heavy_with(info.weight.into()) {
            return 0;
        }
        match kind.class() {
            Class::Wand | Class::Amulet | Class::Ring => 60,
            _ if kind == Kind::GOLD_PIECE => 5,
            Class::Scroll if self.wants_paper() => 90,
            Class::Scroll if self.takes_paper() => 40,
            Class::Scroll if self.choosy() => 0,
            Class::Potion if self.hero.load > Load::Free => 0,
            Class::Potion | Class::Scroll => 30,
            Class::Armor if kind == Kind::SPEED_BOOTS && !pack.holds(kind) => 100,
            Class::Armor => {
                let Some(slot) = info.slot else { return 0 };
                if self.martial() && matches!(slot, Slot::Suit | Slot::Shield)
                    || self.sheds_suits() && slot == Slot::Suit
                {
                    return 0;
                }
                let worn = pack.armor(slot).map_or(0, Item::ac);
                // A light shield is worth more than a weapon for both hands then.
                if self.lacks_piece(slot) && info.weight <= 50 && info.ac > 0 {
                    return 60;
                }
                let better = i32::from(info.ac) > worn && !(slot == Slot::Shield && self.two_handed());
                if better && slot != Slot::Shirt { 40 } else { 0 }
            }
            Class::Weapon if kind == Kind::DWARVISH_MATTOCK && !pack.holds(kind) && self.takes_mattock() => 100,
            Class::Weapon if blade(self.hero.role, kind) > self.edge() => 90,
            // It throws them by twos and threes as nobody else does, and it threw them all away before it was level 8.
            Class::Weapon if self.juggles(kind) => {
                let held: u32 = pack.sum(|i| self.juggles(i.kind));
                if held < 20 { 50 } else { 0 }
            }
            Class::Weapon if self.shoots(kind) => {
                let held: u32 = pack.sum(|i| i.kind == kind);
                if held < if super::shots::flies(kind) { 15 } else { 60 } && self.hero.load == Load::Free {
                    15
                } else {
                    0
                }
            }
            Class::Food => {
                let light = info.weight <= 20 && !matches!(kind, Kind::EGG | Kind::TIN | Kind::CORPSE);
                match self.larder() {
                    _ if light && self.rations() == 0 && ration(kind) && self.hero.load <= Load::Burdened => 50,
                    // Whoever has little to eat takes a ration however much it carries: most that starved went under a burden.
                    ..MEALS if light && self.hero.load <= Load::Burdened => 50,
                    _ if light && self.hero.load == Load::Free => 10,
                    _ => 0,
                }
            }
            Class::Tool if kind.digs() => {
                if pack.all().any(|i| i.kind.digs()) {
                    0
                } else {
                    100
                }
            }
            Class::Tool if PLAYS.contains(&kind) => {
                if pack.all().any(|i| PLAYS.contains(&i.kind)) {
                    0
                } else {
                    80
                }
            }
            Class::Tool => match kind {
                Kind::UNICORN_HORN | Kind::MAGIC_MARKER => 80,
                Kind::BAG_OF_HOLDING | Kind::SACK | Kind::OILSKIN_SACK => 20,
                // A wand of polymorph makes an instrument of any.
                _ if info.weight <= 60 && pack.holds(Kind::WAN_POLYMORPH) && pack.find(plays).is_none() => 20,
                _ => 0,
            },
            _ => 0,
        }
    }

    /// Whether it throws several of these at once, as a Rogue does with daggers (`dothrow.c` `multishot_class_bonus`).
    fn juggles(&self, kind: Kind) -> bool {
        self.hero.role == Role::Rogue && kind.info().name.contains("dagger")
    }

    /// Whether what lies there is one of these: it may be its own again, on a square that it has picked over before.
    fn juggled(&self, what: i32) -> bool {
        of(what).is_some_and(|k| self.juggles(k))
    }

    /// Whether its best weapon takes both hands, in hand or not, or what it digs with does.
    pub fn two_handed(&self) -> bool {
        self.weapon().is_some_and(|i| i.kind.two_handed()) || self.mattock().is_some()
    }

    /// Whether it digs with a dwarvish mattock where it finds one: it has nothing else to dig with, and no shield that is stuck to its arm or that it goes
    /// up in. A Knight looked for a way to the stairs of the Mines for 280 s, and left one lying where he stood.
    fn takes_mattock(&self) -> bool {
        let pick = self.pack.all().any(|i| i.kind.digs());
        let bound = self.pack.armor(Slot::Shield).is_some_and(Item::cursed) || self.shielded();
        self.ruleset.finds_gear && !pick && self.digger().is_none() && !bound
    }

    /// The mattock that it digs with for want of a pick-axe. It does so with no shield on (`apply.c` `use_pick_axe`).
    pub fn mattock(&self) -> Option<&Item> {
        let is = |i: &Item| i.kind == Kind::DWARVISH_MATTOCK && !i.cursed() && !i.name.contains("unpaid");
        self.pack.find(is).filter(|_| self.takes_mattock())
    }

    /// Whether that is it, or a pick-axe.
    fn tool(&self, i: &Item) -> bool {
        i.kind.digs() || self.mattock().is_some_and(|m| m.id == i.id)
    }

    /// Whether it is hungry with nothing to eat in its pack.
    pub fn starves(&self) -> bool {
        self.hero.hunger >= Hunger::Hungry && !self.has_food()
    }

    /// What it eats next of what it carries: what spoils or feeds little goes first, and its last ration not at all before the Valley.
    pub fn meal_here(&self) -> Option<&Item> {
        let food = self.pack.items.iter().filter(|i| self.sound(i) && self.parts(i) > 0);
        food.min_by_key(|i| i.kind.info().weight)
    }

    /// Whether it carries anything to eat, its last ration too.
    pub fn has_food(&self) -> bool {
        self.pack.items.iter().any(|i| self.sound(i))
    }

    /// How many rations it carries.
    pub fn rations(&self) -> u32 {
        self.pack.sum(|i| ration(i.kind) && self.sound(i))
    }

    /// How many of these it lays down or eats at ease: all but the last ration, which comes along to the Valley. Of 12 heroes that came there 8 had
    /// none. Most of what the 12 no longer had they ate, as soon as they were hungry.
    pub fn parts(&self, i: &Item) -> u32 {
        let below = self.reached.contains(&Goal::Valley) || self.in_gehennom();
        let last = ration(i.kind) && self.sound(i) && i.count == self.rations();
        i.count - u32::from(self.ruleset.finds_gear && !below && last)
    }

    /// How many of these go where its pack is too heavy, before all that weighs less: of its rations two stay as long as anything else but armor can go.
    /// Two heroes with twelve wafers laid them all down to be a tengu with the Amulet, and one of them died in a faint.
    pub fn excess(&self, i: &Item) -> u32 {
        const STAY: u32 = 2;
        let beyond = self.rations().saturating_sub(STAY).min(i.count);
        if ration(i.kind) && self.sound(i) {
            beyond
        } else {
            self.parts(i)
        }
    }

    /// The last ration, where it is all that there is to eat.
    fn last_ration(&self) -> Option<&Item> {
        let none = self.meal_here().is_none();
        self.pack.items.iter().find(|i| none && self.sound(i))
    }

    /// Whether it is food of its own that has not spoiled.
    fn sound(&self, i: &Item) -> bool {
        // A lichen's never spoils.
        let odd = matches!(i.kind, Kind::CORPSE | Kind::TIN | Kind::EGG) && !i.name.contains("lichen corpse");
        i.kind.class() == Class::Food && !odd && !i.kind.is_unknown() && !i.name.contains("unpaid")
    }

    /// How many meals it carries that keep.
    fn larder(&self) -> u32 {
        let light = |i: &Item| {
            let odd = matches!(i.kind, Kind::CORPSE | Kind::TIN | Kind::EGG);
            i.kind.class() == Class::Food && !odd && !i.name.contains("unpaid")
        };
        self.pack.sum(light)
    }

    /// Where one fell that may have carried something. Its corpse lies on top of that, and the map shows no more: heroes walked past two in
    /// three of the bugles that officers dropped, past the pick-axes of dwarves, and starved beside dead soldiers, half of whom have rations
    /// (`makemon.c` `m_initinv`).
    pub fn fallen(&self) -> Option<Square> {
        /// How far it goes for less than a bugle.
        const NEAR: u32 = 10;
        let done = self.reached.contains(&Goal::Wand) || self.found.bridge.gone || self.at_castle();
        if done && self.larder() > 0 && !self.wants_gear() {
            return None;
        }
        let level = self.level()?;
        let new = |at: &Square| {
            let cell = at.cell() as u16;
            !self.found.left.contains(&cell) && !self.found.dropped.contains(&cell) && !level.shop(*at)
        };
        const PEOPLES: [&str; 5] = ["M2_HUMAN", "M2_DWARF", "M2_ELF", "M2_GNOME", "M2_ORC"];
        let carries = |s: Species| !s.is("M2_UNDEAD") && PEOPLES.iter().any(|p| s.is(p));
        let silent = self.pack.find(plays).is_none();
        let ways = LazyCell::new(|| Reach::new(level, self.hero.at, &self.way(&self.boulders())));
        let here = self
            .kills
            .iter()
            .filter(|k| k.at.place == self.hero.place && new(&k.at.at));
        let near = here.filter_map(|k| {
            let far = match k.species {
                s if silent && officer(s) => FAR,
                s if carries(s) => NEAR,
                _ => return None,
            };
            let cost = ways.cost(k.at.at).filter(|c| *c <= far)?;
            Some((cost, k.at.at))
        });
        near.min().map(|(_, at)| at)
    }

    /// The nearest thing worth going for.
    fn worth_going(&self) -> Option<Square> {
        let level = self.level()?;
        if self.hero.load > Load::Burdened {
            return None;
        }
        if let Some(at) = self.fallen() {
            return Some(at);
        }
        // A better weapon, armor, an instrument or something to dig with.
        const DEAR: u32 = 40;
        let choosy = self.choosy();
        // What a keeper watches over is not free.
        let keeper = self.around.nearest(Species::SHOPKEEPER, self.hero.at);
        let kept = |at: Square| level.shop(at) || keeper.is_some_and(|k| k.dist(at) <= 10);
        // For anything but the one instrument that opens the Castle it does not part with what it digs with: a Ranger laid hers down before a
        // shop, bought a scroll, and went on without it.
        let lays = self.pack.items.iter().any(|i| self.tool(i));
        let buys = |k: Kind| match k.class() {
            _ if lays && (self.plays() || !PLAYS.contains(&k)) => false,
            Class::Scroll => self.gold() >= PAPER_CHEAP && self.takes_paper(),
            _ if PLAYS.contains(&k) => self.gold() >= MUSIC_CHEAP,
            class => self.gold() >= CHEAP && class == Class::Wand,
        };
        let done = self.reached.contains(&Goal::Wand);
        let ways = LazyCell::new(|| Reach::new(level, self.hero.at, &self.way(&self.boulders())));
        let new = self
            .found
            .things
            .iter()
            .filter(|(cell, _)| !self.found.dropped.contains(cell) && !self.cached(**cell))
            .filter(|(cell, what)| !self.found.left.contains(cell) || self.juggled(**what));
        let worth = new.filter_map(|(cell, what)| {
            let at = Square::of_cell((*cell).into());
            let kind = of(*what).filter(|k| !kept(at) || buys(*k))?;
            let worth = self.wants_kind(kind);
            let worth = if choosy && worth < DEAR { 0 } else { worth };
            if worth == 0 || level.terrain(at) == Terrain::Water {
                return None;
            }
            let cost = ways.cost(at)?;
            let far = match kind.class() {
                // What it laid down before a shop it comes back for from anywhere.
                _ if kind.digs() => u32::MAX,
                _ if done => FAR,
                _ if PLAYS.contains(&kind) => MUSIC_FAR,
                Class::Scroll if worth >= DEAR => PAPER_FAR,
                _ => FAR,
            };
            (cost <= far).then_some((cost, at, kind.digs()))
        });
        let worth: Vec<(u32, Square, bool)> = worth.collect();
        // What it digs with lies before a shop till it has bought what it wants there: with that no keeper lets it in.
        let shops = worth.iter().any(|w| level.shop(w.1));
        worth.into_iter().filter(|w| !(shops && w.2)).min().map(|w| w.1)
    }

    /// The scrolls that it has.
    pub fn papers(&self) -> u32 {
        self.pack
            .sum(|i| i.kind.class() == Class::Scroll && !i.cursed() && !i.name.contains("unpaid"))
    }

    /// Whether it takes up more of them.
    pub fn takes_paper(&self) -> bool {
        self.papers() < if self.choosy() { PAPERS_SHORT } else { PAPERS }
    }

    /// The nearest thing of a kind that lies where it can come to and is no shop's.
    fn nearest(&self, is: impl Fn(Kind) -> bool) -> Option<Square> {
        let level = self.level()?;
        let ways = LazyCell::new(|| Reach::new(level, self.hero.at, &self.way(&self.boulders())));
        let all = self.found.things.iter().filter(|(cell, what)| {
            let free = !level.shop(Square::of_cell((**cell).into())) && !self.found.left.contains(cell);
            free && of(**what).is_some_and(&is)
        });
        let near = all.filter_map(|(cell, _)| Some((ways.cost(Square::of_cell((*cell).into()))?, *cell)));
        near.min().map(|(_, cell)| Square::of_cell(cell.into()))
    }

    pub fn gold(&self) -> u32 {
        self.pack.sum(|i| i.kind == Kind::GOLD_PIECE)
    }

    /// What its gear is worth beside what it wears, with the scrolls of its leaps.
    pub fn gear(&self) -> i64 {
        self.wares() + LEAP * i64::from(self.leaps_left().min(LEAPS))
    }

    /// The same without what those are worth more than any scroll: what may open the Castle above all.
    pub fn wares(&self) -> i64 {
        let any = |is: &dyn Fn(&Item) -> bool| i64::from(self.pack.all().any(is));
        let mine = |i: &Item| !i.name.contains("unpaid") && !self.stray(i);
        let wands = self.pack.sum(|i| i.kind.class() == Class::Wand && mine(i));
        let potions = self.pack.sum(|i| i.kind.class() == Class::Potion && mine(i));
        50 * self.edge()
            + 50 * i64::from(wands)
            + 400 * any(&|i| plays(i) && mine(i))
            + 100 * any(&|i| self.tool(i) && mine(i))
            - 100 * i64::from(self.wants_paper())
            + 4 * i64::from(potions.min(10))
            + 40 * i64::from(self.papers().min(PAPERS))
            + i64::from(self.gold() / 40).min(30)
    }

    /// Whether a line of a list names something it wants.
    pub fn wants_name(&self, name: &str) -> bool {
        if name.contains("for sale") || name.contains("zorkmid") {
            let paper = name.contains("scroll") && self.takes_paper();
            return paper || name.contains(" wand") || tuneful(name) && !self.plays();
        }
        const WORDS: [&str; 7] = ["gold piece", "scroll", "potion", " wand", " ring", "amulet", "ration"];
        let has = |w: &str| name.contains(w);
        // Its name has a ring in it, and heroes took up 250 weight of it at every other dead soldier, and left the rations that lay there.
        if has("corpse") || has("statue") || has("boulder") || has("ring mail") {
            return told(name).is_some_and(|k| k.class() == Class::Armor && self.wants_kind(k) > 0);
        }
        // Of what looks like a horn the longest name is that of plenty, and heroes left them lying.
        if has("scroll") && self.wants_paper() || tuneful(name) && !self.plays() {
            return true;
        }
        let any = WORDS.iter().any(|w| has(w)) && (!self.choosy() || has(" wand") || has(" ring") || has("amulet"));
        any || told(name).is_some_and(|k| self.wants_kind(k) > 0)
    }
}

/// Goes back for speed boots that it sees lying on its level, as where a nymph fell who had them. Says whether it did something.
pub async fn reshoe(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let able = shown && !s.pressed(2) && s.ruleset.finds_gear && s.hero.form.is_none_or(Form::hands);
    let bare = able && !s.pack.holds(Kind::SPEED_BOOTS) && s.hero.load < Load::Strained;
    let Some(at) = s.nearest(|k| k == Kind::SPEED_BOOTS).filter(|_| bare) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    // Once for each square.
    g.state.found.left.insert(at.cell() as u16);
    match walk(g, at, "speed boots").await {
        Err(Halt::Stopped(_)) => return Ok(g.state.hero.turn > turn),
        went => went?,
    }
    if g.state.hero.at == at {
        crate::moves::pick_up(g, &["speed boots"]).await?;
        tracing::info!(has = g.state.pack.holds(Kind::SPEED_BOOTS), text = %g.state.progress().summary, "back for speed boots");
    }
    Ok(g.state.hero.turn > turn)
}

/// Goes for the nearest thing worth it and takes it up. Says whether there was one.
pub async fn gather(g: &mut Game) -> Result<bool, Halt> {
    let Some(at) = g.state.worth_going() else {
        return Ok(false);
    };
    let shop = g.state.level().is_some_and(|l| l.shop(at)) && !g.state.in_shop();
    if let Some(l) = g
        .state
        .pack
        .find(|i| g.state.tool(i))
        .filter(|_| shop)
        .and_then(|i| i.letter)
    {
        g.keys(format!(r"d{l}\e")).await?;
        return Ok(true);
    }
    match walk(g, at, "what lies there").await {
        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
            g.state.found.left.insert(at.cell() as u16);
            return Ok(true);
        }
        went => went?,
    }
    if g.state.hero.at != at {
        return Ok(true);
    }
    let officer = g.state.fallen() == Some(at);
    g.state.found.left.insert(at.cell() as u16);
    let count = |s: &State| s.pack.sum(|i| s.juggles(i.kind));
    let daggers = count(&g.state);
    let own = g.state.found.things.get(&(at.cell() as u16)).copied();
    pick_up(g).await?;
    if own.is_some_and(|what| g.state.juggled(what)) && count(&g.state) <= daggers {
        g.state.found.dropped.insert(at.cell() as u16);
    }
    if officer {
        let plays = g.state.pack.find(plays).map(|i| i.name.clone());
        tracing::info!(copy = g.copy, ?plays, here = ?g.state.view.here, said = ?g.state.view.messages, "where an officer fell");
    }
    Ok(true)
}

/// Steps to where a copy has just killed someone, and takes up what it wants there. His body hides what lies under it, which only a look from there
/// tells. The rest of his pack may stand by: whoever waited for them to be gone saw nothing of what jackals and coyotes left.
pub async fn uncovers(c: &mut Game, dir: Dir) -> Result<(), Halt> {
    let at = c.state.hero.at.step(dir, 1);
    let lies = |at: Square| c.state.found.things.get(&(at.cell() as u16)).copied();
    let Some((at, what)) = at.and_then(|at| Some((at, lies(at)?))) else {
        return Ok(());
    };
    c.keys(dir.key()).await?;
    // A body alone it would take up as it is. The floor stands first in the list.
    let more = |s: &State| {
        s.view
            .here
            .as_deref()
            .is_some_and(|h| h.matches(';').count() > 1 || h.contains("objects here"))
    };
    if c.state.hero.at == at && (what != i32::from(Kind::CORPSE.0) || more(&c.state)) {
        pick_up(c).await?;
    }
    c.state.found.left.insert(at.cell() as u16);
    Ok(())
}

/// Takes up what it wants of what lies underfoot.
async fn pick_up(g: &mut Game) -> Result<(), Halt> {
    g.keys(",").await?;
    let menu: Vec<(char, String)> = g
        .state
        .view
        .menu()
        .into_iter()
        .map(|(k, n)| (k, n.to_owned()))
        .collect();
    if !menu.is_empty() {
        let keys: String = menu
            .iter()
            .filter(|(_, n)| g.state.wants_name(n))
            .map(|(k, _)| *k)
            .collect();
        g.keys(format!(r"{keys}\r")).await?;
    }
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    Ok(())
}

/// Sees to itself where nothing is near: eats, dresses, and takes up what lies there. Says whether it did something.
pub async fn tidy(g: &mut Game) -> Result<bool, Halt> {
    if g.state.hero.hunger >= Hunger::Weak && feed(g).await? {
        return Ok(true);
    }
    if g.state.pressed(4) || g.state.hero.polymorphed {
        return Ok(false);
    }
    Ok(give_back(g).await? || feed(g).await? || dress(g).await? || shed(g).await? || gather(g).await?)
}

/// Parts its stacks into many letters, which takes no turn. The Wizard and the liches curse up to six letters at a time, whatever is under each
/// (`sit.c` `rndcurse`): among more of them they miss the relics, and of five scrolls of charging they get one.
pub async fn scatter(g: &mut Game) -> Result<(), Halt> {
    /// It leaves room for what it picks up and makes.
    const LETTERS: usize = 44;
    loop {
        let s = &g.state;
        let shown = s.view.prompt.is_none() && s.view.status.is_some();
        let due = s.in_gehennom() && s.pack.relics().candelabrum && !s.invoked() && !s.hero.is(Conditions::ASTRAY);
        let had = s.pack.items.len();
        if g.copy || !shown || !due || had >= LETTERS {
            return Ok(());
        }
        // Not its candles: a flame lights them all, and each letter takes a turn to put out while the others burn down.
        let stack = |i: &&Item| i.count > 1 && i.kind.class() != Class::Coin && !i.candle() && !i.on();
        let stack = s.pack.items.iter().filter(stack).filter(|i| !i.worn.has(Worn::WIELDED));
        let from = stack.max_by_key(|i| i.count).and_then(|i| i.letter);
        let taken = |l: char| s.pack.letter(l).is_some();
        let to = ('a'..='z').chain('A'..='Z').find(|l| !taken(*l));
        let (Some(from), Some(to)) = (from, to) else {
            return Ok(());
        };
        g.keys(format!(r"#adjust\r1{from}{to}\e")).await?;
        if g.state.pack.items.len() <= had {
            tracing::info!(%from, %to, said = ?g.state.view.messages, "a stack that does not part");
            return Ok(());
        }
    }
}

/// Puts its candles under one letter again, which takes no turn: it takes one to put each stack on the Candelabrum.
pub async fn collect(g: &mut Game) -> Result<(), Halt> {
    let letters: Vec<char> = (g.state.pack.items.iter())
        .filter(|i| i.candle())
        .filter_map(|i| i.letter)
        .collect();
    let Some((first, rest)) = letters.split_first() else {
        return Ok(());
    };
    for l in rest {
        g.keys(format!(r"#adjust\r{l}{first}\e")).await?;
    }
    Ok(())
}

/// Sets down what a shop would have it pay for: its keeper stands in the door till then.
pub async fn give_back(g: &mut Game) -> Result<bool, Halt> {
    let unpaid = |i: &Item| i.name.contains("unpaid") || i.name.contains("no charge");
    let Some((l, on, name)) = g
        .state
        .pack
        .find(unpaid)
        .and_then(|i| Some((i.letter?, i.on(), i.name.clone())))
    else {
        return Ok(false);
    };
    let price = name
        .split("unpaid, ")
        .nth(1)
        .and_then(|p| p.split(' ').next()?.parse::<u32>().ok());
    let paper = name.contains("scroll") && g.state.takes_paper();
    let wanted = paper || name.contains(" wand") || g.state.pack.letter(l).is_some_and(plays);
    if wanted && price.is_some_and(|p| p <= g.state.gold()) {
        pay(g).await?;
        if g.state.pack.letter(l).is_some_and(|i| !unpaid(i)) {
            tracing::info!(copy = g.copy, %name, "it bought");
            return Ok(true);
        }
    }
    g.keys(if on { format!(r"T{l}\e") } else { format!(r"d{l}\r\e") })
        .await?;
    Ok(true)
}

impl State {
    /// Whether the game says that there is nobody to pay (`shk.c` `dopay`).
    pub fn keeperless(&self) -> bool {
        let nobody = |m: &String| m.contains("appears to be no shopkeeper here");
        self.view.messages.iter().any(nobody)
    }
}

/// Settles with a keeper who stands in the shop's one door over a debt: sells him what he takes, and pays. Says whether it could try.
pub async fn settle(g: &mut Game) -> Result<bool, Halt> {
    // One it fell into is not always known for a shop.
    let keeper = g.state.around.nearest(Species::SHOPKEEPER, g.state.hero.at);
    if !g.state.in_shop() && keeper.is_none_or(|k| k.dist(g.state.hero.at) > 3) {
        return Ok(false);
    }
    let sells = |i: &&Item| {
        let class = matches!(
            i.kind.class(),
            Class::Ring | Class::Wand | Class::Gem | Class::Scroll | Class::Potion
        );
        // What digs is a way out.
        class && !i.on() && !i.name.contains("unpaid") && i.kind != Kind::WAN_DIGGING
    };
    let all: Vec<(char, Class, String)> = (g.state.pack.items.iter().filter(sells))
        .filter_map(|i| Some((i.letter?, i.kind.class(), i.name.clone())))
        .collect();
    pay(g).await?;
    g.state.found.debt = None;
    // What it lays down where nobody buys it is left behind: a Caveman put all his wands down so in 13 lives, both of polymorph among them, and each was
    // ended for that.
    if g.state.keeperless() {
        return Ok(false);
    }
    // Nor does he let anybody by who holds a pick-axe. But he grabs the pack of one that falls through his floor only over a debt (`shk.c`
    // `shopdig`), and a Rogue who owed him nothing sold him five wands, and stood there till he was given up.
    if g.state.view.messages.iter().any(|m| m.contains("do not owe")) {
        const DIGS: usize = 30;
        let place = g.state.hero.place;
        let floor = |s: &State| s.underfoot() == Terrain::Floor && s.level().is_some_and(|l| l.digs_down());
        for _ in 0..DIGS {
            let keys = crate::legs::stock::digger(&g.state).filter(|_| floor(&g.state));
            let Some(keys) = keys.filter(|_| g.state.hero.place == place && !g.state.pressed(1)) else {
                break;
            };
            quiet(g.keys(keys).await)?;
        }
        if g.state.hero.place != place {
            tracing::info!("it dug its way out of a shop");
            return Ok(true);
        }
        // It is off at once, or it takes up again what it laid down.
        let mut laid = 0;
        while super::trek::lay_picks(g).await? {
            laid += 1;
        }
        let to = g
            .state
            .level()
            .and_then(|l| l.way(false))
            .map_or(g.state.hero.at, |w| w.at);
        // He stands before the door, and steps aside at times while the hero is in line with him (`shk.c` `shk_move`).
        const TRIES: usize = 40;
        for _ in 0..TRIES {
            let Some(out) = g.state.brink(to, 1).filter(|_| g.state.in_shop()) else {
                break;
            };
            match walk_until(g, out, "out of a shop", |s| !s.in_shop()).await {
                Err(Halt::Stopped(_)) => g.play(Request::search(1)).await?,
                went => went?,
            }
        }
        let keeper = g.state.around.nearest(Species::SHOPKEEPER, g.state.hero.at);
        tracing::info!(laid, out = !g.state.in_shop(), at = ?g.state.hero.at, ?keeper, brink = ?g.state.brink(to, 1), "it left a shop");
        return Ok(true);
    }
    // Each buys what his shop sells and nothing else: a Caveman laid all his wands and scrolls down for one who trades in potions, and left them there.
    let short = |m: &String| m.contains("have enough gold") || m.contains("have no gold");
    let owes = |s: &State| s.view.messages.iter().any(short);
    let (mut shunned, mut unsold) = (Vec::new(), Vec::new());
    for (l, class, name) in all {
        if shunned.contains(&class) {
            continue;
        }
        if !owes(&g.state) {
            break;
        }
        match g.keys(format!("d{l}")).await {
            Err(Halt::Refused(_)) => continue,
            laid => laid?,
        }
        for _ in 0..3 {
            let asked = g.state.view.prompt.clone().unwrap_or_default();
            let keys = match () {
                _ if asked.is_empty() => break,
                _ if asked.contains("ell") => "y",
                _ => r"\r",
            };
            g.keys(keys).await?;
        }
        if g.state.view.messages.iter().any(|m| m.contains("seems uninterested")) {
            shunned.push(class);
            unsold.push(name);
        }
        pay(g).await?;
    }
    let debt = owes(&g.state);
    g.state.found.debt = debt.then_some(g.state.hero.place);
    tracing::info!(said = ?g.state.view.messages, gold = g.state.gold(), debt, ?unsold, "it settled with a keeper");
    if !unsold.is_empty() {
        let names: Vec<&str> = unsold.iter().map(String::as_str).collect();
        match Box::pin(crate::moves::pick_up(g, &names)).await {
            Err(Halt::Refused(_) | Halt::Stopped(_)) => {}
            took => took?,
        }
    }
    Ok(!debt)
}

async fn pay(g: &mut Game) -> Result<(), Halt> {
    g.keys("p").await?;
    for _ in 0..5 {
        let asked = g.state.view.prompt.clone().unwrap_or_default();
        let keys = match () {
            _ if asked.contains("Pay?") || asked.contains("temized") => "y",
            _ if !g.state.view.menu().is_empty() => r",\r",
            _ if asked.is_empty() => break,
            _ => r"\e",
        };
        g.keys(keys).await?;
    }
    Ok(())
}

/// Pays an angry keeper that stands beside it: for a thousand gold pieces, or half of what he was robbed of, he makes his peace
/// (`shk.c` `dopay`). A Healer with 2,073 of them died to one 22 times. Says whether he took any.
pub async fn appease(g: &mut Game) -> Result<bool, Halt> {
    const LEAST: u32 = 500;
    let (s, gold) = (&g.state, g.state.gold());
    if gold < LEAST || s.view.engulfed || !s.foes_in(1).any(|m| m.is(&[Species::SHOPKEEPER])) {
        return Ok(false);
    }
    pay(g).await?;
    tracing::info!(gold, left = g.state.gold(), said = ?g.state.view.messages, "it paid an angry keeper");
    Ok(g.state.gold() < gold)
}

/// Whether it is armor that hinders whoever wears it. A Valkyrie put boots on that lifted her off the floor of the first level, where no
/// stairs took her down for 8,000 turns.
pub fn hampers(i: &Item) -> bool {
    matches!(
        i.kind,
        Kind::LEVITATION_BOOTS
            | Kind::FUMBLE_BOOTS
            | Kind::GAUNTLETS_OF_FUMBLING
            | Kind::HELM_OF_OPPOSITE_ALIGNMENT
            | Kind::DUNCE_CAP
    )
}

impl State {
    /// Whether no suit is worth its weight: on the way up with the Amulet a xorn bursts it, and it falls off a tengu, which carries less than most weigh.
    /// A Ranger put a chain mail of 300 on there, and left her wands and her food behind for it.
    fn sheds_suits(&self) -> bool {
        self.ruleset.finds_gear && !self.ruleset.own_body && self.pack.relics().amulet
    }

    /// What hinders it that it wears, and can take off.
    pub fn hampered(&self) -> Option<char> {
        let worn = |i: &&Item| i.on() && !i.cursed() && hampers(i);
        self.pack.items.iter().find(worn)?.letter
    }
}

/// Puts on what is better than what it wears. Says whether it did something.
pub async fn dress(g: &mut Game) -> Result<bool, Halt> {
    // Another body than those it chooses wears nothing, and what a Ranger tried on in one counted as unfit from then on.
    let dresses = (g.state.hero.form).map_or(!g.state.hero.polymorphed, Form::dresses);
    // A Ranger in a pocket in the rock carried her shoes and her cloak past what she felt on the other side of it, at AC 10 till she died.
    if g.state.met(6) || g.state.hero.is(Conditions::BLIND) || !dresses || g.state.hero.turn < g.state.found.undressed {
        return Ok(false);
    }
    const SLOTS: [Slot; 6] = [
        Slot::Helm,
        Slot::Gloves,
        Slot::Boots,
        Slot::Suit,
        Slot::Cloak,
        Slot::Shield,
    ];
    let s = &g.state;
    let shield = s
        .pack
        .armor(Slot::Shield)
        .filter(|i| s.two_handed() && !i.cursed())
        .and_then(|i| i.letter);
    let keys = SLOTS.into_iter().find_map(|slot| {
        let sound = |i: &&Item| {
            let left = s.found.unfit.contains(&i.id) && !tried_on(i);
            !i.on() && !i.cursed() && !left && !hampers(i) && !i.name.contains("unpaid")
        };
        let fits = |i: &&Item| i.slot() == Some(slot) && sound(i);
        if s.martial() && matches!(slot, Slot::Suit | Slot::Shield) || s.sheds_suits() && slot == Slot::Suit {
            return None;
        }
        // What keeps magic off counts for more than any points, and so do speed boots.
        let rank = |i: &Item| (i.kind == Kind::SPEED_BOOTS, i.shields_magic(), i.ac());
        let new = s.pack.items.iter().filter(fits).max_by_key(|i| rank(i))?;
        let old = s.pack.armor(slot);
        if old.is_some_and(|o| o.cursed() || rank(o) >= rank(new)) || slot == Slot::Shield && s.two_handed() {
            return None;
        }
        if slot == Slot::Gloves && s.pack.wielded().is_some_and(Item::cursed) {
            return None;
        }
        let cloak = s.pack.armor(Slot::Cloak).filter(|_| slot == Slot::Suit);
        match cloak.or(old) {
            Some(o) if o.cursed() => None,
            Some(o) => Some(format!(r"T{}\e", o.letter?)),
            None => Some(format!(r"W{}\e", new.letter?)),
        }
    });
    let keys = s.hampered().or(shield).map(|l| format!(r"T{l}\e")).or(keys);
    let Some(keys) = keys else {
        return warded(g).await;
    };
    const TRIES: usize = 3;
    // What nobody knows to be free of a curse a copy puts on and takes off again.
    if !g.copy
        && let Some(l) = keys.strip_prefix('W').and_then(|k| k.chars().next())
        && let Some((id, name)) = g.state.pack.letter(l).map(|i| (i.id, i.name.clone()))
        && !["uncursed", "blessed"].iter().any(|w| name.contains(w))
    {
        let (put, ac, floats) = (keys.clone(), g.state.hero.ac, g.state.hero.floats());
        let set = g.copies(1, "a fitting", move |_, c| {
            let put = put.clone();
            Box::pin(async move {
                c.copy = true;
                let on = |c: &Game| c.state.pack.letter(l).is_some_and(Item::on);
                // What comes into view breaks either off, and it goes on from there.
                for _ in 0..TRIES {
                    if !on(c) {
                        c.keys(put.clone()).await?;
                    }
                }
                let better = c.state.hero.ac < ac && (floats || !c.state.hero.floats());
                for _ in 0..TRIES {
                    if on(c) {
                        c.keys(format!(r"T{l}\e")).await?;
                    }
                }
                Ok(better && !on(c))
            })
        });
        let fit = |t: &Tried<bool>| {
            if matches!(t.out, Ok(false)) {
                Verdict::Take
            } else {
                Verdict::Never
            }
        };
        if set.within(Duration::from_secs(2)).best(fit).await.is_some() {
            let known = g.state.pack.letter(l).is_some_and(tried_on);
            tracing::info!(%name, known, "it does not fit");
            // It had that on before, and somebody came as the copy tried.
            if known {
                g.state.found.undressed = g.state.hero.turn + 20;
                return Ok(false);
            }
            g.state.found.unfit.insert(id);
            return Ok(true);
        }
    }
    let turn = g.state.hero.turn;
    g.keys(keys).await?;
    Ok(g.state.hero.turn != turn)
}

impl State {
    /// The speed boots that it carries and has not on.
    pub fn unlaced(&self) -> Option<&Item> {
        let shoe = |i: &Item| i.kind == Kind::SPEED_BOOTS && !i.cursed() && !i.name.contains("unpaid");
        self.pack
            .find(|i| shoe(i) && !self.found.unfit.contains(&i.id))
            .filter(|i| !i.on())
    }
}

/// Puts its speed boots on in the place of others, in any body with hands, where nobody is near. Those that a body threw off [`don`] puts on again beside a
/// foe as well. Says whether a turn went by.
pub async fn lace(g: &mut Game) -> Result<bool, Halt> {
    const TRIES: usize = 3;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    let old = s.pack.armor(Slot::Boots);
    let able = shown && hands && !s.pressed(3) && !s.may_be_swamp() && old.is_none_or(|o| !o.cursed());
    let Some((id, l)) = s.unlaced().filter(|_| able).and_then(|i| Some((i.id, i.letter?))) else {
        return Ok(false);
    };
    let (turn, old) = (s.hero.turn, old.and_then(|o| o.letter));
    let on = |g: &Game, l: char| g.state.pack.letter(l).is_some_and(Item::on);
    if let Some(o) = old {
        g.keys(format!(r"T{o}\e")).await?;
    }
    for _ in 0..TRIES {
        if !on(g, l) && g.state.pack.armor(Slot::Boots).is_none() {
            g.keys(format!(r"W{l}\e")).await?;
        }
    }
    let laced = on(g, l);
    // Its feet are stuck, or it is no shape for them.
    if !laced && g.state.hero.turn == turn {
        g.state.found.unfit.insert(id);
    }
    tracing::info!(copy = g.copy, laced, said = ?g.state.view.messages, text = %g.state.progress().summary, "speed boots");
    Ok(g.state.hero.turn > turn)
}

impl State {
    /// The amulet that it knows to save its life, where it has none on. None on Dlvl 1 and the Planes with the Amulet of Yendor, whose warmth leads to the
    /// portals there and which goes on the same neck ([`feels`](crate::legs::planes::feels)).
    pub fn lifeline(&self) -> Option<&Item> {
        let neck = |i: &Item| i.on() && i.kind.class() == Class::Amulet;
        let feels = self.pack.relics().amulet && (self.in_branch(Branch::Planes) || self.depth() <= 1);
        if feels || self.pack.items.iter().any(neck) {
            return None;
        }
        let known = |i: &Item| i.kind == Kind::AMULET_OF_LIFE_SAVING && !i.cursed() && !i.name.contains("unpaid");
        self.pack.find(|i| known(i) && !self.found.unfit.contains(&i.id))
    }
}

/// Puts that amulet on, in any body that has hands. A Tourist carried one, whose look the game had told him, all the way up from the Sanctum to Medusa,
/// and died there 33 times with it in his pack. Says whether a turn went by.
pub async fn saves(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let able = shown && !s.pressed(1) && s.hero.form.is_none_or(Form::hands);
    let Some((id, l)) = s.lifeline().filter(|_| able).and_then(|i| Some((i.id, i.letter?))) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    g.keys(format!(r"P{l}\e")).await?;
    let on = g.state.pack.letter(l).is_some_and(Item::on);
    if !on {
        g.state.found.unfit.insert(id);
    }
    tracing::info!(copy = g.copy, on, said = ?g.state.view.messages, text = %g.state.progress().summary, "an amulet that saves its life");
    Ok(g.state.hero.turn > turn)
}

/// Whether it is armor that it goes up in, light and never burst by a change of body: what is on its head, hands and feet and its shield stays on a lich, a
/// xorn, a titan and a tengu (`polyself.c` `break_armor`). A cloak falls off the last three whole, and a xorn and a titan may put it on again (`do_wear.c`
/// `canwearobj`). A helmet keeps tentacles off its brain whatever its AC, and gauntlets of power give any body the strength to carry more.
pub fn lasts(i: &Item) -> bool {
    clings(i) && (i.ac() > 0 || i.slot() == Some(Slot::Helm) || mighty(i))
}

/// What is worth more than its points: those gauntlets, the cloak that keeps magic off, and the boots that make every body very fast.
fn mighty(i: &Item) -> bool {
    might(i) > 0
}

/// The points that such a piece is worth beside its own. Of 40 heroes with speed boots 30 came up out of Gehennom, and 15 of 40 without.
fn might(i: &Item) -> i64 {
    match i.kind {
        Kind::SPEED_BOOTS => 10,
        Kind::GAUNTLETS_OF_POWER | Kind::CLOAK_OF_MAGIC_RESISTANCE => 3,
        _ => 0,
    }
}

/// How many such pieces it holds, and what keeps magic off them. Gauntlets of power count for three, as without them it carries far less, and speed boots
/// for ten.
pub fn light(s: &State) -> i64 {
    count(s, |_| true)
}

/// The same of those that it has on.
pub fn light_on(s: &State) -> i64 {
    count(s, Item::on)
}

fn count(s: &State, of: impl Fn(&Item) -> bool) -> i64 {
    let held = s.pack.items.iter().filter(|i| (lasts(i) || i.wards()) && of(i));
    held.map(|i| might(i).max(1)).sum()
}

/// Whether it is of that kind, though rust or fire has made it worth nothing till it is enchanted.
pub fn clings(i: &Item) -> bool {
    const LIGHT: u32 = 50;
    let slot = i.slot();
    let part = [Slot::Helm, Slot::Gloves, Slot::Boots, Slot::Shield, Slot::Cloak]
        .iter()
        .any(|p| slot == Some(*p));
    part && i.kind.class() == Class::Armor && i.weight() <= LIGHT && !hampers(i)
}

/// Whether it had it on before: that tells its enchantment.
fn tried_on(i: &Item) -> bool {
    let mut signs = i.name.char_indices().filter(|(_, c)| matches!(c, '+' | '-'));
    signs.any(|(n, _)| i.name[n + 1..].starts_with(|c: char| c.is_ascii_digit()))
}

impl State {
    /// What it holds for each part of it that is bare in the body it is in, the best for each, but for those that it `left`.
    fn bare_parts(&self, left: &[u32]) -> Vec<char> {
        let h = &self.hero;
        let whole = h.form.map_or(!h.polymorphed, Form::dresses);
        if !whole && !h.form.is_some_and(Form::hands) {
            return Vec::new();
        }
        let parts: &[Slot] = if whole {
            &[
                Slot::Boots,
                Slot::Gloves,
                Slot::Helm,
                Slot::Shield,
                Slot::Suit,
                Slot::Cloak,
            ]
        } else if h.form == Some(Form::Tengu) {
            &[Slot::Boots, Slot::Gloves, Slot::Helm, Slot::Shield]
        } else {
            &[Slot::Boots, Slot::Gloves, Slot::Helm, Slot::Shield, Slot::Cloak]
        };
        let bars = |slot: Slot| match slot {
            Slot::Suit => self.pack.armor(Slot::Cloak).is_some() || self.martial() || self.sheds_suits(),
            Slot::Shield => self.two_handed() || self.martial(),
            Slot::Gloves => self.pack.wielded().is_some_and(Item::cursed),
            // In a body that wears no suit it has one in the pack for later, which goes on under the cloak.
            Slot::Cloak => !whole && self.pack.items.iter().any(|i| self.redresses(i)),
            _ => false,
        };
        let best = |slot: &Slot| {
            let fits = |i: &&Item| {
                // A curse keeps on what is not to come off again, but for the rings under gloves and the bodies that burst a coat.
                let stays = [Slot::Boots, Slot::Helm, Slot::Shield].contains(slot);
                // A fitting that a foe broke off made it unfit for good: rogues carried the helm and the shield that they came to the Valley in
                // through all of Gehennom and up again.
                let known = tried_on(i) || !self.found.unfit.contains(&i.id);
                let sound = !i.on() && (stays || !i.cursed()) && !hampers(i) && known && !left.contains(&i.id);
                i.slot() == Some(*slot) && i.kind.class() == Class::Armor && (i.ac() > 0 || mighty(i)) && sound
            };
            let bare = self.pack.armor(*slot).is_none() && !bars(*slot);
            let new = self
                .pack
                .items
                .iter()
                .filter(fits)
                .max_by_key(|i| (might(i), i.shields_magic(), i.ac()));
            new.filter(|_| bare).and_then(|i| i.letter)
        };
        parts.iter().filter_map(best).collect()
    }
}

impl State {
    /// Whether that is the suit that a hero of its own body has in the pack with the Amulet and puts on again for the climb. A Valkyrie brought her banded
    /// mail out of the Sanctum and laid it down for its weight before she had hands to wear it. One of splint or plate weighs more than it is worth there.
    pub fn redresses(&self, i: &Item) -> bool {
        const MOST: u32 = 350;
        let suit =
            |i: &Item| i.slot() == Some(Slot::Suit) && !i.on() && !i.cursed() && i.ac() > 0 && i.weight() <= MOST;
        let better = |o: &Item| suit(o) && (o.shields_magic(), o.ac(), i.id) > (i.shields_magic(), i.ac(), o.id);
        let bare = self.pack.armor(Slot::Suit).is_none() && !self.martial();
        let climbs = self.ruleset.own_body && self.pack.relics().amulet;
        climbs && bare && suit(i) && !self.pack.items.iter().any(better)
    }

    /// Its suits, which no way up is worth the turns for.
    fn suits(&self) -> Vec<u32> {
        let suits = self.pack.items.iter().filter(|i| i.slot() == Some(Slot::Suit));
        suits.map(|i| i.id).collect()
    }

    /// Whether it has the Amulet and carries light armor for the way up that it has yet to put on: it lifts the Amulet as a worm, with all of that off.
    pub fn unclad(&self) -> bool {
        /// Sets of copies that all died of it, after which it goes up as it is.
        const TRIES: u8 = 3;
        let due = self.pack.relics().amulet && self.in_gehennom() && self.found.clad < TRIES;
        due && !self.pressed(1) && !self.bare_parts(&self.suits()).is_empty()
    }
}

/// Puts on, from the Book on, what it holds for the parts of it that are bare. Somebody is nearly always near then, and each piece takes a turn or
/// some: copies do it first, and it goes on as the one that came out of it best. The first time with the Amulet ([`State::unclad`]) all goes on, whatever
/// HP that costs short of the last quarter. Says whether it did.
pub async fn don(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 32;
    const TRIES: usize = 3;
    const WAIT: i64 = 15;
    /// The same the first time with the Amulet, and what a point is worth then.
    const SOON: i64 = 3;
    const FIRST: i64 = 60;
    /// The HP that a point of armor is worth: at AC -6 four blows in five land down there, and at -20 one in two, and each does ten less.
    const POINT: i64 = 6;
    let mights = |s: &State| -> i64 { s.pack.items.iter().filter(|i| i.on()).map(might).sum() };
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    // A vampire that is hurt gets its HP back first, and all falls off it as it does.
    if g.copy || !shown || s.wanes() || s.hero.turn < s.found.undressed || s.bare_parts(&[]).is_empty() {
        return Ok(false);
    }
    let (ac, hp, form, turn) = (s.hero.ac, s.hero.hp, s.hero.form, s.hero.turn);
    let (relics, was) = (s.pack.relics(), s.hero.floats());
    let first = s.unclad();
    let (point, wait, coats) = match first {
        // No suit goes on under a cloak, and one of its own body has brought its own up for the climb.
        true if s.ruleset.own_body => (FIRST, SOON, Vec::new()),
        true => (FIRST, SOON, s.suits()),
        // Each stretch without its speed boots is a slow one.
        false if s.unlaced().is_some() => (POINT, SOON, Vec::new()),
        false => (POINT, WAIT, Vec::new()),
    };
    let from = s.clone();
    let set = g.copies(COPIES, "its armor", move |i, c| {
        let coats = coats.clone();
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            // Some put on only the first, where the rest would cost a body.
            let mut left = coats;
            for _ in 0..1 + i % 6 {
                let Some(l) = c.state.bare_parts(&left).first().copied() else {
                    break;
                };
                let shield = c.state.pack.letter(l).is_some_and(|i| i.slot() == Some(Slot::Shield));
                if shield
                    && c.state
                        .pack
                        .wielded()
                        .is_some_and(|w| w.kind.two_handed() && !w.cursed())
                {
                    c.keys(r"w-\e").await?;
                }
                for _ in 0..TRIES {
                    if c.state.pack.letter(l).is_none_or(Item::on) {
                        break;
                    }
                    c.keys(format!(r"W{l}\e")).await?;
                }
                if !c.state.pack.letter(l).is_some_and(Item::on) {
                    left.extend(c.state.pack.letter(l).map(|i| i.id));
                }
            }
            Ok(())
        })
    });
    let mut harms = Vec::new();
    let judge = |t: &Tried<()>| {
        let s = &t.state;
        // Only what puts it on learns what it is: a helm of opposite alignment is cursed there and then.
        let bad = s.pack.items.iter().filter(|i| i.on() && hampers(i));
        let bad = bad.filter(|i| from.pack.items.iter().all(|o| o.id != i.id || !o.on()));
        let harmed = harms.len();
        harms.extend(bad.map(|i| i.id));
        if harms.len() > harmed {
            return Verdict::Never;
        }
        let gain = i64::from(ac - s.hero.ac) + mights(s) - mights(&from);
        // A thief or a shock may have had the wand that it teleports by on the Astral Plane, or the one for its bodies.
        let gone = s.robbed_of(&from) / 10;
        let worth = point * gain - i64::from(hp - s.hero.hp) - gone;
        let last = first && s.hero.hp < hp && s.hero.below(25);
        let floats = s.hero.floats() && !was;
        let whole = !t.died() && s.pack.relics() == relics && s.hero.form == form && gain > 0 && !floats && !last;
        // One that comes out hurt so much would take it all off again.
        if whole && worth > 0 && !s.wanes() {
            Verdict::Worth(worth)
        } else {
            Verdict::Never
        }
    };
    let best = set.within(Duration::from_secs(2)).best(judge).await;
    let put = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    g.state.found.unfit.extend(harms);
    if !put || g.state.bare_parts(&[]).is_empty() || g.state.hero.turn == turn {
        g.state.found.undressed = g.state.hero.turn + wait;
    }
    if first {
        g.state.found.clad = match put {
            true if g.state.bare_parts(&g.state.suits()).is_empty() => u8::MAX,
            true => g.state.found.clad,
            false => g.state.found.clad + 1,
        };
    }
    tracing::info!(put, first, from = ac, ac = g.state.hero.ac, had = hp, hp = g.state.hero.hp, turns = g.state.hero.turn - turn, ?form, text = %g.state.progress().summary, "its armor");
    Ok(put)
}

/// Reads the scrolls of enchant armor that it has left, all dressed, as its last step before the Valley. Says nothing of those that no copy was better
/// for.
pub async fn reads_up(g: &mut Game) -> Result<(), Halt> {
    const MOST: usize = 10;
    let mine = |s: &State| s.pack.sum(|i| i.kind == Kind::SCR_ENCHANT_ARMOR && !i.cursed()) > 0;
    if g.copy || !g.state.gears_up() || !mine(&g.state) || g.state.pressed(3) {
        return Ok(());
    }
    clothe(g).await?;
    for _ in 0..MOST {
        g.state.found.unread = 0;
        if !mine(&g.state) || !enchants(g).await? {
            break;
        }
    }
    Ok(())
}

/// Puts on all that it holds as it goes into the Valley, in a body that wears a suit and a cloak: of 63 heroes 16 came there with their cloak in the pack
/// and 5 with what keeps magic off them, and 41 in 100 wore a suit where 62 had one.
pub async fn clothe(g: &mut Game) -> Result<(), Halt> {
    /// The rounds of copies, each of which may put on as many pieces as there are.
    const ROUNDS: usize = 4;
    let dresses = |s: &State| s.hero.form.map_or(!s.hero.polymorphed, Form::dresses);
    let bare = |i: &Item| i.slot().is_some_and(|s| g.state.pack.armor(s).is_none());
    let idle = |i: &Item| !i.on() && !i.cursed() && i.ac() > 0 && !g.state.found.unfit.contains(&i.id) && bare(i);
    if g.copy || !g.state.ruleset.finds_gear || !g.state.pack.items.iter().any(idle) {
        return Ok(());
    }
    if !dresses(&g.state) {
        super::shape::turn(g, Form::Lich).await?;
    }
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if !shown || !dresses(s) {
        return Ok(());
    }
    // A suit goes under the cloak.
    let sound = |i: &Item| !i.cursed() && !i.on() && !s.found.unfit.contains(&i.id) && i.ac() > 0;
    let suit = s.pack.items.iter().any(|i| i.slot() == Some(Slot::Suit) && sound(i));
    let under = suit && s.pack.armor(Slot::Suit).is_none() && !s.martial() && !s.pressed(2);
    let cloak = s.pack.armor(Slot::Cloak).filter(|c| under && !c.cursed());
    if let Some(l) = cloak.and_then(|c| c.letter) {
        g.keys(format!(r"T{l}\e")).await?;
    }
    for _ in 0..ROUNDS {
        g.state.found.undressed = 0;
        if !don(g).await? {
            break;
        }
    }
    let bare = g.state.bare_parts(&[]).len();
    tracing::info!(bare, ac = g.state.hero.ac, form = ?g.state.hero.form, text = %g.state.progress().summary, "dressed for the Valley");
    Ok(())
}

impl State {
    /// The keys that have its Quest's relic keep magic off it, after those that make room, where that takes more than to carry it: the Eyes and the
    /// Eye are worn, and the Sceptre is in hand, which does not begin the conflict that is in it. The Eye makes room for the Amulet of Yendor as what
    /// saves its life does.
    fn wards_by(&self) -> Option<(u32, [String; 2])> {
        let relic = self
            .pack
            .find(|i| i.wards() && !i.cursed() && !i.on() && !i.worn.has(Worn::WIELDED))?;
        let l = relic.letter.filter(|_| !self.found.unfit.contains(&relic.id))?;
        let feels = self.pack.relics().amulet && (self.in_branch(Branch::Planes) || self.depth() <= 1);
        let neck = self.pack.find(|i| i.on() && i.kind.class() == Class::Amulet);
        // In Gehennom the Eye goes before an amulet that saves its life, which is used once, and elsewhere after it.
        let first = |i: &Item| match i.kind {
            Kind::AMULET_OF_LIFE_SAVING => self.in_gehennom(),
            Kind::AMULET_OF_REFLECTION | Kind::AMULET_OF_YENDOR => false,
            _ => true,
        };
        let free = neck.is_none_or(|i| !i.cursed() && first(i));
        let welded = self.pack.wielded().is_some_and(Item::cursed);
        let keys = match relic.kind.class() {
            // One request each: the guard reads what follows an `R` as what comes off, and with nothing else on the game asks for no letter.
            Class::Amulet if !feels && free => [self.pack.amulet_off(), format!(r"P{l}\e")],
            Class::Weapon if !welded && !self.pressed(3) => [String::new(), format!(r"w{l}\e")],
            Class::Tool if relic.name.contains("Eyes of the Overworld") => [String::new(), format!(r"P{l}\e")],
            _ => return None,
        };
        Some((relic.id, keys))
    }
}

/// Puts on what keeps magic off it, from the Castle's wand on, or else the amulet that saves its life ([`saves`]). The spell of the liches and of Orcus
/// wears its armor through: 24 of 76 light pieces that heroes lost past the wand went so, and a Wizard lost most, with the Eye in his pack in 104 saves
/// of 105. Says whether a turn went by.
pub async fn warded(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let able = shown && !s.pressed(1) && s.hero.form.is_none_or(Form::hands);
    let due = able && s.reached.contains(&Goal::Wand) && !s.in_branch(Branch::Quest);
    let Some((id, keys)) = s.wards_by().filter(|_| due) else {
        return saves(g).await;
    };
    let turn = s.hero.turn;
    for keys in keys.into_iter().filter(|k| !k.is_empty()) {
        g.keys(keys).await?;
    }
    let relic = g.state.pack.find(|i| i.id == id);
    let on = relic.is_some_and(|i| i.on() || i.worn.has(Worn::WIELDED));
    if !on {
        g.state.found.unfit.insert(id);
    }
    tracing::info!(copy = g.copy, on, said = ?g.state.view.messages, text = %g.state.progress().summary, "what keeps magic off it");
    Ok(g.state.hero.turn > turn)
}

impl State {
    /// The helmet that it puts on where it has none on, whatever it does for its AC, a greased one first. Every body that it chooses and that has hands
    /// has a head for one.
    pub fn bareheaded(&self) -> Option<&Item> {
        let able = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        let bare = self.pack.armor(Slot::Helm).is_none() && self.reached.contains(&Goal::Wand);
        let fits = |i: &&Item| {
            let sound = !i.cursed() && !hampers(i) && !i.name.contains("unpaid");
            i.slot() == Some(Slot::Helm) && sound && !self.found.hats.contains(&i.id)
        };
        let all = self.pack.items.iter().filter(|_| able && bare);
        all.filter(fits).max_by_key(|i| (i.greased, i.ac()))
    }
}

/// Puts on a helmet, which turns seven in eight of a mind flayer's tentacles and mostly all of them while it is greased (`uhitm.c` `mhitm_ad_drin`). A
/// brain that is eaten ends it in any body, whatever its HP: of 35 lives that ended so 14 had one in the pack. [`dress`] put none on that rust
/// had made worth nothing. A copy tells what one of a kind that it does not know does. Says whether it did.
pub async fn hat(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed && !s.in_shop();
    let able = shown && !g.copy && !s.pressed(2);
    let Some((id, l, new)) =
        (s.bareheaded().filter(|_| able)).and_then(|i| Some((i.id, i.letter?, i.kind.is_unknown())))
    else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    let keys = format!(r"W{l}\e");
    if new {
        let mut harms = false;
        let judge = |t: &Tried<()>| {
            let mine = t.state.pack.items.iter().find(|i| i.id == id);
            harms |= mine.is_none_or(|i| hampers(i) || i.cursed());
            match mine {
                Some(i) if !t.died() && i.on() && !hampers(i) => Verdict::Take,
                _ => Verdict::Never,
            }
        };
        let set = g.copies(1, "a helmet", move |_, c| {
            let keys = keys.clone();
            Box::pin(async move {
                c.copy = true;
                c.keys(keys).await
            })
        });
        let best = set.within(Duration::from_secs(2)).best(judge).await;
        if harms {
            g.state.found.hats.insert(id);
        }
        let Some(best) = best else { return Ok(false) };
        g.replay(best.log).await?;
    } else {
        g.keys(keys).await?;
    }
    let on = g.state.pack.armor(Slot::Helm).is_some();
    if !on && g.state.hero.turn > turn && !g.state.pressed(2) {
        g.state.found.hats.insert(id);
    }
    tracing::info!(on, new, form = ?g.state.hero.form, said = ?g.state.view.messages, text = %g.state.progress().summary, "a helmet");
    Ok(g.state.hero.turn > turn)
}

/// Steps on a trap that changes the hero into another, with nothing on that the new body could burst, and dresses again. It is tried
/// in copies first, and says whether one came out well.
pub async fn undressed(g: &mut Game, trap: Square) -> Result<bool, Halt> {
    if g.state.pressed(4) || g.state.hero.polymorphed || g.state.hero.below(60) {
        return Ok(false);
    }
    let from = g.state.clone();
    let set = g.copies(48, "a change", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            // What lies over another comes off first.
            const ORDER: [Slot; 6] = [
                Slot::Cloak,
                Slot::Suit,
                Slot::Shield,
                Slot::Helm,
                Slot::Gloves,
                Slot::Boots,
            ];
            for slot in ORDER {
                let Some(l) = c.state.pack.armor(slot).filter(|a| !a.cursed()).and_then(|a| a.letter) else {
                    continue;
                };
                c.keys(format!(r"T{l}\e")).await?;
                if c.state.pressed(3) {
                    return Ok(());
                }
            }
            walk(c, trap, "a trap that changes it").await?;
            let turn = c.state.hero.turn;
            while c.state.hero.polymorphed && c.state.hero.turn < turn + 400 {
                super::flee::stand(c).await?;
                c.play(Request::Rest {
                    count: 20,
                    near: Some(2),
                })
                .await?;
            }
            for _ in 0..8 {
                if !dress(c).await? {
                    break;
                }
            }
            Ok(())
        })
    });
    let worth = move |s: &State| 4 * s.grown().min(1400) + 110 * i64::from(10 - s.hero.ac) + 2 * i64::from(s.hero.hp);
    let before = worth(&from);
    let judge = |t: &Tried<()>| match worth(&t.state) - before {
        gain if t.out.is_ok() && !t.state.hero.polymorphed && gain > 0 => Verdict::Worth(gain),
        _ => Verdict::Never,
    };
    let Some(best) = set.within(Duration::from_secs(10)).best(judge).await else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    tracing::info!(copy = best.index, text = %g.state.progress().summary, "a change with its armor off");
    Ok(true)
}

/// Reads or drinks a thing it does not know, the `nth` of them, to see what it does, or what may get it out of a fight it is
/// losing. For copies alone.
pub async fn try_out(c: &mut Game, nth: usize) -> Result<bool, Halt> {
    let s = &c.state;
    let losing = s.pressed(4) && s.hero.below(50);
    if s.pressed(4) && !losing || s.in_shop() || s.hero.polymorphed {
        return Ok(false);
    }
    let blind = s.hero.is(Conditions::BLIND);
    // That is its way up to the Bell, and no way out of a fight.
    let jump = s.jumper().filter(|_| s.strands() || s.in_gehennom());
    // Nor are those that it made for its leaps: a Rogue gave five charges for them in the Valley, and read all three in the next fight.
    let leaps = s.in_gehennom() && !s.invoked();
    // A shop is one for it once it has seen the keeper, and what it drinks before that is on his bill all the same.
    let fits = |i: &&Item| {
        let class = i.kind.class();
        let mine = !i.name.contains("unpaid");
        let new = i.kind.is_unknown() || losing && !leaps && i.kind == Kind::SCR_TELEPORTATION && i.letter != jump;
        mine && new && (class == Class::Potion || class == Class::Scroll && !blind)
    };
    let all: Vec<&Item> = s.pack.items.iter().filter(fits).collect();
    let Some((l, class)) = all
        .get(nth % all.len().max(1))
        .and_then(|i| Some((i.letter?, i.kind.class())))
    else {
        return Ok(false);
    };
    if class == Class::Scroll {
        c.keys(format!("r{l}")).await?;
    } else {
        crate::moves::drink_letter(c, l).await?;
    }
    Ok(true)
}

fn heals(k: Kind) -> bool {
    [Kind::POT_HEALING, Kind::POT_EXTRA_HEALING, Kind::POT_FULL_HEALING].contains(&k)
}

/// Takes what it holds for what its copies found such things to be.
fn names(g: &mut Game) {
    g.hear();
    let looks = g.state.dungeon.looks.clone();
    g.state.pack.learn(|i| {
        if i.kind.is_unknown()
            && let Some(kind) = looks.get(&i.known_by())
        {
            i.kind = *kind;
        }
    });
}

/// Has copies zap each wand it does not know, once, at themselves and at the floor: the game names most kinds then, and no charge of its
/// own goes on that. Of 75 heroes that never came to level 14, 73 held such wands, and all 33 that did had one of polymorph.
pub async fn names_wands(g: &mut Game) -> Result<(), Halt> {
    const EACH: usize = 4;
    const MOST: usize = 32;
    let s = &g.state;
    let new = |i: &&Item| {
        let told = !i.kind.is_unknown() || i.spe == 0 || i.name.contains("unpaid");
        i.kind.class() == Class::Wand && !told && !s.found.tried.contains(&i.id)
    };
    let all: Vec<(u32, char)> = (s.pack.items.iter().filter(new))
        .filter_map(|i| Some((i.id, i.letter?)))
        .collect();
    let ill = s.hero.is(Conditions::BLIND) || s.hero.is(Conditions::ASTRAY) || s.hero.polymorphed;
    let shut = s.view.engulfed || s.view.prompt.is_some();
    if g.copy || all.is_empty() || ill || shut || s.pressed(2) || s.hero.below(50) {
        return Ok(());
    }
    let each = all.clone();
    let set = g.copies((EACH * all.len()).min(MOST), "what a wand is", move |i, c| {
        let (l, way) = (each[i % each.len()].1, if i / each.len() % 4 == 1 { '>' } else { '.' });
        Box::pin(async move {
            c.copy = true;
            c.keys(format!("z{l}")).await?;
            let asked = c.state.view.prompt.as_deref();
            if asked.is_some_and(|p| p.contains("direction")) {
                c.keys(way.to_string()).await?;
            }
            Ok(())
        })
    });
    // Each tells what it saw, whatever it came to.
    let _ = set
        .within(Duration::from_secs(3))
        .best(|_: &Tried<()>| Verdict::Never)
        .await;
    names(g);
    g.state.found.tried.extend(all.iter().map(|w| w.0));
    let told = |w: &(u32, char)| g.state.pack.letter(w.1).map(|i| i.kind);
    tracing::info!(kinds = ?all.iter().filter_map(told).collect::<Vec<_>>(), text = %g.state.progress().summary, "what its wands are");
    Ok(())
}

/// Reads a scroll of enchant armor that it knows, wherever it stands. The game picks the piece, and one past +3 may go up in smoke instead
/// (`read.c`), so copies read first and the hero goes on as the one whose armor came out best. Such a scroll was tried once among what it did
/// not know, by four copies with the same dice, and not at all from Dlvl 20 on. With the Castle's wand it reads for its light armor alone, two
/// points or more a scroll: a worm or a xorn bursts the rest long before the way up. Short of bodies it keeps them as paper ([`State::spares_sheet`]). Says
/// whether it read.
pub async fn enchants(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 32;
    /// Turns that it keeps one for, once no copy was better for it.
    const LATER: i64 = 500;
    /// The same before the Valley.
    const SOON: i64 = 30;
    /// The scrolls beside it that one keeps which made it of such: with ten it goes on to the Castle.
    const MORE: u32 = 10;
    let s = &g.state;
    let mine = |i: &Item| i.kind == Kind::SCR_ENCHANT_ARMOR && !i.cursed() && !i.name.contains("unpaid");
    let Some((id, l)) = s.pack.find(mine).and_then(|i| Some((i.id, i.letter?))) else {
        return Ok(false);
    };
    let had: Vec<(u32, i32)> = s
        .pack
        .items
        .iter()
        .filter(|i| i.on() && i.slot().is_some())
        .map(|i| (i.id, i.ac()))
        .collect();
    // What it goes up in stays on a xorn, which reads as well as anybody.
    let fits = if s.gears_up() { Form::hands } else { Form::dresses };
    let dresses = (s.hero.form).map_or(!s.hero.polymorphed, fits);
    let ill = s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0)) || !dresses;
    let shut = s.view.prompt.is_some() || s.view.status.is_none() || s.view.engulfed || s.in_shop();
    let armed = s.reached.contains(&Goal::Wand);
    // Before the Valley a point is worth a sheet too.
    let least = if s.gears_up() { 0 } else { 1 };
    let poor = match armed {
        true => !s.spares_sheet(),
        false => s.found.plated > 0 && s.papers() <= MORE,
    };
    if g.copy || had.is_empty() || ill || shut || poor || s.pressed(3) || s.hero.turn < s.found.unread {
        return Ok(false);
    }
    let (ac, turn) = (s.hero.ac, s.hero.turn);
    let set = g.copies(COPIES, "a scroll for its armor", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            c.keys(format!("r{l}")).await
        })
    });
    let mut black = false;
    let judge = |t: &Tried<()>| {
        let s = &t.state;
        black |= s.view.messages.iter().any(|m| m.contains(" black for a "));
        let rose = |i: &&Item| i.on() && had.iter().any(|(id, ac)| *id == i.id && *ac < i.ac());
        let gain = i64::from(ac - s.hero.ac);
        // Of two that do as much, the one on a piece that stays on through its changes.
        match s.pack.items.iter().find(rose).map(lasts) {
            Some(stays) if t.out.is_ok() && !t.died() && gain > 0 && (!armed || stays && gain > least) => {
                Verdict::Worth(2 * gain + i64::from(stays))
            }
            _ => Verdict::Never,
        }
    };
    let best = set.within(Duration::from_secs(3)).best(judge).await;
    let read = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    } else if black {
        // One found in eight is cursed (`mkobj.c`), and takes away what others give. Nobody told the hero.
        g.state.pack.learn(|i| {
            if i.id == id {
                i.bless = Bless::Cursed;
            }
        });
    } else {
        g.state.found.unread = turn + if g.state.gears_up() { SOON } else { LATER };
    }
    let worn: Vec<&str> = (g.state.pack.items.iter())
        .filter(|i| i.on() && i.slot().is_some())
        .map(|i| i.name.as_str())
        .collect();
    tracing::info!(read, black, before = ac, ac = g.state.hero.ac, worn = %worn.join("; "), paper = g.state.papers(), text = %g.state.progress().summary, "a scroll for its armor");
    Ok(read)
}

/// What does it good at once, and is no use to it in its pack. Scrolls of enchant armor that it knows are read by [`enchants`].
const HELPS: [Kind; 2] = [Kind::SCR_ENCHANT_WEAPON, Kind::POT_GAIN_LEVEL];

/// Tries each thing it does not know the use of in copies, once, and goes on as the best of them where one came out better for it.
/// Says whether it did.
pub async fn tries(g: &mut Game) -> Result<bool, Halt> {
    const EACH: usize = 4;
    const MOST: usize = 24;
    let s = &g.state;
    let new = |i: &&Item| {
        let (class, mine) = (i.kind.class(), !i.name.contains("unpaid"));
        let rings = s
            .pack
            .items
            .iter()
            .filter(|i| i.on() && i.kind.class() == class)
            .count();
        let fits = match class {
            Class::Potion | Class::Scroll => i.kind.is_unknown() || HELPS.contains(&i.kind),
            Class::Ring => rings < 2 && !i.on(),
            Class::Amulet => rings < 1,
            _ => false,
        };
        fits && mine && !s.found.tried.contains(&i.id)
    };
    let all: Vec<(u32, char, Class)> = (s.pack.items.iter().filter(new))
        .filter_map(|i| Some((i.id, i.letter?, i.kind.class())))
        .collect();
    let ill = s.hero.is(Conditions::BLIND) || s.hero.is(Conditions::ASTRAY) || s.hero.polymorphed;
    if all.is_empty() || ill || s.pressed(6) || s.in_shop() || s.hero.below(70) {
        return Ok(false);
    }
    let from = s.clone();
    let count = (EACH * all.len()).min(MOST);
    let (each, n) = (all.clone(), all.len());
    let set = g.copies(count, "what it does not know", move |i, c| {
        let (_, l, class) = each[i % each.len()];
        Box::pin(async move {
            c.copy = true;
            // Those that try the same have dice of their own.
            super::live::shifted(c, i / n).await?;
            match class {
                Class::Scroll => c.keys(format!("r{l}")).await?,
                Class::Potion => crate::moves::drink_letter(c, l).await?,
                _ => {
                    c.keys(format!("P{l}")).await?;
                    if c.state
                        .view
                        .prompt
                        .as_deref()
                        .is_some_and(|p| p.contains("ight or left"))
                    {
                        c.keys("r").await?;
                    }
                }
            }
            crate::moves::steady(c).await?;
            // What it did to the hero shows in a while.
            c.play(Request::Rest {
                count: 20,
                near: Some(3),
            })
            .await
        })
    });
    let stands = |s: &State| s.value(&from) + 10 * i64::from(s.hero.hp_max);
    let before = stands(&from) + 10;
    let judge = |t: &Tried<()>| match (&t.out, stands(&t.state)) {
        (Ok(()), worth) if worth > before && !t.state.hero.is(Conditions::BLIND) => Verdict::Worth(worth),
        _ => Verdict::Never,
    };
    let best = set.within(Duration::from_secs(3)).best(judge).await;
    let better = best.is_some();
    if let Some(best) = best {
        let used = all[best.index % all.len()].0;
        g.replay(best.log).await?;
        g.state.found.tried.remove(&used);
    } else {
        g.state.found.tried.extend(all.iter().map(|i| i.0));
        names(g);
    }
    tracing::info!(things = all.len(), better, text = %g.state.progress().summary, "it tried what it does not know");
    Ok(better)
}

/// Opens the nearest box it can come to: copies force the lock, kick at it and tip it out, and the hero goes on as one that got the most
/// out of it whole. Says whether there was one.
pub async fn unpack(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 8;
    let Some(at) = g.state.nearest(|k| matches!(k, Kind::CHEST | Kind::LARGE_BOX)) else {
        return Ok(false);
    };
    match walk(g, at, "a box").await {
        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
            g.state.found.left.insert(at.cell() as u16);
            return Ok(true);
        }
        went => went?,
    }
    if g.state.hero.at != at {
        return Ok(true);
    }
    g.state.found.left.insert(at.cell() as u16);
    let had = g.state.pack.sum(|i| i.kind != Kind::GOLD_PIECE);
    let set = g.copies(COPIES, "a box", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            tip(c, at).await
        })
    });
    let judge = |t: &Tried<()>| match t.state.pack.sum(|i| i.kind != Kind::GOLD_PIECE) {
        now if t.out.is_ok() && now > had => Verdict::Worth(20 * i64::from(now) + i64::from(t.state.hero.hp)),
        _ => Verdict::Never,
    };
    let best = set.within(Duration::from_secs(3)).best(judge).await;
    let got = best
        .as_ref()
        .map(|b| b.state.pack.sum(|i| i.kind != Kind::GOLD_PIECE) - had);
    tracing::info!(got, text = %g.state.progress().summary, "a box");
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    Ok(true)
}

/// Gets out what is in the box underfoot, and takes it up.
async fn tip(c: &mut Game, at: Square) -> Result<(), Halt> {
    const TRIES: usize = 12;
    let aside = c
        .state
        .hero
        .at
        .around()
        .find(|(_, q)| c.state.bare(*q) && c.state.monster_at(*q).is_none());
    for _ in 0..TRIES {
        if c.state.pressed(2) {
            return Err(Stop::Fight.into());
        }
        c.keys(r"#tip\r").await?;
        for _ in 0..8 {
            let asked = c.state.view.prompt.clone().unwrap_or_default();
            let menu: Vec<(char, String)> = (c.state.view.menu().into_iter())
                .map(|(k, n)| (k, n.to_owned()))
                .collect();
            let out = menu.iter().find(|(_, n)| n.contains("on the floor"));
            let keys = match out {
                _ if let Some(keys) = super::castle::tips_over(&menu) => keys,
                Some((k, _)) => k.to_string(),
                None if asked.contains("tip it") => "y".to_owned(),
                None if asked.is_empty() && menu.is_empty() => break,
                None => r"\e".to_owned(),
            };
            c.keys(keys).await?;
        }
        let locked = c.state.view.messages.iter().any(|m| m.contains("locked"));
        if !locked {
            return pick_up(c).await;
        }
        let armed = c
            .state
            .pack
            .wielded()
            .is_some_and(|i| i.kind.class() == Class::Weapon || i.kind.digs());
        match aside {
            // With nothing in its hands to pry with it kicks.
            Some((dir, beside)) if !armed => {
                let Some(back) = beside.toward(at).map(|d| d.key()) else {
                    return Ok(());
                };
                c.keys(dir.key()).await?;
                for _ in 0..4 {
                    c.keys(format!(r"\x04{back}")).await?;
                }
                walk(c, at, "a box").await?;
            }
            _ => {
                c.keys(r"#force\r").await?;
                for _ in 0..3 {
                    let asked = c.state.view.prompt.clone().unwrap_or_default();
                    if asked.is_empty() {
                        break;
                    }
                    c.keys(if asked.contains("force its lock") { "y" } else { r"\e" })
                        .await?;
                }
            }
        }
    }
    Ok(())
}

impl State {
    /// Whether its pack has few letters left. One has 52, and a hero stood on the wand of wishing for a quarter of an hour with all of
    /// them taken.
    pub fn crowded(&self) -> bool {
        const MOST: usize = 47;
        self.letters() > MOST
    }

    fn letters(&self) -> usize {
        let lettered = |i: &&Item| i.letter.is_some_and(char::is_alphabetic);
        self.pack.items.iter().filter(lettered).count()
    }

    /// Whether it takes up only what it needs most, so that it does not take up again what it dropped to make room.
    fn choosy(&self) -> bool {
        const FEW: usize = 42;
        self.letters() > FEW
    }

    /// How well it would do without a thing, 0 for one that it had better keep.
    fn junk(&self, i: &Item) -> i64 {
        let held = i.on() || i.worn.has(Worn::WIELDED) || kept(self, i) || i.smoky() || i.artifact.is_some();
        let mine = self.granter().is_some_and(|w| w.id == i.id) || self.weapon().is_some_and(|w| w.id == i.id);
        if held
            || mine
            || self.saves_blink() && i.blinks()
            || self.shoots(i.kind)
            || self.tool(i)
            || plays(i)
            || i.candle()
            || self.lifts_hand(i)
            || self.redresses(i)
        {
            return 0;
        }
        const IDLE: [&str; 8] = [
            "light",
            "nothing",
            "enlightenment",
            "probing",
            "make invisible",
            "undead turning",
            "speed monster",
            "secret door detection",
        ];
        let twin = self
            .pack
            .items
            .iter()
            .any(|o| o.id < i.id && o.kind == i.kind && o.look == i.look);
        let climbs = self.pack.relics().amulet;
        match i.kind.class() {
            // With its eyes covered it gets by Medusa on the way up. Heroes with a full pack threw that out first, and were stone 122 times.
            Class::Tool if matches!(i.kind, Kind::BLINDFOLD | Kind::TOWEL) && !i.cursed() && self.passes_medusa() => 0,
            // What it crosses her sea by, moves by and is whole again by.
            Class::Ring
                if (climbs || self.ruleset.own_body)
                    && matches!(i.kind, Kind::RIN_LEVITATION | Kind::RIN_FREE_ACTION)
                    && !twin =>
            {
                0
            }
            Class::Scroll
                if climbs && matches!(i.kind, Kind::SCR_REMOVE_CURSE | Kind::SCR_TELEPORTATION) && !i.cursed() =>
            {
                0
            }
            Class::Potion if heals(i.kind) => 0,
            Class::Gem | Class::Other => 9,
            Class::Weapon | Class::Armor | Class::Spellbook => 8,
            Class::Tool if self.wants_kind(i.kind) == 0 && i.contents.is_empty() => 8,
            // Asleep, the priests of the Sanctum let it by, and a scroll charges the wand.
            Class::Wand if matches!(i.kind, Kind::WAN_DIGGING | Kind::WAN_SLEEP) => 0,
            // Empty too, as the Castle's scrolls charge it.
            Class::Wand if i.kind == Kind::WAN_POLYMORPH => 0,
            // Its speed is for the run through the Castle, and for the way up with the Amulet.
            Class::Wand if self.hastens_by(i) => 0,
            // One zap at a pile of the others makes new ones of them.
            Class::Wand if i.spe <= 0 || IDLE.iter().any(|w| i.name.contains(w)) => 3,
            // A magic marker writes on them.
            Class::Scroll if i.kind == Kind::SCR_BLANK_PAPER && self.blanks() <= 6 => 0,
            // Each gives it some six bodies: a hero with 47 other things threw three of them away at once.
            Class::Scroll if i.kind == Kind::SCR_CHARGING => 0,
            // A zap makes charges and leaps of any paper, and of a ring the one that chooses a body. Of 20 scrolls that a hero came by before the
            // Castle's wand he threw two or three away for their letters.
            Class::Scroll | Class::Ring => 1,
            Class::Potion if self.found.tried.contains(&i.id) => 6,
            Class::Amulet => 5,
            Class::Potion if i.kind.is_unknown() => 4,
            Class::Food if i.kind.info().weight <= 5 => 3,
            _ if twin => 2,
            _ => 0,
        }
    }
}

impl State {
    /// Whether Medusa may still be on its way up: she lives, and it is not above her level with the Amulet.
    fn passes_medusa(&self) -> bool {
        let level = self.dungeon.special("medusa").map_or(21, |p| p.level);
        let behind = self.pack.relics().amulet && self.in_branch(Branch::Doom) && self.hero.place.level < level;
        self.ruleset.finds_gear && self.killed(Species::MEDUSA).is_none() && !behind
    }
}

/// Drops what it can best do without, where its pack has few letters left. Says whether it did.
pub async fn thin(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    if !s.crowded() || s.pressed(1) || s.in_shop() || s.hero.polymorphed || s.view.prompt.is_some() {
        return Ok(false);
    }
    let junk = s
        .pack
        .items
        .iter()
        .filter(|i| i.letter.is_some() && s.junk(i) > 0 && !s.laid_by(i) && s.parts(i) == i.count);
    // Each stack of scrolls has one letter, whatever its size.
    let small = |i: &Item| match i.kind.class() {
        Class::Scroll => -i64::from(i.count),
        _ => -1,
    };
    let Some(i) = junk.max_by_key(|i| (s.junk(i), small(i), i.weight())) else {
        return Ok(false);
    };
    let Some(l) = i.letter else { return Ok(false) };
    tracing::info!(name = %i.name, "it makes room in its pack");
    let turn = s.hero.turn;
    let at = s.hero.at.cell() as u16;
    g.keys(if i.count > 1 {
        format!(r"d{}{l}\e", i.count)
    } else {
        format!(r"d{l}\e")
    })
    .await?;
    g.state.found.dropped.insert(at);
    Ok(g.state.hero.turn > turn)
}

/// Drops the heaviest thing that is of no use to it, whatever its load. Says whether it did.
pub async fn ease(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let idle = |i: &&Item| s.junk(i) > 0 && !s.laid_by(i) && s.parts(i) == i.count;
    let heavy = s.pack.items.iter().filter(idle).max_by_key(|i| i.weight());
    let Some((l, n)) = heavy.and_then(|i| Some((i.letter?, i.count))) else {
        return Ok(false);
    };
    let (had, at) = (s.pack.weight(), s.hero.at.cell() as u16);
    let count = if n > 1 { n.to_string() } else { String::new() };
    match g.keys(format!(r"d{count}{l}\e")).await {
        Err(Halt::Refused(_)) => return Ok(false),
        went => went?,
    }
    g.state.found.dropped.insert(at);
    Ok(g.state.pack.weight() < had)
}

impl State {
    /// Whether it took a piece of armor off to be a xorn, and wants it back. A Healer dropped its splint mail where no zap had come of it.
    fn laid_by(&self, i: &Item) -> bool {
        let bare = |slot| self.pack.armor(slot).is_none();
        // A light piece goes on again whoever it is, and so does what keeps magic off, which comes off for a suit under it.
        let own = lasts(i) || i.shields_magic();
        (self.hero.form.is_some() || self.chooses() || own) && i.slot().is_some_and(bare)
    }
}

impl State {
    /// Whether its own things lie on a square of this level, where it laid them down.
    fn cached(&self, cell: u16) -> bool {
        let here = |c: &Spot| c.place == self.hero.place && c.at.cell() as u16 == cell;
        self.found.cache.as_ref().is_some_and(here)
    }

    /// The heaviest thing it carries that the Castle does not ask for. All that is made into something better or fills a list later stays with it:
    /// its scrolls, wands and rings, its one tool to dig with, water, and what heals it.
    fn ballast(&self) -> Option<&Item> {
        const LEAST: u32 = 5;
        let digs = self.pack.items.iter().filter(|i| i.kind.digs() && !i.cursed()).count();
        let meals = self.larder();
        let own = self.weapon().map(|w| w.id);
        let idle = |i: &&Item| {
            let free = !i.on() && !i.worn.has(Worn::WIELDED) && !i.cursed() && !i.name.contains("unpaid");
            let mine = own == Some(i.id) || self.shoots(i.kind) || i.smoky() || i.artifact.is_some() || kept(self, i);
            let mine = mine || self.redresses(i);
            let spare = match i.kind.class() {
                _ if i.kind.digs() => digs > 1,
                _ if self.tool(i) => false,
                Class::Weapon | Class::Armor | Class::Gem | Class::Spellbook | Class::Other | Class::Coin => true,
                Class::Potion => !heals(i.kind) && i.kind != Kind::POT_WATER,
                // An unknown one may save its life.
                Class::Amulet => i.kind.is_unknown(),
                Class::Food => meals >= i.count + MEALS && self.parts(i) == i.count,
                _ => false,
            };
            free && !mine && spare && !self.laid_by(i) && i.letter.is_some() && i.weight() >= LEAST
        };
        let idle = self.pack.items.iter().filter(idle);
        idle.max_by_key(|i| (i.kind.class() != Class::Amulet, i.weight()))
    }
}

/// Lays down on `at` what weighs on it, where it goes the quicker for it: under a burden it takes three steps in the time of four. A copy tells
/// first whether it does. Says whether it did.
pub async fn lay_down(g: &mut Game, at: Square) -> Result<bool, Halt> {
    let s = &g.state;
    let (load, weight, place) = (s.hero.load, s.pack.weight(), s.hero.place);
    let free = !s.hero.polymorphed && s.hero.form.is_none() && !s.view.engulfed && s.view.prompt.is_none();
    let due = load > Load::Free && s.found.leaden != weight && s.found.cache.is_none() && s.ballast().is_some();
    if g.copy || !free || !due {
        return Ok(false);
    }
    let set = g.copies(1, "a load laid down", move |_, c| {
        Box::pin(async move {
            c.copy = true;
            walk(c, at, "a place for what it carries").await?;
            while c.state.hero.load > Load::Free && !c.state.met(2) {
                let had = c.state.pack.weight();
                let Some((l, n)) = c.state.ballast().and_then(|i| Some((i.letter?, i.count))) else {
                    break;
                };
                c.keys(format!(r"d{n}{l}\e")).await?;
                if c.state.pack.weight() >= had {
                    break;
                }
            }
            Ok(())
        })
    });
    let lighter = |t: &Tried<()>| {
        let quicker = t.state.hero.load < load && t.state.hero.at == at && t.state.on_level(place);
        if t.out.is_ok() && !t.died() && quicker {
            Verdict::Take
        } else {
            let (to, load, at) = (t.state.pack.weight(), t.state.hero.load, t.state.hero.at);
            tracing::info!(from = weight, to, ?load, ?at, out = ?t.out.as_ref().map_err(ToString::to_string), "no load to lay down");
            Verdict::Never
        }
    };
    let Some(best) = set.within(Duration::from_secs(3)).best(lighter).await else {
        g.state.found.leaden = weight;
        return Ok(false);
    };
    g.replay(best.log).await?;
    if g.state.pack.weight() < weight {
        g.state.found.cache = Some(Spot { place, at });
    }
    tracing::info!(from = weight, to = g.state.pack.weight(), load = ?g.state.hero.load, "it lays its load down");
    Ok(true)
}

/// Takes up again what it laid down before the Castle, once it has the wand. Says whether it did something about it.
pub async fn take_back(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let Some(cache) = s.found.cache.filter(|c| c.place == s.hero.place) else {
        return Ok(false);
    };
    let free =
        !s.hero.polymorphed && s.hero.form.is_none_or(Form::hands) && !s.view.engulfed && s.view.prompt.is_none();
    // It does not cross the Castle's rooms once more for this.
    let calm = !s.within_castle() && !s.met(3) && !s.hero.below(40);
    if g.copy || !free || !calm || !s.reached.contains(&Goal::Wand) {
        return Ok(false);
    }
    if s.hero.at != cache.at {
        return match walk(g, cache.at, "what it laid down").await {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
                tracing::info!(at = ?g.state.hero.at, text = %g.state.progress().summary, "no way back to what it laid down");
                g.state.found.cache = None;
                Ok(true)
            }
            went => went.map(|()| true),
        };
    }
    let weight = s.pack.weight();
    g.state.found.cache = None;
    g.keys(",").await?;
    let whole = |n: &str| {
        !["corpse", "statue", "boulder", "chest", "large box", "iron ball"]
            .iter()
            .any(|w| n.contains(w))
    };
    let menu = g.state.view.menu();
    let keys: String = menu.iter().filter(|(_, n)| whole(n)).map(|(k, _)| *k).collect();
    if !menu.is_empty() {
        g.keys(format!(r"{keys}\r")).await?;
    }
    // It asks about each that makes the load worse. A burden it had before, and no more than that.
    for _ in 0..12 {
        let Some(asked) = g.state.view.prompt.clone() else {
            break;
        };
        g.keys(if asked.contains("a little trouble") { "y" } else { "n" })
            .await?;
    }
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    tracing::info!(from = weight, to = g.state.pack.weight(), load = ?g.state.hero.load, "it takes its load up again");
    Ok(true)
}

/// Lays down heavy armor, for a hero in its own body whom the load slows by half: nobody kicks, fights well or climbs a ladder so. A Tourist kicked at a
/// locked door of the Valley 22 times in splint mail, and a Rogue came up Vlad's stairs in none of 143 tries, with a lich's strength in plate mail and a
/// large shield. A dragon's mail weighs 40. Says whether it did something.
pub fn unmail(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(unloads(g))
}

impl State {
    /// The piece that goes for that, the heaviest first.
    pub fn weighs_down(&self) -> Option<&Item> {
        const HEAVY: u32 = 80;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let own = self.stays() && self.hero.form.is_none_or(Form::dresses) && !self.hero.polymorphed;
        let slowed = self.hero.load > Load::Burdened && self.reached.contains(&Goal::Wand) && !self.in_shop();
        let cloaked = self.pack.armor(Slot::Cloak).is_some_and(Item::cursed);
        let bound = self.pack.wielded().is_some_and(|w| w.cursed() && w.kind.two_handed());
        let goes = |i: &&Item| match i.slot() {
            Some(Slot::Suit) => !cloaked,
            Some(Slot::Shield) => !bound,
            _ => false,
        };
        let worn = self
            .pack
            .items
            .iter()
            .filter(|i| i.on() && !i.cursed() && i.weight() >= HEAVY);
        let piece = worn.filter(goes).max_by_key(|i| i.weight())?;
        // A suit takes five turns.
        let near = if piece.slot() == Some(Slot::Suit) { 3 } else { 1 };
        (shown && own && slowed && !self.pressed(near)).then_some(piece)
    }
}

async fn unloads(g: &mut Game) -> Result<bool, Halt> {
    let piece = g.state.weighs_down().map(|i| (i.id, i.letter, i.slot()));
    let Some((id, Some(l), slot)) = piece.filter(|_| !g.copy) else {
        return Ok(false);
    };
    let turn = g.state.hero.turn;
    let cloak = g.state.pack.armor(Slot::Cloak).filter(|_| slot == Some(Slot::Suit));
    if let Some(cloak) = cloak.and_then(|i| i.letter) {
        g.keys(format!(r"T{cloak}\e")).await?;
    }
    g.keys(format!(r"T{l}\e")).await?;
    if g.state.pack.letter(l).is_some_and(|i| i.id == id && !i.on()) {
        g.keys(format!(r"d{l}\e")).await?;
        // It takes that up no more. The cloak goes on again as any piece that it holds.
        g.state.found.unfit.insert(id);
    }
    tracing::info!(?slot, load = ?g.state.hero.load, ac = g.state.hero.ac, weight = g.state.pack.weight(), text = %g.state.progress().summary, "laid heavy armor down");
    Ok(g.state.hero.turn > turn)
}

/// Drops what only weighs it down, once it goes slower for it. Says whether it did.
pub async fn shed(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // Under more than a burden it hits nothing, and drags no iron ball.
    let quest = s.in_branch(Branch::Quest);
    // Both legs hurt, a Samurai could not lift an arm, and stood so among five for minutes.
    let crushed = s.hero.load >= Load::Overtaxed;
    let loaded = s.hero.load > Load::Burdened && (quest || !s.pressed(1)) || crushed;
    if s.hero.load == Load::Free || s.pressed(3) && !loaded || s.in_shop() {
        return Ok(false);
    }
    let meals = |i: &Item| quest && i.kind.class() == Class::Food && i.count > 2 && i.weight() > 40;
    let useless = |i: &&Item| {
        // The guard lets go of no smoky potion either, and a hero stood still asking to drop one.
        let laid_by = s.laid_by(i);
        let idle = !i.on() && !i.worn.has(Worn::WIELDED) && !kept(s, i) && !i.smoky() && !laid_by && s.parts(i) > 0;
        // Its way through the Quest takes one tool to dig with and a meal or two.
        let second = i.kind.digs()
            && s.pack
                .items
                .iter()
                .any(|o| o.kind.digs() && o.id != i.id && !o.cursed());
        // What a copy tried on or drank in vain, and a second pick-axe: with these on it most heroes went slower by a quarter.
        let vain = s.found.unfit.contains(&i.id)
            || i.kind.class() == Class::Potion && !heals(i.kind) && s.found.tried.contains(&i.id);
        idle && match i.kind.class() {
            _ if second || vain => true,
            Class::Food if meals(i) => true,
            Class::Food | Class::Potion if crushed => true,
            // Its own weapon, laid by for the pick-axe.
            Class::Weapon
                if s.weapon().is_some_and(|w| w.id == i.id) || s.shoots(i.kind) || s.tool(i) || s.fights_with(i) =>
            {
                false
            }
            // Off for a body that it does not fit, it goes on again: heroes let their mail fall in the Valley, and were sent back for it.
            Class::Armor if i.slot().is_some_and(|slot| s.pack.armor(slot).is_none()) => {
                s.hero.form.is_none_or(Form::dresses) && s.hero.load > Load::Burdened
            }
            Class::Weapon | Class::Armor | Class::Gem | Class::Spellbook | Class::Other => true,
            // They weigh 20 each, and few of those it never tried would help it now.
            Class::Potion => s.in_gehennom() && s.hero.load > Load::Burdened && i.kind.is_unknown(),
            // The ritual takes seven.
            Class::Tool if i.candle() => false,
            // The drawbridge is behind it.
            Class::Tool if s.in_gehennom() && plays(i) => true,
            Class::Tool => s.wants_kind(i.kind) == 0 && !i.kind.digs() && !plays(i) && i.contents.is_empty(),
            Class::Food => i.kind.info().weight > 20,
            _ => false,
        }
    };
    let heavy = s
        .pack
        .items
        .iter()
        .filter(useless)
        .max_by_key(|i| (!turns(i), i.weight()));
    let Some((l, n)) = heavy.and_then(|i| Some((i.letter?, s.parts(i).min(i.count - if meals(i) { 2 } else { 0 }))))
    else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    let at = s.hero.at.cell() as u16;
    g.keys(format!(r"d{n}{l}\e")).await?;
    g.state.found.dropped.insert(at);
    Ok(g.state.hero.turn > turn)
}

/// Whether a zap makes something better of it: a stack of blank scrolls so many that charge, and water what lifts it up a level. It goes
/// last of all that is dropped.
fn turns(i: &Item) -> bool {
    matches!(i.kind.class(), Class::Potion | Class::Scroll)
}

/// Drops what it can spare till its pack weighs no more than `most`: `SLIM` squeezes between two corners of rock. Says whether it does.
pub async fn slim(g: &mut Game, most: u32) -> Result<bool, Halt> {
    pare(g, most, most < SLIM).await
}

/// What it drops first of what it can `spare` for a pack of `most`: the heaviest, and what a zap makes something better of after that. The pieces that it
/// has for a bare part of itself go last, unless somebody is near, as each thing takes a turn: a worm that had swallowed the Wizard took up what fell
/// off it, and laid its helm and its boots of +3 down again for the next leap. Of those the one that is worth the least goes, if it is heavy enough.
pub fn first_down(s: &State, most: u32, spare: impl Fn(&&Item) -> bool) -> Option<&Item> {
    let calm = !s.pressed(2);
    let cloak = |i: &Item| i.slot() == Some(Slot::Cloak) && !i.cursed() && i.ac() > 0;
    let wears = |i: &Item| {
        let bare = i.slot().is_some_and(|slot| s.pack.armor(slot).is_none());
        s.ruleset.finds_gear && calm && bare && (lasts(i) || cloak(i))
    };
    let all = || s.pack.items.iter().filter(&spare);
    let heavy = all()
        .filter(|i| !wears(i))
        .max_by_key(|i| (std::cmp::Reverse(might(i)), !turns(i), i.weight()));
    let over = s.pack.weight().saturating_sub(most);
    let enough = || {
        all()
            .filter(|i| i.weight() >= over)
            .min_by_key(|i| (might(i), i.ac(), i.weight()))
    };
    heavy
        .or_else(enough)
        .or_else(|| all().max_by_key(|i| (std::cmp::Reverse(might(i)), i.weight())))
}

/// The gold that does for those who let it by for some: each asks for a share of what it has (`minion.c` `demon_talk`).
const TOLL: u32 = 100;

/// Whether it can put a weapon out of its hands that nothing asks it to keep.
fn unwields(s: &State, i: &Item) -> bool {
    let bare = Item {
        worn: Worn::default(),
        ..i.clone()
    };
    i.worn.has(Worn::WIELDED) && i.kind.class() == Class::Weapon && !i.cursed() && !kept(s, &bare)
}

/// What a leap down Gehennom takes before the light armor, and how much it weighs: gold past the toll, the weapon in hand, and the pick where a wand
/// digs or the Book is in the pack. A Ranger left his helm of +4 and his cloak of +3 behind with a pick and a mattock on him, which weigh 220, and
/// a Wizard hers with 48 of gold.
pub fn burden(s: &State, most: u32) -> Option<(&Item, u32)> {
    let over = s.pack.weight().saturating_sub(most);
    // In its own body it digs its way to the end, and keeps the pick with the Book too while no wand does that.
    let digs = s.pack.relics().book && !s.ruleset.own_body || s.pack.charges(Kind::WAN_DIGGING) > 0;
    let goes = |i: &&Item| match i.kind {
        Kind::GOLD_PIECE => i.count >= 2 * TOLL,
        k if k.digs() => digs && !i.on() && !i.cursed(),
        _ => unwields(s, i),
    };
    let weighs = |i: &&Item| match i.kind {
        Kind::GOLD_PIECE => i.weight() - TOLL / 100,
        _ => i.weight(),
    };
    let all = || s.pack.items.iter().filter(&goes).map(|i| (i, weighs(&i)));
    let enough = all().filter(|(_, w)| *w >= over).min_by_key(|(_, w)| *w);
    enough.or_else(|| all().max_by_key(|(_, w)| *w))
}

/// Drops such a thing. Says whether its pack is lighter.
async fn unload(g: &mut Game, i: &Item) -> Result<bool, Halt> {
    let had = g.state.pack.weight();
    let Some(l) = i.letter else { return Ok(false) };
    if unwields(&g.state, i) {
        g.keys(r"w-\e").await?;
    }
    let count = match i.kind {
        Kind::GOLD_PIECE => (i.count - TOLL).to_string(),
        _ => String::new(),
    };
    match g.keys(format!(r"d{count}{l}\e")).await {
        Err(Halt::Refused(_)) => {}
        went => went?,
    }
    Ok(g.state.pack.weight() < had)
}

/// Drops what it can spare till its pack weighs no more than `most`, and where it `leaps` also what it would go on with otherwise. Says whether it
/// does.
pub async fn pare(g: &mut Game, most: u32, leaps: bool) -> Result<bool, Halt> {
    let mut vain = false;
    while g.state.pack.weight() > most {
        let s = &g.state;
        let digs = s.pack.items.iter().filter(|i| i.kind.digs()).count();
        // Heroes that dropped all their food fainted some hundred turns on.
        let food = |i: &Item| i.kind.class() == Class::Food;
        let meals = s.pack.sum(food);
        let spare = |i: &&Item| {
            // A marker weighs next to nothing: a Caveman left hers before her leap to the Valley, filled a minute before.
            let pen = i.kind == Kind::MAGIC_MARKER;
            // What Asmodeus and Baalzebub let it by for.
            let gold = i.kind.class() == Class::Coin;
            // Half of all heroes find no instrument, and a Priest who was born with a harp left it behind on Dlvl 3.
            let tune = plays(i) && !s.reached.contains(&Goal::Wand);
            let needed =
                s.tool(i) && digs < 2 || i.candle() || food(i) && meals < 2 || s.excess(i) == 0 || pen || gold || tune;
            // Nor is a smoky potion let go of (`guard.rs` `parts_with`): each copy of a Tourist that was to leap ended at his, and he walked down through
            // Gehennom with six scrolls for it.
            let line = kept(s, i) || i.smoky();
            let own = i.on() || i.worn.has(Worn::WIELDED) || line || !leaps && s.laid_by(i) || needed;
            // For a leap it leaves these too: a Knight with six scrolls for one was ten too heavy, by two amulets and wands that did nothing.
            let idle = leaps && i.kind != Kind::WAN_POLYMORPH && s.junk(i) > 0;
            !own && match i.kind.class() {
                Class::Wand | Class::Amulet => idle,
                Class::Ring | Class::Scroll => false,
                _ => true,
            }
        };
        let heavy = first_down(s, most, spare);
        // With the Bell it leaps down too, to the Valley: 10 of the 16 light pieces that heroes left behind on their way there lay beside a mattock or a
        // sword that they took along.
        let down = s.in_gehennom() || s.pack.relics().bell;
        let before = leaps && !vain && down && heavy.is_none_or(lasts);
        if let Some((i, _)) = burden(s, most).filter(|_| before) {
            let i = i.clone();
            vain = !unload(g, &i).await?;
            continue;
        }
        // The second ration goes before a piece of armor does.
        let second = s.pack.items.iter().find(|i| ration(i.kind) && s.sound(i));
        let second = second.filter(|_| s.rations() > 1 && heavy.is_none_or(lasts));
        if let Some(l) = second.and_then(|i| i.letter) {
            let had = s.pack.weight();
            g.keys(format!(r"d1{l}\e")).await?;
            if g.state.pack.weight() < had {
                continue;
            }
            return Ok(false);
        }
        let had = s.pack.weight();
        let but_one = |i: &Item| s.excess(i).min(i.count - u32::from(food(i) && i.count == meals));
        let Some((l, n)) = heavy.and_then(|i| Some((i.letter?, but_one(i)))) else {
            // The lightest thing it wears that is enough stays behind. In Gehennom no other way leads on, and what it goes on in is
            // another body.
            // Nor does one through the Caveman's Quest: in plate mail he stood before a gap in the rock till he starved.
            let below = s.in_gehennom() || leaps || s.in_branch(Branch::Quest) && s.found.slow >= 3;
            let worn = |i: &&Item| {
                let slot = i.slot();
                let small = leaps && matches!(slot, Some(Slot::Gloves | Slot::Shield));
                let off = small || matches!(slot, Some(Slot::Helm | Slot::Boots)) || below && slot == Some(Slot::Suit);
                i.on() && !i.cursed() && off
            };
            let worn: Vec<&Item> = s.pack.items.iter().filter(worn).collect();
            let enough = worn
                .iter()
                .filter(|i| had - i.weight() <= most)
                .min_by_key(|i| (might(i), i.weight()));
            // A body that carries next to nothing wears next to nothing.
            let heaviest = worn
                .iter()
                .filter(|_| leaps)
                .max_by_key(|i| (std::cmp::Reverse(might(i)), i.weight()));
            let Some((l, suit)) = enough
                .or(heaviest)
                .and_then(|i| Some((i.letter?, i.slot() == Some(Slot::Suit))))
            else {
                return Ok(false);
            };
            if let Some(cloak) = s.pack.armor(Slot::Cloak).filter(|_| suit).and_then(|c| c.letter) {
                g.keys(format!(r"T{cloak}\e")).await?;
            }
            g.keys(format!(r"T{l}\e")).await?;
            g.keys(format!(r"d{l}\e")).await?;
            if g.state.pack.letter(l).is_some_and(Item::cursed) {
                continue;
            }
            if g.state.pack.weight() >= had {
                return Ok(false);
            }
            continue;
        };
        let count = if n > 1 { n.to_string() } else { String::new() };
        g.keys(format!(r"d{count}{l}\e")).await?;
        if g.state.pack.weight() >= had {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Drops the heaviest thing that is of no use on the way up with the Amulet, and its light armor only where it may go up `bare`: a copy that does so is
/// judged by what it has left. Says whether it did.
pub async fn cast(g: &mut Game, bare: bool) -> Result<bool, Halt> {
    let s = &g.state;
    let welded = s.pack.items.iter().any(|i| i.cursed() && i.worn.has(Worn::WIELDED));
    // A Samurai laid down all twelve of his wafers to be light enough for a stair, and starved three minutes on.
    const MEALS: u32 = 2;
    let snack = |i: &Item| i.kind.class() == Class::Food && i.kind.info().weight <= 10;
    let spare = |i: &&Item| {
        let held = i.cursed() && (i.on() || i.worn.has(Worn::WIELDED)) || welded && i.slot() == Some(Slot::Gloves);
        let used = match i.kind.class() {
            Class::Food if snack(i) => i.count <= MEALS,
            Class::Coin => i.count < 2 * TOLL,
            Class::Amulet | Class::Ring => true,
            Class::Potion => i.cursed(),
            _ => matches!(
                i.kind,
                Kind::WAN_POLYMORPH | Kind::WAN_TELEPORTATION | Kind::SCR_CHARGING
            ),
        } || s.hastens_by(i)
            || s.saves_blink() && i.blinks();
        !held && !used && (bare || !lasts(i) && !i.wards())
    };
    let mut spares: Vec<&Item> = s.pack.items.iter().filter(spare).collect();
    // The light armor that lasts through its changes goes last: the hero went up through Gehennom with nothing on but two rings.
    spares.sort_by_key(|i| {
        (
            lasts(i) || i.wards(),
            might(i),
            i.kind.class() == Class::Wand || s.excess(i) == 0,
            std::cmp::Reverse(i.weight()),
        )
    });
    let keys = |i: &&Item| {
        let l = i.letter?;
        let count = match i.count {
            1 => String::new(),
            n if i.kind == Kind::GOLD_PIECE => (n - TOLL).to_string(),
            n if snack(i) => (n - MEALS).to_string(),
            _ if s.excess(i) > 0 => s.excess(i).to_string(),
            n => n.to_string(),
        };
        let frees = unwields(s, i);
        // What lies over a suit comes off first, and goes on again.
        let over = s.pack.armor(Slot::Cloak).filter(|_| i.slot() == Some(Slot::Suit));
        let over = over
            .and_then(|c| c.letter)
            .map(|c| format!(r"T{c}\e"))
            .unwrap_or_default();
        let off = i.on().then(|| format!(r"{over}T{l}\e"));
        let off = off.or_else(|| frees.then(|| r"w-\e".to_owned()));
        let drops = format!(r"d{count}{l}\e");
        // What the line keeps it passes over, and has it on: heroes asked to drop the same thing up to 86 times in a game, and waited ten turns each time.
        let refused = |k: &String| guard::refuse(s, &Request::keys(k.as_str())).is_some();
        let kept = !frees && refused(&drops) || off.as_ref().is_some_and(refused);
        (!kept).then(|| (i.name.clone(), off, drops))
    };
    let spares: Vec<_> = spares.iter().filter_map(keys).collect();
    let had = s.pack.weight();
    for (name, off, drops) in spares {
        // What is cursed stays on, and only a try tells of some.
        for keys in off.into_iter().chain([drops]) {
            match g.keys(keys).await {
                Err(Halt::Refused(why)) => {
                    tracing::debug!(%why, "kept what weighs it down");
                    break;
                }
                went => went?,
            }
        }
        if g.state.pack.weight() < had {
            if !g.copy {
                tracing::info!(%name, was = had, weight = g.state.pack.weight(), light = light(&g.state), "laid down what weighs it down");
            }
            return Ok(true);
        }
    }
    Ok(false)
}

/// Whether a corpse does no harm to eat, or less than to starve.
fn wholesome(s: Species, hero: &State) -> bool {
    let i = s.info();
    let starves = hero.hero.hunger >= Hunger::Weak;
    let bad = [
        "ZOMBIE",
        "MUMMY",
        "VAMPIRE",
        "COCKATRICE",
        "BAT",
        "LICH",
        "GHOST",
        "GOLEM",
        "MIMIC",
    ];
    let named = |w: &str| i.names.iter().any(|n| n.contains(w));
    !(bad.contains(&i.class)
        || [
            "were",
            "Medusa",
            "slime",
            "doppelganger",
            "disenchanter",
            "nurse",
            "violet",
        ]
        .iter()
        .any(|w| named(w))
        || !starves && !hero.has(crate::state::Prop::PoisonResistance) && s.is("M1_POIS")
        || !starves && ["dog", "cat", "kitten"].iter().any(|w| named(w)))
}

/// Eats what it just killed. Says whether it ate.
async fn devour(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // The map doesn't show what it stands on.
    let under = |at: Square| at == s.hero.at && s.view.here.as_deref().is_some_and(|h| h.contains(" corpse"));
    let lies = |at: Square| under(at) || s.found.things.get(&(at.cell() as u16)) == Some(&Kind::CORPSE.0.into());
    let fresh = s.kills.iter().rev().take(8).find(|k| {
        let near = k.at.place == s.hero.place && k.at.at.dist(s.hero.at) < 14;
        // What dies in a shop is its keeper's.
        let free = !s.level().is_some_and(|l| l.shop(k.at.at)) && !s.in_shop();
        k.turn + 40 > s.hero.turn && near && free && wholesome(k.species, s) && lies(k.at.at)
    });
    let Some((at, name)) = fresh.map(|k| (k.at.at, k.species.info().names[0])) else {
        return Ok(false);
    };
    match walk(g, at, "a meal").await {
        Err(Halt::Stopped(_)) => return Ok(false),
        went => went?,
    }
    if g.state.hero.at != at {
        return Ok(false);
    }
    let ask = format!("{name} corpse here; eat it?");
    let turn = g.state.hero.turn;
    g.keys("e").await?;
    for _ in 0..6 {
        let Some(asked) = g.state.view.prompt.clone() else {
            break;
        };
        if asked.contains(&ask) {
            match g.answer("eat it?", "y").await {
                // One of its own race, as a soldier is to a human: asked for again and again it held heroes at the Castle for good.
                Err(Halt::Refused(_)) => g.keys(r"\e").await?,
                eaten => {
                    eaten?;
                }
            }
        } else if asked.contains("eat it?") || asked.contains("eat one?") {
            g.answer("eat", "n").await?;
        } else {
            g.keys(r"\e").await?;
        }
    }
    let ate = g.state.hero.turn > turn;
    // A meal that was broken off is gone on with.
    let done = g.state.view.messages.iter().any(|m| m.contains("finish eating"));
    if ate && (done || g.state.hero.turn > turn + 40) {
        g.state.found.ate = g.state.hero.turn;
    } else if !ate {
        // There is none after all.
        g.state.found.things.remove(&(at.cell() as u16));
    }
    Ok(ate)
}

impl State {
    /// Whether a curse keeps the hand of a hero in its own body from what it needs that for: a real weapon in the pack while it holds what it digs with, or
    /// something to dig with while it holds a weapon. A Valkyrie came through the Valley with a cursed pick-axe in hand and a sword beside it, and a
    /// Priest stood on one level for 210 s with a cursed mace in hers and a pick-axe beside that.
    pub fn sticks(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let own = self.stays() && self.hero.form.is_none_or(Form::hands) && !self.hero.polymorphed;
        let Some(held) = self.pack.wielded().filter(|w| w.cursed()) else {
            return false;
        };
        let arm = |i: &Item| real(i) && self.cuts(i) > 1;
        let lacks = |i: &Item| if held.kind.digs() { arm(i) } else { i.kind.digs() };
        let sound = |i: &Item| i.id != held.id && !i.cursed() && !i.name.contains("unpaid") && lacks(i);
        shown && own && !self.pressed(2) && self.pack.items.iter().any(sound)
    }

    /// What frees the hand at once: holy water, or a scroll that no cursed relic waits for.
    fn frees_hand(&self) -> bool {
        let holds = |i: &Item| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed();
        self.pack.items.iter().any(|i| i.is(Kind::POT_WATER, Bless::Blessed))
            || self.pack.items.iter().any(holds) && self.spares_cure()
    }

    /// Whether a hero of its own body keeps this for its hand: the last of what lifts a curse.
    fn lifts_hand(&self, i: &Item) -> bool {
        let lifts = |i: &Item| i.is(Kind::POT_WATER, Bless::Blessed) || i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed();
        self.ruleset.own_body && lifts(i) && !self.pack.items.iter().any(|o| o.id < i.id && lifts(o))
    }
}

/// Frees its hand of that: by holy water, by a scroll, or by one that a zap makes of old paper. Says whether it did something.
pub fn pry(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(pries(g))
}

async fn pries(g: &mut Game) -> Result<bool, Halt> {
    /// The turns till it tries again, with something in the pack for it and without.
    const SOON: i64 = 20;
    const AGAIN: i64 = 300;
    let turn = g.state.hero.turn;
    let holds = g.state.frees_hand();
    let wait = if holds { SOON } else { AGAIN };
    let due = g.state.found.pried.is_none_or(|t| turn >= t + wait);
    if g.copy || !due || !g.state.sticks() {
        return Ok(false);
    }
    g.state.found.pried = Some(turn);
    if !holds {
        return Box::pin(super::scribe::lifter(g)).await;
    }
    let water = g.state.pack.find(|i| i.is(Kind::POT_WATER, Bless::Blessed));
    let held = g.state.pack.wielded().and_then(|w| w.letter);
    let (Some(water), Some(held)) = (water.and_then(|i| i.letter), held) else {
        return unbind(g).await;
    };
    g.keys(r"#dip\r").await?;
    g.answer("want to dip?", held).await?;
    // A fountain or a pool underfoot is asked about first.
    g.answer(" into the ", "n").await?;
    g.answer("into?", water).await?;
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    tracing::info!(held = ?g.state.pack.wielded().map(|i| &i.name), said = ?g.state.view.messages, "holy water for its hand");
    Ok(g.state.hero.turn > turn)
}

/// Frees its hand of a cursed weapon by a scroll, as one of remove curse does and one of enchant weapon (`wield.c` `chwepon`): each copy reads another
/// one that is either or may be. At a Luck of 0 no god lifts such a curse (`pray.c`): of 189 prayers for that 7 were heard, and a Rogue went about with
/// a pick-axe and a cursed flail for six minutes, the scroll in his pack. Says whether it did.
async fn unbind(g: &mut Game) -> Result<bool, Halt> {
    const FREES: [Kind; 2] = [Kind::SCR_REMOVE_CURSE, Kind::SCR_ENCHANT_WEAPON];
    let may = |i: &&Item| {
        let fits = FREES.contains(&i.kind) || i.kind.class() == Class::Scroll && i.kind.is_unknown();
        fits && !i.cursed() && !i.name.contains("unpaid")
    };
    let scrolls = g.state.pack.items.iter().filter(may).filter_map(|i| i.letter);
    let scrolls: Vec<char> = scrolls.collect();
    if scrolls.is_empty() || g.state.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0)) {
        return Ok(false);
    }
    let all = scrolls.clone();
    let set = g.copies(all.len(), "a scroll for its hand", move |i, c| {
        let l = all[i];
        Box::pin(async move {
            c.copy = true;
            c.keys(format!(r"r{l}\e")).await
        })
    });
    let judge = |t: &Tried<()>| match t.out {
        Ok(()) if !t.died() && !t.state.clings() && !t.state.pack.wielded().is_some_and(Item::cursed) => Verdict::Take,
        _ => Verdict::Never,
    };
    let best = set.within(Duration::from_secs(3)).best(judge).await;
    tracing::info!(scrolls = scrolls.len(), freed = best.is_some(), text = %g.state.progress().summary, "a scroll for its hand");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    Ok(true)
}

impl State {
    /// The scroll that frees its hand of a cursed tool to dig with, where a better weapon waits in its pack: such a tool digs on as it is, so it prays for
    /// none and tries no scroll that it doesn't know. The ritual may ask for one of remove curse, and that one it keeps.
    pub fn unclasps_pick(&self) -> Option<char> {
        let h = &self.hero;
        let born = h.race == Race::Dwarf || h.role == Role::Archeologist;
        let own = h.form.is_none() && !h.polymorphed && !h.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        let held = self.pack.wielded().filter(|w| w.cursed() && w.kind.digs())?;
        let better = || {
            self.weapon()
                .is_some_and(|w| !w.kind.digs() && self.cuts(w) > self.cuts(held))
        };
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        if !self.ruleset.finds_gear || born || !own || !shown || self.pressed(3) || self.in_shop() || !better() {
            return None;
        }
        let of = |kind: Kind| {
            let sound = move |i: &Item| i.kind == kind && !i.cursed() && !i.name.contains("unpaid");
            self.pack.find(sound).and_then(|i| i.letter)
        };
        let cures = self.pack.sum(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed());
        let spares = self.spares_cure() && (self.invoked() || cures > 1);
        of(Kind::SCR_ENCHANT_WEAPON).or_else(|| of(Kind::SCR_REMOVE_CURSE).filter(|_| spares))
    }
}

/// Reads it. Says whether it did.
pub async fn unclasp(g: &mut Game) -> Result<bool, Halt> {
    let Some(l) = g.state.unclasps_pick().filter(|_| !g.copy) else {
        return Ok(false);
    };
    let turn = g.state.hero.turn;
    match g.keys(format!(r"r{l}\e")).await {
        Err(Halt::Refused(_)) => return Ok(false),
        read => read?,
    }
    let held = g.state.pack.wielded().map(|w| &w.name);
    tracing::info!(?held, said = ?g.state.view.messages, text = %g.state.progress().summary, "a scroll for the pick in its hand");
    Ok(g.state.hero.turn > turn)
}

/// Prays once a copy that did was heard, weak with hunger and nothing to eat or near death, as even a prayer in time may
/// mend nothing. Says whether it did.
pub async fn beg(g: &mut Game) -> Result<bool, Halt> {
    const AGAIN: i64 = 25;
    /// The same where it is in no danger: a god that heard it once is deaf for some hundred turns (`pray.c`). A Wizard with a cursed thing in his hand
    /// asked every 25 turns, an eighth of his time.
    const LATER: i64 = 200;
    let s = &g.state;
    let hungry = s.hero.hunger >= Hunger::Weak && s.meal_here().is_none();
    // Another body's HP are few, and it leaves the hero's own when they are gone.
    let dying = s.hero.hp <= s.prayer_line() && !s.hero.polymorphed;
    // What kills it in a few turns whatever its HP: a cockatrice's hiss turned more heroes to stone than its touch.
    const DOOM: Conditions = Conditions(
        Conditions::STONING.0
            | Conditions::SLIMED.0
            | Conditions::STRANGLED.0
            | Conditions::ILL.0
            | Conditions::FOOD_POISONED.0,
    );
    let doomed = s.hero.is(DOOM);
    // The beast it turns into cannot bear its load, and is weak.
    let beast = s.hero.lycanthrope;
    // What sticks to its hand keeps that off the pick it carries. One stood before a wall for minutes with a cursed mace.
    let bound = s.clings() && s.pack.all().any(|i| i.kind.digs());
    let asks = (hungry || dying || beast || doomed || bound) && !s.in_gehennom() && !s.view.engulfed;
    let wait = match () {
        _ if doomed => 1,
        _ if hungry || dying => AGAIN,
        _ => LATER,
    };
    if !asks || s.view.prompt.is_some() || s.hero.turn < s.found.begged + wait {
        return Ok(false);
    }
    if bound && !dying && !doomed && unbind(g).await? {
        return Ok(true);
    }
    let turn = g.state.hero.turn;
    let set = g.copies(8, "a prayer", |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            c.keys(r"#pray\ry").await
        })
    });
    let judge = |t: &Tried<()>| {
        let h = &t.state.hero;
        let helped = match () {
            _ if doomed => !h.is(DOOM),
            _ if hungry => h.hunger < Hunger::Hungry,
            _ if dying => !h.below(90),
            _ if beast => !h.lycanthrope,
            _ => !t.state.clings(),
        };
        if t.out.is_ok() && helped {
            Verdict::Take
        } else {
            Verdict::Never
        }
    };
    let heard = set.within(Duration::from_secs(3)).best(judge).await;
    tracing::info!(turn, hungry, doomed, heard = heard.is_some(), "a prayer");
    let Some(heard) = heard else {
        g.state.found.begged = turn;
        // Its last ration goes before a charge does.
        return Ok(hungry && !g.state.has_food() && super::shape::renew(g).await?);
    };
    g.replay(heard.log).await?;
    if hungry {
        g.state.found.ate = g.state.hero.turn;
    }
    Ok(true)
}

/// Eats when hungry: what it just killed, else what it carries. Says whether it ate.
pub async fn feed(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // It eats what it killed before it has to: the food it carries is all it has for the long way down.
    const SOON: i64 = 60;
    let hungry = s.hero.hunger >= Hunger::Hungry;
    let due = hungry || s.hero.hunger != Hunger::Satiated && s.hero.turn > s.found.ate + SOON;
    // Another body eats what it carries as well: a Valkyrie with the Candelabrum fainted in a worm's, a ration in her pack.
    let starves = s.hero.hunger >= Hunger::Weak;
    let near = if s.hero.hunger >= Hunger::Fainting { 1 } else { 2 };
    if !due || s.pressed(near) || s.hero.polymorphed && !starves {
        return Ok(false);
    }
    if !s.hero.polymorphed && devour(g).await? {
        return Ok(true);
    }
    if !hungry {
        return Ok(false);
    }
    // Weak, with nothing left but the ration that it keeps for the Valley, it asks its god first.
    if starves && !g.copy && g.state.last_ration().is_some() && beg(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    let meal = s.meal_here().or_else(|| s.last_ration().filter(|_| starves));
    let Some(l) = meal.and_then(|i| i.letter) else {
        return Ok(false);
    };
    g.keys("me").await?;
    g.answer("What do you want to eat", l).await?;
    g.state.found.ate = g.state.hero.turn;
    Ok(true)
}

/// Eats in a fight, weak with hunger, what feeds it most in a turn or three. Says whether it did. For copies alone.
pub async fn bite(c: &mut Game) -> Result<bool, Halt> {
    // A food ration takes five turns, and those that weigh less feed it for less.
    const LONG: u16 = 20;
    let s = &c.state;
    if s.hero.hunger < Hunger::Weak || s.hero.polymorphed || s.view.engulfed || s.view.prompt.is_some() {
        return Ok(false);
    }
    let faint = s.hero.hunger >= Hunger::Fainting;
    let meals = s.pack.items.iter().filter(|i| s.sound(i) && (faint || s.parts(i) > 0));
    let best = meals.max_by_key(|i| Some(i.kind.info().weight).filter(|w| *w < LONG));
    let Some(l) = best.and_then(|i| i.letter) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    c.keys("me").await?;
    c.answer("What do you want to eat", l).await?;
    c.state.found.ate = c.state.hero.turn;
    Ok(c.state.hero.turn > turn)
}

/// Eats what it carries in the Sanctum and on the way up from there, in any body, where nothing would strike it: of 65 lines that a Barbarian
/// lost with the Amulet 43 ended in a faint, with three meals in her pack. Says whether it ate.
pub async fn dine(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let near = match s.hero.hunger {
        Hunger::Satiated | Hunger::Fed => return Ok(false),
        Hunger::Hungry => 2,
        _ => 1,
    };
    // One that faints is struck all the same.
    let beset = s.hero.hunger < Hunger::Fainting && s.foes_in(near).next().is_some();
    let calm = !beset && !s.view.engulfed;
    let Some(l) = s.meal_here().and_then(|i| i.letter).filter(|_| calm) else {
        // With nothing left to eat a charge feeds it, where it has others.
        let more = s.fills() > 0 || s.pack.charges(Kind::WAN_POLYMORPH) > 2;
        let feeds = calm && more && s.hero.hunger >= Hunger::Weak && s.meal_here().is_none();
        return Ok(feeds && super::shape::renew(g).await?);
    };
    let turn = s.hero.turn;
    match g.keys("me").await {
        Err(Halt::Refused(_)) => return Ok(false),
        asked => asked?,
    }
    g.answer("What do you want to eat", l).await?;
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    g.state.found.ate = g.state.hero.turn;
    tracing::info!(turns = g.state.hero.turn - turn, hunger = ?g.state.hero.hunger, said = ?g.state.view.messages, "a meal");
    Ok(g.state.hero.turn > turn)
}

/// Asked of a request that may be refused for what it is.
pub fn quiet(done: Result<(), Halt>) -> Result<(), Halt> {
    match done {
        Err(Halt::Refused(_)) => Ok(()),
        done => done,
    }
}

pub fn look() -> Request {
    Request::Look
}
