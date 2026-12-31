//! What each ruleset lets a hero do, played on a small game of its own: one room a level, with stairs, and jackals now and then.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::StreamExt;
use futures::executor::block_on;
use futures::future::{BoxFuture, FutureExt, ready};
use nethack::conduct::{Conduct, Conducts};
use nethack::data::role::Role;
use nethack::data::{Class, Kind, Species};
use nethack::geom::{Branch, COLS, Place, Square};
use nethack::guard::{Refusal, fishes, refuse};
use nethack::image::Character;
use nethack::kit::Goal;
use nethack::legs::climb;
use nethack::machine::{Clock, Lost, Machine, Reply, Step};
use nethack::no_wishscum::ready::Part;
use nethack::no_wishscum::{brawl, live, loot, quest};
use nethack::play::{Game, Halt};
use nethack::proto::reply::{Monster, Mood, Status};
use nethack::proto::{Request, Row};
use nethack::race::Race;
use nethack::rules::{self, Image, Next, Rules, Seat};
use nethack::ruleset::{ANY, NO_WISHSCUM, ONE_LIFE, Ruleset};
use nethack::scout::Trail;
use nethack::state::{Bless, Deed, Form, Item, State, Worn};
use nethack::text::Load;
use serde_json::{Value, json};

const FLOOR: u8 = 19;
const DOWN: u8 = 26;
const THRONE: u8 = 35;
const SINK: u8 = 36;
const FOUNTAIN: u8 = 37;
const POTION: char = 's';

/// Time that only a sleep moves.
#[derive(Default)]
struct Time(Arc<AtomicU64>);

impl Clock for Time {
    fn now(&self) -> Duration {
        Duration::from_millis(self.0.load(Relaxed))
    }

    fn sleep(&self, d: Duration) -> BoxFuture<'static, ()> {
        let time = self.0.clone();
        async move {
            time.fetch_add(d.as_millis() as u64, Relaxed);
        }
        .boxed()
    }
}

#[derive(Clone)]
struct World {
    turn: i64,
    hp: i32,
    level: u8,
    at: Square,
    /// What the room has on its square of note, how far it was seen, and where a jackal stands.
    note: u8,
    seen: u8,
    foe: Option<Square>,
    kills: usize,
    asked: Vec<String>,
    /// What keeps the hero from most keys there. The jackal then neither dies nor bites.
    bars: Option<Bars>,
}

/// Where the game refuses what gives a life dice of its own elsewhere.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Bars {
    /// In a wall of water, with floor on one side of it. Steps go there or astray.
    Water,
    /// Overloaded.
    Load,
    /// On stairs, with a trap that it knows on each square beside them.
    Traps,
}

impl Bars {
    /// What the game takes of a request.
    fn takes(self, request: &str) -> String {
        let r: Value = serde_json::from_str(request).expect("a request");
        if r["cmd"] == "fight" {
            return if self == Bars::Load {
                String::new()
            } else {
                format!("F{}", r["direction"])
            };
        }
        let more = r["repeat"]["keys"].as_str().unwrap_or_default();
        let more = more.repeat(r["repeat"]["times"].as_u64().unwrap_or_default() as usize);
        let all = more + r["keys"].as_str().unwrap_or_default();
        let (mut left, mut took) = (all.as_str(), String::new());
        while let Some(key) = left.chars().next() {
            let strikes = left.starts_with('F') || left.starts_with(r"\x04");
            let n = match () {
                () if left.starts_with("E-") => left.find(r"\e").map_or(left.len(), |n| n + 2),
                () if left.starts_with(r"\e") || left.starts_with("ms") => 2,
                () if strikes => left
                    .find(|c: char| "hjklyubn".contains(c))
                    .map_or(left.len(), |n| n + 1),
                () => key.len_utf8(),
            };
            let refused = left.starts_with("E-")
                || left.starts_with(r"\e")
                || "hjklyubn".contains(key) && self != Bars::Water
                || strikes && self == Bars::Load;
            took += if refused { "" } else { &left[..n] };
            left = &left[n..];
        }
        took
    }
}

const NOTE: Square = Square::new(25, 8);
const HP: i32 = 16;

impl World {
    fn new(note: u8, at: Square) -> World {
        World {
            turn: 1,
            hp: HP,
            level: 1,
            at,
            note,
            seen: 15,
            foe: None,
            kills: 0,
            asked: Vec::new(),
            bars: None,
        }
    }

    fn passes(&mut self, turns: i64) {
        self.turn += turns;
        self.hp = (self.hp + turns as i32 / 10).min(HP);
        match self.foe {
            Some(_) if self.bars.is_some() => {}
            Some(_) => self.hp -= (self.turn % 3) as i32,
            None if self.turn % 7 == 0 => self.foe = self.at.around().map(|(_, s)| s).find(|s| s.x > 10 && s.y > 5),
            None => {}
        }
    }

    /// What the map shows there.
    fn lies(&self, s: Square) -> u8 {
        const STAIRS: u8 = 25;
        const WALL_OF_WATER: u8 = 48;
        const TRAP: u8 = 49;
        match self.bars {
            Some(Bars::Water) if s.dist(self.at) <= 1 && s.x <= self.at.x => WALL_OF_WATER,
            Some(Bars::Traps) if s == self.at => STAIRS,
            Some(Bars::Traps) if s.dist(self.at) == 1 => TRAP,
            _ if s == NOTE => self.note,
            _ => FLOOR,
        }
    }

    fn play(&mut self, request: &str) -> Reply {
        self.asked.push(request.to_owned());
        let r: Value = serde_json::from_str(request).expect("a request");
        match r["cmd"].as_str().expect("a command") {
            "explore" if self.foe.is_none() && self.seen < 30 => {
                self.seen += 5;
                self.at.x += 1;
                self.passes(5);
            }
            "fight" if self.bars.is_some() => self.passes(1),
            "fight" => {
                self.foe = None;
                self.kills += 1;
                self.passes(2);
            }
            "steps" if self.foe.is_none() => {
                for key in r["keys"].as_str().expect("keys").chars() {
                    let dir = nethack::geom::Dir::of_key(key).expect("a direction");
                    self.at = self.at.step(dir, 1).expect("a square");
                }
                self.passes(1);
            }
            "rest" => self.passes(20),
            "send" if r["keys"].as_str().is_some_and(|k| k.contains('>')) && self.at == NOTE => {
                self.level += 1;
                (self.seen, self.at, self.foe) = (15, Square::new(12, 8), None);
                self.passes(1);
            }
            "send" => self.passes(1),
            _ => {}
        }
        let land: Vec<_> = (6..12u8)
            .flat_map(|y| (11..self.seen.max(13)).map(move |x| Square::new(x, y)))
            .map(|s| json!([s.cell(), self.lies(s)]))
            .collect();
        let ways: Vec<_> = (self.note == DOWN)
            .then(|| json!({"i": NOTE.cell(), "up": 0}))
            .into_iter()
            .collect();
        let jackal = Species::named("jackal").expect("a kind").0;
        let smoky = Kind::all().find(|k| k.info().look == "smoky").expect("a look").0;
        let mon: Vec<_> = self
            .foe
            .iter()
            .map(|s| json!({"i": s.cell(), "mnum": jackal}))
            .collect();
        let row = json!({"t": self.turn, "whole": 1, "land": land, "mon": mon, "ways": ways,
            "hero": {"x": self.at.x, "y": self.at.y, "dn": 0, "dl": self.level, "dep": self.level, "hp": self.hp, "hpmax": HP,
                "ac": 4, "xl": 3, "hs": 1, "cap": 0, "cond": 0},
            "inv": [{"n": 1, "let": POTION, "name": "a potion", "cls": "!", "look": smoky}]});
        let near: Vec<_> = self
            .foe
            .iter()
            .map(|s| json!({"name": "jackal", "glyph": "d", "x": s.x - 1, "y": s.y + 1}))
            .collect();
        let facts = json!({"turn": self.turn, "hp": self.hp, "hpmax": HP, "xl": 3, "ac": 4, "pos": [self.at.x - 1, self.at.y + 1],
            "monsters": near});
        let code = if self.hp > 0 { 0 } else { 3 };
        let text = format!("T{} on {}", self.turn, self.at.cell() % COLS);
        Reply {
            code,
            stdout: json!({"code": code, "text": text, "facts": facts})
                .to_string()
                .into_bytes(),
            rows: format!(r#"{{"k":"view",{}"#, &row.to_string()[1..]).into_bytes(),
            stderr: Vec::new(),
        }
    }
}

/// A game in this world. `copies` holds what all copies were asked, `None` where none may be made.
struct Fake {
    world: Mutex<World>,
    copies: Option<Arc<Mutex<Vec<String>>>>,
    copy: bool,
}

impl Machine for Fake {
    fn run(&self, steps: Vec<Step>) -> BoxFuture<'_, Result<Vec<Reply>, Lost>> {
        let mut world = self.world.lock().expect("the world");
        if let Some(copies) = self.copies.as_ref().filter(|_| self.copy) {
            let mut copies = copies.lock().expect("the list");
            copies.extend(steps.iter().map(|s| s.request.clone()));
        }
        ready(Ok(steps.iter().map(|s| world.play(&s.request)).collect())).boxed()
    }

    fn fork(&self, n: usize, why: &'static str) -> Vec<BoxFuture<'static, Result<Arc<dyn Machine>, Lost>>> {
        assert!(n == 0 || self.copies.is_some(), "{n} copies for {why}");
        let copy = || -> Arc<dyn Machine> {
            Arc::new(Fake {
                world: Mutex::new(self.world.lock().expect("the world").clone()),
                copies: self.copies.clone(),
                copy: true,
            })
        };
        (0..n).map(|_| ready(Ok(copy())).boxed()).collect()
    }

    fn room(&self, _: &'static str) -> usize {
        if self.copies.is_some() { 8 } else { 0 }
    }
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

/// A game played on from a save begins with what was known of it, and is kept before anything is played: a line that fails at once goes
/// back to that moment, on other dice.
#[test]
fn a_saved_game_goes_on_from_what_was_known() {
    let machine = Arc::new(Fake {
        world: Mutex::new(World::new(DOWN, Square::new(12, 8))),
        copies: Some(Arc::default()),
        copy: false,
    });
    let mut known = State::default();
    known.hero.turn = 1;
    known.reached.insert(Goal::Bell);
    known.saved_life = 1;
    let mut race = race(&ANY);
    race.from = Some(known);
    let game = rules::Game {
        machine: machine.clone(),
        clock: Arc::new(Time::default()),
        state: State::default(),
        seat: Seat(1),
        seated: true,
        call: 0,
    };
    let turn = block_on(race.play(game, race.lead()));
    assert!(turn.state.reached.contains(&Goal::Bell) && turn.state.saved_life == 1);
    assert!(turn.keep.is_some_and(|offer| offer.start));
    assert_eq!(machine.world.lock().expect("the world").turn, 1);
}

/// NetHack asks before a step onto a trap that is seen, but not after `m`. Heroes who breathe no water stood beside the portal out of its
/// plane, answered no, and were killed there. A step into the water itself stays one that NetHack may refuse.
#[test]
fn a_hero_steps_into_the_portal_beside_her() {
    for (sign, begins) in [('^', "ml"), (' ', "lm.")] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut state = State {
            ruleset: &ANY,
            ..State::default()
        };
        state.hero.at = Square::new(12, 8);
        // Rulers from column 10 on, and the row they stand in.
        state.view.text = format!("   10\n   01234\n 9  @{sign}\n");
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), state);
        block_on(nethack::push::swim(&mut g, Square::new(13, 8), 0)).expect("a step");
        let world = machine.world.lock().expect("the world");
        let last: Value = serde_json::from_str(world.asked.last().expect("a request")).expect("a request");
        let keys = last["keys"].as_str().expect("keys");
        assert!(keys.starts_with(begins), "{keys} toward {sign:?}");
    }
}

/// NetHack asks before a step onto a trap that it knows, and a look about ends there. With that question open the hero takes no other body.
#[test]
fn a_look_about_leaves_no_question_open() {
    let machine = Arc::new(Fake {
        world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
        copies: None,
        copy: false,
    });
    let mut state = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    state.view.prompt = Some("Really step onto that dart trap?".to_owned());
    let mut g = Game::new(machine.clone(), Arc::new(Time::default()), state);
    let found = block_on(nethack::no_wishscum::trek::explore(&mut g, |_| false)).expect("a look");
    assert!(!found && g.state.view.prompt.is_none());
    let world = machine.world.lock().expect("the world");
    let asked: Vec<Value> = world
        .asked
        .iter()
        .map(|r| serde_json::from_str(r).expect("a request"))
        .collect();
    assert!(matches!(&asked[..], [one] if one["keys"] == r"\e"), "{asked:?}");
}

/// With one life she fights, rests and goes down, for hundreds of turns, and asks for no copy.
#[test]
fn one_life_is_played_without_a_copy() {
    let machine = Arc::new(Fake {
        world: Mutex::new(World::new(DOWN, Square::new(12, 8))),
        copies: None,
        copy: false,
    });
    let race = race(&ONE_LIFE);
    assert!(!race.copies());
    let clock = Arc::new(Time::default());
    let (mut state, mut ask) = (State::default(), race.lead());
    for call in 0..150 {
        let game = rules::Game {
            machine: machine.clone(),
            clock: clock.clone(),
            state,
            seat: Seat(1),
            seated: true,
            call,
        };
        let turn = block_on(race.play(game, ask));
        assert_eq!(turn.end, None, "{}", turn.text);
        let Some(Next::Play(next) | Next::Stuck(next, _)) = turn.next else {
            panic!("nothing to play after {}", turn.text);
        };
        (state, ask) = (turn.state, next);
    }
    let world = machine.world.lock().expect("the world");
    let rests = world.asked.iter().filter(|r| r.contains(r#""rest""#)).count();
    assert!(
        world.turn > 300 && world.level > 3,
        "level {} on turn {}",
        world.level,
        world.turn
    );
    assert!(world.kills > 10 && rests > 0, "{} kills, {rests} rests", world.kills);
}

/// A Rogue in a wall of water lived one life 38 times, a Valkyrie as a tengu under too much load one six times, and each third life of a Knight on the
/// new stairs after the ritual was the same. Whatever the game refuses there, the same copy of two lives does not do the same.
#[test]
fn no_two_lives_from_one_save_are_the_same() {
    for (bars, form) in [
        (Bars::Water, Form::Lich),
        (Bars::Load, Form::Tengu),
        (Bars::Traps, Form::Vampire),
    ] {
        for index in [0, 5, 21] {
            let plays = |life: u16| {
                let foe = (bars == Bars::Traps).then(|| Square::new(13, 8));
                let machine = Arc::new(Fake {
                    world: Mutex::new(World {
                        foe,
                        bars: Some(bars),
                        ..World::new(FLOOR, Square::new(12, 8))
                    }),
                    copies: None,
                    copy: false,
                });
                let state = State {
                    ruleset: &NO_WISHSCUM,
                    ..State::default()
                };
                let mut g = Game::new(machine.clone(), Arc::new(Time::default()), state);
                block_on(g.play(Request::Look)).expect("a look");
                (g.state.hero.form, g.state.course.dice, g.copy) = (Some(form), life, true);
                g.state.hero.load = if bars == Bars::Load {
                    Load::Overloaded
                } else {
                    Load::Free
                };
                let _ = match foe {
                    Some(_) => block_on(brawl::bout(&mut g, index, 8)),
                    None => block_on(live::shifted(&mut g, index)),
                };
                let world = machine.world.lock().expect("the world");
                let took = world.asked[1..].iter().map(|r| bars.takes(r));
                took.collect::<String>()
            };
            let lives: Vec<String> = (1..=9).map(plays).collect();
            for (n, life) in lives.iter().enumerate() {
                assert!(!lives[..n].contains(life), "{bars:?}, copy {index}: {lives:#?}");
            }
        }
    }
}

/// Copies, but none to fish in.
const HONEST: Ruleset = Ruleset {
    name: "honest",
    wish_fishing: false,
    ..ANY
};

/// Under a ruleset without wish fishing no copy sends a gamble, and what one comes to on a new level is neither told nor chosen.
/// The hero herself may do it all, and so may the copies of any%.
#[test]
fn no_copy_fishes_where_it_may_not() {
    let sip = Request::keys("qy");
    let wish = Request::keys(r"3 blessed scrolls of genocide\r");
    let first = |n: u16| Request::after(n, format!("q{POTION}"));
    let tries = [
        (FOUNTAIN, sip, false),
        (THRONE, Request::keys(r"#sit\r"), false),
        (FLOOR, first(0), false),
        (FLOOR, first(3), false),
        (FLOOR, wish, true),
        (DOWN, Request::keys(">"), false),
        (FOUNTAIN, Request::keys("s"), false),
        (THRONE, Request::keys(r"\e"), true),
    ];
    for (n, (note, request, asked)) in tries.into_iter().enumerate() {
        for ruleset in [&ANY, &HONEST] {
            let copies = Arc::new(Mutex::new(Vec::new()));
            let machine = Arc::new(Fake {
                world: Mutex::new(World {
                    seen: 30,
                    ..World::new(note, NOTE)
                }),
                copies: Some(copies.clone()),
                copy: false,
            });
            let state = State {
                ruleset,
                ..State::default()
            };
            let mut g = Game::new(machine, Arc::new(Time::default()), state);
            block_on(g.play(Request::Look)).expect("a look");
            g.state.view.prompt = asked.then(|| "For what do you wish, assistant?".to_owned());
            // An Escape uses the wish up as well.
            let fishes = n != 6 && !ruleset.wish_fishing;
            let typed = request.clone();
            let mut set = g.copies(3, "a test", move |_, c| {
                let typed = typed.clone();
                Box::pin(async move {
                    let came = c.play(typed).await;
                    // One that is on a level its state knows nothing of plays no more: what it saw there it took for the level above.
                    if note == DOWN && came.is_err() {
                        assert!(c.keys("s").await.is_err());
                    }
                    came
                })
            });
            while let Some(t) = block_on(set.next()) {
                let came = if fishes {
                    Err(Halt::Refused(Refusal::Fishes))
                } else {
                    Ok(())
                };
                assert_eq!(t.out, came, "{request:?} by {}", ruleset.name);
                assert_eq!(t.log.is_empty(), fishes);
                assert_eq!(t.state.hero.place.level, if note == DOWN && !fishes { 2 } else { 1 });
            }
            drop(set);
            g.hear();
            assert_eq!(g.state.dungeon.levels().count(), 1);
            let sent = copies.lock().expect("the list").len();
            assert_eq!(sent, if fishes && note != DOWN { 0 } else { 3 }, "{request:?}");
            assert_eq!(block_on(g.play(request.clone())), Ok(()));
        }
    }
}

/// From the ritual on copies of a no-wishscum hero may be the first on a level of Gehennom and on the Planes, and nowhere else.
#[test]
fn copies_lead_the_way_from_the_ritual_on() {
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    s.hero.place = Place::new(Branch::Gehennom, 20);
    let down = Request::keys(">").json();
    let to = [(Branch::Gehennom, 21), (Branch::Planes, 1), (Branch::Doom, 12)].map(|(b, l)| Place::new(b, l));
    assert_eq!(to.map(|to| fishes(&s, &down, to)), [true; 3]);
    s.hero.deeds.insert(Deed::Invoked);
    assert_eq!(to.map(|to| fishes(&s, &down, to)), [false, false, true]);
    s.view.prompt = Some("For what do you wish, assistant?".to_owned());
    assert_eq!(to.map(|to| fishes(&s, &down, to)), [true; 3]);
}

/// A no-wishscum hero asks no fountain for a wish, and no throne but Vlad's.
#[test]
fn the_hero_herself_begs_of_no_other_throne() {
    for (note, keys) in [(THRONE, r"#sit\r"), (FOUNTAIN, "qy")] {
        for ruleset in [&ANY, &NO_WISHSCUM] {
            let machine = Arc::new(Fake {
                world: Mutex::new(World {
                    seen: 30,
                    ..World::new(note, NOTE)
                }),
                copies: None,
                copy: false,
            });
            let state = State {
                ruleset,
                ..State::default()
            };
            let mut g = Game::new(machine, Arc::new(Time::default()), state);
            block_on(g.play(Request::Look)).expect("a look");
            let begs = ruleset.name == NO_WISHSCUM.name;
            let came = if begs {
                Err(Halt::Refused(Refusal::Begs))
            } else {
                Ok(())
            };
            assert_eq!(
                block_on(g.play(Request::keys(keys))),
                came,
                "{keys} by {}",
                ruleset.name
            );
        }
    }
}

/// A sink whose pipes broke is a fountain, which a no-wishscum hero asks for nothing and no copy drinks from, also where the map does not say so
/// yet: a hero drank on from forty of them.
#[test]
fn a_broken_sink_is_a_fountain() {
    let machine = Arc::new(Fake {
        world: Mutex::new(World {
            seen: 30,
            ..World::new(SINK, NOTE)
        }),
        copies: None,
        copy: false,
    });
    let state = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let mut g = Game::new(machine, Arc::new(Time::default()), state);
    block_on(g.play(Request::Look)).expect("a look");
    let (place, at) = (g.state.hero.place, g.state.hero.at);
    let yes = Request::keys("y");
    g.state.view.prompt = Some("Drink from the fountain?".to_owned());
    assert!(fishes(&g.state, &yes.json(), place));
    assert_eq!(block_on(g.play(yes)), Err(Halt::Refused(Refusal::Begs)));
    g.state.view.prompt = None;
    let sip = Request::keys("qy");
    assert_ne!(refuse(&g.state, &sip), Some(Refusal::Begs));
    Arc::make_mut(&mut g.state.dungeon).broken_sink(place, at);
    assert!(fishes(&g.state, &sip.json(), place));
    assert_eq!(block_on(g.play(sip)), Err(Halt::Refused(Refusal::Begs)));
}

/// No copy zaps the wand that grants while it has a charge, or writes with it. Its last wish pays out once, so copies may zap for that one, and
/// for nothing else: a fountain, a throne and a smoky potion could be tried again and again.
#[test]
fn no_copy_tries_the_wand_that_grants() {
    let machine = Arc::new(Fake {
        world: Mutex::new(World::new(FLOOR, NOTE)),
        copies: None,
        copy: false,
    });
    let state = State {
        ruleset: &HONEST,
        ..State::default()
    };
    let mut g = Game::new(machine, Arc::new(Time::default()), state);
    block_on(g.play(Request::Look)).expect("a look");
    let place = g.state.hero.place;
    let tries = [format!("z{POTION}"), format!("ssz{POTION}"), format!("E{POTION}")].map(|k| Request::keys(k).json());
    assert!(tries.iter().all(|r| !fishes(&g.state, r, place)));
    g.state.found.bridge.wand = g.state.pack.items.first().map(|i| i.id);
    assert!(tries.iter().all(|r| fishes(&g.state, r, place)));
    g.state.found.bridge.dry = true;
    let [zap, waits, writes] = &tries;
    assert!(!fishes(&g.state, zap, place) && !fishes(&g.state, waits, place));
    let breaks = Request::keys(format!("a{POTION}")).json();
    assert!(fishes(&g.state, writes, place) && fishes(&g.state, &breaks, place));
    // The wish itself is still the game's to answer.
    g.state.view.prompt = Some("For what do you wish, assistant?".to_owned());
    assert!(fishes(&g.state, zap, place));
    g.state.view.prompt = None;
    let dust = Request::keys("E-").json();
    assert!(!fishes(&g.state, &dust, place));
}

/// A wand of wishing fell from a dying monster in one copy of a stretch, that copy was played on for what it held, and a Monk had two wishes of
/// it. No copy is chosen for such a wand now, and nobody zaps it. Only the one out of the Castle's chest grants.
#[test]
fn no_wish_comes_of_a_wand_that_is_not_the_castle_s() {
    let wand = |id, letter, kind| Item {
        id,
        letter: Some(letter),
        kind,
        look: String::new(),
        count: 1,
        bless: Bless::Uncursed,
        spe: 1,
        eroded: 0,
        greased: false,
        lit: false,
        artifact: None,
        of: None,
        worn: Default::default(),
        name: "a wand of wishing".to_owned(),
        contents: Vec::new(),
    };
    let zap = |l: char| Request::keys(format!("z{l}"));
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let place = s.hero.place;
    let (gear, ready) = (s.gear(), s.ready_for(Part::Castle).share);
    s.pack.items.push(wand(7, 'q', Kind::WAN_WISHING));
    assert_eq!((s.gear(), s.ready_for(Part::Castle).share), (gear, ready));
    assert!(s.granter().is_none() && !s.grants());
    assert_eq!(refuse(&s, &zap('q')), Some(Refusal::StrayWand));
    assert!(fishes(&s, &zap('q').json(), place) && fishes(&s, &Request::keys("Eq").json(), place));
    // The other one is spent, so that copies may wrest its last wish, and still not zap this one.
    s.pack.items.push(wand(8, 'r', Kind::WAN_WISHING));
    (s.found.bridge.wand, s.found.bridge.dry) = (Some(8), true);
    assert!(s.granter().is_some_and(|w| w.id == 8) && refuse(&s, &zap('r')).is_none());
    // Nor did the one that it took there grant any, once a zap told what it is.
    assert!(!s.mistakes());
    let mut other = s.clone();
    if let Some(w) = other.pack.items.iter_mut().find(|i| i.id == 8) {
        w.kind = Kind::WAN_SECRET_DOOR_DETECTION;
    }
    assert!(other.mistakes());
    assert!(fishes(&s, &zap('q').json(), place) && !fishes(&s, &zap('r').json(), place));
}

/// A ring of polymorph gives bodies for no charge to whoever wears the one that chooses beside it. Copies wear it for the hero, who has it off again. An
/// elemental has no hands for that: on the Planes it stays on, and whatever the hero does as it changes her, she names the body for the plane she is
/// on. One that is cursed, or that chooses nothing, is no such ring.
#[test]
fn a_ring_of_polymorph_gives_the_body_that_each_plane_asks_for() {
    let item = |id, letter, kind, bless, worn| Item {
        id,
        letter: Some(letter),
        kind,
        look: String::new(),
        count: 1,
        bless,
        spe: 0,
        eroded: 0,
        greased: false,
        lit: false,
        artifact: None,
        of: None,
        worn,
        name: kind.to_string(),
        contents: Vec::new(),
    };
    let hero = |amulet: bool, bless, control: bool, worn| {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max) = (16, 16);
        s.pack.items.push(item(1, 'a', Kind::RIN_POLYMORPH, bless, worn));
        if control {
            let other = item(2, 'b', Kind::RIN_POLYMORPH_CONTROL, Bless::Blessed, Worn::RIGHT_RING);
            s.pack.items.push(other);
        }
        if amulet {
            let it = item(3, 'c', Kind::AMULET_OF_YENDOR, Bless::Uncursed, Worn::default());
            s.pack.items.push(it);
        }
        s
    };
    for (bless, control, morphs) in [
        (Bless::Uncursed, true, true),
        (Bless::Cursed, true, false),
        (Bless::Uncursed, false, false),
    ] {
        assert_eq!(hero(false, bless, control, Worn::default()).morphs(), morphs);
    }
    let plane = |level| Place::new(Branch::Planes, level);
    let first = Place::new(Branch::Doom, 1);
    let deep = Place::new(Branch::Gehennom, 9);
    for (place, depth, amulet, form, worn, body) in [
        (first, 1, true, None, Worn::LEFT_RING, Some("xorn")),
        (plane(1), -1, true, Some(Form::Lich), Worn::LEFT_RING, Some("xorn")),
        (
            plane(2),
            -2,
            true,
            Some(Form::Xorn),
            Worn::LEFT_RING,
            Some("air elemental"),
        ),
        (
            plane(4),
            -4,
            true,
            Some(Form::Air),
            Worn::LEFT_RING,
            Some("air elemental"),
        ),
        (plane(5), -5, true, Some(Form::Air), Worn::LEFT_RING, Some("arch-lich")),
        // Elsewhere it is a whole one of the kind that she chose for where she is.
        (deep, 40, true, Some(Form::Titan), Worn::LEFT_RING, Some("titan")),
        (deep, 40, false, None, Worn::LEFT_RING, Some("arch-lich")),
        // The one that chooses asks the same where somebody else changes her: a genetic engineer's touch, or a trap.
        (plane(2), -2, true, None, Worn::default(), Some("air elemental")),
        (deep, 40, true, Some(Form::Lich), Worn::default(), Some("arch-lich")),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = hero(amulet, Bless::Uncursed, true, worn);
        (s.hero.place, s.hero.form) = (place, form);
        let mut dungeon = serde_json::to_value(&*s.dungeon).expect("the dungeon");
        dungeon["first"] = json!([[place.branch, depth - i16::from(place.level) + 1]]);
        s.dungeon = Arc::new(serde_json::from_value(dungeon).expect("the dungeon"));
        s.view.prompt = Some("Become what kind of monster? [type the name]".to_owned());
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(g.keys("s"));
        let world = machine.world.lock().expect("the world");
        let first: Value = serde_json::from_str(world.asked.first().expect("a request")).expect("a request");
        let named = body.map(|b| format!(r"{b}\r"));
        assert_eq!(
            first["keys"].as_str().filter(|k| *k != "s"),
            named.as_deref(),
            "{place:?} {first}"
        );
    }
    // Whoever zapped says into what.
    let machine = Arc::new(Fake {
        world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
        copies: None,
        copy: false,
    });
    let mut s = hero(true, Bless::Uncursed, true, Worn::default());
    s.view.prompt = Some("Become what kind of monster? [type the name]".to_owned());
    let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
    let _ = block_on(g.answer("Become what kind of monster", r"purple worm\r"));
    let world = machine.world.lock().expect("the world");
    let first: Value = serde_json::from_str(world.asked.first().expect("a request")).expect("a request");
    assert_eq!(first["keys"], r"purple worm\r");
    drop(world);
    // Keys for anything else stop before the question, and do so while either ring is on.
    for (worn, control, stops, fidgets) in [
        (Worn::LEFT_RING, true, true, false),
        (Worn::default(), true, true, false),
        (Worn::default(), false, false, false),
        // So do those that give a copy other dice.
        (Worn::LEFT_RING, true, true, true),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let state = hero(true, Bless::Uncursed, control, worn);
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), state);
        let _ = match fidgets {
            true => block_on(nethack::dice::fidget(&mut g, 3)),
            false => block_on(g.keys(r"E-n ::\r\e")),
        };
        let world = machine.world.lock().expect("the world");
        let first: Value = serde_json::from_str(world.asked.first().expect("a request")).expect("a request");
        let guard = first["guard"].as_array().expect("a guard");
        let asks = guard.iter().any(|t| t == "Become what kind of monster");
        assert_eq!(asks, stops, "{first}");
    }
}

/// A black dragon out of a wand's last charge went up past a lord of demons, and its helm, gloves, boots and shield stayed on the stairs below.
#[test]
fn a_dragon_takes_up_the_armor_that_fell_off_it() {
    for (form, lifts) in [(Form::Worm, true), (Form::Dragon, true), (Form::Cockatrice, false)] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.form) = (60, 60, Some(form));
        s.view.status = Some(Default::default());
        s.found.shed = Some((s.hero.place, s.hero.at, vec!["+3 pair of hard shoes".to_owned()]));
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(nethack::no_wishscum::shape::regain(&mut g));
        let world = machine.world.lock().expect("the world");
        let asked = world
            .asked
            .first()
            .map(|a| serde_json::from_str::<Value>(a).expect("a request"));
        let keys = asked.as_ref().and_then(|a| a["keys"].as_str());
        assert_eq!(keys, lifts.then_some(","), "{form:?}");
    }
}

/// The game's line for a thing ends within "(being worn)" where its name is long, and gauntlets of power lay where the high priest was swallowed, as
/// nothing there had such a name. What is in the pack by then is asked for no more: the Amulet may lie there alone.
#[test]
fn what_fell_off_it_is_known_by_a_name_cut_short() {
    let name = "thoroughly rusty thoroughly corroded +2 pair of gauntlets of power";
    for (held, form, lifts) in [
        (false, None, true),
        (false, Some(Form::Hulk), true),
        (true, None, false),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.form) = (60, 60, form);
        s.view.status = Some(Default::default());
        let worn = Item {
            id: 1,
            letter: Some('a'),
            kind: Kind::GAUNTLETS_OF_POWER,
            look: String::new(),
            count: 1,
            bless: Bless::Uncursed,
            spe: 2,
            eroded: 3,
            greased: false,
            lit: false,
            artifact: None,
            of: None,
            worn: Worn(16),
            name: format!("a {name} (bein"),
            contents: Vec::new(),
        };
        s.pack.items.push(worn);
        let fell: Vec<String> = s.light().into_iter().map(|(_, n)| n).collect();
        assert_eq!(fell, [name]);
        if !held {
            s.pack.items.clear();
        }
        s.found.shed = Some((s.hero.place, s.hero.at, fell));
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(nethack::no_wishscum::shape::regain(&mut g));
        let asked = !machine.world.lock().expect("the world").asked.is_empty();
        assert_eq!(asked, lifts, "{held} {form:?}");
        assert!(g.state.found.shed.is_none());
    }
}

/// A vampire was a bat for more turns than one try of its copies has, and as itself again it left its boots there.
#[test]
fn a_vampire_takes_up_what_fell_off_the_bat_before() {
    let machine = Arc::new(Fake {
        world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
        copies: None,
        copy: false,
    });
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    (s.hero.hp, s.hero.hp_max, s.hero.form) = (20, 60, Some(Form::Vampire));
    s.view.status = Some(Default::default());
    (s.hero.place, s.hero.at) = (Place::new(Branch::Doom, 1), Square::new(12, 8));
    s.found.shed = Some((s.hero.place, s.hero.at, vec!["+3 pair of hard shoes".to_owned()]));
    let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
    let _ = block_on(nethack::no_wishscum::shape::flitted(&mut g));
    let world = machine.world.lock().expect("the world");
    let asked = world
        .asked
        .iter()
        .map(|a| serde_json::from_str::<Value>(a).expect("a request"));
    let keys: Vec<Value> = asked.map(|a| a["keys"].clone()).collect();
    assert!(keys.iter().any(|k| k == ","), "{keys:?}");
}

/// The relic of its Quest keeps the spell off that eats its armor, once it is worn or in hand. In Gehennom the Eye takes the place of what saves its
/// life, and on the Planes of nothing, as the Amulet's warmth is needed there. One that does so in the pack is left there.
#[test]
fn a_hero_wears_the_relic_that_keeps_magic_off() {
    let item = |id, letter, kind: Kind, name: &str, worn| Item {
        id,
        letter: Some(letter),
        kind,
        look: String::new(),
        count: 1,
        bless: Bless::Blessed,
        spe: 0,
        eroded: 0,
        greased: false,
        lit: false,
        artifact: name.contains("named the").then_some(nethack::state::Artifact::Quest),
        of: None,
        worn,
        name: name.to_owned(),
        contents: Vec::new(),
    };
    let eye = || {
        item(
            1,
            'e',
            Kind::AMULET_OF_ESP,
            "an amulet named the Eye of the Aethiopica",
            Worn::default(),
        )
    };
    let saves = || {
        item(
            2,
            's',
            Kind::AMULET_OF_LIFE_SAVING,
            "an amulet of life saving",
            Worn::AMULET,
        )
    };
    let amulet = || item(3, 'y', Kind::AMULET_OF_YENDOR, "the Amulet of Yendor", Worn::default());
    let mace = || item(4, 'm', Kind::MACE, "a mace named the Sceptre of Might", Worn::default());
    let card = || {
        item(
            5,
            'c',
            Kind::CREDIT_CARD,
            "a card named the Platinum Yendorian Express Card",
            Worn::default(),
        )
    };
    let (deep, high, air) = (
        Place::new(Branch::Gehennom, 9),
        Place::new(Branch::Doom, 20),
        Place::new(Branch::Planes, 2),
    );
    for (place, items, first) in [
        (deep, vec![eye(), saves()], Some("R")),
        (high, vec![eye(), saves()], None),
        (high, vec![eye()], Some(r"Pe\e")),
        (air, vec![eye(), amulet()], None),
        (deep, vec![mace()], Some(r"wm\e")),
        (deep, vec![card()], None),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.place) = (16, 16, place);
        s.view.status = Some(Default::default());
        s.reached.insert(Goal::Wand);
        s.pack.items = items;
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(nethack::no_wishscum::loot::warded(&mut g));
        let world = machine.world.lock().expect("the world");
        let asked = world
            .asked
            .first()
            .map(|a| serde_json::from_str::<Value>(a).expect("a request"));
        let keys = asked.as_ref().and_then(|a| a["keys"].as_str());
        assert_eq!(keys, first, "{place:?}");
    }
}

/// The heaviest thing in her pack was a smoky potion, which the line keeps. She asked to drop it again and again, and nothing else. Nor does her cloak
/// go before what she can spare.
#[test]
fn what_the_line_keeps_is_passed_over_for_the_next_thing() {
    let item = |id, letter, kind: Kind, look: &str| Item {
        id,
        letter: Some(letter),
        kind,
        look: look.to_owned(),
        count: 1,
        bless: Bless::Uncursed,
        spe: 0,
        eroded: 0,
        greased: false,
        lit: false,
        artifact: None,
        of: None,
        worn: Worn::default(),
        name: format!("a {look} thing"),
        contents: Vec::new(),
    };
    for first in [
        item(1, 'a', Kind::POT_SEE_INVISIBLE, "smoky"),
        item(1, 'a', Kind::CLOAK_OF_PROTECTION, ""),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max) = (16, 16);
        s.view.status = Some(Default::default());
        let kind = first.kind;
        s.pack.items = vec![first, item(2, 'b', Kind::POT_BLINDNESS, "")];
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        block_on(nethack::no_wishscum::loot::cast(&mut g, true)).expect("no refusal");
        let world = machine.world.lock().expect("the world");
        let asked: Value = serde_json::from_str(world.asked.first().expect("a request")).expect("a request");
        assert_eq!(asked["keys"], r"db\e", "{kind}");
    }
    // What it may not drop stays on, and its light armor too, but where it may go up bare.
    let on = |kind| Item {
        worn: Worn(1),
        ..item(1, 'a', kind, "")
    };
    for (first, bare, keys) in [
        (on(Kind::SHIELD_OF_REFLECTION), true, None),
        (on(Kind::IRON_SHOES), false, None),
        (on(Kind::IRON_SHOES), true, Some(r"Ta\e")),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max) = (16, 16);
        s.view.status = Some(Default::default());
        s.pack.items = vec![first];
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        block_on(nethack::no_wishscum::loot::cast(&mut g, bare)).expect("no refusal");
        let world = machine.world.lock().expect("the world");
        let asked = world.asked.first();
        let asked = asked.map(|r| serde_json::from_str::<Value>(r).expect("a request")["keys"].clone());
        assert_eq!(asked.as_ref().and_then(Value::as_str), keys, "{bare}");
    }
}

/// A Caveman stood on the stairs to the Sanctum with one charge left, five scrolls that charge and a foe beside him, and read none.
#[test]
fn a_foe_beside_it_keeps_no_scroll_of_charging_from_the_way_to_the_amulet() {
    let item = |id, letter, kind: Kind, spe| Item {
        id,
        letter: Some(letter),
        kind,
        look: String::new(),
        count: 1,
        bless: Bless::Uncursed,
        spe,
        eroded: 0,
        greased: false,
        lit: false,
        artifact: None,
        of: None,
        worn: Worn::default(),
        name: kind.to_string(),
        contents: Vec::new(),
    };
    for (book, hp, reads) in [(true, 16, true), (true, 4, false), (false, 16, false)] {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: Some(asked.clone()),
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.turn, s.hero.at) = (hp, 16, 1, Square::new(12, 8));
        s.hero.place = Place::new(Branch::Gehennom, 12);
        s.view.status = Some(Default::default());
        s.view.monsters = vec![Monster {
            species: Species::named("jackal"),
            name: "jackal".to_owned(),
            glyph: 'd',
            at: Square::new(13, 8),
            mood: Mood::Hostile,
            still: false,
        }];
        s.reached.insert(Goal::Wand);
        s.pack.items = vec![
            item(1, 'w', Kind::WAN_POLYMORPH, 1),
            item(2, 's', Kind::SCR_CHARGING, 0),
        ];
        if book {
            s.pack.items.push(item(3, 'b', Kind::SPE_BOOK_OF_THE_DEAD, 0));
        }
        let mut g = Game::new(machine, Arc::new(Time::default()), s);
        let _ = block_on(nethack::no_wishscum::shape::refill(&mut g));
        let asked = asked.lock().expect("the list");
        assert_eq!(asked.iter().any(|r| r.contains("\"rs")), reads, "book {book}, {hp} HP");
    }
}

/// The game lets a xorn and a titan put a cloak on, which fell off them as they became so, and no body as small as a tengu.
#[test]
fn a_cloak_goes_on_again_in_a_large_body() {
    let cloak = Item {
        id: 1,
        letter: Some('c'),
        kind: Kind::CLOAK_OF_PROTECTION,
        look: String::new(),
        count: 1,
        bless: Bless::Uncursed,
        spe: 0,
        eroded: 0,
        greased: false,
        lit: false,
        artifact: None,
        of: None,
        worn: Worn::default(),
        name: "a +0 cloak of protection".to_owned(),
        contents: Vec::new(),
    };
    for (form, puts) in [
        (Form::Xorn, true),
        (Form::Titan, true),
        (Form::Lich, true),
        (Form::Tengu, false),
        (Form::Worm, false),
    ] {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: Some(asked.clone()),
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.form, s.hero.turn) = (16, 16, Some(form), 1);
        s.view.status = Some(Default::default());
        s.pack.items = vec![cloak.clone()];
        let mut g = Game::new(machine, Arc::new(Time::default()), s);
        let _ = block_on(nethack::no_wishscum::loot::don(&mut g));
        let asked = asked.lock().expect("the list");
        assert_eq!(asked.iter().any(|r| r.contains("Wc")), puts, "{form:?}");
    }
}

/// A helmet turns seven in eight of a mind flayer's tentacles whatever rust left of it, and goes on in every body with hands.
#[test]
fn a_bare_head_gets_the_helmet_in_the_pack() {
    let item = |id, letter, kind: Kind, bless, worn| Item {
        id,
        letter: Some(letter),
        kind,
        look: String::new(),
        count: 1,
        bless,
        spe: 0,
        eroded: 3,
        greased: false,
        lit: false,
        artifact: None,
        of: None,
        worn,
        name: kind.to_string(),
        contents: Vec::new(),
    };
    let rusty = |bless| item(1, 'h', Kind::HELMET, bless, Worn::default());
    let on = || item(2, 'i', Kind::HELMET, Bless::Uncursed, Worn::ARMOR);
    for (form, items, keys) in [
        (Some(Form::Xorn), vec![rusty(Bless::Uncursed)], Some(r"Wh\e")),
        (None, vec![rusty(Bless::Uncursed)], Some(r"Wh\e")),
        (None, vec![rusty(Bless::Cursed)], None),
        (Some(Form::Worm), vec![rusty(Bless::Uncursed)], None),
        (Some(Form::Lich), vec![rusty(Bless::Uncursed), on()], None),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.form) = (16, 16, form);
        s.view.status = Some(Default::default());
        s.reached.insert(Goal::Wand);
        s.pack.items = items;
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(nethack::no_wishscum::loot::hat(&mut g));
        let world = machine.world.lock().expect("the world");
        let asked = world
            .asked
            .first()
            .map(|a| serde_json::from_str::<Value>(a).expect("a request"));
        assert_eq!(asked.as_ref().and_then(|a| a["keys"].as_str()), keys, "{form:?}");
    }
}

/// Before the Valley a hero becomes a new man as long as that makes it stronger: by the two rings for no charge, and by the wand while that holds bodies
/// enough. A level lost since asks for it again.
#[test]
fn a_hero_grows_by_a_new_body_of_its_own_kind_before_the_valley() {
    let item = |id, letter, kind: Kind, spe, bless, worn| Item {
        id,
        letter: Some(letter),
        kind,
        look: String::new(),
        count: 1,
        bless,
        spe,
        eroded: 0,
        greased: false,
        lit: false,
        artifact: None,
        of: None,
        worn,
        name: kind.to_string(),
        contents: Vec::new(),
    };
    let ring = |bless| item(1, 'a', Kind::RIN_POLYMORPH, 0, bless, Worn::default());
    let wand = |spe| item(1, 'a', Kind::WAN_POLYMORPH, spe, Bless::Uncursed, Worn::default());
    let below: &[Goal] = &[Goal::Wand, Goal::Valley];
    // With the level and the turn at which copies no longer grew.
    for (means, form, reached, vain, grows) in [
        (ring(Bless::Uncursed), None, &below[..1], None, true),
        (ring(Bless::Uncursed), Some(Form::Lich), &below[..1], None, true),
        (ring(Bless::Uncursed), Some(Form::Worm), &below[..1], None, false),
        (ring(Bless::Cursed), None, &below[..1], None, false),
        (ring(Bless::Uncursed), None, &below[..0], None, false),
        (ring(Bless::Uncursed), None, below, None, false),
        (ring(Bless::Uncursed), None, &below[..1], Some((14, 1000)), false),
        (ring(Bless::Uncursed), None, &below[..1], Some((14, 700)), true),
        (ring(Bless::Uncursed), None, &below[..1], Some((13, 1000)), true),
        (
            ring(Bless::Uncursed),
            Some(Form::Lich),
            &below[..1],
            Some((13, 700)),
            false,
        ),
        (wand(8), None, &below[..1], None, false),
    ] {
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max, s.hero.xl, s.hero.form) = (100, 100, 14, form);
        (s.hero.turn, s.hero.place) = (1100, Place::new(Branch::Quest, 1));
        s.view.status = Some(Default::default());
        s.reached.extend(reached.iter().copied());
        s.found.settled = vain;
        let control = item(2, 'b', Kind::RIN_POLYMORPH_CONTROL, 0, Bless::Blessed, Worn::RIGHT_RING);
        s.pack.items = vec![means, control];
        let had = &s.pack.items[0];
        assert_eq!(s.outgrows(300), grows, "{had:?} {form:?} {reached:?} {vain:?}");
    }
}

/// The Amulet shows its hero the level now and then, and the game waits with a cursor there. Steps typed then move the cursor and nobody else, so
/// that is closed first. An answer to a question goes to that question.
#[test]
fn the_map_that_the_amulet_opens_is_closed_before_the_next_keys() {
    let said = |text: &str| vec![text.to_owned()];
    for (messages, first) in [
        (said("You sense your surroundings."), r"\e"),
        (said("You hear the splashing."), "l"),
    ] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max) = (16, 16);
        s.view.messages = messages;
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(g.keys("l"));
        let world = machine.world.lock().expect("the world");
        let asked: Value = serde_json::from_str(world.asked.first().expect("a request")).expect("a request");
        assert_eq!(asked["keys"].as_str(), Some(first));
    }
}

/// A hero may zap a wand that she doesn't know and be asked for a wish. She asks for nothing, which declines it. An Escape would come to a thing at
/// random, after five more questions.
#[test]
fn a_wish_of_a_wand_she_did_not_know_is_declined() {
    for (castle, declines) in [(None, true), (Some(8), true), (Some(7), false)] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max) = (16, 16);
        s.pack.items.push(Item {
            id: 7,
            letter: Some('q'),
            kind: Kind::WAN_SLEEP,
            look: String::new(),
            count: 1,
            bless: Bless::Uncursed,
            spe: 4,
            eroded: 0,
            greased: false,
            lit: false,
            artifact: None,
            of: None,
            worn: Default::default(),
            name: "a pine wand".to_owned(),
            contents: Vec::new(),
        });
        s.found.bridge.wand = castle;
        s.does(&Request::keys("zq").json());
        s.view.prompt = Some("For what do you wish?".to_owned());
        assert_eq!(s.next_wish().is_none(), declines);
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(nethack::moves::steady(&mut g));
        let world = machine.world.lock().expect("the world");
        let first: Value = serde_json::from_str(world.asked.first().expect("an answer")).expect("a request");
        assert_eq!(first["keys"].as_str() == Some(r"nothing\r"), declines, "{first}");
    }
}

/// A Ranger with the Bell left his helm, his boots and his cloak in the Quest for the leap to the Valley, and took a broad pick along.
#[test]
fn a_leap_with_the_bell_leaves_the_weapon_behind_before_the_helm() {
    for (bell, first) in [(true, r"w-\e"), (false, r"Tb\e")] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max) = (16, 16);
        let mut holds = |id: u32, letter, kind, worn| {
            s.pack.items.push(Item {
                id,
                letter: Some(letter),
                kind,
                look: String::new(),
                count: 1,
                bless: Bless::Uncursed,
                spe: 3,
                eroded: 0,
                greased: false,
                lit: false,
                artifact: None,
                of: None,
                worn,
                name: String::new(),
                contents: Vec::new(),
            });
        };
        holds(1, 'a', Kind::LONG_SWORD, Worn::WIELDED);
        holds(2, 'b', Kind::HELMET, Worn(4));
        if bell {
            holds(3, 'c', Kind::BELL_OF_OPENING, Worn::default());
        }
        let most = s.pack.weight() - 20;
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        let _ = block_on(loot::pare(&mut g, most, true));
        let world = machine.world.lock().expect("the world");
        let asked: Value = serde_json::from_str(world.asked.first().expect("a request")).expect("a request");
        assert_eq!(asked["keys"].as_str(), Some(first), "{bell}");
    }
}

<<<<<<< HEAD
/// With teleport control NetHack asks where to, and a Wizard on his Quest gave no answer to seven charges of his wand.
#[test]
fn a_hero_on_its_quest_says_where_it_teleports_to() {
    for (asked, answers) in [("Where do you want to be teleported?", true), ("Really attack?", false)] {
        let machine = Arc::new(Fake {
            world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
            copies: None,
            copy: false,
        });
        let mut s = State {
            ruleset: &NO_WISHSCUM,
            ..State::default()
        };
        let (at, stairs) = (Square::new(12, 8), Square::new(30, 6));
        let land = json!([[at.cell(), FLOOR], [stairs.cell(), DOWN]]);
        let row = json!({"t": 1, "whole": 1, "land": land, "ways": [{"i": stairs.cell(), "up": 0}],
            "hero": {"x": at.x, "y": at.y, "dn": 3, "dl": 3, "dep": 17}});
        s.take(Row::read(format!(r#"{{"k":"view",{}"#, &row.to_string()[1..]).as_bytes()).expect("a row"));
        assert_eq!(s.hero.place, Place::new(Branch::Quest, 3));
        s.reached.extend([Goal::Xl, Goal::Wand]);
        s.legs.quest.admitted = true;
        s.view.status = Some(Status::default());
        s.view.prompt = Some(asked.to_owned());
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        assert_eq!(block_on(quest::lands(&mut g)).expect("a turn"), answers);
        let world = machine.world.lock().expect("the world");
        let first = world.asked.first();
        let first = first.map(|r| serde_json::from_str::<Value>(r).expect("a request")["keys"].clone());
        assert_eq!(first, answers.then(|| json!("@LLllkk.")));
    }
}

||||||| 3ba1b834
=======
/// A hero in Gehennom with a jackal beside it in a passage, and with these things, lettered from `a`. Wands have four charges.
fn barred(things: &[Kind], foe: &str) -> (Arc<Fake>, State) {
    let machine = Arc::new(Fake {
        world: Mutex::new(World::new(FLOOR, Square::new(12, 8))),
        copies: None,
        copy: false,
    });
    let mut s = State {
        ruleset: &NO_WISHSCUM,
        ..State::default()
    };
    let land: Vec<_> = (10..20u8).map(|x| json!([Square::new(x, 8).cell(), FLOOR])).collect();
    let hero = json!({"x": 12, "y": 8, "dn": 1, "dl": 9, "dep": 35});
    let row = json!({"t": 1, "whole": 1, "land": land, "hero": hero}).to_string();
    s.take(Row::read(format!(r#"{{"k":"view",{}"#, &row[1..]).as_bytes()).expect("a row"));
    (s.hero.hp, s.hero.hp_max) = (16, 16);
    s.view.status = Some(Status::default());
    s.view.monsters.push(Monster {
        species: Species::named(foe),
        name: foe.to_owned(),
        glyph: 'd',
        at: Square::new(13, 8),
        mood: Mood::Hostile,
        still: false,
    });
    for (n, kind) in (0u8..).zip(things) {
        s.pack.items.push(Item {
            id: 10 + u32::from(n),
            letter: Some(char::from(b'a' + n)),
            kind: *kind,
            look: String::new(),
            count: 1,
            bless: Bless::Uncursed,
            spe: 4,
            eroded: 0,
            greased: false,
            lit: false,
            artifact: None,
            of: None,
            worn: Default::default(),
            name: "a thing".to_owned(),
            contents: Vec::new(),
        });
    }
    (machine, s)
}

/// Heroes stood in passages before one foe with a wand of teleportation in the pack, which they zapped at themselves alone. Every other copy that walks
/// up sends off who stands on the next square, but not a priest, and strikes without the wand.
#[test]
fn a_copy_that_walks_up_with_the_amulet_sends_off_who_bars_the_way() {
    let (wand, amulet) = (Kind::WAN_TELEPORTATION, Kind::AMULET_OF_YENDOR);
    for (index, things, foe, zaps) in [
        (3, vec![wand, amulet], "jackal", true),
        (2, vec![wand, amulet], "jackal", false),
        (3, vec![wand, amulet], "aligned cleric", false),
        (3, vec![Kind::WAN_SLEEP, amulet], "jackal", false),
    ] {
        let (machine, s) = barred(&things, foe);
        let mut g = Game::new(machine.clone(), Arc::new(Time::default()), s);
        g.copy = true;
        let mut t = Trail::of(&g, index);
        let _ = block_on(climb::to_top(&mut g, &mut t));
        let world = machine.world.lock().expect("the world");
        let first: Value = serde_json::from_str(world.asked.first().expect("a request")).expect("a request");
        assert_eq!(
            first["keys"].as_str() == Some("zal"),
            zaps,
            "copy {index} with {things:?} before a {foe}: {first}"
        );
    }
}

>>>>>>> 27f01e1b
/// Those that a player reads in `#conduct` are kept, and no other. The game leaves out what a stricter one implies.
#[test]
fn the_game_says_which_conducts_are_kept() {
    let kept = |lines: &[&str]| Conducts::kept(&lines.iter().map(|l| (*l).to_owned()).collect::<Vec<_>>());
    assert_eq!(kept(&[]), Conducts::default());
    let naked = kept(&[
        "Voluntary challenges:",
        " You have been faithfully nudist.",
        " You have followed a strict vegan diet.",
        " You have never hit with a wielded weapon.",
        " You have killed 3 monsters.",
    ]);
    let all = [
        Conduct::Weaponless,
        Conduct::Nudist,
        Conduct::Vegan,
        Conduct::Vegetarian,
    ];
    assert_eq!(naked, Conducts::of(&all));
    assert_eq!(
        kept(&["You have gone without food."]),
        Conducts::of(&[Conduct::Foodless, Conduct::Vegan, Conduct::Vegetarian])
    );
    assert_eq!(
        kept(&["You have been vegetarian."]),
        Conducts::of(&[Conduct::Vegetarian])
    );
    // The game shortens "have not".
    let wished = kept(&["You have attempted 1 wish.", "You haven't wished for any artifacts."]);
    assert_eq!(wished, Conducts::of(&[Conduct::Artiwishless]));
    assert_eq!(
        kept(&["You have attempted 2 wishes (1 for an artifact)."]),
        Conducts::default()
    );
}

/// A hero wishes for nothing that is good only for what she swore off.
#[test]
fn a_hero_wishes_for_nothing_she_swore_off() {
    let wishes = |sworn: &[Conduct]| {
        let mut s = State {
            sworn: Conducts::of(sworn),
            ..State::default()
        };
        (s.hero.hp, s.hero.hp_max) = (99, 99);
        s.wants()
            .map(|w| w.wish)
            .filter(|w| !s.forswears(w))
            .collect::<Vec<_>>()
    };
    let has = |sworn: &[Conduct], class: Class| wishes(sworn).iter().any(|w| w.kind.class() == class);
    assert!(has(&[], Class::Armor) && has(&[], Class::Weapon));
    assert!(!has(&[Conduct::Nudist], Class::Armor) && has(&[Conduct::Nudist], Class::Weapon));
    assert!(!has(&[Conduct::Weaponless], Class::Weapon) && has(&[Conduct::Weaponless], Class::Armor));
    assert!(
        wishes(&[Conduct::Artiwishless, Conduct::Nudist])
            .iter()
            .all(|w| w.artifact.is_none())
    );
    assert!(
        wishes(&[Conduct::Genocideless])
            .iter()
            .all(|w| w.kind != Kind::SCR_GENOCIDE)
    );
}

/// Nobody becomes what is wiped out, and the game takes the charge of the wand all the same. A Monk without armor took xorns for her Quest, and
/// spent every charge she had on the body of one in the Sanctum.
#[test]
fn a_hero_asks_for_no_body_that_is_wiped_out() {
    let mut s = State::default();
    for form in Form::ALL {
        assert!(s.hero.body(form).is_some(), "{form:?}");
    }
    s.hero.genocided = Species::named("xorn").into_iter().collect();
    for form in Form::ALL {
        assert_eq!(s.hero.body(form).is_some(), form != Form::Xorn, "{form:?}");
    }
    s.hero.genocided = (0..Species::count()).map(Species).collect();
    for form in Form::ALL {
        assert_eq!(s.hero.body(form), None, "{form:?}");
    }
    // Nor does one without armor wipe out what she goes through rock and over the Planes as.
    for role in Role::ALL {
        let takes = |sworn: &[Conduct]| {
            let mut s = State {
                sworn: Conducts::of(sworn),
                ..State::default()
            };
            s.hero.role = role;
            s.to_genocide().collect::<Vec<_>>()
        };
        let bare = takes(&[Conduct::Nudist, Conduct::Weaponless, Conduct::Vegan]);
        let bodies = ["xorn", "jabberwock", "elemental"];
        assert!(!bare.iter().any(|w| bodies.contains(w)), "{role:?}: {bare:?}");
        assert_eq!(takes(&[]).contains(&"xorn"), role == Role::Monk);
    }
}

/// What was sworn is written down with the game, by the names that `--conduct` takes.
#[test]
fn a_saved_game_keeps_what_was_sworn() {
    let sworn = Conducts::read("vegan, nudist").expect("two that there are");
    assert_eq!(Conducts::read("vegan,hungry"), Err("hungry".to_owned()));
    let s = State {
        sworn,
        ..State::default()
    };
    let text = serde_json::to_string(&s).expect("a state");
    assert_eq!(serde_json::from_str::<State>(&text).expect("the same").sworn, sworn);
}
