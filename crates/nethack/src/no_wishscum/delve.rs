//! Its way down through a floor where something comes at it: at Medusa's, and through the mazes below her. A dig takes a pick-axe
//! some 18 turns, so the hero writes the name in the dust first, which nothing but humans and minotaurs strikes past, and digs on
//! without a blow, which would wipe it out.

use std::time::Duration;

use super::flee;
use super::live::shifted;
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::Square;
use crate::guard::Refusal;
use crate::map::route::Reach;
use crate::map::{Level, Terrain};
use crate::moves::heal;
use crate::play::{Game, Halt, Stop};
use crate::state::State;
use crate::text::Said;

const COPIES: usize = 32;
/// Those of a first set where nobody is within so many squares.
const FEW: usize = 4;
const QUIET: u8 = 8;
const LONGEST: Duration = Duration::from_secs(8);
/// Steps of a copy, of which a dig takes about ten where it is broken off every other turn.
const STEPS: usize = 60;

/// How a dig ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Through,
    /// The floor is too hard: no hole goes through the Castle's.
    Hard,
    /// No copy came through.
    Not,
}

impl State {
    /// The floors to dig, the best first: water beside one runs into the hole one time in two and more, and what is near is soon dug.
    fn floors(&self) -> Vec<Square> {
        let Some(level) = self.level() else { return Vec::new() };
        let near = Reach::new(level, self.hero.at, &self.way(&[]));
        let wet = |s: &Square| s.around().filter(|(_, q)| level.terrain(*q) == Terrain::Water).count() as u32;
        let fit = |s: &Square| {
            let lava = s.around().any(|(_, q)| level.terrain(q) == Terrain::Lava);
            level.trap(*s).is_none() && !level.shop(*s) && !lava
        };
        // Blind on a level it has not seen, it digs where it stands.
        let under = Some(self.hero.at).filter(|s| matches!(level.terrain(*s), Terrain::Unseen | Terrain::Rock));
        let floors = level.squares(Terrain::Floor).chain(under).filter(fit);
        let mut all: Vec<(u32, Square)> = floors.filter_map(|s| Some((near.cost(s)? + 12 * wet(&s), s))).collect();
        all.sort_by_key(|(cost, s)| (*cost, s.cell()));
        all.into_iter().map(|(_, s)| s).collect()
    }
}

/// Digs down in copies, and goes as the first that comes through. A copy is stopped short of the new level, and the game falls first.
pub async fn through(g: &mut Game) -> Result<Ended, Halt> {
    // All of a set play at once, till the first is through: with nobody near a few come down as well, at an eighth of the time.
    // On Medusa's isle the sea may run into the first hole.
    if !g.state.pressed(QUIET) && !g.state.level().is_some_and(Level::isles) {
        match holes(g, FEW, COPIES / FEW).await? {
            Ended::Not => {}
            ended => return Ok(ended),
        }
    }
    holes(g, COPIES, 1).await
}

/// One set of so many copies, which are those of a full one by steps of `apart`.
async fn holes(g: &mut Game, count: usize, apart: usize) -> Result<Ended, Halt> {
    let set = g.copies(count, "a hole", move |i, c| {
        let i = i * apart;
        Box::pin(async move {
            c.copy = true;
            shifted(c, i / 4 % 4).await?;
            delve(c, i).await
        })
    });
    let (place, had) = (g.state.hero.place, g.state.fills());
    let judge = |t: &Tried<Ended>| {
        tracing::debug!(copy = t.index, out = ?t.out, steps = t.log.len(), turn = t.state.hero.turn, hp = t.state.hero.hp, at = ?t.state.hero.at, said = ?t.state.view.messages.last(), about = %t.state.about(), "a delve");
        match t.out {
            // The sea ran into its first hole, and washed four scrolls of charging blank.
            Ok(Ended::Through) | Err(Halt::Refused(Refusal::Fishes)) if t.state.fills() < had => Verdict::Worth(2),
            Err(Halt::Refused(Refusal::Fishes)) if !t.state.hero.below(20) => Verdict::Take,
            Ok(Ended::Through) => Verdict::Take,
            Ok(Ended::Hard) => Verdict::Worth(1),
            _ => Verdict::Never,
        }
    };
    let Some(best) = set.within(LONGEST).best(judge).await else {
        return Ok(Ended::Not);
    };
    if matches!(best.out, Ok(Ended::Hard)) {
        return Ok(Ended::Hard);
    }
    tracing::info!(
        copy = best.index,
        isle = g.state.level().is_some_and(Level::isles),
        "a hole"
    );
    let index = best.index * apart;
    g.replay(best.log).await?;
    // The very dig that the copy fell by, on the same dice.
    if g.state.hero.place == place {
        g.keys(digs(&g.state)?).await?;
    }
    if g.state.hero.place == place {
        delve(g, index).await
    } else {
        Ok(Ended::Through)
    }
}

/// The keys of a dig: a wand takes one turn for what takes a pick-axe many.
fn digs(s: &State) -> Result<String, Halt> {
    if s.hovers() {
        return Ok(">".to_owned());
    }
    let wand = s.pack.find(|i| i.kind == Kind::WAN_DIGGING && i.spe > 0);
    let pick = s.pack.find(|i| s.digs_with(i));
    match (wand.and_then(|i| i.letter), pick.and_then(|i| i.letter)) {
        (Some(w), _) => Ok(format!("z{w}>")),
        (None, Some(p)) => Ok(format!("a{p}>")),
        // Off Medusa's isle leads no other way.
        _ => {
            let empty = s.wrests().ok_or_else(|| Stop::Lacks(Kind::PICK_AXE.to_string()))?;
            Ok(format!("z{empty}>"))
        }
    }
}

/// One dig, till it is through: the `index` tells where, and what it does about those that come.
async fn delve(c: &mut Game, index: usize) -> Result<Ended, Halt> {
    let place = c.state.hero.place;
    let writes = !index.is_multiple_of(4);
    let mut wrote: Option<(Square, i32)> = None;
    let mut blown = i64::MIN / 2;
    for n in 0..STEPS {
        if c.state.hero.place != place {
            return Ok(Ended::Through);
        }
        if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
            c.keys(r"\e").await?;
            continue;
        }
        if c.state.view.engulfed {
            c.keys("FjFj").await?;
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
        if index % 4 == 1 && c.state.pressed(2) && c.state.hero.turn > blown + 15 {
            blown = c.state.hero.turn;
            if flee::blow(c, false).await? {
                continue;
            }
        }
        if index % 4 == 3 && n < 4 && flee::zap(c, index / 4 + n).await? {
            continue;
        }
        // A dig begun goes on where it is.
        let begun = c.state.level().is_some_and(|l| l.trap(c.state.hero.at).is_some());
        if !begun {
            let floors = c.state.floors();
            let to = *floors
                .get(if n == 0 {
                    index / 8 % floors.len().clamp(1, 3)
                } else {
                    0
                })
                .ok_or_else(|| Stop::NoWay("a floor to dig".to_owned()))?;
            let dry = wrote.is_none_or(|(at, _)| at != c.state.hero.at);
            if to != c.state.hero.at && (n == 0 || dry) && !flee::dash(c, to).await? {
                return Ok(Ended::Not);
            }
        }
        let (at, hp) = (c.state.hero.at, c.state.hero.hp);
        // Struck there, it takes the name for scuffed.
        let stale = wrote.is_none_or(|(on, had)| on != at || had > hp + 6);
        if writes && stale && !begun && c.state.pack.free_hand() || writes && stale && begun && c.state.pressed(1) {
            flee::write(c).await?;
            wrote = Some((at, c.state.hero.hp));
            if c.state.hero.place != place {
                continue;
            }
        }
        let turn = c.state.hero.turn;
        let keys = digs(&c.state)?;
        c.keys(keys.as_str()).await?;
        // A zap goes through any floor that is not hard. Told so, the hero looks for the vibrating square, and wrests nothing there.
        let pit = keys.starts_with('z') && c.state.view.messages.iter().any(|m| m.contains("ou dig a pit in"));
        if pit && c.state.hero.place == place {
            c.state.floor_is_hard();
            return Ok(Ended::Hard);
        }
        let hard = |m: &String| Said::read(m).any(|s| s == Said::HardFloor);
        if c.state.hero.place == place && c.state.view.messages.iter().any(hard) {
            return Ok(Ended::Hard);
        }
        if c.state.hero.turn == turn && n > 20 && !begun {
            return Ok(Ended::Not);
        }
    }
    Ok(Ended::Not)
}
