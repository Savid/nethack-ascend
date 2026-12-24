//! A game's feed: the rows its host writes, read out of its VM. What is read while the game stands still is all it has written.

use std::iter::repeat_n;
use std::time::Duration;

use futures::TryStreamExt;
use futures::stream::FuturesOrdered;
use tokio::time::timeout;

use crate::vm::Vm;
use crate::vms::VmError;

const FORGET: Duration = Duration::from_secs(30);
/// How many segments are read at once of a feed that has gone on.
const AHEAD: usize = 8;
/// Prints the name of the last segment in the directory `$1`, and its size.
const END: &str = r#"cd "$1" && for last in *.ndjson; do :; done && echo "$last" && wc -c <"$last""#;

/// How far a feed has been read. A game forked or restored reads on from where its source stood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Position {
    segment: u64,
    offset: u64,
    /// The number of the last row read.
    pub n: u64,
}

impl Position {
    fn path(&self, dir: &str, ahead: u64) -> String {
        // Segments are numbered from 1.
        format!("{dir}/{:010}.ndjson", self.segment + 1 + ahead)
    }

    /// Takes the whole rows of what comes next in the segment; the start of another is read again next time.
    fn take(&mut self, data: &[u8], rows: &mut Vec<String>) {
        let end = data.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
        for row in data[..end].split_inclusive(|&b| b == b'\n').filter(|row| row.len() > 1) {
            rows.push(String::from_utf8_lossy(&row[..row.len() - 1]).into_owned());
            self.n += 1;
        }
        self.offset += end as u64;
    }
}

/// How far one game's feed has been read. Whoever has something start from there holds the lock until that has a VM of its own:
/// after a failed read a fork once began in a segment that the next reader had deleted.
pub type Feed = tokio::sync::Mutex<Position>;

impl Position {
    /// Reads to the end. A game that ends writes about as fast as its segments are read one by one, and in one race readers
    /// waited 4.6 s for the first win's last rows: of a feed that has gone on without it, it reads several at once. It looks for
    /// `ahead` of them on its first trip.
    /// After a failure it has got as far as it read: whoever starts from there reads the rest itself.
    pub async fn read(
        &mut self,
        vm: &Vm,
        ahead: usize,
        tell: impl FnMut(Vec<String>, Position),
    ) -> Result<(), VmError> {
        let read = self.read_on(vm, ahead, tell).await;
        read.inspect_err(|e| tracing::warn!(vm = vm.id, error = %e, "a feed was not read"))
    }

    async fn read_on(
        &mut self,
        vm: &Vm,
        ahead: usize,
        mut tell: impl FnMut(Vec<String>, Position),
    ) -> Result<(), VmError> {
        let dir = &vm.fleet.image.feed;
        // What the segments after this one held when they were first seen.
        let mut seen: Vec<Vec<u8>> = Vec::new();
        loop {
            let more = if seen.is_empty() { ahead } else { ahead.max(AHEAD) };
            let from = [self.offset].into_iter();
            let from = from
                .chain(seen.iter().map(|data| data.len() as u64))
                .chain(repeat_n(0, more));
            let reads = (0..).zip(from).map(|(ahead, offset)| {
                let path = self.path(dir, ahead);
                async move { vm.read(&path, offset).await }
            });
            // Nobody waits for the answers behind the first segment that is not there.
            let mut reads: FuturesOrdered<_> = reads.collect();
            let mut data = reads.try_next().await?.flatten().unwrap_or_default();
            // The next one was there before each of these was read, so the game had written all of it.
            for mut next in seen.drain(..) {
                self.tell(&data, &mut tell);
                next.extend(reads.try_next().await?.flatten().unwrap_or_default());
                (self.segment, self.offset, data) = (self.segment + 1, 0, next);
            }
            self.tell(&data, &mut tell);
            while let Some(data) = reads.try_next().await?.flatten() {
                seen.push(data);
            }
            if seen.is_empty() {
                return Ok(());
            }
        }
    }

    fn tell(&mut self, data: &[u8], tell: &mut impl FnMut(Vec<String>, Position)) {
        let mut rows = Vec::new();
        self.take(data, &mut rows);
        if !rows.is_empty() {
            tell(rows, *self);
        }
    }

    /// Where the feed of a game that stands still ends, its rows uncounted. None when nobody can say.
    pub async fn end(vm: &Vm) -> Option<Self> {
        let argv = ["/bin/sh", "-c", END, "sh", &vm.fleet.image.feed].map(String::from);
        let told = vm.exec(&argv).await.ok()?;
        let mut told = std::str::from_utf8(&told.stdout).ok()?.split_whitespace();
        let segment: u64 = told.next()?.strip_suffix(".ndjson")?.parse().ok()?;
        Some(Self {
            segment: segment.checked_sub(1)?,
            offset: told.next()?.parse().ok()?,
            n: 0,
        })
    }

    /// Whether it is where the feed of a game that stands still ends, and so its count is that of every row.
    pub async fn is_end(&self, vm: &Vm) -> bool {
        Self::end(vm)
            .await
            .is_some_and(|end| Self { n: self.n, ..end } == *self)
    }

    /// Deletes the segments read since `from`.
    pub async fn forget(&self, vm: &Vm, from: Position) {
        if from.segment == self.segment {
            return;
        }
        let dir = &vm.fleet.image.feed;
        let paths = (0..self.segment - from.segment).map(|ahead| from.path(dir, ahead));
        let argv: Vec<String> = ["rm", "-f"].map(String::from).into_iter().chain(paths).collect();
        // It holds the VM, which is to go with its game.
        match timeout(FORGET, vm.exec(&argv)).await {
            Ok(Ok(_) | Err(VmError::Gone(_))) => {}
            Ok(Err(e)) => tracing::warn!(vm = vm.id, error = %e, "read feed segments were not deleted"),
            Err(_) => tracing::warn!(vm = vm.id, "read feed segments were not deleted in time"),
        }
    }
}
