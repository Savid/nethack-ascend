//! What each theme in the list has to keep, whoever wrote it. They are tried on a win that was really played, as fast as the fastest
//! machines win, and on every step of a made-up one.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use nethack::kit::Goal;
use nethack::ruleset::{self, ANY, Art, Ends, Leg, NO_WISHSCUM, ONE_LIFE, Ruleset};
use screen::vt::Vt;

use super::*;
use crate::watch::canvas::Colours;
use crate::watch::replay::Film;
use crate::watch::story::{Event, Fate, Hero};
use crate::watch::tests::{LEVELS, plays, stand, story};
use crate::watch::{FRAME, card};

/// How long the win takes here, in seconds.
const TOOK: f64 = 6.0;
/// When the made-up story stands: a theme may begin with what all of it is.
const NOW: f64 = 5.0;

const fn shades(colours: Colours, unicode: bool) -> Shades {
    Shades { colours, unicode }
}
const BEST: Shades = shades(Colours::All, true);
/// The least that a terminal can.
const LEAST: Shades = shades(Colours::None, false);

/// A win that was recorded, which took 6 seconds.
fn film() -> Film {
    let text = include_str!("../../../win.jsonl");
    let won = text.lines().find(|line| line.contains(r#""Won""#)).unwrap();
    let ends: f64 = won.split([':', ',']).nth(1).unwrap().parse().unwrap();
    Film::new(text.to_owned(), ends / TOOK).unwrap()
}

/// Legs of no ruleset there is: more of them than have room beside each other, some without a picture, and one that ends before its turn.
const MANY: Ruleset = Ruleset {
    name: "many",
    legs: &[
        leg(
            "GROW STRONG",
            "Everything there is to fight is fought",
            &[Goal::Xl],
            None,
        ),
        leg(
            "THE CASTLE",
            "A wand that grants wishes lies in it",
            &[Goal::Castle],
            None,
        ),
        leg("THE BELL", "The Quest is for that", &[Goal::Bell], Some(Art::Relics)),
        leg("THE CANDLES", "Vlad has them in his tower", &[Goal::Candelabrum], None),
        leg("THE BOOK", "The Wizard has that one", &[Goal::Book], Some(Art::Hero)),
        leg(
            "THE AMULET",
            "It lies at the bottom",
            &[Goal::Amulet],
            Some(Art::Amulet),
        ),
        Leg {
            name: "OUT OF THERE",
            says: "Up through all of the dungeon",
            ends: Ends::Out,
            steps: &[],
            art: None,
        },
        leg(
            "THE LAST",
            "Five worlds and an altar",
            &[Goal::Ascension],
            Some(Art::Gods),
        ),
    ],
    ..ANY
};
/// And hardly any, with no copies.
const FEW: Ruleset = Ruleset {
    name: "few",
    copies: false,
    legs: &[
        leg("GO DOWN", "All the way to hell", &[Goal::Valley], None),
        leg("WIN", "However that is done", &[Goal::Ascension], None),
    ],
    ..ANY
};
static RULES: [&Ruleset; 5] = [&ANY, &ONE_LIFE, &NO_WISHSCUM, &MANY, &FEW];

const fn leg(name: &'static str, says: &'static str, goals: &'static [Goal], art: Option<Art>) -> Leg {
    let ends = Ends::With(goals);
    Leg {
        name,
        says,
        ends,
        steps: &[],
        art,
    }
}

/// The made-up story on each leg of each ruleset, with what the copies do on that.
fn legs() -> impl Iterator<Item = (&'static Ruleset, Vec<Story>)> {
    RULES
        .into_iter()
        .map(|rules| (rules, (0..rules.legs.len()).map(|leg| on(rules, leg)).collect()))
}

/// The made-up story on a leg.
fn on(rules: &'static Ruleset, leg: usize) -> Story {
    let mut story = story(rules);
    let before = &rules.legs[..leg];
    let goals = before.iter().flat_map(|leg| match leg.ends {
        Ends::With(goals) => goals,
        Ends::Out => &[],
    });
    let reached = goals.map(|goal| format!("{goal:?}").to_lowercase()).collect();
    story.take(NOW, Event::Goals { game: 1, reached });
    if before.iter().any(|leg| matches!(leg.ends, Ends::Out)) {
        story.take(NOW + 0.01, plays(None, stand(-4, 900, (10, 10)), &[]));
    }
    if rules.copies {
        let why = match rules.legs[leg].art {
            Some(Art::Hero) => "fish",
            Some(Art::Relics) => "Vlad",
            Some(Art::Amulet) => "sanctum",
            Some(Art::Climb) => "climb",
            Some(Art::Gods) => "astral",
            None => ["armor", "dig", "fight", "jump"][leg % 4],
        };
        let set = Event::Set {
            set: 2,
            why,
            count: 30,
            line: 0,
        };
        story.take(NOW + 0.01, set);
        let mut copy = plays(Some((2, 0)), stand(9, 9, (12, 10)), &[(11, 10)]);
        if let Event::Played { keys, .. } = &mut copy {
            keys.push_str("#sit");
        }
        story.take(NOW + 0.01, copy);
    }
    story.tick(NOW + 0.02);
    assert_eq!(story.leg(), leg, "{}", rules.name);
    story
}

fn text(canvas: &Canvas) -> String {
    canvas.lines(shades(Colours::None, true))
}

/// It draws by nothing but the story: twice the same, however long that takes.
#[test]
fn it_shows_the_same_of_the_same_story() {
    for theme in ALL {
        let (mut one, mut two, mut frames) = (Painter::new(theme, BEST), Painter::new(theme, BEST), 0);
        film().run(one.stands(), |story| {
            frames += 1;
            assert!(
                one.draw(story, 120, 34) == two.draw(story, 120, 34),
                "{} at {}",
                theme.name,
                story.now
            );
            frames < 60
        });
    }
}

/// A theme may be changed to at any moment. What it shows soon after is what it would show had it been on from the start.
#[test]
fn it_may_come_in_at_any_moment() {
    /// A theme may take so long to move to where the other is.
    const SETTLES: f64 = 2.0;
    const APART: f64 = 0.05;
    for theme in ALL {
        let (mut first, mut late, mut frame) = (Painter::new(theme, BEST), Vec::new(), 0);
        film().run(first.stands(), |story| {
            frame += 1;
            if frame % 6 > 0 {
                return true;
            }
            if frame % 48 == 0 {
                late.push((Painter::new(theme, BEST), story.now));
            }
            let shown = first.draw(story, 120, 34);
            late.retain_mut(|(painter, since)| {
                let own = painter.draw(story, 120, 34);
                let settled = story.now - *since > SETTLES;
                let apart = if settled { shown.apart(&own) } else { 0.0 };
                let (name, now) = (theme.name, story.now);
                assert!(
                    apart <= APART,
                    "{name} from {since:.1} on: {apart:.2} of it is another at {now:.1}"
                );
                !settled
            });
            true
        });
    }
}

/// The next theme takes over from the picture that is shown, which is gone soon after.
#[test]
fn one_theme_gives_way_to_the_next() {
    for (theme, next) in ALL.iter().zip(ALL.iter().cycle().skip(1)) {
        let mut story = on(&ANY, 0);
        let (mut painter, mut own) = (Painter::new(theme, BEST), Painter::new(next, BEST));
        let shown = painter.draw(&story, COLS, ROWS);
        painter.next(shown.clone(), NOW);
        let mut same = |seconds: f64| {
            story.tick(NOW + seconds);
            let [new, own] = [&mut painter, &mut own].map(|painter| painter.draw(&story, COLS, ROWS));
            (new == shown, new == own)
        };
        assert_eq!(
            [0.0, 0.2, 1.0].map(&mut same),
            [(true, false), (false, false), (false, true)],
            "{}",
            next.name
        );
    }
}

/// What a terminal of the common size shows after each change is the picture, in the plainest one too.
#[test]
fn a_terminal_shows_each_picture_whole() {
    for theme in ALL {
        for shades in [BEST, LEAST] {
            let (mut painter, mut vt) = (Painter::new(theme, shades), Vt::new());
            let (mut shown, mut before, mut frame) = (None, None::<Canvas>, 0);
            film().run(painter.stands(), |story| {
                frame += 1;
                // As a terminal sees it that is slower than the pictures.
                if frame % 3 > 0 {
                    return true;
                }
                let mut canvas = painter.draw(story, COLS, ROWS);
                let picture = canvas.clone();
                let changed = canvas.change(shown.as_mut(), before.as_ref(), shades);
                before = Some(picture);
                vt.feed(changed.as_bytes());
                // What is wrong once stays so till it changes.
                if frame % 9 == 0 {
                    // Drawn all at once, on a terminal that shows nothing yet.
                    let mut whole = Vt::new();
                    whole.feed(canvas.draw(None, shades).as_bytes());
                    for (y, (on, all)) in vt.grid().cells.iter().zip(&whole.grid().cells).enumerate() {
                        let [on, all] = [on, all].map(|row| row.iter().map(|c| c.ch).collect::<String>());
                        assert_eq!(on, all, "{}, row {y} at {}", theme.name, story.now);
                    }
                }
                if shades == LEAST {
                    assert!(changed.is_ascii() && !changed.contains("38;"), "{}", theme.name);
                }
                shown = Some(canvas);
                true
            });
        }
    }
}

/// Whoever comes in on any step of a fast win finds words for that step, which stand long enough to be read.
#[test]
fn it_says_what_goes_on() {
    /// What the shortest step of a fast win leaves.
    const STANDS: f64 = 0.4;
    for theme in ALL {
        for (shades, (rules, legs)) in [BEST, LEAST]
            .into_iter()
            .flat_map(|shades| legs().map(move |of| (shades, of)))
        {
            let mut said = BTreeSet::new();
            for (leg, mut story) in legs.into_iter().enumerate() {
                let mut painter = Painter::new(theme, shades);
                let mut stood: Option<BTreeSet<String>> = None;
                for frame in 1..=(STANDS / FRAME.as_secs_f64()) as u32 {
                    story.tick(NOW + f64::from(frame) * FRAME.as_secs_f64());
                    let canvas = painter.draw(&story, COLS, ROWS);
                    // No word of that is in the game's screen, which is empty but for the hero.
                    let words: BTreeSet<String> = text(&canvas)
                        .split(|c: char| !c.is_alphabetic())
                        .filter(|word| word.len() > 2)
                        .map(str::to_owned)
                        .collect();
                    stood = Some(stood.map_or_else(|| words.clone(), |stood| &stood & &words));
                }
                let stood = stood.unwrap_or_default();
                let on = format!("{} on leg {leg} of {}", theme.name, rules.name);
                assert!(stood.len() >= 3, "{on} says {stood:?}");
                // They may be named only to say that there are none.
                let none = !stood.contains("copy") && (!stood.contains("copies") || stood.contains("life"));
                assert!(rules.copies || none, "{on} says {stood:?} where there are no copies");
                assert!(said.insert(stood), "{on} says what it said before");
            }
        }
    }
}

/// A window may be dragged to any size while it is drawn, on any step.
#[test]
fn it_is_drawn_at_every_size() {
    const SIZES: [(usize, usize); 22] = [
        (80, 24),
        (81, 25),
        (80, 90),
        (300, 24),
        (118, 33),
        (119, 26),
        (120, 27),
        (121, 34),
        (132, 24),
        (133, 38),
        (140, 42),
        (169, 39),
        (170, 34),
        (300, 90),
        (0, 0),
        (1, 1),
        (11, 33),
        (10, 40),
        (120, 12),
        (160, 11),
        (79, 24),
        (80, 23),
    ];
    for theme in ALL {
        let mut dragged = Painter::new(theme, BEST);
        for story in legs().flat_map(|(_, legs)| legs) {
            for (w, h) in SIZES {
                for painter in [&mut dragged, &mut Painter::new(theme, LEAST)] {
                    painter.draw(&story, w, h).draw(None, BEST);
                }
            }
        }
    }
}

/// A theme that names the level where the game stands has room for the name of each.
#[test]
fn a_name_fits_where_a_level_is_named() {
    /// Whatever a theme begins with is over.
    const LATER: f64 = 20.0;
    for theme in ALL {
        for (w, h) in [(80, 24), (120, 34), (200, 50)] {
            let named = LEVELS.map(|(branch, number, depth)| {
                let mut story = Story::new(Hero::default());
                story.take(LATER, plays(None, stand(depth, branch << 8 | number, (10, 10)), &[]));
                story.tick(LATER);
                let place = story.place(depth, story.game.level);
                let text = text(&Painter::new(theme, BEST).draw(&story, w, h));
                // What follows it is no more of a word.
                let whole = |name: &str| {
                    let mut after = text
                        .match_indices(name)
                        .map(|(at, _)| text[at + name.len()..].chars().next());
                    after.any(|ch| !ch.is_some_and(char::is_alphanumeric))
                };
                whole(&place.full) || whole(&place.short)
            });
            assert!(
                named == [named[0]; LEVELS.len()],
                "{} at {w}x{h}: {named:?}",
                theme.name
            );
        }
    }
}

/// The win is seen.
#[test]
fn it_ends_on_what_happened() {
    for theme in ALL {
        let stands = Painter::new(theme, BEST).stands();
        assert!((2.0..=12.0).contains(&stands), "{}", theme.name);
    }
}

/// What stays fits the terminal, whatever that can show, and is no picture where there is none. It says how it ended and by which rules,
/// and nothing but what happened.
#[test]
fn what_stays_is_what_happened() {
    let played = film().run(0.0, |_| true);
    let ended = |rules: &'static Ruleset, end: fn() -> Event, fell: &str| {
        let won = matches!(end(), Event::Won);
        let mut story = on(rules, if won { rules.legs.len() - 1 } else { 1 });
        story.hero.is = "neutral female gnomish Archeologist".to_owned();
        if !fell.is_empty() {
            story.take(TOOK, Event::Fell(fell.to_owned()));
        }
        // It is told of twice.
        (0..2).for_each(|_| story.take(TOOK, end()));
        story.tick(TOOK + 5.0);
        story
    };
    let over = || Event::Over("its time was up, and another try may well win".to_owned());
    let made_up = RULES.iter().chain(&ruleset::ALL).flat_map(|rules| {
        [
            (ended(rules, || Event::Won, ""), "ew players ever"),
            (ended(rules, over, ""), "9 levels down"),
            (ended(rules, over, "killed by a soldier ant"), "killed by a soldier ant"),
        ]
    });
    const NO_COLOUR: Shades = shades(Colours::None, true);
    for (story, says) in made_up.chain([(played, "ew players ever")]) {
        let (facts, named) = (facts(&story), format!("Rules: {}", story.hero.rules.name));
        for (shades, terminal) in [
            (BEST, Some((80, 24))),
            (BEST, Some((200, 50))),
            (NO_COLOUR, Some((80, 24))),
            (LEAST, Some((80, 24))),
            (BEST, Some((80, 18))),
            (BEST, Some((60, 20))),
            (NO_COLOUR, None),
        ] {
            let page = card::page(&story, shades, terminal);
            let (w, h) = terminal.unwrap_or((COLS, 8));
            // Three rows are for the lines that follow it and the shell.
            assert!(page.w <= w && page.h + 3 <= h, "{}x{} in {w}x{h}", page.w, page.h);
            // A line may be broken, with a part of a picture before what is left of it.
            let shown = page.lines(self::shades(Colours::None, shades.unicode));
            let said: String = shown.chars().filter(|c| c.is_ascii()).collect();
            let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
            for words in [says, "NetHack", &named] {
                assert!(said.contains(words), "it says no {words}:\n{shown}");
            }
            // On the poster the time is made of blocks, as it is in large letters.
            assert!(terminal.is_some() || said.contains(&format!("{TOOK:.1}")), "{shown}");
            // Those in a ruleset's name are none of the game's.
            for number in numbers(&said.replace(&named, "")) {
                assert!(facts.contains(&number), "it says {number}, which is no fact:\n{shown}");
            }
        }
    }
}

/// An end is told of twice, as it comes and with the time that all of it took. Nothing on the screen starts anew by the second.
#[test]
fn it_ends_only_once() {
    let ends = [|| Event::Won, || Event::Over("the time was up".to_owned())];
    for (theme, end) in ALL.iter().flat_map(|theme| ends.map(|end| (theme, end))) {
        for (w, h) in [(80, 24), (100, 40), (142, 42), (200, 50)] {
            let (mut story, mut painter) = (on(&ANY, ANY.legs.len() - 1), Painter::new(theme, BEST));
            let later = TOOK + 0.4;
            let [once, twice] = [TOOK, later].map(|at| {
                story.take(at, end());
                story.tick(later);
                painter.draw(&story, w, h).lines(BEST)
            });
            assert!(once == twice, "{} at {w}x{h}", theme.name);
        }
    }
}

/// A run that was not won ends on a page of its own, whatever the theme and the ruleset: how the hero died, or why else it was over, and
/// how far it came. No number on it is made up.
#[test]
fn it_says_how_it_was_lost() {
    let all = ALL.iter().flat_map(|theme| RULES.map(|rules| (theme, rules)));
    for ((theme, rules), died) in all.flat_map(|of| [true, false].map(|died| (of, died))) {
        let mut story = on(rules, 1);
        story.hero.is = "neutral female human Valkyrie".to_owned();
        if died {
            story.take(TOOK, Event::Fell("killed by a soldier ant".to_owned()));
        }
        story.take(TOOK, Event::Over("the time was up".to_owned()));
        // Nothing that is told after that is of it.
        story.take(TOOK + 0.1, plays(None, stand(30, 30, (1, 1)), &[]));
        story.tick(TOOK + 5.0);
        let facts = facts(&story);
        for (w, h) in [(80, 24), (100, 30), (142, 42), (200, 50)] {
            for shades in [BEST, LEAST] {
                let shown = Painter::new(theme, shades).draw(&story, w, h);
                let said = shown.lines(self::shades(Colours::None, shades.unicode));
                let how = if died {
                    "killed by a soldier ant"
                } else {
                    "the time was up"
                };
                let steps = format!("1 of {}", rules.legs.len());
                for words in ["Valkyrie", how, "Dungeon 9", &steps, "6.0"] {
                    assert!(
                        said.contains(words),
                        "{} at {w}x{h} says no {words}:\n{said}",
                        theme.name
                    );
                }
                // The portrait is made of characters, digits among them. What is said stands beside it.
                let column = |line: &str| Some(line[..line.find("got down to")?].chars().count());
                let from = said.lines().find_map(column).unwrap();
                let words = said
                    .lines()
                    .map(|line| line.chars().skip(from).collect::<String>() + "\n");
                for number in numbers(&words.collect::<String>()) {
                    assert!(facts.contains(&number), "{} says {number}:\n{said}", theme.name);
                }
            }
        }
    }
}

/// The numbers in a text, as they are written.
fn numbers(text: &str) -> BTreeSet<String> {
    let number = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let all = text
        .split(|c| !number(c))
        .map(|n| n.trim_matches(['.', ',']).replace(',', ""));
    all.filter(|n| !n.is_empty()).collect()
}

/// Every number that is true of a win, and those of the game that never change.
fn facts(story: &Story) -> BTreeSet<String> {
    let mut facts: BTreeSet<String> = (0..=7)
        .chain([10, 20, 30, 40, 50])
        .map(|n: usize| n.to_string())
        .collect();
    let mut fact = |n: usize| facts.insert(n.to_string());
    for n in [
        story.made,
        story.died,
        story.kept,
        story.turns as usize,
        story.game.turn as usize,
        story.wishes.len(),
    ] {
        fact(n);
    }
    for (_, n) in &story.causes {
        fact(*n);
        fact(story.died.saturating_sub(*n));
    }
    for (_, depth) in &story.trail {
        fact(depth.unsigned_abs().into());
    }
    if let Some((hp, most, ..)) = story.lowest {
        fact(hp as usize);
        fact(most as usize);
    }
    for set in &story.sets {
        fact(set.copies.len());
        fact(set.count(Fate::Died));
    }
    // A leg may be told by its number.
    for leg in 1..=story.legs().len() {
        fact(leg);
    }
    // Those of the first step alone.
    let geared = story.when("gear").unwrap_or_default();
    fact(story.wishes.iter().filter(|(_, at)| *at <= geared).count());
    let mut times: Vec<f64> = story
        .reached
        .iter()
        .map(|(_, at)| *at)
        .chain(story.won)
        .chain([0.0])
        .collect();
    times.extend(story.trail.iter().map(|(at, _)| *at));
    times.extend(story.over());
    facts.insert(story.legs().len().to_string());
    for (a, b) in times.iter().flat_map(|a| times.iter().map(move |b| (a, b))) {
        facts.insert(format!("{:.1}", (a - b).abs()));
    }
    for (thing, _) in &story.worn {
        facts.extend(numbers(&thing.name));
    }
    facts
}

/// Drawing takes less of a core than there is, even as it is compiled here.
#[test]
fn it_draws_faster_than_pictures_change() {
    for theme in ALL {
        let (mut painter, mut took, mut frames, mut frame) = (Painter::new(theme, BEST), Duration::ZERO, 0, 0);
        film().run(painter.stands(), |story| {
            frame += 1;
            if frame % 5 == 0 {
                let began = Instant::now();
                painter.draw(story, 142, 42);
                (took, frames) = (took + began.elapsed(), frames + 1);
            }
            true
        });
        assert!(
            took / frames < FRAME,
            "{} takes {:?} a picture",
            theme.name,
            took / frames
        );
    }
}
