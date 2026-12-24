//! The rules of no-wishscum: a hero that finds its gear. It plays in copies and goes back to saves as in any%, but no copy tries
//! for a wish or picks among versions of a new level ([`fishes`](crate::guard::fishes)). The game itself comes to each level first,
//! and copies are made of it there.
//!
//! All that is its own stands here: its goals, how good a game stands, and what it does.

pub mod brawl;
pub mod castle;
pub mod flee;
pub mod live;
pub mod loot;
pub mod wand;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::call::{Decision, Move, Why};
use crate::data::Species;
use crate::geom::{Place, Square};
use crate::kit::{Goal, Wish, XL};
use crate::play::{Game, Halt, Stop};
use crate::proto::seen::Run;
use crate::state::State;

/// Its goals so far: the opening alone is written.
pub static GOALS: [Goal; 3] = [Goal::Wand, Goal::Xl, Goal::Ascension];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Notes {
    /// The experience its kills have earned, by the game's own count (`exper.c`). The view shows levels alone.
    pub earned: i64,
    /// When it last ate of what it killed.
    pub ate: i64,
    /// When its copies last asked a god for help in vain.
    #[serde(default)]
    pub begged: i64,
    /// What was done on each level, for the levels it stood on.
    #[serde(with = "pairs")]
    pub levels: BTreeMap<Place, Been>,
    #[serde(default)]
    pub bridge: castle::Bridge,
    /// What lies about on the level it stands on, by the cell: a kind it can tell, or less the number of one that looks so.
    #[serde(skip)]
    pub things: BTreeMap<u16, i32>,
    #[serde(skip)]
    at: Place,
    /// Things it could not take up, or left.
    #[serde(skip)]
    pub left: BTreeSet<u16>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Been {
    /// Turns spent there.
    pub turns: i64,
    /// Stretches in a row that showed no new ground.
    pub dry: u8,
}

/// A map whose keys are no strings, as JSON takes it.
mod pairs {
    use std::collections::BTreeMap;

    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::{Been, Place};

    pub fn serialize<S: Serializer>(map: &BTreeMap<Place, Been>, s: S) -> Result<S::Ok, S::Error> {
        map.iter().collect::<Vec<_>>().serialize(s)
    }

    pub fn deserialize<'d, D: Deserializer<'d>>(d: D) -> Result<BTreeMap<Place, Been>, D::Error> {
        Vec::deserialize(d).map(|all: Vec<(Place, Been)>| all.into_iter().collect())
    }
}

/// The experience that level `xl` ends at (`exper.c` `newuexp`).
pub fn ends(xl: u8) -> i64 {
    match xl {
        0 => 0,
        1..10 => 10 << xl,
        10..20 => 10_000 << (xl - 10),
        _ => 10_000_000 * (i64::from(xl) - 19),
    }
}

/// What a kill earns, about (`exper.c` `experience`): by the monster's own level, and not the one it had grown to.
fn earns(s: Species) -> i64 {
    let m = s.info();
    let level = i64::from(m.level);
    let drowns = matches!(m.names[0], "giant eel" | "kraken");
    1 + level * level
        + if m.speed > 18 {
            5
        } else if m.speed > 12 {
            3
        } else {
            0
        }
        + if level > 8 { 50 } else { 0 }
        + if drowns { 1000 } else { 0 }
}

impl Notes {
    /// Takes in what a view shows lying about.
    pub fn lies(&mut self, place: Place, whole: bool, bare: &[Square], top: &[Run]) {
        if self.at != place || whole {
            self.things.clear();
            self.left.clear();
            self.at = place;
        }
        for at in bare {
            self.things.remove(&(at.cell() as u16));
        }
        for run in top {
            for cell in run.cell..run.cell + run.length {
                // Something else fell there since.
                if self.things.insert(cell, run.what) != Some(run.what) {
                    self.left.remove(&cell);
                }
            }
        }
    }

    pub fn earns(&mut self, who: Option<Species>) {
        self.earned += who.map_or(1, earns);
    }
}

impl State {
    /// Its experience: what its kills earned, within what its level says.
    pub fn experience(&self) -> i64 {
        let xl = self.hero.xl.max(1);
        self.found.earned.clamp(ends(xl - 1), ends(xl) - 1)
    }

    /// Levels of experience in hundredths.
    fn grown(&self) -> i64 {
        let xl = self.hero.xl.max(1);
        let (low, high) = (ends(xl - 1), ends(xl));
        100 * i64::from(xl) + 100 * (self.experience() - low) / (high - low)
    }
}

/// What it does next.
pub fn next(s: &State, last: Option<&Result<(), Halt>>) -> Decision {
    match last {
        Some(Err(Halt::Stopped(Stop::Alone))) => {}
        Some(Err(halt)) => return Decision::Stuck(Why::Stopped(halt.clone())),
        _ => {}
    }
    if s.goal() == Goal::Ascension {
        return Decision::Stuck(Why::Open(Goal::Ascension));
    }
    // It fights in copies first, but a question or a menu hides the game from them.
    let hidden = s.view.prompt.is_some() || s.view.status.is_none();
    if s.pinned() || hidden && !flee::guarded(s) {
        return Decision::Play(Move::Steady);
    }
    Decision::Play(Move::Forage)
}

/// Notes the goals it stands at.
pub fn reach(s: &mut State) {
    let wand = s.pack.find(|i| s.found.bridge.wand == Some(i.id)).is_some();
    let now = [(Goal::Wand, wand), (Goal::Xl, s.hero.xl >= XL)];
    s.reached
        .extend(now.into_iter().filter(|(_, met)| *met).map(|(g, _)| g));
}

pub fn rank(s: &State) -> Vec<i64> {
    vec![
        s.reached.len() as i64,
        s.grown() / 20 + 5 * i64::from(s.depth()) + s.siege(),
    ]
}

/// What it asks for if a wish is granted.
pub fn wish(s: &State) -> Option<Wish> {
    (s.hero.xl < XL).then_some(wand::WRAITHS)
}

/// Plays on from where the hero stands.
pub async fn play(g: &mut Game) -> Result<(), Halt> {
    if flee::guarded(&g.state) {
        return g.keys(r"Croesus\r").await;
    }
    let went = live::on(g).await;
    if let Err(Halt::Stopped(why)) = &went {
        tracing::info!(%why, view = %g.state.view.text, "it stopped");
    }
    went
}
