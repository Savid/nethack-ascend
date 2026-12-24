//! Requests and their answers. A request is one JSON object, `{"cmd": …}` with the arguments its command takes:
//!
//! - `look`: the view, with the inventory read and the monsters named, which takes no game time.
//! - `send`: types `keys`, in the escape syntax `\e \r \n \t \\ \xHH`, after those of
//!   `repeat` `{"keys": str, "times": n}`. They stop before a prompt that holds a text of `guard`, and none is typed
//!   where the game waits at none of `at`.
//! - `go`: walks to `target`: `x,y`, a map glyph, a feature such as `altar`, or `frontier`. `ground` is what the
//!   route may enter: `dry`, `wet`, `lava` or `inland`; `avoid` lists squares it keeps out of.
//! - `steps`: walks the direction `keys` one by one, seen or not.
//! - `rest`: searches up to `count` times.
//! - `explore`: walks up to `count` legs, each to the nearest frontier.
//! - `fight`: attacks toward `direction` up to `count` times, while HP is above `hp`.
//! - `learn`: takes in squares the screen has not shown: the map's `rows` and the `colours` under them.
//! - `stop`: says that no more requests come.
//!
//! With `near`, only a monster arriving within that many squares stops a `go`, `steps`, `rest` or `explore`, and
//! `names: false` leaves out the farlooks that name monsters after a command. The answer is a `Reply`:
//! `{"code": int, "text": str, "facts": {…}}`.

use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::level::Ground;
use crate::link::{Term, Wire};
use crate::play::{
    KEYS_MAX, LEGS_MAX, Play, REPEAT_KEYS_MAX, REPEAT_MAX, REST_MAX, STEPS_MAX, SWINGS_MAX,
};
use crate::types::{COLS, ExitCode, MAP_ROWS, MAP_SQUARES, Pos, Reply, SquareSet, unescape};

/// Longest request line accepted, in bytes: room for a `go` that avoids every square of the map.
const REQUEST_MAX: usize = 32768;
/// Longest `go` target, in bytes.
pub const TARGET_MAX: usize = 64;
/// Most guard texts one `send` takes, and the longest one, in bytes.
pub const GUARDS_MAX: usize = 16;
pub const GUARD_MAX: usize = 80;
/// Highest HP a `fight` may stop at.
pub const HP_MAX: u32 = 9999;
/// The direction keys `fight` and `steps` take.
pub const DIRECTIONS: &str = "hjklyubn";
/// Largest `near` radius, in squares: the map's width.
pub const NEAR_MAX: u8 = 80;
/// Most squares one `go` may be told to avoid: every square of the map, since a caller may name every square of a
/// level's lava.
pub const AVOID_MAX: usize = MAP_SQUARES;
/// Longest one command keeps sending to the game; past it the command stops short.
pub const COMMAND_TIME: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Cmd {
    #[default]
    Look,
    Send,
    Go,
    Steps,
    Rest,
    Explore,
    Fight,
    Learn,
    Stop,
}

impl Cmd {
    pub fn name(self) -> &'static str {
        match self {
            Cmd::Look => "look",
            Cmd::Send => "send",
            Cmd::Go => "go",
            Cmd::Steps => "steps",
            Cmd::Rest => "rest",
            Cmd::Explore => "explore",
            Cmd::Fight => "fight",
            Cmd::Learn => "learn",
            Cmd::Stop => "stop",
        }
    }

    /// The request fields the command takes.
    pub fn takes(self) -> &'static [&'static str] {
        match self {
            Cmd::Stop => &[],
            Cmd::Look => &["names"],
            Cmd::Send => &["keys", "repeat", "guard", "at", "names"],
            Cmd::Go => &["target", "ground", "near", "avoid", "names"],
            Cmd::Steps => &["keys", "near", "names"],
            Cmd::Rest | Cmd::Explore => &["count", "near", "names"],
            Cmd::Fight => &["direction", "count", "hp", "names"],
            Cmd::Learn => &["rows", "colours"],
        }
    }
}

/// The squares `avoid` names, each `x,y` on the map, as a set. An empty list is an empty set; a square off the
/// map or a word that is no `x,y` is refused, since a caller that meant to keep the hero out of somewhere should
/// hear that it did not.
fn avoided(squares: &[String]) -> Result<SquareSet, String> {
    if squares.len() > AVOID_MAX {
        return Err(format!("avoid takes at most {AVOID_MAX} squares"));
    }
    let mut out = SquareSet::new();
    for square in squares {
        let bad = || format!("avoid takes squares as x,y on the map; {square:?} is not one");
        let (x, y) = square.split_once(',').ok_or_else(bad)?;
        let number = |s: &str| s.trim().parse::<u8>().ok();
        let pos = Pos::new(number(y).ok_or_else(bad)?, number(x).ok_or_else(bad)?);
        if !pos.on_map() {
            return Err(bad());
        }
        out.insert(pos);
    }
    Ok(out)
}

/// One request as it is written; `Cmd::takes` says which fields go with which command, and `check` which must.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub cmd: Cmd,
    #[serde(default)]
    pub keys: Option<String>,
    #[serde(default)]
    pub repeat: Option<Repeat>,
    #[serde(default)]
    pub guard: Option<Vec<String>>,
    #[serde(default)]
    pub at: Option<Vec<String>>,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub ground: Option<Ground>,
    #[serde(default)]
    pub direction: Option<String>,
    #[serde(default)]
    pub count: Option<u32>,
    #[serde(default)]
    pub hp: Option<u32>,
    #[serde(default)]
    pub near: Option<u8>,
    #[serde(default)]
    pub avoid: Option<Vec<String>>,
    /// Whether farlook names the monsters in view after the command, which it does when this is left out.
    #[serde(default)]
    pub names: Option<bool>,
    #[serde(default)]
    pub rows: Option<Vec<String>>,
    #[serde(default)]
    pub colours: Option<Vec<String>>,
}

/// Keys a `send` types `times` times before its own keys.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Repeat {
    pub keys: String,
    pub times: u32,
}

/// A request whose arguments have been checked.
#[derive(Debug)]
pub enum Checked<'a> {
    Look,
    Send {
        keys: Vec<u8>,
        repeat: Option<(Vec<u8>, u32)>,
        guard: &'a [String],
        at: &'a [String],
    },
    Go {
        target: &'a str,
        ground: Ground,
        near: Option<u8>,
        avoid: SquareSet,
    },
    Steps {
        keys: &'a str,
        near: Option<u8>,
    },
    Rest {
        count: u32,
        near: Option<u8>,
    },
    Explore {
        legs: u32,
        near: Option<u8>,
    },
    Fight {
        direction: u8,
        swings: u32,
        hp: i32,
    },
    Learn {
        rows: &'a [String],
        colours: &'a [String],
    },
    Stop,
}

/// Checks that a request carries exactly the arguments its command takes, within their limits; the error is the
/// message it is refused with under code 64.
pub fn check(request: &Request) -> Result<Checked<'_>, String> {
    let present = [
        ("keys", request.keys.is_some()),
        ("repeat", request.repeat.is_some()),
        ("guard", request.guard.is_some()),
        ("at", request.at.is_some()),
        ("target", request.target.is_some()),
        ("ground", request.ground.is_some()),
        ("direction", request.direction.is_some()),
        ("count", request.count.is_some()),
        ("hp", request.hp.is_some()),
        ("near", request.near.is_some()),
        ("avoid", request.avoid.is_some()),
        ("names", request.names.is_some()),
        ("rows", request.rows.is_some()),
        ("colours", request.colours.is_some()),
    ];
    let (name, takes) = (request.cmd.name(), request.cmd.takes());
    if present
        .iter()
        .any(|&(field, given)| given && !takes.contains(&field))
    {
        return Err(match takes {
            [] => format!("{name} takes no arguments"),
            [only] => format!("{name} takes only {only}"),
            [first @ .., last] => format!("{name} takes only {} and {last}", first.join(", ")),
        });
    }
    let near = request.near;
    if near.is_some_and(|n| !(1..=NEAR_MAX).contains(&n)) {
        return Err(format!("near takes 1 to {NEAR_MAX} squares"));
    }
    match request.cmd {
        Cmd::Look => Ok(Checked::Look),
        Cmd::Stop => Ok(Checked::Stop),
        Cmd::Send => {
            let keys = match unescape(request.keys.as_deref().unwrap_or(""))? {
                keys if (1..=KEYS_MAX).contains(&keys.len()) => keys,
                _ => return Err(format!("send takes 1 to {KEYS_MAX} keys")),
            };
            let repeat = match &request.repeat {
                None => None,
                Some(repeat) => match (unescape(&repeat.keys)?, repeat.times) {
                    (keys, times)
                        if (1..=REPEAT_KEYS_MAX).contains(&keys.len())
                            && (1..=REPEAT_MAX).contains(&times) =>
                    {
                        Some((keys, times))
                    }
                    _ => {
                        return Err(format!(
                            "repeat takes 1 to {REPEAT_KEYS_MAX} keys, 1 to {REPEAT_MAX} times"
                        ));
                    }
                },
            };
            let guard = request.guard.as_deref().unwrap_or_default();
            let text = |t: &String| {
                (1..=GUARD_MAX).contains(&t.len()) && t.bytes().all(|b| matches!(b, b' '..=b'~'))
            };
            let at = request.at.as_deref().unwrap_or_default();
            for (name, given, texts) in [
                ("guard", request.guard.is_some(), guard),
                ("at", request.at.is_some(), at),
            ] {
                if given && !((1..=GUARDS_MAX).contains(&texts.len()) && texts.iter().all(text)) {
                    return Err(format!(
                        "{name} takes 1 to {GUARDS_MAX} texts, each of 1 to {GUARD_MAX} printable ASCII characters"
                    ));
                }
            }
            Ok(Checked::Send {
                keys,
                repeat,
                guard,
                at,
            })
        }
        Cmd::Go => match request.target.as_deref().map(str::trim) {
            Some(target) if (1..=TARGET_MAX).contains(&target.len()) => Ok(Checked::Go {
                target,
                ground: request.ground.unwrap_or_default(),
                near,
                avoid: avoided(request.avoid.as_deref().unwrap_or_default())?,
            }),
            _ => Err(format!(
                "go takes a target of 1 to {TARGET_MAX} bytes: x,y, a map glyph, a feature or frontier"
            )),
        },
        Cmd::Steps => match request.keys.as_deref() {
            Some(keys)
                if (1..=STEPS_MAX as usize).contains(&keys.len())
                    && keys.chars().all(|k| DIRECTIONS.contains(k)) =>
            {
                Ok(Checked::Steps { keys, near })
            }
            _ => Err(format!("steps takes 1 to {STEPS_MAX} of {DIRECTIONS}")),
        },
        Cmd::Rest => match request.count {
            Some(count) if (1..=REST_MAX).contains(&count) => Ok(Checked::Rest { count, near }),
            _ => Err(format!("rest takes 1 to {REST_MAX} searches")),
        },
        Cmd::Explore => match request.count {
            Some(legs) if (1..=LEGS_MAX).contains(&legs) => Ok(Checked::Explore { legs, near }),
            _ => Err(format!("explore takes 1 to {LEGS_MAX} legs")),
        },
        Cmd::Fight => {
            let direction = match request.direction.as_deref() {
                Some(d) if d.len() == 1 && DIRECTIONS.contains(d) => d.as_bytes()[0],
                _ => return Err(format!("fight takes a direction, one of {DIRECTIONS}")),
            };
            let swings = match request.count {
                Some(swings) if (1..=SWINGS_MAX).contains(&swings) => swings,
                _ => return Err(format!("fight takes 1 to {SWINGS_MAX} attacks")),
            };
            match request.hp {
                Some(hp) if hp <= HP_MAX => Ok(Checked::Fight {
                    direction,
                    swings,
                    hp: hp as i32,
                }),
                _ => Err(format!("fight takes the hp it stops at, 0 to {HP_MAX}")),
            }
        }
        Cmd::Learn => {
            let rows = request.rows.as_deref().unwrap_or_default();
            let colours = request.colours.as_deref().unwrap_or_default();
            let sized = |lines: &[String]| {
                let printable = |line: &String| line.bytes().all(|b| matches!(b, b' '..=b'~'));
                lines.len() == MAP_ROWS
                    && lines
                        .iter()
                        .all(|line| line.len() == COLS && printable(line))
            };
            if !sized(rows) || !sized(colours) {
                return Err(format!(
                    "learn takes {MAP_ROWS} rows and {MAP_ROWS} colours, each of {COLS} printable ASCII characters"
                ));
            }
            let hex = |(ch, colour)| ch == b' ' || matches!(colour, b'0'..=b'9' | b'a'..=b'f');
            let coloured =
                |(row, colours): (&String, &String)| row.bytes().zip(colours.bytes()).all(hex);
            if !rows.iter().zip(colours).all(coloured) {
                return Err(
                    "learn takes a colour digit, 0 to f, under each square of rows".to_owned(),
                );
            }
            Ok(Checked::Learn { rows, colours })
        }
    }
}

/// Answers one request; true when no request can follow it: after a `stop`, or when the terminal has closed.
pub fn handle<W: Wire>(play: &mut Play<Term<W>>, request: &Request) -> (Reply, bool) {
    let command = match check(request) {
        Ok(Checked::Stop) => return (Reply::message(ExitCode::Done, "stopped"), true),
        Ok(command) => command,
        Err(why) => return (Reply::message(ExitCode::Usage, why), false),
    };
    play.term_mut().deadline(Instant::now() + COMMAND_TIME);
    play.naming(request.names.unwrap_or(true));
    let reply = match (play.sync(), command) {
        (Err(e), _) => Reply::message(e.code(), e.to_string()),
        (Ok(()), Checked::Look) => play.look(),
        (
            Ok(()),
            Checked::Send {
                keys,
                repeat,
                guard,
                at,
            },
        ) => play.send(
            &keys,
            repeat.as_ref().map(|(k, n)| (k.as_slice(), *n)),
            guard,
            at,
        ),
        (
            Ok(()),
            Checked::Go {
                target,
                ground,
                near,
                avoid,
            },
        ) => play.go(target, ground, near, &avoid),
        (Ok(()), Checked::Steps { keys, near }) => play.steps(keys, near),
        (Ok(()), Checked::Rest { count, near }) => play.rest(count, near),
        (Ok(()), Checked::Explore { legs, near }) => play.explore(legs, near),
        (
            Ok(()),
            Checked::Fight {
                direction,
                swings,
                hp,
            },
        ) => play.fight(direction, swings, hp),
        (Ok(()), Checked::Learn { rows, colours }) => play.learn(rows, colours),
        (Ok(()), Checked::Stop) => Reply::message(ExitCode::Done, "stopped"),
    };
    let exit = reply.code == ExitCode::Closed;
    (reply, exit)
}

/// Decodes one request line; the error is the message a malformed request is answered with, under code 64.
pub fn parse_request(line: &[u8]) -> Result<Request, String> {
    let end = line.iter().position(|&b| b == b'\n').unwrap_or(line.len());
    if end >= REQUEST_MAX {
        return Err(format!("a request line takes at most {REQUEST_MAX} bytes"));
    }
    serde_json::from_slice(line[..end].trim_ascii_end())
        .map_err(|e| format!("invalid request: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Request, String> {
        parse_request(text.as_bytes())
    }

    fn request(cmd: Cmd) -> Request {
        Request {
            cmd,
            ..Request::default()
        }
    }

    #[test]
    fn requests_decode_from_one_line() {
        assert_eq!(read("{\"cmd\":\"look\"}\n").unwrap(), request(Cmd::Look));
        let send = read("{\"cmd\":\"send\",\"keys\":\"-\\\\e\"}\n{\"cmd\":\"stop\"}\n").unwrap();
        assert_eq!(send.keys.as_deref(), Some("-\\e"));
        assert_eq!(
            read("{\"cmd\":\"rest\",\"count\":5}").unwrap().count,
            Some(5)
        );
        let go = read("{\"cmd\":\"go\",\"target\":\">\",\"ground\":\"inland\"}").unwrap();
        assert_eq!(
            (go.target.as_deref(), go.ground),
            (Some(">"), Some(Ground::Inland))
        );
        assert!(read("{\"cmd\":\"go\",\"target\":\">\",\"ground\":\"deep\"}").is_err());
    }

    /// A `go` may avoid every square of the map in one request: a caller names a whole level's lava. With 200 of
    /// them, all far from the room but the square straight between the hero and its target, the walk still routes,
    /// around that square.
    #[test]
    fn a_go_avoids_as_many_squares_as_the_map_has() {
        let line = |squares: &[String]| {
            format!(
                "{{\"cmd\":\"go\",\"target\":\"1,3\",\"ground\":\"lava\",\"avoid\":{}}}\n",
                serde_json::to_string(squares).unwrap()
            )
        };
        let mut wall: Vec<String> = (10..20)
            .flat_map(|y| (0..20).map(move |x| format!("{x},{y}")))
            .take(199)
            .collect();
        wall.push("2,3".to_owned());
        let go = read(&line(&wall)).unwrap();
        let Ok(Checked::Go { avoid, .. }) = check(&go) else {
            panic!("200 squares refused: {:?}", check(&go).err());
        };
        assert_eq!(avoid.len(), 200);
        let room = crate::testkit::map("", &["", " .......", " ..@....", " ......."], 3, 3);
        let mut play = Play::new(crate::testkit::ScriptedTerm::new(vec![room]));
        let reply = play.go("1,3", Ground::Lava, None, &avoid);
        let first = play.term_mut().sent.first().cloned().unwrap_or_default();
        assert!(
            first == b"my" || first == b"mb",
            "first step {:?}; want round 2,3: {}",
            String::from_utf8_lossy(&first),
            reply.text
        );
        // Every square of the map fits one request line, and one more is refused.
        let mut map: Vec<String> = (1..=MAP_ROWS)
            .flat_map(|y| (0..COLS).map(move |x| format!("{x},{y}")))
            .collect();
        assert_eq!(map.len(), MAP_SQUARES);
        let go = read(&line(&map)).unwrap();
        assert!(matches!(check(&go), Ok(Checked::Go { avoid, .. }) if avoid.len() == MAP_SQUARES));
        map.push("1,1".to_owned());
        let go = read(&line(&map)).unwrap();
        assert!(check(&go).unwrap_err().contains("at most 1680 squares"));
    }

    #[test]
    fn malformed_requests_are_refused() {
        assert!(read("").unwrap_err().contains("invalid request"));
        assert!(
            parse_request(b"{\"cmd\":\"go\",\"target\":\"\xff\"}\n")
                .unwrap_err()
                .contains("invalid request")
        );
        assert!(
            read("{\"cmd\":\"dance\"}\n")
                .unwrap_err()
                .contains("invalid request")
        );
        assert!(read("{\"cmd\":\"look\",\"extra\":1}\n").is_err());
        assert!(read("not json\n").is_err());
        let long = format!(
            "{{\"cmd\":\"go\",\"target\":\"{}\"}}\n",
            "x".repeat(REQUEST_MAX)
        );
        assert!(read(&long).unwrap_err().contains("at most"));
    }

    #[test]
    fn learn_takes_the_whole_map_and_a_colour_under_each_square_told() {
        let rows = |row: &str, count: usize| Some(vec![format!("{row:<80}"); count]);
        let mut learn = request(Cmd::Learn);
        assert!(check(&learn).is_err());
        learn.rows = rows(" |..>", MAP_ROWS);
        learn.colours = Some(vec!["7".repeat(COLS); MAP_ROWS]);
        assert!(matches!(
            check(&learn),
            Ok(Checked::Learn { rows, colours }) if rows.len() == MAP_ROWS && colours.len() == MAP_ROWS
        ));
        // A request that tells of every square fits a request line.
        learn.rows = rows(&"\\".repeat(COLS), MAP_ROWS);
        let line =
            serde_json::json!({"cmd": "learn", "rows": learn.rows, "colours": learn.colours});
        let line = line.to_string();
        assert_eq!(parse_request(line.as_bytes()).unwrap(), learn);
        // The colour under a square that tells nothing is not read.
        learn.rows = rows(" |..>", MAP_ROWS);
        learn.colours = rows("x3bf0", MAP_ROWS);
        assert!(check(&learn).is_ok());
        for colours in [" g777", " F777", " 7"] {
            learn.colours = rows(colours, MAP_ROWS);
            let refused = check(&learn).unwrap_err();
            assert!(refused.contains("colour digit"), "{colours}: {refused}");
        }
        for (told, colours) in [
            (rows(" |..>", MAP_ROWS - 1), rows("77777", MAP_ROWS)),
            (rows(" |..>", MAP_ROWS), rows("77777", MAP_ROWS + 1)),
            (rows(" |..>", MAP_ROWS), None),
            (
                Some(vec![" |..>".to_owned(); MAP_ROWS]),
                rows("77777", MAP_ROWS),
            ),
            (rows(" |.\u{b7}>", MAP_ROWS), rows("77777", MAP_ROWS)),
        ] {
            learn.rows = told;
            learn.colours = colours;
            let refused = check(&learn).unwrap_err();
            assert!(refused.contains("21 rows and 21 colours"), "{refused}");
        }
        learn.near = Some(3);
        assert_eq!(
            check(&learn).unwrap_err(),
            "learn takes only rows and colours"
        );
        let mut go = request(Cmd::Go);
        go.target = Some(">".to_owned());
        go.rows = rows("", MAP_ROWS);
        assert_eq!(
            check(&go).unwrap_err(),
            "go takes only target, ground, near, avoid and names"
        );
    }

    #[test]
    fn explore_fight_and_guarded_send_are_checked() {
        let mut explore = request(Cmd::Explore);
        for (count, ok) in [
            (None, false),
            (Some(0), false),
            (Some(1), true),
            (Some(30), true),
            (Some(31), false),
        ] {
            explore.count = count;
            assert_eq!(check(&explore).is_ok(), ok, "{count:?}");
        }
        explore.count = Some(8);
        explore.near = Some(4);
        assert!(matches!(
            check(&explore),
            Ok(Checked::Explore {
                legs: 8,
                near: Some(4)
            })
        ));
        explore.target = Some("frontier".to_owned());
        assert_eq!(
            check(&explore).unwrap_err(),
            "explore takes only count, near and names"
        );

        let fight = |direction: &str, count: u32, hp: u32| Request {
            direction: Some(direction.to_owned()),
            count: Some(count),
            hp: Some(hp),
            ..request(Cmd::Fight)
        };
        assert!(matches!(
            check(&fight("y", 20, 0)),
            Ok(Checked::Fight {
                direction: b'y',
                swings: 20,
                hp: 0
            })
        ));
        for (bad, why) in [
            (fight("x", 5, 8), "a direction"),
            (fight("hj", 5, 8), "a direction"),
            (fight("h", 0, 8), "1 to 20 attacks"),
            (fight("h", 21, 8), "1 to 20 attacks"),
            (fight("h", 5, HP_MAX + 1), "0 to 9999"),
            (
                Request {
                    hp: None,
                    ..fight("h", 5, 8)
                },
                "the hp it stops at",
            ),
            (
                Request {
                    near: Some(2),
                    ..fight("h", 5, 8)
                },
                "takes only direction, count, hp and names",
            ),
        ] {
            let refused = check(&bad).unwrap_err();
            assert!(refused.contains(why), "{bad:?}: {refused}");
        }

        let mut send = request(Cmd::Send);
        send.keys = Some("Fly".to_owned());
        send.guard = Some(vec!["Really attack".to_owned()]);
        assert!(
            matches!(check(&send), Ok(Checked::Send { guard: [text], .. }) if text == "Really attack")
        );
        for guard in [
            vec![],
            vec![String::new()],
            vec!["x".repeat(GUARD_MAX + 1)],
            vec!["\u{2603}".to_owned()],
            vec!["x".to_owned(); GUARDS_MAX + 1],
        ] {
            send.guard = Some(guard);
            assert!(check(&send).unwrap_err().contains("guard takes"));
        }
    }

    #[test]
    fn a_repeat_is_checked_for_its_keys_and_times() {
        let send = |keys: &str, times: u32| Request {
            cmd: Cmd::Send,
            keys: Some("s".to_owned()),
            repeat: Some(Repeat {
                keys: keys.to_owned(),
                times,
            }),
            ..Request::default()
        };
        assert!(
            matches!(check(&send("ms\\e", 480)), Ok(Checked::Send { repeat: Some((k, 480)), .. }) if k == b"ms\x1b")
        );
        for (keys, times) in [("ms\\e", 0), ("ms\\e", 481), ("", 3), ("123456789", 3)] {
            assert_eq!(
                check(&send(keys, times)).err().as_deref(),
                Some("repeat takes 1 to 8 keys, 1 to 480 times"),
                "{keys:?} {times}"
            );
        }
    }

    #[test]
    fn arguments_are_checked_per_command() {
        assert!(check(&request(Cmd::Look)).is_ok());
        assert!(check(&request(Cmd::Send)).is_err());
        let mut send = request(Cmd::Send);
        send.keys = Some("-\\e".to_owned());
        assert!(check(&send).is_ok());
        send.keys = Some("x".repeat(KEYS_MAX + 1));
        assert!(check(&send).unwrap_err().contains("1 to 256"));
        send.keys = Some("☃".to_owned());
        assert!(check(&send).is_err());
        let mut go = request(Cmd::Go);
        assert!(check(&go).is_err());
        go.target = Some("  ".to_owned());
        assert!(check(&go).is_err());
        go.target = Some("23,3".to_owned());
        assert!(matches!(
            check(&go),
            Ok(Checked::Go {
                target: "23,3",
                ground: Ground::Dry,
                near: None,
                ..
            })
        ));
        for ground in [Ground::Wet, Ground::Lava, Ground::Inland] {
            go.ground = Some(ground);
            assert!(matches!(check(&go), Ok(Checked::Go { ground: g, .. }) if g == ground));
        }
        go.target = None;
        assert!(check(&go).is_err());
        go.target = Some("x".repeat(TARGET_MAX + 1));
        assert!(check(&go).is_err());
        go.count = Some(1);
        assert_eq!(
            check(&go).unwrap_err(),
            "go takes only target, ground, near, avoid and names"
        );
        let mut rest = request(Cmd::Rest);
        for (count, ok) in [
            (None, false),
            (Some(0), false),
            (Some(1), true),
            (Some(200), true),
            (Some(201), false),
        ] {
            rest.count = count;
            assert_eq!(check(&rest).is_ok(), ok, "{count:?}");
        }
        let mut look = request(Cmd::Look);
        look.keys = Some("x".to_owned());
        assert_eq!(check(&look).unwrap_err(), "look takes only names");
        let mut look = request(Cmd::Look);
        look.near = Some(3);
        assert!(check(&look).is_err());
        let mut send = request(Cmd::Send);
        send.keys = Some("s".to_owned());
        send.ground = Some(Ground::Wet);
        assert_eq!(
            check(&send).unwrap_err(),
            "send takes only keys, repeat, guard, at and names"
        );
        let mut rest = request(Cmd::Rest);
        rest.count = Some(1);
        rest.ground = Some(Ground::Dry);
        assert_eq!(
            check(&rest).unwrap_err(),
            "rest takes only count, near and names"
        );
        rest.ground = None;
        for (near, ok) in [
            (Some(0), false),
            (Some(1), true),
            (Some(80), true),
            (Some(81), false),
        ] {
            rest.near = near;
            assert_eq!(check(&rest).is_ok(), ok, "{near:?}");
        }
        rest.near = Some(3);
        assert!(matches!(
            check(&rest),
            Ok(Checked::Rest {
                count: 1,
                near: Some(3)
            })
        ));
        send.near = Some(3);
        send.ground = None;
        assert_eq!(
            check(&send).unwrap_err(),
            "send takes only keys, repeat, guard, at and names"
        );
    }
}
