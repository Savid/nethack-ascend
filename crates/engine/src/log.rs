//! The record of a run: a row for each change of it, on a channel to whoever keeps them.

use std::time::Duration;

use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::Instant;

/// One event of a run, and all of it as it then was.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Since the run began.
    pub at: Duration,
    pub kind: &'static str,
    /// The game it tells of; empty for the run itself.
    pub unit: String,
    /// Whether that is the line's own game, rather than a fork of it.
    pub seated: bool,
    /// JSON.
    pub row: String,
}

pub struct Log {
    began: Instant,
    out: mpsc::UnboundedSender<Row>,
}

impl Log {
    pub fn new(began: Instant, out: mpsc::UnboundedSender<Row>) -> Self {
        Self { began, out }
    }

    /// Every change of a run passes here.
    pub fn record(&self, kind: &'static str, unit: &str, seated: bool, row: &impl Serialize) {
        let row = serde_json::to_string(row).unwrap_or_else(|e| {
            tracing::error!(kind, error = %e, "an event's row is not JSON");
            "{}".into()
        });
        // Nobody may care to hear it.
        let _ = self.out.send(Row {
            at: self.began.elapsed(),
            kind,
            unit: unit.into(),
            seated,
            row,
        });
    }
}
