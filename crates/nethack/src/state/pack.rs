//! What the hero holds, in the pack and in the bag. An item's kind, its blessing and its charges are what the hero has learned of
//! them, and until then what it takes them for: by the words it was wished for with, by what looked the same before, by its own
//! count of uses, or by what such a thing comes with.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::data::role::Role;
use crate::data::{Class, Kind, Slot, Species};
use crate::proto::seen::Thing;
use crate::state::Prop;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pack {
    /// In the pack's order.
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// The game's own number for it, which it keeps as its letter changes.
    pub id: u32,
    /// None in a container.
    pub letter: Option<char>,
    /// One that stands for its class ([`Kind::is_unknown`]) until the hero knows better.
    pub kind: Kind,
    /// How its kind looks in this game, if in no other: "smoky".
    pub look: String,
    pub count: u32,
    /// As far as the hero knows, like the next.
    pub bless: Bless,
    /// Its enchantment, its charges, or the candles on it.
    pub spe: i16,
    /// How badly it has rusted, burnt or rotted.
    pub eroded: u8,
    pub greased: bool,
    pub lit: bool,
    pub artifact: Option<Artifact>,
    /// Of a corpse, a tin or an egg.
    pub of: Option<Species>,
    pub worn: Worn,
    /// As the hero sees it.
    pub name: String,
    pub contents: Vec<Item>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Bless {
    Cursed,
    #[default]
    Uncursed,
    Blessed,
}

/// The artifacts the route holds. Any other is [`Artifact::Other`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Artifact {
    Excalibur,
    Grayswandir,
    FrostBrand,
    /// The one a role's Quest is for, taken from its nemesis. While it is carried Luck does not time out.
    Quest,
    Other,
}

impl Artifact {
    /// The game's name for one that is wished for.
    pub fn name(self) -> Option<&'static str> {
        match self {
            Artifact::Excalibur => Some("Excalibur"),
            Artifact::Grayswandir => Some("Grayswandir"),
            Artifact::FrostBrand => Some("Frost Brand"),
            Artifact::Quest | Artifact::Other => None,
        }
    }
}

/// Where an item is worn or wielded, by the game's bits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worn(pub u32);

impl Worn {
    pub const ARMOR: Worn = Worn(0x7f);
    pub const WIELDED: Worn = Worn(0x100);
    pub const QUIVERED: Worn = Worn(0x200);
    pub const ALTERNATE: Worn = Worn(0x400);
    pub const AMULET: Worn = Worn(0x1_0000);
    pub const LEFT_RING: Worn = Worn(0x2_0000);
    pub const RIGHT_RING: Worn = Worn(0x4_0000);
    /// Armor, amulets, rings and what covers the eyes: what gives its property.
    pub const ON: Worn = Worn(0xf_007f);

    pub fn has(self, any: Worn) -> bool {
        self.0 & any.0 != 0
    }
}

impl Item {
    /// Whether it is a candle, of wax or of tallow. One the hero never told apart is only called that.
    pub fn candle(&self) -> bool {
        let plain = self.kind.is_unknown() && self.name.contains("candle") && !self.name.contains("candelabrum");
        plain || matches!(self.kind, Kind::WAX_CANDLE | Kind::TALLOW_CANDLE)
    }

    /// Whether it looks like the Amulet and has not shown yet that it is of plastic. One offered on the hero's own altar did, was
    /// taken for the real one again and offered again, and that god killed every copy that came there, set after set.
    pub fn may_be_amulet(&self) -> bool {
        self.look == "Amulet of Yendor" && self.kind != Kind::FAKE_AMULET_OF_YENDOR
    }

    /// Reads one, taken for `held` where the game has not told the hero of it.
    fn read(o: Thing, held: &impl Fn(&Thing) -> Held) -> Item {
        let taken = held(&o);
        let bless = o.bless.map_or(taken.bless, |b| match b {
            ..0 => Bless::Cursed,
            0 => Bless::Uncursed,
            1.. => Bless::Blessed,
        });
        let spe = o.spe.or(candles(&o)).unwrap_or(taken.spe);
        let artifact = o.artifact().map(artifact);
        // Their old letters stay on them, and may be another item's now.
        let inside = |c: &Thing| Item {
            letter: None,
            ..Item::read(c.clone(), held)
        };
        let contents = o.contents.iter().map(inside).collect();
        Item {
            id: o.n,
            letter: o.letter,
            kind: taken.kind,
            look: o.looks().to_owned(),
            count: o.quan,
            bless,
            spe,
            eroded: o.erode.max(o.erode2),
            greased: o.greased != 0,
            lit: o.lit != 0,
            artifact,
            of: o.of.filter(|_| o.kind == Some(Kind::CORPSE)),
            worn: Worn(o.worn),
            name: o.name,
            contents,
        }
    }

    pub fn is(&self, kind: Kind, bless: Bless) -> bool {
        self.kind == kind && self.bless == bless
    }

    pub fn cursed(&self) -> bool {
        self.bless == Bless::Cursed
    }

    /// What its kind goes by in [`Dungeon::looks`](crate::map::Dungeon).
    pub fn known_by(&self) -> String {
        look_of(self.kind.class(), &self.look)
    }

    /// Whether it is a potion that looks smoky, which may hold a djinni whatever its kind.
    pub fn smoky(&self) -> bool {
        self.look == "smoky" && self.kind.class() == Class::Potion
    }

    /// Whether `o` looks to be one of the same.
    pub(super) fn same(&self, o: &Thing) -> bool {
        self.kind.class() == o.class() && self.look == o.looks() && o.kind.is_none_or(|k| k == self.kind)
    }

    /// Whether a djinni may come out of it. Cursed potions of gain level are the climb's, even smoky ones.
    pub fn djinni(&self) -> bool {
        self.smoky() && !self.is(Kind::POT_GAIN_LEVEL, Bless::Cursed)
    }

    /// Whether it is a Quest's artifact that guards whoever carries it, from magic or from blows.
    pub fn guards(&self) -> bool {
        const KINDS: [Kind; 4] = [Kind::MIRROR, Kind::CREDIT_CARD, Kind::CRYSTAL_BALL, Kind::SKELETON_KEY];
        self.artifact == Some(Artifact::Quest) && KINDS.contains(&self.kind)
    }

    /// Whether it is a Quest's artifact that keeps magic off and is light enough to go up with (`artilist.h`): one in its owner's pack, the Eyes and the
    /// Eye worn, and the Sceptre in hand. With the Orb of Detection, which weighs 150, no tengu climbs a stair.
    pub fn wards(&self) -> bool {
        const RELICS: [&str; 5] = [
            "Magic Mirror of Merlin",
            "Platinum Yendorian Express Card",
            "Eyes of the Overworld",
            "Eye of the Aethiopica",
            "Sceptre of Might",
        ];
        self.artifact == Some(Artifact::Quest) && RELICS.iter().any(|r| self.name.contains(r))
    }

    /// Whether it is the Master Key of Thievery, which gives whoever carries it the say where he teleports to.
    fn steers(&self) -> bool {
        self.artifact == Some(Artifact::Quest) && self.kind == Kind::SKELETON_KEY
    }

    /// Whether it keeps magic from whoever carries it.
    pub fn stops_magic(&self) -> bool {
        // The Orb of Detection does, and the Orb of Fate does not.
        let orb = || self.kind == Kind::CRYSTAL_BALL && self.name.contains("Detection");
        self.guards() && (matches!(self.kind, Kind::MIRROR | Kind::CREDIT_CARD) || orb())
    }

    /// Whether it is a wand of speed monster with a charge left, which makes its hero very fast for 50 to 74 turns (`zap.c` `zapyourself`).
    pub fn quickens(&self) -> bool {
        self.kind == Kind::WAN_SPEED_MONSTER && self.spe > 0
    }

    /// Whether it is on the hero and gives what it gives.
    pub fn on(&self) -> bool {
        self.worn.has(Worn::ON)
    }

    /// Whether a blow with it is one with iron (`objects.h`): not with what is of wood, bone, silver or leather, nor with what is meant to be thrown or
    /// shot (`uhitm.c` `hmon_hitmon_splitmon`).
    pub fn iron(&self) -> bool {
        const OTHERS: [&str; 15] = [
            "boomerang",
            "worm tooth",
            "crysknife",
            "club",
            "rubber hose",
            "quarterstaff",
            "bullwhip",
            "bow",
            "yumi",
            "sling",
            "arrow",
            "crossbow bolt",
            "dart",
            "shuriken",
            "ya",
        ];
        let name = self.kind.info().name;
        let other =
            ["elven ", "silver "].iter().any(|w| name.starts_with(w)) || OTHERS.iter().any(|w| name.ends_with(w));
        self.kind.digs() || self.kind.class() == Class::Weapon && !other
    }

    /// Whether it is the ring that is of silver in this game: what a ring is made of goes with its look (`o_init.c` `shuffle`).
    pub fn silver_ring(&self) -> bool {
        self.kind.class() == Class::Ring && self.look == "silver"
    }

    /// Whether it is a ring of metal, as 11 of the 28 looks are (`objects.h`).
    pub fn metal_ring(&self) -> bool {
        const METAL: [&str; 11] = [
            "brass",
            "bronze",
            "copper",
            "engagement",
            "gold",
            "iron",
            "shiny",
            "silver",
            "steel",
            "twisted",
            "wire",
        ];
        self.kind.class() == Class::Ring && METAL.contains(&self.look.as_str())
    }

    /// The first kind of armor that looks as this does, where the hero does not know what it is: gloves are gloves whatever they do.
    fn likely(&self) -> Kind {
        let alike = |k: &Kind| k.class() == Class::Armor && k.info().look == self.look;
        let hidden = self.kind.is_unknown() && self.kind.class() == Class::Armor;
        let like = || Kind::all().find(alike);
        hidden.then(like).flatten().unwrap_or(self.kind)
    }

    /// Where on the body it goes.
    pub fn slot(&self) -> Option<Slot> {
        self.likely().info().slot
    }

    /// What it takes off AC as it is.
    pub fn ac(&self) -> i32 {
        let worn_away = i32::from(self.eroded).min(self.base_ac());
        self.ac_new() - worn_away
    }

    /// The same, were it not rusted, burnt or rotted.
    pub fn ac_new(&self) -> i32 {
        if self.likely().info().class != Class::Armor {
            return 0;
        }
        self.base_ac() + i32::from(self.spe)
    }

    /// Whether it is armor that keeps magic off whoever wears it.
    pub fn shields_magic(&self) -> bool {
        self.kind.class() == Class::Armor && self.kind.gives(Prop::MagicResistance)
    }

    /// What it would be good for as new, and more than any points for what keeps magic off: a Wizard whose cloak did that lost it for a mithril-coat, and
    /// nothing told him that he was robbed.
    pub fn dear(&self) -> i32 {
        const MAGIC: i32 = 10;
        self.ac_new() + if self.shields_magic() { MAGIC } else { 0 }
    }

    /// What one of its kind takes off, with no enchantment.
    fn base_ac(&self) -> i32 {
        let info = self.likely().info();
        if info.class != Class::Armor {
            return 0;
        }
        // The looks of cloaks change places each game, and all but one of them takes off 1.
        let untold = self.kind.is_unknown() && self.likely().shuffled();
        if untold { 1 } else { i32::from(info.ac) }
    }

    /// What the kinds that may look like this weigh, the middle one of them: all horns weigh the same, and of four pairs of gloves three do. A Caveman
    /// with a horn and a pair of gloves that counted for nothing took himself for 596, and at 625 went through no gap.
    fn weighs_like(&self) -> u32 {
        let class = self.kind.class();
        let alike = Kind::all().filter(|k| k.class() == class && k.may_look(&self.look));
        let mut weights: Vec<u16> = alike.map(|k| k.info().weight).collect();
        weights.sort_unstable();
        weights.get(weights.len() / 2).copied().map_or(0, u32::from)
    }

    pub fn weight(&self) -> u32 {
        // A gray stone whose kind is not told, as flint is not, weighs 10 where it is no loadstone.
        let gray = self.kind.info().name == "generic gem" && self.name.contains(" stone");
        // All of one of these classes weigh the same, or nearly.
        let each = match self.kind.class() {
            _ if gray => 10,
            Class::Potion | Class::Amulet if self.kind.is_unknown() => 20,
            Class::Spellbook if self.kind.is_unknown() => 50,
            Class::Wand if self.kind.is_unknown() => 7,
            Class::Scroll if self.kind.is_unknown() => 5,
            Class::Ring if self.kind.is_unknown() => 3,
            Class::Tool | Class::Armor if self.kind.is_unknown() => self.weighs_like(),
            _ => u32::from(self.kind.info().weight),
        };
        let held: u32 = self.contents.iter().map(Item::weight).sum();
        let held = match (self.kind, self.bless) {
            (Kind::BAG_OF_HOLDING, Bless::Blessed) => held.div_ceil(4),
            (Kind::BAG_OF_HOLDING, Bless::Uncursed) => held.div_ceil(2),
            (Kind::BAG_OF_HOLDING, Bless::Cursed) => held * 2,
            _ => held,
        };
        if self.kind == Kind::GOLD_PIECE {
            self.count.div_ceil(100)
        } else {
            each * self.count + held
        }
    }
}

/// What the hero takes a thing for that the game has not told it all of.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Held {
    pub kind: Kind,
    pub bless: Bless,
    pub spe: i16,
}

impl Held {
    /// What a thing of a kind comes with, for one that was found.
    pub fn found(kind: Kind) -> Held {
        /// A wand that is aimed comes with 4 to 8 charges (`mkobj.c`).
        const WAND: i16 = 6;
        Held {
            kind,
            bless: Bless::Uncursed,
            spe: match kind {
                Kind::WAN_WISHING => 1,
                // A hero that counts on its last one for Vlad counts on the least there may be.
                Kind::WAN_POLYMORPH => 4,
                Kind::BELL_OF_OPENING => 3,
                Kind::DRUM_OF_EARTHQUAKE => 4,
                k if k.class() == Class::Wand => WAND,
                _ => 0,
            },
        }
    }
}

fn artifact(name: &str) -> Artifact {
    match name {
        "Excalibur" => Artifact::Excalibur,
        "Grayswandir" => Artifact::Grayswandir,
        "Frost Brand" => Artifact::FrostBrand,
        a if Role::ALL.iter().any(|r| a.contains(r.info().relic)) => Artifact::Quest,
        _ => Artifact::Other,
    }
}

/// What a class of things that look alike is known by.
pub fn look_of(class: Class, look: &str) -> String {
    format!("{class:?} {look}")
}

/// The candles on the Candelabrum: "candelabrum (7 of 7 candles attached)".
fn candles(o: &Thing) -> Option<i16> {
    let on = || o.name.split_once(" of 7 candle")?.0.rsplit('(').next()?.parse().ok();
    (o.looks() == "candelabrum").then(|| on().unwrap_or(0))
}

/// A wish whose thing has not come yet. One too heavy for the pack falls to the floor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wished {
    words: String,
    /// The kind asked for, unless by a look alone.
    kind: Option<Kind>,
    held: Bless,
    /// Whether the step that is played now asked for it.
    now: bool,
    /// The letters of what came with that step, as the game told of them.
    #[serde(default)]
    pub came: Vec<char>,
}

impl Wished {
    /// Below 0 Luck what is not asked for cursed comes so all the same (`objnam.c`).
    pub fn new(words: &str, luck: i8) -> Wished {
        let has = |w: &str| words.split(' ').any(|x| x == w);
        Wished {
            kind: Kind::asked(words).filter(|_| !words.contains("smoky")),
            words: words.to_owned(),
            held: match () {
                _ if luck < 0 || has("cursed") => Bless::Cursed,
                _ if has("blessed") => Bless::Blessed,
                _ => Bless::Uncursed,
            },
            now: true,
            came: Vec::new(),
        }
    }

    /// Whether the step that is played now asked for it.
    pub fn now(&self) -> bool {
        self.now
    }

    /// Another step is played, and what comes with that may be something else.
    pub fn waits(&mut self) {
        self.now = false;
    }

    /// Whether it may be what was wished for: `known` is its kind, as far as the hero knows without that.
    fn is(&self, o: &Thing, known: Option<Kind>) -> bool {
        let alike = |a: &str, b: &str| a.to_lowercase().contains(&b.to_lowercase());
        let smoky = o.looks() == "smoky" && self.words.contains("smoky");
        let looks = |k: Kind| k.class() == o.class() && (o.looks().is_empty() || k.may_look(o.looks()));
        let asked = self.kind.is_some_and(|k| known.map_or(looks(k), |known| known == k));
        smoky || asked || o.artifact().is_some_and(|a| alike(&self.words, a))
    }

    /// Whether something else came before it with the wish. The Amulet grants one as the hero takes it, and then the rest of what the high
    /// priest had comes too: a Caveman put on what he took for an amulet of magical breathing, and 23 lines of his were strangled by it.
    fn after(&self, o: &Thing, new: &[char]) -> bool {
        let first = self.came.iter().find(|l| new.contains(l));
        self.now && first.is_some_and(|l| Some(*l) != o.letter)
    }
}

impl Pack {
    /// The ring that does its work under a curse too, and is never asked for off. A Ranger whose Quest's nemesis had cursed it died with six charges
    /// of polymorph.
    pub const STAYS: Kind = Kind::RIN_POLYMORPH_CONTROL;

    /// Reads the pack that comes after `self`. A thing keeps its number, and what the hero took it for. A new one was wished
    /// for, or split off a stack. What a look stands for is in `looks`, as far as the hero has learned. One that `fishes` for wishes has what it
    /// rises by from there, and one that doesn't makes it out of water.
    pub fn next(
        &self,
        items: Vec<Thing>,
        robbed: &[Item],
        wished: &mut Option<Wished>,
        looks: &BTreeMap<String, Kind>,
        fishes: bool,
    ) -> Pack {
        fn counts(items: &[Thing], into: &mut BTreeMap<u32, u32>) {
            for o in items {
                into.insert(o.n, o.quan);
                counts(&o.contents, into);
            }
        }
        let mut now = BTreeMap::new();
        counts(&items, &mut now);
        let may = |o: &&Thing| wished.as_ref().is_some_and(|w| w.is(o, o.kind));
        let new = items.iter().filter(|o| self.all().all(|i| i.id != o.n)).filter(may);
        let new: Vec<char> = new.filter_map(|o| o.letter).collect();
        let granted = std::cell::Cell::new(false);
        let held = |o: &Thing| {
            // What a thief had is what it was.
            let back = robbed.iter().flat_map(|i| std::iter::once(i).chain(&i.contents));
            let learned = || looks.get(&look_of(o.class(), o.looks())).copied();
            let told = o.kind.or_else(learned);
            let told = told.or_else(|| Kind::of_look(o.class(), o.looks()));
            // The game tells a gray stone's curse as it will not let go of it, and only a loadstone clings.
            let gray = o.class() == Class::Gem && o.looks() == "gray" && o.art.is_none();
            let clings = gray && o.bless.is_some_and(|b| b < 0);
            let told = told.or(clings.then_some(Kind::LOADSTONE));
            let split = |i: &&Item| i.same(o) && now.get(&i.id).copied().unwrap_or(0) + o.quan <= i.count;
            let old = self.all().chain(back).find(|i| i.id == o.n);
            // What comes as it is asked for is that, whatever its look was taken for. A scroll found in a chest was taken for a wish
            // that was still to come, and a Wizard then wished for scrolls of that look 60 times over and counted none.
            // One that fell to the floor is still to come, but under the look that its kind is known by. A Samurai took each unknown scroll for the one of
            // teleportation that his full pack had let fall, remove curse too: 247 sets of copies made that and never read it.
            let other = |w: &Wished| !w.now && told.is_none() && looks.values().any(|k| Some(*k) == w.kind);
            let is = |w: &&Wished| w.is(o, if w.now { o.kind } else { told }) && !other(w);
            let kind = |w: &Wished| {
                if w.now {
                    o.kind.or(w.kind).or(told)
                } else {
                    told.or(w.kind)
                }
            };
            // Only what is blessed or cursed alike joins a stack, so what the wish brought tells of all of it.
            let joined = |old: &&Item| o.quan > old.count;
            let came = old.filter(joined).and(wished.as_ref()).filter(is);
            // So does one of them that the hero knows more of, as it or some of it goes into the other. Scrolls wished for cursed joined
            // some that a bag held as sound, and a Ranger wished for them 350 times more. A Samurai took one of hers out of the bag to
            // a found one, and her line and six forks stood below Vlad's Tower with no scroll they knew for cursed.
            let into = |old: &Item, y: &&Item| {
                let left = y.count.saturating_sub(now.get(&y.id).copied().unwrap_or(0));
                let joins = y.id != old.id && left > 0 && old.count + left <= o.quan;
                // What is cursed joins nothing that is blessed.
                joins && y.same(o) && y.bless != Bless::Uncursed && old.bless == Bless::Uncursed
            };
            // Water washed its look off. So does a thief that the hero does not see, but not in the pack. What the game names is what it says: a
            // Caveman's 57 cursed potions of gain level had no look for a moment. Taken for water, they had lost their curse, and he climbed
            // Gehennom on foot till his time was up.
            let blank = Kind::soaked(o.class());
            let named = o.kind.is_some_and(|k| Some(k) != blank);
            let washed = |i: &Item| i.id == o.n && !i.look.is_empty() && o.looks().is_empty() && !named;
            if self.all().any(washed)
                && let Some(blank) = blank
            {
                return Held::found(blank);
            }
            // One that it took blind has no look, and comes as another thing once it sees that. A Rogue forgot so that his last wish, one scroll
            // of teleportation, was cursed, and went down to Vlad without the Bell.
            let seen = |i: &&Item| {
                let there = i.letter.is_some() && i.letter == o.letter && !now.contains_key(&i.id);
                there && i.look.is_empty() && !o.looks().is_empty() && i.kind.class() == o.class() && i.count == o.quan
            };
            if let Some(old) = old.or_else(|| self.all().find(split)).or_else(|| self.all().find(seen)) {
                granted.set(granted.get() || came.is_some());
                return Held {
                    kind: came.map_or(told, kind).unwrap_or(old.kind),
                    bless: match (came, self.all().find(|y| into(old, y))) {
                        (Some(w), _) => w.held,
                        (None, Some(other)) => other.bless,
                        (None, None) => old.bless,
                    },
                    spe: old.spe,
                };
            }
            let mut found = Held::found(told.unwrap_or(Kind::unknown(o.class())));
            // Nobody finds more than a few of these: so many are what she wished for to rise by, under another number. In 5 of 1,194 recorded
            // games she took them for others then, which lift nobody.
            const FEW: u32 = 8;
            if fishes && found.kind == Kind::POT_GAIN_LEVEL && o.quan > FEW {
                found.bless = Bless::Cursed;
            }
            match wished.as_ref().filter(is).filter(|w| !w.after(o, &new)) {
                Some(w) => {
                    granted.set(true);
                    let found = kind(w).map_or(found, Held::found);
                    Held { bless: w.held, ..found }
                }
                // Each lies blessed on its Quest's last level (`Sam-goal.lua` and the others).
                None if o.artifact().map(artifact) == Some(Artifact::Quest) => Held {
                    bless: Bless::Blessed,
                    ..found
                },
                None => found,
            }
        };
        let items = items.into_iter().map(|o| Item::read(o, &held)).collect();
        if granted.get() {
            *wished = None;
        }
        Pack { items }
    }

    /// Tells the Amulet from its imitations, which look the same: the game says when the hero takes it (`took`), and it is the one
    /// the hero did not hold before. It goes into no bag, so what lies in one is of plastic. So is what a thief leaves: a Barbarian took
    /// that for hers, climbed 22 levels with it, and left the dungeon by its stairs.
    pub fn with_amulet(mut self, took: bool, before: &Pack, robbed: &[Item]) -> Pack {
        let bagged = self.items.iter_mut().flat_map(|i| &mut i.contents);
        bagged
            .filter(|i| i.may_be_amulet())
            .for_each(|i| i.kind = Kind::FAKE_AMULET_OF_YENDOR);
        let real = |i: &Item| i.kind == Kind::AMULET_OF_YENDOR;
        let gone = |i: &&Item| self.all().all(|n| n.id != i.id);
        let stolen = before.all().filter(gone).chain(robbed).any(real);
        if took && !stolen && !self.all().any(real) {
            let old = |i: &&mut Item| before.all().any(|b| b.id == i.id);
            let such = self.items.iter_mut().filter(|i| i.may_be_amulet());
            if let Some(i) = such.min_by_key(old) {
                i.kind = Kind::AMULET_OF_YENDOR;
            }
        }
        self
    }

    /// Changes what the hero takes the open pack's things for.
    pub fn learn(&mut self, tell: impl Fn(&mut Item)) {
        self.items.iter_mut().for_each(tell);
    }

    /// Everything held, the bag's contents too.
    pub fn all(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().chain(self.items.iter().flat_map(|i| &i.contents))
    }

    /// All it can get at now: a bag wants a free hand.
    pub fn at_hand(&self) -> impl Iterator<Item = &Item> {
        let bags = if self.free_hand() { &self.items[..] } else { &[] };
        self.items.iter().chain(bags.iter().flat_map(|i| &i.contents))
    }

    pub fn letter(&self, l: char) -> Option<&Item> {
        self.items.iter().find(|i| i.letter == Some(l))
    }

    /// The first in the open pack that `is`.
    pub fn find(&self, is: impl Fn(&Item) -> bool) -> Option<&Item> {
        self.items.iter().find(|i| is(i))
    }

    pub fn holds(&self, kind: Kind) -> bool {
        self.all().any(|i| i.kind == kind)
    }

    /// How many of a kind are held, in the bag too.
    pub fn count(&self, kind: Kind) -> u32 {
        self.sum(|i| i.kind == kind)
    }

    pub fn count_of(&self, kind: Kind, bless: Bless) -> u32 {
        self.sum(|i| i.is(kind, bless))
    }

    pub fn sum(&self, is: impl Fn(&Item) -> bool) -> u32 {
        self.all().filter(|i| is(i)).map(|i| i.count).sum()
    }

    /// Charges left in all wands of a kind, by the hero's own count.
    pub fn charges(&self, kind: Kind) -> u32 {
        self.all().filter(|i| i.kind == kind).map(|i| i.spe.max(0) as u32).sum()
    }

    pub fn wearing(&self, kind: Kind) -> bool {
        self.items.iter().any(|i| i.kind == kind && i.on())
    }

    /// The keys that take off a ring or an amulet. The game does not ask for the letter of the only thing that comes off so.
    pub fn takes_off(&self, letter: char) -> String {
        let on = |i: &&Item| i.on() && matches!(i.kind.class(), Class::Amulet | Class::Ring | Class::Tool);
        match self.items.iter().filter(on).count() {
            1 => "R".to_owned(),
            _ => format!("R{letter}"),
        }
    }

    /// The keys that take off the amulet worn, if any is.
    pub fn amulet_off(&self) -> String {
        let amulet = self.items.iter().find(|i| i.worn.has(Worn::AMULET));
        amulet
            .and_then(|i| i.letter)
            .map_or(String::new(), |l| self.takes_off(l))
    }

    /// Whether it has the two rings that give it one body after another for no charge, which take both hands.
    pub fn gives_bodies(&self) -> bool {
        self.ring(Kind::RIN_POLYMORPH) && self.ring(Kind::RIN_POLYMORPH_CONTROL)
    }

    /// The hand that a ring goes on while a cursed weapon holds the other: the left one, but for the one hero in ten that is left-handed.
    pub fn ring_hand(&self) -> Option<Worn> {
        let weapon = self.wielded().filter(|i| i.cursed())?;
        let left = weapon.name.contains("in left hand");
        Some(if left { Worn::RIGHT_RING } else { Worn::LEFT_RING })
    }

    /// What is worn in an armor slot.
    pub fn armor(&self, slot: Slot) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.worn.has(Worn::ARMOR) && i.slot() == Some(slot))
    }

    /// Whether what the hero wears or wields gives it the property.
    pub fn gives(&self, p: Prop) -> bool {
        let sword = || self.wielded().is_some_and(|i| i.artifact == Some(Artifact::Excalibur));
        // The table has one property a kind, and this mail's is another (`do_wear.c`).
        let keeps_levels = || sword() || self.wearing(Kind::BLACK_DRAGON_SCALE_MAIL);
        self.items.iter().any(|i| i.on() && i.kind.gives(p))
            || p == Prop::DrainResistance && keeps_levels()
            || p == Prop::MagicResistance && self.items.iter().any(Item::stops_magic)
            || p == Prop::TeleportControl && self.items.iter().any(Item::steers)
    }

    pub fn wielded(&self) -> Option<&Item> {
        self.items.iter().find(|i| i.worn.has(Worn::WIELDED))
    }

    pub fn quivered(&self) -> Option<&Item> {
        self.items.iter().find(|i| i.worn.has(Worn::QUIVERED))
    }

    /// The bag of holding.
    pub fn bag(&self) -> Option<&Item> {
        self.items.iter().find(|i| i.kind == Kind::BAG_OF_HOLDING)
    }

    /// Whether a hand is free, which a bag is opened and the dust written in with: a cursed weapon holds one, and both if it is
    /// two-handed or the shield on the other is cursed. With none the keys that follow run as commands.
    pub fn free_hand(&self) -> bool {
        let shield = |i: &Item| i.on() && i.slot() == Some(Slot::Shield) && i.cursed();
        let holds = |w: &Item| w.cursed() && (w.kind.two_handed() || self.items.iter().any(shield));
        !self.wielded().is_some_and(holds)
    }

    /// Whether it has a ring that will go on: one on already, or one not cursed and within reach, as in the bag with a hand free.
    /// A Knight with a cursed one in the bag was sent for it 26,903 times, and never went on.
    /// Under cursed gauntlets or two cursed rings none goes on until a scroll lifts it: a line that asked for one all the same was
    /// given up after 11 calls.
    pub fn ring(&self, kind: Kind) -> bool {
        let sound = |i: &Item| i.kind == kind && (!i.cursed() || kind == Self::STAYS);
        let grip = |is: fn(&Item) -> bool| self.items.iter().filter(|i| i.on() && i.cursed() && is(i)).count();
        let bound = || grip(|i| i.slot() == Some(Slot::Gloves)) > 0 || grip(|i| i.kind.class() == Class::Ring) == 2;
        let lifts = || self.at_hand().any(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed());
        self.wearing(kind) || self.at_hand().any(sound) && (!bound() || lifts())
    }

    pub fn weight(&self) -> u32 {
        self.items.iter().map(Item::weight).sum()
    }

    /// The items a djinni's wish may come from. Cursed potions of gain level are the climb's, whatever they look like.
    pub fn smoky(&self) -> impl Iterator<Item = &Item> {
        self.all()
            .filter(|i| i.smoky() && !i.is(Kind::POT_GAIN_LEVEL, Bless::Cursed))
    }

    /// The best to eat of what is at hand. A cursed one may make the hero pass out, so only a weak hero eats it: one that would not
    /// starved over five wafers, which bad Luck had cursed.
    pub fn meal(&self, weak: bool) -> Option<&Item> {
        const LASTING: [Kind; 3] = [Kind::LEMBAS_WAFER, Kind::FOOD_RATION, Kind::CRAM_RATION];
        let is = |i: &&Item| LASTING.contains(&i.kind) && (weak || !i.cursed());
        self.at_hand().filter(is).max_by_key(|i| i.bless)
    }

    /// The invocation's three, the real Amulet: which the hero holds.
    pub fn relics(&self) -> Relics {
        Relics {
            bell: self.holds(Kind::BELL_OF_OPENING),
            candelabrum: self.holds(Kind::CANDELABRUM_OF_INVOCATION),
            book: self.holds(Kind::SPE_BOOK_OF_THE_DEAD),
            amulet: self.holds(Kind::AMULET_OF_YENDOR),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Relics {
    pub bell: bool,
    pub candelabrum: bool,
    pub book: bool,
    pub amulet: bool,
}

impl Relics {
    /// How many it has of those that `due` does.
    pub fn of(self, due: Relics) -> usize {
        let both = [
            self.bell && due.bell,
            self.candelabrum && due.candelabrum,
            self.book && due.book,
            self.amulet && due.amulet,
        ];
        both.into_iter().filter(|b| *b).count()
    }

    /// Whether it has every one that `due` does.
    pub fn cover(self, due: Relics) -> bool {
        self.bell >= due.bell
            && self.candelabrum >= due.candelabrum
            && self.book >= due.book
            && self.amulet >= due.amulet
    }

    /// Whether the invocation has all it needs.
    pub fn invoke(self) -> bool {
        self.bell && self.candelabrum && self.book
    }
}
