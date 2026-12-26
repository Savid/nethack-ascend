//! Down into the Sanctum and back up, till few are left by its stairs. A dozen priests and what they call stand between those and the Amulet,
//! and nobody got through them. Priests follow nobody up the stairs (`monst.c`: they do not stalk), and an arch-lich is whole again after a
//! hundred turns up there. So copies go down, kill one or two, and come back, and the hero does as the best of them.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::live::shifted;
use super::{flee, shape, shots};
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::{Branch, Dir};
use crate::map::Level;
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Form, State};

const COPIES: usize = 64;
const SETS: usize = 3;
/// What a dead priest earns by the game's count, whose worth is that of the hero's whole HP.
const PRIEST: i64 = 195;
/// The most trips before it tries the way to the temple, and those in a row that killed nobody.
const TRIPS: u8 = 8;
const VAIN: u8 = 5;
/// The turns a copy waits for the first to come.
const LURE: i64 = 60;

/// The runs for the temple that fail before it leads those who wait there to the stairs, and how often it does that.
const RUNS: u8 = 12;
const ROUNDS: u8 = 8;

/// How far it has come with those by the stairs of the Sanctum.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Sorties {
    trips: u8,
    vain: u8,
    done: bool,
    /// The runs for the temple since that failed, and the rounds of trips before.
    runs: u8,
    rounds: u8,
    /// It is on its way back to the stairs, with the priests behind it.
    pub leads: bool,
}

impl Sorties {
    /// Takes note of a run for the temple in which no copy came there. In forty trips no priest came to the stairs by himself: they stay about
    /// the temple till they see a hero, and follow it then.
    pub fn failed(&mut self) {
        self.runs += 1;
        if self.runs >= RUNS && self.rounds < ROUNDS {
            *self = Self {
                rounds: self.rounds + 1,
                leads: true,
                ..Self::default()
            };
        }
    }
}

/// One trip of a copy: how many stood about it as it left.
struct Trip {
    left: usize,
}

impl State {
    /// Whether it thins out those by the stairs of the Sanctum yet.
    pub fn sallies(&self) -> bool {
        let t = self.found.sorties;
        // A vampire comes back whole from as many as it takes.
        // With rays to spare it goes straight there, before all that walks there has seen it: one came within two squares of him so.
        let armed = [Kind::WAN_DEATH, Kind::WAN_SLEEP]
            .iter()
            .any(|k| self.pack.charges(*k) > 3);
        // Five of six that made a trip first never came to him, and seven of nine that went straight there had the Amulet.
        let whole = self.hero.form.is_some() && self.hero.hp > 80;
        let whole = self.strides() && (whole || self.shifter().is_some() || self.charges());
        let most = if self.hero.form == Some(Form::Vampire) {
            8 * TRIPS
        } else {
            TRIPS
        };
        self.ruleset.finds_gear
            && self.invoked()
            && !self.soothes()
            && !armed
            && !whole
            && !t.done
            && t.trips < most
            && t.vain < VAIN
    }
}

/// Goes down from the stairs it stands on and comes back up, and says whether it did something: not when few enough are left there.
pub async fn sally(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    if !s.sallies() {
        return Ok(false);
    }
    // The last charges are for the way through the rock.
    let spare = s.pack.charges(Kind::WAN_POLYMORPH) > 2 || s.charges();
    let changes = spare && s.dungeon.bottom(Branch::Gehennom) != Some(s.hero.place);
    if changes
        && !s.recovers()
        && matches!(s.hero.form, None | Some(Form::Xorn))
        && shape::turn(g, Form::Vampire).await?
    {
        return Ok(true);
    }
    g.state.found.sorties.leads = false;
    let from = g.state.clone();
    let (Some(home), Some(bottom)) = (from.dungeon.vibrating(), from.dungeon.bottom(Branch::Gehennom)) else {
        return Ok(false);
    };
    let below = from.hero.place == bottom;
    if !below && from.hero.below(75) && !from.pressed(2) {
        g.play(Request::Rest {
            count: 20,
            near: Some(2),
        })
        .await?;
        return Ok(g.state.hero.turn > from.hero.turn);
    }
    // No copy sees a level first.
    if !below && from.dungeon.level(bottom).is_none() {
        g.keys(">").await?;
        return Ok(true);
    }
    // Whoever is struck as it comes down stands beside the stairs, and takes that square for them.
    let mut astray = false;
    if below {
        g.keys(":").await?;
        astray = !g.state.view.messages.iter().any(|m| m.contains("staircase up"));
        if astray {
            Arc::make_mut(&mut g.state.dungeon).no_stairs(bottom, from.hero.at);
        }
    }
    let mut ends: Vec<(i64, bool, i32, i64)> = Vec::new();
    let mut lost: BTreeMap<String, u32> = BTreeMap::new();
    let mut judge = |t: &Tried<Trip>| {
        let s = &t.state;
        if !t.died() && s.hero.place != home {
            let why = match &t.out {
                Ok(_) => format!(
                    "{} squares off",
                    from.level()
                        .and_then(|l| l.way(false))
                        .map_or(0, |_| s.level().and_then(Level::up).map_or(99, |u| u.dist(s.hero.at)))
                ),
                Err(halt) => format!("{halt:?}"),
            };
            *lost.entry(why.chars().take(160).collect()).or_default() += 1;
        }
        ends.push((
            s.found.earned - from.found.earned,
            s.hero.place == home && !t.died(),
            s.hero.hp,
            s.hero.turn - from.hero.turn,
        ));
        match &t.out {
            Ok(_) if !t.died() && t.state.hero.place == home => {
                // One that a wand sends off comes back to the stairs over the water that the ritual makes about them.
                let off = s
                    .level()
                    .and_then(|l| l.way(false))
                    .is_none_or(|w| w.at.dist(s.hero.at) > 1);
                let worth = fares(s, &from) - if off { 200 } else { 0 };
                if worth > 0 || below {
                    Verdict::Worth(worth)
                } else {
                    Verdict::Never
                }
            }
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "a sortie", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if spare && i % 4 == 3 {
                    shape::remake(c, Form::Flayer).await?;
                }
                if !below {
                    c.keys(">").await?;
                }
                if astray {
                    let dir = Dir::ALL[i / 4 % 8];
                    c.keys(dir.key()).await?;
                }
                strike(c, i).await
            })
        });
        if set.better(&mut best, &mut judge).await || best.is_some() {
            break;
        }
    }
    ends.sort_unstable();
    ends.reverse();
    let back = ends.iter().filter(|e| e.1).count();
    ends.truncate(6);
    let tally = &mut g.state.found.sorties;
    tally.trips += 1;
    let Some((worth, best)) = best else {
        tally.vain += 1;
        tracing::info!(astray, vain = tally.vain, back, ?lost, ?ends, text = %from.progress().summary, "no copy came back from a sortie with anything done");
        g.play(Request::search(if below { 1 } else { 20 })).await?;
        return Ok(true);
    };
    tally.vain = if worth > 0 { 0 } else { tally.vain + 1 };
    let left = best.out.as_ref().map_or(0, |t| t.left);
    // Nobody comes any more.
    tally.done = left == 0;
    let copy = best.index;
    g.replay(best.log).await?;
    let killed: Vec<String> = g
        .state
        .kills
        .iter()
        .skip(from.kills.len())
        .map(|k| format!("{k:?}"))
        .collect();
    let turns = g.state.hero.turn - from.hero.turn;
    tracing::info!(worth, copy, left, back, ?lost, ?ends, turns, ?killed, text = %g.state.progress().summary, "a sortie");
    Ok(true)
}

/// What a trip was worth: who it killed, less what that cost.
fn fares(s: &State, from: &State) -> i64 {
    let hp = |s: &State| 50 * i64::from(s.hero.hp) / i64::from(s.hero.hp_max.max(1));
    let rays = |s: &State, k: Kind| i64::from(s.pack.charges(k));
    let lost = |k: Kind| rays(from, k) - rays(s, k);
    let body = if s.hero.form.is_none() && from.hero.form.is_some() {
        40
    } else {
        0
    };
    100 * (s.found.earned - from.found.earned) / PRIEST + (hp(s) - hp(from)).min(0)
        - 30 * lost(Kind::WAN_POLYMORPH)
        - 10 * lost(Kind::WAN_SLEEP)
        - body
}

/// Fights from the stairs, and goes up them before it is too late.
async fn strike(c: &mut Game, i: usize) -> Result<Trip, Halt> {
    let low = [60, 45, 35][i % 3];
    let (most, lulls) = (4 + 4 * (i / 4 % 4) as i64, if i.is_multiple_of(2) { 4 } else { 0 });
    let (place, at, form) = (c.state.hero.place, c.state.hero.at, c.state.hero.form);
    // Where somebody stands on them it comes out beside them.
    let known = c.state.level().and_then(Level::up).filter(|up| up.dist(at) < 3);
    let stairs = known.unwrap_or(at);
    // Those who are to be met come from all over the level, and that takes them some thirty turns.
    let mut end = c.state.hero.turn + LURE;
    let (mut met, mut held) = (false, false);
    let (mut lulled, mut last, mut quiet): (usize, Option<Dir>, u8) = (0, None, 0);
    for n in 0..100 {
        let s = &c.state;
        if s.hero.place != place {
            break;
        }
        if s.view.prompt.is_some() || s.view.status.is_none() {
            c.keys(r"\e").await?;
            continue;
        }
        if s.view.engulfed {
            c.keys("Fj").await?;
            continue;
        }
        if s.hero.at != stairs {
            let Some(direction) = s.hero.at.toward(stairs) else {
                break;
            };
            let next = s.hero.at.step(direction, 1);
            if next.is_some_and(|q| s.monster_at(q).is_some()) {
                c.play(Request::Fight {
                    direction,
                    count: 1,
                    hp: 0,
                })
                .await?;
            } else {
                c.keys(direction.key()).await?;
            }
            continue;
        }
        let gone = s.hero.form != form;
        if !met && s.pressed(2) {
            (met, end) = (true, s.hero.turn + most);
        }
        // Whoever holds it is struck, and lets go when it is dead.
        let leaves = s.hero.turn >= end || s.hero.below(low) || gone || quiet > 6;
        if leaves && !held {
            let fled = s.hero.below(low) || gone;
            let left = if fled || met {
                usize::MAX
            } else {
                s.foes_in(6).filter(|m| m.hostile()).count()
            };
            c.keys("<").await?;
            if c.state.hero.place != place {
                return Ok(Trip { left });
            }
            held = true;
            continue;
        }
        held = false;
        if lulled < lulls && flee::lull(c, lulled).await? {
            lulled += 1;
            continue;
        }
        let s = &c.state;
        let foes: Vec<Dir> = s
            .foes_in(1)
            .filter(|m| m.hostile() && !s.spare(m))
            .filter_map(|m| s.hero.at.toward(m.at))
            .collect();
        // One blow after another at the same one.
        let kept = last.filter(|d| foes.contains(d));
        if let Some(direction) = kept.or_else(|| foes.get(i / 3 % foes.len().max(1)).copied()) {
            last = Some(direction);
            c.play(Request::Fight {
                direction,
                count: 1,
                hp: 0,
            })
            .await?;
            continue;
        }
        if shots::shoot(c, i / 2 + n).await? {
            continue;
        }
        quiet += u8::from(met);
        let count = if c.state.pressed(6) { 1 } else { 5 };
        c.play(Request::search(count)).await?;
    }
    Ok(Trip { left: usize::MAX })
}
