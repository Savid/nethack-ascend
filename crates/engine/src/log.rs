//! What readers are told of a run: its events, each numbered from 1 with no gap, and its games' feeds, sent in the order they
//! came.

use std::fmt::Write;
use std::time::Duration;

use async_trait::async_trait;
use jiff::Timestamp;
use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Where the rows go: files, a database, or a test's memory.
#[async_trait]
pub trait Sink: Send + Sync + 'static {
    /// Writes rows so that a reader who sees an event sees every row before it. Sending the same rows again changes nothing.
    async fn ship(&self, rows: &[Row]) -> Result<(), String>;
    /// The runs of `namespace` with no end, which a crash leaves.
    async fn unfinished(&self, namespace: &str) -> Result<Vec<Unfinished>, String>;
    /// Whether it holds anything of a run.
    async fn knows(&self, run: &str) -> Result<bool, String>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub owner: String,
    /// The game it tells of; empty for the run itself.
    pub unit: String,
    pub at: Timestamp,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Event {
        seq: u64,
        kind: &'static str,
        seat: u16,
        row: String,
    },
    Feed {
        n: u64,
        row: String,
    },
}

/// A run whose process died, as its events left it.
#[derive(Clone, Debug, Default)]
pub struct Unfinished {
    pub owner: String,
    pub seq: u64,
    /// The rows of its last `owner` and `run` events.
    pub owner_row: String,
    pub run_row: Option<String>,
    pub games: Vec<LastGame>,
}

/// A game's last `unit` event.
#[derive(Clone, Debug)]
pub struct LastGame {
    pub unit: String,
    pub seat: u16,
    pub row: String,
}

/// The longest a run is silent.
const BEAT: Duration = Duration::from_secs(5);

pub struct Log {
    owner: String,
    seq: u64,
    /// When the last event was.
    last: Instant,
    out: mpsc::UnboundedSender<Row>,
}

impl Log {
    /// Goes on from event `seq` of `owner`.
    pub fn new(owner: String, seq: u64, out: mpsc::UnboundedSender<Row>) -> Self {
        let last = Instant::now();
        Self { owner, seq, last, out }
    }

    /// Every change of a run passes here.
    pub fn record(&mut self, kind: &'static str, seat: u16, unit: &str, row: &impl Serialize) {
        self.seq += 1;
        self.last = Instant::now();
        let row = serde_json::to_string(row).unwrap_or_else(|e| {
            tracing::error!(kind, error = %e, "an event's row is not JSON");
            "{}".into()
        });
        self.send(
            unit,
            Body::Event {
                seq: self.seq,
                kind,
                seat,
                row,
            },
        );
    }

    /// Says that the run goes on when nothing else has: one with no end and no news is taken for a crash's.
    pub fn beat(&mut self) {
        if self.last.elapsed() >= BEAT {
            self.record("alive", 0, "", &serde_json::Map::new());
        }
    }

    pub fn feed(&self, unit: &str, first: u64, rows: Vec<String>) {
        for (n, row) in (first..).zip(rows) {
            self.send(unit, Body::Feed { n, row });
        }
    }

    fn send(&self, unit: &str, body: Body) {
        // The other end stays until every sender is gone.
        let _ = self.out.send(Row {
            owner: self.owner.clone(),
            unit: unit.into(),
            at: Timestamp::now(),
            body,
        });
    }
}

const BATCH: usize = 20_000;
/// A database merges what it is sent, so it is sent little by little no faster than this. Readers look every 2 s.
const EVERY: Duration = Duration::from_millis(500);

/// How long a sink that is away holds up the end of a run.
const LAST: Duration = Duration::from_secs(60);

/// Ships rows until the last sender is gone and every row is written, however long the sink is away. Once the run is `over` it
/// has a minute more. `known` is cancelled once the first of them are written.
pub async fn ship(
    sink: std::sync::Arc<dyn Sink>,
    mut rows: mpsc::UnboundedReceiver<Row>,
    over: CancellationToken,
    known: CancellationToken,
) {
    let mut batch = Vec::new();
    let late = async {
        over.cancelled().await;
        tokio::time::sleep(LAST).await;
    };
    tokio::pin!(late);
    let mut told = Instant::now();
    while rows.recv_many(&mut batch, BATCH).await > 0 {
        let began = Instant::now();
        if rows.len() > BATCH && told.elapsed() > BEAT {
            told = began;
            tracing::warn!(waiting = rows.len(), "rows are made faster than they are written");
        }
        let write = async {
            let mut wait = EVERY;
            while let Err(e) = sink.ship(&batch).await {
                let waiting = batch.len() + rows.len();
                tracing::error!(error = %e, waiting, "a run's rows were not written; trying again");
                tokio::time::sleep(wait).await;
                wait = (wait * 2).min(Duration::from_secs(10));
            }
        };
        tokio::select! {
            () = write => {}
            () = &mut late => {
                tracing::error!(rows = batch.len() + rows.len(), "the last rows of a run were never written");
                return;
            }
        }
        known.cancel();
        batch.clear();
        // 20,000 rows take under 0.1 s to write, and a race makes more than 40,000 in some seconds.
        if !rows.is_closed() && rows.len() < BATCH {
            tokio::time::sleep_until(began + EVERY).await;
        }
    }
}

/// A batch as JSON lines for its two tables: the feed, and the events.
pub fn lines(rows: &[Row]) -> [String; 2] {
    #[derive(Serialize)]
    struct Event<'a> {
        owner: &'a str,
        seq: u64,
        kind: &'a str,
        seat: u16,
        unit: &'a str,
        row: &'a str,
        at: &'a str,
    }
    #[derive(Serialize)]
    struct Feed<'a> {
        owner: &'a str,
        unit: &'a str,
        n: u64,
        row: &'a str,
        at: &'a str,
    }
    let mut out = [String::new(), String::new()];
    for Row { owner, unit, at, body } in rows {
        let at = &at.strftime("%Y-%m-%d %H:%M:%S%.3f").to_string();
        let (table, line) = match body {
            Body::Feed { n, row } => (
                0,
                serde_json::to_string(&Feed {
                    owner,
                    unit,
                    n: *n,
                    row,
                    at,
                }),
            ),
            Body::Event { seq, kind, seat, row } => (
                1,
                serde_json::to_string(&Event {
                    owner,
                    seq: *seq,
                    kind,
                    seat: *seat,
                    unit,
                    row,
                    at,
                }),
            ),
        };
        let _ = writeln!(out[table], "{}", line.unwrap_or_default());
    }
    out
}
