//! Runs started, watched and stopped, one at a time. Nothing of a run outlives its process but what readers were told and what
//! it left where its VMs run: so opening the engine ends the run a crash cut short, and lets go of its VMs.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use jiff::Timestamp;
use nethack::rules::Rules;
use serde_json::{Value, json};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinHandle;
use tokio::time::{Instant, sleep};
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::log::{Log, Sink, Unfinished, ship};
use crate::opinion::hold_panics;
use crate::run::{Cx, Msg, Run};
use crate::vm::{Fleet, Homes, clear};
use crate::vms::{Labels, Vms};
use crate::watch::{Event, Watch};

/// How long a run with no end is watched before it is taken for dead. One that plays says something every 5 s ([`Log::beat`]), but
/// the log may take a minute to write it.
const WATCH: Duration = Duration::from_secs(90);

/// The services a run is played on.
#[derive(Clone)]
pub struct World {
    pub vms: Arc<dyn Vms>,
    pub sink: Arc<dyn Sink>,
    /// Who watches a run live, on a bounded channel. Nothing waits for them.
    pub watch: Option<mpsc::Sender<Event>>,
}

pub struct Engine {
    world: World,
    namespace: String,
}

/// A run that plays, or has played.
#[derive(Clone)]
pub struct Playing {
    pub id: String,
    pub app: String,
    pub started: Timestamp,
    pub deadline: Timestamp,
    /// The config as readers see it.
    pub config: Arc<Value>,
    asks: Arc<dyn Fn(Ask) + Send + Sync>,
    phase: watch::Receiver<Phase>,
}

/// What a run is stopped by when its game image is no good.
pub(crate) const UNFIT: &str = "its game image cannot be played";

/// How far a run is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Live,
    /// By whom, or what.
    Stopping(String),
    /// Nothing of it is left but what readers were told.
    Stopped(String),
}

enum Ask {
    Show(tokio::sync::oneshot::Sender<Value>),
    Stop(String),
}

impl Engine {
    /// `namespace` begins the name of all it makes. No other engine alive may have it, which this one refuses to open beside.
    pub async fn open(world: World, namespace: &str) -> Result<Self, String> {
        let engine = Self::at(world, namespace)?;
        engine.ours().await?;
        let left = engine.dead(None).await?;
        engine.sweep(None).await;
        engine.close(left).await;
        Ok(engine)
    }

    /// Ends one run that its process left, and lets go of what it had, for when no other is to be started in its place.
    pub async fn end(world: World, namespace: &str, run: &str) -> Result<(), String> {
        let engine = Self::at(world, namespace)?;
        if !engine.world.sink.knows(run).await? {
            return Err(format!(
                "this log knows no run {run}: is it the one its engine writes to?"
            ));
        }
        let left = engine.dead(Some(run)).await?;
        engine.sweep(Some(run)).await;
        engine.close(left).await;
        Ok(())
    }

    /// The runs whose end no reader was told, among them one that plays.
    pub(crate) async fn unfinished(&self) -> Result<Vec<Unfinished>, String> {
        self.world.sink.unfinished(&self.namespace).await
    }

    /// Says the end of runs of this process that could not say it themselves, as the log was away too long. None may play.
    pub(crate) async fn settle(&self, left: Vec<Unfinished>) -> Result<(), String> {
        if left.is_empty() {
            return Ok(());
        }
        let ours: Vec<String> = left.iter().map(|run| run.owner.clone()).collect();
        self.close(left).await;
        match self.unfinished().await?.iter().find(|run| ours.contains(&run.owner)) {
            Some(run) => Err(format!("the end of {} could not be written", run.owner)),
            None => Ok(()),
        }
    }

    fn at(world: World, namespace: &str) -> Result<Self, String> {
        let safe = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
        let begins = namespace.starts_with(|c: char| c.is_ascii_lowercase());
        if !begins || namespace.len() > 16 || !namespace.chars().all(safe) {
            return Err(format!(
                "the namespace {namespace:?} is not 1 to 16 lowercase letters and digits that begin with a letter"
            ));
        }
        hold_panics();
        Ok(Self {
            world,
            namespace: namespace.into(),
        })
    }

    /// An error when the namespace holds VMs of a run that this log knows nothing of. That run may well play, with another log, and
    /// nothing here could tell.
    async fn ours(&self) -> Result<(), String> {
        let mut listed = Err(String::new());
        for wait in [0, 1, 5] {
            sleep(Duration::from_secs(wait)).await;
            listed = self.world.vms.list(&self.labels()).await.map_err(|e| e.to_string());
            if listed.is_ok() {
                break;
            }
        }
        let listed = listed.map_err(|e| format!("the VMs of the namespace were not listed: {e}"))?;
        let runs: BTreeSet<String> = listed.into_iter().map(|(_, run)| run).collect();
        for run in runs {
            if !self.world.sink.knows(&run).await? {
                return Err(format!(
                    "the namespace {0:?} holds VMs of {run:?}, a run this log knows nothing of: is it the one that run's \
                     engine writes to? Nothing was deleted. If that log was wiped: use another namespace, or delete the VMs \
                     labelled namespace={0} and engine=rust, or wait two hours for them to expire",
                    self.namespace
                ));
            }
        }
        Ok(())
    }

    /// The runs a crash cut short, or only `run` where it is one. An error when another engine still plays one: sweeping its VMs
    /// would end its race.
    async fn dead(&self, run: Option<&str>) -> Result<Vec<Unfinished>, String> {
        let unfinished = async || {
            let mut runs = self.world.sink.unfinished(&self.namespace).await?;
            runs.retain(|left| run.is_none_or(|run| run == left.owner));
            Ok::<_, String>(runs)
        };
        let before = unfinished().await?;
        if before.is_empty() {
            return Ok(before);
        }
        sleep(WATCH).await;
        let left = unfinished().await?;
        let seq = |run: &Unfinished| before.iter().find(|r| r.owner == run.owner).map_or(0, |r| r.seq);
        match left.iter().find(|run| run.seq > seq(run)) {
            Some(run) => Err(format!(
                "another engine is playing {} in the namespace {:?}, and its VMs are in use: stop it first, or give this \
                 one a namespace of its own",
                run.owner, self.namespace
            )),
            None => Ok(left),
        }
    }

    /// Lets go of every VM a crash left, or only those of `run`. Its points' snapshots expire by themselves.
    async fn sweep(&self, run: Option<&str>) {
        let mut labels = self.labels();
        labels.extend(run.map(|run| ("owner", run.to_owned())));
        let vms = clear(&*self.world.vms, &labels, false).await;
        // What is left expires with its lease, and a race plays beside it.
        if let Err(left) = vms {
            tracing::error!(left, "a crash's VMs were not all deleted");
        }
    }

    /// Says the end of each run that was cut short, so that its readers close it.
    async fn close(&self, left: Vec<Unfinished>) {
        for run in left {
            tracing::warn!(run = run.owner, events = run.seq, "ending a run that was cut short");
            let (out, rows) = mpsc::unbounded_channel();
            let won = run.games.iter().any(|game| game.row.contains(r#""outcome":"won: "#));
            let by = |said: &Value| match said.as_str() {
                _ if won => "a game ascended".to_owned(),
                Some(by) if !by.is_empty() => by.to_owned(),
                _ => "crash".to_owned(),
            };
            let mut log = Log::new(run.owner, run.seq, out);
            let parse = |row: &str| serde_json::from_str(row).unwrap_or_else(|_| json!({}));
            for game in run.games {
                let mut row: Value = parse(&game.row);
                if row["state"] != "ended" {
                    row["state"] = "ended".into();
                    if row["end"].is_null() {
                        row["end"] = json!({"outcome": "the owner stopped", "reason": "crash", "died": false});
                    }
                    log.record("unit", game.seat, &game.unit, &row);
                }
            }
            let mut row: Value = parse(&run.owner_row);
            (row["state"], row["stopReason"]) = ("stopped".into(), by(&row["stopReason"]).into());
            log.record("owner", 0, "", &row);
            if let Some(row) = &run.run_row {
                let mut row: Value = parse(row);
                (row["state"], row["stoppedBy"]) = ("stopped".into(), by(&row["stoppedBy"]).into());
                log.record("run", 0, "", &row);
            }
            drop(log);
            let over = CancellationToken::new();
            over.cancel();
            ship(self.world.sink.clone(), rows, over.clone(), over).await;
        }
    }

    fn labels(&self) -> Labels {
        Labels::from([("namespace", self.namespace.clone()), ("engine", "rust".into())])
    }

    /// Starts a run. The caller keeps to one at a time, and dies with it: the task ends with an error when the run's own code
    /// failed, and only a new process ends such a run.
    pub fn start<R: Rules>(&self, mut config: Config, rules: R) -> Result<(Playing, JoinHandle<()>), String> {
        let may_copy = rules.copies();
        if !may_copy {
            if config.players.len() > 1 {
                return Err("rules that make no copies play one seat: the others would go on from its points".into());
            }
            // Every copy takes a slot of these, and every fork a place beside its game. A point is refused as it is offered, and
            // the run ends with its game.
            (config.pools.run.copies, config.pools.seat.copies, config.pools.seat.vms) = (0, 0, 1);
        }
        let id = format!("run_{:08x}", rand::random::<u32>());
        let (started, began) = (Timestamp::now(), Instant::now());
        let mut labels = self.labels();
        labels.insert("owner", id.clone());
        let (copies, over) = (config.pools.run.copies, CancellationToken::new());
        let known = CancellationToken::new();
        let (fleet, bury) = Fleet::new(
            self.world.vms.clone(),
            rules.image().clone(),
            labels,
            copies,
            config.sets,
            over.clone(),
        );
        let (post, inbox) = mpsc::unbounded_channel();
        let (say, phase) = watch::channel(Phase::Live);
        let say = Arc::new(say);
        let playing = Playing {
            id: id.clone(),
            app: config.app.clone(),
            started,
            deadline: started + config.deadline,
            config: Arc::new(config.public()),
            asks: {
                let post = post.downgrade();
                Arc::new(move |ask| {
                    let Some(post) = post.upgrade() else { return };
                    let _ = post.send(match ask {
                        Ask::Show(reply) => Msg::Show { reply },
                        Ask::Stop(by) => Msg::Stop { by },
                    });
                })
            },
            phase,
        };
        let cx = Arc::new(Cx {
            rules: Arc::new(rules),
            panics: Mutex::default(),
            config,
            copies: may_copy,
            watch: Watch::new(self.world.watch.clone(), began),
            fleet,
            homes: Homes::default(),
            unfit: Mutex::new(Some(0)),
            namespace: self.namespace.clone(),
            run: id.clone(),
            began,
            over: over.clone(),
            known: known.clone(),
            post,
        });
        let (out, rows) = mpsc::unbounded_channel();
        let run = Run::new(cx, Log::new(id, 0, out), say.clone());
        let sink = self.world.sink.clone();
        let all = tokio::spawn(async move {
            // The run's last VM is let go, and its last row written, once every task of it is done.
            let (by, (), ()) = tokio::join!(run.play(inbox), bury, ship(sink, rows, over, known));
            say.send_replace(Phase::Stopped(by));
        });
        Ok((playing, all))
    }
}

impl Playing {
    pub fn phase(&self) -> Phase {
        self.phase.borrow().clone()
    }

    /// Ends once nothing of it is left.
    pub async fn over(&self) {
        let over = |phase: &Phase| matches!(phase, Phase::Stopped(_));
        let _ = self.phase.clone().wait_for(over).await;
    }

    pub fn stop(&self, by: &str) {
        (self.asks)(Ask::Stop(by.into()));
    }

    /// Its games and pools now; none once it is over.
    pub async fn show(&self) -> Option<Value> {
        let (reply, shown) = tokio::sync::oneshot::channel();
        (self.asks)(Ask::Show(reply));
        shown.await.ok()
    }
}
