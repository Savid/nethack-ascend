//! One race after another: started by hand or by itself, held, and let end before the process does.

use std::time::Duration;

use nethack::rules::Rules;
use tokio::sync::Mutex;
use tokio::time::{Instant, sleep, timeout};

use crate::config::Config;
use crate::engine::{Engine, Phase, Playing, UNFIT};

/// How long after a start that failed the next is tried.
const BROKEN: Duration = Duration::from_secs(60);

/// How long the log may still write rows whose sender gave up on them. A run closed before they land has two ends.
const LANDS: Duration = Duration::from_secs(180);

/// The roster as it stands now, and the rules for games of a hero it is asked for.
type Roster<R> = dyn Fn(Option<&str>) -> Result<(Config, R), String> + Send + Sync;

pub struct Races<R> {
    engine: Engine,
    roster: Box<Roster<R>>,
    runs: Mutex<Runs>,
}

#[derive(Default)]
struct Runs {
    played: Vec<Playing>,
    /// Whether somebody stopped the last one, and has started none since.
    stopped: bool,
    /// Whether the process stops, and none starts at all.
    closed: bool,
}

impl Runs {
    fn live(&self) -> bool {
        let last = self.played.last();
        last.is_some_and(|run| !matches!(run.phase(), Phase::Stopped(_)))
    }

    /// Whether none starts by itself until somebody starts one. The next would fail as the last did where the game image is no good.
    fn held(&self) -> bool {
        let unfit = |run: &Playing| matches!(run.phase(), Phase::Stopping(by) | Phase::Stopped(by) if by == UNFIT);
        self.stopped || self.played.last().is_some_and(unfit)
    }
}

/// Why no run started.
pub enum Refused {
    /// One plays, or the process stops.
    Busy,
    /// The roster is no good, or lists no such hero.
    Roster(String),
}

impl<R: Rules> Races<R> {
    pub fn new(
        engine: Engine,
        roster: impl Fn(Option<&str>) -> Result<(Config, R), String> + Send + Sync + 'static,
    ) -> Self {
        Self {
            engine,
            roster: Box::new(roster),
            runs: Mutex::default(),
        }
    }

    /// Those this process has played.
    pub async fn all(&self) -> Vec<Playing> {
        self.runs.lock().await.played.clone()
    }

    /// Starts a run of `hero`, or of any the roster lists.
    pub async fn start(&self, hero: Option<&str>) -> Result<Playing, Refused> {
        self.begin(&mut *self.runs.lock().await, hero)
    }

    fn begin(&self, runs: &mut Runs, hero: Option<&str>) -> Result<Playing, Refused> {
        if runs.live() || runs.closed {
            return Err(Refused::Busy);
        }
        let (config, rules) = (self.roster)(hero).map_err(Refused::Roster)?;
        let (run, done) = self.engine.start(config, rules).map_err(Refused::Roster)?;
        tokio::spawn(async move {
            if let Err(e) = done.await {
                // The next process ends the run and lets go of its VMs, as after any crash.
                tracing::error!(error = %e, "the run's own task failed");
                std::process::exit(1);
            }
        });
        tracing::info!(run = run.id, "a run starts");
        runs.stopped = false;
        runs.played.push(run.clone());
        Ok(run)
    }

    /// Stops a run by request. After the last one, over or not, none starts by itself until somebody starts one, if that is to `hold`
    /// the races. Answers whether they are held now, which a stop before may have done. None for a run it does not know.
    pub async fn stop(&self, id: &str, hold: bool) -> Option<bool> {
        let mut runs = self.runs.lock().await;
        let at = runs.played.iter().position(|run| run.id == id)?;
        if hold && at + 1 == runs.played.len() {
            runs.stopped = true;
            tracing::info!(
                run = id,
                "no race starts by itself after this stop until somebody starts one"
            );
        }
        runs.played[at].stop("request");
        Some(runs.held())
    }

    /// Sees that readers are told the end of each run, and starts one whenever none has played for the roster's `repeatAfter`,
    /// while it repeats and nobody holds it.
    pub async fn repeat(&self) {
        let (mut idle, mut played, mut told) = (Instant::now(), 0, false);
        loop {
            sleep(Duration::from_secs(1)).await;
            let waits = {
                let runs = self.runs.lock().await;
                if runs.closed {
                    return;
                }
                // One may have begun and ended since the last look.
                if runs.live() || runs.played.len() > played {
                    (idle, played, told) = (Instant::now(), runs.played.len(), false);
                }
                runs.live()
            };
            if waits {
                continue;
            }
            if !told {
                if let Err(why) = self.tell(played).await {
                    tracing::error!(why, "readers were not told the end of a run");
                    sleep(BROKEN).await;
                    continue;
                }
                told = true;
            }
            if let Err(why) = self.next(idle, played).await {
                tracing::error!(why, "the next run did not start");
                sleep(BROKEN).await;
            }
        }
    }

    /// Says the end of runs that could not say it themselves, once `played` have.
    async fn tell(&self, played: usize) -> Result<(), String> {
        let mut left = self.engine.unfinished().await?;
        if !left.is_empty() {
            sleep(LANDS).await;
            left = self.engine.unfinished().await?;
        }
        // One that somebody started meanwhile is among them, and may play.
        if self.runs.lock().await.played.len() > played {
            return Ok(());
        }
        self.engine.settle(left).await
    }

    /// Starts the run after the `played`, if it is due.
    async fn next(&self, idle: Instant, played: usize) -> Result<(), String> {
        let mut runs = self.runs.lock().await;
        if runs.held() || runs.played.len() > played {
            return Ok(());
        }
        let (config, _) = (self.roster)(None)?;
        if !config.repeat || idle.elapsed() < config.repeat_after {
            return Ok(());
        }
        match self.begin(&mut runs, None) {
            Ok(_) | Err(Refused::Busy) => Ok(()),
            Err(Refused::Roster(why)) => Err(why),
        }
    }

    /// Starts no more runs. The one that plays may end by itself for as long as `patience`, and is then stopped. Returns once
    /// nothing of it is left.
    pub async fn close(&self, patience: Duration) {
        let last = {
            let mut runs = self.runs.lock().await;
            runs.closed = true;
            runs.played.last().cloned()
        };
        let Some(run) = last else { return };
        tracing::info!(
            run = run.id,
            seconds = patience.as_secs(),
            "this process stops once its run is over"
        );
        if timeout(patience, run.over()).await.is_err() {
            run.stop("shutdown");
            run.over().await;
        }
    }
}
