//! The way back up past Medusa's level, for one that took the Castle before the Quest: by a scroll of teleportation that is cursed, or read
//! in confusion. That takes it to any level down to a little below where it stands (`teleport.c` `random_teleport_level`), and copies read
//! it for one that takes it near the Quest's portal. They tell of levels it has been on alone: where none comes to such a one, the game
//! itself reads, and goes above hers three times in five.

use super::live::shifted;
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::Branch;
use crate::kit::Goal;
use crate::play::{Game, Halt};
use crate::state::{Bless, State};
use crate::text::Conditions;

const SETS: usize = 3;
const COPIES: usize = 64;

impl State {
    /// Whether Medusa's level lies between it and the Bell. One that has had the wand strands on that level itself: a Monk whose jump
    /// ended there stood on it for the rest of the game.
    pub fn strands(&self) -> bool {
        let isle = || self.reached.contains(&Goal::Wand) && self.level().is_some_and(|l| l.isles());
        !self.reached.contains(&Goal::Bell) && self.in_branch(Branch::Doom) && (self.past_medusa() || isle())
    }

    pub fn jumper(&self) -> Option<char> {
        let dazed = self.hero.is(Conditions::CONFUSED);
        let jumps = |i: &crate::state::Item| {
            i.is(Kind::SCR_TELEPORTATION, Bless::Cursed) || dazed && i.kind == Kind::SCR_TELEPORTATION
        };
        self.pack.find(jumps).and_then(|i| i.letter)
    }

    /// Whether it goes up again now: once the wand has granted all it does.
    pub fn jumps(&self) -> bool {
        self.strands() && self.grown_up() && self.jumper().is_some()
    }
}

/// Jumps, and stays where that takes it. Says whether it read.
pub async fn up(g: &mut Game) -> Result<bool, Halt> {
    let blind = g.state.hero.is(Conditions::BLIND);
    let Some(l) = g.state.jumper().filter(|_| g.state.jumps() && !blind) else {
        return Ok(false);
    };
    let portal = g.state.dungeon.way_into(Branch::Quest).map(|(from, _)| from.level);
    let from = g.state.hero.place;
    // Each level that it has to go up costs more than one down, which it digs through.
    let judge = |t: &Tried<()>| {
        let (to, portal) = (t.state.hero.place, portal.unwrap_or_default());
        match i64::from(to.level) - i64::from(portal) {
            _ if t.out.is_err() || t.died() || to.branch != Branch::Doom || to == from || t.state.past_medusa() => {
                Verdict::Never
            }
            0 => Verdict::Take,
            n if n > 0 => Verdict::Worth(-3 * n),
            n => Verdict::Worth(n),
        }
    };
    let mut best = None;
    for n in 0..if portal.is_some() { SETS } else { 0 } {
        let set = g.copies_from(n * COPIES, COPIES, "a jump", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                leap(c, l, portal).await
            })
        });
        if set.better(&mut best, judge).await {
            break;
        }
    }
    let read = best.is_some();
    match best {
        Some((_, best)) => {
            g.replay(best.log).await?;
        }
        None => leap(g, l, portal).await?,
    }
    tracing::info!(read, ?portal, from = from.level, to = g.state.hero.place.level, text = %g.state.progress().summary, said = ?g.state.view.messages, "a jump past Medusa's level");
    Ok(true)
}

/// Reads the scroll. A hero that steers is asked for the level: a Rogue whose ring did that gave no answer, and lost three scrolls.
async fn leap(g: &mut Game, scroll: char, portal: Option<u8>) -> Result<(), Halt> {
    /// Above Medusa's level in every game, and no higher than the Quest's portal ever is (`dungeon.lua`).
    const ABOVE: u8 = 11;
    g.keys(format!("r{scroll}")).await?;
    g.answer("To what level", format!(r"{}\r", portal.unwrap_or(ABOVE)))
        .await?;
    Ok(())
}
