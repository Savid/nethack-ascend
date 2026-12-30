//! Orcus, slain on the way down: he waits on the stairs down of his town till he sees who comes, and follows whoever stands beside him. On the level
//! below he turns to stone on a cockatrice, far from the shades of his town, and the way up through that is open to a teleport from then on.

use std::collections::{BTreeMap, BTreeSet};

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};

use super::live::shifted;
use super::{loot, shape};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Species};
use crate::geom::{Branch, Place, Spot, Square};
use crate::legs::climb;
use crate::map::Level;
use crate::map::route::{Reach, Way};
use crate::moves::walk;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::push::advance;
use crate::state::{Form, State};
use crate::text::Hunger;

/// The levels below those that may be his town (`dungeon.lua`).
const BELOW: std::ops::RangeInclusive<u8> = 11..=16;

/// What it did to draw him down, and what is left to do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lure {
    /// The levels from which it tried.
    pub levels: BTreeSet<u8>,
    /// Where he turned to stone on it, till it has seen to that.
    statue: Option<Spot>,
    /// Where it took a body too small for its armor, till it is itself again and has that back.
    shed: Option<Spot>,
}

/// What a copy came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Went {
    /// He isn't on the level above.
    Nobody,
    /// He is, and did not come along.
    Stayed,
    /// He came along, and the copy got no such body.
    Same,
    /// He came along and lives.
    Lives,
    Slain,
}

fn slew(s: &State) -> bool {
    s.kills.iter().any(|k| k.species == Species::ORCUS)
}

impl State {
    /// Whether it is on its way down with the Candelabrum, before the ritual.
    pub fn descends(&self) -> bool {
        let r = self.pack.relics();
        self.ruleset.finds_gear && self.in_branch(Branch::Gehennom) && r.candelabrum && !r.amulet && !self.invoked()
    }

    /// The stairs up from where it may draw him down, once on each level: near ones that it knows. It has a body for that, one for what comes after
    /// it and one for its leap.
    fn lures(&self) -> Option<Square> {
        const NEAR: u32 = 40;
        const BODIES: u32 = 3;
        let here = self.hero.place;
        let up = self.level().and_then(Level::up)?;
        let above = Place::new(here.branch, here.level.checked_sub(1)?);
        // Neither the Wizard's Tower nor another level that it knows by name is his town.
        let other = self.dungeon.tower(above) == Some(true)
            || self.dungeon.level(above).is_some_and(|l| !l.special.is_empty())
            || self.found.town.is_some_and(|t| t != above.level);
        let due = self.descends() && BELOW.contains(&here.level) && !other && !slew(self);
        let hands = self.hero.form.is_none_or(Form::hands);
        let able = self.chooses() && self.remakes() > 0 && self.remakes() + 3 * self.fills() >= BODIES && hands;
        let calm = !self.pressed(2) && !self.view.engulfed && self.view.prompt.is_none() && self.view.status.is_some();
        // Its own HP are few all the way down, in 12 heroes of 23 under 30, and it has the next body for when this one ends.
        let whole = !self.hero.below(60) && self.hero.hunger < Hunger::Hungry;
        if !(due && able && calm && whole) || self.found.lure.as_ref().is_some_and(|l| l.levels.contains(&here.level)) {
            return None;
        }
        let reach = Reach::new(self.level()?, self.hero.at, &self.way(&[]));
        reach.cost(up).filter(|c| *c <= NEAR).map(|_| up)
    }
}

/// Draws Orcus down from his town and stones him, where copies find him right above. Says whether it did something. It is made here and not where it
/// is waited for, as a thread's stack has little left there.
#[inline(never)]
pub fn draw(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(drawn(g))
}

async fn drawn(g: &mut Game) -> Result<bool, Halt> {
    const FIRST: usize = 16;
    const EACH: usize = 64;
    const SETS: usize = 6;
    if g.copy {
        return Ok(false);
    }
    if waits(g).await? || open(g).await? {
        return Ok(true);
    }
    let Some(up) = g.state.lures() else { return Ok(false) };
    let s = &g.state;
    let (here, turn, had, charges) = (s.hero.place, s.hero.turn, s.pack.relics(), s.remakes());
    // A life that ends in this is no reason for the next to try it again (`ground.rs`).
    g.state.found.lure.get_or_insert_default().levels.insert(here.level);
    let (mut came, mut seen, mut best, mut first, mut ends) = (0, 0, None, 0, BTreeMap::new());
    // Of the cockatrices and of the dragons those that slew him, and those that lived through what came after.
    let mut slew_him = [[0u32; 2]; 2];
    for n in 0..=SETS {
        let count = if n == 0 { FIRST } else { EACH };
        let set = g.copies_from(first, count, "Orcus drawn down", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                fetch(c, up, i).await
            })
        });
        first += count;
        let judge = |t: &Tried<Went>| {
            came += usize::from(t.out.is_ok());
            seen += usize::from(t.out.as_ref().is_ok_and(|w| *w != Went::Nobody));
            if let Ok(w) = &t.out {
                *ends.entry(*w).or_insert(0u32) += 1;
            }
            let whole = t.state.pack.relics().cover(had) && t.state.hero.place == here && !t.died();
            if slew(&t.state) {
                let kind = &mut slew_him[t.index % 2];
                kind[0] += 1;
                kind[1] += u32::from(whole);
            }
            if t.out != Ok(Went::Slain) || !whole {
                return Verdict::Never;
            }
            let crowd = t.state.foes_in(2).count() as i64;
            let hp = i64::from(t.state.hero.hp) + i64::from(t.state.hero.own_hp().0);
            let worn = t
                .state
                .pack
                .items
                .iter()
                .filter(|i| i.kind.class() == Class::Armor)
                .count() as i64;
            Verdict::Worth(hp + 20 * worn + 40 * i64::from(t.state.remakes()) - 30 * crowd)
        };
        set.better(&mut best, judge).await;
        // Most copies that come up see him at once, where he is. The first few only look.
        if n > 0 && best.is_some() || 3 * seen <= came {
            break;
        }
    }
    let slain = best.is_some();
    tracing::info!(came, ?ends, ?slew_him, slain, tried = first, charges, turn, text = %g.state.progress().summary, "Orcus drawn down");
    let Some((_, best)) = best else { return Ok(false) };
    let left = best.state.found.lure.clone();
    let count = |s: &State, class| s.pack.items.iter().filter(|i| i.kind.class() == class).count();
    let (wands, armor) = (count(&g.state, Class::Wand), count(&g.state, Class::Armor));
    g.replay(best.log).await?;
    // One that came to something else than its copy did sees to the rest itself.
    if matches!(g.state.hero.form, Some(Form::Cockatrice | Form::Dragon)) {
        settles(&mut g.state, up);
    } else {
        g.state.found.lure = left;
    }
    let (wands, armor) = (
        (wands, count(&g.state, Class::Wand)),
        (armor, count(&g.state, Class::Armor)),
    );
    tracing::info!(same = slew(&g.state), ?wands, ?armor, form = ?g.state.hero.form, turns = g.state.hero.turn - turn, hp = ?g.state.hero.own_hp(), foes = %g.state.about(), text = %g.state.progress().summary, "Orcus slain");
    Ok(true)
}

/// A copy's way up to him and down again, and its turns as a cockatrice beside him: whoever strikes one with a bare hand or a sting turns to stone, and
/// so does who it touches (`mhitu.c` `passiveum`, `uhitm.c`). It changes below: so small a body gets no pack up a stair (`hack.c` `weight_cap`).
async fn fetch(c: &mut Game, up: Square, i: usize) -> Result<Went, Halt> {
    const STEPS: u16 = 40;
    const LOOKS: usize = 4;
    const TURNS: i64 = 12;
    let here = c.state.hero.place;
    let near = |s: &State, n: u8| s.sees(Species::ORCUS, n);
    for idle in 0..STEPS {
        if c.state.hero.at == up || c.state.hero.place != here {
            break;
        }
        let way = Way {
            secrets: true,
            ..c.state.way(&[])
        };
        advance(c, up, way, idle / 8).await?;
    }
    if c.state.hero.at != up || c.state.hero.place != here {
        return Err(Stop::NoWay("the stairs up".to_owned()).into());
    }
    // Half of them slay him up there as a black dragon, as 15 copies of 100 did on the way up. That tears its armor and leaves nothing of his, and it
    // has some 100 HP to wait with till it has hands again.
    let dragon = i % 2 == 1;
    if dragon && !shape::burst(c, Form::Dragon).await? {
        return Ok(Went::Same);
    }
    // He may have followed it down already.
    if !near(&c.state, 1) {
        c.keys("<").await?;
        if c.state.hero.place == here {
            return Err(Stop::Stuck("the stairs up".to_owned()).into());
        }
        // He stands on the other end of these stairs, and is moved off them as somebody comes. He follows once he has seen who it is, which takes him
        // a turn of his own (`dog.c` `keepdogs`, `monmove.c` `dochug`): of 338 copies that left at once none had him with it.
        for _ in 0..if dragon { 0 } else { i / 2 % LOOKS } {
            c.keys("ms").await?;
        }
        if !near(&c.state, 8) {
            return Ok(Went::Nobody);
        }
        if dragon && climb::slay(c).await.is_err() {
            return Ok(Went::Lives);
        }
        c.keys(">").await?;
    }
    if dragon && !slew(&c.state) && climb::slay(c).await.is_err() {
        return Ok(Went::Lives);
    }
    if c.state.hero.place != here || !dragon && !near(&c.state, 2) {
        return Ok(Went::Stayed);
    }
    if !dragon && !shape::burst(c, Form::Cockatrice).await? {
        return Ok(Went::Same);
    }
    let end = c.state.hero.turn + TURNS;
    while c.state.hero.turn < end && c.state.hero.form == Some(Form::Cockatrice) && !slew(&c.state) {
        let at = c.state.around.nearest(Species::ORCUS, c.state.hero.at);
        let dir = at
            .and_then(|at| c.state.hero.at.toward(at))
            .filter(|_| !i.is_multiple_of(8));
        match dir.filter(|_| near(&c.state, 1)) {
            Some(dir) => c.keys(format!("F{}", dir.key())).await?,
            None => c.keys("ms").await?,
        }
    }
    if !slew(&c.state) {
        return Ok(Went::Lives);
    }
    // It plays on till it stands there in a body for the way, with what fell off it and his wand: a Wizard went on as the copy that slew him, with 8 HP
    // as a cockatrice and 3 of his own, and a gargoyle had him in the next turns.
    const CALLS: usize = 300;
    settles(&mut c.state, up);
    for _ in 0..CALLS {
        let did = match waits(c).await {
            Ok(false) => open(c).await,
            did => did,
        };
        match did {
            Ok(true) => {}
            // What it could not do there is no reason to throw him away.
            Ok(false) | Err(Halt::Stopped(_) | Halt::Refused(_)) => break,
            Err(halt) => return Err(halt),
        }
    }
    if c.state.hero.form.is_none() && c.state.hero.below(60) {
        shape::burst(c, Form::Lich).await?;
    }
    Ok(Went::Slain)
}

/// Notes what is left to do where he turned to stone.
fn settles(s: &mut State, up: Square) {
    let place = s.hero.place;
    if let Some(at) = s.kills.iter().rfind(|k| k.species == Species::ORCUS).map(|k| k.at) {
        let lure = s.found.lure.get_or_insert_default();
        (lure.statue, lure.shed) = (Some(at), Some(Spot { place, at: up }));
    }
}

/// Waits for the end of the body that it took for him, which can move nowhere under the pack and has no hands, and takes up what fell off it. Says whether
/// it did something.
async fn waits(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shed = s.found.lure.as_ref().and_then(|l| l.shed);
    let Some(shed) = shed.filter(|at| at.place == s.hero.place) else {
        return Ok(false);
    };
    if !s.descends() || s.view.engulfed || s.view.prompt.is_some() {
        return Ok(false);
    }
    if matches!(s.hero.form, Some(Form::Cockatrice | Form::Dragon)) {
        let turn = s.hero.turn;
        // A dragon bites who stands beside it. Who strikes the other turns to stone.
        let bites = s.hero.form == Some(Form::Dragon);
        let foe = s
            .foes_in(1)
            .next()
            .and_then(|m| s.hero.at.toward(m.at))
            .filter(|_| bites);
        match foe {
            Some(dir) => g.keys(format!("F{}", dir.key())).await?,
            None => g.play(Request::search(if s.pressed(3) { 1 } else { 20 })).await?,
        }
        return Ok(g.state.hero.turn > turn);
    }
    if s.pressed(1) {
        return Ok(false);
    }
    // A life that began again from there may be itself again elsewhere: a Knight's lost Excalibur and all of her armor so.
    if s.hero.at != shed.at {
        let turn = s.hero.turn;
        match walk(g, shed.at, "what fell off it").await {
            Err(Halt::Stopped(_)) if g.state.hero.turn == turn => {
                g.state.found.lure.get_or_insert_default().shed = None;
                return Ok(false);
            }
            Err(Halt::Stopped(_)) => return Ok(true),
            went => went?,
        }
        if g.state.hero.at != shed.at {
            return Ok(true);
        }
    }
    g.state.found.lure.get_or_insert_default().shed = None;
    const HEAVY: [&str; 6] = ["rock", "boulder", "statue", "corpse", "chest", "box"];
    loot::pick_all(g, |_, name| !HEAVY.iter().any(|w| name.contains(w))).await?;
    if !g.copy {
        tracing::info!(load = ?g.state.hero.load, text = %g.state.progress().summary, "in its own body again");
    }
    Ok(true)
}

/// Breaks what is left of him for the wand that he always has (`makemon.c` `m_initweap`): his statue holds it. Only what digs by hand does that. Says
/// whether it did something.
async fn open(g: &mut Game) -> Result<bool, Halt> {
    const BLOWS: usize = 12;
    let s = &g.state;
    let left = s.found.lure.as_ref().filter(|l| l.shed.is_none());
    let Some(spot) = left.and_then(|l| l.statue) else {
        return Ok(false);
    };
    let pick = s.pack.find(|i| i.kind == Kind::PICK_AXE).and_then(|i| i.letter);
    let hands = s.hero.form.is_none_or(Form::hands) && !s.hero.polymorphed;
    let dir = s.hero.at.toward(spot.at).filter(|_| s.hero.at.dist(spot.at) == 1);
    let calm = !s.pressed(3) && !s.view.engulfed && s.view.prompt.is_none();
    if s.hero.place == spot.place && !calm {
        return Ok(false);
    }
    g.state.found.lure.get_or_insert_default().statue = None;
    let (Some(l), Some(dir), true) = (pick, dir, hands && g.state.hero.place == spot.place) else {
        return Ok(false);
    };
    let turn = g.state.hero.turn;
    let mut broke = false;
    for _ in 0..BLOWS {
        g.keys(format!("a{l}")).await?;
        if !g
            .answer("In what direction do you want to dig", dir.key().to_string())
            .await?
        {
            break;
        }
        broke = g
            .state
            .view
            .messages
            .iter()
            .any(|m| m.contains("statue") && (m.contains("shatter") || m.contains("break")));
        if broke || g.state.pressed(2) {
            break;
        }
    }
    if broke {
        g.keys(format!("m{}", dir.key())).await?;
        loot::pick_all(g, |_, name| name.contains(" wand")).await?;
    }
    if !g.copy {
        tracing::info!(broke, turns = g.state.hero.turn - turn, said = ?g.state.view.messages, text = %g.state.progress().summary, "the statue of Orcus");
    }
    Ok(g.state.hero.turn > turn)
}
