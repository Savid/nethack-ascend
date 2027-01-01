//! The Castle, for the wand of wishing in one of its four towers (`dat/castle.lua`). The hero comes to the bank before the
//! drawbridge. It lets the bridge down by its tune, found as in Mastermind, or by a wand of opening, or breaks it with a wand of
//! striking and wades the one square of moat it hung over. Then it goes through the throne room to the towers' halls.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::live::{LOWEST, linger, shifted, stretch};
use super::loot::blade;
use super::{brawl, delve, flee, ink, jump, loot, shape, shots, tower, trek};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind};
use crate::geom::{Branch, Dir, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::stock;
use crate::map::route::{Reach, Way, route};
use crate::map::{Door, Level, Terrain, Trap, TrapKind};
use crate::moves::{heal, mend, take_portal, walk, walk_to, walk_until};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::state::{Form, Item, Pack, State, Worn};
use crate::text::{Conditions, Load};

/// What it did about the drawbridge.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bridge {
    /// The notes it played, with how many gears turned and tumblers clicked.
    played: Vec<([u8; 5], usize, usize)>,
    pub tune: Option<[u8; 5]>,
    /// The column it came to the level at.
    from: Option<u8>,
    /// It is broken down.
    pub gone: bool,
    /// It was seen let down.
    down: bool,
    /// The wands zapped at it in vain.
    vain: Vec<u32>,
    /// Spells cast at it.
    #[serde(default)]
    casts: u8,
    /// The wand out of its chest.
    pub wand: Option<u32>,
    /// Its letter in the pack.
    #[serde(default)]
    pub letter: Option<char>,
    /// What other wands lay with it, of which one may be the Castle's in its place.
    #[serde(default)]
    pub others: Vec<u32>,
    /// The wands that it came to the level with.
    #[serde(default)]
    pub brought: Vec<u32>,
    /// Those that came to it there otherwise, of which it has zapped each once.
    #[serde(default)]
    pub guessed: Vec<u32>,
    /// Whether this copy has worked at its chest, which it found shut or full.
    #[serde(skip)]
    pub pried: bool,
    /// Its chest was found open and empty, and nothing else in that tower holds the wand.
    #[serde(default)]
    pub robbed: bool,
    /// It has gone back for that wand once, with one in its pack that was none.
    #[serde(default)]
    pub missed: bool,
    /// It has no charge left, so the one wish still in it is the last, which is wrested.
    #[serde(default)]
    pub dry: bool,
    /// The towers whose chest is not there, by [`GOALS`].
    empty: Vec<usize>,
    /// Stretches of the way in.
    pub tries: u16,
    /// Those in a row that killed nobody, since the tune is known.
    quiet: u8,
}

/// Squares by the Castle's own map: its columns from the bank inwards.
const SPAN: (i16, i16) = (5, 8);
/// Where the hero plays its tune: beside the bridge, and out of the line of all that shoots and zaps through the gate. From straight
/// before it a soldier's wand of striking broke the bridge in every third game.
const BANK: (i16, i16) = (4, 7);
/// Where it lays down what weighs on it: on the bank, off the way from the bridge to where it plays, and out of the reach of what swims.
const CACHE: (i16, i16) = (0, 8);
/// The turns it is at the Castle before it breaks the bridge after all.
const PATIENCE: i64 = 6000;
/// Spells it casts at the bridge before it gives that up: in an iron helmet and iron shoes most of a Wizard's fail.
const CASTS: u8 = 60;
/// Where it goes in there: the four towers, of which one has the wand's chest, then the trap doors to the Valley.
const GOALS: [(i16, i16); 9] = [
    (4, 2),
    (4, 14),
    (58, 2),
    (58, 14),
    (40, 8),
    (44, 8),
    (48, 8),
    (52, 8),
    (55, 8),
];
/// The doors from the throne room to the ways to the towers.
const LOCKED: [(i16, i16); 2] = [(32, 4), (32, 12)];
/// How many of them are towers.
const TOWERS: usize = 4;

/// How the Castle lies: its bridge, and whether it is turned over.
#[derive(Clone, Copy, Debug)]
struct Castle {
    span: Square,
    turned: bool,
}

/// How many that come at the hero within the walls are more than it fights there.
const CROWD: usize = 3;
/// Sets of copies in a row that found nobody left to crush, after which it goes in.
const QUIET: u8 = 2;

impl Bridge {
    /// Whether the bridge is its weapon still: it knows the tune, and some come out yet.
    fn grinds(&self) -> bool {
        self.tune.is_some() && !self.gone && self.quiet < QUIET
    }

    /// Whether none of the towers has the chest, by what was seen: it broke, or somebody was wrong.
    pub fn nowhere(&self) -> bool {
        (0..TOWERS).all(|t| self.empty.contains(&t))
    }
}

impl Castle {
    fn at(self, (x, y): (i16, i16)) -> Square {
        let dx = if self.turned { SPAN.0 - x } else { x - SPAN.0 };
        let (x, y) = (i16::from(self.span.x) + dx, i16::from(self.span.y) + y - SPAN.1);
        Square::on_map(x, y).unwrap_or(self.span)
    }

    /// The part of the Castle that a square lies in, for the log.
    fn part(self, q: Square) -> &'static str {
        let dx = i16::from(q.x) - i16::from(self.span.x);
        let x = SPAN.0 + if self.turned { -dx } else { dx };
        let y = i16::from(q.y) - i16::from(self.span.y) + SPAN.1;
        match (x, y) {
            (..=4, 5..=11) => "bank",
            (2..=6 | 56..=60, 1..=3 | 13..=15) => "tower",
            (_, 3 | 13) => "corridor",
            (5..=14, _) => "hall",
            (15..=26, _) => "way",
            (27..=38, _) => "throne",
            _ => "beyond",
        }
    }

    /// Whether a square is within its walls. The two towers by the bridge stand out past its gate, on the bank's side of that.
    fn holds(self, q: Square) -> bool {
        let dx = i16::from(q.x) - i16::from(self.span.x);
        let x = SPAN.0 + if self.turned { -dx } else { dx };
        let y = i16::from(q.y) - i16::from(self.span.y) + SPAN.1;
        x >= 6 || x >= 1 && (matches!(y, 1..=4 | 12..=15))
    }

    /// Whether a square lies on one of the two strips of floor between the moat and the edge of the level, which no way leads off.
    fn cuts_off(self, q: Square) -> bool {
        let dx = i16::from(q.x) - i16::from(self.span.x);
        let x = SPAN.0 + if self.turned { -dx } else { dx };
        let y = i16::from(q.y) - i16::from(self.span.y) + SPAN.1;
        (9..=53).contains(&x) && matches!(y, 0 | 16)
    }

    fn inward(self) -> Dir {
        if self.turned { Dir::H } else { Dir::L }
    }
}

impl State {
    /// The wand of wishing out of the Castle's chest, and no other.
    pub fn granter(&self) -> Option<&Item> {
        self.pack.find(|i| self.found.bridge.wand == Some(i.id))
    }

    /// Knows the Castle's wand again by its letter where that has another number from one call to the next. A Wizard had taken hers while blind, and it was
    /// a new thing once she saw it: she stormed the tower for 230 s with it in her pack.
    pub fn keeps_wand(&mut self, before: &State) {
        let Some(id) = self.found.bridge.wand else { return };
        let old = self.pack.items.iter().find(|i| i.id == id);
        let may = |i: &&Item| i.kind.class() == Class::Wand && (i.kind == Kind::WAN_WISHING || i.kind.is_unknown());
        let new = |i: &&Item| before.pack.items.iter().all(|b| b.id != i.id);
        let same = |i: &&Item| i.letter.is_some() && i.letter == self.found.bridge.letter;
        let now = old.or_else(|| self.pack.items.iter().find(|i| same(i) && may(i) && new(i)));
        let now = now.map(|i| (i.id, i.letter));
        // One that is gone is not whatever has its letter later.
        self.found.bridge.letter = now.and_then(|n| n.1);
        self.found.bridge.wand = now.map_or(Some(id), |n| Some(n.0));
    }

    /// Whether what it took for the Castle's wand is known to be another. A Barbarian zapped one of secret door detection empty for his wishes, and asked
    /// for it 12,189 times more.
    pub fn mistakes(&self) -> bool {
        self.granter()
            .is_some_and(|i| !i.kind.is_unknown() && i.kind != Kind::WAN_WISHING)
    }

    /// Whether a thing is a wand of wishing that is not the Castle's. One monster in some 15,000 leaves one in Gehennom as it dies (`mon.c`), and of the
    /// copies of a stretch the one it fell to was played on: a Monk had two wishes of it. So it counts for nothing where a copy is chosen or loot is
    /// weighed, and no copy zaps it.
    pub fn stray(&self, i: &Item) -> bool {
        i.kind == Kind::WAN_WISHING && self.found.bridge.wand != Some(i.id)
    }

    /// Whether a thing is such a wand that it may yet wish with: no shop's, and not known to be empty. It holds on to one. Of the heroes whose
    /// saves were looked through 28 had one in the pack past the Castle, and all but one of these had taken it up before they came there.
    pub fn windfall(&self, i: &Item) -> bool {
        self.ruleset.finds_gear && self.stray(i) && i.spe > 0 && !i.name.contains("unpaid")
    }

    /// The wand that takes the place of the Castle's once that one grants no more. Not before: the way to the Castle stays as it is, and so does all that is
    /// judged by whether its wand still has a wish in it.
    pub fn heir(&self) -> Option<&Item> {
        self.pack.find(|i| self.windfall(i)).filter(|_| self.grown_up())
    }

    /// Whether a wish it is asked for comes of a zap of any wand but the Castle's, which it may not have known for what it was.
    pub fn asked_by_stray(&self) -> bool {
        self.ruleset.finds_gear
            && stock::asked(self)
            && self.zapped().is_some_and(|id| self.found.bridge.wand != Some(id))
    }

    fn castle(&self) -> Option<Castle> {
        let level = self.level().filter(|l| l.special == "castle")?;
        // The bank it comes to is on the side of the drawbridge, whichever way the level lies.
        let spans = level.places("drawbridge");
        let span = spans
            .into_iter()
            .min_by_key(|q| q.x.abs_diff(self.found.bridge.from.unwrap_or(self.hero.at.x)))?;
        Some(Castle {
            span,
            turned: span.x > 40,
        })
    }

    /// Whether it stands on the Castle's level, and can tell how that lies.
    pub fn at_castle(&self) -> bool {
        self.castle().is_some()
    }

    /// The points of armor that it has on more than `from`, but where they weigh it down, less those that the best it holds for each part lost. Rust
    /// takes most of what it loses before the Valley here, and nine in ten of the copies that were played cost none.
    pub fn refits(&self, from: &State) -> i64 {
        let clad = if self.hero.load <= from.hero.load {
            self.clad() - from.clad()
        } else {
            0
        };
        clad.max(0) + (self.wardrobe() - from.wardrobe()).min(0)
    }

    /// Whether it climbed out of the moat on the wrong side. An arch-lich walks there under water, and three of 102 heroes stood there, one of them for
    /// 320 seconds: the wand's towers are as far from everywhere on it.
    pub fn behind_moat(&self) -> bool {
        self.castle().is_some_and(|c| c.cuts_off(self.hero.at)) && !self.hero.floats() && !self.burrows()
    }

    /// Whether it has begun to go for the wand: what it does about who comes at it is for [`enter`] to say then.
    pub fn sieges(&self) -> bool {
        let begun = |c| self.inside(c) || self.found.bridge.tune.is_some();
        self.granter().is_none() && self.castle().is_some_and(begun)
    }

    /// Whether it stands within the Castle's walls.
    pub fn within_castle(&self) -> bool {
        self.castle().is_some_and(|c| self.inside(c))
    }

    fn inside(&self, c: Castle) -> bool {
        c.holds(self.hero.at)
    }

    /// What it opens the drawbridge with: a wand that is one of opening or striking, or may be, and else an instrument.
    fn opener(&self) -> Option<Opener> {
        let b = &self.found.bridge;
        let wand = |rank: fn(&Item) -> bool| {
            let mut all = self
                .pack
                .items
                .iter()
                .filter(|i| i.kind.class() == Class::Wand && !b.vain.contains(&i.id) && !i.name.contains(":0)"));
            all.find(|i| rank(i) && i.spe != 0)
                .and_then(|i| Some(Opener::Wand(i.letter?, i.id)))
        };
        let empty = |kind: Kind| {
            let spent = self.pack.find(|i: &Item| i.spe == 0 && i.kind == kind)?;
            Some(Opener::Empty(spent.letter?))
        };
        let horn = self.pack.find(loot::plays);
        // A tune shuts the bridge again too.
        horn.and_then(|i| Some(Opener::Horn(i.letter?)))
            .or_else(|| wand(|i| i.kind == Kind::WAN_OPENING))
            .or_else(|| wand(|i| i.kind.is_unknown()))
            .or_else(|| empty(Kind::WAN_OPENING))
            .or_else(|| wand(|i| i.kind == Kind::WAN_STRIKING))
            .or_else(|| self.bolt().filter(|_| b.casts < CASTS).map(Opener::Spell))
            .or_else(|| empty(Kind::WAN_STRIKING))
    }

    /// Whether all it has for the bridge would break it.
    fn breaks(&self) -> bool {
        let force = |l: char| self.pack.letter(l).is_some_and(|i| i.kind == Kind::WAN_STRIKING);
        match self.opener() {
            Some(Opener::Spell(_)) => true,
            Some(Opener::Wand(l, _) | Opener::Empty(l)) => force(l),
            _ => false,
        }
    }
}

enum Opener {
    Wand(char, u32),
    /// Its last charge is still to be wrested from it.
    Empty(char),
    Horn(char),
    /// A bolt breaks the bridge as a wand of striking does, and a Wizard knows it from the start.
    Spell(char),
}

/// How many gears turn and tumblers click when `guess` is played to a bridge that opens to `tune` (`music.c`).
fn answer(guess: &[u8; 5], tune: &[u8; 5]) -> (usize, usize) {
    let mut matched = [false; 5];
    let (mut gears, mut tumblers) = (0, 0);
    for x in 0..5 {
        if guess[x] == tune[x] {
            gears += 1;
            matched[x] = true;
        } else if let Some(y) = (0..5).find(|y| !matched[*y] && guess[x] == tune[*y] && guess[*y] != tune[*y]) {
            tumblers += 1;
            matched[y] = true;
        }
    }
    (gears, tumblers)
}

/// The notes to play next: the first that fit all the answers so far.
fn guess(played: &[([u8; 5], usize, usize)]) -> Option<[u8; 5]> {
    if played.is_empty() {
        return Some(*b"AABBC");
    }
    let all = (0..7usize.pow(5)).map(|n| std::array::from_fn(|i| b'A' + (n / 7usize.pow(i as u32) % 7) as u8));
    all.into_iter().find(|t| {
        played
            .iter()
            .all(|(g, gears, tumblers)| answer(g, t) == (*gears, *tumblers))
    })
}

/// The number before a word in what was heard, 0 with no such word.
fn count(said: &str, word: &str) -> usize {
    let words: Vec<&str> = said.split_whitespace().collect();
    let at = words.windows(2).find(|w| w[1].starts_with(word));
    at.map_or(0, |w| if w[0] == "a" { 1 } else { w[0].parse().unwrap_or(0) })
}

fn moved(said: &str) -> bool {
    said.contains("drawbridge") || said.contains("chains rattling")
}

/// Plays on at the Castle. Says whether there was anything to do there.
pub async fn storm(g: &mut Game) -> Result<bool, Halt> {
    let Some(castle) = g.state.castle() else {
        return Ok(false);
    };
    // Once it was held there is no more to be had here, though it is dust.
    if g.state.reached.contains(&Goal::Wand) {
        return Ok(false);
    }
    if g.state.found.bridge.from.is_none() {
        let wands = g.state.pack.items.iter().filter(|i| i.kind.class() == Class::Wand);
        g.state.found.bridge.brought = wands.map(|i| i.id).collect();
    }
    g.state.found.bridge.from.get_or_insert(castle.span.x);
    // The last save on the bank is worth more, and has its paper dry.
    if g.state.behind_moat() {
        return Err(Stop::Fight.into());
    }
    // Whoever is here and can open it begins: the bridge kills for the hero, while the mazes above killed one that went back to grow.
    if g.state.gate(castle) == Gate::Up && !g.state.opens() {
        return Ok(false);
    }
    // The bridge is not broken while there is time to come by a tune: the army fills the gate behind it then, and the hero gets in no
    // more. Officers fall here too. Of 13 real heroes that came without an instrument 3 had a bugle in 8 minutes and 2 of them the
    // wand, and with the bridge broken 2 had a bugle and none the wand.
    let here = g.state.been(g.state.hero.place).turns;
    if g.state.gate(castle) == Gate::Up && g.state.breaks() && here < PATIENCE {
        return Ok(false);
    }
    // One of the wands it does not know may be of speed monster, or hide it from the court.
    if shape::veil(g).await? {
        return Ok(true);
    }
    enter(g, castle).await.map(|()| true)
}

/// How the way in stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gate {
    Up,
    /// The bridge is broken, and the hero on the bank.
    Broken,
    Open,
}

impl State {
    /// Whether it may come into the Castle: the bridge is down or broken, or it holds what may do that.
    pub fn opens(&self) -> bool {
        self.found.bridge.gone || self.found.bridge.down || self.opener().is_some()
    }

    /// Whether it can play the bridge's tune, which shuts it on the army again too. Of 45 real heroes at the Castle 17 of the 20 with an
    /// instrument had the wand later, and 2 of the 25 without: none of the 4 that had a wand of opening, nor of the 6 that could only break
    /// the bridge.
    pub fn plays(&self) -> bool {
        self.pack.find(loot::plays).is_some()
    }

    /// How many are up and near, but for those that a wall keeps off the hero, and those it only senses.
    fn crowd(&self) -> usize {
        self.foes_in(8)
            .filter(|m| m.species.is_some() && !self.spare(m))
            .count()
    }

    /// How far it has come with the Castle: who of its court and guard is dead, and what it knows of the bridge and the towers.
    pub fn siege(&self) -> i64 {
        let at = self.dungeon.special("castle");
        let killed = self.kills.iter().filter(|k| Some(k.at.place) == at).count() as i64;
        let b = &self.found.bridge;
        2 * killed.min(400) + 5 * i64::from(b.tune.is_some()) + 10 * b.empty.len() as i64
    }

    /// Whether nobody follows it out: it can shut the bridge, or there is none.
    fn leaves(&self, castle: Castle) -> bool {
        self.found.bridge.tune.is_some() || self.broken(castle)
    }

    /// Whether the bridge is broken down. Its gate stands open then, whoever did it, and nobody comes out over the moat.
    fn broken(&self, castle: Castle) -> bool {
        let gate = self.level().map(|l| l.terrain(castle.at((6, 8))));
        let span = self.level().map(|l| l.terrain(castle.span));
        let wet = matches!(span, Some(Terrain::Raised | Terrain::Water | Terrain::Ice));
        self.found.bridge.gone || wet && matches!(gate, Some(Terrain::Floor | Terrain::Door(_)))
    }

    fn gate(&self, castle: Castle) -> Gate {
        let span = self.level().map(|l| l.terrain(castle.span));
        // Raised, it looks like the moat, and like ice where a frost has blown over that.
        let wet = matches!(span, Some(Terrain::Raised | Terrain::Water | Terrain::Unseen));
        let ice = span == Some(Terrain::Ice);
        let gone = self.broken(castle);
        match () {
            _ if self.inside(castle) || !wet && !ice => Gate::Open,
            _ if gone && ice => Gate::Open,
            _ if gone => Gate::Broken,
            _ => Gate::Up,
        }
    }
}

/// Shuts the bridge by its tune, on whoever stands on it and before whoever is behind them. Says whether it did.
pub async fn shut(g: &mut Game) -> Result<bool, Halt> {
    let Some(castle) = g.state.castle() else {
        return Ok(false);
    };
    let near = g.state.hero.at.dist(castle.span) <= 1 && !g.state.inside(castle);
    let horn = g.state.pack.find(loot::plays).and_then(|i| i.letter);
    let (Some(horn), Some(tune)) = (horn, g.state.found.bridge.tune) else {
        return Ok(false);
    };
    if !near || g.state.gate(castle) != Gate::Open {
        return Ok(false);
    }
    let said = play(g, horn, tune).await?;
    Ok(moved(&said))
}

impl State {
    /// Whether the bridge is up between the hero and what is in there.
    pub fn shut_out(&self) -> bool {
        self.castle()
            .is_some_and(|c| !self.inside(c) && self.gate(c) == Gate::Up)
    }
}

/// Comes from anywhere above to the Valley, by the first of the trap doors at the far end of the Castle, or the next where that is none.
pub async fn fall(g: &mut Game) -> Result<(), Halt> {
    const DOORS: [i16; 5] = [40, 44, 48, 52, 55];
    // One that has not seen it goes down till it does: a Monk stood by the Quest's portal for minutes.
    let lies = |s: &State| s.dungeon.special("castle").map(|p| s.dungeon.depth(p));
    let depth = lies(&g.state).unwrap_or(i16::from(LOWEST));
    // A vault's portal took one there, where he stood for four minutes: back is by the one he stands before.
    if g.state.in_branch(Branch::Ludios) {
        return take_portal(g).await;
    }
    Box::pin(shape::mature(g, true)).await?;
    if leap(g, depth).await? {
        return Ok(());
    }
    if g.state.depth() != depth {
        // Off the isle it comes to at Medusa's leads nothing but a hole.
        let isle = g.state.level().is_some_and(Level::isles);
        if isle && g.state.bores() && delve::through(g).await? == delve::Ended::Through {
            return Ok(());
        }
        return walk_to(g, depth).await;
    }
    let castle = g.state.castle().ok_or_else(|| Stop::NoWay("the Castle".to_owned()))?;
    if g.state.spares_ink() {
        ink::purge(g).await?;
    }
    let from = g.state.hero.place;
    let (mut shut, mut dressed) = (0, false);
    for _ in 0..60 {
        let door = castle.at((DOORS[shut % DOORS.len()], 8));
        if g.state.hero.place != from {
            return Ok(());
        }
        match g.state.gate(castle) {
            // The bridge crushes for it whoever waits in there, as on its way to the wand.
            _ if g.state.plays() && g.state.hero.at != door => {
                // It fell into a part of the maze about the Castle that boulders shut: every copy stood still there.
                let (bank, at) = (castle.at(BANK), g.state.hero.at);
                let mut lost = !g.state.inside(castle) && !trek::near(&g.state, bank);
                if !lost {
                    enter(g, castle).await?;
                    lost = g.state.hero.at == at && at != bank && !g.state.inside(castle);
                }
                if lost && g.state.hero.place == from {
                    // This way through the maze takes a wand of digging too.
                    match walk(g, bank, "the drawbridge").await {
                        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => trek::over(g, bank).await?,
                        went => went?,
                    }
                }
                return if g.state.hero.place == from {
                    Err(Stop::Alone.into())
                } else {
                    Ok(())
                };
            }
            Gate::Up => open(g, castle).await?,
            _ => {
                // The first step onto a door that it does not know of takes it down.
                if !dressed && g.state.inside(castle) && !g.state.pressed(2) {
                    dressed = true;
                    loot::reads_up(g).await?;
                    loot::clothe(g).await?;
                }
                trek::fall(g, door).await?;
            }
        }
        if g.state.hero.at == door {
            // The dead of the Valley give it no time to put its armor on.
            loot::clothe(g).await?;
            if g.state.hero.place != from || g.state.hero.at != door {
                continue;
            }
            if g.state.chooses() && g.state.hero.form.is_none() {
                shape::turn(g, Form::Lich).await?;
            }
            // One that it knows of is stepped over till it is asked for.
            g.keys(">").await?;
            shut += usize::from(g.state.view.messages.iter().any(|m| m.contains("can't go down here")));
        }
    }
    Err(Stop::Stuck("the way to the Valley".to_owned()).into())
}

/// Leaps past Medusa and the Castle into the Valley, which is where a level teleport ends that is told of any depth below the Castle. The
/// last charge is kept for Vlad, but by a hero that is stuck on its way there. Says whether it did something for it.
async fn leap(g: &mut Game, depth: i16) -> Result<bool, Halt> {
    const BELOW: i16 = 60;
    const LONG: Duration = Duration::from_secs(90);
    let (here, now) = (g.state.hero.place, g.clock.now());
    let falls = g.state.found.falls.filter(|(at, ..)| *at == here);
    let (_, since, tried) = *g.state.found.falls.insert(falls.unwrap_or((here, now, false)));
    let s = &g.state;
    let (charges, long) = (s.pack.charges(Kind::WAN_POLYMORPH), now > since + LONG);
    let spare = s.depth() != depth && (charges > 1 || s.charges());
    if tried || g.copy || !(long || spare) {
        return Ok(false);
    }
    let empty = s.takes_charge(Kind::WAN_POLYMORPH, 0);
    if let Some(wand) = empty.filter(|_| charges == 0 && s.chooses() && s.charges()) {
        shape::charge(g, wand).await?;
    }
    if !g.state.leaps(BELOW) {
        return Ok(false);
    }
    Box::pin(loot::reads_up(g)).await?;
    let went = jump::leap(g, BELOW).await?;
    tracing::info!(went, long, charges, secs = (now - since).as_secs(), text = %g.state.progress().summary, "a leap to the Valley");
    g.state.found.falls = Some((here, since, !went));
    Ok(went)
}

/// Opens the drawbridge, or goes to where that is done from.
async fn open(g: &mut Game, castle: Castle) -> Result<(), Halt> {
    let by = g.state.opener().ok_or_else(|| Stop::NoWay("the Castle".to_owned()))?;
    // A zap reaches it from out of the eels' reach. A tune is heard on the squares beside it alone.
    let stand = castle.at(if !matches!(by, Opener::Horn(_)) { (1, 8) } else { BANK });
    if g.state.hero.at != stand {
        return stride(g, stand, "the drawbridge").await;
    }
    match by {
        Opener::Wand(letter, id) => {
            match g.keys(format!(r"z{letter}{}", castle.inward().key())).await {
                Err(Halt::Refused(_)) => {
                    g.state.found.bridge.vain.push(id);
                    return Ok(());
                }
                zapped => zapped?,
            }
            let said = g.state.view.messages.join(" ");
            g.state.found.bridge.gone |= said.contains("portcullis") || said.contains("collapses");
            g.state.found.bridge.down |= said.contains("coming down");
            g.state.found.bridge.vain.push(id);
        }
        Opener::Spell(letter) => {
            if !shots::cast(g, letter, castle.inward().key()).await? {
                return linger(g, 20).await;
            }
            let said = g.state.view.messages.join(" ");
            g.state.found.bridge.gone |= said.contains("portcullis") || said.contains("collapses");
            g.state.found.bridge.casts += 1;
        }
        Opener::Empty(letter) => {
            // One zap in 121 has one more (`zap.c` `zappable`), and what comes meanwhile keeps off the name in the dust.
            flee::ward(g).await?;
            let hp = g.state.hero.hp;
            for _ in 0..40 {
                g.keys(format!("z{letter}")).await?;
                if g.state.view.prompt.is_some() {
                    g.keys(castle.inward().key()).await?;
                    let said = g.state.view.messages.join(" ");
                    g.state.found.bridge.gone |= said.contains("portcullis") || said.contains("collapses");
                    g.state.found.bridge.down |= said.contains("coming down");
                    break;
                }
                if g.state.hero.hp < hp - 10 || g.state.pressed(1) && !g.state.warded() {
                    break;
                }
            }
        }
        Opener::Horn(letter) => {
            // Dazed it plays no notes, and deaf it hears no answer to them.
            let dazed = Conditions(Conditions::ASTRAY.0 | Conditions::HALLUCINATING.0);
            let tune = g.state.found.bridge.tune;
            if g.state.hero.is(dazed) || tune.is_none() && g.state.hero.is(Conditions::DEAF) {
                return g.play(Request::search(4)).await;
            }
            let Some(notes) = tune.or_else(|| guess(&g.state.found.bridge.played)) else {
                // One of the answers was none: it begins again.
                g.state.found.bridge.played.clear();
                return Ok(());
            };
            let said = play(g, letter, notes).await?;
            if moved(&said) {
                g.state.found.bridge.tune = Some(notes);
            } else if tune.is_none() && said.contains("strange sound") {
                // No gear and no tumbler is an answer too, but only to notes that were played (`music.c` `do_play_instrument`).
                let heard = (notes, count(&said, "gear"), count(&said, "tumbler"));
                g.state.found.bridge.played.push(heard);
            }
        }
    }
    Ok(())
}

/// Walks a stretch at a time, so that each is a moment to be judged by.
async fn stride(g: &mut Game, to: Square, what: &str) -> Result<(), Halt> {
    let (from, near) = (g.state.hero.at, 6);
    walk_until(g, to, what, |s| s.hero.at.dist(from) >= near).await
}

/// Plays five notes, and says what was heard.
async fn play(g: &mut Game, horn: char, notes: [u8; 5]) -> Result<String, Halt> {
    let tune = String::from_utf8_lossy(&notes).into_owned();
    g.keys(format!("a{horn}")).await?;
    let mut said = String::new();
    for _ in 0..4 {
        said.push_str(&g.state.view.messages.join(" "));
        said.push(' ');
        let asked = g.state.view.prompt.clone().unwrap_or_default();
        let keys = match () {
            _ if asked.contains("Improvise") => "n".to_owned(),
            _ if asked.contains("passtune") => "y".to_owned(),
            _ if asked.contains("What tune") => format!(r"{tune}\r"),
            _ => break,
        };
        g.keys(keys).await?;
    }
    said.push_str(&g.state.view.messages.join(" "));
    Ok(said)
}

/// The copies of a stretch of the way in, and how long they play.
const COPIES: usize = 64;
const LONGEST: Duration = Duration::from_secs(12);
/// Turns a copy goes on for at the most, and those it must have lived past the moment it is played up to.
const TURNS: i64 = 120;
const LIVED: i64 = 25;
/// The turns of a fight between two moments of a copy.
const BOUT: i64 = 3;
/// The steps of a copy with the wand in its pack, on its way out: a real hero took it with a captain beside it, and died there before it could
/// wish.
const HELD: usize = 12;
/// What a point of armor that a copy found on the bank and put on is worth, or one that rust took, where one killed is worth 25.
const ARMOR: i64 = 40;
/// What a scroll that its bodies and leaps hang on counts that the moat washed blank: whoever stands beside the bridge stands beside the water, and a
/// blow of something huge knocks it in, with all that it carries.
const WASHED: i64 = 50;
/// What it counts where a copy came to what kills in some turns whatever its HP, as slime does: a Samurai went on eight times as one that a green slime
/// had touched, with all of his HP.
pub const DOOMED: i64 = 1000;
/// The turns after which it blows its horn again.
const BLOWN: i64 = 15;

/// A moment of a copy: how good it was, how much of its log leads there, and what it knew of the bridge.
struct Moment {
    turn: i64,
    worth: i64,
    /// In hundredths of its HP.
    hp: i64,
    steps: usize,
    /// Whether its next step leads to the Valley, where no copy goes first.
    fell: bool,
    /// Whether the copy died after it.
    died: bool,
    bridge: Bridge,
    ate: i64,
    hasted: i64,
    left: BTreeSet<u16>,
}

/// Goes for the towers in copies, each for another, and plays what the best of them played, as far as it went well.
async fn enter(g: &mut Game, castle: Castle) -> Result<(), Halt> {
    // The game rests by itself: copies would only do the same, each for itself.
    if g.state.hero.below(75) && !g.state.inside(castle) {
        let shut = g.state.gate(castle) != Gate::Open || shut(g).await?;
        if shut && flee::shelter(g, 90).await? {
            tracing::info!(text = %g.state.progress().summary, "a rest at the Castle");
            return Ok(());
        }
    }
    if !g.state.pressed(2) && loot::feed(g).await? {
        return Ok(());
    }
    // None of the copies that run ever dresses.
    let shut_out = !g.state.inside(castle) && g.state.gate(castle) == Gate::Up;
    if shut_out && loot::dress(g).await? {
        return Ok(());
    }
    // Not before it knows the tune, which lets it out again. Those behind the gate, who are always near, keep it from nothing.
    let sets_out = shut_out && g.state.found.bridge.tune.is_some() && !g.state.reached.contains(&Goal::Wand);
    if sets_out && !g.state.met(4) && loot::lay_down(g, castle.at(CACHE)).await? {
        return Ok(());
    }
    let before = g.state.clone();
    // Once it had the wand it goes for the first trap door from either side.
    let all = if before.reached.contains(&Goal::Wand) {
        vec![TOWERS, GOALS.len() - 1]
    } else {
        (0..TOWERS).collect()
    };
    let towers: Vec<usize> = all
        .into_iter()
        .filter(|t| !before.found.bridge.empty.contains(t))
        .collect();
    if towers.is_empty() {
        // It is in one of them: what some copy told was wrong.
        g.state.found.bridge.empty.clear();
        return stretch(g).await;
    }
    let from = before.clone();
    // The bridge kills as well with half as many looking on, and a set is over twice as soon.
    let grinds = before.found.bridge.grinds() && !before.inside(castle) && !before.hero.below(75);
    let count = if grinds { COPIES / 2 } else { COPIES };
    let set = g.copies(count, "a way into the Castle", move |i, c| {
        let (from, tower) = (from.clone(), towers[i % towers.len()]);
        Box::pin(async move {
            c.copy = true;
            c.state.found.bridge.pried = false;
            // Each has dice of its own, for a turn in ten letters. With the same for every fourth copy each tower had one game of a set of 32, played
            // three times over: all but one of 40 heroes had the wand by a copy that runs.
            shifted(c, i).await?;
            const HOWS: [How; 8] = [
                How::Go,
                How::Run,
                How::Go,
                How::Hold,
                How::Run,
                How::Dance,
                How::Go,
                How::Run,
            ];
            // With the tune it lets them come a few at a time, till nobody comes.
            const TUNED: [How; 8] = [
                How::Crush,
                How::Run,
                How::Crush,
                How::Dance,
                How::Crush,
                How::Run,
                How::Crush,
                How::Run,
            ];
            let hows = if from.found.bridge.grinds() { TUNED } else { HOWS };
            let how = hows[i / 4 % hows.len()];
            Ok((tower, raid(c, castle, tower, how, i, &from).await))
        })
    });
    // What one of them found counts for all, whatever became of it.
    let (mut empty, mut broke, mut tune) = (Vec::new(), Vec::new(), before.found.bridge.tune);
    let (mut won, mut ends) = (Vec::new(), BTreeMap::<_, [usize; 2]>::new());
    let mut robbed = false;
    let judge = |t: &Tried<(usize, Option<Moment>)>| {
        empty.extend(t.state.found.bridge.empty.iter().copied());
        tune = tune.or(t.state.found.bridge.tune);
        robbed |= t.state.found.bridge.robbed;
        let has = t.state.granter().is_some();
        let above = !t.state.on_level(before.hero.place);
        let part = if above { "above" } else { castle.part(t.state.hero.at) };
        let died = !matches!(&t.out, Ok((_, Some(m))) if !m.died);
        let end = ends.entry(part).or_default();
        *end = [end[0] + 1, end[1] + usize::from(died)];
        won.extend(t.out.as_ref().ok().filter(|_| has).map(|(tower, _)| *tower));
        if t.state.found.bridge.gone && !before.found.bridge.gone {
            broke.extend(t.state.found.bridge.vain.last().copied());
        }
        match &t.out {
            Ok((tower, Some(m))) => {
                tracing::debug!(copy = t.index, tower, m.worth, m.turn, at = ?t.state.hero.at, turn = t.state.hero.turn, hp = t.state.hero.hp, "a try");
                if m.fell && m.hp >= 40 {
                    Verdict::Take
                } else {
                    Verdict::Worth(m.worth)
                }
            }
            _ => Verdict::Never,
        }
    };
    let best = set.within(LONGEST).best(judge).await;
    // Where one of them took the wand the chest stands, whatever another saw: its way was thrown away for that.
    empty.retain(|t| !won.contains(t));
    empty.sort_unstable();
    empty.dedup();
    tracing::debug!(?empty, "towers");
    g.state.found.bridge.empty.clone_from(&empty);
    g.state.found.bridge.tune = tune;
    // The next life takes it from a save in which it lies in there still.
    if robbed && won.is_empty() {
        g.state.found.bridge.robbed = true;
        tracing::info!(text = %g.state.progress().summary, "the Castle's wand is gone from its chest");
        return Ok(());
    }
    let Some(best) = best else {
        g.state.found.bridge.vain.extend(broke);
        return stretch(g).await;
    };
    let Ok((tower, Some(m))) = best.out else {
        return Err(Stop::Fight.into());
    };
    // It walked to a tower that has no chest: with that known they all set out again.
    if empty.contains(&tower) {
        return Ok(());
    }
    let mut log = best.log;
    log.truncate(m.steps);
    let same = g.replay(log).await?;
    // The very step that the copy fell by, on the same dice.
    if m.fell && same {
        return rush(g, castle, castle.at(GOALS[tower])).await;
    }
    if same {
        g.state.found.bridge = Bridge {
            empty,
            tune,
            ..m.bridge
        };
        g.state.found.ate = m.ate;
        g.state.found.hasted = m.hasted;
        g.state.found.left = m.left;
    }
    g.state.found.bridge.vain.extend(broke);
    g.state.found.bridge.tries += 1;
    // Stragglers come for ever.
    let killed = g.state.kills.len() >= before.kills.len() + 2;
    // Its court is up and after the hero, or a soldier that beats it: the bridge has work again. They walk slower than it does.
    let losing = g.state.hero.below(60) && g.state.crowd() > 0;
    let chased = g.state.inside(castle) && (losing || g.state.crowd() >= CROWD);
    let b = &mut g.state.found.bridge;
    b.quiet = if killed || chased || b.tune.is_none() || before.hero.below(85) {
        0
    } else {
        b.quiet + 1
    };
    let gate = g.state.gate(castle);
    let killed = g.state.kills.len();
    tracing::info!(killed, tower, won = won.len(), ?ends, m.worth, same, ?gate, copy = best.index, text = %g.state.progress().summary, at = ?g.state.hero.at, foes = %g.state.about(), "a way in");
    tracing::debug!(view = %g.state.view.text, left = left(&g.state, castle, castle.at(GOALS[tower])), "at the Castle");
    Ok(())
}

/// How far it is from the tower at `to`: the way there, and what is still to do before that.
fn left(s: &State, castle: Castle, to: Square) -> i64 {
    let digs = s.pack.all().any(|i| i.kind.digs());
    let way = Way {
        secrets: true,
        digs,
        ..s.way(&[])
    };
    /// What a way over trap doors is longer by.
    const OVER: u32 = 40;
    let reach = |to: Square| {
        let level = s.level();
        level
            .and_then(|l| {
                let over = || Some(Reach::of(&open_floor(l)?, s.hero.at, to, &way)? + OVER);
                Reach::of(l, s.hero.at, to, &way).or_else(over)
            })
            .map_or(150, |c| i64::from(c.min(150)))
    };
    match s.gate(castle) {
        Gate::Open => reach(to),
        Gate::Broken => 160 + reach(castle.at(BANK)),
        Gate::Up if s.found.bridge.tune.is_some() => 70 + reach(castle.at(BANK)),
        Gate::Up => 320 - 8 * s.found.bridge.played.len().min(12) as i64 + reach(castle.at(BANK)),
    }
}

/// The level with no trap doors on it, if it has some.
fn open_floor(level: &Level) -> Option<Level> {
    let door = |t: &Trap| t.kind == TrapKind::TrapDoor;
    let mut bare = level.traps.iter().any(door).then(|| level.clone())?;
    bare.traps.retain(|t| !door(t));
    Some(bare)
}

/// Steps over a trap door where all other ways to a tower are shut: one time in five a hero that knows of it does not fall (`trap.c` `dotrap`). They
/// lie in a corridor one square wide behind the throne room, and a Rogue stood among them for 5,000 turns, till hunger had her. Says whether it did
/// something. For copies alone.
async fn vault(c: &mut Game, castle: Castle, to: Square) -> Result<bool, Halt> {
    let s = &c.state;
    let way = Way {
        secrets: true,
        ..s.way(&[])
    };
    let Some(level) = s.level().filter(|_| s.inside(castle) && !s.hero.floats()) else {
        return Ok(false);
    };
    let shut = || route(level, s.hero.at, to, &way).is_none();
    let Some(path) = open_floor(level)
        .filter(|_| shut())
        .and_then(|l| route(&l, s.hero.at, to, &way))
    else {
        return Ok(false);
    };
    let falls = |q: Square| level.trap(q).is_some_and(|t| t.kind == TrapKind::TrapDoor);
    let Some(n) = path.iter().position(|(_, q)| falls(*q)) else {
        return Ok(false);
    };
    if n > 0 {
        return walk(c, path[n - 1].1, "a trap door").await.map(|()| true);
    }
    let stepped = async {
        c.keys(path[0].0.key()).await?;
        c.answer("Really step", "y").await.map(|_| ())
    };
    match stepped.await {
        // No copy goes to the Valley first.
        Err(Halt::Refused(_)) => Err(Stop::Stuck("a trap door".to_owned()).into()),
        done => done.map(|()| true),
    }
}

/// What a copy does once the way is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    Go,
    /// Fights what comes out on the stairs, where little can stand beside it.
    Hold,
    /// Goes up with what stands beside it there, beats that, rests, and comes back for more.
    Dance,
    /// Runs for the tower past all that would fight it.
    Run,
    /// Plays the tune again and again: the bridge kills who stands on it or in the gate, and the hero learns by it.
    Crush,
}

/// One copy's way to a tower, up to its best moment.
async fn raid(c: &mut Game, castle: Castle, tower: usize, how: How, index: usize, from: &State) -> Option<Moment> {
    let to = castle.at(GOALS[tower]);
    let place = c.state.hero.place;
    let mut moments: Vec<Moment> = Vec::new();
    let mut died = None;
    let mut held = 0;
    let mut blown = i64::MIN / 2;
    let (mut volleys, mut fired) = (0, i64::MIN / 2);
    let mut last_left = left(&c.state, castle, to);
    for n in 0..60 {
        // From here the game rests.
        let hurt = c.state.hero.below(60) && !c.state.inside(castle) && !c.state.pressed(1);
        if n > 0 && hurt && c.state.gate(castle) == Gate::Up {
            break;
        }
        let zaps = n < 4 && index % 3 == 1;
        // What swims there and what comes over keep off that name in the dust, all but soldiers, and the tune is played on behind it.
        let bold = |m: &Monster| m.defies_elbereth();
        let writes = !index.is_multiple_of(4)
            && c.state.hero.at == castle.at(BANK)
            && !c.state.here("Elbereth")
            && c.state.gate(castle) != Gate::Broken
            && c.state.pack.free_hand()
            && !c.state.foes_in(1).any(bold);
        let zapped = if zaps {
            flee::zap(c, index / 3 + n).await
        } else if index % 2 == 1 && c.state.hero.turn >= blown + BLOWN && c.state.pressed(2) {
            blown = c.state.hero.turn;
            flee::blow(c, false).await
        } else if writes {
            flee::write(c).await.map(|()| true)
        } else if volleys < 4 && c.state.hero.turn >= fired + 8 {
            let went = volley(c, castle).await;
            if matches!(went, Ok(true)) {
                (volleys, fired) = (volleys + 1, c.state.hero.turn);
            }
            went
        } else {
            Ok(false)
        };
        let flees = matches!(how, How::Dance | How::Hold) || index >= COPIES / 2 && how != How::Run;
        let done = match zapped {
            // Some of them get out of a fight within the walls that goes badly.
            Ok(false) if c.state.hero.below(60) && c.state.inside(castle) && flees && c.state.leaves(castle) => {
                retreat(c, castle).await
            }
            // A blow at a time, so that a fight has good moments before it goes badly.
            Ok(false)
                if how != How::Run
                    && c.state.foes_in(1).any(|m| !c.state.spare(m))
                    && !c.state.warded()
                    && !c.state.pinned() =>
            {
                brawl::bout(c, index / 4 * 4 + n % 4, BOUT).await
            }
            Ok(false) => {
                let rouses = index % 8 == 2 && c.state.hero.turn >= blown + 40;
                if rouses {
                    blown = c.state.hero.turn;
                }
                step(c, castle, tower, how, rouses).await
            }
            zapped => zapped.map(|_| ()),
        };
        let fell = tower >= TOWERS && (matches!(done, Err(Halt::Refused(Refusal::Fishes))) || c.state.in_gehennom());
        // It may not rest there, as beside a monster: then it fights.
        let done = match done {
            _ if fell => Ok(()),
            Err(Halt::Refused(_)) if c.state.pressed(1) && !c.state.warded() => brawl::bout(c, index + n, BOUT).await,
            Err(Halt::Refused(_)) => match flee::ward(c).await {
                Ok(false) => c.keys("ms").await,
                wrote => wrote.map(|_| ()),
            },
            done => done,
        };
        if index == 0 {
            tracing::debug!(n, ?how, turn = c.state.hero.turn, at = ?c.state.hero.at, done = ?done.as_ref().map_err(ToString::to_string), said = ?c.state.view.messages, text = %c.state.view.text.lines().next().unwrap_or(""), answered = ?c.state.view.answered, "a step");
        }
        // By a wand it did not know: the game knows then what that does, and leaves the bridge whole.
        if c.state.found.bridge.gone && !from.found.bridge.gone && !from.breaks() {
            break;
        }
        if let Err(Halt::Over(how_it_died)) = &done {
            tracing::debug!(index, n, ?how, turn = c.state.hero.turn, at = ?c.state.hero.at, by = ?how_it_died, about = %c.state.about(), "a death");
            died = Some(c.state.hero.turn);
            break;
        }
        // Up the stairs it rests, and comes back.
        let above = c.state.hero.place != place;
        if above && !fell && c.state.hero.place.branch == place.branch && c.state.hero.place.level + 1 == place.level {
            if let Err(Halt::Over(_)) = mend(c, 90).await {
                died = Some(c.state.hero.turn);
                break;
            }
        } else if above && !fell || matches!(done, Err(Halt::Lost(_) | Halt::Stopped(Stop::Lacks(_)))) {
            break;
        }
        let s = &c.state;
        let hp = 100 * i64::from(s.hero.hp) / i64::from(s.hero.hp_max.max(1));
        let hurt = 5 * (70 - hp).max(0) + 10 * (45 - hp).max(0);
        let turns = s.hero.turn - from.hero.turn;
        // With the wand it has nothing more to come to.
        let has = tower < TOWERS && s.granter().is_some() || fell;
        if !above {
            last_left = if has { 0 } else { left(s, castle, to) };
        }
        let kills = s.kills.len().saturating_sub(from.kills.len()) as i64;
        let there = has || !above && s.hero.at.dist(to) <= 1;
        moments.push(Moment {
            turn: s.hero.turn,
            hp,
            worth: 2 * s.grown() + 25 * kills + ARMOR * s.refits(from)
                - 4 * last_left
                - hurt
                - s.risk()
                - s.robbed_of(from)
                - WASHED * i64::from(s.soaked(from))
                - DOOMED * i64::from(s.hero.is(Conditions::DEADLY) && !from.hero.is(Conditions::DEADLY))
                - 12 * (10 - turns).max(0)
                - turns / 20
                - if s.starves() { 200 } else { 0 }
                + 20 * s.edge()
                + if there { 200 } else { 0 }
                + if has { 5000 } else { 0 }
                + if s.found.bridge.grinds() && s.shut_out() {
                    250
                } else {
                    0
                },
            steps: c.log().len(),
            fell,
            died: false,
            bridge: s.found.bridge.clone(),
            ate: s.found.ate,
            hasted: s.found.hasted,
            left: s.found.left.clone(),
        });
        let there = s.found.bridge.empty.contains(&tower);
        held += usize::from(has);
        if fell || above || there || held > HELD || turns > TURNS {
            break;
        }
        if let Err(why) = &done {
            tracing::debug!(index, ?how, %why, turns, at = ?c.state.hero.at, "a way that ends");
            break;
        }
    }
    // A moment soon before a death is a bad one, however good it looked.
    let last = died.map_or(i64::MAX, |end| end - LIVED);
    for m in moments.iter_mut().filter(|m| m.turn > last) {
        // One in good health may do better the next time.
        m.worth -= (1000 + 20 * (m.turn - last)) * (110 - m.hp) / 110;
    }
    for m in &mut moments {
        m.died = died.is_some();
    }
    // Steps that take no turn get nowhere: a Priest stood there for ever, and the same copy won 250 times.
    let went = |m: &Moment| m.turn > from.hero.turn || m.fell;
    moments.into_iter().filter(went).max_by_key(|m| m.worth)
}

async fn step(c: &mut Game, castle: Castle, tower: usize, how: How, rouses: bool) -> Result<(), Halt> {
    if tower < TOWERS && c.state.granter().is_some() {
        return match () {
            _ if c.state.inside(castle) && c.state.leaves(castle) => retreat(c, castle).await,
            _ if shut(c).await? || flee::shelter(c, 90).await? => Ok(()),
            _ => flee::stand(c).await.map(|_| ()),
        };
    }
    let to = castle.at(GOALS[tower]);
    // One that has just found the tune uses it.
    let grinds = c.state.found.bridge.grinds()
        || how == How::Run && !c.state.inside(castle) && c.state.found.bridge.tune.is_some();
    let how = if how == How::Go && grinds { How::Crush } else { how };
    // Whoever stands on the bridge or in its gate as it goes up is crushed, by the hero's doing.
    let due = [castle.span, castle.at((6, 8))]
        .iter()
        .any(|q| c.state.monster_at(*q).is_some_and(|m| !c.state.spare(m)));
    if grinds && due && shut(c).await? {
        return Ok(());
    }
    if how == How::Run && c.state.gate(castle) != Gate::Broken {
        return run(c, castle, tower).await;
    }
    let leads =
        grinds && how == How::Crush || matches!(how, How::Dance | How::Hold) && c.state.found.bridge.tune.is_some();
    let up = c.state.refuge();
    if how == How::Dance
        && up == Some(c.state.hero.at)
        && c.state.foes_in(1).next().is_some()
        && !c.state.inside(castle)
    {
        return c.keys("<").await;
    }
    // A blow would wipe out the name that holds them off.
    let warded = c.state.warded();
    if !warded && flee::stand(c).await? {
        return Ok(());
    }
    let hurt = c.state.hero.below(60) && !c.state.inside(castle);
    if hurt && c.state.gate(castle) == Gate::Open && shut(c).await? {
        return Ok(());
    }
    if (hurt || warded && c.state.hero.below(80)) && flee::shelter(c, 90).await? {
        return Ok(());
    }
    if loot::dress(c).await? || loot::feed(c).await? {
        return Ok(());
    }
    // Soldiers carry rations, and what they leave on the bank is all there is to eat here.
    let calm = !c.state.inside(castle) && c.state.gate(castle) == Gate::Up && !c.state.pressed(4);
    if calm && loot::gather(c).await? {
        return Ok(());
    }
    if c.state.hero.below(60) && !c.state.inside(castle) {
        // What swims by the bank is always near it. By the stairs it is out of its reach.
        let rest = up.unwrap_or_else(|| castle.at((1, 8)));
        if c.state.hero.at != rest {
            return stride(c, rest, "a place to rest").await;
        }
        return mend(c, 90).await;
    }
    if c.state.hero.below(50) && !c.state.pressed(4) {
        return mend(c, 85).await;
    }
    match c.state.gate(castle) {
        Gate::Up if c.state.hero.below(85) && !c.state.pressed(3) => return mend(c, 90).await,
        Gate::Up => return open(c, castle).await,
        Gate::Broken => {
            if !c.state.hero.at.beside(castle.span) {
                return stride(c, castle.at(BANK), "where the bridge hung").await;
            }
            wade(c, castle).await?;
            return Ok(());
        }
        Gate::Open if how == How::Dance && !c.state.inside(castle) => {
            let up = c.state.refuge();
            return match up {
                Some(up) if c.state.hero.at != up => walk(c, up, "the stairs up").await,
                _ => c.play(Request::search(4)).await,
            };
        }
        Gate::Open if how == How::Hold && !c.state.inside(castle) => {
            let up = c.state.refuge();
            return match up {
                Some(up) if c.state.hero.at != up => walk(c, up, "the stairs up").await,
                _ => c.play(Request::search(8)).await,
            };
        }
        // They follow it out, onto the bridge.
        Gate::Open if leads && c.state.inside(castle) => {
            return stride(c, castle.at(BANK), "the drawbridge").await;
        }
        Gate::Open if how == How::Crush && !c.state.inside(castle) => {
            let horn = c.state.pack.find(loot::plays).and_then(|i| i.letter);
            let by = castle.at(BANK);
            if let (Some(horn), Some(tune)) = (horn, c.state.found.bridge.tune) {
                if c.state.hero.at != by {
                    return walk(c, by, "the drawbridge").await;
                }
                // Those asleep in there come once something wakes them.
                if rouses && !c.state.pressed(6) && flee::blow(c, true).await? {
                    return Ok(());
                }
                return play(c, horn, tune).await.map(|_| ());
            }
        }
        Gate::Open => {}
    }
    if c.state.hero.at == to {
        return finish(c, tower, true).await;
    }
    if tower < TOWERS && vault(c, castle, to).await? {
        return Ok(());
    }
    stride(c, to, "the wand's tower").await
}

impl Pack {
    /// The letter of a wand whose zap opens a locked door. A wand of opening leaves it closed, and one of fire or cold comes back at the hero.
    fn splitter(&self) -> Option<char> {
        const ALL: [Kind; 3] = [Kind::WAN_STRIKING, Kind::WAN_DIGGING, Kind::WAN_OPENING];
        let holds = |k: &Kind| self.find(|i| i.kind == *k && i.spe > 0)?.letter;
        ALL.iter().find_map(holds)
    }
}

/// Zaps a wand that sleeps or harms all in its line through the open gate, where two stand in that. Says whether it did.
async fn volley(c: &mut Game, castle: Castle) -> Result<bool, Halt> {
    const RAYS: [Kind; 4] = [Kind::WAN_SLEEP, Kind::WAN_COLD, Kind::WAN_FIRE, Kind::WAN_LIGHTNING];
    let s = &c.state;
    let row = castle.span.y;
    if s.hero.at.y != row || s.inside(castle) && s.hero.at.dist(castle.span) > 12 || s.gate(castle) != Gate::Open {
        return Ok(false);
    }
    let ahead = castle.inward();
    let line = s
        .foes_in(9)
        .filter(|m| s.hero.at.toward(m.at) == Some(ahead) && m.at.y == row);
    let ray = |k: &Kind| s.pack.find(|i| i.kind == *k && i.spe > 0)?.letter;
    let Some(l) = RAYS.iter().find_map(ray).filter(|_| line.count() > 1) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    match c.keys(format!("z{l}{}", ahead.key())).await {
        Err(Halt::Refused(_)) => return Ok(false),
        zapped => zapped?,
    }
    Ok(c.state.hero.turn > turn)
}

/// Steps into the water where the bridge hung. Whoever falls in there crawls out on any free square beside it: one in four is the
/// gate, and the others are the bank.
async fn wade(c: &mut Game, castle: Castle) -> Result<(), Halt> {
    let Some(dir) = c.state.hero.at.toward(castle.span) else {
        return Ok(());
    };
    c.keys(format!("m{}", dir.key())).await?;
    if c.state.view.prompt.is_some() {
        c.keys("y").await?;
    }
    Ok(())
}

/// Gets out of the walls, past whoever strikes it: over the bridge, which it shuts, or through the water.
async fn retreat(c: &mut Game, castle: Castle) -> Result<(), Halt> {
    let broken = c.state.broken(castle);
    let to = castle.at(if broken { (6, 8) } else { BANK });
    match () {
        _ if c.state.hero.at != to => rush(c, castle, to).await,
        _ if broken => wade(c, castle).await,
        _ => shut(c).await.map(|_| ()),
    }
}

/// Whether a zap for speed pays now: before it lets the bridge down, or within the walls with some way to go. The run is some sixty steps.
fn hastens(s: &State, castle: Castle, to: Square) -> bool {
    /// The charges that are for the way up with the Amulet: some five levels of it.
    const KEPT: u32 = 4;
    let sets_out = s.hero.at == castle.at(BANK) && s.found.bridge.tune.is_some();
    let spare = s.pack.charges(Kind::WAN_SPEED_MONSTER) > KEPT;
    spare && (sets_out || s.inside(castle) && s.hero.at.dist(to) > 9)
}

/// Runs for a tower, some squares at a time: it strikes only what stands in its way.
async fn run(c: &mut Game, castle: Castle, tower: usize) -> Result<(), Halt> {
    let to = castle.at(GOALS[tower]);
    // A pick-axe is still in its hand from the last dig, and most classes have no skill at one.
    let near = c.state.inside(castle) || c.state.hero.at.dist(castle.span) <= 4;
    if near && c.state.foes_in(1).next().is_none() && flee::ready(c).await? {
        return Ok(());
    }
    if hastens(&c.state, castle, to) && shape::quicken(c).await? {
        return Ok(());
    }
    if c.state.gate(castle) == Gate::Up {
        return open(c, castle).await;
    }
    if c.state.hero.at == to {
        return finish(c, tower, false).await;
    }
    if tower < TOWERS && vault(c, castle, to).await? {
        return Ok(());
    }
    rush(c, castle, to).await
}

/// Goes some squares toward one, and strikes only what stands in its way.
async fn rush(c: &mut Game, castle: Castle, to: Square) -> Result<(), Halt> {
    let place = c.state.hero.place;
    let mut idle = 0;
    for _ in 0..6 {
        if c.state.hero.at == to {
            return Ok(());
        }
        if c.state.hurt() {
            match heal(c).await {
                Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
                healed => healed?,
            }
        }
        let s = &c.state;
        let way = Way {
            secrets: true,
            ..s.way(&[])
        };
        let path = s.level().and_then(|l| route(l, s.hero.at, to, &way));
        // Who stands in the gate may hide that it is open.
        let ahead = if s.hero.at.x == castle.span.x {
            None
        } else {
            s.hero.at.toward(castle.span)
        };
        let ahead = ahead.unwrap_or(castle.inward());
        let straight = s.hero.at.step(ahead, 1).filter(|_| !s.inside(castle));
        let (dir, next) = path
            .and_then(|p| p.first().copied())
            .or_else(|| straight.map(|q| (ahead, q)))
            .ok_or_else(|| Stop::NoWay("the wand's tower".to_owned()))?;
        let (at, turn) = (s.hero.at, s.hero.turn);
        let barred = s.view.messages.iter().any(|m| m.contains("is locked"))
            || s.level()
                .is_some_and(|l| l.terrain(next) == Terrain::Door(Door::Locked));
        // The ways out of the throne room to the towers are locked, always (`castle.lua`). A kick opens one two times in five for most, and never
        // under more than a burden, and most copies of a run died in that room. A wand's one zap opens it.
        let closed = s
            .level()
            .is_some_and(|l| l.terrain(next) == Terrain::Door(Door::Closed));
        let locked = barred || closed && LOCKED.iter().any(|d| castle.at(*d) == next);
        let vain = s.view.messages.iter().any(|m| m.contains("othing happens"));
        let burst = if locked && !vain && !s.hero.polymorphed {
            s.pack.splitter()
        } else {
            None
        };
        // Beyond the throne room's hidden door lie the trap doors, which is no way to a tower.
        let falls = GOALS[TOWERS..].iter().any(|d| castle.at(*d) == to);
        let hidden = falls && s.level().is_some_and(|l| l.terrain(next) == Terrain::SecretDoor);
        if s.monster_at(next).is_some() {
            c.keys(format!("F{}", dir.key())).await?;
        } else if hidden {
            // Heroes ran against the wall there for minutes.
            c.play(Request::search(5)).await?;
        } else if let Some(wand) = burst {
            c.keys(format!("z{wand}{}", dir.key())).await?;
        } else if barred {
            // Each blow at the lock takes a turn.
            c.keys(format!(r"\x04{}", dir.key())).await?;
        } else {
            c.keys(dir.key()).await?;
        }
        // It knows the trap doors from its way to the wand, and the game asks before a step into one.
        if next == to {
            c.answer("Really step", "y").await?;
        }
        if c.state.view.prompt.is_some() {
            c.keys(r"\e").await?;
        }
        if c.state.hero.place != place {
            return Ok(());
        }
        if (c.state.hero.at, c.state.hero.turn) == (at, turn) {
            idle += 1;
            if idle > 2 {
                return Err(Stop::Stuck("the run for the tower".to_owned()).into());
            }
        }
    }
    Ok(())
}

/// Drops what it can best do without till the pack has a letter for the wand and for what that grants. A real hero stood over the wand for
/// a quarter of an hour, with something at each of its 52 letters.
async fn make_room(g: &mut Game) -> Result<(), Halt> {
    const FULL: usize = 52;
    const FREE: usize = 3;
    for _ in 0..FREE {
        let s = &g.state;
        let lettered = |i: &&Item| i.letter.is_some_and(|l| l.is_ascii_alphabetic());
        if s.pack.items.iter().filter(lettered).count() + FREE <= FULL {
            break;
        }
        let best = s.weapon().map(|w| w.id);
        let spare = |i: &&Item| {
            let kept = i.on() || i.worn.has(Worn::WIELDED) || i.kind.digs() || loot::plays(i) || Some(i.id) == best;
            let kept = kept || s.windfall(i);
            !kept && i.kind.class() != Class::Food && i.contents.is_empty() && i.kind != Kind::UNICORN_HORN
        };
        let rank = |i: &&Item| match i.kind.class() {
            Class::Gem => 0,
            Class::Weapon | Class::Armor | Class::Spellbook => 1,
            Class::Scroll | Class::Potion if i.kind.is_unknown() => 2,
            Class::Wand if i.spe == 0 => 3,
            Class::Scroll | Class::Potion | Class::Tool => 4,
            _ => 5,
        };
        let all = s.pack.items.iter().filter(lettered).filter(spare);
        let Some(l) = all.min_by_key(rank).and_then(|i| i.letter) else {
            break;
        };
        g.keys(format!(r"d{l}\e")).await?;
    }
    Ok(())
}

/// Does what it came to a tower or a trap door for. Of a trap door that it knows it asks to fall.
async fn finish(g: &mut Game, tower: usize, fights: bool) -> Result<(), Halt> {
    if tower < TOWERS {
        unlock(g, tower, fights).await
    } else {
        g.keys(">").await
    }
}

/// What pries a lock open and does not bash it (`obj.h` `is_blade`).
const SHARP: [&str; 9] = [
    "sword", "katana", "tsurugi", "axe", "saber", "scimitar", "dagger", "knife", "athame",
];

/// Whether a kick may open the chest that a look underfoot tells of: it is not known to be open, and lies there alone. A kick goes to what lies on top
/// (`dokick.c` `kick_object`), and the wand that lay there flew to the far wall of the tower: a Valkyrie stood on its open chest for 553 s.
fn kicks_open(here: &str) -> bool {
    let shut = |l: &str| l.contains("chest") && !["empty", "broken", "unlocked"].iter().any(|w| l.contains(w));
    !piled(here) && here.lines().any(shut)
}

/// Whether a look or a word tells that the chest underfoot is empty. Of two a word may mean either, so the look has to tell it of each: a Samurai stood
/// for 499 s on one that she knew to be empty and one that held her wand.
pub(super) fn emptied(s: &State) -> bool {
    let empty = |l: &str| l.contains("empty") && l.contains("chest");
    let here = s.view.here.as_deref().unwrap_or_default();
    let chests: Vec<&str> = here.split(['\n', ';']).filter(|l| l.contains("chest")).collect();
    let told = || chests.len() < 2 && s.view.messages.iter().any(|m| empty(m));
    !chests.is_empty() && chests.iter().all(|l| empty(l)) || told()
}

/// What it answers where the game asks which container to tip over, as it does of two and more underfoot (`pickup.c` `choose_tip_container_menu`): a chest
/// or box that it does not know to be empty, a locked one last, or nothing where all are empty. The menu takes one key and no Enter, which would choose the
/// line that is marked, a thing in the pack. `None` where it asks something else.
pub(super) fn tips_over(menu: &[(char, String)]) -> Option<String> {
    if !menu.iter().any(|(_, n)| n.contains("something being carried")) {
        return None;
    }
    let locked = |n: &str| n.contains("locked") && !n.contains("unlocked");
    let boxes = menu
        .iter()
        .filter(|(_, n)| n.contains("chest") || n.contains("large box"));
    let full = boxes.filter(|(_, n)| !n.contains("empty"));
    let next = full.min_by_key(|(_, n)| locked(n));
    Some(next.map_or(r"\e".to_owned(), |(k, _)| k.to_string()))
}

/// Whether the look underfoot tells of more than one thing: of those it has the names alone, without the list's head.
fn piled(here: &str) -> bool {
    !here.is_empty() && !["You see here", "You feel here"].iter().any(|w| here.contains(w))
}

/// The keys that choose every wand in the list of what to pick up, and `more` of the lines in sight. Of a pile the list has several pages and shows one:
/// its own search marks the wands on all of them.
fn picks(more: &str) -> String {
    format!(r"{more}:wand\r\r")
}

/// Goes to what else lies in the tower of the chest at `from`, for a wand among it. Says whether it stands over one, or `None` where it could not see to
/// all of that.
async fn sweep(g: &mut Game, from: Square) -> Result<Option<bool>, Halt> {
    let Some(castle) = g.state.castle().filter(|_| !g.state.hero.is(Conditions::BLIND)) else {
        return Ok(None);
    };
    let s = &g.state;
    let within = |q: &Square| {
        let floor = s.level().is_some_and(|l| l.terrain(*q) == Terrain::Floor);
        *q != from && q.x.abs_diff(from.x) <= 4 && q.y.abs_diff(from.y) <= 1 && floor
    };
    let lying = s.found.things.keys().map(|cell| Square::of_cell(usize::from(*cell)));
    let mut all: Vec<Square> = lying.filter(within).collect();
    all.sort_by_key(|q| q.dist(from));
    // Who stands about may stand on it.
    let mut whole = s.foes_in(4).next().is_none();
    for q in all {
        match rush(g, castle, q).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
            went => went?,
        }
        if g.state.hero.at != q {
            whole = false;
            continue;
        }
        g.keys(":").await?;
        if g.state.here(" wand") {
            return Ok(Some(true));
        }
    }
    Ok(whole.then_some(false))
}

/// Takes up the wands underfoot, or tips the chest there over, and answers what that asks. Says whether the chest gave up what it held.
async fn takes(g: &mut Game, lies: bool) -> Result<bool, Halt> {
    if lies {
        make_room(g).await?;
    }
    let mut tipped = false;
    // Tipped over it gives up what it holds to one whose hands are not free too.
    g.keys(if lies { "," } else { r"#tip\r" }).await?;
    for _ in 0..8 {
        let asked = g.state.view.prompt.clone().unwrap_or_default();
        let menu: Vec<(char, String)> = g
            .state
            .view
            .menu()
            .into_iter()
            .map(|(k, n)| (k, n.to_owned()))
            .collect();
        let out = menu.iter().find(|(_, n)| n.contains("on the floor"));
        let kept = |n: &str| n.contains(" wand") || n.contains(" potion");
        let potions: String = menu
            .iter()
            .filter(|(_, n)| n.contains(" potion") && !n.contains("wand"))
            .map(|(k, _)| *k)
            .collect();
        let wand: String = menu.iter().filter(|(_, n)| kept(n)).map(|(k, _)| *k).collect();
        let keys = match out {
            _ if let Some(keys) = tips_over(&menu) => keys,
            _ if lies && !menu.is_empty() => picks(&potions),
            // It asks before it takes up what weighs a little more.
            _ if asked.contains("trouble lifting") && asked.contains(" wand") => "y".to_owned(),
            // That is all it asks, and one key more is a step off the chest: a hero with a bag in its pack took that step each time.
            Some((k, _)) => k.to_string(),
            None if !wand.is_empty() => format!(r"{wand}\r"),
            _ if !menu.is_empty() => r"A\r".to_owned(),
            _ if asked.contains("tip it") => "y".to_owned(),
            _ if asked.is_empty() => break,
            _ => r"\e".to_owned(),
        };
        tipped |= out.is_some();
        g.keys(keys).await?;
    }
    Ok(tipped)
}

/// Forces the chest underfoot and takes the wand out of it, or off the floor where the chest broke. Its look is new to the hero,
/// but there is no other in there.
async fn unlock(g: &mut Game, tower: usize, fights: bool) -> Result<(), Halt> {
    let held = |s: &State| -> Vec<u32> { s.pack.items.iter().map(|i| i.id).collect() };
    let mut had = held(&g.state);
    let (mut tipped, mut cleared, mut strays, mut kicked, mut zapped) = (false, false, Vec::new(), false, false);
    let place = g.state.hero.at;
    for n in 0..8 {
        if fights {
            flee::stand(g).await?;
        }
        if g.state.hero.at != place {
            return Ok(());
        }
        // Of many things the game names none till it is asked. Blind, it feels for them for a turn, and may see again by the answer.
        let blind = g.state.hero.is(Conditions::BLIND);
        g.keys(":").await?;
        let (shown, shut) = (g.state.here(" wand"), g.state.here("chest") && !tipped);
        // Beside a chest that is shut lies what a soldier fell with: a Samurai zapped a sergeant's wand 316 times for her wish.
        let dropped = shown && shut;
        let lies = shown && !(dropped && cleared);
        if !lies && !g.state.here("chest") {
            // What a lock is bashed in with breaks one chest in three to bits, and the wand with one of three of those.
            if n > 0 {
                return Err(Stop::Lacks("the wand of its chest".to_owned()).into());
            }
            // One that had taken the wand looked again, and the Barbarian whose copy it was gave up the last tower for empty.
            // Nor does one tell anything that the game did not answer, as in a monster's belly: heroes had all four towers for empty, and began
            // to go round them anew 22 times.
            let told = g.state.view.here.is_some() && !g.state.view.engulfed;
            tracing::info!(tower, told, here = ?g.state.view.here, said = ?g.state.view.messages, engulfed = g.state.view.engulfed, "no chest in a tower");
            let blind = blind || g.state.hero.is(Conditions::BLIND);
            // What it feels nothing at is empty all the same: a blind Monk and a Priest went back to such towers for 10 and 16 s.
            let felt = g
                .state
                .view
                .messages
                .iter()
                .any(|m| m.contains("You feel no objects here"));
            if told && (!blind || felt) && g.state.granter().is_none() {
                g.state.found.bridge.empty.push(tower);
            }
            return Ok(());
        }
        let here = g.state.view.here.clone().unwrap_or_default();
        tipped |= takes(g, lies).await?;
        // Nobody knows a wand of wishing by its look, and one that it knows for another kind is none.
        let may = |i: &Item| i.kind == Kind::WAN_WISHING || i.kind.is_unknown();
        let new = |i: &&Item| i.kind.class() == Class::Wand && may(i) && !had.contains(&i.id);
        let mut wands: Vec<u32> = g.state.pack.items.iter().filter(new).map(|i| i.id).collect();
        if dropped && lies {
            (cleared, strays, had) = (true, wands, held(&g.state));
            continue;
        }
        // What the chest gave up may lie in a pile whose look does not tell of it. The list of what to pick up has all, and takes no turn where no wand is
        // chosen.
        if !lies && wands.is_empty() && emptied(&g.state) && piled(&here) {
            g.keys(",").await?;
            if !g.state.view.menu().is_empty() {
                g.keys(picks("")).await?;
            }
            for _ in 0..3 {
                let asked = g.state.view.prompt.clone().unwrap_or_default();
                if asked.is_empty() {
                    break;
                }
                g.keys(if asked.contains("trouble lifting") { "y" } else { r"\e" })
                    .await?;
            }
            wands = g.state.pack.items.iter().filter(new).map(|i| i.id).collect();
            tracing::info!(copy = g.copy, %here, ?wands, said = ?g.state.view.messages, "the pile on its chest");
        }
        // It was driven off with the wand out of the chest, on the floor there or some squares on.
        if !lies && wands.is_empty() && emptied(&g.state) {
            let found = sweep(g, place).await?;
            if found == Some(true) {
                takes(g, true).await?;
                wands = g.state.pack.items.iter().filter(new).map(|i| i.id).collect();
            }
            tracing::info!(copy = g.copy, ?found, ?wands, ?strays, at = ?g.state.hero.at, said = ?g.state.view.messages, "its chest is empty");
            let bridge = &mut g.state.found.bridge;
            // Of what lay beside the chest it has tried each once.
            if !bridge.missed {
                wands.append(&mut strays);
            }
            if wands.is_empty() {
                bridge.robbed = found == Some(false) && !bridge.pried;
                return Ok(());
            }
        }
        g.state.found.bridge.pried = true;
        if let Some((wand, others)) = wands.split_first() {
            let letter = g.state.pack.items.iter().find(|i| i.id == *wand).and_then(|i| i.letter);
            let bridge = &mut g.state.found.bridge;
            bridge.letter = letter;
            (bridge.wand, bridge.others) = (Some(*wand), [others, &strays[..]].concat());
            return Ok(());
        }
        if lies {
            continue;
        }
        // A wand opens it and harms nothing in there, and so does a blade (`lock.c`).
        let opens = |i: &Item| i.kind == Kind::WAN_OPENING && i.spe > 0;
        if let Some(l) = g.state.pack.find(opens).and_then(|i| i.letter).filter(|_| !zapped) {
            zapped = true;
            g.keys(format!("z{l}>")).await?;
            continue;
        }
        // Whoever strikes it breaks off the forcing before that has begun (`allmain.c` `stop_occupation`), and a pick-axe forces one lock in seventeen
        // turns at best. Nothing breaks off a kick, and one in five opens it: a Ranger stood on the chest for 35 turns with two soldiers beside her,
        // in six sets of copies, and none of them had it open. But each kick breaks a wand of glass or crystal in there two times in three (`dokick.c`
        // `container_impact_dmg`), and what is blunt smashes one chest in three: it kicks after a try with a blade, if it has one.
        let role = g.state.hero.role;
        // No lock is forced with a flail (`lock.c` `u_have_forceable_weapon`): a Ranger stood on the chest for 65 s with one in hand and a pick-axe in her pack.
        let arm = |i: &Item| {
            i.kind.class() == Class::Weapon && !i.kind.info().name.contains("flail") && blade(role, i.kind) > 0
        };
        let edged = |i: &Item| arm(i) && !i.kind.digs() && SHARP.iter().any(|w| i.kind.info().name.contains(w));
        let pries = n == 0 && g.state.pack.all().any(|i| edged(i) && !i.cursed());
        kicked = !kicked
            && !pries
            && kicks_open(&here)
            && g.state.hero.load <= Load::Burdened
            && tower::kick(g, place).await?;
        if kicked {
            continue;
        }
        // A lock gives way to a weapon alone, or to a pick-axe: a Monk stood on the chest for a hundred turns with bare hands.
        let fit = |i: &Item| edged(i) || !pries && (arm(i) || i.kind.digs());
        if !g.state.pack.wielded().is_some_and(fit)
            && let Some(l) = g.state.pack.find(|i| fit(i) && !i.cursed()).and_then(|i| i.letter)
        {
            g.keys(format!("w{l}")).await?;
        }
        g.keys(r"#force\r").await?;
        for _ in 0..3 {
            let asked = g.state.view.prompt.clone().unwrap_or_default();
            if asked.is_empty() {
                break;
            }
            g.keys(if asked.contains("force its lock") { "y" } else { r"\e" })
                .await?;
        }
        tracing::debug!(said = ?g.state.view.messages, here = ?g.state.view.here, "at the chest");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hero_in_a_tower_by_the_bridge_is_inside() {
        for (span, turned) in [(Square::new(7, 11), false), (Square::new(66, 11), true)] {
            let c = Castle { span, turned };
            assert!(GOALS[..TOWERS].iter().all(|t| c.holds(c.at(*t))), "{c:?}");
            assert!(c.holds(c.at((6, 8))), "its gate");
            assert!(
                c.cuts_off(c.at((30, 0))) && c.cuts_off(c.at((30, 16))),
                "behind the moat"
            );
            assert!(!c.cuts_off(c.at((30, 3))) && !c.cuts_off(c.at(BANK)), "{c:?}");
            for bank in [(4, 8), (1, 8), (0, 6), (4, 10), (-1, 2)] {
                assert!(!c.holds(c.at(bank)), "{bank:?} of {c:?}");
            }
        }
    }

    /// A kick at the open chest sent the wand that lay on it to the tower's far wall.
    #[test]
    fn a_chest_is_kicked_only_while_it_is_shut_and_alone() {
        for here in ["You see here a chest.", "You see here a locked chest."] {
            assert!(kicks_open(here), "{here}");
        }
        for here in [
            "a balsa wand; a chest",
            "You see here an empty broken chest.",
            "You see here an unlocked chest.",
            "You see here a balsa wand.",
        ] {
            assert!(!kicks_open(here), "{here}");
        }
    }

    /// A Samurai stood for 499 s on two chests, one that she knew to be empty and one that held her wand.
    #[test]
    fn of_two_chests_the_one_not_known_empty_is_tipped_over() {
        let menu = |chests: [&str; 2]| -> Vec<(char, String)> {
            let all = [('a', chests[0]), ('b', chests[1]), ('i', "tip something being carried")];
            all.map(|(k, n)| (k, n.to_owned())).to_vec()
        };
        let keys = |a, b| tips_over(&menu([a, b]));
        assert_eq!(keys("an empty unlocked chest", "a broken chest").as_deref(), Some("b"));
        assert_eq!(keys("a locked chest", "an unlocked chest").as_deref(), Some("b"));
        assert_eq!(
            keys("an empty broken chest", "an empty unlocked chest").as_deref(),
            Some(r"\e")
        );
        assert_eq!(tips_over(&[('a', "on the floor".to_owned())]), None);

        let mut s = State::default();
        s.view.messages = vec!["The chest is empty.".to_owned()];
        for (here, empty) in [
            ("You see here an unlocked chest.", true),
            ("an empty unlocked chest; a broken chest", false),
            ("an empty unlocked chest; an empty broken chest", true),
        ] {
            s.view.here = Some(here.to_owned());
            assert_eq!(emptied(&s), empty, "{here}");
        }
    }

    /// A Tourist stood on his wand for 290 s: of 23 things on its square the first page of the list had none.
    #[test]
    fn a_wand_in_a_pile_is_picked_up_from_any_page() {
        assert!(piled("a crossbow; an empty unlocked chest"));
        assert!(!piled("You see here an empty unlocked chest."));
        assert_eq!(picks("cd"), r"cd:wand\r\r");
    }

    #[test]
    fn every_tune_is_found_from_the_bridges_answers() {
        // The second B finds the tune's only one taken by the first.
        assert_eq!(answer(b"ABBCD", b"CAABD"), (1, 3));
        for tune in [*b"GFEDC", *b"AAAAA", *b"BABAG", *b"CDCDC"] {
            let mut played = Vec::new();
            while played.last().is_none_or(|(_, gears, _)| *gears < 5) {
                let next = guess(&played).expect("a tune fits what was heard of it");
                let (gears, tumblers) = answer(&next, &tune);
                played.push((next, gears, tumblers));
            }
            assert!(played.len() <= 12, "{played:?}");
        }
    }
}
