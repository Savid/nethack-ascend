//! What the story makes of events, and what is drawn of it by whichever theme.

use nethack::conduct::{Conduct, Conducts};
use nethack::ruleset::{ANY, ONE_LIFE, Ruleset, UNARMED_NAKED_VEGAN};

use super::canvas::{Colours, Rgb};
use super::story::{COLS, Fate, Glyph, ROWS, Stand};
use super::*;

pub fn stand(depth: i16, level: u32, at: (u8, u8)) -> Stand {
    Stand {
        depth,
        level,
        turn: 1,
        hp: 9,
        hp_max: 10,
        at: Some(at),
    }
}

/// The game, or a copy, comes to a level, on squares it crossed.
pub fn plays(who: Option<Who>, stand: Stand, walked: &[(u8, u8)]) -> Event {
    let mut screen = story::blank();
    stand
        .at
        .into_iter()
        .for_each(|(x, y)| screen[usize::from(y)][usize::from(x)].ch = '@');
    let walked = walked.to_vec();
    Event::Played {
        who,
        line: 0,
        stand,
        screen,
        keys: String::new(),
        walked,
    }
}

/// A game on level 9, and of its copies, where its ruleset makes any, one on the same level, one that left it and one that died.
pub fn story(rules: &'static Ruleset) -> Story {
    let mut story = Story::new(Hero {
        rules,
        ..Hero::default()
    });
    story.take(0.1, plays(None, stand(9, 9, (10, 10)), &[]));
    if !rules.copies {
        return story;
    }
    story.take(
        0.2,
        Event::Set {
            set: 1,
            why: "climb",
            count: 5,
            line: 0,
        },
    );
    story.take(0.3, plays(Some((1, 0)), stand(9, 9, (12, 10)), &[(11, 10), (12, 10)]));
    story.take(0.3, plays(Some((1, 1)), stand(8, 8, (30, 5)), &[(30, 5)]));
    story.take(0.4, plays(Some((1, 1)), stand(9, 109, (31, 5)), &[(31, 5)]));
    story.take(0.4, plays(Some((1, 2)), stand(9, 9, (14, 10)), &[(14, 10)]));
    story.take(
        0.5,
        Event::Died {
            who: (1, 2),
            cause: "a newt".to_owned(),
        },
    );
    story
}

/// Only a copy that never left the game's level has the same map.
#[test]
fn a_copy_that_left_the_level_is_not_drawn_on_its_map() {
    let mut story = story(&ANY);
    story.tick(0.5);
    let crossed: Vec<usize> = (0..COLS * ROWS).filter(|i| story.crowd[*i].steps > 0).collect();
    assert_eq!(crossed, [11, 12, 14].map(|x| 10 * COLS + x));
    assert_eq!((story.at_play().count(), story.died), (2, 1));
    // Let go of, it stays dead and is counted once.
    story.take(0.6, Event::Dropped((1, 2)));
    story.take(0.6, Event::Kept((1, 0)));
    story.tick(1.0);
    assert_eq!((story.at_play().count(), story.died, story.kept), (0, 1, 1));
}

/// Another line plays beside the game's own, and one takes over from one that was lost.
#[test]
fn what_is_told_is_the_games_own() {
    let mut story = story(&ANY);
    story.take(
        0.6,
        Event::Set {
            set: 2,
            why: "sanctum",
            count: 9,
            line: 2,
        },
    );
    story.take(0.6, plays(Some((2, 0)), stand(40, 40, (1, 1)), &[]));
    assert_eq!(story.focus().map(|s| s.why), Some("climb"));
    // It comes further, and is shown from then on with the way it went.
    story.take(
        0.7,
        Event::Beside {
            line: 2,
            stand: stand(30, 30, (1, 1)),
        },
    );
    let mut ahead = plays(None, stand(31, 31, (1, 1)), &[]);
    if let Event::Played { line, .. } = &mut ahead {
        *line = 2;
    }
    story.take(0.8, ahead);
    assert_eq!(story.focus().map(|s| s.why), Some("sanctum"));
    assert_eq!(story.trail, [(0.1, 9), (0.7, 30), (0.8, 31)]);
    let goals = |game, all: &[&str]| Event::Goals {
        game,
        reached: all.iter().map(|g| (*g).to_owned()).collect(),
    };
    story.take(1.0, goals(1, &["wish"]));
    story.take(2.0, goals(1, &["wish", "xl"]));
    story.take(3.0, Event::Lost(1));
    assert_eq!(story.when("xl"), Some(2.0));
    // It is one that was saved, from before the last goal, which it has yet to reach.
    story.take(4.0, goals(2, &["wish"]));
    story.take(5.0, goals(2, &["wish", "xl"]));
    assert_eq!(story.reached, [("wish".to_owned(), 1.0), ("xl".to_owned(), 5.0)]);
}

/// A leg ends with its own goals, whichever leg stands before it.
#[test]
fn legs_may_end_in_another_order() {
    let mut story = story(&ANY);
    let reach = |story: &mut Story, at: f64, all: &[&str]| {
        let reached = all.iter().map(|goal| (*goal).to_owned()).collect();
        story.take(at, Event::Goals { game: 1, reached });
    };
    reach(&mut story, 1.0, &[]);
    reach(&mut story, 2.0, &["bell", "candelabrum"]);
    assert_eq!((story.leg(), story.ended(1)), (0, None));
    reach(&mut story, 3.0, &["bell", "candelabrum", "book"]);
    assert_eq!((story.leg(), story.ended(1), story.took(1)), (0, Some(3.0), Some(3.0)));
    reach(&mut story, 5.0, &["bell", "candelabrum", "book", "gear"]);
    assert_eq!((story.leg(), story.took(0), story.took(1)), (2, Some(2.0), Some(3.0)));
    reach(&mut story, 6.0, &["bell", "candelabrum", "book", "gear", "amulet"]);
    story.take(7.0, plays(None, stand(0, 7 << 8 | 5, (1, 1)), &[]));
    assert_eq!((story.leg(), story.took(3)), (4, Some(1.0)));
    story.take(9.0, Event::Won);
    assert_eq!((story.leg(), story.took(4)), (5, Some(2.0)));
    // The clock goes on to what all of it took, and the win stays where it was.
    story.tick(9.25);
    assert_eq!((story.won, story.time()), (Some(9.0), 9.25));
    story.take(9.5, Event::Won);
    story.tick(12.0);
    assert_eq!((story.won, story.time(), story.took(4)), (Some(9.0), 9.5, Some(2.5)));
}

/// A game without copies is over long before it was shown. Each turn of it is, in order and for long enough, and the clock is its own.
#[test]
fn a_fast_game_is_shown_slowly() {
    let game = |speed: u32, turns: i32| {
        let (mut pace, mut story) = (Pace::default(), story(&ONE_LIFE));
        // Four things are told of each turn, a thousandth of a second apart.
        for i in 0..4 * turns {
            let on = Stand {
                turn: i64::from(i / 4 + 2),
                hp: i,
                ..stand(9, 9, (1, 1))
            };
            pace.add(f64::from(i) / 1000.0, plays(None, on, &[]));
        }
        let end = f64::from(turns) / 250.0;
        pace.add(end, Event::Fell("killed by a newt".to_owned()));
        pace.add(end, Event::Over("its game ended".to_owned()));
        let (mut now, mut seen, mut clocks) = (0.0, Vec::new(), Vec::new());
        while story.over().is_none() {
            while let Some((own, event)) = pace.next(now, speed) {
                story.take_late(now, own, event);
            }
            now += 0.01;
            story.tick(now);
            if seen.last() != Some(&(story.game.turn, story.game.hp)) {
                seen.push((story.game.turn, story.game.hp));
            }
            clocks.push(story.time());
        }
        // What stands of a turn is how it ended.
        let ends: Vec<(i64, i32)> = (0..turns).map(|i| (i64::from(i) + 2, 4 * i + 3)).collect();
        if speed == 1 && turns == 100 {
            assert_eq!(seen, ends);
        }
        assert!(clocks.is_sorted());
        story.tick(now + 9.0);
        assert!((story.time() - end).abs() < 1e-9 && story.fell.as_deref() == Some("killed by a newt"));
        now
    };
    let [easy, faster, at_once, long] =
        [(1, 100), (4, 100), (0, 100), (1, 3000)].map(|(speed, turns)| game(speed, turns));
    assert!(easy > 5.0 && easy < 15.0, "{easy}");
    assert!(faster > easy / 5.0 && faster < easy / 3.0, "{faster}");
    assert!(at_once < 0.1, "{at_once}");
    // Whoever starves for thousands of turns does so in a minute.
    assert!(long > 50.0 && long < 70.0, "{long}");
}

/// Levels of every kind: their branch's number, their own there, and their depth.
pub const LEVELS: [(u32, u32, i16); 15] = [
    (0, 9, 9),
    (0, 27, 27),
    (1, 1, 28),
    (1, 10, 37),
    (1, 20, 47),
    (2, 8, 13),
    (3, 5, 17),
    (4, 1, 5),
    (5, 1, 24),
    (6, 2, 36),
    (7, 5, 0),
    (7, 4, -1),
    (7, 3, -2),
    (7, 2, -3),
    (7, 1, -4),
];

/// What a copy's own small screen says of it stays between its corners, however long, and always says where it is.
#[test]
fn a_label_ends_before_its_tile_does() {
    const LEFT: usize = 3;
    let story = story(&ANY);
    let mut copy = story.sets[0].copies[1].clone();
    copy.cause = "a killer whose name is far too long for any of them".to_owned();
    let fates = [
        Fate::Waiting,
        Fate::Playing,
        Fate::Back,
        Fate::Died,
        Fate::Dropped,
        Fate::Kept,
    ];
    for ((branch, number, depth), w) in LEVELS.into_iter().flat_map(|level| (13..=40).map(move |w| (level, w))) {
        (copy.stand.depth, copy.stand.level) = (depth, branch << 8 | number);
        for (number, fate) in [1, 64, 199, 99_999]
            .into_iter()
            .flat_map(|n| fates.map(|fate| (n, fate)))
        {
            copy.fate = fate;
            let area = canvas::Area::new(LEFT, 0, w, 6);
            let (mut bare, mut c) = (
                Canvas::new(50, 6, ink::TEXT, ink::GROUND),
                Canvas::new(50, 6, ink::TEXT, ink::GROUND),
            );
            bare.frame(LEFT, 0, w, 6, ink::TEXT);
            parts::window(&mut c, area, &story, &copy, number, 9.0);
            let mut at = |x, y| (c.at(x, y).map(|k| k.ch), bare.at(x, y).map(|k| k.ch));
            for (x, y) in (0..=LEFT).chain(LEFT + w - 1..50).flat_map(|x| [(x, 0), (x, 5)]) {
                let (drawn, frame) = at(x, y);
                assert_eq!(drawn, frame, "depth {depth}, copy {number}, {w} wide, column {x}");
            }
            let title: String = (LEFT + 1..LEFT + w - 1).filter_map(|x| at(x, 0).0).collect();
            let place = story.place(depth, copy.stand.level);
            assert!(
                title.contains(&format!("{} ", place.full)) || title.contains(&format!("{} ", place.short)),
                "{title}"
            );
        }
    }
}

/// The Castle and the Sanctum are called so once it is known which levels they are, and not before.
#[test]
fn a_level_is_called_what_it_is_known_to_be() {
    let mut story = story(&ANY);
    let called = |story: &Story, (branch, number, depth): (u32, u32, i16)| {
        let place = story.place(depth, branch << 8 | number);
        assert!(place.short.len() <= 10 && place.short.len() <= place.full.len());
        (place.full, place.short)
    };
    let [castle, square, sanctum] = [(0, 27, 27), (1, 19, 46), (1, 20, 47)];
    assert_eq!(called(&story, castle).0, "Dungeon 27");
    story.take(1.0, plays(None, stand(46, 1 << 8 | 19, (1, 1)), &[]));
    assert_eq!(called(&story, castle), ("The Castle".to_owned(), "Castle".to_owned()));
    assert_eq!(called(&story, sanctum).1, "Geh 47");
    let reached = vec!["square".to_owned(), "invocation".to_owned()];
    story.take(2.0, Event::Goals { game: 1, reached });
    story.take(3.0, plays(None, stand(47, 1 << 8 | 20, (1, 1)), &[]));
    assert_eq!(called(&story, sanctum).0, "Moloch's Sanctum");
    assert_eq!(called(&story, square).0, "Gehennom 46");
    let all = LEVELS.map(|level| called(&story, level).0);
    assert_eq!(
        all,
        [
            "Dungeon 9",
            "The Castle",
            "Valley of the Dead",
            "Gehennom 37",
            "Moloch's Sanctum",
            "Gnomish Mines 13",
            "Quest 5",
            "Sokoban 5",
            "Fort Ludios",
            "Vlad's Tower 36",
            "Plane of Earth",
            "Plane of Air",
            "Plane of Fire",
            "Plane of Water",
            "Astral Plane",
        ]
    );
    // One that is in no list.
    assert_eq!(called(&story, (8, 2, 3)).0, "level 3");
}

/// Shades that nobody tells apart while a picture moves are not left standing once it rests.
#[test]
fn a_picture_at_rest_is_exact() {
    let ground = |shade: u8| Canvas::new(40, 20, ink::TEXT, Rgb(11, 13, shade));
    let shades = Shades {
        colours: Colours::All,
        unicode: true,
    };
    let mut shown = ground(23);
    let mut moves = ground(20);
    assert_eq!(moves.change(Some(&mut shown), Some(&ground(26)), shades), "");
    let mut rests = ground(20);
    assert!(!rests.change(Some(&mut moves), Some(&ground(20)), shades).is_empty());
    assert!(rests == ground(20));
}

#[test]
fn colours_are_as_the_player_asked() {
    let of = |vars: &'static [(&str, &str)]| {
        let shades = Shades::of(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned()));
        (shades.colours, shades.unicode)
    };
    assert_eq!(
        of(&[("TERM", "tmux-256color"), ("LANG", "C.UTF-8")]),
        (Colours::Many, true)
    );
    assert_eq!(
        of(&[("TERM", "xterm"), ("COLORTERM", "truecolor")]),
        (Colours::All, false)
    );
    assert_eq!(
        of(&[("COLORTERM", "truecolor"), ("NO_COLOR", "1")]),
        (Colours::None, false)
    );
    assert_eq!(
        of(&[("TERM", "linux"), ("LANG", "en_US.UTF-8")]),
        (Colours::Sixteen, false)
    );
    // Nothing of a picture without colours needs one.
    let mut canvas = Canvas::new(3, 1, Rgb(255, 0, 0), ink::GROUND);
    canvas.text(0, 0, "ab", Rgb(0, 255, 0));
    let plain = Shades {
        colours: Colours::None,
        unicode: true,
    };
    assert!(!canvas.draw(None, plain).contains("38;"));
    // A blank in it is one, however light its ground is.
    let sky = Canvas::new(3, 1, ink::TEXT, Rgb(200, 220, 255));
    assert!(!sky.draw(None, plain).contains('█'));
}

/// Nobody waits for the picture: with nobody to hear it and no room left, what is told is lost.
#[test]
fn a_game_never_waits_for_who_watches() {
    let (to, told) = sync_channel(1);
    let teller = Teller::new(to, Instant::now());
    (0..9).for_each(|_| teller.kept((1, 1)));
    assert_eq!(told.try_iter().count(), 1);
}

/// A name in a game may hold anything.
#[test]
fn nothing_drawn_steers_the_terminal() {
    let mut canvas = Canvas::new(9, 1, ink::TEXT, ink::GROUND);
    canvas.text(0, 0, "a\x1b[2J\n\u{9b}b", ink::GAME);
    let plain = Shades {
        colours: Colours::None,
        unicode: true,
    };
    assert_eq!(canvas.lines(plain), "a [2J  b\n");
}

/// What a record tells is what was told.
#[test]
fn a_record_gives_back_what_was_told() -> Result<()> {
    let at = std::env::temp_dir().join(format!("ascend-record-{}", std::process::id()));
    let told = || {
        let mut copy = plays(Some((1, 0)), stand(9, 9, (12, 10)), &[(11, 10)]);
        if let Event::Played { screen, .. } = &mut copy {
            screen[3][7] = Glyph {
                ch: '1',
                ink: 16,
                reversed: true,
            };
        }
        let game = |at| plays(None, stand(9, 9, at), &[]);
        [
            game((10, 10)),
            copy,
            game((11, 10)),
            Event::Back((1, 0)),
            game((11, 10)),
            Event::Won,
        ]
    };
    let hero = Hero {
        is: "neutral human Valkyrie".to_owned(),
        ..Hero::default()
    };
    let mut record = Record::create(&at, &hero)?;
    told().iter().try_for_each(|event| record.note(1.5, event))?;
    drop(record);
    let text = std::fs::read_to_string(&at)?;
    std::fs::remove_file(&at)?;
    let (read, events) = record::read(text)?;
    assert_eq!(read.is, hero.is);
    assert_eq!(events.len(), 6);
    for ((at, read), told) in events.iter().zip(&told()) {
        let same = match (read, told) {
            (Event::Played { screen: a, .. }, Event::Played { screen: b, .. }) => a == b,
            _ => true,
        };
        assert!(same && *at == 1.5);
        assert_eq!(serde_json::to_string(read)?, serde_json::to_string(told)?);
    }
    Ok(())
}

/// Who swore something off is seen to all the while, in the smallest window too, and what the winner did without is told at its end.
#[test]
fn what_the_hero_does_without_is_told() {
    let text = |c: &Canvas| {
        let shades = Shades {
            colours: Colours::None,
            unicode: true,
        };
        c.lines(shades)
    };
    let mut story = story(&UNARMED_NAKED_VEGAN);
    story.hero.sworn = story.hero.rules.conducts;
    let painter = Painter::new(&themes::ALL[0], shades());
    // Long after the names of the themes and the keys are gone.
    story.tick(60.0);
    for w in [COLS, 200] {
        let mut canvas = Canvas::new(w, ROWS, ink::TEXT, ink::GROUND);
        painter.hint(&story, &mut canvas);
        assert!(text(&canvas).contains("no weapon, no armor, no animal products"));
    }
    let kept = [
        Conduct::Weaponless,
        Conduct::Nudist,
        Conduct::Vegan,
        Conduct::Vegetarian,
        Conduct::Atheist,
    ];
    story.take(61.0, Event::Without(Conducts::of(&kept)));
    story.take(61.0, Event::Won);
    // What was sworn comes first, and then what else she did without.
    let all = "Never struck with a weapon, wore armor, ate animal products or prayed";
    assert_eq!(words::never(&story, 200).as_deref(), Some(all));
    let sworn = "Never struck with a weapon, wore armor or ate animal products";
    assert_eq!(words::never(&story, all.len() - 1).as_deref(), Some(sworn));
    assert_eq!(words::never(&story, 9), None);
    let said = |c: Canvas| text(&c).split_whitespace().collect::<Vec<_>>().join(" ");
    for (colours, terminal) in [
        (Colours::All, Some((COLS, ROWS))),
        (Colours::None, Some((COLS, ROWS))),
        (Colours::None, None),
    ] {
        let shades = Shades { colours, unicode: true };
        let page = said(card::page(&story, shades, terminal));
        for words in ["struck with a weapon", "wore armor", "animal products"] {
            assert!(page.contains(words), "it says no {words}: {page}");
        }
    }
    // Of all eleven, two go without saying beside no food at all, two find room, and the rest are counted.
    assert_eq!(
        words::without(Conducts::of(&Conduct::ALL), 30),
        "no weapon, no armor and 7 more"
    );
    assert_eq!(words::without(Conducts::default(), 30), "");
}
