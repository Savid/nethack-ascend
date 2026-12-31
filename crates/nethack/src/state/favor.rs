//! How the gods and fortune stand to the hero, as a player keeps count of it: no screen shows Luck, or how long a god will hear no
//! prayer. Both change by what the hero does and by the turn (`attrib.c`, `pray.c`, `timeout.c`).

use serde::{Deserialize, Serialize};

use super::Bless;

/// The turns a wish adds to the wait: 50 to 149.
const WISH: i64 = 100;
/// How far the sum of a number of wishes may lie above that, in nine of ten, by the root of their number.
const SPREAD: f64 = 38.0;
/// The wait after a prayer was heard, in nine of ten: `rnz(350)`.
const HEARD: i64 = 890;
/// The same once the Wizard died, when `rnz(1000)` comes on top.
const HUNTED: i64 = 3140;
/// What a prayer too soon adds, in nine of ten: `rnz(250)`.
const UNHEARD: i64 = 640;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Favor {
    /// Without what the Quest artifact adds. Where a deed costs Luck only at times, it is taken to have, but for one that does so half the time.
    pub luck: i8,
    /// What Luck goes back to, a point at a time: a full moon gives one, Friday the 13th takes one.
    base: i8,
    /// The turns a god is likely to hear no prayer for yet.
    pub wait: i64,
    /// The wishes made since the wait was last over, whose turns nobody told.
    wishes: u32,
    /// Whether its god is angry, and hears none at all.
    pub angry: bool,
    /// Whether the light of a prayer that is heard came since it was begun, or may have.
    lit: bool,
    /// The turn it is counted to.
    turn: i64,
    /// Whether the last deed that costs a point half the time was counted.
    #[serde(default)]
    half: bool,
}

impl Default for Favor {
    fn default() -> Favor {
        Favor {
            luck: 0,
            base: 0,
            wait: 300,
            wishes: 0,
            angry: false,
            lit: false,
            turn: 1,
            half: false,
        }
    }
}

impl Favor {
    /// Counts on to a turn. Luck goes back a point every 600 turns, or 300 with the Amulet, but for what a Quest artifact holds: a
    /// blessed one holds good Luck, a cursed one bad, and any other both.
    pub(super) fn pass(&mut self, turn: i64, amulet: bool, artifact: Option<Bless>) {
        if turn <= self.turn {
            return;
        }
        self.wait -= turn - self.turn;
        if self.most() <= 0 {
            (self.wait, self.wishes) = (0, 0);
        }
        let every = if amulet || self.angry { 300 } else { 600 };
        let off = i64::from(self.luck - self.base);
        let held = match artifact {
            Some(Bless::Blessed) => off > 0,
            Some(Bless::Cursed) => off < 0,
            Some(Bless::Uncursed) => true,
            None => false,
        };
        let steps = if held { 0 } else { turn / every - self.turn / every };
        self.luck -= (off.signum() * off.abs().min(steps)) as i8;
        self.turn = turn;
    }

    /// The turns till bad Luck goes back a point, where it does (`timeout.c` `nh_timeout`).
    pub(super) fn mends(&self, amulet: bool) -> Option<i64> {
        let every = if amulet || self.angry { 300 } else { 600 };
        (self.luck < self.base).then_some(every - self.turn % every)
    }

    /// The day the game is played on, which it tells again when it is restored.
    pub(super) fn born_under(&mut self, moon: i8) {
        self.fell(self.base - moon);
        self.base = moon;
    }

    pub(crate) fn fell(&mut self, by: i8) {
        self.luck = (self.luck - by).clamp(-10, 10);
    }

    /// A deed that costs a point half the time, as the death of a peaceful one does (`mon.c` `xkilled`): every other one is counted. An elven Ranger who
    /// had killed ten about the Castle's gate was taken for one with a Luck of -10, waited for that to mend with the wand in hand, and had 0.
    pub(super) fn halves(&mut self) {
        self.half = !self.half;
        if self.half {
            self.fell(1);
        }
    }

    pub(super) fn wished(&mut self, wishes: u32) {
        self.wait = self.wait.max(0) + WISH * i64::from(wishes);
        self.wishes += wishes;
    }

    /// The most turns it is likely to be, in nine waits of ten.
    pub fn most(&self) -> i64 {
        self.wait + (SPREAD * f64::from(self.wishes).sqrt()) as i64
    }

    pub(super) fn prays(&mut self, blind: bool) {
        self.lit = blind;
    }

    pub(super) fn lit(&mut self) {
        self.lit = true;
    }

    /// The prayer is over: it was heard, if the light came.
    pub(super) fn prayed(&mut self, hunted: bool) {
        if self.lit {
            self.wait = if hunted { HUNTED } else { HEARD };
            self.wishes = 0;
        } else {
            self.wait = self.wait.max(0) + UNHEARD;
            self.angry = true;
            self.fell(3);
        }
    }
}
