//! Requests played over a small scripted game: a lit room, a jackal and a way to die.
#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use screen::link::{Exchange, LinkError, Term, Wire, listed};
use screen::play::Play;
use screen::request::{handle, parse_request};
use screen::types::{ExitCode, Pos, Reply, Tracked};
use serde_json::json;

/// What the game waits for.
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Map,
    Pick,
    Direction,
    Inventory,
    Quit,
    Dying,
    Disclose,
    Tomb,
    Over,
}

/// The room's inside is x 21 to 28 and y 3 to 5. Water is entered only by a step prefixed with `m`, as in the game.
#[derive(Clone)]
struct Game {
    hero: (u8, u8),
    turn: u32,
    jackal: Option<(u8, u8)>,
    wounds: u32,
    /// The turn a jackal turns up on, and where.
    arrives: Option<(u32, (u8, u8))>,
    moat: bool,
    stage: Stage,
    pick: (u8, u8),
    prefixed: bool,
    message: &'static str,
    /// What the next exchanges answer in place of the game.
    faults: Vec<Result<Exchange, LinkError>>,
    typed: Vec<String>,
    drawn: bool,
    out: Vec<u8>,
}

impl Game {
    fn new() -> Game {
        Game {
            hero: (22, 4),
            turn: 10,
            jackal: None,
            wounds: 0,
            arrives: None,
            moat: false,
            stage: Stage::Map,
            pick: (22, 4),
            prefixed: false,
            message: "",
            faults: Vec::new(),
            typed: Vec::new(),
            drawn: false,
            out: Vec::new(),
        }
    }

    fn water(&self, (x, _): (u8, u8)) -> bool {
        self.moat && (24..=25).contains(&x)
    }

    fn toward((x, y): (u8, u8), key: u8) -> Option<(u8, u8)> {
        Some(match key {
            b'h' => (x - 1, y),
            b'l' => (x + 1, y),
            b'k' => (x, y - 1),
            b'j' => (x, y + 1),
            b'y' => (x - 1, y - 1),
            b'u' => (x + 1, y - 1),
            b'b' => (x - 1, y + 1),
            b'n' => (x + 1, y + 1),
            _ => return None,
        })
    }

    fn pass_turn(&mut self) {
        self.turn += 1;
        if let Some((_, at)) = self.arrives.filter(|&(turn, _)| turn == self.turn) {
            self.jackal = Some(at);
        }
    }

    fn key(&mut self, key: u8) {
        let prefixed = std::mem::replace(&mut self.prefixed, key == b'm');
        match self.stage {
            Stage::Map => self.command(key, prefixed),
            Stage::Pick => match key {
                b'@' => self.pick = self.hero,
                b'.' => {
                    self.message = "d        a dog or other canine (jackal)";
                    self.stage = Stage::Map;
                }
                0x1b => self.stage = Stage::Map,
                _ => self.pick = Game::toward(self.pick, key).unwrap_or(self.pick),
            },
            Stage::Direction => {
                self.stage = Stage::Map;
                if Game::toward(self.hero, key) != self.jackal {
                    self.stage = Stage::Dying;
                    return;
                }
                self.pass_turn();
                self.wounds += 1;
                self.message = "You hit the jackal.";
                if self.wounds == 2 {
                    self.jackal = None;
                    self.message = "You kill the jackal!";
                }
            }
            Stage::Inventory => self.stage = Stage::Map,
            Stage::Quit => {
                self.message = "Okay.";
                self.stage = Stage::Map;
            }
            Stage::Dying => self.stage = Stage::Disclose,
            Stage::Disclose => self.stage = Stage::Tomb,
            Stage::Tomb | Stage::Over => self.stage = Stage::Over,
        }
    }

    fn command(&mut self, key: u8, prefixed: bool) {
        self.message = "";
        match key {
            b's' => self.pass_turn(),
            b':' => self.message = "You see no objects here.",
            b';' => {
                self.pick = self.hero;
                self.message = "Pick a monster, object or location.";
                self.stage = Stage::Pick;
            }
            b'F' => {
                self.message = "In what direction?";
                self.stage = Stage::Direction;
            }
            b'i' => self.stage = Stage::Inventory,
            b'Q' => {
                self.message = "Really quit? [yn] (n)";
                self.stage = Stage::Quit;
            }
            _ => {
                let Some(to) = Game::toward(self.hero, key) else {
                    return;
                };
                let floor = (21..=28).contains(&to.0) && (3..=5).contains(&to.1);
                if self.water(to) && !prefixed {
                    self.message = "You avoid stepping into the water.";
                } else if floor && self.jackal != Some(to) {
                    self.hero = to;
                    self.pass_turn();
                }
            }
        }
    }

    fn draw(&self) -> String {
        let put = |x: u8, y: u8, text: &str| format!("\x1b[{};{}H{text}", y + 1, x + 1);
        let mut out = "\x1b[H\x1b[2J".to_owned();
        match self.stage {
            Stage::Tomb => {
                let stone = [
                    "REST",
                    "IN",
                    "PEACE",
                    "",
                    "Hero",
                    "0 Au",
                    "killed by a",
                    "jackal",
                ];
                for (y, line) in (1..).zip(stone) {
                    out += &put(18, y, &format!("|{line:^18}|"));
                }
                return out + &put(0, 17, "--More--");
            }
            Stage::Over => {
                let header = " No  Points     Name".to_owned() + &" ".repeat(51) + "Hp [max]";
                out += &put(0, 2, &header);
                out += &put(
                    0,
                    3,
                    "\x1b[7m             0  Hero-Val-Hum-Fem-Law died in The Dungeons of Doom on",
                );
                out += &put(
                    0,
                    4,
                    "                level 1.  Killed by a jackal, while praying.            -  [16]",
                );
                return out + "\x1b[0m\r\n";
            }
            _ => {}
        }
        for y in 2..=6 {
            let row = if (3..=5).contains(&y) {
                "|........|"
            } else {
                "----------"
            };
            out += &put(20, y, row);
            if self.moat && (3..=5).contains(&y) {
                out += &put(24, y, "\x1b[34m}}\x1b[0m");
            }
        }
        out += &put(27, 4, ">");
        if let Some((x, y)) = self.jackal {
            out += &put(x, y, "\x1b[33md\x1b[0m");
        }
        out += &put(self.hero.0, self.hero.1, "@");
        out += &put(
            0,
            22,
            "Hero the Stripling   St:16 Dx:12 Co:14 In:9 Wi:10 Ch:8 Lawful",
        );
        out += &put(
            0,
            23,
            &format!("Dlvl:1 $:0 HP:12(16) Pw:2(2) AC:6 Xp:1 T:{}", self.turn),
        );
        let (message, cursor) = match self.stage {
            Stage::Inventory => {
                let menu = ["Weapons", "a - a +1 long sword (weapon in hand)", "(end)"];
                for (y, line) in (0..).zip(menu) {
                    out += &put(32, y, &format!("{line:<47}"));
                }
                return out + &put(38, 2, "");
            }
            Stage::Dying => ("You die...--More--", None),
            Stage::Disclose => ("Do you want your possessions identified? [ynq] (n)", None),
            Stage::Direction | Stage::Quit => (self.message, None),
            Stage::Pick => (self.message, Some(self.pick)),
            _ => (self.message, Some(self.hero)),
        };
        let (x, y) = cursor.unwrap_or((message.len() as u8 + 1, 0));
        out + &put(0, 0, message) + &put(x, y, "")
    }
}

impl Wire for Game {
    fn exchange(&mut self, input: &[u8], _wait_ms: u32) -> Result<Exchange, LinkError> {
        self.out.clear();
        if !input.is_empty() {
            self.typed.push(String::from_utf8_lossy(input).into_owned());
            if !self.faults.is_empty() {
                return self.faults.remove(0);
            }
        }
        for &key in input {
            self.key(key);
        }
        if !input.is_empty() || !std::mem::replace(&mut self.drawn, true) {
            self.out = self.draw().into_bytes();
        }
        Ok(Exchange {
            reset: false,
            waiting: true,
        })
    }

    fn output(&self) -> &[u8] {
        &self.out
    }

    fn monsters(&mut self) -> Option<Vec<Tracked>> {
        None
    }
}

fn play(game: Game) -> Play<Term<Game>> {
    Play::new(Term::over(game))
}

fn ask<W: Wire>(play: &mut Play<Term<W>>, request: &str) -> Reply {
    match parse_request(request.as_bytes()) {
        Ok(request) => handle(play, &request).0,
        Err(why) => Reply::message(ExitCode::Usage, why),
    }
}

fn first(reply: &Reply) -> &str {
    reply.text.lines().next().unwrap_or_default()
}

/// How often the game was typed `keys` in one write.
fn typed(play: &mut Play<Term<Game>>, keys: &str) -> usize {
    play.term_mut()
        .wire()
        .typed
        .iter()
        .filter(|k| *k == keys)
        .count()
}

#[test]
fn a_look_tells_the_screen_as_text_and_as_facts() {
    let mut play = play(Game {
        jackal: Some((25, 3)),
        ..Game::new()
    });
    let reply = ask(&mut play, r#"{"cmd":"look"}"#);
    let text = "\
Dlvl:1 $:0 HP:12(16) Pw:2(2) AC:6 Xp:1 T:10
Hero the Stripling St:16 Dx:12 Co:14 In:9 Wi:10 Ch:8 Lawful
monsters: d jackal 25,3 3 away
   20
   0123456789
 2 ----------
 3 |....d...|
 4 |.@....>.|
 5 |........|
 6 ----------
you: 22,4  here: unknown
seen: > down stairs 27,4 (5)
inventory: (T:10) a - a +1 long sword (weapon in hand)";
    assert_eq!(reply.text, text);
    let reply = serde_json::to_value(&reply).unwrap();
    assert_eq!(
        reply["facts"],
        json!({
            "reader": env!("CARGO_PKG_VERSION"),
            "dlvl": 1, "turn": 10, "hp": 12, "hpmax": 16, "xl": 1, "ac": 6,
            "pos": [22, 4], "here": "unknown", "msgs": [],
            "monsters": [{"name": "jackal", "glyph": "d", "x": 25, "y": 3, "dist": 3}],
            "items": [],
            "seen": [{"glyph": ">", "label": "down stairs", "x": 27, "y": 4, "steps": 5}],
            "frontier": [], "stairs_down": [27, 4],
            "inventory": {"turn": 10, "lines": ["a - a +1 long sword (weapon in hand)"]},
            "answered": [],
        })
    );
    // Asked again on the same turn, it reads nothing anew.
    let before = play.term_mut().wire().typed.len();
    ask(&mut play, r#"{"cmd":"look"}"#);
    assert_eq!(play.term_mut().wire().typed.len(), before);
}

#[test]
fn a_go_crosses_water_only_when_it_may() {
    let mut play = play(Game {
        moat: true,
        ..Game::new()
    });
    let dry = ask(&mut play, r#"{"cmd":"go","target":">"}"#);
    assert_eq!(
        (dry.code, dry.text.as_str()),
        (ExitCode::Failed, "no known route to >")
    );
    assert_eq!(play.term_mut().wire().turn, 10);
    let wet = ask(&mut play, r#"{"cmd":"go","target":">","ground":"wet"}"#);
    assert_eq!(wet.code, ExitCode::Done);
    assert_eq!(
        first(&wet),
        "go --wet >: 5 steps, 2 wet, 5 turns, now at 27,4; done"
    );
    assert_eq!(typed(&mut play, "ml"), 5);
}

#[test]
fn a_rest_stops_for_a_monster_and_with_a_radius_only_for_a_near_one() {
    let game = Game {
        arrives: Some((13, (27, 3))),
        ..Game::new()
    };
    let mut near = play(game.clone());
    let reply = ask(&mut near, r#"{"cmd":"rest","count":20,"near":3}"#);
    assert_eq!(
        (reply.code, first(&reply)),
        (
            ExitCode::Done,
            "rest --near 3 20: 20 searches, 20 turns; done"
        )
    );
    let mut any = play(game);
    let reply = ask(&mut any, r#"{"cmd":"rest","count":20}"#);
    assert_eq!(reply.code, ExitCode::Short);
    let stopped = "rest 20: 3 searches, 3 turns; stopped: a monster came into view or next to the hero (d 27,3)";
    assert_eq!(first(&reply), stopped);
    assert_eq!(typed(&mut any, "ms"), 3);
}

#[test]
fn a_fight_ends_with_its_monster_and_starts_with_none() {
    let mut play = play(Game {
        jackal: Some((23, 4)),
        ..Game::new()
    });
    let fight = r#"{"cmd":"fight","direction":"l","count":6,"hp":4}"#;
    let fought = ask(&mut play, fight);
    assert_eq!(fought.code, ExitCode::Short);
    assert_eq!(
        first(&fought),
        "fight l 6 4: 2 attacks, 2 turns, now at 22,4; stopped: no monster is shown at 23,4"
    );
    assert_eq!(
        fought.facts.msgs,
        ["You hit the jackal.", "You kill the jackal!"]
    );
    let none = ask(&mut play, fight);
    assert_eq!((none.code, typed(&mut play, "Fl")), (ExitCode::Failed, 2));
}

#[test]
fn a_guarded_prompt_is_left_open_for_the_next_request() {
    let mut play = play(Game::new());
    let sent = ask(
        &mut play,
        r#"{"cmd":"send","keys":"Qy","guard":["Really quit"]}"#,
    );
    assert_eq!(sent.code, ExitCode::Short);
    assert_eq!(sent.facts.prompt.as_deref(), Some("Really quit? [yn] (n)"));
    assert_eq!(typed(&mut play, "y"), 0);
    let rest = ask(&mut play, r#"{"cmd":"rest","count":1}"#);
    assert_eq!(
        rest.text,
        "a prompt is open: answer or cancel it with send first"
    );
    let answered = ask(
        &mut play,
        r#"{"cmd":"send","keys":"n","at":["Really quit"]}"#,
    );
    assert_eq!(
        (answered.code, answered.facts.msgs),
        (ExitCode::Done, vec!["Okay.".to_owned()])
    );
    let gone = ask(
        &mut play,
        r#"{"cmd":"send","keys":"n","at":["Really quit"]}"#,
    );
    assert_eq!((gone.code, typed(&mut play, "n")), (ExitCode::Short, 1));
}

#[test]
fn a_death_is_paged_to_its_end_and_nothing_is_typed_after_it() {
    let mut play = play(Game::new());
    let died = ask(&mut play, r#"{"cmd":"send","keys":"Fl"}"#);
    assert_eq!(died.code, ExitCode::Over);
    assert_eq!(died.facts.msgs, ["You die..."]);
    assert_eq!(
        died.facts.answered[1].prompt,
        "Do you want your possessions identified? [ynq] (n)"
    );
    assert_eq!(died.facts.answered[1].key, "n");
    let end = died.facts.end.unwrap();
    // The stone leaves the circumstances out; the score list has them.
    assert_eq!(
        end.death.as_deref(),
        Some("killed by a jackal, while praying")
    );
    let before = play.term_mut().wire().typed.len();
    let after = ask(&mut play, r#"{"cmd":"send","keys":"s"}"#);
    assert_eq!(
        (after.code, first(&after)),
        (ExitCode::Over, "send: the game is over; nothing was sent")
    );
    assert_eq!(play.term_mut().wire().typed.len(), before);
}

#[test]
fn a_bad_request_is_refused_with_its_reason_and_types_nothing() {
    let mut play = play(Game::new());
    for (request, why) in [
        (r#"{"cmd":"dance"}"#, "invalid request: "),
        (r#"{"cmd":"look","keys":"x"}"#, "look takes only names"),
        (
            r#"{"cmd":"rest","count":0}"#,
            "rest takes 1 to 200 searches",
        ),
        (
            r#"{"cmd":"go","target":"3,3","avoid":["3"]}"#,
            "avoid takes squares as x,y",
        ),
    ] {
        let reply = ask(&mut play, request);
        assert_eq!(reply.code, ExitCode::Usage, "{request}");
        assert!(reply.text.starts_with(why), "{request}: {}", reply.text);
    }
    assert!(play.term_mut().wire().typed.is_empty());
}

#[test]
fn a_wire_that_fails_is_told_by_its_code() {
    for (fault, code, text) in [
        (
            LinkError::Held("later".to_owned()),
            ExitCode::Held,
            "send: the game has not started yet: later",
        ),
        (
            LinkError::Closed("gone".to_owned()),
            ExitCode::Closed,
            "send: the terminal is closed: gone",
        ),
        (
            LinkError::Unavailable("no game".to_owned()),
            ExitCode::Closed,
            "send: no game",
        ),
        (
            LinkError::Protocol("cut off".to_owned()),
            ExitCode::Failed,
            "send: cut off",
        ),
    ] {
        let mut play = play(Game {
            faults: vec![Err(fault)],
            ..Game::new()
        });
        let reply = ask(&mut play, r#"{"cmd":"send","keys":"ab"}"#);
        assert_eq!((reply.code, first(&reply)), (code, text));
        assert_eq!(play.term_mut().wire().typed, ["a"]);
    }
}

/// A wire that gives the same bytes for every exchange, waiting or not.
struct Same {
    out: Vec<u8>,
    waiting: bool,
    reset: bool,
    typed: usize,
}

impl Wire for Same {
    fn exchange(&mut self, input: &[u8], _wait_ms: u32) -> Result<Exchange, LinkError> {
        self.typed += input.len();
        Ok(Exchange {
            reset: self.reset,
            waiting: self.waiting,
        })
    }
    fn output(&self) -> &[u8] {
        &self.out
    }
    fn monsters(&mut self) -> Option<Vec<Tracked>> {
        None
    }
}

#[test]
fn a_game_that_stays_busy_gets_no_further_keys() {
    let out = b"\x1b[H\x1b[2J".to_vec();
    let mut play = Play::new(Term::over(Same {
        out,
        waiting: false,
        reset: false,
        typed: 0,
    }));
    let reply = ask(&mut play, r#"{"cmd":"send","keys":"abc"}"#);
    assert_eq!(reply.code, ExitCode::Short);
    assert!(
        reply.text.contains("still busy after 5 reads"),
        "{}",
        reply.text
    );
    assert_eq!(play.term_mut().wire().typed, 1);
}

#[test]
fn a_screen_never_drawn_whole_is_asked_for_and_not_believed() {
    let mut play = Play::new(Term::over(Same {
        out: b"part".to_vec(),
        waiting: true,
        reset: false,
        typed: 0,
    }));
    let reply = ask(&mut play, r#"{"cmd":"look"}"#);
    assert_eq!(reply.code, ExitCode::Failed);
    assert_eq!(
        reply.text,
        "the terminal has not supplied a complete screen"
    );
    assert_eq!(play.term_mut().wire().typed, 1);
}

#[test]
fn a_fork_plays_on_without_its_source() {
    let mut source = play(Game::new());
    ask(&mut source, r#"{"cmd":"look"}"#);
    let game = source.term_mut().wire().clone();
    let mut copy = source.fork(game);
    assert_eq!(
        ask(&mut copy, r#"{"cmd":"go","target":">"}"#).facts.pos,
        Some(Pos::new(4, 27))
    );
    assert_eq!(source.show().facts.pos, Some(Pos::new(4, 22)));
}

#[test]
fn listed_monsters_stand_on_their_squares_of_the_screen() {
    let body =
        br#"{"mons":[{"id":7,"x":24,"y":3,"name":"jackal"},{"x":1,"y":1},{"id":9,"x":0,"y":3}]}"#;
    let mons = listed(body).unwrap();
    assert_eq!(mons.len(), 1);
    assert_eq!((mons[0].id, mons[0].pos), (7, Pos::new(4, 23)));
    assert_eq!(json!(mons[0].state), json!({"name": "jackal"}));
    assert!(listed(b"none").is_none());
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 24, failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever a game writes, a request is answered.
    #[test]
    fn any_screen_is_answered(
        pieces in prop::collection::vec(
            prop_oneof![
                "[ -~]{1,40}".prop_map(String::from),
                "[-|.#@d}<>+ ^]{1,40}",
                (1..25u8, 1..81u8).prop_map(|(y, x)| format!("\x1b[{y};{x}H")),
                prop::sample::select(vec![
                    "--More--", "(end)", "(1 of 2)", "[yn] (n)", "What do you want to eat? [",
                    "Dlvl:3 $:0 HP:1(9) ", "T:5", "é", "\x1b[1;34m", "\x1b[0m", "a - a dagger", "Pick a monster, object or location.", "REST",
                ]).prop_map(str::to_owned),
            ],
            0..40,
        ),
        reset in any::<bool>(),
    ) {
        let out = ("\x1b[H\x1b[2J".to_owned() + &pieces.concat()).into_bytes();
        let mut play = Play::new(Term::over(Same { out, waiting: true, reset, typed: 0 }));
        for request in [
            r#"{"cmd":"look"}"#,
            r#"{"cmd":"go","target":"frontier","ground":"lava"}"#,
            r#"{"cmd":"send","keys":"a\\e"}"#,
            r#"{"cmd":"rest","count":2}"#,
        ] {
            let reply = ask(&mut play, request);
            prop_assert!(reply.code != ExitCode::Usage);
        }
    }
}
