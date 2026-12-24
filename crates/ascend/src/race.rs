//! A whole attempt at a game: the engine and the rules, over copies of it on this machine, in real time.

use std::fs::File;
use std::io::{Error, Result, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use engine::config::Config;
use engine::log::{Body, Row, Sink, Unfinished, lines};
use engine::{Engine, World};
use nethack::ruleset::Ruleset;
use serde_json::json;

use crate::attach::Theirs;
use crate::farm::{Farm, Shown, image};
use crate::game;
use crate::session::Session;

pub struct Race {
    /// Where the record goes, if anywhere.
    pub dir: Option<PathBuf>,
    pub minutes: usize,
    /// How many copies there may be at once.
    pub copies: usize,
    /// How many of them play at once.
    pub places: usize,
    /// The game that is to be won.
    pub theirs: Arc<Theirs>,
    pub ruleset: &'static Ruleset,
    /// Who is shown it.
    pub shown: Shown,
}

/// The record of the attempt: a file of its events, in `dir`.
struct Record {
    events: Option<Mutex<File>>,
    won: tokio::sync::Notify,
}

#[async_trait]
impl Sink for Record {
    async fn ship(&self, rows: &[Row]) -> std::result::Result<(), String> {
        if let Some(file) = &self.events {
            let [_, events] = lines(rows);
            let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
            file.write_all(events.as_bytes()).map_err(|e| e.to_string())?;
        }
        let won = |row: &Row| matches!(&row.body, Body::Event { row, .. } if row.contains("\"won: "));
        if rows.iter().any(won) {
            self.won.notify_one();
        }
        Ok(())
    }

    async fn knows(&self, _: &str) -> std::result::Result<bool, String> {
        Ok(true)
    }

    async fn unfinished(&self, _: &str) -> std::result::Result<Vec<Unfinished>, String> {
        Ok(Vec::new())
    }
}

impl Race {
    fn config(&self) -> Result<Config> {
        let copies = self.copies;
        let config = json!({
            "app": "nethack",
            "players": ["player"],
            "deadline": format!("{}m", self.minutes),
            "pools": {"run": {"vms": 32, "copies": copies}, "seat": {"vms": 8, "copies": copies}},
            "forks": {"turns": 400, "play": "20m", "beam": 3, "calls": 20},
        });
        Config::parse(&config.to_string()).map_err(Error::other)
    }
}

/// Plays it, and gives back the game that won as it stood before its last keys, with those keys.
pub fn play(race: Race) -> Result<Option<(Session, Vec<u8>)>> {
    game::open_files()?;
    // The games share this machine's cores, and so many threads and no more serve them.
    let threads = 2 * std::thread::available_parallelism()?.get();
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    let runtime = runtime.enable_all().max_blocking_threads(threads).build()?;
    runtime.block_on(run(race))
}

async fn run(race: Race) -> Result<Option<(Session, Vec<u8>)>> {
    let file = |name: &str| race.dir.as_ref().map(|dir| File::create(dir.join(name))).transpose();
    if let Some(dir) = &race.dir {
        std::fs::create_dir_all(dir)?;
    }
    if let Some(log) = file("engine.log")? {
        tracing_subscriber::fmt()
            .with_writer(Mutex::new(log))
            .with_ansi(false)
            .with_env_filter("info,engine=debug,ascend=debug")
            .init();
    }
    let rules = nethack::race::Race::new(image(), race.theirs.hero.clone(), false, race.ruleset);
    let record = Arc::new(Record {
        events: file("events.jsonl")?.map(Mutex::new),
        won: tokio::sync::Notify::new(),
    });
    let config = race.config()?;
    let watch = match &race.shown {
        Shown::Plain(_) => None,
        Shown::Watch(teller) => {
            const ROOM: usize = 1024;
            let (teller, (to, mut told)) = (teller.clone(), tokio::sync::mpsc::channel(ROOM));
            tokio::spawn(async move {
                while let Some(event) = told.recv().await {
                    teller.engine(event);
                }
            });
            Some(to)
        }
    };
    let farm = Farm::new(race.theirs, race.places, race.shown);
    let world = World {
        vms: Arc::new(farm.clone()),
        sink: record.clone(),
        watch,
    };
    let engine = Engine::open(world, "ascend").await.map_err(Error::other)?;
    let (run, mut done) = engine.start(config, rules).map_err(Error::other)?;
    tokio::select! {
        ended = &mut done => return ended.map(|()| farm.won()).map_err(Error::other),
        () = record.won.notified() => run.stop("a win"),
        _ = tokio::signal::ctrl_c() => run.stop("request"),
    }
    tokio::time::timeout(Duration::from_secs(60), done)
        .await
        .map_err(Error::other)?
        .map_err(Error::other)?;
    Ok(farm.won())
}
