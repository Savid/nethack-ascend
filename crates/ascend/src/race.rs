//! A whole attempt at a game: the engine and the rules, over copies of it on this machine, in real time.

use std::fs::File;
use std::io::{Error, ErrorKind, Result, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use engine::World;
use engine::config::{Config, Forks};
use engine::log::Row;
use nethack::conduct::Conducts;
use nethack::rules::Image;
use nethack::ruleset::Ruleset;
use nethack::state::State;
use serde_json::json;
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc::UnboundedReceiver;
use tracing::Level;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::prelude::*;

use crate::attach::Theirs;
use crate::farm::{Farm, Shown};
use crate::game::Games;
use crate::note::Note;
use crate::own;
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
    /// What the hero does without, by that and beside it.
    pub sworn: Conducts,
    /// Who is shown it.
    pub shown: Shown,
    /// Whether the record gets a save of each kept moment.
    pub saves: bool,
    /// What the rules knew of the game where it is one played on from a record.
    pub from: Option<State>,
    /// What is to be told of it if it is not won.
    pub note: Arc<Note>,
}

/// Keeps the record of the attempt till it is over: the note, and a file of its events where there is one.
async fn keeps(mut rows: UnboundedReceiver<Row>, note: Arc<Note>, mut events: Option<File>) {
    while let Some(row) = rows.recv().await {
        note.hears(&row);
        let Some(file) = &mut events else { continue };
        let line = json!({"at": row.at.as_secs_f64(), "kind": row.kind, "unit": row.unit, "seated": row.seated, "row": row.row});
        // A disk that is full ends the record, and not the game.
        if let Err(e) = writeln!(file, "{line}") {
            tracing::error!(error = %e, "the record ends here");
            events = None;
        }
    }
}

/// Plays it, and gives back the game that won as it stood before its last keys, with those keys. Else says why none did.
pub fn play(race: Race) -> Result<(Session, Vec<u8>)> {
    // The games share this machine's cores, and so many threads and no more serve them. A copy plays on the thread of its rules, and there
    // are as many beside those.
    let cores = std::thread::available_parallelism()?.get();
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    let runtime = runtime.enable_all().worker_threads(cores + race.places);
    let runtime = runtime.max_blocking_threads(2 * cores).build()?;
    runtime.block_on(run(race))
}

/// Waits until somebody deletes the games' files, without which none can be copied or win.
async fn emptied() -> Error {
    loop {
        if let Err(why) = Games::stand() {
            return why;
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

async fn run(race: Race) -> Result<(Session, Vec<u8>)> {
    let file = |name: &str| race.dir.as_ref().map(|dir| File::create(dir.join(name))).transpose();
    if let Some(log) = file("engine.log")? {
        let most = Targets::new().with_default(Level::INFO);
        let most = most.with_targets([("engine", Level::DEBUG), ("ascend", Level::DEBUG)]);
        let lines = tracing_subscriber::fmt::layer()
            .with_writer(Mutex::new(log))
            .with_ansi(false);
        tracing_subscriber::registry().with(lines).with(most).init();
    }
    let mut rules = nethack::race::Race::new(no_image(), race.theirs.hero.clone(), race.ruleset, race.sworn);
    rules.from = race.from;
    let cpus = std::thread::available_parallelism()?.get();
    rules.threads = race.places.min(cpus) as u32;
    let (log, rows) = tokio::sync::mpsc::unbounded_channel();
    let record = tokio::spawn(keeps(rows, race.note.clone(), file("events.jsonl")?));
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
    let note = race.note.clone();
    let farm = Farm::new(race.theirs, race.places, race.shown, race.note, race.saves);
    let world = World {
        vms: Arc::new(farm.clone()),
        log,
        watch,
    };
    let config = Config {
        deadline: Duration::from_secs(60 * race.minutes as u64),
        games: 8,
        copies: race.copies,
        forks: Forks {
            beam: 3,
            turns: 400,
            calls: 20,
            play: Duration::from_secs(20 * 60),
        },
    };
    let mut run = engine::start(world, config, rules);
    let (mut told, mut closed) = (signal(SignalKind::terminate())?, signal(SignalKind::hangup())?);
    let mut keys = signal(SignalKind::interrupt())?;
    own::hold(libc::SIG_UNBLOCK);
    let why = tokio::select! {
        by = run.over() => Error::other(match by.map_err(Error::other)?.as_str() {
            // Nor may it promise much where the hero finds its gear: few whole games are won so.
            "deadline" if note.refused().is_some() || race.ruleset.finds_gear => "its time was up",
            "deadline" => "its time was up, and another try may well win",
            by => by,
        }),
        _ = keys.recv() => Error::new(ErrorKind::Interrupted, "Ctrl-C"),
        _ = told.recv() => Error::new(ErrorKind::Interrupted, "told to end"),
        _ = closed.recv() => Error::new(ErrorKind::Interrupted, "its terminal is closed"),
        why = emptied() => why,
    };
    if why.kind() != ErrorKind::Other {
        run.stop(&why.to_string());
        let ended = tokio::time::timeout(Duration::from_secs(60), run.over());
        ended.await.map_err(Error::other)?.map_err(Error::other)?;
    }
    record.await.map_err(Error::other)?;
    farm.won().ok_or(why)
}

/// The rules ask for what starts a game elsewhere. Here all are copies of one that somebody started.
fn no_image() -> Image {
    Image {
        snapshot: String::new(),
        start: Vec::new(),
        app: Vec::new(),
        after_fork: Vec::new(),
        save: Vec::new(),
        stop: Vec::new(),
        feed: String::new(),
        port: 0,
    }
}
