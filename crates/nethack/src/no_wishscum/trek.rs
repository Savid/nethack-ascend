//! From one level to the next with found gear alone, in Gehennom and on the way down to the Castle with the Bell. Each level is crossed in
//! copies first: a hero that beats all that comes dies there, and one that is seen to be cut off goes another way.

use std::time::Duration;

use super::live::shifted;
use super::{brawl, flee, ink, jump, loot, shape, shots, tower};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Species};
use crate::dice;
use crate::geom::{Branch, CELLS, Dir, Place, Square};
use crate::guard::Refusal;
use crate::legs::stock::{self, ashore, dig};
use crate::look;
use crate::machine::Step;
use crate::map::route::{Reach, Way, drowns, route};
use crate::map::{Level, Terrain, Trap, TrapKind};
use crate::moves::{SLIM, beside, climb, mend};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::push::{advance, care, strike};
use crate::scout::{Trail, scout};
use crate::state::{Bless, Form, Item, State};
use crate::text::{Conditions, Hunger, Load};

const COPIES: usize = 32;
/// The share of HP a copy drinks under.
const LOW: i32 = 40;
/// The moves a copy makes before the best of them is played.
const MOVES: usize = 40;
/// What a level counts in steps on which no way on was seen.
const UNSEEN: u32 = 160;
/// What each that stands about the hero does: where they fill the way, to beat one is a step on it.
const CROWD: u32 = 5;
/// What a dig counts in steps.
const DIG: u32 = 8;

/// Where a crossing leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    Down,
    Up,
    /// A square of the level.
    At(Square),
    /// A trap door of it, to fall by.
    Door(Square),
}

/// All that a crossing begins from: the turn, the HP, the hero's square, the squares it knows, and the ways that it sees to its aim.
#[derive(Clone, Debug, PartialEq)]
pub struct Moment {
    turn: i64,
    hp: i32,
    at: Square,
    seen: i64,
    aim: Aim,
    ways: Vec<Square>,
}

/// Goes to a level of this branch by its depth.
pub async fn to(g: &mut Game, depth: i16) -> Result<(), Halt> {
    // The mazes between Vlad's Tower and the Wizard's ended most lines that walked them. One level down is a hole away.
    let far = depth < g.state.depth() || depth > g.state.depth() + 1;
    // The Wizard and the liches curse what it carries, and such a scroll takes it over all the mazes below his tower at once.
    let lacks = !g.state.leaps(depth) || g.state.leaps_held() == 0;
    if far && !g.copy && g.state.pack.relics().book && g.state.hero.cursed_turn.is_some() && lacks {
        jump::tell(g).await?;
    }
    let s = &g.state;
    let leaps = far && s.leaps_on(depth);
    tracing::info!(depth, leaps, blanks = s.blanks(), text = %s.progress().summary, "to another level");
    if leaps && !g.copy && jump::leap(g, depth).await? {
        return Err(Stop::Alone.into());
    }
    while g.state.depth() != depth {
        let aim = if depth < g.state.depth() { Aim::Up } else { Aim::Down };
        if aim == Aim::Down && g.state.dungeon.vibrating() == Some(g.state.hero.place) {
            break;
        }
        cross(g, aim, far.then_some(depth)).await?;
        // Each level it comes to is a moment to come back to, once the leg ends there.
        if g.state.depth() != depth && g.state.dungeon.vibrating() != Some(g.state.hero.place) {
            return Err(Stop::Alone.into());
        }
    }
    Ok(())
}

/// Goes to a trap door of this level, or falls by one on the way there.
pub async fn fall(g: &mut Game, door: Square) -> Result<(), Halt> {
    cross(g, Aim::Door(door), None).await
}

/// Goes to a square of this level.
pub async fn over(g: &mut Game, at: Square) -> Result<(), Halt> {
    cross(g, Aim::At(at), None).await
}

/// Goes there or to the next level, and ends once it had better be asked again how it goes on: `leap` is the depth that it would leap to.
async fn cross(g: &mut Game, aim: Aim, leap: Option<i16>) -> Result<(), Halt> {
    /// The turns till it is asked for its leap again.
    const AGAIN: i64 = 20;
    let place = g.state.hero.place;
    let asked = g.state.hero.turn;
    // A worm that swallowed the Wizard zaps and reads nothing.
    let hands = |s: &State| s.hero.form.is_none_or(Form::hands);
    let bound = g.state.pack.relics().book && !g.state.invoked() && !g.copy && !hands(&g.state);
    let (mut stood, mut read) = (0, false);
    // The crossings in a row that showed no more of the level, no way on known.
    let (mut dry, mut swam) = (0, 0);
    while !there(&g.state, place, aim) {
        // Its floor may have told only now that no way leads on: heroes looked for one for minutes, the square already found.
        if aim == Aim::Down && g.state.dungeon.vibrating() == Some(place) {
            return Err(Stop::Alone.into());
        }
        // Its leap past all the levels below may be open by now. A Caveman with a cursed scroll of teleportation walked about the Wizard's
        // level as an arch-lich in 27 lines, as he had been asked for that as a worm alone.
        let leaps = leap.is_some_and(|d| !g.copy && g.state.hero.turn >= asked + AGAIN && g.state.leaps_on(d));
        if leaps || bound && hands(&g.state) && !g.state.view.engulfed {
            return Err(Stop::Alone.into());
        }
        if aim == Aim::Down && jump::down(g).await? {
            continue;
        }
        // In a wall of water it sees the squares beside it alone, and the floor there looks like rock. A giant struck a Caveman into one on
        // Dlvl 38, and she knew of no way out of it for as long as she played.
        if swam < 3 && g.state.underfoot() == Terrain::WaterWall && !g.state.way(&[]).wet {
            swam += 1;
            ashore(g).await?;
            continue;
        }
        // Whoever has a hole at hand is gone before what is about comes, and rests further on.
        let falls = aim == Aim::Down && g.state.pack.charges(Kind::WAN_DIGGING) > 0 && digs(&g.state);
        if !falls || g.state.hero.below(50) || stood > 0 {
            rest(g, stood > 0).await?;
        }
        if lay_picks(g).await? {
            continue;
        }
        let known = ways(&g.state, aim);
        // One that fell into a part of the level it had not seen knew the stairs and no way to them, and stood there for minutes.
        let shut = stood > 0 && aim == Aim::Down && !known.iter().any(|w| near(&g.state, *w));
        let blind = (known.is_empty() || shut) && !(aim == Aim::Down && digs(&g.state));
        if blind && !read {
            read = true;
            if look::map_told(g).await {
                continue;
            }
        }
        // The floor of what may be the last level is worth no zaps before it was looked at: a Wizard was found there at his.
        let last = place.branch == Branch::Gehennom && place.level >= 19 && dry == 0;
        if blind && (hop(g, aim).await? || aim == Aim::Down && !last && wrest(g).await?) {
            continue;
        }
        // In Gehennom 33 of 515 such looks found one by their first set, and 7 of 482 by the second: the hero goes on in between.
        if blind && !g.state.looked_here(aim != Aim::Down) {
            // The copies tell what they saw of it.
            let found = move |s: &State| ways(s, aim).iter().any(|w| !shut || near(s, *w));
            let sets = if g.state.in_gehennom() { 1 } else { look::SETS };
            let looked = look::look_for(g, "the way on", sets, found).await;
            if let Err(halt @ (Halt::Over(_) | Halt::Lost(_))) = looked {
                return Err(halt);
            }
            if matches!(looked, Err(Halt::Stopped(Stop::NoWay(_)))) {
                g.state.looks_in_vain(aim != Aim::Down);
            }
        }
        if stood == 0 && stroll(g, place, aim).await? {
            continue;
        }
        closes(g).await?;
        let (from, seen) = ((g.state.hero.place, g.state.hero.at), g.state.mapped());
        let moment = Moment {
            turn: g.state.hero.turn,
            hp: g.state.hero.hp,
            at: g.state.hero.at,
            seen,
            aim,
            ways: ways(&g.state, aim),
        };
        // The dice are the same as well. Of 12,161 sets that were played again so none came off, for a third of the time that crossings took.
        let went = if g.state.found.foiled.as_ref() == Some(&moment) {
            g.state.course.vain = g.state.course.vain.saturating_add(1);
            Err(Stop::Stuck("a crossing".to_owned()).into())
        } else {
            scout(g, COPIES, "a crossing", move |g, t| Box::pin(go(g, t, aim))).await
        };
        if matches!(went, Err(Halt::Stopped(_))) {
            g.state.found.foiled = Some(moment);
        }
        // What they saw of the level counts for the next of them: a way that is shut looks the nearest till somebody stood before it.
        g.hear();
        // Copies are judged by the ground they gain, and under water none knows of any.
        if g.state.view.messages.iter().any(|m| m.contains("Turbulence torpedoes")) {
            ashore(g).await?;
        }
        if aim == Aim::Down && !g.copy {
            let on = ways(&g.state, aim).first().map(|w| left_to(&g.state, *w));
            g.state.bogs_down(on.filter(|_| g.state.hero.place == place));
        }
        let left = ways(&g.state, aim).first().map(|w| far(&g.state, *w));
        tracing::info!(?aim, ?went, calm = g.state.calm(), at = ?g.state.hero.at, ?left, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a crossing");
        tracing::debug!(view = %g.state.view.text, "after a crossing");
        // Copies that all stay where they are found no way either, though none says so: a Rogue stood by a river of lava for 90 s.
        let unmoved = from == (g.state.hero.place, g.state.hero.at) && stood > 0;
        let barred = left.is_none_or(|n| n >= UNSEEN);
        dry = if barred && g.state.mapped() < seen + 5 {
            dry + 1
        } else {
            0
        };
        let went = match went {
            Ok(_) if unmoved && left.is_none_or(|n| n >= UNSEEN) || dry > 3 => {
                Err(Stop::NoWay("a way on".to_owned()).into())
            }
            // On a rim of floor with lava all about it every dig comes to nothing: a Caveman on one stood by its stairs, whole and alone. One that
            // walks to and fro on it is no better off: a Knight did for 201 s, with three charges for the wings that take it over.
            Err(Halt::Stopped(Stop::Stuck(_)))
                if (unmoved && stood > 1 || dry > 3) && barred && !g.state.pressed(3) =>
            {
                Err(Stop::NoWay("a way on".to_owned()).into())
            }
            went => went,
        };
        match went {
            Ok(_) => {}
            // A Knight in plate mail stood before the one gap for 365 crossings.
            Err(Halt::Stopped(Stop::NoWay(_))) if pinched(&g.state) && loot::slim(g, SLIM).await? => {}
            Err(Halt::Stopped(Stop::NoWay(_)))
                if hop(g, aim).await? || Box::pin(soar(g, aim)).await? || Box::pin(bore(g, aim)).await? => {}
            // A river of lava parts many a maze. The stairs up from the level below end on its other side, or a fall there does.
            Err(Halt::Stopped(Stop::NoWay(_))) if aim != Aim::Down && round(g, aim).await? => {
                return Err(Stop::Alone.into());
            }
            // Walls of water let through who does not breathe, and wash what it reads blank. So it reads one of those that leave the level first.
            Err(Halt::Stopped(Stop::NoWay(_))) if !g.copy && g.state.kept_dry() => {
                let on = g.state.depth() + if aim == Aim::Up { -1 } else { 1 };
                let last = g.state.dungeon.vibrating() == Some(place);
                if !last && !g.state.keeps_leap() && Box::pin(jump::leap(g, on)).await? {
                    return Err(Stop::Alone.into());
                }
                g.state.found.awash = Some(place);
                g.state.found.foiled = None;
                tracing::info!(blanks = g.state.blanks(), text = %g.state.progress().summary, "through walls of water");
            }
            // Rock bars no xorn from stairs that it knows of, or out of a cell with nothing unseen about it, where it has nothing that digs and no
            // wings lead there. Nor where its digs came to nothing: a Wizard stood in one on the Wizard's Tower's first level for 200 s, whose
            // floor and walls no pick opens, with a cursed pick-axe in the pack and five charges.
            Err(Halt::Stopped(Stop::NoWay(_)))
                if (left.is_some() || g.state.unwalked().is_none())
                    && (!digs(&g.state) || stood > 1 || dry > 3)
                    && !g.state.wants_wings()
                    && shape::turn(g, Form::Xorn).await? => {}
            // Its hand is free again in a body that has none: a Caveman leapt into a pocket of a maze, and a cursed dagger kept her from her
            // pick-axe for as long as she played.
            Err(Halt::Stopped(Stop::NoWay(_)))
                if aim == Aim::Down && g.state.unclasps() && shape::turn(g, Form::Worm).await? =>
            {
                return Err(Stop::Alone.into());
            }
            // Where no floor is to be dug there are wings.
            Err(Halt::Stopped(Stop::NoWay(_))) if !g.state.hero.floats() && shape::turn(g, Form::Vampire).await? => {}
            // One that steps to and fro never stands: a Monk with no way on known did between two squares for a minute, and on. Of 97 that had
            // found none after four of these 7 did later.
            Err(Halt::Stopped(why)) if stood < 3 && dry < 8 => {
                g.play(Request::Look).await?;
                tracing::info!(%why, view = %g.state.view.text, "no crossing");
            }
            Err(halt) => return Err(halt),
        }
        stood = if from == (g.state.hero.place, g.state.hero.at) {
            stood + 1
        } else {
            0
        };
        // A boulder shuts the way of one with nothing to dig with: a Samurai stood 8 squares from Vlad's stairs for 90 s. Rock shuts no xorn's.
        let spare = g.state.remakes() > 2 || g.state.charges();
        if stood == 2 && aim != Aim::Down && g.state.chooses() && spare && !g.state.burrows() {
            shape::turn(g, Form::Xorn).await?;
        }
        if stood > 4 {
            return Err(Stop::Stuck("a crossing".to_owned()).into());
        }
    }
    Ok(())
}

/// Whether it can climb out of deep water now where it did not mean to go.
fn sunk(s: &State) -> bool {
    s.submerged() && !s.view.engulfed && s.view.prompt.is_none()
}

/// Clears the shore from under water and climbs out, in a body that does not breathe. A blow knocks an arch-lich off the Castle's bank into the
/// moat, and all that would fight it gathers there. It found no free square to climb out on, or carried too much to, stood in there till that
/// body was over, and drowned, line after line. Copies tell whether it is over soon, as its turns are counted: another begins them anew. Says
/// whether it did something.
pub async fn surface(g: &mut Game) -> Result<bool, Halt> {
    const LOOKS: usize = 4;
    if !sunk(&g.state) {
        return Ok(false);
    }
    let (from, begun, kills) = (g.state.hero.at, g.state.hero.turn, g.state.kills.len());
    // Crawled out in its own body it stands among them all with the HP that it had before.
    let renews = g.state.alters() && g.state.chooses();
    let set = g.copies(LOOKS, "under water", |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            strike_up(c).await
        })
    });
    let mut over = 0;
    let best = set
        .best(|t: &Tried<()>| {
            over += usize::from(t.died() || !t.state.breathless());
            match &t.out {
                Ok(()) if !t.died() && (t.state.breathless() || !renews && !drowns(t.state.underfoot())) => {
                    let out = i64::from(!sunk(&t.state));
                    Verdict::Worth(50 * out + 10 * t.state.kills.len() as i64 + i64::from(t.state.hero.hp) / 10)
                }
                _ => Verdict::Never,
            }
        })
        .await;
    let mut renewed = false;
    if let Some(best) = best {
        g.replay(best.log).await?;
    } else {
        renewed = renews && over > 0 && shape::remake(g, Form::Lich).await?;
        if !renewed {
            strike_up(g).await?;
        }
    }
    // With the Amulet a xorn goes on from there, under water and through the rock, and the ring gives that body for nothing.
    if sunk(&g.state) && g.state.pack.relics().amulet && g.state.morphs() {
        renewed |= shape::turn(g, Form::Xorn).await?;
    }
    let turns = g.state.hero.turn - begun;
    let killed = g.state.kills.len() - kills;
    tracing::info!(?from, at = ?g.state.hero.at, turns, killed, over, renewed, out = !sunk(&g.state), said = ?g.state.view.messages, text = %g.state.progress().summary, "under water");
    Ok(turns > 0)
}

/// Strikes who stands on the shore beside it, for some turns, and climbs out once nobody does. What does not swim cannot reach it down there
/// (`mhitu.c` `mattacku`), and it can strike them (`hack.c` `domove_fight_empty`).
async fn strike_up(g: &mut Game) -> Result<(), Halt> {
    const TURNS: i64 = 40;
    let begun = g.state.hero.turn;
    while sunk(&g.state) && g.state.hero.turn < begun + TURNS {
        let (s, at, turn) = (&g.state, g.state.hero.at, g.state.hero.turn);
        let dry = |q: Square| {
            let ground = |l: &Level| matches!(l.terrain(q), Terrain::Floor | Terrain::Ice);
            s.level().is_some_and(ground)
        };
        let foe = |q: Square| s.monster_at(q).is_some_and(|m| !s.spare(m));
        // It sees who swims beside it, and nobody on the shore.
        let aims: Vec<(Dir, bool)> = at
            .around()
            .filter(|(_, q)| dry(*q) || foe(*q))
            .map(|(d, q)| (d, dry(q)))
            .collect();
        let swims = Way {
            wet: true,
            ..Way::default()
        };
        let mut shores: Vec<Square> = s.level().map_or(Vec::new(), |l| l.squares(Terrain::Floor).collect());
        shores.sort_by_key(|q| q.dist(at));
        // The nearest floor may lie behind the Castle's wall.
        let way = s
            .level()
            .and_then(|l| shores.iter().find_map(|q| route(l, at, *q, &swims)));
        let next = way.and_then(|w| w.first().map(|(d, _)| *d));
        let (mut held, mut free) = (0, None);
        for (dir, dry) in aims {
            match g.keys(format!("F{}", dir.key())).await {
                Err(Halt::Refused(_)) => continue,
                struck => struck?,
            }
            if !sunk(&g.state) {
                break;
            }
            let says = |what: &str| g.state.view.messages.iter().any(|m| m.contains(what));
            // One blow in three goes astray down there and tells nothing (`mkmaze.c` `water_friction`).
            if says("turbulence affects") {
                continue;
            }
            if !says("attack nothing") && !says("attack the water") {
                held += 1;
            } else if dry {
                free = free.or(Some(dir));
            }
        }
        // A silver dragon minds no cold touch, and stands there for good: with one beside it a hero that is whole climbs out.
        let climbs = held == 0 || held == 1 && free.is_some() && !g.state.hero.below(70);
        if !climbs || !sunk(&g.state) {
            continue;
        }
        let Some(dir) = free.or(next) else { break };
        // Whoever breathes down there by magic climbs out under a burden and no more (`hack.c` `water_turbulence`).
        while g.state.hero.load > Load::Burdened {
            let had = g.state.pack.weight();
            if had == 0 || !loot::slim(g, had - 1).await? && !loot::pare(g, had - 1, true).await? {
                break;
            }
            g.state.sheds_armor();
        }
        match g.keys(format!("m{}", dir.key())).await {
            Err(Halt::Refused(_)) => break,
            went => went?,
        }
        if g.state.hero.turn == turn {
            break;
        }
    }
    Ok(())
}

/// Digs down from Juiblex's level before it does anything else there: he comes beside whoever he has seen one turn in 20 or so, and what he has
/// swallowed is dead of it in thirty. Heroes dressed, wrote and fought what stood three squares off before they dug, and a Rogue died of it 24
/// times. One that is ill has a cure where it goes, which takes two charges, and to stay is to fall ill again: with none it stays. Says whether
/// it left.
pub async fn sink(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    /// The turns after which copies try again.
    const AGAIN: i64 = 5;
    const WELL: i64 = 1000;
    /// What each scroll and potion is worth that stays dry.
    const DRY: i64 = 40;
    let s = &g.state;
    let (place, turn) = (s.hero.place, s.hero.turn);
    let lately = s.found.mired.is_some_and(|t| t <= turn && turn < t + AGAIN);
    let bound = s.swamped() && !s.pack.relics().amulet && !s.hero.is(Conditions::SLIMED) && s.view.prompt.is_none();
    // A Monk after the thief of his Bell came up into the swamp and dug himself out of it 420 times.
    let bound = bound && !s.robbed_above();
    if g.copy || !bound || lately || !digs(s) {
        return Ok(false);
    }
    let cures = s.alters() || s.charges() || s.horn().is_some();
    let set = g.copies(COPIES, "a way out of the swamp", |i, c| {
        Box::pin(async move {
            c.copy = true;
            if i > 0 {
                dice::fidget(c, i).await?;
            }
            while c.state.view.engulfed {
                strike(c, Dir::ALL[i % Dir::ALL.len()], 2).await?;
            }
            let mut t = Trail::of(c, i);
            match leave(c, &mut t, Aim::Down).await {
                Err(Halt::Refused(Refusal::Fishes)) => Ok(c.brink.take()),
                went => went.map(|()| None),
            }
        })
    });
    let had = g.state.pack.sum(dry);
    let from = g.state.clone();
    let judge = |t: &Tried<Option<Step>>| {
        let ill = t.state.hero.is(Conditions::SICK);
        // His water runs into every other hole that is dug there, and blanks what whoever digs it carries, in a bag too: a hero with 58 potions of
        // gain level and 12 scrolls of charging came out with water and paper. Of 36 later ones five came out with three scrolls less, and counted
        // as dry.
        let washed = had
            .saturating_sub(USED + t.state.pack.sum(dry))
            .max(t.state.soaked(&from));
        match t.out {
            Ok(_) if !t.died() && (cures || !ill) => {
                Verdict::Worth(i64::from(t.state.hero.hp) + if ill { 0 } else { WELL } - DRY * i64::from(washed))
            }
            _ => Verdict::Never,
        }
    };
    let best = set.best(judge).await;
    let ill = best.as_ref().map(|t| t.state.hero.is(Conditions::SICK));
    tracing::info!(left = best.is_some(), ?ill, had, dry = best.as_ref().map(|t| t.state.pack.sum(dry)), was = g.state.hero.is(Conditions::SICK), text = %g.state.progress().summary, "a way out of the swamp");
    let Some(best) = best else {
        g.state.found.mired = Some(turn);
        return Ok(false);
    };
    let mut log = best.log;
    log.extend(best.out.ok().flatten());
    g.replay(log).await?;
    Ok(g.state.hero.place != place)
}

/// How many of those a copy reads and drinks on its way: where more are gone, they were washed.
pub const USED: u32 = 3;

/// Whether it is a scroll or a potion that water would spoil.
pub fn dry(i: &Item) -> bool {
    match i.kind.class() {
        Class::Scroll => i.kind != Kind::SCR_BLANK_PAPER,
        Class::Potion => i.kind != Kind::POT_WATER,
        _ => false,
    }
}

impl State {
    /// Whether nothing but walls of water shuts it off from a part of its level in Gehennom, which its body goes through, and it has not begun to.
    pub fn kept_dry(&self) -> bool {
        let Some(level) = self.level() else { return false };
        let place = self.hero.place;
        let may = self.ruleset.finds_gear && self.in_gehennom() && !self.pack.relics().amulet && self.breathless();
        let way = self.way(&[]);
        if !may || way.wet || self.found.awash == Some(place) || level.squares(Terrain::WaterWall).next().is_none() {
            return false;
        }
        let reached = |wet| {
            let reach = Reach::new(level, self.hero.at, &Way { wet, ..way });
            level
                .squares(Terrain::Floor)
                .filter(|q| reach.cost(*q).is_some())
                .count()
        };
        reached(true) > reached(false)
    }

    /// Whether it leaps to a level below that it goes to.
    fn leaps_on(&self, depth: i16) -> bool {
        // It needs another body where it lands.
        // With the Book a leap takes it past two floors that no pick opens and all the mazes below, which cost more bodies than one.
        let spare = self.pack.charges(Kind::WAN_POLYMORPH) > 1 || self.charges() || self.pack.relics().book;
        // Before that it keeps the last one: with one in hand heroes with the Book did the ritual in half a minute.
        spare && !self.keeps_leap() && self.pack.relics().candelabrum && self.leaps(depth)
    }

    /// Whether another body would give it back the hand that it digs with: one with no hands lets go of what sticks to it (`polyself.c`
    /// `drop_weapon`). It takes a charge, and one for the body after it.
    fn unclasps(&self) -> bool {
        let picks = self.pack.items.iter().any(|i| i.kind.digs() && !i.cursed());
        let floor = self.level().is_some_and(Level::digs_down);
        let spare = self.remakes() > 2 && self.chooses();
        self.clings() && picks && floor && spare && !self.pressed(2)
    }
}

/// Lays down what it digs with in a shop, whose keeper stands in the door before it. A Knight who fell into one stood there for good, and an
/// Archeologist who dug on fought the keeper and died by him. Says whether it did.
pub async fn lay_picks(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let pick = s.pack.find(|i| i.kind.digs()).filter(|_| s.in_shop() && !s.pressed(1));
    let Some(l) = pick.and_then(|i| i.letter) else {
        return Ok(false);
    };
    match g.keys(format!(r"d{l}\e")).await {
        Err(Halt::Refused(_)) => return Ok(false),
        laid => laid?,
    }
    Ok(g.state.pack.letter(l).is_none())
}

/// Goes round by the level below, or by the one above where the floor is too hard: a fall lands anywhere. A few times for each level: a
/// Monk who came up by the same stairs went round 60 times, two levels below Vlad's stairs. Says whether it left the level.
async fn round(g: &mut Game, aim: Aim) -> Result<bool, Halt> {
    const MOST: usize = 3;
    let place = g.state.hero.place;
    if g.state.found.rounds.iter().filter(|p| **p == place).count() >= MOST {
        return Ok(false);
    }
    let bores = digs(&g.state);
    let ups = g.state.level().map_or(Vec::new(), Level::ups);
    let up = ups
        .into_iter()
        .find(|q| aim != Aim::At(*q) && far(&g.state, *q) < UNSEEN);
    if !bores && (up.is_none() || aim == Aim::Up) {
        return Ok(false);
    }
    tracing::info!(bores, ?up, "round by another level");
    g.state.found.rounds.push(place);
    rest(g, true).await?;
    match up.filter(|_| !bores) {
        Some(up) => {
            Box::pin(cross(g, Aim::At(up), None)).await?;
            g.keys("<").await?;
        }
        // Lava beside every square bars a dig of its own, and no wing.
        None => match dig(g).await {
            Err(Halt::Stopped(Stop::NoWay(_))) => return sear(g).await,
            dug => dug?,
        },
    }
    Ok(g.state.hero.place != place)
}

/// Digs down with lava about it, as a copy did whose hole stayed open: with lava on `n` sides that is 1 in `n` + 1 (`dig.c` `fillholetyp`), and
/// the others burn. That way round was given up unasked. Says whether it left the level.
async fn sear(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 48;
    let place = g.state.hero.place;
    let set = g.copies(COPIES, "a hole among lava", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            dig(c).await
        })
    });
    let left = |t: &Tried<()>| match t.out {
        Ok(()) if !t.died() && t.state.hero.place != place => Verdict::Worth(i64::from(t.state.hero.hp)),
        _ => Verdict::Never,
    };
    let best = set.best(left).await;
    g.hear();
    tracing::info!(copy = ?best.as_ref().map(|t| t.index), at = ?g.state.hero.at, text = %g.state.progress().summary, "a hole among lava");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    Ok(g.state.hero.place != place)
}

/// Wrests the last hole from a wand of digging that is spent, one time in 121 (`zap.c` `zappable`), where nothing is near: a Valkyrie with
/// one and no pick stood for minutes in a maze that two boulders shut. The game itself zaps on for it. Says whether time went by.
async fn wrest(g: &mut Game) -> Result<bool, Halt> {
    const MOST: i64 = 600;
    let (place, begun) = (g.state.hero.place, g.state.hero.turn);
    let wand = |s: &State| {
        let calm = !s.pressed(3) && s.view.prompt.is_none() && !s.view.engulfed && s.hero.hunger < Hunger::Fainting;
        let fit = calm && s.hero.form.is_none_or(Form::hands) && s.level().is_some_and(Level::digs_down);
        let fit = fit && !s.dungeon.seems_tower(s.hero.place);
        s.pack
            .find(|i| i.kind == Kind::WAN_DIGGING)
            .filter(|_| fit && s.hero.place == place && s.hero.turn < begun + MOST)
            .and_then(|i| i.letter)
    };
    while let Some(l) = wand(&g.state) {
        g.keys(format!("z{l}>")).await?;
    }
    let turns = g.state.hero.turn - begun;
    if turns > 0 {
        tracing::info!(turns, went = g.state.hero.place != place, said = ?g.state.view.messages, "wrested the wand of digging");
    }
    Ok(turns > 5)
}

/// Teleports about a level whose way on nobody has seen: copies land here and there and look about, and the hero goes as the one that
/// saw the most. A Valkyrie with nothing to dig with stood for minutes in a maze that two boulders shut. Says whether it went.
async fn hop(g: &mut Game, aim: Aim) -> Result<bool, Halt> {
    const COPIES: usize = 48;
    /// Stretches that a copy walks from where it lands.
    const LOOKS: usize = 6;
    let s = &g.state;
    let hands = s.hero.form.is_none_or(Form::hands) && !s.hero.is(Conditions::ASTRAY);
    let wand = |i: &Item| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0;
    let scroll = |i: &Item| i.kind == Kind::SCR_TELEPORTATION && !i.cursed() && !s.saves_blink();
    let zap = || s.pack.find(wand).and_then(|i| i.letter).map(|l| format!("z{l}."));
    let read = || s.pack.find(scroll).and_then(|i| i.letter).map(|l| format!("r{l}"));
    let free = hands && !s.view.engulfed && s.view.prompt.is_none() && !s.barred.contains(&s.hero.place);
    let Some(keys) = zap().or_else(read).filter(|_| free) else {
        return Ok(false);
    };
    let scroll = keys.strip_prefix('r').and_then(|l| l.chars().next());
    let (from, place) = (s.hero.at, s.hero.place);
    // With teleport control it asks where to, and does not go without an answer. A wall takes nobody, and it comes down anywhere then
    // (`teleport.c` `scrolltele`), as the copies of others do.
    let wall = s.level().and_then(|l| l.squares(Terrain::Wall).next());
    let nowhere = wall.map_or(String::new(), |w| from.cursor_to(w));
    let set = g.copies(COPIES, "a hop", move |i, c| {
        let (keys, nowhere) = (keys.clone(), nowhere.clone());
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            match c.keys(keys).await {
                Err(Halt::Refused(Refusal::Fishes)) => return Ok(true),
                hopped => hopped?,
            }
            c.answer(jump::WHERE, format!("@{nowhere}.")).await?;
            if c.state.hero.place != place {
                return Ok(true);
            }
            if c.state.hero.at.dist(from) < 2 {
                return Err(Stop::Stuck("a hop".to_owned()).into());
            }
            for _ in 0..LOOKS {
                if !ways(&c.state, aim).is_empty() || c.state.pressed(2) {
                    break;
                }
                c.play(Request::Explore {
                    count: 30,
                    near: Some(1),
                })
                .await?;
            }
            Ok(false)
        })
    });
    // Off the level takes a scroll that is cursed: a Knight in the Valley read hers, and was thrown out of Gehennom 109 times.
    let mut leaves = false;
    let judge = |t: &Tried<bool>| {
        let seen = t.state.level().map_or(0, |l| l.known().count()) as i64;
        let found = ways(&t.state, aim)
            .first()
            .map_or(0, |w| 2000 - i64::from(far(&t.state, *w)));
        let hp = 10 * i64::from(t.state.hero.hp) / i64::from(t.state.hero.hp_max.max(1));
        match t.out {
            Ok(false) if !t.died() => Verdict::Worth(seen + found + 20 * hp),
            Ok(true) => {
                leaves = true;
                Verdict::Never
            }
            _ => Verdict::Never,
        }
    };
    let best = set.best(judge).await;
    g.hear();
    if leaves && let Some(l) = scroll {
        tracing::info!(scroll = %l, "a scroll that leaves the level is cursed");
        g.state.pack.learn(|i| {
            if i.letter == Some(l) {
                i.bless = Bless::Cursed;
            }
        });
        return Ok(true);
    }
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    tracing::info!(copy = best.index, at = ?g.state.hero.at, way = ?ways(&g.state, aim).first(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a hop");
    Ok(true)
}

/// Whether lava or water parts it from a square, so that no dig leads there, and wings and a dig do.
pub fn parted(s: &State, to: Square) -> bool {
    let leads = |floats| {
        let way = Way { floats, ..bored(s) };
        s.level().is_some_and(|l| Reach::of(l, s.hero.at, to, &way).is_some())
    };
    !s.hero.floats() && !s.burrows() && !leads(false) && leads(true)
}

/// Takes wings where nothing else leads to the square that it wants: lakes of lava lie in the mazes about the Wizard's Tower, and no hole in a wall leads
/// over them. Says whether it did.
async fn soar(g: &mut Game, aim: Aim) -> Result<bool, Halt> {
    let due = matches!(aim, Aim::At(to) if !g.copy && parted(&g.state, to));
    Ok(due && shape::turn(g, Form::Vampire).await?)
}

/// Breaks out of a part of the level that nothing leads out of: a Monk with 133 HP stood before a boulder above the Wizard's Tower, that a
/// monster held from behind, till the end of the game. Copies dig toward the way on where they know it, and else for one part of the level
/// each, half of them past such a boulder first, and the hero goes a stretch as the one that came the nearest. One that knows no way to what it is
/// after digs for no part twice while it stays, and comes out by what is new to it or by what lies nearer to that: any seven steps toward any part were
/// good enough once, and an Archeologist went from one end of a level to the other for 342 s, in 208 such sets. Says whether it did.
async fn bore(g: &mut Game, aim: Aim) -> Result<bool, Halt> {
    const COPIES: usize = 48;
    const TURNS: i64 = 120;
    const STEPS: u16 = 60;
    /// The squares it must see to have come out, or the steps that it must come nearer: a wall is some seven of them.
    const NEW: i64 = 12;
    const NEARER: i64 = 7;
    /// The share of its HP it has to come out with, unless it had less.
    const LEAST: i64 = 60;
    /// Stretches that a copy looks about from where it comes out: it sees next to nothing on its way through the rock.
    const LOOKS: usize = 4;
    /// How many parts of a level it digs for, and how far from one of them another begins.
    const PARTS: usize = 6;
    const PART: u8 = 12;
    // A cursed pick-axe sticks to the hand, and that is better than to stay: a Monk pushed at a boulder for a quarter of an hour with one in
    // her pack.
    let s = &g.state;
    let hands = s.hero.form.is_none_or(Form::hands) && !s.hero.is(Conditions::ASTRAY) && !s.burrows();
    if hands && !g.copy && !s.clings() && s.pick().is_none() && s.in_gehennom() {
        g.state.found.grips |= s.pack.items.iter().any(|i| i.kind.picks());
    }
    let s = &g.state;
    if g.copy || !hands || s.pick().is_none() && shut(s).is_none() || s.view.engulfed || s.view.prompt.is_some() {
        return Ok(false);
    }
    let (place, turn, had) = (s.hero.place, s.hero.turn, s.mapped());
    // What came to nothing a moment ago does again: a Monk asked 1,308 times on the same two squares, a third of his game.
    const AGAIN: i64 = 20;
    let vain = |(p, at, t, _): (Place, Square, i64, u8)| p == place && at == s.hero.at && turn < t + AGAIN;
    if s.found.bored.is_some_and(vain) {
        return Ok(false);
    }
    let open = move |s: &State| ways(s, aim).iter().any(|w| near(s, *w));
    let (mut goals, led) = parts(s, aim);
    let tried: Vec<Square> = match &s.found.stale.dug {
        Some((on, all)) if *on == place => all.clone(),
        _ => Vec::new(),
    };
    if !led {
        // Then it goes round by another level.
        if tried.len() >= PARTS {
            return Ok(false);
        }
        goals.retain(|(q, _)| tried.iter().all(|t| t.dist(*q) > PART));
        if goals.is_empty() && shut(s).is_none() {
            return Ok(false);
        }
    }
    let aims = goals.clone();
    // As the crow flies.
    let off = move |s: &State| ways(s, aim).iter().map(|w| i64::from(w.dist(s.hero.at))).min();
    let far_off = off(s);
    let whole = 100 * i64::from(s.hero.hp) / i64::from(s.hero.hp_max.max(1)) - 10;
    let set = g.copies(COPIES, "a way dug", move |i, c| {
        let to = goals.get(i * 31 % COPIES * goals.len() / COPIES).copied();
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let mut idle = 0;
            for _ in 0..STEPS {
                let s = &c.state;
                let done = to.is_none_or(|(to, _)| s.hero.at == to) && (i % 2 > 0 || shut(s).is_none());
                if s.hero.place != place
                    || open(s)
                    || done
                    || s.hero.turn > turn + TURNS
                    || idle > 4
                    || s.hero.below(40)
                {
                    break;
                }
                let (at, now) = (s.hero.at, s.hero.turn);
                let went = if let Some(dir) = beside(s).filter(|d| !s.gazes(*d)) {
                    strike(c, dir, 3).await
                } else if i % 2 == 0 && shut(s).is_some() || to.is_none() {
                    split(c).await
                } else {
                    let way = bored(s);
                    advance(c, to.map_or(at, |(to, _)| to), way, idle + 2).await
                };
                match went {
                    Err(Halt::Stopped(_) | Halt::Refused(_)) => break,
                    went => went?,
                }
                idle = if (at, now) == (c.state.hero.at, c.state.hero.turn) {
                    idle + 1
                } else {
                    0
                };
            }
            for _ in 0..LOOKS {
                let s = &c.state;
                if s.hero.place != place || open(s) || s.pressed(2) || to.is_none_or(|(to, _)| s.hero.at != to) {
                    break;
                }
                c.play(Request::Explore {
                    count: 30,
                    near: Some(1),
                })
                .await?;
            }
            // How much nearer it came to what it dug for, or to what it is after where no dig leads there.
            Ok(match to {
                Some((to, left)) if led => i64::from(left) - i64::from(dug(&c.state, to).unwrap_or(left)),
                _ => far_off.zip(off(&c.state)).map_or(0, |(was, is)| was - is),
            })
        })
    });
    let judge = |t: &Tried<i64>| {
        // One that came out half dead among a crowd is worth no more than one that stayed: a Monk dug her way to an ogre queen 21 times.
        let hp = 100 * i64::from(t.state.hero.hp) / i64::from(t.state.hero.hp_max.max(1));
        let near = 15 * t.state.foes_in(3).count() as i64;
        let seen = t.state.mapped() - had;
        let hale = hp >= LEAST.min(whole);
        match t.out {
            Ok(_) if !t.died() && t.state.hero.place != place => Verdict::Worth(1000 + hp),
            Ok(nearer) if !t.died() && hale && (open(&t.state) || seen > NEW || nearer >= NEARER) => {
                Verdict::Worth(seen.min(40) + nearer.min(40) + 2 * hp - near + 100 * i64::from(open(&t.state)))
            }
            _ => Verdict::Never,
        }
    };
    let best = set.best(judge).await;
    g.hear();
    let nearer = best.as_ref().and_then(|t| t.out.as_ref().ok().copied());
    if !led && let Some(best) = &best {
        let to = aims
            .get(best.index * 31 % COPIES * aims.len() / COPIES)
            .map(|(q, _)| *q);
        let all = tried.into_iter().chain(to).collect();
        g.state.found.stale.dug = Some((place, all));
    }
    tracing::info!(led, dug = ?g.state.found.stale.dug, copy = ?best.as_ref().map(|t| t.index), ?nearer, at = ?g.state.hero.at, text = %g.state.progress().summary, "a way dug");
    let Some(best) = best else {
        let before = g
            .state
            .found
            .bored
            .filter(|(p, _, t, _)| *p == place && turn < t + 10 * AGAIN);
        let n = before.map_or(0, |(_, _, _, n)| n) + 1;
        g.state.found.bored = Some((place, g.state.hero.at, turn, n));
        return Ok(false);
    };
    g.state.found.bored = None;
    g.replay(best.log).await?;
    Ok(g.state.hero.turn > turn)
}

/// Its way through whatever it can dig.
fn bored(s: &State) -> Way<'static> {
    Way {
        digs: s.pick().is_some(),
        secrets: true,
        ..s.way(&[])
    }
}

/// The steps to a square by what it can dig.
fn dug(s: &State, to: Square) -> Option<u32> {
    Reach::new(s.level()?, s.hero.at, &bored(s)).cost(to)
}

/// What it digs for, the steps there, and whether that is the way on: that where it can dig to one, or else the parts of the level that nobody comes to
/// on foot. Copies that dug for what is inside of the Wizard's Tower gave up at once.
fn parts(s: &State, aim: Aim) -> (Vec<(Square, u32)>, bool) {
    /// The least and the most that one is off.
    const OFF: std::ops::Range<u32> = 10..90;
    let Some(level) = s.level() else {
        return (Vec::new(), false);
    };
    let by = Reach::new(level, s.hero.at, &bored(s));
    let near = ways(s, aim).into_iter().filter_map(|w| Some((by.cost(w)?, w))).min();
    if let Some((cost, way)) = near {
        return (vec![(way, cost)], true);
    }
    let foot = Reach::new(level, s.hero.at, &afoot(s, &[]));
    let all = (0..CELLS).map(Square::of_cell).filter(|q| foot.cost(*q).is_none());
    let all = all.filter_map(|q| Some((q, by.cost(q).filter(|n| OFF.contains(n))?)));
    (all.collect(), false)
}

/// Whether it would come further with a pack light enough to squeeze between two corners of rock.
fn pinched(s: &State) -> bool {
    let Some(level) = s.level() else { return false };
    let way = Way {
        secrets: true,
        ..s.way(&[])
    };
    let reached = |slim| {
        let reach = Reach::new(level, s.hero.at, &Way { slim, ..way });
        level.known().filter(|q| reach.cost(*q).is_some()).count()
    };
    !way.slim && reached(true) > reached(false)
}

impl State {
    /// Whether nothing is near a hero that is hale enough to go on alone, or it wears a body that little hurts. Copies cost many times what they save it there.
    fn calm(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let bold = self.hero.form.is_some() && !self.hero.below(60);
        shown
            && (bold || !self.hero.below(70) && !self.pressed(2))
            && !self.hero.is(Conditions::ASTRAY)
            && !self.in_lava()
            && !self.weary()
    }
}

/// Goes on by itself for as long as it is calm. Says whether it got anywhere.
async fn stroll(g: &mut Game, place: Place, aim: Aim) -> Result<bool, Halt> {
    let (at, turn) = (g.state.hero.at, g.state.hero.turn);
    let mut idle = 0;
    while g.state.calm() && idle < 2 && !there(&g.state, place, aim) {
        let (here, now) = (g.state.hero.at, g.state.hero.turn);
        let bores = aim == Aim::Down && digs(&g.state);
        let went = match ways(&g.state, aim).first().copied() {
            Some(way) if way == here => step_off(g, aim).await,
            _ if bores => dig(g).await,
            Some(way) => {
                let eyes = g.state.gazers();
                let on_foot = Way {
                    secrets: true,
                    ..g.state.way(&eyes)
                };
                match advance(g, way, on_foot, idle).await {
                    Err(Halt::Stopped(Stop::NoWay(_))) if clear(g).await? => Ok(()),
                    // Known, with no way to it known yet.
                    Err(Halt::Stopped(Stop::NoWay(_))) => {
                        let goes = move |s: &State| far(s, way) < UNSEEN;
                        explore(g, goes).await.map(|_| ())
                    }
                    went => went,
                }
            }
            None => {
                explore(g, |s| !ways(s, aim).is_empty()).await?;
                Ok(())
            }
        };
        match went {
            Err(halt @ Halt::Stopped(Stop::Alone)) => return Err(halt),
            Err(Halt::Stopped(_) | Halt::Refused(_)) => break,
            went => went?,
        }
        idle = if (here, now) == (g.state.hero.at, g.state.hero.turn) {
            idle + 1
        } else {
            0
        };
    }
    Ok(there(&g.state, place, aim)
        || (at, turn) != (g.state.hero.at, g.state.hero.turn) && g.state.hero.turn > turn + 5)
}

/// Looks the level over alone till something is `found`. What comes beside it is fought in copies. Says whether it was found.
pub async fn explore(g: &mut Game, found: impl Fn(&State) -> bool) -> Result<bool, Halt> {
    const ROUNDS: usize = 60;
    const LONG: Duration = Duration::from_secs(10);
    let (place, began) = (g.state.hero.place, g.clock.now());
    let mut dry = 0;
    for _ in 0..ROUNDS {
        if g.past(began, LONG) {
            return Err(Stop::Alone.into());
        }
        let s = &g.state;
        let shown = s.view.prompt.is_none() && s.view.status.is_some();
        // What kills in a few turns is for copies to meet first.
        if s.foes_in(4).any(|m| m.is(&[Species::MINOTAUR])) {
            break;
        }
        if found(s) || !shown || s.hero.place != place || dry > 1 || s.hero.below(50) || s.hero.is(Conditions::ASTRAY) {
            break;
        }
        // In a body with HP to spare it goes on whatever comes along: no blow hurts a shade, and a Samurai fought one for 90 s.
        let beside = s.foes_in(1).filter(|m| !s.spare(m)).count();
        let goes = s.presses_on() && beside < 3;
        if s.view.engulfed || beside > 0 && !goes {
            match brawl::out(g).await {
                Err(Halt::Stopped(_)) => break,
                fought => fought?,
            }
            continue;
        }
        let (at, turn) = (s.hero.at, s.hero.turn);
        let (count, near) = match (beside, s.hero.form) {
            (0, Some(_)) => (30, Some(1)),
            (0, None) => (30, Some(3)),
            _ => (6, None),
        };
        g.play(Request::Explore { count, near }).await?;
        dry = if (at, turn) == (g.state.hero.at, g.state.hero.turn) {
            dry + 1
        } else {
            0
        };
    }
    closes(g).await?;
    Ok(found(&g.state))
}

/// Declines the question that a step on its way ended at, as before a trap that it knows ("Really step onto that dart trap?"). Copies decline it
/// for themselves, and nobody did for the hero: with the question open it took no other body and read nothing, and a Caveman with the ring of
/// polymorph on, whole and alone, stood beside a trap for 41 crossings.
pub async fn closes(g: &mut Game) -> Result<(), Halt> {
    if g.state.view.prompt.is_none() && !g.state.browses() || stock::asked(&g.state) {
        return Ok(());
    }
    // What a ring on its hand asks is answered before any key ([`State::becomes`]).
    if g.state.becomes().is_none() && shape::asked(g).await? {
        return Ok(());
    }
    g.keys(r"\e").await
}

/// The nearest boulder that shuts the way: the steps to where it is pushed from, that square and the direction. One with walls behind it
/// does not roll, and one with a way around it shuts nothing.
fn shut(s: &State) -> Option<(u32, Square, Dir)> {
    let (level, at, all) = (s.level()?, s.hero.at, s.boulders());
    let reach = Reach::new(level, at, &afoot(s, &all));
    let sides = all.iter().flat_map(|b| b.around().map(move |(_, q)| (*b, q)));
    let near = sides.filter_map(|(b, q)| {
        let dir = q.toward(b)?;
        let past = b.step(dir, 1)?;
        let shuts = level.terrain(past) != Terrain::Wall && reach.cost(past).is_none();
        let steps = if q == at { Some(0) } else { reach.cost(q) };
        Some((steps.filter(|_| shuts)?, q, dir))
    });
    near.min_by_key(|(steps, q, _)| (*steps, q.cell()))
}

/// Its way on foot and by hidden doors, not past these.
fn afoot<'a>(s: &State, held: &'a [Square]) -> Way<'a> {
    Way {
        secrets: true,
        ..s.way(held)
    }
}

/// Pushes the boulder that shuts the way, or breaks one that does not roll.
async fn split(g: &mut Game) -> Result<(), Halt> {
    let Some((_, stand, dir)) = shut(&g.state) else {
        return Ok(());
    };
    let at = g.state.hero.at;
    if stand != at {
        let all = g.state.boulders();
        let way = afoot(&g.state, &all);
        return advance(g, stand, way, 0).await;
    }
    g.keys(dir.key()).await?;
    if g.state.hero.at != at {
        return Ok(());
    }
    // The force of a wand opens the hidden doors of the Sanctum, and goes last.
    let force = |i: &Item| i.kind == Kind::WAN_STRIKING && i.spe != 0;
    if let Some(l) = g.state.bolt() {
        shots::cast(g, l, dir.key()).await.map(|_| ())
    } else if let Some(l) = g.state.pick() {
        g.keys(format!(r"a{l}{}\e", dir.key())).await
    } else if let Some(l) = g.state.pack.find(force).and_then(|i| i.letter) {
        g.keys(format!("z{l}{}", dir.key())).await
    } else {
        Ok(())
    }
}

/// Goes to fight one that stands where nobody has seen the floor: such a square counts for rock, and a ghost shut the only way through the
/// Valley with it. Says whether it did.
async fn clear(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let Some(level) = s.level() else { return Ok(false) };
    let at = s.hero.at;
    let way = Way {
        secrets: true,
        ..s.way(&[])
    };
    let reach = Reach::new(level, at, &way);
    let hides = |q: Square| matches!(level.terrain(q), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
    let foes = s.view.monsters.iter().filter(|m| m.hostile() && hides(m.at));
    let beside = foes.flat_map(|m| m.at.around().map(move |(_, q)| (q, m.at)));
    let near = beside.filter_map(|(q, foe)| Some((if q == at { 0 } else { reach.cost(q)? }, q, foe)));
    let Some((_, stand, foe)) = near.min_by_key(|(cost, q, _)| (*cost, q.cell())) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    if stand != at {
        advance(g, stand, way, 0).await?;
    } else if let Some(dir) = at.toward(foe) {
        strike(g, dir, 4).await?;
    }
    Ok(g.state.hero.turn > turn)
}

/// Takes the way on that it stands on.
async fn step_off(g: &mut Game, aim: Aim) -> Result<(), Halt> {
    let here = (g.state.hero.place, g.state.hero.at);
    g.keys(if aim == Aim::Up { "<" } else { ">" }).await?;
    if g.state.finds_none(here) {
        return Ok(());
    }
    // The gate out of the Valley asks.
    g.answer("sure you want to enter", "y").await.map(|_| ())
}

/// Whether the hero is where it went from `place` for.
fn there(s: &State, place: Place, aim: Aim) -> bool {
    s.hero.place != place || matches!(aim, Aim::At(at) | Aim::Door(at) if at == s.hero.at)
}

/// Sees to the hero before it goes on: beats what has it cornered, and rests where nothing comes.
async fn rest(g: &mut Game, barred: bool) -> Result<(), Halt> {
    if !g.state.view.menu().is_empty() {
        g.keys(r"\e").await?;
    }
    if climb(g).await? || shape::shift(g).await? || g.state.hero.hunger >= Hunger::Weak && loot::feed(g).await? {
        return Ok(());
    }
    if g.state.in_gehennom() && !g.state.pressed(2) && !g.state.may_be_swamp() && g.state.spares_ink() {
        ink::purge(g).await?;
    }
    // What a xorn's body had no room for goes on again.
    while !g.state.met(2) && loot::dress(g).await? {}
    // Stressed, it climbs no stairs, and a lich is not strong.
    while g.state.hero.load > Load::Free && loot::shed(g).await? {}
    // A lich's HP come back one a turn.
    let quick = g.state.hero.form == Some(Form::Lich);
    let (low, whole) = if quick { (85, 95) } else { (60, 85) };
    // Whoever rests on Juiblex's level wakes in him: a Samurai did so nine times.
    let flees = g.state.may_be_swamp() && digs(&g.state);
    if g.state.hero.below(low) && !g.state.pressed(3) && !flees {
        match mend(g, whole).await {
            Err(Halt::Stopped(_)) => {}
            done => done?,
        }
    }
    let beside = g.state.foes_in(1).filter(|m| !g.state.spare(m)).count();
    if !g.state.burrows() && beside > 0 && (barred || beside > 2 && !g.state.presses_on() || g.state.hero.below(40)) {
        match brawl::out(g).await {
            Err(Halt::Stopped(_)) => {}
            done => done?,
        }
    }
    Ok(())
}

fn digs(s: &State) -> bool {
    let tool = s
        .pack
        .all()
        .any(|i| s.digs_with(i) || i.kind == Kind::WAN_DIGGING && i.spe > 0);
    let hands = s.hero.form.is_none_or(Form::hands);
    // A hole that is there already wants no tool: a Knight with none stood 80 s in Baalzebub's lair, a trap door 7 squares off.
    let hole = |t: &Trap| {
        matches!(t.kind, TrapKind::Hole | TrapKind::TrapDoor) && t.at.around().any(|(_, q)| far(s, q) < UNSEEN)
    };
    hands && (tool && s.level().is_some_and(Level::digs_down) || s.level().is_some_and(|l| l.traps.iter().any(hole)))
}

/// The squares that lead on, by what was seen or by the maps of the levels that always look alike.
fn ways(s: &State, aim: Aim) -> Vec<Square> {
    let Some(level) = s.level() else { return Vec::new() };
    match aim {
        Aim::At(at) | Aim::Door(at) => vec![at],
        Aim::Up => level.ups(),
        Aim::Down => {
            let stairs = level.way(false).map(|w| w.at);
            // It has been down here before, and the holes it dug then are still open.
            let falls = |t: &&Trap| matches!(t.kind, TrapKind::Hole | TrapKind::TrapDoor);
            let holes = level.traps.iter().filter(falls).map(|t| t.at);
            let mut all: Vec<Square> = stairs.into_iter().chain(holes).collect();
            all.sort_by_key(|q| (far(s, *q), q.cell()));
            if all.is_empty() {
                // The ladders inside the Wizard's Tower lead nowhere else.
                all = level.places("down");
                all.retain(|q| !level.firm(*q));
            }
            all
        }
    }
}

/// Drinks a potion it does not know, the `nth` of them: one in seven heals. A copy that fares ill by it is not played.
async fn quaff(g: &mut Game, nth: usize) -> Result<bool, Halt> {
    let new = |i: &&Item| i.kind.class() == Class::Potion && i.kind.is_unknown();
    let all: Vec<char> = g.state.pack.items.iter().filter(new).filter_map(|i| i.letter).collect();
    let Some(l) = all.get(nth % all.len().max(1)).filter(|_| !g.state.view.engulfed) else {
        return Ok(false);
    };
    g.keys(format!(r"q{l}\e")).await.map(|()| true)
}

/// What a thing it never tried does: one that takes the hero off the level is no way on, for it may lead anywhere.
fn stays(tried: Result<bool, Halt>) -> Result<bool, Halt> {
    match tried {
        Err(Halt::Refused(Refusal::Fishes)) => Err(Stop::Stuck("a thing it never tried".to_owned()).into()),
        tried => tried,
    }
}

/// Whether a way there is known.
pub fn near(s: &State, to: Square) -> bool {
    far(s, to) < UNSEEN
}

/// The steps to a square by the way there is.
fn far(s: &State, to: Square) -> u32 {
    let eyes = s.gazers();
    let way = Way {
        secrets: true,
        ..s.way(&eyes)
    };
    let cost = |way: &Way| s.level().and_then(|l| Reach::of(l, s.hero.at, to, way));
    cost(&way).unwrap_or(UNSEEN)
}

/// How far a copy still has to a square. Where no open way is known it is by the walls it digs through, or else as the crow flies: all
/// that dug on toward the Wizard's Tower counted the same as those that stood still, and heroes stood there for minutes.
fn left_to(s: &State, to: Square) -> u32 {
    let open = far(s, to);
    if open < UNSEEN {
        return open;
    }
    let way = Way {
        secrets: true,
        digs: s.pack.all().any(|i| s.digs_with(i)),
        ..s.way(&[])
    };
    let dug = s.level().and_then(|l| Reach::of(l, s.hero.at, to, &way));
    dug.unwrap_or(UNSEEN + 2 * u32::from(s.hero.at.dist(to)))
}

/// A copy's whole way. One that comes to a level nobody has seen ends there as if it had come through. To a square of its own level that
/// is no way: heroes were played who had drunk a potion they did not know, and rose through the ceiling.
async fn go(g: &mut Game, t: &mut Trail, aim: Aim) -> Result<(), Halt> {
    match leave(g, t, aim).await {
        Err(Halt::Refused(Refusal::Fishes)) if matches!(aim, Aim::At(_)) => {
            Err(Stop::Stuck("the way to a square".to_owned()).into())
        }
        went => went,
    }
}

async fn leave(g: &mut Game, t: &mut Trail, aim: Aim) -> Result<(), Halt> {
    let from = g.state.hero.place;
    /// The moves that may pass no turn, one after the other.
    const STILL: usize = 6;
    let (mut zaps, mut moves) = (0, 0);
    let (mut turn, mut still, mut barren) = (g.state.hero.turn, 0, false);
    while !there(&g.state, from, aim) {
        // Among Juiblex's waters copies made 200 requests each that the game refused, and a set of them took 25 s for two turns.
        still = if g.state.hero.turn == turn { still + 1 } else { 0 };
        turn = g.state.hero.turn;
        if still > STILL && g.copy {
            return Err(Stop::Stuck("the whole way".to_owned()).into());
        }
        // The sooner the hero chooses again, the more often the dice are with it.
        moves += 1;
        if moves > MOVES && g.copy {
            return Err(Stop::Stuck("the whole way".to_owned()).into());
        }
        let all = ways(&g.state, aim);
        let way = all.get(t.index % all.len().max(1)).copied();
        let bores = aim == Aim::Down && digs(&g.state) && t.idle < 4 && !barren;
        let at = g.state.hero.at;
        let steps = |to: Square| u32::from(at.dist(to));
        let left = if bores {
            DIG
        } else {
            way.map_or(UNSEEN, |to| left_to(&g.state, to))
        };
        // Its lost HP in hundredths: a step is worth one of them.
        let gone = (100 - 100 * g.state.hero.hp / g.state.hero.hp_max.max(1)).max(0) as u32;
        let crowd = g.state.foes_in(3).count() as u32;
        // A xorn has few to lose, and its own come back whole after them. One stood in the rock 15 squares from the stairs of the Valley for
        // minutes, because every copy that ran for it past a crowd was worse off than one that stayed.
        let (gone, crowd) = if g.state.burrows() {
            (gone / 4, 0)
        } else {
            (gone, crowd)
        };
        // The more of the level a copy has seen, the nearer it is to a way on.
        let seen = g.state.level().map_or(0, |l| l.known().count()) as u32;
        let left = if way.is_none() && !bores {
            (UNSEEN + 100).saturating_sub(seen / 10)
        } else {
            left
        };
        // Who drank to float in the air stands over the stairs till that ends.
        let adrift =
            aim == Aim::Down && g.state.hero.is(Conditions::LEVITATING) && !t.before.hero.is(Conditions::LEVITATING);
        let left = if adrift { left + UNSEEN } else { left };
        // Water blanks its scrolls, those of charging too, a shock may burst the wand that gives it its bodies, and thieves are about.
        let washed = g.state.blanks().saturating_sub(t.before.blanks()).min(20);
        // With the Amulet the rings count in what the way has cost it (`scout.rs`).
        let robbed = match t.before.pack.relics().amulet {
            true => 100 * u32::from(g.state.burst(&t.before)),
            false => (g.state.robbed_of(&t.before) / 20) as u32,
        };
        // A scroll that takes it above the Castle ends the line as a death does.
        let thrown = t.before.in_gehennom() && !g.state.in_gehennom();
        let lost = 3 * washed + robbed + if thrown { 400 } else { 0 };
        t.mark(g, 2 * left + CROWD * crowd + gone + lost).await?;
        // A flame lights the candles of the ritual on the way, and they burned out in one crossing.
        if climb(g).await?
            || g.state.hero.below(50) && shape::shift(g).await?
            || care(g, LOW).await?
            || tower::snuff(g).await?
        {
            continue;
        }
        if t.index % 4 == 2 && g.state.hero.below(30) && stays(quaff(g, t.index / 4 + moves).await)? {
            continue;
        }
        // One in four beats what stands beside it while it is hale, and another zaps what it knows not at a crowd.
        if t.index % 4 == 1
            && !g.state.hero.below(50)
            && let Some(dir) = beside(&g.state).filter(|d| !g.state.gazes(*d))
        {
            strike(g, dir, 2).await?;
            continue;
        }
        if t.index % 4 == 3 && zaps < 4 && g.state.pressed(2) {
            zaps += 1;
            if stays(flee::zap(g, t.index / 4 + zaps).await)? {
                continue;
            }
        }
        // What waits at the foot of the stairs does not wait under a hole.
        let hole = t.index % 4 == 2;
        if bores && (hole || way.is_none_or(|w| steps(w) > DIG) || g.state.underfoot() != Terrain::Stairs) {
            match dig(g).await {
                Err(Halt::Stopped(_)) => {}
                dug => dug?,
            }
            // A dragon zaps nothing, and a cursed axe keeps the pick-axe out of its hand: copies asked for it at each step they took.
            barren = g.state.hero.turn == turn;
            continue;
        }
        if way == Some(at) {
            step_off(g, aim).await?;
            continue;
        }
        let side = Square::new(if t.index.is_multiple_of(2) { 8 } else { 72 }, 10);
        let Some(to) = way.or_else(|| g.state.brink(side, 1)) else {
            return Err(Stop::NoWay("a way on".to_owned()).into());
        };
        let eyes = g.state.gazers();
        let on_foot = Way {
            secrets: true,
            ..g.state.way(&eyes)
        };
        match advance(g, to, on_foot, t.idle).await {
            Err(Halt::Stopped(Stop::NoWay(_))) if clear(g).await? => {}
            Err(Halt::Stopped(Stop::NoWay(_))) if way.is_some() => {
                let Some(next) = g.state.brink(to, 1).filter(|q| *q != at) else {
                    return Err(Stop::NoWay("a way on".to_owned()).into());
                };
                let eyes = g.state.gazers();
                let on_foot = Way {
                    secrets: true,
                    ..g.state.way(&eyes)
                };
                advance(g, next, on_foot, t.idle).await?;
            }
            went => went?,
        }
    }
    // A trap may have sent it anywhere.
    let depth = g.state.depth();
    let came = match aim {
        Aim::Down => depth > t.before.depth(),
        Aim::Up => depth < t.before.depth() && depth + 2 > t.before.depth(),
        Aim::Door(_) if depth > t.before.depth() => true,
        Aim::At(at) | Aim::Door(at) => g.state.hero.at == at && g.state.hero.place == from,
    };
    if came {
        Ok(())
    } else {
        Err(Stop::Stuck("the way on".to_owned()).into())
    }
}
