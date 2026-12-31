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
use nethack::legs::fit::Chore;
use nethack::legs::planes::{self, Tunnels};
use nethack::legs::stock::Buy;
use nethack::legs::{Holder, climb};
use nethack::map::route::{Reach, Way, route};
use nethack::map::{Dungeon, Terrain};
use nethack::no_wishscum::past;
use nethack::no_wishscum::ready::Part;
use nethack::no_wishscum::trek;
use nethack::no_wishscum::vain::DOWN_FIRST;
use nethack::proto::reply::{Answer, Monster, Mood, Outcome, Status, Thing};
use nethack::proto::{Request, Row, View};
use nethack::race::Race;
use nethack::race::ground::ahead;
use nethack::race::watch::{Bare, Course};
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
    // Whoever comes back there has it from any line that did, and of a plane that none of them was on it hears nothing.
    let bare = Bare::default().from(&first);
    assert_eq!(bare.tells(&on_the_next, &first), Some(Square::new(30, 12)));
    assert_eq!(bare.tells(&on_the_next, &next), None);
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

/// A Barbarian whose last potion for Orcus water spoiled was called back from the stairs up to the save that still held it, five times.
#[test]
fn a_potion_that_water_spoiled_calls_nobody_back() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 20);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    s.take(says(4, "You hear water falling on coins."));
    let mut saved = s.clone();
    saved.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    assert!(ahead(&saved, &s));
    s.take(says(5, "Your potion of gain level dilutes."));
    assert!(ahead(&saved, &s));
    s.take(says(6, "Your potion of gain level dilutes further."));
    assert!(!ahead(&saved, &s));
    // One that got higher does so still.
    saved.hero.place.level = 18;
    assert!(ahead(&saved, &s));
}

/// A maze with walls of water: nobody goes through them who can go round, and no xorn is made where there is no rock.
#[test]
fn who_keeps_dry_goes_round_water() {
    let rock = Square::new(10, 10);
    // The symbols of floor, of such a wall and of one of stone.
    let drawn = |c: usize| match Square::of_cell(c) {
        at if at.x == 40 && at.y < 16 => 48,
        at if at == rock => 1,
        _ => 19,
    };
    let land: Vec<String> = (0..CELLS).map(|c| format!("[{c},{},1]", drawn(c))).collect();
    let mut s = State {
        dungeon: Arc::new(Dungeon::new("r".into())),
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let hero = r#"{"x":38,"y":5,"dn":1,"dl":3,"dep":28}"#;
    s.take(view(
        1,
        &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
    ));
    let level = s.dungeon.level(Place::new(Branch::Gehennom, 3)).expect("a level");
    let steps = |way: Way| route(level, Square::new(38, 5), Square::new(42, 5), &way).map(|p| p.len());
    let wades = Way {
        wet: true,
        ..Way::default()
    };
    assert_eq!(steps(wades), Some(4));
    assert!(steps(Way { dry: true, ..wades }).is_some_and(|n| n > 20));
    s.hero.form = Some(Form::Xorn);
    assert!(!s.in_watery_maze() && !s.swaps_body());
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(s.in_watery_maze() && s.swaps_body());
    assert_eq!(climb::body(&s), Form::Vampire);
    let mut wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
    wand.spe = 3;
    s.pack.items.push(wand);
    assert_eq!(climb::body(&s), Form::Lich);
    assert!(s.may_become("arch-lich"));
    // Where there is some it stays one till it is out of that.
    s.hero.at = rock;
    assert_eq!(climb::body(&s), Form::Xorn);
    assert!(!s.may_become("arch-lich") && !s.may_become("human") && s.may_become("xorn"));
}

/// A level of Gehennom's mazes all of floor, but for the squares that a wall of water stands on, with an arch-lich on it.
fn lich_among(walls: impl Fn(Square) -> bool, at: Square) -> State {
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
}

/// It has no other way on, and what the water washes blank it had better read first.
#[test]
fn an_arch_lich_goes_through_walls_of_water_where_no_dry_way_leads_on() {
    let at = Square::new(78, 3);
    let mut s = lich_among(|q| q.x == 77, at);
    s.pack.items.push(item(Kind::SCR_TELEPORTATION, 2, Bless::Cursed));
    assert!(s.kept_dry() && !s.way(&[]).wet);
    s.found.awash = Some(s.hero.place);
    assert!(!s.kept_dry() && s.way(&[]).wet && s.way(&[]).dry);
    let level = s.level().expect("a level");
    let path = route(level, at, Square::new(75, 3), &s.way(&[])).expect("a way");
    assert_eq!(path.len(), 3);
    // A body that breathes drowns in there, and hurt it waits.
    s.hero.form = None;
    assert!(!s.way(&[]).wet);
    (s.hero.form, s.hero.hp) = (Some(Form::Lich), 40);
    assert!(!s.way(&[]).wet);
    // Round the end of a wall it stays dry.
    let open = lich_among(|q| q.x == 77 && q.y < 15, at);
    assert!(!open.kept_dry());
}

/// Whoever stands about such a wall is not seen from in it: it strikes them and climbs out before it does anything else, and is saved elsewhere.
#[test]
fn an_arch_lich_in_one_wall_of_water_is_under_water() {
    let at = Square::new(25, 13);
    let mut s = lich_among(|q| q == at, at);
    assert!(s.submerged());
    s.hero.form = None;
    assert!(!s.submerged());
    // In a maze of them it is on its way.
    let maze = lich_among(|q| q.x == 25, at);
    assert!(!maze.submerged());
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

/// A cursed scroll of remove curse says the same as any, and lifts nothing. What the hero read before it tells nothing of this one.
#[test]
fn a_cursed_scroll_lifts_no_curse() {
    let helps = r#"[5,"You feel like someone is helping you."]"#;
    let gone = r#"[5,"The scroll disintegrates."]"#;
    let mut s = State::default();
    let mut scroll = item(Kind::SCR_REMOVE_CURSE, 3, Bless::Uncursed);
    scroll.letter = Some('r');
    let mut bell = item(Kind::BELL_OF_OPENING, 1, Bless::Cursed);
    (bell.id, bell.letter, bell.worn) = (2, Some('b'), Worn::AMULET);
    s.pack.items = vec![scroll, bell];
    let mut reads = |turn: i64, said: &str| {
        s.does(&Request::keys("rr").json());
        s.take(view(turn, &format!(r#""said":[{said}]"#)));
        s.pack.items[1].bless
    };
    assert_eq!(reads(5, &format!("{helps},{gone}")), Bless::Cursed);
    assert_eq!(reads(6, helps), Bless::Uncursed);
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
    // Through rock every square is a way, and what stands about is gone round.
    let held: Vec<Square> = (0..CELLS)
        .step_by(7)
        .map(Square::of_cell)
        .filter(|q| *q != to)
        .collect();
    for avoid in [&[][..], &held] {
        for (phases, bold) in [(false, false), (true, false), (true, true)] {
            let way = Way {
                phases,
                bold,
                avoid,
                ..Way::default()
            };
            let whole = Reach::new(level, from, &way).cost(to);
            assert_eq!(Reach::of(level, from, to, &way), whole);
        }
    }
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

/// The copies of a life had the dice of those of the life before it, but for four in 64, and the same one was the best of them.
#[test]
fn no_copy_has_the_dice_of_one_of_the_life_before() {
    // Those slip up to 128 times themselves.
    let lives: Vec<u16> = (1..16).map(|nth| nethack::call::spread(4 * nth)).collect();
    for (n, a) in lives.iter().enumerate() {
        assert!(lives[..n].iter().all(|b| a.abs_diff(*b) > 128), "life {n}");
    }
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.deeds.insert(Deed::Invoked);
    let lines = |s: &State| (0..600).map(|n| s.own_lines(n)).collect::<BTreeSet<_>>();
    let first = lines(&s);
    assert_eq!(first, (0..600).collect());
    s.course.nth = 1;
    let second = lines(&s);
    s.course.nth = 2;
    assert!(second.len() == 600 && second.is_disjoint(&lines(&s)));
}

/// What failed for a hero with no more for it than before is asked again after some lives.
#[test]
fn a_life_goes_without_what_came_to_nothing_in_the_one_before() {
    let mut s = State::default();
    s.hero.turn = 100;
    assert!(!s.is_dud("wings"));
    s.notes_dud("wings");
    // At the same moment its copies would do the same, and a turn later they may not.
    assert!(s.is_dud("wings") && !s.is_dud("arms"));
    s.hero.turn = 101;
    assert!(!s.is_dud("wings"));
    let mut line = s;
    for life in 0..5 {
        let mut next = State::default();
        next.learns_from(&line);
        assert_eq!(next.is_dud("wings"), life < 4, "life {life}");
        next.hero.place.level += 1;
        assert!(!next.is_dud("wings"), "another level");
        next.hero.place.level -= 1;
        line = next;
    }
}

/// The last charge of a wand that digs is wrested on any level but one that seems to be the Wizard's Tower's: where that may be a square was too hard.
#[test]
fn no_last_charge_is_wrested_into_a_floor_that_seems_to_be_the_towers() {
    let mut s = State::default();
    let at = Square::new(10, 8);
    for level in [10, 11, 18, 19] {
        let hero = format!(
            r#""whole":1,"hero":{{"x":10,"y":8,"dn":1,"dl":{level},"dep":{}}}"#,
            level + 25
        );
        let land = format!(r#""land":[[{},19]]"#, at.cell());
        s.take(view(i64::from(level), &format!("{hero},{land}")));
        s.pack.items = vec![Item {
            letter: Some('d'),
            ..item(Kind::WAN_DIGGING, 1, Bless::Uncursed)
        }];
        let place = Place::new(Branch::Gehennom, level);
        assert_eq!(s.hero.place, place);
        assert!(s.wrests().is_some(), "level {level}");
        Arc::make_mut(&mut s.dungeon).hard(place, at);
        assert_eq!(s.wrests().is_some(), !(11..=18).contains(&level), "level {level}, hard");
    }
}

/// Scrolls of charging are for the wand that gives bodies, till there is a third or no such wand takes one.
#[test]
fn two_scrolls_of_charging_are_kept_for_bodies() {
    let hero = |things: &[(Kind, u32)]| {
        let mut s = State::default();
        for (kind, count) in things {
            s.pack.items.push(Item {
                letter: Some('a'),
                ..item(*kind, *count, Bless::Uncursed)
            });
        }
        s.spares_fill()
    };
    const FILL: Kind = Kind::SCR_CHARGING;
    const BODY: Kind = Kind::WAN_POLYMORPH;
    assert!(!hero(&[(FILL, 2), (BODY, 1)]));
    assert!(hero(&[(FILL, 3), (BODY, 1)]));
    assert!(hero(&[(FILL, 1)]));
    assert!(!hero(&[(FILL, 1), (BODY, 1), (Kind::AMULET_OF_YENDOR, 1)]));
    assert!(hero(&[(FILL, 2), (BODY, 1), (Kind::AMULET_OF_YENDOR, 1)]));
}

/// Each life has other dice for its copies, and they bring the Amulet more often than a hero that goes down by itself.
#[test]
fn lives_send_copies_down_to_the_sanctum_first_while_some_come_near() {
    let mut line = State::default();
    line.notes_dud(DOWN_FIRST);
    assert!(line.is_dud(DOWN_FIRST));
    let mut next = State::default();
    next.learns_from(&line);
    assert!(!next.is_dud(DOWN_FIRST));
    // Where nobody came near they are left out for some lives, but not once there is a scroll to teleport by.
    line.gives_up(DOWN_FIRST, true);
    let mut next = State::default();
    next.learns_from(&line);
    assert!(next.is_dud(DOWN_FIRST));
    next.pack.items = vec![item(Kind::SCR_TELEPORTATION, 1, Bless::Uncursed)];
    assert!(!next.is_dud(DOWN_FIRST));
}

/// In Orcus' town a Wizard was a cockatrice for nobody in 103 tries, with all copies dead in 38 of them.
#[test]
fn a_set_that_kills_every_copy_or_finds_nobody_twice_is_given_up_over_lives() {
    let what = "a cockatrice, Orcus";
    let next = |line: &State| {
        let mut s = State::default();
        s.hero.turn = 90;
        s.learns_from(line);
        s
    };
    let mut s = State::default();
    s.hero.turn = 100;
    s.gives_up(what, false);
    s.hero.turn = 101;
    assert!(!s.is_dud(what), "once is chance");
    let mut second = next(&s);
    assert!(!second.is_dud(what));
    second.gives_up(what, false);
    second.hero.turn = 101;
    assert!(second.is_dud(what) && !second.is_dud("a cockatrice, arch-lich"));
    let mut line = second.clone();
    for life in 0..5 {
        line = next(&line);
        assert_eq!(line.is_dud(what), life < 4, "life {life}");
    }
    second.clears_dud(what);
    assert!(!next(&second).is_dud(what), "it came off");
    s.clears_dud(what);
    s.gives_up(what, true);
    s.hero.turn = 102;
    assert!(s.is_dud(what) && next(&s).is_dud(what), "all died");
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
    Arc::make_mut(&mut saved.dungeon).recall(&other.dungeon);
    assert!(sees(&saved));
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

/// A lake of lava from one edge of a level to the other bars every dig, and one with a gap does not.
#[test]
fn only_wings_lead_over_lava_that_parts_a_level() {
    const WALL: u8 = 1;
    const LAVA: u8 = 40;
    let parted = |gap: Option<u8>, picks: bool| {
        let land = (0..CELLS).map(Square::of_cell).map(|q| {
            let is = match q {
                _ if q == Square::new(60, 10) => FLOOR,
                _ if q.x == 50 && gap != Some(q.y) => LAVA,
                _ => WALL,
            };
            format!("[{},{is},1]", q.cell())
        });
        let land: Vec<String> = land.collect();
        let mut s = State::default();
        let hero = r#"{"x":60,"y":10,"dn":1,"dl":12,"dep":38}"#;
        s.take(view(
            5,
            &format!(r#""whole":1,"hero":{hero},"land":[{}]"#, land.join(",")),
        ));
        if picks {
            s.pack.items.push(Item {
                letter: Some('p'),
                ..item(Kind::PICK_AXE, 1, Bless::Uncursed)
            });
        }
        trek::parted(&s, Square::new(41, 4))
    };
    assert!(parted(None, true));
    assert!(!parted(Some(9), true));
    // Without anything to dig with no wings lead through walls either.
    assert!(!parted(None, false));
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

/// Copies read a scroll that was cursed, saw the vibrating square among eleven marks, and told nothing of them.
#[test]
fn the_marks_of_a_cursed_scroll_of_gold_detection_are_told_but_for_gold() {
    let mut s = State::default();
    let ruler = "   0         10        20\n   01234567890123456789012345";
    let shows = |s: &mut State, row: &str, said: &str| {
        s.view.text = format!("{ruler}\n 11{row}\n");
        s.view.messages = vec![said.to_owned()];
    };
    shows(&mut s, "...$......", "");
    let gold = s.shown('$');
    assert_eq!(gold, [Square::new(4, 10)]);
    // One that shows gold itself marks nothing.
    shows(&mut s, "...$..$...", "You feel very greedy, and sense gold!");
    assert!(!nethack::look::marks_traps(&mut s, &gold) && s.found.marked.is_none());
    shows(&mut s, "...$..$...", "You feel very greedy.");
    assert!(nethack::look::marks_traps(&mut s, &gold));
    assert_eq!(s.found.marked, Some((s.hero.place, vec![Square::new(7, 10)])));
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

/// A Healer in the rock of Vlad's Tower had nobody within two squares, and yet no copy came to the stairs.
#[test]
fn a_way_out_of_vlads_tower_that_came_to_nothing_hems_a_hero_in_on_that_level() {
    let mut s = State::default();
    s.hero.place = Place::new(Branch::Vlad, 3);
    assert!(!s.hemmed());
    s.found.hemmed = Some(s.hero.place);
    assert!(s.hemmed());
    s.hero.place.level = 2;
    assert!(!s.hemmed());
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

/// Something lay on the Valley's stairs up as a Monk first saw them, and he looked for them till his time was up, though its map has them.
#[test]
fn stairs_that_something_lies_on_are_where_the_map_of_the_level_has_them() {
    const DOWN: u8 = 25;
    let (up, down) = (Square::new(12, 3), Square::new(77, 19));
    let mut s = State::default();
    let hero = r#"{"x":76,"y":19,"dn":1,"dl":1,"dep":26}"#;
    let seen = format!(
        r#""whole":1,"hero":{hero},"land":[[{},{FLOOR}],[{},{DOWN}]],"ways":[{{"i":{},"up":0}}]"#,
        up.cell(),
        down.cell(),
        down.cell()
    );
    s.take(view(5, &seen));
    let knows = |s: &State| s.level().and_then(|l| l.up());
    assert_eq!(knows(&s), None);
    s.take(view(6, r#""over":[[1,1,26,{"valley":1}]]"#));
    assert_eq!(knows(&s), Some(up));
    // Whoever stood there and found none looks elsewhere.
    let place = s.hero.place;
    Arc::make_mut(&mut s.dungeon).no_stairs(place, up);
    let more = format!(r#""land":[[{},{FLOOR}]]"#, Square::new(75, 19).cell());
    s.take(view(7, &more));
    assert_eq!(knows(&s), None);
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

/// Above Orcus' town and on Earth hardly a set of copies was rid of anybody.
#[test]
fn a_cockatrice_is_tried_once_a_level_above_the_town_and_on_earth() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let mut once = |dn, dl, dep, amulet: bool| {
        let hero = format!(r#""whole":1,"hero":{{"x":20,"y":5,"dn":{dn},"dl":{dl},"dep":{dep}}}"#);
        s.take(view(5, &hero));
        s.pack.items = Vec::from_iter(amulet.then(|| item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed)));
        past::stones_once(&s)
    };
    assert!(once(7, 5, -1, true), "on Earth");
    assert!(once(1, 9, 35, true), "above the town");
    assert!(!once(1, 16, 42, true), "below it");
    assert!(!once(1, 9, 35, false), "without the Amulet");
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
        let bell = item(Kind::BELL_OF_OPENING, 1, Bless::Uncursed);
        s.pack.items.push(Item { spe: 5, ..bell });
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
    let begins = |end: End, wishes| {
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
        for n in 2..=6 {
            let mut line = game(there.clone(), 1, 1);
            line.origin = Origin::Restored {
                point: PointId(from[from.len() - 1]),
                after: None,
            };
            line.born = run.now;
            run.now += Duration::from_secs(30);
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
    let shut = || End::Restore("shut in for good".to_owned());
    let back = begins(shut(), 0);
    assert_eq!(back[4..], [1, 1], "{back:?}");
    assert!(!back[..3].contains(&1), "{back:?}");
    assert!(!begins(shut(), 1).contains(&1));
    assert!(!begins(End::Died("killed by a soldier".to_owned()), 0).contains(&1));
}

/// A Healer stood on a side of her Quest's first level that nothing leads on from, and each life began from the newest save of the last one there. Those from
/// since it last came further are left, but for one with the Amulet, and nobody goes back to before a wish for it.
#[test]
fn a_life_that_came_no_further_leaves_the_saves_of_that_stay() {
    let stood = |level, turn, wishes, amulet: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 13, turn);
        s.hero.place = Place::new(Branch::Doom, level);
        s.hero.wishes = wishes;
        // Whoever holds it goes on no trip.
        let vlads = item(Kind::CANDELABRUM_OF_INVOCATION, 1, Bless::Uncursed);
        s.pack.items.push(vlads);
        let yendor = item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed);
        s.pack.items.extend(amulet.then_some(yendor));
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let next = |further, wishes, amulet| {
        // The level before it, which is the one below on the climb.
        let before = stood(if amulet { 9 } else { 7 }, 8000, 0, amulet);
        let there = |turn| stood(8, turn, wishes, amulet);
        let mut line = game(there(9500), 1, 1);
        Arc::make_mut(&mut line.state).course.gained_turn = further;
        line.end = Some(End::Restore("it stood no further on for too long".to_owned()));
        line.ended = Some(Duration::from_secs(600));
        line.stage = Stage::Ended;
        let point = |s: State| Point {
            game: GameId(1),
            key: String::new(),
            data: Default::default(),
            stage: Kept::Ready,
            at: Duration::ZERO,
            state: Arc::new(s),
        };
        let run = Archive {
            now: Duration::from_secs(600),
            dice: 0,
            seats: 1,
            start: None,
            games: BTreeMap::from([(GameId(1), line)]),
            points: BTreeMap::from([
                (PointId(1), point(before)),
                (PointId(2), point(there(9000))),
                (PointId(3), point(there(9200))),
            ]),
        };
        let restore = race(&NO_WISHSCUM).restore(&run, GameId(1));
        restore.expect("a save").point.0
    };
    assert_eq!([8500, 9000, 9500].map(|t| next(t, 0, false)), [1, 2, 3]);
    assert_eq!(next(8500, 1, false), 3, "before a wish");
    assert_eq!(next(8500, 0, true), 3, "on the climb");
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
    form(&mut s, Form::Vampire, 76);
    assert!(climb::grounded(&s));
    // Where the map has no rock its wings tell: they would carry it.
    form(&mut s, Form::Vampire, 62);
    assert!(!climb::entombed(&s) && climb::grounded(&s));
    s.hero.conditions = Conditions::FLYING;
    assert!(!climb::grounded(&s));
    form(&mut s, Form::Lich, 62);
    s.hero.conditions = Conditions(0);
    assert!(!climb::grounded(&s));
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
    // A beast that nobody chose waits for the ring in the wall, and under a load that lets it take no step.
    let beast = |s: &mut State, x, load| {
        (s.hero.form, s.hero.polymorphed, s.hero.load) = (None, true, load);
        s.hero.at = Square::new(x, 11);
        climb::held_fast(s)
    };
    assert!(beast(&mut s, 76, Load::Free) && beast(&mut s, 62, Load::Overloaded));
    assert!(!beast(&mut s, 62, Load::Stressed), "on the shore it walks");
    s.hero.polymorphed = false;
    assert!(!climb::held_fast(&s), "its own body goes on");
    (s.hero.load, s.hero.form) = (Load::Free, Some(Form::Lich));
    assert!(failed(&mut s, 71), "by her stairs");
    assert!(!failed(&mut s, 61), "on the shore itself");
    s.pack.items.retain(|i| i.kind != Kind::AMULET_OF_YENDOR);
    assert!(!failed(&mut s, 71), "on the way down");
}

/// A hero with the Amulet and both rings of polymorph, on a level of Gehennom whose stairs up are at the end of a hall that the map's `symbol` fills from 20 to 23. Notes one
/// set of copies after another that leave it on a square in a body, and says which it is to have then.
fn walks_up(symbol: u8) -> impl FnMut(u8, Form) -> Form {
    let mut s = hall(symbol);
    move |x, form| {
        (s.hero.at, s.hero.form) = (Square::new(x, 8), Some(form));
        s.holds_up();
        climb::body(&s)
    }
}

/// A Rogue took the Bell in a part of his last level that no way leads out of, with no say in his bodies, and made scrolls of charging there.
#[test]
fn a_hero_shut_in_with_the_bell_makes_a_leap_of_its_paper() {
    let land: Vec<String> = (5..20).map(|x| format!("[{},19]", Square::new(x, 8).cell())).collect();
    let way = format!(r#"{{"i":{},"up":1}}"#, Square::new(39, 8).cell());
    let hero = r#"{"x":10,"y":8,"dn":3,"dl":6,"dep":20}"#;
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.role = Role::Rogue;
    s.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[{}],"ways":[{way}]"#, land.join(",")),
    ));
    assert_eq!(s.next_way_out(), None, "it has no Bell yet");
    s.pack.items.push(item(Kind::BELL_OF_OPENING, 1, Bless::Uncursed));
    assert!(s.penned());
    assert_eq!(s.next_way_out(), Some((Kind::SCR_TELEPORTATION, false)));
    let with = |kind, bless| {
        let mut s = s.clone();
        s.pack.items.push(item(kind, 1, bless));
        s.next_way_out()
    };
    assert_eq!(
        with(Kind::SCR_ENCHANT_ARMOR, Bless::Cursed),
        Some((Kind::SCR_TELEPORTATION, true)),
        "a cursed sheet is a leap by itself"
    );
    assert_eq!(
        with(Kind::SCR_TELEPORTATION, Bless::Uncursed),
        Some((Kind::SCR_CONFUSE_MONSTER, false))
    );
    assert_eq!(with(Kind::SCR_TELEPORTATION, Bless::Cursed), None);
    assert_eq!(
        with(Kind::RIN_POLYMORPH_CONTROL, Bless::Uncursed),
        None,
        "a xorn walks out"
    );
}

/// A Valkyrie's ring of polymorph control slipped off onto Vlad's throne a turn after its grease, and was cleared away as litter.
#[test]
fn what_slipped_off_on_the_throne_is_the_heros_own() {
    let thing = |id, name: &str| Item {
        id,
        name: name.to_owned(),
        ..item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed)
    };
    let mut s = State::default();
    s.pack.items = vec![thing(7, "a silver ring (on right hand)"), thing(8, "a twisted ring")];
    assert!(s.slipped().is_empty(), "it has not sat yet");
    s.found.seated = nethack::no_wishscum::shape::holds(&s);
    assert!(s.slipped().is_empty());
    s.pack.items.remove(0);
    assert_eq!(s.slipped(), [(7, "a silver ring (on right hand)".to_owned())]);
}

fn hall(symbol: u8) -> State {
    let symbol = |x: u8| if (20..24).contains(&x) { symbol } else { 19 };
    let land: Vec<String> = (5..40)
        .map(|x| format!("[{},{}]", Square::new(x, 8).cell(), symbol(x)))
        .collect();
    let way = format!(r#"{{"i":{},"up":1}}"#, Square::new(39, 8).cell());
    let hero = r#"{"x":10,"y":8,"dn":1,"dl":5,"dep":30}"#;
    let row = view(
        5,
        &format!(r#""whole":1,"hero":{hero},"land":[{}],"ways":[{way}]"#, land.join(",")),
    );
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.read(Answer {
        outcome: Outcome::Done,
        view: View::default(),
        rows: vec![row],
    });
    for kind in [Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_POLYMORPH, Kind::AMULET_OF_YENDOR] {
        s.pack.items.push(item(kind, 1, Bless::Uncursed));
    }
    s
}

/// Copies of a Healer went along the edge of a maze as xorns, and from each square pushed four times at the row beyond, where no xorn comes through.
#[test]
fn what_is_past_the_edge_of_a_level_lets_no_xorn_through() {
    let mut s = hall(19);
    let firm = |s: &State, x, y| s.level().expect("the level").firm(Square::new(x, y));
    assert!(firm(&s, 30, 1) && firm(&s, 79, 10) && firm(&s, 1, 10));
    assert!(!firm(&s, 30, 2) && !firm(&s, 78, 10) && !firm(&s, 2, 10));
    let mut rooms = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    rooms.take(view(
        5,
        r#""whole":1,"hero":{"x":10,"y":0,"dn":0,"dl":11,"dep":11},"land":[[90,19]]"#,
    ));
    assert!(!firm(&rooms, 10, 1), "a room's wall is in that row");
    let place = s.hero.place;
    // The outermost wall of a smaller one lies further in, and one step into it tells of all the row.
    let mut refused = |x, y| Arc::make_mut(&mut s.dungeon).firm(place, Square::new(x, y));
    refused(30, 3);
    refused(4, 4);
    refused(50, 12);
    refused(3, 14);
    assert!(firm(&s, 60, 3) && firm(&s, 60, 2) && !firm(&s, 60, 4));
    assert!(!firm(&s, 4, 5), "a corner tells of itself alone");
    assert!(
        firm(&s, 50, 12) && !firm(&s, 51, 12),
        "and so does what is far from the edge"
    );
    assert!(firm(&s, 3, 9) && firm(&s, 2, 18) && !firm(&s, 5, 9));
}

/// An arch-lich's touch is cold and nothing else, which no ghost minds: one stood in the Valley for 854 s and took only other arch-liches' bodies.
#[test]
fn a_hero_that_gets_no_further_with_the_amulet_takes_another_body() {
    let mut walks = walks_up(19);
    let (lich, xorn) = (Form::Lich, Form::Xorn);
    assert_eq!([10, 13, 16, 16, 17].map(|x| walks(x, lich)), [lich; 5]);
    assert_eq!(walks(16, lich), xorn, "three sets in vain");
    // It stays one as long as that gets on, and then has wings.
    assert_eq!([16, 20, 24, 24, 24].map(|x| walks(x, xorn)), [xorn; 5]);
    assert_eq!(walks(24, xorn), Form::Vampire);
}

/// Fort Ludios and the Quest's first level have no stairs up, and no potion lifts anybody off them.
#[test]
fn a_hero_with_the_amulet_leaves_two_levels_by_their_portal() {
    let mut s = hall(19);
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 5, Bless::Cursed));
    let at = |s: &mut State, branch, level| {
        s.hero.place = Place::new(branch, level);
        climb::ported(s)
    };
    assert!(!at(&mut s, Branch::Quest, 2) && !at(&mut s, Branch::Doom, 18) && !at(&mut s, Branch::Vlad, 1));
    assert!(at(&mut s, Branch::Quest, 1));
    assert!(at(&mut s, Branch::Ludios, 1));
    assert!(!climb::flees(&s));
}

/// A boulder that something stands behind is no way for a while, and a body that does not get by it is not asked for.
#[test]
fn a_boulder_that_did_not_move_is_shut_for_some_turns() {
    let mut s = hall(19);
    let rock = Square::new(20, 8);
    s.take(view(6, &format!(r#""top":[[{},{}]]"#, rock.cell(), Kind::BOULDER.0)));
    assert_eq!(s.boulders(), [rock]);
    s.hero.form = Some(Form::Vampire);
    assert_eq!(climb::body(&s), Form::Xorn);
    let shut = |s: &State| s.level().expect("a level").balked(rock);
    let said = ["You hear a monster behind the boulder.  Perhaps that's why you cannot move it.".to_owned()];
    (s.hero.at, s.hero.turn) = (Square::new(15, 8), 100);
    s.wedges(&said);
    assert!(!shut(&s), "not beside it");
    s.hero.at = Square::new(19, 8);
    s.wedges(&["You climb up the stairs.".to_owned()]);
    assert!(!shut(&s));
    s.wedges(&said);
    assert!(shut(&s));
    s.hero.turn = 110;
    s.unwedges();
    assert!(shut(&s));
    s.hero.turn = 120;
    s.unwedges();
    assert!(!shut(&s));
}

/// Nobody teleports in the Valley and its dead mind no cold, so that a xorn goes first there. What no copy becomes in two sets is given up for the next.
#[test]
fn a_hero_with_the_amulet_goes_through_the_valley_as_a_xorn_first() {
    let mut s = hall(19);
    s.take(view(6, r#""over":[[1,5,30,{"valley":1}]]"#));
    assert!(climb::in_valley(&s));
    let (lich, xorn, vampire) = (Form::Lich, Form::Xorn, Form::Vampire);
    let mut walks = |form| {
        (s.hero.at, s.hero.form) = (Square::new(16, 8), Some(form));
        let swaps = s.swaps_body();
        s.holds_up();
        (swaps, climb::body(&s))
    };
    assert_eq!(
        [(); 2].map(|()| walks(lich)),
        [(true, xorn), (true, lich)],
        "none got it"
    );
    assert_eq!([(); 3].map(|()| walks(lich).1), [lich, lich, vampire]);
    assert_eq!([(); 4].map(|()| walks(vampire).1), [vampire, vampire, vampire, xorn]);
    assert_eq!([(); 2].map(|()| walks(xorn)), [(false, xorn); 2], "it has that body");
}

/// A whole arch-lich goes down through the Valley as it is, till two sets of copies in a row brought it no nearer. Then it is to be a xorn, and where the
/// ring makes none of it in two more a vampire, or a xorn by a charge that is not the last.
#[test]
fn an_arch_lich_that_gets_no_further_down_the_valley_takes_another_body() {
    let mut s = hall(19);
    s.take(view(6, r#""over":[[1,5,30,{"valley":1}]]"#));
    s.pack.items.retain(|i| i.kind != Kind::AMULET_OF_YENDOR);
    s.hero.form = Some(Form::Lich);
    let after = |s: &mut State, left| {
        s.bogs_down(Some(left));
        s.sinks_as()
    };
    let (xorn, vampire) = (Some(Form::Xorn), Some(Form::Vampire));
    assert_eq!([50, 40, 40, 41].map(|n| after(&mut s, n)), [None, None, None, xorn]);
    let mut other = s.clone();
    assert_eq!(
        [(); 5].map(|()| after(&mut s, 40)),
        [xorn, vampire, vampire, xorn, xorn]
    );
    assert_eq!(after(&mut s, 39), None, "nearer");
    let mut wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
    wand.spe = 2;
    other.pack.items.push(wand);
    assert_eq!([(); 3].map(|()| after(&mut other, 40)), [xorn; 3]);
    other.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert_eq!(after(&mut other, 40), None, "with the Amulet");
}

/// Lives that end one after another on the level that they begin on count as its sets do, as most end after the first.
#[test]
fn lives_that_end_on_one_level_with_the_amulet_take_another_body() {
    let mut save = hall(19);
    save.hero.form = Some(Form::Lich);
    let bodies = [(); 3].map(|()| {
        let line = save.clone();
        save.learns_from(&line);
        climb::body(&save)
    });
    assert_eq!(bodies, [Form::Lich, Form::Lich, Form::Xorn]);
    let mut above = save.clone();
    above.hero.place.level -= 1;
    let had = save.found.held.clone();
    save.learns_from(&above);
    assert_eq!(save.found.held, had, "one that got up a level");
}

/// Water and lava that only wings lead over are no place for a xorn: one stood by Juiblex' for 226 s, who swallows a vampire and no titan.
#[test]
fn a_hero_with_the_amulet_before_water_keeps_to_wings() {
    const WATER: u8 = 38;
    const LAVA: u8 = 40;
    let (vampire, titan) = (Form::Vampire, Form::Titan);
    let mut walks = walks_up(LAVA);
    assert_eq!([10; 4].map(|x| walks(x, vampire)), [vampire, vampire, vampire, titan]);
    assert_eq!([10; 4].map(|x| walks(x, titan)), [titan, titan, titan, vampire]);
    let mut walks = walks_up(WATER);
    assert_eq!([10; 9].map(|x| walks(x, titan)), [titan; 9]);
}

/// The last potion takes a hero with the Amulet over Orcus' town, and is no use on the level below it, where he may have followed.
#[test]
fn the_last_potion_is_for_the_town_of_orcus() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 14);
    s.found.town = Some(13);
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    assert!(!climb::flees(&s), "below it");
    s.hero.place.level = 13;
    assert!(climb::flees(&s), "in it, whoever is in sight");
    s.hero.place.level = 38;
    assert!(climb::spares(&s), "where the Amulet was lifted");
    s.course.balked = 3;
    assert!(!climb::spares(&s), "where line after line comes to nothing");
    s.course.balked = 0;
    let mut spares = |sets: &[(bool, u64)]| {
        s.course.doomed = 0;
        for (lived, secs) in sets {
            let took = Duration::from_secs(*secs);
            s.course.fares(Fared { lived: *lived, took });
        }
        climb::spares(&s)
    };
    assert!(spares(&[(false, 1)]), "after one set of which nobody lived");
    assert!(!spares(&[(false, 1), (false, 1)]), "after two");
    assert!(!spares(&[(false, 6)]), "after a long one");
    assert!(spares(&[(false, 1), (true, 9), (false, 1)]), "one lived between");
    s.pack.items.clear();
    assert!(!climb::flees(&s), "with none left");
}

/// Orcus follows a hero that he stands beside, and a copy that he came up with is none to play.
#[test]
fn a_copy_that_orcus_comes_up_with_rises_in_vain() {
    let mut town = State {
        ruleset: &NO_WISHSCUM,
        dungeon: dungeon(1, 0),
        ..State::default()
    };
    (town.hero.hp, town.hero.hp_max, town.hero.at) = (90, 90, Square::new(20, 10));
    town.hero.place = Place::new(Branch::Gehennom, 13);
    town.found.town = Some(13);
    let up = |at: Option<Square>| {
        let mut s = town.clone();
        s.hero.place.level = 12;
        s.view.monsters.extend(at.map(|at| Monster {
            species: Some(Species::ORCUS),
            name: "Orcus".to_owned(),
            glyph: '&',
            at,
            mood: Mood::Hostile,
            still: false,
        }));
        s
    };
    let beside = up(Some(Square::new(21, 10)));
    assert!(climb::trailed(&town, &beside));
    assert!(!climb::trailed(&town, &up(None)), "left behind");
    assert!(!climb::trailed(&beside, &beside), "on one level");
}

/// With two potions one is drunk where three sets of copies or three lives came to nothing, with or without the ring that chooses bodies.
#[test]
fn a_hero_that_gets_no_further_with_two_potions_drinks_one() {
    let mut s = hall(19);
    (s.hero.place.level, s.found.town) = (14, Some(13));
    s.pack.items.retain(|i| i.kind != Kind::RIN_POLYMORPH_CONTROL);
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 2, Bless::Cursed));
    let flees = [(); 3].map(|()| {
        let line = s.clone();
        s.learns_from(&line);
        climb::flees(&s)
    });
    assert_eq!(flees, [false, false, true]);
    s.hero.place.level = 15;
    assert!(!climb::flees(&s), "on another level");
    s.hero.place.level = 14;
    s.pack.items.retain(|i| i.kind != Kind::POT_GAIN_LEVEL);
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    assert!(!climb::flees(&s), "the last one is for the town right above");
    s.hero.place.level = 15;
    let flees = [(); 3].map(|()| {
        let line = s.clone();
        s.learns_from(&line);
        climb::flees(&s)
    });
    assert_eq!(flees, [false, false, true], "further down it goes too");
    s.found.lorded = Some((s.hero.place, true));
    assert!(climb::flees(&s), "beneath a crowd that is not in the town");
}

/// While a lord of demons is on the Wizard's level he comes to nobody, so a hero slays that one from the stairs below first.
#[test]
fn a_lord_on_the_wizards_level_is_slain_from_below() {
    let mut s = hall(19);
    s.pack.items.retain(|i| i.kind != Kind::AMULET_OF_YENDOR);
    let depth = s.depth();
    let above = Place::new(Branch::Gehennom, s.hero.place.level - 1);
    assert!(!climb::warded(&s, depth - 1), "with nobody there");
    let at = Spot {
        place: above,
        at: Square::new(66, 17),
    };
    s.sighted.push(Sighting {
        species: Species::YEENOGHU,
        turn: 5,
        at,
        peaceful: false,
    });
    assert!(climb::warded(&s, depth - 1));
    assert!(!climb::warded(&s, depth), "on its way to another level");
    s.kills.push(Kill {
        species: Species::YEENOGHU,
        turn: 9,
        at,
    });
    assert!(!climb::warded(&s, depth - 1), "slain");
}

/// Inside of the rock a xorn stays one, and whoever is shut in there in another body wants a xorn's, or drinks its last potion.
#[test]
fn nobody_takes_wings_in_the_rock() {
    let mut s = hall(19);
    (s.hero.at, s.hero.form) = (Square::new(10, 12), Some(Form::Xorn));
    let bodies = [(); 7].map(|()| {
        let line = s.clone();
        s.learns_from(&line);
        climb::body(&s)
    });
    assert_eq!(bodies, [Form::Xorn; 7]);
    assert!(climb::burrowed(&s) && !climb::shut_in(&s));
    s.found.held = None;
    s.hero.form = Some(Form::Vampire);
    assert!(climb::shut_in(&s) && climb::body(&s) == Form::Xorn);
    assert!(!climb::flees(&s), "with no potion");
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    assert!(climb::flees(&s));
    s.hero.at = Square::new(10, 8);
    assert!(!climb::shut_in(&s) && !climb::flees(&s), "in the hall");
}

/// Without a potion a hero keeps its last charge for him, if the ring gives it its other bodies.
#[test]
fn the_last_charge_is_for_orcus_where_no_potion_is_left() {
    let mut s = hall(19);
    (s.hero.place.level, s.found.town) = (14, Some(13));
    let mut wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
    wand.spe = 1;
    s.pack.items.push(wand);
    assert!(s.keeps_for_town());
    s.hero.place.level = 13;
    assert!(!s.keeps_for_town(), "in the town");
    s.hero.place.level = 14;
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    assert!(!s.keeps_for_town(), "with a potion");
    s.pack
        .items
        .retain(|i| i.kind != Kind::POT_GAIN_LEVEL && i.kind != Kind::RIN_POLYMORPH);
    assert!(!s.keeps_for_town(), "without the ring");
}

/// The last good scroll of charging waits for the Plane of Earth, but not where a hero with no other body would be lost.
#[test]
fn the_last_scroll_of_charging_is_for_the_planes() {
    let mut s = hall(19);
    let mut wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
    (wand.letter, wand.spe) = (Some('w'), 0);
    let mut scroll = item(Kind::SCR_CHARGING, 1, Bless::Blessed);
    scroll.letter = Some('c');
    s.pack.items.extend([wand, scroll]);
    assert!(
        s.keeps_scroll() && s.charger().is_none() && !s.charges(),
        "with the ring"
    );
    assert_eq!(s.fills(), 1, "it is there all the same");
    s.pack.items.last_mut().expect("the scroll").count = 2;
    assert_eq!(s.charger(), Some('c'), "one of two");
    s.pack.items.last_mut().expect("the scroll").count = 1;
    let climbs = s.hero.place;
    s.hero.place = Place::new(Branch::Planes, 1);
    assert_eq!(s.charger(), Some('c'), "on the Planes");
    s.hero.place = climbs;

    s.pack.items.retain(|i| i.kind != Kind::RIN_POLYMORPH);
    let line = s.clone();
    assert!(s.keeps_scroll(), "without a body, but not lost yet");
    for _ in 0..3 {
        assert!(s.keeps_scroll());
        s.holds_on(&line);
    }
    assert_eq!(s.charger(), Some('c'), "after three lives");
    s.pack
        .items
        .iter_mut()
        .for_each(|i| i.spe = i16::from(i.kind == Kind::WAN_POLYMORPH));
    assert!(s.keeps_scroll(), "a charge is left");
    s.pack.items.retain(|i| i.kind != Kind::AMULET_OF_YENDOR);
    assert!(!s.keeps_scroll(), "on the way down");
}

/// Copies look for him above though the hero fell past his town, till he is dead or known to be elsewhere.
#[test]
fn orcus_may_be_above_a_hero_that_fell_past_his_town() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 14);
    let above = Some(Place::new(Branch::Gehennom, 13));
    assert_eq!(climb::looms(&s), above);
    s.found.town = Some(13);
    assert_eq!(climb::looms(&s), above);
    s.found.town = Some(12);
    assert_eq!(climb::looms(&s), None, "his town is another level");
    (s.found.town, s.hero.place.level) = (None, 10);
    assert_eq!(climb::looms(&s), None, "too high for it");
}

/// Below Orcus' town the last potion is worth more than some levels, and to be past the town more than both.
#[test]
fn a_climb_goes_on_from_where_it_had_its_potion() {
    let stood = |level, held: bool| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        s.hero.place = Place::new(Branch::Gehennom, level);
        s.found.town = Some(13);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        if held {
            s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
        }
        s
    };
    let up = |level, held| stood(level, held).rank();
    assert!(up(21, true) > up(13, false), "the potion before eight levels");
    assert!(up(12, false) > up(14, true), "the town behind it before the potion");
    // One that drank it as nothing else led on is not called back for it.
    let mut drank = stood(16, false);
    assert!(drank.rank() < up(17, true));
    drank.found.stale.drunk = true;
    assert!(drank.rank() >= up(17, true));
    // Nor is a set of copies that all died beside somebody a reason to drink.
    let mut beaten = stood(17, true);
    (beaten.course.vain, beaten.course.beaten) = (3, 2);
    assert!(!beaten.rises_on());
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

/// On its way from the Book it makes a scroll of remove curse ahead of any curse, while it has three bodies or more and nothing else against one.
#[test]
fn what_frees_a_relic_is_made_before_the_vibrating_squares_level() {
    let has = |bodies: i16, more: &[(Kind, Bless)]| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let all = nethack::legs::RELICS.map(|k| (k, Bless::Uncursed));
        let leap = [Kind::SCR_TELEPORTATION, Kind::SCR_CONFUSE_MONSTER].map(|k| (k, Bless::Uncursed));
        for (n, (kind, bless)) in all.iter().chain(&leap).chain(more).enumerate() {
            let letter = Some(char::from(b'a' + n as u8));
            s.pack.items.push(Item {
                letter,
                ..item(*kind, 1, *bless)
            });
        }
        let wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
        s.pack.items.push(Item { spe: bodies, ..wand });
        s
    };
    let sheet = (Kind::SCR_BLANK_PAPER, Bless::Uncursed);
    let made = Some((Kind::SCR_REMOVE_CURSE, 1));
    assert_eq!(has(3, &[sheet]).barters(true), made);
    assert_eq!(has(2, &[sheet]).barters(true), None, "its bodies come first");
    assert_eq!(has(3, &[]).barters(true), None, "no paper");
    for (kind, bless, frees) in [
        (Kind::SCR_REMOVE_CURSE, Bless::Uncursed, true),
        (Kind::SCR_REMOVE_CURSE, Bless::Cursed, false),
        (Kind::POT_WATER, Bless::Blessed, true),
        (Kind::POT_WATER, Bless::Uncursed, false),
    ] {
        let s = has(3, &[sheet, (kind, bless)]);
        assert_eq!(s.frees(), frees, "{kind} {bless:?}");
        assert_eq!(s.barters(true).is_none(), frees, "{kind} {bless:?}");
    }
    // Its cursed horn has the second one.
    let horn = (Kind::UNICORN_HORN, Bless::Cursed);
    let scroll = (Kind::SCR_REMOVE_CURSE, Bless::Uncursed);
    let one = has(3, &[sheet, horn, scroll]);
    assert_eq!((one.frees_horn(), one.barters(true)), (None, made));
    let two = has(3, &[sheet, horn, scroll, (Kind::POT_WATER, Bless::Blessed)]);
    assert_eq!((two.frees_horn(), two.barters(true)), (Some('g'), None));
}

/// A scroll of remove curse that the game does not name as sound may have been cursed with the rest of the pack, and copies read it first: once, and again
/// after each such curse. One with nothing but cursed ones has yet the last scroll that charges.
#[test]
fn a_scroll_that_frees_is_tried_after_each_curse_on_the_pack() {
    let mut s = State::default();
    s.pack
        .items
        .extend(nethack::legs::RELICS.map(|k| item(k, 1, Bless::Uncursed)));
    let scroll = |id, name: &str| Item {
        id,
        letter: Some('r'),
        name: name.to_owned(),
        ..item(Kind::SCR_REMOVE_CURSE, 1, Bless::Uncursed)
    };
    let (plain, named) = (
        scroll(7, "a scroll of remove curse"),
        scroll(8, "an uncursed scroll of remove curse"),
    );
    s.pack.items.extend([plain, named]);
    assert_eq!(s.doubtful_cures(), [(7, 'r')]);
    s.found.stale.sworn = (None, vec![7]);
    assert!(s.doubtful_cures().is_empty());
    s.hero.cursed_turn = Some(900);
    assert_eq!(s.doubtful_cures(), [(7, 'r')]);
    // All cursed, it needs another.
    s.pack.items[2].bless = Bless::Cursed;
    s.pack.learn(|i| {
        if i.kind == Kind::SCR_REMOVE_CURSE {
            i.bless = Bless::Cursed;
        }
    });
    assert!(s.jinxed() && !s.frees() && !s.may_lift());
    let wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
    s.pack.items.push(Item {
        letter: Some('z'),
        spe: 1,
        ..wand
    });
    assert!(!s.may_lift(), "no paper");
    s.pack.items.push(item(Kind::SCR_CHARGING, 1, Bless::Uncursed));
    assert!(s.may_lift());
}

/// What a pile in vain told of its paper the lives after it know as well, but for one that begins before the curse.
#[test]
fn a_life_knows_the_paper_that_the_one_before_found_cursed() {
    let holds = |turn: Option<i64>| {
        let mut s = State::default();
        s.hero.cursed_turn = turn;
        let leap = |id| Item {
            id,
            ..item(Kind::SCR_TELEPORTATION, 1, Bless::Uncursed)
        };
        s.pack.items.extend([leap(7), leap(8)]);
        s
    };
    let mut line = holds(Some(900));
    line.spoils(&[7]);
    let cursed = |s: &State| -> Vec<bool> { s.pack.items.iter().map(Item::cursed).collect() };
    assert_eq!(cursed(&line), [true, false]);
    for (turn, knows) in [(Some(900), true), (Some(800), false), (None, false)] {
        let mut next = holds(turn);
        next.learns_from(&line);
        assert_eq!(cursed(&next), [knows, false], "{turn:?}");
        // It is told on, whichever save a life begins from.
        let mut third = holds(Some(900));
        third.learns_from(&next);
        assert_eq!(cursed(&third), [true, false], "{turn:?}");
    }
}

/// The second of two scrolls that charge goes on no wand of digging and no pen before the ritual, where it is all that could lift a relic's curse.
#[test]
fn the_second_scroll_that_charges_is_kept_for_a_relics_curse() {
    let hoards = |fills: u32, more: Option<(Kind, Bless)>| {
        let mut s = State::default();
        let relics = nethack::legs::RELICS.map(|k| item(k, 1, Bless::Uncursed));
        s.pack.items.extend(relics);
        s.pack.items.push(item(Kind::SCR_CHARGING, fills, Bless::Uncursed));
        s.pack.items.extend(more.map(|(k, b)| Item {
            letter: Some('w'),
            ..item(k, 1, b)
        }));
        s.hoards()
    };
    assert_eq!([1, 2, 3].map(|n| hoards(n, None)), [false, true, false]);
    let others = [
        (Kind::SCR_BLANK_PAPER, Bless::Uncursed),
        (Kind::SCR_REMOVE_CURSE, Bless::Uncursed),
        (Kind::POT_WATER, Bless::Blessed),
    ];
    assert_eq!(others.map(|o| hoards(2, Some(o))), [false; 3]);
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

/// Ten of a Tourist's lives began amid the crowd of the Astral Plane and came to nothing there. Six began on the Plane of Water and landed elsewhere,
/// and one of them won.
#[test]
fn who_died_beside_the_crowd_on_the_astral_plane_lands_there_anew() {
    let stood = |plane: &str, level| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(1, 0),
            ..State::default()
        };
        let place = Place::new(Branch::Planes, level);
        let mut known = serde_json::to_value(&*s.dungeon).expect("the dungeon");
        known["met"][0]["special"] = plane.into();
        known["met"][0]["place"] = serde_json::to_value(place).expect("a place");
        s.dungeon = Arc::new(serde_json::from_value(known).expect("the dungeon"));
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 14, 9000);
        s.hero.place = place;
        s.reached.insert(Goal::Amulet);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let (water, astral) = (stood("water", 2), stood("astral", 1));
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let dies = |origin| {
        let mut line = game(astral.clone(), 1, 1);
        line.origin = origin;
        line.ended = Some(Duration::from_secs(50));
        line
    };
    let race = race(&NO_WISHSCUM);
    let mut run = Archive {
        now: Duration::from_secs(60),
        dice: 0,
        seats: 1,
        start: None,
        games: BTreeMap::from([(GameId(1), dies(Origin::Fresh { after: None }))]),
        points: BTreeMap::from([(PointId(1), point(&water)), (PointId(2), point(&astral))]),
    };
    let mut from = Vec::new();
    for n in 1..=9 {
        let point = race.restore(&run, GameId(n)).expect("a save").point;
        from.push(point.0);
        run.games
            .insert(GameId(n + 1), dies(Origin::Restored { point, after: None }));
    }
    assert_eq!(from, [2, 1, 1, 1, 1, 1, 1, 1, 1]);
    // With no such save left it begins beside the crowd again.
    run.points.remove(&PointId(1));
    assert_eq!(race.restore(&run, GameId(10)).expect("a save").point, PointId(2));
}

/// A Caveman's saves with the Amulet: twelve lives from the first were over in a second, and all from the second before their first copy, over 1,000 of
/// them. After three of those the first has its turn again, and keeps it.
#[test]
fn three_lives_without_a_copy_end_a_save_of_the_climb() {
    let stood = |level, turn| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(1, 0),
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 14, turn);
        s.hero.place = Place::new(Branch::Gehennom, level);
        s.reached.insert(Goal::Amulet);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let saves = [stood(21, 9000), stood(20, 9007)];
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let dies = |saves: &[State; 2], id: u32, copies: u64, secs: u64| {
        let mut line = game(saves[id as usize - 1].clone(), 1, 1);
        line.origin = Origin::Restored {
            point: PointId(id),
            after: None,
        };
        line.ended = Some(Duration::from_secs(secs));
        Arc::make_mut(&mut line.state).course.tries += copies;
        line
    };
    let race = race(&NO_WISHSCUM);
    let mut run = Archive {
        now: Duration::from_secs(60),
        dice: 0,
        seats: 1,
        start: None,
        games: (1..=12).map(|n| (GameId(n), dies(&saves, 1, 5, 1))).collect(),
        points: BTreeMap::from([(PointId(1), point(&saves[0])), (PointId(2), point(&saves[1]))]),
    };
    let mut from = Vec::new();
    for n in 12..23 {
        from.push(race.restore(&run, GameId(n)).expect("a save").point.0);
        run.games.insert(GameId(n + 1), dies(&saves, 2, 0, 50));
    }
    assert_eq!(from[..3], [2; 3]);
    assert_eq!(from[3..], [1; 8]);
    // One that is a goal further on, but blind, has three.
    let mut saves = saves;
    saves[1].reached.insert(Goal::Invocation);
    saves[1].hero.conditions = Conditions::BLIND;
    run.points.insert(PointId(2), point(&saves[1]));
    run.games = BTreeMap::from([(GameId(1), dies(&saves, 1, 5, 50))]);
    from.clear();
    for n in 1..5 {
        from.push(race.restore(&run, GameId(n)).expect("a save").point.0);
        run.games.insert(GameId(n + 1), dies(&saves, 2, 5, 50));
    }
    assert_eq!(from, [2, 2, 2, 1]);
}

/// Whoever begins a level lower with the Amulet has to come over that on which so many died. So the highest save has six lives in a row that come no higher
/// than others did, and then the one below it its turn, though each of them came up one level before it died.
#[test]
fn six_lives_in_vain_send_a_climb_back_to_a_lower_save() {
    let stood = |level, turn| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(1, 0),
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, 14, turn);
        s.hero.place = Place::new(Branch::Gehennom, level);
        s.reached.insert(Goal::Amulet);
        s.amulet_at = Some(8000);
        s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
        s.course = Course::begun(&s, Duration::ZERO, 0);
        s
    };
    let saves = [stood(21, 9000), stood(20, 9007)];
    let point = |s: &State| Point {
        game: GameId(1),
        key: String::new(),
        data: Default::default(),
        stage: Kept::Ready,
        at: Duration::ZERO,
        state: Arc::new(s.clone()),
    };
    let dies = |id: u32, level| {
        let mut line = game(stood(level, 9100), 1, 1);
        line.origin = Origin::Restored {
            point: PointId(id),
            after: None,
        };
        line.ended = Some(Duration::from_secs(50));
        Arc::make_mut(&mut line.state).course.tries += 5;
        line
    };
    let begins = |upper: &State, level| {
        let mut run = Archive {
            now: Duration::from_secs(60),
            dice: 0,
            seats: 1,
            start: None,
            games: BTreeMap::from([(GameId(1), dies(1, level))]),
            points: BTreeMap::from([(PointId(1), point(&saves[0])), (PointId(2), point(upper))]),
        };
        let mut from = Vec::new();
        for n in 1..=7 {
            let id = race(&NO_WISHSCUM).restore(&run, GameId(n)).expect("a save").point.0;
            from.push(id);
            run.games.insert(GameId(n + 1), dies(id, level));
        }
        from
    };
    assert_eq!(begins(&saves[1], 20), [2, 2, 2, 2, 2, 2, 1]);
    assert_eq!(begins(&saves[1], 19), [2, 2, 2, 2, 2, 2, 1]);
    // An experience level that such a life won is no progress.
    let grown = |n| {
        let mut line = dies(2, 20);
        Arc::make_mut(&mut line.state).hero.xl = 16;
        (GameId(n), line)
    };
    let run = Archive {
        now: Duration::from_secs(60),
        dice: 0,
        seats: 1,
        start: None,
        games: (1..=3).map(grown).collect(),
        points: BTreeMap::from([(PointId(2), point(&saves[1]))]),
    };
    let next = race(&NO_WISHSCUM).restore(&run, GameId(3)).expect("a save");
    assert_eq!(next.state.course.balked, 3);
    // Nor do few HP send it back.
    let mut hurt = saves[1].clone();
    hurt.hero.hp = 9;
    assert!(!hurt.fit() && hurt.fit_hurt());
    assert_eq!(begins(&hurt, 20), [2, 2, 2, 2, 2, 2, 1]);
    // A blind hero's is the highest too, but has three lives, and is not begun from again while there is another.
    let mut blind = saves[1].clone();
    blind.hero.conditions = Conditions::BLIND;
    assert_eq!(begins(&blind, 19), [2, 2, 2, 1, 1, 1, 1]);
}

/// A Rogue stood before one Castle for 920 sets of copies. After thirty the next life begins before it, where a save is of a hero about as strong, and
/// comes to a Castle made anew. With none it goes on where it stands.
#[test]
fn a_castle_that_holds_out_is_left_for_another() {
    let stood = |castle: bool, xl, turn, tries| {
        let dl = if castle { 12 } else { 1 };
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            dungeon: dungeon(dl, 0),
            ..State::default()
        };
        if castle {
            let mut known = serde_json::to_value(&*s.dungeon).expect("the dungeon");
            known["met"][0]["special"] = "castle".into();
            s.dungeon = Arc::new(serde_json::from_value(known).expect("the dungeon"));
        }
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.turn) = (90, 90, xl, turn);
        s.hero.place = Place::new(Branch::Gehennom, dl);
        s.reached.insert(Goal::Xl);
        s.found.bridge.tries = tries;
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
    let race = race(&NO_WISHSCUM);
    for (sets, xl, spent, leaves) in [
        (29, 14, false, false),
        (30, 14, true, true),
        (30, 12, true, true),
        (30, 11, true, false),
    ] {
        let there = stood(true, 14, 9000, sets);
        assert_eq!(there.held_out(), spent, "{sets}");
        let mut line = game(there.clone(), 1, 1);
        line.ended = Some(Duration::from_secs(60));
        let run = Archive {
            now: Duration::ZERO,
            dice: 0,
            seats: 1,
            start: Some(PointId(1)),
            games: BTreeMap::from([(GameId(1), line)]),
            points: BTreeMap::from([
                (PointId(1), point(&stood(false, xl, 8000, 0))),
                (PointId(2), point(&stood(true, 14, 8500, 7))),
            ]),
        };
        let next = race.restore(&run, GameId(1)).expect("a save");
        assert_eq!(next.point == PointId(1), leaves, "{sets} sets, and level {xl} before");
        assert_eq!(next.state.found.bridge.tries, 0);
        if spent {
            assert_eq!(race.loses(&run, GameId(1), &there).is_none(), leaves);
        }
    }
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
    s.take(view(6, r#""less":[1]"#));
    // Both come back in one row, and the first is taken for what the thief had.
    s.take(view(7, &format!(r#""inv":[{},{}]"#, named(2), named(3))));
    assert_eq!(real(&s), [2]);
    s.take(view(8, &format!(r#""less":[2],"inv":[{}]"#, bag(&named(2)))));
    assert_eq!(real(&s), [3]);
    // One that comes back alone may be of plastic too: then the thief still has the real one.
    s.take(view(9, r#""less":[3]"#));
    s.take(view(10, &format!(r#""inv":[{}]"#, named(4))));
    assert_eq!(real(&s), [4]);
    s.take(view(
        11,
        &format!(r#""less":[4],"inv":[{}]"#, bag(&[named(2), named(4)].join(","))),
    ));
    assert!(!s.pack.relics().amulet && s.robbed.iter().any(|i| i.kind == Kind::AMULET_OF_YENDOR));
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

/// A Caveman crossed a river of lava with the Amulet by a ring of levitation. It never came off again, and that hand was for the ring that says what a
/// zap makes of him: he had eight charges, and no other body for the rest of his game.
#[test]
fn a_ring_of_levitation_comes_off_on_the_way_up() {
    let mut s = State::default();
    s.hero.place = Place::new(Branch::Gehennom, 15);
    s.view.status = Some(Status::default());
    let ring = Item {
        letter: Some('f'),
        worn: Worn::RIGHT_RING,
        ..item(Kind::RIN_LEVITATION, 1, Bless::Uncursed)
    };
    s.pack.items = vec![ring, item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed)];
    let stays = |s: &State| nethack::guard::refuse(s, &Request::keys("Rf")).is_some();
    // Who goes up as itself floats up all the way.
    s.ruleset = &ANY;
    assert!(stays(&s));
    s.ruleset = &NO_WISHSCUM;
    assert!(!stays(&s));
}

/// The Wizard's curse fell on the ring that a hero had leapt by, and the one that gives bodies lay in the pack from there to the Planes.
#[test]
fn the_ring_of_the_leap_leaves_the_hand_on_the_last_level() {
    let mut s = State::default();
    s.reached.insert(Goal::Wand);
    let last = Place::new(Branch::Gehennom, 22);
    Arc::make_mut(&mut s.dungeon).deepest(last);
    s.hero.place = Place::new(Branch::Gehennom, 15);
    let leap = Item {
        letter: Some('t'),
        worn: Worn::LEFT_RING,
        ..item(Kind::RIN_TELEPORT_CONTROL, 1, Bless::Uncursed)
    };
    s.pack.items = vec![item(Kind::CANDELABRUM_OF_INVOCATION, 1, Bless::Uncursed), leap];
    s.pack.items[0].spe = 7;
    assert!(!s.keeps_ring_on());
    s.pack.items.push(item(Kind::SPE_BOOK_OF_THE_DEAD, 1, Bless::Uncursed));
    assert!(!s.keeps_ring_on() && s.stuck_ring().is_none());
    s.hero.place = last;
    assert!(s.keeps_ring_on());
    s.pack.items[1].bless = Bless::Cursed;
    assert_eq!(s.stuck_ring(), Some('t'));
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

/// Vlad comes to a free square beside the hero, and a closet with its door closed has none: a Tourist waited in one for him for four minutes.
#[test]
fn a_closet_with_its_door_closed_is_shut() {
    let (me, door, next) = (Square::new(20, 10), Square::new(21, 10), Square::new(21, 11));
    let shut = |land: &[(Square, u8)]| {
        let mut s = State::default();
        let land = land.iter().map(|(at, what)| format!("[{},{what}]", at.cell()));
        let land = land.collect::<Vec<_>>().join(",");
        let hero = r#"{"x":20,"y":10,"dn":6,"dl":1,"dep":37}"#;
        s.take(view(5, &format!(r#""whole":1,"hero":{hero},"land":[{land}]"#)));
        s.shut_in()
    };
    assert_eq!(shut(&[(me, FLOOR), (door, DOOR)]), Some((Dir::L, door, false)));
    assert_eq!(shut(&[(me, FLOOR), (door, DOOR), (next, FLOOR)]), None);
    assert_eq!(shut(&[(me, FLOOR), (door, NO_DOOR)]), None);
    assert_eq!(shut(&[(me, FLOOR), (next, DOOR)]), None);
}

/// A peaceful one's death costs a point of Luck half the time. A Ranger who had killed ten waited for a Luck of -10 to mend, and had 0.
#[test]
fn every_other_death_of_a_peaceful_one_is_counted() {
    let mut s = State::default();
    let jackal = Species::named("jackal").expect("a kind").0;
    let hero = r#"{"x":20,"y":10,"dn":0,"dl":5,"dep":5}"#;
    let near = Square::new(22, 10).cell();
    s.take(view(
        5,
        &format!(r#""whole":1,"hero":{hero},"mon":[{{"i":{near},"mnum":{jackal},"peace":1}}]"#),
    ));
    let mut counted = Vec::new();
    for turn in 6..10 {
        s.take(says(turn, "You kill the jackal!"));
        counted.push(s.luck());
    }
    assert_eq!(counted, [-1, -1, -2, -2]);
}

/// Below 0 Luck a Ranger wished three times for scrolls of teleportation, and had no body left in the Valley. The ring that gives them comes cursed then, and
/// goes on all the same, unless its hand is for the ring that says where a leap goes.
#[test]
fn a_hero_with_bad_luck_wishes_for_the_ring_that_gives_bodies() {
    let (control, change, steers) = (
        Kind::RIN_POLYMORPH_CONTROL,
        Kind::RIN_POLYMORPH,
        Kind::RIN_TELEPORT_CONTROL,
    );
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.favor.luck = -4;
    s.reached.insert(Goal::Wand);
    let wand = Item {
        spe: 8,
        ..item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed)
    };
    let leap = item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed);
    s.pack.items = vec![wand, leap, item(control, 1, Bless::Uncursed)];
    let wish = |s: &State| s.next_wish().expect("a wish").kind;
    assert_eq!(wish(&s), change);
    s.pack.items.push(item(change, 1, Bless::Cursed));
    assert!(s.morphs());
    assert_eq!(wish(&s), Kind::SCR_TELEPORTATION);
    s.pack.items.push(item(steers, 1, Bless::Uncursed));
    assert!(!s.morphs());
    s.pack.items.remove(3);
    assert_eq!(wish(&s), Kind::SCR_TELEPORTATION);
    // With no charge left that comes first.
    s.pack.items[0].spe = 0;
    assert_eq!(wish(&s), Kind::WAN_POLYMORPH);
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

/// A pick-axe is no way down through Gehennom's mazes. A wand that digs is wished for behind the bodies, the ring that gives them and the way back up to the
/// Quest, and one leap at the least, and before more of those.
#[test]
fn a_hero_wishes_for_one_leap_then_for_a_wand_that_digs_and_then_for_more() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.reached.extend([Goal::Wand, Goal::Bell]);
    let wand = |letter, kind, spe| Item {
        letter: Some(letter),
        spe,
        ..item(kind, 1, Bless::Uncursed)
    };
    let one = |letter, kind| wand(letter, kind, 0);
    s.pack.items = vec![
        wand('a', Kind::WAN_POLYMORPH, 8),
        one('b', Kind::PICK_AXE),
        one('c', Kind::SCR_CHARGING),
    ];
    s.pack.items.push(one('d', Kind::RIN_POLYMORPH_CONTROL));
    let wish = |s: &State| s.next_wish().expect("a wish").kind;
    assert!(s.lacks_bore());
    assert_eq!(wish(&s), Kind::RIN_POLYMORPH);
    s.pack.items.push(one('e', Kind::RIN_POLYMORPH));
    assert_eq!(wish(&s), Kind::SCR_TELEPORTATION);
    // Paper that it can make a leap of is for that first.
    s.pack.items.push(one('g', Kind::SCR_BLANK_PAPER));
    assert!(!s.lacks_bore());
    s.pack.items.push(item(Kind::SCR_TELEPORTATION, 1, Bless::Cursed));
    assert!(s.lacks_bore());
    assert_eq!(wish(&s), Kind::WAN_DIGGING);
    s.pack.items.push(wand('f', Kind::WAN_DIGGING, 4));
    assert!(!s.lacks_bore());
    assert_eq!(wish(&s), Kind::SCR_TELEPORTATION);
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
            item(Kind::RIN_TELEPORT_CONTROL, 1, Bless::Uncursed),
        ];
        assert_eq!(s.chooses(), chooses, "{weapon} in {held}, {ring:?} {bless:?}");
        assert_eq!(s.pack.ring(Kind::RIN_TELEPORT_CONTROL), chooses);
        s.pack.items.push(item(Kind::SCR_REMOVE_CURSE, 1, Bless::Uncursed));
        assert!(s.chooses());
    }
}

/// At few HP beside a foe a life has no turn for other dice, and a body comes before a potion. That body's HP are worn down before its own.
#[test]
fn a_hero_is_near_death_by_the_hp_of_its_body_and_its_own() {
    let mut s = State::default();
    (s.hero.hp, s.hero.hp_max, s.hero.at) = (3, 77, Square::new(10, 10));
    assert!(!s.near_death(), "nobody is near");
    s.view.monsters.push(Monster {
        species: Species::named("giant ant"),
        name: "giant ant".to_owned(),
        glyph: 'a',
        at: Square::new(12, 10),
        mood: Mood::Hostile,
        still: false,
    });
    assert!(s.near_death());
    (s.hero.form, s.hero.under) = (Some(Form::Lich), Some((7, 77)));
    assert!(s.near_death(), "in a body with as little");
    s.hero.under = Some((50, 77));
    assert!(!s.near_death(), "with its own HP to come");
}

/// Next to dead beside Earth's portal a xorn takes another such body, but not the one that it needs on Air.
#[test]
fn a_xorn_with_little_left_takes_another_body_beside_the_portal_of_earth() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let hero = r#"{"x":20,"y":10,"dn":7,"dl":5,"dep":-1}"#;
    s.read(Answer {
        outcome: Outcome::Done,
        view: View::default(),
        rows: vec![view(5, &format!(r#""whole":1,"hero":{hero}"#))],
    });
    assert_eq!(s.depth(), planes::EARTH);
    let mut wand = item(Kind::WAN_POLYMORPH, 1, Bless::Uncursed);
    wand.spe = 3;
    s.pack.items = vec![item(Kind::RIN_POLYMORPH_CONTROL, 1, Bless::Uncursed), wand];
    s.course.bare = Bare::default().from(&s);
    s.course.bare.portal = Some(Square::new(21, 11));
    (s.hero.form, s.hero.hp, s.hero.hp_max) = (Some(Form::Xorn), 10, 40);
    assert!(planes::spent(&s));
    let not = |change: fn(&mut State)| {
        let mut s = s.clone();
        change(&mut s);
        !planes::spent(&s)
    };
    assert!(not(|s| s.hero.hp = 20), "with half of its HP");
    assert!(not(|s| s.pack.items[1].spe = 2), "with two bodies left");
    assert!(not(|s| s.hero.at = Square::new(18, 10)), "on its way there");
    assert!(not(|s| s.course.slips = true), "a second time");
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

/// Orcus' ghosts stand by the stairs into his town, and a hero makes ready for them below. It knows the town by where it slew him, if by nothing else.
#[test]
fn the_town_of_a_dead_orcus_is_right_above() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let gehennom = |level| Place::new(Branch::Gehennom, level);
    s.hero.place = gehennom(14);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    assert!(!climb::beneath_ghosts(&s), "while he lives");
    s.kills.push(Kill {
        species: Species::ORCUS,
        turn: 9,
        at: Spot {
            place: gehennom(13),
            at: Square::new(14, 4),
        },
    });
    assert!(climb::beneath_ghosts(&s));
    s.hero.place = gehennom(13);
    assert!(!climb::beneath_ghosts(&s), "in it");
    // He had come down after the hero.
    s.found.town = Some(12);
    assert!(climb::beneath_ghosts(&s));
    // The last potion is for them, and is not drunk before that whatever stands about the hero.
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    s.course.vain = 1;
    s.view.monsters.push(Monster {
        species: Species::named("vampire bat"),
        name: "vampire bat".to_owned(),
        glyph: 'B',
        at: s.hero.at,
        mood: Mood::Hostile,
        still: false,
    });
    (s.hero.hp, s.hero.hp_max) = (50, 100);
    assert!(!climb::flees(&s), "below it");
    s.hero.place = gehennom(12);
    assert!(climb::flees(&s), "in it");
    s.hero.place = gehennom(13);
    s.pack.items.clear();
    assert!(!climb::beneath_ghosts(&s), "without the Amulet");
}

/// Any lord of demons above whom no copy came past is a reason to go up as a copy that got away from him, in the lives after that too.
#[test]
fn a_hero_goes_up_with_care_where_no_copy_came_past_a_lord() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 4);
    s.pack.items.push(item(Kind::AMULET_OF_YENDOR, 1, Bless::Uncursed));
    s.pack.items.push(item(Kind::POT_GAIN_LEVEL, 1, Bless::Cursed));
    assert!(!climb::beneath_foes(&s));
    s.notes_dud("past a demon lord");
    let mut next = s.clone();
    next.learns_from(&s);
    assert!(climb::beneath_foes(&s) && climb::beneath_foes(&next));
    // Two such sets in vain, and it leaves by its potion.
    next.gives_up("away from the stairs above", false);
    assert!(!climb::flees(&next));
    next.gives_up("away from the stairs above", false);
    assert!(climb::flees(&next));
    next.hero.place.level = 5;
    assert!(!climb::beneath_foes(&next) && !climb::flees(&next));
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

/// Out of Gehennom with the Amulet and a last charge a hero still makes scrolls that charge of its paper, whatever ring it wears, till it has the bodies
/// for the Planes.
#[test]
fn a_hero_near_the_planes_makes_bodies_till_it_has_enough_for_them() {
    let mut s = hall(19);
    let wand = |spe| Item {
        spe,
        ..item(Kind::WAN_POLYMORPH, 1, Bless::Blessed)
    };
    s.pack.items.push(wand(6));
    assert!(!s.bodied_for_planes(), "in Gehennom");
    s.hero.place = Place::new(Branch::Doom, 12);
    assert!(s.bodied_for_planes(), "with six charges");
    s.pack.items.retain(|i| i.kind != Kind::WAN_POLYMORPH);
    s.pack.items.push(wand(1));
    assert!(!s.bodied_for_planes(), "with one charge and the ring");
    s.pack.items.push(item(Kind::SCR_CHARGING, 1, Bless::Cursed));
    assert!(!s.bodied_for_planes(), "a cursed one fills nothing");
    s.pack.items.push(item(Kind::SCR_CHARGING, 1, Bless::Uncursed));
    assert!(s.bodied_for_planes(), "with a scroll");
}
