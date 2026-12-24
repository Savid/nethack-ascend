//! What a hero with one life does, who plays in no copy and goes back to no save: she sees to herself first, looks each level
//! over, and goes down.

use crate::call::{Decision, Move, Why, unsteady};
use crate::look::roam;
use crate::moves::{rest, take_stairs};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::State;

pub fn next(s: &State, last: Option<&Result<(), Halt>>) -> Decision {
    match last {
        Some(Err(halt)) => Decision::Stuck(Why::Stopped(halt.clone())),
        _ if s.pinned() || unsteady(s) => Decision::Play(Move::Steady),
        _ => Decision::Play(Move::Delve),
    }
}

/// Explores the level a while. Once nothing new comes of that, she looks for the ways it does not know of, and goes down.
pub async fn delve(g: &mut Game) -> Result<(), Halt> {
    /// How many stretches she looks for the stairs, locked doors and hidden ways among them.
    const STRETCHES: usize = 120;
    let stood = |s: &State| (s.hero.at, s.hero.turn);
    let from = stood(&g.state);
    let near = Some(2);
    g.play(Request::Explore { count: 10, near }).await?;
    if stood(&g.state) != from {
        return Ok(());
    }
    // What is near ends each walk. It comes to her in a few turns, or never will.
    for _ in 0..3 {
        if g.state.met(3) && !g.state.pressed(1) {
            rest(g, 5, 1).await?;
        }
    }
    if g.state.pressed(1) {
        return Ok(());
    }
    roam(g, 0, STRETCHES, None, |s| s.stairs_down().is_some(), |_| false).await?;
    let down = g.state.stairs_down();
    let down = down.ok_or_else(|| Stop::NoWay("the stairs down".to_owned()))?;
    take_stairs(g, down, false).await
}
