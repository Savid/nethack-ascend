//! A fight, a few turns at a time: copies strike whoever stands beside them in one order or another, and the hero goes on as the
//! one that came out best. The sooner it chooses again, the more often the dice are with it.

use std::time::Duration;

use super::{castle, flee, loot, shots};
use crate::copies::{Tried, Verdict};
use crate::geom::{Branch, Dir, Place, Square};
use crate::map::{Level, Terrain};
use crate::moves::{climb, heal};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::State;
use crate::text::Conditions;

const COPIES: usize = 64;
/// The turns a copy fights for.
const TURNS: i64 = 8;
const LONGEST: Duration = Duration::from_secs(3);

impl State {
    /// How well it stands in a fight that began at `from`.
    fn fares(&self, from: &State) -> i64 {
        let h = &self.hero;
        let hp = 1000 * i64::from(h.hp) / i64::from(h.hp_max.max(1));
        let kills = self.kills.len().saturating_sub(from.kills.len()) as i64;
        let worn = |s: &State| 110 * i64::from(10 - s.hero.ac);
        let ill = h.polymorphed || h.is(Conditions::DEADLY) || h.is(Conditions::HELD) || h.is(Conditions::BLIND);
        // Another body ends either, and little else does: one that Juiblex has swallowed is dead in some turns.
        let lost = h.is(Conditions(Conditions::SICK.0 | Conditions::SLIMED.0)) && self.shifter().is_none();
        // A lich burns slowly there, and fought on till it went under.
        let lost = lost || self.in_lava();
        let raised = 400 * i64::from(h.xl) - 400 * i64::from(from.hero.xl);
        hp + 80 * kills + raised + worn(self) + 40 * self.edge() - self.risk() + if self.shut_out() { 100 } else { 0 }
            - self.wronged(from)
            - if hp < 250 { 400 } else { 0 }
            - if ill { 200 } else { 0 }
            - if lost { 4000 } else { 0 }
    }
}

impl State {
    /// The step to where fewer can stand beside it.
    fn nook(&self) -> Option<Dir> {
        let level = self.level()?;
        let room = |at: Square| at.around().filter(|(_, q)| level.open(*q)).count();
        let boulders = self.boulders();
        let free = |at: Square| {
            let plain = level.terrain(at) == Terrain::Floor && level.trap(at).is_none() && !boulders.contains(&at);
            plain && self.monster_at(at).is_none()
        };
        let steps = self
            .hero
            .at
            .around()
            .filter(|(_, q)| free(*q))
            .map(|(d, q)| (room(q), d));
        let (least, dir) = steps.min_by_key(|(room, _)| *room)?;
        (least + 1 < room(self.hero.at)).then_some(dir)
    }
}

/// Fights on for a few turns. Says whether a copy lived through it.
pub async fn on(g: &mut Game) -> Result<bool, Halt> {
    let from = g.state.clone();
    let set = g.copies(COPIES, "a brawl", |i, c| {
        Box::pin(async move {
            c.copy = true;
            bout(c, i).await
        })
    });
    let judge = |t: &Tried<()>| match &t.out {
        Err(Halt::Over(_) | Halt::Lost(_)) => Verdict::Never,
        _ if t.died() || t.log.is_empty() => Verdict::Never,
        // One in which no time passed has all its HP, and has done nothing.
        _ if t.state.hero.turn == from.hero.turn && t.state.kills.len() == from.kills.len() => Verdict::Never,
        _ => Verdict::Worth(t.state.fares(&from)),
    };
    let Some(best) = set.within(LONGEST).best(judge).await else {
        return Ok(false);
    };
    let worth = best.state.fares(&from);
    let copy = best.index;
    g.replay(best.log).await?;
    let turns = g.state.hero.turn - from.hero.turn;
    let killed = g.state.kills.len().saturating_sub(from.kills.len());
    if turns == 0 && killed == 0 {
        return Ok(false);
    }
    tracing::info!(worth, turns, killed, copy, hp = g.state.hero.hp, foes = %g.state.about(), "a brawl");
    Ok(true)
}

/// One copy's bout.
pub async fn bout(c: &mut Game, index: usize) -> Result<(), Halt> {
    let (place, end) = (c.state.hero.place, c.state.hero.turn + TURNS);
    let mut draw = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let pause = (index >= 4).then_some(index / 4 % 8);
    if index % 8 == 6 {
        for _ in 0..2 {
            let Some(dir) = c.state.nook() else { break };
            c.keys(dir.key()).await?;
        }
    }
    // At Medusa's a flock of ravens comes at once, and no dig is done among them.
    let isle = c.state.level().is_some_and(|l| l.isles()) || c.state.hero.place == Place::new(Branch::Quest, 1);
    match index % 4 {
        0 if isle && index % 8 == 4 && flee::up(c).await? => return Ok(()),
        1 if flee::away(c).await? => return Ok(()),
        2 if castle::shut(c).await? => {}
        3 if index % 8 == 7 && c.state.hero.below(50) && loot::try_out(c, index / 8).await? => {}
        3 if flee::zap(c, index / 4).await? => {}
        _ => {}
    }
    // Those it cannot strike where it stands, as past a door's corner.
    let mut vain: Vec<Dir> = Vec::new();
    for n in 0..24 {
        if c.state.hero.turn >= end || c.state.hero.place != place {
            break;
        }
        if flee::guarded(&c.state) {
            c.keys(r"Croesus\r").await?;
            continue;
        }
        if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
            c.keys(r"\e").await?;
            continue;
        }
        if c.state.view.engulfed {
            c.keys("FjFj").await?;
            continue;
        }
        if climb(c).await? {
            continue;
        }
        if c.state.hero.below(60) && index % 4 < 2 && shots::mend(c).await? {
            continue;
        }
        if c.state.hurt() {
            match heal(c).await {
                Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
                healed => {
                    healed?;
                    continue;
                }
            }
        }
        if index.is_multiple_of(2) && shots::shoot(c, index / 2 + n / 6).await? {
            continue;
        }
        if n == 0 && flee::arm(c).await? {
            continue;
        }
        if pause == Some(n) {
            c.play(Request::search(1)).await?;
            continue;
        }
        let at = c.state.hero.at;
        let mut foes: Vec<(u16, Dir)> = c
            .state
            .foes_in(1)
            .filter(|m| !c.state.spare(m))
            .filter_map(|m| Some((m.species.map_or(0, |s| s.info().hit), at.toward(m.at)?)))
            .collect();
        foes.retain(|(_, dir)| !vain.contains(dir));
        foes.sort_by_key(|(hit, _)| std::cmp::Reverse(*hit));
        draw ^= draw << 13;
        draw ^= draw >> 7;
        draw ^= draw << 17;
        let pick = if draw.is_multiple_of(3) {
            draw as usize / 3 % foes.len().max(1)
        } else {
            0
        };
        match foes.get(pick) {
            Some((_, direction)) => {
                let (direction, count, hp) = (*direction, 1, 0);
                let turn = c.state.hero.turn;
                match c.play(Request::Fight { direction, count, hp }).await {
                    Err(Halt::Refused(_)) => {}
                    struck => struck?,
                }
                if c.state.hero.turn == turn && c.state.hero.at == at {
                    vain.push(direction);
                }
            }
            None if shots::shoot(c, index / 2 + n).await? => {}
            None if c.state.pressed(4) => c.play(Request::search(1)).await?,
            None => break,
        }
    }
    Ok(())
}

/// Fights while there is something to fight.
pub async fn out(g: &mut Game) -> Result<(), Halt> {
    let place = g.state.hero.place;
    for _ in 0..12 {
        if !loot::beg(g).await? && !on(g).await? {
            // No copy may look at the level below first, but where all of them died it is the better one.
            // What lava is beside a hole runs into it.
            let at = g.state.hero.at;
            let dry = |l: &Level| l.digs_down() && !at.around().any(|(_, q)| l.terrain(q) == Terrain::Lava);
            let down = g.state.level().is_some_and(dry) && !g.state.view.engulfed;
            if let Some(l) = g.state.digger().filter(|_| down && g.state.hero.below(50)) {
                tracing::info!(foes = %g.state.about(), "out through the floor");
                return g.keys(format!("z{l}>")).await;
            }
            return Err(Stop::Fight.into());
        }
        if !g.state.pressed(2) || g.state.hero.place != place {
            break;
        }
    }
    Ok(())
}
