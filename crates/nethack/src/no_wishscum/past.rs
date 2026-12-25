//! The way past what it grows on: the Quest first, for its Bell, while it is still above Medusa's level. No hero that has not wished
//! for the means crosses the water there on its way back up. Then the Castle, and on from there.

use super::live::{search, stretch};
use super::{brawl, loot};
use crate::call::{self, Decision};
use crate::geom::{Branch, Place};
use crate::kit::Goal;
use crate::moves::{back, mend, take_stairs};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::State;

impl State {
    /// The level of the Quest's portal, while it is there that the hero goes next.
    pub fn errand(&self) -> Option<Place> {
        let due = self.reached.contains(&Goal::Xl) && !self.reached.contains(&Goal::Bell);
        let (outside, _) = self.dungeon.way_into(Branch::Quest).filter(|_| due)?;
        (!self.past_medusa()).then_some(outside)
    }

    /// How far on it is with what it goes for, beside what it has grown to.
    pub fn on_way(&self) -> i64 {
        let place = self.hero.place;
        match self.errand() {
            _ if self.reached.contains(&Goal::Wand) => 1000 + self.along(),
            Some(_) if place.branch == Branch::Quest => {
                400 + 10 * i64::from(place.level) + if self.legs.quest.admitted { 50 } else { 0 }
            }
            Some(to) => 250 - 5 * i64::from((self.dungeon.depth(to) - self.depth()).abs()),
            None => 5 * i64::from(self.depth()) + self.siege(),
        }
    }
}

/// Goes on toward the Quest and through it, or by the other rulesets' way past the Castle. Says whether there was anything to do.
pub async fn on(g: &mut Game) -> Result<bool, Halt> {
    let place = g.state.hero.place;
    let past = g.state.grown_up() && !g.state.grants();
    let Some(to) = g.state.errand().or(past.then_some(place)) else {
        return Ok(false);
    };
    if loot::tidy(g).await? {
        return Ok(true);
    }
    mend(g, 80).await?;
    let went = match () {
        _ if past || place == to || place.branch == Branch::Quest => leg(g).await,
        _ if place.branch != to.branch => back(g).await,
        _ if place.level < to.level => return Ok(false),
        _ => up(g).await,
    };
    match went {
        // It may be that something stands in the way, or that the way is hidden.
        Err(Halt::Stopped(why)) => {
            tracing::info!(%why, text = %g.state.progress().summary, "a leg that ends");
            if matches!(why, Stop::Fight) && g.state.pressed(2) {
                return brawl::out(g).await.map(|()| true);
            }
            stretch(g).await.map(|()| true)
        }
        went => went.map(|()| true),
    }
}

/// The next move of the leg it stands on.
async fn leg(g: &mut Game) -> Result<(), Halt> {
    match call::next(&g.state, None) {
        Decision::Play(m) => {
            tracing::info!(?m, text = %g.state.progress().summary, "a leg");
            Box::pin(m.play(g)).await
        }
        Decision::Stuck(why) => Err(Stop::Stuck(why.text()).into()),
    }
}

/// Goes up a level, once it has found the way.
async fn up(g: &mut Game) -> Result<(), Halt> {
    let place = g.state.hero.place;
    let Some(at) = g.state.level().and_then(|l| l.up()) else {
        let dry = g.state.been(place).dry > 0;
        return if dry { search(g).await } else { stretch(g).await };
    };
    match take_stairs(g, at, true).await {
        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
            g.play(Request::search(10)).await?;
            search(g).await
        }
        went => went,
    }
}
