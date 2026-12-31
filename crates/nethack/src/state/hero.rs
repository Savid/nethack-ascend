//! The hero: where it stands and how it is.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::favor::Favor;
use crate::data::Species;
use crate::data::role::{Gender, Race, Role};
use crate::geom::{Place, Square};
use crate::proto::reply::Status;
use crate::text::{Conditions, Hunger, Load};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hero {
    pub role: Role,
    pub race: Race,
    pub gender: Gender,
    /// 0 until the game has shown anything: its first turn is 1.
    pub turn: i64,
    pub place: Place,
    pub at: Square,
    pub hp: i32,
    pub hp_max: i32,
    pub ac: i32,
    /// Kept through another monster's form, whose status line shows none.
    pub xl: u8,
    /// The game's count of food: hungry below 150, weak below 50.
    pub hunger: Hunger,
    pub load: Load,
    pub conditions: Conditions,
    pub favor: Favor,
    /// Whether it wears another monster's form.
    pub polymorphed: bool,
    /// The form it chose, if it is in one, whose hands do all that its own do. It does not count as `polymorphed` then.
    #[serde(default)]
    pub form: Option<Form>,
    /// The HP and the most of them that its own body has under another one, whose HP the status line shows.
    #[serde(default)]
    pub under: Option<(i32, i32)>,
    /// Whether it has caught lycanthropy, which a prayer or holy water lifts.
    pub lycanthrope: bool,
    pub alignment: Alignment,
    /// The turn it last prayed.
    pub prayed: Option<i64>,
    /// The turn it last lost HP.
    pub struck: Option<i64>,
    /// The turns of those of its kills that mend its alignment, as the game's words told them.
    pub slain: Vec<i64>,
    /// What it has by itself, as far as the game has said. What its gear gives is [`Pack::gives`](super::Pack::gives).
    pub own: BTreeSet<Prop>,
    pub invisible: bool,
    pub skills: Vec<Skill>,
    /// Wishes granted.
    pub wishes: u32,
    pub deeds: BTreeSet<Deed>,
    pub genocided: BTreeSet<Species>,
    /// The turn a monster last cursed what it carries.
    pub cursed_turn: Option<i64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Alignment {
    #[default]
    Lawful,
    Neutral,
    Chaotic,
}

impl Alignment {
    /// The game's number for it.
    pub fn number(self) -> i8 {
        match self {
            Alignment::Lawful => 1,
            Alignment::Neutral => 0,
            Alignment::Chaotic => -1,
        }
    }

    /// The unicorn that shares it.
    pub fn unicorn(self) -> Species {
        match self {
            Alignment::Lawful => Species::WHITE_UNICORN,
            Alignment::Neutral => Species::GRAY_UNICORN,
            Alignment::Chaotic => Species::BLACK_UNICORN,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    /// The game's number for it.
    pub skill: u8,
    /// 1 unskilled to 4 expert.
    pub level: u8,
    pub most: u8,
    /// Whether `#enhance` would raise it now.
    pub ripe: bool,
}

/// The properties a rule asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Prop {
    PoisonResistance,
    SleepResistance,
    DrainResistance,
    MagicResistance,
    Reflection,
    FreeAction,
    TeleportControl,
    Telepathy,
    SeeInvisible,
    Conflict,
    Levitation,
    Flying,
    WaterWalking,
    MagicalBreathing,
    SlowDigestion,
    LifeSaving,
}

impl Prop {
    /// The game's own name for it (`prop.h`).
    pub fn name(self) -> &'static str {
        match self {
            Prop::PoisonResistance => "POISON_RES",
            Prop::SleepResistance => "SLEEP_RES",
            Prop::DrainResistance => "DRAIN_RES",
            Prop::MagicResistance => "ANTIMAGIC",
            Prop::Reflection => "REFLECTING",
            Prop::FreeAction => "FREE_ACTION",
            Prop::TeleportControl => "TELEPORT_CONTROL",
            Prop::Telepathy => "TELEPAT",
            Prop::SeeInvisible => "SEE_INVIS",
            Prop::Conflict => "CONFLICT",
            Prop::Levitation => "LEVITATION",
            Prop::Flying => "FLYING",
            Prop::WaterWalking => "WWALKING",
            Prop::MagicalBreathing => "MAGICAL_BREATHING",
            Prop::SlowDigestion => "SLOW_DIGESTION",
            Prop::LifeSaving => "LIFESAVED",
        }
    }
}

/// The bodies it chooses. Armor stays on but where it says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Form {
    /// The hardest to kill: 25 levels, and armor counts from -6. It is slow and weak.
    Lich,
    /// It flies, and its blows drain. It has half the HP of a lich, and armor counts from 0.
    Vampire,
    /// It flies, and strikes hardest, with five tentacles. Its blast wakes what a horn or a kick leaves waiting. It has a lich's HP by half.
    Flayer,
    /// It walks through rock and walls, where little can follow. It wears no suit and no cloak.
    Xorn,
    /// It swallows whoever is smaller than a giant whole, and one bite is his death (`uhitm.c` `gulpum`). It has no hands, so no zap
    /// changes it back: only its HP running out do.
    Worm,
    /// It flies at twice a xorn's speed, and has the HP of a lich by two thirds. It is too big for anything to swallow.
    Titan,
    /// It flies four times as fast as a xorn, faster than anything else. It has no eyes, and no hands.
    Air,
    /// Whoever strikes it with a bare hand, a claw or a bite turns to stone, and so does whoever it touches. It is slow, has few HP, and no
    /// hands.
    Cockatrice,
    /// It says where a teleport takes it (`monsters.h` `M1_TPORT_CNTRL`), and is good for nothing else.
    Tengu,
    /// It flies, and bites and claws four times a turn.
    Jabberwock,
    /// It breathes what leaves nothing of whoever wears neither a shield nor armor, whatever magic he resists (`zap.c` `zhitm`).
    Dragon,
    /// One gaze of it confuses all that it sees (`polyself.c` `dogaze`), and it is slow.
    Hulk,
}

impl Hero {
    /// The word that asks for a body, unless its kind is wiped out: the game refuses that one (`polyself.c` `polymon`), and the charge is gone
    /// all the same. Monks took xorns for their Quest, and zapped 19 to 31 charges away in the Sanctum for the body of one.
    pub fn body(&self, form: Form) -> Option<&'static str> {
        let gone = Species::named(form.name()).is_some_and(|s| self.genocided.contains(&s));
        (!gone).then(|| form.name())
    }

    /// Whom a scroll of genocide is to end: what a blessed one is told, which takes a class, and what any other is, which takes a kind. After the
    /// minotaurs come the master liches: of all kinds that may go and are no body of its own they end the most lines from the Candelabrum on, and
    /// their spells take its armor. A blessed one leaves the liches be, as it becomes one itself, and takes the four-footed beasts.
    pub fn dooms(&self) -> Option<(&'static str, &'static str)> {
        let gone = |s: Species| self.genocided.contains(&s);
        match () {
            _ if !gone(Species::MINOTAUR) => Some(("H", "minotaur")),
            _ if !gone(Species::MASTER_LICH) && !gone(Species::LEOCROTTA) => Some(("q", "master lich")),
            _ => None,
        }
    }

    /// Whether it can hold and wear nothing of silver: a vampire cannot, nor can whoever a werebeast has bitten, and a lich can (`mondata.c`
    /// `hates_silver`).
    pub fn shuns_silver(&self) -> bool {
        self.lycanthrope || self.form == Some(Form::Vampire)
    }
}

impl Form {
    pub const ALL: [Form; 12] = [
        Form::Lich,
        Form::Vampire,
        Form::Flayer,
        Form::Xorn,
        Form::Worm,
        Form::Titan,
        Form::Air,
        Form::Cockatrice,
        Form::Tengu,
        Form::Jabberwock,
        Form::Dragon,
        Form::Hulk,
    ];

    /// What to ask for. Nobody asks but by [`Hero::body`].
    fn name(self) -> &'static str {
        match self {
            Form::Lich => "arch-lich",
            Form::Vampire => "vampire lord",
            Form::Flayer => "master mind flayer",
            Form::Xorn => "xorn",
            Form::Worm => "purple worm",
            Form::Titan => "titan",
            Form::Air => "air elemental",
            Form::Cockatrice => "cockatrice",
            Form::Tengu => "tengu",
            Form::Jabberwock => "jabberwock",
            Form::Dragon => "black dragon",
            Form::Hulk => "umber hulk",
        }
    }

    /// Whether it wears all a man does.
    pub fn dresses(self) -> bool {
        matches!(self, Form::Lich | Form::Vampire | Form::Flayer)
    }

    /// Whether a ring comes off it again.
    pub fn sheds_rings(self) -> bool {
        !matches!(self, Form::Worm | Form::Air)
    }

    /// Whether it holds and uses things.
    pub fn hands(self) -> bool {
        !matches!(self, Form::Worm | Form::Air | Form::Cockatrice | Form::Dragon)
    }

    /// Whether it is too large to be swallowed (`mhitm.c` `engulf_target`).
    pub fn huge(self) -> bool {
        matches!(self, Form::Worm | Form::Titan | Form::Air | Form::Dragon | Form::Hulk)
    }

    /// How the status line begins to call it, or one much like it.
    pub fn titles(self) -> &'static [&'static str] {
        match self {
            Form::Lich => &[" the Arch-lich", " the Master L", " the Demilich"],
            Form::Vampire => &[" the Vampire L"],
            Form::Flayer => &[" the Master M", " the Mind F"],
            Form::Xorn => &[" the Xorn"],
            Form::Worm => &[" the Purple W"],
            Form::Titan => &[" the Titan"],
            Form::Air => &[" the Air E"],
            Form::Cockatrice => &[" the Cock"],
            Form::Tengu => &[" the Tengu"],
            Form::Jabberwock => &[" the Jabberwock"],
            Form::Dragon => &[" the Black D"],
            Form::Hulk => &[" the Umber H"],
        }
    }
}

/// The game's own milestones (`you.h` achievements).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Deed {
    Bell,
    Gehennom,
    Candelabrum,
    Book,
    Invoked,
    Amulet,
    Planes,
    Astral,
    Ascended,
}

impl Default for Hero {
    fn default() -> Hero {
        Hero {
            role: Role::default(),
            race: Race::default(),
            gender: Gender::default(),
            turn: 0,
            place: Place::default(),
            at: Square::new(1, 0),
            hp: 1,
            hp_max: 1,
            ac: 10,
            xl: 1,
            hunger: Hunger::Fed,
            load: Load::Free,
            conditions: Conditions::default(),
            favor: Favor::default(),
            polymorphed: false,
            form: None,
            under: None,
            lycanthrope: false,
            alignment: Alignment::Lawful,
            prayed: None,
            struck: None,
            slain: Vec::new(),
            own: BTreeSet::new(),
            invisible: false,
            skills: Vec::new(),
            wishes: 0,
            deeds: BTreeSet::new(),
            genocided: BTreeSet::new(),
            cursed_turn: None,
        }
    }
}

/// The status line's word for hunger, by its number.
pub(super) fn hunger(hs: u8) -> Hunger {
    match hs {
        0 => Hunger::Satiated,
        1 => Hunger::Fed,
        2 => Hunger::Hungry,
        3 => Hunger::Weak,
        _ => Hunger::Fainting,
    }
}

/// Its word for the load.
pub(super) fn load(cap: u8) -> Load {
    match cap {
        0 => Load::Free,
        1 => Load::Burdened,
        2 => Load::Stressed,
        3 => Load::Strained,
        4 => Load::Overtaxed,
        _ => Load::Overloaded,
    }
}

impl Hero {
    /// What the status line shows.
    pub(super) fn show(&mut self, s: &Status) {
        self.turn = s.turn;
        self.feel(s.hp);
        self.hp_max = s.hp_max;
        self.ac = s.ac;
        self.takes_form(s.xl.is_none());
        self.xl = s.xl.unwrap_or(self.xl);
        self.hunger = s.hunger;
        self.load = s.load;
        self.conditions = s.conditions;
    }

    pub(super) fn takes_form(&mut self, another: bool) {
        self.form = self.form.filter(|_| another);
        self.polymorphed = another && self.form.is_none();
    }

    /// Its own HP and the most of them, whatever body it is in.
    pub fn own_hp(&self) -> (i32, i32) {
        self.under
            .filter(|_| self.form.is_some())
            .unwrap_or((self.hp, self.hp_max))
    }

    pub(super) fn feel(&mut self, hp: i32) {
        if hp < self.hp {
            self.struck = Some(self.turn);
        }
        self.hp = hp;
    }

    /// Takes in how many wishes it was granted, its milestones, and what it wiped out.
    pub(super) fn achieved(&mut self, wishes: u32, milestones: &[i8], genocided: Vec<Species>) {
        const ACHIEVED: [Deed; 9] = [
            Deed::Bell,
            Deed::Gehennom,
            Deed::Candelabrum,
            Deed::Book,
            Deed::Invoked,
            Deed::Amulet,
            Deed::Planes,
            Deed::Astral,
            Deed::Ascended,
        ];
        self.favor.wished(wishes.saturating_sub(self.wishes));
        self.wishes = wishes;
        let done = milestones
            .iter()
            .filter_map(|n| ACHIEVED.get(usize::try_from(*n).ok()?.wrapping_sub(1)));
        self.deeds.extend(done);
        self.genocided = genocided.into_iter().collect();
    }

    pub fn did(&self, d: Deed) -> bool {
        self.deeds.contains(&d)
    }

    /// Whether the HP shown are those of a jabberwock, which are there to be lost: its own come after them. Another body it leaves in time.
    pub fn spends_body(&self) -> bool {
        self.form == Some(Form::Jabberwock)
    }

    /// Whether HP is below `part` hundredths of its most.
    pub fn below(&self, part: i32) -> bool {
        !self.spends_body() && self.hp * 100 < self.hp_max * part
    }

    pub fn is(&self, any: Conditions) -> bool {
        self.conditions.has(any)
    }

    /// Whether it is off the ground, over water, lava and most traps.
    pub fn floats(&self) -> bool {
        self.is(Conditions(Conditions::LEVITATING.0 | Conditions::FLYING.0))
    }

    /// Whether it gets at the floor: what flies does, and what levitates does not (`engrave.c` `can_reach_floor`).
    pub fn reaches_floor(&self) -> bool {
        !self.is(Conditions::LEVITATING)
    }
}
