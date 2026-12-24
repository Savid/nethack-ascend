//! From Gehennom to Dlvl 1 with the Amulet by a level teleporter, past the climb.
//!
//! Whoever holds the Amulet is taken nowhere by one. But a hero that comes down onto the trap from levitation springs it
//! first and picks up what lies there after, and the level changes only as its command ends. A later NetHack may close that,
//! so the climb by potions stays the way up.

use crate::data::{Class, Kind, Slot};
use crate::geom::{Branch, Square};
use crate::legs::climb::drink_one;
use crate::machine::Step;
use crate::map::route::{Reach, Way};
use crate::map::{Level, TrapKind};
use crate::moves::take_out;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::push::{advance, care, letter, lifts, regain};
use crate::scout::{Trail, scout};
use crate::state::{Item, Prop, State};

/// Of Gehennom's levels one in three has such a trap, and the hero escapes one it has seen one time in five.
const COPIES: usize = 48;
/// The longest walk to a trap, in steps.
const FAR: u32 = 25;
/// The share of HP a copy drinks under.
const LOW: i32 = 40;

/// Sets of copies that found no way, after which the line climbs.
const TRIES: u8 = 3;

const RINGS: [Kind; 2] = [Kind::RIN_TELEPORT_CONTROL, Kind::RIN_LEVITATION];

/// Whether a ring is one to jump with. A cursed one steers as well, but holds a hand on the Planes until a scroll lifts it.
fn serves(s: &State, i: &Item, kind: Kind) -> bool {
    i.kind == kind && (!i.cursed() || kind == Kind::RIN_TELEPORT_CONTROL && s.pack.all().any(lifts))
}

/// Whether a jump may come off: the cloak alone resists magic, and both rings are held. Not in the Sanctum, which nothing
/// teleports out of.
pub fn can(s: &State) -> bool {
    if !s.legs.climb.jumps || s.legs.climb.missed >= TRIES {
        return false;
    }
    let resists = |i: &&Item| i.on() && i.kind.gives(Prop::MagicResistance);
    let mut worn = s.pack.items.iter().filter(resists);
    let cloak = worn
        .next()
        .is_some_and(|i| i.kind.info().slot == Some(Slot::Cloak) && !i.cursed());
    let below = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    let held = RINGS.iter().all(|k| s.pack.all().any(|i| serves(s, i, *k)));
    s.in_branch(Branch::Gehennom) && !below && cloak && worn.next().is_none() && held
}

/// Jumps from this level, or from one above that a potion comes to. Says whether the hero stands on Dlvl 1.
pub async fn jump(g: &mut Game) -> Result<bool, Halt> {
    let came = scout(g, COPIES, "amulet jump", |g, t| Box::pin(leap(g, t))).await;
    let landed = g.state.depth() == 1;
    g.state.legs.climb.missed += u8::from(!landed);
    came.map(|_| landed)
}

/// The nearest level teleporter the hero can walk to.
fn trap(level: &Level, from: Square, way: &Way) -> Option<Square> {
    let reach = Reach::new(level, from, way);
    let traps = level.traps.iter().filter(|t| t.kind == TrapKind::LevelTeleport);
    let near = traps.filter_map(|t| reach.cost(t.at).filter(|c| *c <= FAR).map(|c| (c, t.at)));
    near.min().map(|(_, at)| at)
}

async fn leap(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    loop {
        let s = &g.state;
        let way = s.way(&[]);
        let found = s.level().and_then(|l| trap(l, s.hero.at, &way));
        let left = found.map_or(100, |at| u32::from(at.dist(s.hero.at)));
        t.mark(g, left + 12 * g.state.depth() as u32).await?;
        if care(g, LOW).await? || regain(g, t.idle).await? {
            continue;
        }
        match found {
            Some(at) if at == g.state.hero.at => return spring(g).await,
            Some(at) => {
                let way = g.state.way(&[]);
                advance(g, at, way, t.idle).await?;
            }
            None if g.state.in_branch(Branch::Gehennom) && drink_one(g).await? => {}
            None => return Err(Stop::Stuck("the search for a level teleporter".to_owned()).into()),
        }
    }
}

/// Comes down on the trap with the Amulet under the hero and no cloak on. It is played past the guard, which lets nobody drop
/// the Amulet, nor take a ring of free action off beside monsters.
async fn spring(g: &mut Game) -> Result<(), Halt> {
    // Each turn the Amulet may show its holder the level, and the cursor it leaves takes the next key: the Escape closes it.
    let keys = |keys: String| Step {
        request: Request::keys(format!(r"\e{keys}")).json(),
        expect: None,
    };
    let lacks = || Halt::from(Stop::Lacks("rings for the jump".to_owned()));
    let mut rings = Vec::new();
    for kind in RINGS {
        let s = g.state.clone();
        // One that is not cursed first.
        let free = s.pack.all().any(|i| i.kind == kind && !i.cursed());
        let is = |i: &Item| serves(&s, i, kind) && !(free && i.cursed());
        rings.push(match letter(&g.state, is) {
            Some(l) => l,
            None => take_out(g, is, 1).await?.ok_or_else(lacks)?,
        });
    }
    let on = |s: &State| -> Vec<char> {
        let ring = |i: &&Item| i.on() && i.kind.class() == Class::Ring;
        s.pack.items.iter().filter(ring).filter_map(|i| i.letter).collect()
    };
    for other in on(&g.state).into_iter().filter(|l| !rings.contains(l)) {
        // What is worn alone comes off without a question.
        let worn = |i: &&Item| i.on() && matches!(i.kind.class(), Class::Ring | Class::Amulet);
        let alone = g.state.pack.items.iter().filter(worn).count() == 1;
        let off = if alone { "R".to_owned() } else { format!("R{other}") };
        g.replay(vec![keys(off)]).await?;
    }
    for &ring in &rings {
        if !on(&g.state).contains(&ring) {
            let hand = if on(&g.state).is_empty() { "r" } else { "" };
            g.replay(vec![keys(format!("P{ring}{hand}"))]).await?;
        }
    }
    let cloak = letter(&g.state, |i| i.on() && i.kind.info().slot == Some(Slot::Cloak));
    let amulet = letter(&g.state, |i| i.kind == Kind::AMULET_OF_YENDOR);
    let worn = on(&g.state);
    let (Some(cloak), Some(amulet), true) = (cloak, amulet, rings.iter().all(|r| worn.contains(r))) else {
        return Err(lacks());
    };
    // Dropped in an engulfer, the Amulet would stay in it.
    if g.state.view.engulfed {
        return Err(Stop::Stuck("a jump from inside a monster".to_owned()).into());
    }
    let down = format!(r"T{cloak}\ed{amulet}\e@\eR{}", rings[1]);
    g.replay(vec![keys(down)]).await?;
    if g.answer("what level", r"1\r").await? && g.state.depth() == 1 && g.state.pack.relics().amulet {
        // The cloak first: off, whatever teleports takes the hero.
        g.keys(format!(r"\eW{cloak}\e@\e")).await?;
        return Ok(());
    }
    Err(Stop::Stuck("the jump with the Amulet".to_owned()).into())
}
