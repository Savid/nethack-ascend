//! Orcus' town before the Amulet. Of 19 heroes that came up to it with the Amulet and found him alive nine were not past it within a minute.
//! One that holds the Book goes to the level below the town first and has copies slay him from the stairs, while nothing throws it back and its leaps still
//! work. He comes to whoever holds the Book until the ritual is done, as he does to whoever holds the Amulet (`wizard.c` `strategy`), so that before it has
//! the Book the same copies would have to look for him.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::live::shifted;
use super::trek;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Species};
use crate::geom::{Branch, Place, Square};
use crate::legs::climb;
use crate::look;
use crate::map::Level;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Form, State};

/// How long it may take in all lives together, after which the hero goes on as if there were no town.
pub const LONG: Duration = Duration::from_secs(60);
/// How often the game may come out other than the copy that slew him, or no copy slay him.
const TRIES: u8 = 3;
/// How often it may look in vain for the stairs up of the level below: a Knight stood in a pocket of it for a minute.
const LOOKS: u8 = 2;
/// How far it goes up on foot for it, in levels whose stairs it knows. Before the ritual it is over one in a second or two.
const FAR: u8 = 12;

/// How far it is with that, over its lives.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Errand {
    /// When it first set out.
    pub begun: Option<Duration>,
    lives: u8,
    tries: u8,
    looks: u8,
    /// Whether copies went to look for the town's stairs up.
    looked: bool,
    /// The levels from below which no copy slew him.
    vain: Vec<u8>,
    over: bool,
}

impl Errand {
    pub fn on(&self) -> bool {
        self.begun.is_some() && !self.over
    }

    /// What the life after one that ended as `line` takes over, from a save as `save`. One from before he was slain begins it anew: a hero went back for a
    /// scroll that lifts a curse, had used up his tries for him, and climbed with him alive.
    pub fn passes(line: &State, save: &State) -> Errand {
        let e = &line.found.stale.errand;
        let lives = e.lives + u8::from(e.on());
        if line.killed(Species::ORCUS).is_some() && save.killed(Species::ORCUS).is_none() {
            return Errand {
                lives,
                ..Errand::default()
            };
        }
        Errand { lives, ..e.clone() }
    }
}

impl State {
    /// Whether it sets out for him now, or is about it.
    pub fn goes_for_orcus(&self) -> bool {
        let e = &self.found.stale.errand;
        e.on() || e.begun.is_none() && self.wants_orcus() && self.orcus_stop().is_some()
    }

    /// Whether he is still to be slain, by a hero with the Book that has bodies for it beside its last charge.
    fn wants_orcus(&self) -> bool {
        let r = self.pack.relics();
        let bound = r.book && !r.amulet && !self.invoked() && !self.wants_candles() && self.in_branch(Branch::Gehennom);
        let left = self.pack.charges(Kind::WAN_POLYMORPH);
        let able = self.chooses() && (left > 1 || self.charges() || self.morphs());
        bound && able && self.ruleset.finds_gear && self.killed(Species::ORCUS).is_none()
    }

    /// Which level it takes for his town. Where several may be it tries those that it has been on first, from the nearest one up.
    fn town_now(&self) -> Option<u8> {
        let vain = &self.found.stale.errand.vain;
        let mut may = climb::towns(self);
        may.retain(|l| !vain.contains(l));
        let seen = |l: &u8| self.dungeon.level(Place::new(Branch::Gehennom, *l)).is_some();
        let here = self.hero.place.level;
        match may[..] {
            [one] => Some(one),
            _ => may.into_iter().rfind(|l| *l < here && seen(l)),
        }
    }

    /// Where it goes for him next, if that is near enough: the level below his town, from whose stairs copies slay him. A town that it has never been in it
    /// comes to itself first, as no copy is the first on a level, and by a fall or a leap that takes it to where the stairs up are.
    fn orcus_stop(&self) -> Option<Place> {
        let town = self.town_now()?;
        let here = self.hero.place.level;
        let seen = self.dungeon.level(Place::new(Branch::Gehennom, town)).is_some();
        let level = if seen && here >= town { town + 1 } else { town };
        Some(Place::new(Branch::Gehennom, level)).filter(|to| self.is_near(*to))
    }

    /// Whether it is a short way up to that level or the next one down, or a leap that is not its last. Whoever has none goes down through the levels
    /// between anyhow.
    fn is_near(&self, to: Place) -> bool {
        let here = self.hero.place.level;
        // One whose stairs up nobody saw counts twice.
        let cost = |l: u8| {
            let level = self.dungeon.level(Place::new(Branch::Gehennom, l));
            if level.is_some_and(|l| l.up().is_some()) { 1 } else { 2 }
        };
        let new = u8::from(self.dungeon.level(to).is_none());
        let climbs = here >= to.level && new + (to.level + 1..=here).map(cost).sum::<u8>() <= FAR;
        let depth = self.dungeon.depth(to);
        here + 1 == to.level || climbs || self.spares_leap(depth) && self.leaps(depth)
    }

    /// Whether it leaps there on that errand: one more is left for the way down to the square, and a body beside the last charge, and it is no short way up.
    pub fn spares_leap(&self, depth: i16) -> bool {
        const SHORT: i16 = 2;
        let body =
            self.pack.charges(Kind::WAN_POLYMORPH) > 2 || self.charges() || self.pack.ring(Kind::RIN_TELEPORT_CONTROL);
        self.leaps_held() > 1 && body && !(0..=SHORT).contains(&(self.depth() - depth))
    }

    /// All that it holds, by kind: how many, and the charges of those that have some.
    pub fn holdings(&self) -> String {
        let mut all: BTreeMap<String, (u32, i32)> = BTreeMap::new();
        for i in self.pack.all() {
            let known = i.kind.info().name;
            let name = if known.is_empty() { i.look.as_str() } else { known };
            let cursed = if i.cursed() { "cursed " } else { "" };
            let held = all.entry(format!("{cursed}{:?} {name}", i.kind.class())).or_default();
            *held = (held.0 + i.count, held.1 + i32::from(i.spe));
        }
        let told = |(name, (n, spe)): (String, (u32, i32))| match spe {
            0 => format!("{n} {name}"),
            spe => format!("{n} {name} ({spe})"),
        };
        all.into_iter().map(told).collect::<Vec<_>>().join(", ")
    }
}

/// Whether the hero stays up here for him. Its time and its lives count from now on, also where it does not get away from those about it.
pub fn holds(g: &mut Game) -> bool {
    if !g.state.goes_for_orcus() {
        return false;
    }
    begins(g);
    !late(g)
}

/// When it set out for him, which is now if it has not yet.
fn begins(g: &mut Game) -> Duration {
    if let Some(begun) = g.state.found.stale.errand.begun {
        return begun;
    }
    let now = g.clock.now();
    let s = &mut g.state;
    s.found.stale.errand.begun = Some(now);
    s.found.lorded = None;
    tracing::info!(to = ?s.orcus_stop(), form = ?s.hero.form, hp = s.hero.hp, turn = s.hero.turn, leaps = s.leaps_held(), holds = %s.holdings(), text = %s.progress().summary, "before Orcus");
    now
}

/// Whether it had its time for him.
fn late(g: &Game) -> bool {
    let begun = g.state.found.stale.errand.begun;
    begun.is_some_and(|begun| g.past(begun, LONG))
}

/// Goes to the level below his town, has copies slay him from there, and learns where the stairs up of the town are if nobody saw them. Gives it up after a
/// while, and the hero goes down to the ritual as it is.
pub async fn first(g: &mut Game) -> Result<(), Halt> {
    let now = g.clock.now();
    let begun = begins(g);
    let late = late(g);
    let s = &g.state;
    let slain = s.killed(Species::ORCUS).map(|k| k.at.place);
    let down = s
        .level()
        .is_some_and(|l| l.stairs.iter().any(|w| !w.up && w.at == s.hero.at));
    if slain == Some(s.hero.place) && down && s.view.prompt.is_none() && !s.view.engulfed {
        // Among the shades of his town nobody lasts.
        let turn = s.hero.turn;
        g.keys(">").await?;
        if g.state.hero.turn > turn {
            return Ok(());
        }
    }
    let s = &g.state;
    if slain.is_some() {
        // Either body has no hands to dig or read with, and lasts for hundreds of turns.
        let paws = matches!(s.hero.form, Some(Form::Dragon | Form::Cockatrice));
        if paws && !s.pressed(5) && !s.view.engulfed {
            return g.play(Request::search(20)).await.map(|_| ());
        }
    }
    if let Some(town) = slain.filter(|_| !late)
        && learn(g, town).await?
    {
        return Ok(());
    }
    let s = &g.state;
    if let Some(to) = s.orcus_stop().filter(|_| !late && s.wants_orcus()) {
        if s.hero.place != to {
            let depth = s.dungeon.depth(to);
            return trek::to(g, depth).await;
        }
        let known = |s: &State| s.level().and_then(Level::up).is_some();
        if !known(s) {
            let went = look::look_for(g, "the stairs up", 1, known).await;
            let e = &mut g.state.found.stale.errand;
            if matches!(went, Err(Halt::Stopped(_))) {
                e.looks += 1;
                if e.looks >= LOOKS {
                    e.vain.push(to.level - 1);
                }
            }
            return went;
        }
        if climb::slays(g).await? {
            // The game came out other than the copy did.
            if g.state.found.lorded == Some((to, false)) && g.state.killed(Species::ORCUS).is_none() {
                g.state.found.stale.errand.tries += 1;
                if g.state.found.stale.errand.tries < TRIES {
                    g.state.found.lorded = None;
                }
            }
            return Ok(());
        }
        if !known(&g.state) || g.state.level().and_then(Level::up) != Some(g.state.hero.at) {
            // It did not come to the stairs, which says nothing of him.
            climb::forgets_lord(&mut g.state);
            return Err(Stop::Fight.into());
        }
        // Copies made a moment later have other dice.
        g.state.found.stale.errand.tries += 1;
        if g.state.found.stale.errand.tries < TRIES {
            climb::forgets_lord(&mut g.state);
            return g.play(Request::search(1)).await.map(|_| ());
        }
        // He may live above another level that it knows.
        climb::forgets_lord(&mut g.state);
        g.state.found.stale.errand.vain.push(to.level - 1);
        return Ok(());
    }
    let s = &mut g.state;
    s.found.stale.errand.over = true;
    // What failed here says nothing of the climb, where all this is asked again.
    climb::forgets_lord(s);
    if let Some(town) = slain {
        s.found.town = Some(town.level);
    }
    let way = slain.and_then(|p| s.dungeon.level(p)?.up());
    let secs = now.saturating_sub(begun).as_secs();
    tracing::info!(slain = slain.is_some(), secs, lives = s.found.stale.errand.lives, ?way, form = ?s.hero.form, hp = s.hero.hp, turn = s.hero.turn, leaps = s.leaps_held(), holds = %s.holdings(), text = %s.progress().summary, "after Orcus");
    Ok(())
}

/// With him dead goes up into the town once, as a copy that saw its stairs up and lives. Whoever came down by them knows them. Says whether it went.
async fn learn(g: &mut Game, town: Place) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    let s = &g.state;
    let known = s.dungeon.level(town).is_some_and(|l| l.up().is_some());
    let on = s.hero.place == town || s.level().and_then(Level::up) == Some(s.hero.at);
    let beside = s.hero.place.level.abs_diff(town.level) <= 1;
    let shown = s.view.prompt.is_none() && !s.view.engulfed;
    if known || s.found.stale.errand.looked || !on || !beside || !shown || s.hero.below(60) {
        return Ok(false);
    }
    g.state.found.stale.errand.looked = true;
    let set = g.copies(COPIES, "the town's stairs up", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if c.state.hero.place != town {
                c.keys("<").await?;
            }
            let side = c.state.level().and_then(Level::upward).map(|x| Square::new(x, 11));
            let seen = |s: &State| s.level().and_then(Level::up).is_some();
            look::roam_for(c, i, look::LOOK, side, seen).await
        })
    });
    let judge = |t: &Tried<()>| {
        let s = &t.state;
        match t.out {
            Ok(()) if !t.died() && s.hero.place == town && !s.hero.below(40) => Verdict::Worth(s.hero.hp.into()),
            _ => Verdict::Never,
        }
    };
    let best = set.best(judge).await;
    tracing::info!(found = best.is_some(), text = %g.state.progress().summary, "a look for the stairs up of Orcus' town");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    Ok(true)
}

/// Tells what it holds as it has the Amulet, once.
pub fn lifted(s: &mut State) {
    if !s.found.bears {
        s.found.bears = true;
        let slain = s.killed(Species::ORCUS).is_some();
        tracing::info!(slain, form = ?s.hero.form, hp = s.hero.hp, turn = s.hero.turn, leaps = s.leaps_held(), holds = %s.holdings(), text = %s.progress().summary, "with the Amulet");
    }
}
