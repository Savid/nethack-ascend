//! The rules' opinions: what they answer on the run's own task, where a panic would end the race of every seat. A rule that
//! panics is taken to have none.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Once, PoisonError};

use nethack::rules::{GameId, Rules};

use crate::run::Cx;

thread_local! {
    static ASKING: Cell<bool> = const { Cell::new(false) };
    static SAID: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Keeps a rule's panic from being printed each time: [`Cx::opinion`] tells of it. Every other goes on to the hook there was.
pub fn hold_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let next = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            if ASKING.get() {
                SAID.set(panic.to_string());
            } else {
                next(panic);
            }
        }));
    });
}

impl<R: Rules> Cx<R> {
    /// What a rule answers, or none if it panics. Each panic is counted, and told of ever more rarely: the 1st, 2nd, 4th, 8th.
    pub fn opinion<T>(&self, rule: &'static str, game: Option<GameId>, ask: impl FnOnce(&R) -> T) -> Option<T> {
        ASKING.set(true);
        let answer = catch_unwind(AssertUnwindSafe(|| ask(&self.rules)));
        ASKING.set(false);
        if answer.is_err() {
            let times = {
                let mut panics = self.panics.lock().unwrap_or_else(PoisonError::into_inner);
                let times = panics.entry(rule).or_default();
                *times += 1;
                *times
            };
            let (why, unit) = (SAID.take(), game.map(|game| self.name(game)));
            if times.is_power_of_two() {
                tracing::error!(
                    rule,
                    unit,
                    times,
                    why,
                    "a rule panicked: the run goes on as if it had no opinion"
                );
            }
        }
        answer.ok()
    }
}
