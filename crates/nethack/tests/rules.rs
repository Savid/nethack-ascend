//! What must hold of the rules, whatever the game shows and whatever a run's games came to.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use nethack::call::{Decision, Move};
use nethack::conduct::{Conduct, Conducts};
use nethack::copies::Fared;
use nethack::data::role::Role;
use nethack::data::{Class, Kind, Slot, Species};
use nethack::geom::{Branch, CELLS, COLS, Dir, Place, Spot, Square};
use nethack::guard::keys::commands;
use nethack::image::Character;
use nethack::kit::{Goal, Wish};
use nethack::legs::Holder;
use nethack::legs::book::{BEDS, reaches, vantage};
use nethack::legs::climb;
use nethack::legs::fit::Chore;
use nethack::legs::planes::Tunnels;
use nethack::legs::stock::Buy;
use nethack::map::route::{Reach, Way, route};
use nethack::map::{Dungeon, Terrain};
use nethack::no_wishscum::ready::Part;
use nethack::no_wishscum::{ink, jump, past, shape};
use nethack::proto::reply::{Answer, Monster, Mood, Outcome, Status, Thing};
use nethack::proto::{Request, Row, View};
use nethack::race::watch::{Bare, Course};
use nethack::race::{Race, ground};
use nethack::rules::*;
use nethack::ruleset::{ANY, NO_WISHSCUM, ONE_LIFE, Ruleset};
use nethack::scout;
use nethack::state::{Alignment, Artifact, Bless, Deed, Form, Item, Kill, Prop, Relics, Sighting, State, Tries, Worn};
use nethack::text::{Conditions, Hunger, Load};
use proptest::prelude::*;

fn item(kind: Kind, count: u32, bless: Bless) -> Item {
    Item {
        id: 1,
        letter: None,
        kind,
        count,
        bless,
        spe: 0,
        eroded: 0,
        greased: false,
        lit: false,
        look: String::new(),
        artifact: None,
        of: None,
        worn: Worn(0),
        name: String::new(),
        contents: Vec::new(),
    }
}

/// What a granted wish puts in the pack, worn if it can be.
fn grant(s: &mut State, w: Wish, count: u32) {
    let info = w.kind.info();
    let worn = match info.class {
        Class::Armor => 1,
        Class::Amulet if !s.pack.items.iter().any(|i| i.worn.has(Worn::AMULET)) => Worn::AMULET.0,
        _ => 0,
    };
    let id = s.pack.items.len() as u32 + 1;
    s.pack.items.push(Item {
        id,
        letter: Some('a'),
        spe: if info.class == Class::Wand { 4 } else { 2 },
        look: if w.smoky { "smoky" } else { "" }.to_owned(),
        artifact: w.artifact,
        worn: Worn(worn),
        name: w.to_string(),
        ..item(
            if w.smoky { Kind::POT_BLINDNESS } else { w.kind },
            if w.count == 1 { 1 } else { count },
            w.bless,
        )
    });
}

/// A row of the player's view on a turn, with its other members.
fn view(turn: i64, rest: &str) -> Row {
    let row = format!(r#"{{"k":"view","t":{turn},{rest}}}"#);
    Row::read(row.as_bytes()).expect("a row")
}

fn says(turn: i64, text: &str) -> Row {
    view(turn, &format!(r#""said":[[{turn},"{text}"]]"#))
}

/// The row by which a hero comes to hold these things, each by its number, kind and count.
fn holds(s: &State, things: &[(u32, Kind, u32)]) -> Row {
    let thing = |(n, kind, count): &(u32, Kind, u32)| {
        let letter = (b'a' + *n as u8) as char;
        let kind = kind.0;
        format!(r#"{{"n":{n},"let":"{letter}","name":"a thing","cls":"(","kind":{kind},"quan":{count}}}"#)
    };
    let gone = s
        .pack
        .all()
        .map(|i| i.id)
        .filter(|id| things.iter().all(|t| t.0 != *id));
    let (gone, things): (Vec<u32>, Vec<String>) = (gone.collect(), things.iter().map(thing).collect());
    view(9, &format!(r#""less":{gone:?},"inv":[{}]"#, things.join(",")))
}

/// The Amulet grants its wish before the pack that holds it is told of. By the player's view every hero wished from the list of the way
/// down, and crossed Water from bubble to bubble.
#[test]
fn the_amulet_s_own_wish_is_for_the_climb() {
    let mut s = State::default();
    s.hero.place = Place::new(Branch::Gehennom, 21);
    let breathes = |s: &State| s.next_wish().map(|w| w.kind) == Some(Kind::AMULET_OF_MAGICAL_BREATHING);
    assert!(!breathes(&s));
    s.take(says(9, "The Amulet is bestowing a wish upon you!"));
    assert!(breathes(&s));
}

/// The view counts a thing that is picked up again as new. A hero who had the Amulet back from a thief took it for an imitation.
#[test]
fn the_view_s_hero_knows_what_a_thief_had() {
    let amulet = |n: u32| {
        let look = Kind::AMULET_OF_YENDOR.0;
        format!(r#""inv":[{{"n":{n},"let":"A","name":"the Amulet of Yendor","cls":"\"","look":{look}}}]"#)
    };
    let mut s = State::default();
    let said = r#""whole":1,"said":[[5,"The Amulet is bestowing a wish upon you!"]]"#;
    s.take(view(5, &format!("{said},{}", amulet(1))));
    assert!(s.pack.relics().amulet);
    s.take(view(6, r#""less":[1]"#));
    assert!(!s.pack.relics().amulet && s.robbed.len() == 1);
    s.take(view(7, &amulet(2)));
    assert!(s.pack.relics().amulet && s.robbed.is_empty());
    s.take(view(8, r#""less":[2]"#));
    assert!(!s.pack.relics().amulet && s.robbed.len() == 1);
}

/// The Amulet is warm somewhere on the way between two squares, and the game measures as the crow flies: a run aslant goes farther than its steps.
/// A square that is taken for too far off would hide the portal from every copy.
#[test]
fn the_warmth_of_the_amulet_leaves_no_square_out_that_may_hold_the_portal() {
    let felt = |from: (u8, u8), to: (u8, u8), off: (i32, i32)| {
        let mut bare = Bare::default();
        bare.warms(Square::new(from.0, from.1), Square::new(to.0, to.1), off);
        move |x, y| bare.against(Square::new(x, y)) == 0
    };
    let (hot, warm) = (felt((20, 10), (20, 10), (0, 3)), felt((20, 10), (20, 10), (8, 12)));
    // Each may have been felt a square to the side.
    assert!(hot(24, 10) && hot(24, 11) && !hot(24, 12) && !hot(25, 10) && hot(20, 10));
    assert!(!warm(26, 10) && warm(27, 10) && warm(33, 10) && !warm(34, 10));
    // On its way from one to the other it was 12 off at the first, and at the last it is 20.
    let run = felt((20, 10), (28, 2), (8, 12));
    assert!(run(8, 10) && run(28, 14) && !run(6, 10));
}

/// A cockatrice had died on Vlad's throne, and a Priest took its corpse up with bare hands in six lives in a row.
#[test]
fn bare_hands_leave_a_cockatrices_corpse_on_a_throne() {
    let lies = |here: &str, gloves: bool| {
        let mut s = State::default();
        s.view.here = Some(here.to_owned());
        if gloves {
            s.pack.items.push(Item {
                worn: Worn(0x10),
                ..item(Kind::GAUNTLETS_OF_POWER, 1, Bless::Uncursed)
            });
        }
        s.lies_stony()
    };
    let throne = |what: &str| format!("There is an opulent throne here; {what}");
    assert!(lies(&throne("a cockatrice corpse"), false));
    assert!(lies(&throne("an arrow; 2 chickatrice corpses"), false));
    assert!(!lies(&throne("a cockatrice corpse"), true));
    assert!(!lies(&throne("a cockatrice egg; a newt corpse"), false));
}

/// A Valkyrie's Amulet left two squares of Earth for the portal. Both had been ticked off, one by a copy that stood on the portal and was not taken
/// through, and nobody went back.
#[test]
fn one_copy_alone_does_not_rule_a_portal_out() {
    let mut s = State {
        dungeon: dungeon(1, 0),
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 1);
    let mut bare = Bare::default().from(&s);
    let at = Square::new(47, 7);
    bare.of(&s).expect("the same level").insert(at);
    assert!(bare.looked(at, true));
    bare.warms(Square::new(48, 7), Square::new(48, 7), (0, 3));
    assert!(!bare.looked(at, true) && bare.looked(at, false));
    bare.portal = Some(at);
    bare.stands(at);
    bare.stands(at);
    assert!(!bare.looked(at, true) && bare.portal == Some(at));
    bare.stands(at);
    assert!(bare.looked(at, true) && bare.portal.is_none());
}

/// A hero that dies on the next plane goes on from a save on the last one, whose portal its copies had found.
#[test]
fn what_was_found_out_about_a_plane_is_there_when_a_hero_comes_back_to_it() {
    let on = |dl: u8| {
        let mut s = State {
            dungeon: dungeon(dl, 0),
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Gehennom, dl);
        s
    };
    let (first, next) = (on(1), on(2));
    let mut bare = Bare::default().from(&first);
    bare.portal = Some(Square::new(20, 10));
    let bare = bare.from(&next);
    assert!(bare.here(&next) && bare.portal.is_none() && bare.knows(&first));
    assert_eq!(bare.from(&first).portal, Some(Square::new(20, 10)));
    // So are the places that copies looked at on the Plane of Water, and a set of them goes on from there.
    let mut bare = Bare::default().from(&first);
    bare.looks = 7;
    let bare = bare.from(&first).from(&next);
    assert_eq!((bare.looks, bare.from(&first).looks), (0, 7));
    // Where it saw the portal for itself on its way through, no copy had to.
    let mut on_the_next = next.clone();
    let mut both = (*first.dungeon).clone();
    both.portal(first.hero.place, Square::new(30, 12));
    on_the_next.dungeon = Arc::new(both);
    let mut bare = Bare::default().from(&first);
    bare.finds(&on_the_next);
    assert_eq!(bare.from(&next).from(&first).portal, Some(Square::new(30, 12)));
}

/// Nothing tells a hero that a scroll it holds is cursed, and a Valkyrie looked for the portal of the Plane of Earth for 164 s with one that would have
/// shown it.
#[test]
fn a_scroll_that_may_be_cursed_is_read_once_on_earth_and_on_air() {
    let on = |dl: u8| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let hero = format!(r#"{{"x":20,"y":5,"dn":7,"dl":{dl},"dep":{}}}"#, i16::from(dl) - 6);
        s.take(view(5, &format!(r#""whole":1,"hero":{hero},"land":[[0,19,{CELLS}]]"#)));
        s.pack.items.push(Item {
            letter: Some('z'),
            ..item(Kind::SCR_GOLD_DETECTION, 1, Bless::Uncursed)
        });
        s
    };
    assert_eq!(
        [5, 4, 3, 2].map(|dl| on(dl).doubts_scroll()),
        [true, true, false, false]
    );
    let with = |change: fn(&mut State)| {
        let mut s = on(5);
        change(&mut s);
        s.doubts_scroll()
    };
    assert!(
        !with(|s| s.pack.items[0].name = "an uncursed scroll of gold detection".to_owned()),
        "it is known for uncursed"
    );
    assert!(!with(|s| s.found.doubted = Some(s.hero.place)), "its copies did");
    assert!(
        !with(|s| s.pack.items[0].bless = Bless::Cursed),
        "it is known for cursed"
    );
    assert!(
        !with(|s| s.pack.items.push(item(Kind::POT_CONFUSION, 1, Bless::Uncursed))),
        "it can confuse itself"
    );
}

/// What lies in rock hides it, and the game says nothing to a step there. A Barbarian on the Plane of Earth stepped at such a square for ever.
#[test]
fn a_tunnel_goes_round_a_step_that_was_refused() {
    let mut made = dungeon(1, 0);
    let place = Place::new(Branch::Gehennom, 1);
    let (from, to) = (Square::new(5, 5), Square::new(6, 5));
    let first = |d: &Dungeon| Tunnels::new(d.level(place).expect("a level"), to, &[], Some(12)).first(from);
    assert_eq!(first(&made), Some(Dir::L));
    Arc::make_mut(&mut made).refused(place, from, Dir::L);
    assert!(first(&made).is_some_and(|d| d != Dir::L));
    // Dug through it is open.
    Arc::make_mut(&mut made).opened(place, from, Dir::L);
    assert_eq!(first(&made), Some(Dir::L));
}

/// A Barbarian had an imitation before the Amulet. When a thief took the Amulet she climbed on with the other.
#[test]
fn what_a_thief_leaves_is_no_amulet() {
    let amulet = |n: u32, letter: char| {
        let look = Kind::AMULET_OF_YENDOR.0;
        format!(r#"{{"n":{n},"let":"{letter}","name":"the Amulet of Yendor","cls":"\"","look":{look}}}"#)
    };
    let mut s = State::default();
    s.take(view(4, &format!(r#""whole":1,"inv":[{}]"#, amulet(1, 'I'))));
    assert!(!s.pack.relics().amulet);
    let said = r#""said":[[5,"The Amulet is bestowing a wish upon you!"]]"#;
    s.take(view(5, &format!(r#"{said},"inv":[{}]"#, amulet(2, 'R'))));
    assert!(s.pack.relics().amulet);
    s.take(view(6, r#""less":[2]"#));
    assert!(!s.pack.relics().amulet && s.robbed.len() == 1);
    s.take(view(7, &format!(r#""inv":[{}]"#, amulet(3, 'R'))));
    assert!(s.pack.relics().amulet && s.robbed.is_empty());
}

/// She read a cursed scroll to jump by, and took the next one of its kind for cursed: it is another scroll. And whom a square no
/// longer names is not there any more, though something is.
#[test]
fn what_is_new_by_the_view_is_not_the_old() {
    let kind = Kind::SCR_TELEPORTATION.0;
    let scroll = |n: u32, bless: &str| {
        format!(r#""inv":[{{"n":{n},"let":"j","name":"a scroll","cls":"?","kind":{kind},"look":{kind}{bless}}}]"#)
    };
    let mut s = State::default();
    s.reached.extend(Goal::ALL);
    s.take(view(
        5,
        &format!(
            r#""whole":1,"mon":[{{"i":730,"mnum":{}}}],{}"#,
            Species::ORACLE.0,
            scroll(1, r#","bless":-1"#)
        ),
    ));
    assert!(s.pack.letter('j').is_some_and(Item::cursed));
    assert_eq!(
        s.around.nearest(Species::ORACLE, s.hero.at).map(Square::cell),
        Some(730)
    );
    s.take(view(6, r#""less":[1],"mon":[{"i":730,"warn":3}]"#));
    s.take(view(7, &scroll(2, "")));
    assert!(s.pack.letter('j').is_some_and(|i| !i.cursed()));
    assert_eq!(s.around.nearest(Species::ORACLE, s.hero.at), None);
}

/// A row of the view holds her arrival and what a monster did at once there: he left the level she came to, not the one she came from.
#[test]
fn what_is_said_on_arrival_is_of_the_new_level() {
    let who = Species::ASHIKAGA_TAKAUJI;
    let quest = Branch::Quest as u8;
    let mut s = State::default();
    s.take(view(
        8,
        &format!(r#""whole":1,"hero":{{"x":9,"y":9,"dn":{quest},"dl":2}}"#),
    ));
    s.take(view(
        9,
        r#""said":[[9,"Ashikaga Takauji escapes downstairs!"]],"hero":{"x":7,"y":7,"dl":3}"#,
    ));
    assert_eq!(s.sighting(who).map(|b| b.at.place.level), Some(4));
}

/// Where rows of the view were lost, the whole of it repeats the last messages: she hears each that she was not told of, once, though a
/// later row was told or it came in the same turn, and puts a death where she last saw who died, for she may have left that level.
#[test]
fn a_whole_view_tells_what_was_lost() {
    let quest = Branch::Quest as u8;
    let who = Species::ASHIKAGA_TAKAUJI;
    let mut s = State::default();
    let newt = r#"[4,"You kill the newt!"]"#;
    let boss = r#"[6,"You kill Ashikaga Takauji!"]"#;
    s.take(view(
        5,
        &format!(r#""whole":1,"said":[{newt}],"hero":{{"x":9,"y":9,"dn":{quest},"dl":3}}"#),
    ));
    s.take(view(6, &format!(r#""mon":[{{"i":730,"mnum":{}}}]"#, who.0)));
    // The row of his death is lost, and one after it in that turn is told.
    s.take(view(6, r#""said":[[6,"You kill the newt!"]]"#));
    let whole = format!(
        r#""whole":1,"heard":[{newt},{boss},[6,"You kill the newt!"]],"hero":{{"x":9,"y":9,"dn":{quest},"dl":2}}"#
    );
    for _ in 0..2 {
        s.take(view(9, &whole));
        assert_eq!(s.kills.len(), 3);
        assert_eq!(s.fell(who).map(|at| (at.place.level, at.at.cell())), Some((3, 730)));
    }
    // What is new with it is told twice in the row.
    let new = r#"[9,"You kill the jackal!"]"#;
    s.take(view(
        9,
        &format!(r#""whole":1,"heard":[{newt},{boss},[6,"You kill the newt!"],{new}],"said":[{new}]"#),
    ));
    assert_eq!(s.kills.len(), 4);
}

/// No screen shows Luck or how long a god will hear no prayer: the hero counts both by what it did and was told. One killed her pet
/// in a hallucination, thought nothing of it, and every wish came cursed for 420 turns.
#[test]
fn the_hero_keeps_count_of_its_luck_and_its_prayers() {
    let told = |s: &mut State, turn: i64, texts: &[&str]| {
        s.hero.turn = turn;
        for text in texts.iter().chain(&[""]) {
            s.take(says(turn, text));
        }
        (s.luck(), nethack::guard::prayer_heard(s))
    };
    let begun = "You begin praying to Amaterasu.";
    let heard = [
        begun,
        "You are surrounded by a shimmering light.",
        "You finish your prayer.",
    ];
    let pet = ["You kill poor little dog!", "You hear the studio audience applaud!"];
    let mut s = State::default();
    let days: [(i64, &[&str], (i8, bool)); 11] = [
        // A god helps one in trouble from a wait of 200, and it starts at 300.
        (50, &[], (0, false)),
        (101, &[], (0, true)),
        (110, &heard, (0, false)),
        (900, &[], (0, true)),
        (901, &["You murderer!"], (-2, false)),
        (1199, &[], (-2, false)),
        (1200, &[], (-1, false)),
        (1800, &[], (0, true)),
        (2000, &pet, (-1, false)),
        (2400, &[], (0, true)),
        (2401, &[begun, "You finish your prayer."], (-3, false)),
    ];
    for (turn, texts, stands) in days {
        assert_eq!(told(&mut s, turn, texts), stands, "on turn {turn}");
    }
    // Her Quest's artifact gives 3 and keeps what is good, and cursed it takes 3 and keeps what is bad.
    for (bless, now, later) in [
        (Bless::Blessed, -1, 2),
        (Bless::Uncursed, -1, -1),
        (Bless::Cursed, -7, -7),
    ] {
        let mut s = State::default();
        let wish = Wish {
            artifact: Some(Artifact::Quest),
            ..Wish::stack(1, bless, Kind::KATANA)
        };
        grant(&mut s, wish, 1);
        assert_eq!(told(&mut s, 599, &["That was probably a bad idea..."]), (now, false));
        assert_eq!(told(&mut s, 1200, &[]).0, later);
    }
}

/// The game tells a cure in other words to a chaotic hero, whom holy water burns.
#[test]
fn holy_water_cures_a_chaotic_hero_too() {
    for cured in [
        "You feel full of awe.  You feel purified.",
        "This burns like acid!  Your affinity to wererats disappears!",
    ] {
        let mut s = State::default();
        s.take(says(1, "You feel feverish."));
        assert!(s.hero.lycanthrope);
        s.take(says(2, cured));
        assert!(!s.hero.lycanthrope, "{cured}");
    }
}

/// A scroll of remove curse tells nobody whether it was blessed, and frees the whole pack if it was. Scrolls of charging are tried again then. The
/// potions that lift her are worth too much as cursed ones to be taken for others.
#[test]
fn a_lifted_curse_lets_scrolls_of_charging_be_tried_again() {
    let (fills, gain) = (Kind::SCR_CHARGING, Kind::POT_GAIN_LEVEL);
    for (bless, text, left) in [
        (Bless::Uncursed, "You feel like someone is helping you.", (0, 3)),
        (Bless::Blessed, "You feel like someone is helping you.", (0, 0)),
        (
            Bless::Uncursed,
            "You feel like someone is helping you.  The scroll disintegrates.",
            (5, 3),
        ),
    ] {
        let mut s = State::default();
        let pack = [
            (1, Kind::SCR_REMOVE_CURSE, 1, bless),
            (2, fills, 5, Bless::Cursed),
            (3, gain, 3, Bless::Cursed),
        ];
        s.pack.items = (pack.into_iter())
            .map(|(id, kind, count, bless)| Item {
                id,
                letter: Some((b'a' + id as u8) as char),
                ..item(kind, count, bless)
            })
            .collect();
        s.does(&Request::keys("rb").json());
        s.view.messages = vec![text.to_owned()];
        s.take(says(1, text));
        let of = |kind| s.pack.count_of(kind, Bless::Cursed);
        assert_eq!((of(fills), of(gain)), left, "{bless:?}: {text}");
    }
}

/// The climb rests on cursed potions, and no row says that what was wished for is cursed. One wish's answer was lost, its potions
/// were taken for sound, and the next move was to drink them.
#[test]
fn the_hero_knows_its_things_by_the_words_of_its_wishes() {
    let (gain, death) = (Kind::POT_GAIN_LEVEL, Kind::WAN_DEATH);
    let mut s = State::default();
    let counts = |s: &State| {
        let of = |bless| s.pack.count_of(gain, bless);
        (of(Bless::Cursed), of(Bless::Blessed), s.pack.charges(death))
    };
    let mut step = |keys: &str, wishes: bool, list: &[(u32, Kind, u32)]| {
        s.view.prompt = wishes.then(|| "For what do you wish, assistant?".to_owned());
        s.does(&Request::keys(keys).json());
        s.take(holds(&s, list));
        counts(&s)
    };
    let one = [(1, gain, 3)];
    assert_eq!(step(r"3 wet cursed potions of gain level\r", true, &one), (3, 0, 0));
    let two = [(1, gain, 3), (2, gain, 2)];
    assert_eq!(step(r"2 blessed potions of gain level\r", true, &two), (3, 2, 0));
    // Some of one stack put in the bag, or taken out, are a new thing.
    let split = [(1, gain, 1), (2, gain, 2), (3, gain, 2)];
    assert_eq!(step("m.", false, &split), (3, 2, 0));
    let wand = [(1, gain, 1), (4, death, 1)];
    let (.., full) = step(r"blessed wand of death\r", true, &wand);
    assert_eq!(step("zeh", false, &wand).2, full - 1);
    // The gamble goes out with its wish, in one run.
    let mut s = State::default();
    let wish = Request::answer("For what do you wish", r"5 cursed potions of gain level\r");
    for r in [Request::keys("qe"), wish] {
        s.may_have_done(&r.json());
    }
    s.take(holds(&s, &[(1, gain, 5)]));
    assert_eq!(counts(&s).0, 5);
    // One it found and knew nothing of was cursed, as one of those joins it, and then the rest.
    let mut s = State::default();
    s.take(holds(&s, &[(1, gain, 1)]));
    s.may_have_done(&Request::answer("For what do you wish", r"3 cursed potions of gain level\r").json());
    s.take(holds(&s, &[(1, gain, 1), (2, gain, 3)]));
    assert_eq!(counts(&s).0, 3);
    s.does(&Request::keys("m.").json());
    s.take(holds(&s, &[(1, gain, 2), (2, gain, 2)]));
    assert_eq!(counts(&s).0, 4);
    s.does(&Request::keys("m.").json());
    s.take(holds(&s, &[(1, gain, 4)]));
    assert_eq!(counts(&s).0, 4);
    // Put down and picked up again it has a new number, all of it or some, and an older wish may still be open. A Monk played what a
    // copy had done so with 56, and was given up for want of them.
    s.view.prompt = None;
    for (n, left) in [(3, 4), (4, 2)] {
        let letter = s.pack.all().next().and_then(|i| i.letter).expect("potions");
        s.does(&Request::keys(format!("d{letter}")).json());
        s.take(holds(&s, &[]));
        s.does(&Request::keys(",").json());
        s.take(holds(&s, &[(n, gain, left)]));
        assert_eq!(counts(&s).0, left);
    }
}

/// Half of all stacks laid on the hot ground of Gehennom break. A Priest thought 58 that had were still there, blind or not.
#[test]
fn potions_that_broke_on_the_ground_are_no_longer_hers() {
    let gain = Kind::POT_GAIN_LEVEL;
    for text in [
        "They shatter from the heat!",
        "You hear a shattering noise.",
        "You hear a door open.",
    ] {
        let mut s = State::default();
        s.take(holds(&s, &[(1, gain, 58)]));
        s.does(&Request::keys("db").json());
        s.take(says(1, text));
        s.take(view(1, r#""less":[1]"#));
        assert_eq!(s.laid.is_empty(), text.contains("shatter"), "{text}");
    }
}

/// A Barbarian came out of Vlad's Tower with seven candles of 200 turns, and what burns beside him in Gehennom lit them again and again. His lives began
/// from saves where they had one turn left. The game says so at 75 turns and at 15.
#[test]
fn stumps_are_no_candles_for_the_ritual() {
    let thing = |n: u32, name: &str, count: u32, lit: u8| {
        let letter = (b'a' + n as u8) as char;
        let kind = match name.split(' ').nth(1) {
            Some("candelabrum") => Kind::CANDELABRUM_OF_INVOCATION,
            Some("papyrus") => Kind::SPE_BOOK_OF_THE_DEAD,
            _ => Kind::TALLOW_CANDLE,
        };
        let kind = kind.0;
        format!(
            r#"{{"n":{n},"let":"{letter}","name":"{name}","cls":"(","kind":{kind},"look":{kind},"quan":{count},"lit":{lit}}}"#
        )
    };
    let stick = |on: u32| thing(1, &format!("a candelabrum ({on} of 7 candles attached)"), 1, 0);
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.take(view(
        100,
        &format!(r#""whole":1,"inv":[{},{}]"#, stick(0), thing(2, "7 candles", 7, 1)),
    ));
    assert!(s.candled() && s.wick(&s.pack.items[1]) == i64::MAX);
    s.take(says(300, "Your candles are getting short."));
    s.take(view(334, r#""gone":[]"#));
    assert!(s.candled(), "41 turns are left");
    s.take(view(335, r#""gone":[]"#));
    assert!(!s.candled());
    // With the Book it is not far to the square.
    s.take(view(
        335,
        &format!(r#""inv":[{}]"#, thing(4, "a papyrus spellbook", 1, 0)),
    ));
    s.take(view(359, r#""gone":[]"#));
    assert!(s.candled(), "sixteen turns are left");
    s.take(view(360, r#""gone":[]"#));
    assert!(!s.candled());
    // Unlit they burn no more, and others beside them count.
    let short = thing(2, "7 partly used candles", 7, 0);
    s.take(view(361, &format!(r#""inv":[{short}]"#)));
    s.take(view(500, r#""gone":[]"#));
    let old = s.clone();
    s.take(view(501, &format!(r#""inv":[{}]"#, thing(3, "7 candles", 7, 0))));
    assert!(s.candled());
    // On the Candelabrum the shortest one counts.
    let mut s = old;
    s.take(view(501, &format!(r#""less":[2],"inv":[{}]"#, stick(7))));
    assert_eq!(s.pack.items[0].spe, 7);
    assert!(!s.candled());
}

/// The game calls wax and tallow ones both candles. Those a hero wished for joined some she knew nothing of, and she knew none of them.
#[test]
fn candles_that_were_wished_for_tell_what_the_others_are() {
    let wax = Kind::WAX_CANDLE;
    let mut s = State::default();
    let candles = |list: &[(u32, u32)]| {
        let one = |(n, count): &(u32, u32)| {
            let letter = (b'a' + *n as u8) as char;
            format!(
                r#"{{"n":{n},"let":"{letter}","name":"candles","cls":"(","look":{},"quan":{count}}}"#,
                wax.0
            )
        };
        let list: Vec<_> = list.iter().map(one).collect();
        view(9, &format!(r#""inv":[{}]"#, list.join(",")))
    };
    s.take(candles(&[(1, 7)]));
    assert_eq!(s.pack.count(wax), 0);
    s.may_have_done(&Request::answer("For what do you wish", r"7 blessed wax candles\r").json());
    s.take(candles(&[(1, 7), (2, 7)]));
    assert_eq!(s.pack.count(wax), 7);
    s.does(&Request::keys("m.").json());
    s.take(view(9, r#""less":[2]"#));
    s.take(candles(&[(1, 14)]));
    assert_eq!(s.pack.count(wax), 14);
}

/// The symbols the view draws the ground with. A door is shut, or there is none in its doorway.
const ROCK: u8 = 0;
const NO_DOOR: u8 = 12;
const DOOR: u8 = 15;
const FLOOR: u8 = 19;

/// Checks the way between two squares of a block of 20 by 10 against a search of every way there is.
fn shortest(block: &[u8], from: usize, to: usize) {
    let inside = |i: usize| (1..=20).contains(&(i % COLS)) && i / COLS < 10;
    let what = |i: usize| {
        if inside(i) {
            block[i / COLS * 20 + i % COLS - 1]
        } else {
            ROCK
        }
    };
    let land: Vec<String> = (0..CELLS).map(|i| format!("[{i},{}]", what(i))).collect();
    let mut s = State::default();
    s.take(view(
        1,
        &format!(
            r#""whole":1,"hero":{{"x":1,"y":1,"dn":0,"dl":1,"dep":1}},"land":[{}]"#,
            land.join(",")
        ),
    ));
    let level = s.level().expect("the level");
    let at = |n: usize| Square::new((n % 20 + 1) as u8, (n / 20) as u8);
    let (from, to) = (at(from), at(to));
    let open = |s: Square| what(s.cell()) != ROCK;
    let shut = |s: Square| what(s.cell()) == DOOR;
    let steps = |s: Square, d: Dir, t: Square| {
        let (dx, dy) = d.delta();
        let side = |x: i8, y: i8| {
            Square::on_map(i16::from(s.x) + i16::from(x), i16::from(s.y) + i16::from(y)).is_some_and(open)
        };
        open(t) && (!d.diagonal() || !shut(s) && !shut(t) && (side(dx, 0) || side(0, dy)))
    };
    // How far each square is, spread a step at a time until nothing changes.
    let mut far: BTreeMap<Square, usize> = BTreeMap::from([(from, 0)]);
    let mut edge = vec![from];
    while !edge.is_empty() {
        let mut on = vec![];
        for s in edge {
            for (d, t) in s.around() {
                if steps(s, d, t) && !far.contains_key(&t) {
                    far.insert(t, far[&s] + 1);
                    on.push(t);
                }
            }
        }
        edge = on;
    }
    let path = route(level, from, to, &Way::default());
    assert_eq!(path.as_ref().map(Vec::len), far.get(&to).copied());
    // A search that ends sooner says the same of all that it was asked for.
    let (whole, most) = (Reach::new(level, from, &Way::default()), 6);
    let near = Reach::within(level, from, most, &Way::default());
    assert_eq!(Reach::of(level, from, to, &Way::default()), whole.cost(to));
    let stone = Way {
        phases: true,
        ..Way::default()
    };
    assert_eq!(
        Reach::of(level, from, to, &stone),
        Reach::new(level, from, &stone).cost(to)
    );
    for q in (0..CELLS).map(Square::of_cell) {
        let within = |r: &Reach| r.cost(q).filter(|c| *c <= most);
        assert_eq!(within(&near), within(&whole));
    }
    let mut s = from;
    for (d, t) in path.unwrap_or_default() {
        assert_eq!(s.step(d, 1), Some(t));
        assert!(steps(s, d, t));
        s = t;
    }
}

/// A level of doors beside corners, on which a way once went aslant through one.
#[test]
fn no_route_goes_aslant_through_a_door() {
    let drawn = [
        "                    ",
        " ..  ..   ......|.. ",
        ". .. ... ... .|. ...",
        ". .. .  .|.  ....  |",
        " .|.  ... .... . . .",
        ".........   ...    .",
        "..|.... . . .|.+. . ",
        ".+ . ... . ...... ..",
        "......  . .... .... ",
        "..... ...... ......|",
    ];
    let symbol = |c| match c {
        ' ' => ROCK,
        '|' => NO_DOOR,
        '+' => DOOR,
        _ => FLOOR,
    };
    shortest(&drawn.concat().chars().map(symbol).collect::<Vec<_>>(), 57, 123);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A level's map leads a walk where the screen has shown nothing, so a wrong way costs the turns and the fights of it. The
    /// way found is a way, and none is cheaper.
    #[test]
    fn a_route_is_the_shortest_there_is(rock in prop::collection::vec(any::<u8>(), 200), doors in any::<u8>(), from in 0usize..200, to in 0usize..200) {
        // A block of 20 by 10, a third of it rock, with doors here and there.
        let what = |i: usize| match rock[i] {
            0..80 => ROCK,
            r if r % 16 == doors % 16 => if r >= 160 { DOOR } else { NO_DOOR },
            _ => FLOOR,
        };
        shortest(&(0..200).map(what).collect::<Vec<_>>(), from, to);
    }

    /// Rows may come cut short. An odd state, of a hero stripped in a crowd with her wand spent, had the wish rules ask each other
    /// in a circle, and the stack's end took every game down. Whatever the state, each question comes back.
    #[test]
    fn no_state_or_word_takes_the_rules_down(
        keys in "[ -~]{0,40}", prompt in prop::option::of("[ -~]{0,40}"), row in r#"\{"k":"view"[ -~]{0,60}"#,
        items in prop::collection::vec((0u16..480, 1u32..9, 0u8..3, -3i16..8, any::<u32>(), any::<bool>()), 0..24),
        hero in (-5i32..400, 0i32..400, 1u8..30, -40i32..11, 0u8..5, any::<u32>(), -13i8..=13, any::<bool>()),
        (branch, level, djinn, reached) in (0u8..8, 1u8..50, 0u32..140, prop::collection::btree_set(0usize..13, 0..13)),
    ) {
        let mut s = State::default();
        s.view.prompt = prompt;
        let h = &mut s.hero;
        (h.hp, h.hp_max, h.xl, h.ac, h.favor.luck, h.polymorphed) = (hero.0, hero.1, hero.2, hero.3, hero.6, hero.7);
        h.hunger = [Hunger::Satiated, Hunger::Fed, Hunger::Hungry, Hunger::Weak, Hunger::Fainting][usize::from(hero.4)];
        h.conditions = Conditions(hero.5);
        h.place = Place::new(Branch::from(branch), level);
        s.wishes.djinn = djinn;
        s.reached = reached.into_iter().map(|n| Goal::ALL[n]).collect();
        for (n, (kind, count, bless, spe, worn, smoky)) in items.into_iter().enumerate() {
            let bless = [Bless::Cursed, Bless::Uncursed, Bless::Blessed][usize::from(bless)];
            grant(&mut s, Wish::stack(count, bless, Kind(kind)), count);
            let i = &mut s.pack.items[n];
            (i.letter, i.spe, i.worn) = (Some((b'a' + n as u8) as char), spe, Worn(worn));
            i.look = if smoky { "smoky" } else { "" }.to_owned();
        }
        for request in [Request::keys(keys.clone()), Request::keys(r"qa"), Request::keys("ra>")] {
            nethack::guard::refuse(&s, &request);
            nethack::guard::idles(&s, &request);
        }
        commands(&s, &keys);
        s.next_wish();
        s.buy();
        s.chore();
        s.dying();
        s.progress();
        // What one rule asks for no other may bar, or the game stands still for good.
        let keys = match nethack::call::next(&s, None) {
            Decision::Play(Move::Gamble(from, _)) => Some(from.keys(&s)),
            Decision::Play(Move::Fit) => s.chore().and_then(|c| c.keys(&s)),
            _ => None,
        };
        let barred = keys.and_then(|k| nethack::guard::refuse(&s, &Request::keys(k)));
        prop_assert!(barred.is_none(), "{:?}", barred);
        Row::read(row.as_bytes());
    }

    /// A restored game plays on from what a point's state says. What does not come back is lost for good.
    #[test]
    fn a_state_comes_back_whole(hp in -5i32..500, luck in -13i8..=13, n in 1u32..60, genocided in prop::collection::btree_set(0u16..383, 0..20)) {
        let mut s = State { ruleset: &ONE_LIFE, ..State::default() };
        (s.hero.hp, s.hero.favor.luck, s.hero.hunger) = (hp, luck, Hunger::Weak);
        s.hero.genocided = genocided.into_iter().map(Species).collect();
        s.hero.own.insert(Prop::PoisonResistance);
        grant(&mut s, Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION), n);
        s.reached.insert(nethack::kit::Goal::Gear);
        let json = serde_json::to_string(&s).expect("a state is JSON");
        let back: State = serde_json::from_str(&json).expect("and comes back");
        prop_assert_eq!(serde_json::to_string(&back).expect("JSON"), json);
        prop_assert_eq!(back.ruleset.name, "one-life");
        prop_assert_eq!((back.hero, back.pack), (s.hero, s.pack));
    }
}

const RELICS: [(Goal, Kind); 4] = [
    (Goal::Bell, Kind::BELL_OF_OPENING),
    (Goal::Candelabrum, Kind::CANDELABRUM_OF_INVOCATION),
    (Goal::Book, Kind::SPE_BOOK_OF_THE_DEAD),
    (Goal::Amulet, Kind::AMULET_OF_YENDOR),
];

/// A dungeon of which one level of Gehennom is known, made in some way. Its row 10 is rock.
fn dungeon(dl: u8, made: u8) -> Arc<Dungeon> {
    let mut s = State {
        dungeon: Arc::new(Dungeon::new("r".into())),
        ..State::default()
    };
    let hero = format!(r#"{{"x":1,"y":1,"dn":1,"dl":{dl},"dep":{}}}"#, 25 + dl);
    let (rock, below) = (10 * COLS, 11 * COLS);
    let land = format!("[0,19,{rock}],[{rock},0,{COLS}],[{below},19,{}]", CELLS - below);
    s.take(view(
        made.into(),
        &format!(r#""whole":1,"hero":{hero},"land":[{land}]"#),
    ));
    s.dungeon
}

/// A line that reached the first `goals` relics and holds those of `held`, on one of 12 levels made in one of 3 ways. A drained
/// one lost its levels there.
fn state((goals, held, dl, made, hp, drained): (usize, [bool; 4], u8, u8, i32, bool)) -> State {
    let mut s = State::default();
    (s.hero.turn, s.hero.hp, s.hero.hp_max) = (i64::from(dl) * 100, hp, 100);
    s.hero.place = Place::new(Branch::Gehennom, dl);
    for ((goal, kind), held) in RELICS.into_iter().zip(held).take(goals) {
        s.reached.insert(goal);
        if held {
            s.pack.items.push(item(kind, 1, Bless::Blessed));
        }
    }
    s.dungeon = dungeon(dl, made);
    s.hero.xl = 14;
    s.course = Course::begun(&s, Duration::ZERO, 0);
    if drained {
        s.hero.xl = 1;
    }
    s
}

fn race(ruleset: &'static Ruleset) -> Race {
    let image = Image {
        snapshot: String::new(),
        start: Vec::new(),
        app: Vec::new(),
        after_fork: Vec::new(),
        save: Vec::new(),
        stop: Vec::new(),
        feed: String::new(),
        port: 0,
    };
    Race::new(image, Character::default(), ruleset, ruleset.conducts)
}

fn game(s: State, seat: u16, end: u8) -> Line<State> {
    let end = [
        None,
        Some(End::Died("dead".into())),
        Some(End::Restore("robbed".into())),
        Some(End::Won("won".into())),
    ][usize::from(end % 4)]
    .clone();
    Line {
        seat: Seat(seat),
        seated: true,
        origin: Origin::Fresh { after: None },
        stage: if end.is_some() { Stage::Ended } else { Stage::Playing },
        over: false,
        successor: None,
        born: Duration::ZERO,
        ended: None,
        end,
        progress: s.progress(),
        state: Arc::new(s),
    }
}

/// The relics a line had and has to have back: all it ever took.
fn due(s: &State) -> Relics {
    let had = |g| s.reached.contains(&g);
    Relics {
        bell: had(Goal::Bell),
        candelabrum: had(Goal::Candelabrum),
        book: had(Goal::Book),
        amulet: had(Goal::Amulet),
    }
}

fn stood() -> impl Strategy<Value = State> {
    let drained = prop::bool::weighted(0.2);
    // One that has lost its potions gives up a relic for a point from before.
    let whole = |of| {
        let mut s = state(of);
        s.pack.items.push(item(Kind::POT_FULL_HEALING, 12, Bless::Blessed));
        s
    };
    (0usize..=4, any::<[bool; 4]>(), 1u8..=12, 0u8..3, 1i32..=100, drained).prop_map(whole)
}

/// A hero at a fountain steps aside to write. A trap that has gone off hides under what lies on it, and the game asks before a step onto
/// that, which the keys answer with no: nothing would be written.
#[test]
fn a_hero_steps_aside_to_write_where_nothing_lies() {
    let at = Square::new(30, 10);
    let mut s = State::default();
    let land: Vec<_> = at.around().map(|(_, q)| format!("[{},19]", q.cell())).collect();
    let hero = r#"{"x":30,"y":10,"dn":0,"dl":2,"dep":2}"#;
    let land = format!("{},[{},37]", land.join(","), at.cell());
    s.take(view(5, &format!(r#""whole":1,"hero":{hero},"land":[{land}]"#)));
    let west = s.scrawl(3).expect("floor to write on");
    assert!(west.starts_with(r"h\eE"), "{west}");
    let lies = |at| Thing {
        glyph: '%',
        label: "orc corpse".to_owned(),
        at,
        steps: Some(1),
    };
    s.view.items = vec![lies(Square::new(29, 10))];
    let south = s.scrawl(3).expect("floor to write on");
    assert!(south.starts_with(r"j\eE") && south.ends_with(r"k\e"), "{south}");
    // Where something lies all around, that is no reason not to try.
    s.view.items = at.around().map(|(_, q)| lies(q)).collect();
    assert_eq!(s.scrawl(3), Some(west));
    // Wings bring her down to it, and a ring of levitation does not, whatever her body is.
    s.hero.form = Some(Form::Jabberwock);
    for (aloft, writes) in [(Conditions::FLYING, true), (Conditions::LEVITATING, false)] {
        s.hero.conditions = aloft;
        assert_eq!(s.scrawl(3).is_some(), writes);
    }
    // One that is held or in lava has its other dice by a blow.
    s.hero.form = None;
    for bound in [Conditions::HELD, Conditions::IN_LAVA] {
        (s.hero.conditions, s.ruleset) = (bound, &ANY);
        assert!(s.scrawl(3).is_some() && !s.fidgets());
        s.ruleset = &NO_WISHSCUM;
        assert!(s.scrawl(3).is_none() && s.fidgets());
    }
    // Nor does the game let one write that carries too much, or strike, and at the last it takes no step.
    s.hero.conditions = Conditions(0);
    s.hero.form = Some(Form::Tengu);
    for (load, writes, walks) in [
        (Load::Strained, true, true),
        (Load::Overtaxed, false, true),
        (Load::Overloaded, false, false),
    ] {
        s.hero.load = load;
        assert_eq!(
            (s.scrawl(3).is_some(), !s.steps().is_empty()),
            (writes, walks),
            "{load:?}"
        );
    }
    assert_ne!(s.fidget(4), s.fidget(5), "it searches");
    // What tells the copies of a life that begins again apart fits into a request.
    (s.hero.load, s.hero.turn) = (Load::Free, 100);
    s.course.dice = 63;
    let long = s.scrawl(13 * 63 + 40).expect("it can write");
    assert!(long.len() < 256, "{} keys", long.len());
}

/// Monsters curse what a hero holds untold. The game tells of it as the hero begins to write, and from then on copies write nothing over a pile.
#[test]
fn a_hero_learns_that_its_hands_are_stuck_as_it_begins_to_write() {
    let mut s = State::default();
    let hero = r#"{"x":30,"y":10,"dn":0,"dl":2,"dep":2}"#;
    let land = format!("[{},{FLOOR}]", Square::new(30, 10).cell());
    s.take(view(5, &format!(r#""whole":1,"hero":{hero},"land":[{land}]"#)));
    for (kind, worn) in [(Kind::KATANA, Worn::WIELDED), (Kind::SHIELD_OF_REFLECTION, Worn(8))] {
        s.pack.items.push(Item {
            worn,
            ..item(kind, 1, Bless::Uncursed)
        });
    }
    assert!(s.writes_here());
    s.take(says(6, "You have no free hand to write with!"));
    assert!(!s.writes_here());
}

/// The eighth charge bursts a wand. A hero whose wand of polymorph had seven made scrolls of charging for it on every level, and burst it in thousands
/// of copies.
#[test]
fn no_paper_goes_into_charges_that_no_wand_can_take() {
    let wand = |id: u32, kind: Kind, spe: i16| Item {
        id,
        letter: Some((b'a' + id as u8) as char),
        spe,
        ..item(kind, 1, Bless::Uncursed)
    };
    let mut s = State::default();
    s.reached.insert(Goal::Wand);
    s.pack.items = vec![wand(1, Kind::WAN_POLYMORPH, 3)];
    s.found.refills.insert(1, 6);
    assert_eq!(s.chargeable(), Some('b'));
    s.found.refills.insert(1, 7);
    assert_eq!(s.chargeable(), None);
    // A second one that was charged less often takes it, and so does an empty one that digs.
    s.pack.items.push(wand(2, Kind::WAN_POLYMORPH, 0));
    assert_eq!(s.chargeable(), Some('c'));
    s.pack.items[1] = wand(2, Kind::WAN_DIGGING, 0);
    assert_eq!(s.chargeable(), Some('c'));
    s.pack.items[1].spe = 4;
    assert_eq!(s.chargeable(), None);
}

/// Of three wands of polymorph one was filled again and again and another was counted, so that the full one burst in its copies and the third stayed
/// empty.
#[test]
fn a_charge_counts_for_the_wand_that_was_named() {
    let wand = |id: u32| Item {
        id,
        letter: Some((b'a' + id as u8) as char),
        ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
    };
    let mut s = State::default();
    s.pack.items = vec![wand(1), wand(2), wand(3)];
    s.found.refills.insert(1, 5);
    for turn in 5..12 {
        s.view.prompt = Some("What do you want to charge? [bcd or ?*]".to_owned());
        s.does(&Request::keys("c").json());
        s.take(says(turn, "Your wand of polymorph glows blue for a moment."));
    }
    let counted = |s: &State| s.found.refills.iter().map(|(id, n)| (*id, *n)).collect::<Vec<_>>();
    assert_eq!(counted(&s), [(1, 5), (2, 7)]);
    let held: Vec<i16> = s.pack.items.iter().map(|i| i.spe).collect();
    assert_eq!(held, [0, 4, 0]);
    // The next goes to the third, which was never charged, and no wish for another wand is due till all are worn.
    assert_eq!(s.takes_charge(Kind::WAN_POLYMORPH, i16::MAX), Some('d'));
    assert!(!s.worn_wand());
    // One with charges to lose waits for the empty one.
    s.pack.items[2].spe = 3;
    assert_eq!(s.takes_charge(Kind::WAN_POLYMORPH, i16::MAX), Some('b'));
    s.found.refills.insert(3, 7);
    assert!(s.worn_wand());
    s.found.refills.insert(1, 7);
    assert_eq!(s.takes_charge(Kind::WAN_POLYMORPH, i16::MAX), None);
}

/// A line that begins again from a save knew nothing of what the one before it had seen of that very level, and looked for the same stairs again.
#[test]
fn a_line_knows_what_another_saw_of_its_level() {
    let hero = r#"{"x":30,"y":10,"dn":1,"dl":8,"dep":36}"#;
    let mut saved = State::default();
    let here = Square::new(30, 10).cell();
    saved.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[[{here},{FLOOR}]]"#),
    ));
    let mut other = saved.clone();
    let there = Square::new(40, 10).cell();
    other.take(view(6, &format!(r#""land":[[{there},{FLOOR}]]"#)));
    let sees = |s: &State| {
        s.level()
            .is_some_and(|l| l.terrain(Square::new(40, 10)) == Terrain::Floor)
    };
    assert!(sees(&other) && !sees(&saved));
    let told = Arc::make_mut(&mut saved.dungeon).recall(&other.dungeon);
    assert!(sees(&saved) && told.is_empty());
    // A win tells of the levels whose stairs one line knew only from another, each once.
    let (place, up) = (other.hero.place, Square::new(50, 10));
    Arc::make_mut(&mut other.dungeon).stands(place, up, true);
    let mut tells = || Arc::make_mut(&mut saved.dungeon).recall(&other.dungeon);
    assert_eq!((tells(), tells()), (vec![place], Vec::new()));
    assert_eq!(saved.level().and_then(|l| l.up()), Some(up));
}

/// The stairs that the ritual opens are there for no line that begins before it.
#[test]
fn the_stairs_of_the_ritual_are_told_to_no_line_before_it() {
    let hero = r#"{"x":30,"y":10,"dn":1,"dl":25,"dep":50}"#;
    let (here, up) = (Square::new(30, 10), Square::new(40, 10));
    let mut saved = State::default();
    saved.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[[{},{FLOOR}]]"#, here.cell()),
    ));
    let place = saved.hero.place;
    Arc::make_mut(&mut saved.dungeon).deepest(place);
    let mut other = saved.clone();
    let spot = other.spot();
    let dungeon = Arc::make_mut(&mut other.dungeon);
    dungeon.stands(place, up, true);
    dungeon.opens(spot);
    let knows = |s: &State, at| s.level().is_some_and(|l| l.stairs.iter().any(|w| w.at == at));
    assert!(knows(&other, here) && knows(&other, up));
    let mut next = saved.clone();
    Arc::make_mut(&mut next.dungeon).recall(&other.dungeon);
    assert!(knows(&next, up) && !knows(&next, here));
    // Who tried the square before the ritual takes them from nobody after it.
    Arc::make_mut(&mut saved.dungeon).no_stairs(place, here);
    Arc::make_mut(&mut other.dungeon).recall(&saved.dungeon);
    assert!(knows(&other, here));
}

/// A Knight with the Amulet went to and fro through a maze whose eight parts he had seen, but for the column at its end, where the stairs up were.
#[test]
fn the_columns_that_nobody_saw_are_looked_at_first() {
    // The symbol of a wall.
    const WALL: u8 = 1;
    let looks = |blank: &dyn Fn(u8, u8) -> bool| {
        let cells = (0..CELLS).map(Square::of_cell);
        let seen = cells.filter(|q| (3..=74).contains(&q.x) && (2..=18).contains(&q.y) && !blank(q.x, q.y));
        let land = seen.map(|q| {
            let is = if q.x == 74 || q.y == 2 || q.y == 18 {
                WALL
            } else {
                FLOOR
            };
            format!("[{},{is},1]", q.cell())
        });
        let land: Vec<String> = land.collect();
        let mut s = State::default();
        let hero = r#"{"x":30,"y":10,"dn":1,"dl":8,"dep":36}"#;
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
        ));
        let level = s.level().expect("the level");
        past::slits(level).iter().map(|q| (q.x, q.y)).collect::<Vec<_>>()
    };
    assert!(looks(&|_, _| false).is_empty());
    assert_eq!(looks(&|x, _| x == 3), [(3, 5), (3, 15)]);
    // Those at an end go before wider ones in the middle, and one column in the middle is a wall.
    let some = |x: u8, y: u8| x == 3 && y > 9 || (40..46).contains(&x) && y < 11 || x == 60;
    assert_eq!(looks(&some), [(3, 15), (45, 5)]);
    // A cavern has no such wall, and its stairs may be in column 78.
    assert_eq!(looks(&|x, _| x > 72), [(73, 5), (73, 15)]);
    // Of a wide one its near side is looked at, as far as the sight goes.
    assert_eq!(looks(&|x, _| x < 15), [(8, 5), (8, 15)]);
}

/// The ground under a thing is told as floor. Copies had passed the stairs up of a Healer's maze, under what lay there, and with all of it known he went
/// round its middle for 190 s.
#[test]
fn what_only_copies_saw_is_looked_at_once_all_is_known() {
    // The symbol of a wall.
    const WALL: u8 = 1;
    let sees = |turn: i64, from: u8| {
        let cells = (0..CELLS).map(Square::of_cell);
        let seen = cells.filter(|q| (from..=74).contains(&q.x) && (2..=18).contains(&q.y));
        let land = seen.map(|q| {
            let edge = q.x == 2 || q.x == 74 || q.y == 2 || q.y == 18;
            format!("[{},{},1]", q.cell(), if edge { WALL } else { FLOOR })
        });
        let land: Vec<String> = land.collect();
        let hero = r#"{"x":30,"y":10,"dn":1,"dl":8,"dep":36}"#;
        view(turn, &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")))
    };
    let mut hero = State::default();
    hero.take(sees(5, 9));
    let mut copy = hero.clone();
    copy.take(sees(6, 2));
    let looks = |s: &State| {
        let all = past::unseen(s.level().expect("the level"), &[]);
        all.iter().map(|q| (q.x, q.y)).collect::<Vec<_>>()
    };
    let near = vec![(8, 5), (8, 15)];
    assert_eq!(looks(&hero), near);
    assert_eq!(looks(&copy).len(), 8, "it has seen all of it itself");
    Arc::make_mut(&mut hero.dungeon).recall(&copy.dungeon);
    let level = hero.level().expect("the level");
    assert_eq!(level.terrain(Square::new(5, 10)), Terrain::Floor);
    assert_eq!(looks(&hero), near);
}

/// Stairs that somebody stood on and found to be none come back by no line that still took them for some.
#[test]
fn stairs_that_are_none_are_told_of_no_more() {
    let hero = r#"{"x":30,"y":10,"dn":1,"dl":8,"dep":36}"#;
    let at = Square::new(40, 10);
    let mut saved = State::default();
    let here = Square::new(30, 10).cell();
    saved.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[[{here},{FLOOR}]]"#),
    ));
    let mut other = saved.clone();
    other.take(view(6, &format!(r#""ways":[{{"i":{},"up":1}}]"#, at.cell())));
    let knows = |s: &State| s.level().is_some_and(|l| l.stairs.iter().any(|w| w.at == at));
    assert!(knows(&other) && !knows(&saved));
    let mut stood = other.clone();
    Arc::make_mut(&mut stood.dungeon).no_stairs(Place::new(Branch::Gehennom, 8), at);
    assert!(!knows(&stood));
    for lines in [vec![&other], vec![&other, &stood], vec![&stood, &other]] {
        let mut next = saved.clone();
        for line in &lines {
            Arc::make_mut(&mut next.dungeon).recall(&line.dungeon);
        }
        assert_eq!(knows(&next), lines.len() == 1);
    }
}

/// The street of Minetown was a shop to a fifth of the heroes, and a whole level round a keeper who had come out after one: they took
/// nothing there and dug no hole.
#[test]
fn a_shop_ends_at_its_doorway_and_is_none_round_a_keeper_outside() {
    let place = Place::new(Branch::Doom, 2);
    let (inside, outside) = (Square::new(12, 5), Square::new(20, 5));
    // The shop's five squares by three with a wall round it, a doorway in the wall to the east, and the street beyond.
    let drawn = |x: u8, y: u8| match (x, y) {
        (8..=12, 4..=6) | (13, 5) | (14..=50, 2..=9) => 19,
        (7 | 13, 3..=7) => 1,
        (8..=12, 3 | 7) => 2,
        _ => 0,
    };
    let cells = (0..CELLS).map(Square::of_cell);
    let land: Vec<String> = cells.map(|q| format!("[{},{}]", q.cell(), drawn(q.x, q.y))).collect();
    let mut s = State::default();
    let hero = r#"{"x":20,"y":6,"dn":0,"dl":2,"dep":2}"#;
    s.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
    ));
    let shops = |s: &State| [inside, outside].map(|q| s.level().expect("a level").shop(q));
    Arc::make_mut(&mut s.dungeon).keeps(place, outside);
    assert_eq!(shops(&s), [false, false]);
    Arc::make_mut(&mut s.dungeon).keeps(place, inside);
    assert_eq!(shops(&s), [true, false]);
}

/// Copies told a Wizard of three fountains and not of the doors they had broken open on the way. He walked to each once, and gave it up
/// for good, also the one he stood three steps from.
#[test]
fn a_fountain_no_walk_came_to_is_gone_to_by_a_way_that_is_known() {
    let (at, fountain) = (Square::new(30, 10), Square::new(40, 10));
    let mut s = State::default();
    let floor = |xs: Range<u8>| {
        let cells: Vec<_> = xs.map(|x| Square::new(x, 10).cell().to_string()).collect();
        format!("[{},19]", cells.join(",19],["))
    };
    let land = |xs| format!(r#""land":[{},[{},37]]"#, floor(xs), fountain.cell());
    let hero = r#""whole":1,"hero":{"x":30,"y":10,"dn":0,"dl":2,"dep":2}"#;
    s.take(view(5, &format!("{hero},{}", land(30..33))));
    s.hero.at = at;
    assert_eq!(s.buy(), Some(Buy::At(fountain)));
    let at = Spot {
        place: s.hero.place,
        at: fountain,
    };
    s.wishes.tries.push(Tries {
        at,
        count: 0,
        walks: 1,
        turn: 5,
    });
    assert_ne!(s.buy(), Some(Buy::At(fountain)));
    s.take(view(6, &land(30..40)));
    assert_eq!(s.buy(), Some(Buy::At(fountain)));
}

/// A jump that landed short made a Valkyrie take Gehennom's seventh level for the last but one, and in the Sanctum she looked for the
/// way down to it for 90 s.
#[test]
fn the_vibrating_square_lies_deep() {
    for (level, last) in [(18, None), (19, Some(19)), (23, Some(23))] {
        let mut dungeon = Dungeon::new("r".into());
        dungeon.deepest(Place::new(Branch::Gehennom, level));
        assert_eq!(dungeon.vibrating().map(|p| p.level), last);
    }
}

/// A hole lay right behind the only door on, and a Healer looked for stairs down for 300 s on Dlvl 1.
#[test]
fn a_hole_is_a_way_down() {
    /// As the view draws it.
    const HOLE: u16 = 49 + 12;
    let mut s = State::default();
    let cell = |x| Square::new(x, 10).cell();
    let land = format!("[{},{FLOOR}],[{},{HOLE}]", cell(31), cell(32));
    let hero = r#"{"x":30,"y":10,"dn":0,"dl":1,"dep":1}"#;
    s.take(view(5, &format!(r#""whole":1,"hero":{hero},"land":[{land}]"#)));
    assert_eq!(s.stairs_down(), Some(Square::new(32, 10)));
}

/// A potion broke on a hero as it wrote in the dust, and the question what to call it took the next line: its potions of gain level
/// were "potions called E-n ::::" from then on, and five games of a race got stuck.
#[test]
fn no_question_takes_a_line_of_the_dust_for_its_answer() {
    let mut s = State::default();
    let dry = Square::new(20, 10).cell();
    let hero = r#""whole":1,"hero":{"x":20,"y":5,"dn":0,"dl":3}"#;
    s.take(view(5, &format!(r#"{hero},"land":[[0,19,{CELLS}],[{dry},37]]"#)));
    // On bare floor, and on a fountain, from which it steps off to write.
    for (y, steps) in [(5, 0), (10, 2)] {
        s.hero.at = Square::new(20, y);
        let lines = s.scrawl(nethack::dice::MOST - 12).expect("it can write");
        assert_eq!(lines.matches(r"\e").count(), 3 + steps);
        assert_eq!(lines.matches(r"\r").count(), lines.matches(r"\r\e").count());
        // Four sits on a throne come after them.
        let keys = lines.replace(r"\e", "!").replace(r"\r", "!").len();
        assert!(lines.ends_with(r"\e") && keys + 4 * "#sit!".len() <= 256, "{keys} keys");
    }
}

/// After the ritual a turn is dear, and copies went round and round among fifty dice: of three lines each has its own.
#[test]
fn a_thousand_copies_write_apart_in_three_lines() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let hero = r#""whole":1,"hero":{"x":20,"y":5,"dn":0,"dl":3}"#;
    s.take(view(5, &format!(r#"{hero},"land":[[0,19,{CELLS}]]"#)));
    s.hero.deeds.insert(Deed::Invoked);
    let written: std::collections::HashSet<_> = (1..=1000).map(|n| s.scrawl(n).expect("it can write")).collect();
    assert_eq!(written.len(), 1000);
    for lines in written {
        let letters = lines.split(r"\r").map(|l| l.matches(':').count());
        assert!(lines.matches('E').count() <= 3 && letters.max() <= Some(10), "{lines}");
    }
}

/// The bag's menu cuts a long name at the screen's edge, and nothing with one came out: games ended with their potions of gain
/// level in the bag.
#[test]
fn a_name_too_long_for_the_menu_is_found_there() {
    let name = |n: usize| format!("5 potions called E-n {}", ":".repeat(n));
    let view = View {
        text: format!(
            "screen (menu)\n Potions\n a - {}\n b - 2 potions of sleeping\n (end)",
            name(53)
        ),
        ..View::default()
    };
    assert_eq!(view.listed(&name(58)), Some('a'));
    assert_eq!(view.listed("2 potions of sleeping"), Some('b'));
    assert_eq!(view.listed("2 potions of sleeping draught"), None);
}

/// Things that look alike are alike in one game, and what looks like nothing the hero knows it does not know. A wished thing may
/// join a stack of what it did not know: a line wished for gain level again and again, for 128 turns, and took none for granted.
#[test]
fn a_look_is_known_by_the_wish_that_brought_it() {
    let gain = Kind::POT_GAIN_LEVEL;
    let mut s = State::default();
    let mut found = |wish: &str, id: u32, count: u32, look: &str| {
        s.view.prompt = (!wish.is_empty()).then(|| "For what do you wish, assistant?".to_owned());
        s.does(&Request::keys(wish).json());
        // One number stands for all that look alike.
        let is = |k: &Kind| k.class() == Class::Potion && k.info().look == look;
        let look = (0..480)
            .map(Kind)
            .find(is)
            .map_or("null".to_owned(), |k| k.0.to_string());
        let gone: Vec<u32> = s.pack.items.iter().map(|i| i.id).filter(|i| *i != id).collect();
        s.take(view(
            9,
            &format!(
                r#""less":{gone:?},"inv":[{{"n":{id},"let":"a","name":"a potion","cls":"!","look":{look},"quan":{count}}}]"#
            ),
        ));
        s.pack.items[0].clone()
    };
    assert!(found("", 1, 5, "smoky").kind.is_unknown());
    let ten = found(r"5 cursed potions of gain level\r", 1, 10, "smoky");
    assert!(ten.is(gain, Bless::Cursed));
    assert_eq!(found("", 2, 1, "smoky").kind, gain);
    assert!(found("", 3, 1, "milky").kind.is_unknown());
    // Out of a pool it has no look till it is seen again.
    assert_eq!(found("", 3, 1, "").kind, Kind::POT_WATER);
}

/// A scroll in the pack, by its look and by its kind where the game tells that.
fn labeled(id: u32, letter: char, look: &str, kind: Option<Kind>) -> String {
    let is = |k: &Kind| k.class() == Class::Scroll && k.info().look == look;
    let look = Kind::all().find(is).expect("a look").0;
    let kind = kind.map_or(String::new(), |k| format!(r#","kind":{}"#, k.0));
    format!(r#"{{"n":{id},"let":"{letter}","name":"a scroll","cls":"?","look":{look}{kind}}}"#)
}

/// In one game each kind looks one way. Nine of 245 heroes took two looks or more for one kind, and what the other was they never knew again.
#[test]
fn of_two_looks_for_one_kind_the_one_that_the_game_named_counts() {
    let (map, one, other) = (Kind::SCR_MAGIC_MAPPING, "HAPAX LEGOMENON", "XIXAXA XOXAXA XUXAXA");
    let known = |s: &State| s.pack.items.iter().map(|i| i.kind == map).collect::<Vec<_>>();
    // As a save of an older life has it: both are guesses, one of them on a thing in a bag.
    let old = || {
        let mut s = State::default();
        let looks = [one, other].map(|l| (format!("Scroll {l}"), map));
        Arc::make_mut(&mut s.dungeon).looks.extend(looks);
        s
    };
    let pack = |told: Option<Kind>| format!("{},{}", labeled(1, 'a', one, None), labeled(2, 'b', other, told));
    let mut s = old();
    s.take(view(5, &format!(r#""whole":1,"inv":[{}]"#, pack(None))));
    assert_eq!(known(&s), [false, false], "nobody knows which");
    assert!(s.dungeon.looks.is_empty());

    let named = Kind::all().find(|k| k.class() == Class::Scroll && k.info().look == other);
    let disc = format!("[[{},{}]]", named.expect("a look").0, map.0);
    let mut s = old();
    s.take(view(
        5,
        &format!(r#""whole":1,"disc":{disc},"inv":[{}]"#, pack(Some(map))),
    ));
    assert_eq!(known(&s), [false, true]);
    // No guess stands against it, its own or a copy's.
    s.pack.learn(|i| i.kind = map);
    s.learn_looks();
    assert_eq!(known(&s), [false, true]);
    let (mine, copy) = (s.dungeon.looks.clone(), old());
    Arc::make_mut(&mut s.dungeon).hear(&copy.dungeon);
    s.learn_looks();
    assert_eq!(s.dungeon.looks, mine);
}

/// A Caveman's scrolls of remove curse were cursed in his pack before he had the Book, and no save knew it. The game doesn't say what a curse hits.
#[test]
fn a_scroll_of_remove_curse_is_doubted_once_after_each_curse() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let scroll = |letter, bless| Item {
        letter: Some(letter),
        ..item(Kind::SCR_REMOVE_CURSE, 1, bless)
    };
    s.pack.items = vec![scroll('a', Bless::Uncursed), scroll('b', Bless::Cursed)];
    assert!(s.doubted().is_empty());
    s.take(says(5, "You feel a malignant aura surround you."));
    assert_eq!(s.doubted(), ['a']);
    s.found.read = s.hero.cursed_turn;
    assert!(s.doubted().is_empty());
    s.take(says(9, "You feel as if you need some help."));
    assert_eq!(s.doubted(), ['a']);
}

/// A Valkyrie took a ring of increase accuracy for one of polymorph. Her zaps with it on counted for its work, so that nothing found it out any more, and the
/// copies that had found it out told her the same look again.
#[test]
fn a_ring_that_is_none_of_polymorph_is_found_out_for_good() {
    let (poly, asks) = (Kind::RIN_POLYMORPH, "Become what kind of monster? [type the name]");
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.pack.items = vec![
        Item {
            worn: Worn::RIGHT_RING,
            look: "black onyx".to_owned(),
            ..item(poly, 1, Bless::Uncursed)
        },
        Item {
            letter: Some('z'),
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        },
    ];
    // Its step, what the game said and asked, and whether the question was answered: each leads to the next.
    let mut step = |keys: &str, said: &str, asked: bool, answered: bool| {
        s.does(&Request::keys(keys).json());
        s.view.messages = vec![said.to_owned()];
        s.view.prompt = asked.then(|| asks.to_owned());
        s.view.answered = answered
            .then(|| (asks.to_owned(), "x".to_owned()))
            .into_iter()
            .collect();
        s.molted()
    };
    assert!(!step("zz.", "", true, false));
    assert!(!step(r"Kop\r", "", true, true), "asked again");
    assert!(!step(r"xorn\r", "You turn into a xorn!", false, true), "by the zap");
    assert!(!step(
        "ms",
        "You are subjected to a freakish metamorphosis.",
        true,
        false
    ));
    assert!(!step(r"xorn\r", "You turn into a xorn!", false, true), "by the touch");
    assert!(!step("ms", "", true, false));
    assert!(step(r"xorn\r", "You turn into a xorn!", false, true), "by the ring");

    let look = s.pack.items[0].known_by();
    Arc::make_mut(&mut s.dungeon).looks.insert(look.clone(), poly);
    let copy = s.clone();
    Arc::make_mut(&mut s.dungeon).looks_not(look.clone(), poly);
    Arc::make_mut(&mut s.dungeon).hear(&copy.dungeon);
    s.learn_looks();
    assert!(!s.dungeon.looks.contains_key(&look));
    Arc::make_mut(&mut s.dungeon).looks_so(look.clone(), poly);
    assert_eq!(s.dungeon.looks.get(&look), Some(&poly), "the game itself says so");
}

/// Three cursed scrolls of teleportation fell beside a Caveman as he wished for them, and three other looks went for such then.
#[test]
fn what_looks_otherwise_is_not_the_wish_that_is_still_to_come() {
    let leap = Kind::SCR_TELEPORTATION;
    let mut s = State::default();
    Arc::make_mut(&mut s.dungeon)
        .looks
        .insert("Scroll ELBIB YLOH".to_owned(), leap);
    s.view.prompt = Some("For what do you wish, assistant?".to_owned());
    s.does(&Request::keys(r"3 cursed scrolls of teleportation\r").json());
    s.take(says(5, "Oops!  The scroll of teleportation drops to the floor!"));
    s.view.prompt = None;
    s.does(&Request::keys(",").json());
    s.take(view(6, &format!(r#""inv":[{}]"#, labeled(1, 'a', "THARR", None))));
    assert!(s.pack.items[0].kind.is_unknown());
    s.take(view(7, &format!(r#""inv":[{}]"#, labeled(2, 'b', "ELBIB YLOH", None))));
    assert!(s.pack.items[1].is(leap, Bless::Cursed), "that is it");
}

/// The ground under a thing is told as floor. Stairs that a hero's copies had found were forgotten as it saw what lay on them.
#[test]
fn stairs_that_a_thing_lies_on_are_not_forgotten() {
    let at = Square::new(63, 19);
    let down = |s: &State| s.level().and_then(|l| l.way(false)).map(|w| w.at);
    let mut s = State::default();
    let hero = r#"{"x":61,"y":17,"dn":1,"dl":11,"dep":38}"#;
    s.take(view(5, &format!(r#""whole":1,"hero":{hero}"#)));
    let place = s.hero.place;
    Arc::make_mut(&mut s.dungeon).stands(place, at, false);
    assert_eq!(down(&s), Some(at));
    let (cell, thing) = (at.cell(), Kind::GOLD_PIECE.0);
    s.take(view(
        6,
        &format!(r#""land":[[{cell},{FLOOR}]],"top":[[{cell},{thing}]]"#),
    ));
    assert_eq!(down(&s), Some(at));
    // With nothing on it any more it shows what it is.
    s.take(view(7, &format!(r#""land":[[{cell},{FLOOR}]],"top":[[{cell},0]]"#)));
    assert_eq!(down(&s), None);
}

/// Of two stairs up in Gehennom one leads into Vlad's Tower. A Valkyrie had both down for the level above, and went up neither.
#[test]
fn both_stairs_up_under_vlads_tower_are_tried_till_one_leads_there() {
    let (one, other) = (Square::new(13, 16), Square::new(52, 4));
    let from = |stands: Square, marked: &[Square]| {
        let mut s = State::default();
        let to = |at: &Square| if marked.contains(at) { r#","to":[1,8]"# } else { "" };
        let ways: Vec<_> = [one, other]
            .map(|at| format!(r#"{{"i":{},"up":1{}}}"#, at.cell(), to(&at)))
            .into();
        let land = format!(
            "[{},19],[{},19],[{},19]",
            one.cell(),
            other.cell(),
            Square::new(30, 10).cell()
        );
        let hero = format!(r#"{{"x":{},"y":{},"dn":1,"dl":9,"dep":36}}"#, stands.x, stands.y);
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{hero},"land":[{land}],"ways":[{}]"#, ways.join(",")),
        ));
        nethack::legs::vlad::ways_up(&s)
    };
    let ways = |marked: &[Square]| from(Square::new(30, 10), marked);
    assert_eq!(ways(&[]), [one, other]);
    assert_eq!(ways(&[one]), [other]);
    assert_eq!(ways(&[one, other]), [one, other]);
    // Where the game told that it can't go up from one of them, there is but one.
    let mut s = State::default();
    let floor = format!("[{},19],[{},19]", one.cell(), other.cell());
    let stairs = [one, other].map(|at| format!(r#"{{"i":{},"up":1,"to":[1,8]}}"#, at.cell()));
    let hero = r#"{"x":30,"y":10,"dn":1,"dl":9,"dep":36}"#;
    let seen = format!(
        r#""whole":1,"hero":{hero},"land":[{floor}],"ways":[{}]"#,
        stairs.join(",")
    );
    s.take(view(5, &seen));
    assert_eq!(nethack::legs::vlad::ways_up(&s), [one, other]);
    let place = s.hero.place;
    Arc::make_mut(&mut s.dungeon).no_stairs(place, one);
    assert!(nethack::legs::vlad::ways_up(&s).is_empty());
    // Back down by one of them, where no copy may look, a hero would take that one again and again.
    assert_eq!(from(one, &[one, other]), [other, one]);
}

/// A level has one way into Vlad's Tower, the last that the screen told of. A Barbarian with the Amulet had both stairs up down for it, and
/// stood below them for 220 minutes.
#[test]
fn the_other_stairs_under_vlads_tower_are_the_way_up() {
    const TOWER: &str = r#","to":[6,3]"#;
    let (own, vlads, mimic) = (Square::new(67, 13), Square::new(27, 3), Square::new(40, 5));
    let sees = |s: &mut State, turn, place: (u8, u8, u8), at: Square, stairs: &[(Square, u8, &str)]| {
        let ways: Vec<_> = stairs
            .iter()
            .map(|(at, up, to)| format!(r#"{{"i":{},"up":{up}{to}}}"#, at.cell()))
            .collect();
        let floor = stairs.iter().map(|(at, ..)| *at).chain([mimic]);
        let land: Vec<_> = floor.map(|at| format!("[{},19]", at.cell())).collect();
        let hero = format!(
            r#"{{"x":{},"y":{},"dn":{},"dl":{},"dep":{}}}"#,
            at.x, at.y, place.0, place.1, place.2
        );
        let (land, ways) = (land.join(","), ways.join(","));
        s.take(view(
            turn,
            &format!(r#""whole":1,"hero":{hero},"land":[{land}],"ways":[{ways}]"#),
        ));
    };
    let known = |s: &State| {
        let level = s.level().expect("a level");
        (level.ups(), level.way_into(Branch::Vlad))
    };
    let below = (1, 13, 39);
    let mut s = State::default();
    sees(&mut s, 5, below, vlads, &[(own, 1, TOWER), (vlads, 1, TOWER)]);
    assert_eq!(known(&s), (vec![own], Some(vlads)));
    assert_eq!(nethack::legs::vlad::ways_up(&s), [vlads]);
    // By a leap out of the tower she comes down beside the others.
    let down = Square::new(19, 10);
    sees(&mut s, 6, (6, 3, 38), down, &[(down, 0, r#","to":[1,13]"#)]);
    let told = [(own, 1, ""), (vlads, 1, TOWER)];
    sees(&mut s, 7, below, Square::new(66, 13), &told);
    assert_eq!(known(&s), (vec![own], Some(vlads)));
    // A mimic shows for a third, till somebody touches it.
    sees(&mut s, 8, below, vlads, &[told[0], told[1], (mimic, 1, "")]);
    assert!(known(&s).0.contains(&own) && known(&s).1 == Some(vlads));
    sees(&mut s, 9, below, vlads, &told);
    assert_eq!(known(&s), (vec![own], Some(vlads)));
}

/// A hero without armor that gains nothing for 20 s with four copies at once seldom does later. One with armor is left more time, and so is one
/// with fewer copies.
#[test]
fn a_hero_without_armor_that_gets_no_further_goes_back() {
    let ends = |sworn: &[Conduct], threads, secs| {
        let mut s = state((3, [true; 4], 7, 0, 100, false));
        s.reached.extend([Goal::Wish, Goal::Xl, Goal::Kit, Goal::Gear]);
        (s.threads, s.sworn) = (threads, Conducts::of(sworn));
        let rite = [
            (Kind::WAX_CANDLE, 7),
            (Kind::SCR_CHARGING, 1),
            (Kind::POT_FULL_HEALING, 30),
        ];
        s.pack.items.extend(rite.map(|(k, n)| item(k, n, Bless::Blessed)));
        s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 57, Bless::Cursed));
        s.course = Course::begun(&s, Duration::ZERO, 0);
        nethack::race::watch::ends(&s, &s, true, Duration::from_secs(secs))
            .is_some_and(|why| why.contains("no further"))
    };
    let bare = [Conduct::Nudist, Conduct::Weaponless];
    assert!(!ends(&bare, 4, 19) && ends(&bare, 4, 21));
    assert!(!ends(&bare, 2, 39) && ends(&bare, 2, 41));
    assert!(!ends(&[], 4, 250) && ends(&[], 4, 310));
}

/// A hero rises out of Gehennom by cursed potions of gain level, whose name doesn't tell the curse. A Caveman had 57 and forgot it: he climbed on
/// foot till his time was up.
#[test]
fn a_curse_that_is_known_stays_known() {
    let gain = Kind::POT_GAIN_LEVEL;
    let look = (0..480).map(Kind).find(|k| k.info().look == "dark").expect("a look").0;
    let potions = |n: u32, count: u32, look: &str| {
        let kind = gain.0;
        format!(r#"{{"n":{n},"let":"a","name":"potions of gain level","cls":"!","kind":{kind}{look},"quan":{count}}}"#)
    };
    let dark = format!(r#","look":{look}"#);
    let blessed = format!(r#"{dark},"bless":1"#);
    let held = || {
        let mut s = State::default();
        let cursed = format!(r#"{dark},"bless":-1"#);
        let pack = [potions(1, 56, &cursed), potions(2, 1, &blessed)].join(",");
        s.take(view(5, &format!(r#""whole":1,"inv":[{pack}]"#)));
        s
    };
    let rise = |s: &State| s.pack.count_of(gain, Bless::Cursed);
    // The view tells no look for a moment.
    let mut s = held();
    s.take(view(
        6,
        &format!(r#""inv":[{},{}]"#, potions(1, 56, ""), potions(2, 1, r#","bless":1"#)),
    ));
    assert_eq!((rise(&s), s.pack.count(gain)), (56, 57));
    // The blessed one is counted to the others, as one of those was taken out.
    let mut s = held();
    s.take(view(6, &format!(r#""less":[2],"inv":[{}]"#, potions(1, 57, &dark))));
    assert_eq!(rise(&s), 57);
    // They are gone, and come back under another number.
    let mut s = held();
    s.take(view(6, r#""less":[1]"#));
    s.take(view(7, &format!(r#""inv":[{}]"#, potions(3, 56, &dark))));
    assert_eq!(rise(&s), 56);
    // One that doesn't fish for wishes makes them out of water, and those aren't cursed.
    let mut own = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    own.take(view(7, &format!(r#""whole":1,"inv":[{}]"#, potions(3, 56, &dark))));
    assert_eq!((rise(&own), own.pack.count(gain)), (0, 56));
    // A few that are found are like any others.
    s.take(view(8, &format!(r#""inv":[{}]"#, potions(4, 3, &dark))));
    assert_eq!(rise(&s), 56);
}

/// The Amulet grants its wish as the hero takes it, and what lay with it comes in the same step.
#[test]
fn of_two_amulets_the_one_named_first_is_the_wish() {
    let mut s = State::default();
    s.view.prompt = Some("For what do you wish, assistant?".to_owned());
    s.does(&Request::keys(r"blessed amulet of magical breathing\r").json());
    let looks = |look: &str| {
        (0..480)
            .map(Kind)
            .find(|k| k.class() == Class::Amulet && k.info().look == look)
    };
    let thing = |n: u32, letter: char, look: &str| {
        let look = looks(look).expect("a look").0;
        format!(r#"{{"n":{n},"let":"{letter}","name":"an amulet","cls":"\"","look":{look}}}"#)
    };
    let (found, wished) = (thing(2, 'c', "triangular"), thing(3, 'd', "pyramidal"));
    let said = r#"[[9,"d - a pyramidal amulet."],[9,"c - a triangular amulet."]]"#;
    s.take(view(9, &format!(r#""said":{said},"inv":[{found},{wished}]"#)));
    let kinds: Vec<Kind> = s.pack.items.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [Kind::unknown(Class::Amulet), Kind::AMULET_OF_MAGICAL_BREATHING]);
}

/// A goblin with a wand of striking takes up to 24 HP across a room. A Tourist fished for wishes in its sight at 10, and died 21 times.
#[test]
fn one_shot_from_a_foe_in_sight_may_be_the_death_of_a_weak_hero() {
    let shot = |hp: i32, across: u8, down: u8| {
        let mut s = state((0, [false; 4], 1, 0, hp, false));
        s.ruleset = &ANY;
        s.hero.at = Square::new(20, 8);
        s.view.monsters.push(Monster {
            species: Species::named("goblin"),
            name: "goblin".to_owned(),
            glyph: 'o',
            at: Square::new(20 + across, 8 + down),
            mood: Mood::Hostile,
            still: false,
        });
        s.may_be_shot()
    };
    assert!(shot(10, 6, 0) && shot(24, 6, 0));
    assert!(!shot(25, 6, 0));
    assert!(!shot(10, 9, 0), "too far off");
    // Row 10 is rock.
    assert!(shot(10, 1, 1) && !shot(10, 0, 4));
}

/// It is given up after 25 s with four copies at once. A healthy one needs longer with fewer, and is not to be thrown away.
#[test]
fn a_hero_has_longer_for_its_gear_where_fewer_copies_play_at_once() {
    let given_up = |threads: u32, secs: u64| {
        let mut s = State::default();
        s.hero.turn = 100;
        s.threads = threads;
        nethack::race::watch::ends(&s, &s, true, Duration::from_secs(secs)).is_some()
    };
    for (threads, limit) in [(16, 25), (4, 25), (3, 50), (2, 50), (1, 100)] {
        assert!(!given_up(threads, limit), "{threads} threads");
        assert!(given_up(threads, limit + 1), "{threads} threads");
    }
}

/// A fork takes the seat of a line that was given up, but not where it still stands at the moment the line had no way on from.
#[test]
fn a_fork_of_a_moment_with_no_way_on_is_no_heir() {
    let at = |turn: i64, end| {
        let mut s = state((4, [true; 4], 7, 0, 100, false));
        s.hero.turn = turn;
        game(s, 1, end)
    };
    let heir = |fork_at, end| {
        let mut fork = at(fork_at, 0);
        fork.seated = false;
        let run = Archive {
            now: Duration::from_secs(600),
            dice: 0,
            seats: 1,
            start: None,
            games: BTreeMap::from([(GameId(1), at(2729, end)), (GameId(2), fork)]),
            points: BTreeMap::new(),
        };
        race(&ANY).heir(&run, GameId(1))
    };
    let (died, given_up) = (1, 2);
    assert!(!heir(2729, given_up));
    assert!(heir(2740, given_up));
    assert!(heir(2729, died));
}

/// A seat was moved to a point that its own fork had kept. The fork was further on, with the race's first Amulet, and was ended.
#[test]
fn a_seat_waits_for_its_fork_ahead() {
    let stood = |goals| {
        let mut s = state((goals, [true; 4], 7, 0, 100, false));
        // What the ritual takes, or the point is of a hero past saving.
        let rite = [(Kind::WAX_CANDLE, 7), (Kind::SCR_CHARGING, 1)];
        s.pack.items.extend(rite.map(|(k, n)| item(k, n, Bless::Blessed)));
        s
    };
    let (line, mut fork) = (game(stood(3), 1, 0), game(stood(4), 1, 0));
    fork.seated = false;
    let point = Point {
        game: GameId(2),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: fork.state.clone(),
    };
    let run = Archive {
        now: Duration::from_secs(600),
        dice: 0,
        seats: 1,
        start: None,
        games: BTreeMap::from([(GameId(1), line), (GameId(2), fork)]),
        points: BTreeMap::from([(PointId(1), point)]),
    };
    let race = race(&ANY);
    assert!(race.moves(&run).is_empty());
    let ends: [fn(&mut Line<State>); 2] = [|fork| fork.over = true, |fork| fork.stage = Stage::Ended];
    for end in ends {
        let mut run = run.clone();
        end(run.games.get_mut(&GameId(2)).expect("the fork"));
        assert_eq!(race.moves(&run).len(), 1);
    }
}

/// A Barbarian who dug down for thrones came upon the Quest's portal, and went on through the Quest with half his gear.
#[test]
fn a_hero_who_comes_into_the_quest_too_soon_leaves_it() {
    let mut s = state((0, [false; 4], 1, 0, 100, false));
    s.hero.place = Place::new(Branch::Quest, 1);
    assert_eq!(nethack::call::next(&s, None), Decision::Play(Move::Leave));
    s.reached.insert(Goal::Gear);
    assert_ne!(nethack::call::next(&s, None), Decision::Play(Move::Leave));
}

/// A line that got no further went on from a save beside a jabberwock: 362 lines died there one after another, and each began the wait anew.
/// And a line with the Candelabrum went back to a save from before it.
#[test]
fn a_trip_that_dies_where_it_began_ends() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    (s.hero.hp, s.hero.hp_max, s.hero.xl) = (50, 50, 8);
    s.hero.place = Place::new(Branch::Doom, 8);
    s.course = Course::begun(&s, Duration::ZERO, 0);
    let point = Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let mut run = Archive {
        now: Duration::from_secs(1),
        dice: 0,
        seats: 1,
        start: Some(PointId(1)),
        games: BTreeMap::from([(GameId(1), game(s, 1, 0))]),
        points: BTreeMap::from([(PointId(1), point)]),
    };
    let race = race(&NO_WISHSCUM);
    assert!(race.moves(&run).is_empty());
    run.now = Duration::from_secs(600);
    let trip = race.moves(&run).remove(0).restore.state;
    assert_eq!(trip.found.trip.nth, 1);
    let mut dead = 0;
    loop {
        dead += 1;
        run.now += Duration::from_secs(1);
        let mut line = game(trip.clone(), 1, 1);
        line.born = run.now;
        run.games.insert(GameId(dead + 1), line);
        let next = race.restore(&run, GameId(dead + 1)).expect("a save");
        if next.state.found.trip.nth == 2 {
            break;
        }
        assert!(dead < 60, "they die on");
    }
    assert!(dead > 5, "a few deaths are no reason");

    // Nor does one on its way from the Castle's wand to the Bell go on another.
    let line = run.games.get_mut(&GameId(1)).expect("the line");
    let before = line.state.clone();
    Arc::make_mut(&mut line.state).reached.insert(Goal::Wand);
    assert!(race.moves(&run).is_empty());
    let line = run.games.get_mut(&GameId(1)).expect("the line");
    line.state = before;
    let line = run.games.get_mut(&GameId(1)).expect("the line");
    let relic = item(RELICS[1].1, 1, Bless::Blessed);
    Arc::make_mut(&mut line.state).pack.items.push(relic);
    assert!(race.moves(&run).is_empty());
}

/// On a machine that made half as many copies a second, heroes went back to an early save after half as many tries.
#[test]
fn a_trip_begins_after_so_many_copies_and_not_by_the_clock() {
    let moves = |secs, tries: u64| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl) = (50, 50, 8);
        s.hero.place = Place::new(Branch::Doom, 8);
        // What an older run made says nothing of this one.
        s.course.tries = 40_000;
        s.course = Course::begun(&s, Duration::ZERO, 0);
        let point = Point {
            game: GameId(1),
            key: String::new(),
            data: Default::default(),
            stage: Kept::Ready,
            at: Duration::ZERO,
            state: Arc::new(s.clone()),
        };
        s.course.tries += tries;
        let run = Archive {
            now: Duration::from_secs(secs),
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games: BTreeMap::from([(GameId(1), game(s, 1, 0))]),
            points: BTreeMap::from([(PointId(1), point)]),
        };
        let mut moves = race(&NO_WISHSCUM).moves(&run);
        let went = moves.pop().map(|m| m.restore.state.course);
        went.map(|c| (c.tries, c.begun_tries))
    };
    let on = |tries: u64| Some((40_000 + tries, 40_000 + tries));
    assert_eq!((moves(60, 8_000), moves(300, 8_000)), (None, None));
    assert_eq!((moves(60, 10_000), moves(300, 10_000)), (on(10_000), on(10_000)));
    // One that plays on without copies is not left to stand for good.
    assert_eq!(moves(600, 0), on(0));
}

/// Its first level lies one above that which leads there, and leads nowhere.
#[test]
fn sokoban_is_no_step_on_the_way_out() {
    let rank = |branch, level| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(branch, level);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        (s.depth(), s.rank())
    };
    let ((depth, first), (_, next)) = (rank(Branch::Sokoban, 4), rank(Branch::Sokoban, 3));
    let (_, below) = rank(Branch::Doom, u8::try_from(depth).expect("a level") + 1);
    assert!(below > first && first > next);
}

/// A Caveman whose god was angry on Dlvl 7 began again on Dlvl 29, as every save out of Gehennom counted as unfit.
#[test]
fn a_save_out_of_gehennom_is_fit_whatever_its_god_thinks() {
    let fit = |branch, amulet, change: fn(&mut State)| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(branch, 7);
        (s.hero.hp, s.hero.hp_max) = (60, 60);
        if amulet {
            s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        }
        change(&mut s);
        s.fit()
    };
    let ills: [fn(&mut State); 3] = [
        |s| s.hero.favor.angry = true,
        |s| s.hero.hunger = Hunger::Weak,
        |s| s.hero.hp = 9,
    ];
    for ill in ills {
        assert!(fit(Branch::Doom, true, ill));
        assert!(!fit(Branch::Gehennom, true, ill), "in Gehennom");
        assert!(!fit(Branch::Doom, false, ill), "without the Amulet");
    }
    assert!(!fit(Branch::Doom, true, |s| s.hero.conditions = Conditions::DEADLY));
}

/// An arch-lich of 118 HP with all its armor on became a cockatrice for one that stood by, and was itself again with 16 HP and that armor in its pack.
/// It holds what it is against that now. One that is all but beaten still comes out better so.
#[test]
fn a_whole_hero_is_worth_more_than_one_turned_to_stone() {
    let mut from = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let foe = Monster {
        species: Species::named("master lich"),
        name: "master lich".to_owned(),
        glyph: 'L',
        at: Square::new(21, 5),
        mood: Mood::Hostile,
        still: false,
    };
    from.hero.at = Square::new(20, 5);
    let piece = |id, kind, on| Item {
        id,
        worn: Worn(u32::from(on)),
        ..item(kind, 1, Bless::Uncursed)
    };
    let is = |body: Option<(Form, i32)>, own, on, near: bool| {
        let mut s = from.clone();
        (s.hero.form, s.hero.hp, s.hero.under) = match body {
            Some((form, hp)) => (Some(form), hp, Some((own, 100))),
            None => (None, own, None),
        };
        let light = [
            Kind::HELMET,
            Kind::IRON_SHOES,
            Kind::SHIELD_OF_REFLECTION,
            Kind::CLOAK_OF_PROTECTION,
        ];
        s.pack.items = (1..).zip(light).map(|(id, k)| piece(id, k, on)).collect();
        s.view.monsters.extend(near.then(|| foe.clone()));
        s
    };
    let stands = |s: State, stoned| past::stands(&s, &from, stoned);
    let after = stands(is(None, 16, false, false), (1, 1, 0));
    assert!(stands(is(Some((Form::Lich, 60)), 16, true, true), (0, 0, 0)) > after);
    assert!(stands(is(None, 5, true, true), (0, 0, 0)) < after);
    // It is over in a turn or two, whatever HP it has.
    let small = stands(is(Some((Form::Cockatrice, 25)), 16, false, false), (1, 1, 0));
    assert_eq!(small, after);
}

/// With the Amulet nobody but the Wizard, a lord of demons, a great lich or a minotaur is worth a cockatrice, and copies became one beside others.
#[test]
fn a_crowd_alone_is_worth_no_cockatrice_with_the_amulet() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let stands = |s: &mut State, dn, dl, dep| {
        let hero = format!(r#""whole":1,"hero":{{"x":20,"y":5,"dn":{dn},"dl":{dl},"dep":{dep}}}"#);
        s.take(view(5, &hero));
    };
    stands(&mut s, 1, 9, 35);
    let foe = |name: &str, glyph, x| Monster {
        species: Species::named(name),
        name: name.to_owned(),
        glyph,
        at: Square::new(x, 5),
        mood: Mood::Hostile,
        still: false,
    };
    let crowd = || vec![foe("vrock", '&', 19), foe("hezrou", '&', 21)];
    s.view.monsters = crowd();
    assert!(past::gathers(&s), "without the Amulet");
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(!past::gathers(&s));
    stands(&mut s, 7, 5, -1);
    s.view.monsters = crowd();
    assert_eq!((s.depth(), past::gathers(&s)), (-1, true), "on Earth");
}

/// A Caveman took up the helm and the boots of +3 that fell off her as a worm, and laid them down again to be light enough for her next leap.
#[test]
fn a_leap_leaves_other_things_behind_before_the_armor_it_goes_on_in() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    (s.hero.form, s.hero.at) = (Some(Form::Worm), Square::new(20, 5));
    for (kind, spe) in [
        (Kind::SHIELD_OF_REFLECTION, 0),
        (Kind::HELMET, 3),
        (Kind::IRON_SHOES, 3),
        (Kind::WAN_STRIKING, 4),
    ] {
        s.pack.items.push(Item {
            spe,
            ..item(kind, 1, Bless::Uncursed)
        });
    }
    let down = |s: &State| {
        let most = s.pack.weight() - 1;
        nethack::no_wishscum::loot::first_down(s, most, |_| true).map(|i| i.kind)
    };
    assert_eq!(down(&s), Some(Kind::WAN_STRIKING));
    s.pack.items.pop();
    assert_eq!(down(&s), Some(Kind::SHIELD_OF_REFLECTION), "the least of its armor");
    let mut mighty = s.clone();
    mighty.pack.items = vec![
        item(Kind::GAUNTLETS_OF_POWER, 1, Bless::Uncursed),
        item(Kind::IRON_SHOES, 1, Bless::Uncursed),
    ];
    assert_eq!(down(&mighty), Some(Kind::IRON_SHOES), "its strength goes last");
    s.view.monsters = vec![Monster {
        species: Species::named("goblin"),
        name: "goblin".to_owned(),
        glyph: 'o',
        at: Square::new(21, 5),
        mood: Mood::Hostile,
        still: false,
    }];
    assert_eq!(
        down(&s),
        Some(Kind::IRON_SHOES),
        "the heaviest at once with somebody beside it"
    );
}

/// Two in three heroes came to the Valley with nothing to eat, and had eaten all that they had as soon as they were hungry.
#[test]
fn the_last_ration_is_kept_for_the_valley() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.pack.items.push(item(Kind::FOOD_RATION, 2, Bless::Uncursed));
    let next = |s: &State| s.meal_here().map(|i| i.kind);
    assert_eq!((next(&s), s.parts(&s.pack.items[0])), (Some(Kind::FOOD_RATION), 1));
    s.pack.items[0].count = 1;
    assert_eq!((next(&s), s.parts(&s.pack.items[0]), s.has_food()), (None, 0, true));
    s.reached.insert(Goal::Valley);
    assert_eq!(next(&s), Some(Kind::FOOD_RATION), "what it was kept for");
    // Of twelve that weigh on it with the Amulet two stay.
    s.pack.items = vec![item(Kind::LEMBAS_WAFER, 12, Bless::Uncursed)];
    assert_eq!(s.excess(&s.pack.items[0]), 10);
}

/// Copies of a way into the Castle that came out rusty counted as much as whole ones, and the armor was worn through at the wand.
#[test]
fn armor_that_rusts_at_the_castle_counts_against_a_copy() {
    let mut from = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    from.pack.items.push(Item {
        worn: Worn(4),
        spe: 2,
        ..item(Kind::HELMET, 1, Bless::Uncursed)
    });
    let mut s = from.clone();
    assert_eq!(s.refits(&from), 0);
    s.pack.items[0].eroded = 1;
    assert_eq!(s.refits(&from), -1);
    // What it takes off is not lost.
    (s.pack.items[0].eroded, s.pack.items[0].worn) = (0, Worn(0));
    assert_eq!((s.refits(&from), from.refits(&s)), (0, 3));
}

/// A Ranger left her helm of +4 and her cloak behind for a leap, with a pick and a mattock on her.
#[test]
fn a_leap_leaves_gold_and_what_digs_behind_before_the_armor() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.pack.items.push(Item {
        worn: Worn::WIELDED,
        ..item(Kind::DWARVISH_MATTOCK, 1, Bless::Uncursed)
    });
    s.pack.items.push(item(Kind::PICK_AXE, 1, Bless::Uncursed));
    s.pack.items.push(item(Kind::GOLD_PIECE, 158, Bless::Uncursed));
    let first = |s: &State, over: u32| {
        let thing = nethack::no_wishscum::loot::burden(s, s.pack.weight() - over);
        thing.map(|(i, _)| i.kind)
    };
    assert_eq!(first(&s, 40), Some(Kind::DWARVISH_MATTOCK), "its one pick still digs");
    s.pack.items.push(item(Kind::SPE_BOOK_OF_THE_DEAD, 1, Bless::Uncursed));
    assert_eq!(first(&s, 40), Some(Kind::PICK_AXE), "the lightest that is enough");
    s.pack.items[2].count = 4779;
    assert_eq!(first(&s, 40), Some(Kind::GOLD_PIECE));
    s.pack.items[0].artifact = Some(Artifact::Excalibur);
    s.pack.items.remove(1);
    assert_eq!(first(&s, 60), Some(Kind::GOLD_PIECE), "the sword stays in hand");
}

/// Asmodeus took no gold of a Samurai with Excalibur in hand, and was the end of 36 of her lives.
#[test]
fn a_sword_that_demon_lords_hate_is_no_weapon_by_their_lairs() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.role = Role::Samurai;
    let sword = Item {
        artifact: Some(Artifact::Excalibur),
        worn: Worn::WIELDED,
        ..item(Kind::LONG_SWORD, 1, Bless::Blessed)
    };
    let katana = item(Kind::KATANA, 1, Bless::Uncursed);
    s.pack.items = vec![sword, katana, item(Kind::GOLD_PIECE, 208, Bless::Uncursed)];
    let holds = |s: &State| s.weapon().map(|i| i.kind);
    s.hero.place = Place::new(Branch::Gehennom, 3);
    assert_eq!(holds(&s), Some(Kind::KATANA));
    s.hero.place = Place::new(Branch::Gehennom, 14);
    assert_eq!(holds(&s), Some(Kind::LONG_SWORD), "neither of them lives there");
    s.hero.place = Place::new(Branch::Gehennom, 3);
    s.pack.items.pop();
    assert_eq!(holds(&s), Some(Kind::LONG_SWORD), "nothing to pay with");
}

/// A lich cursed a Priest's candles when all of his paper had gone into armor.
#[test]
fn armor_leaves_two_sheets_for_what_frees_a_relic() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.pack.items.push(item(Kind::SCR_CHARGING, 2, Bless::Uncursed));
    assert_eq!(s.withholds(), 2);
    s.pack.items.push(item(Kind::SCR_REMOVE_CURSE, 1, Bless::Cursed));
    assert_eq!(s.withholds(), 2, "a cursed one frees nothing");
    s.pack.items.push(item(Kind::SCR_REMOVE_CURSE, 1, Bless::Uncursed));
    assert_eq!(s.withholds(), 1);
    s.pack.items.push(item(Kind::SCR_CHARGING, 2, Bless::Uncursed));
    assert_eq!(s.withholds(), 0, "those that charge are paper enough");
}

/// A Samurai with a sword for both hands came to the Valley with a shield in the pack.
#[test]
fn a_light_shield_goes_before_a_weapon_for_both_hands_with_the_wand() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.role = Role::Samurai;
    let sword = Kind::named("two-handed sword").expect("a kind");
    let shield = Kind::named("small shield").expect("a kind");
    s.pack.items.push(item(sword, 1, Bless::Uncursed));
    s.pack.items.push(item(shield, 1, Bless::Uncursed));
    assert!(s.two_handed(), "before the wand it fights with the sword");
    s.reached.insert(Goal::Wand);
    assert!(!s.two_handed());
}

/// A Monk made armor of eight sheets, and had none left for what takes him down to the Book.
#[test]
fn armor_leaves_the_sheets_that_the_leaps_take() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    assert_eq!(s.leap_sheets(), 0, "before the Castle's wand");
    s.reached.insert(Goal::Wand);
    assert_eq!(
        s.leap_sheets(),
        6,
        "two leaps in the Valley, and the one that takes it there: the rest is for its armor"
    );
    // With the Bell it makes them.
    let mut bell = s.clone();
    bell.reached.insert(Goal::Bell);
    bell.pack.items.push(item(Kind::SCR_TELEPORTATION, 2, Bless::Uncursed));
    assert_eq!(bell.lacks_leap(), Some((Kind::SCR_CONFUSE_MONSTER, 2)));
    bell.pack
        .items
        .push(item(Kind::SCR_CONFUSE_MONSTER, 2, Bless::Uncursed));
    assert_eq!(bell.lacks_leap(), Some((Kind::SCR_TELEPORTATION, 1)));
    bell.pack.items.push(item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed));
    assert_eq!((bell.lacks_leap(), bell.leap_sheets()), (None, 0));
    // Of two sheets one is for what confuses.
    bell.pack.items = vec![item(Kind::SCR_BLANK_PAPER, 2, Bless::Uncursed)];
    assert_eq!(bell.lacks_leap(), Some((Kind::SCR_TELEPORTATION, 1)));
    // A third is for what frees a relic, and no more than one.
    assert!(!bell.cures_first());
    bell.pack.items[0].count = 3;
    assert!(bell.cures_first());
    bell.pack.items.push(item(Kind::SCR_REMOVE_CURSE, 1, Bless::Uncursed));
    assert!(!bell.cures_first());
    // Whoever forgot a spell needs none of that.
    bell.pack.items = vec![item(Kind::SCR_TELEPORTATION, 4, Bless::Uncursed)];
    assert_eq!(bell.leaps_held(), 0);
    (bell.hero.role, bell.hero.turn) = (Role::Priest, 21_000);
    assert_eq!(bell.leaps_held(), 4);
    s.reached.insert(Goal::Valley);
    s.pack.items.push(item(Kind::SCR_TELEPORTATION, 2, Bless::Uncursed));
    assert_eq!(s.leap_sheets(), 4, "one more of those, and three that confuse");
    s.pack
        .items
        .push(item(Kind::CANDELABRUM_OF_INVOCATION, 1, Bless::Uncursed));
    assert_eq!(s.leap_sheets(), 2);
    s.pack.items.push(item(Kind::SCR_CONFUSE_MONSTER, 1, Bless::Uncursed));
    assert_eq!(s.leap_sheets(), 1);
    s.pack.items.push(item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed));
    assert_eq!(s.leap_sheets(), 0, "a cursed one does alone");
}

/// Sheets for its leaps and for the way to its Quest were taken off its pile one after the other, though those ways are among the leaps.
#[test]
fn the_sheets_of_its_leaps_are_held_back_once() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.insert(Goal::Wand);
    assert_eq!(s.leap_sheets(), 6);
    assert_eq!(s.charging_sheets(17, 0), 11);
    assert_eq!((s.charging_sheets(17, 4), s.charging_sheets(17, 8)), (11, 9));
    assert_eq!(
        (s.charging_sheets(8, 8), s.charging_sheets(3, 0)),
        (4, 3),
        "the first scrolls"
    );
    let wand = |spe| Item {
        spe,
        ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
    };
    s.pack.items = vec![wand(6), item(Kind::SCR_CHARGING, 1, Bless::Uncursed)];
    assert_eq!(s.charging_sheets(6, 0), 4, "one is not worse than none");
    s.pack.items[0] = wand(22);
    assert_eq!(s.charging_sheets(6, 0), 0, "it has bodies enough");
    s.pack.items = vec![wand(6), item(Kind::SCR_CHARGING, 2, Bless::Uncursed)];
    assert_eq!(s.charging_sheets(6, 0), 0);
}

/// Eleven of 28 heroes with the Amulet held a wand of speed monster, and none of them zapped it on the way up.
#[test]
fn a_hero_with_the_amulet_makes_itself_fast_before_each_way_over_a_level() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    (s.hero.hp, s.hero.hp_max, s.hero.turn) = (50, 50, 1000);
    s.hero.form = Some(Form::Xorn);
    let wand = Item {
        letter: Some('a'),
        spe: 2,
        ..item(Kind::WAN_SPEED_MONSTER, 1, Bless::Uncursed)
    };
    s.pack.items = vec![wand];
    assert!(!s.hurries(), "without the Amulet");
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(s.hurries());
    let with = |change: fn(&mut State)| {
        let mut s = s.clone();
        change(&mut s);
        s.hurries()
    };
    assert!(with(|s| s.found.hasted = 1010), "what is left counts on");
    assert!(!with(|s| s.found.hasted = 1050), "it is fast for long yet");
    assert!(!with(|s| s.pack.items[0].spe = 0), "an empty wand");
    assert!(!with(|s| s.hero.form = Some(Form::Dragon)), "no hands");
    let boots = |s: &mut State| {
        s.pack.items.push(Item {
            worn: Worn::ARMOR,
            ..item(Kind::SPEED_BOOTS, 1, Bless::Uncursed)
        });
    };
    assert!(!with(boots), "its boots do that");
}

/// Heroes whose paper had become armor came to the Book with 6 bodies, and five of eight had no ritual in ten minutes. The others had 21.
#[test]
fn armor_leaves_the_bodies_that_the_way_to_the_ritual_takes() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.insert(Goal::Wand);
    let wand = |spe| Item {
        spe,
        ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
    };
    s.reached.insert(Goal::Bell);
    s.pack.items = vec![wand(8), item(Kind::SCR_CHARGING, 2, Bless::Uncursed)];
    assert_eq!((s.body_floor(), s.affords()), (24, false), "a zap would leave it 23");
    s.pack.items[0] = wand(9);
    assert!(s.affords());
    s.pack.items[0] = wand(8);
    s.pack.items.push(item(Kind::SPE_BOOK_OF_THE_DEAD, 1, Bless::Uncursed));
    assert_eq!((s.body_floor(), s.affords()), (13, true));
}

/// A scroll of enchant armor is a sheet, and that is eight bodies.
#[test]
fn a_scroll_for_armor_is_paper_till_there_are_bodies_enough() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.extend([Goal::Wand, Goal::Bell]);
    let wand = |spe| Item {
        spe,
        letter: Some('p'),
        ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
    };
    assert!(s.spares_sheet(), "with no wand it is no paper");
    s.pack.items = vec![wand(0)];
    assert!(s.spares_sheet(), "nor with an empty one");
    s.pack.items = vec![wand(7), item(Kind::SCR_CHARGING, 2, Bless::Uncursed)];
    assert!(!s.spares_sheet());
    s.pack.items[0] = wand(8);
    assert!(s.spares_sheet() && !s.affords(), "it takes no charge to read one");
    assert!(!s.spares_proof(), "in its own body that takes one");
    s.hero.form = Some(Form::Lich);
    assert!(s.spares_proof());
    s.hero.form = None;
    s.pack.items[0] = wand(1);
    s.hero.deeds.insert(Deed::Invoked);
    assert!(s.spares_sheet(), "after the ritual");
}

/// A Caveman whose helm had turned him chaotic came to his Quest's leader for 230 s, and was sent away each time.
#[test]
fn a_helm_of_opposite_alignment_shuts_the_quest() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Quest, 1);
    assert!(!s.spurned());
    s.pack.items = vec![Item {
        worn: Worn(4),
        ..item(Kind::HELM_OF_OPPOSITE_ALIGNMENT, 1, Bless::Cursed)
    }];
    assert!(s.spurned());
    s.pack.items.push(item(Kind::BELL_OF_OPENING, 1, Bless::Uncursed));
    assert!(!s.spurned(), "with the Bell it is done with him");
}

/// Monks wished for gray dragon scale mail, in which their blows miss, and never put it on.
#[test]
fn a_monk_wishes_for_the_cloak_that_keeps_magic_off() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.extend([Goal::Wand, Goal::Bell]);
    s.found.charged = true;
    s.pack.items = vec![
        Item {
            spe: 8,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        },
        item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed),
        item(Kind::RIN_POLYMORPH, 1, Bless::Uncursed),
        Item {
            letter: Some('d'),
            spe: 4,
            ..item(Kind::WAN_DIGGING, 1, Bless::Uncursed)
        },
        item(Kind::SCR_TELEPORTATION, 2, Bless::Cursed),
        item(Kind::SPEED_BOOTS, 1, Bless::Uncursed),
    ];
    for (role, kind) in [
        (Role::Samurai, Kind::GRAY_DRAGON_SCALE_MAIL),
        (Role::Monk, Kind::CLOAK_OF_MAGIC_RESISTANCE),
    ] {
        s.hero.role = role;
        assert_eq!(nethack::no_wishscum::wish(&s).map(|w| w.kind), Some(kind), "{role:?}");
    }
}

/// Speed boots come right after the wand, the first leap and the ring that chooses a body.
#[test]
fn a_hero_wishes_for_speed_boots_where_no_zap_makes_them() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.extend([Goal::Wand, Goal::Bell]);
    s.found.charged = true;
    s.pack.items = vec![
        Item {
            spe: 8,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        },
        item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed),
        item(Kind::RIN_POLYMORPH, 1, Bless::Uncursed),
        item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed),
    ];
    let wish = |s: &State| nethack::no_wishscum::wish(s).map(|w| w.kind);
    assert_eq!(wish(&s), Some(Kind::SPEED_BOOTS));
    let without = |kind: Kind| {
        let mut s = s.clone();
        s.pack.items.retain(|i| i.kind != kind);
        wish(&s)
    };
    assert_eq!(without(Kind::RIN_POLYMORPH), Some(Kind::SPEED_BOOTS));
    assert_eq!(without(Kind::RIN_POLYMORPH_CONTROL), Some(Kind::RIN_POLYMORPH_CONTROL));
    s.pack.items.push(Item {
        letter: Some('k'),
        worn: Worn::ARMOR,
        ..item(Kind::named("kicking boots").expect("a kind"), 1, Bless::Uncursed)
    });
    assert_eq!(s.leather().and_then(|i| i.letter), Some('k'));
    assert_eq!(wish(&s), Some(Kind::WAN_DIGGING), "a zap makes them");
    s.found.cobbled = 2;
    assert_eq!(wish(&s), Some(Kind::SPEED_BOOTS), "no copy did");
    s.found.cobbled = 0;
    s.view.messages = vec!["You wrest one last charge.".to_owned()];
    assert_eq!(wish(&s), Some(Kind::SPEED_BOOTS), "it is the last wish");
    s.view.messages.clear();
    s.pack.items.push(Item {
        letter: Some('s'),
        ..item(Kind::SPEED_BOOTS, 1, Bless::Blessed)
    });
    assert_eq!(wish(&s), Some(Kind::WAN_DIGGING));
    assert_eq!(s.unlaced().and_then(|i| i.letter), Some('s'));
}

/// As a worm it swallowed the nemesis, and left its Quest without the helm, gloves and boots that fell off it.
#[test]
fn a_worm_with_the_bell_goes_back_for_its_armor() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.insert(Goal::Wand);
    let goes = |s: &mut State, branch, form| {
        (s.hero.place, s.hero.form) = (Place::new(branch, 5), Some(form));
        s.fetches_shed()
    };
    assert!(!goes(&mut s, Branch::Quest, Form::Worm), "he is yet to be swallowed");
    s.pack.items.push(item(Kind::BELL_OF_OPENING, 1, Bless::Uncursed));
    assert!(goes(&mut s, Branch::Quest, Form::Worm));
    assert!(!goes(&mut s, Branch::Quest, Form::Cockatrice), "it can lift none of it");
    assert!(!goes(&mut s, Branch::Gehennom, Form::Worm));
    assert!(goes(&mut s, Branch::Gehennom, Form::Lich));
}

/// A ring mail weighs as much as twelve rations, and heroes took each that a soldier wore, as its name has a ring in it.
#[test]
fn a_ring_mail_is_no_ring() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.pack.items = vec![Item {
        worn: Worn::ARMOR,
        ..item(Kind::SILVER_DRAGON_SCALE_MAIL, 1, Bless::Uncursed)
    }];
    for (name, wants) in [
        ("a ring mail", false),
        ("a cursed ring mail", false),
        ("an opal ring", true),
        ("3 C-rations", true),
        ("a soldier corpse", false),
    ] {
        assert_eq!(s.wants_name(name), wants, "{name}");
    }
}

/// An Archeologist came to the Valley with ink for two scrolls and two points of armor on him.
#[test]
fn ink_goes_into_the_armor_before_the_valley() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Quest, 1);
    s.reached.insert(Goal::Wand);
    s.pack.items = vec![
        item(Kind::MAGIC_MARKER, 1, Bless::Uncursed),
        item(Kind::SCR_TELEPORTATION, 3, Bless::Cursed),
        item(Kind::SCR_CHARGING, 2, Bless::Uncursed),
        Item {
            worn: Worn(4),
            spe: 3,
            ..item(Kind::HELMET, 1, Bless::Uncursed)
        },
        Item {
            spe: 14,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        },
    ];
    assert!(!s.inks_armor(), "nothing to write on");
    s.pack.items.push(item(Kind::SCR_BLANK_PAPER, 1, Bless::Uncursed));
    assert!(s.inks_armor());
    let with = |change: fn(&mut State)| {
        let mut s = s.clone();
        change(&mut s);
        s.inks_armor()
    };
    assert!(!with(|s| s.pack.items[1].kind = Kind::SCR_FIRE), "a sheet for the leap");
    assert!(!with(|s| s.pack.items[2].count = 1), "a sheet that is to charge");
    assert!(!with(|s| s.pack.items[3].spe = 5), "as good as it gets");
    assert!(
        !with(|s| s.pack.items[0].bless = Bless::Cursed),
        "it would take points away"
    );
    assert!(!with(|s| s.found.dry = Some(16)), "too dry");
    assert!(!with(|s| _ = s.reached.insert(Goal::Valley)), "in the Valley");
}

/// A Samurai with the Amulet was moved back to one save 94 times, each time after the 20 s that a game is left alone.
#[test]
fn a_hero_is_moved_to_the_same_save_three_times_and_no_more() {
    let stood = |level: u8| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.turn) = (50, 50, 20_000 - i64::from(level));
        s.hero.place = Place::new(Branch::Doom, level);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        s
    };
    let point = |level: u8| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(stood(level)),
    };
    // Each game that began there kept the moment anew.
    let moved = |begun: u32| {
        let mut games = BTreeMap::from([(GameId(1), game(stood(9), 1, 0))]);
        for n in 0..begun {
            let mut line = game(stood(8), 1, 0);
            line.stage = Stage::Ended;
            line.origin = Origin::Restored {
                point: PointId(1 + n % 2),
                after: None,
            };
            games.insert(GameId(2 + n), line);
        }
        let run = Archive {
            now: Duration::from_secs(600),
            dice: 0,
            seats: 1,
            start: None,
            games,
            points: BTreeMap::from([(PointId(1), point(5)), (PointId(2), point(5))]),
        };
        !race(&NO_WISHSCUM).moves(&run).is_empty()
    };
    assert_eq!([0, 2, 3, 4].map(moved), [true, true, false, false]);
}

/// By the copies that it makes a hero with the Amulet would have stood on one level of the Dungeons for a quarter of an hour on a slow machine.
#[test]
fn a_hero_with_the_amulet_stands_still_for_less_long_above_gehennom() {
    let stalled = |branch, tries| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(branch, 10);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        s.course.goes_on(40_000);
        s.course.tries += tries;
        s.stalled(Duration::from_secs(60))
    };
    let there = |branch| [stalled(branch, 8_900), stalled(branch, 9_100), stalled(branch, 22_600)];
    assert_eq!(there(Branch::Doom), [false, true, true]);
    assert_eq!(there(Branch::Gehennom), [false, false, true]);
}

/// What came to nothing on the old dice is tried again on new ones, though the save was made right after it.
#[test]
fn a_new_life_tries_again_what_failed_in_the_last() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    (s.hero.hp, s.hero.hp_max, s.hero.turn) = (50, 50, 900);
    s.found.untraced = Some((900, 50, "ab".to_owned()));
    s.found.froze = Some((900, s.hero.at));
    let point = Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let run = Archive {
        now: Duration::from_secs(1),
        dice: 0,
        seats: 1,
        start: Some(PointId(1)),
        games: BTreeMap::from([(GameId(1), game(s, 1, 0))]),
        points: BTreeMap::from([(PointId(1), point)]),
    };
    let next = race(&NO_WISHSCUM).restore(&run, GameId(1)).expect("the save").state;
    assert_eq!((next.found.untraced, next.found.froze), (None, None));
}

/// A Knight with 3 of Intelligence went on from a save beside a mind flayer, and 25,900 of her lines died there within a second each. A save
/// that lines live on from for a while is not given up so.
#[test]
fn a_save_where_lines_die_at_once_is_left() {
    let stood = |xl, turn| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, xl, turn);
        s.hero.place = Place::new(Branch::Doom, 8);
        s.course = Course::begun(&s, Duration::ZERO, 0);
        // Whoever holds it goes on no trip.
        s.pack
            .items
            .push(item(Kind::CANDELABRUM_OF_INVOCATION, 1, Bless::Uncursed));
        s
    };
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let (early, mut late) = (stood(8, 4000), stood(13, 9000));
    late.reached.extend([Goal::Xl, Goal::Bell, Goal::Wand, Goal::Castle]);
    late.pack.items.push(Item {
        spe: 5,
        ..item(Kind::BELL_OF_OPENING, 1, Bless::Uncursed)
    });
    let race = race(&NO_WISHSCUM);
    // The copies are many on a fast machine, and a life of two seconds is as short for them.
    for (lasts, copies, leaves) in [(1, 0, true), (2, 900, true), (60, 0, false)] {
        let mut run = Archive {
            now: Duration::from_secs(600),
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games: BTreeMap::new(),
            points: BTreeMap::from([(PointId(1), point(&early)), (PointId(2), point(&late))]),
        };
        let mut from = Vec::new();
        for n in 1..=20 {
            let mut line = game(late.clone(), 1, 1);
            Arc::make_mut(&mut line.state).course.tries += copies;
            line.origin = Origin::Restored {
                point: PointId(2),
                after: None,
            };
            line.born = run.now;
            run.now += Duration::from_secs(lasts);
            line.ended = Some(run.now);
            line.end = Some(End::Died("killed by brainlessness".to_owned()));
            line.stage = Stage::Ended;
            run.games.insert(GameId(n), line);
            from.push(race.restore(&run, GameId(n)).expect("a save").point);
        }
        assert_eq!(from[0], PointId(2));
        assert_eq!(
            from[19] == PointId(1),
            leaves,
            "{lasts} s and {copies} copies each: {from:?}"
        );
    }
}

/// A Samurai whose gold was gone died of Asmodeus 76 times, each time from a save without any, and one of the same climb had it.
#[test]
fn a_line_that_asmodeus_ends_goes_back_to_a_save_with_gold() {
    let climber = |level, turn, gold| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            amulet_at: Some(50),
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Gehennom, level);
        (s.hero.xl, s.hero.hp, s.hero.hp_max, s.hero.turn) = (22, 200, 200, turn);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        if gold > 0 {
            s.pack.items.push(item(Kind::GOLD_PIECE, gold, Bless::Uncursed));
        }
        s
    };
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let (rich, poor) = (climber(11, 100, 208), climber(5, 200, 0));
    let from = |deaths: u32| {
        let line = |n| {
            let mut line = game(poor.clone(), 1, 1);
            line.end = Some(End::Died("killed by invisible Asmodeus".to_owned()));
            (GameId(n), line)
        };
        let run = Archive {
            now: Duration::from_secs(60),
            dice: 0,
            seats: 1,
            start: None,
            games: (1..=deaths).map(line).collect(),
            points: BTreeMap::from([(PointId(1), point(&rich)), (PointId(2), point(&poor))]),
        };
        race(&NO_WISHSCUM).restore(&run, GameId(deaths)).expect("a save").point
    };
    assert_eq!(from(3), PointId(1));
}

/// A Ranger did the ritual and began ten lives in a row, 324 s, from the save after it, with no charge, no scroll and no way to the Amulet. The one from four
/// seconds before had a charge, a teleport and a scroll. One that has a body and a teleport is as good as ever, and none goes back to before a wish.
#[test]
fn a_hero_with_nothing_left_after_the_ritual_goes_back_to_before_it() {
    let stood = |turn, invoked: bool, charges: i16, jumps: i16| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 14, turn);
        s.hero.place = Place::new(Branch::Gehennom, 20);
        s.reached
            .extend([Goal::Xl, Goal::Bell, Goal::Wand, Goal::Castle, Goal::Valley]);
        s.reached.extend([Goal::Candelabrum, Goal::Book]);
        let relics = [
            Kind::BELL_OF_OPENING,
            Kind::CANDELABRUM_OF_INVOCATION,
            Kind::SPE_BOOK_OF_THE_DEAD,
        ];
        let charged = |kind, spe| Item {
            spe,
            ..item(kind, 1, Bless::Uncursed)
        };
        s.pack.items.extend(relics.map(|k| charged(k, 7)));
        s.pack.items.push(charged(Kind::WAN_POLYMORPH, charges));
        s.pack.items.push(charged(Kind::WAN_TELEPORTATION, jumps));
        if invoked {
            s.hero.deeds.insert(Deed::Invoked);
            s.reached.extend([Goal::Square, Goal::Invocation]);
        }
        s
    };
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    // Whether each of four lives in a row begins after the ritual, the first after the game that did the ritual.
    let lives = |old: State, new: State, shut: bool| {
        let (before, after) = (PointId(1), PointId(2));
        let mut run = Archive {
            now: Duration::from_secs(300),
            dice: 0,
            seats: 1,
            start: None,
            games: BTreeMap::from([(GameId(1), game(new.clone(), 1, 1))]),
            points: BTreeMap::from([(before, point(&old)), (after, point(&new))]),
        };
        // Two in a row ended for what comes again from the older one, and one older still holds as little as the new one.
        if shut {
            run.points.insert(PointId(3), point(&stood(100, false, 0, 0)));
        }
        for n in 5..=if shut { 6 } else { 4 } {
            let mut line = game(old.clone(), 1, 1);
            line.origin = Origin::Restored {
                point: before,
                after: None,
            };
            line.end = Some(End::Restore("no way down from its level".to_owned()));
            run.games.insert(GameId(n), line);
        }
        let mut from = Vec::new();
        for n in 1..=4 {
            let to = race(&NO_WISHSCUM).restore(&run, GameId(n)).expect("a save").point;
            from.push(to == after);
            let mut line = game(new.clone(), 1, 1);
            line.origin = Origin::Restored { point: to, after: None };
            line.born = run.now;
            run.now += Duration::from_secs(60);
            line.ended = Some(run.now);
            run.games.insert(GameId(n + 1), line);
        }
        from
    };
    let begins = |old, new| lives(old, new, false);
    let old = stood(900, false, 1, 1);
    assert_eq!(
        lives(old.clone(), stood(1000, true, 0, 0), true),
        [true; 4],
        "the older one is left"
    );
    let left = |bodies, jumps| begins(old.clone(), stood(1000, true, bodies, jumps));
    assert_eq!(left(0, 0), [false; 4], "nothing left");
    assert_eq!(left(3, 0), [true, true, false, false], "bodies alone");
    assert_eq!(left(0, 3), [true, true, false, false], "teleports alone");
    assert_eq!(left(1, 1), [true; 4], "both");
    let poor = begins(stood(900, false, 0, 0), stood(1000, true, 0, 0));
    assert_eq!(poor, [true; 4], "no older one has more");
    let mut bookless = stood(900, false, 4, 0);
    bookless.reached.remove(&Goal::Book);
    bookless.pack.items.retain(|i| i.kind != Kind::SPE_BOOK_OF_THE_DEAD);
    assert_eq!(
        begins(bookless, stood(1000, true, 0, 3)),
        [true, true, false, false],
        "from before the Book"
    );
    let mut wished = stood(1000, true, 0, 0);
    wished.hero.wishes = 1;
    assert_eq!(begins(old, wished), [true; 4], "a wish between them");
}

/// A Monk began 17 lives in Orcus' town and right below it from saves without the potion that lifts one over it, 415 s, with three that had it ten levels
/// below. None came past.
#[test]
fn a_save_below_orcus_town_without_a_potion_gives_way_to_one_that_has_it() {
    let stood = |level: u8, turn: i64, lifts: u32| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let depth = 27 + level;
        s.take(view(
            turn,
            &format!(r#""hero":{{"x":20,"y":8,"dn":1,"dl":{level},"dep":{depth}}}"#),
        ));
        (s.hero.hp, s.hero.hp_max, s.hero.xl) = (100, 100, 20);
        s.reached
            .extend([Goal::Wand, Goal::Bell, Goal::Valley, Goal::Candelabrum, Goal::Book]);
        s.found.town = Some(10);
        s.amulet_at = Some(900);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        if lifts > 0 {
            s.pack.items.push(item(Kind::POT_GAIN_LEVEL, lifts, Bless::Cursed));
        }
        s
    };
    // Which save the next life begins from after so many that began from each of them, and ended 30 s on.
    let next = |lives: &[u32], saves: &[&State]| {
        let line = |n: usize| {
            let mut line = game(saves[n].clone(), 1, 1);
            line.origin = Origin::Restored {
                point: PointId(n as u32 + 1),
                after: None,
            };
            line.ended = Some(Duration::from_secs(30));
            line
        };
        let all = lives
            .iter()
            .enumerate()
            .flat_map(|(n, times)| (0..*times).map(move |_| n));
        let games: std::collections::BTreeMap<_, _> = (1..).map(GameId).zip(all.map(line)).collect();
        let last = *games.keys().next_back().expect("a game");
        let point = |s: &&State| Point {
            game: GameId(1),
            key: String::new(),
            data: Default::default(),
            stage: Kept::Ready,
            at: Duration::ZERO,
            state: Arc::new((*s).clone()),
        };
        let run = Archive {
            now: Duration::from_secs(400),
            dice: 0,
            seats: 1,
            start: None,
            games,
            points: (1..).map(PointId).zip(saves.iter().map(point)).collect(),
        };
        race(&NO_WISHSCUM).restore(&run, last).expect("a save").point.0
    };
    // The one in the town has a dozen bodies, which count for more than the three lives lost from it.
    let bodied = |level, turn| {
        let mut s = stood(level, turn, 0);
        let mut wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
        wand.spe = 12;
        s.pack.items.push(wand);
        s
    };
    let (has, lacks) = (stood(21, 1000, 1), bodied(10, 1300));
    for (lives, begins) in [
        ([0, 1], 2),
        ([0, 2], 2),
        ([0, 3], 1),
        ([0, 17], 1),
        ([2, 3], 1),
        ([6, 3], 2),
    ] {
        assert_eq!(next(&lives, &[&has, &lacks]), begins, "{lives:?}");
    }
    let mut drank = lacks.clone();
    drank.found.drunk = true;
    assert_eq!(next(&[0, 3], &[&has, &drank]), 2, "it drank it as nothing else led on");
    // Past the town it has no use for one, and the potion of another climb is none of its own.
    assert_eq!(next(&[0, 3], &[&has, &bodied(9, 1300)]), 2);
    let mut other = has.clone();
    other.amulet_at = Some(500);
    assert_eq!(next(&[0, 3], &[&other, &lacks]), 2);
}

/// A Barbarian with the Book began 29 lives from saves that had been robbed of his relics, with 30 that held all three.
#[test]
fn no_life_begins_from_a_save_that_was_robbed_of_a_relic() {
    const RELICS: [Kind; 3] = [
        Kind::BELL_OF_OPENING,
        Kind::CANDELABRUM_OF_INVOCATION,
        Kind::SPE_BOOK_OF_THE_DEAD,
    ];
    let stood = |level: u8, turn: i64, holds: &[Kind]| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let depth = 27 + level;
        s.take(view(
            turn,
            &format!(r#""hero":{{"x":20,"y":8,"dn":1,"dl":{level},"dep":{depth}}}"#),
        ));
        (s.hero.hp, s.hero.hp_max, s.hero.xl) = (100, 100, 20);
        s.reached
            .extend([Goal::Wand, Goal::Bell, Goal::Valley, Goal::Candelabrum, Goal::Book]);
        for relic in holds {
            s.pack.items.push(item(*relic, 1, Bless::Uncursed));
        }
        // Whoever took one may be caught yet.
        for relic in RELICS.into_iter().filter(|r| !holds.contains(r)) {
            s.legs.holders.push(Holder {
                relic,
                species: Species::WIZARD_OF_YENDOR,
                at: Spot {
                    place: s.hero.place,
                    at: Square::new(30, 8),
                },
                stolen: true,
                dead: false,
            });
        }
        s
    };
    // Which save the next life begins from after so many that began from the first and ended 30 s on.
    let ended = |lives: u32, why: Option<&str>, saves: &[&State]| {
        let line = |n| {
            let mut line = game(saves[0].clone(), 1, 1);
            line.origin = Origin::Restored {
                point: PointId(1),
                after: None,
            };
            line.ended = Some(Duration::from_secs(30));
            if let Some(why) = why {
                line.end = Some(End::Restore(why.to_owned()));
            }
            (GameId(n), line)
        };
        let point = |s: &&State| Point {
            game: GameId(1),
            key: String::new(),
            data: Default::default(),
            stage: Kept::Ready,
            at: Duration::ZERO,
            state: Arc::new((*s).clone()),
        };
        let run = Archive {
            now: Duration::from_secs(400),
            dice: 0,
            seats: 1,
            start: None,
            games: (1..=lives).map(line).collect(),
            points: (1..).map(PointId).zip(saves.iter().map(point)).collect(),
        };
        race(&NO_WISHSCUM).restore(&run, GameId(lives)).expect("a save").point.0
    };
    let next = |lives, saves: &[&State]| ended(lives, None, saves);
    let whole = stood(15, 1000, &RELICS);
    let robbed = stood(16, 1100, &RELICS[1..2]);
    for lives in [1, 6, 7, 12, 13, 30] {
        assert_eq!(next(lives, &[&whole, &robbed]), 1, "{lives} lives lost");
    }
    assert_eq!(next(1, &[&robbed]), 1, "no other");
    let bare = stood(15, 1000, &RELICS[1..2]);
    assert_eq!(next(7, &[&bare, &robbed]), 2, "robbed as well");
    // What fell with its thief on that level is a few steps away, for two lives.
    let mut near = robbed.clone();
    near.legs.holders.iter_mut().for_each(|h| h.dead = true);
    assert_eq!(next(13, &[&whole, &near]), 2);
    assert_eq!(next(2, &[&near, &whole]), 2);
    // A Knight took up the Book when her Bell was gone, and began 44 lives from after that.
    let mut before = stood(13, 900, &RELICS[..2]);
    before.reached.remove(&Goal::Book);
    before.legs.holders.clear();
    let robbed = stood(14, 1100, &RELICS[1..]);
    for lives in [1, 7, 13, 30] {
        assert_eq!(next(lives, &[&before, &robbed]), 1, "{lives} lives lost");
    }
    // A Barbarian's scrolls of remove curse were washed blank, and of his 301 lives 283 began from saves without one.
    let lit = |level, turn| {
        let mut s = stood(level, turn, &RELICS);
        s.pack.items.push(item(Kind::WAX_CANDLE, 7, Bless::Uncursed));
        s
    };
    let (washed, later) = (lit(14, 1000), lit(16, 1100));
    let mut cured = lit(13, 900);
    cured.pack.items.push(item(Kind::SCR_REMOVE_CURSE, 1, Bless::Uncursed));
    let curse = Some("it lacks what lifts the curse of a relic");
    for lives in [3, 7, 20] {
        assert_eq!(ended(lives, curse, &[&washed, &cured, &later]), 2, "{lives} ends");
    }
    let dark = stood(16, 1100, &RELICS);
    assert_eq!(ended(3, Some("it lacks seven candles"), &[&dark, &washed]), 2);
}

/// A Monk came to the Plane of Earth with 4 HP of his own and began ten lives with as few there and on Air, and none from Dlvl 10, where he had had 165
/// seventeen seconds before.
#[test]
fn no_life_begins_again_poor_on_a_plane_that_had_a_better_save() {
    // On Dlvl `depth`, or on a plane or in Gehennom, with so many HP of its own under a xorn's and so many charges for another body.
    let stood = |(dn, dl, depth): (u8, u8, i16), turn: i64, own: i32, charges: i16| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let hero = format!(r#""hero":{{"x":20,"y":8,"dn":{dn},"dl":{dl},"dep":{depth}}}"#);
        s.take(view(turn, &hero));
        (s.hero.hp, s.hero.hp_max, s.hero.xl) = (40, 40, 20);
        (s.hero.form, s.hero.under) = (Some(Form::Xorn), Some((own, 170)));
        s.amulet_at = Some(50);
        s.reached.extend([Goal::Invocation, Goal::Amulet]);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        s.pack.items.push(Item {
            spe: charges,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        });
        s
    };
    let doom = |level: u8| (0, level, i16::from(level));
    let plane = |depth: i16| (7, (6 + depth) as u8, depth);
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    // Which of the saves the next life begins from, the first being the oldest, after so many that ended where `died` stands and began from the last.
    let lasting = |each: Duration, lives: u32, died: &State, saves: &[&State]| {
        let last = PointId(saves.len() as u32);
        let line = |n| {
            let mut line = game(died.clone(), 1, 1);
            line.origin = Origin::Restored {
                point: last,
                after: None,
            };
            line.ended = Some(each);
            (GameId(n), line)
        };
        let ids = (1..).map(PointId);
        let run = Archive {
            now: Duration::from_secs(400),
            dice: 0,
            seats: 1,
            start: None,
            games: (1..=lives).map(line).collect(),
            points: ids.zip(saves.iter().map(|s| point(s))).collect(),
        };
        race(&NO_WISHSCUM).restore(&run, GameId(lives)).expect("a save").point.0
    };
    let after = |lives: u32, died: &State, saves: &[&State]| lasting(Duration::from_secs(30), lives, died, saves);
    let begins = |died: &State, saves: &[&State]| after(1, died, saves);
    let whole = stood(doom(10), 1000, 165, 0);
    let worn = stood(doom(3), 1100, 4, 0);
    let earth = stood(plane(-1), 1200, 4, 0);
    let air = stood(plane(-2), 1250, 12, 0);
    assert_eq!(begins(&earth, &[&whole, &worn, &earth]), 1);
    assert_eq!(begins(&air, &[&whole, &worn, &earth, &air]), 1);
    assert_eq!(begins(&worn, &[&whole, &worn]), 2, "not before it was on a plane");
    assert_eq!(begins(&earth, &[&worn, &earth]), 2, "no better one");
    let water = stood(plane(-4), 1300, 4, 0);
    assert_eq!(begins(&water, &[&whole, &earth, &water]), 3, "past Air it goes on");
    let charged = stood(plane(-1), 1200, 4, 1);
    assert_eq!(begins(&charged, &[&whole, &charged]), 2, "a body in hand");
    let filled = stood(doom(4), 1080, 10, 1);
    assert_eq!(
        begins(&earth, &[&filled, &worn, &earth]),
        1,
        "back to one with a body in hand"
    );
    let some = stood(plane(-1), 1200, 40, 0);
    assert_eq!(begins(&some, &[&whole, &some]), 2, "some HP");
    let less = stood(doom(5), 1050, 70, 0);
    assert_eq!(begins(&earth, &[&whole, &less, &earth]), 1, "the one with more HP");
    // Nobody who was out of Gehennom goes back into it, however whole he was there, nor once the better save has cost some lives.
    let mut valley = stood((1, 1, 27), 500, 170, 20);
    valley.pack.items.push(item(Kind::POT_GAIN_LEVEL, 4, Bless::Cursed));
    assert_eq!(begins(&earth, &[&valley, &earth]), 2, "into Gehennom");
    let deep = stood(doom(25), 600, 100, 0);
    assert_eq!(begins(&earth, &[&valley, &deep, &earth]), 2);
    for lives in 1..12 {
        assert_eq!(after(lives, &earth, &[&valley, &deep]), 2, "{lives} lives lost");
    }
    // Once a life has ended on Air none begins there, however whole: six heroes of one round were lost on it with a good save on Earth or just below.
    let (hale, strong) = (stood(plane(-1), 1200, 120, 0), stood(plane(-2), 1250, 120, 0));
    for last in [&strong, &air] {
        assert_eq!(begins(last, &[&whole, &hale, last]), 2, "to Earth");
        assert_eq!(begins(last, &[&whole, &charged, last]), 2, "a body in hand there");
        assert_eq!(begins(last, &[&whole, &earth, last]), 1, "past a poor one there");
        assert_eq!(after(4, last, &[&whole, &earth, last]), 1, "after more lives");
        assert_eq!(begins(last, &[&worn, &earth, last]), 3, "nothing good below");
        assert_eq!(begins(last, &[&valley, last]), 2, "into Gehennom");
    }
    let fire = stood(plane(-3), 1300, 120, 0);
    assert_eq!(begins(&fire, &[&whole, &hale, &strong]), 3, "past Air from there");
    // With none that good below it is left after three lives, whatever it holds, for one that is not poor: neither for a poor one nor into Gehennom.
    for own in [120, 12] {
        let rich = stood(plane(-2), 1250, own, 15);
        assert_eq!(after(2, &rich, &[&valley, &worn, &some, &rich]), 4, "two lives");
        assert_eq!(after(3, &rich, &[&valley, &worn, &some, &rich]), 3, "three");
        for lives in 3..5 {
            assert_eq!(after(lives, &rich, &[&valley, &worn, &earth, &rich]), 4, "poor below");
            assert_eq!(after(lives, &rich, &[&valley, &rich]), 2, "one in Gehennom");
            assert_eq!(after(lives, &rich, &[&rich]), 1, "no other");
        }
    }
    // Nobody who is out of Gehennom goes back to before that, however often a poor save from after it came to nothing: neither into it nor to the Castle.
    let mut castle = stood(doom(26), 300, 170, 20);
    castle.pack.items.remove(0);
    castle.reached.remove(&Goal::Amulet);
    for last in [&worn, &earth, &air] {
        for lives in [1, 6, 7, 12, 13, 30] {
            assert_eq!(after(lives, last, &[&castle, &valley, last]), 3, "{lives} lives lost");
        }
        assert_eq!(after(1, &valley, &[&castle, &valley]), 2, "who is not out yet");
    }
    // But for one whose every life there ends at once: a Valkyrie began 5,100 between two sharks in the moat.
    let moat = stood(doom(26), 700, 20, 0);
    for (lives, from) in [(5, 2), (30, 1)] {
        assert_eq!(
            lasting(Duration::from_millis(50), lives, &moat, &[&valley, &moat]),
            from,
            "{lives}"
        );
    }
    // One with no way through Earth's rock goes after an older one that has one, once a life ended there for want of it: a nymph took a Samurai's ring of
    // polymorph, and he began 134 lives after that.
    let winged = |at, turn| {
        let mut s = stood(at, turn, 120, 0);
        s.hero.form = Some(Form::Vampire);
        s
    };
    let (robbed, rock) = (winged(doom(1), 1100), winged(plane(-1), 1200));
    assert_eq!(begins(&rock, &[&whole, &robbed, &rock]), 1);
    assert_eq!(begins(&robbed, &[&whole, &robbed]), 2, "not before one ended there");
    assert_eq!(begins(&rock, &[&valley, &robbed]), 2, "nor into Gehennom");
    let mut digs = robbed.clone();
    digs.pack.items.push(item(Kind::PICK_AXE, 1, Bless::Uncursed));
    assert_eq!(begins(&rock, &[&whole, &digs]), 2, "it digs");
    // On Fire one with few HP in its body goes after one from there with more, and only after three lives after a good one from before that plane.
    let body = |turn: i64, hp: i32| {
        let mut s = stood(plane(-3), turn, 11, 0);
        s.hero.hp = hp;
        s
    };
    let (came, shut) = (body(1300, 78), body(1380, 35));
    assert_eq!(begins(&shut, &[&whole, &hale, &came, &shut]), 3, "as it came there");
    assert_eq!(begins(&shut, &[&whole, &hale, &shut]), 3, "two planes to cross again");
    assert_eq!(after(2, &shut, &[&whole, &shut]), 2, "a long way back");
    assert_eq!(begins(&shut, &[&valley, &worn, &shut]), 3, "no good one");
    for lives in 3..5 {
        assert_eq!(after(lives, &shut, &[&whole, &hale, &came, &shut]), 3);
        assert_eq!(after(lives, &shut, &[&whole, &hale, &shut]), 2, "to Earth");
        assert_eq!(after(lives, &shut, &[&whole, &shut]), 1, "to Dlvl 10");
    }
    // One with its head clear goes before a stunned one from a few turns later, on the same plane or below Earth, and not over a plane.
    let reels = |depth: i16, turn: i64| {
        let mut s = stood(plane(depth), turn, 120, 0);
        s.hero.conditions = Conditions::STUNNED;
        s
    };
    let (soon, clear) = (reels(-1, 1230), stood(plane(-1), 1230, 120, 0));
    assert_eq!(
        begins(&hale, &[&whole, &clear, &hale]),
        2,
        "both clear, fewer lives lost from it"
    );
    assert_eq!(begins(&hale, &[&whole, &soon, &hale]), 3, "stunned");
    assert_eq!(begins(&hale, &[&whole, &reels(-1, 1270), &hale]), 2, "long after");
    let below = stood(doom(1), 1210, 120, 0);
    assert_eq!(begins(&soon, &[&below, &soon]), 1, "from below Earth");
    assert_eq!(begins(&soon, &[&soon]), 1, "no other");
    for depth in [-3, -4] {
        let (before, at) = (stood(plane(depth + 1), 1290, 120, 0), reels(depth, 1300));
        assert_eq!(begins(&at, &[&before, &at]), 2, "a plane to cross again");
    }
    // A blind one on Earth goes after an older one that sees, there or on the first levels, unless that is a poor one.
    let blind = |form| {
        let mut s = stood(plane(-1), 1400, 120, 0);
        (s.hero.conditions, s.hero.form) = (Conditions::BLIND, Some(form));
        s
    };
    let gropes = blind(Form::Xorn);
    assert_eq!(begins(&gropes, &[&below, &gropes]), 1, "from Dlvl 1");
    assert_eq!(begins(&gropes, &[&below, &hale, &gropes]), 2, "from Earth");
    assert_eq!(begins(&gropes, &[&whole, &gropes]), 2, "not from Dlvl 10");
    assert_eq!(begins(&gropes, &[&worn, &gropes]), 2, "nor from a poor one");
    let mut air = blind(Form::Air);
    air.pack.items.push(item(Kind::PICK_AXE, 1, Bless::Uncursed));
    assert_eq!(begins(&air, &[&below, &air]), 2, "it has no eyes");
}

/// Of 99 lives on the Planes 20 began stunned, with no new body to be had till that was over.
#[test]
fn a_stunned_hero_has_no_body_of_its_choice_and_no_second_save_on_a_plane() {
    let reels = |ruleset, conditions| {
        let mut s = State {
            ruleset,
            ..State::default()
        };
        s.hero.conditions = conditions;
        s.reels()
    };
    assert!(reels(&NO_WISHSCUM, Conditions::STUNNED));
    assert!(!reels(&NO_WISHSCUM, Conditions::default()));
    assert!(
        !reels(&NO_WISHSCUM, Conditions::CONFUSED),
        "a muddled one says into what"
    );
    assert!(
        !reels(&ANY, Conditions::STUNNED),
        "by the other rules it plays as before"
    );

    let secs = Duration::from_secs;
    let at = |depth: i16, turn: i64, conditions| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let hero = format!(r#""hero":{{"x":20,"y":8,"dn":7,"dl":{},"dep":{depth}}}"#, 6 + depth);
        s.take(view(turn, &hero));
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.conditions) = (100, 100, 20, conditions);
        s.reached.extend([Goal::Invocation, Goal::Amulet]);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        s
    };
    // A life that began on the plane `from`, and the next turn of it some seconds later.
    let kept = |from: i16, to: i16, conditions| {
        let mut before = at(from, 1000, Conditions::default());
        before.course = Course::begun(&before, secs(1), 0);
        let mut after = at(to, 1010, conditions);
        after.course = before.course.clone();
        nethack::race::watch::note(&before, &mut after, secs(60)).is_some()
    };
    for depth in [-1, -2, -3, -4] {
        assert!(kept(depth, depth, Conditions::default()), "a clear head on {depth}");
        assert!(!kept(depth, depth, Conditions::STUNNED), "stunned on {depth}");
    }
    assert!(kept(-1, -2, Conditions::STUNNED), "the first one on a plane");
}

/// A Tourist with a Luck of -1 zapped the Castle's wand with a soldier near him, and more than half of his lives lost the wish for it. The point is over in some
/// hundred turns, which he has once nobody comes to him. Nothing is to be waited for where Luck is worse, or a stone may hold it.
#[test]
fn a_hero_whose_luck_is_soon_mended_fights_before_he_wishes() {
    let fights = |luck, x, stone: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let land = (9..=19).map(|x| format!("[{},{FLOOR}]", Square::new(x, 9).cell()));
        let land = land.collect::<Vec<_>>().join(",");
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{{"x":9,"y":9,"dn":0,"dl":26}},"land":[{land}]"#),
        ));
        s.view.monsters.push(Monster {
            species: Species::named("soldier"),
            name: "soldier".to_owned(),
            glyph: '@',
            at: Square::new(x, 9),
            mood: Mood::Hostile,
            still: false,
        });
        s.hero.favor.luck = luck;
        if stone {
            s.pack.items.push(Item {
                name: "a gray stone".to_owned(),
                ..item(Kind::LOADSTONE, 1, Bless::Uncursed)
            });
        }
        s.fights_first()
    };
    assert_eq!([10, 12, 17].map(|x| fights(-1, x, false)), [true, true, false]);
    assert_eq!([0, -2, -5].map(|luck| fights(luck, 10, false)), [false; 3]);
    assert!(!fights(-1, 10, true));
}

/// The Wizard stole a Knight's Bell and Candelabrum. He got the Bell back, left the other on the floor and went to the square 43 times without it: the Bell
/// was with a thief, so nobody asked for the Candelabrum, and once it was back the save before lacked both.
#[test]
fn each_relic_that_is_stolen_or_left_is_asked_for_by_itself() {
    const BOTH: [Kind; 2] = [Kind::BELL_OF_OPENING, Kind::CANDELABRUM_OF_INVOCATION];
    const WIZARD: Species = Species::WIZARD_OF_YENDOR;
    let there = Place::new(Branch::Gehennom, 13);
    let spot = Spot {
        place: there,
        at: Square::new(22, 5),
    };
    let holds = |relics: &[Kind], turn| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 13, turn);
        (s.hero.place, s.hero.at) = (there, spot.at);
        s.reached.extend([Goal::Bell, Goal::Candelabrum]);
        let rite = [(Kind::WAX_CANDLE, 7), (Kind::SCR_CHARGING, 1)];
        s.pack.items.extend(rite.map(|(k, n)| item(k, n, Bless::Blessed)));
        let relics = relics.iter().map(|k| Item {
            spe: 7,
            ..item(*k, 1, Bless::Uncursed)
        });
        s.pack.items.extend(relics);
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let thief = |relic| Holder {
        relic,
        species: WIZARD,
        at: spot,
        stolen: true,
        dead: false,
    };
    let ends = |after: &State| {
        let why = nethack::race::watch::ends(&holds(&BOTH, 9000), after, true, Duration::from_secs(9));
        why.unwrap_or_default()
    };
    let mut robbed = holds(&[], 9001);
    robbed.legs.holders = vec![thief(BOTH[0])];
    assert!(ends(&robbed).contains("Candelabrum"), "{}", ends(&robbed));
    robbed.legs.holders.push(thief(BOTH[1]));
    assert_eq!((ends(&robbed), robbed.bereft()), (String::new(), None));
    // Without them for so long it is given up.
    robbed.legs.robbed_at = Some(9001);
    robbed.hero.turn = 9301;
    assert_eq!(robbed.bereft(), None);
    robbed.hero.turn = 9302;
    assert!(robbed.bereft().is_some() && !ends(&robbed).is_empty());
    (robbed.legs.robbed_at, robbed.hero.turn) = (None, 9001);
    // He fell, and may have had them on him. They lay nowhere there, and another of him may have them while he is about.
    robbed.kills.push(Kill {
        species: WIZARD,
        turn: 9000,
        at: spot,
    });
    assert_eq!(robbed.bereft(), None);
    robbed.legs.book.searched.push(spot);
    assert!(robbed.bereft().is_some() && !ends(&robbed).is_empty());
    robbed.sighted.push(Sighting {
        species: WIZARD,
        turn: 8990,
        at: spot,
        peaceful: false,
    });
    assert_eq!((ends(&robbed), robbed.bereft()), (String::new(), None));
    // The Bell is back, and nobody has the other.
    let left = holds(&BOTH[..1], 9100);
    assert!(
        left.unready_for_ritual()
            .is_some_and(|what| what.contains("Candelabrum"))
    );
    assert_eq!(holds(&BOTH, 9100).bereft(), None);
    // The next life begins where he has both, though that is the older save.
    let point = |s: State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s),
    };
    let run = Archive {
        now: Duration::from_secs(60),
        dice: 0,
        seats: 1,
        start: None,
        games: BTreeMap::from([(GameId(1), game(left.clone(), 1, 1))]),
        points: BTreeMap::from([(PointId(1), point(holds(&BOTH, 9000))), (PointId(2), point(left))]),
    };
    let next = race(&NO_WISHSCUM).restore(&run, GameId(1)).expect("a save");
    assert_eq!(next.point, PointId(1));
    // "Someone" is the Wizard, if he was about just now.
    for (seen, his) in [(9000, true), (8000, false)] {
        let mut s = holds(&BOTH, 9001);
        s.sighted.push(Sighting {
            species: WIZARD,
            turn: seen,
            at: spot,
            peaceful: false,
        });
        let what = "a greased candelabrum (0 of 7 candles attached)";
        assert_eq!(s.unseen_thief(what), his.then_some(WIZARD));
        assert_eq!(s.unseen_thief("a greased wand of digging"), None);
    }
}

/// An Archeologist began 136 lives from saves of a part of a maze that lava shuts off, and none from those before it. Two in a row that end so are enough,
/// and a save that such a life made is no other. But nobody goes back to before a wish for it, and a death may come from other dice.
#[test]
fn an_end_that_comes_again_sends_a_hero_to_a_save_from_before_it() {
    let stood = |goals: &[Goal], turn, wishes| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 13, turn);
        s.hero.place = Place::new(Branch::Doom, 8);
        s.hero.wishes = wishes;
        s.reached.extend(goals.iter().copied());
        // Whoever holds it goes on no trip.
        let vlads = item(Kind::CANDELABRUM_OF_INVOCATION, 1, Bless::Uncursed);
        s.pack.items.push(vlads);
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let point = |game, s: &State| Point {
        game: GameId(game),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    const FAR: [Goal; 4] = [Goal::Xl, Goal::Bell, Goal::Wand, Goal::Castle];
    let race = race(&NO_WISHSCUM);
    let after = |end: End, wishes, secs| {
        let (before, there) = (stood(&[], 8000, 0), stood(&FAR, 9000, wishes));
        let mut run = Archive {
            now: Duration::from_secs(600),
            dice: 0,
            seats: 1,
            start: None,
            games: BTreeMap::from([(GameId(1), game(there.clone(), 1, 1))]),
            points: BTreeMap::from([(PointId(1), point(1, &before)), (PointId(2), point(1, &there))]),
        };
        let mut from = vec![2];
        for n in 2..=5 {
            let mut line = game(there.clone(), 1, 1);
            line.origin = Origin::Restored {
                point: PointId(from[from.len() - 1]),
                after: None,
            };
            line.born = run.now;
            run.now += Duration::from_secs(secs);
            line.ended = Some(run.now);
            line.end = Some(end.clone());
            run.games.insert(GameId(n), line);
            if n == 2 {
                run.points.insert(PointId(3), point(2, &stood(&FAR, 9100, wishes)));
            }
            from.push(race.restore(&run, GameId(n)).expect("a save").point.0);
        }
        from
    };
    let begins = |end: End, wishes| after(end, wishes, 30);
    let shut = || End::Restore("shut in for good".to_owned());
    let back = begins(shut(), 0);
    assert_eq!(back[3..], [1, 1], "{back:?}");
    assert!(!back[..3].contains(&1), "{back:?}");
    assert!(!begins(shut(), 1).contains(&1));
    assert!(!begins(End::Died("killed by a soldier".to_owned()), 0).contains(&1));
    // Stone comes again where it comes at once.
    let stone = || End::Restore("turning to stone with no cure at hand".to_owned());
    assert!(after(stone(), 0, 2).contains(&1));
    assert!(!after(stone(), 0, 30).contains(&1));
}

/// On the climb with the Amulet a crowd often stands where the hero comes up. A save is due on that level all the same once it is calm, and
/// not a second one, nor one further down.
#[test]
fn a_climb_is_saved_once_it_is_calm() {
    let secs = Duration::from_secs;
    let at = |dl, turn, crowd: u8| {
        let mut s = state((4, [true; 4], dl, 0, 100, false));
        s.ruleset = &NO_WISHSCUM;
        s.found.wished = true;
        s.hero.turn = turn;
        s.hero.at = Square::new(20, 5);
        s.course = Course::begun(&s, secs(1), 0);
        s.view.monsters = (0..crowd)
            .map(|n| Monster {
                species: Species::named("goblin"),
                name: "goblin".to_owned(),
                glyph: 'o',
                at: Square::new(19 + n, 6),
                mood: Mood::Hostile,
                still: false,
            })
            .collect();
        s
    };
    let go = |from: &State, dl, turn, crowd, now| {
        let mut to = at(dl, turn, crowd);
        to.course = from.course.clone();
        let offer = nethack::race::watch::note(from, &mut to, secs(now));
        (to, offer.is_some())
    };
    let below = at(12, 100, 0);
    let (mobbed, saved) = go(&below, 11, 101, 3, 5);
    assert!(!saved, "in a crowd");
    let (calm, saved) = go(&mobbed, 11, 140, 0, 6);
    assert!(saved, "once it is calm");
    assert!(!go(&calm, 11, 160, 0, 8).1, "a second one on the level");
}

/// In a maze of Gehennom a river of lava parts it from the stairs up, which wings get over and feet do not.
#[test]
fn lava_parts_an_arch_lich_from_the_stairs_up() {
    let up = Square::new(10, 9);
    let stands = |between: u8, form: Form, held: &[Item]| {
        let row = |x: u8| if x == 15 { between } else { 19 };
        let land: Vec<String> = (10..21)
            .map(|x| format!("[{},{}]", Square::new(x, 9).cell(), row(x)))
            .collect();
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let rest = format!(
            r#""whole":1,"hero":{{"x":20,"y":9,"dn":1,"dl":12,"dep":40}},"land":[{}],"ways":[{{"i":{},"up":1}}]"#,
            land.join(","),
            up.cell()
        );
        s.read(Answer {
            outcome: Outcome::Done,
            view: View::default(),
            rows: vec![view(5, &rest)],
        });
        s.hero.form = Some(form);
        s.pack.items.extend_from_slice(held);
        s
    };
    let parted = |between: u8, form: Form| climb::parted(&stands(between, form, &[]));
    let (rock, lava, floor) = (0, 40, 19);
    assert!(parted(lava, Form::Lich));
    assert!(!parted(floor, Form::Lich), "on foot as well");
    assert!(!parted(rock, Form::Lich), "nor do wings get there");
    // With nothing to change or lift it the last potion is the way up.
    let one = |kind| {
        let mut one = item(kind, 1, Bless::Uncursed);
        one.letter = Some('a');
        one
    };
    let wand = |spe| {
        let mut wand = one(Kind::WAN_POLYMORPH);
        wand.spe = spe;
        wand
    };
    let marooned = |held: &[Item]| climb::marooned(&stands(lava, Form::Lich, held));
    assert!(marooned(&[]) && marooned(&[wand(0)]));
    assert!(!marooned(&[wand(1)]), "a charge");
    assert!(!marooned(&[wand(0), one(Kind::SCR_CHARGING)]), "a scroll for one");
    let inks = [wand(0), one(Kind::MAGIC_MARKER), one(Kind::SCR_BLANK_PAPER)];
    assert!(!marooned(&inks), "ink and paper for that");
    assert!(marooned(&inks[..2]), "ink alone");
    let rings = [one(Kind::RIN_POLYMORPH_CONTROL), one(Kind::RIN_POLYMORPH)];
    assert!(!marooned(&rings), "both rings");
    assert!(marooned(&rings[1..]), "the one without the other");
    assert!(!marooned(&[one(Kind::RIN_LEVITATION)]), "a ring that lifts it");
    assert!(!climb::marooned(&stands(floor, Form::Lich, &[])), "a way on foot");
    assert!(
        !climb::marooned(&stands(lava, Form::Xorn, &[])),
        "a way through the rock"
    );
}

/// Two Wizards and a Healer went round and round over the five levels that Vlad's Tower may rise from for minutes, and took each for looked over with most of
/// it unseen. A Monk had two squares of lava before such a part, and a wand of cold.
#[test]
fn a_level_has_gaps_where_a_walk_leads_to_what_nobody_has_seen() {
    let (wall, lava) = (1, 40);
    let place = Place::new(Branch::Gehennom, 12);
    // A hall of three squares, closed but for the east, where `there` is, and one more square of floor behind that.
    let hall = |there: Option<u8>| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let mut land = Vec::new();
        for (x, y) in (19..24).flat_map(|x| (8..11).map(move |y| (x, y))) {
            let code = match (x, y) {
                (20..=22, 9) => Some(FLOOR),
                (23, 9) => there,
                _ => Some(wall),
            };
            land.extend(code.map(|code| format!("[{},{code}]", Square::new(x, y).cell())));
        }
        if there == Some(lava) {
            land.push(format!("[{},{FLOOR}]", Square::new(24, 9).cell()));
        }
        let hero = r#"{"x":20,"y":9,"dn":1,"dl":12,"dep":40}"#;
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
        ));
        s.hero.form = Some(Form::Lich);
        s
    };
    assert!(!hall(Some(wall)).has_gaps(place), "all of it was seen");
    let mut s = hall(None);
    assert!(s.has_gaps(place) && s.gaps_at(40));
    let id = s.level().expect("the level").id.clone();
    s.found.peeked.push((id, Square::new(22, 9)));
    assert!(!s.has_gaps(place), "it was there");
    assert!(
        s.has_gaps(Place::new(Branch::Gehennom, 11)),
        "a level that it was never on"
    );
    // A map of a level rules it out for the search only where it has no such hole.
    let mut s = hall(None);
    s.found.mapped.push(place);
    assert!(!s.ruled_out("the stairs", 40));
    let mut s = hall(Some(wall));
    s.found.mapped.push(place);
    assert!(s.ruled_out("the stairs", 40));
    // Over lava it takes wings or cold.
    let mut s = hall(Some(lava));
    assert!(!s.has_gaps(place));
    let mut wand = item(Kind::WAN_COLD, 1, Bless::Uncursed);
    (wand.letter, wand.spe) = (Some('z'), 2);
    s.pack.items.push(wand);
    assert!(s.has_gaps(place));
    s.hero.form = Some(Form::Worm);
    assert!(!s.has_gaps(place), "it has no hands for that");
}

/// On one of Medusa's levels a hidden door shuts off the stairs up. A Samurai went for them on the sea's bottom, as wings seemed to lead nowhere, and
/// 65 of 66 lines of hers ended among the eels.
#[test]
fn a_hero_with_the_amulet_flies_over_medusas_sea() {
    let maps = include_str!("../src/map/published.txt");
    let drawn = maps.split("\n\n").find(|m| m.starts_with("= medusa-2 "));
    let rows = drawn
        .expect("her second level")
        .lines()
        .filter_map(|l| l.strip_prefix(':'));
    let mut land = Vec::new();
    for (y, row) in (1..).zip(rows) {
        for (x, c) in (3..).zip(row.chars()) {
            // What is hidden looks like the wall that it is in.
            let code = match c {
                '}' => 38,
                '|' | 'S' => 1,
                '-' => 2,
                '+' => 15,
                _ => 19,
            };
            // Nobody has seen its stairs.
            if ![(7, 10), (71, 11)].contains(&(x, y)) {
                land.push(format!("[{},{code}]", Square::new(x, y).cell()));
            }
        }
    }
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let hero = r#"{"x":62,"y":11,"dn":0,"dl":22,"dep":22}"#;
    let row = view(5, &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")));
    s.read(Answer {
        outcome: Outcome::Done,
        view: View::default(),
        rows: vec![row],
    });
    assert_eq!(s.dungeon.special("medusa"), Some(s.hero.place));
    s.pack.items.push(item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed));
    let form = |s: &mut State, form, x| {
        (s.hero.form, s.hero.at) = (Some(form), Square::new(x, 11));
        climb::soars(s)
    };
    assert!(!form(&mut s, Form::Xorn, 62), "without the Amulet");
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(form(&mut s, Form::Xorn, 62), "on the shore");
    assert!(!form(&mut s, Form::Xorn, 71), "in her house");
    assert!(!form(&mut s, Form::Xorn, 58), "in the water");
    assert!(!form(&mut s, Form::Xorn, 10), "beside the stairs");
    assert!(form(&mut s, Form::Vampire, 58), "on wings");
    assert!(!form(&mut s, Form::Vampire, 76), "in the wall by the sea");
    assert!(!climb::open(&s, Some(Form::Vampire)) && climb::entombed(&s));
    // What has wings and doesn't fly is in a wall, whatever its map says of the square.
    let grounded = |s: &mut State, conditions| {
        s.hero.at = Square::new(62, 11);
        s.hero.conditions = conditions;
        s.view.status = Some(Status::default());
        let is = climb::entombed(s);
        (s.view.status, s.hero.conditions) = (None, Conditions::default());
        is
    };
    assert!(grounded(&mut s, Conditions::default()));
    assert!(!grounded(&mut s, Conditions::FLYING) && !grounded(&mut s, Conditions::HELD));
    // It turns back for nothing that fell off it on the shore.
    s.hero.at = Square::new(58, 11);
    s.found.shed = Some((s.hero.place, Square::new(62, 11), vec!["+2 helmet".to_owned()]));
    assert!(!s.nears_shed());
    s.hero.at = Square::new(61, 11);
    assert!(s.nears_shed(), "beside it");
    // Nor is it a bat there for some HP, which drops the rest into the water.
    (s.hero.at, s.view.status) = (Square::new(58, 11), Some(Status::default()));
    let wanes = |s: &mut State, hp| {
        (s.hero.hp, s.hero.hp_max) = (hp, 100);
        s.wanes()
    };
    assert!(wanes(&mut s, 40), "with nothing on");
    s.pack.items.push(Item {
        worn: Worn(4),
        ..item(Kind::HELMET, 1, Bless::Uncursed)
    });
    assert!(!wanes(&mut s, 40) && wanes(&mut s, 20));
    // Every copy that waited for the ring beside her died: on the shore others wait anew.
    s.pack.items.push(item(Kind::RIN_POLYMORPH, 1, Bless::Uncursed));
    let failed = |s: &mut State, x| {
        let at = Square::new(x, 11);
        (s.found.stiff, s.found.stiff_at) = (
            s.hero.turn,
            Some(Spot {
                place: s.hero.place,
                at,
            }),
        );
        s.molts()
    };
    assert!(failed(&mut s, 71), "by her stairs");
    // So a xorn in her house goes to the strip of land before it, and not under the sea.
    form(&mut s, Form::Xorn, 71);
    let land = climb::landing(&s).expect("dry land");
    assert_eq!(land.x, 62);
    s.hero.at = land;
    assert_eq!((climb::landing(&s), climb::soars(&s)), (None, true));
    form(&mut s, Form::Xorn, 20);
    assert_eq!(climb::landing(&s), None, "near the stairs");
    form(&mut s, Form::Vampire, 58);
    assert_eq!(climb::landing(&s), None, "on wings");
    form(&mut s, Form::Vampire, 62);
    assert!(!failed(&mut s, 61), "on the shore itself");
    // A boulder on the stairs themselves is for the last step.
    let (up, boulder) = (Square::new(7, 10), Kind::BOULDER.0);
    let cell = up.cell();
    s.take(view(
        6,
        &format!(r#""hero":{hero},"land":[[{cell},19]],"ways":[{{"i":{cell},"up":1}}],"top":[[{cell},{boulder}]]"#),
    ));
    assert_eq!(s.boulders(), [up]);
    assert!(form(&mut s, Form::Xorn, 62) && !climb::open(&s, Some(Form::Vampire)));
    s.hero.conditions = Conditions::FLYING;
    assert!(form(&mut s, Form::Vampire, 14) && !form(&mut s, Form::Vampire, 8));
    // The ring may ask for the next body halfway over: wings are all that bears it there.
    form(&mut s, Form::Vampire, 58);
    assert_eq!(shape::asked_for(&s), Form::Vampire);
    s.hero.conditions = Conditions::default();
    form(&mut s, Form::Xorn, 58);
    assert_eq!(shape::asked_for(&s), Form::Xorn);
    (s.hero.form, s.hero.at) = (None, Square::new(62, 11));
    assert_eq!(shape::asked_for(&s), Form::Xorn);
    s.pack.items.retain(|i| i.kind != Kind::AMULET_OF_YENDOR);
    assert!(!failed(&mut s, 71), "on the way down");
    form(&mut s, Form::Xorn, 71);
    assert_eq!(climb::landing(&s), None);
}

/// What a hero on the Castle's bank sees: the moat, the walls and the bank, but for one square of a corridor.
fn castle_seen() -> String {
    let maps = include_str!("../src/map/published.txt");
    let drawn = maps.split("\n\n").find(|m| m.starts_with("= castle "));
    let rows = drawn.expect("the Castle").lines().filter_map(|l| l.strip_prefix(':'));
    let mut land = Vec::new();
    for (y, row) in (3..).zip(rows) {
        for (x, c) in (9..).zip(row.chars()) {
            // What is hidden looks like the wall that it is in.
            let code = match c {
                '}' => 38,
                '|' | 'S' => 1,
                '-' => 2,
                '.' => 19,
                _ => continue,
            };
            // He sees the moat, the walls and the bank.
            if x < 40 && Square::new(x, y) != Square::new(43, 16) {
                land.push(format!("[{},{code}]", Square::new(x, y).cell()));
            }
        }
    }
    land.join(",")
}

/// Reads a row of a hero on that bank.
fn on_the_bank(s: &mut State, turn: i64, rest: &str) {
    let hero = r#"{"x":10,"y":11,"dn":0,"dl":27,"dep":27}"#;
    s.read(Answer {
        outcome: Outcome::Done,
        view: View::default(),
        rows: vec![view(turn, &format!(r#""hero":{hero},{rest}"#))],
    });
}

/// A boulder lay on the Castle's bridge, the game still drew the moat there, and a Priest took the bridge for broken down: 51 sets of copies for a way in
/// came to nothing.
#[test]
fn what_shows_a_thing_in_the_moat_is_the_bridge_let_down() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    on_the_bank(&mut s, 5, &format!(r#""land":[{}]"#, castle_seen()));
    let (span, gate, moat) = (Square::new(14, 11), Square::new(15, 11), Square::new(14, 10));
    let ground = |s: &State, at| s.level().expect("the Castle").terrain(at);
    let wet = |s: &State, at| matches!(ground(s, at), Terrain::Water | Terrain::Raised);
    assert!(wet(&s, span), "raised it looks like the moat");
    let (boulder, axe) = (Kind::BOULDER.0, Kind::BATTLE_AXE.0);
    for thing in [boulder, axe] {
        let mut s = s.clone();
        let rest = format!(
            r#""land":[[{},{FLOOR}]],"top":[[{},{thing}],[{},{thing}]]"#,
            gate.cell(),
            span.cell(),
            moat.cell()
        );
        on_the_bank(&mut s, 6, &rest);
        assert_eq!(ground(&s, span), Terrain::Floor, "{thing}");
        assert!(wet(&s, moat), "no bridge is there");
        // Raised again it shows bare.
        on_the_bank(
            &mut s,
            7,
            &format!(r#""land":[[{},38]],"top":[[{},0]]"#, span.cell(), span.cell()),
        );
        assert!(wet(&s, span));
    }
}

/// A copy told of a wall in the corridor that leads to the Castle's last tower, where NetHack's own map has floor. The hero believed it, and no copy found a
/// way there for ten minutes.
#[test]
fn no_copy_walls_up_a_corridor_of_the_castle() {
    let shut = Square::new(43, 16);
    let read = |s: &mut State, turn, land: &str| on_the_bank(s, turn, &format!(r#""land":[{land}]"#));
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    read(&mut s, 5, &castle_seen());
    assert_eq!(s.dungeon.special("castle"), Some(s.hero.place));
    let there = |s: &State| s.level().expect("the Castle").terrain(shut);
    assert_eq!(there(&s), Terrain::Floor, "by the map");
    let mut copy = s.clone();
    let wall = Square::new(43, 17);
    read(&mut copy, 6, &format!("[{},1],[{},2]", shut.cell(), wall.cell()));
    assert_eq!(there(&copy), Terrain::Wall, "it saw one itself");
    Arc::make_mut(&mut s.dungeon).hear(&copy.dungeon);
    assert_eq!(there(&s), Terrain::Floor, "and he goes by the map");
    let level = s.level().expect("the Castle");
    assert_eq!(level.terrain(wall), Terrain::Wall, "a true one");

    // A kick sent the wand out of its chest, and a Ranger took it up among other things and besieged its tower for 538 s.
    let wand = |id, letter, kind: Option<Kind>| Item {
        id,
        letter: Some(letter),
        kind: kind.unwrap_or(Kind::unknown(Class::Wand)),
        ..item(Kind::WAN_SLEEP, 1, Bless::Uncursed)
    };
    s.pack.items = vec![
        wand(11, 'k', None),
        wand(82, 'm', None),
        wand(141, 'B', None),
        wand(150, 'C', Some(Kind::WAN_SLEEP)),
    ];
    s.found.bridge.brought = vec![11];
    let next = |s: &State| s.unproven().map(|i| i.id);
    assert_eq!(next(&s), None, "its chest may hold the wand yet");
    s.found.bridge.robbed = true;
    assert_eq!(next(&s), Some(141));
    assert_eq!(s.past_saving(), None);
    s.found.bridge.guessed.push(141);
    assert_eq!(next(&s), Some(82));
    s.found.bridge.guessed.push(82);
    assert!(next(&s).is_none() && s.past_saving().is_some());
}

/// Taken while blind the Castle's wand is another thing by its number once the hero sees it, and has its letter still.
#[test]
fn the_castles_wand_is_known_again_by_its_letter() {
    let unknown = Kind::unknown(Class::Wand);
    let holds = |id, letter| {
        let mut s = State::default();
        s.pack.items.push(Item {
            id,
            letter: Some(letter),
            ..item(unknown, 1, Bless::Uncursed)
        });
        s
    };
    let next = |before: &State, id, letter| {
        let mut s = holds(id, letter);
        s.found = before.found.clone();
        s.keeps_wand(before);
        s
    };
    let mut blind = holds(96, 'G');
    blind.found.bridge.wand = Some(96);
    blind.keeps_wand(&State::default());
    let sees = next(&blind, 97, 'G');
    assert_eq!(sees.granter().map(|i| i.id), Some(97));
    let other = next(&blind, 98, 'H');
    assert!(other.granter().is_none(), "another letter");
    assert!(next(&other, 99, 'G').granter().is_none(), "one that came later");
}

/// A hero with the Amulet on a level of Gehennom, with Orcus' town on the thirteenth and so many cursed potions of gain level.
fn below_the_town(level: u8, potions: u32) -> State {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, level);
    s.found.town = Some(13);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    if potions > 0 {
        s.pack.items.push(item(Kind::POT_GAIN_LEVEL, potions, Bless::Cursed));
    }
    s
}

/// The last potion takes a hero with the Amulet over Orcus' town, and is no use on the level below it, where he may have followed.
#[test]
fn the_last_potion_is_for_the_town_of_orcus() {
    assert!(!climb::flees(&below_the_town(14, 1)), "below it");
    assert!(climb::flees(&below_the_town(13, 1)), "in it, whoever is in sight");
    assert!(!climb::flees(&below_the_town(13, 0)), "with none left");
    let mut s = below_the_town(20, 1);
    assert!(climb::spares(&s), "where the Amulet was lifted");
    s.course.fruitless = Some((s.hero.place, 4));
    assert!(climb::spares(&s), "with four lives lost there");
    s.course.fruitless = Some((s.hero.place, 5));
    assert!(!climb::spares(&s), "where life after life comes to nothing");
    s.hero.place.level = 19;
    assert!(climb::spares(&s), "on another level");
    assert!(!climb::spares(&below_the_town(20, 2)), "one of two");
    let spares = |sets: &[(bool, u64)]| {
        let mut s = below_the_town(20, 1);
        for (lived, secs) in sets {
            let took = Duration::from_secs(*secs);
            s.course.fares(Fared { lived: *lived, took });
        }
        climb::spares(&s)
    };
    assert!(spares(&[(false, 1); 7]), "after seven sets of which nobody lived");
    assert!(!spares(&[(false, 1); 8]), "after eight");
    assert!(!spares(&[(false, 6); 4]), "a long one counts for two");
    assert!(
        spares(&[[(false, 1); 7].as_slice(), &[(true, 9)], &[(false, 1); 7]].concat()),
        "one lived between"
    );
}

/// A Samurai stood on one level for 170 s with his last potion kept for the town, life after life.
#[test]
fn a_hero_that_gets_no_further_below_the_town_drinks_its_potion() {
    let stuck = |level, potions, lives, sets| {
        let mut s = below_the_town(level, potions);
        s.course.fruitless = Some((s.hero.place, lives));
        s.course.vain = sets;
        climb::flees(&s)
    };
    assert!(stuck(17, 1, 3, 0), "after three lives");
    assert!(!stuck(17, 1, 2, 3), "the last one stays after sets in vain");
    assert!(stuck(17, 2, 0, 3), "and one of two goes");
    assert!(!stuck(14, 1, 3, 0), "right below the town the last one stays");
    assert!(stuck(14, 2, 3, 0), "and one of two goes there too");
}

/// A Ranger's last potion took him over the town, and he died above it with no save there, as somebody stood beside him.
#[test]
fn the_way_over_the_town_is_saved_at_once() {
    let secs = Duration::from_secs;
    let at = |level, turn| {
        let mut s = below_the_town(level, 0);
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 13, turn);
        s.hero.deeds.insert(Deed::Invoked);
        s.hero.at = Square::new(20, 5);
        s.course = Course::begun(&s, secs(1), 0);
        s.view.monsters = vec![Monster {
            species: Species::named("goblin"),
            name: "goblin".to_owned(),
            glyph: 'o',
            at: Square::new(19, 6),
            mood: Mood::Hostile,
            still: false,
        }];
        s
    };
    let kept = |from, to| {
        let (before, mut after) = (at(from, 100), at(to, 101));
        after.course = before.course.clone();
        nethack::race::watch::note(&before, &mut after, Duration::from_millis(1100)).is_some()
    };
    assert!(kept(13, 12), "over the town");
    assert!(!kept(18, 17), "one level like another");
}

/// Below Orcus' town the last potion is worth more than some levels, and to be past the town more than both.
#[test]
fn a_climb_goes_on_from_where_it_had_its_potion() {
    let up = |level, potions| below_the_town(level, potions).rank();
    assert!(up(21, 1) > up(13, 0), "the potion before eight levels");
    assert!(up(12, 0) > up(14, 1), "the town behind it before the potion");
    // One that drank it as nothing else led on is not called back for it.
    let mut drank = below_the_town(16, 0);
    assert!(drank.rank() < up(17, 1));
    drank.found.drunk = true;
    assert!(drank.rank() >= up(17, 1));
}

/// A cursed bag lost a Knight's potions of gain level, and all he went back to were saves without them.
#[test]
fn a_seat_goes_back_to_where_it_had_its_potions() {
    let stood = |goals, potions| {
        let mut s = state((goals, [true; 4], 7, 0, 100, false));
        s.reached.insert(Goal::Gear);
        let rite = [(Kind::WAX_CANDLE, 7), (Kind::SCR_CHARGING, 1)];
        s.pack.items.extend(rite.map(|(k, n)| item(k, n, Bless::Blessed)));
        s.pack.items.push(item(Kind::POT_GAIN_LEVEL, potions, Bless::Cursed));
        s
    };
    let (before, mut after) = (stood(1, 57), stood(1, 5));
    nethack::race::watch::note(&before, &mut after, Duration::from_secs(9));
    let lost = nethack::race::watch::ends(&before, &after, true, Duration::from_secs(9));
    assert!(lost.is_some_and(|why| why.contains("potions")));
    let point = |s: State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s),
    };
    // The second is of before the relic, and the third of the first levels.
    let mut early = stood(1, 5);
    early.reached.remove(&Goal::Gear);
    let points = [stood(1, 57), stood(0, 57), early].map(point);
    let mut run = Archive {
        now: Duration::from_secs(10),
        dice: 0,
        seats: 1,
        start: None,
        games: BTreeMap::from([(GameId(1), game(after.clone(), 1, 2))]),
        points: (1..).map(PointId).zip(points).collect(),
    };
    let race = race(&ANY);
    assert_eq!(race.loses(&run, GameId(1), &after), None);
    let back = race.restore(&run, GameId(1)).expect("a point");
    assert_eq!(back.point, PointId(1));
    // With no such point it plays on.
    run.points.remove(&PointId(1));
    assert!(race.loses(&run, GameId(1), &after).is_some());
}

/// A Knight's 57 potions broke on the hot ground of the Sanctum. A scroll of his lay on that level too, and he was not given up: he fought on
/// with the Amulet till his time was up.
#[test]
fn a_hero_without_potions_to_rise_by_waits_only_for_those() {
    let gain = item(Kind::POT_GAIN_LEVEL, 57, Bless::Cursed);
    let scroll = item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed);
    let bag = Item {
        contents: vec![gain.clone()],
        ..item(Kind::BAG_OF_HOLDING, 1, Bless::Cursed)
    };
    let given_up = |fell: &[&Item], taken: &[&Item]| {
        let mut s = state((0, [false; 4], 12, 0, 100, false));
        s.reached.extend([Goal::Gear, Goal::Invocation]);
        s.hero.deeds.insert(Deed::Invoked);
        let thief = Species::named("green slime").expect("a species");
        s.view.monsters.push(Monster {
            species: Some(thief),
            name: "green slime".to_owned(),
            glyph: 'P',
            at: Square::new(20, 8),
            mood: Mood::Hostile,
            still: false,
        });
        let at = s.spot();
        s.dropped = fell.iter().map(|i| (at, (*i).clone())).collect();
        s.taken = taken.iter().map(|i| (thief, (*i).clone())).collect();
        s.past_saving().is_some_and(|why| why.contains("potions"))
    };
    assert!(given_up(&[], &[]));
    assert!(given_up(&[&scroll], &[&scroll]));
    assert!(!given_up(&[&scroll, &gain], &[]) && !given_up(&[], &[&gain]));
    assert!(!given_up(&[&bag], &[]) && !given_up(&[], &[&bag]));
}

/// Copies went on that had lost up to seven scrolls of charging at once, and nothing told of it. One that read or washed them has lost none.
#[test]
fn a_hero_has_lost_the_scrolls_of_charging_that_neither_filled_a_wand_nor_turned_blank() {
    let holds = |spe: i16, scrolls: &[(Kind, u32, Bless)]| {
        let mut s = State::default();
        s.reached.insert(Goal::Wand);
        s.pack.items.push(Item {
            spe,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        });
        let all = scrolls.iter().map(|(kind, count, bless)| item(*kind, *count, *bless));
        s.pack.items.extend(all);
        s
    };
    let (fill, blank, plain) = (Kind::SCR_CHARGING, Kind::SCR_BLANK_PAPER, Bless::Uncursed);
    let from = holds(3, &[(fill, 7, plain)]);
    for (now, lost) in [
        (holds(3, &[]), 7),
        (holds(3, &[(fill, 7, Bless::Cursed)]), 7),
        (holds(1, &[(fill, 5, plain)]), 2),
        (holds(0, &[(fill, 7, plain)]), 0),
        (holds(8, &[(fill, 6, plain)]), 0),
        (holds(3, &[(blank, 7, plain)]), 0),
    ] {
        assert_eq!(now.forfeits(&from), lost, "{:?}", now.pack.items);
    }
}

/// Copies read them in fights that others got out of, and fire and water took them.
#[test]
fn a_scroll_of_teleportation_counts_between_copies_from_the_wand_to_the_ritual() {
    let holds = |wand: bool, invoked: bool, scrolls: u32| {
        let mut s = State::default();
        if wand {
            s.reached.insert(Goal::Wand);
        }
        if invoked {
            s.hero.deeds.insert(Deed::Invoked);
        }
        s.pack.items.push(item(Kind::SCR_TELEPORTATION, scrolls, Bless::Cursed));
        s
    };
    for (wand, invoked, lost) in [(true, false, 2), (false, false, 0), (true, true, 0)] {
        let (from, now) = (holds(wand, invoked, 3), holds(wand, invoked, 1));
        assert_eq!(now.leaps_lost(&from), lost);
        assert_eq!(from.gear() - now.gear() > 300, lost > 0);
        assert_eq!(from.leaps_lost(&now), 0);
    }
}

/// A Monk burnt her last wand of teleportation in Gehennom with the ring of polymorph on, and stood on the Astral Plane without one for 40 minutes.
#[test]
fn the_last_thing_to_teleport_by_is_kept_for_the_astral_plane() {
    let (wand, leap, plain) = (Kind::WAN_TELEPORTATION, Kind::SCR_TELEPORTATION, Bless::Uncursed);
    let holds = |place: Place, ring: bool, amulet: bool, means: &[(Kind, i16, Bless)]| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = place;
        let rings = [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH];
        s.pack
            .items
            .extend(rings.iter().filter(|_| ring).map(|k| item(*k, 1, plain)));
        if amulet {
            s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, plain));
        }
        let means = means.iter().map(|(k, spe, bless)| Item {
            spe: *spe,
            ..item(*k, 1, *bless)
        });
        s.pack.items.extend(means);
        s
    };
    let (above, below) = (Place::new(Branch::Doom, 17), Place::new(Branch::Gehennom, 9));
    let empty = [(wand, 0, plain)];
    let two = [(wand, 0, plain), (leap, 0, plain)];
    for (place, ring, amulet, means, saves, lost) in [
        (above, false, true, &empty[..], true, 1000),
        (below, true, true, &empty, true, 1000),
        (below, false, true, &empty, false, 300),
        (above, false, false, &empty, false, 0),
        (above, false, true, &two, false, 1000),
        (above, false, true, &[(leap, 0, plain)], true, 1000),
        // Neither works.
        (
            above,
            false,
            true,
            &[(wand, -1, plain), (leap, 0, Bless::Cursed)],
            false,
            0,
        ),
    ] {
        let s = holds(place, ring, amulet, means);
        assert_eq!(s.saves_blink(), saves, "{place:?} {ring} {means:?}");
        assert_eq!(holds(place, ring, amulet, &[]).blinks_lost(&s), lost);
        assert_eq!(holds(place, ring, amulet, &empty).blinks_lost(&s), 0);
    }
}

/// A wet scroll of teleportation counted as a lost leap and as wet, and with burnt ones beside it a copy that came through for less than one that did not.
#[test]
fn a_lost_scroll_counts_once_on_a_way_and_never_undoes_coming_through() {
    let holds = |amulet: bool, scrolls: &[(Kind, u32, Bless)]| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Doom, 20);
        s.reached.insert(Goal::Wand);
        if amulet {
            s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        }
        s.pack.items.extend(scrolls.iter().map(|(k, n, b)| item(*k, *n, *b)));
        s
    };
    let (leap, fill, map) = (Kind::SCR_TELEPORTATION, Kind::SCR_CHARGING, Kind::SCR_MAGIC_MAPPING);
    let (blank, plain) = (Kind::SCR_BLANK_PAPER, Bless::Uncursed);
    let had = [(leap, 3, plain), (fill, 3, plain), (map, 6, plain)];
    for (amulet, has, cost) in [
        (false, vec![(blank, 3, plain), (fill, 3, plain), (map, 6, plain)], 180),
        (false, vec![(leap, 3, plain), (map, 6, plain)], 180),
        (false, vec![(leap, 3, plain), (fill, 3, plain), (blank, 6, plain)], 30),
        (true, vec![(leap, 3, plain), (fill, 1, plain), (map, 6, plain)], 200),
        (
            true,
            vec![(leap, 3, plain), (fill, 3, Bless::Cursed), (map, 6, plain)],
            300,
        ),
    ] {
        assert_eq!(
            scout::paper(&holds(amulet, &had), &holds(amulet, &has)),
            cost,
            "{has:?}"
        );
    }
    assert_eq!((scout::arrival(0, 180), scout::arrival(20, 360)), (120, 1));
    // What else it paid tells as before.
    assert_eq!(scout::arrival(480, 180), scout::arrival(480, 0));
}

/// Three sheets less were taken for read, and heroes with three went on as copies that had them all wet.
#[test]
fn a_scroll_that_is_gone_is_soaked_only_where_a_blank_one_came() {
    let holds = |leaps: u32, other: u32, blank: u32| {
        let mut s = State::default();
        let all = [
            (Kind::SCR_TELEPORTATION, leaps),
            (Kind::SCR_MAGIC_MAPPING, other),
            (Kind::SCR_BLANK_PAPER, blank),
        ];
        let has = all.into_iter().filter(|(_, n)| *n > 0);
        s.pack.items.extend(has.map(|(kind, n)| item(kind, n, Bless::Uncursed)));
        s
    };
    let from = holds(3, 2, 1);
    for (now, wet) in [
        (holds(0, 0, 6), 3),
        (holds(2, 0, 1), 0),
        (holds(3, 0, 3), 0),
        (holds(1, 2, 2), 1),
    ] {
        assert_eq!(now.soaked(&from), wet, "{:?}", now.pack.items);
    }
}

/// A maze passed for the Castle's level, and a hero went about towers that were not there.
#[test]
fn a_level_that_the_hero_came_to_in_its_middle_is_not_the_castle_s() {
    for (x, may) in [(4, true), (10, true), (39, false), (40, false), (69, true), (76, true)] {
        let mut s = State {
            dungeon: Arc::new(Dungeon::new("r".into())),
            ..State::default()
        };
        let hero = format!(r#"{{"x":{x},"y":10,"dn":0,"dl":25,"dep":25}}"#);
        let land = format!("[0,19,{CELLS}]");
        s.take(view(1, &format!(r#""whole":1,"hero":{hero},"land":[{land}]"#)));
        let level = s.level().expect("the level it stands on");
        assert_eq!(level.may_be_castle(), may, "column {x}");
    }
}

/// Heroes laid down scrolls of charging for what their copies can make and read of any paper but what they read, and cursed paper is none.
#[test]
fn copies_make_what_shows_the_vibrating_square_of_any_sound_paper() {
    let (fill, daze, gold) = (Kind::SCR_CHARGING, Kind::SCR_CONFUSE_MONSTER, Kind::SCR_GOLD_DETECTION);
    let lays = |scrolls: &[(Kind, Bless)]| {
        let mut s = State::default();
        let all = ('a'..).zip(scrolls).map(|(l, (kind, bless))| Item {
            letter: Some(l),
            ..item(*kind, 1, *bless)
        });
        s.pack.items.extend(all);
        s.lays_for_square()
    };
    let (sound, cursed) = (Bless::Uncursed, Bless::Cursed);
    assert_eq!(lays(&[(daze, sound), (fill, sound)]), Some((1, vec!['b'])));
    assert_eq!(lays(&[(daze, sound), (gold, sound)]), Some((0, vec![])));
    // Both of one stack are never made.
    assert_eq!(lays(&[(fill, sound)]), None);
    let leap = Kind::SCR_TELEPORTATION;
    assert_eq!(lays(&[(fill, sound), (leap, sound)]), Some((2, vec!['a', 'b'])));
    assert_eq!(lays(&[(daze, sound), (fill, cursed)]), None);
}

#[test]
fn a_relic_takes_one_scroll_that_frees_it() {
    let mut s = State::default();
    let [candles, bell, book] = nethack::legs::RELICS;
    let relics = [(candles, Bless::Cursed), (bell, Bless::Uncursed), (book, Bless::Cursed)];
    s.pack.items.extend(relics.map(|(kind, bless)| item(kind, 1, bless)));
    s.pack.items.push(item(Kind::SCR_CHARGING, 5, Bless::Cursed));
    assert_eq!(s.cursed_relics(), 2);
}

/// A hero that had read a map of each level Vlad's Tower may rise from went to none of them again, though one had left its stairs out.
#[test]
fn a_map_rules_a_level_out_till_none_of_them_had_what_it_looks_for() {
    let mut s = State::default();
    let place = Place::new(Branch::Doom, 9);
    s.found.mapped.push(place);
    let (here, next) = (s.dungeon.depth(place), s.dungeon.depth(Place::new(Branch::Doom, 10)));
    let told = |s: &State, what| [s.ruled_out(what, here), s.ruled_out(what, next)];
    assert_eq!(told(&s, "Vlad's Tower"), [true, false]);
    s.found.missed.push("Vlad's Tower".to_owned());
    assert_eq!(told(&s, "Vlad's Tower"), [false, false]);
    assert_eq!(told(&s, "a portal"), [true, false]);
}

/// A scroll took a Knight from above the Sanctum to the Mines, and 79 of his lives began there.
#[test]
fn a_hero_in_the_mines_is_out_of_gehennom() {
    let out = |branch: Branch, amulet: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(branch, 1);
        (s.hero.xl, s.hero.hp, s.hero.hp_max) = (12, 90, 90);
        s.reached.extend([Goal::Bell, Goal::Valley]);
        if amulet {
            s.pack.items = vec![item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed)];
        }
        s.past_saving().is_some_and(|why| why.contains("thrown out"))
    };
    let mines = [out(Branch::Mines, false), out(Branch::Mines, true)];
    assert_eq!((mines, out(Branch::Gehennom, false)), ([true, false], false));
}

/// Heroes at the Castle were sent back as robbed whose mail had rusted in the moat, who had laid it down, or who stood well without it.
#[test]
fn a_hero_that_finds_its_gear_is_robbed_only_by_what_leaves_it_worse_off() {
    let mail = Item {
        worn: Worn::ARMOR,
        ..item(Kind::SILVER_DRAGON_SCALE_MAIL, 1, Bless::Uncursed)
    };
    let robbed = |ac: i32, left: Option<Item>, laid: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Doom, 12);
        (s.hero.xl, s.hero.hp, s.hero.hp_max, s.hero.ac) = (12, 90, 90, ac);
        s.pack.items = vec![mail.clone()];
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s.pack.items = vec![item(Kind::SCR_CHARGING, 1, Bless::Uncursed)];
        s.pack.items.extend(left);
        if laid {
            s.laid.push((s.spot(), mail.clone()));
        }
        s.past_saving().is_some_and(|why| why.contains("robbed of its armor"))
    };
    let rusty = Item {
        eroded: 3,
        spe: -3,
        ..mail.clone()
    };
    assert!(robbed(3, None, false));
    assert!(!robbed(3, None, true) && !robbed(3, Some(rusty), false));
    assert!(!robbed(-10, None, false) && robbed(-9, None, false));
}

/// Lives that held the Amulet were ended for want of the ring, as the ritual had taken the Candelabrum from their packs.
#[test]
fn a_hero_past_vlad_is_not_sent_back_for_the_ring_of_its_other_bodies() {
    let robbed = |goals: &[Goal], relics: &[Kind]| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Gehennom, 9);
        (s.hero.xl, s.hero.hp, s.hero.hp_max) = (14, 90, 90);
        s.reached.extend([Goal::Bell, Goal::Wand, Goal::Valley]);
        s.reached.extend(goals.iter().copied());
        s.pack.items = vec![Item {
            letter: Some('w'),
            spe: 6,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        }];
        let relics = relics.iter().map(|k| item(*k, 1, Bless::Uncursed));
        s.pack.items.extend(relics);
        let ring = item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed);
        s.pack.items.push(ring);
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s.pack.items.pop();
        s.past_saving().is_some_and(|why| why.contains("robbed of the ring"))
    };
    let (bell, vlads) = (Kind::BELL_OF_OPENING, Kind::CANDELABRUM_OF_INVOCATION);
    assert!(robbed(&[], &[bell]));
    assert!(!robbed(&[Goal::Candelabrum], &[bell, vlads]));
    let last = [Goal::Candelabrum, Goal::Book, Goal::Invocation, Goal::Amulet];
    assert!(!robbed(&last[..3], &[]) && !robbed(&last, &[Kind::AMULET_OF_YENDOR]));
}

/// The Castle's moat washed what heroes held to find the portals of the Planes by, and the ink that was left them went into other scrolls.
#[test]
fn a_hero_with_the_amulet_writes_for_the_planes_above_medusas_sea() {
    let writes = |dl, held: &[(Kind, Bless)], dry| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Doom, dl);
        s.found.dry = dry;
        let own = [
            (Kind::AMULET_OF_YENDOR, Bless::Uncursed),
            (Kind::MAGIC_MARKER, Bless::Uncursed),
        ];
        let all = own.iter().chain(held);
        s.pack.items.extend(all.map(|(k, b)| item(*k, 1, *b)));
        s.lights()
    };
    let (gold, daze) = (Kind::SCR_GOLD_DETECTION, Kind::SCR_CONFUSE_MONSTER);
    assert_eq!(writes(25, &[], None), None, "the sea is before it");
    assert_eq!(writes(20, &[], None), Some(gold));
    assert_eq!(writes(20, &[], Some(8)), None, "too little ink");
    assert_eq!(writes(20, &[(gold, Bless::Uncursed)], None), Some(daze));
    assert_eq!(
        writes(20, &[(gold, Bless::Cursed)], None),
        None,
        "nobody has to be confused for it"
    );
}

/// The Wizard of Yendor came back to life by an Archeologist without armor, who then began 25 times from beside him, for 70 s. From before the
/// ritual the next Amulet was out of Gehennom in seconds.
#[test]
fn a_hero_without_armor_that_the_wizard_hunts_fetches_another_amulet() {
    let back = |sworn: &[Conduct], seen, beaten| {
        let wizard = Species::named("Wizard of Yendor").expect("a species");
        let mut early = state((3, [true; 4], 12, 0, 100, false));
        early.sworn = Conducts::of(sworn);
        early.reached.extend([Goal::Wish, Goal::Xl, Goal::Kit, Goal::Gear]);
        let rite = [
            (Kind::WAX_CANDLE, 7),
            (Kind::SCR_CHARGING, 1),
            (Kind::POT_FULL_HEALING, 30),
        ];
        early.pack.items.extend(rite.map(|(k, n)| item(k, n, Bless::Blessed)));
        early.pack.items.push(item(Kind::POT_GAIN_LEVEL, 57, Bless::Cursed));
        let at = early.spot();
        early.kills.push(Kill {
            species: wizard,
            turn: 1000,
            at,
        });
        let mut late = early.clone();
        late.reached.extend([Goal::Invocation, Goal::Amulet]);
        late.hero.deeds.insert(Deed::Invoked);
        late.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        (late.hero.turn, late.amulet_at) = (1300, Some(1200));
        late.sighted.push(Sighting {
            species: wizard,
            turn: seen,
            at,
            peaceful: false,
        });
        let point = |s: &State| Point {
            game: GameId(1),
            key: String::new(),
            data: Default::default(),
            stage: Kept::Ready,
            at: Duration::ZERO,
            state: Arc::new(s.clone()),
        };
        let run = Archive {
            now: Duration::from_secs(60),
            dice: 0,
            seats: 1,
            start: None,
            games: (1..=beaten).map(|n| (GameId(n), game(late.clone(), 1, 1))).collect(),
            points: BTreeMap::from([(PointId(1), point(&early)), (PointId(2), point(&late))]),
        };
        race(&ANY).restore(&run, GameId(1)).expect("a point").point
    };
    let bare = [Conduct::Nudist];
    assert_eq!(back(&bare, 1250, 1), PointId(1));
    // He was last seen before he died.
    assert_eq!(back(&bare, 990, 1), PointId(2));
    assert_eq!(back(&[], 1250, 1), PointId(2), "in armor");
}

/// Beside a save far down with an empty wand, one at the Valley with the charges for the way comes to the next goal more often.
#[test]
fn a_hero_in_gehennom_goes_back_to_what_it_held() {
    let stood = |level, charges| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(level, 0),
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 14, 20000);
        s.hero.place = Place::new(Branch::Gehennom, level);
        s.reached
            .extend([Goal::Xl, Goal::Bell, Goal::Wand, Goal::Castle, Goal::Valley]);
        s.pack.items.push(Item {
            spe: charges,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        });
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    for (left, back) in [(0, true), (6, false)] {
        let (valley, deep) = (stood(1, 6), stood(12, left));
        let point = |s: &State| Point {
            game: GameId(1),
            key: String::new(),
            data: Default::default(),
            stage: Kept::Ready,
            at: Duration::ZERO,
            state: Arc::new(s.clone()),
        };
        let mut lost = game(deep.clone(), 1, 1);
        lost.ended = Some(Duration::from_secs(20));
        let run = Archive {
            now: Duration::ZERO,
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games: BTreeMap::from([(GameId(1), lost)]),
            points: BTreeMap::from([(PointId(1), point(&valley)), (PointId(2), point(&deep))]),
        };
        let to = race(&NO_WISHSCUM).restore(&run, GameId(1)).expect("a save").point;
        assert_eq!(to == PointId(1), back, "with {left} left");
    }
}

/// A hero who comes out of the Wizard's Tower with the Book and an empty wand seldom gets to the ritual. One with the Candelabrum and six charges has
/// the Book again soon, but not one that is just as poor. With the square found too, nothing is left to walk to.
#[test]
fn a_hero_that_ran_dry_for_the_book_fetches_it_again() {
    let stood = |level, charges, goals: &[Goal]| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(level, 0),
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl) = (90, 90, 14);
        s.hero.turn = 20000 + i64::from(level);
        s.hero.place = Place::new(Branch::Gehennom, level);
        s.reached.extend([
            Goal::Xl,
            Goal::Bell,
            Goal::Wand,
            Goal::Castle,
            Goal::Valley,
            Goal::Candelabrum,
        ]);
        s.reached.extend(goals);
        let (held, rite) = (
            1 + goals.len().min(1),
            [
                Kind::BELL_OF_OPENING,
                Kind::CANDELABRUM_OF_INVOCATION,
                Kind::SPE_BOOK_OF_THE_DEAD,
            ],
        );
        s.pack.items.extend(rite[..=held].iter().map(|k| Item {
            spe: 3,
            ..item(*k, 1, Bless::Uncursed)
        }));
        s.pack.items.push(item(Kind::WAX_CANDLE, 7, Bless::Uncursed));
        s.pack.items.push(Item {
            spe: charges,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        });
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let square = [Goal::Book, Goal::Square];
    let cases = [
        (6, 0, &square[..1], true),
        (6, 1, &square[..1], true),
        (3, 1, &square[..1], true),
        (2, 0, &square[..1], false),
        (0, 0, &square[..1], false),
        (6, 2, &square[..1], false),
        (6, 0, &square[..], false),
    ];
    for (had, left, goals, back) in cases {
        let (before, after) = (stood(9, had, &[]), stood(12, left, goals));
        let point = |s: &State| Point {
            game: GameId(1),
            key: String::new(),
            data: Default::default(),
            stage: Kept::Ready,
            at: Duration::ZERO,
            state: Arc::new(s.clone()),
        };
        let mut lost = game(after.clone(), 1, 1);
        lost.ended = Some(Duration::from_secs(20));
        let run = Archive {
            now: Duration::ZERO,
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games: BTreeMap::from([(GameId(1), lost)]),
            points: BTreeMap::from([(PointId(1), point(&before)), (PointId(2), point(&after))]),
        };
        let to = race(&NO_WISHSCUM).restore(&run, GameId(1)).expect("a save").point;
        assert_eq!(to == PointId(1), back, "from {had} charges to {left}, with {goals:?}");
    }
}

/// A Tourist began over 40 times from the vibrating square, and stopped for want of the same ring each time.
#[test]
fn a_run_that_ends_for_the_same_lack_twice_goes_back_further() {
    let stood = |goals, turn| {
        let mut s = state((goals, [true; 4], 7, 0, 100, false));
        s.hero.turn = turn;
        s.reached.extend([Goal::Wish, Goal::Xl, Goal::Kit, Goal::Gear]);
        let rite = [
            (Kind::WAX_CANDLE, 7),
            (Kind::SCR_CHARGING, 1),
            (Kind::POT_FULL_HEALING, 12),
        ];
        s.pack.items.extend(rite.map(|(k, n)| item(k, n, Bless::Blessed)));
        s.pack.items.push(Item {
            artifact: Some(Artifact::Excalibur),
            ..item(Kind::LONG_SWORD, 1, Bless::Blessed)
        });
        s
    };
    let point = |of, s: State| Point {
        game: GameId(of),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s),
    };
    let ended = |from: Option<u32>, why: Option<&str>| {
        let mut line = game(stood(3, 900), 1, 1);
        if let Some(why) = why {
            line.end = Some(End::Restore(why.to_owned()));
        }
        if let Some(id) = from {
            line.origin = Origin::Restored {
                point: PointId(id),
                after: None,
            };
        }
        line.ended = Some(Duration::from_secs(50));
        line
    };
    let lack = Some("out of ideas: it stopped: you hold no ring of teleport control");
    let race = race(&ANY);
    // The line and the fork that took its seat ended once.
    let fork = Line {
        origin: Origin::Fork {
            of: GameId(2),
            call: 1,
            plan: String::new(),
        },
        ..ended(None, lack)
    };
    let once = Archive {
        now: Duration::from_secs(60),
        dice: 0,
        seats: 1,
        start: None,
        games: BTreeMap::from([
            (GameId(1), ended(None, None)),
            (GameId(2), ended(Some(2), lack)),
            (GameId(3), fork),
        ]),
        points: BTreeMap::from([
            (PointId(1), point(1, stood(1, 500))),
            (PointId(2), point(1, stood(2, 600))),
            (PointId(3), point(2, stood(3, 700))),
        ]),
    };
    assert_eq!(race.restore(&once, GameId(3)).expect("a point").point, PointId(3));
    let mut run = Archive {
        now: Duration::from_secs(60),
        dice: 0,
        seats: 1,
        start: None,
        games: BTreeMap::from([(GameId(1), ended(None, None))]),
        points: BTreeMap::from([
            (PointId(1), point(1, stood(1, 500))),
            (PointId(2), point(1, stood(2, 600))),
            (PointId(3), point(1, stood(3, 700))),
        ]),
    };
    // Each line begins where the last was sent, and ends for the same lack.
    let mut from = Vec::new();
    for n in 1..=6 {
        from.push(race.restore(&run, GameId(n)).expect("a point").point.0);
        run.games.insert(GameId(n + 1), ended(from.last().copied(), lack));
        // It is given up, though only points that lead to that lack hold what it holds.
        assert_eq!(race.loses(&run, GameId(n + 1), &stood(3, 900)), None);
    }
    assert_eq!(from, [3, 3, 2, 2, 1, 1]);
    // One that a line without that lack came to is as good as any, and what kills it there is no lack.
    run.games.insert(GameId(8), ended(Some(1), None));
    run.points.insert(PointId(4), point(8, stood(3, 700)));
    assert_eq!(race.restore(&run, GameId(8)).expect("a point").point, PointId(4));
}

/// A Tourist without armor kept 18 empty wands till her pack had no letter left. Nothing came out of the bag then, and the ring she needed was
/// in it. What is of use stays, however full the pack is.
#[test]
fn a_full_pack_drops_what_is_of_no_more_use() {
    const NEEDED: [Kind; 4] = [
        Kind::RIN_TELEPORT_CONTROL,
        Kind::UNICORN_HORN,
        Kind::EXPENSIVE_CAMERA,
        Kind::DRUM_OF_EARTHQUAKE,
    ];
    let hero = |empty: u32| {
        let mut s = state((3, [true; 4], 7, 0, 100, false));
        s.hero.at = Square::new(30, 10);
        s.reached.extend([Goal::Wish, Goal::Xl, Goal::Kit, Goal::Gear]);
        s.sworn = Conducts::of(&[Conduct::Nudist, Conduct::Weaponless]);
        let wands = (0..empty).map(|_| 0).chain([4]);
        s.pack.items.extend(wands.map(|spe| Item {
            spe,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        }));
        s.pack.items.extend(NEEDED.map(|k| item(k, 1, Bless::Blessed)));
        for (n, i) in s.pack.items.iter_mut().enumerate() {
            (i.id, i.letter) = (
                n as u32,
                Some(char::from(if n < 26 { b'a' } else { b'A' - 26 } + n as u8)),
            );
        }
        s
    };
    assert_eq!(hero(30).chore(), None);
    let mut s = hero(44);
    assert_eq!(s.pack.items.len(), 52);
    // Where it does no chores it makes room for what it takes out of the bag.
    let first = s.useless().and_then(|l| s.pack.letter(l)).expect("a thing to drop");
    assert_eq!((first.kind, first.spe), (Kind::WAN_POLYMORPH, 0));
    while let Some(Chore::Drop(letter)) = s.chore() {
        s.pack.items.retain(|i| i.letter != Some(letter));
    }
    assert_eq!(s.pack.items.len(), 44);
    assert_eq!(s.pack.charges(Kind::WAN_POLYMORPH), 4);
    let relics = RELICS.map(|(_, kind)| kind);
    assert!(NEEDED.iter().chain(&relics[..3]).all(|k| s.pack.holds(*k)));
}

/// A Rogue's bag was gone, and he began 20 times from the points he had without it. The whole one from before the Quest was gone by then.
#[test]
fn a_hero_without_its_potions_goes_back_to_where_it_was_whole() {
    let stood = |goals, healing| {
        let mut s = state((goals, [true; 4], 7, 0, 100, false));
        s.reached.extend([Goal::Wish, Goal::Xl, Goal::Kit, Goal::Gear]);
        let rite = [
            (Kind::WAX_CANDLE, 7),
            (Kind::SCR_CHARGING, 1),
            (Kind::POT_FULL_HEALING, healing),
        ];
        s.pack.items.extend(rite.map(|(k, n)| item(k, n, Bless::Blessed)));
        s
    };
    let point = |s: State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s),
    };
    let (whole, further) = (PointId(1), PointId(2));
    let race = race(&ANY);
    for (healing, second) in [(2, whole), (12, further)] {
        let mut run = Archive {
            now: Duration::from_secs(60),
            dice: 0,
            seats: 1,
            start: None,
            games: BTreeMap::from([(GameId(1), game(stood(3, healing), 1, 1))]),
            points: BTreeMap::from([(whole, point(stood(0, 16))), (further, point(stood(3, healing)))]),
        };
        assert!(race.evict(&run).is_empty());
        assert_eq!(race.restore(&run, GameId(1)).expect("a point").point, further);
        let mut line = game(stood(3, healing), 1, 1);
        line.origin = Origin::Restored {
            point: further,
            after: None,
        };
        line.ended = Some(Duration::from_secs(50));
        run.games.insert(GameId(2), line);
        assert_eq!(race.restore(&run, GameId(2)).expect("a point").point, second);
    }
}

/// There is no ritual without the Bell, so a hero that nothing takes up to its Quest goes back to a save that may lead there, and on down only where
/// there is none.
#[test]
fn a_hero_with_no_way_up_to_its_quest_goes_back_to_an_earlier_save() {
    let stood = |wand: bool, turn, adrift| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(1, 0),
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 14, turn);
        s.hero.place = Place::new(Branch::Gehennom, 1);
        s.reached.insert(Goal::Xl);
        if wand {
            s.reached.insert(Goal::Wand);
        }
        s.found.adrift = adrift;
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let point = |s: State| Point {
        game: GameId(9),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s),
    };
    let there = stood(true, 9000, 1);
    assert!(there.adrift() && there.aground());
    assert!(!stood(true, 9000, 0).aground() && !stood(false, 8000, 1).adrift());
    let mut led = there.clone();
    led.pack
        .items
        .push(item(Kind::CANDELABRUM_OF_INVOCATION, 1, Bless::Uncursed));
    assert!(!led.aground(), "one that has the Candelabrum goes on");
    let race = race(&NO_WISHSCUM);
    let ended = |from: Option<u32>| {
        let mut line = game(there.clone(), 1, 1);
        if let Some(from) = from {
            line.origin = Origin::Restored {
                point: PointId(from),
                after: None,
            };
        }
        line.end = Some(End::Restore("it lacks a way up to its Quest".to_owned()));
        line.ended = Some(Duration::from_secs(60));
        line
    };
    let mut run = Archive {
        now: Duration::ZERO,
        dice: 0,
        seats: 1,
        start: None,
        games: BTreeMap::from([(GameId(1), ended(None))]),
        points: BTreeMap::from([(PointId(3), point(there.clone()))]),
    };
    assert!(race.loses(&run, GameId(1), &there).is_some(), "no other save");
    run.points.insert(PointId(1), point(stood(false, 8000, 0)));
    run.points.insert(PointId(2), point(stood(true, 8500, 0)));
    assert!(race.loses(&run, GameId(1), &there).is_none());
    assert_eq!(
        race.restore(&run, GameId(1)).expect("a save").point,
        PointId(2),
        "with other dice"
    );
    run.games.insert(GameId(2), ended(Some(2)));
    assert_eq!(
        race.restore(&run, GameId(2)).expect("a save").point,
        PointId(1),
        "before the wand"
    );
}

/// A Knight lost 760 lines on three levels from saves of one trip, with others further on. Each line may keep a save of its own there, and
/// lives for a while. One that leads on to another goal shows that the level is worth more lines.
#[test]
fn a_level_where_line_after_line_ends_is_left() {
    let stood = |dl, turn| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(dl, 0),
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 14, turn);
        s.hero.place = Place::new(Branch::Gehennom, dl);
        s.reached.extend([Goal::Xl, Goal::Bell, Goal::Wand]);
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let (before, there) = (stood(1, 8000), stood(12, 9000));
    let race = race(&NO_WISHSCUM);
    for leads in [false, true] {
        let mut run = Archive {
            // Too short a while for a trip.
            now: Duration::ZERO,
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games: BTreeMap::new(),
            points: BTreeMap::from([(PointId(1), point(&before)), (PointId(2), point(&there))]),
        };
        let mut from = PointId(2);
        for n in 1..=16 {
            let mut line = game(there.clone(), 1, 1);
            if leads && n == 8 {
                Arc::make_mut(&mut line.state).reached.insert(Goal::Castle);
            }
            line.origin = Origin::Restored {
                point: from,
                after: None,
            };
            line.born = run.now;
            run.now += Duration::from_secs(5);
            line.ended = Some(run.now);
            run.games.insert(GameId(n), line);
            run.points
                .insert(PointId(n + 2), point(&stood(12, 9000 + i64::from(n))));
            from = race.restore(&run, GameId(n)).expect("a save").point;
            assert_eq!(from == PointId(1), !leads && n >= 12, "after {n}, {leads}");
            if from == PointId(1) {
                break;
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(12))]

    /// Lines wished again and again for wands of death they held. A thing the kit wishes for must count as
    /// held once it is granted, whatever the count the game rolls, so the list comes to an end. So it does when thieves take
    /// the swords, of which the game has one each: the next best takes their place, and no longer once they are given back.
    #[test]
    fn a_wish_granted_is_not_made_again(rolls in prop::collection::vec(1u32..=5, 250), djinn in 0u32..60, thefts in prop::collection::vec(0usize..60, 0..3)) {
        let mut s = State::default();
        s.wishes.djinn = djinn;
        let mut made: BTreeMap<String, u32> = BTreeMap::new();
        for (n, roll) in rolls.iter().enumerate() {
            let Some(w) = s.next_wish() else {
                prop_assert!(s.stocked() && s.equipped());
                let arms = |s: &State| s.pack.items.iter().filter(|i| s.is_weapon(i)).map(|i| i.artifact).collect::<Vec<_>>();
                let swords = [Some(Artifact::Excalibur), Some(Artifact::Grayswandir), None];
                prop_assert_eq!(arms(&s), vec![swords[s.robbed.len()]]);
                s.pack.items.append(&mut s.robbed);
                prop_assert_eq!(s.pack.items.iter().min_by_key(|i| s.blade_rank(i).unwrap_or(9)).and_then(|i| i.artifact), swords[0]);
                return Ok(());
            };
            let count = if w.kind == Kind::WAX_CANDLE { 7 } else { *roll };
            grant(&mut s, w, count);
            if thefts.contains(&n) {
                let stolen = s.pack.items.extract_if(.., |i| i.artifact.is_some());
                s.robbed.extend(stolen);
            }
            // What its use would come to.
            match w.kind {
                Kind::POT_GAIN_LEVEL if w.bless == Bless::Blessed => s.hero.xl = 14,
                Kind::SCR_ENCHANT_ARMOR => s.hero.ac = -28,
                _ => {}
            }
            *made.entry(w.to_string()).or_default() += 1;
            prop_assert!(n < 249, "it never ends: {:?}", made);
        }
    }

    /// One race gave the Candelabrum back for a wafer, and another restored one point beside Death thirteen times.
    /// In a third 12 of 12 restores took one point of a drained hero, for its relic, and each game ended at once. Whatever
    /// the archive holds, a restore or a move takes a point there is, whose hero is not past saving, gives up no relic that
    /// another such keeps, and goes elsewhere once a place keeps killing. Five games lost from a point end its claim.
    #[test]
    fn a_seat_goes_on_from_the_best_there_is(
        games in prop::collection::vec((stood(), 1u16..=4, any::<u8>()), 1..8),
        points in prop::collection::vec((stood(), 0usize..8, 0u8..4), 0..14),
    ) {
        let race = race(&ANY);
        let mut run = Archive {
            now: Duration::from_secs(600), dice: 0, seats: 4, start: None,
            games: (1..).map(GameId).zip(games.into_iter().map(|(s, seat, end)| game(s, seat, end))).collect::<BTreeMap<_, _>>(),
            points: BTreeMap::new(),
        };
        for (n, (s, of, stage)) in points.into_iter().enumerate() {
            let stage = [Kept::Ready, Kept::Ready, Kept::Storing, Kept::Gone][usize::from(stage)];
            let of = GameId((of % run.games.len()) as u32 + 1);
            run.points.insert(PointId(n as u32 + 1), Point {
                game: of, key: String::new(), data: Default::default(), stage, at: Duration::ZERO, state: Arc::new(s),
            });
        }
        let ready = |run: &Archive<State>| run.points.values().filter(|p| p.stage == Kept::Ready && p.state.dying().is_none()).cloned().collect::<Vec<_>>();
        let holds = |p: &State, s: &State| p.pack.relics().cover(due(s));

        let mut moved = BTreeSet::new();
        for nethack::rules::Move { seat, restore, .. } in race.moves(&run) {
            let p = &run.points[&restore.point];
            prop_assert!(p.stage == Kept::Ready && p.state.dying().is_none());
            let from = run.games.values().filter(|g| g.seat == seat && g.stage == Stage::Playing);
            prop_assert!(from.into_iter().any(|g| holds(&p.state, &g.state)));
            moved.insert((seat, restore.point));
        }

        // What a run lets go of is never the last with a relic.
        let offer = Offer { key: String::new(), data: Default::default(), start: false, fork: false };
        for id in run.games.keys() {
            let gone: Vec<_> = race.keep(&run, *id, &offer).release.into_iter().chain(race.evict(&run)).map(|r| r.point).collect();
            for p in &gone {
                let r = run.points[p].state.pack.relics();
                let mut left = run.points.iter().filter(|(q, x)| x.stage != Kept::Gone && !gone.contains(q));
                prop_assert!(left.any(|(_, x)| x.state.pack.relics().cover(r)));
            }
        }

        // One seat dies where it was put, over and over.
        let mut ended = GameId(1);
        let mut tried = BTreeMap::<PointId, usize>::new();
        let vain = |tried: &BTreeMap<PointId, usize>, id: &PointId| tried.get(id).is_some_and(|n| *n >= 5);
        for n in 0..20 {
            run.games.get_mut(&ended).expect("a game").stage = Stage::Ended;
            let line = run.games[&ended].clone();
            let can = ready(&run);
            let Some(r) = race.restore(&run, ended) else {
                prop_assert!(can.is_empty());
                return Ok(());
            };
            let p = &run.points[&r.point];
            prop_assert!(p.stage == Kept::Ready && p.state.dying().is_none());
            let kept = |q: &State| q.pack.relics().of(due(&line.state));
            let usable = |(id, q): &(&PointId, &Point<State>)| {
                q.stage == Kept::Ready && q.state.dying().is_none() && !vain(&tried, id)
            };
            let most = run.points.iter().filter(usable).map(|(_, q)| kept(&q.state)).max();
            prop_assert_eq!(Some(kept(&p.state)), most.or(can.iter().map(|q| kept(&q.state)).max()));
            prop_assert!(most.is_none() || !vain(&tried, &r.point));
            *tried.entry(r.point).or_default() += 1;
            let origin = Origin::Restored { point: r.point, after: Some(ended) };
            ended = GameId(100 + n);
            run.games.insert(ended, Line { origin, ..game(r.state, line.seat.0, 1) });
        }
    }
}

/// Only words tell where a sword went. A Priest's was pulled to her feet by a whip, and she fought on above it with bare hands; a nymph
/// who had a Rogue's fell to a ray, and he walked over it. Another's boots went the same way.
#[test]
fn what_was_taken_is_found_by_the_words_for_it() {
    let (at, beside) = (Square::new(9, 9), Square::new(10, 9));
    let (sword, boots) = ("a silver saber named Grayswandir", "a +4 pair of speed boots");
    for (who, words, lies) in [
        ("Olog-hai", "yanks Grayswandir to the floor!", vec![(1, at)]),
        ("Olog-hai", "yanks Grayswandir from your hand!", vec![(1, beside)]),
        ("Olog-hai", "snatches a silver saber named Grayswandir!", vec![]),
        (
            "Olog-hai",
            "snatches a silver saber named Grayswandir!/You kill the Olog-hai!",
            vec![(1, beside)],
        ),
        (
            "water nymph",
            "smiles./She stole a silver saber named Grayswandir./The water nymph steals a +4 pair of speed boots!/You kill the water nymph!",
            vec![(1, beside), (2, beside)],
        ),
        (
            "water nymph",
            "smiles./She stole a looking glass./You kill the water nymph!",
            vec![],
        ),
    ] {
        let mut s = State::default();
        s.hero.alignment = Alignment::Chaotic;
        let kind = Species::named(who).expect("a kind").0;
        let (saber, shoes) = (Kind::SILVER_SABER.0, Kind::SPEED_BOOTS.0);
        let mon = format!(r#""i":{},"mnum":{kind}"#, beside.cell());
        let pack = format!(
            r#"{{"n":1,"let":"a","name":"{sword} (weapon in right hand)","cls":")","kind":{saber},"art":1,"worn":256}},
                {{"n":2,"let":"b","name":"{boots} (being worn)","cls":"[","kind":{shoes},"worn":32}}"#
        );
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{{"x":9,"y":9,"dn":0,"dl":1}},"mon":[{{{mon}}}],"inv":[{pack}]"#),
        ));
        let said: Vec<String> = (format!("The {who} {words}").split('/'))
            .map(|w| format!(r#"[6,"{w}"]"#))
            .collect();
        s.take(view(6, &format!(r#""said":[{}]"#, said.join(","))));
        let fell = s.dropped.iter().map(|(q, i)| (i.id, q.at));
        assert_eq!(fell.collect::<Vec<_>>(), lies, "{words}");
    }
    // One who pulls it from a square not known yet stands on it, and it shows once he is off it.
    let (mut s, saber) = (State::default(), Kind::SILVER_SABER.0);
    s.hero.alignment = Alignment::Chaotic;
    let troll = Species::named("Olog-hai").expect("a kind").0;
    let (far, near) = (Square::new(12, 9).cell(), beside.cell());
    for rest in [
        format!(
            r#""whole":1,"hero":{{"x":9,"y":9,"dn":0,"dl":1}},"mon":[{{"i":{far},"mnum":{troll}}}],"inv":[
                {{"n":1,"let":"a","name":"{sword} (weapon in right hand)","cls":")","kind":{saber},"look":{saber},"art":1,"worn":256}}]"#
        ),
        format!(
            r#""said":[[6,"The Olog-hai yanks Grayswandir from your hand!"]],"gone":[{far}],"mon":[{{"i":{near},"mnum":{troll}}}],"less":[1]"#
        ),
    ] {
        s.take(view(6, &rest));
    }
    assert_eq!((s.taken.len(), s.dropped.len()), (1, 0));
    s.take(view(
        7,
        &format!(r#""gone":[{near}],"mon":[{{"i":{far},"mnum":{troll}}}],"top":[[{near},{saber}]]"#),
    ));
    assert_eq!(s.fallen_sword(), Some(beside));
}

/// A Barbarian had the Amulet back from the Wizard together with a plastic one, took that for the real one, and eight copies left the
/// dungeon with it and ended. The real one goes into no bag.
#[test]
fn what_goes_in_the_bag_is_not_the_amulet() {
    let look = Kind::AMULET_OF_YENDOR.0;
    let named = |n: u32| format!(r#"{{"n":{n},"let":"{n}","name":"the Amulet of Yendor","cls":"\"","look":{look}}}"#);
    let bag = |held: &str| {
        let kind = Kind::BAG_OF_HOLDING.0;
        format!(
            r#"{{"n":9,"let":"b","name":"a bag of holding","cls":"(","kind":{kind},"look":{kind},"contents":[{held}]}}"#
        )
    };
    let said = r#""whole":1,"said":[[5,"The Amulet is bestowing a wish upon you!"]]"#;
    let real = |s: &State| -> Vec<u32> {
        let real = s.pack.all().filter(|i| i.kind == Kind::AMULET_OF_YENDOR);
        real.filter_map(|i| i.letter?.to_digit(10)).collect()
    };
    let mut s = State::default();
    s.take(view(5, &format!(r#"{said},"inv":[{},{}]"#, named(1), bag(""))));
    // Something else has its letter now, which would tell it from the others.
    let dagger = Kind::DAGGER.0;
    let other =
        |n: u32| format!(r#"{{"n":{n}0,"let":"{n}","name":"a dagger","cls":")","kind":{dagger},"look":{dagger}}}"#);
    s.take(view(6, &format!(r#""less":[1],"inv":[{}]"#, other(1))));
    // Both come back in one row, and the first is taken for what the thief had.
    s.take(view(7, &format!(r#""inv":[{},{}]"#, named(2), named(3))));
    assert_eq!(real(&s), [2]);
    s.take(view(8, &format!(r#""less":[2],"inv":[{}]"#, bag(&named(2)))));
    assert_eq!(real(&s), [3]);
    // One that comes back alone may be of plastic too: then the thief still has the real one.
    s.take(view(9, &format!(r#""less":[3],"inv":[{}]"#, other(3))));
    s.take(view(10, &format!(r#""inv":[{}]"#, named(4))));
    assert_eq!(real(&s), [4]);
    s.take(view(
        11,
        &format!(r#""less":[4],"inv":[{}]"#, bag(&[named(2), named(4)].join(","))),
    ));
    assert!(!s.pack.relics().amulet && s.robbed.iter().any(|i| i.kind == Kind::AMULET_OF_YENDOR));
    // With its letter free the real one comes back under that, and what comes under another is of plastic.
    let mut s = State::default();
    s.take(view(5, &format!(r#"{said},"inv":[{}]"#, named(1))));
    s.take(view(6, r#""less":[1]"#));
    s.take(view(7, &format!(r#""inv":[{}]"#, named(2))));
    assert!(real(&s).is_empty() && s.robbed.iter().any(|i| i.kind == Kind::AMULET_OF_YENDOR));
    let back = named(3).replace(r#""let":"3""#, r#""let":"1""#);
    s.take(view(8, &format!(r#""inv":[{back}]"#)));
    assert_eq!(real(&s), [1]);
}

/// Heroes carried gloves, shields and cloaks to the Castle beside bare hands, for nobody had told them what those were.
#[test]
fn armor_goes_where_it_looks_to_go() {
    let of = |look: &str| Item {
        look: look.to_owned(),
        ..item(Kind::unknown(Class::Armor), 1, Bless::Uncursed)
    };
    let slots = [
        ("riding gloves", Slot::Gloves),
        ("wooden shield", Slot::Shield),
        ("tattered cape", Slot::Cloak),
        ("visored helmet", Slot::Helm),
        ("combat boots", Slot::Boots),
    ];
    for (look, slot) in slots {
        assert_eq!((of(look).slot(), of(look).ac()), (Some(slot), 1), "{look}");
    }
    // What nobody can tell the look of goes nowhere.
    assert_eq!(of("").slot(), None);
}

/// A keeper bars his door to a hero with a pick-axe, and the guard kept heroes from laying theirs down: they stood in shops till they were given up.
#[test]
fn a_hero_without_wishes_may_lay_down_its_pick_axe() {
    let barred = |ruleset| {
        let mut s = State {
            ruleset,
            ..State::default()
        };
        let pick = item(Kind::PICK_AXE, 1, Bless::Uncursed);
        s.pack.items.push(Item {
            letter: Some('a'),
            ..pick
        });
        nethack::guard::refuse(&s, &Request::keys("da")).is_some()
    };
    assert!(!barred(&NO_WISHSCUM));
    assert!(barred(&ANY));
}

/// Copies of a Priest made a blessed scroll of remove curse 1,781 times for his cursed Candelabrum, and might not read it for his one cursed leap.
#[test]
fn a_blessed_scroll_frees_a_relic_whatever_leap_it_spoils() {
    let barred = |candelabrum: Bless| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.pack.items = vec![
            Item {
                letter: Some('a'),
                ..item(Kind::SCR_REMOVE_CURSE, 1, Bless::Blessed)
            },
            item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed),
            item(Kind::CANDELABRUM_OF_INVOCATION, 1, candelabrum),
        ];
        nethack::guard::refuse(&s, &Request::keys("ra")).is_some()
    };
    assert_eq!((barred(Bless::Uncursed), barred(Bless::Cursed)), (true, false));
}

/// The choice of the save reads the table, and a hero that had made a leap of its paper looked poorer to it than one that had not.
#[test]
fn a_leap_counts_for_more_than_the_paper_it_took() {
    let share = |scrolls: &[(Kind, u32, Bless)]| {
        let mut s = State::default();
        s.pack.items = scrolls.iter().map(|(k, n, b)| item(*k, *n, *b)).collect();
        s.ready_for(Part::Gehennom).share
    };
    let (jump, daze) = (Kind::SCR_TELEPORTATION, Kind::SCR_CONFUSE_MONSTER);
    let paper = share(&[(Kind::SCR_BLANK_PAPER, 2, Bless::Uncursed)]);
    let leap = share(&[(jump, 1, Bless::Cursed)]);
    assert!(leap > paper, "{leap} {paper}");
    // A plain one is no more than paper without what confuses, and two are enough.
    assert_eq!(share(&[(jump, 2, Bless::Uncursed)]), paper);
    assert!(share(&[(jump, 1, Bless::Uncursed), (daze, 1, Bless::Uncursed)]) > paper);
    assert_eq!(share(&[(jump, 2, Bless::Cursed)]), share(&[(jump, 5, Bless::Cursed)]));
}

/// A zap makes the cloak that keeps magic off out of a magic one, and next to never out of a plain one (`zap.c` `poly_obj`).
#[test]
fn a_magic_cloak_is_zapped_until_it_has_the_one_that_keeps_magic_off() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.insert(Goal::Wand);
    let mut zaps = |kind: Kind, bless: Bless| {
        s.pack.items = vec![Item {
            worn: Worn::ARMOR,
            ..item(kind, 1, bless)
        }];
        s.coat().is_some()
    };
    assert!(zaps(Kind::CLOAK_OF_PROTECTION, Bless::Uncursed));
    assert!(!zaps(Kind::CLOAK_OF_PROTECTION, Bless::Cursed), "it does not come off");
    assert!(!zaps(Kind::OILSKIN_CLOAK, Bless::Uncursed));
    assert!(!zaps(Kind::CLOAK_OF_MAGIC_RESISTANCE, Bless::Uncursed));
}

/// A sheet is worth a kill in many copies on the Quest and at the Castle while there is armor for it, and none is once it is in the Valley.
#[test]
fn a_hero_looks_for_as_many_sheets_as_its_armor_takes() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    assert!(!s.wants_sheets(), "nothing to enchant");
    s.pack.items = vec![
        Item {
            spe: 2,
            ..item(Kind::SPEED_BOOTS, 1, Bless::Uncursed)
        },
        item(Kind::SCR_BLANK_PAPER, 2, Bless::Uncursed),
    ];
    assert!(s.wants_sheets());
    s.pack.items[1].count = 3;
    assert!(!s.wants_sheets(), "one for each point");
    s.pack.items[1].count = 2;
    s.reached.insert(Goal::Valley);
    assert!(!s.wants_sheets());
}

/// The liches wear light armor down till it is gone, and nothing that is proof (`do_wear.c` `destroy_arm`).
#[test]
fn light_armor_that_can_be_worn_down_is_made_proof() {
    let on = |kind: Kind, name: &str| Item {
        name: name.to_owned(),
        worn: Worn::ARMOR,
        ..item(kind, 1, Bless::Uncursed)
    };
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.insert(Goal::Wand);
    s.hero.form = Some(Form::Lich);
    let rusty = || on(Kind::HELMET, "a thoroughly rusty +3 helmet (being worn)");
    s.pack.items = vec![
        rusty(),
        on(
            Kind::GAUNTLETS_OF_POWER,
            "a rustproof +0 pair of gauntlets of power (being worn)",
        ),
        on(Kind::SPEED_BOOTS, "a fireproof +2 pair of speed boots (being worn)"),
        on(Kind::SHIELD_OF_REFLECTION, "a +0 shield of reflection (being worn)"),
        // It falls off whole for the next xorn.
        on(Kind::CLOAK_OF_PROTECTION, "a +0 cloak of protection (being worn)"),
        // In the pack no spell takes it.
        Item {
            worn: Worn(0),
            ..rusty()
        },
    ];
    assert_eq!((s.frail(), s.tempers()), (2, true));
    // Points come first: the pieces under +3 take five of six.
    s.pack.items.push(item(Kind::SCR_ENCHANT_ARMOR, 6, Bless::Uncursed));
    assert_eq!((s.low_pieces(), s.spare_scrolls()), (5, 1));
    s.pack.items.pop();
    // A scroll that confuses does nothing to a man in his own body.
    s.hero.form = None;
    assert!(!s.tempers());
    s.hero.form = Some(Form::Lich);
    // What he carries stops the spell whole.
    s.pack.items.push(Item {
        artifact: Some(Artifact::Quest),
        name: "a credit card named the Platinum Yendorian Express Card".to_owned(),
        ..item(Kind::CREDIT_CARD, 1, Bless::Uncursed)
    });
    assert_eq!((s.frail(), s.tempers()), (0, false));
    // But not the rust that is there already, which the scroll takes off.
    s.pack.items.push(Item {
        eroded: 3,
        ..on(
            Kind::IRON_SHOES,
            "a thoroughly rusty +3 pair of iron shoes (being worn)",
        )
    });
    assert_eq!((s.frail(), s.tempers()), (1, true));
}

/// An Archeologist walked back into his Quest, became a worm there, and looked for his speed boots where he had set out.
#[test]
fn armor_that_falls_off_on_a_walk_lies_where_that_ends() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let (stood, came) = (Place::new(Branch::Doom, 12), Place::new(Branch::Quest, 1));
    let (from, to) = (Square::new(52, 17), Square::new(30, 8));
    s.view.status = Some(Status::default());
    s.view.messages = vec![
        "You activated a magic portal!".to_owned(),
        "You turn into a purple worm!".to_owned(),
    ];
    (s.hero.place, s.hero.at) = (came, to);
    let had = [(7, "+3 pair of speed boots".to_owned())];
    assert!(s.sheds(&had, (stood, from), false));
    assert_eq!(s.found.shed.take().map(|(p, at, _)| (p, at)), Some((came, to)));
    assert!(s.sheds(&had, (stood, from), true));
    assert_eq!(s.found.shed.take().map(|(p, at, _)| (p, at)), Some((stood, from)));
    s.view.messages.push("You materialize on a different level!".to_owned());
    assert!(s.sheds(&had, (stood, from), false));
    assert_eq!(s.found.shed.map(|(p, at, _)| (p, at)), Some((stood, from)));
}

/// On the altar of the Sanctum stands a devil as the level is made, and whoever teleports to a square that is taken lands anywhere.
#[test]
fn a_jump_into_the_temple_goes_beside_the_altar() {
    let altar = Square::new(20, 9);
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let taken = Square::new(21, 9);
    s.view.monsters = vec![Monster {
        species: Species::named("high cleric"),
        name: "high priest of Moloch".to_owned(),
        glyph: '@',
        at: taken,
        mood: Mood::Hostile,
        still: false,
    }];
    let to: Vec<Square> = (0..7).map(|n| nethack::legs::sanctum::landing(&s, altar, n)).collect();
    assert!(to.iter().all(|q| q.beside(altar) && *q != taken), "{to:?}");
    let mut each = to.clone();
    each.dedup();
    assert_eq!(each.len(), 7, "copies part by it");
}

/// A blow with iron makes two puddings of one. A Ranger who fought with a pick-axe had twenty of them about him.
#[test]
fn no_iron_strikes_a_pudding() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.at = Square::new(20, 8);
    let there = Square::new(21, 8);
    let foe = |name: &str| Monster {
        species: Species::named(name),
        name: name.to_owned(),
        glyph: 'P',
        at: there,
        mood: Mood::Hostile,
        still: false,
    };
    let held = |kind: Kind, bless: Bless| Item {
        letter: Some('a'),
        worn: Worn::WIELDED,
        ..item(kind, 1, bless)
    };
    for (name, kind, bless, bares, leaves) in [
        ("black pudding", Kind::PICK_AXE, Bless::Uncursed, true, true),
        ("brown pudding", Kind::KATANA, Bless::Uncursed, true, true),
        // It cannot lay that down.
        ("black pudding", Kind::PICK_AXE, Bless::Cursed, false, true),
        ("black pudding", Kind::SILVER_SABER, Bless::Uncursed, false, false),
        ("black pudding", Kind::QUARTERSTAFF, Bless::Uncursed, false, false),
        ("green slime", Kind::PICK_AXE, Bless::Uncursed, false, false),
    ] {
        s.view.monsters = vec![foe(name)];
        s.pack.items = vec![held(kind, bless)];
        assert_eq!(
            (s.bares_hand(Dir::L), s.leaves_pudding(there)),
            (bares, leaves),
            "{name}"
        );
        assert!(!s.bares_hand(Dir::H));
    }
    // With a weapon that is not of iron it takes that. With its own hands alone it walks away, but not in a body that has claws.
    s.view.monsters = vec![foe("black pudding")];
    let saber = Item {
        letter: Some('b'),
        ..item(Kind::SILVER_SABER, 1, Bless::Uncursed)
    };
    s.hero.role = Role::Samurai;
    s.pack.items = vec![held(Kind::KATANA, Bless::Uncursed), saber];
    assert_eq!(s.weapon().map(|i| i.kind), Some(Kind::KATANA));
    assert_eq!(s.weapon_now().map(|i| i.kind), Some(Kind::SILVER_SABER));
    s.pack.items.clear();
    assert!(s.leaves_pudding(there));
    s.hero.form = Some(Form::Vampire);
    assert!(!s.leaves_pudding(there));
}

/// A Valkyrie of 280 HP and AC -35 stood on one square for 176 s, a turn or two for each set of copies, among what took two HP a turn from her.
#[test]
fn a_hero_whom_little_can_hurt_walks_up_without_copies() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 5);
    s.hero.at = Square::new(20, 8);
    let sword = Item {
        letter: Some('a'),
        worn: Worn::WIELDED,
        artifact: Some(Artifact::Excalibur),
        ..item(Kind::LONG_SWORD, 1, Bless::Blessed)
    };
    let amulet = item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed);
    let foe = |name: &str, x: u8| Monster {
        species: Species::named(name),
        name: name.to_owned(),
        glyph: 'X',
        at: Square::new(x, 8),
        mood: Mood::Hostile,
        still: false,
    };
    for (who, x, hp, ac, armed, walks) in [
        ("silver dragon", 21, 280, -35, true, true),
        // Not down where so many turns of its blows are too much, nor with bare skin.
        ("silver dragon", 21, 150, -35, true, false),
        ("silver dragon", 21, 280, 5, true, false),
        ("silver dragon", 25, 150, -35, true, true),
        ("Orcus", 21, 280, -35, true, true),
        ("Orcus", 21, 180, -35, true, false),
        ("cockatrice", 21, 280, -35, true, true),
        ("cockatrice", 21, 280, -35, false, false),
        ("master mind flayer", 22, 280, -35, true, false),
        ("master mind flayer", 24, 280, -35, true, true),
        ("Asmodeus", 22, 280, -35, true, false),
        ("black dragon", 27, 280, -35, true, false),
    ] {
        (s.hero.hp, s.hero.hp_max, s.hero.ac) = (hp, 289, ac);
        s.pack.items = vec![amulet.clone()];
        s.pack.items.extend(armed.then(|| sword.clone()));
        s.view.monsters = vec![foe(who, x)];
        assert_eq!(s.strolls(), walks, "{who} at {x}, {hp} HP, AC {ac}");
    }
    // With a potion that makes it whole it goes on further down, and drinks on the way.
    s.view.monsters = vec![foe("silver dragon", 21)];
    s.pack.items.push(sword);
    s.hero.hp = 110;
    assert!(!s.strolls());
    s.pack.items.push(Item {
        letter: Some('p'),
        ..item(Kind::POT_FULL_HEALING, 1, Bless::Blessed)
    });
    assert!(s.strolls());
    s.view.monsters.clear();
    assert!(s.strolls());
    // Medusa's gaze is death to it, but with its eyes covered.
    let fold = item(Kind::BLINDFOLD, 1, Bless::Uncursed);
    s.pack.items.push(Item {
        letter: Some('f'),
        ..fold
    });
    assert!(!s.faces_medusa() && s.fold() == Some('f'));
    s.hero.conditions = Conditions::BLIND;
    assert!(s.faces_medusa() && s.strolls());
    s.pack.items.remove(0);
    assert!(!s.strolls());
}

/// A Samurai with the Amulet had thirteen scrolls of teleportation cursed at one stroke, and never read the blessed scroll that frees them.
#[test]
fn a_blessed_scroll_frees_what_the_way_up_goes_by() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let amulet = item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed);
    let hops = |n: u32| item(Kind::SCR_TELEPORTATION, n, Bless::Cursed);
    let free = |bless: Bless| Item {
        letter: Some('r'),
        ..item(Kind::SCR_REMOVE_CURSE, 1, bless)
    };
    let on = |kind: Kind| Item {
        worn: Worn::LEFT_RING,
        ..item(kind, 1, Bless::Cursed)
    };
    let gain = item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed);
    let gold = item(Kind::SCR_GOLD_DETECTION, 1, Bless::Cursed);
    for (what, held, reads) in [
        ("many", vec![hops(13), free(Bless::Blessed)], true),
        ("one", vec![hops(1), free(Bless::Blessed)], false),
        (
            "a scroll that frees what is worn alone",
            vec![hops(13), free(Bless::Uncursed)],
            false,
        ),
        ("a ring", vec![on(Kind::RIN_FREE_ACTION), free(Bless::Blessed)], true),
        (
            "a ring that a curse does no harm",
            vec![on(Kind::RIN_POLYMORPH_CONTROL), free(Bless::Blessed)],
            false,
        ),
        (
            "what lifts by its curse",
            vec![hops(13), gain, free(Bless::Blessed)],
            false,
        ),
        (
            "what shows a portal by its curse",
            vec![hops(13), gold, free(Bless::Blessed)],
            false,
        ),
    ] {
        s.pack.items = held;
        assert_eq!(s.freer(), None, "{what}, with no Amulet");
        s.pack.items.push(amulet.clone());
        assert_eq!(s.freer(), reads.then_some('r'), "{what}");
    }
}

/// A Ranger's ring of teleport control was cursed on the hand for 379 s, and the scroll that frees no more than what is worn does for that.
#[test]
fn any_scroll_that_frees_the_hand_for_new_bodies_is_read() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let bound = Item {
        worn: Worn::RIGHT_RING,
        ..item(Kind::RIN_TELEPORT_CONTROL, 1, Bless::Cursed)
    };
    let scroll = Item {
        letter: Some('r'),
        ..item(Kind::SCR_REMOVE_CURSE, 1, Bless::Uncursed)
    };
    s.pack.items = vec![bound, scroll, item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed)];
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert_eq!((s.bodiless(), s.freer()), (false, None), "with no ring for the hand");
    s.pack.items.push(item(Kind::RIN_POLYMORPH, 1, Bless::Uncursed));
    assert_eq!((s.bodiless(), s.freer()), (true, Some('r')));
    // A blessed one spoils what lifts by its curse, and only its name tells that this one is not.
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    assert_eq!(s.freer(), None);
    s.pack.items[1].name = "an uncursed scroll of remove curse".to_owned();
    assert_eq!(s.freer(), Some('r'));
    s.pack.items.pop();
    // Cursed gloves let no ring on or off either.
    s.pack.items[0] = Item {
        worn: Worn::ARMOR,
        ..item(Kind::GAUNTLETS_OF_POWER, 1, Bless::Cursed)
    };
    assert_eq!((s.bodiless(), s.freer()), (true, Some('r')));
    s.pack.items[0].bless = Bless::Uncursed;
    assert_eq!((s.bodiless(), s.freer()), (false, None));
    s.take(says(
        5,
        "You sit on the opulent throne.  You feel like you need some help.",
    ));
    assert!(s.hero.cursed_turn.is_some());
}

/// A xorn eats metal, and a ring that it wears too. Of a Monk's rings the one of teleport control was of copper, and a Ranger's of iron.
#[test]
fn a_xorn_eats_the_cursed_ring_that_keeps_its_hand() {
    let hero = |look: &str, bless, form| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.form = form;
        s.pack.items = vec![
            Item {
                letter: Some('r'),
                look: look.to_owned(),
                worn: Worn::LEFT_RING,
                ..item(Kind::RIN_TELEPORT_CONTROL, 1, bless)
            },
            Item {
                look: "iron".to_owned(),
                worn: Worn::RIGHT_RING,
                ..item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Cursed)
            },
            item(Kind::RIN_POLYMORPH, 1, Bless::Uncursed),
            item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed),
        ];
        s
    };
    let (xorn, cursed) = (Some(Form::Xorn), Bless::Cursed);
    assert_eq!(hero("copper", cursed, xorn).eats_ring(), Some('r'));
    let mut full = hero("iron", cursed, xorn);
    full.hero.hunger = Hunger::Satiated;
    assert_eq!(full.eats_ring(), Some('r'), "copies find out whether it chokes");
    assert_eq!(hero("jade", cursed, xorn).eats_ring(), None, "no metal");
    assert_eq!(hero("copper", cursed, Some(Form::Lich)).eats_ring(), None);
    assert_eq!(
        hero("copper", Bless::Uncursed, xorn).eats_ring(),
        None,
        "that one comes off"
    );
}

/// On the way up two heroes had another ring on the hand of the ring that gives bodies for good, as the guard let nobody take that off.
#[test]
fn the_hand_for_new_bodies_is_free_where_no_ring_is_needed() {
    const WALL: u8 = 1;
    let refused = |other: Kind, spins: bool, shut: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let land = (17..24).flat_map(|x| (8..13).map(move |y| (x, y)));
        let land = land.map(|(x, y)| {
            let ground = if shut && x == 22 { WALL } else { FLOOR };
            format!("[{},{ground}]", Square::new(x, y).cell())
        });
        let land: Vec<String> = land.collect();
        let up = Square::new(23, 10).cell();
        let hero = r#"{"x":20,"y":10,"dn":1,"dl":12,"dep":38}"#;
        s.take(view(
            5,
            &format!(
                r#""whole":1,"hero":{hero},"land":[{}],"ways":[{{"i":{up},"up":1}}]"#,
                land.join(",")
            ),
        ));
        s.view.monsters.push(Monster {
            species: Species::named("ogre king"),
            name: "ogre king".to_owned(),
            glyph: 'O',
            at: Square::new(20, 12),
            mood: Mood::Hostile,
            still: false,
        });
        s.pack.items = vec![
            item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed),
            Item {
                letter: Some('a'),
                worn: Worn::LEFT_RING,
                ..item(other, 1, Bless::Uncursed)
            },
            Item {
                worn: Worn::RIGHT_RING,
                ..item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed)
            },
        ];
        if spins {
            s.pack.items.push(item(Kind::RIN_POLYMORPH, 1, Bless::Uncursed));
        }
        nethack::guard::refuse(&s, &Request::keys("Ra")).is_some()
    };
    let (acts, floats) = (Kind::RIN_FREE_ACTION, Kind::RIN_LEVITATION);
    assert!(refused(acts, false, false) && !refused(acts, true, false));
    assert!(refused(floats, false, false) && !refused(floats, true, false));
    assert!(refused(floats, true, true), "its feet do not take it to the stairs");
}

/// A ring of conflict from the Sanctum was cursed on the hand on the way up, and no ring that gives another body went on beside it.
#[test]
fn a_ring_of_conflict_comes_off_once_the_amulet_is_there() {
    let mut s = State::default();
    s.hero.place = Place::new(Branch::Gehennom, 15);
    s.view.status = Some(Status::default());
    let on = |worn: Worn| Item {
        letter: Some('p'),
        worn,
        ..item(Kind::RIN_CONFLICT, 1, Bless::Uncursed)
    };
    let amulet = item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed);
    s.pack.items = vec![on(Worn::RIGHT_RING)];
    assert_eq!(s.ends_conflict(), None, "without the Amulet");
    s.pack.items.push(amulet);
    assert_eq!(s.ends_conflict(), Some('p'));
    s.hero.form = Some(Form::Worm);
    assert_eq!(s.ends_conflict(), None, "no limbs");
    s.hero.form = None;
    // A cursed weapon holds the ring of its own hand.
    let blade = Item {
        worn: Worn::WIELDED,
        name: "a cursed katana (weapon in right hand)".to_owned(),
        ..item(Kind::KATANA, 1, Bless::Cursed)
    };
    s.pack.items.push(blade);
    assert_eq!(s.ends_conflict(), None);
    s.pack.items[0] = on(Worn::LEFT_RING);
    assert_eq!(s.ends_conflict(), Some('p'));
    s.pack.items[0].bless = Bless::Cursed;
    assert_eq!(s.ends_conflict(), None);
}

/// A ring of silver falls off whoever becomes a vampire, and does not go on again (`artifact.c` `retouch_object`). It goes on a lich.
#[test]
fn a_vampire_says_nothing_with_a_ring_of_silver() {
    let ring = |kind: Kind, look: &str| Item {
        look: look.to_owned(),
        ..item(kind, 1, Bless::Uncursed)
    };
    let (control, change) = (Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH);
    let mut s = State::default();
    for (look, form, chooses) in [
        ("silver", Some(Form::Vampire), false),
        ("silver", Some(Form::Lich), true),
        ("silver", None, true),
        ("jade", Some(Form::Vampire), true),
    ] {
        s.pack.items = vec![ring(control, look)];
        s.hero.form = form;
        assert_eq!((s.chooses(), s.has_say()), (chooses, true), "{look} {form:?}");
    }
    s.hero.form = Some(Form::Vampire);
    s.pack.items = vec![ring(control, "jade"), ring(change, "silver")];
    assert!(s.chooses() && !s.morphs());
    s.hero.form = None;
    assert!(s.morphs());
    // So it is no vampire with either of them, and nobody eats his own kind for that.
    assert_eq!(s.takes_for(Form::Vampire), Form::Flayer);
    assert_eq!(s.takes_for(Form::Xorn), Form::Xorn);
    s.hero.place = Place::new(Branch::Quest, 3);
    assert_eq!(s.takes_for(Form::Vampire), Form::Lich);
    s.pack.items = vec![ring(control, "jade"), ring(change, "ivory")];
    assert_eq!(s.takes_for(Form::Vampire), Form::Vampire);
}

#[test]
fn a_ring_goes_on_the_hand_that_no_cursed_weapon_holds() {
    let (left, right) = (Worn::LEFT_RING, Worn::RIGHT_RING);
    let (pick, mattock) = (Kind::PICK_AXE, Kind::DWARVISH_MATTOCK);
    for (weapon, held, ring, cursed, chooses) in [
        (pick, "right hand", right, true, true),
        (pick, "right hand", left, false, true),
        (pick, "right hand", left, true, false),
        (pick, "left hand", left, true, true),
        (pick, "left hand", right, true, false),
        (mattock, "hands", left, false, false),
    ] {
        let mut s = State::default();
        let bless = if cursed { Bless::Cursed } else { Bless::Uncursed };
        s.pack.items = vec![
            Item {
                worn: Worn::WIELDED,
                name: format!("a cursed {weapon} (weapon in {held})"),
                ..item(weapon, 1, Bless::Cursed)
            },
            Item {
                worn: ring,
                ..item(Kind::RIN_FREE_ACTION, 1, bless)
            },
            item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed),
        ];
        assert_eq!(s.chooses(), chooses, "{weapon} in {held}, {ring:?} {bless:?}");
        s.pack.items.push(item(Kind::SCR_REMOVE_CURSE, 1, Bless::Uncursed));
        assert!(s.chooses());
    }
}

/// A drain under the 17th level takes back the teleport control that it gave a Wizard (`attrib.c` `adjabil`).
#[test]
fn a_drained_wizard_no_longer_says_where_a_leap_goes() {
    let mut s = State::default();
    s.take(says(1, "You feel controlled!"));
    assert!(s.has(Prop::TeleportControl));
    s.take(says(2, "Goodbye level 17.  You feel uncontrolled!"));
    assert!(!s.has(Prop::TeleportControl));
}

/// What the game has not told the kind of weighs what its look says, and keeps a pack out of a gap that goes over 600 by it.
#[test]
fn an_unknown_tool_or_piece_of_armor_weighs_what_it_looks_like() {
    let seen = |class, look: &str| Item {
        look: look.to_owned(),
        ..item(Kind::unknown(class), 1, Bless::Uncursed)
    };
    let weighs = |class, look| seen(class, look).weight();
    assert_eq!(weighs(Class::Tool, "harp"), 30);
    assert_eq!(weighs(Class::Tool, "horn"), 18);
    assert_eq!(weighs(Class::Tool, "bag"), 15);
    assert_eq!(weighs(Class::Armor, "wooden shield"), 30);
    // One of the four pairs weighs 30, and any look may be its own.
    for look in ["old gloves", "padded gloves", "riding gloves", "fencing gloves"] {
        assert_eq!(weighs(Class::Armor, look), 10, "{look}");
    }
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.pack
        .items
        .push(item(Kind::named("plate mail").expect("a kind"), 1, Bless::Uncursed));
    s.pack
        .items
        .push(item(Kind::named("leather armor").expect("a kind"), 1, Bless::Uncursed));
    assert!(s.way(&[]).slim);
    s.pack.items.push(seen(Class::Tool, "horn"));
    assert!(!s.way(&[]).slim);
}

/// A hero sold his wands to a keeper who was not there: they lay on the floor behind him.
#[test]
fn a_hero_knows_a_shop_without_a_keeper_by_what_the_game_says() {
    let says = |text: &str| {
        let mut s = State::default();
        s.view.messages = vec![text.to_owned()];
        s.keeperless()
    };
    assert!(says("There appears to be no shopkeeper here to receive your payment."));
    assert!(!says("You do not owe Asidonhopo anything."));
}

/// A Monk tried to go up 24 times where a monster had put him beside the stairs, as nothing told him that there are none.
#[test]
fn stairs_that_the_game_denies_are_struck_off() {
    let hero = r#"{"x":30,"y":10,"dn":1,"dl":8,"dep":36}"#;
    let (at, real) = (Square::new(30, 10), Square::new(31, 10));
    let mut s = State::default();
    let ways = [at, real].map(|q| format!(r#"{{"i":{},"up":1}}"#, q.cell()));
    let land = [at, real].map(|q| format!("[{},{FLOOR}]", q.cell()));
    let seen = format!(
        r#""whole":1,"hero":{hero},"land":[{}],"ways":[{}]"#,
        land.join(","),
        ways.join(",")
    );
    s.take(view(5, &seen));
    let ups = |s: &State| s.level().map(|l| l.ups()).unwrap_or_default();
    let here = (s.hero.place, at);
    s.view.messages = vec!["You climb up the stairs.".to_owned()];
    assert!(!s.finds_none(here) && ups(&s).len() == 2);
    s.view.messages = vec!["You can't go up here.".to_owned()];
    // It was put elsewhere since.
    assert!(!s.finds_none((s.hero.place, real)) && ups(&s).len() == 2);
    assert!(s.finds_none(here));
    assert_eq!(ups(&s), [real]);
}

/// A Priest walked for 100 seconds among the dead of his third Quest level, up to forty steps from the stairs, with four scrolls of teleportation in
/// his pack. He keeps those that his leaps to the ritual take, and four charges of the wand for the climb, but where no way leads on.
#[test]
fn a_hero_teleports_out_of_a_crowd_on_the_hard_levels_of_its_quest() {
    let (wand, scroll) = (Kind::WAN_TELEPORTATION, Kind::SCR_TELEPORTATION);
    for (level, role, foes, shut, means, control, keys) in [
        (3, Role::Priest, 3, false, (wand, 5), false, Some("zp.")),
        (3, Role::Priest, 3, false, (wand, 4), false, None),
        (3, Role::Priest, 3, false, (wand, 1), true, Some("zp.")),
        (3, Role::Priest, 0, false, (wand, 5), false, None),
        (3, Role::Priest, 0, true, (wand, 1), false, Some("zp.")),
        (3, Role::Priest, 3, false, (scroll, 4), false, Some("rp")),
        (3, Role::Priest, 3, false, (scroll, 3), false, None),
        (3, Role::Priest, 0, true, (scroll, 4), false, Some("rp")),
        // Others are plain. Nobody teleports on the first, and on the last neither a Rogue nor a Samurai.
        (4, Role::Priest, 3, false, (wand, 5), false, None),
        (1, Role::Priest, 3, true, (wand, 5), false, None),
        (6, Role::Priest, 0, true, (wand, 5), false, Some("zp.")),
        (6, Role::Rogue, 0, true, (wand, 5), false, None),
    ] {
        let stairs = Square::new(40, 8);
        let land: Vec<_> = (10..=40u8)
            .filter(|x| !shut || *x != 30)
            .map(|x| format!("[{},{FLOOR}]", Square::new(x, 8).cell()))
            .collect();
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let seen = format!(
            r#""whole":1,"hero":{{"x":12,"y":8,"dn":3,"dl":{level},"dep":17}},"land":[{}],"ways":[{{"i":{},"up":{}}}]"#,
            land.join(","),
            stairs.cell(),
            u8::from(level == 6)
        );
        s.hero.role = role;
        s.take(view(5, &seen));
        if role == Role::Rogue {
            // A level gets its name once the rows of an answer are in.
            s.read(Answer {
                outcome: Outcome::Done,
                view: View::default(),
                rows: Vec::new(),
            });
        }
        s.reached.extend([Goal::Xl, Goal::Wand]);
        s.legs.quest.admitted = true;
        if level == 6 {
            s.pack.items.push(item(Kind::BELL_OF_OPENING, 1, Bless::Uncursed));
        }
        s.view.monsters = (0..foes)
            .map(|n| Monster {
                species: Species::named("ghoul"),
                name: "ghoul".to_owned(),
                glyph: 'Z',
                at: Square::new(13 + n, 8),
                mood: Mood::Hostile,
                still: false,
            })
            .collect();
        let (kind, n) = means;
        let count = if kind == scroll { n } else { 1 };
        s.pack.items.push(Item {
            letter: Some('p'),
            spe: i16::try_from(n).expect("a few"),
            ..item(kind, count, Bless::Uncursed)
        });
        if control {
            s.hero.own.insert(Prop::TeleportControl);
        }
        let case = format!("level {level} {role:?} {foes} foes, shut {shut}, {kind:?} {n}, control {control}");
        assert_eq!(s.blinks().as_deref(), keys, "{case}");
    }
}

/// Till the ritual a cursed relic comes before a potion that wants a curse, and gets the only scroll there is.
#[test]
fn a_cursed_relic_gets_the_last_scroll_of_remove_curse() {
    for (bell, scrolls, spares) in [
        (Bless::Cursed, 1, false),
        (Bless::Cursed, 2, true),
        (Bless::Uncursed, 1, true),
        (Bless::Uncursed, 0, false),
    ] {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.pack.items.push(item(Kind::BELL_OF_OPENING, 1, bell));
        if scrolls > 0 {
            s.pack
                .items
                .push(item(Kind::SCR_REMOVE_CURSE, scrolls, Bless::Uncursed));
        }
        assert_eq!(s.spares_cure(), spares, "{bell:?} {scrolls}");
    }
}

/// Eight that an air elemental can do nothing to stood about a Tourist on Air, and nothing to him: what his ring makes of him there breaks out of them.
#[test]
fn an_air_elemental_shut_in_on_air_becomes_a_dragon() {
    let on = |dl: i16, dep: i16, hemmed: bool| {
        let mut s = State {
            dungeon: Arc::new(Dungeon::new("r".into())),
            ruleset: &NO_WISHSCUM,
            hemmed,
            ..State::default()
        };
        let hero = format!(r#""whole":1,"hero":{{"x":42,"y":6,"dn":7,"dl":{dl},"dep":{dep}}}"#);
        s.take(view(5, &hero));
        s.suited()
    };
    assert_eq!(on(4, -2, true), Form::Dragon);
    assert_eq!(on(4, -2, false), Form::Air);
    assert_eq!(on(3, -3, true), Form::Dragon, "on Fire");
    assert_eq!(on(3, -3, false), Form::Air);
    assert_eq!(on(2, -4, true), Form::Air, "on Water");
}

/// A Samurai stood four looks long on one square of Air as a dragon, with somebody turned to dust in each, and his life was ended as one shut in.
#[test]
fn a_dragon_that_fights_where_it_stands_on_air_is_not_shut_in() {
    let mut course = Course::begun(&State::default(), Duration::ZERO, 0);
    course.shut = 3;
    let (air, dragon) = (Some(Form::Air), Some(Form::Dragon));
    assert_eq!(course.shut_after(true, true, (air, air), false), 4);
    assert_eq!(course.shut_after(true, true, (None, None), false), 4, "in its own body");
    assert_eq!(course.shut_after(true, true, (air, air), true), 0, "it killed");
    assert_eq!(course.shut_after(true, true, (air, dragon), false), 0);
    assert_eq!(course.shut_after(true, true, (dragon, dragon), false), 0);
    assert_eq!(course.shut_after(true, true, (dragon, air), false), 0, "a new body");
    assert_eq!(course.shut_after(true, false, (air, air), false), 0, "it moved");
    assert_eq!(
        course.shut_after(false, true, (dragon, dragon), true),
        4,
        "on another plane"
    );
}

/// Whoever stands about a wall of water is not seen from in it: an arch-lich in there that does not mean to go through strikes them and climbs out
/// before it does anything else, and is saved elsewhere.
#[test]
fn an_arch_lich_in_a_wall_of_water_is_under_water() {
    let at = Square::new(25, 13);
    let lich_among = |walls: fn(Square) -> bool| {
        let land: Vec<String> = (0..CELLS)
            .map(|c| format!("[{c},{},1]", if walls(Square::of_cell(c)) { 48 } else { 19 }))
            .collect();
        let mut s = State {
            dungeon: Arc::new(Dungeon::new("r".into())),
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let hero = format!(r#"{{"x":{},"y":{},"dn":1,"dl":12,"dep":38}}"#, at.x, at.y);
        s.take(view(
            1,
            &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
        ));
        s.hero.form = Some(Form::Lich);
        (s.hero.hp, s.hero.hp_max) = (110, 110);
        s
    };
    let mut alone = lich_among(|q| q == Square::new(25, 13));
    assert!(alone.submerged());
    alone.hero.form = None;
    assert!(!alone.submerged());
    let mut maze = lich_among(|q| q.x == 25);
    maze.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(maze.submerged());
    // A xorn with the Amulet goes through on purpose.
    maze.hero.form = Some(Form::Xorn);
    assert!(!maze.submerged());
    let wades = |x| maze.way(&[]).wades(maze.level().expect("a level"), Square::new(x, 12));
    assert!(wades(25), "its step into one takes an `m`");
    assert!(!wades(24));
}

/// A harp or a flute that nobody has named is known for a plain one by its sound, and no copy plays that in a crowd again.
#[test]
fn an_instrument_that_only_sounds_is_known_for_a_plain_one() {
    for (kind, name, magic, plain) in [
        (
            Kind::MAGIC_HARP,
            "a harp",
            "Your harp produces very attractive music.",
            "Your harp produces a lilting melody.",
        ),
        (
            Kind::MAGIC_FLUTE,
            "a flute",
            "The flute produces soft music.",
            "The flute toots.",
        ),
        (
            Kind::MAGIC_FLUTE,
            "a flute",
            "The flute produces soft music.",
            "The flute trills.",
        ),
    ] {
        let one = Item {
            id: 7,
            name: name.to_owned(),
            ..item(kind, 1, Bless::Uncursed)
        };
        let mut s = State::default();
        s.pack.items.push(one);
        s.take(says(1, magic));
        assert!(s.found.toneless.is_empty(), "{magic}");
        s.take(says(2, plain));
        assert!(s.found.toneless.contains(&7), "{plain}");
    }
}

/// What nobody named tells itself by the words of who fumbles, and comes off again.
#[test]
fn a_hero_that_stumbles_knows_its_gloves() {
    let worn = |id, look: &str| {
        let mut i = item(Kind::unknown(Class::Armor), 1, Bless::Uncursed);
        (i.id, i.letter, i.look, i.worn) = (id, Some((b'a' + id as u8) as char), look.to_owned(), Worn(1));
        i
    };
    let wears = |donned| {
        let mut s = State::default();
        s.pack.items = vec![worn(1, "snow boots"), worn(2, "riding gloves"), worn(3, "hard shoes")];
        s.found.donned = Some(donned);
        s
    };
    let kinds = |s: &State| s.pack.items.iter().map(|i| i.kind).collect::<Vec<_>>();
    let unknown = Kind::unknown(Class::Armor);
    for said in [
        "You trip over your own feet.  You make a lot of noise!",
        "You stumble.",
        "You fumble and drop your pick-axe.",
    ] {
        let mut s = wears(2);
        s.take(says(5, "You miss wildly and stumble forwards."));
        assert!(s.hampered().is_none());
        s.take(says(6, said));
        assert_eq!(kinds(&s), [unknown, Kind::GAUNTLETS_OF_FUMBLING, unknown], "{said}");
        assert_eq!(s.hampered(), Some('c'));
        s.take(says(7, said));
        assert_eq!(kinds(&s)[0], unknown, "while it has them on");
    }
    let mut s = wears(1);
    s.take(says(6, "You flounder."));
    assert_eq!(kinds(&s), [Kind::FUMBLE_BOOTS, unknown, unknown]);
    // Whoever crosses ice slips in the same words.
    let mut s = State {
        dungeon: Arc::new(Dungeon::new("r".into())),
        ..wears(2)
    };
    let ice = Square::new(20, 5).cell();
    s.take(view(
        5,
        &format!(r#""whole":1,"hero":{{"x":5,"y":5,"dn":0,"dl":8,"dep":8}},"land":[[{ice},39,1]]"#),
    ));
    s.take(says(6, "You stumble."));
    assert!(s.hampered().is_none());
}

/// A cursed scroll of teleportation asks who has teleport control to what level, and any other where on this one.
#[test]
fn a_cursed_scroll_of_teleportation_is_told_by_its_question() {
    let asks = |prompt: &str| {
        let mut s = State::default();
        s.view.prompt = Some(prompt.to_owned());
        s.asks_level()
    };
    assert!(asks("To what level do you want to teleport?"));
    assert!(!asks("Where do you want to be teleported?"));
    assert!(!State::default().asks_level());
}

/// A part of a level that is solid rock shows no floor to whoever stands in it.
#[test]
fn a_hero_looks_at_each_part_of_a_level_before_it_comes_to_one_again() {
    let mut s = State {
        dungeon: Arc::new(Dungeon::new("r".into())),
        ..State::default()
    };
    let hero = r#"{"x":10,"y":5,"dn":0,"dl":20,"dep":20}"#;
    s.take(view(5, &format!(r#""whole":1,"hero":{hero},"land":[]"#)));
    let parts = |s: &State| {
        let combed = s.found.combed.as_ref().map_or(&[][..], |(_, mids)| mids);
        past::unseen(s.level().expect("a level"), combed)
    };
    let all = parts(&s);
    let mut looked = Vec::new();
    for _ in 0..all.len() {
        s.hero.at = parts(&s)[0];
        looked.push(s.hero.at);
        past::combs(&mut s);
    }
    assert_eq!(looked, all);
    assert_eq!(parts(&s), all, "they all come round again");
}

/// A cursed pick-axe stuck to a Valkyrie's hand, her sword in the pack.
#[test]
fn a_hero_frees_its_hand_of_a_cursed_pick_by_a_scroll_that_it_can_spare() {
    let thing = |id: u32, kind, count, bless| Item {
        id,
        letter: Some((b'a' + id as u8) as char),
        ..item(kind, count, bless)
    };
    let holds = |cures: u32| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.role = Role::Valkyrie;
        s.view.status = Some(Status::default());
        let mut pick = thing(0, Kind::PICK_AXE, 1, Bless::Cursed);
        pick.worn = Worn::WIELDED;
        s.pack.items = vec![pick, thing(1, Kind::LONG_SWORD, 1, Bless::Uncursed)];
        if cures > 0 {
            s.pack
                .items
                .push(thing(2, Kind::SCR_REMOVE_CURSE, cures, Bless::Uncursed));
        }
        s
    };
    assert_eq!(holds(2).unclasps_pick(), Some('c'));
    assert_eq!(holds(1).unclasps_pick(), None, "the ritual may ask for it");
    let mut s = holds(1);
    s.pack
        .items
        .push(thing(3, Kind::SCR_ENCHANT_WEAPON, 1, Bless::Uncursed));
    assert_eq!(s.unclasps_pick(), Some('d'));
    s.pack.items.remove(1);
    assert_eq!(s.unclasps_pick(), None, "with nothing better to fight with");
    let mut s = holds(2);
    s.pack.items[0].bless = Bless::Uncursed;
    assert_eq!(s.unclasps_pick(), None, "it lets go of that by itself");
}

/// Copies of a fight came out of it well, with a shopkeeper after them, and the hero went on as one.
#[test]
fn a_copy_that_angers_a_shopkeeper_counts_for_less() {
    let with = |mood| {
        let mut s = State::default();
        s.hero.at = Square::new(20, 5);
        s.view.monsters.push(Monster {
            species: Some(Species::SHOPKEEPER),
            name: "shopkeeper".to_owned(),
            glyph: '@',
            at: Square::new(21, 5),
            mood,
            still: false,
        });
        s
    };
    let (calm, angry) = (with(Mood::Peaceful), with(Mood::Hostile));
    assert!(angry.wronged(&calm) > 0);
    assert_eq!((calm.wronged(&calm), angry.wronged(&angry)), (0, 0));
}

/// In a room full of webs the game asks before a step at each of them, caught in one or not.
#[test]
fn a_hero_in_a_web_pulls_at_no_other_trap() {
    /// The mark of a web.
    const WEB: i32 = 66;
    let at = Square::new(30, 10);
    let hero = r#"{"x":30,"y":10,"dn":0,"dl":1,"dep":1}"#;
    let caught = |webs: &[Square]| {
        let land = at.around().map(|(_, q)| q).chain([at]);
        let land = land.map(|q| format!("[{},{}]", q.cell(), if webs.contains(&q) { WEB } else { 19 }));
        let land: Vec<String> = land.collect();
        let mut s = State::default();
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
        ));
        s
    };
    let aslant = |d: &Dir| d.diagonal();
    let corners: Vec<Square> = at.around().filter(|(d, _)| d.diagonal()).map(|(_, q)| q).collect();
    assert!(caught(&[]).pulls().as_ref().is_some_and(aslant), "out of a bear trap");
    assert_eq!(caught(&corners).pulls(), None, "a bear trap among webs");
    let mut webs = corners;
    webs.push(at);
    let way = caught(&webs).pulls();
    assert!(way.is_some_and(|d| !d.diagonal()), "{way:?}");
    webs.extend(at.around().map(|(_, q)| q));
    assert_eq!(caught(&webs).pulls(), None);
}

/// A Knight in the Mines had nothing to dig with, and a mattock lay before him.
#[test]
fn a_hero_with_no_pick_axe_digs_with_a_mattock() {
    let thing = |id: u32, kind, worn| Item {
        id,
        letter: Some((b'a' + id as u8) as char),
        worn,
        ..item(kind, 1, Bless::Uncursed)
    };
    let shield = Kind::named("small shield").expect("a kind");
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.role = Role::Knight;
    s.pack.items = vec![
        Item {
            artifact: Some(Artifact::Excalibur),
            ..thing(0, Kind::LONG_SWORD, Worn::WIELDED)
        },
        thing(1, shield, Worn(8)),
    ];
    assert!(s.wants_name("a dwarvish mattock"));
    assert!(!s.two_handed() && s.pick().is_none());
    // The shield comes off for it first.
    s.pack.items.push(thing(2, Kind::DWARVISH_MATTOCK, Worn(0)));
    assert!(s.two_handed() && s.pick().is_none() && !s.wants_name("a dwarvish mattock"));
    s.pack.items[1].worn = Worn(0);
    assert_eq!(s.pick(), Some('c'));
    assert!(s.digs());
    // In a fight it has its sword in hand again.
    assert_eq!(s.weapon().map(|i| i.id), Some(0));
    s.pack.items[2].bless = Bless::Cursed;
    assert_eq!(s.pick(), None);
    s.pack.items[2].bless = Bless::Uncursed;
    s.pack.items.push(thing(3, Kind::PICK_AXE, Worn(0)));
    assert!(
        s.pick() == Some('d') && !s.two_handed(),
        "with a pick-axe it wants none"
    );
}

/// A Wizard in cursed gauntlets of fumbling wrote maps that lay at his feet unread.
#[test]
fn what_slips_from_a_hand_is_known_by_its_name() {
    let said = "Oops!  The scroll of magic mapping slips out of your grasp!";
    assert_eq!(ink::slipped(said), Some("scroll of magic mapping"));
    assert_eq!(ink::slipped("The Rogue slips out of your grasp!"), None);
}

/// A Monk's own body in the rock of a lair became an arch-lich by his ring, which goes nowhere there.
#[test]
fn a_hero_in_the_rock_becomes_what_goes_through_it() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        dungeon: Arc::new(Dungeon::new("r".into())),
        ..State::default()
    };
    let hero = r#"{"x":47,"y":6,"dn":1,"dl":10,"dep":37}"#;
    // A floor that may lead on, and a square of one that the rock shuts in.
    let (floor, pocket) = (Square::new(50, 6), Square::new(60, 6));
    let land = [floor, Square::new(51, 6), pocket].map(|q| format!("[{},{FLOOR}]", q.cell()));
    s.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
    ));
    let on = |kind| Item {
        worn: Worn::LEFT_RING,
        ..item(kind, 1, Bless::Uncursed)
    };
    s.pack.items = vec![
        on(Kind::RIN_POLYMORPH),
        on(Kind::RIN_POLYMORPH_CONTROL),
        item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed),
    ];
    s.view.prompt = Some("Become what kind of monster? [type the name]".to_owned());
    let becomes = |s: &State| format!("{:?}", s.becomes().expect("an answer"));
    assert!(s.walled() && becomes(&s).contains("xorn"), "{}", becomes(&s));
    s.hero.form = Some(Form::Lich);
    assert!(becomes(&s).contains("xorn"));
    s.hero.at = floor;
    assert!(!s.walled() && becomes(&s).contains("arch-lich"));
    s.hero.at = pocket;
    assert!(s.pocketed() && becomes(&s).contains("xorn"));
    s.pack.items.pop();
    assert!(becomes(&s).contains("arch-lich"), "without the Amulet");
}

/// A Priest zapped his nemesis into a lich, who fled with the Bell, and each of 14 lives began from a save made after that.
#[test]
fn a_line_goes_back_to_before_its_nemesis_became_another() {
    let on = |turn, changed: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.role, s.hero.turn) = (Role::Priest, turn);
        (s.hero.hp, s.hero.hp_max, s.hero.xl) = (80, 80, 20);
        s.hero.place = Place::new(Branch::Quest, 5);
        s.legs.quest.admitted = true;
        s.reached.insert(Goal::Wand);
        if changed {
            s.legs.holders.push(Holder {
                relic: Kind::BELL_OF_OPENING,
                species: Species::LICH,
                at: s.spot(),
                stolen: false,
                dead: false,
            });
        }
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    assert!(!on(1, false).may_miss_bell() && on(1, true).may_miss_bell());
    let point = |s: State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s),
    };
    let points = BTreeMap::from([
        (PointId(1), point(on(100, false))),
        (PointId(2), point(on(200, true))),
        (PointId(3), point(on(300, true))),
    ]);
    let ends = |n: u32| {
        let mut games = BTreeMap::from([(GameId(1), game(on(300, true), 1, 0))]);
        for i in 0..n {
            let mut line = game(on(400, true), 1, 2);
            line.origin = Origin::Restored {
                point: PointId(3 - i % 2),
                after: None,
            };
            line.stage = Stage::Ended;
            line.end = Some(End::Restore("the relic it hunts is lost".to_owned()));
            games.insert(GameId(2 + i), line);
        }
        let run = Archive {
            now: Duration::from_secs(600),
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games,
            points: points.clone(),
        };
        race(&NO_WISHSCUM).restore(&run, GameId(1 + n)).expect("a save").point
    };
    assert_ne!(ends(1), PointId(1));
    assert_eq!(ends(2), PointId(1));
}

/// The potion that lifts a level counts for one, and a Valkyrie whose last one froze was sent back for it three times.
#[test]
fn no_line_goes_back_for_a_potion_that_it_lost() {
    let on = |level, lifts: u32| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Gehennom, level);
        s.dungeon = {
            let mut dungeon = Dungeon::new("r".into());
            dungeon.deepest(Place::new(Branch::Gehennom, 20));
            Arc::new(dungeon)
        };
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        if lifts > 0 {
            s.pack.items.push(item(Kind::POT_GAIN_LEVEL, lifts, Bless::Cursed));
        }
        s
    };
    let line = on(19, 0);
    assert!(ground::regrets(&on(19, 1), &line), "on the same level");
    assert!(ground::regrets(&on(19, 0), &line));
    let above = on(18, 0);
    assert_eq!(ground::regrets(&above, &line), above.depth() >= line.depth());
}

/// A Barbarian laid his pick-axe down for the climb and took it up again 16 times on one level.
#[test]
fn no_pick_axe_is_taken_up_that_is_laid_down_again_at_once() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 7);
    s.pack.items.push(Item {
        worn: Worn::LEFT_RING,
        ..item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed)
    });
    s.pack.items.push(item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed));
    let mail = Kind::named("plate mail").expect("a kind");
    s.pack.items.push(item(mail, 1, Bless::Uncursed));
    assert!(s.chooses() && s.too_heavy_with(0));
    assert!(s.wants_name("a pick-axe"), "on its way down it digs");
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(!s.wants_name("a pick-axe"));
    s.pack.items.retain(|i| i.kind != mail);
    assert!(s.wants_name("a pick-axe"), "light enough with it");
}

/// A Ranger dug at one wall of the Wizard's Tower for 249 s with a mattock, and nothing kept in mind that the game had called it too hard.
#[test]
fn a_wall_too_hard_for_a_mattock_is_not_dug_at_again() {
    for kind in [Kind::PICK_AXE, Kind::DWARVISH_MATTOCK] {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: Arc::new(Dungeon::new("r".into())),
            ..State::default()
        };
        let (at, wall) = (Square::new(20, 10), Square::new(21, 10));
        let hero = r#"{"x":20,"y":10,"dn":1,"dl":9,"dep":35}"#;
        let land = format!("[{},{FLOOR}],[{},1]", at.cell(), wall.cell());
        s.take(view(5, &format!(r#""whole":1,"hero":{hero},"land":[{land}]"#)));
        s.pack.items.push(Item {
            letter: Some('a'),
            ..item(kind, 1, Bless::Uncursed)
        });
        let hard = |s: &State| s.level().expect("a level").undiggable(wall);
        assert!(!hard(&s));
        s.does(&Request::keys(r"aal\e").json());
        s.take(says(6, "You continue digging.  This wall is too hard to dig into."));
        assert!(hard(&s), "{kind}");
    }
}

/// Heroes drank themselves out of Orcus' town with him and his zombies beside them, who came along, and died on the level above.
#[test]
fn who_stands_beside_it_comes_along_and_is_stepped_away_from() {
    let at = Square::new(20, 10);
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        dungeon: Arc::new(Dungeon::new("r".into())),
        ..State::default()
    };
    let land: Vec<String> = (17..24)
        .flat_map(|x| (8..13).map(move |y| format!("[{},{FLOOR}]", Square::new(x, y).cell())))
        .collect();
    let hero = r#"{"x":20,"y":10,"dn":1,"dl":12,"dep":38}"#;
    s.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
    ));
    let beside = |name: &str, still| Monster {
        species: Species::named(name),
        name: name.to_owned(),
        glyph: '&',
        at: Square::new(21, 10),
        mood: Mood::Hostile,
        still,
    };
    assert!(!s.trailed());
    for (name, still, comes) in [
        ("Orcus", false, true),
        ("Orcus", true, false),
        ("cockatrice", false, false),
    ] {
        s.view.monsters = vec![beside(name, still)];
        assert_eq!(s.trailed(), comes, "{name}, still {still}");
    }
    s.view.monsters = vec![beside("human zombie", false)];
    let to: BTreeSet<Square> = (0..8).filter_map(|n| at.step(s.sidles(n)?, 1)).collect();
    assert!(to.len() > 1 && to.iter().all(|q| q.x == 19), "{to:?}");
}

/// A Rogue and a Valkyrie went on as copies that had lost their speed boots on the Quest, at the price of any other piece of armor.
#[test]
fn speed_boots_that_are_gone_cost_a_copy_dear() {
    let shod = |on: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Quest, 1);
        if on {
            let boots = item(Kind::SPEED_BOOTS, 1, Bless::Uncursed);
            s.pack.items.push(Item {
                worn: Worn(0x20),
                ..boots
            });
        }
        s
    };
    let (had, mut lost) = (shod(true), shod(false));
    assert!(lost.barefoot(&had) && !had.barefoot(&had) && !lost.barefoot(&lost));
    assert!(lost.wants_name("a pair of speed boots") && !had.wants_name("a pair of speed boots"));
    // A worm's feet threw them off, and they lie there.
    lost.found.shed = Some((lost.hero.place, lost.hero.at, vec!["+2 pair of speed boots".to_owned()]));
    assert!(!lost.barefoot(&had));
}

/// A Caveman's dragon got away over five levels of the Quest, and each of 12 lives went on from a save with an empty wand. The last from before he met it
/// held seven charges.
#[test]
fn a_line_goes_back_to_before_it_met_a_nemesis_that_roams() {
    let role = Role::Caveman;
    let on = |turn, met: bool, charges| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.role, s.hero.turn) = (role, turn);
        (s.hero.hp, s.hero.hp_max) = (80, 80);
        // It grew and dressed on the hunt, and by that its later saves are the better ones.
        (s.hero.ac, s.hero.xl) = if met { (-20, 24) } else { (10, 20) };
        s.hero.place = Place::new(Branch::Quest, 5);
        s.legs.quest.admitted = true;
        s.reached.insert(Goal::Wand);
        // With a leap in the pack it does not count as one that has run dry.
        s.pack.items = vec![
            Item {
                spe: charges,
                ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
            },
            item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed),
        ];
        if met {
            s.sighted.push(Sighting {
                species: role.info().nemesis,
                turn,
                at: s.spot(),
                peaceful: false,
            });
        }
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    assert!(!on(1, false, 7).hunts_bell() && on(1, true, 0).hunts_bell());
    // One who fell roams no more, and the Bell lies where he did.
    let mut slain = on(1, true, 0);
    slain.kills.push(Kill {
        species: role.info().nemesis,
        turn: 1,
        at: slain.spot(),
    });
    assert!(!slain.hunts_bell() && slain.may_miss_bell());
    let point = |s: State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s),
    };
    let from = |before: i16, n: u32, end: End| {
        let points = BTreeMap::from([
            (PointId(1), point(on(100, false, before))),
            (PointId(2), point(on(200, true, 1))),
            (PointId(3), point(on(300, true, 1))),
            // Each life leaves one that nobody has begun from.
            (PointId(4), point(on(400, true, 1))),
        ]);
        let mut games = BTreeMap::from([(GameId(1), game(on(300, true, 1), 1, 0))]);
        for i in 0..n {
            let mut line = game(on(400, true, 1), 1, 2);
            line.origin = Origin::Restored {
                point: PointId(3 - i % 2),
                after: None,
            };
            line.stage = Stage::Ended;
            line.end = Some(end.clone());
            games.insert(GameId(2 + i), line);
        }
        let run = Archive {
            now: Duration::from_secs(600),
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games,
            points,
        };
        race(&NO_WISHSCUM).restore(&run, GameId(1 + n)).expect("a save").point
    };
    let lost = || End::Restore("the relic it hunts is lost".to_owned());
    let died = || End::Died("killed by a dragon".to_owned());
    assert_ne!(from(7, 2, died()), PointId(1));
    assert_eq!(from(7, 4, died()), PointId(1));
    // Some die on a screen that closes before the last words are read.
    assert_eq!(from(7, 4, End::Exited("its terminal closed".to_owned())), PointId(1));
    assert_eq!(from(7, 2, lost()), PointId(1));
    assert_ne!(from(1, 4, died()), PointId(1), "that one holds nothing more");
}

/// A hero above the Sanctum after the ritual, with the ring that says into what and a wand of polymorph of so many charges.
fn above_the_sanctum(charges: i16) -> State {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let place = Place::new(Branch::Gehennom, 20);
    s.hero.place = place;
    s.hero.deeds.insert(Deed::Invoked);
    let mut dungeon = Dungeon::new("r".into());
    dungeon.deepest(place);
    s.dungeon = Arc::new(dungeon);
    s.view.status = Some(Status::default());
    s.pack.items = vec![
        Item {
            letter: Some('a'),
            spe: charges,
            ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
        },
        item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed),
    ];
    s
}

/// A Caveman and a Priest each spent the last charge there on a vampire, which teleports nowhere in the Sanctum.
#[test]
fn the_last_charge_above_the_sanctum_is_an_arch_lichs() {
    let body = |charges, leaps: Option<(Kind, Bless)>| {
        let mut s = above_the_sanctum(charges);
        s.pack.items.extend(leaps.map(|(kind, bless)| item(kind, 1, bless)));
        climb::body(&s)
    };
    let (scroll, wand) = (Kind::SCR_TELEPORTATION, Kind::WAN_TELEPORTATION);
    for charges in [0, 1, 5] {
        assert_eq!(body(charges, Some((scroll, Bless::Uncursed))), Form::Lich);
        assert_eq!(
            body(charges, Some((wand, Bless::Uncursed))),
            Form::Lich,
            "an empty one has a last charge"
        );
    }
    assert_eq!(
        body(1, Some((scroll, Bless::Cursed))),
        Form::Vampire,
        "that leads off the level"
    );
    assert_eq!(body(1, None), Form::Vampire, "with nothing to teleport by");
    let mut s = above_the_sanctum(1);
    s.pack.items.push(item(scroll, 1, Bless::Uncursed));
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(!s.goes_as_lich(), "with the Amulet");
    s.pack.items.pop();
    s.hero.place.level -= 1;
    assert!(!s.goes_as_lich(), "on the level above");
}

/// A Tourist with a Strength of 3 had the power for a teleport at will, and asked for one as a tengu for 151 s.
#[test]
fn who_is_too_weak_teleports_not_at_will() {
    for (line, wills) in [
        ("St:3 Dx:9 Co:11 Pw:95(95)", false),
        ("St:4 Dx:9 Co:11 Pw:95(95)", true),
        ("St:18/02 Dx:9 Co:11 Pw:30(95)", true),
        ("St:18 Dx:9 Co:11 Pw:29(95)", false),
    ] {
        let mut s = State::default();
        s.view.text = line.to_owned();
        assert_eq!(s.wills(), wills, "{line}");
    }
}

/// A Valkyrie pushed at a boulder in the only passage, held six charges of striking a second later, and stood behind it for 139 s.
#[test]
fn a_boulder_that_did_not_move_is_no_wall_for_good() {
    let mut s = State::default();
    let hero = r#"{"x":18,"y":12,"dn":1,"dl":10,"dep":35}"#;
    s.take(view(5, &format!(r#""whole":1,"hero":{hero}"#)));
    let (place, rock, other) = (s.hero.place, Square::new(18, 10), Square::new(20, 10));
    let dungeon = Arc::make_mut(&mut s.dungeon);
    dungeon.firm(place, rock);
    dungeon.firm(place, other);
    dungeon.loosens(place, &[rock]);
    let level = s.level().expect("the level");
    assert!(!level.firm(rock) && level.firm(other));
}

/// The last charge of a wand that digs is wrested where the floor opens, and not where the Wizard's Tower may be.
#[test]
fn no_last_charge_is_wrested_into_a_floor_that_may_be_the_towers() {
    let mut s = State::default();
    s.pack.items.push(Item {
        letter: Some('d'),
        ..item(Kind::WAN_DIGGING, 1, Bless::Uncursed)
    });
    for (level, wrests) in [(10, true), (11, false), (18, false), (19, true)] {
        s.hero.place = Place::new(Branch::Gehennom, level);
        assert_eq!(s.wrests().is_some(), wrests, "level {level}");
    }
}

/// With the Amulet at the far end of the Valley, in a body, with the two rings that change it or without them.
fn in_the_valley(energy: u32, form: Form, rings: bool) -> State {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let land: Vec<_> = (3..=68u8)
        .map(|x| format!("[{},{FLOOR}]", Square::new(x, 10).cell()))
        .collect();
    let seen = format!(
        r#""whole":1,"hero":{{"x":4,"y":10,"dn":1,"dl":1,"dep":26}},"land":[{}],"ways":[{{"i":{},"up":1}}]"#,
        land.join(","),
        Square::new(68, 10).cell()
    );
    let row = view(5, &seen);
    s.read(Answer {
        outcome: Outcome::Done,
        view: View::default(),
        rows: vec![row],
    });
    s.view.text = format!("St:18 Dx:9 Co:11 Pw:{energy}(95)");
    s.hero.form = Some(form);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    let both = [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH];
    s.pack
        .items
        .extend(both.iter().filter(|_| rings).map(|k| item(*k, 1, Bless::Uncursed)));
    assert!(s.at_special("valley"));
    s
}

/// What covets a relic teleports where a level bars that to others (`teleport.c` `noteleport_level`), and an arch-lich covets the Book. Only a lord of
/// demons on the level keeps it from that.
#[test]
fn a_hero_with_a_power_of_its_own_teleports_up_out_of_the_valley_as_an_arch_lich() {
    let stands = in_the_valley;
    let vaults = |s: &State| jump::vaults(s);
    let mut s = stands(60, Form::Lich, false);
    assert!(!vaults(&s), "nobody knows of the power");
    s.take(says(6, "You don't know that spell."));
    assert!(!vaults(&s) && s.found.power == Some(false), "it has none");
    s.take(says(7, "You feel very jumpy."));
    assert!(vaults(&s), "of the Wizard whom a worm swallowed");
    // Each of these alone is against it.
    for (energy, form, rings, told, why) in [
        (29, Form::Lich, true, "", "without the energy"),
        (60, Form::Xorn, false, "", "no lich, and no way to be one"),
        (60, Form::Lich, true, "You feel less jumpy.", "a gremlin took the power"),
    ] {
        let mut s = stands(energy, form, rings);
        s.found.power = Some(true);
        s.take(says(8, told));
        assert!(!vaults(&s), "{why}");
    }
    let mut s = stands(60, Form::Xorn, true);
    s.found.power = Some(true);
    assert!(vaults(&s), "with the rings it becomes one");
    // A lord of demons kept it from that, until he is dead.
    s.found.refused = Some(s.hero.place);
    assert!(!vaults(&s), "it asks there no more");
    s.take(says(9, "You kill Asmodeus!"));
    assert!(vaults(&s), "the lord is dead");
    let mut s = stands(60, Form::Lich, true);
    s.found.power = Some(true);
    s.hero.at = Square::new(60, 10);
    assert!(!vaults(&s), "it walks the last steps");
    s.hero.at = Square::new(4, 10);
    s.pack.items.retain(|i| i.kind != Kind::AMULET_OF_YENDOR);
    assert!(!vaults(&s), "on the way down");
}

/// A Wizard came up out of his tower by three scrolls of teleportation as an arch-lich, and others with charges in the wand walked there for minutes.
#[test]
fn an_arch_lich_teleports_up_by_what_it_can_spare_where_it_has_no_power_of_its_own() {
    let with = |form: Form, rings: bool, scrolls: u32, charges: i16| {
        let mut s = in_the_valley(60, form, rings);
        s.found.power = Some(false);
        let scroll = Item {
            letter: Some('s'),
            ..item(Kind::SCR_TELEPORTATION, scrolls, Bless::Uncursed)
        };
        let wand = Item {
            letter: Some('w'),
            spe: charges,
            ..item(Kind::WAN_TELEPORTATION, 1, Bless::Uncursed)
        };
        s.pack.items.extend([scroll, wand].into_iter().filter(|i| i.count > 0));
        s
    };
    for (form, rings, scrolls, charges, goes, why) in [
        (Form::Lich, false, 2, 0, true, "one of two scrolls"),
        (Form::Lich, false, 0, 2, true, "one of two charges"),
        (Form::Lich, false, 1, 1, true, "one of the two"),
        (Form::Lich, false, 1, 0, false, "the last is for the Astral Plane"),
        (Form::Lich, false, 0, 1, false, "the last charge too"),
        (
            Form::Xorn,
            true,
            0,
            2,
            true,
            "the ring of polymorph changes it for nothing",
        ),
        (Form::Xorn, false, 0, 2, false, "no charge of polymorph goes for that"),
    ] {
        assert_eq!(jump::vaults(&with(form, rings, scrolls, charges)), goes, "{why}");
    }
    let mut s = with(Form::Lich, false, 3, 0);
    for i in &mut s.pack.items {
        i.bless = Bless::Cursed;
    }
    assert!(!jump::vaults(&s), "cursed ones leave the level, or nothing happens");
    let mut s = with(Form::Lich, false, 3, 0);
    s.hero.conditions = Conditions::BLIND;
    assert!(!jump::vaults(&s), "it reads nothing");
}

/// A Tourist with the Amulet waded through Juiblex' swamp as a xorn where land led round the water, and four scrolls of charging turned blank.
#[test]
fn a_xorn_goes_round_the_swamps_water_for_the_sake_of_its_scrolls_of_charging() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    // Water all over, but for a strip of land with a bend in it.
    let all = (1..80).flat_map(|x| (1..21).map(move |y| (x, y)));
    let land = all.map(|(x, y)| {
        let strip = (10..=30).contains(&x) && y == 12 || [10, 30].contains(&x) && (10..=12).contains(&y);
        format!("[{},{}]", Square::new(x, y).cell(), if strip { FLOOR } else { 38 })
    });
    let land: Vec<String> = land.collect();
    let hero = r#"{"x":10,"y":10,"dn":1,"dl":5,"dep":31}"#;
    s.read(Answer {
        outcome: Outcome::Done,
        view: View::default(),
        rows: vec![view(
            5,
            &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
        )],
    });
    assert_eq!(s.dungeon.special("juiblex"), Some(s.hero.place));
    s.hero.form = Some(Form::Xorn);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    let bathes = |s: &State, to| {
        let level = s.level().expect("the swamp");
        let path = route(level, s.hero.at, to, &s.way(&[])).expect("a way");
        path.iter().any(|(_, q)| level.terrain(*q) == Terrain::Water)
    };
    let (over, pool) = (Square::new(30, 10), Square::new(20, 8));
    assert!(bathes(&s, over), "with nothing to lose");
    s.pack.items.push(item(Kind::SCR_CHARGING, 2, Bless::Uncursed));
    assert!(!bathes(&s, over));
    assert!(bathes(&s, pool), "where no land leads");
}

/// On a Monk's level all four squares from which two blasts reach the Wizard however it is turned were lava, and he asked for them 416 times.
#[test]
fn a_blast_goes_out_from_either_side_of_the_tower_where_lava_lies_on_the_best_squares() {
    const LAVA: u8 = 40;
    let stood = |lava: &[(u8, u8)]| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let strips = (30..=50).flat_map(|x| [4, 18].map(|y| (x, y)));
        let land: Vec<String> = strips
            .map(|(x, y)| {
                let what = if lava.contains(&(x, y)) { LAVA } else { FLOOR };
                format!("[{},{what}]", Square::new(x, y).cell())
            })
            .collect();
        let hero = r#"{"x":30,"y":4,"dn":1,"dl":12,"dep":38}"#;
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
        ));
        s
    };
    // The squares it goes to one after another, till each bed was reached.
    let goes = |s: &State, missed: &[Square]| {
        let (mut beds, mut been) = (BEDS.to_vec(), Vec::new());
        while let Some(at) = vantage(s, &beds, &been, missed) {
            beds.retain(|b| !reaches(at, *b));
            been.push(at);
        }
        (been, beds.is_empty())
    };
    let squares = |all: &[(u8, u8)]| all.iter().map(|(x, y)| Square::new(*x, *y)).collect::<Vec<_>>();
    let best = [(39, 4), (41, 4), (39, 18), (41, 18)];
    assert_eq!(goes(&stood(&[]), &[]), (squares(&best[..2]), true), "two of one side");
    let shut = stood(&best);
    assert_eq!(shut.level().map(|l| l.terrain(Square::new(39, 4))), Some(Terrain::Lava));
    assert_eq!(goes(&shut, &[]), (squares(&[(36, 4), (36, 18)]), true), "one of either");
    let missed = squares(&[(36, 4), (36, 4)]);
    assert_eq!(
        goes(&shut, &missed).0[0],
        Square::new(37, 4),
        "past one that no way leads to"
    );
}

/// A Wizard came up from the Valley in his own body onto the end of the Castle's level that the moat parts from the stairs, and lived on there for 139 s.
#[test]
fn nobody_lives_on_behind_the_castles_moat_with_nothing_that_crosses_it() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    on_the_bank(&mut s, 5, &format!(r#""land":[{}]"#, castle_seen()));
    s.reached.extend([Goal::Wand, Goal::Bell, Goal::Amulet]);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    let ends = |s: &State, x| {
        let mut s = s.clone();
        s.hero.at = Square::new(x, 11);
        s.past_saving().is_some()
    };
    assert!(ends(&s, 75) && !ends(&s, 10), "by the bridge it goes on");
    let mut xorn = s.clone();
    xorn.hero.form = Some(Form::Xorn);
    assert!(!ends(&xorn, 75));
    for crosses in [Kind::WAN_COLD, Kind::WAN_POLYMORPH, Kind::POT_LEVITATION] {
        let mut s = s.clone();
        s.pack.items.push(Item {
            spe: 1,
            ..item(crosses, 1, Bless::Uncursed)
        });
        assert!(!ends(&s, 75), "{crosses}");
    }
}

/// A hero with the Amulet in Orcus' town, and who is about it.
fn in_his_town(crowd: &[(Species, u8)]) -> State {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.take(view(5, r#""hero":{"x":20,"y":8,"dn":1,"dl":10,"dep":37}"#));
    s.found.town = Some(10);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    let about = crowd.iter().map(|(kind, far)| Monster {
        species: Some(*kind),
        name: kind.info().names[0].to_owned(),
        glyph: ' ',
        at: Square::new(20 + far, 8),
        mood: Mood::Hostile,
        still: false,
    });
    s.view.monsters = about.collect();
    s
}

/// Of 926 lives that ended in Orcus' town shades took 270 and vampires 207. A scroll of taming reaches five squares in confusion and one without.
#[test]
fn a_crowd_in_orcus_town_is_calmed_by_taming_read_in_confusion() {
    let held = |kind: Kind, letter: char, bless: Bless| Item {
        letter: Some(letter),
        ..item(kind, 1, bless)
    };
    let crowd = [(Species::SHADE, 1), (Species::HUMAN_ZOMBIE, 4)];
    let mut s = in_his_town(&crowd);
    s.pack.items.push(held(Kind::SCR_TAMING, 't', Bless::Blessed));
    assert_eq!(s.soothes_by(), None, "nothing confuses it");
    s.pack.items.push(held(Kind::SCR_CONFUSE_MONSTER, 'c', Bless::Uncursed));
    assert_eq!(s.soothes_by(), None, "in its own body that scroll is for its hands");
    s.hero.form = Some(Form::Xorn);
    assert_eq!(s.soothes_by().as_deref(), Some("rc"));
    s.pack.items.push(held(Kind::POT_CONFUSION, 'p', Bless::Uncursed));
    s.hero.form = None;
    assert_eq!(s.soothes_by().as_deref(), Some("qp"));
    s.hero.conditions = Conditions::CONFUSED;
    assert_eq!(s.soothes_by().as_deref(), Some("rt"));
    s.found.town = Some(11);
    assert_eq!(s.soothes_by(), None, "on another level");
    // He resists it always, and one alone is no crowd.
    let mut s = in_his_town(&[(Species::SHADE, 1), (Species::ORCUS, 1)]);
    s.pack.items.push(held(Kind::SCR_TAMING, 't', Bless::Blessed));
    s.hero.conditions = Conditions::CONFUSED;
    assert_eq!(s.soothes_by(), None);
}

/// An uncursed Book of the Dead does nothing off the vibrating square, and a cursed one raises more of them.
#[test]
fn a_blessed_book_of_the_dead_is_read_to_the_undead_of_orcus_town() {
    let reads = |who: Species, far: u8, bless: Bless, town: u8| {
        let mut s = in_his_town(&[(who, far)]);
        s.found.town = Some(town);
        s.pack.items.push(Item {
            letter: Some('b'),
            ..item(Kind::SPE_BOOK_OF_THE_DEAD, 1, bless)
        });
        s.recites().is_some()
    };
    assert!(reads(Species::SHADE, 1, Bless::Blessed, 10));
    assert!(
        reads(Species::FOG_CLOUD, 1, Bless::Blessed, 10),
        "a vampire, as like as not"
    );
    assert!(!reads(Species::SHADE, 1, Bless::Uncursed, 10));
    assert!(!reads(Species::SHADE, 1, Bless::Cursed, 10));
    assert!(
        !reads(Species::SHADE, 4, Bless::Blessed, 10),
        "too far to be seen in the dark"
    );
    assert!(!reads(Species::ORCUS, 1, Bless::Blessed, 10), "a demon");
    assert!(!reads(Species::SHADE, 1, Bless::Blessed, 11), "on another level");
}

/// A hero of a trial laid his blessed Book down as of no more use, two levels below the town where he was to read it.
#[test]
fn a_blessed_book_of_the_dead_is_kept_till_orcus_town_is_past() {
    let done = |level: u8, bless: Bless| {
        let mut s = in_his_town(&[]);
        s.hero.deeds.insert(Deed::Invoked);
        s.hero.place.level = level;
        s.is_done_with(&item(Kind::SPE_BOOK_OF_THE_DEAD, 1, bless))
    };
    assert!(!done(12, Bless::Blessed) && !done(10, Bless::Blessed));
    assert!(done(9, Bless::Blessed), "above the town");
    assert!(done(12, Bless::Uncursed), "it does nothing there");
}
