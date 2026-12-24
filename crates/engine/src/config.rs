//! What a run plays and within what bounds, read from JSON as each run starts. Fields it does not know are passed over.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

/// The most plans one round forks a game for.
pub const ROUND: usize = 8;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub app: String,
    /// Who plays each seat, as readers are told of it.
    pub players: Vec<String>,
    #[serde(deserialize_with = "duration")]
    pub deadline: Duration,
    /// Whether another run starts by itself once one is over.
    #[serde(default)]
    pub repeat: bool,
    /// How long after. Readers have caught up with the last run by then.
    #[serde(default = "minute", deserialize_with = "duration")]
    pub repeat_after: Duration,
    pub pools: Pools,
    #[serde(default)]
    pub forks: Forks,
    #[serde(default)]
    pub sets: Sets,
    /// Whether the seats keep one hero between them until the rules have them part, each with the same game on a host of its own.
    #[serde(default)]
    pub together: bool,
    /// Each app's own section.
    #[serde(default)]
    apps: BTreeMap<String, Value>,
}

fn minute() -> Duration {
    Duration::from_secs(60)
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Pools {
    pub run: Pool,
    pub seat: Pool,
}

/// The most VMs held at once: games, forks included, and copies.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Pool {
    pub vms: usize,
    pub copies: usize,
}

/// How a set of copies is asked for. A service may keep some VMs ready on each host, and a fork that waits for one that is not
/// takes ten times as long. On one a fork of 16 took 336 ms and one of 31 took 935 ms, and more than 4 at once gained nothing.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sets {
    /// The most copies one fork makes.
    pub fork: usize,
    /// How many forks a seat has under way at once.
    pub at_once: usize,
}

impl Default for Sets {
    fn default() -> Self {
        Self { fork: 16, at_once: 4 }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Forks {
    /// How many game turns a fork plays past its line's.
    turns: Option<i64>,
    /// How many calls it makes.
    pub calls: Option<u64>,
    #[serde(deserialize_with = "some_duration")]
    play: Option<Duration>,
    pub plans: Vec<String>,
    /// How many forks a seat's game keeps playing.
    pub beam: usize,
}

impl Forks {
    pub fn turns(&self) -> i64 {
        self.turns.unwrap_or(200)
    }

    /// How long a fork plays.
    pub fn play(&self) -> Duration {
        self.play.unwrap_or(Duration::from_secs(1200))
    }
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, String> {
        let c: Self = serde_json::from_str(text).map_err(|e| e.to_string())?;
        if c.players.is_empty() || c.players.len() > 64 {
            return Err("a run has 1 to 64 players".into());
        }
        if c.deadline.is_zero() {
            return Err("a run needs a deadline".into());
        }
        if c.sets.fork == 0 || c.sets.at_once == 0 {
            return Err("sets need a fork of 1 copy at least, and one at once".into());
        }
        if c.pools.seat.vms == 0 || c.pools.run.vms < c.players.len() {
            return Err("the pools need room for each seat's game".into());
        }
        // A seat's forks may hold half its copies, so in a smaller pool they starve the other seats' own games: with 256 for six
        // seats of 96, half of those games' sets had fewer than 16.
        let copies = c.players.len() * c.pools.seat.copies;
        if c.pools.run.copies < copies {
            return Err(format!(
                "the run's pool needs every seat's copies: {copies}, not {}",
                c.pools.run.copies
            ));
        }
        if c.forks.plans.len() > ROUND {
            return Err(format!("a round forks for {ROUND} plans at most"));
        }
        Ok(c)
    }

    /// Whether a seat has room for more than its game.
    pub fn forking(&self) -> bool {
        self.pools.seat.vms > 1
    }

    /// The app's own section.
    pub fn section(&self) -> Value {
        self.apps.get(&self.app).cloned().unwrap_or_default()
    }

    /// The same, to settle what each run draws anew.
    pub fn section_mut(&mut self) -> &mut Value {
        self.apps.entry(self.app.clone()).or_default()
    }

    /// The config as readers see it, with no save or memo of the app's.
    pub fn public(&self) -> Value {
        let mut apps = self.apps.clone();
        for section in apps.values_mut().filter_map(Value::as_object_mut) {
            section.remove("saves");
            section.remove("memos");
        }
        json!({"app": self.app, "players": self.players, "apps": apps})
    }
}

/// A time such as `1h30m`.
fn duration<'de, D: Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
    let text = String::deserialize(d)?;
    let bad = || serde::de::Error::custom(format!("{text:?} is not a time such as 90m"));
    let mut left = text.as_str();
    let mut total = Duration::ZERO;
    while !left.is_empty() {
        let digits = left.find(|c: char| !c.is_ascii_digit() && c != '.').ok_or_else(bad)?;
        let unit = left[digits..]
            .find(|c: char| c.is_ascii_digit())
            .map_or(left.len(), |n| digits + n);
        let seconds = match &left[digits..unit] {
            "h" => 3600.0,
            "m" => 60.0,
            "s" => 1.0,
            "ms" => 0.001,
            _ => return Err(bad()),
        };
        total += Duration::from_secs_f64(left[..digits].parse::<f64>().map_err(|_| bad())? * seconds);
        left = &left[unit..];
    }
    Ok(total)
}

fn some_duration<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Duration>, D::Error> {
    duration(d).map(Some)
}
