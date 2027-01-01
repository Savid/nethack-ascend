//! The legs of the route, a file each. A leg's own notes are its part of [`Legs`], which no other rule writes.

pub mod book;
pub mod climb;
pub mod fit;
pub mod invoke;
pub mod planes;
pub mod quest;
pub mod sanctum;
pub mod stock;
pub mod vlad;

use serde::{Deserialize, Serialize};

use crate::data::{Kind, Species};
use crate::fight::{duel, fight};
use crate::geom::{Branch, Place, Spot, Square};
use crate::kit::{Goal, Wish};
use crate::legs::vlad::leave_tower;
use crate::map::Terrain;
use crate::map::route::{Reach, Way, drowns};
use crate::moves::{clear, float_to, jump, land, obtain, pick_up, take_out, walk_until};
use crate::play::{Game, Halt, Stop};
use crate::state::{Item, Kill, State};
use crate::text::Conditions;

/// What the invocation takes, in the order it is done in.
pub const RELICS: [Kind; 3] = [
    Kind::CANDELABRUM_OF_INVOCATION,
    Kind::BELL_OF_OPENING,
    Kind::SPE_BOOK_OF_THE_DEAD,
];

/// What a double of the Wizard passes for until it is struck (`wizard.c` `wizapp`). In eight games of 90 it took the Book from
/// beside his body so, and the hero waited for a troll or a floating eye that never came.
const DISGUISES: [&str; 12] = [
    "human",
    "water demon",
    "vampire",
    "red dragon",
    "troll",
    "umber hulk",
    "xorn",
    "xan",
    "cockatrice",
    "floating eye",
    "guardian naga",
    "trapper",
];

/// What is followed to whoever takes it.
const FOLLOWED: [Kind; 4] = [RELICS[0], RELICS[1], RELICS[2], Kind::AMULET_OF_YENDOR];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Legs {
    pub holders: Vec<Holder>,
    /// Who was last told to have the blade of the Samurai's nemesis.
    #[serde(default)]
    pub blade: Option<Species>,
    /// The relic the line is after.
    #[serde(default)]
    pub hunt: Option<Hunt>,
    pub quest: Quest,
    pub vlad: Vlad,
    pub book: Book,
    pub sanctum: Sanctum,
    /// Till which turn she moves faster for a potion she drank.
    #[serde(default)]
    pub hasty: i64,
    /// The turn of the last death ray at what had swallowed her.
    #[serde(default)]
    pub rayed: i64,
    /// The turn till which she sees the invisible.
    #[serde(default)]
    pub sighted: i64,
    /// Since which turn a hero that finds its gear is without a relic that it had and still needs.
    #[serde(default)]
    pub robbed_at: Option<i64>,
}

/// Looks on this level for a relic under any of `names`: where its holder fell, then on what shows a thing of its kind, the
/// nearest to there first. With `whole` also under anything else and in what the hero has not seen yet. A nemesis died out
/// of its sight, for which the game tells no square, and another fell a square beside the one told, with a corpse on the Bell.
/// Says whether the hero has it, or sees who does.
///
/// It looks no further than [`NEAR`] and no longer than [`SEARCH`]: a line walked a whole maze for the Book for 2,850 turns, and
/// on past the Wizard, who had come back.
async fn recover(
    g: &mut Game,
    relic: Kind,
    names: &[&str],
    fell: Square,
    glyph: char,
    whole: bool,
) -> Result<bool, Halt> {
    /// Turns of a search. The Bell of the nemesis who died out of sight took 139.
    const SEARCH: i64 = 300;
    /// Times it picks from one square.
    const PICKS: usize = 3;
    let (place, turn) = (g.state.hero.place, g.state.hero.turn);
    let lies = |s: &State| names.iter().any(|n| s.here(n));
    // Squares it looked on or has no way to, squares it picked from, once for each time, and one that a walk came short of.
    let (mut been, mut picked, mut missed) = (Vec::new(), Vec::new(), None);
    let spent = |picked: &[Square], at: Square| picked.iter().filter(|q| **q == at).count() >= PICKS;
    let mut next = Some(fell);
    while let Some(to) = next {
        // It may lie on the way there, and a square not seen yet need only be seen.
        let dark = |s: &State| s.unseen().contains(&to);
        // Where its holder fell it is looked for underfoot. A hero swallowed as he died saw no square, and never went to that one.
        let was = to != fell && dark(&g.state);
        // What it took, or could not lift, is still said to lie there: a line picked from one square 64 times on one turn.
        let done = |s: &State| lies(s) && !spent(&picked, s.hero.at) || was && !dark(s);
        // Surtur died in his castle after a giant had blown its bridge apart, and the hero went round it on foot.
        float_to(g, to).await?;
        let began = g.state.hero.turn;
        match walk_until(g, to, names[0], done).await {
            // A trap may have held it: it tries once more.
            Err(Halt::Stopped(Stop::Stuck(_))) if missed != Some(to) && g.state.hero.turn > began => missed = Some(to),
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => been.push(to),
            Err(halt) => return Err(halt),
            Ok(()) => {
                if g.state.hero.at == fell && freeze(g).await? {
                    continue;
                }
                // Swallowed over it, it picks nothing up.
                if g.state.view.engulfed {
                    fight(g).await?;
                }
                // Blind, it feels "a spellbook", and picks nothing by the Book's own name.
                if g.state.hero.is(Conditions::BLIND) {
                    clear(g, Conditions::BLIND).await?;
                    g.keys(":").await?;
                }
                // Another thing that lies alone is left: a hero took a large box, and could not climb Vlad's stairs with it. A
                // pile may not be read as one: a long name in it pushes the first letters of the list off the screen.
                let at = g.state.hero.at;
                if lies(&g.state) || !g.state.here("You see here") {
                    picked.push(at);
                    // Afloat, it reaches nothing. Still blind, it is told no more of a Book it never saw than its class.
                    land(g).await?;
                    // A giant knocked a Valkyrie off as she came down on the Bell, and she looked for it where that left her.
                    if g.state.hero.at != at && g.state.on_level(place) && !spent(&picked, at) {
                        fight(g).await?;
                        continue;
                    }
                    let unread = relic == Kind::SPE_BOOK_OF_THE_DEAD && g.state.hero.is(Conditions::BLIND);
                    pick_up(g, if unread { &["spellbook"] } else { names }).await?;
                    // Juiblex swallowed one hero as it bent for the Candelabrum, and a succubus asked another for its clothes: each
                    // took the square for done with, and one stood on the thing again.
                    if lies(&g.state) && !g.state.pack.holds(relic) && !spent(&picked, at) {
                        fight(g).await?;
                        continue;
                    }
                }
                been.push(at);
            }
        }
        if g.state.pack.holds(relic) || g.state.legs.holder(relic).is_some() {
            return Ok(true);
        }
        if !g.state.on_level(place) || g.state.hero.turn > turn + SEARCH {
            break;
        }
        if been.contains(&to) || was && !dark(&g.state) {
            next = unlooked(&g.state, &been, fell, glyph, whole);
        }
    }
    Ok(false)
}

/// Freezes the lava or water the hero floats over, for nobody picks up what sank in it. Says whether that is done. Nalzok came to a
/// Priest across his lava and died over it, and in half her games she looked for the Bell all around.
async fn freeze(g: &mut Game) -> Result<bool, Halt> {
    let (at, place) = (g.state.hero.at, g.state.hero.place);
    let sunk = |s: &State| s.on_level(place) && s.level().is_some_and(|l| drowns(l.terrain(at)));
    let cold = |i: &Item| i.kind == Kind::WAN_COLD && i.spe > 0;
    if !sunk(&g.state) || g.state.in_branch(Branch::Planes) {
        return Ok(false);
    }
    if !g.state.pack.all().any(cold) {
        obtain(g, Wish::blessed(Kind::WAN_COLD)).await?;
    }
    for _ in 0..4 {
        let held = g.state.pack.find(cold).and_then(|i| i.letter);
        let wand = match held {
            None => take_out(g, cold, 1).await?,
            held => held,
        };
        let Some(wand) = wand.filter(|_| sunk(&g.state)) else {
            break;
        };
        let to = if g.state.hero.at == at {
            g.state.ground().unwrap_or(at)
        } else {
            at
        };
        match walk_until(g, to, "what sank", |s| s.hero.at.beside(at)).await {
            Err(Halt::Stopped(_)) => break,
            came => came?,
        }
        let Some(dir) = g.state.hero.at.toward(at) else { break };
        match g.keys(format!("z{wand}{}", dir.key())).await {
            Err(Halt::Refused(_)) => break,
            zapped => zapped?,
        }
    }
    Ok(!sunk(&g.state))
}

/// How far from where its holder fell a relic is looked for.
const NEAR: u8 = 12;

/// The next square to look on.
fn unlooked(s: &State, been: &[Square], fell: Square, glyph: char, whole: bool) -> Option<Square> {
    let nearest = |all: Vec<Square>| {
        let new = all.into_iter().filter(|q| !been.contains(q));
        new.min_by_key(|q| q.dist(fell))
    };
    if let Some(kin) = nearest(s.shown(glyph)) {
        return Some(kin);
    }
    let level = s.level().filter(|_| whole)?;
    let boulders = s.boulders();
    let ways = Reach::new(
        level,
        s.hero.at,
        &Way {
            secrets: true,
            ..s.way(&boulders)
        },
    );
    let mut rest = s.unseen();
    rest.retain(|q| level.terrain(*q) == Terrain::Floor);
    // Anything may lie on it.
    rest.extend(r#"%)[(*!?+/=$"#.chars().flat_map(|class| s.shown(class)));
    rest.retain(|q| q.dist(fell) <= NEAR && ways.cost(*q).is_some());
    nearest(rest)
}

impl State {
    /// The first relic that is still with who stole it from the hero.
    pub fn robbed(&self) -> Option<Holder> {
        let gone = |h: &&Holder| h.stolen && RELICS.contains(&h.relic) && !self.pack.holds(h.relic);
        self.legs.holders.iter().find(gone).copied().filter(|_| !self.invoked())
    }

    /// Whether a relic is still with who stole it from the hero, or lies where he fell.
    pub fn stolen(&self, relic: Kind) -> bool {
        let his = |h: &Holder| h.stolen && h.relic == relic;
        !self.pack.holds(relic) && !self.invoked() && self.legs.holders.iter().any(his) && !self.out_of_reach(relic)
    }

    /// Whether a stolen relic is not worth the hunt any more. The Wizard fell with it and it lay nowhere that he did: in lava, or with a double of him that
    /// is not about. A Knight had looked where both of hers fell, one of them over lava, and went on after a third for her Bell for 400 s.
    ///
    /// Or the hero has been without for too long. Of 80 hunts for the Book 77 were over in 125 turns, and a Monk went after his for 2,700, with twelve
    /// saves that held it.
    fn out_of_reach(&self, relic: Kind) -> bool {
        const HUNT: i64 = 300;
        const WIZARD: Species = Species::WIZARD_OF_YENDOR;
        let long = self.legs.robbed_at.is_some_and(|t| self.hero.turn > t + HUNT);
        let his = |h: &Holder| h.stolen && !h.dead && h.species == WIZARD;
        let looked = || self.killed(WIZARD).is_some() && self.unsearched().is_none();
        let fell = || self.legs.holder(relic).is_some_and(|h| his(&h)) && looked() && !self.sees_wizard();
        self.ruleset.finds_gear && (long || fell())
    }

    /// A relic of the ritual that it had and has no more, where nobody it knows of has that and it looks for it no longer. The Wizard stole the Bell and the
    /// Candelabrum of a Knight, who got back the one and went to the square 43 times without the other.
    pub fn bereft(&self) -> Option<&'static str> {
        const NAMES: [(Goal, Kind, &str); 3] = [
            (Goal::Candelabrum, RELICS[0], "the Candelabrum of Invocation"),
            (Goal::Bell, RELICS[1], "the Bell of Opening"),
            (Goal::Book, RELICS[2], "the Book of the Dead"),
        ];
        let sought = |k: Kind| self.legs.hunt.is_some_and(|h| h.relic == k && !h.lost) && !self.out_of_reach(k);
        let gone = |(goal, k, _): &&(Goal, Kind, &str)| {
            self.reached.contains(goal) && !self.pack.holds(*k) && !self.stolen(*k) && !sought(*k)
        };
        let due = !self.invoked() && !self.pack.items.is_empty();
        NAMES.iter().find(gone).filter(|_| due).map(|(.., name)| *name)
    }

    /// Who took a relic of the ritual unseen. "Someone steals" it in Gehennom, and the Wizard was about just now (`steal.c` `stealamulet`).
    pub fn unseen_thief(&self, what: &str) -> Option<Species> {
        let relic = RELICS
            .iter()
            .any(|r| what.contains(r.info().look) || what.contains(r.info().name));
        let his = self.ruleset.finds_gear && relic && self.in_gehennom() && self.sees_wizard();
        his.then_some(Species::WIZARD_OF_YENDOR)
    }

    /// Where a Wizard fell that was not looked at yet.
    fn unsearched(&self) -> Option<Spot> {
        let wizard = |k: &&Kill| k.species == Species::WIZARD_OF_YENDOR;
        let mut fell = self.kills.iter().rev().filter(wizard).map(|k| k.at);
        fell.find(|at| !self.legs.book.searched.contains(at))
    }

    /// Whether another Wizard is left, by the doubles the game told of or showed and those that died.
    fn doubled(&self) -> bool {
        let died = self.kills.iter().filter(|k| k.species == Species::WIZARD_OF_YENDOR);
        died.count() <= self.legs.book.doubles
    }

    /// Takes up the hunt for a relic, unless it is on already. One that went on for too long starts anew: no point holds what the
    /// hero does, and the line goes on.
    pub fn hunts(&mut self, relic: Kind) {
        if self.legs.hunt.is_none_or(|h| h.relic != relic) || self.eluded() {
            self.legs.hunt = Some(Hunt {
                relic,
                since: self.hero.turn,
                lost: false,
                scrolled: None,
            });
        }
    }

    /// The hunt that is on for a relic the hero does not hold, nor saw fall lately. One ran out as the holder died a step away: where
    /// he fell is looked at first.
    fn hunt(&self) -> Option<Hunt> {
        const FRESH: i64 = 300;
        let fell = |relic: Kind| self.dropped_by(relic).is_some_and(|k| self.hero.turn < k.turn + FRESH);
        let on = |h: &Hunt| !self.invoked() && !self.pack.holds(h.relic) && (h.lost || !fell(h.relic));
        self.legs.hunt.filter(on)
    }

    /// Whether whoever has the relic it hunts kept away for too long. Vlad blinks off after each blow and heals: one hero followed him
    /// for 3,400 turns. Of 407 hunts that won the Candelabrum the longest took 836, and half under 220. The Bell takes less. Of 80
    /// for the Book 77 were over 125 turns after the drum: two of the others ended in her death and one took 33 s, and from before
    /// Vlad's Tower a new line has it in 7. While the Wizard is about, it goes on.
    fn late(&self) -> bool {
        const LONGEST: i64 = 900;
        const BOOK: i64 = 300;
        /// Turns for Vlad to be seen again once he read a scroll of teleportation. Of 27 times he was back in 2 at the most 24 times.
        /// Confused, it took him to any level at all the others: lines looked for him on the four of his tower for 1,400 turns more.
        const AWAY: i64 = 30;
        let now = self.hero.turn;
        let seen = |who| self.sighting(who).map_or(i64::MIN, |s| s.turn);
        let short = |h: &Hunt| h.relic == Kind::SPE_BOOK_OF_THE_DEAD && !self.sees_wizard();
        // On foot each level takes hundreds.
        const ON_FOOT: i64 = 6000;
        let long = |h: &Hunt| {
            let most = match () {
                _ if self.ruleset.finds_gear => ON_FOOT,
                _ if short(h) => BOOK,
                _ => LONGEST,
            };
            now > h.since + most
        };
        let gone = |t: i64| now > t + AWAY && seen(Species::VLAD_THE_IMPALER) <= t;
        self.hunt().is_some_and(|h| long(&h) || h.scrolled.is_some_and(gone))
    }

    /// Whether the Wizard was seen in the last turns.
    fn sees_wizard(&self) -> bool {
        const ABOUT: i64 = 20;
        self.sighting(Species::WIZARD_OF_YENDOR)
            .is_some_and(|w| self.hero.turn <= w.turn + ABOUT)
    }

    /// Whether the relic it hunts is lost: it is not where its holder died.
    pub fn lost_relic(&self) -> bool {
        self.hunt().is_some_and(|h| h.lost)
    }

    /// Whether the hunt for a relic goes nowhere.
    pub fn eluded(&self) -> bool {
        self.lost_relic() || self.late()
    }
}

/// Takes up the hunt for a relic that somebody took.
pub async fn chase(g: &mut Game, relic: Kind) -> Result<(), Halt> {
    g.state.hunts(relic);
    pursue(g, relic).await
}

/// Takes a relic from whoever has it, as the messages told: a thief, the Wizard, or a lich that picked it up. The Wizard blinks
/// off, and is back for the next one in a few turns. Hurt, he and the liches heal on the stairs, each always on those up or on
/// those down (`wizard.c`), and may leave by them: one hero stood in a pocket amid lava for 500 turns for him.
async fn pursue(g: &mut Game, relic: Kind) -> Result<(), Halt> {
    /// Death rays kept for the high priest.
    const RAYS: u32 = 2;
    const WIZARD: Species = Species::WIZARD_OF_YENDOR;
    // One Wizard took the Bell, and 200 turns later the Candelabrum: what else he has is taken from the same body.
    let had = g.state.legs.holders.iter().map(|h| h.relic.info());
    let names: Vec<&str> = had.flat_map(|i| [i.name, i.look]).collect();
    let glyph = if relic == Kind::SPE_BOOK_OF_THE_DEAD { '+' } else { '(' };
    // Where a Wizard died with no relic in sight, and how often in a row the living one was not met: where he was seen, at the
    // stairs, on the level above and on the one below.
    let (mut looked, mut missed) = (None::<Spot>, 0);
    // The turn he was last seen, as of the last miss. Seen since, on the way to a stair, he is fought there: one hero walked by
    // him at three squares, up and down three levels, for 970 turns.
    let last_seen = |s: &State, who: Species| s.sighting(who).map_or(0, |s| s.turn);
    let (mut seen, mut combed, mut bottom) = (0, false, None);
    // The times he was missed at every one of these places. Of 130 hunts that won none took longer than 14 s, about one round, and
    // three that lost went on for 900 turns.
    let mut rounds = 0;
    const ROUNDS: u8 = 2;
    // They want the Book as he does, and teleport to the stairs to heal. Orcus was given up for dead while he did.
    const COVETOUS: [Species; 3] = [Species::ORCUS, Species::MASTER_LICH, Species::ARCH_LICH];
    for _ in 0..40 {
        let Some(his) = g.state.legs.holder(relic) else {
            g.state.legs.hunt = None;
            g.state.legs.book.searched.clear();
            return Ok(());
        };
        if g.state.eluded() || rounds == ROUNDS {
            break;
        }
        let wizard = his.species == WIZARD;
        if last_seen(&g.state, his.species) > seen {
            (missed, rounds) = (0, 0);
        }
        let Place { branch, level } = his.at.place;
        let next = if missed == 2 {
            level.saturating_sub(1)
        } else {
            level + 1
        };
        let next = Place::new(branch, next);
        let beside = !his.dead && missed >= 2 && next.level > 0 && bottom != Some(next) && branch != Branch::Vlad;
        let there = if beside { next } else { his.at.place };
        if !g.state.on_level(there) {
            leave_tower(g, g.state.dungeon.depth(there)).await?;
            let went = jump(g, g.state.dungeon.depth(there)).await;
            match went {
                // Below the last level but the Sanctum's no jump goes.
                Ok(()) | Err(Halt::Stopped(_)) if beside && missed == 3 && !g.state.on_level(there) => {
                    bottom = Some(next)
                }
                went => went?,
            }
        } else if his.dead {
            // He makes doubles of himself, and one of them may be who died. Another that died had it.
            g.state.legs.forget(relic);
            g.state.legs.book.searched.push(his.at);
            let died = g.state.killed(his.species).map_or(g.state.hero.turn, |k| k.turn);
            let found = recover(g, relic, &names, his.at.at, glyph, !wizard).await;
            // Broken off, it lies there still.
            if found.is_err() && !g.state.pack.holds(relic) && g.state.legs.holder(relic).is_none() {
                g.state.legs.holders.push(his);
            }
            found?;
            if g.state.pack.holds(relic) || g.state.legs.holder(relic).is_some() {
                continue;
            }
            // Two liches of a kind came for one Book, and the one that died did not have it. One not seen since it was last hunted is no
            // news: a hunt went round for 700 turns.
            let other = (g.state.sighting(his.species)).filter(|s| !wizard && s.turn > died.max(seen));
            if let Some(other) = other.map(|s| s.at) {
                g.state.legs.holders.push(Holder {
                    dead: false,
                    at: other,
                    ..his
                });
                missed = 0;
                continue;
            }
            if !wizard {
                if combed || !COVETOUS.contains(&his.species) {
                    break;
                }
                // The one that has it left hurt: a master lich healed a level up while two more of its kind fought and died here.
                (combed, missed, seen) = (true, 2, last_seen(&g.state, his.species));
                g.state.legs.holders.push(Holder { dead: false, ..his });
                continue;
            }
            (looked, missed) = (Some(his.at), 0);
            // Another of him may have died in that turn or since, and that one had it.
            let next = g.state.unsearched();
            g.state.legs.holders.push(Holder {
                dead: next.is_some(),
                at: next.unwrap_or(his.at),
                ..his
            });
        } else if wizard && book::unward(g).await? || duel(g, his.species, (!wizard).then_some(his.at.at), RAYS).await?
        {
            missed = 0;
        } else if let Some(last) = looked.filter(|_| missed == 3 || !g.state.doubled()) {
            // No other of him comes: the one that died had it.
            if !g.state.on_level(last.place) {
                jump(g, g.state.dungeon.depth(last.place)).await?;
            }
            g.state.legs.forget(relic);
            let found = recover(g, relic, &names, last.at, glyph, true).await;
            if found.is_err() && !g.state.pack.holds(relic) && g.state.legs.holder(relic).is_none() {
                g.state.legs.holders.push(Holder { at: last, ..his });
            }
            if !found? {
                if combed {
                    break;
                }
                // It is not on the floor, so there is one more of him: he left unseen, and is looked for on the levels beside.
                (combed, looked, missed) = (true, None, 2);
                seen = last_seen(&g.state, WIZARD);
                g.state.legs.book.doubles += 1;
                g.state.legs.holders.push(Holder { at: last, ..his });
            }
        } else if missed == 0 {
            seen = last_seen(&g.state, his.species);
            missed = if to_stairs(g, his.species).await? { 0 } else { 2 };
        } else if !wizard && (rounds > 0 || !COVETOUS.contains(&his.species)) {
            // Something else killed it where it was seen.
            g.state.legs.felled(his.species, his.at);
        } else {
            (missed, seen) = ((missed + 1) % 4, last_seen(&g.state, his.species));
            rounds += u8::from(missed == 0);
        }
    }
    Err(lose(g, relic))
}

/// Walks to the stairs that are known, up and then down, where one that teleports after a relic heals while it is hurt. Says whether
/// the hero came beside it.
async fn to_stairs(g: &mut Game, holder: Species) -> Result<bool, Halt> {
    /// How near one is stopped for. It then comes to the hero.
    const SIGHT: u8 = 8;
    let place = g.state.hero.place;
    let ways = [true, false].map(|up| g.state.stairs(up));
    for way in ways.concat() {
        if !g.state.on_level(place) {
            break;
        }
        match walk_until(g, way.at, "the thief's stairs", |s| s.sees(holder, SIGHT)).await {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {}
            done => done?,
        }
        if g.state.sees(holder, SIGHT) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Gives up a relic that no search found. Its seat goes on from a point. One whose hunt took too long may yet be found, and only a
/// line that no point can replace goes on for it.
pub(crate) fn lose(g: &mut Game, relic: Kind) -> Halt {
    let late = g.state.eluded();
    if let Some(h) = g.state.legs.hunt.as_mut().filter(|_| !late) {
        h.lost = true;
    }
    Stop::Stuck(format!("the search for {relic}")).into()
}

/// Gives up a relic whose level was `sought` in vain: its seat finds that sooner from another point.
fn sought(g: &mut Game, relic: Kind, sought: Result<(), Halt>) -> Result<(), Halt> {
    match sought {
        Err(Halt::Stopped(Stop::NoWay(_))) if !g.state.ruleset.finds_gear => {
            g.state.hunts(relic);
            Err(lose(g, relic))
        }
        sought => sought,
    }
}

impl Legs {
    pub fn holder(&self, relic: Kind) -> Option<Holder> {
        self.holders.iter().copied().find(|h| h.relic == relic)
    }

    pub fn forget(&mut self, relic: Kind) {
        self.holders.retain(|h| h.relic != relic);
    }

    /// Takes in where one was seen that has a relic.
    pub fn follow(&mut self, species: Species, at: Spot) {
        let his = |h: &&mut Holder| !h.dead && h.species == species;
        self.holders.iter_mut().filter(his).for_each(|h| h.at = at);
    }

    /// Takes in that a monster picked up or stole what the words name. A lich took the Book from beside the Wizard's
    /// body and was gone, and the line that looked for it there gave it up for lost.
    pub fn taken(&mut self, what: &str, species: Species, at: Spot, stolen: bool) {
        let named = |r: &Kind| what.contains(r.info().look) || what.contains(r.info().name);
        // No real one of these takes a relic, but for a red dragon now and then.
        let double = DISGUISES.contains(&species.info().names[0]);
        let species = if double { Species::WIZARD_OF_YENDOR } else { species };
        // What the Wizard's doubles drop before the hero is in the Sanctum are plastic ones, by the same name. The high priest was
        // spared the last death rays for one.
        let real = |r: &Kind| *r != Kind::AMULET_OF_YENDOR || self.sanctum.entered;
        let taken: Vec<Kind> = FOLLOWED.into_iter().filter(|r| named(r) && real(r)).collect();
        for relic in taken {
            self.forget(relic);
            self.holders.push(Holder {
                relic,
                species,
                at,
                stolen,
                dead: false,
            });
        }
    }

    /// Takes in a death at a square.
    pub fn felled(&mut self, species: Species, at: Spot) {
        for h in self.holders.iter_mut().filter(|h| h.species == species) {
            (h.dead, h.at) = (true, at);
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Quest {
    /// The leader sent the hero after the Bell. Never read from the want of a refusal.
    pub admitted: bool,
    /// Squares the leader or the nemesis was looked for from, on his level, and not seen.
    pub searched: Vec<Square>,
    /// The kills made when the leader last sent the hero away: he asks for an alignment no player is shown, and kills of the
    /// siege earn it.
    pub refused: Option<usize>,
    /// When the nemesis last blinked off, to other stairs of his level and not by those he stood on.
    #[serde(default)]
    pub blinked: Option<i64>,
    /// Where the hero stood then.
    #[serde(default)]
    pub blinked_from: Option<Spot>,
    /// When no zap of polymorph that its copies tried on the nemesis did anything to him.
    #[serde(default)]
    pub withstood: Option<i64>,
    /// When the nemesis was seen on a level above his own, where the hero then did not find him.
    #[serde(default)]
    pub missed: Option<i64>,
    /// When no copy of the hero with the Bell came back to the Quest's first level by a scroll.
    #[serde(default)]
    pub stayed: Option<i64>,
    /// When it first took a body that sees the invisible to look for the nemesis, since it last saw him.
    #[serde(default)]
    pub unveiled: Option<i64>,
    /// Since when it looks for the nemesis without a sight of him.
    #[serde(default)]
    pub sought: Option<i64>,
    /// The level above his own on which it looks for a nemesis that it did not find on his.
    #[serde(default)]
    pub above: Option<u8>,
    /// When it last went up to look for him there.
    #[serde(default)]
    pub climbed: Option<i64>,
    /// Whether the Bell was fetched from Gehennom, and has yet to be brought there.
    #[serde(default)]
    pub fetched: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vlad {
    /// The levels he was looked for on and not met since he was last seen.
    pub missed: Vec<Place>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Book {
    /// The level the drum of earthquake was last played on. On the Wizard's first it wakes him for good.
    pub drummed: Option<Place>,
    /// Where the Wizard or a double of his fell, and what he had was looked for.
    #[serde(default)]
    pub searched: Vec<Spot>,
    /// How many doubles of himself the Wizard has made: the game says so, or shows two of him.
    #[serde(default)]
    pub doubles: usize,
    /// The turn, and whether as a purple worm, at which every set of copies last failed to swallow him.
    #[serde(default)]
    pub missed: Option<(i64, bool)>,
}

/// A leg's work for one relic, from the nemesis, Vlad or the Wizard.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hunt {
    pub relic: Kind,
    /// The turn it began.
    pub since: i64,
    /// The relic is not where its holder died, and nobody was seen with it.
    pub lost: bool,
    /// The turn Vlad read a scroll of teleportation.
    #[serde(default)]
    pub scrolled: Option<i64>,
}

/// Whom the game told to have taken a relic, once it fell or from the hero: a lich, a nymph, the Wizard.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    pub relic: Kind,
    pub species: Species,
    pub at: Spot,
    /// It took the relic from the hero.
    #[serde(default)]
    pub stolen: bool,
    /// It fell there, and the relic with it.
    pub dead: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sanctum {
    /// The high priest greeted the hero as an infidel: he is hostile from then on.
    pub entered: bool,
}
