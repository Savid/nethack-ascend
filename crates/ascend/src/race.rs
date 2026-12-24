//! A whole attempt at a game: the engine and the rules, over copies of it on this machine, in real time.

use std::fs::File;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use engine::config::Config;
use engine::log::{Row, Sink, Unfinished, lines};
use engine::{Engine, Phase, World};
use nethack::ruleset::Ruleset;
use nethack::state::State;
use serde_json::json;
use tokio::signal::unix::{SignalKind, signal};

use crate::attach::Theirs;
use crate::farm::{Farm, Shown, image};
use crate::note::Note;
use crate::session::Session;
use crate::{game, own};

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
    /// Whether the record gets a save of each kept moment.
    pub saves: bool,
    /// What the rules knew of the game where it is one played on from a record.
    pub from: Option<State>,
    /// What is to be told of it if it is not won.
    pub note: Arc<Note>,
}

/// The record of the attempt: a file of its events, in `dir`, and the note.
struct Record {
    note: Arc<Note>,
    events: Option<Mutex<File>>,
}

#[async_trait]
impl Sink for Record {
    async fn ship(&self, rows: &[Row]) -> std::result::Result<(), String> {
        self.note.hears(rows);
        if let Some(file) = &self.events {
            let [_, events] = lines(rows);
            let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
            file.write_all(events.as_bytes()).map_err(|e| e.to_string())?;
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

/// Plays it, and gives back the game that won as it stood before its last keys, with those keys. Else says why none did.
pub fn play(race: Race) -> Result<(Session, Vec<u8>)> {
    game::open_files()?;
    // The games share this machine's cores, and so many threads and no more serve them.
    let threads = 2 * std::thread::available_parallelism()?.get();
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    let runtime = runtime.enable_all().max_blocking_threads(threads).build()?;
    runtime.block_on(run(race))
}

async fn run(race: Race) -> Result<(Session, Vec<u8>)> {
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
    let config = race.config()?;
    let mut rules = nethack::race::Race::new(image(), race.theirs.hero.clone(), false, race.ruleset);
    rules.from = race.from;
    let record = Arc::new(Record {
        note: race.note.clone(),
        events: file("events.jsonl")?.map(Mutex::new),
    });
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
    let farm = Farm::new(race.theirs, race.places, race.shown, race.note, race.saves);
    let world = World {
        vms: Arc::new(farm.clone()),
        sink: record,
        watch,
    };
    let engine = Engine::open(world, "ascend").await.map_err(Error::other)?;
    let (run, mut done) = engine.start(config, rules).map_err(Error::other)?;
    let (mut told, mut closed) = (signal(SignalKind::terminate())?, signal(SignalKind::hangup())?);
    let mut keys = signal(SignalKind::interrupt())?;
    own::hold(libc::SIG_UNBLOCK);
    let why = tokio::select! {
        ended = &mut done => {
            ended.map_err(Error::other)?;
            None
        }
        _ = keys.recv() => Some("Ctrl-C"),
        _ = told.recv() => Some("told to end"),
        _ = closed.recv() => Some("its terminal is closed"),
    };
    if let Some(why) = why {
        run.stop(why);
        let ended = tokio::time::timeout(Duration::from_secs(60), done);
        ended.await.map_err(Error::other)?.map_err(Error::other)?;
    }
    farm.won().ok_or_else(|| {
        // Whoever ended it knows why.
        let kind = why.map_or(ErrorKind::Other, |_| ErrorKind::Interrupted);
        let why = match run.phase() {
            Phase::Stopped(by) if by == "deadline" => "its time was up, and another try may well win".to_owned(),
            Phase::Stopped(by) => by,
            _ => "the run did not end".to_owned(),
        };
        Error::new(kind, why)
    })
}
