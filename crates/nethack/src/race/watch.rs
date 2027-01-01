//! What each turn means for the run: the moments worth keeping, and the ends that are no death.

use std::collections::BTreeSet;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::conduct::Conduct;
use crate::copies::Fared;
use crate::data::{Class, Kind, Species};
use crate::geom::{Branch, Place, Square};
use crate::guard::prayer_heard;
use crate::kit::{Goal, Phase};
use crate::legs::book::DRUMMER;
use crate::legs::climb;
use crate::legs::planes::flown;
use crate::legs::sanctum;
use crate::legs::stock::Buy;
use crate::map::route::Reach;
use crate::map::{Level, TrapKind};
use crate::push::gloves;
use crate::rules::Offer;
use crate::state::{Bless, Deed, Form, Item, Prop, State};
use crate::stuck::Trouble;
use crate::text::{Conditions, Hunger, Load};

/// A game stands still while it is copied for a point, so a level left at once gives none, and one stayed on gives one
/// this often.
const HURRIED: Duration = Duration::from_secs(5);
const EVERY: Duration = Duration::from_secs(20);
/// Moves in a row that pass no turn and change nothing in view beside a foe, with HP low. Both, since a fast hero strikes more
/// than once a turn, and the blows of a fight it was winning once read as moves that came to nothing.
const CORNERED: u8 = 3;
/// How long a game may stand no further on, and how long while it stocks up. The longest a winning line stood on one
/// plane was 241 s. By the points of five races a line stocking up went 138 s without a gain at most, on the slowest of
/// them, and 29 s in the newest.
const STALL: Duration = Duration::from_secs(300);
const DRY: Duration = Duration::from_secs(180);
/// The same for one without armor once she has her supplies, with [`THREADS`] copies at once. Of 3,478 times that such a hero did gain something
/// after a wait, 995 in 1,000 were sooner. An Archeologist sat in a moat for a minute, a Valkyrie looked for stairs as long, and each new fault
/// of that kind took a minute or more of a game.
const BARE_STALL: Duration = Duration::from_secs(20);
/// The same on a level of the Quest, for a hero that finds its gear. Those that came back with the Bell were through in 18 to 90 s in most
/// games. The others wore themselves out there, among more and more of what comes for them.
const QUEST: Duration = Duration::from_secs(75);
/// The same with the Amulet in the Dungeons. Of 5,866 waits there for a higher level 13 lasted for more than 4,500 copies, and one of those still came
/// higher, before it had made 9,000.
const ABOVE: Duration = Duration::from_secs(120);
/// The same on the Astral Plane. Of 326 plays of these rules from the arrival there three ran for longer, and none of them won: one
/// stood in a crowd for 240 sets of copies. A set has to be made that often first: on 8 cores the games of a race waited 30 s and more
/// for their first, and the seats of those given up made more.
const ASTRAL: Duration = Duration::from_secs(30);
/// The same for one without armor, who gains a turn a second once a crowd is about her. Of 32 plays that came there 3 of the 14 that won
/// stood there for longer than 4 s, and 17 of the 18 that did not.
const BARE: Duration = Duration::from_secs(5);
const SETS: u8 = 3;
/// How long a hero that fishes for wishes may take for its gear before it begins anew, and as much more each time. Without armor 44 games of 48
/// had it in 9 s, and the others in 46 to 152: a crowd on a deep level drank up all she wished for, or she lacked what no wish gives. A Healer
/// of any% found no fountain for 290 s, and won 13 s after her first wish.
/// That was with [`THREADS`] copies at once. With fewer it takes as much longer.
const GEAR: Duration = Duration::from_secs(25);
pub const THREADS: u32 = 4;
/// The same while one hero stocks up for every seat, which all wait for it. In 9 races none went 4 s without a gain.
const ALONE: Duration = Duration::from_secs(30);

/// A game in which no turn passes for so long and so many moves is caught in something no rule sees to: a blind
/// hero read one scroll 1,500 times.
const STILL: Duration = Duration::from_secs(60);
/// Sets of few copies that may find no way over the Astral Plane before the line is given up. In trials, with 1 to 8 copies a
/// set, 23 of 36 lines still won after one such set, 7 of 20 after two and 3 of 16 after three, minutes later, while lines from
/// the Amulet won 88 of 89 in half a minute. With sets of 32 each of 487 won, however many it took.
const TRIED: u8 = 2;
const MOVES: u8 = 8;

/// Looks for the way over a plane that leave a hero where it stood, till its line gives up.
const SHUT: u16 = 8;
/// The same on the Plane of Air: in 117 recorded games one life of 247 came past it after three such looks in a row, and none of 162 after four, for 450 s of 2,800 there.
const PENNED: u16 = 4;

/// Flights up the stairs with nobody killed after which a hero does better on other dice.
const DRIVEN_OFF: u8 = 8;

/// The copies that a hero who finds its gear made in a second on the machine that its patience was measured on: 77 in the first minute that it got no
/// further, and 75 in the first two. In the Quest each of them plays for longer.
const PACE: u64 = 75;
const QUEST_PACE: u64 = 42;
/// How many times as long as there it may take at the most, for one that plays on without copies.
const SLOWEST: u32 = 4;

/// What the run's rules note of a game. Times are since the run began.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Course {
    /// How often it slips before it plays. A restored or forked game has the dice of the moment it was copied, and would
    /// play it out the same: 13 of 17 games restored from one point lost the Amulet on the same turn.
    pub vary: u16,
    /// How many dice more its copies pass first, in a game restored among foes that would be on it by the time it had slipped itself.
    #[serde(default)]
    pub dice: u16,
    /// Which of the games restored from one moment it is, for copies that come to other dice at the cost of a move or none: a body that names
    /// nothing took the same wings from its first set each time, and died with them on the same turn.
    #[serde(default)]
    pub nth: u16,
    #[serde(default)]
    begun: Duration,
    /// The copies that the run's games made up to here, one after another, and up to where this one began and where it stood the furthest.
    #[serde(default)]
    pub tries: u64,
    #[serde(default)]
    pub begun_tries: u64,
    #[serde(default)]
    gained_tries: u64,
    /// How many looks for the way over a plane have left it where it stood, one after another.
    #[serde(default)]
    pub shut: u16,
    /// Whether it goes on from beside Earth's portal with the Wizard alive.
    #[serde(default)]
    pub slips: bool,
    /// The furthest it stood, and when it got there, by the clock and by the game's turns.
    best: Vec<i64>,
    gained: Duration,
    pub gained_turn: i64,
    /// When it last offered a moment.
    offered: Duration,
    /// The wishes it was granted when it did.
    #[serde(default)]
    wishes: u32,
    /// The depth of that moment, with the Amulet.
    #[serde(default)]
    kept: Option<i16>,
    /// The level of that moment, or the one that it was restored to.
    #[serde(default)]
    kept_on: Option<Place>,
    /// When a turn last passed, and the moves since that changed nothing.
    passed: Duration,
    pub idle: u8,
    /// Whether its seat had room for few copies when it last made a set, for all that it waited.
    pub short: bool,
    /// How many sets it made so on the Astral Plane that found no way over.
    pub failed: u8,
    /// How many times it tried the way over that plane in copies, whatever their number.
    #[serde(default)]
    pub tried: u8,
    /// The calls in which every copy of a fight died, since it last had half its HP.
    #[serde(default)]
    pub beaten: u8,
    /// How many sets of copies in a row, of any kind, brought none back alive since it came to its level. One that took long counts for two.
    #[serde(default)]
    pub doomed: u8,
    /// How many stretches in a row none of its copies came through, and it played up to a moment of one that died, or not a turn.
    #[serde(default)]
    pub vain: u8,
    /// The level that it was restored to, and how many lives in a row began there and came to nothing.
    #[serde(default)]
    pub fruitless: Option<(Place, usize)>,
    #[serde(default)]
    pub bare: Bare,
    /// The most HP it could hold: Death's touch takes it for good, and a hero is hurt by what it had. And its highest XL.
    strongest: i32,
    highest: u8,
    /// The most that the armor it wore was good for.
    #[serde(default)]
    clad: i64,
    /// Whether it had the ring that says what a zap of polymorph makes of it.
    #[serde(default)]
    ringed: bool,
    /// Whether its wand of polymorph had a charge when it last held it.
    #[serde(default)]
    pub shifted: bool,
    /// Whether its wand of wishing had a wish left when it last held it.
    #[serde(default)]
    pub wishing: bool,
    pub trouble: Option<Trouble>,
    /// Whether other seats keep its hero too.
    #[serde(default)]
    pub shared: bool,
    /// Whether it had its sword as the call began.
    #[serde(default)]
    pub armed: bool,
    /// Whether the call left it without the potions of its climb.
    #[serde(default)]
    pub spilt: bool,
}

/// The squares of one level where a copy found no portal, or on the Astral Plane the altars it found to be another god's. Every copy that
/// comes up to a plane makes it anew, so what it finds there says nothing of the plane another copy or the game stands on, nor of the
/// next: a hero stood on the Astral Plane with no way to her altar, which had the square of a mark on Fire.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bare {
    level: String,
    squares: BTreeSet<Square>,
    /// How many came to a square with the Amulet and were not taken through.
    #[serde(default)]
    stood: Vec<(Square, u32)>,
    /// Where one saw the plane's portal.
    #[serde(default)]
    pub portal: Option<Square>,
    /// What the Amulet told of how far off that is.
    #[serde(default)]
    warm: Vec<Felt>,
    /// The turns that copies stood about a square with the Amulet on, and it told nothing.
    #[serde(default)]
    quiet: Vec<(Square, u32)>,
    /// The places on the Plane of Water that copies have been to for its portal, one after another. It drifts, and may come by one of them again.
    #[serde(default)]
    pub looks: usize,
    /// The same of the levels before it, the last at the end: a hero that dies on the next plane goes on from a save on this one.
    #[serde(default)]
    past: Vec<Bare>,
}

/// That the Amulet was warm somewhere between two squares, with the portal farther off than the one distance and no farther than the other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Felt {
    from: Square,
    to: Square,
    near: i32,
    far: i32,
}

impl Felt {
    /// Whether the portal may be there. The game measures as the crow flies (`hack.h` `distu`).
    fn may(&self, at: Square) -> bool {
        // The least and the most that a stretch of squares is off from one, along a row or a column. It may have been a square to the side: for other
        // dice a copy steps off, writes and steps back, all in one request.
        let off = |at: u8, a: u8, b: u8| {
            let (low, high) = (a.min(b).saturating_sub(1), a.max(b) + 1);
            let most = at.abs_diff(low).max(at.abs_diff(high));
            let least = at.abs_diff(at.clamp(low, high));
            (i32::from(least), i32::from(most))
        };
        let (x, y) = (off(at.x, self.from.x, self.to.x), off(at.y, self.from.y, self.to.y));
        x.0.pow(2) + y.0.pow(2) <= self.far.pow(2) && (self.near == 0 || x.1.pow(2) + y.1.pow(2) > self.near.pow(2))
    }
}

impl Bare {
    /// How far the Amulet's warmth goes.
    const REACH: i32 = 12;

    /// Notes that the Amulet was warm on the way between two squares of this level.
    pub fn warms(&mut self, from: Square, to: Square, (near, far): (i32, i32)) {
        let felt = Felt { from, to, near, far };
        if !self.warm.contains(&felt) {
            self.warm.push(felt);
        }
    }

    /// Takes in what another felt on the same level. Says whether that was new.
    pub fn learns(&mut self, other: &Bare) -> bool {
        let had = self.warm.len();
        if other.level == self.level {
            let new = other.warm.iter().filter(|f| !self.warm.contains(f));
            let new: Vec<Felt> = new.copied().collect();
            self.warm.extend(new);
        }
        self.warm.len() > had
    }

    /// Notes that so many turns about a square told nothing.
    pub fn quiets(&mut self, at: Square, turns: u32) {
        match self.quiet.iter_mut().find(|(s, _)| *s == at) {
            Some((_, had)) => *had += turns,
            None => self.quiet.push((at, turns)),
        }
    }

    /// Whether the Amulet was warm for it.
    pub fn warm(&self) -> bool {
        !self.warm.is_empty()
    }

    /// How much of what the Amulet told says that the portal is not there. Of 43 times one was wrong, by thirty squares, and it left none for the others.
    pub fn against(&self, at: Square) -> usize {
        self.warm.iter().filter(|f| !f.may(at)).count()
    }

    /// The turns within its reach of a square that told nothing. It tells once in 15 (`wizard.c` `amulet`).
    pub fn silent(&self, at: Square) -> u32 {
        let off = |s: &Square| i32::from(at.x.abs_diff(s.x)).pow(2) + i32::from(at.y.abs_diff(s.y)).pow(2);
        let near = self.quiet.iter().filter(|(s, _)| off(s) <= Bare::REACH.pow(2));
        near.map(|(_, turns)| turns).sum()
    }

    /// That of the level the hero is on: begun anew on another one, and taken up again where it comes back to one.
    pub fn from(mut self, s: &State) -> Bare {
        /// As many as there are planes.
        const PAST: usize = 5;
        if !self.here(s) {
            self.finds(s);
            let mut past = std::mem::take(&mut self.past);
            let back = past.iter().position(|b| b.here(s)).map(|i| past.remove(i));
            if self.warm() || self.portal.is_some() || !self.squares.is_empty() || self.looks > 0 {
                past.push(self);
            }
            past.drain(..past.len().saturating_sub(PAST));
            let begun = || Bare {
                level: s.level().map_or(String::new(), |l| l.id.clone()),
                ..Bare::default()
            };
            self = back.unwrap_or_else(begun);
            self.past = past;
        }
        self
    }

    /// Takes in where a hero that has been on its level knows the portal. That of Water drifts with its bubble.
    pub fn finds(&mut self, s: &State) {
        let level = s.dungeon.levels().find(|l| l.id == self.level && l.special != "water");
        let seen = level.and_then(|l| l.trap_of(TrapKind::MagicPortal));
        self.portal = self.portal.or(seen.map(|t| t.at));
    }

    /// Whether it says anything of the level the hero is on, or did before the hero left that.
    pub fn knows(&self, s: &State) -> bool {
        self.here(s) || self.past.iter().any(|b| b.here(s))
    }

    /// Whether it says anything of the level the hero is on.
    pub fn here(&self, s: &State) -> bool {
        s.level().is_some_and(|l| l.id == self.level)
    }

    /// Who has to come to a square and stay there before it holds no portal for sure. On Earth one copy of some hundreds stood on the portal with the
    /// Amulet and was not taken through, and for its word alone nobody else went there.
    const SURE: u32 = 3;

    /// Notes that one came to a square with the Amulet, and no portal took it through.
    pub fn stands(&mut self, at: Square) {
        match self.stood.iter_mut().find(|(s, _)| *s == at) {
            Some((_, n)) => *n += 1,
            None => self.stood.push((at, 1)),
        }
        let sure = self.stayed(at);
        self.portal = self.portal.filter(|p| *p != at || !sure);
    }

    fn stayed(&self, at: Square) -> bool {
        self.stood.iter().any(|(s, n)| *s == at && *n >= Bare::SURE)
    }

    /// Whether a square was looked at. In the rock of Earth, once the Amulet was warm, only those who came to it know that it holds no portal: of 1,680
    /// squares a Valkyrie's Amulet left two, both had been ticked off, and she looked for six minutes where it could not be.
    pub fn looked(&self, at: Square, rock: bool) -> bool {
        if rock && self.warm() {
            self.stayed(at)
        } else {
            self.squares.contains(&at)
        }
    }

    /// Begins anew with all squares.
    pub fn again(&mut self) {
        self.squares.clear();
        self.stood.clear();
    }

    /// Those of the level the hero is on, if it is this one.
    pub fn of(&mut self, s: &State) -> Option<&mut BTreeSet<Square>> {
        self.here(s).then_some(&mut self.squares)
    }
}

impl Course {
    /// Counts a set of copies for [`Course::doomed`].
    pub fn fares(&mut self, set: Fared) {
        const LONG: Duration = Duration::from_secs(5);
        let counts = if set.took > LONG { 2 } else { 1 };
        self.doomed = if set.lived {
            0
        } else {
            self.doomed.saturating_add(counts)
        };
    }

    /// Counts on from `tries` copies.
    pub fn goes_on(&mut self, tries: u64) {
        (self.tries, self.begun_tries, self.gained_tries) = (tries, tries, tries);
    }

    /// Of a game that begins at `state`.
    pub fn begun(state: &State, now: Duration, vary: u16) -> Course {
        Course {
            vary,
            dice: 0,
            nth: 0,
            begun: now,
            tries: state.course.tries,
            begun_tries: state.course.tries,
            gained_tries: state.course.tries,
            shut: 0,
            slips: false,
            best: state.rank(),
            gained: now,
            gained_turn: state.hero.turn,
            offered: now,
            wishes: state.hero.wishes,
            kept: state.pack.relics().amulet.then(|| state.depth()),
            kept_on: Some(state.hero.place),
            passed: now,
            idle: 0,
            short: false,
            failed: 0,
            tried: 0,
            beaten: 0,
            doomed: 0,
            vain: 0,
            fruitless: state.course.fruitless,
            bare: state.course.bare.clone(),
            strongest: match state.hero.form {
                None => state.course.strongest.max(state.hero.hp_max),
                Some(_) => state.course.strongest,
            },
            clad: state.clad_new(),
            ringed: state.chooses(),
            shifted: state.shifter().is_some(),
            wishing: state.grants(),
            highest: state.course.highest.max(state.hero.xl),
            trouble: None,
            shared: false,
            armed: false,
            spilt: false,
        }
    }
}

impl Course {
    /// How many looks in a row for the way over a plane have left it where it `stood`, after one more in which its body went from `was` to `now`. Where it flies, on
    /// Air and Fire, one that stands in another body than an air elemental's, or in which somebody `fell`, is none in vain, and with a new body they begin anew: of 82 lives
    /// that ended shut in there 65 were a dragon's, which breathes from where it stands, and half of them had just killed.
    pub fn shut_after(&self, flies: bool, stood: bool, (was, now): (Option<Form>, Option<Form>), fell: bool) -> u16 {
        let other = now.is_some_and(|f| f != Form::Air);
        let fights = flies && (fell || other || was != now);
        if stood && !fights { self.shut + 1 } else { 0 }
    }
}

/// How a life ends for which nothing is left of the Castle's wand.
pub const WANDLESS: &str = "the Castle's wand is gone from its chest";
/// How one ends that turns to stone.
pub const STONED: &str = "turning to stone with no cure at hand";

impl State {
    /// Whether it is stunned on a plane before the Astral one.
    pub fn reels_aloft(&self) -> bool {
        self.reels() && self.in_branch(Branch::Planes) && !self.at_special("astral")
    }

    /// Whether three lives in a row began on its level and got no further.
    pub fn balked(&self) -> bool {
        const LIVES: usize = 3;
        (self.course.fruitless).is_some_and(|(place, lives)| place == self.hero.place && lives >= LIVES)
    }
}

/// Takes in a turn that came out as `after`: the moment to keep, if it is one.
pub fn note(before: &State, after: &mut State, now: Duration) -> Option<Offer> {
    after.keeps_wand(before);
    let rank = after.rank();
    if rank > after.course.best {
        after.course.best = rank;
        (after.course.gained, after.course.gained_turn) = (now, after.hero.turn);
        after.course.gained_tries = after.course.tries;
    }
    // Another body's HP are not its own.
    if after.hero.form.is_none() {
        after.course.strongest = after.course.strongest.max(after.hero.hp_max);
    }
    after.course.clad = after.course.clad.max(after.clad_new());
    after.course.ringed |= after.chooses();
    if after.pack.holds(Kind::WAN_POLYMORPH) {
        after.course.shifted = after.shifter().is_some();
    }
    if after.granter().is_some() {
        after.course.wishing = after.grants();
    }
    after.course.highest = after.course.highest.max(after.hero.xl);
    let passed = after.hero.turn != before.hero.turn;
    if passed {
        after.course.passed = now;
        // A restored game knows no turn before its first look.
        if before.hero.turn > 0 {
            after.course.dice = 0;
        }
    }
    if passed || !after.view.same(&before.view) {
        after.course.idle = 0;
    } else {
        after.course.idle = after.course.idle.saturating_add(1);
    }

    // A cursed bag loses whole stacks as it is opened. A Knight who lost 57 potions so had 45 wishes to make again, and none of the
    // saves he went back to had them, though one from three seconds before did.
    after.course.spilt = !before.restocks() && after.restocks();
    let goal = after.reached.difference(&before.reached).max().copied();
    let relic = matches!(
        goal,
        Some(Goal::Wand | Goal::Bell | Goal::Candelabrum | Goal::Book | Goal::Invocation | Goal::Amulet)
    );
    // A wish is had once. A Ranger and a Caveman among the Castle's soldiers wished 58 times and died, each time from before the wish.
    let granted = after.ruleset.finds_gear && after.hero.wishes > after.course.wishes;
    // Each stack of the ritual's candles is as much to come back to as a wish.
    let candles = |s: &State| s.pack.sum(Item::candle);
    let granted =
        granted || after.ruleset.finds_gear && after.in_branch(Branch::Vlad) && candles(after) > candles(before);
    let arrived = after.hero.place != before.hero.place;
    let since = now.saturating_sub(after.course.offered);
    // Where the other seats would begin if its hero is given up is no place it stood still at.
    let stood = after.course.shared && after.course.gained <= after.course.offered;
    // A hero that finds its gear walks a thousand turns in a second.
    let (hurried, every) = if after.ruleset.finds_gear && after.pack.relics().amulet {
        (Duration::from_millis(500), EVERY)
    } else if after.ruleset.finds_gear {
        (HURRIED / 5, EVERY / 5)
    } else {
        (HURRIED, EVERY)
    };
    // One that stands on the Astral Plane may be stuck in the crowd there, and its seat would come back into that.
    let again = since >= every && (!after.at_special("astral") || after.course.offered.is_zero());
    // It is over each plane in a second or so.
    // Nor are wings won again so soon, where only a wand's last charge gave them.
    let winged = after.hero.floats() && !before.hero.floats();
    // Halfway over Water with its HP it has done the most of what is hard there.
    let over = since >= Duration::from_secs(1)
        && after.at_special("water")
        && after.hero.hp * 5 >= after.hero.hp_max * 4
        && after.foes_in(2).count() == 0;
    let plane = (arrived || winged || over) && after.ruleset.finds_gear && after.in_branch(Branch::Planes);
    // From the stairs above it the Sanctum is made anew, and who has come far into it is surrounded there: a Monk went on from beside the same
    // eight monsters fifteen times.
    let below = after.invoked() && after.dungeon.bottom(Branch::Gehennom) == Some(after.hero.place);
    // Nor is a visit there that cost its bodies: a Monk came back up without a charge, and spent 1,300 seconds of 1,500 on lives from there.
    // Below Orcus it is the same: 25 lives of 27 began under him with nothing left to come past him by, 40 seconds from a save that had it.
    let seeks = after.ruleset.finds_gear && after.invoked() && after.in_gehennom();
    let least = match after.pack.relics().amulet {
        false => u32::MAX,
        true if climb::beneath_orcus(after) => 2,
        true => 0,
    };
    if seeks && after.found.means.is_none() {
        after.found.means = Some(before.means());
    }
    let rises = after.pack.relics().amulet && after.course.kept.is_some_and(|kept| after.depth() < kept);
    let poor = seeks && !rises && after.found.means.is_some_and(|had| after.means() < had.min(least));
    // Nor on the stairs beside a lord of demons, or among three: a third of the lives of one trial began so, and ended in their first turns.
    let mobbed = seeks && after.pack.relics().amulet && (climb::hunted(after) || after.foes_in(2).count() > 2);
    // Nor on a plane without armor: of 130 lines that began again there 5 won, and of 199 from the level the Amulet lay on 28, as soon.
    let bare = after.swore(Conduct::Nudist) && after.in_branch(Branch::Planes);
    // Nor above it after a visit: the Sanctum is what it was when the hero left it then, with the crowd at its stairs. A Samurai went down 1,503
    // times, and from the 25th minute on he came two squares far.
    let above = seeks && !after.pack.relics().amulet && after.dungeon.vibrating() == Some(after.hero.place);
    let slain = after.kills.iter().any(|k| k.species == Species::HIGH_CLERIC);
    let sanctum = after
        .dungeon
        .bottom(Branch::Gehennom)
        .and_then(|p| after.dungeon.level(p));
    let visited = above && !slain && sanctum.is_some_and(|l| l.known().next().is_some());
    let beset = after.ruleset.finds_gear && below && !after.pack.relics().amulet || visited || poor || mobbed || bare;
    // To fill its wand took one 25 seconds at the start of each life, till a save had it full.
    let charges = |s: &State| s.pack.charges(Kind::WAN_POLYMORPH);
    let filled = seeks && before.fills() > after.fills() && charges(after) > charges(before);
    // With him dead the rest of the way is another one: most heroes that slew him died of who had come down with them, or on the way through his
    // town, and had to slay him again.
    let slew = |s: &State| s.kills.iter().any(|k| k.species == Species::ORCUS);
    let freed = seeks && after.pack.relics().amulet && slew(after) && !slew(before);
    // Nor is his town crossed twice as easily: a Ranger's last potion took him over it, and he died above without a save there.
    let over = climb::beneath_orcus(before) && !climb::beneath_orcus(after) && after.depth() < before.depth();
    let freed = freed || seeks && before.pack.relics().amulet && over;
    // Whoever lifts the Amulet has it before a turn passes, as it asks what is wished for, and some were dead by the end of the next call. At the
    // next look it is no goal newly reached, and nobody that was hurt by then was kept: of 114 heroes that lifted it 14 never had a save with it.
    let holds = seeks && after.pack.relics().amulet;
    let climbs = after.ruleset.finds_gear && after.pack.relics().amulet && !after.in_branch(Branch::Planes);
    let lifted = holds && goal.is_some() && after.view.prompt.is_none() && before.hero.turn > 0;
    let owed = holds && after.course.offered.is_zero();
    // The step that comes up a level is seldom calm enough. Of 799 lives that came above their best save 602 left none up there, and 249 of
    // these had been there for 50 turns and more: the first fit moment on a level higher than the last save is as good as the arrival.
    let higher = climbs && after.course.kept.is_some_and(|kept| after.depth() < kept);
    let due = goal.is_some()
        || owed
        || granted
        || plane
        || freed
        || !stood && !beset && ((arrived || higher) && since >= hurried || again || filled);
    // A foe near makes a point no worse: it did as well as others in 14 races. A relic is kept in any
    // state but one past saving.
    // Hurt as it comes off the high priest's altar or up a level, it is still so much further than it was: of ten heroes that took the Amulet
    // five were dead before one of those moments was fit, and began again before the Sanctum.
    let up = higher || arrived && after.depth() < before.depth();
    // But not ill with nothing that cures it, but for the first one with the Amulet: 28 lives of one Caveman were kept so, and none lived for 22 turns
    // more.
    let spent = climbs && after.sickens() && goal.is_none();
    let gained = climbs && !spent && (goal.is_some() || owed || freed || up && !after.pressed(1));
    // Nor stunned on a plane that it has one of already: a life from there has no new body till its head is clear.
    let dazed = after.reels_aloft() && after.course.kept_on == Some(after.hero.place);
    if !(due && (passed || lifted))
        || dazed
        || !(after.fit() || relic && after.dying().is_none() || (granted || gained) && after.past_saving().is_none())
    {
        if goal.is_some() || plane {
            // The first fit moment after it.
            after.course.offered = Duration::ZERO;
        }
        return None;
    }
    (after.course.offered, after.course.wishes) = (now, after.hero.wishes);
    after.course.kept_on = Some(after.hero.place);
    after.course.kept = climbs.then(|| after.depth());
    if seeks {
        after.found.means = Some(after.means());
    }
    Some(Offer {
        fork: goal.is_some() || owed || freed || (arrived || higher) && after.pack.relics().amulet,
        ..moment(after, if goal.is_some() { "leg" } else { "cell" })
    })
}

/// The game as it stands, as a point of `kind`, one of those readers know.
pub fn moment(s: &State, kind: &str) -> Offer {
    let (depth, turn, goal) = (s.depth(), s.hero.turn, s.goal());
    let data = json!({"kind": kind, "turn": turn, "dlvl": depth, "goal": goal});
    Offer {
        key: format!("{goal:?}-{depth}-T{turn}"),
        data: serde_json::value::to_raw_value(&data).unwrap_or_default(),
        start: false,
        fork: false,
    }
}

/// Why a life ends that comes to no square from which a blast reaches the Wizard.
pub const CUT_OFF: &str = "no way to where the Wizard sleeps";

/// Why a life ends that has no way up to its Quest.
pub const AGROUND: &str = "it lacks a way up to its Quest";

/// Why the seat had better go on from a point, though the hero lives. The engine keeps a game that is `seated` for as long as no
/// point holds the relics it does, and no other.
pub fn ends(before: &State, after: &State, seated: bool, now: Duration) -> Option<String> {
    // A restored game knows nothing of itself before its first look.
    if after.hero.turn == 0 {
        return None;
    }
    let lost = || {
        let (had, has) = (before.pack.relics(), after.pack.relics());
        // The invocation spends its three, and what a thief has is taken back.
        // Each by itself: the Wizard had a Knight's Bell, and nobody asked for the Candelabrum.
        let due = |relic: Kind| !after.invoked() && !after.stolen(relic);
        let lost = [
            ("Bell of Opening", due(Kind::BELL_OF_OPENING) && had.bell && !has.bell),
            (
                "Candelabrum of Invocation",
                due(Kind::CANDELABRUM_OF_INVOCATION) && had.candelabrum && !has.candelabrum,
            ),
            (
                "Book of the Dead",
                due(Kind::SPE_BOOK_OF_THE_DEAD) && had.book && !has.book,
            ),
            ("Amulet of Yendor", had.amulet && !has.amulet),
            ("weapon", after.lost_sword()),
            ("stock of potions of gain level", after.course.spilt),
        ];
        let (what, _) = lost.into_iter().find(|(_, lost)| *lost)?;
        Some(format!("your {what} was lost at T{}", after.hero.turn))
    };
    let late = || after.dawdles(now).then(|| "its gear took too long".to_owned());
    let stalled = || {
        after
            .stalled(now)
            .then(|| "it stood no further on for too long".to_owned())
    };
    // Kept all the same while no point holds the Amulet.
    let crowded = || {
        let most = if after.swore(Conduct::Nudist) { BARE } else { ASTRAL };
        (after.course.tried >= SETS && after.stood(now, most))
            .then(|| "it found no way over the Astral Plane".to_owned())
    };
    let failed = || {
        (seated && after.course.failed >= TRIED)
            .then(|| "too few copies found no way over the Astral Plane, twice".to_owned())
    };
    // Whoever is ringed in over Air or Fire as an elemental lives on there for minutes, made whole by what stands about it, and gets nowhere.
    let looks = if after.ruleset.finds_gear && flown(after.depth()) {
        PENNED
    } else {
        SHUT
    };
    let ringed = || (after.course.shut >= looks).then(|| "it is shut in on a plane".to_owned());
    let aground = || after.aground().then(|| AGROUND.to_owned());
    let unready = || Some(format!("it lacks {}", after.unready_for_ritual()?));
    after
        .dying()
        .or_else(lost)
        .or_else(late)
        .or_else(ringed)
        .or_else(stalled)
        .or_else(crowded)
        .or_else(failed)
        .or_else(aground)
        .or_else(unready)
}

impl State {
    /// Whether the hero may be restored to as it is.
    pub fn fit(&self) -> bool {
        let h = &self.hero;
        // On the way up it is mostly in a body that has few to begin with. In a crowd the same deaths come again.
        let climbs = self.ruleset.finds_gear && self.pack.relics().amulet;
        // Out of Gehennom neither its HP nor its hunger or its god tell how far a save leads: of 155 lives begun there from one that these had made
        // unfit one in 90 s came to a new best place, of those from fit ones one in 170 s, and of those sent back into Gehennom instead one in 1,500 s.
        // A Caveman whose god was angry on Dlvl 7 began again on Dlvl 29.
        let out = climbs && self.in_branch(Branch::Doom);
        // Somebody always stands about where it comes to a plane, and most come there with their heads spinning from the scroll that showed
        // the portal: no such moment was ever kept, and whoever died on the fourth plane began again on Dlvl 1.
        let plane = climbs && self.in_branch(Branch::Planes);
        let hale = if climbs {
            // Beaten out of the body it comes in it has its own HP, all of them.
            let (own, most) = h.own_hp();
            let hale = out || 3 * h.hp >= h.hp_max || plane && h.form.is_some() && 2 * own >= most;
            let near = if plane {
                self.foes_in(1).count() > 1
            } else {
                self.pressed(3)
            };
            hale && !near
        } else if self.ruleset.finds_gear && h.form.is_some() {
            // Beaten out of another body it has its own HP back: none was ever kept as a xorn, whose 40 HP are less than half of its own,
            // and a Monk began the Valley again each time.
            2 * h.hp >= h.hp_max
        } else {
            let (hp, most) = h.own_hp();
            2 * hp >= most.max(self.course.strongest)
        };
        // A charge makes a new hero with a full stomach, whatever its god thinks of it: a Monk came to Dlvl 42 four times with his god angry,
        // and began again on Dlvl 17 each time.
        let renews = self.ruleset.finds_gear && self.chooses() && self.alters();
        let feeds = h.hunger < Hunger::Hungry || self.feeds() || renews;
        // One that lives on what a god feeds it starves once that god is angry.
        let heard = !self.ruleset.finds_gear || out || (!h.favor.angry || renews) && (climbs || !h.lycanthrope);
        // Knocked into the Castle's moat an arch-lich stays down there until that body is over, and drowns: of 63 lines that drowned so 42 had begun
        // from a save under water, up to five times from the same one. From the last one on the bank the blow may miss.
        hale && heard
            && !self.submerged()
            && self.found.flights < DRIVEN_OFF / 3
            && !(self.ruleset.finds_gear
                && (self.stranded() || self.behind_moat() && !self.reached.contains(&Goal::Wand)))
            && !self.drained()
            && !(self.ruleset.finds_gear && self.turned() && !self.reached.contains(&Goal::Bell))
            && (out || feeds && h.hunger < Hunger::Weak)
            && !h.is(Conditions::DEADLY)
            && (plane || !h.is(Conditions::ASTRAY))
    }

    /// Whether the game has got nowhere for so long that its seat had better go on from a point.
    pub fn stalled(&self, now: Duration) -> bool {
        let c = &self.course;
        let stands = c.idle >= MOVES && now.saturating_sub(c.passed) > STILL;
        let most = match self.phase() {
            _ if self.ruleset.finds_gear && self.in_branch(Branch::Quest) => QUEST,
            _ if self.ruleset.finds_gear && self.in_branch(Branch::Doom) && self.pack.relics().amulet => ABOVE,
            Phase::Stock if c.shared => ALONE,
            Phase::Stock => DRY,
            _ if self.swore(Conduct::Nudist) => BARE_STALL * self.slower(),
            _ => STALL,
        };
        stands || self.stood(now, most) || self.dawdles(now)
    }

    /// Whether it has stood no further on for `most`.
    fn stood(&self, now: Duration, most: Duration) -> bool {
        let c = &self.course;
        let tries = c.tries.saturating_sub(c.gained_tries);
        self.waited(tries, now.saturating_sub(c.gained), most)
    }

    /// Whether `most` is over for what `took` so long and so many copies. For a hero that finds its gear the copies tell, and not the clock: one
    /// machine makes as many in a minute as another in two and a half, and there heroes went back to an early save after half as many tries.
    pub fn waited(&self, tries: u64, took: Duration, most: Duration) -> bool {
        if self.ruleset.finds_gear {
            let pace = if self.in_branch(Branch::Quest) {
                QUEST_PACE
            } else {
                PACE
            };
            tries > pace * most.as_secs() || took > SLOWEST * most
        } else {
            took > most
        }
    }

    /// Whether it had better begin anew than go on for its gear.
    pub(super) fn dawdles(&self, now: Duration) -> bool {
        let c = &self.course;
        let stocks = self.ruleset.wish_fishing && self.phase() == Phase::Stock;
        stocks && now.saturating_sub(c.begun) > GEAR * self.slower() * (1 + u32::from(c.nth))
    }

    /// How many times as long it takes with fewer than [`THREADS`] copies at once.
    fn slower(&self) -> u32 {
        THREADS.div_ceil(self.threads.max(1))
    }

    /// Whether it lost more than half its levels, or too many to wake the Wizard by the drum. Vampires on the climb took heroes from XL 14 to XL 1: of 13
    /// under XL 7 none rose a Dlvl further, and a seat went on as one of them, with six forks, until all had died.
    fn drained(&self) -> bool {
        let gains = || (self.pack.all()).any(|i| i.kind == Kind::POT_GAIN_LEVEL && !i.cursed());
        let done = self.drummed() || self.pack.relics().book || self.pack.relics().amulet || self.invoked();
        let drums =
            done || self.hero.xl >= DRUMMER || !(self.pack.relics().bell || self.hero.did(Deed::Gehennom)) || gains();
        2 * self.hero.xl < self.course.highest || !drums
    }

    /// Whether it has something to eat, or a wish for it.
    fn feeds(&self) -> bool {
        self.pack.all().any(|i| i.kind.class() == Class::Food) || matches!(self.buy(), Some(Buy::Here(_)))
    }

    /// Whether it holds the sword the route is fought with, or no longer needs one. No line of 17 races that lost it to a
    /// bullwhip or a thief on the way to the Candelabrum or the Book got there; past the invocation they fared as others.
    pub fn armed(&self) -> bool {
        self.invoked() || self.swore(Conduct::Weaponless) || self.pack.sum(|i| self.is_weapon(i)) > 0
    }

    /// Whether it has its sword, or may have it back: one that lies there still is picked up again, and whoever took it is in
    /// sight.
    pub fn has_sword(&self) -> bool {
        self.armed() || self.fallen_sword().is_some() || self.foes().any(|m| self.took(m) == Some(true))
    }

    /// Whether the call lost it. The seat then goes on from a point, and the rest of the call is for nothing: a Knight a nymph had
    /// robbed played on to the Wizard and dug through his tower without it, for 850 turns.
    pub fn lost_sword(&self) -> bool {
        self.course.armed && !self.has_sword()
    }

    /// Why the line had better go on from a point, if one holds what the hero does.
    pub fn dying(&self) -> Option<String> {
        /// Few lines in which every copy of a fight died in two calls were won, and the others took up to 30 s more to be lost.
        const BEATEN: u8 = 2;
        /// Of heroes in the Sanctum without armor 5 of 12 came through after four sets that all died, and none of 3 after thirteen, for
        /// which they stood there for up to 90 s. Another arrival takes some 5 s. The Astral Plane has a rule of its own.
        const VAIN: u8 = 2;
        self.past_saving().or_else(|| {
            let why = match self.course.beaten {
                BEATEN.. => "every copy of its fights dies",
                _ if self.course.vain >= VAIN && !self.at_special("astral") && !self.ruleset.finds_gear => {
                    "every copy of its way dies"
                }
                _ if self.eluded() => "the relic it hunts is out of its reach",
                _ => return None,
            };
            Some(why.to_owned())
        })
    }

    /// Takes in that it left armor behind of its own will.
    pub fn sheds_armor(&mut self) {
        self.course.clad = self.clad_new();
    }

    /// What the armor it wears would be good for as new. Rust in the Castle's moat was taken for theft.
    fn clad_new(&self) -> i64 {
        let worn = self.pack.items.iter().filter(|i| i.on());
        worn.map(|i| i64::from(i.dear())).sum()
    }

    /// Why the hero is as good as dead: what ends it has no cure at hand, or nothing it can do passes a turn alive.
    pub fn past_saving(&self) -> Option<String> {
        const BALKED: u8 = 2;
        // In a save from before its chest was opened it is in there still.
        if self.found.bridge.robbed && !self.reached.contains(&Goal::Wand) && self.unproven().is_none() {
            return Some(WANDLESS.to_owned());
        }
        let h = &self.hero;
        let holds = |kinds: &[Kind]| self.pack.all().any(|i| kinds.contains(&i.kind));
        // A trap that throws it out of Gehennom leaves it all of the way there to go again. One that had yet to fetch the Bell is there on its
        // own: a Rogue came out of the Quest with it 25 times in 94 seconds, and each time went on from a save in the Quest.
        let errand = self.lacks_bell() || self.legs.quest.fetched;
        let out =
            self.ruleset.finds_gear && self.reached.contains(&Goal::Valley) && !self.pack.relics().amulet && !errand;
        let above = || match h.place.branch {
            Branch::Doom => self.dungeon.special("castle").is_some_and(|c| c.level >= h.place.level),
            // A scroll took a Knight from above the Sanctum to the Mines, and 79 lives began there, till each came up out of them.
            Branch::Mines | Branch::Sokoban | Branch::Ludios => true,
            _ => false,
        };
        if out && above() {
            return Some("thrown out of Gehennom".to_owned());
        }
        // In Gehennom other bodies fight for one that finds its gear: a Caveman whom new ones had cost levels was sent back 28 times.
        let borrows = self.ruleset.finds_gear && self.in_gehennom() && self.has_say();
        if self.drained() && !borrows && !self.in_branch(Branch::Planes) {
            return Some(format!("drained to XL {} of {}", h.xl, self.course.highest));
        }
        // A nymph takes in a few turns what it took thousands to find. In Gehennom another body matters more, and some armor is left behind
        // for a way on. One with the Bell is on its way there: a Wizard was called back from the Castle 11 times.
        // Nor is one sent back that stands well all the same: of 133 that lost so much 27 had an AC of -10 or better afterwards, nearly all with
        // most of their HP, and 11 more one of 0 or better with another body to take.
        const ROBBED: i64 = 5;
        const WELL: i32 = -10;
        let well = h.ac <= WELL || h.ac <= 0 && self.chooses() && self.alters();
        if self.ruleset.finds_gear
            && !self.in_gehennom()
            && !self.reached.contains(&Goal::Bell)
            && !self.in_branch(Branch::Planes)
            && !self.invoked()
            && !well
            && self.armor_left() + ROBBED <= self.course.clad
            && !self.pack.items.is_empty()
        {
            return Some("robbed of its armor".to_owned());
        }
        // Nymphs live in the Rogue's Quest, and come to the mazes. The charges are worth little without the ring that says what comes of
        // them: a Priest stood below the Valley with six of them for four minutes.
        let r = self.pack.relics();
        // One without armor goes nowhere without it. A Healer lost it with the Bell in hand, the point she was sent back to had no ring
        // either, and she stood below the Valley with 13 charges till her time was up.
        let quest = self.in_branch(Branch::Quest) && (!r.bell || self.swore(Conduct::Nudist));
        // That is for the way down to Vlad. The ritual takes the Candelabrum out of the pack, and with the Amulet 14 of a Samurai's 30 lives were ended so:
        // a cursed ring held the hand, and the save that each began from was no better.
        let deep = quest || self.in_branch(Branch::Gehennom) && !self.reached.contains(&Goal::Candelabrum);
        let deep = deep && self.alters();
        if self.course.ringed && deep && !self.has_say() {
            return Some("robbed of the ring for its other bodies".to_owned());
        }
        // A shock bursts it. Of forty heroes in the Valley ten had none, and hardly one of those came to Vlad.
        let bound = self.reached.contains(&Goal::Wand) && !self.pack.relics().amulet;
        if self.course.shifted
            && bound
            && !self.pack.holds(Kind::WAN_POLYMORPH)
            && !self.morphs()
            && !self.pack.items.is_empty()
        {
            return Some("robbed of the wand for its other bodies".to_owned());
        }
        // A captain's lightning burst a Knight's with the wish in it that takes the hero up to the Quest, and he went down without the Bell.
        if self.ruleset.finds_gear
            && self.course.wishing
            && bound
            && self.granter().is_none()
            && !self.pack.items.is_empty()
        {
            return Some("robbed of its last wish".to_owned());
        }
        // In the Sanctum only another body gets anywhere, for a hero that has what gives one: a Monk who came there without was called back 25
        // times in the turn that she went down.
        let below = self.invoked() && self.dungeon.bottom(Branch::Gehennom) == Some(h.place);
        if self.ruleset.finds_gear
            && below
            && !self.pack.relics().amulet
            && h.form.is_none()
            && (!self.alters() && self.pack.holds(Kind::WAN_POLYMORPH) && h.below(50) || h.below(15) && self.pressed(1))
        {
            return Some("no other body to go on in".to_owned());
        }
        // Of 2,459 visits 64 had it, 49 of those by their second set of copies, and all that came after took as long again for the other 15. One
        // that stands in the temple has a try at the high priest yet.
        let there = self.found.balked == BALKED && sanctum::inside(self);
        if self.ruleset.finds_gear && below && !self.pack.relics().amulet && self.found.balked >= BALKED && !there {
            return Some("every copy of its way to the Amulet dies".to_owned());
        }
        // Without it no feet cross Medusa's sea on the way up, nor does a scroll there, and a Barbarian searched beside her stairs for 200 s.
        let sea = self
            .dungeon
            .special("medusa")
            .filter(|_| r.amulet && self.in_branch(Branch::Doom));
        let ups = self.level().map(Level::ups).unwrap_or_default();
        let over = || {
            let way = self.way(&[]);
            let reach = self.level().map(|l| Reach::new(l, h.at, &way));
            ups.iter()
                .any(|up| reach.as_ref().is_some_and(|r| r.cost(*up).is_some()))
        };
        let behind = sea.is_some_and(|hers| h.place.level > hers.level || h.place == hers && !over());
        let ring = |i: &Item| i.kind == Kind::RIN_LEVITATION;
        let ferried = h.floats()
            || self.alters()
            || self.pack.charges(Kind::WAN_COLD) > 0
            || self
                .pack
                .all()
                .any(|i| ring(i) || i.kind == Kind::POT_LEVITATION || climb::lifts(i));
        if self.ruleset.finds_gear && behind && h.form.is_none() && self.robbed.iter().any(ring) && !ferried {
            return Some("robbed of its way over Medusa's sea".to_owned());
        }
        // Nor do they lead off the Castle's far side, on which it comes up from the Valley: a Wizard lived on there in his own body for 139 s, and had been a
        // xorn that wades the moat 80 turns before. An empty wand may have one more body in it.
        let bare = h.form.is_none() && !h.polymorphed && !self.pack.holds(Kind::WAN_POLYMORPH);
        if self.ruleset.finds_gear && r.amulet && bare && !ferried && self.beyond_moat() {
            return Some("no way over the Castle's moat".to_owned());
        }
        // With the Amulet it is not far from the end of its game: four heroes were given up for it on Dlvl 3.
        let bitten = h.lycanthrope && !self.pack.relics().amulet;
        if self.ruleset.finds_gear && bitten && self.found.begged > 0 && h.turn < self.found.begged + 50 {
            return Some("bitten by a were, and no god cures it".to_owned());
        }
        // On an islet in lava whose floor and walls are too hard to dig a Monk lived on for 40 minutes, a lich that nothing came to, and each save
        // that he left there was the next one to begin from.
        const SHUT_IN: u8 = 3;
        let stays = |(p, _, _, n): (Place, Square, i64, u8)| p == h.place && n >= SHUT_IN;
        if self.found.bored.is_some_and(stays) && !self.alters() && !self.charges() {
            return Some("shut in for good".to_owned());
        }
        // A werewolf at the foot of the stairs called wolves for as long as a Caveman came back down to them.
        if self.ruleset.finds_gear && self.found.flights >= DRIVEN_OFF && self.reached.is_empty() {
            return Some("driven off a level again and again".to_owned());
        }
        if self.legs.book.cut_off && !r.book {
            return Some(CUT_OFF.to_owned());
        }
        // Its keeper stands in the one door till he is paid.
        if self.found.debt == Some(h.place) && self.in_shop() {
            return Some("shut in a shop over a debt".to_owned());
        }
        // Two of 13 games stood on such a level for minutes. From a save above it the game makes another.
        if self.ruleset.finds_gear && self.walled_in() {
            return Some("no way down from its level".to_owned());
        }
        // Its seat is at the invocation from another point in seconds. In 14 races no line ever went back up to wish. The Bell's
        // last ring holds for five turns more, and a line that could read again in them is given up all the same: it is rare,
        // as the ritual is played in copies whole. A stack counts beside a throne too, which `buy` names first.
        let wishes = || matches!(self.buy(), Some(Buy::Here(_))) || self.pack.smoky().next().is_some();
        // A hero that finds its gear has to do without wishes all the way.
        let bought = !self.ruleset.finds_gear;
        if bought && self.unready().is_some() && !wishes() {
            return Some("it lacks what the invocation takes, with no wish at hand".to_owned());
        }
        // Every leg from the Quest on jumps. A seat went back to such a point 12 times of 12.
        let gloved = self.pack.items.iter().any(|i| i.cursed() && gloves(i));
        let steered = self.has(Prop::TeleportControl) || self.invoked();
        if bought
            && gloved
            && !steered
            && self.phase() == Phase::Below
            && !self.in_branch(Branch::Doom)
            && !wishes()
            && !self.pack.all().any(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed())
        {
            return Some("its gauntlets are cursed, with nothing at hand to lift it".to_owned());
        }
        // One asked for a scroll there 120 times in 900 turns.
        let deep = self.in_branch(Branch::Quest) && self.hero.place.level > 1;
        if bought && deep && self.pack.count(Kind::SCR_TELEPORTATION) == 0 && !wishes() {
            return Some("no scroll to leave the Quest by, with no wish at hand".to_owned());
        }
        if self.lost_relic() {
            return Some("the relic it hunts is lost".to_owned());
        }
        // Poison takes HP for good. Heroes that had 19 of 79 left fought on beside the nemesis for minutes, with a point on the same
        // level where they were whole.
        // Another body's HP are not its own: a Priest was sent back 25 times as a xorn, at the first step of his way.
        let other = h.polymorphed || h.form.is_some();
        let worn = 5 * h.hp_max < 3 * self.course.strongest && !other;
        if !bought && deep && worn && !self.pack.relics().bell {
            return Some(format!("worn down to {} HP at the most", h.hp_max));
        }
        if !bought && self.marooned() {
            return Some("on an island with no way off it".to_owned());
        }
        // A lich's curse doubles what the bag weighs. The hero then takes no step, and applies neither horn nor bag.
        // Another body bears less, and does not last.
        let brief = self.ruleset.finds_gear && other;
        if h.load == Load::Overloaded && !self.overborne() && !brief {
            return Some("a load it cannot move under".to_owned());
        }
        if self.pack.bag().is_none() && self.laid.iter().any(|(_, i)| i.kind == Kind::BAG_OF_HOLDING) {
            return Some("its bag was too heavy to lift again".to_owned());
        }
        // A Barbarian's 59 potions broke on the hot ground of the Sanctum as she laid them down. Two seats went on from there, and walked
        // up Gehennom for four minutes, past points that had theirs.
        const WALKS: u32 = 5;
        let short = || {
            // Nothing lifts a curse in the bag, nor from what lies at her feet. A Monk took 56 out of a cursed one and back in, no longer
            // took them for cursed, and was given up as he had the Amulet.
            let bagged = self.pack.bag().into_iter().flat_map(|b| &b.contents);
            let laid = self.laid.iter().filter(|(at, _)| at.place == self.hero.place);
            let safe = bagged.chain(laid.map(|(_, i)| i));
            let safe = safe.filter(|i| i.bless != Bless::Blessed);
            let open = self.pack.items.iter().filter(|i| i.cursed());
            let rises = safe.chain(open).filter(|i| i.kind == Kind::POT_GAIN_LEVEL);
            u32::from(self.hero.place.level) > 2 * rises.map(|i| i.count).sum::<u32>() + WALKS
        };
        // Not while a thief has them in sight or let them fall here, nor before the game has told what is in the bag. A Knight's 57 broke
        // on the Sanctum's hot ground, and for a scroll that lay there he fought on with the Amulet for 279 s.
        let climbs = |i: &Item| i.kind == Kind::POT_GAIN_LEVEL;
        let climbs = |i: &Item| climbs(i) || i.contents.iter().any(climbs);
        let theirs = || {
            self.taken
                .iter()
                .any(|(k, i)| climbs(i) && self.foes().any(|m| m.is(&[*k])))
        };
        let fell = || (self.dropped.iter()).any(|(at, i)| climbs(i) && at.place == self.hero.place);
        let told = || self.pack.bag().is_none_or(|b| !b.contents.is_empty());
        // One that finds its gear never had any, and walks: every ritual its copies finished was thrown away for that.
        let rises = bought && self.in_branch(Branch::Gehennom) && self.invoked();
        if rises && short() && told() && !theirs() && !fell() {
            return Some("too few potions are left to rise out of Gehennom by".to_owned());
        }
        if self.spurned() {
            return Some("its Quest's leader lets it no further".to_owned());
        }
        let why = if h.is(Conditions::STONING) && !self.holds_lizard() {
            STONED
        } else if h.is(Conditions::SLIMED)
            && !holds(&[Kind::WAN_FIRE, Kind::SCR_FIRE])
            && self.to_fire().is_none()
            && !self.alters()
        {
            "turning to slime with no fire at hand"
        } else if h.hunger >= Hunger::Fainting && !self.feeds() && !self.ruleset.finds_gear {
            "fainting with no food"
        } else if self.course.idle >= CORNERED && self.hurt() && self.pressed(3) {
            return Some(format!(
                "cornered at HP {} of {}, and no move changes anything",
                h.hp, h.hp_max
            ));
        } else {
            return None;
        };
        (!prayer_heard(self)).then(|| why.to_owned())
    }
}
