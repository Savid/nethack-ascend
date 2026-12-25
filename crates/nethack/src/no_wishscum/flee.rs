//! How it gets away from a fight it is losing: up the stairs, where only what stands beside it follows, or behind a name in the
//! dust.

use super::loot::blade;
use crate::data::{Class, Kind, Species};
use crate::geom::{Branch, Place, Square};
use crate::guard::prayer_heard;
use crate::map::route::route;
use crate::map::{Level, Terrain};
use crate::moves::beside;
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Item, State};
use crate::text::{Conditions, Hunger};

/// How far the stairs may be.
const FAR: usize = 14;

impl State {
    /// The stairs up, if it is safe up there: those to Medusa's level end before her.
    pub fn refuge(&self) -> Option<Square> {
        let place = self.hero.place;
        let above = Place::new(place.branch, place.level.saturating_sub(1));
        let hers = self.dungeon.level(above).is_some_and(|l| l.isles());
        // Those out of the Valley end before the Castle's moat, with all of the Castle to cross again.
        let gate = place == Place::new(Branch::Gehennom, 1);
        self.level().and_then(|l| l.up()).filter(|_| !hers && !gate)
    }

    /// Who stands about the hero, for the log.
    pub fn about(&self) -> String {
        let name = |s: Option<Species>| s.map_or("?", |s| s.info().names[0]);
        self.foes_in(5)
            .map(|m| format!("{} {}", name(m.species), m.at.dist(self.hero.at)))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// What stands about the hero takes in a few turns of the HP it has, in hundredths.
    pub fn risk(&self) -> i64 {
        let hits: i64 = self
            .foes_in(2)
            .map(|m| m.species.map_or(20, |s| i64::from(s.info().hit)))
            .sum();
        (200 * hits / i64::from(self.hero.hp.max(1))).min(400)
    }

    /// Whether something strikes it that it does not see. A search shows where that stands.
    pub fn beset(&self) -> bool {
        self.hero.struck.is_some_and(|t| self.hero.turn <= t + 2) && !self.pressed(2)
    }

    fn loses(&self) -> bool {
        // One that takes a fifth of its HP a turn is left while there is HP to get away with.
        (self.hero.below(45) || self.risk() >= 40) && self.pressed(2) && !self.view.engulfed
    }

    /// Whether what is near keeps off that name (`monmove.c` `onscary`).
    pub fn heeds(&self) -> bool {
        let bold = |s: Species| s.info().class == "HUMAN" || s.info().names[0] == "minotaur";
        let mut near = self.foes_in(3);
        near.all(|m| !m.species.is_some_and(bold)) && self.bare(self.hero.at) && self.pack.free_hand()
    }
}

/// Whether a vault's guard asks who it is: the one name he takes sends him off again (`vault.c`).
pub fn guarded(s: &State) -> bool {
    s.view.prompt.as_deref().is_some_and(|p| p.contains("who are you"))
}

impl Level {
    /// Whether it is Medusa's: water all round.
    pub fn isles(&self) -> bool {
        self.place.branch == Branch::Doom
            && self.place.level >= 21
            && self.special != "castle"
            && (self.special == "medusa" || self.squares(Terrain::Water).count() > 90)
    }
}

/// Gets away, if it has to and can. Says whether it did something.
pub async fn away(g: &mut Game) -> Result<bool, Halt> {
    if !g.state.loses() {
        return Ok(false);
    }
    if up(g).await? {
        return Ok(true);
    }
    if !g.state.heeds() {
        return Ok(false);
    }
    write(g).await?;
    for _ in 0..10 {
        let hp = g.state.hero.hp;
        if !g.state.hero.below(80) || g.state.hero.hunger >= Hunger::Weak {
            break;
        }
        g.play(Request::Rest { count: 10, near: None }).await?;
        if g.state.hero.hp < hp - 5 {
            break;
        }
    }
    Ok(true)
}

/// Goes up the stairs, where only what stands beside it follows. Says whether it did.
pub async fn up(g: &mut Game) -> Result<bool, Halt> {
    let from = g.state.hero.place;
    // Out of a besieged Quest the portal is the way, and nobody follows through that but who stands beside it.
    if from == Place::new(Branch::Quest, 1) {
        let Some(portal) = g.state.portal_here() else {
            return Ok(false);
        };
        dash(g, portal).await?;
        return Ok(g.state.hero.place != from);
    }
    let Some(up) = g.state.refuge().filter(|_| from.level > 1) else {
        return Ok(false);
    };
    if !dash(g, up).await? {
        return Ok(false);
    }
    g.keys("<").await?;
    Ok(g.state.hero.place != from)
}

/// Goes straight to a square, past what stands beside it, and cuts down what stands in the way.
pub async fn dash(g: &mut Game, to: Square) -> Result<bool, Halt> {
    let from = g.state.hero.place;
    for _ in 0..FAR {
        let s = &g.state;
        if s.hero.at == to {
            return Ok(true);
        }
        let Some(path) = s.level().and_then(|l| route(l, s.hero.at, to, &s.way(&s.boulders()))) else {
            return Ok(false);
        };
        let open = |q: &Square| {
            let shut = matches!(s.level().map(|l| l.terrain(*q)), Some(Terrain::Door(_)));
            s.monster_at(*q).is_none() && !shut
        };
        if path.len() > FAR || s.spared().contains(&path[0].1) {
            return Ok(false);
        }
        let first = path[0].0;
        let request = if s.monster_at(path[0].1).is_some() {
            let hp = 0;
            Request::Fight {
                direction: first,
                count: 2,
                hp,
            }
        } else if !open(&path[0].1) {
            Request::keys(first.key())
        } else {
            let keys = path.iter().take_while(|(_, q)| open(q)).map(|(d, _)| *d).collect();
            Request::Steps { keys, near: None }
        };
        g.play(request).await?;
        if g.state.hero.place != from {
            return Ok(false);
        }
    }
    Ok(false)
}

/// Writes the name in the dust underfoot.
pub async fn write(g: &mut Game) -> Result<(), Halt> {
    g.keys("E-").await?;
    for _ in 0..5 {
        let Some(asked) = g.state.view.prompt.clone() else {
            break;
        };
        let keys = match () {
            _ if asked.contains("add to the current") => "n",
            _ if asked.contains("want to write") || asked.contains("want to engrave") => r"Elbereth\r",
            _ if asked.contains('?') => r"\e",
            _ => " ",
        };
        g.keys(keys).await?;
    }
    Ok(())
}

/// Writes it where it stands, unless it reads it there or somebody near does not heed it. Says whether it did.
pub async fn ward(g: &mut Game) -> Result<bool, Halt> {
    if g.state.here("Elbereth") || !g.state.heeds() {
        return Ok(false);
    }
    write(g).await?;
    Ok(true)
}

/// Zaps a wand at who comes, the `nth` of all it may be good for: most of them it does not know till then. For copies alone.
pub async fn zap(c: &mut Game, nth: usize) -> Result<bool, Halt> {
    let s = &c.state;
    if s.view.engulfed || !s.pressed(4) {
        return Ok(false);
    }
    let idle = [
        Kind::WAN_DIGGING,
        Kind::WAN_WISHING,
        Kind::WAN_OPENING,
        Kind::WAN_CREATE_MONSTER,
    ];
    let good = |i: &&Item| {
        i.kind.class() == Class::Wand && !idle.contains(&i.kind) && s.granter().is_none_or(|w| w.id != i.id)
    };
    let wands: Vec<char> = s.pack.items.iter().filter(good).filter_map(|i| i.letter).collect();
    // A stray blow of force would break the bridge that a tune lets down and shuts.
    let force = if s.at_castle() && s.pack.find(super::loot::plays).is_some() {
        Some(Kind::WAN_STRIKING)
    } else {
        None
    };
    let wands: Vec<char> = if force.is_some() {
        let known = |i: &&Item| good(i) && !i.kind.is_unknown() && Some(i.kind) != force;
        s.pack.items.iter().filter(known).filter_map(|i| i.letter).collect()
    } else {
        wands
    };
    let near = s.foes_in(4).filter_map(|m| s.hero.at.toward(m.at));
    let line = near.max_by_key(|d| s.foes_in(7).filter(|m| s.hero.at.toward(m.at) == Some(*d)).count());
    let (Some(l), Some(dir)) = (wands.get(nth % wands.len().max(1)).copied(), line) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    c.keys(format!("z{l}")).await?;
    if c.state.view.prompt.as_deref().is_some_and(|p| p.contains("direction")) {
        c.keys(dir.key()).await?;
    } else if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    Ok(c.state.hero.turn > turn)
}

/// Takes its own weapon in hand again, after a dig: a pick-axe hits seldom and lightly.
pub async fn arm(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let held = s.pack.wielded();
    let free = held.is_none_or(|w| !w.cursed()) && !s.hero.polymorphed && !s.view.engulfed;
    let now = held.map_or(0, |w| blade(s.hero.role, w.kind));
    if s.martial() && free && now > 0 && s.pressed(6) {
        g.keys("w-").await?;
        return Ok(g.state.pack.wielded().is_none());
    }
    let own = s
        .weapon()
        .filter(|w| free && blade(s.hero.role, w.kind) > now && s.pressed(6))
        .and_then(|i| i.letter);
    let Some(l) = own else { return Ok(false) };
    g.keys(format!("w{l}")).await?;
    Ok(g.state.pack.wielded().is_some_and(|w| w.letter == Some(l)))
}

/// Fights what stands beside the hero, and gets away from it when that goes badly.
pub async fn stand(g: &mut Game) -> Result<bool, Halt> {
    if guarded(&g.state) {
        g.keys(r"Croesus\r").await?;
        return Ok(true);
    }
    if away(g).await? {
        return Ok(true);
    }
    // A god cures it of the beast it turns into, whose load would crush it, and of what kills it soon (`pray.c`).
    let beast = g.state.hero.lycanthrope && !g.state.pressed(3);
    let dying = g.state.hero.is(Conditions::DEADLY);
    if (beast || dying) && prayer_heard(&g.state) {
        g.keys(r"#pray\ry").await?;
        return Ok(true);
    }
    arm(g).await?;
    match crate::moves::steady(g).await {
        Err(Halt::Stopped(why)) if beside(&g.state).is_some() => {
            if away(g).await? {
                Ok(true)
            } else {
                Err(why.into())
            }
        }
        done => done.map(|()| false),
    }
}
