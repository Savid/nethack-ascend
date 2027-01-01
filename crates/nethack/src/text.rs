//! The game's words as values: the status line's, and the messages the rules act on.

use serde::{Deserialize, Serialize};

use crate::data::Species;
use crate::state::Prop;

/// The line of a view that shows HP and the turn.
pub fn status_line(text: &str) -> Option<&str> {
    text.lines().take(3).find(|l| l.contains(" HP:") && l.contains(" T:"))
}

/// The words after the turn: hunger, load and conditions.
fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split_once(" T:")
        .map_or("", |(_, after)| after)
        .split_whitespace()
        .skip(1)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Hunger {
    Satiated,
    #[default]
    Fed,
    Hungry,
    Weak,
    Fainting,
}

impl Hunger {
    pub fn of_words(line: &str) -> Hunger {
        words(line)
            .find_map(|w| match w {
                "Satiated" => Some(Hunger::Satiated),
                "Hungry" => Some(Hunger::Hungry),
                "Weak" => Some(Hunger::Weak),
                _ if w.starts_with("Faint") => Some(Hunger::Fainting),
                _ => None,
            })
            .unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Load {
    #[default]
    Free,
    Burdened,
    Stressed,
    Strained,
    Overtaxed,
    Overloaded,
}

impl Load {
    pub fn of_words(line: &str) -> Load {
        const WORDS: [(&str, Load); 5] = [
            ("Burdened", Load::Burdened),
            ("Stressed", Load::Stressed),
            ("Strained", Load::Strained),
            ("Overtaxed", Load::Overtaxed),
            ("Overloaded", Load::Overloaded),
        ];
        words(line)
            .find_map(|w| Some(WORDS.iter().find(|(n, _)| *n == w)?.1))
            .unwrap_or_default()
    }
}

/// The status line's conditions, by the bits the game gives them (`botl.h`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conditions(pub u32);

impl Conditions {
    pub const BLIND: Conditions = Conditions(0x2);
    pub const CONFUSED: Conditions = Conditions(0x8);
    pub const DEAF: Conditions = Conditions(0x10);
    pub const FLYING: Conditions = Conditions(0x40);
    pub const FOOD_POISONED: Conditions = Conditions(0x80);
    /// An eel or a kraken has the hero, and drowns it.
    pub const GRABBED: Conditions = Conditions(0x200);
    pub const HALLUCINATING: Conditions = Conditions(0x400);
    pub const HELD: Conditions = Conditions(0x800);
    pub const IN_LAVA: Conditions = Conditions(0x2000);
    pub const LEVITATING: Conditions = Conditions(0x4000);
    pub const SLIMED: Conditions = Conditions(0x4_0000);
    pub const STONING: Conditions = Conditions(0x10_0000);
    pub const STRANGLED: Conditions = Conditions(0x20_0000);
    pub const STUNNED: Conditions = Conditions(0x40_0000);
    pub const ILL: Conditions = Conditions(0x100_0000);
    pub const TRAPPED: Conditions = Conditions(0x400_0000);
    pub const WOUNDED_LEGS: Conditions = Conditions(0x1000_0000);

    /// Those that kill the hero if left.
    pub const DEADLY: Conditions = Conditions(
        Self::FOOD_POISONED.0
            | Self::GRABBED.0
            | Self::IN_LAVA.0
            | Self::SLIMED.0
            | Self::STONING.0
            | Self::STRANGLED.0
            | Self::ILL.0,
    );
    /// Those that full healing ends, and only it or a horn.
    pub const SICK: Conditions = Conditions(Self::ILL.0 | Self::FOOD_POISONED.0);
    /// Those a unicorn horn cures, and are worth its turns beside a monster.
    pub const CURABLE: Conditions = Conditions(Self::BLIND.0 | Self::ASTRAY.0 | Self::HALLUCINATING.0 | Self::SICK.0);
    /// Those that turn a step or a spell astray.
    pub const ASTRAY: Conditions = Conditions(Self::CONFUSED.0 | Self::STUNNED.0);

    /// Whether any of `these` shows.
    pub fn has(self, these: Conditions) -> bool {
        self.0 & these.0 != 0
    }

    /// Those of `self` that `o` does not have.
    pub fn beyond(self, o: Conditions) -> Conditions {
        Conditions(self.0 & !o.0)
    }

    /// Reads the status line's words, long or as the terminal shortens them.
    pub fn of_words(line: &str) -> Conditions {
        let bit = |w: &str| match w {
            "Stone" | "Ston" => Self::STONING,
            "Slime" | "Slim" => Self::SLIMED,
            "Strngl" | "Stngl" => Self::STRANGLED,
            "FoodPois" | "Fpois" | "FPois" => Self::FOOD_POISONED,
            "TermIll" | "Ill" => Self::ILL,
            "Blind" | "Blnd" => Self::BLIND,
            "Deaf" | "Def" => Self::DEAF,
            "Conf" | "Cnf" => Self::CONFUSED,
            "Stun" => Self::STUNNED,
            "Hallu" | "Hal" => Self::HALLUCINATING,
            "Lev" => Self::LEVITATING,
            "Fly" => Self::FLYING,
            "InLava" => Self::IN_LAVA,
            "Grab" => Self::GRABBED,
            "Held" => Self::HELD,
            _ => Conditions(0),
        };
        Conditions(words(line).fold(0, |b, w| b | bit(w).0))
    }
}

/// What a message says, for those a rule acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Said {
    /// A monster cursed what the hero carries.
    CursedItems,
    /// A scroll of remove curse did its work.
    CursesLifted,
    /// The hero's own experience level is this one now. In another body the status line does not show it.
    Level(u8),
    /// Potions broke on the hot ground of Gehennom as they were put down.
    Shattered,
    /// The Book of the Dead is cursed: nothing of it can be read on the vibrating square.
    Scrambled,
    /// No bag opens: the weapon and the shield are both cursed to the hero's hands.
    HandsStuck,
    /// A drum of earthquake shook the ground.
    Rumbled,
    /// Or only made a noise, with no charge left.
    Deafening,
    /// The hero has it for good.
    Gained(Prop),
    Lost(Prop),
    /// An amulet of life saving went: the hero had died.
    LifeSaved,
    /// The hero killed it.
    Killed(Option<Species>),
    /// It died of something else in the hero's sight.
    Died(Option<Species>),
    /// It went off by itself, and is somewhere on the hero's level.
    Vanished(Option<Species>),
    /// It came to the hero, seen or not.
    Came(Option<Species>),
    /// A death ray hit it, and it lives.
    Withstood(Option<Species>),
    /// Its amulet of life saving went: it had died, and lives.
    Spared(Option<Species>),
    /// It drank a cursed potion of gain level or fled up the stairs, and is on the level above.
    Rose(Option<Species>),
    /// It fled down the stairs, and is on the level below.
    Sank(Option<Species>),
    /// The Wizard made another of himself.
    Doubled,
    /// It read a scroll of teleportation, or one that may be.
    Scrolled(Option<Species>),
    /// It read one, and is still there.
    Stayed(Option<Species>),
    /// It was changed into another before the hero's eyes.
    Turned(Option<Species>, Option<Species>),
    /// A monster picked up what the words name.
    PickedUp {
        what: String,
        by: Option<Species>,
    },
    /// It struck with what the words name.
    Wielded {
        what: String,
        by: Option<Species>,
    },
    /// The hero's weapon fell: under who has the whip that pulled it, or at the hero's feet.
    Disarmed {
        under: Option<Species>,
    },
    /// Someone took what the words name.
    Stole {
        what: String,
        by: Option<Species>,
    },
    /// The hero may wish.
    Wish,
    /// A djinni came out of a potion or a lamp.
    Djinni,
    /// It gave no wish.
    DjinniNoWish,
    /// A throne vanished, or a fountain dried up.
    SourceGone,
    /// The pipes of a sink broke, and a fountain stands in its place.
    PipesBroke,
    /// The hero sat on a throne.
    Enthroned,
    /// It sat on something else, as what lies on a throne.
    SatOnThing,
    QuestCalled,
    /// The Amulet grants the wish it has for whoever takes it first.
    AmuletTaken,
    /// The leader will not have the hero yet.
    QuestRefused,
    /// Inside the Sanctum's temple, whose priest is hostile from now.
    Infidel,
    /// The ritual opened the stairs to the Sanctum under the hero. A blind one does not see them: it stood on them for eight seconds,
    /// looking for a way there.
    Stairwell,
    Vibration,
    /// The level lets nobody teleport within it.
    NoTeleport,
    /// Whether the hero has the power to teleport of its own, in any body (`eat.c` `givit`, `teleport.c` `dotele`).
    Teleports(bool),
    /// The Amulet's holder was thrown back down.
    MysteriousForce,
    /// A level teleport or a dig the level does not allow.
    LevelForbids,
    HardFloor,
    /// Rock, a wall or a tree that nothing digs through.
    HardWall,
    /// The wand is empty, or the thing does nothing.
    NothingHappens,
    /// The instrument of this name has no magic in it, or none left.
    Plain(&'static str),
    /// A scroll of charging gave the wand of polymorph its charges.
    Recharged,
    ThinAir,
    DoorLocked,
    /// Written before the locked door of a shop.
    ShopClosed,
    DoorOpened,
    Engulfed,
    Prayed,
    /// Its god hears it.
    Heard,
    PrayerOver,
    /// A deed changed the hero's Luck by so much.
    Luck(i8),
    /// It killed its Quest's leader or one of his guardians, and its god is angry.
    Betrayal,
    /// So did the day the game was begun on, for good.
    Moon(i8),
    StairsGone,
    /// The hero caught lycanthropy, or was cured of it.
    Were(bool),
    /// The candles of a cursed Candelabrum went out as they were lit.
    Flickered,
    /// Candles that burn have so many turns left (`timeout.c` `burn_object`).
    Wick(i64),
    /// It fumbles (`timeout.c` `slip_or_trip`, `dig.c` `dig`), for its gloves, its boots or ice.
    Fumbled,
    /// The ritual failed for something that is cursed.
    Amiss,
    /// It failed with the candles lit, for the Bell.
    Jinxed,
}

/// Each message is searched for these in order. The first stands.
const WORDS: &[(&str, Said)] = &[
    ("You feel as if you need some help", Said::CursedItems),
    // Vlad's throne makes some of all that it carries cursed and others blessed, and any throne may curse some (`sit.c`).
    ("You feel like you need some help", Said::CursedItems),
    ("A curse upon thee for sitting", Said::CursedItems),
    ("malignant aura surround", Said::CursedItems),
    ("black glow surround", Said::CursedItems),
    ("You feel like someone is helping you", Said::CursesLifted),
    ("You feel in touch with the Universal Oneness", Said::CursesLifted),
    ("from the heat!", Said::Shattered),
    ("a shattering noise", Said::Shattered),
    ("for a moment, then die", Said::Flickered),
    (" getting short", Said::Wick(75)),
    (" flicker low", Said::Wick(15)),
    (" flickers low", Said::Wick(15)),
    // Over its own feet, or over what lies there.
    ("You trip over ", Said::Fumbled),
    ("You slip and nearly fall", Said::Fumbled),
    ("You slip on a banana peel", Said::Fumbled),
    ("You flounder.", Said::Fumbled),
    ("You stumble.", Said::Fumbled),
    ("You make a lot of noise", Said::Fumbled),
    ("You fumble and drop ", Said::Fumbled),
    ("something is amiss", Said::Amiss),
    ("one of your relics is cursed", Said::Jinxed),
    ("runes appear scrambled", Said::Scrambled),
    ("You have no free hand", Said::HandsStuck),
    ("Book seems to be ignoring you", Said::Scrambled),
    ("thunderous rolling", Said::Rumbled),
    ("You beat a deafening row", Said::Deafening),
    ("You feel a strange mental acuity", Said::Gained(Prop::Telepathy)),
    ("You feel very jumpy", Said::Teleports(true)),
    ("You feel diffuse", Said::Teleports(true)),
    ("You feel less jumpy", Said::Teleports(false)),
    ("You don't know that spell", Said::Teleports(false)),
    ("You can't cast that spell", Said::Teleports(false)),
    ("You are not able to teleport at will", Said::Teleports(false)),
    ("You feel in control of yourself", Said::Gained(Prop::TeleportControl)),
    ("You feel controlled", Said::Gained(Prop::TeleportControl)),
    // A Wizard or a Monk drained under the 17th level (`attrib.c`).
    ("You feel uncontrolled", Said::Lost(Prop::TeleportControl)),
    ("You feel healthy", Said::Gained(Prop::PoisonResistance)),
    ("You feel especially healthy", Said::Gained(Prop::PoisonResistance)),
    ("You feel wide awake", Said::Gained(Prop::SleepResistance)),
    ("Your medallion begins to glow", Said::LifeSaved),
    ("Your medallion feels warm", Said::LifeSaved),
    ("You may wish for an object", Said::Wish),
    ("grants you a wish", Said::Wish),
    ("a djinni emerges", Said::Djinni),
    ("a djinni rises", Said::Djinni),
    ("It is about time", Said::DjinniNoWish),
    ("You freed me", Said::DjinniNoWish),
    ("disturbed me", Said::DjinniNoWish),
    ("grateful for its release", Said::DjinniNoWish),
    ("The throne vanishes in a puff of logic", Said::SourceGone),
    ("The fountain dries up", Said::SourceGone),
    ("The pipes break!", Said::PipesBroke),
    ("You sit on the opulent throne", Said::Enthroned),
    ("You sit on the ", Said::SatOnThing),
    ("You receive a faint telepathic message", Said::QuestCalled),
    ("You again sense", Said::QuestCalled),
    ("The Amulet is bestowing a wish upon you", Said::AmuletTaken),
    ("you are not yet", Said::QuestRefused),
    ("you have entered Moloch's Sanctum", Said::Infidel),
    ("You feel a strange vibration", Said::Vibration),
    ("at the top of a stairwell leading down", Said::Stairwell),
    ("mysterious force prevents you from teleporting", Said::NoTeleport),
    ("Double Trouble...", Said::Doubled),
    ("mysterious force", Said::MysteriousForce),
    ("You feel very disoriented for a moment", Said::LevelForbids),
    ("You shudder for a moment", Said::LevelForbids),
    ("here is too hard to dig in", Said::HardFloor),
    ("the wall here is too hard", Said::HardFloor),
    ("This wall is too hard", Said::HardWall),
    ("This tree seems to be petrified", Said::HardWall),
    ("glows then fades", Said::HardWall),
    ("The tree shudders but is unharmed", Said::HardWall),
    ("Nothing happens", Said::NothingHappens),
    // One with magic in it "produces very attractive music" or "soft music" (`music.c` `do_improvisation`).
    ("Your harp twangs", Said::Plain("harp")),
    ("Your harp produces a lilting melody", Said::Plain("harp")),
    ("Your harp produces a familiar, lilting melody", Said::Plain("harp")),
    ("The flute toots", Said::Plain("flute")),
    ("The flute trills", Said::Plain("flute")),
    ("Your wand of polymorph glows", Said::Recharged),
    ("You attack thin air", Said::ThinAir),
    ("This door is locked", Said::DoorLocked),
    ("Closed for inventory", Said::ShopClosed),
    ("The door opens", Said::DoorOpened),
    ("crashes open", Said::DoorOpened),
    ("engulfs you", Said::Engulfed),
    ("swallows you whole", Said::Engulfed),
    ("You begin praying", Said::Prayed),
    ("You are surrounded by a shimmering light", Said::Heard),
    ("You finish your prayer", Said::PrayerOver),
    ("You murderer", Said::Luck(-2)),
    // It killed its pet, the second in a hallucination.
    ("the rumble of distant thunder", Said::Luck(-1)),
    ("the studio audience applaud", Said::Luck(-1)),
    ("That was a bad idea", Said::Betrayal),
    ("That was probably a bad idea", Said::Betrayal),
    ("Whoopsie-daisy", Said::Betrayal),
    ("That's bad luck", Said::Luck(-2)),
    // Two to five.
    ("You cannibal", Said::Luck(-5)),
    ("You feel your luck is changing", Said::Luck(1)),
    ("Full moon tonight", Said::Moon(1)),
    ("Bad things can happen on Friday the 13th", Said::Moon(-1)),
    ("The stairs are gone", Said::StairsGone),
    ("You feel feverish", Said::Were(true)),
    ("You feel purified", Said::Were(false)),
    // Holy water burns a chaotic hero, and cures it all the same. A Wizard wished for more of it and drank for 100 s.
    ("Your affinity to ", Said::Were(false)),
];

impl Said {
    /// What `message` says, sentence by sentence.
    pub fn read(message: &str) -> impl Iterator<Item = Said> {
        message.split_inclusive(['!', '.']).filter_map(Said::sentence)
    }

    fn sentence(s: &str) -> Option<Said> {
        let s = s.trim();
        let word = |w: &str| s.strip_prefix(w);
        // Each role takes leave in its own words (`role.c` `Goodbye`).
        const LEAVES: [&str; 5] = ["Goodbye", "Fare thee well", "Sayonara", "Aloha", "Farvel"];
        let level = |s: &str| s.trim_end_matches('.').parse::<u8>().ok();
        let lost = LEAVES.iter().find_map(|w| word(w)?.strip_prefix(" level "));
        let won = word("Welcome to experience level ").or_else(|| word("Welcome back to experience level "));
        if let Some(n) = lost
            .and_then(level)
            .map(|n| n.saturating_sub(1).max(1))
            .or(won.and_then(level))
        {
            return Some(Said::Level(n));
        }
        if let Some(who) = word("You kill ").or_else(|| word("You destroy ")) {
            return Some(Said::Killed(species(who)));
        }
        for dies in [" is killed", " is destroyed", " is disintegrated", " turns to stone"] {
            // A breath takes his shield before him: heroes saw the high priest dead by "his wooden shield is disintegrated", and went for an
            // Amulet that he still had.
            if let Some((who, _)) = s.split_once(dies).filter(|(who, _)| !who.contains("'s ")) {
                return Some(Said::Died(species(who)));
            }
        }
        for comes in [
            " suddenly appears next to you",
            " appears next to you",
            " appears close by",
            " vanishes and reappears",
        ] {
            if let Some((who, _)) = s.split_once(comes) {
                return Some(Said::Came(species(who)));
            }
        }
        if let Some(who) = s.strip_suffix(" vanishes!") {
            return Some(Said::Vanished(species(who)));
        }
        if let Some(who) = word("The death ray hits ") {
            return Some(Said::Withstood(species(who)));
        }
        if let Some((who, _)) = s.split_once("'s medallion begins to glow") {
            return Some(Said::Spared(species(who)));
        }
        let up = s.split_once(" rises up, through the ");
        if let Some((who, _)) = up.or_else(|| s.split_once(" escapes upstairs")) {
            return Some(Said::Rose(species(who)));
        }
        if let Some((who, _)) = s.split_once(" escapes downstairs") {
            return Some(Said::Sank(species(who)));
        }
        if let Some((who, what)) = s.split_once(" reads ")
            && what.contains("scroll")
        {
            // A Priest is told of its curse, and a hero who does not know its kind of its label. Whoever reads one to get away and is
            // still there has read another.
            let other = what.contains("scroll of ") && !what.contains("teleportation");
            return (!other).then(|| Said::Scrolled(species(who)));
        }
        let held = s
            .split_once(" prevents ")
            .and_then(|(_, who)| who.strip_suffix(" from teleporting!"));
        // Of the hero herself it tells of the level.
        let held = held.filter(|who| *who != "you");
        if let Some(who) = s.strip_suffix(" shudders for a moment.").or(held) {
            return Some(Said::Stayed(species(who)));
        }
        if let Some((who, into)) = s.split_once(" turns into ") {
            let into = into.strip_prefix("a ").or(into.strip_prefix("an ")).unwrap_or(into);
            return Some(Said::Turned(species(who), species(into)));
        }
        if let Some((by, what)) = s.split_once(" picks up ") {
            return Some(Said::PickedUp {
                what: what.to_owned(),
                by: species(by),
            });
        }
        if let Some((by, what)) = s.split_once(" swings ") {
            return Some(Said::Wielded {
                what: what.to_owned(),
                by: species(by),
            });
        }
        if s.starts_with("You find you must drop your ") || s == "You drop your gloves and weapon!" {
            return Some(Said::Disarmed { under: None });
        }
        if let Some((who, what)) = s.split_once(" yanks ") {
            return match species(who) {
                _ if !what.contains(" from your ") => Some(Said::Disarmed { under: None }),
                None => None,
                under => Some(Said::Disarmed { under }),
            };
        }
        for steals in [" steals ", " snatches ", " stole "] {
            if let Some((by, what)) = s.split_once(steals) {
                return Some(Said::Stole {
                    what: what.trim_end_matches(['!', '.']).to_owned(),
                    by: species(by),
                });
            }
        }
        WORDS.iter().find(|(w, _)| s.contains(w)).map(|(_, said)| said.clone())
    }
}

/// The monster `words` name: "the invisible Wizard of Yendor!".
fn species(words: &str) -> Option<Species> {
    let mut w = words.trim_end_matches(['!', '.']);
    for lead in ["The ", "the ", "poor ", "invisible ", "peaceful ", "saddled "] {
        w = w.strip_prefix(lead).unwrap_or(w);
    }
    Species::named(w).or_else(|| Species::named(w.split(" of ").next()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shield_that_is_gone_is_nobodys_death() {
        let said = |m: &str| Said::read(m).collect::<Vec<_>>();
        assert_eq!(said("The high priest of Moloch's wooden shield is disintegrated!"), []);
        let dead = Said::Died(Some(Species::HIGH_CLERIC));
        assert_eq!(said("The high priest of Moloch is disintegrated!"), [dead]);
    }

    /// `exper.c`: the level that is left is told, and the one that is come to.
    #[test]
    fn a_level_lost_or_won_is_heard_in_another_body() {
        let said = |m: &str| Said::read(m).collect::<Vec<_>>();
        assert_eq!(said("Vlad the Impaler bites!  Goodbye level 14."), [Said::Level(13)]);
        assert_eq!(said("Fare thee well level 9."), [Said::Level(8)]);
        assert_eq!(said("Welcome to experience level 15."), [Said::Level(15)]);
        assert_eq!(said("Welcome back to experience level 12."), [Said::Level(12)]);
        assert_eq!(said("Welcome to David's treasure zoo!"), []);
    }
}
