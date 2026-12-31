//! What the game's own tables say of objects and monsters: `data/*.tsv`, which `data/gen.py` writes from the headers of
//! the NetHack we play, in its order. A name the rules use is looked up as the code compiles, so one misspelt does not.

pub mod role;

use std::collections::HashMap;
use std::fmt;
use std::ops::RangeInclusive;
use std::sync::LazyLock;

use crate::state::Prop;
use serde::{Deserialize, Serialize};

const OBJECTS: &str = include_str!("../data/objects.tsv");
const MONSTERS: &str = include_str!("../data/monsters.tsv");

/// The line of `table` whose first column is `name`.
const fn line_of(table: &str, name: &str) -> u16 {
    let (t, n) = (table.as_bytes(), name.as_bytes());
    let (mut i, mut line) = (0, 0);
    while i < t.len() {
        let mut k = 0;
        while k < n.len() && t[i + k] == n[k] {
            k += 1;
        }
        if k == n.len() && t[i + k] == b'\t' {
            return line;
        }
        while t[i] != b'\n' {
            i += 1;
        }
        i += 1;
        line += 1;
    }
    panic!("no such name in the table")
}

/// What an object is, whatever the hero calls it: the game's `otyp`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Kind(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Class {
    Weapon,
    Armor,
    Ring,
    Amulet,
    Tool,
    Food,
    Potion,
    Scroll,
    Spellbook,
    Wand,
    Coin,
    Gem,
    Other,
}

pub struct Object {
    pub class: Class,
    pub name: &'static str,
    /// What it is called until it is known. All but relics have theirs shuffled in each game.
    pub look: &'static str,
    pub weight: u16,
    /// What armor of +0 takes off the hero's AC.
    pub ac: i8,
    /// What wearing it gives, by the game's name for the property.
    pub gives: &'static str,
    /// Where armor is worn.
    pub slot: Option<Slot>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Slot {
    Suit,
    Shield,
    Helm,
    Gloves,
    Boots,
    Cloak,
    Shirt,
}

static OBJECT: LazyLock<Vec<Object>> = LazyLock::new(|| {
    let read = |line: &'static str| -> Option<Object> {
        let mut c = line.split('\t').skip(1);
        let class = match c.next()? {
            "WEAPON" => Class::Weapon,
            "ARMOR" => Class::Armor,
            "RING" => Class::Ring,
            "AMULET" => Class::Amulet,
            "TOOL" => Class::Tool,
            "FOOD" => Class::Food,
            "POTION" => Class::Potion,
            "SCROLL" => Class::Scroll,
            "SPBOOK" => Class::Spellbook,
            "WAND" => Class::Wand,
            "COIN" => Class::Coin,
            "GEM" => Class::Gem,
            _ => Class::Other,
        };
        let (name, look) = (c.next()?, c.next()?);
        Some(Object {
            class,
            name,
            look,
            weight: c.next()?.parse().ok()?,
            ac: c.next()?.parse().ok()?,
            gives: c.next()?,
            slot: match c.next()? {
                "SUIT" => Some(Slot::Suit),
                "SHIELD" => Some(Slot::Shield),
                "HELM" => Some(Slot::Helm),
                "GLOVES" => Some(Slot::Gloves),
                "BOOTS" => Some(Slot::Boots),
                "CLOAK" => Some(Slot::Cloak),
                "SHIRT" => Some(Slot::Shirt),
                _ => None,
            },
        })
    };
    OBJECTS.lines().filter_map(read).collect()
});

impl Kind {
    pub fn info(self) -> &'static Object {
        &OBJECT[usize::from(self.0).min(OBJECT.len() - 1)]
    }

    pub fn class(self) -> Class {
        self.info().class
    }

    /// Whether it gives whoever wears it the property.
    pub fn gives(self, p: Prop) -> bool {
        self.info().gives == p.name()
    }

    /// Whether it digs through rock when applied. A dwarvish mattock takes both hands, and the hero has a shield on one.
    pub fn digs(self) -> bool {
        self == Kind::PICK_AXE
    }

    /// Whether NetHack takes it to dig with, a dwarvish mattock too.
    pub fn picks(self) -> bool {
        self.digs() || self == Kind::DWARVISH_MATTOCK
    }

    /// Whether a weapon takes both hands (`objects.h`): the polearms and five more.
    pub fn two_handed(self) -> bool {
        const NAMES: [&str; 17] = [
            "battle-axe",
            "two-handed sword",
            "tsurugi",
            "quarterstaff",
            "dwarvish mattock",
            "partisan",
            "ranseur",
            "spetum",
            "glaive",
            "halberd",
            "bardiche",
            "voulge",
            "fauchard",
            "guisarme",
            "bill-guisarme",
            "lucern hammer",
            "bec de corbin",
        ];
        NAMES.contains(&self.info().name)
    }

    /// Those it may be mistaken for: each game deals their looks out among them anew (`o_init.c`).
    fn alike(self) -> RangeInclusive<u16> {
        match self.0 {
            // Helms, gloves, cloaks and boots, then whole classes but for what always looks the same.
            n @ 97..=100 => (n, 97..=100),
            n @ 146..=149 => (n, 146..=149),
            n @ 159..=162 => (n, 159..=162),
            n @ 166..=172 => (n, 166..=172),
            n @ 173..=200 => (n, 173..=200),
            n @ 201..=211 => (n, 201..=211),
            n @ 297..=321 => (n, 297..=321),
            n @ 323..=363 => (n, 323..=363),
            n @ 366..=406 => (n, 366..=406),
            n @ 410..=437 => (n, 410..=437),
            n => (n, n..=n),
        }
        .1
    }

    /// Whether its look is another's in the next game.
    pub fn shuffled(self) -> bool {
        self.alike().len() > 1
    }

    /// Whether a thing of its class that looks like this may be one.
    pub fn may_look(self, look: &str) -> bool {
        self.alike().any(|n| Kind(n).info().look == look)
    }

    /// The one kind of a class that looks like this in every game.
    pub fn of_look(class: Class, look: &str) -> Option<Kind> {
        let mut all = Kind::all();
        let kind = all.find(|k| k.class() == class && k.info().look == look)?;
        let other = all.any(|k| k.class() == class && k.info().look == look);
        (!other && !kind.shuffled()).then_some(kind)
    }

    /// Every one but those that stand for a class.
    pub fn all() -> impl Iterator<Item = Kind> {
        (Kind::FIRST..OBJECT.len() as u16).map(Kind)
    }

    /// The first after the generic ones, which stand for a thing of a class whose kind the hero does not know.
    const FIRST: u16 = 18;

    pub fn unknown(class: Class) -> Kind {
        let of = |n: &u16| Kind(*n).class() == class;
        Kind((2..Kind::FIRST).find(of).unwrap_or(1))
    }

    /// What water makes of a thing of a class: it loses its look, and its use.
    pub fn soaked(class: Class) -> Option<Kind> {
        match class {
            Class::Potion => Some(Kind::POT_WATER),
            Class::Scroll => Some(Kind::SCR_BLANK_PAPER),
            _ => None,
        }
    }

    /// Whether it stands for one whose kind the hero does not know.
    pub fn is_unknown(self) -> bool {
        self.0 < Kind::FIRST
    }

    /// The kind that the words of a wish ask for.
    pub fn asked(words: &str) -> Option<Kind> {
        let named = |k: &Kind| {
            let name = k.to_string();
            let (head, of) = name.split_once(" of ").unwrap_or(("", &name));
            k.info().name != "NONE" && words.contains(of) && words.contains(head)
        };
        let all = (Kind::FIRST..OBJECT.len() as u16).map(Kind);
        all.filter(named).max_by_key(|k| k.to_string().len())
    }

    /// The kind whose full name, as [`Kind`]'s own text gives it, is `name`.
    pub fn named(name: &str) -> Option<Kind> {
        static NAMED: LazyLock<HashMap<String, Kind>> = LazyLock::new(|| {
            // Backwards, so of two of a name the first stands.
            (0..OBJECT.len() as u16)
                .rev()
                .map(|n| (Kind(n).to_string(), Kind(n)))
                .collect()
        });
        NAMED.get(name).copied()
    }
}

/// One of it in full, as a wish asks for it: "potion of full healing", "speed boots".
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let of = match self.class() {
            Class::Ring => "ring of ",
            Class::Potion => "potion of ",
            Class::Scroll => "scroll of ",
            Class::Spellbook if *self != Kind::SPE_BOOK_OF_THE_DEAD => "spellbook of ",
            Class::Wand => "wand of ",
            _ => "",
        };
        write!(f, "{of}{}", self.info().name)
    }
}

impl fmt::Debug for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// A kind of monster: the game's `mnum`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Species(pub u16);

pub struct Monster {
    /// Its class as the game names it, `DRAGON` for `S_DRAGON`.
    pub class: &'static str,
    /// Its names: male, female, neither, those it has.
    pub names: Vec<&'static str>,
    pub level: u8,
    pub speed: u8,
    pub ac: i8,
    pub resists: u8,
    /// The most HP its attacks take in a round.
    pub hit: u16,
    /// The kinds of its attacks that cost more than HP, as `DRLI` for a drained level.
    pub costs: Vec<&'static str>,
    flags: Vec<&'static str>,
    /// Below 0 for chaotic, above it for lawful, and none for Moloch's own.
    align: Option<i8>,
}

static MONSTER: LazyLock<Vec<Monster>> = LazyLock::new(|| {
    fn list(col: &'static str, by: char) -> Vec<&'static str> {
        col.split(by).filter(|w| *w != "NONE").collect()
    }
    let read = |line: &'static str| -> Option<Monster> {
        let mut c = line.split('\t').skip(1);
        Some(Monster {
            class: c.next()?,
            names: list(c.next()?, '|'),
            level: c.next()?.parse().ok()?,
            speed: c.next()?.parse().ok()?,
            ac: c.next()?.parse().ok()?,
            resists: c.next()?.parse().ok()?,
            hit: c.next()?.parse().ok()?,
            costs: list(c.next()?, ','),
            flags: list(c.next()?, ','),
            align: c.next()?.parse().ok(),
        })
    };
    MONSTERS.lines().filter_map(read).collect()
});

impl Species {
    pub fn info(self) -> &'static Monster {
        &MONSTER[usize::from(self.0).min(MONSTER.len() - 1)]
    }

    pub fn named(name: &str) -> Option<Species> {
        static NAMED: LazyLock<HashMap<String, Species>> = LazyLock::new(|| {
            let of =
                |(n, m): (usize, &'static Monster)| m.names.iter().map(move |w| (w.to_lowercase(), Species(n as u16)));
            MONSTER.iter().enumerate().rev().flat_map(of).collect()
        });
        NAMED.get(&name.to_lowercase()).copied()
    }

    /// How many there are.
    pub fn count() -> u16 {
        MONSTER.len() as u16
    }

    /// Whether the game's table gives it a flag, as `M1_FLY`.
    pub fn is(self, flag: &str) -> bool {
        self.info().flags.contains(&flag)
    }

    /// Whether nobody else teleports on a level of Gehennom it is on, not the Wizard either (`teleport.c` `noteleport_level`): a demon
    /// lord or prince.
    pub fn wards(self) -> bool {
        self.is("M2_DEMON") && (self.is("M2_LORD") || self.is("M2_PRINCE"))
    }

    /// Whether the kill of a hostile one mends the alignment of a hero, whose own is below 0 for chaotic and above it for lawful
    /// (`makemon.c` `set_malign`). One that is always hostile earns nothing to its own side, and any other of none earns only
    /// a neutral hero something.
    pub fn earns(self, hero: i8) -> bool {
        let Some(align) = self.info().align else { return true };
        let own = align.signum() == hero.signum();
        if self.is("M2_PEACEFUL") {
            true
        } else if self.is("M2_HOSTILE") {
            !own
        } else {
            own || align != 0
        }
    }
}

impl fmt::Display for Species {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.info().names[0])
    }
}

impl fmt::Debug for Species {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

macro_rules! named {
    ($of:ident $table:ident: $($name:ident)*) => {
        impl $of {
            $(pub const $name: $of = $of(line_of($table, stringify!($name)));)*
        }
        const _: () = {
            $(let _ = $of::$name;)*
        };
    };
}

named!(Kind OBJECTS:
    KATANA LONG_SWORD SILVER_SABER BATTLE_AXE CRYSKNIFE DAGGER QUARTERSTAFF MACE BOW ORCISH_DAGGER MORNING_STAR WAR_HAMMER
    DWARVISH_MATTOCK CREDIT_CARD MIRROR
    SPLINT_MAIL GRAY_DRAGON_SCALE_MAIL SILVER_DRAGON_SCALE_MAIL GREEN_DRAGON_SCALE_MAIL
    BLACK_DRAGON_SCALE_MAIL
    CLOAK_OF_MAGIC_RESISTANCE CLOAK_OF_PROTECTION OILSKIN_CLOAK SHIELD_OF_REFLECTION
    HELMET HELM_OF_BRILLIANCE HELM_OF_TELEPATHY GAUNTLETS_OF_POWER GAUNTLETS_OF_DEXTERITY SPEED_BOOTS WATER_WALKING_BOOTS IRON_SHOES
    LEVITATION_BOOTS FUMBLE_BOOTS GAUNTLETS_OF_FUMBLING HELM_OF_OPPOSITE_ALIGNMENT DUNCE_CAP
    T_SHIRT HAWAIIAN_SHIRT
    RIN_CONFLICT RIN_FREE_ACTION RIN_INCREASE_DAMAGE RIN_INVISIBILITY RIN_LEVITATION RIN_POLYMORPH RIN_POLYMORPH_CONTROL RIN_SEE_INVISIBLE RIN_SLOW_DIGESTION
    RIN_TELEPORT_CONTROL RIN_FIRE_RESISTANCE RIN_TELEPORTATION RIN_POISON_RESISTANCE
    AMULET_OF_ESP AMULET_OF_LIFE_SAVING AMULET_OF_REFLECTION AMULET_OF_MAGICAL_BREATHING AMULET_OF_YENDOR FAKE_AMULET_OF_YENDOR
    BAG_OF_HOLDING OILSKIN_SACK SACK BAG_OF_TRICKS MAGIC_LAMP OIL_LAMP PICK_AXE UNICORN_HORN BLINDFOLD TOWEL
    EXPENSIVE_CAMERA
    SKELETON_KEY
    DRUM_OF_EARTHQUAKE LEATHER_DRUM MAGIC_MARKER TALLOW_CANDLE WAX_CANDLE CRYSTAL_BALL BELL BELL_OF_OPENING CANDELABRUM_OF_INVOCATION
    CORPSE TIN EGG LEMBAS_WAFER CRAM_RATION FOOD_RATION LUMP_OF_ROYAL_JELLY
    POT_GAIN_LEVEL POT_FULL_HEALING POT_EXTRA_HEALING POT_HEALING POT_WATER POT_SEE_INVISIBLE POT_SPEED POT_LEVITATION
    POT_PARALYSIS POT_BLINDNESS POT_CONFUSION POT_RESTORE_ABILITY POT_INVISIBILITY POT_OBJECT_DETECTION
    SCR_ENCHANT_ARMOR SCR_ENCHANT_WEAPON SCR_REMOVE_CURSE SCR_TELEPORTATION SCR_GOLD_DETECTION SCR_MAGIC_MAPPING SCR_FIRE
    SCR_GENOCIDE SCR_CHARGING SCR_SCARE_MONSTER SCR_EARTH SCR_CONFUSE_MONSTER SCR_TAMING SCR_BLANK_PAPER
    SPE_BOOK_OF_THE_DEAD
    WAN_WISHING WAN_DEATH WAN_DIGGING WAN_TELEPORTATION WAN_COLD WAN_SLEEP WAN_FIRE WAN_CREATE_MONSTER WAN_STRIKING
    WAN_SPEED_MONSTER WAN_CANCELLATION WAN_POLYMORPH WAN_LIGHTNING WAN_STASIS WAN_MAKE_INVISIBLE
    LOADSTONE GOLD_PIECE BOULDER
    TOOLED_HORN FROST_HORN FIRE_HORN HORN_OF_PLENTY WOODEN_FLUTE MAGIC_FLUTE WOODEN_HARP MAGIC_HARP BUGLE WAN_OPENING
    WAN_SECRET_DOOR_DETECTION WAN_LIGHT WAN_ENLIGHTENMENT WAN_PROBING WAN_LOCKING WAN_NOTHING WAN_MAGIC_MISSILE
    CHEST LARGE_BOX ICE_BOX
);

named!(Species MONSTERS:
    WIZARD_OF_YENDOR VLAD_THE_IMPALER HIGH_CLERIC ALIGNED_CLERIC SHOPKEEPER GUARD ORACLE WATCHMAN SERGEANT LIEUTENANT CAPTAIN DWARF GHOST WRAITH
    GENETIC_ENGINEER DEATH PESTILENCE FAMINE WATER_NYMPH WOOD_NYMPH MOUNTAIN_NYMPH LEPRECHAUN AMOROUS_DEMON COCKATRICE CHICKATRICE
    GREEN_SLIME BLACK_PUDDING BROWN_PUDDING FLOATING_EYE KI_RIN MEDUSA LORD_SATO ASHIKAGA_TAKAUJI NORN LORD_SURTUR PELIAS THOTH_AMON NEFERET_THE_GREEN DARK_ONE
    LORD_CARNARVON SHAMAN_KARNOV HIPPOCRATES KING_ARTHUR GRAND_MASTER ARCH_PRIEST ORION MASTER_OF_THIEVES TWOFLOWER
    MINION_OF_HUHETOTL CHROMATIC_DRAGON CYCLOPS IXOTH MASTER_KAEN NALZOK SCORPIUS MASTER_ASSASSIN
    WHITE_UNICORN GRAY_UNICORN BLACK_UNICORN
    GIANT_EEL ELECTRIC_EEL KRAKEN LURKER_ABOVE TRAPPER PURPLE_WORM OCHRE_JELLY LICHEN GELATINOUS_CUBE GAS_SPORE
    GIANT_ANT COBRA MIND_FLAYER MASTER_MIND_FLAYER XORN LICH DEMILICH MASTER_LICH ARCH_LICH ORCUS JUIBLEX BAALZEBUB ASMODEUS DEMOGORGON YEENOGHU
    ELVEN_MONARCH MINOTAUR
);
