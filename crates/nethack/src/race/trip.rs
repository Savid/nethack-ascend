//! Trips: where the line of a hero that finds its gear goes back to once it stands at a wall.
//!
//! All copies of a hero have one pack, and none of them gets past a wall that asks for something it does not hold. Of 45 heroes that came to
//! the Castle, 17 of the 20 that had an instrument took the wand, most in half a minute, and 2 of the 25 others, who stood there for ten. So a
//! line that gets no further gives its place up to a trip: it goes on from an early save, on other dice and so through other levels, till it
//! holds the least that the wall asks for. Nobody looks for the best there is. A trip knows what its save knows and no more, and is the line
//! from then on: whoever dies on it goes on from a save of the same trip.

use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::geom::Branch;
use crate::kit::Goal;
use crate::no_wishscum::ready::Part;
use crate::rules::{Archive, Kept, Line, Point, PointId};
use crate::state::State;

type Run = Archive<State>;

/// How long a trip may get no further with the Castle's wand behind it, and how long before. Of 26 heroes 22 took it that gave up after one
/// minute, and 16 after four, but no more of them came to the Candelabrum.
const PATIENCE: Duration = Duration::from_secs(240);
const BEFORE: Duration = Duration::from_secs(60);
/// How long it may stand 20 floors down without what the next walls ask for, where it can make that or have it brought, and past the Castle
/// with no other body left.
const LACKING: Duration = Duration::from_secs(60);
/// How many trips may begin from one save that has other bodies left, for a hero that has none. Of nine that came late to the Candelabrum or
/// never had it a Barbarian and a Rogue stood 19 minutes each at the Valley so, their saves with 55 and 25 bodies let go of as they came there.
const REFITS: usize = 2;
/// How many lines of a trip may die before one of them makes a save.
const DOOMED: usize = 12;
/// The level that a hero comes to with all it needs from there to the Castle.
const GATE: u8 = 20;
/// The deepest level that may be known where a trip begins, for one after another: what lies below is made anew, with other things on it.
const FROM: [u8; 3] = [12, 9, 5];

/// The trip a game is on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Trip {
    pub nth: u16,
    /// The point it began from.
    start: u32,
    /// Whether it comes to the Castle no more before the level that the Quest asks for: the line before it had what opens the Castle, and
    /// did not get in. From that level on 16 of 19 did, and 33 of 50 on the tenth or eleventh.
    #[serde(default)]
    pub grows: bool,
}

/// Whether a point is one that a game on `trip` may go on from.
pub fn own(trip: Trip, id: PointId, p: &Point<State>) -> bool {
    p.state.found.trip == trip || trip.nth > 0 && id.0 == trip.start
}

impl State {
    /// Whether it stands 20 floors down without the least that the way from there to the Castle's wand asks for.
    fn lacks(&self) -> bool {
        let before = !self.reached.contains(&Goal::Wand) && self.in_branch(Branch::Doom);
        let deep = before && self.hero.place.level >= GATE && !self.hero.polymorphed;
        deep && self.ready_for(Part::Castle).barred
    }

    /// Whether it has the Castle's wand behind it and nothing left that gives it another body, for the way to Vlad.
    fn bodiless(&self) -> bool {
        let past = self.reached.contains(&Goal::Wand) && !self.quests() && !self.grants();
        past && !self.hero.polymorphed && self.bodies() == 0
    }

    /// Whether it has what [`State::bodiless`] lacks, and says what it becomes.
    fn embodied(&self) -> bool {
        const BODIES: u32 = 6;
        let past = self.reached.contains(&Goal::Wand) && !self.reached.contains(&Goal::Candelabrum);
        self.ruleset.finds_gear && past && self.chooses() && self.bodies() >= BODIES
    }

    /// How many it holds of the few things that a wall may ask for and that are not had for the asking: a save with one of them is worth
    /// more than one of a stronger hero.
    fn keys(&self) -> i64 {
        i64::from(self.digs()) + 2 * i64::from(self.plays()) + 2 * i64::from(self.shifter().is_some())
    }

    /// The deepest level of the Dungeons it knows.
    fn deepest(&self) -> u8 {
        let doom = self.dungeon.levels().map(|l| l.place);
        let doom = doom.filter(|p| p.branch == Branch::Doom).map(|p| p.level);
        doom.max().unwrap_or(1).max(self.hero.place.level)
    }

    /// How far it is, for telling whether a line still gets further. A hero that grows a level is.
    pub fn come(&self) -> (usize, i64) {
        (self.reached.len(), self.on_way() + 5 * i64::from(self.hero.xl))
    }
}

/// The point that the line of game `g` begins its next trip from, once it has stood at a wall for long enough, and why.
pub fn next(run: &Run, g: &Line<State>) -> Option<(PointId, Trip, String)> {
    // Few come as far as Vlad's Candelabrum or the Book, and what is wanted from there on is not on the levels above. A Ranger with both and
    // the Bell gave her place up to a save without the Book.
    let relics = g.state.pack.relics();
    if g.state.invoked() || relics.candelabrum || relics.book || relics.amulet {
        return None;
    }
    let trip = g.state.found.trip;
    let mine = || run.points.values().filter(|p| p.state.found.trip == trip);
    // By its lines and not its saves: 362 died one after another of what stood beside the save they began from, and left none.
    let lines = run.games.values().filter(|l| l.state.found.trip == trip);
    let begun = lines.clone().map(|l| l.born).min().unwrap_or(g.born);
    let doomed = trip.nth > 0 && mine().next().is_none() && lines.count() > DOOMED;
    let best = mine().map(|p| p.state.come()).max();
    let further = mine().filter(|p| Some(p.state.come()) == best).map(|p| p.at).min();
    let stood = run.now.saturating_sub(further.unwrap_or(begun));
    let gate = |p: &&Point<State>| p.state.in_branch(Branch::Doom) && p.state.hero.place.level >= GATE;
    let there = mine().filter(gate).map(|p| p.at).min();
    // Little comes by there that would help: an instrument in seven minutes. A trip is back in one, and one in five brings one.
    let wait = if g.state.makes_music() { LACKING } else { Duration::ZERO };
    // The Quest asks for neither: a Valkyrie of XL 15 on her way there was taken back to XL 7 for want of a pick.
    let lacks = g.state.lacks() && !g.state.quests() && there.is_some_and(|t| run.now.saturating_sub(t) > wait);
    let bare = mine().filter(|p| p.state.bodiless()).map(|p| p.at).min();
    let bare = bare.filter(|t| g.state.bodiless() && run.now.saturating_sub(*t) > LACKING);
    let refit = bare.and_then(|_| refits(run).first().copied());
    let wand = g.state.reached.contains(&Goal::Wand);
    if refit.is_none() && !lacks && !doomed && stood <= if wand { PATIENCE } else { BEFORE } {
        return None;
    }
    let nth = trip.nth + 1;
    let start = refit.or_else(|| begin(run, nth, lacks))?;
    // A game played on from a save at the Castle has nothing before it to find anything on, and began there anew every 20 seconds.
    if lacks && run.points.get(&start).is_some_and(|p| p.state.hero.place.level >= GATE) {
        return None;
    }
    let why = if refit.is_some() {
        "it has no other body left"
    } else if lacks {
        "it lacks what the next wall asks for"
    } else if doomed {
        "its lines die where it began"
    } else {
        "it gets no further"
    };
    let to = Trip {
        nth,
        start: start.0,
        grows: !wand && !g.state.reached.contains(&Goal::Xl) && g.state.at_castle() && g.state.plays(),
    };
    Some((start, to, format!("trip {nth}: {why}")))
}

/// The saves with other bodies in the pack that a hero with none left may begin from, the best for what it held there first.
pub fn refits(run: &Run) -> Vec<PointId> {
    const KEPT: usize = 4;
    let trips: BTreeSet<Trip> = run.games.values().map(|g| g.state.found.trip).collect();
    let used = |id: PointId| trips.iter().filter(|t| t.nth > 0 && t.start == id.0).count();
    let fit = |p: &Point<State>| p.stage == Kept::Ready && p.state.embodied() && p.state.dying().is_none();
    let mut all: Vec<_> = run
        .points
        .iter()
        .filter(|(id, p)| fit(p) && used(**id) < REFITS)
        .collect();
    all.sort_by_key(|(id, p)| {
        let held = p.state.ready_for(Part::Gehennom).share;
        Reverse((Reverse(used(**id)), held, p.state.reached.len(), **id))
    });
    all.into_iter().map(|(id, _)| *id).take(KEPT).collect()
}

/// The best save to begin the `nth` trip from.
fn begin(run: &Run, nth: u16, lacks: bool) -> Option<PointId> {
    let trips: BTreeSet<Trip> = run.games.values().map(|g| g.state.found.trip).collect();
    // One that brought nobody through counts for less.
    let worth =
        |id: PointId, s: &State| s.keys() - trips.iter().filter(|t| t.nth > 0 && t.start == id.0).count() as i64;
    let ready = run
        .points
        .iter()
        .filter(|(_, p)| p.stage == Kept::Ready && p.state.fit() && p.state.dying().is_none());
    let ready: Vec<(PointId, &State)> = ready.map(|(id, p)| (*id, &*p.state)).collect();
    // What a line won it may win again: it goes back to before its last goal first, twice, then to before the one that came ahead of that.
    // Without the Castle's wand it does not: heroes went back into the Quest, which they had not got out of with the Bell.
    let most = run.points.values().map(|p| p.state.reached.len()).max().unwrap_or(0);
    let first = run.points.values().filter(|p| p.state.reached.len() == most);
    let since = nth.saturating_sub(first.map(|p| p.state.found.trip.nth).min().unwrap_or(0));
    let goals = most
        .checked_sub(usize::from(since).div_ceil(2))
        .filter(|_| !lacks && most > 0 && run.points.values().any(|p| p.state.reached.contains(&Goal::Wand)));
    let before = ready
        .iter()
        .filter(|(_, s)| goals.is_some_and(|most| s.reached.len() <= most));
    let before = before.max_by_key(|(id, s)| (s.reached.len(), worth(*id, s), s.rank(), *id));
    // Else to where the most is new below it. An instrument is worth a few of those levels: few of them have one.
    let above = |deepest: u8| {
        let all = ready
            .iter()
            .filter(|(_, s)| early(s) && s.deepest() <= deepest + if s.plays() { 4 } else { 0 });
        all.max_by_key(|(id, s)| (worth(*id, s), s.rank(), *id))
    };
    let after = FROM
        .into_iter()
        .cycle()
        .skip(usize::from(nth - 1) % FROM.len())
        .take(FROM.len());
    let best = before.or_else(|| after.into_iter().find_map(above));
    best.map(|(id, _)| *id).or(run.start)
}

/// Whether it stands before all walls.
fn early(s: &State) -> bool {
    s.in_branch(Branch::Doom) && !s.reached.contains(&Goal::Wand) && !s.reached.contains(&Goal::Bell)
}

/// Whether a trip may yet begin from a point, so that it is not let go of.
pub fn keeps(p: &State) -> bool {
    p.ruleset.finds_gear && early(p) && p.deepest() <= FROM[0] + 4
}
