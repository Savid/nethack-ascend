//! A run from its start to its end.

use std::sync::{Arc, Mutex};

use nethack::rules::Rules;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::config::Config;
use crate::log::{Log, Row};
use crate::opinion::hold_panics;
use crate::run::{Cx, Msg, Run};
use crate::vm::Fleet;
use crate::vms::Vms;
use crate::watch::Event;

/// The services a run is played on.
pub struct World {
    pub vms: Arc<dyn Vms>,
    /// Who keeps the record. The channel closes with the run's last row.
    pub log: mpsc::UnboundedSender<Row>,
    /// Who watches live, on a bounded channel. Nothing waits for them.
    pub watch: Option<mpsc::Sender<Event>>,
}

/// A run that plays, or has played.
pub struct Playing {
    stop: Box<dyn Fn(String) + Send + Sync>,
    done: JoinHandle<String>,
}

/// Starts a run. It is dropped with the runtime it was started on.
pub fn start<R: Rules>(world: World, mut config: Config, rules: R) -> Playing {
    hold_panics();
    let may_copy = rules.copies();
    if !may_copy {
        // Every copy takes a slot of these, and every fork a place beside its game. A point is refused as it is offered, and the run
        // ends with its game.
        (config.copies, config.games) = (0, 1);
    }
    let (began, over) = (Instant::now(), CancellationToken::new());
    let (fleet, bury) = Fleet::new(world.vms, config.copies, over.clone());
    let (post, inbox) = mpsc::unbounded_channel();
    let asks = post.downgrade();
    let cx = Arc::new(Cx {
        rules: Arc::new(rules),
        panics: Mutex::default(),
        config,
        copies: may_copy,
        watch: world.watch,
        fleet,
        began,
        over,
        post,
    });
    let run = Run::new(cx, Log::new(began, world.log));
    let done = tokio::spawn(async move {
        // The run's last VM is let go once every task of it is done.
        tokio::join!(run.play(inbox), bury).0
    });
    Playing {
        stop: Box::new(move |by| {
            if let Some(post) = asks.upgrade() {
                let _ = post.send(Msg::Stop { by });
            }
        }),
        done,
    }
}

impl Playing {
    pub fn stop(&self, by: &str) {
        (self.stop)(by.into());
    }

    /// Ends once nothing of it is left, and says who stopped it, or what. An error is the engine's own fault.
    pub async fn over(&mut self) -> Result<String, String> {
        (&mut self.done).await.map_err(|e| e.to_string())
    }
}
