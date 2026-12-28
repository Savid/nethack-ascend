//! Trips: where the line of a hero that finds its gear goes back to once it stands at a wall.
//!
//! All copies of a hero have one pack, and none of them gets past a wall that asks for something it does not hold. Of 45 heroes that came to
//! the Castle, 17 of the 20 that had an instrument took the wand, most in half a minute, and 2 of the 25 others, who stood there for ten. So a
//! line that gets no further gives its place up to a trip: it goes on from an early save, on other dice and so through other levels, till it
//! holds the least that the wall asks for. Nobody looks for the best there is. A trip knows what its save knows and no more, and is the line
//! from then on: whoever dies on it goes on from a save of the same trip.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::geom::Branch;
use crate::kit::{Goal, XL};
use crate::map::Level;
use crate::no_wishscum::live::READY;
use crate::no_wishscum::ready::Part;
use crate::rules::{Archive, End, Kept, Line, Point, PointId};
use crate::state::State;

type Run = Archive<State>;

/// How long a trip may get no further with the Castle's wand behind it, and how long before. Of 26 heroes 22 took it that gave up after one
/// minute, and 16 after four, but no more of them came to the Candelabrum.
const PATIENCE: Duration = Duration::from_secs(240);
const BEFORE: Duration = Duration::from_secs(60);
/// The same on the way to the Castle, and the lines that may end there with nothing gained. In 50 games up to the Castle the first three lines after
/// a gain took 4,200 s, in which 36 heroes came there, and all that followed them 2,900 s, in which 3 did.
const HUNTS: Duration = Duration::from_secs(90);
const LINES: usize = 4;
/// How long it may stand 20 floors down without what the next walls ask for, where it can make that or have it brought.
const LACKING: Duration = Duration::from_secs(60);
/// How many lines of a trip may die before one of them makes a save.
const DOOMED: usize = 12;
/// The level that a hero comes to with all it needs from there to the Castle.
const GATE: u8 = 20;
/// The deepest level that may be known where a trip begins, for one after another: what lies below is made anew, with other things on it.
const FROM: [u8; 3] = [12, 9, 5];
/// The level of experience from which a trip may begin where the tenth level is known. Those that began on the first five levels brought a hero to the
/// Castle for each 130 s they took, and those of a hero of the ninth level or more further down for each 80 s. Lesser heroes did so for each 320 s
/// from the sixth level to the ninth, and in 600 s from below that never.
const GROWN: u8 = 9;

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
        let xl = i64::from(self.hero.xl);
        if !self.outbound() {
            return (self.reached.len(), self.on_way() + 5 * xl);
        }
        // What it falls is no gain before it is up to the Castle: an Archeologist of the 6th level fell from Dlvl 9 to 12, went about down there for
        // two minutes in 21 lines, a level deeper now and then, and began his trip from there too.
        let enough = if self.found.trip.grows { XL } else { READY };
        let bound = xl >= i64::from(enough) && self.digs() && self.plays();
        let deep = if bound { 5 * i64::from(self.depth()) } else { 0 };
        // Whoever gave the Quest up is further on than it was in there.
        let done = if self.found.quit || self.found.quits { 3000 } else { 0 };
        (
            self.reached.len(),
            done + 5 * xl.min(enough.into()) + 10 * self.keys() + deep,
        )
    }

    /// Whether it is on its way down to the Castle, and has not been there.
    fn outbound(&self) -> bool {
        let there = self.reached.contains(&Goal::Castle) || self.reached.contains(&Goal::Wand);
        let above = self.in_branch(Branch::Doom) || self.in_branch(Branch::Mines);
        self.ruleset.finds_gear && above && !there && self.errand().is_none()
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
    let doomed = trip.nth > 0 && mine().next().is_none() && lines.clone().count() > DOOMED;
    let best = mine().map(|p| p.state.come()).max();
    let further = mine().filter(|p| Some(p.state.come()) == best).map(|p| p.at).min();
    let further = further.unwrap_or(begun);
    let stood = run.now.saturating_sub(further);
    let since = lines.filter(|l| failed(l) && l.ended.is_some_and(|t| t > further));
    let spent = g.state.outbound() && since.count() >= LINES;
    let gate = |p: &&Point<State>| p.state.in_branch(Branch::Doom) && p.state.hero.place.level >= GATE;
    let there = mine().filter(gate).map(|p| p.at).min();
    // Little comes by there that would help: an instrument in seven minutes. A trip is back in one, and one in five brings one.
    let wait = if g.state.makes_music() { LACKING } else { Duration::ZERO };
    // The Quest asks for neither: a Valkyrie of XL 15 on her way there was taken back to XL 7 for want of a pick.
    let lacks = g.state.lacks() && !g.state.quests() && there.is_some_and(|t| run.now.saturating_sub(t) > wait);
    let wand = g.state.reached.contains(&Goal::Wand);
    let most = match () {
        _ if wand => PATIENCE,
        _ if g.state.outbound() => HUNTS,
        _ => BEFORE,
    };
    if !lacks && !doomed && !spent && stood <= most {
        return None;
    }
    let nth = trip.nth + 1;
    let start = begin(run, nth, lacks)?;
    // A game played on from a save at the Castle has nothing before it to find anything on, and began there anew every 20 seconds.
    if lacks && run.points.get(&start).is_some_and(|p| p.state.hero.place.level >= GATE) {
        return None;
    }
    let why = if lacks {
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

/// Whether a line came to a bad end.
fn failed(g: &Line<State>) -> bool {
    matches!(g.end, Some(End::Died(_) | End::Restore(_)))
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
    // By turns from a hero that has grown, if one stood before all that is made anew, and from the first levels. A level that a line ended on is
    // not made anew for one that knows it: an Archeologist's trip began on the one where his last two lines had died, and 11 more did there.
    let [deep, _, first] = FROM;
    let failed = run.games.values().filter(|g| failed(g));
    let deadly: BTreeSet<&str> = failed.filter_map(|g| Some(g.state.level()?.id.as_str())).collect();
    let grown = || {
        let all = ready.iter().filter(|(_, s)| {
            let known = s.deepest() <= deep + if s.plays() { 4 } else { 0 };
            let below = |l: &Level| l.place.branch == Branch::Doom && l.place.level >= s.hero.place.level;
            let mut levels = s.dungeon.levels();
            let made = levels.any(|l| below(l) && deadly.contains(l.id.as_str()));
            early(s) && known && s.hero.xl >= GROWN && s.digs() && !made
        });
        all.max_by_key(|(id, s)| (worth(*id, s), s.promise(), *id))
    };
    let soon = || {
        // The kills that leave an instrument took an Archeologist 170 s of five minutes, and a trip from Dlvl 5 left him without it again.
        let known = |s: &State| s.deepest() <= first + if s.plays() { 4 } else { 0 };
        let all = ready.iter().filter(|(_, s)| early(s) && known(s));
        all.max_by_key(|(id, s)| (worth(*id, s), s.promise(), *id))
    };
    let fresh = || {
        if nth % 2 == 1 {
            grown().or_else(soon)
        } else {
            soon().or_else(grown)
        }
    };
    let best = before.or_else(fresh).or_else(|| after.into_iter().find_map(above));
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
