//! What the route asks of each class of hero. A class has a row once a line has played it.

use serde::{Deserialize, Serialize};

use crate::data::Species;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Role {
    #[default]
    Samurai,
    Valkyrie,
    Barbarian,
    Wizard,
    Healer,
    Archeologist,
    Knight,
    Tourist,
    Priest,
    Caveman,
    Ranger,
    Rogue,
    Monk,
}

pub struct Info {
    pub name: &'static str,
    /// The races it may be of, each with the alignments they go with (`role.c`).
    pub born: &'static [(&'static str, &'static str)],
    pub genders: &'static [&'static str],
    /// Who lets the hero into its Quest.
    pub leader: Species,
    /// Who holds the Bell, and the role's own artifact with it, by a part of its name.
    pub nemesis: Species,
    /// What the game says as he dies, seen or not (`dat/quest.lua`).
    pub dies: &'static str,
    pub relic: &'static str,
}

static SAMURAI: Info = Info {
    name: "Samurai",
    born: &[("human", "lawful")],
    genders: &["male", "female"],
    leader: Species::LORD_SATO,
    nemesis: Species::ASHIKAGA_TAKAUJI,
    dies: "Your healing skills tell you",
    relic: "Tsurugi of Muramasa",
};

/// She starts in a small shield, which the wished one replaces, and is Fast only from level 7.
static VALKYRIE: Info = Info {
    name: "Valkyrie",
    born: &[("human", "lawful"), ("human", "neutral"), ("dwarf", "lawful")],
    genders: &["female"],
    leader: Species::NORN,
    nemesis: Species::LORD_SURTUR,
    dies: "A look of surprise and horror",
    relic: "Orb of Fate",
};

/// He starts with both hands on his weapon, so no shield goes on till the wished one is in hand.
static BARBARIAN: Info = Info {
    name: "Barbarian",
    born: &[("human", "neutral"), ("human", "chaotic"), ("orc", "chaotic")],
    genders: &["male", "female"],
    leader: Species::PELIAS,
    nemesis: Species::THOTH_AMON,
    dies: "utters a last curse at you",
    relic: "Heart of Ahriman",
};

/// He starts with 12 HP, a cloak of magic resistance, and both hands on a quarterstaff. His leader is behind two hidden doors.
static WIZARD: Info = Info {
    name: "Wizard",
    born: &[
        ("human", "neutral"),
        ("human", "chaotic"),
        ("elf", "chaotic"),
        ("gnome", "neutral"),
        ("orc", "chaotic"),
    ],
    genders: &["male", "female"],
    leader: Species::NEFERET_THE_GREEN,
    nemesis: Species::DARK_ONE,
    dies: "body begins to shrivel",
    relic: "Eye of the Aethiopica",
};

static HEALER: Info = Info {
    name: "Healer",
    born: &[("human", "neutral"), ("gnome", "neutral")],
    genders: &["male", "female"],
    leader: Species::HIPPOCRATES,
    nemesis: Species::CYCLOPS,
    dies: "The battered body of",
    relic: "Staff of Aesculapius",
};

static ARCHEOLOGIST: Info = Info {
    name: "Archeologist",
    born: &[
        ("human", "lawful"),
        ("human", "neutral"),
        ("dwarf", "lawful"),
        ("gnome", "neutral"),
    ],
    genders: &["male", "female"],
    leader: Species::LORD_CARNARVON,
    nemesis: Species::MINION_OF_HUHETOTL,
    dies: "dissipates in a cloud",
    relic: "Orb of Detection",
};

static KNIGHT: Info = Info {
    name: "Knight",
    born: &[("human", "lawful")],
    genders: &["male", "female"],
    leader: Species::KING_ARTHUR,
    nemesis: Species::IXOTH,
    dies: "blood gushing from",
    relic: "Magic Mirror of Merlin",
};

static TOURIST: Info = Info {
    name: "Tourist",
    born: &[("human", "neutral")],
    genders: &["male", "female"],
    leader: Species::TWOFLOWER,
    nemesis: Species::MASTER_OF_THIEVES,
    dies: "body buckles",
    relic: "Platinum Yendorian Express Card",
};

static PRIEST: Info = Info {
    name: "Priest",
    born: &[
        ("human", "lawful"),
        ("human", "neutral"),
        ("human", "chaotic"),
        ("elf", "chaotic"),
    ],
    genders: &["male", "female"],
    leader: Species::ARCH_PRIEST,
    nemesis: Species::NALZOK,
    dies: "a wrenching shift in the ether",
    relic: "Mitre of Holiness",
};

static CAVEMAN: Info = Info {
    name: "Caveman",
    born: &[
        ("human", "lawful"),
        ("human", "neutral"),
        ("dwarf", "lawful"),
        ("gnome", "neutral"),
    ],
    genders: &["male", "female"],
    leader: Species::SHAMAN_KARNOV,
    nemesis: Species::CHROMATIC_DRAGON,
    dies: "her heads flailing",
    relic: "Sceptre of Might",
};

static RANGER: Info = Info {
    name: "Ranger",
    born: &[
        ("human", "neutral"),
        ("human", "chaotic"),
        ("elf", "chaotic"),
        ("gnome", "neutral"),
        ("orc", "chaotic"),
    ],
    genders: &["male", "female"],
    leader: Species::ORION,
    nemesis: Species::SCORPIUS,
    dies: "collapses to the ground, cursing you",
    relic: "Longbow of Diana",
};

/// The stairs of his Quest's first level are at one of four places, and mimics at the others.
static ROGUE: Info = Info {
    name: "Rogue",
    born: &[("human", "chaotic"), ("orc", "chaotic")],
    genders: &["male", "female"],
    leader: Species::MASTER_OF_THIEVES,
    nemesis: Species::MASTER_ASSASSIN,
    dies: "I know what you are thinking",
    relic: "Master Key of Thievery",
};

static MONK: Info = Info {
    name: "Monk",
    born: &[("human", "lawful"), ("human", "neutral"), ("human", "chaotic")],
    genders: &["male", "female"],
    leader: Species::GRAND_MASTER,
    nemesis: Species::MASTER_KAEN,
    dies: "You have only defeated this mortal body",
    relic: "Eyes of the Overworld",
};

impl Role {
    pub const ALL: [Role; 13] = [
        Role::Samurai,
        Role::Valkyrie,
        Role::Barbarian,
        Role::Wizard,
        Role::Healer,
        Role::Archeologist,
        Role::Knight,
        Role::Tourist,
        Role::Priest,
        Role::Caveman,
        Role::Ranger,
        Role::Rogue,
        Role::Monk,
    ];

    pub fn info(self) -> &'static Info {
        match self {
            Role::Samurai => &SAMURAI,
            Role::Valkyrie => &VALKYRIE,
            Role::Barbarian => &BARBARIAN,
            Role::Wizard => &WIZARD,
            Role::Healer => &HEALER,
            Role::Archeologist => &ARCHEOLOGIST,
            Role::Knight => &KNIGHT,
            Role::Tourist => &TOURIST,
            Role::Priest => &PRIEST,
            Role::Caveman => &CAVEMAN,
            Role::Ranger => &RANGER,
            Role::Rogue => &ROGUE,
            Role::Monk => &MONK,
        }
    }

    /// How NetHack's files name its Quest's levels, as `Sam` in `Sam-goal`.
    pub fn code(self) -> &'static str {
        &self.info().name[..3]
    }

    /// The role of a name, a woman's own among them.
    pub fn named(name: &str) -> Option<Role> {
        let name = match name {
            "Priestess" => "Priest",
            "Cavewoman" => "Caveman",
            name => name,
        };
        Role::ALL.into_iter().find(|r| r.info().name.eq_ignore_ascii_case(name))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Race {
    #[default]
    Human,
    Elf,
    Dwarf,
    Gnome,
    Orc,
}

impl Race {
    /// Whether a monster is of it, as eating one, offering one and genocide have it.
    pub fn owns(self, s: Species) -> bool {
        s.is(match self {
            Race::Human => "M2_HUMAN",
            Race::Elf => "M2_ELF",
            Race::Dwarf => "M2_DWARF",
            Race::Gnome => "M2_GNOME",
            Race::Orc => "M2_ORC",
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Gender {
    #[default]
    Male,
    Female,
}
