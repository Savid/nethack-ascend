//! The way past what it grows on: the Quest first, for its Bell, while it is still above Medusa's level. No hero that has not wished
//! for the means crosses the water there on its way back up. Then the Castle, and on from there.

use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;

use super::live::{search, shifted, stretch};
use super::{brawl, castle, flee, jump, loot, quest, shape, tower};
use crate::call::{self, Decision, Move};
use crate::copies::{Tried, Verdict};
use crate::data::role::Role;
use crate::geom::{Branch, Place, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::map::route::Reach;
use crate::map::{Terrain, TrapKind};
use crate::moves::{back, mend, take_stairs, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::State;
use crate::text::Conditions;

/// The copies of a look for the portal, and how long that takes at the most.
const COPIES: usize = 48;
const LONGEST: Duration = Duration::from_secs(15);
/// Looks for the stairs up in vain, after which it goes on without the Bell.
const VAIN: u8 = 12;

impl State {
    /// Where the level's magic portal is, once somebody has seen it.
    pub fn portal_here(&self) -> Option<Square> {
        Some(self.level()?.trap_of(TrapKind::MagicPortal)?.at)
    }

    /// Whether it takes the Bell before the Castle, as those do whose nemesis is no worse than what guards the wand.
    pub fn quests(&self) -> bool {
        const FIRST: [Role; 3] = [Role::Samurai, Role::Valkyrie, Role::Barbarian];
        let first = FIRST.contains(&self.hero.role) || self.reached.contains(&Goal::Wand);
        first && !self.reached.contains(&Goal::Bell) && !self.found.quit && quest::walks(self)
    }

    /// Whether it will come back up from the level below, and so has to come to that by the stairs.
    pub fn returns(&self) -> bool {
        let portal = self.dungeon.way_into(Branch::Quest).map(|(from, _)| from.level);
        self.in_branch(Branch::Doom) && self.quests() && portal.is_some_and(|p| self.hero.place.level >= p)
    }

    /// The level of the Quest's portal, while it is there that the hero goes next.
    pub fn errand(&self) -> Option<Place> {
        let back = self.jumps();
        let due = self.quests() && (back || self.reached.contains(&Goal::Xl));
        let (outside, _) = self.dungeon.way_into(Branch::Quest).filter(|_| due)?;
        // One that turned back in the Valley was taken for thrown out of Gehennom, and sent there again from a save.
        (back || !self.past_medusa() && !self.in_gehennom()).then_some(outside)
    }

    /// How far on it is with what it goes for, beside what it has grown to.
    pub fn on_way(&self) -> i64 {
        let place = self.hero.place;
        // One that gave the Quest up is further on than it was in there, or its seat would go back into it for ever.
        let done = if self.found.quit || self.found.quits { 3000 } else { 0 };
        done + match self.errand() {
            // On the way back each level nearer the portal is a gain, and to be out of it one more.
            _ if place.branch == Branch::Quest && self.homeward() => -20 * i64::from(place.level),
            _ if place.branch == Branch::Quest => {
                let beaten = self.killed(self.hero.role.info().nemesis).is_some();
                2000 + 20 * i64::from(place.level) + 100 * (i64::from(self.legs.quest.admitted) + i64::from(beaten))
            }
            _ if self.reached.contains(&Goal::Wand) => 1000 + 10 * self.along(),
            Some(to) => 250 - 5 * i64::from((self.dungeon.depth(to) - self.depth()).abs()),
            None => 5 * i64::from(self.depth()) + self.siege(),
        }
    }
}

/// Goes on toward the Quest and through it, or by the other rulesets' way past the Castle. Says whether there was anything to do.
pub async fn on(g: &mut Game) -> Result<bool, Halt> {
    let place = g.state.hero.place;
    // One that lacks the Bell and is above Medusa's level again grows there till the Quest takes it.
    let bound = !g.state.quests() || g.state.past_medusa();
    let past = g.state.grown_up() && g.state.errand().is_none() && bound;
    if !past && g.state.errand() == Some(place) {
        quest::tires(g);
    }
    let Some(to) = g.state.errand().or(past.then_some(place)) else {
        return Ok(false);
    };
    if loot::tidy(g).await? || past && shape::shift(g).await? {
        return Ok(true);
    }
    if jump::up(g).await? {
        return Ok(true);
    }
    mend(g, 80).await?;
    let went = match () {
        // Whoever has no way back up to the Quest goes on down without its Bell.
        _ if past && g.state.in_branch(Branch::Doom) && !g.state.pack.relics().amulet && g.state.errand().is_none() => {
            castle::fall(g).await
        }
        _ if past && g.state.pack.relics().candelabrum && g.state.wants_candles() => tower::candles(g).await,
        // Down there each leg tries its own ways in copies.
        _ if past => match call::next(&g.state, None) {
            Decision::Play(m) => {
                let r = g.state.pack.relics();
                let m = match m {
                    Move::Steady if g.state.presses_on() => Move::Vlad,
                    Move::Quest if g.state.errand().is_none() && !r.candelabrum => Move::Vlad,
                    Move::Quest if g.state.errand().is_none() && !r.book => Move::Book,
                    m => m,
                };
                tracing::info!(?m, text = %g.state.progress().summary, "a leg");
                played(m, g).await
            }
            Decision::Stuck(why) => Err(Stop::Stuck(why.text()).into()),
        },
        _ if !past && place == to && g.state.portal_here().is_none() => portal(g).await,
        _ if !past && place == to => quest::enter(g).await,
        _ if place.branch == Branch::Quest => leg(g).await,
        _ if place.branch != to.branch => back(g).await,
        _ if place.level < to.level => return Ok(false),
        _ => up(g).await,
    };
    match went {
        // It goes on from here.
        Err(Halt::Stopped(Stop::Alone)) if past => Ok(true),
        // It may be that something stands in the way, or that the way is hidden.
        Err(Halt::Stopped(why)) => {
            tracing::info!(%why, text = %g.state.progress().summary, "a leg that ends");
            if matches!(why, Stop::Fight | Stop::Hurt) && g.state.pressed(2) {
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
        Decision::Play(m) => venture(g, m).await,
        Decision::Stuck(why) => Err(Stop::Stuck(why.text()).into()),
    }
}

/// How a copy stood after a step: how good that is, and how much of its log leads there.
#[derive(Clone, Copy, Debug)]
pub struct Mark {
    turn: i64,
    worth: i64,
    steps: usize,
}

impl State {
    pub fn mark(&self, steps: usize) -> Mark {
        let h = &self.hero;
        let hp = 100 * i64::from(h.hp) / i64::from(h.hp_max.max(1));
        let hurt = 5 * (70 - hp).max(0) + 10 * (45 - hp).max(0);
        // What asks a question hides how it stands, and is no place to stop at.
        let asked = self.view.prompt.is_some() || self.view.status.is_none();
        let ill = h.is(Conditions::DEADLY) || h.polymorphed;
        let worth = 300 * self.reached.len() as i64 + 3 * self.on_way() + self.grown() + 25 * self.kills.len() as i64
            - hurt
            - self.risk()
            - if asked { 2000 } else { 0 }
            - if ill { 400 } else { 0 };
        Mark {
            turn: h.turn,
            worth,
            steps,
        }
    }
}

/// A move of the other rulesets. Its type is written out, as one of them plays this very file.
fn played(m: Move, g: &mut Game) -> BoxFuture<'_, Result<(), Halt>> {
    Box::pin(m.play(g))
}

/// Plays a move of a leg in copies, which see to themselves on the way, and goes on as the best of them stood at its best.
async fn venture(g: &mut Game, m: Move) -> Result<(), Halt> {
    /// Turns that a copy must have lived past the moment it is played up to, and those it goes on for at the most.
    const LIVED: i64 = 25;
    const TURNS: i64 = 300;
    /// When a copy begins nothing more, so that it is back in time.
    const LATE: Duration = Duration::from_secs(8);
    let from = g.state.hero.turn;
    let until = g.clock.now() + LATE;
    let set = g.copies(COPIES, "a leg", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            c.marks.clear();
            for n in 0..40 {
                if c.state.hero.turn > from + TURNS || c.clock.now() > until {
                    break;
                }
                let zaps = n < 4 && i % 3 == 1 && flee::zap(c, i / 3 + n).await?;
                if zaps || flee::stand(c).await? || loot::dress(c).await? || loot::feed(c).await? {
                    continue;
                }
                if c.state.hero.below(if i % 2 == 0 { 50 } else { 75 }) && !c.state.pressed(4) {
                    mend(c, 90).await?;
                }
                let next = if n == 0 {
                    m
                } else {
                    match call::next(&c.state, None) {
                        Decision::Play(m) => m,
                        Decision::Stuck(_) => break,
                    }
                };
                let turn = c.state.hero.turn;
                match played(next, c).await {
                    // The fight it lost patience with goes on in another way, or somewhere else.
                    Err(Halt::Stopped(_) | Halt::Refused(_)) if c.state.hero.turn > turn => {}
                    went => went?,
                }
            }
            Ok(())
        })
    });
    let best_mark = move |t: &Tried<()>| {
        let end = if t.died() { t.state.hero.turn - LIVED } else { i64::MAX };
        let marks = t.marks.iter().filter(|k| k.turn <= end && k.turn > from);
        marks.max_by_key(|k| (k.worth, k.turn)).copied()
    };
    let judge = |t: &Tried<()>| best_mark(t).map_or(Verdict::Never, |k| Verdict::Worth(k.worth));
    let best = set.within(LONGEST).best(judge).await.ok_or(Stop::Fight)?;
    let mark = best_mark(&best).ok_or(Stop::Fight)?;
    let mut log = best.log;
    log.truncate(mark.steps);
    g.replay(log).await?;
    tracing::info!(?m, copy = best.index, turns = g.state.hero.turn - from, mark.worth, text = %g.state.progress().summary, foes = %g.state.about(), "a leg");
    Ok(())
}

/// Finds the Quest's portal, which shows to nobody until it is stepped on: each copy paces a part of the floor of its own, and the
/// hero goes the way of the one that was taken through.
pub async fn portal(g: &mut Game) -> Result<(), Halt> {
    let Some(level) = g.state.level() else {
        return Err(Stop::NoWay("the Quest's portal".to_owned()).into());
    };
    let near = Reach::new(level, g.state.hero.at, &g.state.way(&g.state.boulders()));
    let floor = level.squares(Terrain::Floor);
    let floor: Vec<Square> = floor
        .filter(|s| level.trap(*s).is_none() && near.cost(*s).is_some())
        .collect();
    let floor = Arc::new(floor);
    let (place, all) = (g.state.hero.place, floor.len());
    let set = g.copies(COPIES, "the Quest's portal", move |i, c| {
        let floor = floor.clone();
        Box::pin(async move {
            c.copy = true;
            let mut mine = floor[floor.len() * i / COPIES..floor.len() * (i + 1) / COPIES].to_vec();
            for _ in 0..mine.len() {
                let at = c.state.hero.at;
                let Some(n) = (0..mine.len()).min_by_key(|n| mine[*n].dist(at)) else {
                    break;
                };
                let to = mine.swap_remove(n);
                match walk(c, to, "a part of the floor").await {
                    Err(Halt::Refused(Refusal::Fishes)) => return Ok(Some(to)),
                    Err(Halt::Stopped(_)) => {}
                    went => went?,
                }
                if c.state.hero.place != place {
                    return Ok(Some(to));
                }
            }
            Ok(None)
        })
    });
    let judge = |t: &Tried<Option<Square>>| match t.out {
        Ok(Some(_)) if !t.state.hero.below(40) => Verdict::Take,
        Ok(Some(_)) => Verdict::Worth(t.state.hero.hp.into()),
        _ => Verdict::Never,
    };
    let best = set.within(LONGEST).best(judge).await;
    tracing::info!(found = best.is_some(), all, "a look for the Quest's portal");
    let Some((to, log)) = best.and_then(|t| Some((t.out.ok().flatten()?, t.log))) else {
        // It is where the hero has not been yet.
        return search(g).await;
    };
    g.replay(log).await?;
    if g.state.hero.place == place {
        walk(g, to, "the Quest's portal").await?;
    }
    Ok(())
}

/// Goes up a level, once it has found the way.
pub async fn up(g: &mut Game) -> Result<(), Halt> {
    let place = g.state.hero.place;
    let Some(at) = g.state.level().and_then(|l| l.up()) else {
        let dry = g.state.been(place).dry;
        // Some levels hide them for good from one who dug its way down.
        if dry >= VAIN && g.state.errand().is_some() && !g.state.reached.contains(&Goal::Wand) {
            tracing::info!(dry, text = %g.state.progress().summary, "the way back to the Quest is given up");
            g.state.found.quit = true;
            return Ok(());
        }
        return if dry > 0 { search(g).await } else { stretch(g).await };
    };
    match take_stairs(g, at, true).await {
        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
            g.play(Request::search(10)).await?;
            search(g).await
        }
        went => went,
    }
}
