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
use crate::no_wishscum;
use crate::no_wishscum::castle::{HOLDS_OUT, SIEGE};
use crate::no_wishscum::ready::Part;
use crate::push::dulled;
use crate::race::trip;
use crate::race::watch::Course;
use crate::rules::{Archive, End, GameId, Kept, Line, Move, Origin, Piece, Point, PointId, Restore, Short, Stage};
use crate::state::{Bless, Relics, Sighting, State};

/// Bad ends on a level that make its points count as a goal less.
const DOOMED: usize = 3;
/// Bad ends of games from one point, with no goal gained by any, after which every other point is better, whatever relic it
/// holds: a relic comes before all else, and a seat went back to one such point for ever.
const VAIN: usize = 5;
/// Bad ends of games from one point that make it count as a goal less, for a hero that finds its gear.
const SPENT: usize = 6;
/// Games in a row from one moment of the climb that came no higher than any before, for each of which such a save counts as half a goal less. Of 251 lives
/// begun from the highest level after three to five such 22 came to a new best place, once in 200 s, and of 124 after six or more one did. Where that level
/// had no save, 3 of 138 did from the highest one there was, and none of 42.
const FRUITLESS: usize = 6;
/// Those after which a save that no life comes to a copy from, or of a hero that is blind or dazed, is left for another.
const SOON: usize = 3;
/// Games from one point that ended [`SUDDEN`]ly, after which it is left alone. On one a Knight with 3 of Intelligence lost 25,900 lines to
/// a mind flayer in 20 minutes, 21 a second.
const HOPELESS: usize = 12;
const SUDDEN: Duration = Duration::from_secs(3);
/// The same though some game from it gained a goal. A Monk went back to one 146 times in his five minutes, for all the relics it held.
const WORN: usize = 15;
/// Games for one lack that make a point a dead end, and those in a row from it for what comes again.
const TWICE: usize = 2;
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
    /// The sets of copies that all lives went for the wand of a Castle with, and whether one of them gave it up.
    sieges: BTreeMap<&'a str, (usize, bool)>,
    /// How many games in a row began at one moment of a climb and ended with no copy made and nothing gained.
    barren: BTreeMap<(Place, i64), usize>,
    /// How many in a row began at one moment and ended badly with no goal more.
    futile: BTreeMap<(Place, i64), usize>,
    /// How many in a row began at one moment of a climb and ended badly no higher than some game before had come with that Amulet.
    fruitless: BTreeMap<(Place, i64), usize>,
    /// How many games began on the Astral Plane and ended badly.
    mobbed: usize,
    /// The points that lead to nothing but an end that comes again ([`comes_again`]), and the most wishes that one of them has had granted.
    shut: BTreeSet<PointId>,
    wished: u32,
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

/// What the kinds are worth to a hero that finds its gear that it has read out of the world, each beside a floor of its Quest as 20 or a level of the
/// climb as 10. A Healer went back to a save before her scroll of genocide, and minotaurs then ended 38 of her lines. In 25 of 278 games that still had
/// them past Vlad's Tower they ended 2,380, and master liches 1,542 in 163.
pub fn rid(s: &State) -> i64 {
    let gone = |of: Species| i64::from(s.hero.genocided.contains(&of));
    // Above Gehennom none comes any more, and yet it counts as much there: with 15 inside and none outside a save in the Valley came before one a level
    // up. 37 lives of 8 heroes with the Amulet began in Gehennom again for that alone, and took 818 s.
    let minotaurs = if s.pack.relics().amulet { 15 } else { 50 };
    minotaurs * gone(Species::MINOTAUR) + 15 * gone(Species::MASTER_LICH)
}

fn moment(s: &State) -> (Place, i64) {
    (s.hero.place, s.hero.turn)
}

/// Whether its hero sees nothing or goes astray. On the Planes most do, from the scroll that shows the portal, and nothing better is to be had.
fn unsound(s: &State) -> bool {
    s.ruleset.finds_gear && dulled(s) && !s.in_branch(Branch::Planes)
}

/// How high a hero came with the Amulet, by where it stands and by its last save.
fn rose_to(s: &State) -> i16 {
    let here = if s.pack.relics().amulet { s.depth() } else { i16::MAX };
    s.course.kept.map_or(here, |kept| kept.min(here))
}

fn level(s: &State) -> &str {
    s.level().map_or("", |l| &l.id)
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
fn comes_again(line: &Line<State>) -> bool {
    const ENDS: [&str; 4] = [
        "shut in for good",
        "no way down from its level",
        "robbed of the ring for its other bodies",
        "robbed of the wand for its other bodies",
    ];
    matches!(&line.end, Some(End::Restore(why)) if ENDS.contains(&why.as_str())) || stood_still(line)
}

/// Whether a game without the Amulet ended because it came no further. Of 26 that began within two squares of where such a one had stood one did, in 1,807 s,
/// and of 226 that began elsewhere in those runs ten, in 4,038 s. On the climb it was two of 29 there and one of 157 elsewhere, in as many seconds, so it is
/// let be there.
fn stood_still(line: &Line<State>) -> bool {
    let still = matches!(&line.end, Some(End::Restore(why)) if why.starts_with("it stood no further on"));
    still && line.state.ruleset.finds_gear && !line.state.pack.relics().amulet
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
            sieges: BTreeMap::new(),
            barren: BTreeMap::new(),
            futile: BTreeMap::new(),
            fruitless: BTreeMap::new(),
            mobbed: 0,
            shut: BTreeSet::new(),
            wished: 0,
        };
        // How many games in a row from a point ended for what comes again.
        let mut again: BTreeMap<PointId, usize> = BTreeMap::new();
        // How high games came with the Amulet taken at each turn.
        let mut highest: BTreeMap<i64, i16> = BTreeMap::new();
        let mut lacked = BTreeSet::new();
        for (id, g) in &run.games {
            if g.seated
                && g.stage != Stage::Ended
                && let Some(taken) = g.state.amulet_at
            {
                *r.lines.entry(taken).or_default() += 1;
            }
            let failed = g.end.as_ref().is_some_and(bad);
            let castle = g
                .state
                .dungeon
                .special("castle")
                .and_then(|at| g.state.dungeon.level(at));
            if let Some(castle) = castle.filter(|_| g.state.found.bridge.tries > 0) {
                let (sets, given_up) = r.sieges.entry(castle.id.as_str()).or_default();
                *sets += usize::from(g.state.found.bridge.tries);
                *given_up |= matches!(&g.end, Some(End::Restore(why)) if why == HOLDS_OUT);
            }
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
                let from = run.points.get(&point).map(|p| &p.state);
                if g.end.is_some() {
                    let row = again.entry(point).or_default();
                    *row = if comes_again(g) { *row + 1 } else { 0 };
                }
                // Whom it brought to a further plane it did all for that a save can.
                let rises = from.is_some_and(|p| {
                    let planes = p.in_branch(Branch::Planes) && g.state.in_branch(Branch::Planes);
                    p.ruleset.finds_gear && planes && g.state.depth() < p.depth()
                });
                let (failed, brief) = (failed && !rises, brief && !rises);
                r.mobbed += usize::from(failed && from.is_some_and(|p| p.at_special("astral")));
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
                let on = from.is_some_and(|p| g.state.reached.len() > p.reached.len());
                if matches!(g.end, Some(End::Won(_))) || on {
                    r.gained.insert(point);
                }
                if let Some(p) = from.filter(|p| p.ruleset.finds_gear) {
                    let row = r.futile.entry(moment(p)).or_default();
                    let on = on || matches!(g.end, Some(End::Won(_)));
                    *row = if on { 0 } else { *row + usize::from(failed) };
                }
                if let Some(p) = from.filter(|p| p.ruleset.finds_gear && p.pack.relics().amulet) {
                    let high = p.amulet_at.and_then(|taken| highest.get(&taken)).copied();
                    let higher =
                        rose_to(&g.state) < high.unwrap_or_else(|| p.depth()) || matches!(g.end, Some(End::Won(_)));
                    let row = r.fruitless.entry(moment(p)).or_default();
                    *row = if higher { 0 } else { *row + usize::from(failed) };
                    let row = r.barren.entry(moment(p)).or_default();
                    let on = on || g.state.hero.place != p.hero.place || matches!(g.end, Some(End::Won(_)));
                    *row = if on || tries > 0 {
                        0
                    } else {
                        *row + usize::from(g.ended.is_some())
                    };
                }
                if let Some(p) = from {
                    // Whom it kills where it stands takes it no further.
                    let left = g.state.hero.place != p.hero.place && g.state.come() > p.come();
                    let row = r.stuck.entry((level(p), p.reached.len())).or_default();
                    // With the Amulet no experience level is progress: a Priest's third life ended in the Sanctum at XL 16, from XL 14, and his potion was
                    // kept anew.
                    let climbs = p.ruleset.finds_gear && p.pack.relics().amulet;
                    let grew = !climbs && g.state.hero.xl > p.hero.xl;
                    *row = if on || left || grew {
                        0
                    } else {
                        *row + usize::from(failed)
                    };
                }
                *r.live.entry(point).or_default() += usize::from(g.seated && g.stage != Stage::Ended);
            }
            if let Some(taken) = g.state.amulet_at {
                let high = highest.entry(taken).or_insert(i16::MAX);
                *high = rose_to(&g.state).min(*high);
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
        for (id, p) in run.points.iter().filter(|(_, p)| p.state.ruleset.finds_gear) {
            let own = again.get(id).is_some_and(|n| *n >= TWICE);
            let made = run.games.get(&p.game).filter(|g| comes_again(g));
            // What it kept there since it last came further is the same stay. A Healer had come out of the water on a side of her Quest's first level that
            // nothing leads on from, made some five saves there in each life, and began the next from the newest.
            let stay = made.is_some_and(|g| {
                let (s, at) = (&g.state, &p.state.hero);
                stood_still(g) && at.place == s.hero.place && at.turn > s.course.gained_turn
            });
            let from = made.and_then(|g| match g.origin {
                Origin::Restored { point, .. } => Some(point),
                _ => None,
            });
            if own || stay || from.is_some_and(|from| r.shut.contains(&from)) {
                r.shut.insert(*id);
                r.wished = r.wished.max(p.state.hero.wishes);
            }
        }
        r
    }

    /// Whether a point is left for any other: it leads to nothing but an end that comes again, or would give back a wish that such a one had been granted. An
    /// Archeologist came up into a part of a maze that lava shuts off, and began 136 lives from saves of that, none from the levels above, for 330 s.
    fn shut(&self, id: PointId, s: &State) -> bool {
        self.shut.contains(&id) || s.hero.wishes < self.wished
    }

    /// The points a game can go on from. One of a hero past saving would end at once, whatever relic it holds.
    fn ready(&self) -> impl Iterator<Item = (PointId, &'a Point<State>)> {
        let lives = |p: &Point<State>| p.stage == Kept::Ready && p.state.dying().is_none();
        let kept = self.run.points.iter().filter(move |(_, p)| lives(p));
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

    /// Whether it stands on the Astral Plane where a life begun there came to nothing, and a save on the Plane of Water or of Fire is left. Its crowd stays about whoever begins beside it, who has used
    /// up what it had to teleport by, and who comes from the plane before lands elsewhere, with that. In 22 recorded games that began again both ways
    /// after the first such life 10 of 155 won from the plane before, one in 292 s, and 8 of 221 from here, one in 415.
    fn beset(&self, s: &State) -> bool {
        let before = |q: &State| (q.at_special("water") || q.at_special("fire")) && !self.hopeless(q);
        s.ruleset.finds_gear && self.mobbed > 0 && s.at_special("astral") && self.ready().any(|(_, p)| before(&p.state))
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

    /// Whether so many games in a row from its moment were over before their first copy. None had other dice than the one before in anything that counts,
    /// so it gives way sooner than one from which copies were made ([`FRUITLESS`]).
    fn barren(&self, s: &State) -> bool {
        self.barren.get(&moment(s)).is_some_and(|n| *n >= SOON)
    }

    /// Whether so many came to nothing from the moment of a hero that is blind, stunned or confused, on the climb as [`FRUITLESS`] counts it. It does nearly
    /// nothing that it is to do: a Valkyrie that had made the ritual blind lost 40 lives by the Sanctum's stairs.
    fn blunted(&self, s: &State) -> bool {
        let rows = if s.pack.relics().amulet {
            &self.fruitless
        } else {
            &self.futile
        };
        unsound(s) && rows.get(&moment(s)).is_some_and(|n| *n >= SOON)
    }

    /// Whether line after line from its level comes to nothing.
    fn stuck(&self, s: &State) -> bool {
        let row = self.stuck.get(&(level(s), s.reached.len()));
        s.ruleset.finds_gear && !level(s).is_empty() && row.is_some_and(|n| *n >= STUCK)
    }

    /// Whether a save lies before the Castle that `s` stands at, of a hero about as strong. Who goes on from there comes to another one.
    fn outside(&self, s: &State) -> bool {
        /// The levels that it may be short of.
        const SHORT: u8 = 2;
        self.ready().any(|(_, p)| {
            let p = &p.state;
            let knows = p.dungeon.special("castle").and_then(|at| p.dungeon.level(at));
            let same = knows.is_some_and(|l| l.id == level(s));
            !same && p.hero.xl + SHORT >= s.hero.xl && p.fit() && !self.hopeless(p) && !self.stuck(p)
        })
    }

    /// Whether a point stands at a Castle that lives before it had their sets at, all together, or gave up.
    fn holds_out(&self, s: &State) -> bool {
        let spent = |(sets, given_up): &(usize, bool)| *given_up || *sets >= usize::from(SIEGE);
        s.besieges() && self.sieges.get(level(s)).is_some_and(spent) && self.outside(s)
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
            // On the climb whoever begins lower has to come over the very level on which so many died. In 146 recorded games 6,775 lives that began below the
            // best level, though a save on that had not come to nothing six times in a row, came to a new best place once in 820 s, and 1,005 that began on
            // it once in 260 s. So neither the deaths there nor those from a save send it back, till that has had its lives.
            let climbs = p.pack.relics().amulet && !p.in_branch(Branch::Planes);
            let fruitless = self.fruitless.get(&moment(p)).copied().unwrap_or(0);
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
            // Of two as far on the sound one comes first. On the climb the highest does, and a blind one there has fewer lives.
            let less = if climbs {
                fruitless / FRUITLESS
            } else {
                2 * (spent / most)
            } as i64;
            let goals = 2 * come - less - dry - i64::from(unsound(p) && !climbs);
            // One that got nowhere on a level of its Quest begins from the one before, whole, and comes back to it sooner.
            let there = if p.in_branch(Branch::Quest) { 25 } else { 3 } * lost;
            let stock = if p.reached.contains(&Goal::Valley) && !p.invoked() && !p.pack.relics().amulet {
                let has = f64::from(p.ready_for(Part::Gehennom).share)
                    + if p.hero.form.is_some() { BODY } else { 0.0 }
                    + WHOLE * f64::from(p.hero.hp) / f64::from(p.hero.hp_max.max(1));
                // A level further on is worth next to nothing beside that.
                (has - LOST * (1.0 + spent as f64).log2()) as i64 + rank[1] / 50
            } else {
                rank[1] + bodies - if climbs { 0 } else { (4 * spent * spent + there) as i64 }
            };
            let stock = stock + rid(p);
            return Worth {
                vain: Reverse(self.hopeless(p) || p.misses_him() || self.beset(p) || self.shut(id, p)),
                worn: Reverse(false),
                keeps: goals.max(0) as usize,
                restocks: Reverse(false),
                fit: p.fit() || climbs && p.fit_hurt(),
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
        let row = self.stuck.get(&(level(&p.state), p.state.reached.len()));
        state.course.balked = row.copied().unwrap_or_default();
        // And what they saw of the levels that it knows, which are the same ones: in 177 recorded games half of the time of the looks for stairs up
        // went by at depths where a line before had found them.
        if state.ruleset.finds_gear {
            let dungeon = Arc::make_mut(&mut state.dungeon);
            self.run.games.values().for_each(|g| dungeon.recall(&g.state.dungeon));
        }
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
    state.found.bridge.begins();
    // Those tell what its old dice came to.
    (state.found.foiled, state.found.untraced, state.found.froze) = (None, None, None);
    state
}

/// What the seat of a game that ended plays on from, with what came to nothing in it.
pub fn restore(run: &Run, ended: GameId) -> Option<Restore<State>> {
    let mut restore = chosen(run, ended)?;
    let line = &run.games.get(&ended)?.state;
    if line.ruleset.finds_gear {
        restore.state.learns_from(line);
    }
    // Any line before it may have gone through the portal of the plane that it comes back to, not only the last. Of 128 such lives that looked on an Earth
    // that one had left 60 did not know where: the line between had begun on another, or on none.
    let here = &restore.state;
    if line.ruleset.finds_gear && here.in_branch(Branch::Planes) {
        let mut lines = run.games.values().rev();
        let told = lines.find_map(|g| g.state.course.bare.tells(&g.state, here));
        if told.is_some() {
            let mut bare = here.course.bare.clone().from(here);
            bare.portal = told;
            restore.state.course.bare = bare;
        }
    }
    Some(restore)
}

fn chosen(run: &Run, ended: GameId) -> Option<Restore<State>> {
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
    let fresh = |p: &Point<State>| !record.barren(&p.state) && !record.blunted(&p.state);
    let leads = |p: &Point<State>| {
        fresh(p) && !record.hopeless(&p.state) && !record.stuck(&p.state) && !record.holds_out(&p.state)
    };
    let (id, p) = record
        .best(line, |id, p| trip::own(trip, id, p) && leads(p))
        .or_else(|| record.best(line, |_, p| leads(p)))
        // Any other is better than one that no life comes to a copy from, or that a blind hero stands at.
        .or_else(|| {
            let emptied = record.ready().any(|(_, p)| !fresh(p));
            emptied.then(|| record.best(line, |_, p| fresh(p))).flatten()
        })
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
        let ahead = |p: &Point<State>| {
            ahead(p) && !record.beset(&p.state) && !(p.state.ruleset.finds_gear && record.begun_there(p) >= OFTEN)
        };
        // What it lacks a goal for it goes to at once. A climb is waited for.
        let due = |p: &Point<State>| p.state.rank()[0] > g.state.rank()[0] || run.now.saturating_sub(p.at) >= PATIENCE;
        let due = record
            .ready()
            .any(|(id, p)| trip::own(trip, id, p) && ahead(p) && due(p));
        let to = record
            .best(&g.state, |id, p| trip::own(trip, id, p) && ahead(p))
            .filter(|(id, p)| due && !record.vain(*id) && p.state.pack.relics().cover(g.state.relics_due()))
            .filter(|(id, p)| !record.shut(*id, &p.state));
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
    // One whose potion for Orcus water spoiled does not go back for it: on the same way it would lose it again. A Barbarian began one level of a maze
    // with walls of water anew five times in four minutes, three times from beside its stairs up.
    let up = if line.found.stale.washed && line.pack.relics().amulet && p.pack.relics().amulet {
        no_wishscum::climbed(p) - no_wishscum::climbed(line)
    } else {
        theirs[1] - mine[1]
    };
    theirs[0] > mine[0]
        || theirs[0] == mine[0] && p.pack.relics().amulet && up >= if p.in_branch(Branch::Planes) { 1 } else { CLIMB }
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
    if state.held_out() {
        return (!record.outside(state)).then(|| "no save from before the Castle is as strong".to_owned());
    }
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
    fn relics_due(&self) -> Relics {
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
