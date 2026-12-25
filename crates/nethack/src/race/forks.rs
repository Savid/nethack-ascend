//! What a seat forks its game for, and which fork takes the seat.
//!
//! Of 3,900 forks in ten races those on the Planes took a seat 114 times in 1,344, on the Book's leg 17 in 176 and
//! on the climb 15 in 292; of all the others, 1 in 40, and few of those led to a win. None is made for the climb: born at once
//! they take the seat's room for copies, and in one race 16 of the 19 games the Wizard robbed had made no copy.

use crate::data::Species;
use crate::geom::Branch;
use crate::kit::{Goal, Phase};
use crate::rules::{Archive, Beside, End, GameId, Stage};
use crate::state::State;

/// The plan of the leg a line is on, played by each fork with dice of its own.
pub fn plan(s: &State) -> Option<String> {
    let plan = match s.phase() {
        Phase::Planes => "Cross the Planes with the Amulet and offer it on your own god's altar on the Astral Plane",
        Phase::Below if s.goal() == Goal::Book && s.in_gehennom() => {
            "Take the Book of the Dead from the Wizard of Yendor"
        }
        _ => return None,
    };
    Some(plan.to_owned())
}

pub fn compare(line: &State, fork: &State) -> Beside {
    let (mine, its) = (line.pack.relics(), fork.pack.relics());
    // The invocation spends its three, and a fork that made it is no poorer without them.
    let trades = if mine.amulet && !its.amulet {
        Some("it does not hold the Amulet of Yendor, which its line does")
    } else if !fork.invoked() && !its.cover(mine) {
        Some("it holds fewer of the relics than its line")
    } else if line.in_gehennom() && !fork.in_gehennom() && !its.amulet && !fork.invoked() {
        Some("it stands outside Gehennom, and its line in it")
    } else {
        None
    };
    let killed = |s| fork.killed(s).is_some() && line.killed(s).is_none();
    let carrier = match line.goal() {
        Goal::Candelabrum => killed(Species::VLAD_THE_IMPALER),
        Goal::Book => killed(Species::WIZARD_OF_YENDOR),
        _ => false,
    };
    let plane = |s: &State| s.in_branch(Branch::Planes).then(|| s.depth());
    Beside {
        trades: trades.map(str::to_owned),
        // A plane further on, or the one who carried the relic they are after: neither is bought back with turns.
        gained: carrier || its.amulet && plane(fork).is_some_and(|f| plane(line).is_none_or(|l| f < l)),
        uncapped: its.amulet && (!mine.amulet || fork.depth() < line.depth()),
    }
}

/// The forks of a line that died on the Astral Plane, or stood there too long, stand in the same crowd: of 75 that took a dead one's seat
/// 58 died within 20 s, and none won. Elsewhere one of 9 did. Nor does a fork inherit the very moment its line had no more ideas for: one
/// seat went through a thousand of them in three minutes.
pub fn heir(run: &Archive<State>, ended: GameId) -> bool {
    let lost = |g: &crate::rules::Line<State>| {
        matches!(g.end, Some(End::Died(_) | End::Restore(_))) && g.state.at_special("astral")
    };
    let stuck = |g: &crate::rules::Line<State>| {
        let mut forks = run
            .games
            .values()
            .filter(|f| f.seat == g.seat && !f.seated && f.stage == Stage::Playing);
        matches!(g.end, Some(End::Restore(_))) && forks.all(|f| f.state.hero.turn == g.state.hero.turn)
    };
    !run.games.get(&ended).is_some_and(|g| lost(g) || stuck(g))
}
