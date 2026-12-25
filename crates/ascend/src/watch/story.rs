//! What the run has told of itself so far: the one place where its events become facts. A theme draws from nothing else, and what two
//! themes have to work out belongs here.

use std::collections::{BTreeMap, VecDeque};

use nethack::conduct::Conducts;
use nethack::geom::Branch;
use nethack::kit::Goal;
use nethack::ruleset::{self, Ends, Leg, Ruleset};
use serde::{Deserialize, Serialize};

use super::words::{self, Place, Said};

pub const COLS: usize = 80;
pub const ROWS: usize = 24;

/// A cell of NetHack's screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Glyph {
    pub ch: char,
    /// The terminal's own ink, then the sixteen.
    pub ink: u8,
    pub reversed: bool,
}

pub type Screen = Box<[[Glyph; COLS]; ROWS]>;

pub fn blank() -> Screen {
    Box::new([[Glyph::default(); COLS]; ROWS])
}

/// How a game stands.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stand {
    /// Levels below the surface: 1 is the first, and the five planes above it are 0 to -4.
    pub depth: i16,
    /// Which level that is: a branch of the dungeon has others as deep.
    pub level: u32,
    pub turn: i64,
    pub hp: i32,
    pub hp_max: i32,
    /// The hero's column and row on the screen.
    pub at: Option<(u8, u8)>,
}

/// Where on the hero a thing is worn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Slot {
    Head,
    Neck,
    Body,
    Cloak,
    Hands,
    Shield,
    Feet,
    Finger,
    Weapon,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Thing {
    pub name: String,
    pub slot: Slot,
}

/// A copy, by its set and its number there.
pub type Who = (u64, usize);

#[derive(Serialize, Deserialize)]
pub enum Event {
    /// The goals a game has reached.
    Goals {
        game: u32,
        reached: Vec<String>,
    },
    /// A game is over, and its goals with it.
    Lost(u32),
    /// A game goes on from a moment that was saved, in place of one that came to nothing.
    Restored,
    /// Copies are made of the game of a line. Lines play beside one another, and one of them is shown.
    Set {
        set: u64,
        why: &'static str,
        count: usize,
        line: u64,
    },
    /// The game of a line that is not shown stands so.
    Beside {
        line: u64,
        stand: Stand,
    },
    /// The game, or a copy, has played what it was asked.
    /// With it come the squares the hero was seen on since the last.
    Played {
        who: Option<Who>,
        line: u64,
        stand: Stand,
        /// A record tells it apart from the rest.
        #[serde(skip, default = "blank")]
        screen: Screen,
        keys: String,
        walked: Vec<(u8, u8)>,
    },
    Died {
        who: Who,
        cause: String,
    },
    /// It has played all it was made for.
    Back(Who),
    /// Nobody waits for it any more.
    Dropped(Who),
    /// The game goes on as this one.
    Kept(Who),
    /// What the hero wears and wields.
    Worn(Vec<Thing>),
    /// What the next wish is for, and all that is wished for: how many are held, and how many wanted.
    Wants {
        next: String,
        list: Vec<(String, u32, u32)>,
    },
    /// The game was granted a wish for this.
    Wished(String),
    /// The game that is shown is over, and how, in NetHack's own words. It may be gone back to.
    Fell(String),
    /// What the game that won did without from its first turn on, as NetHack's own `#conduct` tells it.
    Without(Conducts),
    Won,
    /// All is over and not won, and why.
    Over(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fate {
    Waiting,
    Playing,
    Back,
    Died,
    Dropped,
    Kept,
}

/// Where something was, and when: its depth, column and row.
pub type Track = Vec<(f64, i16, u8, u8)>;

/// The rows of a level's map, which are the screen's from its second on.
pub const MAP: usize = 21;

/// What is remembered of each copy, however long ago it was.
#[derive(Clone)]
pub struct Life {
    /// Which of how many its set had.
    pub i: usize,
    pub of: usize,
    pub fate: Fate,
    /// Whether it ever played: some are made and never needed.
    pub played: bool,
    /// The depth it was made at.
    pub from: i16,
    /// When it first played, or else when it was made.
    pub born: f64,
    /// When it was last heard of.
    pub end: f64,
    /// When it came to which depth, if it left its own level.
    pub trail: Trail,
}

/// The map of a level as it was last seen.
#[derive(Clone)]
pub struct Floor {
    pub cells: Box<[Glyph; COLS * MAP]>,
    /// Whether the game itself was there, and not only copies.
    pub own: bool,
    /// When it was first seen.
    pub since: f64,
    level: u32,
}

/// When something came to which depth.
pub type Trail = Vec<(f64, i16)>;

#[derive(Clone)]
pub struct Copy {
    pub fate: Fate,
    pub since: f64,
    pub stand: Stand,
    pub screen: Option<Screen>,
    pub trail: Trail,
    pub track: Track,
    /// Whether it never left the level it was made on, which is then the game's own.
    pub stayed: bool,
    pub walked: Vec<(u8, u8)>,
    /// Its least health, and where.
    pub lowest: Low,
    /// The turn it was made at.
    pub from: i64,
    pub cause: String,
}

/// The nearest a hero came to death: health, the most it could be, and the depth and the level.
pub type Low = Option<(i32, i32, i16, u32)>;

fn lower(a: Low, b: Low) -> Low {
    let part = |l: &(i32, i32, i16, u32)| f64::from(l.0) / f64::from(l.1.max(1));
    a.into_iter().chain(b).min_by(|a, b| part(a).total_cmp(&part(b)))
}

/// What the copies left on a square of the game's level.
#[derive(Clone, Copy, Default)]
pub struct Trace {
    pub steps: u32,
    pub last: f64,
    pub died: f64,
}

#[derive(Clone)]
pub struct Set {
    pub id: u64,
    pub why: &'static str,
    line: u64,
    /// Whether that is not the one shown.
    pub aside: bool,
    /// The keys its copies began with: they tell a fountain from a throne.
    pub keys: String,
    /// When one of it was kept, or the last of it was done.
    pub ended: Option<f64>,
    pub copies: Vec<Copy>,
    /// Which of all [`Story::lives`] is that of its first copy.
    first: usize,
}

impl Set {
    pub fn count(&self, fate: Fate) -> usize {
        self.copies.iter().filter(|c| c.fate == fate).count()
    }
}

/// Who plays: the hero in words, the god it plays for, and who has the Bell.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Hero {
    pub is: String,
    pub god: Option<String>,
    pub nemesis: &'static str,
    /// What it plays by. A record that says none is of any%.
    #[serde(default, serialize_with = "ruleset::write", deserialize_with = "ruleset::read")]
    pub rules: &'static Ruleset,
    /// What it does without, by its rules and beside them.
    #[serde(default)]
    pub sworn: Conducts,
}

/// The way a line went, and the nearest it came to death.
#[derive(Clone)]
struct Way {
    trail: Trail,
    track: Track,
    lowest: Low,
}

/// Where a window on the map looks, in columns and rows of NetHack's screen.
#[derive(Clone, Copy, Default)]
pub struct Eye {
    pub x: f64,
    pub y: f64,
    /// Whose map it is, and which level.
    on: (Option<Who>, u32),
    /// Since when it is that.
    pub since: f64,
}

/// How many sets are remembered whole. Of those before them only the paths are.
const SETS: usize = 80;

#[derive(Clone, Default)]
pub struct Story {
    /// The time, which goes on when all is won.
    pub now: f64,
    /// When it was last moved on.
    ticked: f64,
    /// What goes on in words, and since when: it stands long enough to be read.
    pub said: Option<(Said, f64)>,
    pub game: Stand,
    /// The line that is shown, and of each other the way it went and the nearest it came to death.
    line: Option<u64>,
    beside: BTreeMap<u64, Way>,
    pub screen: Option<Screen>,
    /// When the game itself last played.
    pub moved: f64,
    pub trail: Trail,
    pub track: Track,
    /// Every copy that was made, in that order.
    pub lives: Vec<Life>,
    /// The depth of Gehennom's first level, and the deepest that anybody came to in it before the way to the last was opened.
    hell: (Option<i16>, u32),
    /// The levels that were seen, by their depth.
    pub floors: BTreeMap<i16, Floor>,
    /// The ways of copies that left their level, and what became of them.
    pub paths: Vec<(Trail, f64, Fate)>,
    /// The goals that a game which still plays has reached, and since when.
    pub reached: Vec<(String, f64)>,
    goals: BTreeMap<u32, Vec<String>>,
    /// The games among those that are over.
    ended: Vec<u32>,
    /// When each goal was last reached, by whichever game.
    when: BTreeMap<String, f64>,
    pub hero: Hero,
    /// What is worn, and since when.
    pub worn: Vec<(Thing, f64)>,
    /// What was wished for, and when.
    pub wishes: Vec<(String, f64)>,
    pub wish: String,
    /// The wish and the last one granted as they are shown, and since when.
    pub told: (String, String, f64),
    pub wants: Vec<(String, u32, u32)>,
    /// The squares of this level that copies came over, by row and column.
    pub crowd: Vec<Trace>,
    /// The way the last copy that was kept went on it, and when.
    pub way: (Vec<(u8, u8)>, f64),
    pub lowest: Low,
    /// All turns that copies played.
    pub turns: i64,
    pub causes: Vec<(String, usize)>,
    pub sets: VecDeque<Set>,
    pub made: usize,
    pub died: usize,
    pub kept: usize,
    /// What killed the last one that the game named a killer of.
    pub killer: Option<(String, f64)>,
    /// When it was won. All that moves at the end counts from then.
    pub won: Option<f64>,
    /// What the win took, which is told a moment after it.
    took: Option<f64>,
    /// What the winner did without.
    pub without: Conducts,
    /// How the hero died, till another one plays on.
    pub fell: Option<String>,
    /// When all was over without a win, and why.
    pub lost: Option<(f64, String)>,
    /// Where it is shown more slowly than it was played: when what was shown, and when that was in the game's own time.
    slowed: Vec<(f64, f64)>,
    /// Each time that a game was gone back to.
    pub restored: Vec<f64>,
    /// The copy that is furthest up while the game waits for those on other levels, and since when that one is followed.
    pub ahead: Option<(Who, f64)>,
    /// Where a window on the map looks. It follows the hero that is shown, once that is well off its middle.
    pub eye: Eye,
    /// The picture of the map that stands a little longer, where the next came too soon after it.
    still: Option<Box<Story>>,
    /// How many copies play, as a number that stands long enough to be read: the most there were over the time before.
    pub busy: usize,
    /// The most there were since, and since when.
    most: (usize, f64),
    /// How far up the copies are with the Amulet, from 0 to 1. It glides there.
    pub climbed: f64,
    /// Since when something is worn at each place, and till when.
    dressed: Vec<(Slot, f64, Option<f64>)>,
    /// How the last moments of each leg stood: as much of the story as the map of them shows.
    pub moments: Vec<Vec<Story>>,
}

impl Life {
    /// The depth it came to.
    pub fn to(&self) -> i16 {
        self.trail.last().map_or(self.from, |(_, depth)| *depth)
    }

    /// The copy has played, and has come to those depths by now.
    fn played(&mut self, at: f64, begins: bool, trail: &Trail) {
        if begins {
            // It may have waited long for its turn.
            (self.fate, self.played, self.born) = (Fate::Playing, true, at);
        }
        self.end = at;
        match (self.trail.is_empty(), &trail[..]) {
            (true, [(_, from), .., (_, to)]) if from != to => {
                self.trail.clone_from(trail);
                self.trail[0].0 = self.born;
            }
            (false, [.., (_, depth)]) => step(&mut self.trail, at, *depth),
            _ => {}
        }
    }
}

/// The branch of a [`Stand::level`], and its number there.
fn apart(level: u32) -> (Branch, u32) {
    let branch = u8::try_from(level >> 8).unwrap_or(u8::MAX);
    (branch.into(), level & 255)
}

/// Notes a depth. One that stays is kept as it was first and last seen.
fn step(trail: &mut Trail, at: f64, depth: i16) {
    match trail[..] {
        [.., (_, before), ref mut last] if before == depth && last.1 == depth => last.0 = at,
        _ => trail.push((at, depth)),
    }
}

impl Story {
    pub fn new(hero: Hero) -> Story {
        Story {
            hero,
            ..Story::default()
        }
    }

    /// When a goal was reached by a game that still plays.
    pub fn when(&self, goal: &str) -> Option<f64> {
        self.reached
            .iter()
            .find(|(reached, _)| reached == goal)
            .map(|(_, at)| *at)
    }

    /// The same by the rules' own name for it.
    pub fn reached(&self, goal: Goal) -> Option<f64> {
        self.when(&format!("{goal:?}").to_lowercase())
    }

    /// The parts of the way, by the ruleset that is played.
    pub fn legs(&self) -> &'static [Leg] {
        self.hero.rules.legs
    }

    /// The leg that goes on: the first that has not ended. Later ones may have. After a win it is one past the last.
    pub fn leg(&self) -> usize {
        let legs = self.legs();
        let goes_on = |i: &usize| self.ended(*i).is_none();
        (0..legs.len()).find(goes_on).unwrap_or(legs.len())
    }

    /// When a leg ended.
    pub fn ended(&self, leg: usize) -> Option<f64> {
        let ends = match self.legs()[leg].ends {
            Ends::With(goals) => {
                let mut all = goals.iter().map(|goal| self.reached(*goal));
                all.try_fold(0.0, |last, at| Some(f64::max(last, at?)))
            }
            Ends::Out => self.when("amulet").and_then(|got| {
                let mut after = self.trail.iter().filter(|(at, _)| *at > got);
                after.find(|(_, depth)| *depth <= 0).map(|(at, _)| *at)
            }),
        };
        ends.or(self.won)
    }

    /// How long a leg that has ended took, since the one that ended before it. Of those that end at once the first has all of that time.
    pub fn took(&self, leg: usize) -> Option<f64> {
        let ended = self.ended(leg)?;
        let ends = (0..self.legs().len()).filter_map(|i| Some((self.ended(i)?, i)));
        let before = ends.filter(|end| *end < (ended, leg)).map(|(at, _)| at);
        Some(self.clock(ended) - self.clock(before.fold(0.0, f64::max)))
    }

    /// How late a time of the story was for the game itself. Themes move by the story's time, and this is what they write. After a win
    /// it runs on till it is told what that took.
    pub fn clock(&self, at: f64) -> f64 {
        let at = match self.took {
            _ if self.won != Some(at) => at,
            Some(took) => return took,
            None => self.now,
        };
        let shown = self.slowed.partition_point(|(shown, _)| *shown <= at);
        match self.slowed.get(shown.saturating_sub(1)) {
            Some((_, own)) => *own,
            None => at,
        }
    }

    /// The game's own time now or, once all is over, what it took.
    pub fn time(&self) -> f64 {
        self.clock(self.over().unwrap_or(self.now))
    }

    /// When all was over, won or not.
    pub fn over(&self) -> Option<f64> {
        self.won.or(self.lost.as_ref().map(|(at, _)| *at))
    }

    /// The deepest level that the game itself was on.
    pub fn deepest(&self) -> Place {
        self.place_at(self.trail.iter().map(|(_, depth)| *depth).max().unwrap_or(1))
    }

    /// Takes what happened at one of the game's own times, and is shown only now.
    pub fn take_late(&mut self, now: f64, own: f64, event: Event) {
        if self.over().is_some() {
            return self.take(own, event);
        }
        self.slowed.push((now, own));
        self.take(now, event);
    }

    /// When the leg that goes on began: with the end of the last before it.
    pub fn began(&self) -> f64 {
        (0..self.leg()).filter_map(|i| self.ended(i)).fold(0.0, f64::max)
    }

    /// The leg that went on before that.
    pub fn before(&self) -> usize {
        let began = self.began();
        let last = |i: &usize| self.ended(*i) == Some(began);
        (0..self.leg()).find(last).unwrap_or(0)
    }

    /// How deep the game was at a time.
    pub fn depth(&self, at: f64) -> i16 {
        let before = self.trail.iter().rev().find(|(since, _)| *since <= at);
        before.or(self.trail.first()).map_or(1, |(_, depth)| *depth)
    }

    pub fn in_quest(&self) -> bool {
        apart(self.game.level).0 == Branch::Quest
    }

    /// What a level is called, by its depth and [`Stand::level`]. The Castle is the one over the Valley, and what lies under the deepest
    /// level that anybody came to before the way down was opened is the Sanctum: till these are known, both are levels like others.
    pub fn place(&self, depth: i16, level: u32) -> Place {
        let (branch, number) = apart(level);
        let opened = self.when("invocation").is_some();
        match branch {
            Branch::Doom if self.hell.0.is_some_and(|valley| depth == valley - 1) => words::castle(),
            Branch::Gehennom if opened && number > self.hell.1 && depth > 0 => words::sanctum(),
            _ => words::place(branch, number, depth),
        }
    }

    /// What the level is called that the game last was on at a depth.
    pub fn place_at(&self, depth: i16) -> Place {
        let level = self.floors.get(&depth).map_or(u32::MAX, |floor| floor.level);
        self.place(depth, level)
    }

    /// Learns of Gehennom from any level of it that is seen.
    fn learn(&mut self, stand: &Stand) {
        let (branch, number) = apart(stand.level);
        if branch == Branch::Gehennom && number > 0 {
            self.hell.0 = Some(stand.depth + 1 - number as i16);
            if self.when("invocation").is_none() {
                self.hell.1 = self.hell.1.max(number);
            }
        }
    }

    /// The set of the game's own whose copies are on other levels, where any are: those that climb before all others.
    pub fn away(&self) -> Option<&Set> {
        let gone = |s: &Set| s.copies.iter().filter(|k| !k.stayed).count();
        let open = |s: &&Set| !s.aside && s.ended.is_none_or(|t| self.now - t < 0.6) && gone(s) > 0;
        self.sets
            .iter()
            .filter(open)
            .max_by_key(|s| (s.why == "climb", gone(s)))
    }

    /// The copy that is followed.
    pub fn followed(&self) -> Option<&Copy> {
        let ((id, i), _) = self.ahead?;
        self.sets.iter().rev().find(|s| s.id == id)?.copies.get(i)
    }

    /// Follows the copy that is furthest up. Another takes its place only where that is well ahead, and never at once.
    fn look_ahead(&self) -> Option<(Who, f64)> {
        const WAITS: f64 = 0.3;
        const STAYS: f64 = 0.7;
        const AHEAD: i16 = 4;
        let set = self.away().filter(|_| self.now - self.moved > WAITS)?;
        let copies = &set.copies;
        let plays = |i: usize| copies[i].fate == Fate::Playing && copies[i].screen.is_some();
        let kept = copies.iter().position(|k| k.fate == Fate::Kept);
        let first = (0..copies.len())
            .filter(|i| plays(*i))
            .min_by_key(|i| copies[*i].stand.depth);
        let was = self.ahead.filter(|((id, i), _)| *id == set.id && *i < copies.len());
        let stays = was.filter(|((_, i), since)| {
            let ahead = first.map_or(0, |first| copies[*i].stand.depth - copies[first].stand.depth);
            first.is_none() || self.now - since < STAYS || plays(*i) && ahead < AHEAD
        });
        let next = kept.or(stays.map(|((_, i), _)| i)).or(first)?;
        Some(
            was.filter(|((_, i), _)| *i == next)
                .unwrap_or(((set.id, next), self.now)),
        )
    }

    /// The story as far as its map is shown. That changes to another level or another copy no faster than an eye can follow.
    pub fn shown(&self) -> &Story {
        self.still.as_deref().unwrap_or(self)
    }

    /// Moves the eye, the number of copies and the way up on, by the time since the last picture.
    fn glide(&mut self, passed: f64) {
        const STANDS: f64 = 0.5;
        const FOLLOWS: f64 = 0.4;
        // So far the hero may go from the middle of what is seen.
        const FREE: (f64, f64) = (8.0, 2.0);
        // The part of the way that is gone in this time, however many pictures that takes.
        let part = |takes: f64| 1.0 - (-passed / takes).exp();
        let copy = self.followed();
        let stand = copy.map_or(&self.game, |copy| &copy.stand);
        let on = (copy.and(self.ahead).map(|(who, _)| who), stand.level);
        let at = stand.at.map(|(x, y)| (f64::from(x), f64::from(y)));
        let cut = on != self.eye.on;
        // Before the first map there is nothing to look at any longer.
        if cut && self.eye.since > 0.0 && self.now - self.eye.since < FOLLOWS {
            let last = self.moments.iter().filter_map(|step| step.last());
            let last = || last.max_by(|a, b| a.now.total_cmp(&b.now)).cloned();
            self.still = self.still.take().or_else(|| last().map(Box::new));
        } else if let Some((x, y)) = at {
            if cut {
                let since = self.now;
                self.eye = Eye { x, y, on, since };
            }
            self.eye.x += (self.eye.x.clamp(x - FREE.0, x + FREE.0) - self.eye.x) * part(0.1);
            self.eye.y += (self.eye.y.clamp(y - FREE.1, y + FREE.1) - self.eye.y) * part(0.1);
            self.still = None;
        }
        let up = match self.when("amulet") {
            None => 0.0,
            Some(_) if self.game.depth <= 0 => 1.0,
            Some(_) => {
                let copies = self.away().into_iter().flat_map(|set| &set.copies);
                let living = copies.filter(|copy| copy.fate != Fate::Died);
                let highest = living.map(|copy| copy.stand.depth).chain([self.game.depth]).min();
                let deepest = self.trail.iter().map(|(_, depth)| *depth).max();
                1.0 - f64::from(highest.unwrap_or(1).max(0)) / f64::from(deepest.unwrap_or(1).max(1))
            }
        };
        self.climbed += (up - self.climbed) * part(0.12);
        let n = self.at_play().count();
        self.most.0 = self.most.0.max(n);
        if self.busy == 0 || self.now - self.most.1 > STANDS {
            // None play for a moment between two sets, and that is no number to read.
            if self.most.0 > 0 {
                self.busy = self.most.0;
            }
            self.most = (n, self.now);
        }
    }

    /// Since when something is worn there. What is taken off for less than a glance is not missed.
    pub fn dressed(&self, slot: Slot) -> Option<f64> {
        const GLANCE: f64 = 0.6;
        let place = self.dressed.iter().find(|(place, ..)| *place == slot)?;
        place.2.is_none_or(|off| self.now - off < GLANCE).then_some(place.1)
    }

    /// Notes what is on the hero at a time.
    fn dress(&mut self, at: f64, things: &[Thing]) {
        for (slot, _, off) in &mut self.dressed {
            if !things.iter().any(|thing| thing.slot == *slot) {
                *off = off.or(Some(at));
            }
        }
        for thing in things {
            let on = self.dressed(thing.slot).unwrap_or(at);
            self.dressed.retain(|(slot, ..)| *slot != thing.slot);
            self.dressed.push((thing.slot, on, None));
        }
    }

    /// Keeps how it stands, for a while.
    fn keep(&mut self) {
        const KEPT: f64 = 0.9;
        let short = |s: &&Set| !s.aside && s.ended.is_none_or(|t| self.now - t < 1.0);
        let slim = |set: &Set, i: usize, copy: &Copy| Copy {
            screen: copy
                .screen
                .clone()
                .filter(|_| self.ahead.is_some_and(|(who, _)| who == (set.id, i))),
            stand: copy.stand.clone(),
            cause: String::new(),
            trail: Trail::new(),
            track: Track::new(),
            walked: Vec::new(),
            ..*copy
        };
        let sets = self.sets.iter().filter(short).map(|set| Set {
            copies: set
                .copies
                .iter()
                .enumerate()
                .map(|(i, copy)| slim(set, i, copy))
                .collect(),
            keys: String::new(),
            ..*set
        });
        let moment = Story {
            now: self.now,
            moved: self.moved,
            game: self.game.clone(),
            screen: self.screen.clone(),
            crowd: self.crowd.clone(),
            way: self.way.clone(),
            sets: sets.collect(),
            ahead: self.ahead,
            hell: self.hell,
            reached: self.reached.clone(),
            hero: self.hero.clone(),
            eye: self.eye,
            ..Story::default()
        };
        let mut moment = self.still.as_deref().cloned().unwrap_or(moment);
        moment.now = self.now;
        let leg = self.leg();
        // A game that is gone back to comes to later legs anew.
        self.moments.resize_with(leg + 1, Vec::new);
        let moments = &mut self.moments[leg];
        moments.push(moment);
        moments.retain(|moment| moment.now > self.now - KEPT);
    }

    fn set(&mut self, id: u64) -> Option<&mut Set> {
        self.sets.iter_mut().rev().find(|s| s.id == id)
    }

    fn stayed(&self, (set, i): Who) -> bool {
        let set = self.sets.iter().rev().find(|s| s.id == set);
        set.and_then(|s| s.copies.get(i))
            .is_some_and(|c| c.stayed && c.stand.level == self.game.level)
    }

    fn copy(&mut self, (set, i): Who) -> Option<&mut Copy> {
        self.set(set)?.copies.get_mut(i)
    }

    /// The set of the game's own that tells the most of what goes on: the largest that plays, or else the last.
    pub fn focus(&self) -> Option<&Set> {
        let told = || self.sets.iter().filter(|s| s.why != "count" && !s.aside);
        if self.won.is_some() {
            return told().rev().find(|s| s.count(Fate::Kept) > 0);
        }
        let busy = told().filter(|s| s.ended.is_none() && s.count(Fate::Playing) > 0);
        busy.max_by_key(|s| (s.copies.len(), s.id))
            .or_else(|| told().next_back())
    }

    /// The copies that play, or did a moment ago: most sets are over before anybody could read their number. With each comes whether
    /// it is on the game's own map. After a win none does.
    pub fn at_play(&self) -> impl Iterator<Item = bool> {
        let short = |s: &Set| s.ended.is_some_and(|t| self.now - t < 0.3);
        let sets = self
            .sets
            .iter()
            .filter(move |s| self.won.is_none() && (s.ended.is_none() || short(s)));
        sets.flat_map(move |s| {
            let plays = move |c: &&Copy| c.fate == Fate::Playing || short(s) && c.screen.is_some();
            let here = |c: &Copy| !s.aside && c.stayed && c.stand.level == self.game.level;
            s.copies.iter().filter(plays).map(here)
        })
    }

    /// Whether the game stands still while its copies play.
    pub fn waits(&self) -> bool {
        self.won.is_none() && self.now - self.moved > 0.8
    }

    /// Moves on to `now`. A wish stands for a while: they come faster than anybody reads.
    pub fn tick(&mut self, now: f64) {
        const READ: f64 = 0.6;
        let passed = (now - self.ticked).max(0.0);
        (self.now, self.ticked) = (now, now);
        self.listen();
        if self.won.is_none() {
            self.ahead = self.look_ahead();
        }
        self.glide(passed);
        if self.won.is_none() {
            self.keep();
        }
        if now - self.told.2 > READ && self.told.0 != self.wish {
            let got = self.wishes.last().map(|(w, _)| w.clone()).unwrap_or_default();
            self.told = (self.wish.clone(), got, now);
        }
    }

    /// Follows what is tried. A new thing is said once the last was read, however fast the sets come.
    fn listen(&mut self) {
        const READ: f64 = 1.3;
        const FAILED: f64 = 1.0;
        if let Some(won) = self.won {
            self.said = Some((words::WON, won));
            return;
        }
        if let Some(at) = self.restored.last().copied().filter(|at| self.now - at < FAILED) {
            self.said = Some((words::RESTORED, at));
            return;
        }
        if !self.hero.rules.copies {
            let leg = &self.legs()[self.leg()];
            self.said.get_or_insert(((leg.says, ""), self.now)).0 = (leg.says, "");
            return;
        }
        let Some(set) = self.focus() else { return };
        // Only its first keys tell a fountain from a throne.
        if set.why == "fish" && set.keys.is_empty() {
            return;
        }
        let new = words::told(set, self);
        // The great moments are short.
        let great = !matches!(set.why, "fight" | "fish" | "armor" | "dig" | "jump") && !set.why.starts_with("a ");
        // Nor does what was said stand for long once a goal is reached: it was about the way there.
        let brief = |since: f64| great || self.reached.iter().any(|(_, at)| *at > since);
        let read = |since: f64| if brief(since) { READ / 3.0 } else { READ };
        if self
            .said
            .is_none_or(|(said, since)| said.0 != new.0 && self.now - since > read(since))
        {
            self.said = Some((new, self.now));
        }
    }

    pub fn take(&mut self, at: f64, event: Event) {
        if self.over().is_some() {
            if self.won.is_some() && matches!(event, Event::Won) {
                self.took = Some(at);
            }
            return;
        }
        self.now = self.now.max(at);
        match event {
            Event::Goals { game, reached } => {
                // The goals of a game that is over stand till the next one tells of its own.
                for lost in std::mem::take(&mut self.ended) {
                    self.goals.remove(&lost);
                }
                // A game that comes with goals has them from the one it was copied of.
                let copied = self.goals.insert(game, reached).is_none();
                self.count_goals(at, copied);
            }
            Event::Restored => {
                self.restored.push(at);
                self.fell = None;
            }
            Event::Fell(how) => self.fell = Some(how),
            Event::Over(why) => self.lost = Some((at, why)),
            Event::Lost(game) => self.ended.push(game),
            Event::Set { set, why, count, line } => self.begin(at, set, why, count, line),
            Event::Beside { line, stand } => {
                self.learn(&stand);
                let low = Some((stand.hp, stand.hp_max, stand.depth, stand.level)).filter(|l| l.1 > 0);
                let way = self.other(line);
                step(&mut way.trail, at, stand.depth);
                way.track.extend(stand.at.map(|(x, y)| (at, stand.depth, x, y)));
                way.lowest = lower(way.lowest, low);
            }
            Event::Played {
                who: None,
                line,
                stand,
                screen,
                walked,
                ..
            } => {
                self.learn(&stand);
                self.follow(line);
                step(&mut self.trail, at, stand.depth);
                self.lowest = lower(
                    self.lowest,
                    Some((stand.hp, stand.hp_max, stand.depth, stand.level)).filter(|l| l.1 > 0),
                );
                if let Some((x, y)) = stand.at {
                    if self.game.level == stand.level {
                        self.track.extend(walked.iter().map(|(x, y)| (at, stand.depth, *x, *y)));
                    }
                    self.track.push((at, stand.depth, x, y));
                    self.floor(at, true, &stand, &screen);
                }
                if stand.level != self.game.level || self.crowd.is_empty() {
                    self.crowd = vec![Trace::default(); COLS * ROWS];
                    self.way.0.clear();
                }
                if !self.hero.rules.copies && walked.len() > 1 && stand.level == self.game.level {
                    // With no copies that lead the way, it is the hero's own that is lit.
                    self.way = (walked, at);
                }
                self.fell = None;
                // A menu over the map comes and goes too fast to be read, and hides where it is.
                if stand.at.is_some() || self.screen.is_none() {
                    self.screen = Some(screen);
                }
                let at_all = stand.at.or(self.game.at.filter(|_| stand.level == self.game.level));
                (self.game, self.moved) = (Stand { at: at_all, ..stand }, at);
            }
            Event::Played {
                who: Some(who),
                stand,
                screen,
                keys,
                walked,
                ..
            } => {
                self.learn(&stand);
                if let Some(set) = self.set(who.0).filter(|s| s.keys.is_empty()) {
                    set.keys = keys;
                }
                let Some(copy) = self.copy(who) else { return };
                let begins = copy.fate == Fate::Waiting;
                if begins {
                    (copy.fate, copy.since) = (Fate::Playing, at);
                }
                step(&mut copy.trail, at, stand.depth);
                if copy.stand.level == stand.level {
                    copy.track.extend(walked.iter().map(|(x, y)| (at, stand.depth, *x, *y)));
                }
                copy.track.extend(stand.at.map(|(x, y)| (at, stand.depth, x, y)));
                copy.lowest = lower(
                    copy.lowest,
                    Some((stand.hp, stand.hp_max, stand.depth, stand.level)).filter(|l| l.1 > 0),
                );
                copy.stayed &= stand.level == copy.stand.level;
                let fresh = if copy.stayed { &walked[..] } else { &[] };
                copy.walked.extend(fresh);
                let map = stand.at.map(|_| (stand.clone(), screen.clone()));
                // A menu over the map shows nothing of where it is.
                if stand.at.is_some() || copy.screen.is_none() {
                    copy.screen = Some(screen);
                }
                copy.stand = Stand {
                    at: stand.at.or(copy.stand.at),
                    ..stand
                };
                if let Some(set) = self.sets.iter().rev().find(|s| s.id == who.0) {
                    if let (Some(life), Some(copy)) = (self.lives.get_mut(set.first + who.1), set.copies.get(who.1)) {
                        life.played(at, begins, &copy.trail);
                    }
                    if let Some((stand, screen)) = map.filter(|_| !set.aside) {
                        self.floor(at, false, &stand, &screen);
                    }
                }
                let shared = self.set(who.0).is_some_and(|s| !s.aside) && self.stayed(who);
                for (x, y) in walked.into_iter().filter(|(_, y)| shared && (1..22).contains(y)) {
                    if let Some(trace) = self.crowd.get_mut(usize::from(y) * COLS + usize::from(x)) {
                        (trace.steps, trace.last) = (trace.steps + 1, at);
                    }
                }
            }
            Event::Died { who, cause } => {
                if !self.end(at, who, Fate::Died) {
                    return;
                }
                self.died += 1;
                let own = self.set(who.0).is_some_and(|s| !s.aside) && self.stayed(who);
                if let Some((x, y)) = self.copy(who).and_then(|c| c.stand.at).filter(|_| own)
                    && let Some(trace) = self.crowd.get_mut(usize::from(y) * COLS + usize::from(x))
                {
                    trace.died = at;
                }
                if !cause.is_empty() {
                    self.copy(who).into_iter().for_each(|c| c.cause.clone_from(&cause));
                    match self.causes.iter_mut().find(|(c, _)| *c == cause) {
                        Some((_, n)) => *n += 1,
                        None => self.causes.push((cause.clone(), 1)),
                    }
                    self.killer = Some((cause, at));
                }
            }
            Event::Back(who) => drop(self.end(at, who, Fate::Back)),
            Event::Dropped(who) => drop(self.end(at, who, Fate::Dropped)),
            Event::Kept(who) => {
                self.kept += usize::from(self.set(who.0).is_some_and(|s| !s.aside));
                self.end(at, who, Fate::Kept);
                let kept = self
                    .set(who.0)
                    .map(|s| (s.aside, s.line, s.copies.get(who.1).and_then(|c| c.lowest)));
                if let Some((true, line, low)) = kept {
                    let way = self.other(line);
                    way.lowest = lower(way.lowest, low);
                }
                if let Some(copy) = self.set(who.0).filter(|s| !s.aside).and_then(|s| s.copies.get(who.1)) {
                    let (low, stayed, track) = (copy.lowest, copy.stayed, copy.track.clone());
                    let walked = if stayed { copy.walked.clone() } else { Vec::new() };
                    self.lowest = lower(self.lowest, low);
                    self.way = (walked, at);
                    self.track.extend(track);
                }
                self.set(who.0).into_iter().for_each(|s| s.ended = s.ended.or(Some(at)));
            }
            Event::Worn(things) => {
                self.dress(at, &things);
                let since = |t: &Thing| self.worn.iter().find(|(w, _)| w == t).map_or(at, |(_, since)| *since);
                self.worn = things
                    .into_iter()
                    .map(|t| (since(&t), t))
                    .map(|(since, t)| (t, since))
                    .collect();
            }
            Event::Wants { next, list } => (self.wish, self.wants) = (next, list),
            Event::Wished(wish) => self.wishes.push((wish, at)),
            Event::Without(conducts) => self.without = conducts,
            Event::Won => self.won = Some(at),
        }
    }

    /// Remembers the map of a level. What the game itself saw of one stands, however many copies come by.
    fn floor(&mut self, at: f64, own: bool, stand: &Stand, screen: &Screen) {
        let known = self.floors.get(&stand.depth);
        if known.is_some_and(|f| f.own && !own && (f.level != stand.level || f.level == self.game.level)) {
            return;
        }
        let mut cells = Box::new([Glyph::default(); COLS * MAP]);
        let map = screen[1..=MAP].iter().flatten();
        cells.iter_mut().zip(map).for_each(|(to, glyph)| *to = *glyph);
        let own = own || known.is_some_and(|f| f.own);
        let level = stand.level;
        let since = known.filter(|f| f.level == level).map_or(at, |f| f.since);
        self.floors.insert(
            stand.depth,
            Floor {
                cells,
                own,
                since,
                level,
            },
        );
    }

    /// What is known of a line that is not shown. A new one is a copy of the one that is.
    fn other(&mut self, line: u64) -> &mut Way {
        let same = || Way {
            trail: self.trail.clone(),
            track: self.track.clone(),
            lowest: self.lowest,
        };
        self.beside.entry(line).or_insert_with(same)
    }

    /// Goes over to another line, with the way it went itself.
    fn follow(&mut self, line: u64) {
        if self.line == Some(line) {
            return;
        }
        if let Some(was) = self.line {
            let way = self.other(line).clone();
            self.beside.remove(&line);
            let old = Way {
                trail: std::mem::replace(&mut self.trail, way.trail),
                track: std::mem::replace(&mut self.track, way.track),
                lowest: std::mem::replace(&mut self.lowest, way.lowest),
            };
            self.beside.insert(was, old);
            // No more than eight games play at once, and those with the lowest numbers were lost longest ago.
            while self.beside.len() > 8 {
                self.beside.pop_first();
            }
        }
        self.line = Some(line);
        self.sets.iter_mut().for_each(|s| s.aside = s.line != line);
    }

    fn begin(&mut self, at: f64, id: u64, why: &'static str, count: usize, line: u64) {
        // Its copies are made in parts, and each says it.
        if count == 0 || self.set(id).is_some() {
            return;
        }
        self.made += count;
        let copy = Copy {
            fate: Fate::Waiting,
            since: at,
            stand: self.game.clone(),
            screen: None,
            trail: vec![(at, self.game.depth)],
            track: self
                .game
                .at
                .map(|(x, y)| (at, self.game.depth, x, y))
                .into_iter()
                .collect(),
            stayed: true,
            walked: Vec::new(),
            lowest: None,
            from: self.game.turn,
            cause: String::new(),
        };
        let copies = vec![copy; count];
        let first = self.lives.len();
        let from = self.game.depth;
        self.lives.extend((0..count).map(|i| Life {
            i,
            of: count,
            fate: Fate::Waiting,
            played: false,
            from,
            born: at,
            end: at,
            trail: Vec::new(),
        }));
        self.sets.push_back(Set {
            id,
            why,
            line,
            aside: self.line.is_some_and(|own| own != line),
            keys: String::new(),
            ended: None,
            copies,
            first,
        });
        if self.sets.len() > SETS
            && let Some(old) = self.sets.pop_front()
        {
            let left = old
                .copies
                .into_iter()
                .filter(|c| c.trail.iter().any(|(_, d)| *d != c.trail[0].1));
            self.paths.extend(left.map(|c| (c.trail, c.since, c.fate)));
        }
    }

    /// Says what became of a copy, once: one that died stays dead when it is let go of.
    fn end(&mut self, at: f64, who: Who, fate: Fate) -> bool {
        let Some(set) = self.sets.iter_mut().rev().find(|s| s.id == who.0) else {
            return false;
        };
        let Some(copy) = set.copies.get_mut(who.1) else {
            return false;
        };
        let over = match copy.fate {
            Fate::Waiting | Fate::Playing => false,
            Fate::Back => fate == Fate::Dropped,
            Fate::Died | Fate::Dropped | Fate::Kept => fate != Fate::Kept,
        };
        if over {
            return false;
        }
        let played = matches!(copy.fate, Fate::Waiting | Fate::Playing);
        if played {
            self.turns += (copy.stand.turn - copy.from).max(0);
        }
        if let Some(life) = self.lives.get_mut(set.first + who.1) {
            life.fate = fate;
            life.end = if played { at } else { life.end };
        }
        (copy.fate, copy.since) = (fate, at);
        if set.count(Fate::Waiting) + set.count(Fate::Playing) == 0 {
            set.ended.get_or_insert(at);
        }
        true
    }

    fn count_goals(&mut self, at: f64, copied: bool) {
        let has = |goal: &String| self.goals.values().any(|goals| goals.contains(goal));
        self.reached.retain(|(goal, _)| has(goal));
        for goal in self.goals.values().flatten() {
            if !self.reached.iter().any(|(reached, _)| reached == goal) {
                let since = self.when.entry(goal.clone()).or_insert(at);
                if !copied {
                    *since = at;
                }
                self.reached.push((goal.clone(), *since));
            }
        }
    }
}
