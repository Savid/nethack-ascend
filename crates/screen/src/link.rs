//! The link to a game: the wire its keys and output go over, and the screen kept in step with it. A wire says a
//! game is `waiting` when it is blocked reading a key, has taken all input sent so far, and all it wrote has been
//! handed over. One that is stopped or has ended is never waiting.

use std::time::Instant;

use crate::screen::{PromptContext, View};
use crate::types::{ExitCode, Pos};
use crate::vt::Vt;

/// Longest a wire is asked to wait for the game to settle, in milliseconds.
pub const WAIT_MS: u32 = 3000;
/// Re-reads with `wait` while the game stays busy, before reporting it still busy.
pub const BUSY_READS: u32 = 4;

/// Why an exchange with the terminal failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// The game has gone: the terminal is closed.
    Closed(String),
    /// The wire failed partway through an exchange, or gave something no game would.
    Protocol(String),
    /// The game was still busy after the re-reads, or the command ran out of time; later keys were not sent.
    Busy(String),
}

impl LinkError {
    pub fn code(&self) -> ExitCode {
        match self {
            Self::Closed(_) => ExitCode::Closed,
            Self::Protocol(_) => ExitCode::Failed,
            Self::Busy(_) => ExitCode::Short,
        }
    }
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Closed(why) => write!(f, "the terminal is closed: {why}"),
            Self::Protocol(why) | Self::Busy(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for LinkError {}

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
}

/// What carries keys to a game and its output back. A game's terminal implements it.
pub trait Wire {
    /// Types `input`, or nothing for a pure read, waits up to `wait_ms` for the game to wait for a key, and says whether it does.
    /// `input` is at most 4096 bytes, and is to be typed once whatever fails.
    fn exchange(&mut self, input: &[u8], wait_ms: u32) -> Result<bool, LinkError>;
    /// The bytes the game wrote to its terminal in the last exchange.
    fn output(&self) -> &[u8];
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
        let mut vt = Vt::new();
        vt.take_drawn();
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
                "the game draws no whole screen, as with windowtype:curses".to_owned(),
            ));
        }
        Ok(())
    }

    /// Whether the emulator has seen a full clear since its last reset, so every cell is current.
    pub fn complete(&self) -> bool {
        self.vt.complete()
    }

    /// Sends `keys`, or none for a pure read, and applies the reply: notes `keys` against the screen they were typed at, feeds the output and re-parses the view.
    /// Returns whether the game waits for a key.
    fn step(&mut self, keys: Option<&[u8]>, wait: u32) -> Result<bool, LinkError> {
        let waiting = self.link.exchange(keys.unwrap_or_default(), wait)?;
        if let Some(keys) = keys {
            self.prompts.before_input(&self.view, keys);
        }
        if keys.is_some() || !self.link.output().is_empty() {
            self.vt.feed(self.link.output());
            let drawn = self.vt.take_drawn();
            self.view.redraw(self.vt.grid(), self.vt.cursor(), drawn);
            self.prompts.observe(&mut self.view);
            let moved = self.view.hero.filter(|at| self.walked.last() != Some(at));
            self.walked.extend(moved);
        }
        Ok(waiting)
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_map_to_exit_codes() {
        let code = |e: LinkError| e.code();
        assert_eq!(code(LinkError::Closed(String::new())), ExitCode::Closed);
        assert_eq!(code(LinkError::Protocol(String::new())), ExitCode::Failed);
        assert_eq!(code(LinkError::Busy(String::new())), ExitCode::Short);
    }
}
