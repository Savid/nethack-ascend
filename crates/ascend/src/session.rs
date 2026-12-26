//! A game and the hands and eyes that play it: what a request to it comes to, in the words the rules read.

use std::fmt::Write;
use std::io::{Error, Result};
use std::time::Duration;

use nethack::conduct::{Conduct, Conducts, Info};
use nethack::data::Species;
use nethack::geom::Place;
use nethack::image::Character;
use nethack::machine::Seen;
use screen::glyphs::find_word;
use screen::link::{LinkError, Term, Terminal, Wire};
use screen::play::Play;
use screen::request::{handle, parse_request};
use screen::screen::View;
use screen::types::{End, ExitCode, Reply};
use serde::Deserialize;
use serde_json::Value;

use crate::eyes::{Eyes, Memory};
use crate::game::Game;

/// The command that wins.
const OFFERS: &str = "#offer";

#[derive(Clone)]
pub struct Answer {
    pub code: i32,
    /// The reply, as JSON.
    pub out: Vec<u8>,
    /// What the player saw while it was played, a row a line.
    pub rows: Vec<u8>,
    /// How the game ended, in its own words.
    pub end: Option<String>,
    /// Where the hero stood after it.
    pub seen: Seen,
}

impl Answer {
    /// Whether none of the request was played: it reports nothing.
    pub fn refused(&self) -> bool {
        #[derive(Deserialize)]
        struct Said {
            facts: Facts,
        }
        #[derive(Deserialize)]
        struct Facts {
            report: Option<serde::de::IgnoredAny>,
        }
        self.code == ExitCode::Usage as i32
            || self.code == 1 && serde_json::from_slice::<Said>(&self.out).is_ok_and(|said| said.facts.report.is_none())
    }

    /// Whether a run goes on past it, as a copy that played it did.
    pub fn goes_on(&self) -> bool {
        matches!(self.code, 0 | 2)
    }
}

pub struct Session {
    play: Play<Term<Game>>,
    eyes: Eyes,
    /// What the hero swore off: a game that breaks one of them is over.
    sworn: Conducts,
    /// The game as it stood before it offered the Amulet, and the keys that offered it.
    eve: Option<Box<(Session, Vec<u8>)>>,
}

impl Session {
    /// A copy of a game somebody started, with what is remembered of it. It is looked at with [`open`](Self::open) before its first
    /// request. `seeks`: whether what lies about is looked at too.
    pub fn of(game: Game, memory: Memory, sworn: Conducts, seeks: bool) -> Session {
        Session {
            play: Play::new(Term::over(game)),
            eyes: Eyes::new(memory, seeks),
            sworn,
            eve: None,
        }
    }

    /// Looks at the game for the first time.
    pub fn open(&mut self) -> Result<()> {
        // An Escape at the questions before a game leaves it.
        let failed = |e: LinkError| match e {
            LinkError::Closed(_) => Error::other("the game has not begun: choose who you are first"),
            e => Error::other(e.to_string()),
        };
        // It draws nothing anew while a page or a question waits, and at a command an Escape does nothing. A new game may open with
        // its story, a welcome and the question whether to learn to play.
        self.game().exchange(&[b'\x1b'; 5], 5000).map_err(failed)?;
        self.eyes.open(&mut self.play).map_err(failed)?;
        if let Some(broken) = self.broken() {
            let Info { name, option, .. } = broken.info();
            return Err(Error::other(match option {
                Some(option) => {
                    format!("this hero is not {name}. NetHack has to be started with OPTIONS={option} for that")
                }
                None => format!("this hero is no longer {name}, as #conduct says"),
            }));
        }
        self.eyes.again();
        Ok(())
    }

    /// The conducts that the game says are kept.
    pub fn conducts(&mut self) -> Option<Conducts> {
        Eyes::conducts(&mut self.play)
    }

    /// The first of those that were sworn that is broken.
    fn broken(&mut self) -> Option<Conduct> {
        if self.sworn.is_empty() {
            return None;
        }
        let kept = self.conducts()?;
        self.sworn.without(kept).iter().next()
    }

    /// Who the hero is.
    pub fn hero(&self) -> &Character {
        self.eyes.hero()
    }

    /// Has the next answer tell the whole game again: whoever plays on knows less than was told.
    pub fn tell_all(&mut self) {
        self.eyes.again();
    }

    pub fn game(&mut self) -> &mut Game {
        self.play.term_mut().wire()
    }

    /// `n` copies of it.
    pub fn fork(&mut self, n: usize) -> Result<Vec<Session>> {
        let games = self.game().fork(n)?;
        let copy = |game| Session {
            play: self.play.fork(game),
            eyes: self.eyes.clone(),
            sworn: self.sworn,
            eve: None,
        };
        Ok(games.into_iter().map(copy).collect())
    }

    /// Has it take as little room as it can till it is played on.
    pub fn rests(&mut self) {
        if let Err(e) = self.game().made().rests() {
            tracing::warn!(error = %e, "a copy keeps its files");
        }
    }

    /// The game's own save, which a copy makes in its own folder: its file's name and bytes, and what is remembered of the game.
    pub fn save(&mut self) -> Result<String> {
        let failed = |e: LinkError| Error::other(e.to_string());
        let mut copy = self
            .game()
            .fork(1)?
            .pop()
            .ok_or_else(|| Error::other("no copy was made"))?;
        copy.exchange(b"S", 1000).map_err(failed)?;
        copy.exchange(b"y", 5000).map_err(failed)?;
        // It says goodbye, and waits for a key or two. One that cannot save plays on.
        for _ in 0..10 {
            if !copy.exited {
                copy.exchange(b"\r", 1000).map_err(failed)?;
            }
        }
        if !copy.exited {
            return Err(Error::other("the game did not end with its save"));
        }
        let file = std::fs::read_dir(copy.play().join("save"))?.next();
        let file = file.ok_or_else(|| Error::other("the game left no save"))??;
        let bytes = std::fs::read(file.path())?.iter().fold(String::new(), |mut hex, b| {
            let _ = write!(hex, "{b:02x}");
            hex
        });
        let memory = serde_json::to_string(&self.eyes.memory())?;
        Ok(format!("{}\n5.0.1\n{bytes}\n{memory}\n", file.file_name().display()))
    }

    /// Where it stands, as last seen.
    pub fn seen(&self) -> Seen {
        let s = self.eyes.stands();
        Seen {
            turn: s.turn,
            hp: s.hp,
            x: s.x.into(),
            y: s.y.into(),
        }
    }

    /// The level it stands on.
    pub fn place(&self) -> Place {
        self.eyes.place()
    }

    /// How far that is below the surface.
    pub fn depth(&self) -> i16 {
        self.eyes.depth()
    }

    /// The screen as it was read last.
    pub fn view(&mut self) -> &View {
        self.play.term_mut().view()
    }

    /// The squares the hero was seen on in the last request, by column and row of the screen.
    pub fn walked(&mut self) -> Vec<(u8, u8)> {
        let walked = std::mem::take(&mut self.play.term_mut().walked);
        walked.into_iter().map(|at| (at.x, at.y)).collect()
    }

    /// The name of each thing the hero carries, and the game's bits for where it is worn.
    pub fn pack(&self) -> impl Iterator<Item = (&str, u32)> {
        self.eyes.pack()
    }

    /// The god who is to have the Amulet from this hero.
    pub fn god(&self) -> Option<&str> {
        self.eyes.god()
    }

    /// Whether this is a copy, of whose end no more is seen than that its hero died.
    pub fn is_copy(&mut self, is: bool) {
        self.play.is_copy(is);
    }

    /// Plays one request.
    pub fn call(&mut self, request: &str) -> Answer {
        #[cfg(target_os = "linux")]
        let _stays = (!self.game().exited).then(|| self.game().made().comes());
        if request.contains(OFFERS) {
            self.eve = self.before(request);
        }
        self.play.term_mut().walked.clear();
        let mut reply = match parse_request(request.as_bytes()) {
            Ok(request) => handle(&mut self.play, &request),
            Err(why) => Reply::message(ExitCode::Usage, why),
        };
        let told = self.eyes.after(&mut self.play, request, &reply);
        if reply.code != ExitCode::Over
            && let Some(broken) = self.broken()
        {
            reply = Reply::message(ExitCode::Over, "");
            reply.facts.end = Some(End {
                death: Some(format!("no longer {}", broken.info().name)),
                lines: Vec::new(),
            });
            self.eve = None;
        }
        Answer {
            code: reply.code as i32,
            out: serde_json::to_vec(&reply).unwrap_or_default(),
            rows: told.rows,
            end: reply.facts.end.and_then(|end| end.death.or_else(|| killer(&end.lines))),
            seen: self.seen(),
        }
    }

    /// Has a game that stands where a copy's hero died go through the rest of its end, and `last`, which the copy answered, say it.
    pub fn ends(&mut self, last: &mut Answer) {
        const END: &str = "/facts/end";
        if last.code != ExitCode::Over as i32 {
            return;
        }
        let whole = self.call(r#"{"cmd":"look"}"#);
        let read = |out: &[u8]| serde_json::from_slice::<Value>(out).ok();
        if let (Some(mut said), Some(mut whole_said)) = (read(&last.out), read(&whole.out))
            && let (Some(end), Some(all)) = (said.pointer_mut(END), whole_said.pointer_mut(END))
        {
            *end = all.take();
            last.out = said.to_string().into_bytes();
            last.end = whole.end;
        }
    }

    /// A copy of it as it stands before a request, and the keys the request types.
    fn before(&mut self, request: &str) -> Option<Box<(Session, Vec<u8>)>> {
        #[derive(Deserialize)]
        struct Asked {
            keys: String,
        }
        let asked: Asked = serde_json::from_str(request).ok()?;
        let keys = screen::types::unescape(&asked.keys).ok()?;
        // Without that copy the win is lost. Where there is no room for one, others end soon.
        let copy = (0..200).find_map(|_| {
            let copy = self.fork(1).ok().and_then(|mut copies| copies.pop());
            if copy.is_none() {
                std::thread::sleep(Duration::from_millis(50));
            }
            copy
        });
        Some(Box::new((copy?, keys)))
    }

    /// Takes the game as it stood before the offering that won it.
    pub fn eve(&mut self) -> Option<(Session, Vec<u8>)> {
        self.eve.take().map(|eve| *eve)
    }
}

/// What a hero died of whose game did not come to say it: the last monster that its last messages name.
fn killer(lines: &[String]) -> Option<String> {
    let names = || (0..Species::count()).flat_map(|s| Species(s).info().names.iter().copied());
    let last = |line: &String| {
        let found = names().filter_map(|name| Some((find_word(line, name)? + name.len(), name.len(), name)));
        found.max().map(|(.., name)| name)
    };
    let name = lines.iter().rev().find_map(last)?;
    let vowel = name.starts_with(['a', 'e', 'i', 'o', 'u']);
    Some(format!("killed by {} {name}", if vowel { "an" } else { "a" }))
}

#[cfg(test)]
mod tests {
    use nethack::geom::{Dir, Square};
    use nethack::proto::request::{Ground, Repeat, Request};
    use screen::request::{check, parse_request};

    #[test]
    fn a_killer_is_the_last_monster_named() {
        let lines = [
            "The jackal bites!  The owlbear hits!  The sewer rat bites!  It touches you!",
            "You die...",
        ];
        let killed = super::killer(&lines.map(str::to_owned));
        assert_eq!(killed.as_deref(), Some("killed by a sewer rat"));
    }

    /// Another crate reads what the rules write. A request that it does not know plays nothing, and the game stands for ever.
    #[test]
    fn the_reader_takes_every_request_the_rules_make() {
        let (at, near) = (Square::new(9, 9), Some(3));
        let all = [
            Request::Look,
            Request::Send {
                keys: r"\e".to_owned(),
                repeat: Some(Repeat {
                    keys: "s".to_owned(),
                    times: 2,
                }),
                guard: vec!["Really".to_owned()],
                at: vec!["What".to_owned()],
            },
            Request::Go {
                target: at,
                ground: Ground::Lava,
                near,
                avoid: vec![at],
            },
            Request::Steps {
                keys: vec![Dir::ALL[0]],
                near,
            },
            Request::Rest { count: 2, near },
            Request::Explore { count: 2, near },
            Request::Fight {
                direction: Dir::ALL[0],
                count: 2,
                hp: 9,
            },
        ];
        for text in all.iter().flat_map(|request| [request.json(), request.looking()]) {
            let request = parse_request(text.as_bytes());
            let taken = request
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|request| check(request).map(drop));
            assert_eq!(taken, Ok(()), "{text}");
        }
    }
}
