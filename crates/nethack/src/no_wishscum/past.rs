//! The way past what it grows on: the Quest first, for its Bell, while it is still above Medusa's level. No hero that has not wished
//! for the means crosses the water there on its way back up. Then the Castle, and on from there.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use serde::{Deserialize, Serialize};

use super::live::{apart, search, shifted, stretch};
use super::{brawl, castle, flee, jump, loot, quest, scribe, shape, sortie, tower};
use crate::call::{self, Decision, Move};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Species};
use crate::dice;
use crate::geom::{Branch, CELLS, Place, Shown, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::planes::{AIR, EARTH, FIRE, WATER, cross, feels, haunted, leaves, lurks};
use crate::legs::{climb, sanctum};
use crate::look::map_told;
use crate::map::route::{Reach, Way, route};
use crate::map::{Level, Terrain, TrapKind};
use crate::moves::{SLIM, back, beside, mend, take_stairs, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{self, advance, care};
use crate::scout::scout;
use crate::state::{Bless, Form, Item, State};
use crate::text::Conditions;

/// The copies of a look for the portal, and how long that takes at the most.
const COPIES: usize = 48;
const LONGEST: Duration = Duration::from_secs(15);
/// The times that it is asked for a look at the same floor for each one that it takes.
const AGAIN: u8 = 4;
/// Looks for the stairs up in vain, after which it goes on without the Bell.
const VAIN: u8 = 12;

impl State {
    /// Where the level's magic portal is, once somebody has seen it.
    pub fn portal_here(&self) -> Option<Square> {
        Some(self.level()?.trap_of(TrapKind::MagicPortal)?.at)
    }

    /// Whether it goes for the Bell now: once it has had the Castle's wand, whatever it holds before that. A wand of polymorph and the ring to
    /// choose the body decide the Quest, and those who had both by the 14th level went there first: 30 of 45 came to the Castle, half of them
    /// after 340 seconds, and one had its wand in five minutes. Of 152 others 116 came there, half after 259, and 36 had it.
    pub fn quests(&self) -> bool {
        // One that was let in goes on.
        let inside = self.in_branch(Branch::Quest) && self.legs.quest.admitted;
        (self.reached.contains(&Goal::Wand) || inside) && self.lacks_bell()
    }

    /// Whether the Quest is still before it, now or once it has the Castle's wand.
    pub fn lacks_bell(&self) -> bool {
        !self.reached.contains(&Goal::Bell) && !self.found.quit && quest::walks(self)
    }

    /// Whether it will come back up from the level below, and so has to come to that by the stairs.
    pub fn returns(&self) -> bool {
        let portal = self.dungeon.way_into(Branch::Quest).map(|(from, _)| from.level);
        self.in_branch(Branch::Doom) && self.quests() && portal.is_some_and(|p| self.hero.place.level >= p)
    }

    /// The level of the Quest's portal, while it is there that the hero goes next.
    pub fn errand(&self) -> Option<Place> {
        let back = self.jumps();
        let due = self.quests() && (back || self.reached.contains(&Goal::Xl));
        let (outside, _) = self.dungeon.way_into(Branch::Quest).filter(|_| due)?;
        // One that turned back in the Valley was taken for thrown out of Gehennom, and sent there again from a save.
        (back || !self.past_medusa() && !self.in_gehennom()).then_some(outside)
    }

    /// How far on it is with what it goes for, beside what it has grown to.
    pub fn on_way(&self) -> i64 {
        let place = self.hero.place;
        // One that gave the Quest up is further on than it was in there, or its seat would go back into it for ever.
        let done = if self.found.quit || self.found.quits { 3000 } else { 0 };
        // The wish of Vlad's throne comes once: lines that had it went back to a save before it, and fought for it again.
        let done = done + if self.found.throned.is_some() { 100 } else { 0 };
        done + match self.errand() {
            // On the way back each level nearer the portal is a gain, and to be out of it one more.
            _ if place.branch == Branch::Quest && self.homeward() => -20 * i64::from(place.level),
            _ if place.branch == Branch::Quest => {
                let beaten = self.killed(self.hero.role.info().nemesis).is_some();
                2000 + 20 * i64::from(place.level) + 100 * (i64::from(self.legs.quest.admitted) + i64::from(beaten))
            }
            _ if self.reached.contains(&Goal::Wand) => 1000 + 10 * self.along(),
            Some(to) => 250 - 5 * i64::from((self.dungeon.depth(to) - self.depth()).abs()),
            None => 5 * i64::from(self.depth()) + self.siege(),
        }
    }
}

/// Goes on toward the Quest and through it, or by the other rulesets' way past the Castle. Says whether there was anything to do.
pub async fn on(g: &mut Game) -> Result<bool, Halt> {
    // Whatever says that it did something and did not is asked again on the same turn, for ever: two heroes of twenty stood so for a minute.
    const SAME: u8 = 8;
    let (turn, (last, times)) = (g.state.hero.turn, g.state.found.still);
    g.state.found.still = (turn, if last == turn { times.saturating_add(1) } else { 0 });
    if g.state.found.still.1 > SAME && g.state.view.prompt.is_none() {
        g.play(Request::search(1)).await?;
        return Ok(true);
    }
    loot::scatter(g).await?;
    if tower::snuff(g).await? || tower::enthrone(g).await? || tower::withdraw(g).await? {
        return Ok(true);
    }
    let place = g.state.hero.place;
    // As soon as the wand has granted what it does, but for one that goes up from there first: deeper down nothing leaves it the turns.
    if g.state.grown_up() && !g.state.jumps() && scribe::supply(g).await? {
        return Ok(true);
    }
    // One that lacks the Bell and is above Medusa's level again grows there till the Quest takes it.
    let bound = !g.state.quests() || g.state.past_medusa();
    let past = g.state.grown_up() && g.state.errand().is_none() && bound;
    if !past && g.state.errand() == Some(place) {
        quest::tires(g);
    }
    let Some(to) = g.state.errand().or(past.then_some(place)) else {
        return Ok(false);
    };
    // What takes it to the temple is made before the ritual, where it is calm: beside the stairs down after it there was no floor for a pile, or a
    // crowd stood about it.
    let s = &g.state;
    let near = s.pack.relics().book && !s.invoked() && s.dungeon.vibrating() == Some(place) && !s.hexed();
    if near && jump::plods(s) && (scribe::wing(g).await? || scribe::flights(g).await?) {
        return Ok(true);
    }
    if loot::tidy(g).await? || shape::veil(g).await? || past && shape::shift(g).await? {
        return Ok(true);
    }
    if jump::up(g).await? {
        return Ok(true);
    }
    mend(g, 80).await?;
    let went = match () {
        // Whoever has no way back up to the Quest goes on down without its Bell.
        _ if past && g.state.in_branch(Branch::Doom) && !g.state.pack.relics().amulet && g.state.errand().is_none() => {
            castle::fall(g).await
        }
        _ if past && g.state.wants_candles() => tower::candles(g).await,
        // Down there each leg tries its own ways in copies.
        _ if past => match call::next(&g.state, None) {
            Decision::Play(m) => {
                let r = g.state.pack.relics();
                let m = match m {
                    Move::Steady if g.state.presses_on() && r.book => Move::Invoke,
                    Move::Steady if g.state.presses_on() && r.candelabrum => Move::Book,
                    Move::Steady if g.state.presses_on() => Move::Vlad,
                    Move::Quest if g.state.errand().is_none() && !r.candelabrum => Move::Vlad,
                    Move::Quest if g.state.errand().is_none() && !r.book => Move::Book,
                    m => m,
                };
                tracing::info!(?m, text = %g.state.progress().summary, "a leg");
                played(m, g).await
            }
            Decision::Stuck(why) => Err(Stop::Stuck(why.text()).into()),
        },
        _ if !past && place == to && g.state.portal_here().is_none() => portal(g).await,
        _ if !past && place == to => quest::enter(g).await,
        _ if place.branch != to.branch => back(g).await,
        _ if place.level < to.level => return Ok(false),
        _ => up(g).await,
    };
    match went {
        // It goes on from here.
        Err(Halt::Stopped(Stop::Alone)) if past => Ok(true),
        // It may be that something stands in the way, or that the way is hidden.
        Err(Halt::Stopped(why)) => {
            tracing::info!(%why, text = %g.state.progress().summary, "a leg that ends");
            if matches!(why, Stop::Fight | Stop::Hurt) && g.state.pressed(2) {
                return brawl::out(g).await.map(|()| true);
            }
            stretch(g).await.map(|()| true)
        }
        went => went.map(|()| true),
    }
}

/// Leaps over the first levels of Gehennom to the first that may have the stairs to Vlad's Tower: Juiblex and the minotaurs of the
/// mazes between ended most lines that walked there. One that came to the Valley by a leap is a tengu still, and dazed: it takes one scroll
/// more. Says whether it did something for it.
pub async fn dive(g: &mut Game) -> Result<bool, Halt> {
    /// The tower's stairs are on one of the five from here (`dungeon.lua`).
    const FIRST: u8 = 9;
    let s = &g.state;
    let here = s.hero.place;
    let due = here.branch == Branch::Gehennom && here.level + 1 < FIRST && !s.pack.relics().candelabrum && s.grown_up();
    // It needs another body where it lands.
    let spare = s.remakes() > 1 || s.charges();
    // One that fell into the Valley with the scroll for the way up to the Quest read it to go further down, and there is no ritual without
    // the Bell.
    let portal = s.dungeon.way_into(Branch::Quest).map(|(from, _)| s.dungeon.depth(from));
    let back = here.branch == Branch::Gehennom && !s.pack.relics().candelabrum && s.quests() && s.chooses() && spare;
    if let Some(depth) = portal.filter(|d| back && !g.copy && s.leaps(*d)) {
        let went = jump::leap(g, depth).await?;
        tracing::info!(went, depth, text = %g.state.progress().summary, "a leap back up to the Quest");
        return Ok(went);
    }
    let depth = s.dungeon.depth(Place::new(Branch::Gehennom, FIRST));
    if g.copy || !due || !spare || s.keeps_leap() || s.found.dived == Some(here) || !s.leaps(depth) {
        return Ok(false);
    }
    g.state.found.dived = Some(here);
    let went = jump::leap(g, depth).await?;
    tracing::info!(went, blanks = g.state.blanks(), charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a leap down Gehennom");
    Ok(went)
}

impl State {
    /// Whether it has one more body at most, which is a vampire's then: that has all its HP again whenever it wants them.
    pub fn lasts(&self) -> bool {
        self.remakes() < 3 && !self.charges()
    }

    /// Whether it goes for the temple on foot, as the arch-lich it is, and keeps its charges for the high priest: before those who walk there
    /// have seen it the hall is all but empty, and one stood beside him thirty turns after it came down.
    pub fn strides(&self) -> bool {
        self.lasts() || !self.soothes() && !self.burrows()
    }

    /// Whether it has scrolls that water would wash blank and that it wants for the Sanctum or the way up.
    pub fn soaks(&self) -> bool {
        let dear = [Kind::SCR_CHARGING, Kind::SCR_TAMING, Kind::SCR_TELEPORTATION];
        self.pack.find(|i| dear.contains(&i.kind)).is_some()
    }
}

/// Brings it back to the stairs that the ritual opened, for a hero that no way on foot leads to: water lies all about them, and a wand sent
/// a Monk over that. She fought on its other side till she was dead, in 10 games of 10. Says whether it changed something.
async fn returns(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let Some(level) = s.level() else { return Ok(false) };
    let way = Way {
        secrets: true,
        ..s.way(&[])
    };
    let downs: Vec<Square> = level
        .stairs
        .iter()
        .filter(|w| !w.up && level.leads_on(w))
        .map(|w| w.at)
        .collect();
    let open = |to: &Square| *to == s.hero.at || route(level, s.hero.at, *to, &way).is_some();
    // There is one way down. Where it is told of more, one that it can walk to is looked at first.
    if let Some(near) = downs.iter().copied().find(open) {
        let place = s.hero.place;
        if downs.len() > 1 {
            Arc::make_mut(&mut g.state.dungeon).first_stairs(place, near);
        }
        return Ok(false);
    }
    // A xorn walks through it, but what it has written is blank then.
    let form = if s.soaks() || s.lasts() {
        Form::Vampire
    } else {
        Form::Xorn
    };
    Ok(!downs.is_empty() && shape::turn(g, form).await?)
}

/// Takes the stairs that the ritual opened under it, before anything it could fight there: what the Wizard sends comes without end, and
/// heroes were driven off those stairs. Hurt, it rests first where nothing is near. Says whether it went.
pub async fn plunge(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // Down there more comes than it can beat: heroes stood by the stairs and fought till they died. The way to the temple is played in
    // copies whole, which see to themselves, and only where none gets anywhere does it fight.
    let below = s.invoked() && !s.pack.relics().amulet && s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    if below && s.view.prompt.is_none() && s.view.status.is_some() {
        let home = s.level().and_then(Level::up).is_some_and(|up| up == s.hero.at);
        if home && !s.view.engulfed && s.sallies() && sortie::sally(g).await? {
            return Ok(true);
        }
        let s = &g.state;
        let up = s
            .level()
            .and_then(Level::up)
            .filter(|_| s.found.sorties.leads && s.burrows());
        if let Some(up) = up.filter(|_| !s.legs.sanctum.entered && !s.view.engulfed) {
            let went = sanctum::settle(g, up).await;
            tracing::info!(?went, at = ?g.state.hero.at, foes = %g.state.about(), text = %g.state.progress().summary, "back to the stairs");
            return match went {
                Err(Halt::Stopped(_)) => {
                    g.state.found.sorties.leads = false;
                    Ok(true)
                }
                went => went.map(|_| true),
            };
        }
        if shape::quicken(g).await? || shape::veil(g).await? {
            return Ok(true);
        }
        let s = &g.state;
        // Its own body is a crowd's in a turn or two, and a xorn's 40 HP are no more: one whose last xorn ended in the rock stood there for good.
        let worn = s.hero.form.is_none() || s.hero.form == Some(Form::Lich) && s.hero.below(30);
        if s.strides() && worn && s.remakes() > 1 && shape::remake(g, Form::Lich).await? {
            return Ok(true);
        }
        if sanctum::blink(g).await? {
            return Ok(true);
        }
        let s = &g.state;
        let makes = s.hero.form == Some(Form::Lich) && !s.legs.sanctum.entered && jump::plods(s);
        if makes && scribe::wing(g).await? {
            return Ok(true);
        }
        let s = &g.state;
        if !s.legs.sanctum.entered && !s.strides() && shape::turn(g, Form::Xorn).await? {
            return Ok(true);
        }
        // It needs all its HP among the priests. From the hall's edge it set out with half of them, a step at a time, and stood there till it was
        // dead: it waits in the rock above the temple, where nothing comes beside it, for a copy that goes all the way in.
        let s = &g.state;
        let fit = s.burrows() && !s.legs.sanctum.entered && !s.view.engulfed;
        if let Some(nest) = sanctum::nest(s).filter(|_| fit) {
            let spare = s.remakes() > 2 || s.charges();
            let (turn, at) = (s.hero.turn, s.hero.at);
            // One in four has under 30 HP, and is dead before it is through the hall.
            let frail = s.hero.hp_max < 45 && s.remakes() > 3;
            if s.buried() && (s.hero.below(80) && spare || frail) && shape::remake(g, Form::Xorn).await? {
                return Ok(true);
            }
            let there = at == nest;
            // The crowd that matters is the one between it and the temple: two scrolls went to those by the way there.
            if there && scribe::calm(g).await? {
                return Ok(true);
            }
            let went = match there {
                false => sanctum::settle(g, nest).await,
                true if g.state.hero.below(80) => g.play(Request::search(20)).await.map(|()| false),
                true => sanctum::dash(g).await,
            };
            tracing::info!(there, ?went, turns = g.state.hero.turn - turn, from = ?at, at = ?g.state.hero.at, ?nest, foes = %g.state.about(), text = %g.state.progress().summary, "in the rock by the temple");
            match went {
                Ok(false) if there && g.state.hero.turn == turn => {
                    g.state.found.sorties.failed();
                    g.play(Request::search(3)).await?;
                }
                Ok(_) => {}
                Err(Halt::Stopped(_)) if g.state.hero.turn == turn => return Ok(false),
                Err(Halt::Stopped(_)) => {}
                Err(halt) => return Err(halt),
            }
            return Ok(true);
        }
        let s = &g.state;
        let (turn, at) = (s.hero.turn, s.hero.at);
        // Heroes that went on there as the copy that came a step nearer were worn through beside him.
        if sanctum::inside(s) && !s.view.engulfed {
            if sanctum::seize(g).await? {
                return Ok(true);
            }
            g.state.found.balked += 1;
        }
        let went = sanctum::take(g).await;
        tracing::info!(?went, turns = g.state.hero.turn - turn, from = ?at, at = ?g.state.hero.at, foes = %g.state.about(), text = %g.state.progress().summary, "toward the temple");
        // Whoever gets on is not given up: some came through the rock to the temple's hall, and were called back from there.
        const ON: u8 = 8;
        let on = g.state.hero.at.x.abs_diff(at.x) >= ON;
        g.state.found.balked = if on { 0 } else { g.state.found.balked + 1 };
        return match went {
            Err(Halt::Stopped(_)) => Ok(false),
            went => went.map(|()| g.state.hero.turn > turn),
        };
    }
    let s = &g.state;
    let above = s.invoked() && !s.pack.relics().amulet && s.dungeon.vibrating() == Some(s.hero.place);
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if above && shown && loot::dine(g).await? {
        return Ok(true);
    }
    if above && shown && returns(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    let stairs = s.level().and_then(|l| l.way(false)).map(|w| w.at);
    let on = stairs == Some(s.hero.at);
    // What stands about it there is no reason to stay: a Knight fought on 40 squares from them till she was dead, in 16 games of 16.
    let goes = s.burrows() || s.hero.form.is_some() && !s.hero.below(30) && s.pressed(4);
    if let Some(to) = stairs.filter(|_| above && shown && !on && goes) {
        let turn = s.hero.turn;
        let went = if s.burrows() {
            sanctum::settle(g, to).await
        } else {
            sanctum::hurry(g, to).await
        };
        tracing::info!(?went, turns = g.state.hero.turn - turn, at = ?g.state.hero.at, ?to, foes = %g.state.about(), text = %g.state.progress().summary, "back to the stairs down");
        match went {
            Err(Halt::Stopped(_)) if g.state.hero.turn == turn => {}
            Err(Halt::Stopped(_)) => return Ok(true),
            went => return went.map(|_| true),
        }
    }
    let s = &g.state;
    // The Amulet grants scrolls of charging. The last one before is for the bodies it takes there.
    let had = s.pack.charges(Kind::WAN_POLYMORPH);
    let wand = s.takes_charge(Kind::WAN_POLYMORPH, i16::MAX);
    if let Some(wand) = wand.filter(|_| above && shown && had < 2 && s.charges() && !s.pressed(1)) {
        shape::charge(g, wand).await?;
        if g.state.pack.charges(Kind::WAN_POLYMORPH) > had {
            return Ok(true);
        }
    }
    let s = &g.state;
    // Whoever comes to those stairs is no reason to stay: a Knight was beaten off them as she fought there, and never came back to them.
    if above && on && shown && s.strides() {
        let whole = matches!(s.hero.form, Some(Form::Lich | Form::Vampire)) && !s.hero.below(60);
        // A vampire has some 55 HP. A Samurai went down as one 90 times, her charge kept for the worm, and never came to the temple: that one is
        // to be wrested from the empty wand beside him.
        let slight = s.hero.form.is_none() || s.hero.form == Some(Form::Vampire) && s.hero.hp_max < 80;
        if slight && s.remakes() > 0 && shape::turn(g, Form::Lich).await? {
            return Ok(true);
        }
        if whole && g.state.pressed(2) {
            if jump::plods(&g.state) && scribe::wing(g).await? || sanctum::lead(g).await? {
                return Ok(true);
            }
            return down(g).await;
        }
    }
    let s = &g.state;
    if above && shown && s.recovers() {
        let turn = s.hero.turn;
        let rest = Request::Rest {
            count: 40,
            near: Some(3),
        };
        g.play(rest).await?;
        return Ok(g.state.hero.turn > turn);
    }
    if above && shown && shape::veil(g).await? {
        return Ok(true);
    }
    if above && shown && scribe::arm(g).await? {
        return Ok(true);
    }
    // A lich teleports into the temple with it, and it goes on with him up from there.
    let s = &g.state;
    if above && shown && jump::plods(s) && (scribe::wing(g).await? || scribe::flights(g).await?) {
        return Ok(true);
    }
    let s = &g.state;
    if above && on && shown && s.sallies() {
        // Who came up after it is met there.
        if s.pressed(1) {
            return Ok(false);
        }
        sanctum::unburden(g).await?;
        if sortie::sally(g).await? {
            return Ok(true);
        }
    }
    let s = &g.state;
    if !above || !on || !shown || s.hero.below(60) && !s.pressed(3) {
        return Ok(false);
    }
    sanctum::unburden(g).await?;
    if sanctum::lead(g).await? {
        return Ok(true);
    }
    // The graves lie on the only way there, and nobody came through what rises from them. In the rock nothing follows.
    if !g.state.strides() && shape::turn(g, Form::Xorn).await? {
        return Ok(true);
    }
    down(g).await
}

/// Goes down the stairs that it stands on. Says whether it did.
async fn down(g: &mut Game) -> Result<bool, Halt> {
    let place = g.state.hero.place;
    match g.keys(">").await {
        Err(Halt::Refused(_)) => return Ok(false),
        went => went?,
    }
    tracing::info!(went = g.state.hero.place != place, text = %g.state.progress().summary, "down to the Sanctum");
    Ok(g.state.hero.place != place)
}

/// What the game draws where something unseen struck the hero.
const UNSEEN: char = 'I';

/// Whether those who stand near are worth a cockatrice though none of them is worth it alone. With the Amulet a set counts only if it was rid of one
/// that is: in six games 177 sets began beside others, and none of them could come to anything. Something unseen that struck it may be one, and on
/// Earth the Wizard is always about.
pub fn gathers(s: &State) -> bool {
    let amulet = s.pack.relics().amulet;
    let some = s.foes_in(if amulet { 4 } else { 1 }).filter(|m| m.petrifies()).count() > 1;
    some && (!amulet || s.depth() == EARTH || s.foes_in(1).any(|m| m.glyph == UNSEEN))
}

/// Lets who stands about it strike a cockatrice: bare hands, claws and teeth turn to stone on that, a prince of demons too (`mhitu.c`
/// `passiveum`), and so does who it touches. Copies change and wait first, and the game does so as the one that was rid of the worst. Says whether it did.
async fn petrify(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const SETS: usize = 2;
    const TURNS: usize = 8;
    const WAITS: usize = 12;
    const KOPS: usize = 4;
    /// Those worth a charge by themselves: they are beside the hero again wherever it goes, or shut its way.
    const WORST: [&str; 11] = [
        "Wizard of Yendor",
        "Orcus",
        "Baalzebub",
        "Asmodeus",
        "Demogorgon",
        "Dispater",
        "Geryon",
        "Yeenoghu",
        "arch-lich",
        "master lich",
        "minotaur",
    ];
    let s = &g.state;
    // A lord of demons is beside whoever has the Amulet a turn later.
    let far = if s.pack.relics().amulet { 4 } else { 1 };
    let near: Vec<&Monster> = s.foes_in(far).filter(|m| m.petrifies()).collect();
    // He makes himself invisible a turn or two after the hero comes to Earth, and is a mark of something unseen from then on. A Rogue with 14 charges died
    // beside such a mark in 60 lives, for 43 minutes, and was over all the Planes ten minutes after one of them found him in sight.
    let veiled =
        s.depth() == EARTH && haunted(s) && !s.hero.is(Conditions::BLIND) && !s.sees(Species::WIZARD_OF_YENDOR, far);
    let veiled = veiled && s.foes_in(far).any(|m| m.glyph == UNSEEN);
    let worst = veiled || near.iter().any(|m| WORST.iter().any(|w| m.name.contains(w)));
    let able = s.hero.form.is_none_or(Form::hands) && s.chooses() && !s.view.engulfed && s.view.prompt.is_none();
    // On the way up each charge is some levels.
    // With him gone nothing keeps the hero from teleporting to the stairs, and it wants no other body for that.
    // On Earth he is always there. Of heroes with two or three charges on Dlvl 1 none of 12 came past Air when only three were enough for him,
    // and 7 of 13 since two are.
    let him = veiled || s.depth() == EARTH && s.sees(Species::WIZARD_OF_YENDOR, far);
    let lurks = lurks(s);
    let few = match worst {
        _ if lurks => 1,
        true if him && s.hero.form != Some(Form::Xorn) => 2,
        true if s.pack.charges(Kind::WAN_TELEPORTATION) > 1 => 1,
        false if s.pack.relics().amulet => 5,
        _ => 3,
    };
    if !able || s.remakes() < few || !worst && !lurks && !gathers(s) {
        return Ok(false);
    }
    let (climbs, fills) = (s.pack.relics().amulet, s.fills());
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let mut words = Vec::new();
    let mut judge = |t: &Tried<(usize, usize, usize)>| {
        let end = match &t.out {
            Ok(fell) => format!("{fell:?} {:?}", t.state.hero.form),
            Err(halt) => format!("{halt:?}"),
        };
        *ends.entry(end.chars().take(80).collect()).or_default() += 1;
        if words.len() < 4 {
            words.push(t.state.view.messages.join("  "));
        }
        match t.out {
            // On the way up its own HP and the charges are worth more than those who only stand about.
            Ok((some, worst, him)) if some > 0 && (worst > 0 || !climbs) && (him > 0 || !lurks) && !t.died() => {
                let hp = i64::from(if t.state.hero.form.is_some() {
                    60
                } else {
                    t.state.hero.hp
                });
                let stay = t.state.foes_in(1).count() as i64;
                let light = 4 * shape::PIECE * loot::light(&t.state);
                // A scroll of charging that burnt or was cursed meanwhile is eight bodies, and counts as forty HP.
                let lost = i64::from(fills.saturating_sub(t.state.fills()));
                Verdict::Worth(60 * some as i64 + 400 * (worst + him) as i64 + 4 * hp + light - 160 * lost - 30 * stay)
            }
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "a cockatrice", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                // To write in the dust takes a turn beside him, and of a Healer's copies most were dead before they zapped. With nothing to get other
                // dice by at no time every other copy zaps at once, and goes its own way from there.
                let first = i % 2 == 1 && !lurks && c.state.slips_on().is_none();
                if !first {
                    apart(c, i).await?;
                }
                let mut fell = (0, 0, 0);
                // He is beside it again a few turns after it comes out of the rock.
                for _ in 0..if lurks { WAITS } else { 0 } {
                    if c.state.sees(Species::WIZARD_OF_YENDOR, 1) {
                        break;
                    }
                    c.play(Request::search(1)).await?;
                }
                // What falls off it on the stairs down lies on the level below.
                if !first && i % 4 >= 2 {
                    shape::aside(c, Form::Cockatrice).await?;
                }
                // Whoever strikes it in the turn of the zap turns to stone too, also where that blow costs it the body. So it listens before anything else,
                // and what fell off so small a body it takes up at the end.
                let had = shape::holds(&c.state);
                // It holds nothing to write with now: what it does in each turn is what parts it from the others.
                let strikes = |n: usize| {
                    if first {
                        ((i / (2 * KOPS)) >> (n % 4)) & 1 == 0
                    } else {
                        i % 4 != 0
                    }
                };
                let turn = c.state.hero.turn;
                let kops = if first { i / 2 % KOPS } else { 0 };
                if !shape::burst_past(c, Form::Cockatrice, kops).await? && c.state.hero.turn == turn {
                    return Ok(fell);
                }
                for n in 0..TURNS {
                    // Yeenoghu's flail does not touch it, and it touches him.
                    let at = c.state.hero.at;
                    let bad = |m: &&Monster| veiled && m.glyph == UNSEEN || WORST.iter().any(|w| m.name.contains(w));
                    let worst = c.state.foes_in(1).find(bad);
                    match worst.and_then(|m| at.toward(m.at)).filter(|_| strikes(n)) {
                        _ if n == 0 => {}
                        Some(dir) => c.keys(format!("F{}", dir.key())).await?,
                        None => c.play(Request::search(1)).await?,
                    }
                    for m in c.state.view.messages.iter().flat_map(|m| m.split("  ")) {
                        if m.contains("turns to stone") {
                            let him = m.contains("Wizard of Yendor") || veiled && m.starts_with("It ");
                            fell.0 += 1;
                            fell.1 += usize::from(him || WORST.iter().any(|w| m.contains(w)));
                            fell.2 += usize::from(him);
                        }
                    }
                    if c.state.hero.form != Some(Form::Cockatrice) {
                        break;
                    }
                }
                if fell.0 > 0 {
                    // It has him, whatever lies there.
                    match shape::take_up(c, &had).await {
                        Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
                        took => took?,
                    }
                }
                Ok(fell)
            })
        });
        if set.better(&mut best, &mut judge).await {
            break;
        }
    }
    let Some((worth, best)) = best else {
        tracing::info!(lurks, veiled, ?ends, ?words, foes = %g.state.about(), text = %g.state.progress().summary, "nobody to stone");
        return Ok(false);
    };
    let (copy, fell) = (best.index, best.out.as_ref().ok().copied());
    let same = g.replay(best.log).await?;
    if fell.is_some_and(|f| f.2 > 0) {
        g.state.falls(Species::WIZARD_OF_YENDOR, g.state.hero.turn);
    }
    tracing::info!(worth, lurks, veiled, copy, ?fell, same, hp = g.state.hero.hp, form = ?g.state.hero.form, foes = %g.state.about(), text = %g.state.progress().summary, "to stone");
    Ok(true)
}

/// Waits as a cockatrice for who strikes it: its pack holds so small a body down. Says whether it is one.
async fn crouch(g: &mut Game) -> Result<bool, Halt> {
    if g.state.hero.form != Some(Form::Cockatrice) {
        return Ok(false);
    }
    let turn = g.state.hero.turn;
    g.play(Request::search(if g.state.pressed(2) { 1 } else { 10 })).await?;
    tracing::info!(hp = g.state.hero.hp, turns = g.state.hero.turn - turn, form = ?g.state.hero.form, foes = %g.state.about(), said = ?g.state.view.messages, "to stone");
    Ok(true)
}

/// Leaves the heaviest thing that is of no use on the way up: one with a full pack squeezes between no two corners of rock, and one that
/// loses the body that carried it stands still under it. Says whether it did.
async fn lighten(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // Where nothing is near, one that can be a tengu throws out what that cannot carry up a stair. Copies did so one thing a turn in a body of
    // 25 HP, and most were beaten out of it.
    let calm = !s.pressed(3) && !s.view.engulfed && s.view.prompt.is_none();
    let flies = s.chooses() && s.in_gehennom() && (s.pack.holds(Kind::WAN_POLYMORPH) || s.morphs());
    if calm && flies && s.pack.weight() > s.climbs_under() {
        return loot::cast(g).await;
    }
    // Naming it gives copies other dice at no time.
    let slips = s.slips_on().map(|(l, _)| l);
    let used = |i: &Item| {
        let small = [Class::Wand, Class::Ring, Class::Amulet, Class::Scroll, Class::Potion].contains(&i.kind.class());
        small
            || i.on()
            || i.letter == slips
            || loot::plays(i)
            || loot::lasts(i)
            || i.kind.class() == Class::Food && i.weight() <= 60
    };
    let heavy = s
        .pack
        .items
        .iter()
        .filter(|i| !used(i) && i.weight() >= 10)
        .max_by_key(|i| i.weight());
    let Some(l) = heavy
        .and_then(|i| i.letter)
        .filter(|_| s.pack.weight() > SLIM && !s.pressed(3) && !s.view.engulfed)
    else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    match g.keys(format!(r"d{l}\e")).await {
        Err(Halt::Refused(why)) => {
            tracing::info!(%why, "kept what weighs it down");
            return Ok(false);
        }
        went => went?,
    }
    Ok(g.state.hero.turn > turn)
}

/// Up with the Amulet, through the rock where it can: nothing but the Wizard follows it there. Says whether there was anything to do.
pub async fn climb(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let holds = s.pack.relics().amulet && !s.in_branch(Branch::Planes) && s.depth() > 1;
    if !holds || s.view.prompt.is_some() || s.view.status.is_none() {
        return Ok(false);
    }
    // It has read where the Castle's trap doors are: an Archeologist who looked for the stairs up there as a xorn fell back to the Valley ten times.
    if s.level().is_some_and(|l| !l.trap_doors().is_empty()) {
        let place = s.hero.place;
        Arc::make_mut(&mut g.state.dungeon).knows_trap_doors(place);
    }
    let s = &g.state;
    let r = s.pack.relics();
    // Each takes a turn that no copy looked at: a Knight fresh from the high priest's altar was dead of it at each restore.
    if (r.book || r.candelabrum) && !s.view.engulfed && !s.pressed(1) {
        sanctum::unburden(g).await?;
    }
    if loot::dine(g).await? {
        return Ok(true);
    }
    // A Knight came up eleven levels and died in his own body with two scrolls of charging unread.
    shape::refill(g).await?;
    // Most at once: frost breaks them, and a lich's touch cost one hero six. The rest is for a level that is shut, as the lairs of the demon
    // lords are, for one of those lords, and for when it is beaten.
    const KEPT: u32 = 4;
    const WRESTS: usize = 6;
    let held = g.state.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed);
    if held > KEPT && lift(g, held - KEPT).await? {
        return Ok(true);
    }
    // The crowd outside of the temple had each copy that left it in ten turns.
    let below = g.state.dungeon.bottom(Branch::Gehennom) == Some(g.state.hero.place);
    if below && sanctum::blink(g).await? {
        return Ok(true);
    }
    if (below || climb::flees(&g.state)) && lift(g, 1).await? {
        return Ok(true);
    }
    if Box::pin(loot::don(g)).await? || scribe::supply(g).await? {
        return Ok(true);
    }
    if lighten(g).await? {
        return Ok(true);
    }
    if g.state.in_gehennom()
        && g.state.dungeon.bottom(Branch::Gehennom) != Some(g.state.hero.place)
        && scribe::wing(g).await?
    {
        return Ok(true);
    }
    // A charge of it takes the hero over half a level, and a body lasts for more than one.
    let s = &g.state;
    let spent = s.takes_charge(Kind::WAN_TELEPORTATION, 0);
    let fills = s.charger().is_some() && s.fills() > 2 && s.pack.charges(Kind::WAN_POLYMORPH) > 1 && !s.pressed(1);
    if let Some(l) = spent.filter(|_| fills && s.in_gehennom()) {
        shape::charge(g, l).await?;
        return Ok(true);
    }
    // Vlad's Tower and Sokoban have stairs up that are no way out.
    if g.state.in_branch(Branch::Vlad) || g.state.in_branch(Branch::Sokoban) {
        return back(g).await.map(|()| true);
    }
    // Wings do not get past a boulder that shuts the only way, and a xorn does.
    let open = |s: &State| climb::open(s, s.hero.form.filter(|f| *f == Form::Air).or(Some(Form::Vampire)));
    // The map comes first: heroes became elementals on levels whose doors shut those in.
    let hidden = |s: &State| s.level().is_some_and(|l| l.up().is_none());
    if hidden(&g.state) && !g.state.view.engulfed {
        map_told(g).await;
    }
    // Of what it saw on its way here the map shows a thing that lies on the stairs, and not those.
    let shown = |s: &State| s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if hidden(&g.state) && g.state.in_gehennom() && shown(&g.state) {
        bare(g).await?;
    }
    if hidden(&g.state) {
        Box::pin(scan(g)).await?;
    }
    if climb::flit(g).await? {
        return Ok(true);
    }
    let last = if g.state.alters() || g.state.charger().is_some() {
        2
    } else {
        1
    };
    let spare = held > last || !climb::beneath_orcus(&g.state);
    if spare && (climb::by_medusa(&g.state) || !open(&g.state)) && lift(g, 1).await? {
        return Ok(true);
    }
    let deep = g.state.in_gehennom() && open(&g.state);
    // A xorn looks for stairs that no map shows as well as any other, but its HP do not come back while it does.
    let hunted = climb::hunted(&g.state) && climb::open(&g.state, Some(Form::Air));
    // Baalzebub's lair has walls all about the stairs that lead there from below.
    let walled = g.state.found.walled == Some(g.state.hero.place);
    let lair = lair(&g.state).filter(|_| hidden(&g.state)).map(|(form, _)| form);
    let body = match deep && !walled {
        true if lair.is_some() => lair.unwrap_or(Form::Xorn),
        true if hunted => Form::Air,
        true => climb::body(&g.state),
        false if climb::soars(&g.state) => Form::Vampire,
        false => Form::Xorn,
    };
    if Box::pin(petrify(g)).await? {
        return Ok(true);
    }
    // Its own HP come back only while it is in its own body, and it is that again wherever the next one ends.
    // Behind the walls of the high priest's temple only what warps comes to it.
    let near = if open(&g.state) { 8 } else { 2 };
    let s = &g.state;
    let valley = s.dungeon.special("valley") == Some(s.hero.place);
    let least = match () {
        // The Planes let nobody rest, and little on the first levels comes for one that does.
        () if s.in_branch(Branch::Doom) && s.depth() <= 4 => 97,
        // Only ghosts come into the closet of the stairs there.
        () if valley => 90,
        () => 70,
    };
    let bare = s.hero.form.is_none() && !s.hero.polymorphed && s.hero.below(least) && !s.view.engulfed;
    if bare && least > 70 && !s.pressed(1) && s.heeds() && flee::shelter(g, least).await? {
        return Ok(true);
    }
    let s = &g.state;
    if bare && !s.pressed(near) {
        g.play(Request::search(20)).await?;
        return Ok(true);
    }
    if crouch(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    if s.hero.form.is_none() && s.alters() && s.pressed(2) && !s.view.engulfed {
        // What flees lets it by, and as an elemental it has no hands for the horn.
        flee::blow(g, false).await?;
    }
    let s = &g.state;
    // Juiblex' slime makes ill, and a ghoul's body that cures it costs a charge and is good for nothing else.
    if let Some(horn) = s
        .horn()
        .filter(|_| s.hero.is(Conditions::SICK) && !s.view.engulfed && s.hero.form.is_none_or(Form::hands))
    {
        g.keys(format!("a{horn}")).await?;
        return Ok(true);
    }
    let s = &g.state;
    // With one scroll left each charge is a body for the Planes: four of a Valkyrie's six went in 60 turns before Juiblex' swamp.
    let spare = s.remakes() > 3 && s.fills() > 1;
    let hops = s.pack.charges(Kind::WAN_TELEPORTATION) > 0 && !s.barred.contains(&s.hero.place);
    let lasts = match s.hero.form {
        // The last charges are worth more than another body to one in a whole one: it looks for the way on its feet.
        Some(form @ (Form::Lich | Form::Vampire)) if lair.is_some() => form == body,
        Some(Form::Lich | Form::Vampire) if hunted || walled => false,
        Some(Form::Lich | Form::Vampire) if hops => true,
        // The high priest's temple has no door that anyone knows of: a Monk stood in it for 200 turns, whole, with a charge and a scroll.
        Some(Form::Lich) if s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place) => body == Form::Lich,
        // The ring's bodies cost nothing: a Barbarian with it stood for 38 minutes as an arch-lich in the water that he had waded into as a xorn.
        Some(Form::Lich) => body == Form::Lich || !spare && !s.morphs(),
        // Rock shuts one with wings in.
        Some(Form::Vampire) => body != Form::Xorn,
        Some(form) if form == s.takes_for(Form::Vampire) => body != Form::Xorn,
        Some(Form::Air) => true,
        Some(Form::Tengu) => climb::open(s, None) && !s.hero.below(40),
        Some(Form::Titan) => s.may_be_swamp() || !s.hero.below(50),
        // Its HP come back too slowly to go on in it for long.
        Some(Form::Xorn) if climb::beneath_medusa(s) => !s.hero.below(25),
        // With the ring wings cost it nothing.
        Some(Form::Xorn) if s.molts() && climb::soars(s) => false,
        Some(Form::Xorn) => body == Form::Xorn || !spare && !s.hero.below(60),
        // Above the Castle its own feet are quicker, no body ends in the middle of the rock, and the Planes want every charge.
        None if !s.hero.polymorphed && !s.in_gehennom() => climb::open(s, None),
        // Its own HP are those of two bodies or three: of 20 that went over the Valley so 9 came to Air and 3 to the Astral Plane, and 6 and none of
        // 20 that spent charges on it.
        None if !s.hero.polymorphed && valley => climb::open(s, None) && !s.hero.below(40),
        None if !s.hero.polymorphed => climb::saves(s),
        _ => false,
    };
    // The last charge is the xorn that comes to the Plane of Earth.
    let keeps = !g.state.in_gehennom() && g.state.remakes() == 1 && g.state.chooses();
    if !lasts && !keeps && shape::turn(g, body).await? {
        return Ok(true);
    }
    // In the closet of the Valley's stairs only ghosts come to it, and without hands it does not get out.
    let s = &g.state;
    let closet = s.dungeon.special("valley") == Some(s.hero.place) && !open(s);
    let told = |m: &String| m.contains("you have no hands");
    let paws = s.hero.form.is_some_and(|f| !f.hands()) || s.hero.polymorphed && s.view.messages.iter().any(told);
    if closet && paws && !s.view.engulfed {
        match beside(s) {
            Some(dir) => push::strike(g, dir, 2).await?,
            None => g.play(Request::search(20)).await?,
        }
        return Ok(true);
    }
    // A trap that copies stepped on gives a body for no charge.
    let trap = g
        .state
        .found
        .changes
        .filter(|_| !lasts && !g.state.hero.polymorphed && g.state.chooses());
    if let Some(trap) = trap {
        let went = walk(g, trap, "a trap that changes it").await;
        tracing::info!(?trap, ?went, at = ?g.state.hero.at, prompt = ?g.state.view.prompt, "to a trap that changes it");
        if g.state.hero.at == trap && g.state.view.prompt.is_none() {
            g.state.found.changes = None;
        }
        return match went {
            Err(Halt::Stopped(_)) => {
                g.state.found.changes = None;
                Ok(false)
            }
            went => went.map(|()| true),
        };
    }
    let s = &g.state;
    // Its HP come back one a turn, and one that nothing is near waits for them.
    if matches!(s.hero.form, Some(Form::Lich | Form::Vampire)) && !s.view.engulfed {
        if s.hero.below(30) && s.pressed(3) && shape::remake(g, climb::body(s)).await? {
            return Ok(true);
        }
        if g.state.hero.below(75) && !g.state.pressed(5) {
            g.play(Request::search(20)).await?;
            return Ok(true);
        }
    }
    let s = &g.state;
    if s.hero.form.is_some() && !s.view.engulfed {
        // Its HP come back in the rock, one in twenty turns. By the Castle's moat sharks and eels came for the one that waited so.
        let rests = s.in_gehennom()
            && (s.hero.below(85) && s.buried() && !s.pressed(2) || s.hero.below(60) && s.walled() && !s.pressed(1));
        if rests {
            g.play(Request::search(20)).await?;
            return Ok(true);
        }
        // To tell of a map takes no turn: it goes on at once, or passes for one that is out of ideas.
        if hidden(s) {
            let went = Box::pin(prospect(g)).await?;
            if hidden(&g.state) {
                g.state.found.walled = Some(g.state.hero.place);
                if went {
                    return Ok(true);
                }
            } else {
                g.state.found.walled = None;
            }
        }
    }
    if !open(&g.state) {
        // A trap that changes it takes it on for some levels, and a charge only over this one: copies walk about for one first.
        const ROAMS: u32 = 6;
        let s = &g.state;
        let roams = s.found.levels.get(&s.hero.place).map_or(0, |been| been.dry.into());
        let able = s.chooses() && !s.hero.polymorphed && !s.hero.below(70) && !s.pressed(3) && !s.view.engulfed;
        if able && roams < ROAMS && s.view.prompt.is_none() {
            return stretch(g).await.map(|()| true);
        }
        if wring(g).await? {
            return Ok(true);
        }
    }
    // A dragon has no hands for a wand, and lasts for some 750 turns: with its lord of demons dead it waits for its own body where it is calm.
    let s = &g.state;
    if s.hero.form == Some(Form::Dragon) && s.in_gehennom() && !s.pressed(5) && !s.view.engulfed && s.alters() {
        g.play(Request::search(20)).await?;
        return Ok(true);
    }
    // Nor has a cockatrice, and whoever strikes it turns to stone.
    if s.hero.form == Some(Form::Cockatrice) && s.in_gehennom() && !s.view.engulfed && s.alters() {
        let turns = if s.pressed(5) { 1 } else { 20 };
        g.play(Request::search(turns)).await?;
        return Ok(true);
    }
    climb::peek(g).await?;
    if climb::through(g).await? {
        return Ok(true);
    }
    let at_stairs = g.state.level().and_then(Level::up) == Some(g.state.hero.at);
    let wears = match () {
        _ if climb::wades(&g.state) => Some(Form::Titan),
        _ if climb::stares(&g.state) => Some(Form::Xorn),
        _ => None,
    };
    if let Some(body) = wears.filter(|_| at_stairs && !g.state.view.engulfed) {
        // An empty wand has one more in it, which most sets of copies find.
        for _ in 0..if body == Form::Xorn { WRESTS } else { 1 } {
            if shape::turn(g, body).await? {
                return Ok(true);
            }
            if g.state.strains().is_none() {
                break;
            }
            g.play(Request::search(2)).await?;
        }
    }
    let s = &g.state;
    let (turn, from) = (s.hero.turn, (s.hero.place, s.hero.at));
    let went = climb::rise(g).await;
    let maps = g.state.pack.count(Kind::SCR_MAGIC_MAPPING);
    let charges = g.state.pack.charges(Kind::WAN_POLYMORPH);
    let hops = g.state.pack.charges(Kind::WAN_TELEPORTATION);
    let (load, weight) = (g.state.hero.load, g.state.pack.weight());
    tracing::info!(maps, charges, hops, form = ?g.state.hero.form, ?load, weight, ?went, turns = g.state.hero.turn - turn, ?from, at = ?g.state.hero.at, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "up");
    // It can neither break a boulder nor get by it, and has no hands to change with: whoever comes ends the body.
    let vain = g
        .state
        .view
        .messages
        .iter()
        .any(|m| m.contains("boulder, but in vain") || m.contains("why you cannot move it"));
    // Nor does any other body past two of them in the one passage, but for the xorn beside it: a Monk pushed there till her line was over.
    if vain && g.state.hero.at == from.1 && g.state.hero.place == from.0 {
        g.state.found.walled = Some(from.0);
    }
    let shut = g.state.pack.holds(Kind::SCR_MAGIC_MAPPING) && !open(&g.state);
    if (vain || shut) && g.state.hero.form == Some(Form::Air) && went.is_ok() {
        for _ in 0..20 {
            if g.state.pressed(1) || g.state.hero.form != Some(Form::Air) {
                break;
            }
            g.play(Request::search(20)).await?;
        }
        return Ok(true);
    }
    // Heroes in their own bodies stood on the Castle's far side for minutes. A xorn wades the moat, and Medusa is next.
    let still = matches!(went, Err(Halt::Stopped(Stop::NoWay(_)))) && climb::moated(&g.state);
    if still && !g.state.burrows() && !g.state.view.engulfed && shape::turn(g, Form::Xorn).await? {
        return Ok(true);
    }
    match went {
        // Shut in, as a worm is in the temple whose door is hidden.
        Err(Halt::Stopped(Stop::NoWay(_))) if !g.state.pressed(2) => search(g).await.map(|()| true),
        // Without hands it can do nothing else, and the next body begins elsewhere in their round.
        Err(Halt::Stopped(_)) if g.state.hero.form == Some(Form::Air) => {
            match beside(&g.state) {
                Some(dir) => push::strike(g, dir, 2).await?,
                None => g.play(Request::search(5)).await?,
            }
            Ok(true)
        }
        Err(Halt::Stopped(_)) => Ok(false),
        went => went.map(|()| g.state.hero.turn > turn),
    }
}

/// Wrests the last charge from an empty wand of teleportation where no way leads to the stairs, one time in 121 (`zap.c` `zappable`), and
/// goes on as the copy that it took nearest to them. The wand is dust then, and the last one is for the Astral Plane: a Monk that burnt hers so far
/// below died there 248 times. Says whether it did.
async fn wring(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 128;
    const ZAPS: usize = 12;
    let s = &g.state;
    let wand = s
        .pack
        .find(|i| i.kind == Kind::WAN_TELEPORTATION)
        .and_then(|i| i.letter);
    let calm = !s.pressed(1) && !climb::hunted(s) && !s.view.engulfed && s.view.prompt.is_none();
    // Nobody teleports in the Valley.
    let barred = s.barred.contains(&s.hero.place) || s.dungeon.special("valley") == Some(s.hero.place);
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    let able = calm && hands && !barred && !s.saves_blink();
    let up = s.level().and_then(Level::up);
    let (Some(wand), Some(up)) = (
        wand.filter(|_| able && s.pack.charges(Kind::WAN_TELEPORTATION) == 0),
        up,
    ) else {
        return Ok(false);
    };
    let set = g.copies(COPIES, "the last of a wand", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            for _ in 0..ZAPS {
                let (at, place) = (c.state.hero.at, c.state.hero.place);
                c.keys(format!("z{wand}.")).await?;
                // With teleport control it asks, and stays where it is without an answer: a Monk burnt her wand so in ten lives. The cursor looked to her
                // copies like the place that they had come to.
                c.answer(jump::WHERE, "@<.").await?;
                if c.state.hero.place != place || c.state.hero.at.dist(at) > 3 {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    });
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() && climb::open(&t.state, t.state.hero.form) => {
            Verdict::Worth(i64::from(t.state.hero.hp) - 2 * i64::from(t.state.hero.at.dist(up)))
        }
        _ => Verdict::Never,
    };
    let best = set.best(judge).await;
    tracing::info!(found = best.is_some(), at = ?best.as_ref().map(|t| t.state.hero.at), "wrested a wand of teleportation");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    Ok(true)
}

/// Goes up by `n` of the cursed potions it made, a level for each. Says whether it did.
async fn lift(g: &mut Game, n: u32) -> Result<bool, Halt> {
    let left = |s: &State| s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed);
    if left(&g.state) < n || g.state.view.engulfed {
        return Ok(false);
    }
    let (turn, from) = (g.state.hero.turn, g.state.depth());
    let went = climb::by_potions(g, n).await;
    tracing::info!(?went, from, turns = g.state.hero.turn - turn, left = left(&g.state), foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "up by a potion");
    match went {
        Err(Halt::Stopped(_)) => Ok(false),
        went => went.map(|()| g.state.depth() < from),
    }
}

/// The body that each of the Planes asks for, and Dlvl 1 before them.
pub fn suits(depth: i16) -> Form {
    match depth {
        1 | EARTH => Form::Xorn,
        AIR | FIRE | WATER => Form::Air,
        // The doors there want hands, and Death's touch does nothing to the undead.
        _ => Form::Lich,
    }
}

/// Over the Planes, in the body that each asks for: through Earth's rock as a xorn, and over what lies beyond on wings. Says whether there
/// was anything to do.
pub async fn planes(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let depth = s.depth();
    let holds = s.pack.relics().amulet && (s.in_branch(Branch::Planes) || depth == 1);
    if !holds || s.view.prompt.is_some() || s.view.status.is_none() {
        return Ok(false);
    }
    shape::refill(g).await?;
    // Beside the portal it goes through with him alive where no copy had him. To return there with no turn passed ended the line: nine of the ten that
    // a Valkyrie brought so far in eight minutes.
    let portal = lurks(&g.state);
    if portal {
        if Box::pin(petrify(g)).await? {
            return Ok(true);
        }
        g.state.course.slips = true;
    }
    // Beside the portal the last charge of an empty wand is for the next plane's body.
    let next = depth == EARTH && leaves(&g.state) && !g.state.alters();
    let body = suits(if next { AIR } else { depth });
    // He comes to it as it sets foot on Earth, and his touch is a bare hand's.
    if depth == EARTH && !portal && Box::pin(petrify(g)).await? || crouch(g).await? {
        return Ok(true);
    }
    // Over the first four nothing is as good as wings, but on the last one it needs eyes for the altars and hands for the doors.
    if depth < WATER && g.state.hero.form == Some(Form::Air) {
        match beside(&g.state) {
            Some(dir) => push::strike(g, dir, 4).await?,
            None => g.play(Request::search(2)).await?,
        }
        return Ok(true);
    }
    if feels(g).await? || wings(g, body).await? {
        return Ok(true);
    }
    let s = &g.state;
    // A xorn drops out of the air, and burns in the lava.
    let falls = s.burrows() && body != Form::Xorn;
    // Rock shuts any other body in, and by the ring a xorn's costs it nothing: an arch-lich stood there for 140 s, 11 a turn.
    let other = |f: Form| !matches!(f, Form::Xorn | Form::Air | Form::Cockatrice);
    let shut = depth == EARTH && body == Form::Xorn && s.morphs() && s.hero.form.is_some_and(other) && !s.pressed(1);
    // A charge that is spent on Dlvl 1 is one too few on Earth.
    let walks = depth == 1 && (1..4).contains(&s.remakes());
    if !walks && (s.hero.form.is_none() || falls || shut) && (steady(g).await? || shape::turn(g, body).await?) {
        return Ok(true);
    }
    // One zap in 121 gets the last charge out, and nothing hurries it on Dlvl 1: a set of copies finds it nine times in ten.
    const SETS: usize = 6;
    if depth == 1 && g.state.hero.form.is_none() && g.state.strains().is_some() {
        for _ in 0..SETS {
            if shape::turn(g, body).await? {
                return Ok(true);
            }
            if g.state.strains().is_none() {
                break;
            }
            g.play(Request::search(2)).await?;
        }
    }
    let (turn, at) = (g.state.hero.turn, g.state.hero.at);
    let went = Box::pin(cross(g)).await;
    tracing::info!(?went, turns = g.state.hero.turn - turn, from = ?at, at = ?g.state.hero.at, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "over the Planes");
    let stood = g.state.hero.at == at && g.state.depth() == depth && !g.state.at_special("astral");
    g.state.course.shut = if stood { g.state.course.shut + 1 } else { 0 };
    match went {
        Err(Halt::Stopped(_)) => Ok(false),
        went => went.map(|()| g.state.hero.turn > turn),
    }
}

/// Wrests the last charge from an empty wand of polymorph for a body with wings, on the planes that no ground holds a hero up on: one zap in
/// 121 gets it out, and with no ring one monster in four flies. With one it has the `body` that the plane asks for, on any of them. Says
/// whether it has it.
async fn wings(g: &mut Game, body: Form) -> Result<bool, Halt> {
    const COPIES: usize = 256;
    /// Zaps of a copy.
    const ZAPS: usize = 12;
    let s = &g.state;
    // Each of 16 that won did so in another body, a lich's or a titan's, and most come to the last plane with a tenth of their own HP.
    let sets = if s.at_special("astral") { 4 } else { 1 };
    let empty = |i: &Item| i.kind == Kind::WAN_POLYMORPH && i.spe == 0;
    let wand = s.pack.find(empty).and_then(|i| i.letter);
    let aloft = (WATER..=AIR).contains(&s.depth()) && !s.hero.floats();
    let steers = s.chooses() && !s.hero.is(Conditions::STUNNED);
    let due = if steers { s.hero.form.is_none() } else { aloft };
    let able = s.hero.form.is_none_or(Form::hands) && !s.view.engulfed && s.view.prompt.is_none();
    let wand = wand.filter(|_| due && able && !s.alters() && !s.charges());
    let (Some(wand), Some(word)) = (wand, s.hero.body(body)) else {
        return Ok(false);
    };
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() && t.state.pack.relics().amulet => {
            Verdict::Worth(i64::from(t.state.hero.hp) - 10 * t.state.foes_in(1).count() as i64)
        }
        _ => Verdict::Never,
    };
    let mut best = None;
    for n in 0..sets {
        let set = g.copies_from(n * COPIES, COPIES, "wings", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                // One near death lives a turn or two of it, and copies with the same dice zap the same.
                apart(c, i).await?;
                // One turn in four is a wait, each at its own.
                let mut dice = 1 + 7 * i + 1913 * usize::from(c.state.course.nth);
                for _ in 0..ZAPS {
                    dice = (dice * 1103 + 377) % 65_521;
                    if dice % 4 == 0 {
                        c.play(Request::search(1)).await?;
                        continue;
                    }
                    c.keys(format!("z{wand}")).await?;
                    if c.state.view.prompt.is_some() {
                        c.keys(".").await?;
                        if steers {
                            c.answer("Become what kind of monster", format!(r"{word}\r")).await?;
                        }
                        break;
                    }
                }
                Ok(if steers {
                    c.state.hero.form == Some(body)
                } else {
                    c.state.hero.floats()
                })
            })
        });
        set.within(LONGEST).better(&mut best, judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some((_, best)) = best else {
        tracing::info!(hp = g.state.hero.hp, "no wings");
        return Ok(false);
    };
    let same = g.replay(best.log).await?;
    tracing::info!(same, hp = g.state.hero.hp, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "wings");
    Ok(true)
}

/// Waits out the dizziness that a portal leaves for three turns, on the plane behind it: till then no ring says what a zap makes of a hero,
/// and it goes where it does not want to. Says whether it did.
async fn steady(g: &mut Game) -> Result<bool, Halt> {
    const TURNS: usize = 8;
    let s = &g.state;
    // A unicorn's horn cures it at once, most times.
    let horn = |s: &State| {
        let is = |i: &Item| i.kind == Kind::UNICORN_HORN && !i.cursed();
        s.pack.find(is).and_then(|i| i.letter)
    };
    let gains = s.alters() || horn(s).is_some();
    if !s.in_branch(Branch::Planes) || !s.hero.is(Conditions::STUNNED) || !gains {
        return Ok(false);
    }
    let set = g.copies(COPIES, "a steady head", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            dice::fidget(c, (i / 4 + 13 * usize::from(c.state.course.nth)) % 90).await?;
            for _ in 0..TURNS {
                if !c.state.hero.is(Conditions::STUNNED) {
                    return Ok(());
                }
                let near = beside(&c.state);
                let keys = horn(&c.state).map(|l| format!(r"a{l}\e"));
                match (i % 4, near) {
                    (0 | 3, _) if let Some(keys) = keys => c.keys(keys).await?,
                    (0, _) | (_, None) => c.play(Request::search(1)).await?,
                    (1, Some(dir)) => push::strike(c, dir, 1).await?,
                    // Any way is as good as another to one that sees double.
                    (n, Some(_)) => c.keys(["h", "l", "j", "k"][(n + i / 4) % 4]).await?,
                }
            }
            Err(Stop::Stuck("a steady head".to_owned()).into())
        })
    });
    let judge = |t: &Tried<()>| match t.out {
        Ok(()) if !t.died() && t.state.pack.relics().amulet => {
            Verdict::Worth(i64::from(t.state.hero.hp) - 10 * t.state.foes_in(1).count() as i64)
        }
        _ => Verdict::Never,
    };
    let Some(best) = set.within(LONGEST).best(judge).await else {
        return Ok(false);
    };
    let same = g.replay(best.log).await?;
    tracing::info!(same, hp = g.state.hero.hp, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a steady head");
    Ok(true)
}

impl State {
    fn walled(&self) -> bool {
        matches!(self.underfoot(), Terrain::Unseen | Terrain::Rock | Terrain::Wall)
    }

    /// Whether it is in rock where nothing that stands on a floor comes beside it.
    fn buried(&self) -> bool {
        self.level().is_some_and(|l| l.buried(self.hero.at))
    }
}

/// One move of a look through rock: to the square nearest `mid`, and there a wait.
async fn toward(c: &mut Game, mid: Square, idle: u16) -> Result<(), Halt> {
    let (at, way) = (c.state.hero.at, c.state.way(&[]));
    let reach = c.state.level().map(|l| Reach::new(l, at, &way));
    let all = (0..CELLS).map(Square::of_cell);
    let free = |q: &Square| *q == at || c.state.monster_at(*q).is_none();
    let all = all.filter(|q| reach.as_ref().is_some_and(|r| r.cost(*q).is_some()) && free(q));
    match all.min_by_key(|q| (q.dist(mid), q.dist(at))) {
        // To the place itself: what is dark at the edge of its sight shows from nowhere beside it.
        Some(to) if to != at => advance(c, to, way, idle).await,
        _ => c.play(Request::search(10)).await,
    }
}

/// Finds the stairs up by the sight of what lies about it that the Amulet opens every 30 turns or so (`detect.c` `do_vicinity_map`): each
/// copy goes for it to one part of the level that none has seen yet, for as long as it lives. Says whether one found them.
async fn prospect(g: &mut Game) -> Result<bool, Halt> {
    /// How many sets look while they find parts that were not seen.
    const SETS: usize = 2;
    /// The last such sight is 45 turns ago at the most (`allmain.c`), and the way there takes as long.
    const TURNS: i64 = 150;
    /// How near the same spot is.
    const SAME: u8 = 10;
    /// The squares that are worth a step to see.
    const WORTH: u32 = 4;
    // A game that was just made may have no room for copies yet.
    for _ in 0..20 {
        if g.machine().room("a map read") > 0 {
            break;
        }
        g.clock.sleep(Duration::from_millis(250)).await;
    }
    if map_told(g).await && g.state.level().is_some_and(|l| l.up().is_some()) {
        return Ok(true);
    }
    let end = g.state.hero.turn + TURNS;
    g.state.found.sweep.resumes(g.state.hero.turn);
    let aim = next_aim(&mut g.state);
    let anew = std::mem::take(&mut g.state.found.sweep.anew);
    // A look from the same spot finds what the one before it did: of 2,829 sets where one had looked in vain 56 found the stairs, and of 6,244 after two
    // or more 46, where one in four of the first ones did. It goes on its way first.
    let dark = g.state.level().map_or(0, unseen_squares);
    let seen_since = |had: u32| had >= dark + SIGHT;
    let same = g.state.found.sweep.looked.is_some_and(|(place, at, had)| {
        place == g.state.hero.place && at.dist(g.state.hero.at) <= SAME && !seen_since(had)
    });
    let again = same && aim.is_some() && !anew;
    for n in 0..if again { 0 } else { SETS } {
        bare(g).await?;
        if g.state.level().is_some_and(|l| l.up().is_some()) {
            return Ok(true);
        }
        let parts = parts(&g.state);
        let dark = parts.clone();
        let set = g.copies(COPIES, "a look through rock", move |i, c| {
            let mid = dark[i % dark.len()];
            Box::pin(async move {
                c.copy = true;
                shifted(c, n * COPIES + i / 4).await?;
                // One in four flies: over water and lava, and half as fast again.
                let flies = !c.state.burrows() || i % 4 == 3 && shape::turn(c, Form::Vampire).await?;
                let mut idle = 0;
                while c.state.level().is_some_and(|l| l.up().is_none()) && c.state.hero.turn < end && idle < 6 {
                    let turn = c.state.hero.turn;
                    look_on(c, mid, flies && c.state.hero.form != Some(Form::Air), idle).await?;
                    idle = if c.state.hero.turn == turn { idle + 1 } else { 0 };
                }
                last_look(c).await
            })
        });
        let judge = |t: &Tried<()>| match t.state.level().and_then(|l| l.up()) {
            Some(_) => Verdict::Take,
            None => Verdict::Never,
        };
        let best = set.within(LONGEST).best(judge).await;
        g.hear();
        let up = g.state.level().and_then(|l| l.up());
        tracing::info!(n, copy = ?best.map(|t| t.index), ?up, ?parts, text = %g.state.progress().summary, "a look through rock");
        if up.is_some() {
            return Ok(true);
        }
    }
    let here = &g.state;
    let (turn, place, at) = (here.hero.turn, here.hero.place, here.hero.at);
    if !again {
        g.state.found.sweep.looked = Some((place, at, here.level().map_or(0, unseen_squares)));
    }
    // What stands about it kills the copies before they see enough: it goes the way of the one that came the farthest, to one part of the level till
    // that is seen. With an aim for each copy the hero followed whichever stood nearest to its own: a Samurai went to and fro between two squares of
    // a wall for a quarter of an hour, and in 177 games 58 ways in 100 were of three turns or fewer.
    if aim.is_none() {
        // Neither here nor on its way does it see any more: what else it knows of has its turn.
        tracing::info!(?at, text = %g.state.progress().summary, "nothing new to see from here");
        return Ok(false);
    }
    let went = scout(g, COPIES, "a way through rock", move |g, t| {
        Box::pin(async move {
            while g.state.level().is_some_and(|l| l.up().is_none()) {
                let dark = g.state.level().map_or(0, unseen_squares);
                let to = next_aim(&mut g.state).ok_or_else(|| Stop::Stuck("a way through rock".to_owned()))?;
                t.mark(g, dark / WORTH + u32::from(g.state.hero.at.dist(to))).await?;
                look_on(g, to, false, t.idle).await?;
            }
            Ok(())
        })
    })
    .await;
    g.state.found.sweep.pauses(g.state.hero.turn);
    tracing::info!(?went, ?aim, again, turns = g.state.hero.turn - turn, at = ?g.state.hero.at, foes = %g.state.about(), text = %g.state.progress().summary, "a way through rock");
    match went {
        Err(Halt::Stopped(_)) => Ok(false),
        went => went.map(|_| g.state.hero.turn > turn),
    }
}

/// Finds the stairs up by copies that teleport, each to another part of the level that nobody has seen, and wait there for the Amulet's sight of what
/// lies about it ([`prospect`]), or see them from where they land. The hero stays where it is, as it is, and what a copy spends on that it still has.
/// Says whether one found them. Of 655 such looks on levels that let it teleport 453 did, in less than a second each, where the first look through
/// rock found them one time in four.
async fn scan(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 128;
    /// How many sets look while they see more of the level.
    const SETS: usize = 3;
    /// The last such sight is 45 turns ago at the most (`allmain.c`).
    const TURNS: i64 = 48;
    /// The turns after which it tries again what no copy did, and for good where the level bars it.
    const AGAIN: i64 = 40;
    const NEVER: i64 = 10_000;
    /// With the Amulet one teleport in three only makes its head spin (`teleport.c`).
    const TRIES: usize = 3;
    let s = &g.state;
    let place = s.hero.place;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let due = s.pack.relics().amulet && s.in_gehennom() && !g.copy && shown;
    let shut = jump::forbids(s) || s.barred.contains(&place) || climb::hunted(s);
    let vain = s
        .found
        .sweep
        .scanned
        .is_some_and(|(p, t)| p == place && s.hero.turn < t);
    let hands = s.hero.form.is_none_or(Form::hands);
    let changes = hands && s.chooses() && (s.morphs() || s.pack.holds(Kind::WAN_POLYMORPH));
    let power = (s.hero.form == Some(Form::Tengu) || changes) && s.energy() >= jump::WARP;
    let tools = hands && !jump::plods(s);
    if !due || shut || vain || !power && !tools {
        return Ok(false);
    }
    let (at, mut landed, mut died, mut barred) = (s.hero.at, 0, 0, false);
    for n in 0..SETS {
        let (aims, had) = (parts(&g.state), g.state.level().map_or(0, unseen_squares));
        let set = g.copies_from(n * COPIES, COPIES, "a look by teleports", move |i, c| {
            let mid = aims[i % aims.len()];
            Box::pin(async move {
                c.copy = true;
                apart(c, i).await?;
                // One in four goes by what the hero holds, if that is anything.
                if power && (!tools || i % 4 != 3) && !jump::flutters(c).await? {
                    return Ok(false);
                }
                let from = c.state.hero.at;
                for _ in 0..TRIES {
                    let own = c.state.hero.form == Some(Form::Tengu);
                    let Some(how) = jump::slips(&c.state).into_iter().find(|k| own || !k.starts_with('#')) else {
                        break;
                    };
                    c.keys(how).await?;
                    // Where that is rock it comes down anywhere.
                    let to = c.state.hero.at.cursor_to(mid);
                    c.answer(jump::WHERE, format!("@{to}.")).await?;
                    if c.state.hero.at.dist(from) > 3 || c.state.barred.contains(&place) {
                        break;
                    }
                }
                if c.state.hero.at.dist(from) <= 3 {
                    return Ok(false);
                }
                let (end, mut idle) = (c.state.hero.turn + TURNS, 0);
                while c.state.level().is_some_and(|l| l.up().is_none()) && c.state.hero.turn < end && idle < 6 {
                    let turn = c.state.hero.turn;
                    look_on(c, mid, false, idle).await?;
                    idle = if c.state.hero.turn == turn { idle + 1 } else { 0 };
                }
                last_look(c).await.map(|()| true)
            })
        });
        let before = landed;
        let judge = |t: &Tried<bool>| {
            // Those that die there saw something first.
            landed += usize::from(matches!(t.out, Ok(true)) || t.state.hero.at.dist(at) > 3);
            died += usize::from(t.died());
            barred |= t.state.barred.contains(&place);
            match t.state.level().and_then(|l| l.up()) {
                Some(_) if t.state.hero.place == place => Verdict::Take,
                _ => Verdict::Never,
            }
        };
        let best = set.within(LONGEST).best(judge).await.map(|t| t.index);
        g.hear();
        let up = g.state.level().and_then(Level::up);
        let dark = g.state.level().map_or(0, unseen_squares);
        tracing::info!(n, copy = ?best, ?up, landed, died, barred, had, dark, energy = g.state.energy(), form = ?g.state.hero.form, text = %g.state.progress().summary, "a look by teleports");
        if up.is_some() {
            return Ok(true);
        }
        if barred || landed == before || had < dark + SIGHT {
            break;
        }
    }
    // Most were no tengu, or dead before they teleported, and it will be so for a while.
    const PATIENT: u8 = 2;
    let before = g
        .state
        .found
        .sweep
        .rooted_looks
        .filter(|(on, _)| *on == place)
        .map_or(0, |(_, n)| n);
    let rooted = if landed == 0 { before.saturating_add(1) } else { 0 };
    g.state.found.sweep.rooted_looks = Some((place, rooted));
    let wait = if barred {
        NEVER
    } else {
        AGAIN << (2 * rooted.min(PATIENT))
    };
    g.state.found.sweep.scanned = Some((place, g.state.hero.turn + wait));
    Ok(false)
}

/// One move of a look through rock.
async fn look_on(c: &mut Game, mid: Square, flies: bool, idle: u16) -> Result<(), Halt> {
    let had = c.state.level().map_or(0, unseen_squares);
    let explore = Request::Explore {
        count: 30,
        near: Some(1),
    };
    let went = match care(c, 40).await {
        Ok(false) if flies && idle == 0 => c.play(explore).await,
        Ok(false) => toward(c, mid, idle).await,
        seen => seen.map(|_| ()),
    };
    match went {
        // What it cannot get round it beats.
        Err(Halt::Stopped(_) | Halt::Refused(_)) => match beside(&c.state) {
            Some(dir) => push::strike(c, dir, 2).await?,
            None => c.play(Request::search(1)).await?,
        },
        went => went?,
    }
    // The game says nothing of such a sight. It draws whatever lies or stands on the stairs in their place.
    if had >= c.state.level().map_or(0, unseen_squares) + SIGHT {
        bare(c).await?;
    }
    Ok(())
}

/// What a copy does last that found no stairs: they may lie under a thing in a part where there was little new to see.
async fn last_look(c: &mut Game) -> Result<(), Halt> {
    if c.state.level().is_some_and(|l| l.up().is_none()) {
        bare(c).await?;
    }
    Ok(())
}

/// Looks at the bare map that the game draws of what was seen (`#terrain`), which shows the stairs that a thing lies on. It takes no
/// turn.
pub async fn bare(g: &mut Game) -> Result<(), Halt> {
    g.keys(r"#terrain\ra").await?;
    let text = g.state.view.text.clone();
    g.keys(r"\e").await?;
    // Each row of it begins with its number, and the column of the first cell stands over them all.
    let first = |l: &str| l.split_whitespace().next().and_then(|n| n.parse::<u8>().ok());
    let mut lines = text.lines().skip_while(|l| l.starts_with("Dlvl") || first(l).is_none());
    let from = lines.next().and_then(first).unwrap_or_default();
    for line in lines.skip(1) {
        let (Some(y), Some(cells)) = (line.get(..2).and_then(|n| n.trim().parse::<u8>().ok()), line.get(3..)) else {
            continue;
        };
        for (n, c) in cells.chars().enumerate().filter(|(_, c)| matches!(c, '<' | '>')) {
            let at = Shown { x: from + n as u8, y }.square();
            let place = g.state.hero.place;
            Arc::make_mut(&mut g.state.dungeon).stands(place, at, c == '<');
        }
    }
    Ok(())
}

/// Where the stairs up of the Castle or of a demon lord's lair are by its own file (`castle.lua`, `juiblex.lua`, `asmodeus.lua`, `baalz.lua`), which any
/// player can read, as places to look from, and the body that comes there. It tells the lairs by where the stairs are that lead to them from below.
fn lair(s: &State) -> Option<(Form, Vec<Square>)> {
    /// Those by which Juiblex's level passes for the swamp.
    const WET: usize = 3;
    let level = s.level()?;
    let looks = |x: u8| [4, 10, 16].map(|y| Square::new(x, y));
    let banks = level.banks();
    if !banks.is_empty() {
        return Some((Form::Xorn, banks.into_iter().flat_map(looks).collect()));
    }
    if !s.in_gehennom() {
        return None;
    }
    let from = level.way(false)?.at;
    let wet = || level.squares(Terrain::Water).count() >= WET;
    let (form, x) = match (s.hero.place.level, from.x, from.y) {
        // The wings of three vampires gave out over the water, once Juiblex had swallowed them.
        (4..=7, 1..=11, _) if wet() => (Form::Titan, 73),
        // It lies turned over as often as not.
        (6..=9, 3..=9, 9..=12) => (Form::Xorn, 70),
        (6..=9, 69..=75, 9..=12) => (Form::Xorn, 8),
        (2..=7, 27..=29, 8..=13) => (Form::Xorn, 4),
        (2..=7, 51..=53, 8..=13) => (Form::Xorn, 74),
        _ => return None,
    };
    Some((form, looks(x).to_vec()))
}

/// Where to look for the stairs up: where a lair has them, and else in all parts that nobody has seen.
fn parts(s: &State) -> Vec<Square> {
    let unseen = s.level().map_or(Vec::new(), unseen);
    match lair(s) {
        // One in some goes elsewhere, should it be another level.
        Some((_, mut first)) => {
            first.extend(first.clone());
            first.extend(unseen.into_iter().take(2));
            first
        }
        None => unseen,
    }
}

/// The fewest squares seen at once that tell of the Amulet's sight, and that are worth a way there.
const SIGHT: u32 = 20;

/// Whether that sight shows a square to one that stands at `mid` (`detect.c` `do_vicinity_map`).
fn shows(mid: Square, q: Square) -> bool {
    let (x, y) = (i16::from(q.x) - i16::from(mid.x), i16::from(q.y) - i16::from(mid.y));
    (-9..=10).contains(&x) && (-5..=6).contains(&y)
}

/// The first and last columns and rows of a level: a maze may end some columns before the map does (`mkmaze.c` `create_maze`), and nobody sees what is
/// solid rock behind its outer wall. Where 60 dark squares still counted 33 were such, and a Barbarian waited beside them till he starved.
fn bounds(level: &Level) -> ((u8, u8), (u8, u8)) {
    /// The squares of a wall that tell of it.
    const LONG: (usize, usize) = (8, 24);
    const WIDE: u8 = 78;
    const HIGH: u8 = 19;
    /// How far from the edge of the map it may be.
    const FAR: (u8, u8) = (8, 3);
    let open = |q: &Square| !matches!(level.terrain(*q), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
    let wall = |q: &Square| level.terrain(*q) == Terrain::Wall;
    let column = |x: u8| (1..=HIGH).map(move |y| Square::new(x, y));
    let row = |y: u8| (1..=WIDE).map(move |x| Square::new(x, y));
    let ends = |x: u8| column(x).filter(wall).count() >= LONG.0;
    let closes = |y: u8| row(y).filter(wall).count() >= LONG.1;
    let left = (1..=FAR.0)
        .rev()
        .find(|x| ends(*x) && !(1..=*x).flat_map(column).any(|q| open(&q)));
    let right = (WIDE - FAR.0..=WIDE).find(|x| ends(*x) && !(*x..=WIDE).flat_map(column).any(|q| open(&q)));
    let top = (1..=FAR.1)
        .rev()
        .find(|y| closes(*y) && !(1..=*y).flat_map(row).any(|q| open(&q)));
    let bottom = (HIGH - FAR.1..=HIGH).find(|y| closes(*y) && !(*y..=HIGH).flat_map(row).any(|q| open(&q)));
    (
        (left.unwrap_or(1), right.unwrap_or(WIDE)),
        (top.unwrap_or(1), bottom.unwrap_or(HIGH)),
    )
}

/// The squares inside of a level that nobody has seen, wall or floor.
fn dark(level: &Level) -> impl Iterator<Item = Square> {
    let ((left, right), (top, bottom)) = bounds(level);
    let inside = move |q: &Square| (left..=right).contains(&q.x) && (top..=bottom).contains(&q.y);
    level.squares(Terrain::Unseen).filter(inside)
}

fn unseen_squares(level: &Level) -> u32 {
    dark(level).count() as u32
}

/// Where to look from for what nobody has seen of a level, the places that show the most of it first.
pub fn unseen(level: &Level) -> Vec<Square> {
    let mids = places(dark(level).collect());
    // All of it was seen, and something hides the stairs.
    if mids.is_empty() { middles().collect() } else { mids }
}

/// The middles of the eight parts of any level.
fn middles() -> impl Iterator<Item = Square> {
    (0..8).map(|n| Square::new(10 + 19 * (n / 2), 5 + 10 * (n % 2)))
}

/// The places that show the most of these squares.
fn places(mut left: Vec<Square>) -> Vec<Square> {
    /// So many show a level whole.
    const MOST: usize = 8;
    let mut mids: Vec<Square> = Vec::new();
    while mids.len() < MOST {
        // From each of these all that the sight shows is inside of the level.
        let all = (5..=34).flat_map(|x| (6..=13).map(move |y| Square::new(2 * x, y)));
        let count = |mid: &Square| left.iter().filter(|q| shows(*mid, **q)).count();
        let Some((n, mid)) = all.map(|mid| (count(&mid), mid)).max_by_key(|(n, _)| *n) else {
            break;
        };
        // The last corners are worth a way of their own only where nothing else is left.
        if n == 0 || n < SIGHT as usize && !mids.is_empty() {
            break;
        }
        left.retain(|q| !shows(mid, *q));
        mids.push(mid);
    }
    mids
}

/// How a hero goes over the levels whose stairs up it does not know: to one part after another. A part is done with once it is seen, or once the hero
/// has come no nearer to it and seen nothing new for the longest time between two sights of the Amulet's, wherever it stands: behind a crowd an
/// Archeologist asked 57 times for the way to one. The lives after it do not go there again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sweep {
    aim: Option<Aim>,
    /// The parts that are done with, by the level's id.
    done: BTreeMap<String, Vec<Square>>,
    /// Where it stands with nothing new to see.
    stands: Option<Stand>,
    /// When it last went on.
    last: i64,
    /// Whether all parts of the level were done with, and it begins with the first again.
    pub anew: bool,
    /// The level and the turn before which no copy teleports about it for its stairs up again.
    pub scanned: Option<(Place, i64)>,
    /// The level on which no copy came down anywhere by those teleports, and how many looks in a row.
    rooted_looks: Option<(Place, u8)>,
    /// Where its copies last looked through rock for those in vain, and how many squares nobody had seen then.
    pub looked: Option<(Place, Square, u32)>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Aim {
    level: String,
    mid: Square,
    /// Whether it goes there however much of that was seen.
    whole: bool,
    /// The nearest that it came, and since when and for how many tries it has come no nearer and seen no more than this left dark.
    near: u8,
    since: i64,
    tries: u8,
    dark: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Stand {
    level: String,
    at: Square,
    since: i64,
    tries: u8,
    dark: u32,
}

impl Sweep {
    /// The most turns between two sights (`allmain.c`).
    pub const SIGHTS: i64 = 45;
    /// The tries that do for as many turns, as one in a crowd may take a turn or none.
    pub const TRIES: u8 = 10;
    /// So near a place the next step brings no other sight.
    const NEAR: u8 = 3;

    /// The part to go to next, or to wait at. None where it has stood for two sights with nothing new: it had better do something else first. `first` are
    /// places that come before all others.
    pub fn next(&mut self, level: &Level, at: Square, turn: i64, first: &[Square]) -> Option<Square> {
        let left = unseen_squares(level);
        let stays = |s: &Stand| s.level == level.id && at.dist(s.at) <= Self::NEAR && s.dark < left + SIGHT;
        let stand = self.stands.take().filter(stays).unwrap_or_else(|| Stand {
            level: level.id.clone(),
            at,
            since: turn,
            tries: 0,
            dark: left,
        });
        if turn - stand.since >= 2 * Self::SIGHTS || stand.tries >= 2 * Self::TRIES {
            if let Some(aim) = self.aim.take() {
                self.done.entry(aim.level).or_default().push(aim.mid);
            }
            return None;
        }
        self.stands = Some(stand);
        if let Some(mut aim) = self.aim.take().filter(|a| a.level == level.id) {
            let near = at.dist(aim.mid).max(Self::NEAR);
            if near < aim.near || aim.dark >= left + SIGHT {
                (aim.near, aim.since, aim.tries, aim.dark) = (near.min(aim.near), turn, 0, left);
            }
            let vain = turn - aim.since >= Self::SIGHTS || aim.tries >= Self::TRIES;
            let hides = |mid: Square| dark(level).filter(|q| shows(mid, *q)).count() >= SIGHT as usize;
            if vain {
                self.done.entry(aim.level).or_default().push(aim.mid);
            } else if aim.whole || hides(aim.mid) {
                let mid = aim.mid;
                self.aim = Some(aim);
                return Some(mid);
            }
        }
        let picked = self.pick(level, at, first).or_else(|| {
            self.done.remove(&level.id);
            self.anew = true;
            self.pick(level, at, first)
        });
        let (mid, whole) = picked?;
        self.aim = Some(Aim {
            level: level.id.clone(),
            mid,
            whole,
            near: at.dist(mid).max(Self::NEAR),
            since: turn,
            tries: 0,
            dark: left,
        });
        Some(mid)
    }

    /// The nearest part that is not done with, and whether it goes there whatever was seen of it: what a place that is done with would have shown counts
    /// for no other.
    fn pick(&self, level: &Level, at: Square, first: &[Square]) -> Option<(Square, bool)> {
        let none = Vec::new();
        let done = self.done.get(&level.id).unwrap_or(&none);
        let left: Vec<Square> = dark(level)
            .filter(|q| !done.iter().any(|mid| shows(*mid, *q)))
            .collect();
        let hides = |mid: &Square| left.iter().filter(|q| shows(*mid, **q)).count() >= SIGHT as usize;
        let near = |mid: &Square| mid.dist(at);
        let first = first.iter().copied().filter(hides).min_by_key(near);
        let next = first.or_else(|| places(left.clone()).into_iter().filter(hides).min_by_key(near));
        let whole = || middles().filter(|mid| !done.contains(mid)).min_by_key(near);
        next.map(|mid| (mid, false)).or_else(|| whole().map(|mid| (mid, true)))
    }

    /// Goes on: the turns that went by with something else brought it no nearer.
    fn resumes(&mut self, turn: i64) {
        let gone = (turn - self.last).max(0);
        if let Some(aim) = self.aim.as_mut().filter(|_| self.last > 0) {
            aim.since += gone;
        }
        self.last = turn;
    }

    /// Ends a try.
    pub fn pauses(&mut self, turn: i64) {
        if let Some(aim) = &mut self.aim {
            aim.tries += 1;
        }
        if let Some(stand) = &mut self.stands {
            stand.tries += 1;
        }
        self.last = turn;
    }

    /// Takes over what another life was done with.
    pub fn learns(&mut self, other: &Sweep) {
        for (level, mids) in &other.done {
            let done = self.done.entry(level.clone()).or_default();
            done.extend(
                mids.iter()
                    .filter(|mid| !done.contains(mid))
                    .copied()
                    .collect::<Vec<_>>(),
            );
        }
        let done = |aim: &Aim| self.done.get(&aim.level).is_some_and(|mids| mids.contains(&aim.mid));
        self.aim = self.aim.take().filter(|aim| !done(aim));
    }
}

/// The part of its level that it goes to for the stairs up, in a lair one of those where they are first.
fn next_aim(s: &mut State) -> Option<Square> {
    let first = lair(s).map_or(Vec::new(), |(_, first)| first);
    let mut sweep = std::mem::take(&mut s.found.sweep);
    let aim = s.level().and_then(|l| sweep.next(l, s.hero.at, s.hero.turn, &first));
    s.found.sweep = sweep;
    aim
}

/// A move of the other rulesets. Its type is written out, as one of them plays this very file.
fn played(m: Move, g: &mut Game) -> BoxFuture<'_, Result<(), Halt>> {
    Box::pin(m.play(g))
}

/// Finds the Quest's portal, which shows to nobody until it is stepped on: each copy paces a part of the floor of its own, and the
/// hero goes the way of the one that was taken through.
pub async fn portal(g: &mut Game) -> Result<(), Halt> {
    let Some(level) = g.state.level() else {
        return Err(Stop::NoWay("the Quest's portal".to_owned()).into());
    };
    let near = Reach::new(level, g.state.hero.at, &g.state.way(&g.state.boulders()));
    let floor = level.squares(Terrain::Floor).filter(|s| level.trap(*s).is_none());
    let (floor, apart): (Vec<Square>, Vec<Square>) = floor.partition(|s| near.cost(*s).is_some());
    let (place, all) = (g.state.hero.place, floor.len());
    let same = g.state.found.paced.filter(|(p, n, _)| (*p, *n) == (place, all));
    let vain = same.map_or(0, |(_, _, n)| n);
    g.state.found.paced = Some((place, all, vain.wrapping_add(1)));
    // The same floor again is worth a look now and then, as somebody may stand on the portal. In between it goes for what floor it knows of and has
    // no way to, by its pick or through hidden doors, and then through the rock. Of 82 heroes with the wand five looked over the same squares 10
    // to 120 times, one for nine minutes.
    let floor = match vain % AGAIN {
        0 => floor,
        1 if !apart.is_empty() => apart,
        2 if !apart.is_empty() && burrow(g).await? => return Ok(()),
        _ => return search(g).await,
    };
    let floor = Arc::new(floor);
    let set = g.copies(COPIES, "the Quest's portal", move |i, c| {
        let floor = floor.clone();
        Box::pin(async move {
            c.copy = true;
            let mut mine = floor[floor.len() * i / COPIES..floor.len() * (i + 1) / COPIES].to_vec();
            for _ in 0..mine.len() {
                let at = c.state.hero.at;
                let Some(n) = (0..mine.len()).min_by_key(|n| mine[*n].dist(at)) else {
                    break;
                };
                let to = mine.swap_remove(n);
                match walk(c, to, "a part of the floor").await {
                    Err(Halt::Refused(Refusal::Fishes)) => return Ok(Some(to)),
                    Err(Halt::Stopped(_)) => {}
                    went => went?,
                }
                if c.state.hero.place != place {
                    return Ok(Some(to));
                }
            }
            Ok(None)
        })
    });
    let judge = |t: &Tried<Option<Square>>| match t.out {
        Ok(Some(_)) if !t.state.hero.below(40) => Verdict::Take,
        Ok(Some(_)) => Verdict::Worth(t.state.hero.hp.into()),
        _ => Verdict::Never,
    };
    let best = set.within(LONGEST).best(judge).await;
    tracing::info!(found = best.is_some(), all, "a look for the Quest's portal");
    let Some((to, log)) = best.and_then(|t| Some((t.out.ok().flatten()?, t.log))) else {
        // It is where the hero has not been yet. A Rogue looked for it 105 times on a level whose other half nobody had seen.
        if g.state.found.mapped.contains(&place) || !map_told(g).await {
            return search(g).await;
        }
        return Ok(());
    };
    g.replay(log).await?;
    if g.state.hero.place == place {
        walk(g, to, "the Quest's portal").await?;
    }
    Ok(())
}

/// Becomes a xorn, for floor that it has no way to, where that leaves it the charges that the Quest takes. Says whether it did.
async fn burrow(g: &mut Game) -> Result<bool, Halt> {
    const KEPT: u32 = 2;
    let s = &g.state;
    let spare = s.remakes() > KEPT || s.charges();
    let able = s.chooses() && s.bares() && spare && !s.pressed(3) && !s.hero.is(Conditions::ASTRAY);
    Ok(able && shape::turn(g, Form::Xorn).await?)
}

/// Goes up a level, once it has found the way.
pub async fn up(g: &mut Game) -> Result<(), Halt> {
    let place = g.state.hero.place;
    let Some(at) = g.state.level().and_then(|l| l.up()) else {
        let dry = g.state.been(place).dry;
        // Some levels hide them for good from one who dug its way down.
        if dry >= VAIN && g.state.errand().is_some() && !g.state.reached.contains(&Goal::Wand) {
            tracing::info!(dry, text = %g.state.progress().summary, "the way back to the Quest is given up");
            g.state.found.quit = true;
            return Ok(());
        }
        return if dry > 0 { search(g).await } else { stretch(g).await };
    };
    match take_stairs(g, at, true).await {
        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
            g.play(Request::search(10)).await?;
            search(g).await
        }
        went => went,
    }
}
