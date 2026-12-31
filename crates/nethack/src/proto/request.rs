//! The reader's requests.

use serde::{Serialize, Serializer};

use crate::geom::{Dir, Square};

/// One command of the reader, which plays many keys itself: never send a loop of single keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Request {
    /// Prints the view. It takes no game time.
    Look,
    /// Types keys (`\e` Escape, `\r` Enter, `\xHH` any byte), at most [`KEYS`] of them.
    Send {
        keys: String,
        /// Keys typed so many times before `keys`.
        #[serde(skip_serializing_if = "Option::is_none")]
        repeat: Option<Repeat>,
        /// Texts of prompts not to answer: the keys stop before one, which stays open.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        guard: Vec<String>,
        /// Texts of the prompts the keys may answer, or what the game waits for. They go nowhere else.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        at: Vec<String>,
    },
    /// Walks the shortest known way, at most 64 steps.
    Go {
        #[serde(serialize_with = "shown")]
        target: Square,
        #[serde(skip_serializing_if = "Ground::is_dry")]
        ground: Ground,
        #[serde(skip_serializing_if = "Option::is_none")]
        near: Option<u8>,
        #[serde(skip_serializing_if = "Vec::is_empty", serialize_with = "all_shown")]
        avoid: Vec<Square>,
    },
    /// Walks these very steps, seen or not.
    Steps {
        #[serde(serialize_with = "dirs")]
        keys: Vec<Dir>,
        #[serde(skip_serializing_if = "Option::is_none")]
        near: Option<u8>,
    },
    /// Searches up to `count` (200) times.
    Rest {
        count: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        near: Option<u8>,
    },
    /// Walks up to `count` (30) legs to unseen ground.
    Explore {
        count: u8,
        #[serde(skip_serializing_if = "Option::is_none")]
        near: Option<u8>,
    },
    /// Attacks toward `direction` up to `count` (20) times, down to `hp`.
    Fight { direction: Dir, count: u8, hp: i32 },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Repeat {
    pub keys: String,
    pub times: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Ground {
    #[default]
    Dry,
    /// Remembered water too.
    Wet,
    /// Water and lava.
    Lava,
    /// No square beside water.
    Inland,
}

impl Ground {
    fn is_dry(&self) -> bool {
        *self == Ground::Dry
    }
}

fn shown<S: Serializer>(at: &Square, s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(&at.shown())
}

fn all_shown<S: Serializer>(at: &[Square], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(at.iter().map(|q| q.shown().to_string()))
}

fn dirs<S: Serializer>(keys: &[Dir], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&keys.iter().map(|d| d.key()).collect::<String>())
}

/// The most keys of one send, and steps of one walk.
pub const KEYS: usize = 256;
pub const STEPS: usize = 64;

/// A wait of one turn, without the search that wakes a statue trap. A plain one beside a monster passes no time, and the Escape
/// keeps a `--More--` from eating the next.
pub const WAIT: &str = r"m.\e";
/// A wait of one turn that finds what is hidden beside the hero.
const SEARCH: &str = r"ms\e";

/// What a demon lord asks who came for his price. No keys written for something else reach it: an Escape is a refusal, and then he fights.
pub const PRICE: &str = "How much will you offer?";

impl Request {
    pub fn keys(keys: impl Into<String>) -> Request {
        Request::Send {
            keys: keys.into(),
            repeat: None,
            guard: vec![PRICE.to_owned()],
            at: Vec::new(),
        }
    }

    /// Keys that only answer the prompt whose text holds `prompt`.
    pub fn answer(prompt: &str, keys: impl Into<String>) -> Request {
        Request::Send {
            keys: keys.into(),
            repeat: None,
            guard: Vec::new(),
            at: vec![prompt.to_owned()],
        }
    }

    /// Whether its keys are for a question and nothing else.
    pub fn answers(&self) -> bool {
        matches!(self, Request::Send { at, .. } if !at.is_empty())
    }

    /// Whether it answers the same question as `other`.
    pub fn answers_as(&self, other: &Request) -> bool {
        match (self, other) {
            (Request::Send { at: a, .. }, Request::Send { at: b, .. }) => !a.is_empty() && a == b,
            _ => false,
        }
    }

    /// Has keys that answer nothing stop before a question whose text holds `prompt`, too.
    pub fn stops_before(&mut self, prompt: &str) {
        if let Request::Send { guard, at, .. } = self
            && at.is_empty()
        {
            guard.push(prompt.to_owned());
        }
    }

    /// `turns` waits, then `keys`: how a copy comes to other dice than its game's.
    pub fn after(turns: u16, keys: impl Into<String>) -> Request {
        let repeat = (turns > 0).then(|| Repeat {
            keys: WAIT.to_owned(),
            times: turns,
        });
        Request::Send {
            keys: keys.into(),
            repeat,
            guard: vec![PRICE.to_owned()],
            at: Vec::new(),
        }
    }

    /// `turns` searches for a door or a passage hidden beside the hero, which no [`WAIT`] finds.
    pub fn search(turns: u16) -> Request {
        Request::Send {
            keys: SEARCH.to_owned(),
            repeat: (turns > 1).then(|| Repeat {
                keys: SEARCH.to_owned(),
                times: turns - 1,
            }),
            guard: vec![PRICE.to_owned()],
            at: Vec::new(),
        }
    }

    pub fn go(target: Square) -> Request {
        Request::Go {
            target,
            ground: Ground::Dry,
            near: None,
            avoid: Vec::new(),
        }
    }

    /// As the reader takes it, with a farlook at each monster after it.
    pub fn looking(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// As the reader takes it, with no farlook at any monster after it: the view names them.
    pub fn json(&self) -> String {
        let json = self.looking();
        format!(r#"{},"names":false}}"#, json.strip_suffix('}').unwrap_or(&json))
    }
}
