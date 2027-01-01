//! Where a seat goes on from: after its game ended, and when another seat's line has left it behind.
//!
//! All seats play one dungeon, and a point is any seat's to restore. What tells a good one from a bad one is the level it
//! stands on. A level is made once, with its crowd and its way through, for every game that goes on from a point on it. In 17
//! races, of the points on the Planes first tried with 150 s or more left, 31 of 101 led to a win while no game
//! had ended badly on their level, and 1 of 38 once one had, at the same HP and on the same planes. A point below makes the
//! level anew.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use crate::conduct::Conduct;
use crate::data::{Kind, Species};
use crate::geom::{Branch, Place};
use crate::kit::{Goal, Phase};
use crate::legs::Holder;
use crate::legs::planes::{AIR, EARTH, FIRE};
use crate::no_wishscum::{self, ready::Part};
use crate::race::trip;
use crate::race::watch::{CUT_OFF, Course, STONED, WANDLESS};
use crate::rules::{Archive, End, GameId, Kept, Line, Move, Origin, Piece, Point, PointId, Restore, Short, Stage};
use crate::state::{Bless, Form, Item, Relics, Sighting, State};
use crate::text::Conditions;

/// Bad ends on a level that make its points count as a goal less.
const DOOMED: usize = 3;
/// Bad ends of games from one point, with no goal gained by any, after which every other point is better, whatever relic it
/// holds: a relic comes before all else, and a seat went back to one such point for ever.
const VAIN: usize = 5;
/// Bad ends of games from one point that make it count as a goal less, for a hero that finds its gear.
const SPENT: usize = 6;
/// Games from one point that ended [`SUDDEN`]ly, after which it is left alone. On one a Knight with 3 of Intelligence lost 25,900 lines to
/// a mind flayer in 20 minutes, 21 a second.
const HOPELESS: usize = 12;
const SUDDEN: Duration = Duration::from_secs(3);
/// The same though some game from it gained a goal. A Monk went back to one 146 times in his five minutes, for all the relics it held.
const WORN: usize = 15;
/// Games for one lack that make a point a dead end, and those in a row from it for what comes again.
const TWICE: usize = 2;
/// Bad ends of games from one save after the ritual, without a teleport or without another body, after which an older one that holds more comes first.
const BARREN: usize = 2;
/// The HP of its own under which a save out of Gehennom with the Amulet is poor, and those from which one is well off. Of the lives that came onto the
/// Plane of Earth none of 83 with fewer than the first came past Air, two of 21 between them, seven of 22 with more than the second. The last is where
/// more of them help no further.
const WEAK: i32 = 30;
const HALE: i32 = 65;
const SOUND: i32 = 100;
/// Lives in a row from the saves of one way out of Gehennom with the Amulet that ended no higher up, after which an older save with another body
/// comes first.
const STRANDED: usize = 25;
/// The bodies of one without the Book that is as good for the ritual as a poorer one that has it.
const SPARE: u32 = 3;
/// Lines from one level that ended badly in a row and none any further on, after which a hero that finds its gear goes on from another. In 175
/// long games lines that began on a level where none had failed yet came to 18 goals an hour, and those that began after twelve had to 2: that
/// was a fifth of all the time played.
const STUCK: usize = 12;
/// What a hero in Gehennom has for the way to the ritual, each beside the hundredths of [`State::ready_for`]: another body that it is in
/// already, all of its HP, and each doubling of the lines lost from its save. 53 heroes were played three times from the save that they went
/// back to and three times from another with as many goals. Where the other had a fifth more of the gear it came to the next goal in 30 of
/// 100 games, and the first in 6. The deeper of the two was the worse one in 16 pairs and the better in 7.
const BODY: f64 = 33.0;
const WHOLE: f64 = 35.0;
const LOST: f64 = 9.0;
/// What [`State::rank`] counts a want met in full.
const WANT: i64 = 100;
/// Dlvls of the climb worth a move, each being some 15 s of it.
const CLIMB: i64 = 10;
/// How long a game plays before its seat is moved: about what a move costs, twice. A point is ready some 6 s after its moment,
/// and a game restored from it is up in 1 to 4 s.
const SETTLE: Duration = Duration::from_secs(20);
/// A game that ends sooner than this went nowhere from its point.
const BRIEF: Duration = Duration::from_secs(20);
/// How long a seat is left to climb as far by itself, onto a level of its own: a third of them do.
const PATIENCE: Duration = Duration::from_secs(30);
/// Games begun from one moment after which a hero that finds its gear is moved there no more out of a game that goes on. In 173 recorded games 714
/// such moves to a moment begun from less often came to a new best place once in 550 s, as those left alone did in 610, and 561 to one that had
/// been begun from three times or more once in 1,900. A Samurai was sent back 94 times, for 34 of his 70 minutes.
const OFTEN: usize = 3;
/// How many seats stay off the line of one Amulet, while another holds one. Its thief comes at the same turn in every game of
/// it: one race had all six on one, and won on another.
const APART: usize = 2;

type Run = Archive<State>;

/// How the run's games fared, by the level they ended on and the point they began from.
pub struct Record<'a> {
    run: &'a Run,
    lost: BTreeMap<&'a str, usize>,
    won: BTreeSet<&'a str>,
    /// The points games that won began from.
    proven: BTreeSet<PointId>,
    /// How many seats play on each plane.
    crowd: BTreeMap<&'a str, usize>,
    begun: BTreeMap<PointId, u16>,
    spent: BTreeMap<PointId, usize>,
    /// How many games from it ended badly.
    failed: BTreeMap<PointId, usize>,
    /// The bad ends of games that held the Amulet taken on a turn.
    beaten: BTreeMap<i64, usize>,
    /// How many games from a moment ended as soon as they began, and how many badly. Each line that begins again keeps its moment anew.
    sudden: BTreeMap<(Place, i64), (usize, usize)>,
    /// How many games in a row began on a level with so many goals, and ended badly no further on.
    stuck: BTreeMap<(&'a str, usize), usize>,
    /// By what games ended for want of, the number of goals reached that each began with, and the points they began from.
    lacks: BTreeMap<&'a str, Vec<(usize, Option<PointId>)>>,
    /// The points a game went on from to another goal.
    gained: BTreeSet<PointId>,
    /// How many seats play on with the Amulet taken at each turn.
    lines: BTreeMap<i64, usize>,
    /// How many seats play on from it now.
    live: BTreeMap<PointId, usize>,
    /// The points that lead to nothing but an end that comes again ([`comes_again`]), and the most wishes that one of them has had granted.
    shut: BTreeSet<PointId>,
    wished: u32,
    /// The games that Asmodeus ended.
    unpaid: usize,
    /// The ends of games that began and ended without the Bell where it may be out of reach ([`State::may_miss_bell`]): in lava or water, and counted twice
    /// those that gave it up.
    bereft: usize,
    /// The ends on the Quest of games that began after its nemesis was met, counted twice those that gave the Bell up, and the bodies that the last save from
    /// before that holds.
    hunted: usize,
    fresh: u32,
    /// The lives with each Amulet that began in Orcus' town or below it without a potion that lifts a hero over it, and ended there. By the turn that it
    /// was taken on.
    sunk: BTreeMap<Option<i64>, usize>,
    /// Whether some game did the ritual, and whether a save from after one has no body left and nothing to teleport by.
    rited: bool,
    dry: bool,
    /// Whether some game stood on a plane with the Amulet and ended, and whether one did badly on that of Air.
    risen: bool,
    lost_on_air: bool,
    /// The points left for an older one in Gehennom, as all lives from where the hero came out of it with the Amulet led nowhere ([`Record::strand`]).
    behind: BTreeSet<PointId>,
    /// Whether another point is ready from after that.
    out: bool,
}

/// How good a point is, compared in order.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Worth {
    /// Whether too many games from it ended badly.
    vain: Reverse<bool>,
    /// Not one that lacks what the way on takes, where a game came to nothing from it, nor one that only led to the same lack again.
    worn: Reverse<bool>,
    /// How many it holds of the relics the line has had and still needs. Nothing after it is worth one.
    keeps: usize,
    /// Whether it must wish again for the potions of its climb.
    restocks: Reverse<bool>,
    fit: bool,
    /// A game won from it, or on its level.
    won: (bool, bool),
    goals: i64,
    armed: bool,
    /// What a line stocking up holds, less a whole want for each bad end: one with 30 potions died once, and its seat went on
    /// with 1.
    stock: i64,
    /// Bad ends on its level, and of games that began from it, fewest first.
    lost: Reverse<(usize, usize)>,
    /// How far on it is within its goal, then what it holds.
    way: Vec<i64>,
    /// Of points as good, seats take one each.
    live: Reverse<usize>,
    turn: i64,
}

fn moment(s: &State) -> (Place, i64) {
    (s.hero.place, s.hero.turn)
}

fn level(s: &State) -> &str {
    s.level().map_or("", |l| &l.id)
}

/// Whether a game can go on from a point. One of a hero past saving would end at once, whatever relic it holds.
fn lives(p: &Point<State>) -> bool {
    p.stage == Kept::Ready && p.state.dying().is_none()
}

fn bad(end: &End) -> bool {
    matches!(end, End::Died(_) | End::Restore(_))
}

/// What a game ended for want of, or could find no way about: no other dice mend that, as they may what killed it.
fn lack(line: &Line<State>) -> Option<&str> {
    const LACKS: [&str; 4] = [
        "out of ideas: ",
        "it lacks ",
        "the relic it hunts ",
        "it stood no further on",
    ];
    match &line.end {
        Some(End::Restore(why)) if LACKS.iter().any(|l| why.starts_with(l)) => Some(why),
        _ => None,
    }
}

/// Whether a game ended for what every other from the same save comes to as well: it stands where nothing leads out, or lacks what is gone for good. Other
/// dice mend that no more than the last ones did: in the two recorded games where two from one save had ended so for the second or third of these, all 18
/// that followed did.
fn comes_again(end: &End) -> bool {
    const ENDS: [&str; 7] = [
        WANDLESS,
        CUT_OFF,
        "shut in for good",
        "shut in a shop over a debt",
        "no way down from its level",
        "robbed of the ring for its other bodies",
        "robbed of the wand for its other bodies",
    ];
    matches!(end, End::Restore(why) if ENDS.contains(&why.as_str()))
}

impl<'a> Record<'a> {
    pub fn of(run: &'a Run) -> Record<'a> {
        let mut r = Record {
            run,
            lost: BTreeMap::new(),
            won: BTreeSet::new(),
            proven: BTreeSet::new(),
            crowd: BTreeMap::new(),
            begun: BTreeMap::new(),
            spent: BTreeMap::new(),
            failed: BTreeMap::new(),
            beaten: BTreeMap::new(),
            sudden: BTreeMap::new(),
            stuck: BTreeMap::new(),
            lacks: BTreeMap::new(),
            gained: BTreeSet::new(),
            lines: BTreeMap::new(),
            live: BTreeMap::new(),
            shut: BTreeSet::new(),
            wished: 0,
            unpaid: 0,
            bereft: 0,
            hunted: 0,
            fresh: 0,
            sunk: BTreeMap::new(),
            rited: run.games.values().any(|g| g.state.invoked()),
            dry: run.points.values().any(|p| {
                let s = &p.state;
                let bare = s.bodies_held() == 0 && !s.jumps_below();
                s.ruleset.finds_gear && lives(p) && s.invoked() && !s.pack.relics().amulet && bare
            }),
            risen: run
                .games
                .values()
                .any(|g| g.end.is_some() && g.state.pack.relics().amulet && g.state.in_branch(Branch::Planes)),
            lost_on_air: run
                .games
                .values()
                .any(|g| g.end.as_ref().is_some_and(bad) && g.state.on_air()),
            behind: BTreeSet::new(),
            out: false,
        };
        // How many games in a row from a point ended for what comes again.
        let mut again: BTreeMap<PointId, usize> = BTreeMap::new();
        let mut lacked = BTreeSet::new();
        for (id, g) in &run.games {
            if g.seated
                && g.stage != Stage::Ended
                && let Some(taken) = g.state.amulet_at
            {
                *r.lines.entry(taken).or_default() += 1;
            }
            r.unpaid += usize::from(matches!(&g.end, Some(End::Died(how)) if how.contains("Asmodeus")));
            let failed = g.end.as_ref().is_some_and(bad);
            if failed && let Some(taken) = g.state.amulet_at {
                *r.beaten.entry(taken).or_default() += 1;
            }
            // A fork that took the seat of a line that ended so stands where that stood, and its end is no second one: a Healer with a whole
            // point behind her began anew from her first turn for it.
            let mut root = (id, g);
            while let Origin::Fork { of, .. } = &root.1.origin
                && let Some(line) = run.games.get(of)
            {
                root = (of, line);
            }
            if let Some(what) = lack(g).filter(|what| lacked.insert((root.0, *what))) {
                let from = match root.1.origin {
                    Origin::Restored { point, .. } => Some(point),
                    _ => None,
                };
                let goals = from
                    .and_then(|id| run.points.get(&id))
                    .map_or(0, |p| p.state.reached.len());
                r.lacks.entry(what).or_default().push((goals, from));
            }
            // Whatever ended it so soon, a fault of the engine's too, may well come again.
            let tries = g.state.course.tries.saturating_sub(g.state.course.begun_tries);
            let within = |most| {
                let took = g.ended.map(|t| t.saturating_sub(g.born));
                took.is_some_and(|took| !g.state.waited(tries, took, most))
            };
            let brief = within(BRIEF);
            if let Origin::Restored { point, .. } = g.origin {
                let missed = |s: &State| s.may_miss_bell();
                if failed && missed(&g.state) && run.points.get(&point).is_some_and(|p| missed(&p.state)) {
                    // Whoever dies there of its foes may have it yet.
                    r.bereft += match &g.end {
                        Some(End::Restore(why)) if why.starts_with("the relic it hunts ") => 2,
                        Some(End::Died(how)) if how.contains("lava") || how.contains("drowned") => 1,
                        _ => 0,
                    };
                }
                let met = |s: &State| s.hunts_bell();
                if failed && met(&g.state) && run.points.get(&point).is_some_and(|p| met(&p.state)) {
                    let gave_up = matches!(&g.end, Some(End::Restore(why)) if why.starts_with("the relic it hunts "));
                    r.hunted += match gave_up {
                        true => 2,
                        false => usize::from(g.state.in_branch(Branch::Quest)),
                    };
                }
                let sinks = |s: &State| s.below_town() && s.lifts_held() == 0;
                if failed && g.state.below_town() && run.points.get(&point).is_some_and(|p| sinks(&p.state)) {
                    *r.sunk.entry(g.state.amulet_at).or_default() += 1;
                }
                if let Some(end) = &g.end {
                    let row = again.entry(point).or_default();
                    // Who stands beside it with a cockatrice's body in hand stands there in each life: twelve of a Priest's ended so within some seconds.
                    let quick = g.ended.is_some_and(|t| t.saturating_sub(g.born) <= 2 * SUDDEN);
                    let stone = quick && matches!(end, End::Restore(why) if why == STONED);
                    *row = if stone || comes_again(end) { *row + 1 } else { 0 };
                }
                *r.begun.entry(point).or_default() += 1;
                *r.spent.entry(point).or_default() += usize::from(failed || brief);
                *r.failed.entry(point).or_default() += usize::from(failed);
                // By the clock as well: where a hero makes 300 copies in a second, lives of 1.4 s were not over soon by their copies, and a Tourist began
                // 257 from one save. On the climb the deaths send nobody back.
                let soon = g.ended.is_some_and(|t| t.saturating_sub(g.born) <= SUDDEN);
                let sudden = within(SUDDEN) || soon && !g.state.pack.relics().amulet;
                if let Some(p) = run.points.get(&point) {
                    let (soon, all) = r.sudden.entry(moment(&p.state)).or_default();
                    *soon += usize::from(failed && sudden);
                    *all += usize::from(failed);
                }
                let from = run.points.get(&point).map(|p| &p.state);
                let on = from.is_some_and(|p| g.state.reached.len() > p.reached.len());
                if matches!(g.end, Some(End::Won(_))) || on {
                    r.gained.insert(point);
                }
                if let Some(p) = from {
                    // Whom it kills where it stands takes it no further.
                    let left = g.state.hero.place != p.hero.place && g.state.come() > p.come();
                    let row = r.stuck.entry((level(p), p.reached.len())).or_default();
                    *row = if on || left || g.state.hero.xl > p.hero.xl {
                        0
                    } else {
                        *row + usize::from(failed)
                    };
                }
                *r.live.entry(point).or_default() += usize::from(g.seated && g.stage != Stage::Ended);
            }
            let at = level(&g.state);
            if at.is_empty() {
                continue;
            }
            if failed {
                *r.lost.entry(at).or_default() += 1;
            }
            if matches!(g.end, Some(End::Won(_))) {
                r.won.insert(at);
                if let Origin::Restored { point, .. } = g.origin {
                    r.proven.insert(point);
                }
            }
            if g.seated && g.stage != Stage::Ended && g.state.in_branch(Branch::Planes) {
                *r.crowd.entry(at).or_default() += 1;
            }
        }
        // By their numbers those that a game made come after the one it began from.
        let mut rows: BTreeMap<PointId, usize> = BTreeMap::new();
        for (id, p) in run.points.iter().filter(|(_, p)| p.state.ruleset.finds_gear) {
            let made = run
                .games
                .get(&p.game)
                .filter(|g| g.end.as_ref().is_some_and(comes_again));
            let from = made.and_then(|g| match g.origin {
                Origin::Restored { point, .. } => Some(point),
                _ => None,
            });
            // Each life may leave a save of its own, which the next one begins from: that is one row all the same.
            let row = again.get(id).copied().unwrap_or(0) + from.and_then(|from| rows.get(&from)).copied().unwrap_or(0);
            rows.insert(*id, row);
            if row >= TWICE {
                r.shut.insert(*id);
                r.wished = r.wished.max(p.state.hero.wishes);
            }
        }
        // Those from before the Castle's wand hold less than it grants.
        let before = |s: &State| {
            let bell = s.reached.contains(&Goal::Bell) || s.pack.relics().bell;
            s.reached.contains(&Goal::Wand) && !bell && !s.hunts_bell()
        };
        r.strand();
        let last = r
            .ready()
            .filter(|(id, p)| before(&p.state) && !r.shut.contains(id))
            .max_by_key(|(id, p)| (p.state.hero.turn, *id));
        r.fresh = last.map_or(0, |(_, p)| p.state.bodies_held());
        r
    }

    /// Finds the points that are left for an older one in Gehennom, and whether another is ready from after the hero came out of it with the Amulet.
    ///
    /// An Archeologist began 1,339 lives in 84 s from his one save out there, stunned and with 3 HP of his own, where he had five bodies fifteen seconds
    /// before. A Valkyrie stood by the water of Medusa's level for 93 s with nothing to cross it. Of 237 recorded games that came out, lives after twelve
    /// such ones in a row came higher within 10 s in 30 of 100, and after twenty-five in 9: on Earth in none of 12. Who has come to Air stays up there, as 7
    /// of 20 such rows ended in a win.
    fn strand(&mut self) {
        // The life that came out, for every save since.
        let mut ways: BTreeMap<PointId, GameId> = BTreeMap::new();
        for (id, p) in self.run.points.iter().filter(|(_, p)| p.state.came_out()) {
            let mut life = p.game;
            while let Some(line) = self.run.games.get(&life) {
                life = match &line.origin {
                    Origin::Fork { of, .. } => *of,
                    Origin::Restored { point, .. } if ways.contains_key(point) => ways[point],
                    _ => break,
                };
            }
            ways.insert(*id, life);
        }
        // How high each has come, and its lives in a row since that ended no higher.
        let mut rows: BTreeMap<GameId, (i16, usize)> = BTreeMap::new();
        for g in self.run.games.values().filter(|g| g.end.as_ref().is_some_and(bad)) {
            let Origin::Restored { point, .. } = g.origin else {
                continue;
            };
            let (Some(way), Some(from)) = (ways.get(&point), self.run.points.get(&point)) else {
                continue;
            };
            let (best, row) = rows.entry(*way).or_insert((from.state.depth(), 0));
            let high = g.state.depth().min(from.state.depth());
            (*best, *row) = if high < *best { (high, 0) } else { (*best, *row + 1) };
        }
        for (way, _) in rows.iter().filter(|(_, (best, row))| *best > AIR && *row >= STRANDED) {
            let mine = || ways.iter().filter(|(_, w)| *w == way).map(|(id, _)| *id);
            let (Some(first), Some(last)) = (mine().next(), mine().next_back()) else {
                continue;
            };
            let record = &*self;
            let holds = |least| {
                let below = move |(id, p): &(&PointId, &Point<State>)| {
                    let s = &p.state;
                    let climbs = s.in_gehennom() && s.pack.relics().amulet && s.bodies_held() >= least;
                    let spent = record.spent.get(id).is_some_and(|n| *n >= SPENT);
                    **id < first && lives(p) && climbs && !spent && !record.hopeless(s)
                };
                record.run.points.iter().rfind(below)
            };
            // The newest with any holds one, in the middle of 45 such games, and the newest with three is a second older.
            let rich = (1..=SPARE).rev().find_map(holds).map(|(id, _)| *id);
            if let Some(rich) = rich {
                self.behind
                    .extend(self.run.points.range(rich..=last).skip(1).map(|(id, _)| *id));
            }
        }
        let on = |(id, p): (&PointId, &Point<State>)| lives(p) && p.state.came_out() && !self.behind.contains(id);
        self.out = self.run.points.iter().any(on);
    }

    /// Whether a point is left for any other: it leads to nothing but an end that comes again, or would give back a wish that such a one had been granted. An
    /// Archeologist came up into a part of a maze that lava shuts off, and began 136 lives from saves of that, none from the levels above, for 330 s.
    ///
    /// So is one from after its nemesis fell or became another, once lives from such saves have come to nothing: a Priest began 14 from after he had made
    /// a lich of Nalzok, and none from the 20 s before, and a Monk eleven where Master Kaen lay by the lava.
    ///
    /// And so is one from after it met him with fewer bodies left than the last from before that holds: a Caveman followed his dragon over five levels of the
    /// Quest with an empty wand, for 200 s and through 12 lives, where one with seven charges had the Bell in 8 s.
    fn shut(&self, id: PointId, s: &State) -> bool {
        const BEREFT: usize = 4;
        let gone = self.bereft >= BEREFT && s.may_miss_bell();
        let spent = self.hunted >= BEREFT && s.hunts_bell() && s.bodies_held() < self.fresh;
        self.shut.contains(&id) || s.hero.wishes < self.wished || gone || spent
    }

    /// The points a game can go on from. Whoever has come out of Gehennom with the Amulet never goes back to before that, whatever is against the points
    /// from after it: six lives lost make one count a goal less, and a poor one on Air would have given way to one in Gehennom. Unless they all led nowhere
    /// ([`Self::strand`]).
    fn ready(&self) -> impl Iterator<Item = (PointId, &'a Point<State>)> {
        let may = |id, p: &Point<State>| lives(p) && (!self.out || p.state.came_out()) && !self.behind.contains(id);
        let kept = self.run.points.iter().filter(move |(id, p)| may(*id, p));
        kept.map(|(id, p)| (*id, p))
    }

    fn won(&self, s: &State) -> bool {
        self.won.contains(level(s))
    }

    /// Whether a game ended badly on its level.
    pub fn deadly(&self, s: &State) -> bool {
        self.lost.contains_key(level(s))
    }

    /// The bad ends on its level. Half the seats on one plane count as one: they would share its fate. So do two foes beside
    /// the hero on the Astral Plane: 2 of 13 such points led to a win, and 8 of 15 others. Elsewhere it made no difference.
    fn lost(&self, p: &Point<State>) -> usize {
        let s = &p.state;
        let at = level(s);
        let beset = s.at_special("astral") && s.foes_in(1).count() > 1;
        let crowded = 2 * self.crowd.get(at).copied().unwrap_or(0) >= usize::from(self.run.seats).max(2);
        self.lost.get(at).copied().unwrap_or(0) + usize::from((crowded || beset || self.full(s)) && !self.won(s))
    }

    /// Whether as many seats play for its Amulet as may.
    fn full(&self, s: &State) -> bool {
        let most = usize::from(self.run.seats).saturating_sub(APART).max(1);
        s.amulet_at
            .is_some_and(|t| self.lines.get(&t).is_some_and(|n| *n >= most))
    }

    /// How many games began from its moment, whichever of them kept it.
    fn begun_there(&self, p: &Point<State>) -> usize {
        let twins = self
            .run
            .points
            .iter()
            .filter(|(_, q)| moment(&q.state) == moment(&p.state));
        twins
            .filter_map(|(id, _)| self.begun.get(id))
            .map(|n| usize::from(*n))
            .sum()
    }

    fn vain(&self, id: PointId) -> bool {
        let most = if self.gained.contains(&id) { WORN } else { VAIN };
        self.failed.get(&id).is_some_and(|n| *n >= most)
    }

    /// Whether a hero without armor has come to nothing often enough with one Amulet to fetch another. An Archeologist with all she needed went
    /// on 16 times from the Plane of Air, till her time was up, and from before the Quest the next Amulet is 6 s away.
    fn tired(&self, s: &State) -> bool {
        const TIMES: usize = 4;
        let beaten = s.amulet_at.and_then(|taken| self.beaten.get(&taken));
        let times = if s.hunted() { 1 } else { TIMES };
        s.swore(Conduct::Nudist) && beaten.is_some_and(|n| *n >= times)
    }

    /// Whether a point leads to nothing but the same lack again. A Tourist began over 40 times from the vibrating square and stopped for want of
    /// one ring each time: it was in a bag that nothing came out of, and that was so since before the Quest. Of 1,819 recorded games that began
    /// where two had ended for one such reason before, 9 came further than any had. The point's own game ended so, or one that began from it,
    /// and two did in all that had reached no more when they began.
    fn dead_end(&self, id: PointId, p: &Point<State>) -> bool {
        let made = self.run.games.get(&p.game).and_then(lack);
        let goals = p.state.reached.len();
        self.lacks.iter().any(|(what, from)| {
            let touched = made == Some(*what) || from.iter().any(|(_, point)| *point == Some(id));
            touched && from.iter().filter(|(n, _)| *n <= goals).count() >= TWICE
        })
    }

    /// Whether nearly all games from its moment end as soon as they begin.
    fn hopeless(&self, s: &State) -> bool {
        let (soon, all) = self.sudden.get(&moment(s)).copied().unwrap_or_default();
        soon >= HOPELESS && 4 * soon > 3 * all
    }

    /// Whether its hero has nothing to pay Asmodeus with, who has ended some games for it, and a save of the same climb has. He lets by whoever has gold
    /// (`minion.c` `demon_talk`), and a Samurai whose last piece was gone died of him 76 times in 174 s, five seconds up from a save with 208.
    fn broke(&self, p: &State) -> bool {
        const TIMES: usize = 3;
        let below = |s: &State| {
            let lair = s.dungeon.special("asmodeus").map_or(2, |his| his.level);
            let climbs = s.pack.relics().amulet && s.in_branch(Branch::Gehennom);
            climbs && s.hero.place.level >= lair && s.killed(Species::ASMODEUS).is_none()
        };
        let pays = |q: &State| q.amulet_at == p.amulet_at && below(q) && q.gold() > 0;
        self.unpaid >= TIMES && p.gold() == 0 && below(p) && self.ready().any(|(_, q)| pays(&q.state))
    }

    /// Whether line after line from its level comes to nothing.
    fn stuck(&self, s: &State) -> bool {
        let row = self.stuck.get(&(level(s), s.reached.len()));
        s.ruleset.finds_gear && !level(s).is_empty() && row.is_some_and(|n| *n >= STUCK)
    }

    /// Whether a point on the way from the ritual to the Amulet is left for an older one that holds more. The way takes something to teleport by, and
    /// another body for the high priest: without either it is left at once, and without one of them after two games that came to nothing. In 213
    /// recorded games with the ritual 194 lives began from saves with neither, for 1,655 s, and none had the Amulet. Of the third and later ones from
    /// saves with bodies alone 3 of 146 had it, one in 525 s, and with a teleport alone 1 of 21, in 300 s: copies of a Monk came into the temple and
    /// none had it off the high priest. With both it is one in 90 s, as for heroes who went back to before the ritual. That save is some seconds older.
    fn barren(&self, id: PointId, point: &Point<State>) -> bool {
        let p = &point.state;
        let relics = p.pack.relics();
        let there = p.invoked() || self.rited && relics.book;
        if !p.ruleset.finds_gear || !there || relics.amulet {
            return false;
        }
        let failed = self.failed.get(&id).copied().unwrap_or(0);
        let poor = match (p.bodies_held() > 0, p.jumps_below()) {
            (false, false) => true,
            // The same want would come down with it by another ritual.
            (false, true) => !p.invoked() || failed >= BARREN,
            (true, false) => p.invoked() && failed >= BARREN,
            (true, true) => false,
        };
        poor && self.richer(p)
    }

    /// Whether a point below the Castle without the Amulet has fewer than three bodies left, once the ritual left its hero with none and nothing to teleport
    /// by, and an older one has more, whatever relics that lacks. An Archeologist did the ritual four times from saves with one body, had nothing left
    /// each time and never the Amulet, in 236 s, and a save from 12 s before the first had two and three scrolls that make them. One after the ritual that
    /// has a body and a teleport stays as good as any.
    fn drained(&self, p: &State) -> bool {
        let below = |s: &State| s.reached.contains(&Goal::Valley) && !s.pack.relics().amulet;
        let ready = p.invoked() && p.bodies_held() > 0 && p.jumps_below();
        let rich = |(id, point): (PointId, &Point<State>)| {
            let q = &point.state;
            q.bodies_held() >= SPARE
                && below(q)
                && !q.invoked()
                && q.hero.turn < p.hero.turn
                && q.hero.wishes >= p.hero.wishes
                && self.spent.get(&id).is_none_or(|n| *n < SPENT)
                && !self.hopeless(q)
                && !self.shut(id, q)
                && !self.stuck(q)
        };
        self.dry && below(p) && !ready && p.bodies_held() < SPARE && self.ready().any(rich)
    }

    /// Whether a point has lost a relic that an older one still holds, with every other that this one had by then. Whatever it reached without that one
    /// counts for nothing. In one round three heroes began lives from such points, and none had it back or did the ritual: a Barbarian 29, with 30
    /// points that held all three, as he had been beaten from those more often; a Monk 32; and a Knight, whose Bell was gone as she took up the Book, 44 in
    /// 324 s, with one from 16 s before.
    ///
    /// Its first lives may have it back where the thief is about or fell on that very level.
    fn robbed(&self, p: &State) -> bool {
        const LIVES: usize = 2;
        const ABOUT: i64 = 20;
        let lacks = |p: &State| {
            let (due, has) = (p.relics_due(), p.pack.relics());
            Relics {
                bell: due.bell && !has.bell,
                candelabrum: due.candelabrum && !has.candelabrum,
                book: due.book && !has.book,
                amulet: due.amulet && !has.amulet,
            }
        };
        let gone = lacks(p);
        if !p.ruleset.finds_gear || gone == Relics::default() {
            return false;
        }
        let holds = |(id, point): (PointId, &Point<State>)| {
            let q = &point.state;
            q.hero.turn < p.hero.turn
                && q.pack.relics().of(gone) > 0
                && lacks(q) == Relics::default()
                && q.hero.wishes >= p.hero.wishes
                && !self.hopeless(q)
                && !self.shut(id, q)
        };
        let seen = |h: &Holder| p.sighting(h.species).is_some_and(|s| p.hero.turn <= s.turn + ABOUT);
        let near = |h: &Holder| h.at.place == p.hero.place && (h.dead || seen(h)) && p.stolen(h.relic);
        let begun = || {
            let same = self.run.points.iter().filter(|(_, q)| lacks(&q.state) == gone);
            same.filter_map(|(id, _)| self.failed.get(id)).sum::<usize>()
        };
        let chance = p.legs.holders.iter().any(near) && begun() < LIVES;
        !chance && self.ready().any(holds)
    }

    /// Whether a point lacks what some games have ended for the want of before the ritual, and an older one with the Bell and the Candelabrum holds it: the
    /// scroll that lifts the curse of a relic, or seven candles. Of 53 heroes with games that ended for that curse 25 of the 27 with one or two came to
    /// the ritual, and 11 of the 26 with more. A Barbarian's two scrolls were washed blank in a moat: 95 games ended so, and 283 of 301 began from saves
    /// without one. That its relics are not cursed now helps little, as the Wizard curses them again.
    fn wanting(&self, p: &State) -> bool {
        const ENDS: usize = 3;
        if !p.ruleset.finds_gear || p.invoked() || p.pack.relics().amulet {
            return false;
        }
        let ended = |what: &str| self.lacks.get(what).is_some_and(|all| all.len() >= ENDS);
        let better = |has: fn(&State) -> bool| {
            let older = |(id, point): (PointId, &Point<State>)| {
                let q = &point.state;
                let relics = q.pack.relics();
                has(q)
                    && relics.bell
                    && relics.candelabrum
                    && relics.cover(q.relics_due())
                    && q.hero.turn < p.hero.turn
                    && q.hero.wishes >= p.hero.wishes
                    && self.spent.get(&id).is_none_or(|n| *n < SPENT)
                    && !self.hopeless(q)
                    && !self.shut(id, q)
                    && !self.stuck(q)
            };
            !has(p) && self.ready().any(older)
        };
        ended("it lacks what lifts the curse of a relic") && better(State::frees)
            || ended("it lacks seven candles") && better(State::candled)
    }

    /// Whether a point in Orcus' town or below it holds no potion that lifts its hero over it, and lives from such ones have come to nothing, where an older
    /// one of the same climb has one.
    ///
    /// From the third such life on 28 heroes of recorded games came past the town once in 457 s. From a save with one heroes did once in 22 s, counted with
    /// all lives after it, where it lay up to three levels below the town, in 87 s up to six, in 125 s up to nine and in 159 s from deeper: so it pays
    /// from all the way down. [`no_wishscum::lifts`] counts it for ten levels, and a dozen bodies or a fresh save outweighed that.
    fn sinks(&self, p: &State) -> bool {
        const LIVES: usize = 3;
        /// The same for one that drank it as nothing else led on, which is further than the save before that. Of 424 lives from such saves two came
        /// past the town, none of the 199 after the sixth, in 227 s, and from older saves with a potion one did in 33 s.
        const DRUNK: usize = 6;
        /// The games from a save that has one after which it is no better.
        const TRIED: usize = 6;
        let lives = self.sunk.get(&p.amulet_at).copied().unwrap_or(0);
        p.ruleset.finds_gear
            && lives >= if p.found.drunk { DRUNK } else { LIVES }
            && p.below_town()
            && p.lifts_held() == 0
            && self.ready().any(|(id, point)| {
                let q = &point.state;
                q.amulet_at == p.amulet_at
                    && q.below_town()
                    && q.lifts_held() > 0
                    && q.hero.turn < p.hero.turn
                    && q.hero.wishes >= p.hero.wishes
                    && self.failed.get(&id).is_none_or(|n| *n < TRIED)
                    && !self.hopeless(q)
                    && !self.shut(id, q)
                    && !self.stuck(q)
                    && !self.robbed(q)
            })
    }

    /// Whether an older point leads to the ritual with more bodies, or with something to teleport by that this one lacks, and has not been tried too
    /// often itself. One from before the Book has bodies to spare for it: a Monk had it twelve seconds after such a save. None that would give back a wish,
    /// or that is left for any other ([`Self::shut`]).
    fn richer(&self, p: &State) -> bool {
        self.ready().any(|(id, point)| {
            let q = &point.state;
            let more = q.bodies_held() > p.bodies_held() || q.jumps_below() && !p.jumps_below();
            let spent = self.spent.get(&id).copied().unwrap_or(0);
            let relics = q.pack.relics();
            let leads = relics.bell && relics.candelabrum && (relics.book || q.bodies_held() >= SPARE);
            more && leads
                && q.hero.turn < p.hero.turn
                && q.hero.wishes >= p.hero.wishes
                && !q.invoked()
                && spent < SPENT
                && !self.unready(id, point)
                && !self.hopeless(q)
                && !self.shut(id, q)
                && !self.stuck(q)
        })
    }

    /// Whether a point with the Amulet is left for a better one out of Gehennom, once a game has come to the planes: a poor one ([`State::poor_aloft`]) up
    /// to the Plane of Air. In recorded games 533 lives began from such poor
    /// ones after the first came to a plane, 1,953 s, and none came past Air; from the better ones 5 of 169 did, in 1,095 s. A Monk began ten with 4 to 23
    /// HP of his own and had 165 on Dlvl 10, seventeen seconds before. The way back costs little beside that: lives from Dlvl 1 to 5 came to Earth once in
    /// 8 s, from the ten levels below once in 14 and 21 s, and from the next five once in 43. Further on than Air the poor ones do as well as others.
    ///
    /// And one on Air is, however whole, for a good one from below it once a game has ended there: a hero comes past Air within some 7 s of its arrival or
    /// not at all. Of 217 lives that began on Air after such an end none came past it, in 773 s, and those from good saves below it did once in 145 s.
    ///
    /// Where none below is that good, one on Air is left after three lives from it for any there that is not poor. In the crowd that shut a hero in other
    /// dice change little: in 117 recorded games 22 of 300 first lives from such saves came past it, 5 of 131 second and third ones, and none of the 135
    /// after them, in 370 s. Of the lives that came in by the portal once more one in four did.
    fn poor_up_there(&self, id: PointId, p: &State) -> bool {
        const LIVES: usize = 3;
        if self.lost_on_air && p.on_air() {
            let penned = self.failed.get(&id).is_some_and(|n| *n >= LIVES);
            return self.leads_on(p, |q| q.depth() > AIR && (q.whole_aloft() || penned && !q.poor_aloft()));
        }
        p.depth() >= AIR && p.poor_aloft() && self.leads_on(p, State::whole_aloft)
    }

    /// Whether a point on the Plane of Fire in whose body few HP are left is left for another, once a game has ended there. Of 29 lives that began there with
    /// fewer than 54 one came further, of 35 with more 27 did: a Tourist lost 19 in a row among the crowd that had closed about him, and came on in all
    /// seven from the save of his arrival, 30 turns before.
    ///
    /// So one from there with more HP is the first choice, which costs no plane again. Where there is none the way back is long, over Earth and Air, and it
    /// is left after three lives that ended there, for a good one from before: one on those planes if there is any, as it has come further.
    fn thin_on_fire(&self, p: &State) -> bool {
        const THIN: i32 = 54;
        const LIVES: usize = 3;
        let thin = |s: &State| s.hero.hp < THIN && !s.holds_body();
        let fire = |s: &State| s.in_branch(Branch::Planes) && s.depth() == FIRE;
        let lives = self.lost.get(level(p)).copied().unwrap_or(0);
        lives > 0
            && fire(p)
            && thin(p)
            && (self.leads_on(p, |q| fire(q) && !thin(q))
                || lives >= LIVES && self.leads_on(p, |q| q.depth() > FIRE && q.whole_aloft()))
    }

    /// Whether a point where the hero is stunned on a plane is left for one from a few turns before it with a clear head, on the same plane, or below Earth
    /// for one there. Not for one on the plane before: that would have to be crossed again.
    ///
    /// And whether one where it is blind on Earth is for an older one that sees, there or on the first levels: that passes more slowly, and a Tourist found
    /// no way over in six lives from such saves, where the one from Dlvl 1 got on. An air elemental has no eyes, and is no worse for it.
    fn dazed(&self, p: &State) -> bool {
        const TURNS: i64 = 50;
        const LEVELS: i16 = 5;
        let blind = |s: &State| s.hero.is(Conditions::BLIND) && s.hero.form != Some(Form::Air);
        let gropes = p.on_earth() && blind(p);
        let before = |q: &State| {
            let (same, below) = (q.hero.place == p.hero.place, q.in_branch(Branch::Doom) && p.on_earth());
            let soon = (p.hero.turn - TURNS..p.hero.turn).contains(&q.hero.turn);
            let clears = p.reels_aloft() && soon && (same || below);
            let sees = gropes && !blind(q) && !q.poor_aloft() && q.hero.turn < p.hero.turn;
            !q.hero.is(Conditions::STUNNED) && (clears || sees && (same || below && q.depth() <= LEVELS))
        };
        (p.reels_aloft() || gropes)
            && self.ready().any(|(id, point)| {
                let q = &point.state;
                before(q)
                    && q.goes_on_aloft()
                    && q.hero.wishes >= p.hero.wishes
                    && !self.hopeless(q)
                    && !self.stuck(q)
                    && !self.shut(id, q)
                    && !self.poor_up_there(id, q)
            })
    }

    /// Whether some game has come to the planes with the Amulet, and one of its saves out of Gehennom that `may` be is fit to go on from.
    fn leads_on(&self, p: &State, may: impl Fn(&State) -> bool) -> bool {
        self.risen
            && p.ruleset.finds_gear
            && p.pack.relics().amulet
            && self.ready().any(|(id, point)| {
                let q = &point.state;
                q.goes_on_aloft()
                    && may(q)
                    && q.hero.wishes >= p.hero.wishes
                    && !self.hopeless(q)
                    && !self.shut(id, q)
                    && !self.stuck(q)
            })
    }

    /// Whether no ritual comes of a point: its hero lacks something for it, or those that went on from it found so.
    fn unready(&self, id: PointId, point: &Point<State>) -> bool {
        let p = &point.state;
        p.unready_for_ritual().is_some()
            || p.ruleset.finds_gear && p.pack.relics().book && !p.invoked() && self.dead_end(id, point)
    }

    fn worth(&self, id: PointId, point: &Point<State>, due: Relics) -> Worth {
        let p = &point.state;
        let lost = self.lost(point);
        let spent = self.spent.get(&id).copied().unwrap_or(0);
        let rank = p.rank();
        if p.ruleset.finds_gear {
            // The way up is walked in bodies, a charge of the wand each, which take it some two levels.
            let bodies = if p.pack.relics().amulet {
                5 * i64::from(p.remakes().min(20))
            } else {
                0
            };
            // What a hero grew into is not given up for the deaths on the level it stands on: they count for less the farther on it is.
            // Nor is what it won for its hunger or its wounds there: a Monk that had Vlad's Candelabrum, and was weak, went on from
            // before the tower when a dragon killed it.
            // A visit to the Sanctum takes half a minute, one in fifteen has the Amulet, and before the ritual lies nothing that would help but
            // the wand for one that lost it.
            let able = (p.pack.holds(Kind::WAN_POLYMORPH) || p.morphs()) && p.chooses();
            let most = if p.invoked() && !p.pack.relics().amulet && able {
                5 * SPENT
            } else {
                SPENT
            };
            // Without what the ritual takes it is no further on than one that has yet to beat Vlad.
            let come = if self.unready(id, point) {
                p.reached.iter().filter(|g| **g < Goal::Candelabrum).count() as i64 - 1
            } else {
                rank[0]
            };
            // Counted in halves, as the Book is worth less than any goal to one that came out of it with nothing left: from such saves 3 of 54 heroes
            // did the ritual in 25 minutes, and 17 of 53 from the save before it that had three charges or more. One before it that is no
            // richer comes after both.
            let bound = !p.invoked() && !p.pack.relics().amulet && come == rank[0];
            let dry = match p.reached.contains(&Goal::Book) {
                true if bound && p.runs_dry(2) => 3,
                false if bound && p.runs_dry(3) => 1,
                _ => 0,
            };
            let goals = 2 * (come - (spent / most) as i64) - dry;
            // One that got nowhere on a level of its Quest begins from the one before, whole, and comes back to it sooner.
            let there = if p.in_branch(Branch::Quest) { 25 } else { 3 } * lost;
            let stock = if p.reached.contains(&Goal::Valley) && !p.invoked() && !p.pack.relics().amulet {
                let has = f64::from(p.ready_for(Part::Gehennom).share)
                    + if p.hero.form.is_some() { BODY } else { 0.0 }
                    + WHOLE * f64::from(p.hero.hp) / f64::from(p.hero.hp_max.max(1));
                // A level further on is worth next to nothing beside that.
                (has - LOST * (1.0 + spent as f64).log2()) as i64 + rank[1] / 50
            } else {
                // Of two in the Dungeons the one with more HP of its own goes on, though it stands up to ten levels lower.
                let worn = if p.in_branch(Branch::Doom) && self.leads_on(p, State::whole_aloft) {
                    3 * i64::from((SOUND - p.hero.own_hp().0).clamp(0, SOUND))
                } else {
                    0
                };
                rank[1] + bodies - worn - (4 * spent * spent + there) as i64
            };
            return Worth {
                vain: Reverse(
                    self.hopeless(p)
                        || p.misses_him()
                        || self.shut(id, p)
                        || self.broke(p)
                        || self.barren(id, point)
                        || self.drained(p)
                        || self.robbed(p)
                        || self.wanting(p)
                        || self.sinks(p)
                        || self.poor_up_there(id, p)
                        || self.thin_on_fire(p)
                        || self.dazed(p),
                ),
                worn: Reverse(false),
                keeps: goals.max(0) as usize,
                restocks: Reverse(false),
                fit: p.fit(),
                won: (false, false),
                goals,
                armed: true,
                stock,
                lost: Reverse((lost, spent)),
                way: rank[1..].to_vec(),
                live: Reverse(0),
                turn: p.hero.turn,
            };
        }
        Worth {
            vain: Reverse(self.vain(id)),
            worn: Reverse(
                (p.bare_of_all() || p.poor()) && self.failed.get(&id).is_some_and(|n| *n > 0)
                    || self.tired(p)
                    || self.dead_end(id, point),
            ),
            keeps: p.pack.relics().of(due),
            restocks: Reverse(p.restocks()),
            fit: p.fit(),
            won: (self.proven.contains(&id), self.won(p)),
            goals: rank[0] - (lost.max(spent) / DOOMED) as i64,
            armed: p.armed(),
            stock: if p.phase() == Phase::Stock {
                rank[1] - WANT * (lost + spent) as i64
            } else {
                0
            },
            lost: Reverse((lost, spent)),
            way: rank[1..].to_vec(),
            live: Reverse(self.live.get(&id).copied().unwrap_or(0)),
            turn: p.hero.turn,
        }
    }

    /// The best ready point for a line that stood at `from`, of those that `may` be.
    fn best(&self, from: &State, may: impl Fn(PointId, &Point<State>) -> bool) -> Option<(PointId, &'a Point<State>)> {
        let due = from.relics_due();
        let of = self.ready().filter(|(id, p)| may(*id, p));
        of.max_by_key(|(id, p)| (self.worth(*id, p, due), *id))
    }

    /// What the point lacks beside the line it is for, and beside the best clean point with more of some piece. Nothing is
    /// decided by it: the first races show whether a line comes up short.
    fn short(&self, id: PointId, line: &State, may: impl Fn(PointId, &Point<State>) -> bool) -> Option<Short> {
        let holds = kit(&self.run.points.get(&id)?.state);
        let due = line.relics_due();
        let more = |p: &Point<State>| kit(&p.state).iter().zip(&holds).any(|((_, a), (_, b))| a > b);
        let clean = |p: &Point<State>| self.lost(p) == 0 && p.state.fit() && p.state.pack.relics().cover(due);
        let other = self.best(line, |id, p| may(id, p) && clean(p) && more(p));
        let theirs = other.map(|(_, p)| kit(&p.state));
        let pieces = holds
            .iter()
            .zip(kit(line))
            .enumerate()
            .map(|(i, (&(name, holds), (_, line)))| Piece {
                name,
                holds,
                line,
                other: theirs.map_or(0, |t| t[i].1),
            });
        let pieces: Vec<_> = pieces.filter(|p| p.holds < p.line.max(p.other)).collect();
        (!pieces.is_empty()).then(|| Short {
            other: other.map(|(id, _)| id),
            pieces,
        })
    }

    /// Begins a game from a point, and counts it.
    fn begin(&mut self, id: PointId, p: &'a Point<State>, short: Option<Short>) -> Restore<State> {
        let begun = self.begun.entry(id).or_default();
        *begun = begun.saturating_add(1);
        let mut nth = *begun;
        // Each line that begins again keeps the same moment anew, and counted from there they all played on alike.
        if p.state.ruleset.finds_gear {
            let twin =
                |q: &Point<State>| q.state.hero.turn == p.state.hero.turn && q.state.hero.place == p.state.hero.place;
            let twins = self.run.points.iter().filter(|(other, q)| **other != id && twin(q));
            nth += twins.filter_map(|(other, _)| self.begun.get(other)).sum::<u16>();
        }
        let vary = slips(nth);
        *self.live.entry(id).or_default() += 1;
        if p.state.in_branch(Branch::Planes) {
            *self.crowd.entry(level(&p.state)).or_default() += 1;
        }
        let mut state = again(&p.state, self.run.now);
        state.course.vary = vary;
        // What the lines before it tried counts on, as the clock does.
        state.course.goes_on(tries(self.run));
        // And what they saw of the levels that it knows, which are the same ones: in 177 recorded games half of the time of the looks for stairs up
        // went by at depths where a line before had found them.
        if state.ruleset.finds_gear {
            let dungeon = Arc::make_mut(&mut state.dungeon);
            let games = self.run.games.values();
            let told: BTreeSet<Place> = games.flat_map(|g| dungeon.recall(&g.state.dungeon)).collect();
            state.found.recalled += told.len() as u32;
            if told.contains(&state.hero.place) && state.level().is_some_and(|l| l.up().is_some()) {
                state.found.walled = None;
            }
        }
        let row = self.stuck.get(&(level(&p.state), p.state.reached.len()));
        state.course.fruitless = Some((p.state.hero.place, row.copied().unwrap_or_default()));
        if let Some(taken) = p.state.amulet_at {
            *self.lines.entry(taken).or_default() += 1;
        }
        Restore {
            point: id,
            state,
            short,
        }
    }

    /// Begins the next trip of a line, if one is due, and says why.
    fn trip(&mut self, g: &Line<State>) -> Option<(Restore<State>, String)> {
        let (point, to, why) = trip::next(self.run, g).filter(|_| g.state.ruleset.finds_gear)?;
        let mut restore = self.begin(point, &self.run.points[&point], None);
        restore.state.found.trip = to;
        // Who stood in the Quest without the Castle's wand goes for that first.
        restore.state.found.quits |= g.state.found.quested.is_some() && !g.state.reached.contains(&Goal::Wand);
        Some((restore, why))
    }
}

/// How often the `nth` game restored from one moment slips. All games of a moment read one row of dice, each from where its slips
/// left it. Two that stand close may land on the same die, since no turn takes a fixed number of them, and are one game from
/// then on. Of the pairs of one build's games 8 of 388 with 2 slips between them shared ten turns or
/// more, and 3 of 728 others.
pub fn slips(nth: u16) -> u16 {
    nth.saturating_mul(4)
}

/// The copies that the run's games made, one after another.
pub fn tries(run: &Run) -> u64 {
    run.games.values().map(|g| g.state.course.tries).max().unwrap_or(0)
}

/// What was known of a game that is played on, on other dice, with which it may find now what it did not then.
pub fn again(was: &State, now: Duration) -> State {
    let mut state = State {
        course: Course::begun(was, now, 0),
        ..was.clone()
    };
    state.legs.hunt = None;
    // Those tell what its old dice came to.
    (state.found.foiled, state.found.untraced, state.found.froze) = (None, None, None);
    state
}

/// What the seat of a game that ended plays on from.
pub fn restore(run: &Run, ended: GameId) -> Option<Restore<State>> {
    let mut record = Record::of(run);
    let ended = run.games.get(&ended)?;
    // Where each line dies within seconds none lives till it is moved.
    if let Some((restore, why)) = record.trip(ended) {
        tracing::info!(why, "the line moves");
        return Some(restore);
    }
    let line = &ended.state;
    let start = run.start.filter(|_| line.dawdles(run.now));
    let start = record.ready().find(|(id, _)| start == Some(*id));
    if let Some((id, p)) = start {
        return Some(record.begin(id, p, None));
    }
    let trip = line.found.trip;
    let leads = |p: &Point<State>| {
        let s = &p.state;
        !record.hopeless(s) && !record.stuck(s) && !record.robbed(s) && !record.wanting(s)
    };
    let (id, p) = record
        .best(line, |id, p| trip::own(trip, id, p) && leads(p))
        .or_else(|| record.best(line, |_, p| leads(p)))
        // What shut the way on the first level may be the hero's own doing: a Samurai stood between two boulders in 133 lines, and each went on
        // from a save of that. The first save there is from before it.
        .or_else(|| {
            let shut = line.ruleset.finds_gear && line.walled_in();
            let there = record
                .ready()
                .filter(|(_, p)| shut && p.state.hero.place == line.hero.place);
            there.min_by_key(|(id, p)| (p.state.hero.turn, *id))
        })
        .or_else(|| record.best(line, |_, _| true))?;
    let short = record.short(id, line, |_, _| true);
    let mut restore = record.begin(id, p, short);
    restore.state.found.trip = trip;
    // It is the same level for every line of the game.
    restore.state.found.town = restore.state.found.town.or(line.found.town);
    // Its copies looked over the very plane it comes back to, and may have found the way off it.
    if line.ruleset.finds_gear && line.course.bare.knows(&restore.state) {
        let mut bare = line.course.bare.clone();
        bare.finds(line);
        restore.state.course.bare = bare.from(&restore.state);
    }
    Some(restore)
}

/// A seat's first game, from the run's first view.
pub fn opening(run: &Run, start: PointId) -> Restore<State> {
    let state = run.points.get(&start).map(|p| (*p.state).clone()).unwrap_or_default();
    // Seat 1 may have gone on from it already, as it may be a later point that stands in for a start that was lost.
    let begun = Record::of(run).begun.get(&start).copied().unwrap_or(0);
    let vary = slips(begun.saturating_add(1));
    Restore {
        point: start,
        state: State {
            course: Course::begun(&state, run.now, vary),
            ..state
        },
        short: None,
    }
}

/// Moves each seat that another line has left behind onto that line's ground.
///
/// In every win of one day's races the line that won was a relay: whichever seat finished a leg first kept a point, and the others
/// went on from it.
pub fn moves(run: &Run) -> Vec<Move<State>> {
    let mut record = Record::of(run);
    let seated = run
        .games
        .iter()
        .filter(|(_, g)| g.seated && g.stage == Stage::Playing && g.successor.is_none());
    let mut seats: Vec<_> = seated
        .filter(|(_, g)| run.now.saturating_sub(g.born) >= SETTLE)
        .collect();
    // The furthest behind goes first.
    seats.sort_by_key(|(id, g)| (g.state.rank(), **id));
    let mut out = Vec::new();
    for (_, g) in seats {
        let trip = g.state.found.trip;
        if let Some((restore, why)) = record.trip(g) {
            out.push(Move {
                seat: g.seat,
                why,
                restore,
            });
            continue;
        }
        let own = g.state.amulet_at;
        // A seat may climb within its own line, however full: that adds none to it.
        let clean = |p: &Point<State>| {
            record.lost(p) == usize::from(own.is_some() && p.state.amulet_at == own && record.full(&p.state))
        };
        let ahead = |p: &Point<State>| {
            ahead(&p.state, &g.state)
                && (record.won(&p.state) || clean(p))
                && !p.state.bare_of_all()
                && !record.tired(&p.state)
        };
        let ahead = |p: &Point<State>| ahead(p) && !(p.state.ruleset.finds_gear && record.begun_there(p) >= OFTEN);
        let ahead =
            |p: &Point<State>| ahead(p) && !(own.is_some() && p.state.amulet_at == own && regrets(&p.state, &g.state));
        // What it lacks a goal for it goes to at once. A climb is waited for.
        let due = |p: &Point<State>| p.state.rank()[0] > g.state.rank()[0] || run.now.saturating_sub(p.at) >= PATIENCE;
        let due = record
            .ready()
            .any(|(id, p)| trip::own(trip, id, p) && ahead(p) && due(p));
        let to = record
            .best(&g.state, |id, p| trip::own(trip, id, p) && ahead(p))
            .filter(|(id, p)| due && !record.vain(*id) && p.state.pack.relics().cover(g.state.relics_due()))
            .filter(|(id, p)| {
                !record.shut(*id, &p.state) && !record.barren(*id, p) && !record.poor_up_there(*id, &p.state)
            });
        // A seat took a point its own fork had kept on the climb, and the fork, further up with the race's first Amulet, was ended.
        let mut forks = run
            .games
            .values()
            .filter(|f| f.seat == g.seat && !f.seated && f.stage == Stage::Playing && !f.over);
        let to = to.filter(|(_, p)| forks.all(|f| self::ahead(&p.state, &f.state)));
        if let Some((point, p)) = to {
            let short = record.short(point, &g.state, |_, p| ahead(p));
            out.push(Move {
                seat: g.seat,
                why: format!("another line has gone further: {}", p.state.progress().summary),
                restore: record.begin(point, p, short),
            });
        }
    }
    out
}

/// Whether a point is so far past a line that its seat gains by a move.
pub fn ahead(p: &State, line: &State) -> bool {
    // A line that left its kit unfinished is no ground for one that did not: a race moved every seat onto one, and all
    // reached the Book short of it.
    let short = |s: &State| s.reached.last() > Some(&Goal::Gear) && !s.reached.contains(&Goal::Gear);
    if short(p) && !short(line) {
        return false;
    }
    let (theirs, mine) = (p.rank(), line.rank());
    let up = theirs[1] - mine[1];
    theirs[0] > mine[0]
        || theirs[0] == mine[0] && p.pack.relics().amulet && up >= if p.in_branch(Branch::Planes) { 1 } else { CLIMB }
}

/// Whether a point of a line's own climb is ahead of it by the potions alone that lift a level, which the line has drunk or lost since. A Valkyrie, alive and
/// whole, was sent back three times to one with 11 HP on her own level for a potion that froze, and lost it again on the same dice each time.
pub fn regrets(p: &State, line: &State) -> bool {
    let climbed = |s: &State| s.rank()[1] - no_wishscum::lifts(s);
    let both = [p, line].iter().all(|s| s.pack.relics().amulet);
    p.ruleset.finds_gear && both && climbed(p) <= climbed(line)
}

/// The pieces a line needs and may run out of, each up to as many as matter.
fn kit(s: &State) -> [(&'static str, u32); 8] {
    let count = |kinds: &[Kind], most: u32| s.pack.sum(|i| kinds.contains(&i.kind) && !i.cursed()).min(most);
    let digs = s.pack.holds(Kind::PICK_AXE) || s.pack.charges(Kind::WAN_DIGGING) > 0;
    [
        ("smoky", s.pack.smoky().map(|i| i.count).sum::<u32>().min(1)),
        ("life saving", count(&[Kind::AMULET_OF_LIFE_SAVING], 2)),
        ("full healing", count(&[Kind::POT_FULL_HEALING], 4)),
        (
            "meals",
            count(&[Kind::LEMBAS_WAFER, Kind::FOOD_RATION, Kind::CRAM_RATION], 2),
        ),
        ("digger", u32::from(digs)),
        ("rises", s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed).min(8)),
        ("unicorn horn", count(&[Kind::UNICORN_HORN], 1)),
        ("weapon", s.pack.sum(|i| s.is_weapon(i)).min(1)),
    ]
}

/// Why ending this game for a restore would cost its seat more than it mends.
pub fn loses(run: &Run, state: &State) -> Option<String> {
    // The relics of a hero past saving, or of a game that gets nowhere, are as good as lost.
    if state.past_saving().is_some() || state.stalled(run.now) {
        return None;
    }
    let record = Record::of(run);
    if state.unready_for_ritual().is_some() {
        let best = record.best(state, |_, _| true);
        let better = best.is_some_and(|(id, p)| !record.unready(id, p));
        return (!better).then(|| "no point of the run has what it lacks for the ritual".to_owned());
    }
    if (state.bare_of_all() || record.tired(state)) && record.ready().any(|(_, p)| p.state.begins_whole()) {
        return None;
    }
    if state.course.spilt {
        // A point of the first levels has them all to wish for yet.
        let holds =
            |s: &State| s.reached.contains(&Goal::Gear) && !s.restocks() && s.pack.relics().cover(state.relics_due());
        let has = record.ready().any(|(id, p)| holds(&p.state) && !record.vain(id));
        return (!has).then(|| "no point of the run holds what it lost".to_owned());
    }
    let best = record.best(state, |_, _| true).map(|(_, p)| &p.state);
    let held = Relics {
        amulet: state.pack.relics().amulet,
        ..if state.invoked() {
            Relics::default()
        } else {
            state.pack.relics()
        }
    };
    // What only leads to the same lack again is as good as lost too.
    let spent = |(id, p): (PointId, &Point<State>)| p.state.pack.relics().cover(held) && record.dead_end(id, p);
    if held != Relics::default() && !best.is_some_and(|b| b.pack.relics().cover(held)) && !record.ready().any(spent) {
        return Some("no point of the run holds the relics you do".to_owned());
    }
    // One that lost a relic goes back to a point that holds it. That leaves a sword lost.
    let robbed = !state.pack.relics().cover(state.relics_due());
    // And before its first goal a line has nothing to lose.
    if robbed || state.armed() || state.reached.is_empty() {
        return None;
    }
    let as_far = best.is_some_and(|b| b.armed() && b.rank()[0] >= state.rank()[0]);
    (!as_far).then(|| "no point of the run stands as far on with it".to_owned())
}

impl State {
    /// The other bodies that it has by its wand, with four for each scroll that fills it.
    fn bodies_held(&self) -> u32 {
        self.pack.charges(Kind::WAN_POLYMORPH) + 4 * self.fills()
    }

    /// Whether it has a charge for another body, or what puts one into its wand. The ring of polymorph is none in hand up there: with a foe beside the
    /// hero 4 sets of copies in 202 that wore it on the Plane of Air changed him and 59 in 425 on that of Earth, with nobody near 33 in 78 and 50 in 212.
    /// Nearly all poor lives held it, and with it the one that says into what.
    fn holds_body(&self) -> bool {
        self.pack.charges(Kind::WAN_POLYMORPH) > 0 || self.pack.holds(Kind::WAN_POLYMORPH) && self.charges()
    }

    /// Whether a hero that finds its gear stands on the Plane of Earth.
    fn on_earth(&self) -> bool {
        self.ruleset.finds_gear && self.in_branch(Branch::Planes) && self.depth() == EARTH
    }

    /// Whether it stands on the Plane of Air with the Amulet.
    fn on_air(&self) -> bool {
        self.in_branch(Branch::Planes) && self.depth() == AIR && self.pack.relics().amulet
    }

    /// Whether it has few HP of its own and no other body in hand.
    fn poor_aloft(&self) -> bool {
        self.hero.own_hp().0 < WEAK && !self.holds_body()
    }

    /// Whether a hero that finds its gear is out of Gehennom with the Amulet.
    fn came_out(&self) -> bool {
        self.ruleset.finds_gear && self.pack.relics().amulet && !self.in_gehennom()
    }

    /// Whether it is out of Gehennom with the Amulet and fit to go on.
    fn goes_on_aloft(&self) -> bool {
        let out = self.in_branch(Branch::Doom) || self.in_branch(Branch::Planes);
        out && self.pack.relics().amulet && self.fit()
    }

    /// Whether it has many HP of its own, or another body in hand, as a save has that is one to go back to from the planes.
    fn whole_aloft(&self) -> bool {
        self.hero.own_hp().0 >= HALE || self.holds_body()
    }

    /// Whether it has something to teleport by in the Sanctum, where a cursed scroll takes nobody.
    fn jumps_below(&self) -> bool {
        let reads = |i: &Item| i.kind == Kind::SCR_TELEPORTATION && !i.cursed();
        self.pack.charges(Kind::WAN_TELEPORTATION) > 0 || self.pack.sum(reads) > 0
    }

    /// Whether a hero without armor has little left of what does for it, on her way down or up: potions of full healing and other bodies. An
    /// Archeologist came to the Amulet with 11 and one of them, where others have 25 and 21, and began 58 times from there till his time was up.
    fn bare_of_all(&self) -> bool {
        const LEAST: u32 = 26;
        let left = self.pack.count(Kind::POT_FULL_HEALING) + self.pack.charges(Kind::WAN_POLYMORPH);
        self.swore(Conduct::Nudist) && self.reached.contains(&Goal::Bell) && left < LEAST
    }

    /// Whether a hero has lost nearly all potions of full healing on the way to the Amulet. A Rogue whose bag was gone and a Priest who had
    /// 16 of them one goal before and then none each began some 20 times from such a point, for more than a minute, with a whole one a goal
    /// or two behind it. Of 398 lines that began again on that way 388 did so with two at the most, and no other point had fewer than six.
    fn poor(&self) -> bool {
        const FEW: u32 = 4;
        let on_its_way = self.reached.contains(&Goal::Bell) && !self.pack.relics().amulet;
        on_its_way && self.pack.count(Kind::POT_FULL_HEALING) < FEW
    }

    /// Whether the Wizard of Yendor lives and is after the Amulet it holds in Gehennom. Without armor 3 of 119 lines from there won, and 103 of
    /// 568 from where he was not seen since he died. With armor it made no difference.
    fn hunted(&self) -> bool {
        const WIZARD: Species = Species::WIZARD_OF_YENDOR;
        let lives = |seen: &Sighting| self.killed(WIZARD).is_none_or(|k| k.turn < seen.turn);
        self.pack.relics().amulet && self.in_gehennom() && self.sighting(WIZARD).is_some_and(lives)
    }

    /// Whether a hero has all it wished for, and nothing behind it yet: the moment before the Quest. It has the Amulet some 6 s after it.
    pub(super) fn begins_whole(&self) -> bool {
        !self.ruleset.finds_gear && self.reached.contains(&Goal::Gear) && !self.reached.contains(&Goal::Bell)
    }

    /// The relics the line has had and still needs. The invocation spends its three.
    pub(crate) fn relics_due(&self) -> Relics {
        let had = |g| self.reached.contains(&g);
        let due = !self.invoked();
        Relics {
            bell: due && had(Goal::Bell),
            candelabrum: due && had(Goal::Candelabrum),
            book: due && had(Goal::Book),
            amulet: had(Goal::Amulet),
        }
    }
}
