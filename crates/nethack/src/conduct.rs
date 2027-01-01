//! The voluntary challenges that NetHack itself keeps count of, its conducts: what a hero may swear off beside what the ruleset
//! allows, and what she does in place of that. Whether she kept to them the game alone says (`#conduct`), and one that broke what was
//! sworn is over, as if she had died.

pub mod body;

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::data::role::Role;
use crate::data::{Class, Kind, Species};
use crate::kit::{Want, Wish, want};
use crate::legs::climb;
use crate::state::{Alignment, Artifact, Bless, Item, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conduct {
    Weaponless,
    Nudist,
    Vegan,
    Vegetarian,
    Foodless,
    Atheist,
    Genocideless,
    Polyless,
    Polyselfless,
    Artiwishless,
    Petless,
}

pub struct Info {
    /// As NetHack's log calls it (`conductX` in its `xlogfile`).
    pub name: &'static str,
    /// What she does without, for whoever chooses or watches: "no weapon".
    pub says: &'static str,
    /// What she never did, once it is over: "held a weapon".
    pub never: &'static str,
    /// The words of `#conduct` that tell it is kept. The game leaves out those that a stricter one implies.
    told: &'static [&'static str],
    /// The option the game has to be started with, where it counts it in no other.
    pub option: Option<&'static str>,
}

impl Conduct {
    pub const ALL: [Conduct; 11] = [
        Conduct::Weaponless,
        Conduct::Nudist,
        Conduct::Vegan,
        Conduct::Vegetarian,
        Conduct::Foodless,
        Conduct::Atheist,
        Conduct::Genocideless,
        Conduct::Polyless,
        Conduct::Polyselfless,
        Conduct::Artiwishless,
        Conduct::Petless,
    ];

    pub fn info(self) -> Info {
        const FOODLESS: &str = "without food";
        const VEGAN: &str = "strict vegan diet";
        let (name, says, never, told, option): (_, _, _, &'static [&'static str], _) = match self {
            Conduct::Weaponless => (
                "weaponless",
                "no weapon",
                "struck with a weapon",
                &["hit with a wielded weapon"],
                None,
            ),
            Conduct::Nudist => (
                "nudist",
                "no armor",
                "wore armor",
                &["faithfully nudist"],
                Some("nudist"),
            ),
            Conduct::Vegan => (
                "vegan",
                "no animal products",
                "ate animal products",
                &[VEGAN, FOODLESS],
                None,
            ),
            Conduct::Vegetarian => (
                "vegetarian",
                "no meat",
                "ate meat",
                &["been vegetarian", VEGAN, FOODLESS],
                None,
            ),
            Conduct::Foodless => ("foodless", "no food", "ate", &[FOODLESS], None),
            Conduct::Atheist => ("atheist", "no prayer", "prayed", &["been an atheist"], None),
            Conduct::Genocideless => (
                "genocideless",
                "no genocide",
                "wiped out a kind of monster",
                &["never genocided"],
                None,
            ),
            Conduct::Polyless => (
                "polyless",
                "no polymorphed thing",
                "turned one thing into another",
                &["polymorphed an object"],
                None,
            ),
            Conduct::Polyselfless => (
                "polyselfless",
                "no other body",
                "took another body",
                &["never changed form"],
                None,
            ),
            Conduct::Artiwishless => (
                "artiwishless",
                "no wish for an artifact",
                "wished for an artifact",
                &["wished for any artifacts", "attempted no wishes"],
                None,
            ),
            Conduct::Petless => (
                "petless",
                "no pet",
                "had a pet",
                &["never had a pet"],
                Some("pettype:none"),
            ),
        };
        Info {
            name,
            says,
            never,
            told,
            option,
        }
    }

    pub fn named(name: &str) -> Option<Conduct> {
        Conduct::ALL.into_iter().find(|c| c.info().name == name)
    }
}

/// Some of them.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Conducts(u16);

impl Conducts {
    pub const fn of(all: &[Conduct]) -> Conducts {
        let (mut set, mut i) = (0, 0);
        while i < all.len() {
            set |= 1 << all[i] as u16;
            i += 1;
        }
        Conducts(set)
    }

    /// Those whose names stand in a text, with commas between them, or else the name that none has.
    pub fn read(text: &str) -> Result<Conducts, String> {
        let named = |name: &str| Conduct::named(name).ok_or_else(|| name.to_owned());
        text.split(',').map(|name| named(name.trim())).collect()
    }

    /// Those that the game says were kept, by the lines of its `#conduct`.
    pub fn kept(lines: &[String]) -> Conducts {
        let told = |c: &Conduct| {
            c.info()
                .told
                .iter()
                .any(|words| lines.iter().any(|l| l.contains(words)))
        };
        Conduct::ALL.into_iter().filter(told).collect()
    }

    pub fn has(self, c: Conduct) -> bool {
        self.0 & 1 << c as u16 != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn iter(self) -> impl Iterator<Item = Conduct> {
        Conduct::ALL.into_iter().filter(move |c| self.has(*c))
    }

    /// The same without what goes with another of them: who eats nothing eats no meat.
    pub fn strictest(self) -> impl Iterator<Item = Conduct> {
        let implied = move |c| match c {
            Conduct::Vegetarian => self.has(Conduct::Vegan) || self.has(Conduct::Foodless),
            Conduct::Vegan => self.has(Conduct::Foodless),
            _ => false,
        };
        self.iter().filter(move |c| !implied(*c))
    }

    pub fn and(self, others: Conducts) -> Conducts {
        Conducts(self.0 | others.0)
    }

    /// Those that the others lack.
    pub fn without(self, others: Conducts) -> Conducts {
        Conducts(self.0 & !others.0)
    }
}

impl FromIterator<Conduct> for Conducts {
    fn from_iter<I: IntoIterator<Item = Conduct>>(all: I) -> Conducts {
        all.into_iter()
            .fold(Conducts::default(), |set, c| set.and(Conducts::of(&[c])))
    }
}

/// Their names, as [`Conducts::read`] takes them.
impl fmt::Display for Conducts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.iter().map(|c| c.info().name).collect();
        f.write_str(&names.join(","))
    }
}

impl fmt::Debug for Conducts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

impl Serialize for Conducts {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Conducts {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Conducts, D::Error> {
        match &*String::deserialize(d)? {
            "" => Ok(Conducts::default()),
            names => {
                Conducts::read(names).map_err(|name| serde::de::Error::custom(format!("no conduct is called {name}")))
            }
        }
    }
}

/// What a hero with nothing on wishes for in place of armor, after the first of any hero's: another body ([`body`]), the map by which her
/// copies find a throne, more HP, and what turns rays and gazes away. She goes nowhere without the first [`FIRST`]. The rest comes after
/// what no leg goes without.
static BARE: [Want; 16] = [
    want(Wish::blessed(Kind::RIN_POLYMORPH_CONTROL), 1),
    want(Wish::plain(Kind::WAN_POLYMORPH), 7),
    want(Wish::blessed(Kind::SCR_MAGIC_MAPPING), 1),
    want(HEALS, 3),
    want(Wish::blessed(Kind::AMULET_OF_REFLECTION), 1),
    // Twice the moves, for 160 turns a potion.
    want(Wish::stack(3, Bless::Blessed, Kind::POT_SPEED), 6),
    want(Wish::stack(3, Bless::Uncursed, Kind::POT_INVISIBILITY), 5),
    // The Wizard goes unseen at times, and no ray finds him then: 20 copies of 100 had the Amulet stolen as they rose.
    want(Wish::stack(3, Bless::Blessed, Kind::POT_SEE_INVISIBLE), 1),
    // Nothing she wears keeps off what drains her.
    want(Wish::stack(3, Bless::Blessed, Kind::POT_GAIN_LEVEL), 3),
    // A turn and a potion give back up to 400 HP, and a turn and a charge of the wand no more than 80.
    want(HEALS, 28),
    // The Wizard's blows, which mail would stop, come till he falls.
    want(Wish::blessed(Kind::WAN_DEATH), 3),
    // A charge frees her from what has swallowed her on the Planes, and sends it away. With one wand, empty by then, most copies of the slowest
    // games stood in an air elemental till their moves were spent.
    want(Wish::blessed(Kind::WAN_TELEPORTATION), 4),
    // So many do for the pick-axe on the Plane of Earth.
    want(Wish::plain(Kind::WAN_DIGGING), 3),
    // Boulders about her, where she comes in to the Plane of Earth.
    want(Wish::stack(3, Bless::Blessed, Kind::SCR_EARTH), 1),
    // Its flash blinds whoever stands beside her on the Astral Plane.
    want(Wish::blessed(Kind::EXPENSIVE_CAMERA), 1),
    // It keeps the last potions dry on the Plane of Water.
    want(Wish::blessed(Kind::OILSKIN_SACK), 1),
];
const HEALS: Wish = Wish::stack(3, Bless::Blessed, Kind::POT_FULL_HEALING);
const FIRST: usize = 5;

/// Quest artifacts of other roles, for a hero of each side (`artilist.h`): the mirror and the card keep whoever carries them from magic,
/// and the orb and the key halve what a blow does.
static LAWFUL: [Want; 1] = [Want::one(relic(Kind::MIRROR))];
static NEUTRAL: [Want; 2] = [
    Want::one(relic(Kind::CRYSTAL_BALL)),
    Want::one(relic(Kind::CREDIT_CARD)),
];
static CHAOTIC: [Want; 1] = [Want::one(relic(Kind::SKELETON_KEY))];

const fn relic(kind: Kind) -> Wish {
    Wish {
        artifact: Some(Artifact::Quest),
        ..Wish::blessed(kind)
    }
}

/// One of a class of monsters, and a word that names all.
type Named = (&'static str, &'static str);
/// A black dragon's breath leaves nothing of a hero without a shield. Wraiths lie in the morgue of the Sanctum, on the way to the Amulet, and
/// leave it empty. In place of zombies and vampires NetHack puts anything there (`morguemon` in mkroom.c, and `makemon`): Priests, who took
/// the zombies that besiege their Quest, met trolls and golems, and needed three times as long as others.
const CROWDS: [Named; 2] = [("black dragon", "dragon"), ("wraith", "wraith")];

/// The classes that besiege the Quest of a role (`role.c`). Those that are taken anyway are left out, and so are elementals, which no
/// scroll takes. A Healer's lies in the water.
fn besiegers(role: Role) -> &'static [Named] {
    match role {
        Role::Archeologist => &[("human mummy", "mummy")],
        Role::Barbarian => &[("ogre", "ogre"), ("troll", "troll")],
        Role::Caveman | Role::Valkyrie => &[("hill giant", "giant")],
        Role::Healer => &[("giant eel", "sea monster"), ("giant rat", "rodent")],
        Role::Knight => &[("quasit", "imp"), ("ochre jelly", "jelly")],
        Role::Rogue => &[("guardian naga", "naga")],
        Role::Ranger | Role::Tourist => &[("forest centaur", "centaur"), ("giant spider", "arachnid")],
        Role::Samurai => &[("wolf", "dog")],
        Role::Wizard => &[("vampire bat", "bat")],
        Role::Monk | Role::Priest => &[],
    }
}

impl State {
    pub fn swore(&self, c: Conduct) -> bool {
        self.sworn.has(c)
    }

    /// What she wishes for in place of what she swore off: what she goes nowhere without, and what comes later.
    pub fn instead(&self) -> (&'static [Want], &'static [Want]) {
        if self.swore(Conduct::Nudist) {
            BARE.split_at(FIRST)
        } else {
            (&[], &[])
        }
    }

    /// The artifacts she wishes for in place of a cloak and mail. Nobody is granted that of the own Quest, and the first touch of any other
    /// burns, by 40 HP at the most.
    pub fn relics(&self) -> impl Iterator<Item = &'static Want> {
        const BURNS: i32 = 40;
        let all: &[Want] = match self.hero.alignment {
            Alignment::Lawful => &LAWFUL,
            Alignment::Neutral => &NEUTRAL,
            Alignment::Chaotic => &CHAOTIC,
        };
        let role = self.hero.role;
        let grants = move |kind: Kind| match kind {
            Kind::MIRROR => role != Role::Knight,
            Kind::CREDIT_CARD => role != Role::Tourist,
            Kind::SKELETON_KEY => role != Role::Rogue,
            _ => role != Role::Valkyrie,
        };
        // There is one of each in the dungeon. A Barbarian was given a plain card for every wish, and asked for the other for 200 s.
        let left = !self.wishes.vain.contains(&Artifact::Quest);
        let bears = self.swore(Conduct::Nudist) && self.hero.hp > BURNS && left;
        all.iter().filter(move |w| bears && grants(w.wish.kind))
    }

    /// Whether a thing guards her for as long as it is out of the bag.
    pub fn guards(&self, i: &Item) -> bool {
        self.swore(Conduct::Nudist) && i.guards()
    }

    /// What she wishes for first in place of all meals: with it on, the food in her at the start lasts for some 4,000 turns.
    pub fn fasts(&self) -> Option<&'static Want> {
        static SLOW: Want = Want::one(Wish::blessed(Kind::RIN_SLOW_DIGESTION));
        self.swore(Conduct::Foodless).then_some(&SLOW)
    }

    /// Whether what a wish asks for is good for nothing but what she swore off.
    pub fn forswears(&self, w: &Wish) -> bool {
        let swore = |c| self.swore(c);
        match (w.kind, w.kind.class()) {
            (Kind::RIN_POLYMORPH_CONTROL | Kind::WAN_POLYMORPH, _) => swore(Conduct::Polyselfless),
            (Kind::SCR_GENOCIDE, _) => swore(Conduct::Genocideless),
            (_, Class::Armor) => swore(Conduct::Nudist),
            (_, Class::Food) => swore(Conduct::Foodless),
            (_, Class::Weapon) if swore(Conduct::Weaponless) => true,
            _ => w.artifact.is_some() && swore(Conduct::Artiwishless),
        }
    }

    /// The weapon, or the tool that counts as one, that a hero who strikes with none has to lay down before she strikes.
    pub fn lays_down(&self) -> Option<&Item> {
        let counts = |i: &&Item| i.kind.class() == Class::Weapon || i.kind.digs() || i.kind == Kind::UNICORN_HORN;
        let wielded = self.pack.wielded().filter(|_| self.swore(Conduct::Weaponless));
        wielded.filter(counts)
    }

    /// Whether it did its work, and only weighs her down on the way up. A pick-axe also strikes the blow that ends it all, where she steps
    /// onto what she did not see.
    pub fn is_done_with(&self, i: &Item) -> bool {
        /// A zap opens some eight squares, and the way there bends.
        const EARTH: u32 = 14;
        self.invoked()
            && match i.kind {
                Kind::BELL_OF_OPENING | Kind::CANDELABRUM_OF_INVOCATION => true,
                // Blessed, it makes peace with the undead of Orcus' town, and is laid down above that.
                Kind::SPE_BOOK_OF_THE_DEAD => i.bless != Bless::Blessed || !climb::town_ahead(self),
                Kind::DRUM_OF_EARTHQUAKE => self.swore(Conduct::Nudist),
                k if k.digs() => {
                    let zaps = self.pack.charges(Kind::WAN_DIGGING);
                    self.swore(Conduct::Weaponless) && !i.cursed() && zaps >= EARTH
                }
                _ => false,
            }
    }

    /// What more one who wears nothing takes out of the game, by a word for each.
    pub fn takes_besiegers(&self) -> impl Iterator<Item = &'static str> {
        let all = CROWDS.iter().chain(besiegers(self.hero.role));
        let all = all.filter(|_| self.swore(Conduct::Nudist));
        let gone = |one: &str| Species::named(one).is_none_or(|s| self.hero.genocided.contains(&s));
        all.filter(move |(one, _)| !gone(one)).map(|(_, word)| *word)
    }

    /// Whom to eat of against turning to stone.
    pub fn unstoner(&self) -> &'static str {
        if [Conduct::Vegan, Conduct::Vegetarian].iter().any(|c| self.swore(*c)) {
            "acid blob"
        } else {
            "lizard"
        }
    }
}
