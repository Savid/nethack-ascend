//! The way back up past Medusa's level, for one that took the Castle before the Quest: by a scroll of teleportation that is cursed. That
//! takes it to any level down to a little below where it stands (`teleport.c` `random_teleport_level`), and above hers three times in
//! five. In the body of a gargoyle, over the water and up through the mazes, one of five came there.

use crate::data::Kind;
use crate::geom::Branch;
use crate::kit::Goal;
use crate::play::{Game, Halt};
use crate::state::{Bless, State};
use crate::text::Conditions;

impl State {
    /// Whether Medusa's level lies between it and the Bell. One that has had the wand strands on that level itself: a Monk whose jump
    /// ended there stood on it for the rest of the game.
    pub fn strands(&self) -> bool {
        let isle = || self.reached.contains(&Goal::Wand) && self.level().is_some_and(|l| l.isles());
        !self.reached.contains(&Goal::Bell) && self.in_branch(Branch::Doom) && (self.past_medusa() || isle())
    }

    pub fn jumper(&self) -> Option<char> {
        let jumps = |i: &crate::state::Item| i.is(Kind::SCR_TELEPORTATION, Bless::Cursed);
        self.pack.find(jumps).and_then(|i| i.letter)
    }

    /// Whether it goes up again now: once the wand has granted all it does.
    pub fn jumps(&self) -> bool {
        self.strands() && self.grown_up() && self.jumper().is_some()
    }
}

/// Jumps, and stays where that takes it: the game itself reads, and no copy looks first. Says whether it read.
pub async fn up(g: &mut Game) -> Result<bool, Halt> {
    let blind = g.state.hero.is(Conditions::BLIND);
    let Some(l) = g.state.jumper().filter(|_| g.state.jumps() && !blind) else {
        return Ok(false);
    };
    g.keys(format!("r{l}")).await?;
    tracing::info!(text = %g.state.progress().summary, said = ?g.state.view.messages, "a jump past Medusa's level");
    Ok(true)
}
