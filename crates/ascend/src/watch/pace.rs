//! Shows a game without copies more slowly than it is played, which would be over in a second or two. The game knows nothing of that:
//! what it told waits here, and is shown by the turns it took.

use std::collections::VecDeque;

use super::story::Event;

/// So much may wait. Past it a step stands for several.
const MOST: usize = 4000;
/// How many seconds of it are easy to watch. What would take longer goes faster, to end by then.
const LONGEST: f64 = 60.0;
/// So far it stays behind a game that itself is played for longer than that.
const BEHIND: f64 = 5.0;

struct Step {
    /// When it was told.
    at: f64,
    /// How long it is to stand.
    stands: f64,
    event: Event,
}

#[derive(Default)]
pub struct Pace {
    /// What is yet to be shown, and how long all of that is to stand.
    waiting: VecDeque<Step>,
    needs: f64,
    /// When the next of it is to be shown.
    due: f64,
    /// The turns of the last step that was told and of the one before it.
    turn: i64,
    before: i64,
}

impl Pace {
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn add(&mut self, at: f64, mut event: Event) {
        let full = self.waiting.len() >= MOST;
        let mut stands = 0.0;
        if let Event::Played {
            who: None,
            stand,
            walked,
            ..
        } = &mut event
        {
            // Most of what is told takes no turn. The last of each turn is how that ended.
            let again = self.waiting.back_mut().and_then(|last| match &mut last.event {
                Event::Played {
                    who: None, walked: way, ..
                } if full || self.turn == stand.turn => Some((last.stands, way)),
                _ => None,
            });
            if let Some((stood, way)) = again {
                way.append(walked);
                std::mem::swap(way, walked);
                self.needs -= stood;
                self.waiting.pop_back();
            } else {
                self.before = self.turn;
            }
            self.turn = stand.turn;
            let turns = (self.turn - self.before) as f64;
            if turns > 0.0 {
                // A blow takes one turn and is to be seen, and a walk of 20 takes no 20 times as long.
                stands = (0.06 + 0.015 * turns).min(0.5);
            }
        }
        self.needs += stands;
        self.waiting.push_back(Step { at, stands, event });
    }

    /// What is to be shown next, if it is time for that, `speed` times as fast as is easy to follow. At 0 it is time for all of it.
    pub fn next(&mut self, now: f64, speed: u32) -> Option<(f64, Event)> {
        if speed > 0 && now < self.due {
            return None;
        }
        let Step { at, stands, event } = self.waiting.pop_front()?;
        let late = (self.needs / (LONGEST - now).max(BEHIND)).max(1.0);
        self.needs -= stands;
        self.due = now + stands / late / f64::from(speed.max(1));
        Some((at, event))
    }
}
