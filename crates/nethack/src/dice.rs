//! Other dice. The game deals its dice from one stream, and what is done at one place in it comes out the same however the
//! hero came there, so copies differ by how much of the stream each uses up first. A turn's wait uses a few dice and takes a
//! turn. A letter written in the dust uses one, a line of them takes a turn or a few, and 100 letters a third of the time of
//! 100 waits.

use crate::geom::Square;
use crate::map::{Level, Terrain};
use crate::proto::Request;
use crate::state::State;

/// The most letters of a line: the game takes no more than 80 characters.
const LINE: usize = 77;
/// The most dice a request passes before its keys, of which it holds 256. The lines and the steps beside them take 22, and four sits 20.
pub const MOST: usize = 226;

impl State {
    /// The keys that write `n` letters in the dust and leave the hero where it stands, `None` where it cannot write. On a throne
    /// it writes on the floor beside.
    pub fn scrawl(&self, n: usize) -> Option<String> {
        if self.hero.floats() || self.view.engulfed || !self.pack.free_hand() {
            return None;
        }
        // It answers whether to add to what is written there, and is taken for a letter where nothing is. The blank passes a
        // screen that waits. An Escape ends whatever a line or a step brought: a question takes the next line for its answer. A
        // potion broke on a hero as it wrote, was named "E-n ::::", and five seats of its race stood before a bag it never came
        // out of again.
        let line = |from: usize| format!(r"E-n {}\r\e", ":".repeat(LINE.min(n - from)));
        let lines: String = (0..n).step_by(LINE).map(line).collect();
        // Over what is burned into the floor no dust takes a letter: every copy made on the Castle's chest had the same dice.
        if self.bare(self.hero.at) && !self.here("burned into") {
            return Some(lines);
        }
        let boulders = self.boulders();
        let free = |at: Square| self.bare(at) && self.monster_at(at).is_none() && !boulders.contains(&at);
        // A trap that has gone off hides under what lies on it, and the game then asks whether to step there. The Escape says no: a
        // Knight beside one wrote nothing at his fountain, and his copies made 77,000 tries on the same few dice.
        let clear = |at: Square| free(at) && !self.view.items.iter().any(|i| i.at == at);
        let beside = |fits: &dyn Fn(Square) -> bool| self.hero.at.around().find(|(_, at)| fits(*at));
        let (off, at) = beside(&clear).or_else(|| beside(&free))?;
        let back = at.toward(self.hero.at)?;
        Some(format!(r"{}\e{lines}{}\e", off.key(), back.key()))
    }

    /// Whether a square is plain floor, which takes writing.
    pub fn bare(&self, at: Square) -> bool {
        let plain = |l: &Level| l.terrain(at) == Terrain::Floor && l.trap(at).is_none();
        self.level().is_some_and(plain)
    }

    /// `keys` after `n` dice more than the game has used, or after as many waits where the hero cannot write.
    pub fn shifted(&self, n: usize, keys: &str) -> Request {
        match self.scrawl(n).filter(|_| n > 0) {
            Some(lines) => Request::keys(lines + keys),
            None => Request::after(n as u16, keys),
        }
    }
}
