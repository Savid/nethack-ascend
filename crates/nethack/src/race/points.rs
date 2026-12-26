//! Which points a run holds on to.

use std::collections::BTreeMap;

use crate::race::ground::{Record, ahead};
use crate::race::trip;
use crate::rules::{Archive, GameId, Keep, Kept, Origin, PointId, Release, Stage};
use crate::state::{Relics, State};

/// The newest points a game keeps on one level beside its first there. One more is on its way when these are counted.
const NEWEST: usize = 2;

fn release(point: PointId, why: &str) -> Release {
    Release {
        point,
        why: why.to_owned(),
    }
}

/// The points some game not yet up is made from, and the run's start.
fn needed(run: &Archive<State>, id: PointId) -> bool {
    let starts = |g: &crate::rules::Line<State>| {
        g.stage == Stage::Starting && matches!(g.origin, Origin::Restored { point, .. } if point == id)
    };
    run.start == Some(id) || run.games.values().any(starts)
}

/// Whether a moment of a fork is worth a point: few of the run's stand as far on, on a level no worse than its own. Of the 387
/// forks' points of ten races this keeps 80; 7 of 162 games restored had begun from one of the others, and each had one as far on
/// to go on from. In one race the forks' 105 were stored at once with the seats' own, and few of the last goals could be
/// restored before the race was won.
fn scouts(run: &Archive<State>, at: &State) -> bool {
    let record = Record::of(run);
    let live = run.points.values().filter(|p| p.stage != Kept::Gone);
    let as_far = live.filter(|p| (record.deadly(at) || !record.deadly(&p.state)) && !ahead(at, &p.state));
    as_far.count() < usize::from(run.seats).div_ceil(2)
}

/// Keeps every moment a seat's own game offers, and a fork's that scouts ahead. Between two goals a level needs its first point,
/// from before what went wrong there, and the newest.
pub fn keep(run: &Archive<State>, game: GameId) -> Keep {
    if run
        .games
        .get(&game)
        .is_some_and(|g| !g.seated && !scouts(run, &g.state))
    {
        return Keep::default();
    }
    let refits = trip::refits(run);
    let mut levels = BTreeMap::<_, Vec<PointId>>::new();
    for (id, p) in &run.points {
        if p.game == game && p.stage != Kept::Gone && !needed(run, *id) && !refits.contains(id) {
            let at = (p.state.hero.place, p.state.reached.len(), p.state.pack.relics());
            levels.entry(at).or_default().push(*id);
        }
    }
    let old = levels
        .values()
        .flat_map(|ids| ids.iter().skip(1).rev().skip(NEWEST - 1));
    Keep {
        keep: true,
        release: old
            .map(|id| release(*id, "newer points of its game stand on its level"))
            .collect(),
    }
}

/// The points two goals behind every seat, which no seat would go back to. One with a relic stays.
pub fn evict(run: &Archive<State>) -> Vec<Release> {
    let seated = run.games.values().filter(|g| g.seated && g.successor.is_none());
    let ready = run.points.values().filter(|p| p.stage == Kept::Ready);
    let furthest = ready.map(|p| p.state.reached.len()).max();
    let last = seated.map(|g| g.state.reached.len()).chain(furthest).min().unwrap_or(0);
    let refits = trip::refits(run);
    let old = run.points.iter().filter(|(id, p)| {
        let behind = p.state.reached.len() + 2 < last && p.state.pack.relics() == Relics::default();
        p.stage == Kept::Ready
            && behind
            && !needed(run, **id)
            && !refits.contains(id)
            && !trip::keeps(&p.state)
            && !p.state.begins_whole()
    });
    old.map(|(id, _)| release(*id, "every seat stands well past it"))
        .collect()
}
