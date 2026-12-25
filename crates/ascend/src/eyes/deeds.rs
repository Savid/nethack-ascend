//! What the hero has done and is, by its own count and the game's words.

use nethack::data::role::Role;
use nethack::data::{Class, Kind, Species};
use nethack::geom::{Branch, Place};
use nethack::image::Character;
use screen::link::Wire;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Row;
use super::item::{Thing, look_of, plural};
use super::pack::{Pack, entry};
use super::peek::Peek;

/// The game's milestones by its numbers (`you.h`).
const BELL: i8 = 1;
const GEHENNOM: i8 = 2;
const CANDELABRUM: i8 = 3;
const BOOK: i8 = 4;
const INVOKED: i8 = 5;
const AMULET: i8 = 6;
const PLANES: i8 = 7;
const ASTRAL: i8 = 8;
/// How the journal tells of the real Amulet.
const HELD: &str = "acquired The Amulet of Yendor";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Deeds {
    wishes: u32,
    done: Vec<i8>,
    pub invisible: bool,
    genocided: Vec<Species>,
    /// Whether it may raise a skill now.
    ripe: bool,
    /// Whether something it did calls for another look at its skills.
    skilled: bool,
    /// Imitations of the Amulet, by their numbers.
    doubted: Vec<u32>,
    news: bool,
    /// Whether its skills are others than were told.
    grown: bool,
}

impl Deeds {
    /// Counts what a question was answered with.
    pub fn answered(&mut self, prompt: &str, key: &str) {
        if prompt.contains("For what do you wish") && !key.starts_with("\\e") {
            self.wishes += 1;
            self.news = true;
        }
    }

    pub fn hear(&mut self, message: &str) {
        let has = |w: &str| message.contains(w);
        if has("Nothing fitting that description exists") {
            self.wishes = self.wishes.saturating_sub(1);
            self.news = true;
        }
        for all in message.split("Wiped out all ").skip(1) {
            self.wiped_out(all.split('.').next().unwrap_or(all));
        }
        if has("top of a stairwell leading down") {
            self.reach(INVOKED);
        }
        // It does so as it is first taken, before anybody can look at the pack, and the hero wishes for what the way up takes.
        if has("The Amulet is bestowing a wish") {
            self.reach(AMULET);
        }
        self.skilled |= has("more confident in your") || has("You are now more skilled") || has("now most skilled");
        // The attributes do not say it. The ring ends it with other words than time does.
        const GONE: [&str; 6] = [
            "can't see yourself",
            "cannot see yourself",
            "see right through yourself",
            "you are transparent",
            "feel transparent",
            "feel rather airy",
        ];
        const BACK: [&str; 4] = [
            "body seems to unfade",
            "you can see yourself",
            "no longer invisible",
            "no longer see through yourself",
        ];
        self.invisible = (self.invisible || GONE.iter().any(|w| has(w))) && !BACK.iter().any(|w| has(w));
    }

    fn reach(&mut self, deed: i8) {
        if !self.done.contains(&deed) {
            self.done.push(deed);
            self.news = true;
        }
    }

    /// Takes in what was done before anybody looked, which the game's journal and its list of the genocided tell.
    pub fn recall<W: Wire>(&mut self, peek: &mut Peek<W>) {
        const DONE: [(&str, i8); 8] = [
            ("acquired the Bell of Opening", BELL),
            ("entered Gehennom", GEHENNOM),
            ("acquired the Candelabrum of Invocation", CANDELABRUM),
            ("acquired the Book of the Dead", BOOK),
            ("performed the invocation", INVOKED),
            (HELD, AMULET),
            ("entered the Elemental Planes", PLANES),
            ("entered the Astral Plane", ASTRAL),
        ];
        let journal = peek.read(b"v");
        let done = DONE
            .iter()
            .filter(|(words, _)| journal.iter().any(|l| l.contains(words)));
        done.for_each(|(_, deed)| self.reach(*deed));
        for all in peek.read(b"#genocided\r") {
            self.wiped_out(all.trim());
        }
    }

    /// Notes that `all` of a kind, or of some that share the name, were genocided.
    fn wiped_out(&mut self, all: &str) {
        let every = (0..Species::count()).map(Species);
        let named = every.filter(|s| s.info().names.iter().any(|n| plural(n).eq_ignore_ascii_case(all)));
        let before = self.genocided.len();
        self.genocided.extend(named);
        self.news |= self.genocided.len() > before;
    }

    /// Takes in where the hero is and what it holds, and looks where something it did asks for it.
    pub fn look<W: Wire>(&mut self, peek: &mut Peek<W>, pack: &Pack, place: Place) {
        for (kind, deed) in [
            (Kind::BELL_OF_OPENING, BELL),
            (Kind::CANDELABRUM_OF_INVOCATION, CANDELABRUM),
            (Kind::SPE_BOOK_OF_THE_DEAD, BOOK),
        ] {
            if !self.done.contains(&deed) && pack.holds(kind) {
                self.reach(deed);
            }
        }
        match place.branch {
            Branch::Gehennom | Branch::Vlad => self.reach(GEHENNOM),
            Branch::Planes => {
                self.reach(PLANES);
                if place.level == 1 {
                    self.reach(ASTRAL);
                }
            }
            _ => {}
        }
        if std::mem::take(&mut self.skilled) {
            let list = peek.read(b"#enhance\r");
            // Only those it may raise have a key.
            let ripe = list
                .iter()
                .any(|l| entry(l.trim_start()).is_some_and(|(_, text)| text.contains('[')));
            self.grown |= self.ripe != ripe;
            self.ripe = ripe;
        }
        // Which of those that look alike it is, the journal says.
        let yendor = look_of(Class::Amulet, "Amulet of Yendor");
        let such = |t: &&Thing| t.look == yendor && !t.known && !self.doubted.contains(&t.id);
        if !self.done.contains(&AMULET)
            && let Some(id) = pack.all().find(such).map(|t| t.id)
        {
            if peek.read(b"v").iter().any(|l| l.contains(HELD)) {
                self.reach(AMULET);
            } else {
                self.doubted.push(id);
            }
        }
    }

    /// Tells what changed of them since they were last told, or `all`.
    pub fn tell(&mut self, all: bool, row: &mut Row) {
        if std::mem::take(&mut self.grown) || all {
            // Which skill it is the rules do not ask: `#enhance` lists it first.
            row.insert("skills".to_owned(), json!([[0, 1, 2, if self.ripe { 2 } else { 0 }]]));
        }
        if std::mem::take(&mut self.news) || all {
            let deeds = json!({"wishes": self.wishes, "achieve": self.done, "genocided": self.genocided});
            row.insert("deeds".to_owned(), deeds);
        }
    }
}

/// Who the hero is by its attributes: "You are a Hatamoto, a level 1 male human Samurai."
pub fn character(lines: &[String]) -> Character {
    let all = lines.join(" ");
    let words = |w: &str| all.split(|c: char| !c.is_alphanumeric()).any(|x| x == w);
    let role = Role::ALL.into_iter().find(|r| match r.info().name {
        "Caveman" => words("Caveman") || words("Cavewoman"),
        "Priest" => words("Priest") || words("Priestess"),
        name => words(name),
    });
    let role = role.unwrap_or_default();
    let races = [
        ("human", "human"),
        ("elven", "elf"),
        ("dwarven", "dwarf"),
        ("gnomish", "gnome"),
        ("orcish", "orc"),
    ];
    let race = races.iter().find(|(adj, _)| words(adj)).map_or("human", |r| r.1);
    // It leaves out what the role's name tells, or that its all are of one.
    let female = words("female") || words("Cavewoman") || words("Priestess") || role == Role::Valkyrie;
    let sides = ["chaotic", "neutral", "lawful"];
    let align = sides.into_iter().find(|a| all.contains(&format!("You are {a}")));
    Character {
        role: role.info().name.to_owned(),
        race: race.to_owned(),
        gender: if female { "female" } else { "male" }.to_owned(),
        align: align.unwrap_or("neutral").to_owned(),
    }
}

/// Who it is, as NetHack says it: "chaotic elven Priestess", "lawful male human Samurai".
pub fn called(hero: &Character) -> String {
    let race = match hero.race.as_str() {
        "elf" => "elven",
        "dwarf" => "dwarven",
        "gnome" => "gnomish",
        "orc" => "orcish",
        race => race,
    };
    // Some roles tell the gender.
    let role = match (hero.role.as_str(), hero.gender.as_str()) {
        ("Caveman", "female") => "Cavewoman",
        ("Priest", "female") => "Priestess",
        ("Caveman" | "Priest" | "Valkyrie", _) => &hero.role,
        (role, gender) => return format!("{} {gender} {race} {role}", hero.align),
    };
    format!("{} {race} {role}", hero.align)
}

/// The gods of its faith, each with its side: "You are chaotic, on a mission for Kos who is opposed by Issek (lawful) and Mog (neutral)."
pub fn gods(lines: &[String], own: &str) -> Vec<(String, &'static str)> {
    let all = lines.iter().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
    let Some((its, others)) = all
        .split_once(" on a mission for ")
        .and_then(|(_, rest)| rest.split_once(" who is opposed by "))
    else {
        return Vec::new();
    };
    let sides = ["chaotic", "neutral", "lawful"];
    let god = |side: &'static str| {
        let named = || others.split_once(&format!(" ({side})"))?.0.rsplit(" and ").next();
        let name = if side == own { Some(its) } else { named() };
        name.map(|name| (name.to_owned(), side))
    };
    sides.into_iter().filter_map(god).collect()
}
