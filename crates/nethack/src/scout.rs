//! A stretch of a leg played whole in copies first, each from other dice. The game then plays what the first to come
//! through played, or, when none did, the best of them up to the best moment it had.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt;
use futures::future::{BoxFuture, Either, select};

use crate::conduct::Conduct;
use crate::copies::{Bests, Harm, harms_between};
use crate::data::{Class, Kind, Slot};
use crate::dice;
use crate::geom::{Branch, Place, Square};
use crate::guard::Refusal;
use crate::legs::climb;
use crate::legs::planes::{EARTH, WATER, readings};
use crate::machine::Step;
use crate::map::Terrain;
use crate::no_wishscum::live;
use crate::no_wishscum::trek::{USED, dry};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Death;
use crate::proto::request::WAIT;
use crate::race::watch::Bare;
use crate::state::State;

/// The most requests a copy plays on a level, and the most time it has from when its set was begun. Each blow stops the digging on
/// the Plane of Earth: at 160 requests hale copies ended there well on their way, and a seat with room for one stood for 357 s.
const MOVES: u16 = 320;
/// Those on the Plane of Earth, where a pick takes six to a square: a line of a seat with room for 33 copies stood there for 125 s,
/// all that made for the portal's far corner ending on the way with two thirds of their HP.
const ROCK: u16 = 640;
const LONGEST: Duration = Duration::from_secs(25);
/// The same on a level of the Dungeons that a hero comes back down through: it goes on from the best moment there is, and does not wait for a
/// whole way. An Archeologist stood on one for 100 s, each set taking 20 to 25. So does one without armor on the planes past Earth: half of those
/// that came over Air did it in 2 s and nine in ten in 8, and a Knight stood there for 75 s, in sets of 12 to 24 s whose copies wandered about.
const PASSED: Duration = Duration::from_secs(5);

fn longest(s: &State) -> Duration {
    let bare = s.swore(Conduct::Nudist) && s.in_branch(Branch::Planes) && s.depth() < EARTH;
    // Of 483 sets that found the way off a plane 15 took longer than so, and those that did not find it took 5,000 seconds past it.
    let planes = s.in_branch(Branch::Planes) && !s.at_special("astral");
    if bare || s.ruleset.finds_gear && (s.in_branch(Branch::Doom) || planes) {
        PASSED
    } else {
        LONGEST
    }
}

/// A stretch that takes longer says in the log how its copies ended.
const SLOW: Duration = Duration::from_secs(2);

/// How much longer its last request may take.
const GRACE: Duration = Duration::from_secs(2);
/// Moves in a row that pass no turn. A fast hero makes some, and more are a way that does not open.
const IDLE: u16 = 10;

/// One copy's way through a stretch, as far as it has come.
pub struct Trail {
    /// The game as the copies were made.
    pub before: Arc<State>,
    /// Which copy it is. A stretch may try another way in every other one.
    pub index: usize,
    /// Letters it writes, or turns it waits, once it has made `at` moves: how it comes to other dice.
    waits: u16,
    at: u16,
    moves: u16,
    /// The level of its last mark, and the moves before it came there.
    level: (Place, u16),
    /// The turn of its last mark, and the moves since that passed none.
    turn: i64,
    pub idle: u16,
    began: Duration,
    /// The moments it may be played up to, by their turns.
    marks: Vec<(i64, Ran)>,
    /// What a copy of this moment, or of one before it, found bare of the level they were made on.
    pub bare: Shared,
    /// Whether the game goes by itself, where no copy may go first: only to the next level.
    first: bool,
    /// Whether nothing but the whole way is played: no moment of it is marked.
    pub whole: bool,
    /// Where it came to a level that is won or lost by those stairs: no moment within [`AWAY`] of them is marked, nor below, and none soon before its death
    /// is played. It has its dice from before that, as there is no turn for them there.
    pub apart: Option<(Place, Square)>,
}

/// How far from its stairs a hero has to be that came up into Orcus' town once he was dead: of 40 visits that got so far without a potion 23 went over it,
/// and of 174 others seven.
pub const AWAY: u8 = 10;

type Shared = Arc<Mutex<Bare>>;

/// A moment a copy may be played up to.
#[derive(Clone, Copy)]
struct Ran {
    /// In steps, more the nearer it is to the end of the stretch and the less it cost.
    worth: i64,
    /// How much of the copy's log leads to it.
    steps: usize,
    through: bool,
    /// Whether the hero ends it with HP to spare.
    fit: bool,
    /// Whether it died soon after. Its worth is then the turns it had left.
    doomed: bool,
    /// Whether the copy died, soon or later.
    died: bool,
    /// Whether it came to where no copy may go first, and the game has to.
    first: bool,
}

impl Ran {
    fn rank(&self) -> (bool, i64) {
        (!self.doomed, self.worth)
    }

    /// Whether to play it with no more tries: only one that came through, and not a wreck. Played a part of the way, a line on
    /// the Astral Plane bled from 188 HP to its death, a turn or two a set, and seats with room for one copy lost 4 lines of 7
    /// from the invocation that they won with more tries.
    fn settles(&self) -> bool {
        self.through && self.worth >= THROUGH - DEAR
    }
}

/// What coming through is worth over a moment at the very end: a life saved on the way, and not one near death besides. Where
/// few come through, the rest of a good moment is worth less than it looks.
const THROUGH: i64 = 300;
const ASCENDED: i64 = 1 << 20;

impl Trail {
    fn new(index: usize, before: Arc<State>, began: Duration, bare: Shared) -> Trail {
        let dice = 13 * usize::from(before.course.dice % 64);
        // Without armor many are dead, or have been swallowed, before they come to dice of their own: a quarter of all copies on Air played what
        // another did, two thirds on Water, and 24 of 32 in the Sanctum.
        let soon = before.swore(Conduct::Nudist) && before.invoked();
        let apart = if soon { 1 } else { 3 };
        Trail {
            level: (before.hero.place, 0),
            before,
            index,
            waits: (index % 8 + usize::from(index >= 8) + 8 * (index / 32) + dice) as u16,
            at: (index % 32 / 8 * apart) as u16,
            moves: 0,
            turn: 0,
            idle: 0,
            began,
            marks: Vec::new(),
            bare,
            first: false,
            whole: false,
            apart: None,
        }
    }

    /// For a copy of another set, which has its dice already.
    pub fn of(g: &Game, index: usize) -> Trail {
        let bare = Shared::new(Mutex::new(g.state.course.bare.clone().from(&g.state)));
        let trail = Trail::new(index, Arc::new(g.state.clone()), g.clock.now(), bare);
        Trail { waits: 0, ..trail }
    }

    /// Between two moves, `left` steps from the end of the stretch: marks the moment, and ends a copy that goes nowhere.
    pub async fn mark(&mut self, g: &mut Game, left: u32) -> Result<(), Halt> {
        if self.first && g.state.hero.place != self.before.hero.place {
            return Err(Halt::Refused(Refusal::Fishes));
        }
        let turn = g.state.hero.turn;
        let near = self
            .apart
            .is_some_and(|(place, at)| g.state.hero.place != place || g.state.hero.at.dist(at) < AWAY);
        // Standing still is no way on.
        if !self.whole
            && !near
            && turn > self.before.hero.turn
            && let Some(worth) = toll(&self.before, &g.state).map(|(cost, paper)| -i64::from(left) - cost - paper)
        {
            let ran = Ran {
                worth,
                steps: g.log().len(),
                through: false,
                fit: false,
                doomed: false,
                died: false,
                first: false,
            };
            self.marks.push((turn, ran));
        }
        if self.moves == self.at && self.waits > 0 && self.apart.is_none() {
            // A line in the dust takes a turn or more, and a hero in the crowd on a plane has none to lose: of 20 turns that one lived on the
            // Astral Plane it wrote for ten.
            // Nor has one without armor in the Sanctum, and in most of her bodies she only waited there, up to eight turns.
            let bare = g.state.swore(Conduct::Nudist);
            let crowd = g.state.in_branch(Branch::Planes) || bare && g.state.invoked();
            let hurries = (g.state.ruleset.finds_gear || bare) && crowd && g.state.view.prompt.is_none();
            let lines = g.state.scrawl(g.state.own_lines(self.waits.into()));
            let named = !hurries && live::parted(g, self.waits.into()).await?;
            if named {
                // It has its dice.
            } else if hurries {
                let nth = 13 * usize::from(g.state.course.nth);
                dice::fidget(g, (usize::from(self.waits) + nth) % FEW).await?;
            } else if lines.is_none() && g.state.fidgets() {
                dice::fidget(g, self.waits.into()).await?;
            } else {
                let lines = lines.map(|keys| Request::keys(format!(r"\e{keys}")));
                g.play(lines.unwrap_or_else(|| Request::after((self.waits - 1) % dice::WAITS as u16, WAIT)))
                    .await?;
            }
        }
        if g.state.hero.place != self.level.0 {
            self.level = (g.state.hero.place, self.moves);
        }
        self.moves += 1;
        self.idle = if turn == self.turn { self.idle + 1 } else { 0 };
        self.turn = turn;
        let most = if g.state.depth() == EARTH { ROCK } else { MOVES };
        if self.idle > IDLE || self.moves - self.level.1 > most || g.past(self.began, longest(&self.before)) {
            return Err(Stop::Stuck("the way through".to_owned()).into());
        }
        Ok(())
    }
}

/// How many ways a copy on a plane may come to other dice, at the cost of two moves.
const FEW: usize = 90;

/// Turns a copy must have lived past a moment for that to be a good one: less, and the hero is about to die there.
const LIVED: i64 = 6;

impl Trail {
    /// The best moment of a copy that did not come through.
    fn best(&self, died: Option<i64>) -> Option<Ran> {
        let left = |turn: i64| died.map_or(i64::MAX, |end| end - turn);
        let good = self.marks.iter().filter(|(turn, _)| left(*turn) >= LIVED);
        // Of two alike, the first.
        let good = good.map(|(_, ran)| *ran).rev().max_by_key(|ran| ran.worth);
        let ran = good.or_else(|| {
            let (turn, ran) = self.marks.first().filter(|_| self.apart.is_none())?;
            let (worth, doomed) = (left(*turn), true);
            Some(Ran { worth, doomed, ..*ran })
        })?;
        let died = died.is_some();
        Some(Ran { died, ..ran })
    }
}

/// What a copy is worth that came through at such a cost, and with so much of its paper gone: that alone never makes it less than one that did not
/// come through, which is worth nothing at the best.
pub fn arrival(cost: i64, paper: i64) -> i64 {
    let rest = THROUGH - cost;
    (rest - paper).max(rest.min(1))
}

/// What its lost scrolls and potions cost it, each counted once: those of charging and of teleportation by their price, however they went, and the
/// others that water, fire or a thief took, but for a few that it may have read.
pub fn paper(before: &State, now: &State) -> i64 {
    /// The most that count by their price of either kind.
    const FEW: i64 = 3;
    const WASHED: i64 = 10;
    const MOST: i64 = 250;
    if !now.ruleset.finds_gear {
        return 0;
    }
    let climbs = before.pack.relics().amulet;
    let bodies = |s: &State| i64::from(s.remakes());
    let fills = i64::from(before.fills().saturating_sub(now.fills()));
    // On the way down fire and curses take its scrolls of charging, and water those of its leaps. On the way up one went on as a copy whose last
    // scroll of charging was gone, which is most of the bodies that the Planes ask for. A cursed one fills nothing, and counted as kept: seven of
    // 23 such scrolls that heroes lost in Gehennom with the Amulet were cursed.
    let (dear, price) = match () {
        () if !climbs => (now.forfeits(before).min(FEW) + now.leaps_lost(before).min(FEW), 60),
        () if bodies(now) <= bodies(before) => (fills, 100),
        () => (0, 100),
    };
    // In some mazes of Gehennom the walls are of water, and it runs into every other hole. A copy that fell into seven of them, one after another,
    // was as good as any other by its HP.
    let washed = if now.depth() > WATER {
        let gone = |k: Kind| before.pack.count(k).saturating_sub(now.pack.count(k));
        let leaps = if climbs { 0 } else { gone(Kind::SCR_TELEPORTATION) };
        let counted = u32::try_from(dear).unwrap_or(0).min(gone(Kind::SCR_CHARGING) + leaps);
        let all = before.pack.sum(dry).saturating_sub(now.pack.sum(dry));
        let wet = now.soaked(before).saturating_sub(counted);
        all.saturating_sub(counted.max(USED)).max(wet)
    } else {
        0
    };
    price * dear + (WASHED * i64::from(washed)).min(MOST)
}

/// What the hero of `now` has paid since `before`, in steps it would walk again to have it back, and what for its [`paper`]. `None` for what no way
/// is worth.
fn toll(before: &State, now: &State) -> Option<(i64, i64)> {
    let robbed = before.pack.relics().amulet && !now.pack.relics().amulet;
    // A ritual that was broken off has spent one of the Bell's three charges, and only a finished one is played.
    let charges = |s: &State| s.pack.charges(Kind::BELL_OF_OPENING);
    let rung = charges(now) < charges(before) && !now.invoked();
    // The run ends a game whose hero is as good as dead.
    if robbed || rung || now.dying().is_some() && before.dying().is_none() {
        return None;
    }
    // Its body may end over the lava that it flies over.
    if now.ruleset.finds_gear && now.hero.form.is_some() && now.underfoot() == Terrain::Lava {
        return None;
    }
    // There it dies sooner or later, and what it has is for the way: it pays 10 HP for a square, of all it has with the bodies it may take.
    // By what is worth HP elsewhere the copy that stood still was the best one, till the hero was dead.
    let grounded = now.blinks_lost(before) / 8;
    if before.ruleset.finds_gear && (before.at_special("astral") || before.at_special("water")) {
        const BODY: i64 = 90;
        let life = |s: &State| {
            let under = if s.hero.form.is_some() { s.hero.own_hp().0 } else { 0 };
            i64::from(s.hero.hp + under) + BODY * i64::from(s.remakes())
        };
        return Some(((life(before) - life(now)).max(0) / 2 + grounded, 0));
    }
    // More than the first copy that comes through may have paid: a way for no charge is looked for a little longer.
    let mut cost = 30 * now.charges_spent(before);
    for harm in harms_between(before, now) {
        cost += match harm {
            Harm::LifeSaved | Harm::Stranded => 200,
            Harm::Deadly(_) => 300,
            Harm::Levels(n) => 15 * i64::from(n),
            Harm::Drained(n) => 15 * i64::from(n),
            // One holds the breath of the Plane of Water off, the others a ring on.
            Harm::Cursed(k) if k.class() == Class::Amulet || k.info().slot == Some(Slot::Gloves) => 30,
            // After the ritual one goes on in bodies that armor has no room on.
            Harm::Lost(k) | Harm::Undressed(k)
                if before.invoked() && before.ruleset.finds_gear && k.class() == Class::Armor =>
            {
                0
            }
            // One came to the ritual first as a cockatrice, out of all its armor, and went for the Amulet at AC 10.
            Harm::Lost(k) | Harm::Undressed(k) if before.ruleset.finds_gear && k.class() == Class::Armor => 60,
            _ if harm.grave(before.pack.relics()) => 20,
            _ => 0,
        };
    }
    // On the way up a body is a charge of the wand, of which there are few, and nothing gives its HP back.
    if before.ruleset.finds_gear && before.pack.relics().amulet {
        cost += match (before.hero.form, now.hero.form) {
            (Some(_), None) => 50 - 25 * share(before, now) / 100,
            _ => 15 * (100 - share(before, now)) / 100,
        };
        let bodies = |s: &State| i64::from(s.remakes());
        cost += 50 * (bodies(before) - bodies(now)).max(0);
        // A nymph by the Castle's stairs took a Valkyrie's ring, and with it every body that she would have asked for on the Planes.
        if before.chooses() && !now.pack.holds(Kind::RIN_POLYMORPH_CONTROL) {
            cost += 250;
        }
        // Out of Juiblex' swamp a Caveman with nothing to cure him came up ill 45 times, and was dead of it on the next level.
        if now.sickens() {
            cost += 250;
        }
        // The last cursed potion of gain level is the way over Orcus' town, and there is hardly another.
        if climb::spilt(before, now) {
            cost += 250;
        }
        // Above that town it has no potion left, and one that comes there with few HP dies of who is about.
        if climb::beneath_orcus(before) && !climb::beneath_orcus(now) {
            cost += 2 * (60 - share(before, now)).max(0);
            // One in a small body is whole and frail all the same, and a new one is worth its charge there.
            if now.hero.hp < climb::FRAIL {
                cost += 60;
            }
        }
        // Who stands beside it on the stairs comes along: a lich of Dlvl 29 killed heroes in the Valley.
        if now.depth() < before.depth() {
            cost += 25 * now.foes_in(1).count() as i64;
        }
        let hops = |s: &State| i64::from(s.pack.charges(Kind::WAN_TELEPORTATION));
        cost += 4 * (hops(before) - hops(now)).max(0) + grounded;
    }
    let short = (50 - share(before, now)).max(0);
    // The Plane of Water turns those it reaches to water, and no win missed them.
    let full = |s: &State| i64::from(s.pack.count(Kind::POT_FULL_HEALING) + s.pack.count(Kind::POT_WATER));
    let drunk = if now.depth() > WATER {
        full(before) - full(now)
    } else {
        0
    };
    Some((cost + short * short / 5 + 10 * drunk.max(0), paper(before, now)))
}

/// Whether water blanked its scrolls on the way up. With nothing to read for the portals it has the least to do and is the first to
/// end its way: two seats played such a copy, and searched the Plane of Earth for 40 s and more. It has not come through, and is
/// played only where nothing better is left. One that read its last on Earth has no more of them blank.
fn blanked(before: &State, now: &State) -> bool {
    let blank = |s: &State| s.pack.sum(|i| i.kind == Kind::SCR_BLANK_PAPER);
    let spent = readings(now) == 0 && readings(before) > 0;
    before.depth() > 0 && now.depth() >= EARTH && spent && blank(now) > blank(before)
}

/// The hero's HP in hundredths of the most it had: Death's touch takes the most HP too.
fn share(before: &State, now: &State) -> i64 {
    if now.hero.spends_body() {
        return 100;
    }
    let most = before.hero.hp_max.max(now.hero.hp_max).max(1);
    i64::from(now.hero.hp) * 100 / i64::from(most)
}

/// The share of HP to end a stretch with, and how long the copies still playing are waited for once one came through with
/// less: a game that parts from its copy then has something left to go on with.
const FLOOR: i64 = 50;
const PATIENCE: Duration = Duration::from_secs(1);

/// What a copy that came through may have paid for the rest to be stopped at once, and how many that paid more are enough to
/// choose from.
const CHEAP: i64 = 25;
const ENOUGH: usize = 6;
/// What a copy that came through may have paid at most for no more to be tried: a fifth of its HP left, or a life. In one win's
/// line 31 of 32 copies died in Water, and the one that came through with 58 of 269 HP died on the Astral Plane.
const DEAR: i64 = 150;
/// Copies tried of one moment, in sets of as many as there is room for. No set is begun [`LONGEST`] after the first: a seat with
/// room for one copy stood still for 100 s before the Sanctum, 25 s a set.
pub const TRIES: usize = 64;

/// How long a game stands still for want of room for its copies, and how often it asks. In one race the forks of a seat
/// had none and played on without: 16 of the 19 games that lost the Amulet to the Wizard had made no copy.
const ROOM: Duration = Duration::from_secs(30);
/// The fewest copies worth a set, and how long they are waited for where there is room for some. Played from the 18 wins, sets
/// of 16 ascended in 35 of 36 as sets of 32 did in all, and sets of 8 in 32.
const FEWEST: usize = 16;
const SHORT: Duration = Duration::from_secs(2);
const SOON: Duration = Duration::from_millis(250);

/// Plays `leg` in `n` copies for `why`, and in the game what the best of them played. Answers whether that came through.
/// Where the best does not settle it, more are tried from other dice, two sets or [`TRIES`] in all, while there is time. Where all
/// still die the game plays the first turns of one that lived longest: a set made again of the same moment would only die again.
/// A game that parted from its copy is a stop, and the leg goes on from where that left it, with copies of its own.
pub async fn scout<F>(g: &mut Game, n: usize, why: &'static str, leg: F) -> Result<bool, Halt>
where
    F: for<'g> Fn(&'g mut Game, &'g mut Trail) -> BoxFuture<'g, Result<(), Halt>> + Send + Sync + 'static,
{
    play_best(g, n, why, leg, true).await
}

/// The same for a leg that the hero can do without: where the best copy died it plays nothing, and says that there is no way.
pub async fn scout_alive<F>(g: &mut Game, n: usize, why: &'static str, leg: F) -> Result<bool, Halt>
where
    F: for<'g> Fn(&'g mut Game, &'g mut Trail) -> BoxFuture<'g, Result<(), Halt>> + Send + Sync + 'static,
{
    play_best(g, n, why, leg, false).await
}

/// Whether it plays the best copy though that died is `dead`.
async fn play_best<F>(g: &mut Game, n: usize, why: &'static str, leg: F, dead: bool) -> Result<bool, Halt>
where
    F: for<'g> Fn(&'g mut Game, &'g mut Trail) -> BoxFuture<'g, Result<(), Halt>> + Send + Sync + 'static,
{
    let leg = Arc::new(leg);
    let (mut began, mut best, mut tried) = (g.clock.now(), None, 0);
    let mut first = None;
    let mut ends = Ends {
        start: began,
        ..Ends::default()
    };
    let bare = Shared::new(Mutex::new(g.state.course.bare.clone().from(&g.state)));
    let most = TRIES.max(2 * n);
    while tried < most && first.is_none_or(|first| !g.past(first, longest(&g.state))) {
        let room = g.machine().room(why);
        let short = room < n.min(FEWEST);
        let wait = match (room, g.state.course.short) {
            (0, _) => ROOM,
            // It was waited for before, and more never came.
            (_, true) => Duration::ZERO,
            _ => SHORT,
        };
        if short && !wait.is_zero() && !g.past(began, wait) {
            g.clock.sleep(SOON).await;
            continue;
        }
        g.state.course.short = short;
        if room == 0 {
            break;
        }
        let n = n.min(room);
        first.get_or_insert(g.clock.now());
        let landed = best_of(g, tried..tried + n, why, leg.clone(), &bare, &mut best, &mut ends).await;
        (g.state.course.bare).clone_from(&bare.lock().unwrap_or_else(PoisonError::into_inner));
        if awaits(g, why, &best, &ends).is_some_and(|left| left.is_zero()) {
            tried += n;
            break;
        }
        if landed {
            (began, tried) = (g.clock.now(), tried + n);
            if matches!(&best, Some(Ok((ran, _))) if ran.settles()) {
                break;
            }
        } else if g.past(began, ROOM) {
            break;
        } else {
            g.clock.sleep(SOON).await;
        }
    }
    ends.says(g, why, tried, &best);
    let (turn, from) = (g.state.hero.turn, g.state.hero.place);
    let (vain, mut first) = (g.state.course.vain, false);
    // Sets of few copies say little of the way.
    let failed = vain.saturating_add(u8::from(!g.state.course.short));
    match best {
        Some(Ok((ran, _))) if ran.died && !ran.through && !dead => {
            g.state.course.vain = failed;
            return Err(Stop::NoWay(why.to_owned()).into());
        }
        Some(Ok((ran, mut log))) => {
            log.truncate(ran.steps);
            let same = g.replay(log).await?;
            let on = ran.through || g.state.hero.place != from || !ran.died && g.state.hero.turn > turn;
            g.state.course.vain = if on { 0 } else { failed };
            // By the step that no copy may take.
            if same && !g.state.ruleset.wish_fishing && g.state.hero.place != from {
                return Ok(true);
            }
            first = same && ran.first;
            if !first {
                return Ok(same && ran.through);
            }
        }
        Some(Err(halt)) => {
            g.state.course.vain = failed;
            return Err(halt);
        }
        None => {}
    }
    // With no room for a copy still it is played as it comes.
    let mut trail = Trail::new(0, Arc::new(g.state.clone()), g.clock.now(), bare);
    trail.first = first;
    match leg(g, &mut trail).await {
        Err(Halt::Refused(Refusal::Fishes)) => Ok(false),
        done => done.map(|()| true),
    }
}

/// How the copies of a stretch ended, for the log.
#[derive(Default)]
struct Ends {
    start: Duration,
    /// By their last words, and how many ended so.
    fates: BTreeMap<String, u32>,
    /// What they asked of the game, all together.
    asked: usize,
    /// The turns that the one that lived longest played.
    turns: i64,
    /// How many came back, and each that was the best when it did.
    came: usize,
    bests: Bests,
    /// When the best of them last changed, and when the last one landed.
    bettered: Duration,
    landed: Duration,
}

impl Ends {
    /// Logs a stretch that took long.
    fn says(&self, g: &Game, why: &str, tried: usize, best: &Best) {
        let start = self.start;
        let took = g.clock.now().saturating_sub(start);
        self.bests.says(why, None, self.came, tried, took);
        if took <= SLOW {
            return;
        }
        let (asked, turns, fates) = (self.asked, self.turns, &self.fates);
        let ran = best.as_ref().and_then(|b| b.as_ref().ok()).map(|(ran, _)| ran);
        let (through, worth, steps) = ran.map_or((false, 0, 0), |r| (r.through, r.worth, r.steps));
        let [bettered, landed] = [self.bettered, self.landed].map(|at| at.saturating_sub(start));
        let s = &g.state;
        tracing::info!(why, tried, ?took, ?bettered, ?landed, asked, turns, ?fates, through, worth, steps, form = ?s.hero.form, foes = %s.about(), text = %s.progress().summary, "a slow stretch");
    }
}

/// The copy to play with what it played, or why there is none.
type Best = Option<Result<(Ran, Vec<Step>), Halt>>;

/// How much longer better copies are waited for on the way to the temple of the Sanctum and across a level, where the hero goes a stretch as the best of
/// them: a slow set got no better for half of its time. Of 279 that took two seconds or more, 1,100 in all, six had one that came through, all of them
/// across a level and within 3.3 seconds. So this spares 188 of those seconds, and at the most 18 sets found a better one later. For stairs up it is no
/// rule: of 50 sets with one that came through 16 had it later than three seconds, some with none but the dead before it.
fn awaits(g: &Game, why: &str, best: &Best, ends: &Ends) -> Option<Duration> {
    const DIES: Duration = Duration::from_secs(2);
    let lives = Duration::from_secs(match why {
        "sanctum" => 3,
        "a crossing" => 4,
        _ => return None,
    });
    let (ran, _) = best.as_ref()?.as_ref().ok()?;
    let due = g.state.ruleset.finds_gear && !ran.through;
    let most = if ran.died { DIES } else { lives };
    due.then(|| (ends.bettered + most).saturating_sub(g.clock.now()))
}

/// Plays `leg` in the copies of these numbers, and puts the best of them in `best` if it is better than what is there.
/// Says whether any landed.
async fn best_of<F>(
    g: &Game,
    which: Range<usize>,
    why: &'static str,
    leg: Arc<F>,
    bare: &Shared,
    best: &mut Best,
    ends: &mut Ends,
) -> bool
where
    F: for<'g> Fn(&'g mut Game, &'g mut Trail) -> BoxFuture<'g, Result<(), Halt>> + Send + Sync + 'static,
{
    let (first, n) = (which.start, which.len());
    let (before, began) = (Arc::new(g.state.clone()), g.clock.now());
    let bare = bare.clone();
    let set = g.copies(n, why, move |i, c| {
        let (leg, before, bare) = (leg.clone(), before.clone(), bare.clone());
        Box::pin(async move {
            c.copy = true;
            // What came to nothing in the game says nothing of the copy.
            c.state.course.idle = 0;
            let mut trail = Trail::new(first + i, before, began, bare);
            let end = leg(c, &mut trail).await;
            let left = share(&trail.before, &c.state);
            let through = |worth| Ran {
                worth,
                // The step off the level is the game's own to play.
                steps: c.log().len() + usize::from(c.brink.is_some()),
                through: true,
                fit: left >= FLOOR,
                doomed: false,
                died: false,
                first: matches!(end, Err(Halt::Refused(Refusal::Fishes))),
            };
            let ran = match &end {
                Ok(()) | Err(Halt::Refused(Refusal::Fishes)) => {
                    toll(&trail.before, &c.state).map(|(cost, paper)| match blanked(&trail.before, &c.state) {
                        true => Ran {
                            through: false,
                            ..through(0)
                        },
                        false => through(arrival(cost, paper)),
                    })
                }
                Err(Halt::Over(Death::Ascended)) => Some(through(ASCENDED + left)),
                Err(Halt::Over(_)) => trail.best(Some(c.state.hero.turn)),
                Err(_) => trail.best(None),
            };
            // What it stops at says nothing of why.
            let stands = trail.idle > IDLE;
            let late = c.past(trail.began, longest(&trail.before));
            let fate = match &end {
                Ok(()) => "came through".to_owned(),
                Err(Halt::Stopped(_)) if stands => "stood still".to_owned(),
                Err(Halt::Stopped(_)) if late => "out of time".to_owned(),
                Err(halt) => format!("{halt:?}").chars().take(60).collect(),
            };
            let fate = (fate, c.log().len(), c.state.hero.turn - trail.before.hero.turn);
            let brink = c.brink.take();
            let ran = ran.map(|ran| (ran, brink)).ok_or(match end {
                Err(halt @ Halt::Stopped(_)) => halt,
                _ => Stop::Stuck(why.to_owned()).into(),
            });
            Ok((ran, fate))
        })
    });
    // One that never answers held a small set for 45 s.
    let mut set = set.within(longest(&g.state) + GRACE);
    let (mut landed, mut through, mut came) = (false, 0, false);
    let mut patience = None;
    loop {
        if !came {
            patience = awaits(g, why, best, ends).map(|left| g.clock.sleep(left));
        }
        let next = match &mut patience {
            None => set.next().await,
            Some(end) => match select(set.next(), end).await {
                Either::Left((t, _)) => t,
                Either::Right(_) => None,
            },
        };
        let Some(t) = next else { break };
        landed = true;
        // One that never answers held a game on the climb for 45 s, none of the others being worth it.
        if 8 * set.len() <= n {
            set.hurry();
        }
        ends.landed = g.clock.now();
        ends.came += 1;
        let out = t.out.and_then(|(ran, (fate, asked, turns))| {
            *ends.fates.entry(fate).or_default() += 1;
            ends.asked += asked;
            ends.turns = ends.turns.max(turns);
            ran
        });
        let (ran, brink) = match out {
            Ok((ran, brink)) => (ran, brink),
            Err(halt) => {
                best.get_or_insert(Err(halt));
                continue;
            }
        };
        if !matches!(best, Some(Ok((b, _))) if b.rank() >= ran.rank()) {
            let how = match (ran.through, ran.died) {
                (true, _) => "through",
                (_, true) => "died",
                _ => "lives",
            };
            let at = ends.landed.saturating_sub(ends.start);
            ends.bests.notes(at, ran.worth, how, &t.state);
            let mut log = t.log;
            log.extend(brink);
            *best = Some(Ok((ran, log)));
            ends.bettered = ends.landed;
        }
        // Enough is the first that came through at little cost, or a few that did at more.
        through += usize::from(ran.through);
        if ran.through && (ran.fit || !g.state.ruleset.finds_gear) {
            set.hurry();
        }
        let cheap = ran.through && ran.worth >= THROUGH - CHEAP;
        if cheap && ran.fit || ran.worth >= ASCENDED || through >= ENOUGH {
            break;
        }
        if cheap && !came {
            came = true;
            patience = Some(g.clock.sleep(PATIENCE));
        }
    }
    landed
}
