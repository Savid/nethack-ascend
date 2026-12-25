//! What a game does once its rules have run out of good ideas: another thing each time the same trouble comes back, and when
//! nothing is left its seat plays on from a point.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::data::Kind;
use crate::geom::{Branch, Place};
use crate::kit::Goal;
use crate::moves::{follow, jump};
use crate::no_wishscum::live;
use crate::play::{Game, Halt, Stop};
use crate::rules::Ask;
use crate::state::{Bless, State};

/// The trouble a game was last in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trouble {
    goal: Goal,
    place: Place,
    /// What the rules said they were stuck on.
    #[serde(default)]
    why: String,
    turn: i64,
    /// How many of [`TRIES`] were tried or passed over.
    tried: usize,
    /// Whether the last was the cure, which stays to be used again.
    cured: bool,
}

/// What is tried, in order.
#[derive(Clone, Copy, Debug)]
enum Try {
    /// Off the level by scroll, from what hurt it or what no copy got past.
    Flee,
    /// As often as it is hurt and has something to heal by.
    Heal,
    Fight,
    Rest,
    Explore,
    Search,
    Away,
}

const TRIES: [Try; 9] = [
    Try::Flee,
    Try::Heal,
    Try::Fight,
    Try::Rest,
    Try::Explore,
    Try::Search,
    Try::Away,
    Try::Explore,
    Try::Search,
];

/// Trouble that comes back after so many turns is new trouble.
const FRESH: i64 = 500;

impl State {
    /// The next thing to try, `None` when all of them were. `beset`: no copy got past what stands near.
    pub fn unstick(&mut self, why: &str, beset: bool) -> Option<Ask> {
        let (goal, place, turn) = (self.goal(), self.hero.place, self.hero.turn);
        // Trouble the hero left a level for and met again on the next is no new one. With its scrolls washed blank a line
        // went back and forth between two levels of the Quest 175 times.
        let left = |t: &Trouble| t.why == why && TRIES[..t.tried].iter().any(|t| matches!(t, Try::Away));
        let same = |t: &&Trouble| t.goal == goal && (t.place == place || left(t)) && turn < t.turn + FRESH;
        let last = self.course.trouble.as_ref().filter(same);
        // A cure that took no turn cured nothing, and would not the next time.
        let vain = |t: &Trouble| t.cured && t.turn == turn;
        let tried = last.map_or(0, |t| t.tried + usize::from(vain(t)));
        let next = (tried..TRIES.len()).find_map(|n| Some((n, self.ask(TRIES[n], beset)?)));
        let cured = next.as_ref().is_some_and(|(n, _)| matches!(TRIES[*n], Try::Heal));
        self.course.trouble = Some(Trouble {
            goal,
            place,
            why: why.to_owned(),
            turn,
            tried: next.as_ref().map_or(TRIES.len(), |(n, _)| n + usize::from(!cured)),
            cured,
        });
        next.map(|(_, ask)| ask)
    }

    fn flees(&self) -> bool {
        let scroll = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        scroll && !self.pack.relics().amulet && !self.in_branch(Branch::Planes)
    }

    fn ask(&self, t: Try, beset: bool) -> Option<Ask> {
        let own = self.ruleset.finds_gear;
        let beside = self.foes_in(1).find_map(|m| self.hero.at.toward(m.at));
        let (tool, input) = match t {
            Try::Flee if (beset || self.hurt()) && self.pressed(3) && self.flees() => ("flee", json!({})),
            Try::Flee => return None,
            Try::Heal if self.hurt() && !self.spent() => ("heal", json!({})),
            Try::Heal => return None,
            // One in found gear fights in copies alone, and had better go on from a save than where all of them died.
            Try::Fight if own => return None,
            Try::Explore | Try::Search if own && self.pressed(2) => return None,
            // Hurt, it has tried what heals.
            Try::Fight => {
                let hp = if self.hurt() { self.last() } else { self.floor() };
                ("fight", json!({"direction": beside?.key(), "hp": hp}))
            }
            Try::Rest if self.hurt() && !self.pressed(3) => ("rest", json!({"near": 3})),
            Try::Rest => return None,
            Try::Explore => ("explore", json!({})),
            Try::Search => ("rest", json!({"count": 30})),
            // A plane's portal is its only way.
            Try::Away if self.in_branch(Branch::Planes) => return None,
            Try::Away => ("away", json!({})),
        };
        Some(Ask {
            tool: tool.to_owned(),
            input,
        })
    }
}

/// Leaves for the level above by scroll, which takes a turn.
pub async fn flee(g: &mut Game) -> Result<(), Halt> {
    let depth = g.state.depth();
    // No scroll leaves the Quest.
    let top = depth == 1 || g.state.in_branch(Branch::Quest) && g.state.hero.place.level == 1;
    jump(g, if top { depth + 1 } else { depth - 1 }).await
}

/// Leaves for a level beside this one. The leg that is stuck here comes back to another square of it, or goes round it.
pub async fn away(g: &mut Game) -> Result<(), Halt> {
    // A level of Gehennom won on foot is not given back.
    if g.state.ruleset.finds_gear && g.state.in_gehennom() && !g.state.pack.relics().amulet {
        return Box::pin(live::stretch(g)).await;
    }
    let up = g.state.pack.relics().amulet || g.state.hero.place.level > 1;
    let stairs = g.state.level().and_then(|l| l.way(up)).map(|s| s.at);
    let climbed = match stairs {
        Some(_) => follow(g, up).await,
        None => Err(Stop::NoWay("the stairs".to_owned()).into()),
    };
    match climbed {
        // With the Amulet no scroll takes the hero anywhere it wants.
        Err(Halt::Stopped(_)) if !g.state.pack.relics().amulet => {
            let depth = g.state.depth() + if up { -1 } else { 1 };
            jump(g, depth).await
        }
        done => done,
    }
}
