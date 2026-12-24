//! The link to a game: the wire its keys and output go over, and the screen kept in step with it. A wire says a
//! game is `waiting` when it is blocked reading a key, has taken all input sent so far, and all it wrote has been
//! handed over. One that is stopped or has ended is never waiting.

use std::time::Instant;

use serde::Deserialize;

use crate::screen::{PromptContext, View};
use crate::types::{ExitCode, Pos, Tracked};
use crate::vt::Vt;

/// Longest a wire is asked to wait for the game to settle, in milliseconds.
pub const WAIT_MS: u32 = 3000;
/// Re-reads with `wait` while the game stays busy, before reporting it still busy.
pub const BUSY_READS: u32 = 4;

/// Why an exchange with the terminal failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// The game takes no input yet; this exchange's input was not sent.
    Held(String),
    /// The game has gone: the terminal is closed.
    Closed(String),
    /// The game could not be reached at all.
    Unavailable(String),
    /// The wire failed partway through an exchange, or gave something no game would.
    Protocol(String),
    /// The game was still busy after the re-reads, or the command ran out of time; later keys were not sent.
    Busy(String),
}

impl LinkError {
    pub fn code(&self) -> ExitCode {
        match self {
            Self::Held(_) => ExitCode::Held,
            Self::Closed(_) | Self::Unavailable(_) => ExitCode::Closed,
            Self::Protocol(_) => ExitCode::Failed,
            Self::Busy(_) => ExitCode::Short,
        }
    }
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Held(why) => write!(f, "the game has not started yet: {why}"),
            Self::Closed(why) => write!(f, "the terminal is closed: {why}"),
            Self::Unavailable(why) | Self::Protocol(why) | Self::Busy(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for LinkError {}

/// What one exchange returned, its output bytes aside: whether the output does not continue the previous one
/// (truncated, or the cursor went back), so the screen is reset first, and whether the game is blocked reading a
/// key with all its output delivered.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exchange {
    pub reset: bool,
    pub waiting: bool,
}

/// The body `listed` reads: every monster on the hero's level, as JSON objects with an `id` and the game's own
/// square, `x` and `y`.
#[derive(Deserialize)]
struct Listed {
    mons: Vec<serde_json::Map<String, serde_json::Value>>,
}

/// A listed monster by its square on the screen, one column left of the game's and one row below it; `None` for
/// one without an id or off the map.
fn tracked(mut state: serde_json::Map<String, serde_json::Value>) -> Option<Tracked> {
    let mut number = |name: &str| state.remove(name)?.as_i64();
    let (id, x, y) = (number("id")?, number("x")?, number("y")?);
    let pos = Pos::new(u8::try_from(y + 1).ok()?, u8::try_from(x - 1).ok()?);
    pos.on_map().then_some(Tracked { id, pos, state })
}

/// The monsters `body` lists, `{"mons": [{"id": 7, "x": 24, "y": 3, …}, …]}`, for `Wire::monsters`.
pub fn listed(body: &[u8]) -> Option<Vec<Tracked>> {
    let listed: Listed = serde_json::from_slice(body).ok()?;
    Some(listed.mons.into_iter().filter_map(tracked).collect())
}

/// A terminal the executor drives: a `Term`, or a scripted one in tests.
pub trait Terminal {
    /// Reads any pending output without sending input.
    fn poll(&mut self) -> Result<(), LinkError>;
    /// Sends `keys` as one batch and returns once the game waits for a key, re-reading while it stays busy; a
    /// game still busy after `BUSY_READS` re-reads is `LinkError::Busy`.
    fn send(&mut self, keys: &[u8]) -> Result<(), LinkError>;
    fn view(&self) -> &View;
    /// Whether the game wrote to the message rows of the current view since the last `send`.
    fn message_written(&self) -> bool;
    fn prompts(&self) -> &PromptContext;
    /// The monsters the wire lists on the hero's level as of the current view, or `None` when it lists none.
    fn monsters(&mut self) -> Option<Vec<Tracked>> {
        None
    }
}

/// What carries keys to a game and its output back. A game's terminal implements it.
pub trait Wire {
    /// Types `input`, or nothing for a pure read, and waits up to `wait_ms` for the game to wait for a key.
    /// `input` is at most 4096 bytes, and is to be typed once whatever fails.
    fn exchange(&mut self, input: &[u8], wait_ms: u32) -> Result<Exchange, LinkError>;
    /// The bytes the game wrote to its terminal in the last exchange.
    fn output(&self) -> &[u8];
    /// The monsters on the hero's level with their ids, so a name read once can follow its monster, or `None` where
    /// only the screen shows them.
    fn monsters(&mut self) -> Option<Vec<Tracked>>;
}

/// A terminal over a wire: the wire to the game, the emulator it feeds and the parsed view of its screen.
pub struct Term<W: Wire> {
    link: W,
    vt: Vt,
    prompts: PromptContext,
    view: View,
    deadline: Option<Instant>,
    /// The squares the hero was seen on, for who shows its way. Whoever sends a request empties it first.
    pub walked: Vec<Pos>,
}

impl<W: Wire> Term<W> {
    /// A terminal over `link`; nothing is read until `sync`.
    pub fn over(link: W) -> Term<W> {
        let vt = Vt::new();
        let view = View::parse(vt.grid(), vt.cursor());
        Term {
            link,
            vt,
            prompts: PromptContext::default(),
            view,
            deadline: None,
            walked: Vec::new(),
        }
    }

    /// This terminal as it stands, over the wire of a copy of its game.
    pub fn fork(&self, link: W) -> Term<W> {
        Term {
            link,
            vt: self.vt.clone(),
            prompts: self.prompts.clone(),
            view: self.view.clone(),
            deadline: None,
            walked: Vec::new(),
        }
    }

    pub fn wire(&mut self) -> &mut W {
        &mut self.link
    }

    /// Sets the time by which the current command must stop sending: past it, `send` refuses with
    /// `LinkError::Busy`, so a command against a slow game ends.
    pub fn deadline(&mut self, at: Instant) {
        self.deadline = Some(at);
    }

    /// Reads the screen once the game waits for a key, so a game still starting up has drawn its first screen, and,
    /// if the emulator has never seen a full clear, asks the game to redraw (`^R`).
    pub fn sync(&mut self) -> Result<(), LinkError> {
        self.step(None, WAIT_MS)?;
        if !self.vt.complete() {
            self.send(b"\x12")?;
        }
        if !self.vt.complete() {
            return Err(LinkError::Protocol(
                "the terminal has not supplied a complete screen".to_owned(),
            ));
        }
        Ok(())
    }

    /// Whether the emulator has seen a full clear since its last reset, so every cell is current.
    pub fn complete(&self) -> bool {
        self.vt.complete()
    }

    /// Sends `keys`, or none for a pure read, and applies the reply: resets the screen if the output does not
    /// continue, notes `keys` against the screen they were typed at, feeds the output and re-parses the view.
    /// Returns whether the game waits for a key.
    fn step(&mut self, keys: Option<&[u8]>, wait: u32) -> Result<bool, LinkError> {
        let exchange = self.link.exchange(keys.unwrap_or_default(), wait)?;
        if exchange.reset {
            self.vt.reset();
            self.prompts.reset();
        }
        if let Some(keys) = keys {
            self.prompts.before_input(&self.view, keys);
        }
        if exchange.reset || keys.is_some() || !self.link.output().is_empty() {
            self.vt.feed(self.link.output());
            self.view.reparse(self.vt.grid(), self.vt.cursor());
            self.prompts.observe(&mut self.view);
            let moved = self.view.hero.filter(|at| self.walked.last() != Some(at));
            self.walked.extend(moved);
        }
        Ok(exchange.waiting)
    }
}

impl<W: Wire> Terminal for Term<W> {
    fn poll(&mut self) -> Result<(), LinkError> {
        self.step(None, 0)?;
        Ok(())
    }

    fn send(&mut self, keys: &[u8]) -> Result<(), LinkError> {
        self.vt.clear_touched();
        for read in 0..=BUSY_READS {
            if self.deadline.is_some_and(|at| Instant::now() >= at) {
                return Err(LinkError::Busy(
                    "the command ran out of time; the game may still be busy".to_owned(),
                ));
            }
            if self.step((read == 0).then_some(keys), WAIT_MS)? {
                return Ok(());
            }
        }
        Err(LinkError::Busy(format!(
            "the game is still busy after {} reads; later keys were not sent",
            BUSY_READS + 1
        )))
    }

    fn view(&self) -> &View {
        &self.view
    }

    fn message_written(&self) -> bool {
        self.vt.message_written(usize::from(self.view.message_rows))
    }

    fn prompts(&self) -> &PromptContext {
        &self.prompts
    }

    fn monsters(&mut self) -> Option<Vec<Tracked>> {
        self.link.monsters()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_map_to_exit_codes() {
        let code = |e: LinkError| e.code();
        assert_eq!(code(LinkError::Held(String::new())), ExitCode::Held);
        assert_eq!(code(LinkError::Closed(String::new())), ExitCode::Closed);
        assert_eq!(
            code(LinkError::Unavailable(String::new())),
            ExitCode::Closed
        );
        assert_eq!(code(LinkError::Protocol(String::new())), ExitCode::Failed);
        assert_eq!(code(LinkError::Busy(String::new())), ExitCode::Short);
    }
}
