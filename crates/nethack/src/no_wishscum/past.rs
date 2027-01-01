//! The way past what it grows on: the Quest first, for its Bell, while it is still above Medusa's level. No hero that has not wished
//! for the means crosses the water there on its way back up. Then the Castle, and on from there.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;

use super::live::{apart, search, shifted, stretch};
use super::{brawl, castle, flee, jump, loot, quest, scribe, shape, sortie, tower, trek};
use crate::call::{self, Decision, Move};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Species};
use crate::dice;
use crate::geom::{Branch, CELLS, Place, Shown, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::planes::{AIR, EARTH, FIRE, WATER, cross, feels, flown, haunted, leaves, lurks};
use crate::legs::{climb, sanctum};
use crate::look::map_told;
use crate::map::route::{Reach, Way, route};
use crate::map::{Level, Terrain, TrapKind};
use crate::moves::{SLIM, back, beside, heal, mend, take_stairs, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{self, advance, care};
use crate::scout::{Trail, scout};
use crate::state::{Bless, Form, Item, State};
use crate::text::{Conditions, Load};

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

    /// Whether it lacks the Bell, and has nothing that takes it back up past Medusa's level to its Quest.
    pub fn adrift(&self) -> bool {
        // A body without hands reads and zaps nothing for a while.
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        let below = self.past_medusa() && !self.in_branch(Branch::Quest) && hands;
        let bound = below && self.quests() && !self.pack.relics().candelabrum;
        let door = || {
            self.dungeon
                .way_into(Branch::Quest)
                .map(|(from, _)| self.dungeon.depth(from))
        };
        let up = || self.jumps() || door().is_some_and(|depth| self.leaps(depth));
        bound && self.grown_up() && self.errand().is_none() && !up()
    }

    /// Whether its life ends for that, once it has found so: of five heroes that went down without the Bell none had it by going on. One went up from the
    /// Castle in another life, and had it in 25 s.
    pub fn aground(&self) -> bool {
        self.found.adrift > 0 && self.adrift()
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
    // Without the Bell there is no ritual. While another save may lead to it the life ends here ([`State::aground`]), and else it goes on down.
    const LEFT: u8 = 3;
    if past && !g.copy && g.state.adrift() && g.state.found.adrift < LEFT {
        g.state.found.adrift += 1;
        tracing::info!(times = g.state.found.adrift, text = %g.state.progress().summary, "no way up to the Quest");
        if g.state.view.prompt.is_none() {
            g.play(Request::search(1)).await?;
        }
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
    // Its last charge is an arch-lich's there: over the water it teleports, and has the rest of that for the Sanctum.
    let hops = !downs.is_empty() && s.remakes() < 2 && s.goes_as_lich();
    if hops && trek::hop(g, trek::Aim::Down).await? {
        tracing::info!(at = ?g.state.hero.at, ?downs, form = ?g.state.hero.form, text = %g.state.progress().summary, "a hop to the stairs down");
        return Ok(true);
    }
    let s = &g.state;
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
    // The Amulet grants scrolls of charging. The last one before is for the bodies it takes there, whoever stands beside it: with one charge left and five
    // such scrolls unread a Caveman had copies go down first for 166 of his 300 s, and none of them came to the temple.
    let had = s.pack.charges(Kind::WAN_POLYMORPH);
    let wand = s.takes_charge(Kind::WAN_POLYMORPH, i16::MAX);
    let reads = !s.pressed(1) || !s.hero.below(30);
    if let Some(wand) = wand.filter(|_| above && shown && had < 2 && s.charges() && reads) {
        shape::charge(g, wand).await?;
        if g.state.pack.charges(Kind::WAN_POLYMORPH) > had {
            return Ok(true);
        }
    }
    if above && jump::tells(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    // Whoever comes to those stairs is no reason to stay: a Knight was beaten off them as she fought there, and never came back to them.
    if above && on && shown && s.strides() {
        let whole = matches!(s.hero.form, Some(Form::Lich | Form::Vampire)) && !s.hero.below(60);
        // A vampire has some 55 HP. A Samurai went down as one 90 times, her charge kept for the worm, and never came to the temple: that one is
        // to be wrested from the empty wand beside him.
        // Nor has a mind flayer more: a ring of silver makes one of who would be a vampire.
        let small = matches!(s.hero.form, Some(Form::Vampire | Form::Flayer));
        let slight = s.hero.form.is_none() || small && s.hero.hp_max < 80;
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

/// How a copy stands on the way up some turns after the others of its moment were made as well, in quarters of a HP: its HP with those of the body under
/// it, its light armor, on or yet to be put on, the levels and the charges, and who of those about it is gone, `stoned` or killed. The worst counts for
/// 50 HP. With 100 a cockatrice was worth more than an arch-lich of 118 HP with all its armor on in 88 of 89 choices, and of the 33 heroes who
/// had 90 HP or more and became one 10 lived for another hundred turns, where of 42 who stayed as they were 15 did.
pub fn stands(s: &State, from: &State, stoned: (usize, usize, usize)) -> i64 {
    const HP: i64 = 4;
    const WORTH: i64 = 200;
    const SOME: i64 = 60;
    const NEAR: i64 = 30;
    /// A level is a body's way, and a charge makes a body.
    const LEVEL: i64 = 160;
    const FILL: i64 = 160;
    let h = &s.hero;
    // So small a body is over in a turn or two.
    let body = match h.form {
        Some(Form::Cockatrice) => 0,
        _ => h.hp,
    };
    let own = h.under.map_or(0, |(hp, _)| hp);
    let killed = |is: &dyn Fn(Species) -> bool| s.kills.iter().skip(from.kills.len()).filter(|k| is(k.species)).count();
    let bad = |k: Species| k.info().names.iter().any(|n| WORST.iter().any(|w| n.contains(w)));
    let some = stoned.0.max(killed(&|_| true)) as i64;
    let worst = stoned.1.max(killed(&bad)) + stoned.2.max(killed(&|k| k == Species::WIZARD_OF_YENDOR));
    let near = s.foes_in(1).filter(|m| !m.still).count() as i64;
    let light = shape::PIECE * (loot::light(s) + loot::light_on(s)) / 2;
    let up = i64::from(from.depth() - s.depth());
    let charges = |s: &State| i64::from(s.pack.charges(Kind::WAN_POLYMORPH));
    let spent = (charges(from) - charges(s)).max(0) + i64::from(from.fills().saturating_sub(s.fills()));
    HP * (i64::from(body + own) + light) + WORTH * worst as i64 + SOME * some - NEAR * near + LEVEL * up - FILL * spent
}

/// A copy's way on from here till a turn, as it goes on any level, and a fight for the turns that are left.
async fn goes_on(c: &mut Game, i: usize, end: i64) -> Result<(), Halt> {
    let mut t = Trail::of(c, i);
    match Box::pin(climb::walk_till(c, &mut t, end)).await {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
        went => went?,
    }
    fights_on(c, i, end).await
}

async fn fights_on(c: &mut Game, i: usize, end: i64) -> Result<(), Halt> {
    let left = end - c.state.hero.turn;
    if left <= 0 || !c.state.pressed(2) {
        return Ok(());
    }
    match Box::pin(brawl::bout(c, i, left)).await {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => Ok(()),
        fought => fought,
    }
}

/// What else it has than to become a cockatrice, by as many copies: it fights as it is, goes on, takes another whole body, or zaps sleep, death or cold.
/// The best of them for as many turns.
async fn stays(g: &mut Game, copies: usize, turns: i64) -> Option<(i64, Tried<()>)> {
    /// The most rays of one copy.
    const RAYS: usize = 3;
    let from = g.state.clone();
    let end = from.hero.turn + turns;
    let set = g.copies(copies, "no cockatrice", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            apart(c, i).await?;
            match i % 4 {
                0 => return fights_on(c, i, end).await,
                2 => {
                    let form = if i % 8 < 4 { Form::Lich } else { Form::Vampire };
                    _ = shape::remake(c, form).await?;
                }
                3 => {
                    for n in 0..RAYS {
                        if !flee::lull(c, i / 4 + n).await? {
                            break;
                        }
                    }
                }
                _ => {}
            }
            goes_on(c, i, end).await
        })
    });
    let mut best = None;
    let judge = |t: &Tried<()>| match t.out {
        Ok(()) if !t.died() && t.state.hero.turn > from.hero.turn && t.state.pack.relics().amulet => {
            Verdict::Worth(stands(&t.state, &from, (0, 0, 0)))
        }
        _ => Verdict::Never,
    };
    set.better(&mut best, judge).await;
    best
}

/// Lets who stands about it strike a cockatrice: bare hands, claws and teeth turn to stone on that, a prince of demons too (`mhitu.c`
/// `passiveum`), and so does who it touches. Copies change and wait first, and the game does so as the one that was rid of the worst. On the way up they go on
/// from there for some turns, and what else it has is tried for as many: the game goes on as the best of all. Says whether it did.
async fn petrify(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const SETS: usize = 2;
    const TURNS: usize = 8;
    const WAITS: usize = 12;
    const KOPS: usize = 4;
    /// The turns that a cockatrice's copies and the others are held against each other for: of 89 heroes that came out of one 41 were dead within 20.
    const SPAN: i64 = 20;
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
    // The Planes let nobody go on past him.
    let weighs = climbs && !s.in_branch(Branch::Planes);
    let (from, end) = (s.clone(), s.hero.turn + SPAN);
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
                if weighs {
                    return Verdict::Worth(stands(&t.state, &from, (some, worst, him)));
                }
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
                for n in 0..if weighs { SPAN as usize } else { TURNS } {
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
                    if c.state.hero.form != Some(Form::Cockatrice) || weighs && c.state.hero.turn >= end {
                        break;
                    }
                }
                if fell.0 > 0 {
                    // It has him, whatever lies there.
                    match shape::take_up(c, &had).await {
                        Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
                        took => took?,
                    }
                    if weighs && c.state.hero.form != Some(Form::Cockatrice) {
                        goes_on(c, i, end).await?;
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
    if weighs && let Some((other, stay)) = stays(g, COPIES, SPAN).await {
        tracing::info!(cockatrice = worth, other, copy = stay.index, from = g.state.hero.hp, form = ?g.state.hero.form, left = best.state.hero.hp, hp = stay.state.hero.hp, body = ?stay.state.hero.form, foes = %g.state.about(), text = %g.state.progress().summary, "a cockatrice or not");
        if other >= worth {
            g.replay(stay.log).await?;
            return Ok(true);
        }
    }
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
    // Under a load that lets it take no step it does so whoever is near: a xan beside her kept a Valkyrie from it for 110 s.
    let still = !s.pressed(3) || s.hero.load >= Load::Overtaxed;
    let calm = still && !s.view.engulfed && s.view.prompt.is_none();
    if calm && s.too_heavy_with(0) {
        // Its light armor it keeps: a copy that is too heavy with it as a tengu lays it down itself, and any other way leads up with it on.
        return loot::cast(g, false).await;
    }
    // Naming it gives copies other dice at no time.
    let slips = s.slips_on().map(|(l, _)| l);
    // Earth is rock, and who can't become what goes through it digs. Its wand is empty by then: a Barbarian who had laid down the pick-axe looked for the
    // way to the portal there for 204 s.
    let picks = |i: &Item| i.kind == Kind::PICK_AXE;
    let shut = !(s.chooses() && s.alters());
    let last = |i: &Item| shut && picks(i) && !s.pack.items.iter().any(|o| picks(o) && o.id < i.id);
    let used = |i: &Item| {
        let small = [Class::Wand, Class::Ring, Class::Amulet, Class::Scroll, Class::Potion].contains(&i.kind.class());
        small
            || i.on()
            || i.letter == slips
            || last(i)
            || loot::plays(i)
            || loot::lasts(i)
            || i.wards()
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
        .filter(|_| s.pack.weight() > SLIM && still && !s.view.engulfed)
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

/// Reads in the game's own journal (`#chronicle`, which takes no turn) whether Medusa is dead, for one that covers its eyes from her: blind it is told
/// "You kill it!" and no name. A Barbarian zapped six death rays at what he felt beside her stairs, and stood there blindfolded for 200 s, with her dead.
async fn reads_journal(g: &mut Game) -> Result<(), Halt> {
    const AGAIN: i64 = 20;
    let s = &g.state;
    let turn = s.hero.turn;
    let lately = s.found.looked_up.is_some_and(|t| t <= turn && turn < t + AGAIN);
    let covered = s.folded().is_some() && s.minds_medusa() && climb::by_medusa(s);
    if g.copy || !covered || lately || s.view.prompt.is_some() || s.view.status.is_none() || s.view.engulfed {
        return Ok(());
    }
    g.state.found.looked_up = Some(turn);
    g.keys(r"#chronicle\r").await?;
    let view = &g.state.view;
    // Its last lines are told as messages.
    let mut lines = view.messages.iter().flat_map(|m| m.lines()).chain(view.text.lines());
    let dead = lines.any(|l| l.contains("killed Medusa"));
    g.keys(r"\e").await?;
    if dead {
        g.state.slain(Species::MEDUSA);
        tracing::info!(text = %g.state.progress().summary, "Medusa is dead, as the journal says");
    }
    Ok(())
}

/// Covers its eyes on the stairs that lead up to Medusa, where nothing else keeps it from her gaze, and bares them once she is behind it. Says whether it
/// did either.
async fn veils(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands) && !s.view.engulfed;
    let at_stairs = s.level().is_some_and(|l| l.ups().contains(&s.hero.at));
    let beneath = at_stairs && climb::beneath_medusa(s);
    let turn = s.hero.turn;
    let dead = !s.minds_medusa();
    let keys = match s.folded() {
        Some(fold) if (dead || !beneath && !climb::by_medusa(s)) && !fold.cursed() => {
            fold.letter.map(|l| s.pack.takes_off(l))
        }
        None if (beneath || climb::by_medusa(s)) && !s.faces_medusa() => s.fold().map(|l| format!("P{l}")),
        _ => None,
    };
    let Some(keys) = keys.filter(|_| hands) else {
        return Ok(false);
    };
    g.keys(keys).await?;
    tracing::info!(on = g.state.folded().is_some(), said = ?g.state.view.messages, text = %g.state.progress().summary, "what covers its eyes");
    Ok(g.state.hero.turn > turn)
}

/// Whether it knows the stairs up and no way there, with a map unread that may show one. A Valkyrie came into Asmodeus' lair from below, whose stairs up
/// she had seen on her way down: for 184 s she fought behind its hidden doors with five maps in the pack.
fn shut_in(s: &State) -> bool {
    let map = |i: &Item| i.kind == Kind::SCR_MAGIC_MAPPING && !i.cursed();
    let reads = !s.hero.is(Conditions::BLIND) && !s.hero.is(Conditions::CONFUSED) && s.pack.all().any(map);
    // Nobody maps the Sanctum.
    let place = s.hero.place;
    if s.burrows() || !reads || s.found.mapped.contains(&place) || s.dungeon.bottom(Branch::Gehennom) == Some(place) {
        return false;
    }
    let Some(level) = s.level() else { return false };
    let way = climb::aloft(s, &[]).unwrap_or(Way {
        secrets: true,
        ..s.way(&[])
    });
    let reach = Reach::new(level, s.hero.at, &way);
    let ups = level.ups();
    !ups.is_empty() && ups.iter().all(|up| reach.cost(*up).is_none())
}

/// Up with the Amulet, through the rock where it can: nothing but the Wizard follows it there. Says whether there was anything to do.
pub async fn climb(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let holds = s.pack.relics().amulet && !s.in_branch(Branch::Planes) && s.depth() > 1;
    if !holds || s.view.prompt.is_some() || s.view.status.is_none() {
        return Ok(false);
    }
    let (place, turn) = (s.hero.place, s.hero.turn);
    if s.found.came.is_none_or(|c| c.0 != place) {
        g.state.found.came = Some((place, turn));
    }
    let s = &g.state;
    // It has read where the Castle's trap doors are: an Archeologist who looked for the stairs up there as a xorn fell back to the Valley ten times.
    if s.level().is_some_and(|l| !l.trap_doors().is_empty()) {
        let place = s.hero.place;
        Arc::make_mut(&mut g.state.dungeon).knows_trap_doors(place);
    }
    let s = &g.state;
    // And where Medusa's stairs up are.
    if s.level().is_some_and(|l| l.shores().len() == 1) {
        let place = s.hero.place;
        Arc::make_mut(&mut g.state.dungeon).knows_shore(place);
    }
    // Asmodeus and Baalzebub ask for gold of who has no such sword in hand, and are gone for good with it.
    let s = &g.state;
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands) && !s.view.engulfed;
    if hands && s.pack.wielded().is_some_and(|w| !w.cursed() && s.provokes(w)) {
        let other = s.weapon().and_then(|i| i.letter).unwrap_or('-');
        g.keys(format!(r"w{other}\e")).await?;
        tracing::info!(%other, held = ?g.state.pack.wielded().map(|i| &i.name), text = %g.state.progress().summary, "a sword that lords of demons hate is put away");
    }
    if climb::emerge(g).await? {
        return Ok(true);
    }
    Box::pin(reads_journal(g)).await?;
    // Before its eyes are covered, and after that too: a Barbarian stood blindfolded beside her for 46 s with six charges.
    if let Some(ray) = g.state.slays_medusa().filter(|_| !g.state.view.engulfed) {
        g.keys(ray).await?;
        g.state.found.looked_up = None;
        Box::pin(reads_journal(g)).await?;
        tracing::info!(killed = g.state.killed(Species::MEDUSA).is_some(), text = %g.state.progress().summary, "a death ray at Medusa");
        return Ok(true);
    }
    if Box::pin(veils(g)).await? {
        return Ok(true);
    }
    // A Samurai fought on in sets of copies from 143 HP down to 26 of 250, a turn or two each, with five of these in his pack: the turn it takes counted
    // against each copy that drank.
    const DRINKS: i32 = 40;
    let s = &g.state;
    if s.hero.below(DRINKS) && s.renews() && s.pressed(3) && !s.view.engulfed {
        Box::pin(heal(g)).await?;
        tracing::info!(text = %g.state.progress().summary, "a drink on the way up");
        return Ok(true);
    }
    let s = &g.state;
    let r = s.pack.relics();
    // Each takes a turn that no copy looked at: a Knight fresh from the high priest's altar was dead of it at each restore.
    if (r.book || r.candelabrum) && !s.view.engulfed && !s.pressed(1) {
        sanctum::unburden(g).await?;
    }
    // What it carries goes on before the first level up, by a potion too.
    if g.state.unclad() && Box::pin(loot::don(g)).await? {
        return Ok(true);
    }
    shape::tries_rings(g).await?;
    if shape::eat_ring(g).await? {
        return Ok(true);
    }
    if scribe::free(g).await? || loot::dine(g).await? || loot::warded(g).await? {
        return Ok(true);
    }
    // Before the scrolls of charging: on the cursed paper that he had a Caveman wrote two of those, which empty a wand, and had no ink left.
    if scribe::light(g).await? {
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
    if Box::pin(jump::vault(g)).await? {
        return Ok(true);
    }
    if below && Box::pin(sanctum::unshut(g)).await? {
        return Ok(true);
    }
    climb::spots_town(&mut g.state);
    let rises = below && !climb::spares(&g.state);
    // Said before it drinks, as a save may be made the moment that it is up.
    let last = held == 1 && climb::beneath_orcus(&g.state) && (rises || g.state.rises_on());
    g.state.found.drunk |= last;
    if (rises || climb::flees(&g.state)) && lift(g, 1).await? {
        return Ok(true);
    }
    if last && g.state.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0 {
        g.state.found.drunk = false;
    }
    if Box::pin(flee::hush(g)).await? {
        return Ok(true);
    }
    if Box::pin(loot::lace(g)).await? || Box::pin(loot::don(g)).await? || scribe::supply(g).await? {
        return Ok(true);
    }
    if lighten(g).await? {
        return Ok(true);
    }
    // What a tengu carries is seen to there.
    let had = g.state.hero.turn;
    if g.state.hero.load >= Load::Stressed && g.state.hero.form != Some(Form::Tengu) {
        Box::pin(shape::unload(g)).await?;
        if g.state.hero.turn > had {
            return Ok(true);
        }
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
    if (hidden(&g.state) || shut_in(&g.state)) && !g.state.view.engulfed {
        Box::pin(map_told(g)).await;
    }
    if climb::flit(g).await? {
        return Ok(true);
    }
    let last = if g.state.alters() || g.state.charger().is_some() {
        2
    } else {
        1
    };
    // The last one is worth more in Orcus' town than any wait below it, but for who has nothing else: a Rogue stood whole before lava for 48 s with one.
    let marooned = climb::marooned(&g.state);
    let spare = held > last || marooned || !climb::beneath_orcus(&g.state);
    let parts = marooned && held == 1 && climb::beneath_orcus(&g.state);
    g.state.found.drunk |= parts;
    if spare && (climb::by_medusa(&g.state) || marooned || !open(&g.state)) && lift(g, 1).await? {
        return Ok(true);
    }
    if parts && g.state.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0 {
        g.state.found.drunk = false;
    }
    let deep = g.state.in_gehennom() && open(&g.state);
    // A xorn looks for stairs that no map shows as well as any other, but its HP do not come back while it does.
    let hunted = climb::hunted(&g.state) && climb::open(&g.state, Some(Form::Air));
    // Baalzebub's lair has walls all about the stairs that lead there from below.
    // And a maze with walls of lava none that a xorn goes through.
    let fiery = g.state.level().is_some_and(Level::fiery);
    let walled = (g.state.found.walled == Some(g.state.hero.place) || g.state.pocketed()) && !fiery;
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
    let hops = s.pack.charges(Kind::WAN_TELEPORTATION) > 0 || s.hopper().is_some();
    // A Wizard stood in the crowd on a level of his tower for 93 s as a vampire, for the sake of seven charges that take nobody anywhere there.
    let hops = hops && !s.barred.contains(&s.hero.place) && !jump::bars(s);
    let lasts = match s.hero.form {
        // The last charges are worth more than another body to one in a whole one: it looks for the way on its feet.
        Some(form @ (Form::Lich | Form::Vampire)) if lair.is_some() => form == body,
        Some(Form::Lich | Form::Vampire) if hunted || walled => false,
        Some(Form::Lich | Form::Vampire) if hops => true,
        // The high priest's temple has no door that anyone knows of: a Monk stood in it for 200 turns, whole, with a charge and a scroll.
        Some(Form::Lich) if s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place) => body == Form::Lich,
        // The ring's bodies cost nothing: a Barbarian with it stood for 38 minutes as an arch-lich in the water that he had waded into as a xorn.
        // A Wizard stood whole before a river of lava for 80 s, looking for other ways, with a charge and a scroll for it kept.
        Some(Form::Lich) => body == Form::Lich || !spare && !s.morphs() && !climb::parted(s),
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
    let trap =
        g.state.found.changes.filter(|_| {
            !lasts && !g.state.hero.polymorphed && g.state.chooses() && g.state.pack.all().all(|i| !i.wards())
        });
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
        // Who is no xorn looks for them on foot, and once that came to nothing on a level it goes about there itself every other time: of 826 more such looks
        // 23 found them.
        let walks = walled && !s.burrows() && !s.found.walks;
        let looks = hidden(s) && !fiery && !walks;
        g.state.found.walks = walks;
        if looks {
            let went = prospect(g).await?;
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
    if Box::pin(shape::hurry(g)).await? {
        return Ok(true);
    }
    // From afar each copy has the whole way to the stairs before it, and a strong hero walks there first.
    if !g.state.sturdy() || g.state.level().and_then(Level::up) == Some(g.state.hero.at) {
        climb::peek(g).await?;
    }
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
    // The copy that got the furthest may stand before a question, and with that open no save is made.
    let (asked, said) = (g.state.view.prompt.clone(), g.state.view.messages.clone());
    if !matches!(went, Err(Halt::Over(_))) {
        trek::closes(g).await?;
    }
    let maps = g.state.pack.count(Kind::SCR_MAGIC_MAPPING);
    let charges = g.state.pack.charges(Kind::WAN_POLYMORPH);
    let hops = g.state.pack.charges(Kind::WAN_TELEPORTATION);
    let (load, weight) = (g.state.hero.load, g.state.pack.weight());
    tracing::info!(maps, charges, hops, form = ?g.state.hero.form, ?load, weight, ?went, turns = g.state.hero.turn - turn, ?from, at = ?g.state.hero.at, foes = %g.state.about(), ?said, ?asked, text = %g.state.progress().summary, "up");
    // It can neither break a boulder nor get by it, and has no hands to change with: whoever comes ends the body.
    let vain = said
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
        // A stair takes a quick one no turn, and passed for nothing done: the bare climb then looked over the next level in copies.
        went => went.map(|()| g.state.hero.turn > turn || g.state.hero.place != from.0),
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

impl State {
    /// The body that it asks for where its ring of polymorph changes it on one of the Planes. An air elemental can only engulf, and nothing that is huge
    /// lets itself be engulfed (`mhitm.c` `engulf_target`): not another one, no vortex and no fog cloud. Nor can any of these do anything to it, and a
    /// Tourist with all his HP stood among eight of them for two minutes. A black dragon is too big for them as well, flies, and its breath leaves
    /// nothing of who stands in a line. Fire's own elementals and vortices are as large.
    pub fn suited(&self) -> Form {
        // A look begins with nothing but what the one before it came to: a dragon became an elemental again there, in the middle of the crowd.
        let fights = self.hero.form == Some(Form::Dragon) && self.pressed(1);
        match (self.hemmed || fights || self.course.shut > 0) && flown(self.depth()) {
            true => Form::Dragon,
            false => suits(self.depth()),
        }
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
    let turn = s.hero.turn;
    if depth == WATER {
        g.state.found.waded.get_or_insert(turn);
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
    let body = match depth {
        // By the ring it comes to a body among its foes there, as it does not on Air.
        FIRE => g.state.suited(),
        _ if next => suits(AIR),
        _ => suits(depth),
    };
    // He comes to it as it sets foot on Earth, and his touch is a bare hand's.
    if depth == EARTH && !portal && Box::pin(petrify(g)).await? || crouch(g).await? {
        return Ok(true);
    }
    // All that a cockatrice wore fell off it, and is in the pack at best.
    if (depth == 1 || depth == EARTH) && !portal && Box::pin(loot::don(g)).await? {
        return Ok(true);
    }
    // Nobody comes to it here for the turn or five of a meal, and on Earth no god hears one that is weak with hunger.
    if depth == 1 && g.state.meal_here().is_some() && Box::pin(loot::dine(g)).await? {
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
    if !portal && Box::pin(shape::hurry(g)).await? {
        return Ok(true);
    }
    let (turn, at, form, fell) = (
        g.state.hero.turn,
        g.state.hero.at,
        g.state.hero.form,
        g.state.kills.len(),
    );
    let went = Box::pin(cross(g)).await;
    tracing::info!(?went, turns = g.state.hero.turn - turn, from = ?at, at = ?g.state.hero.at, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "over the Planes");
    let stood = g.state.hero.at == at && g.state.depth() == depth && !g.state.at_special("astral");
    let fell = g.state.kills.len() > fell;
    let flies = g.state.ruleset.finds_gear && flown(depth);
    g.state.course.shut = g.state.course.shut_after(flies, stood, (form, g.state.hero.form), fell);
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
    pub fn walled(&self) -> bool {
        matches!(self.underfoot(), Terrain::Unseen | Terrain::Rock | Terrain::Wall)
    }

    /// Whether it stands on a few squares that rock shuts in, where a xorn came and nobody else gets out. Baalzebub's lair has two such, of one square each
    /// (`baalz.lua`). What is dark beside it is rock, or it would see the floor there.
    pub fn pocketed(&self) -> bool {
        const FEW: usize = 8;
        let at = self.hero.at;
        let Some(level) = self.level().filter(|_| !self.hero.is(Conditions::BLIND)) else {
            return false;
        };
        let way = Way {
            phases: false,
            secrets: true,
            ..self.gait(&[])
        };
        let reach = Reach::new(level, at, &way);
        let within = |q: &Square| reach.cost(*q).is_some();
        let pocket: Vec<Square> = (0..CELLS).map(Square::of_cell).filter(within).take(FEW + 1).collect();
        let shuts = |q: Square| match level.terrain(q) {
            Terrain::Rock | Terrain::Wall => true,
            Terrain::Unseen => q.dist(at) <= 1,
            _ => false,
        };
        let shut = |q: &Square| q.around().all(|(_, n)| within(&n) || shuts(n));
        !self.walled() && pocket.len() <= FEW && pocket.iter().all(shut) && !level.ups().iter().any(within)
    }

    /// Whether it is in rock where nothing that stands on a floor comes beside it.
    fn buried(&self) -> bool {
        self.level().is_some_and(|l| l.buried(self.hero.at))
    }
}

/// The squares from the middle of a part of a level at which it sees that.
const NEAR: u8 = 3;
/// How far to each side the Amulet shows the level (`detect.c` `do_vicinity_map`).
const SIGHT: u8 = 9;

/// One move of a look through rock: to the square nearest `mid`, and there a wait.
async fn toward(c: &mut Game, mid: Square, idle: u16) -> Result<(), Halt> {
    let (at, way) = (c.state.hero.at, c.state.way(&[]));
    let reach = c.state.level().map(|l| Reach::new(l, at, &way));
    let all = (0..CELLS).map(Square::of_cell);
    let all = all.filter(|q| reach.as_ref().is_some_and(|r| r.cost(*q).is_some()));
    match all.min_by_key(|q| (q.dist(mid), q.dist(at))) {
        Some(to) if to != at && at.dist(mid) > NEAR => advance(c, to, way, idle).await,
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
    for n in 0..SETS {
        bare(g).await?;
        combs(&mut g.state);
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
                Ok(())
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
    // What stands about it kills the copies before they see enough: it goes the way of the one that came the farthest.
    combs(&mut g.state);
    let (turn, parts) = (g.state.hero.turn, parts(&g.state));
    let went = scout(g, COPIES, "a way through rock", move |g, t| {
        let mid = parts[t.index % parts.len()];
        Box::pin(async move {
            while let Some(level) = g.state.level().filter(|l| l.up().is_none()) {
                let left = gloom(level) + u32::from(g.state.hero.at.dist(mid));
                t.mark(g, left).await?;
                look_on(g, mid, false, t.idle).await?;
            }
            Ok(())
        })
    })
    .await;
    tracing::info!(?went, turns = g.state.hero.turn - turn, at = ?g.state.hero.at, foes = %g.state.about(), text = %g.state.progress().summary, "a way through rock");
    match went {
        Err(Halt::Stopped(_)) => Ok(false),
        went => went.map(|_| g.state.hero.turn > turn),
    }
}

/// Whether what it knows of a special level brings it nearer to a square there.
fn leads(s: &State, mid: Square) -> bool {
    const NEARER: u8 = 3;
    let Some(level) = s.level().filter(|l| !l.special.is_empty()) else {
        return false;
    };
    let reach = Reach::new(level, s.hero.at, &s.way(&[]));
    let far = s.hero.at.dist(mid);
    level
        .known()
        .any(|q| q.dist(mid) + NEARER < far && reach.cost(q).is_some())
}

/// One move of a look through rock.
async fn look_on(c: &mut Game, mid: Square, flies: bool, idle: u16) -> Result<(), Halt> {
    let explore = Request::Explore {
        count: 30,
        near: Some(1),
    };
    let went = match care(c, 40).await {
        // Through a lair whose map it knows it goes straight on, and looks about only from there.
        Ok(false) if flies && idle == 0 && !leads(&c.state, mid) => c.play(explore).await,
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
    // What the Amulet shows it comes with no word where the things there were known already, and a thing on the stairs passes for floor: the copies of a
    // Healer stood beside the only stairs up of a maze for 190 s, and told him that there were none.
    let saw = |m: &String| m.contains("sense your surroundings");
    if c.state.hero.at.dist(mid) <= SIGHT || c.state.view.messages.iter().any(saw) {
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

/// Where the stairs up of the Castle, of Medusa's level or of a demon lord's lair are by its own file (`castle.lua`, `medusa-3.lua`, [`Level::upward`]),
/// which any player can read, as places to look from, and the body that comes there.
fn lair(s: &State) -> Option<(Form, Vec<Square>)> {
    let level = s.level()?;
    let looks = |x: u8| [4, 10, 16].map(|y| Square::new(x, y));
    let banks = level.banks();
    if !banks.is_empty() {
        return Some((Form::Xorn, banks.into_iter().flat_map(looks).collect()));
    }
    // From each of these squares it sees those about it.
    const APART: u8 = 4;
    let mut shores: Vec<Square> = Vec::new();
    for q in level.shores() {
        if shores.iter().all(|k| k.dist(q) > APART) {
            shores.push(q);
        }
    }
    if !shores.is_empty() {
        return Some((Form::Vampire, shores));
    }
    // The wings of three vampires gave out over the water, once Juiblex had swallowed them.
    let form = if level.swamp() { Form::Titan } else { Form::Xorn };
    let x = level.upward()?;
    Some((form, looks(x).to_vec()))
}

/// Where to look for the stairs up: where a lair has them, and else in all parts that nobody has seen.
fn parts(s: &State) -> Vec<Square> {
    let combed = s.found.combed.as_ref().filter(|(place, _)| *place == s.hero.place);
    let combed = combed.map_or(&[][..], |(_, mids)| mids);
    let unseen = s.level().map_or(Vec::new(), |l| unseen(l, combed));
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

/// The middles of the parts that a level is looked over in, each as wide and high as the Amulet's sight.
fn mids() -> impl Iterator<Item = Square> {
    (0..8).map(|n| Square::new(10 + 19 * (n / 2), 5 + 10 * (n % 2)))
}

/// Notes the places to look from that it stands by, and forgets them all once each part was looked at. A part that is solid rock shows no floor however
/// often it is looked at: a Barbarian went to the same corner of one 26 times, for 74 s.
pub fn combs(s: &mut State) {
    let (place, at) = (s.hero.place, s.hero.at);
    let blank = s.level().map_or(Vec::new(), |l| [slits(l), slits(&l.own())].concat());
    let combed = s.found.combed.get_or_insert_with(|| (place, Vec::new()));
    if combed.0 != place {
        *combed = (place, Vec::new());
    }
    for q in mids().chain(blank).filter(|q| q.dist(at) <= NEAR) {
        if !combed.1.contains(&q) {
            combed.1.push(q);
        }
    }
    if mids().all(|mid| combed.1.contains(&mid)) {
        combed.1.clear();
    }
}

/// How much of a level nobody has seen, for the worth of a way through it.
fn gloom(level: &Level) -> u32 {
    30 * dark(level).len() as u32 + 5 * slits(level).len() as u32
}

/// Those of the parts that nobody has seen.
fn dark(level: &Level) -> Vec<Square> {
    /// The squares with a floor or a door in one that was seen. A maze has 90.
    const SEEN: usize = 25;
    let known: Vec<Square> = level.known().collect();
    let seen = |mid: &Square| {
        known
            .iter()
            .filter(|q| q.x.abs_diff(mid.x) < 10 && q.y.abs_diff(mid.y) < 6)
            .count()
    };
    mids().filter(|mid| seen(mid) < SEEN).collect()
}

/// Where to look from for the columns that nobody has seen in the upper or the lower half of a level, those at its ends first. The Amulet shows nine
/// squares to a side, so from the middle of a part a hero that stopped a little short of it saw all but the last columns. One stairs up in eight of those
/// below the Castle is in columns 1 to 3 or 75 to 78, and a Knight went to and fro before some in column 3 for 225 s.
pub fn slits(level: &Level) -> Vec<Square> {
    /// How far from its last column one is looked at: the hero stops up to three squares short of there.
    const FAR: u8 = 5;
    const WALLS: usize = 10;
    let told = |x: u8, y: u8| level.terrain(Square::new(x, y)) != Terrain::Unseen;
    let solid = |x: u8, y: u8| matches!(level.terrain(Square::new(x, y)), Terrain::Wall | Terrain::Rock);
    // One with no way through it from top to bottom is the outer wall.
    let shuts = |x: &u8| {
        let mut rows = (3..=17).filter(|y| told(*x, *y));
        rows.clone().count() >= WALLS && rows.all(|y| solid(*x, y))
    };
    let first = (1..40).rev().find(shuts).unwrap_or(2) + 1;
    let last = (40..79).find(shuts).unwrap_or(79) - 1;
    let mut found: Vec<(bool, Reverse<u8>, Square)> = Vec::new();
    for (rows, y) in [(3..=10, 5), (10..=17, 15)] {
        let blank = |x: &u8| !rows.clone().any(|y| told(*x, y));
        let mut x = first;
        while x <= last {
            let wide = (x..=last).take_while(blank).count() as u8;
            if wide == 0 {
                x += 1;
                continue;
            }
            let end = x + wide - 1;
            let edge = x == first || end == last;
            // One column between others that were seen is a wall that shows from no side.
            if edge || wide > 1 {
                let from = if end == last {
                    end - FAR.min(wide - 1)
                } else {
                    x + FAR.min(wide - 1)
                };
                found.push((!edge, Reverse(wide), Square::new(from, y)));
            }
            x = end + 1;
        }
    }
    found.sort_unstable();
    found.into_iter().map(|f| f.2).collect()
}

/// The places to look about from, but for those that it has `combed`: the parts that nobody has seen, then the columns. With all of that seen something lies
/// on the stairs, and a copy that passed took it for floor: then those that the hero itself has not seen.
pub fn unseen(level: &Level, combed: &[Square]) -> Vec<Square> {
    let left = |q: &Square| !combed.contains(q);
    let own = level.own();
    let edges = [slits(level), dark(&own)].concat();
    let mut all = [dark(level), edges, slits(&own), mids().collect()].into_iter();
    all.find_map(|some| {
        let some: Vec<Square> = some.into_iter().filter(left).collect();
        (!some.is_empty()).then_some(some)
    })
    .unwrap_or_else(|| mids().collect())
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
