//! What a line of the pack says of a thing: "a - the blessed rustproof +3 Excalibur (weapon in right hand)".

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::LazyLock;

use nethack::data::{Class, Kind, Slot, Species};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// A thing as its line tells it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    /// A number of our own, which it keeps as long as the hero can follow it.
    pub id: u32,
    /// None in a container.
    pub letter: Option<char>,
    pub count: u32,
    /// The whole line after its letter.
    pub name: String,
    /// What tells it from things of another kind: its line without count, curse, wear and use.
    pub stem: String,
    /// One of those that look so, where the hero does not know its kind.
    pub kind: Kind,
    /// Whether its name says what it is.
    pub known: bool,
    /// The first of its class that looks so ([`look_of`]).
    pub look: Option<u16>,
    pub of: Option<Species>,
    /// The game's number of the artifact.
    pub art: Option<u8>,
    pub bless: Option<i8>,
    pub spe: Option<i16>,
    pub erode: [u8; 2],
    pub worn: u32,
    pub lit: bool,
    pub greased: bool,
    /// How many things it holds, once the hero has looked.
    pub holds: Option<u32>,
    pub contents: Vec<Thing>,
}

/// What a name without its extras stands for.
#[derive(Clone, Copy, Debug)]
struct Named {
    kind: Kind,
    known: bool,
    look: Option<u16>,
}

/// Samurai's words (`objnam.c`).
const JAPANESE: [(&str, &str); 13] = [
    ("wakizashi", "short sword"),
    ("ninja-to", "broadsword"),
    ("nunchaku", "flail"),
    ("naginata", "glaive"),
    ("osaku", "lock pick"),
    ("koto", "wooden harp"),
    ("magic koto", "magic harp"),
    ("shito", "knife"),
    ("tanko", "plate mail"),
    ("kabuto", "helmet"),
    ("yugake", "leather gloves"),
    ("gunyoki", "food ration"),
    ("potion of sake", "potion of booze"),
];

/// The artifacts in the game's order, by which it numbers them from 1, and what each is (`artilist.h`).
const ARTIFACTS: [(&str, &str); 35] = [
    ("Excalibur", "long sword"),
    ("Stormbringer", "runesword"),
    ("Mjollnir", "war hammer"),
    ("Cleaver", "battle-axe"),
    ("Grimtooth", "orcish dagger"),
    ("Orcrist", "elven broadsword"),
    ("Sting", "elven dagger"),
    ("Magicbane", "athame"),
    ("Frost Brand", "long sword"),
    ("Fire Brand", "long sword"),
    ("Dragonbane", "broadsword"),
    ("Demonbane", "mace"),
    ("Werebane", "silver saber"),
    ("Grayswandir", "silver saber"),
    ("Giantslayer", "long sword"),
    ("Ogresmasher", "war hammer"),
    ("Trollsbane", "morning star"),
    ("Vorpal Blade", "long sword"),
    ("Snickersnee", "katana"),
    ("Sunsword", "long sword"),
    ("Orb of Detection", "crystal ball"),
    ("Heart of Ahriman", "luckstone"),
    ("Sceptre of Might", "mace"),
    ("Staff of Aesculapius", "quarterstaff"),
    ("Magic Mirror of Merlin", "mirror"),
    ("Eyes of the Overworld", "lenses"),
    ("Mitre of Holiness", "helm of brilliance"),
    ("Longbow of Diana", "bow"),
    ("Master Key of Thievery", "skeleton key"),
    ("Tsurugi of Muramasa", "tsurugi"),
    ("Platinum Yendorian Express Card", "credit card"),
    ("Orb of Fate", "crystal ball"),
    ("Eye of the Aethiopica", "amulet of ESP"),
    ("Candelabrum of Invocation", "Candelabrum of Invocation"),
    ("Bell of Opening", "Bell of Opening"),
];
/// The last of those are relics with a name of their own, no artifacts.
const RELICS: usize = 2;

/// The number all of a class go by that look alike: the first of them.
pub fn look_of(class: Class, look: &str) -> Option<u16> {
    static LOOKS: LazyLock<HashMap<(Class, &str), u16>> = LazyLock::new(|| {
        let mut looks = HashMap::new();
        for kind in Kind::all().filter(|k| k.info().look != "NONE") {
            looks.entry((kind.class(), kind.info().look)).or_insert(kind.0);
        }
        looks
    });
    LOOKS.get(&(class, look)).copied()
}

/// More than one of a word.
pub fn plural(word: &str) -> String {
    const SAME: [&str; 14] = [
        "katana",
        "ya",
        "yumi",
        "shuriken",
        "tsurugi",
        "wakizashi",
        "ninja-to",
        "nunchaku",
        "naginata",
        "osaku",
        "koto",
        "gunyoki",
        "sake",
        "shito",
    ];
    let end = |n: usize| &word[..word.len() - n];
    match word {
        w if SAME.contains(&w) => w.to_owned(),
        w if w.ends_with("knife") => format!("{}ves", end(2)),
        w if w.ends_with("staff") => format!("{}ves", end(2)),
        w if w.ends_with("lf") || w.ends_with("rf") => format!("{}ves", end(1)),
        w if w.ends_with("man") && w != "human" => format!("{}men", end(3)),
        w if w.ends_with("vortex") => format!("{}ices", end(2)),
        w if w.ends_with("us") => format!("{}i", end(2)),
        "mumak" => "mumakil".to_owned(),
        w if w.ends_with("loaf") => format!("{}ves", end(1)),
        w if w.ends_with('y') && !w.ends_with("ey") && !w.ends_with("ay") => format!("{}ies", end(1)),
        w if ["s", "x", "ch", "sh", "z"].iter().any(|e| w.ends_with(e)) => format!("{w}es"),
        w => format!("{w}s"),
    }
}

/// More than one of what `name` names: its first noun is what counts.
pub fn many(name: &str) -> String {
    for cut in [" of ", " labeled "] {
        if let Some((head, tail)) = name.split_once(cut) {
            return format!("{}{cut}{tail}", plural(head));
        }
    }
    plural(name)
}

/// What a kind of a class is called by its look.
fn looks_like(class: Class, look: &str) -> String {
    match class {
        Class::Potion => format!("{look} potion"),
        Class::Ring => format!("{look} ring"),
        Class::Wand => format!("{look} wand"),
        Class::Spellbook => format!("{look} spellbook"),
        Class::Amulet if look != "Amulet of Yendor" => format!("{look} amulet"),
        Class::Scroll if look == "unlabeled" => "unlabeled scroll".to_owned(),
        Class::Scroll => format!("scroll labeled {look}"),
        _ => look.to_owned(),
    }
}

/// The name of one, by that of more.
static SINGLE: LazyLock<HashMap<String, String>> = LazyLock::new(|| {
    let ours = JAPANESE.iter().map(|(ours, _)| (*ours).to_owned());
    let looks = Kind::all().filter(|k| k.info().look != "NONE");
    let looks = looks.map(|k| looks_like(k.class(), k.info().look));
    let all = Kind::all().map(|k| k.to_string()).chain(ours).chain(looks);
    all.map(|one| (many(&one), one)).collect()
});

static NAMES: LazyLock<HashMap<String, Named>> = LazyLock::new(|| {
    let mut names: HashMap<String, Named> = HashMap::new();
    let mut add = |name: String, named: Named| {
        let more = many(&name);
        for name in [name, more] {
            names.entry(name).or_insert(named);
        }
    };
    for kind in Kind::all().filter(|k| k.info().name != "NONE") {
        let info = kind.info();
        let look = look_of(info.class, info.look);
        // Its imitations go by its name too.
        let known = kind != Kind::AMULET_OF_YENDOR;
        add(kind.to_string(), Named { kind, known, look });
        if info.name == "water" {
            for name in ["potion of holy water", "potion of unholy water"] {
                add(
                    name.to_owned(),
                    Named {
                        kind,
                        known: true,
                        look,
                    },
                );
            }
        }
    }
    for (ours, name) in JAPANESE {
        if let Some(kind) = Kind::named(name) {
            add(
                ours.to_owned(),
                Named {
                    kind,
                    known: true,
                    look: look_of(kind.class(), kind.info().look),
                },
            );
        }
    }
    for kind in Kind::all().filter(|k| k.info().look != "NONE") {
        let (class, look) = (kind.class(), kind.info().look);
        let named = Named {
            kind,
            known: false,
            look: look_of(class, look),
        };
        add(looks_like(class, look), named);
        if class == Class::Gem {
            add(format!("{look} gem"), named);
            add(format!("{look} stone"), named);
        }
    }
    names
});

/// The class a heading of the pack's list is over.
pub fn heading(line: &str) -> Option<Class> {
    let line = line.trim();
    Some(match line.strip_prefix("Unpaid ").unwrap_or(line).split(' ').next()? {
        "Weapons" => Class::Weapon,
        "Armor" => Class::Armor,
        "Rings" => Class::Ring,
        "Amulets" => Class::Amulet,
        "Tools" => Class::Tool,
        "Comestibles" => Class::Food,
        "Potions" => Class::Potion,
        "Scrolls" => Class::Scroll,
        "Spellbooks" => Class::Spellbook,
        "Wands" => Class::Wand,
        "Coins" => Class::Coin,
        "Gems/Stones" => Class::Gem,
        "Boulders/Statues" | "Iron" | "Chains" | "Venoms" => Class::Other,
        _ => return None,
    })
}

fn slot_bit(slot: Option<Slot>) -> u32 {
    match slot {
        Some(Slot::Suit) => 1,
        Some(Slot::Cloak) => 2,
        Some(Slot::Helm) => 4,
        Some(Slot::Shield) => 8,
        Some(Slot::Gloves) => 0x10,
        Some(Slot::Boots) => 0x20,
        Some(Slot::Shirt) => 0x40,
        None => 0,
    }
}

impl Thing {
    /// Reads a line, the `class` its heading's. `priest` for one who sees every curse and is told of no "uncursed".
    pub fn read(letter: Option<char>, line: &str, class: Option<Class>, priest: bool) -> Thing {
        const LEFT: u32 = 0x2_0000;
        const RIGHT: u32 = 0x4_0000;
        let mut s = line.trim();
        let mut t = Thing {
            id: 0,
            letter,
            count: 1,
            name: s.to_owned(),
            stem: String::new(),
            kind: Kind::unknown(class.unwrap_or(Class::Other)),
            known: false,
            look: None,
            of: None,
            art: None,
            bless: None,
            spe: None,
            erode: [0; 2],
            worn: 0,
            lit: false,
            greased: false,
            holds: None,
            contents: Vec::new(),
        };
        let mut worn = false;
        // The edge of the screen cuts a long line off, and the last remark then counts for what it begins to say: a cursed axe in both
        // hands was taken for none.
        while let Some((head, last)) = s.rsplit_once(" (") {
            let (last, cut) = last.strip_suffix(')').map_or((last, true), |last| (last, false));
            if last.contains(')') {
                break;
            }
            let says = |what: &str| last.starts_with(what) || cut && !last.is_empty() && what.starts_with(last);
            let charge = |last: &str| last.split_once(':')?.1.parse::<i16>().ok().filter(|_| !cut);
            // Of armor and an amulet the pack says nothing else there, out of a shop: a Barbarian's gauntlets of power were cut off behind the bracket, and his copies put them
            // on again before every step.
            let clothes = cut && last.is_empty() && matches!(class, Some(Class::Armor | Class::Amulet));
            match last {
                _ if says("being") || clothes => worn = true,
                _ if says("on left") => t.worn |= LEFT,
                _ if says("on right") => t.worn |= RIGHT,
                _ if says("weapon in") => t.worn |= 0x100,
                _ if says("alternate weapon") || last.starts_with("wielded in left") => t.worn |= 0x400,
                _ if says("wielded") || says("tethered") => t.worn |= 0x100,
                _ if says("in quiver") || last == "at the ready" => t.worn |= 0x200,
                _ if last.contains(" of 7 candle") => {}
                _ => t.spe = charge(last).or(t.spe),
            }
            t.lit |= last == "lit" || last.ends_with(" lit");
            s = head;
        }
        if let Some((head, held)) = s.rsplit_once(" containing ") {
            t.holds = held.split(' ').next().and_then(|n| n.parse().ok());
            s = head;
        }
        let mut degree = 1;
        let mut first = true;
        while let Some((word, rest)) = s.split_once(' ') {
            match word {
                "a" | "an" | "the" | "The" | "some" if first => {}
                _ if first && word.bytes().all(|b| b.is_ascii_digit()) => t.count = word.parse().unwrap_or(1),
                "empty" => t.holds = Some(0),
                "cursed" => t.bless = Some(-1),
                "uncursed" => t.bless = Some(0),
                "blessed" => t.bless = Some(1),
                "greased" => t.greased = true,
                "very" => degree = 2,
                "thoroughly" => degree = 3,
                "rusty" | "burnt" | "cracked" => t.erode[0] = std::mem::replace(&mut degree, 1),
                "corroded" | "rotted" => t.erode[1] = std::mem::replace(&mut degree, 1),
                "rustproof" | "fireproof" | "corrodeproof" | "rotproof" | "crackproof" | "tempered" | "fixed"
                | "poisoned" | "trapped" | "locked" | "unlocked" | "broken" => {}
                "diluted" => t.erode[0] = 1,
                "partly" => {
                    let Some((_, rest)) = rest.split_once(' ') else { break };
                    s = rest;
                    continue;
                }
                _ if word.starts_with(['+', '-']) && word[1..].parse::<i16>().is_ok() => t.spe = word.parse().ok(),
                _ => break,
            }
            first = false;
            s = rest;
        }
        t.stem = SINGLE.get(s).map_or(s, String::as_str).to_owned();
        t.names(s);
        // Of one whose enchantment or charge shows the game leaves "uncursed" out, and says as little of one cursed since. The rules take
        // it for what it was.
        if t.bless.is_none() && priest {
            t.bless = Some(0);
        }
        if worn {
            t.worn |= match t.kind.class() {
                Class::Armor => slot_bit(t.kind.info().slot),
                Class::Amulet => 0x1_0000,
                Class::Tool => 0x8_0000,
                _ => 0,
            };
        }
        if s.ends_with("unholy water") {
            t.bless = Some(-1);
        } else if s.ends_with("holy water") {
            t.bless = Some(1);
        }
        t
    }

    /// Finds what `s` names, a name without its extras.
    fn names(&mut self, s: &str) {
        let (s, called) = s.split_once(" named ").map_or((s, None), |(s, n)| (s, Some(n)));
        let s = s.split(" called ").next().unwrap_or(s);
        let whole = |n: &str| ARTIFACTS.iter().find(|a| a.0 == n);
        if let Some((name, of)) =
            whole(s).or_else(|| called.and_then(|n| whole(n.trim_start_matches("The ").trim_start_matches("the "))))
        {
            self.kind = Kind::named(of).unwrap_or(self.kind);
            self.known = true;
            self.look = look_of(self.kind.class(), self.kind.info().look);
            let art = ARTIFACTS[..ARTIFACTS.len() - RELICS].iter().position(|a| a.0 == *name);
            self.art = art.map(|i| i as u8 + 1);
            return;
        }
        let mut bare = s;
        for lead in ["pair of ", "pairs of ", "set of ", "sets of "] {
            bare = bare.strip_prefix(lead).unwrap_or(bare);
        }
        let found = NAMES.get(bare).or_else(|| NAMES.get(bare.strip_suffix('s')?));
        if let Some(n) = found {
            (self.kind, self.known) = (n.kind, n.known);
            // How a known one looks its name no longer tells, where each game deals the looks out anew.
            self.look = n.look.filter(|_| !(n.known && n.kind.shuffled()));
            return;
        }
        if let Some(species) = s.strip_suffix(" corpse").or_else(|| s.strip_suffix(" corpses")) {
            (self.kind, self.known, self.of) = (Kind::CORPSE, true, Species::named(species));
        } else if s.starts_with("tin") {
            (self.kind, self.known) = (Kind::TIN, true);
        } else if s.ends_with(" egg") || s.ends_with(" eggs") {
            (self.kind, self.known) = (Kind::EGG, true);
        } else if let Some(statue) = Kind::named("statue").filter(|_| s.starts_with("statue")) {
            (self.kind, self.known) = (statue, true);
        }
    }

    pub fn kind_known(&self) -> Option<Kind> {
        self.known.then_some(self.kind)
    }

    /// Whether the two may be one thing, seen before and now: the hero may have learned what it is since.
    pub fn may_be(&self, now: &Thing) -> bool {
        self.kind.class() == now.kind.class()
            && (self.stem == now.stem
                || self.kind == now.kind && self.known == now.known && (self.known || self.look == now.look)
                || !self.known && now.known && self.look == now.look)
    }

    /// As a row tells of one that lies somewhere: its kind, or less than 0 how it looks.
    pub fn lying(&self) -> Option<i32> {
        let kind = self.kind_known().map(|k| i32::from(k.0));
        kind.or_else(|| self.look.map(|l| -i32::from(l)))
    }

    /// All that a row lists of one ([`json`](Self::json)).
    pub fn shown(&self, hash: &mut impl Hasher) {
        let known = (self.kind.class(), self.kind_known(), self.look, self.art, self.of);
        let is = (self.id, self.letter, &self.name, self.count, self.spe, self.bless);
        (known, is, self.erode, self.worn, self.lit, self.greased).hash(hash);
        self.contents.len().hash(hash);
        self.contents.iter().for_each(|t| t.shown(hash));
    }

    /// As a row lists one: only what the hero knows of it, and what is not as of most.
    pub fn json(&self) -> Value {
        let contents: Vec<Value> = self.contents.iter().map(Thing::json).collect();
        json!({
            "n": self.id,
            "let": self.letter,
            "name": self.name,
            "cls": symbol(self.kind.class()),
            "kind": self.kind_known(),
            "look": self.look,
            "quan": self.count,
            "spe": self.spe,
            "bless": self.bless,
            "erode": self.erode[0],
            "erode2": self.erode[1],
            "worn": self.worn,
            "lit": u8::from(self.lit),
            "greased": u8::from(self.greased),
            "art": self.art,
            "of": self.of,
            "contents": contents,
        })
    }
}

/// The symbol of a class.
fn symbol(class: Class) -> char {
    match class {
        Class::Weapon => ')',
        Class::Armor => '[',
        Class::Ring => '=',
        Class::Amulet => '"',
        Class::Tool => '(',
        Class::Food => '%',
        Class::Potion => '!',
        Class::Scroll => '?',
        Class::Spellbook => '+',
        Class::Wand => '/',
        Class::Coin => '$',
        Class::Gem => '*',
        Class::Other => ']',
    }
}
