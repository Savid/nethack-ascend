//! What typed keys ask of the game: the commands in them, as far as the refusals need to tell.

use crate::geom::Dir;
use crate::map::Terrain;
use crate::state::State;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// A step, or a run, in a direction. `careful` moves without attacking (`m`).
    Step {
        dir: Dir,
        careful: bool,
    },
    Fight(Dir),
    Kick(Dir),
    Wait,
    Up,
    Down,
    Pickup,
    Use {
        verb: Verb,
        /// The item, once its letter is typed.
        item: Option<char>,
        aim: Option<Aim>,
    },
    Offer {
        item: Option<char>,
    },
    Engrave(String),
    /// From the fountain or the sink underfoot.
    Sip,
    Sit,
    Pray,
    /// Keys at a question no other command here answers.
    Answer(String),
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Apply,
    Eat,
    Drink,
    Read,
    Zap,
    PutOn,
    Remove,
    Wear,
    TakeOff,
    Wield,
    Drop,
    Throw,
    Quiver,
    Stash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    At(Dir),
    Down,
    Up,
    Me,
}

impl Verb {
    fn of_key(k: char) -> Option<Verb> {
        Some(match k {
            'a' => Verb::Apply,
            'e' => Verb::Eat,
            'q' => Verb::Drink,
            'r' => Verb::Read,
            'z' => Verb::Zap,
            'P' => Verb::PutOn,
            'R' => Verb::Remove,
            'W' => Verb::Wear,
            'T' => Verb::TakeOff,
            'w' => Verb::Wield,
            'd' => Verb::Drop,
            't' => Verb::Throw,
            'Q' => Verb::Quiver,
            _ => return None,
        })
    }

    /// The verb whose question is open.
    fn asked(prompt: &str) -> Option<Verb> {
        const WORDS: [(&str, Verb); 15] = [
            ("want to use or apply", Verb::Apply),
            ("want to eat", Verb::Eat),
            ("want to drink", Verb::Drink),
            ("want to read", Verb::Read),
            ("want to zap", Verb::Zap),
            ("want to put on", Verb::PutOn),
            ("want to remove", Verb::Remove),
            ("want to wear", Verb::Wear),
            ("want to take off", Verb::TakeOff),
            ("want to wield", Verb::Wield),
            ("want to drop", Verb::Drop),
            ("want to throw", Verb::Throw),
            ("want to fire", Verb::Quiver),
            ("want to ready", Verb::Quiver),
            ("want to stash", Verb::Stash),
        ];
        Some(WORDS.iter().find(|(w, _)| prompt.contains(w))?.1)
    }
}

/// Keys as the reader takes them: `\e`, `\r`, `\n`, `\t`, `\\` and `\xHH` are one key each.
pub fn decode(keys: &str) -> Vec<char> {
    let mut out = Vec::new();
    let mut rest = keys.chars().peekable();
    while let Some(c) = rest.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let key = match rest.peek() {
            Some('e') => '\u{1b}',
            Some('r') => '\r',
            Some('n') => '\n',
            Some('t') => '\t',
            Some('\\') => '\\',
            Some('x') => {
                let hex: String = rest.clone().skip(1).take(2).collect();
                match u8::from_str_radix(&hex, 16) {
                    Ok(b) if hex.len() == 2 => {
                        rest.nth(1);
                        b as char
                    }
                    _ => {
                        out.push(c);
                        continue;
                    }
                }
            }
            _ => {
                out.push(c);
                continue;
            }
        };
        rest.next();
        out.push(key);
    }
    out
}

struct Keys<'a> {
    keys: &'a [char],
    at: usize,
}

impl Keys<'_> {
    fn peek(&self) -> Option<char> {
        self.keys.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let k = self.peek()?;
        self.at += 1;
        Some(k)
    }

    /// The next key, unless it escapes.
    fn arg(&mut self) -> Option<char> {
        self.peek().filter(|k| *k != '\u{1b}')?;
        self.next()
    }

    fn line(&mut self) -> String {
        let mut s = String::new();
        while let Some(k) = self.arg() {
            if matches!(k, '\r' | '\n') {
                break;
            }
            s.push(k);
        }
        s
    }

    fn skip_count(&mut self) {
        while self.peek().is_some_and(|k| k.is_ascii_digit()) {
            self.at += 1;
        }
    }

    fn aim(&mut self) -> Option<Aim> {
        Some(match self.arg()? {
            '>' => Aim::Down,
            '<' => Aim::Up,
            '.' | 's' => Aim::Me,
            k => Aim::At(Dir::of_key(k)?),
        })
    }

    fn used(&mut self, s: &State, verb: Verb) -> Command {
        self.skip_count();
        let item = self.arg();
        let aimed = matches!(verb, Verb::Zap | Verb::Throw)
            || verb == Verb::Apply && item.and_then(|l| s.pack.letter(l)).is_some_and(|i| i.kind.picks());
        Command::Use {
            verb,
            item,
            aim: if aimed { self.aim() } else { None },
        }
    }

    fn command(&mut self, s: &State) -> Option<Command> {
        self.skip_count();
        let k = self.next()?;
        // Underfoot comes first: "Drink from the fountain?", "There is a corpse here; eat it?".
        let source = s.over_source() || s.underfoot() == Terrain::Water;
        Some(match k {
            '\u{1b}' | ' ' | '\r' | '\n' => return self.command(s),
            '.' | 's' => Command::Wait,
            '<' => Command::Up,
            '>' => Command::Down,
            ',' => Command::Pickup,
            'm' => match self.arg()? {
                '.' | 's' => Command::Wait,
                k => Dir::of_key(k).map_or(Command::Other, |dir| Command::Step { dir, careful: true }),
            },
            'F' => Command::Fight(Dir::of_key(self.arg()?)?),
            '\u{4}' => Command::Kick(Dir::of_key(self.arg()?)?),
            'q' if source => match self.arg()? {
                'n' => self.used(s, Verb::Drink),
                _ => Command::Sip,
            },
            'E' => {
                let with = self.arg();
                // To write with the wand that grants uses it up as well as to zap it does, and nobody means to.
                let own = |l: char| s.granter().is_some_and(|w| w.letter == Some(l));
                match with.filter(|l| own(*l) || s.ruleset.finds_gear && s.pack.letter(*l).is_some_and(|i| s.stray(i)))
                {
                    Some(l) => Command::Use {
                        verb: Verb::Apply,
                        item: Some(l),
                        aim: None,
                    },
                    None => Command::Engrave(self.line()),
                }
            }
            'f' => Command::Use {
                verb: Verb::Throw,
                item: s.pack.quivered().and_then(|i| i.letter),
                aim: self.aim(),
            },
            '#' => self.extended(s),
            k => match (Dir::of_key(k.to_ascii_lowercase()), Verb::of_key(k)) {
                (Some(dir), _) => Command::Step { dir, careful: false },
                (_, Some(verb)) => self.used(s, verb),
                _ => {
                    // What it takes is not known here, so nothing after it is read as a command until an Escape.
                    while self.arg().is_some() {}
                    Command::Other
                }
            },
        })
    }

    fn extended(&mut self, s: &State) -> Command {
        let name = self.line().to_lowercase();
        let is = |full: &str, least: usize| name.len() >= least && full.starts_with(&name);
        match () {
            _ if is("offer", 1) => Command::Offer { item: self.arg() },
            _ if is("sit", 2) => Command::Sit,
            _ if is("pray", 2) => Command::Pray,
            _ if is("apply", 2) => self.used(s, Verb::Apply),
            _ if is("read", 3) => self.used(s, Verb::Read),
            _ => {
                while self.arg().is_some() {}
                Command::Other
            }
        }
    }
}

/// The commands `keys` give the game as it stands, its open question first.
pub fn commands(s: &State, keys: &str) -> Vec<Command> {
    let keys = decode(keys);
    let mut k = Keys { keys: &keys, at: 0 };
    let mut out = Vec::new();
    // The letters that pick from a menu are no commands: beside the last Wizard, east of her, a hero could not pick the ring at
    // `l`, and her line stood for 8 s.
    if s.view.prompt.is_none() && k.peek().is_some_and(|k| k != '\u{1b}') && !s.view.menu().is_empty() {
        out.push(Command::Answer(k.line()));
    }
    if let Some(prompt) = s.view.prompt.as_deref()
        && k.peek().is_some_and(|k| k != '\u{1b}')
    {
        match Verb::asked(prompt) {
            Some(verb) => out.push(k.used(s, verb)),
            None if prompt.contains("want to sacrifice") => out.push(Command::Offer { item: k.arg() }),
            None => out.push(Command::Answer(k.line())),
        }
    }
    while let Some(c) = k.command(s) {
        out.push(c);
    }
    out
}
