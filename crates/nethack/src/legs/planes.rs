//! The Planes: up from Dlvl 1, through Earth, Air, Fire and Water by each one's portal, and over the
//! Astral one to the hero's own altar. Each is crossed whole in copies, and the game plays the one that came out best.
//!
//! What cannot see the hero walks at random and what stands by it in conflict fights the rest, so the first four are
//! walked unseen with the ring of conflict on. The last is not begun with it: the guardian Angel would turn on the hero.

use std::cmp::{Ordering, Reverse};
use std::collections::{BTreeSet, BinaryHeap};
use std::sync::{Arc, PoisonError};

use crate::conduct::Conduct;
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, CELLS, Dir, Square};
use crate::guard::prayer_heard;
use crate::legs::climb::{self, by_stairs, drink_one, to_top};
use crate::look::{self, find_traps};
use crate::machine::Step;
use crate::map::route::{Reach, Way, route};
use crate::map::{Level, Terrain, TrapKind};
use crate::moves::{land, pick_up, take_out};
use crate::no_wishscum::{jump, shape};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{
    advance, after, at_thief, bide, care, dulled, letter, lift_curses, lifts, lunge, regain, rings, sharpen, step,
    strike, swim, uncurse, vanish, ward,
};
use crate::race::watch::Bare;
use crate::scout::{TRIES, Trail, scout};
use crate::state::foes::RAY;
use crate::state::{Alignment, Artifact, Bless, Form, Item, State};
use crate::text::{Conditions, Load};

const COPIES: usize = 32;
/// On the Astral Plane, where a third of them goes to each altar: 64 there took 0.3 ± 0.1 s off 59 pairs of plays from the Amulet.
const ALTARS: usize = 64;
/// The share of HP a copy drinks under.
const LOW: i32 = 40;
/// Squares kept between the hero and a Rider, who moves as fast as most and strikes twice a turn.
const RING: u8 = 2;

/// How often a copy teleports on the Astral Plane, and how near an altar it goes on by foot.
const BLINKS: u8 = 4;
const CLOSE: u8 = 3;

/// How often it zaps an empty wand for that.
const WRINGS: u8 = 16;

/// How far from Water's portal the ring of conflict comes off.
const NEAR: u8 = 4;

/// The planes that are left by a portal.
pub const PLANES: u32 = 4;

pub const EARTH: i16 = -1;
pub const AIR: i16 = -2;
pub const FIRE: i16 = -3;
pub const WATER: i16 = -4;

/// From Dlvl 1 or a plane to the Astral Plane, or over that to the offering.
pub async fn cross(g: &mut Game) -> Result<(), Halt> {
    let done = if g.state.at_special("astral") {
        let came = scout(g, ALTARS, "astral", |g, t| Box::pin(astral(g, t))).await;
        // A win ends the game: whoever is still here has found no way over.
        let course = &mut g.state.course;
        course.failed = course.failed.saturating_add(course.short.into());
        course.tried = course.tried.saturating_add(1);
        came
    } else if blank(&g.state) && !doubted(g).await || !told(g).await? {
        // Open ground alone holds a portal (`mkmaze.c` `bad_location`), and a map shows most of what is open in Earth's rock. Once the Amulet was
        // warm that tells more.
        let (place, bare) = (g.state.hero.place, &g.state.course.bare);
        let told = g.state.found.mapped.contains(&place) || bare.here(&g.state) && bare.warm();
        if g.state.depth() == EARTH && !told {
            look::map_told(g).await;
        }
        let went = scout(g, TRIES, "a look for the portal", |g, t| {
            Box::pin(sweep(g, t, Vec::new()))
        })
        .await;
        let bare = &g.state.course.bare;
        let fits = (0..CELLS)
            .map(Square::of_cell)
            .filter(|s| bare.against(*s) == 0)
            .count();
        tracing::info!(warm = bare.warm(), fits, portal = ?bare.portal, went = went.is_ok(), text = %g.state.progress().summary, "looked for the portal");
        went
    } else {
        let n = if g.state.ruleset.finds_gear { 2 * COPIES } else { COPIES };
        scout(g, n, "planes", |g, t| Box::pin(to_astral(g, t))).await
    };
    done.map(|_| ())
}

/// Has copies read for the portal where the hero is short of scrolls. Says whether it goes on without searching the plane: a hero whose
/// copies read and saw no mark stood on Fire for 206 s.
async fn told(g: &mut Game) -> Result<bool, Halt> {
    // One that finds its gear has them read whatever it holds: a scroll read costs it a turn or two in the crowd where it comes in.
    let reads = if g.state.ruleset.finds_gear {
        !known(&g.state)
    } else {
        short(&g.state)
    };
    if g.state.depth() > 0 || g.state.depth() == WATER || !reads {
        return Ok(true);
    }
    clear(g).await?;
    match look::trap(g, TrapKind::MagicPortal, "the plane's portal").await {
        Err(Halt::Stopped(Stop::NoWay(_))) => Ok(false),
        done => done.map(|_| true),
    }
}

/// Has copies read a scroll that may be cursed ([`State::doubts_scroll`]), once a plane. Says whether that showed the portal.
async fn doubted(g: &mut Game) -> bool {
    let due = g.state.doubts_scroll() && !known(&g.state);
    due && look::doubted(g).await
}

/// All the way to the Astral Plane in one copy. Of 32 most come through each plane, and a set of its own for each cost a
/// quarter of the time of one race, its forks landing.
pub async fn to_astral(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    if g.state.depth() > 0 {
        to_top(g, t).await?;
        leave(g, t).await?;
    }
    let from = g.state.depth();
    while !g.state.at_special("astral") {
        // One that finds its gear goes over each in another body.
        if g.state.ruleset.finds_gear && g.state.depth() < from.min(0) {
            return Ok(());
        }
        // What a copy reads on its way the hero reads after it, and so she has one the fewer. The last is for copies to read: this
        // one's way ends here. On Water nothing is left to keep it for.
        if g.copy && g.state.depth() != WATER && short(&g.state) {
            return Ok(());
        }
        uncurse(g).await?;
        match g.state.depth() {
            WATER => water(g, t).await?,
            _ => to_portal(g, t).await?,
        }
        if lurks(&g.state) {
            return Ok(());
        }
    }
    Ok(())
}

/// Whether it holds a potion for a scroll that it can lift a curse from. Read cursed, a scroll needs none.
fn clears(s: &State) -> bool {
    s.dazes() > 0 && s.pack.all().any(lifts)
}

/// How many more times it can read for a portal. A scroll that stays cursed leaves one mark, the portal, but on Fire, where forty
/// traps have theirs too. It is read for this plane alone, so it counts as enough.
pub fn readings(s: &State) -> u32 {
    const ENOUGH: u32 = 2;
    let gold = |i: &Item| i.kind == Kind::SCR_GOLD_DETECTION;
    let sound = s.pack.sum(|i| gold(i) && (!i.cursed() || clears(s)));
    if sound == 0 && s.depth() != FIRE && s.pack.all().any(gold) {
        return ENOUGH;
    }
    sound.min(s.dazes())
}

/// Whether copies have to read for the hero: she is down to her last scroll or potion.
fn short(s: &State) -> bool {
    !known(s) && readings(s) < 2
}

/// Whether it stands on a plane whose portal it does not know, with nothing to find it by. A line lost all its potions of confusion
/// in the Sanctum, and six seats came back to the Plane of Earth for two minutes, to read a scroll without one.
fn blank(s: &State) -> bool {
    (FIRE..=EARTH).contains(&s.depth()) && !known(s) && readings(s) == 0
}

/// Reads for the portal of this plane, once a curse on the scrolls is lifted.
async fn read(g: &mut Game) -> Result<Vec<Square>, Halt> {
    clear(g).await?;
    find_traps(g).await
}

/// Lifts a curse on the scrolls, where that leaves the hero with more to read.
async fn clear(g: &mut Game) -> Result<(), Halt> {
    let cursed = |i: &Item| i.kind == Kind::SCR_GOLD_DETECTION && i.cursed();
    if clears(&g.state) && g.state.pack.items.iter().any(cursed) {
        lift_curses(g).await?;
    }
    Ok(())
}

/// Whether the plane's portal has been seen.
fn known(s: &State) -> bool {
    portal(s).is_some()
}

/// What the planes after this one are worth in steps, to a copy that did not come through them all.
fn ahead(plane: i16) -> u32 {
    100 * (plane - WATER) as u32
}

/// From Dlvl 1 to Earth, by a potion from any square or by the stairs.
async fn leave(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    vanish(g).await?;
    // The Wizard's theft takes an artifact of the Quest before the Amulet.
    take_out(g, |i| i.artifact == Some(Artifact::Quest), 1).await?;
    // What finds the portals, all at once: to open the bag takes two requests.
    for kind in [Kind::SCR_GOLD_DETECTION, Kind::POT_CONFUSION, Kind::SCR_EARTH] {
        take_out(g, |i| i.kind == kind, PLANES).await?;
    }
    while !g.state.in_branch(Branch::Planes) {
        let up = g.state.level().and_then(Level::up);
        let left = up.map_or(100, |at| u32::from(g.state.hero.at.dist(at)));
        t.mark(g, 400 + left).await?;
        if care(g, 80).await? {
            continue;
        }
        if g.state.hero.load > Load::Free && lighten(g).await? {
            continue;
        }
        if !drink_one(g).await? {
            by_stairs(g, t).await?;
        }
    }
    Ok(())
}

/// Drops what a jump left over of the climb's potions, but two. Says whether there was more.
async fn lighten(g: &mut Game) -> Result<bool, Halt> {
    const LEFT: u32 = 2;
    let over = g
        .state
        .pack
        .count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed)
        .saturating_sub(LEFT);
    if over == 0 {
        return Ok(false);
    }
    let out: u32 = g
        .state
        .pack
        .items
        .iter()
        .filter(|i| climb::lifts(i))
        .map(|i| i.count)
        .sum();
    if out < over {
        take_out(g, climb::lifts, over - out).await?;
        // So many are more than it can bear for the turn until they lie.
        g.answer("trouble removing", "y").await?;
    }
    // Hands that are both cursed to what they hold open no bag, and the hero goes on as laden as it is.
    let Some((potion, count)) = g.state.pack.find(climb::lifts).and_then(|i| Some((i.letter?, i.count))) else {
        return Ok(false);
    };
    // Past the guard, which keeps them for the climb.
    let request = Request::keys(format!(r"\ed{}{potion}\e", count.min(over))).json();
    g.replay(vec![Step { request, expect: None }]).await?;
    Ok(true)
}

/// The portal, once the hero has seen where it is.
fn portal(s: &State) -> Option<Square> {
    Some(s.level()?.trap_of(TrapKind::MagicPortal)?.at)
}

/// Drops boulders on all squares about her where she comes in to Earth: the minotaur and the Elvenking wait there, and the Wizard comes. They
/// keep out all but giants and what walks through walls (`mfndpos` in mon.c). Of 40 that stood still 38 lived for 15 turns behind them, and none
/// without. Read confused it drops no more than rocks, so that it comes before what finds the portal.
async fn wall_in(g: &mut Game) -> Result<(), Halt> {
    let s = &g.state;
    let due = s.depth() == EARTH && !known(s) && !s.burrows() && !s.view.engulfed && !s.hero.is(Conditions::ASTRAY);
    let scroll = letter(s, |i| i.is(Kind::SCR_EARTH, Bless::Blessed)).filter(|_| due && s.swore(Conduct::Nudist));
    match scroll {
        Some(l) => g.keys(format!(r"r{l}\e")).await,
        None => Ok(()),
    }
}

/// The same, or where a copy of a hero that finds its gear saw it.
fn spotted(s: &State, t: &Trail) -> Option<Square> {
    let own = portal(s);
    let mut shared = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
    if !s.ruleset.finds_gear || !shared.here(s) {
        return own;
    }
    shared.portal = own.or(shared.portal);
    shared.portal
}

/// Whether a xorn stands beside Earth's portal with the Wizard alive. He appears as it comes to Earth and follows whoever has the Amulet
/// through each portal, from wherever he is, but dead (`dog.c` `keepdogs`): of 204 that had him about them on Air none got to Fire. Here it
/// needs no xorn's body any more, so one charge turns him to stone, and the last one is its wings.
pub fn lurks(s: &State) -> bool {
    let xorn = s.ruleset.finds_gear && s.depth() == EARTH && s.hero.form == Some(Form::Xorn);
    xorn && s.chooses() && s.alters() && haunted(s) && leaves(s) && !s.course.slips
}

/// Whether it stands beside the portal of its plane, as far as it or a copy of it saw that.
pub fn leaves(s: &State) -> bool {
    gate(s).is_some_and(|p| s.hero.at.dist(p) == 1)
}

/// The portal of its plane, as far as it or a copy of it saw that.
pub fn gate(s: &State) -> Option<Square> {
    let bare = &s.course.bare;
    portal(s).or(if bare.here(s) { bare.portal } else { None })
}

/// Whether the Wizard was seen since one fell last.
pub fn haunted(s: &State) -> bool {
    const WIZARD: Species = Species::WIZARD_OF_YENDOR;
    s.sighting(WIZARD)
        .is_some_and(|w| s.killed(WIZARD).is_none_or(|k| w.turn > k.turn))
}

/// Takes in how far off the portal of its plane is by the Amulet's warmth, which whoever wears or wields it feels once in 15 turns (`wizard.c`
/// `amulet`), on the way from a square to where the hero stands now.
pub fn warms(s: &mut State, from: Square) {
    /// Farther off than the one distance, and no farther than the other.
    const WARM: [(&str, (i32, i32)); 3] = [
        ("feels hot!", (0, 3)),
        ("feels very warm", (3, 8)),
        ("feels warm", (8, 12)),
    ];
    if !s.in_branch(Branch::Planes) {
        return;
    }
    let said = |what: &str| {
        let mut all = s.view.messages.iter();
        all.any(|m| m.contains("Amulet of Yendor") && m.contains(what))
    };
    if let Some((_, off)) = WARM.iter().find(|(what, _)| said(what)) {
        let at = s.hero.at;
        // No run goes farther: it was another game that stood there.
        let from = if from.dist(at) > RUN { at } else { from };
        let mut bare = std::mem::take(&mut s.course.bare).from(s);
        bare.warms(from, at, *off);
        s.course.bare = bare;
    }
}

/// Puts the Amulet on where its warmth is what leads to a portal. Says whether it did. A Valkyrie came to Earth with six charges, looked for its
/// portal for eight minutes and went over a fifth of the plane, with the Amulet in her pack.
pub async fn feels(g: &mut Game) -> Result<bool, Halt> {
    const REAL: Kind = Kind::AMULET_OF_YENDOR;
    let s = &g.state;
    let bare = &s.course.bare;
    let known = known(s) || bare.here(s) && bare.portal.is_some();
    // It takes a turn that no copy looked at: a Caveman in a crowd on Air had 20 of 80 HP after it, and was dead a turn later.
    let due = !s.pressed(1) && (s.depth() == 1 || (FIRE..=EARTH).contains(&s.depth()) && !known);
    let able = !s.view.engulfed && s.view.prompt.is_none();
    // Cursed it stays on, which is no loss but to one that has another to put on later.
    let other = |k: Kind| s.pack.holds(k);
    // One that finds its gear takes off what saves its life for it, where that is no danger and no curse holds it.
    let neck = s.pack.find(|i| i.on() && i.kind.class() == Class::Amulet);
    let held = neck.is_some_and(Item::cursed) || s.hero.below(50) && s.pressed(3);
    let better = s.pack.wearing(Kind::AMULET_OF_LIFE_SAVING) && (held || !s.ruleset.finds_gear)
        || s.pack.find(|i| i.kind == REAL).is_some_and(Item::cursed)
            && (other(Kind::AMULET_OF_LIFE_SAVING) || other(Kind::AMULET_OF_MAGICAL_BREATHING));
    if !due || !able || better || !s.pack.holds(REAL) || s.pack.wearing(REAL) {
        return Ok(false);
    }
    let turn = s.hero.turn;
    wear_amulet(g, REAL).await?;
    tracing::info!(on = g.state.pack.wearing(REAL), said = ?g.state.view.messages, text = %g.state.progress().summary, "the Amulet on");
    Ok(g.state.hero.turn > turn)
}

/// How near Earth's portal a hero is that looks for the square beside it.
const CHANGES: u8 = 8;

/// How often a copy zaps an empty wand of polymorph beside Earth's portal.
const STRAINS: usize = 12;

/// What a moment counts for less at which an air elemental stands where it stood before, in steps: among those that it can do nothing to it has all its
/// HP, and no moment seemed to cost less.
const STOOD: u32 = 10;

/// Whether an air elemental flies over the plane of that depth to its portal, and may be shut in there by who is as large: other elementals, and vortices.
pub fn flown(depth: i16) -> bool {
    matches!(depth, AIR | FIRE)
}

/// Whether the last step ended at somebody that it does not see.
fn bumped(s: &State) -> bool {
    let told = |m: &String| m.contains("something there you can't see");
    s.view.messages.iter().any(told)
}

/// The squares about an air elemental on Air or Fire that it found shut, from where it stands.
struct Hedge {
    at: Square,
    shut: Vec<Square>,
    waits: u16,
}

/// One move of a blind air elemental that a step did not take on. Air keeps no mark of who was not seen (`mkmaze.c` `fixup_special`, `movebubbles`), so
/// the next step there is no blow as elsewhere but the first one once more: copies of a Tourist took 24,000 such turns on one square. Some strike once
/// where a step ended. Who is not huge it engulfs or misses, and the game says so; of the others it says nothing, and the square is shut. With all of
/// them shut it waits for its ring of polymorph, which changes it once in a hundred turns: nobody there can hurt it, and as a dragon it breaks out.
/// Fire keeps its marks, and a step at one is the blow itself. Those about it do hurt it there, so most copies die in that wait, and some are changed first.
async fn hems(g: &mut Game, hedge: &mut Hedge, to: Square, probes: bool) -> Result<(), Halt> {
    /// The moves of a wait, three to a turn, how many such waits it looks round again after, and how many a copy makes with that ring and without.
    const MOVES: u16 = 24;
    const AGAIN: u16 = 3;
    const MOST: u16 = 30;
    const FEW: u16 = 4;
    let at = g.state.hero.at;
    let open = |(_, q): &(Dir, Square)| !hedge.shut.contains(q);
    if let Some((dir, next)) = at.around().filter(open).min_by_key(|(_, q)| q.dist(to)) {
        if !g.state.gazes(dir) {
            let gives = |s: &State| {
                let told = ["You engulf", "You miss", "You kill", "You destroy"];
                s.view.messages.iter().any(|m| told.iter().any(|w| m.contains(w)))
            };
            let marked = g.state.depth() == FIRE && g.state.monster_at(next).is_some();
            step(g, dir.key().to_string()).await?;
            let met = bumped(&g.state) || marked && !gives(&g.state) && !g.state.view.engulfed;
            if g.state.hero.at != at || !met || g.state.view.prompt.is_some() {
                return Ok(());
            }
            // A blow at an energy vortex costs it a fifth of its HP: one copy in four makes any, and none at a square that it came back to.
            if probes && hedge.waits == 0 {
                lunge(g, dir, 1).await?;
                if gives(&g.state) {
                    return Ok(());
                }
            }
        }
        hedge.shut.push(next);
        return Ok(());
    }
    let turns = g.state.pack.wearing(Kind::RIN_POLYMORPH) && g.state.pack.wearing(Kind::RIN_POLYMORPH_CONTROL);
    hedge.waits += 1;
    if hedge.waits > if turns { MOST } else { FEW } {
        return Err(Stop::Stuck("among those that it can do nothing to".to_owned()).into());
    }
    g.state.hemmed = turns;
    if hedge.waits.is_multiple_of(AGAIN) {
        hedge.shut.clear();
    }
    g.play(Request::search(MOVES)).await
}

/// One move of a black dragon on Air or Fire that somebody stands in the way of: its breath while it has the energy for one, else its teeth. Says whether
/// it made one.
async fn clears_air(g: &mut Game, to: Square, nth: usize) -> Result<bool, Halt> {
    let s = &g.state;
    // An energy vortex resists its breath, and gives each bite back as a shock.
    let proof = |q: Square| {
        s.monster_at(q)
            .is_some_and(|m| m.species.is_some() && m.species == Species::named("energy vortex"))
    };
    let mut near: Vec<(Dir, Square)> = s.hero.at.around().filter(|(_, q)| !proof(*q)).collect();
    near.sort_by_key(|(_, q)| q.dist(to));
    let Some(&(dir, next)) = near.get(nth % 3) else {
        return Ok(false);
    };
    let held = s.monster_at(next).is_some_and(Monster::hostile) || bumped(s);
    if !held || s.view.engulfed || s.gazes(dir) {
        return Ok(false);
    }
    if !shape::breathe(g, next).await? {
        lunge(g, dir, 2).await?;
    }
    Ok(true)
}

/// How often a copy tries its rings on.
const DRESSED: u8 = 4;

/// Earth, Air and Fire.
async fn to_portal(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    if t.index % 4 != 3 {
        wall_in(g).await?;
    }
    let marks = if known(&g.state) { Vec::new() } else { read(g).await? };
    // Of a scroll that a monster cursed there is one mark, but on Fire, where forty traps have theirs too.
    if marks.len() > 1 && !known(&g.state) {
        return sweep(g, t, marks).await;
    }
    over(g, t, marks, Vec::new()).await
}

/// Walks over a copy's share of the squares the portal of a plane may be on, those marked if any are, and then over what the others
/// have left of theirs, till it steps into it. Those where a copy of an earlier set found none are left out: far ones took a line on
/// Earth 130 s, few copies coming so far through the crowd.
async fn sweep(g: &mut Game, t: &mut Trail, marks: Vec<Square>) -> Result<(), Halt> {
    if g.state.ruleset.finds_gear && spotted(&g.state, t).is_some() {
        uncurse(g).await?;
        return over(g, t, Vec::new(), Vec::new()).await;
    }
    let level = g.state.level().ok_or_else(|| Stop::NoWay("a plane".to_owned()))?;
    // Neither Earth's portal nor Fire's is near where the hero comes in (`earth.lua`, `fire.lua`).
    let entry = level.entry;
    let near = |s: &Square| entry.x > 0 && s.x.abs_diff(entry.x) <= 4 && s.y.abs_diff(entry.y) <= 3;
    let far = |s: &Square| match g.state.depth() {
        // Air's is in the third across from where the hero comes in, off the edge.
        AIR if level.entry.x < 40 => (56..79).contains(&s.x) && (1..20).contains(&s.y),
        AIR => s.x <= 24 && (1..20).contains(&s.y),
        _ if marks.is_empty() => !near(s),
        _ => marks.contains(s),
    };
    let mut squares: Vec<Square> = (0..CELLS)
        .map(Square::of_cell)
        .filter(|s| far(s) && (level.traps_may(*s) || solid(level, *s)))
        .collect();
    // Three columns abreast, for a tunnel shows what lies on both sides of it.
    squares.sort_unstable_by_key(|s| (s.x / 3, s.y, s.x));
    // One square in twenty of Earth's rock is open, and fewer where it was seen for rock. And where the Amulet told nothing for long the portal hardly is.
    let mut worth: Vec<u32> = Vec::new();
    {
        let mut shared = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
        if shared.here(&g.state) {
            let rock = g.state.depth() == EARTH;
            // Where all were looked at, one was so by mistake.
            if squares.iter().all(|s| shared.looked(*s, rock)) {
                shared.again();
            }
            squares.retain(|s| !shared.looked(*s, rock));
            cools(&shared, &mut squares, &mut Vec::new());
        }
        let quiet = |s: &Square| if shared.here(&g.state) { shared.silent(*s) } else { 0 };
        let open = |s: &Square| match solid(level, *s) {
            true if level.traps_may(*s) => 50,
            true => 20,
            false => 1000,
        };
        worth.extend(squares.iter().map(|s| open(s) >> (quiet(s) / HALF).min(10)));
    }
    let all: usize = worth.iter().map(|w| *w as usize).sum();
    // Where few squares are left, several copies go to each.
    let shares = if marks.is_empty() { TRIES } else { COPIES };
    let (mut end, copy, share) = (0, g.copy, t.index % shares);
    let mut worth = worth.into_iter();
    let (own, rest) = squares.into_iter().partition(|_| {
        let from = end;
        end += worth.next().unwrap_or(0) as usize;
        !copy || from < end && from * shares < (share + 1) * all && end * shares > share * all
    });
    uncurse(g).await?;
    over(g, t, own, rest).await
}

/// The most squares of a run.
const RUN: u8 = 12;

/// The squares of a straight run between two squares, without either. None where it went another way.
pub fn crossed(from: Square, to: Square) -> Vec<Square> {
    let (x, y) = (from.x.abs_diff(to.x), from.y.abs_diff(to.y));
    if x != 0 && y != 0 && x != y || x.max(y) > RUN {
        return Vec::new();
    }
    let on = |a: u8, b: u8, n: u8| match a.cmp(&b) {
        Ordering::Less => a + n,
        Ordering::Equal => a,
        Ordering::Greater => a - n,
    };
    let all = (1..x.max(y)).map(|n| Square::new(on(from.x, to.x, n), on(from.y, to.y, n)));
    all.collect()
}

/// The turns of silence that make it half as likely that the portal is within the reach of the Amulet's warmth: at 14 in 15 each ten, but of the
/// copies some four have the same dice.
const HALF: u32 = 40;

/// Leaves only the squares that the least of what the Amulet told speaks against: once those were looked at the next come.
fn cools(bare: &Bare, marks: &mut Vec<Square>, rest: &mut Vec<Square>) {
    let least = marks.iter().chain(rest.iter()).map(|m| bare.against(*m)).min();
    marks.retain(|m| Some(bare.against(*m)) == least);
    rest.retain(|m| Some(bare.against(*m)) == least);
}

/// How often one that the portal did not take through comes to it again.
const AGAIN: u32 = 2;

/// Over a plane to its portal, or as long as nobody has seen that to the nearest of the squares it may be on, the `rest` last.
async fn over(g: &mut Game, t: &mut Trail, mut marks: Vec<Square>, mut rest: Vec<Square>) -> Result<(), Halt> {
    let plane = g.state.depth();
    // Afloat no trap of Fire's burns the hero, and no lava shuts it in.
    let ring = match plane {
        EARTH => Kind::RIN_FREE_ACTION,
        _ => Kind::RIN_LEVITATION,
    };
    let (mut dressed, mut toolless, mut dazzled, mut strained) = (0, Vec::new(), Vec::new(), false);
    let (mut helps, mut carried) = (false, false);
    let (mut left, mut stands, mut stood) = (None, 0, None);
    let (mut last, mut hedge) = (None, None);
    let mut again = 0;
    while g.state.depth() == plane {
        let at = g.state.hero.at;
        let level = g.state.level();
        let turn = g.state.hero.turn;
        {
            let mut bare = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
            if bare.here(&g.state) {
                // Where one after another comes and is not taken through there is none. It takes nobody without the Amulet (`teleport.c` `domagicportal`).
                let comes = stood.is_some_and(|(from, _)| from != at);
                if comes && !g.state.view.engulfed && g.state.pack.relics().amulet {
                    bare.stands(at);
                }
                let told = bare.learns(&g.state.course.bare);
                let (from, since) = stood.unwrap_or((at, turn));
                // It stood somewhere on the way between.
                let about = Square::new(from.x.midpoint(at.x), from.y.midpoint(at.y));
                let turns = u32::try_from(turn - since).unwrap_or(0);
                if g.copy && !told && turns > 0 && g.state.pack.wearing(Kind::AMULET_OF_YENDOR) {
                    bare.quiets(about, turns);
                }
            }
        }
        // Of a run the squares on its way hold no portal either: it would have been taken through.
        let inside = g.state.view.engulfed;
        let ran = stood.filter(|_| !inside && !carried && g.state.pack.relics().amulet);
        let ran = ran.map_or(Vec::new(), |(from, _)| crossed(from, at));
        (stood, carried) = (Some((at, turn)), inside);
        let mut warm = false;
        if !marks.is_empty() || !rest.is_empty() {
            // What has swallowed the hero carries it over a portal. And it sees rock for what it is only from beside it: floor that is dark and out of
            // sight is drawn blank as well, and of 244 open squares of an Earth 26 passed for rock and were never looked at.
            let hidden = |s: &Square| {
                let view = &g.state.view;
                view.monsters.iter().any(|m| m.at == *s) || view.items.iter().any(|i| i.at == *s)
            };
            let rock = |s: &Square| level.is_some_and(|l| solid(l, *s) && !l.traps_may(*s)) && !hidden(s);
            let sees = !g.state.hero.is(Conditions::BLIND);
            let beside = at.around().map(|(_, s)| s).filter(|s| sees && rock(s));
            let held = g.state.pack.relics().amulet.then_some(at);
            let found = beside.chain(held).filter(|_| !inside);
            {
                let mut shared = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(bare) = shared.of(&g.state) {
                    bare.extend(found);
                    bare.extend(ran);
                    // It was there itself, and leaves the square to the others.
                    let open = |m: &Square| (inside || *m != at) && !shared.looked(*m, plane == EARTH);
                    marks.retain(open);
                    rest.retain(open);
                    warm = shared.warm();
                    cools(&shared, &mut marks, &mut rest);
                }
            }
            // Those that come to help go for squares apart from each other.
            helps |= marks.is_empty();
            if marks.is_empty() {
                marks.append(&mut rest);
            }
        }
        // Open ground comes first, and of rock what nobody has seen, three columns abreast. Where it is warm every square counts.
        let late = |m: &Square| match level {
            Some(l) if !solid(l, *m) => 0,
            _ if warm => 1,
            Some(l) if l.traps_may(*m) => u8::from(m.x % 3 != 1),
            _ => 2,
        };
        let apart = |m: &Square| if helps { (7 * m.cell() + 13 * t.index) % 5 } else { 0 };
        let mark = marks.iter().copied();
        let mark = mark.min_by_key(|m| (late(m), usize::from(at.dist(*m)) + apart(m), m.x, m.y));
        // One that came to it and was not taken through steps off, and comes again, but not for ever: the Wizard robs some of the Amulet.
        let (seen, off) = match spotted(&g.state, t) {
            Some(p) if p == at && !inside => {
                again += 1;
                let tries = again <= AGAIN && g.state.pack.relics().amulet;
                let off = at.around().map(|(_, s)| s).nth(t.index % 8);
                (None, off.filter(|_| tries))
            }
            seen => (seen.filter(|_| again <= AGAIN), None),
        };
        let to = off.or(seen).or(mark);
        let to = to.ok_or_else(|| Stop::NoWay("the plane's portal".to_owned()))?;
        last = (!inside).then_some((at, to));
        let rest = if seen.is_some() && g.state.ruleset.finds_gear {
            0
        } else {
            marks.len() as u32
        };
        let flies = g.state.ruleset.finds_gear && flown(plane) && g.state.hero.form == Some(Form::Air);
        let stood = if flies && at == t.before.hero.at { STOOD } else { 0 };
        t.mark(g, ahead(plane) + u32::from(at.dist(to)) + rest + stood).await?;
        // The Wizard is turned to stone beside the portal. With a charge left it goes through as it is: an elemental that takes its body at home
        // has three times the HP (`polyself.c` `polymon`), and that one lasts over Air, Fire and Water. An empty wand it zaps here, where it is not
        // dizzy: some copy gets the last charge out. An elemental goes blind, and finds the portals by where copies walked.
        let changes = g.state.ruleset.finds_gear
            && plane == EARTH
            && seen.is_some()
            && at.dist(to) <= CHANGES
            && g.state.hero.form != Some(Form::Air)
            && g.state.chooses()
            && (g.state.pack.holds(Kind::WAN_POLYMORPH) || g.state.morphs());
        if changes && at.dist(to) == 1 {
            g.state
                .course
                .bare
                .clone_from(&t.bare.lock().unwrap_or_else(PoisonError::into_inner));
            if lurks(&g.state) {
                return Ok(());
            }
            if g.copy && !strained && !g.state.alters() {
                strained = true;
                shape::strain(g, Form::Air, STRAINS).await?;
                continue;
            }
        }
        if care(g, LOW).await? {
            continue;
        }
        if regain(g, t.idle).await? || ward(g, t.index.is_multiple_of(2)).await? {
            continue;
        }
        if t.index % 4 != 3
            && let Some(keys) = dazzles(&g.state, &mut dazzled)
        {
            g.keys(keys).await?;
            continue;
        }
        let hands = g.state.hero.form.is_none_or(Form::hands);
        if hands && dressed < DRESSED && [Kind::RIN_CONFLICT, ring].iter().any(|r| !g.state.pack.wearing(*r)) {
            dressed += 1;
            rings(g, &[ring, Kind::RIN_CONFLICT]).await?;
            continue;
        }
        // Behind her boulders she takes the body that goes through them, and through the rock, where little comes after her.
        if plane == EARTH
            && t.index % 4 != 3
            && !g.state.burrows()
            && !g.state.pressed(1)
            && g.state.delves()
            && shape::turn(g, Form::Xorn).await?
        {
            continue;
        }
        // At home an air elemental has three times the HP, flies three times as fast as she, and nothing there swallows it (`polyself.c`
        // `polymon`). Blind and without hands it still reads what finds the next portals (`read.c` `doread`). But it sees no altar on the Astral
        // Plane and opens no door there: lines that came so stood there for 4.5 s, and others for 0.6. So it is for where others failed.
        // It opens no bag either.
        let course = &t.before.course;
        let finds = [Kind::SCR_GOLD_DETECTION, Kind::POT_CONFUSION]
            .iter()
            .all(|k| letter(&g.state, |i| i.kind == *k).is_some());
        if plane == AIR
            && finds
            && (course.vain > 0 || course.nth > 1)
            && t.index % 4 != 3
            && g.state.hero.form != Some(Form::Air)
            && g.state.delves()
            && shape::turn(g, Form::Air).await?
        {
            continue;
        }
        vanish(g).await?;
        // Every other copy goes for a wand, and all do that have nothing else, but for one whose tunnel is open: its wand may be dust.
        let digs = |i: &Item| [Kind::PICK_AXE, Kind::WAN_DIGGING].contains(&i.kind);
        let way = g.state.way(&[]);
        let open = || {
            g.state
                .level()
                .is_some_and(|l| route(l, g.state.hero.at, to, &way).is_some())
        };
        let bent = t.index.is_multiple_of(2) || !g.state.pack.all().any(digs);
        if plane == EARTH && bent && !open() && arm(g, &mut toolless, t.idle).await? {
            continue;
        }
        if plane == EARTH && !g.state.burrows() && tunnel(g, to).await? {
            continue;
        }
        // A step at a time, not to run past that square.
        let idle = if changes { t.idle.max(2) } else { t.idle };
        // One that has no eyes stops before whatever it runs into, turn after turn: all copies of a set died so on one square of Air. It strikes
        // that, or goes round. The game says so once, and 32 copies of a Knight then flew at one square of Air for 500 turns.
        let feels = g.state.ruleset.finds_gear || g.state.hero.form == Some(Form::Air);
        stands = if left == Some(at) { stands + 1 } else { 0 };
        if flies && g.state.hero.is(Conditions::BLIND) && !inside {
            hedge = hedge.filter(|h: &Hedge| h.at == at);
            if hedge.is_some() || stands > 1 || bumped(&g.state) {
                let found = || Hedge {
                    at,
                    shut: Vec::new(),
                    waits: 0,
                };
                let probes = t.index.is_multiple_of(4);
                hems(g, hedge.get_or_insert_with(found), to, probes).await?;
                continue;
            }
        }
        g.state.hemmed = false;
        if flown(plane)
            && g.state.ruleset.finds_gear
            && g.state.hero.form == Some(Form::Dragon)
            && clears_air(g, to, t.index + stands).await?
        {
            stands += 1;
            continue;
        }
        if feels && g.state.hero.is(Conditions::BLIND) && (stands > 1 || bumped(&g.state)) {
            let mut near: Vec<(Dir, Square)> = at.around().collect();
            near.sort_by_key(|(_, s)| s.dist(to));
            // Somebody may stand on each of the four that are nearest, and the way out is behind it.
            let gear = g.state.ruleset.finds_gear;
            let nth = (t.index + g.log().len()) % if gear { near.len() } else { 4 };
            if let Some((dir, sq)) = near.get(nth) {
                match nth {
                    0 if gear && g.state.monster_at(*sq).is_none() => lunge(g, *dir, 2).await?,
                    0 => strike(g, *dir, 2).await?,
                    _ => step(g, dir.key().to_string()).await?,
                }
                continue;
            }
        }
        left = Some(at);
        advance(g, to, g.state.way(&[]), idle).await?;
    }
    // It went through by its one step to that square, or somewhere on the way there, which is for whoever comes back to this plane. Nobody saw the
    // portal itself.
    if let Some((at, to)) = last {
        let mut shared = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
        if shared.here(&t.before) && t.before.depth() == plane {
            match at.dist(to) {
                1 => shared.portal = Some(to),
                _ => shared.warms(at, to, (0, 0)),
            }
        }
    }
    Ok(())
}

/// One move toward something to dig with, for a hero whose wand of digging is spent. In every game an Elvenking with a pick-axe and a
/// minotaur with a wand of digging stand where the hero comes in to Earth, by NetHack's own `earth.lua` ("making sure a pick axe and at
/// least one wand of digging are available"). One with a pick goes only for the wand, and only to what is near. Says whether there was
/// cause to: on the `bare` squares it found nothing, or found no way to them.
async fn arm(g: &mut Game, bare: &mut Vec<Square>, idle: u16) -> Result<bool, Halt> {
    const TOOLS: [&str; 2] = ["wand", "pick-axe"];
    const HAVE: [Species; 2] = [Species::MINOTAUR, Species::ELVEN_MONARCH];
    const NEAR: u8 = 6;
    const FRESH: i64 = 30;
    let s = &g.state;
    if s.pack.charges(Kind::WAN_DIGGING) > 0 {
        return Ok(false);
    }
    let (kinds, reach) = if s.pack.holds(Kind::PICK_AXE) {
        (1, NEAR)
    } else {
        (2, u8::MAX)
    };
    let (tools, have) = (&TOOLS[..kinds], &HAVE[..kinds]);
    let at = s.hero.at;
    let next = |q: &Square| at.dist(*q) <= reach && !bare.contains(q);
    let seen = s
        .view
        .items
        .iter()
        .filter(|i| tools.iter().any(|t| i.label.contains(t)))
        .map(|i| i.at);
    let fell = have
        .iter()
        .filter_map(|h| s.killed(*h))
        .filter(|k| k.at.place == s.hero.place && s.hero.turn - k.turn < FRESH)
        .map(|k| k.at.at);
    let lies = seen.chain(fell).filter(next).min_by_key(|q| at.dist(*q));
    // The Elvenking is an elf's friend.
    let holds = s
        .view
        .monsters
        .iter()
        .filter(|m| m.is(have) && m.hostile())
        .map(|m| m.at);
    let holds = holds.filter(next).min_by_key(|q| at.dist(*q));
    let Some(to) = lies.or(holds) else {
        // An empty wand has a last charge.
        return if kinds == 1 || s.pack.holds(Kind::WAN_DIGGING) {
            Ok(false)
        } else {
            bide(g).await.map(|()| true)
        };
    };
    let went = match lies {
        Some(q) if q == at => {
            bare.push(q);
            pick_up(g, tools).await
        }
        Some(q) => after(g, q, idle).await,
        // Pestilence and Famine take the last two rays.
        None => at_thief(g, to, idle, 2).await,
    };
    match went {
        // The rock is between them.
        Err(Halt::Stopped(Stop::NoWay(_))) if kinds == 1 => bare.push(to),
        went => went?,
    }
    Ok(true)
}

/// Opens the rock ahead on the way through Earth. Says whether it dug: open ground is the walk's.
async fn tunnel(g: &mut Game, to: Square) -> Result<bool, Halt> {
    let s = &g.state;
    let digs = |i: &Item| i.kind == Kind::WAN_DIGGING && i.spe > 0;
    let picks = |i: &Item| i.kind == Kind::PICK_AXE;
    let wand = match letter(s, digs) {
        Some(l) => Some(l),
        None => take_out(g, digs, 1).await?,
    };
    // An empty wand gives a last charge one time in 121 that it is zapped (`zappable` in zap.c), and is dust after it.
    let empty = |i: &Item| i.kind == Kind::WAN_DIGGING && i.spe <= 0;
    let bare = wand.is_none() && !g.state.pack.all().any(picks);
    let dry = match letter(&g.state, empty) {
        None if bare => take_out(g, empty, 1).await?,
        l => l.filter(|_| bare),
    };
    let s = &g.state;
    let level = s.level().ok_or_else(|| Stop::NoWay("Earth".to_owned()))?;
    // Neither gives way for certain, and a boulder at the end of a tunnel seldom does.
    let boulders = s.boulders();
    let held: Vec<Square> = s.view.monsters.iter().map(|m| m.at).chain(boulders.clone()).collect();
    let zap = wand.map(|_| ZAP).or(bare.then_some(WREST));
    let mut tunnels = Tunnels::new(level, to, &held, zap);
    let dir = tunnels.first(s.hero.at);
    let dir = dir.ok_or_else(|| Stop::NoWay("the portal through the rock".to_owned()))?;
    let ahead = s.hero.at.step(dir, 1);
    if ahead.is_some_and(|sq| s.monster_at(sq).is_some_and(|m| m.hostile())) {
        strike(g, dir, 4).await?;
        return Ok(true);
    }
    // With nothing to break one it is pushed.
    let boulder = ahead.is_some_and(|sq| boulders.contains(&sq)) && s.pack.all().any(picks);
    if boulder || ahead.is_some_and(|sq| solid(level, sq)) || level.refuses(s.hero.at, dir) {
        // A zap goes over a boulder, which a pick breaks.
        let tool = match wand.filter(|_| !boulder).or(dry) {
            Some(w) => format!("z{w}"),
            None => match letter(s, picks) {
                Some(p) => format!("a{p}"),
                None => {
                    let pick = take_out(g, picks, 1).await?;
                    format!("a{}", pick.ok_or_else(|| Stop::Lacks("wand of digging".to_owned()))?)
                }
            },
        };
        let (at, place) = (g.state.hero.at, g.state.hero.place);
        g.keys(format!(r"{tool}{}\e", dir.key())).await?;
        if !g.state.view.messages.iter().any(|m| m.contains("Nothing happens")) {
            Arc::make_mut(&mut g.state.dungeon).opened(place, at, dir);
        }
        return Ok(true);
    }
    // Straight on over what is open.
    if zap.is_none() {
        tunnels = Tunnels::new(level, to, &held, Some(ZAP));
    }
    let mut run = 0;
    while let Some(sq) = s.hero.at.step(dir, run + 1)
        && run < 8
        && !solid(level, sq)
        && !held.contains(&sq)
        && s.hero
            .at
            .step(dir, run)
            .is_some_and(|on| tunnels.first(on) == Some(dir))
    {
        run += 1;
    }
    let (at, place, turn) = (s.hero.at, s.hero.place, s.hero.turn);
    step(g, dir.key().to_string().repeat(run.max(1) as usize)).await?;
    // Between a boulder and a corner of rock nobody squeezes, and a thing that lies in the rock hides it: copies of a Barbarian that had got out of a
    // pocket with all their HP stepped at such a square till they were given up, set after set.
    let free = at.step(dir, 1).is_some_and(|sq| g.state.monster_at(sq).is_none());
    if free
        && g.state.view.prompt.is_none()
        && (g.state.hero.at, g.state.hero.place, g.state.hero.turn) == (at, place, turn)
    {
        Arc::make_mut(&mut g.state.dungeon).refused(place, at, dir);
    }
    Ok(true)
}

/// What a zap costs beside the squares it opens, in tenths of a step, and one that an empty wand has to be tried a hundred times for.
const ZAP: u32 = 12;
const WREST: u32 = 1000;

fn solid(level: &Level, at: Square) -> bool {
    matches!(level.terrain(at), Terrain::Unseen | Terrain::Rock | Terrain::Wall)
}

/// The cheapest ways through Earth to a square, from any other. A zap opens some eight squares in a line, so a turn in the
/// rock costs a new one, and no hero with a full pack squeezes between two corners of it.
pub struct Tunnels {
    to: Square,
    /// What a zap costs that opens rock, in tenths of a step. A pick takes as long for every square.
    zap: Option<u32>,
    solid: Vec<bool>,
    held: Vec<bool>,
    /// The steps that the game did not let the hero take.
    refused: Vec<(Square, Dir)>,
    /// What the way on costs from every [`Tunnels::state`], in tenths of a step, as far as the search has come. From rock in
    /// no direction, it is that of a turn.
    cost: Vec<u32>,
    /// The search goes back from `to`, only as far as it is asked, and goes on from there when asked again.
    open: BinaryHeap<Reverse<(u32, Square, Option<Dir>)>>,
}

impl Tunnels {
    pub fn new(level: &Level, to: Square, held: &[Square], zap: Option<u32>) -> Tunnels {
        let mut squares = vec![false; CELLS];
        for sq in held {
            squares[sq.cell()] = true;
        }
        let mut tunnels = Tunnels {
            to,
            zap,
            solid: (0..CELLS).map(|i| solid(level, Square::of_cell(i))).collect(),
            held: squares,
            refused: level.refused.clone(),
            cost: vec![u32::MAX; CELLS * 5],
            open: BinaryHeap::from([Reverse((0, to, None))]),
        };
        tunnels.cost[Tunnels::state(to, None)] = 0;
        tunnels
    }

    /// A square with the rock just opened in a direction, a straight one, or in none.
    fn state(s: Square, digging: Option<Dir>) -> usize {
        s.cell() * 5 + digging.map_or(4, |d| d as usize)
    }

    fn rock(&self, s: Square) -> bool {
        self.solid[s.cell()] && s != self.to
    }

    /// What a step costs, and the direction it then digs in. `None` for one the hero cannot take.
    fn step(&self, at: Square, digging: Option<Dir>, dir: Dir, sq: Square) -> Option<(u32, Option<Dir>)> {
        let refused = self.refused.contains(&(at, dir));
        let rock = self.rock(sq) || refused && !dir.diagonal();
        // The two squares a diagonal step passes between.
        let shut = |x, y| self.solid[Square::new(x, y).cell()];
        if dir.diagonal() && (rock || shut(sq.x, at.y) && shut(at.x, sq.y) || refused) {
            return None;
        }
        let step = match (rock, self.zap, digging == Some(dir)) {
            (false, ..) => 10,
            (true, None, _) => 60,
            (true, Some(_), true) => 14,
            (true, Some(zap), false) => 14 + zap,
        };
        Some((
            step + if self.held[sq.cell()] { 80 } else { 0 },
            self.rock(sq).then_some(dir),
        ))
    }

    /// The first step of the cheapest way from a square. Of ways that cost the same, the one whose first step comes first.
    pub fn first(&mut self, from: Square) -> Option<Dir> {
        if from == self.to {
            return None;
        }
        let mut best = self.least(from);
        while let Some(&Reverse((cost, sq, digging))) = self.open.peek()
            && best.is_none_or(|(least, _)| cost < least)
        {
            self.open.pop();
            if self.cost[Tunnels::state(sq, digging)] == cost {
                self.back(cost, sq, digging);
                if sq.beside(from) {
                    best = self.least(from);
                }
            }
        }
        best.map(|(_, dir)| dir)
    }

    /// The cheapest first step by what the search knows so far.
    fn least(&self, from: Square) -> Option<(u32, Dir)> {
        let ways = from.around().filter_map(|(dir, sq)| {
            let (step, digging) = self.step(from, None, dir, sq)?;
            Some((self.cost[Tunnels::state(sq, digging)].checked_add(step)?, dir))
        });
        ways.min()
    }

    /// Takes the search a step back from a square, to those it is reached from.
    fn back(&mut self, cost: u32, sq: Square, digging: Option<Dir>) {
        if digging.is_none() && self.rock(sq) {
            // What is no dearer by a turn, whichever way the rock was opened.
            for dug in [Dir::H, Dir::J, Dir::K, Dir::L] {
                let known = &mut self.cost[Tunnels::state(sq, Some(dug))];
                if cost < *known {
                    *known = cost;
                    self.back(cost, sq, Some(dug));
                }
            }
            return;
        }
        for dir in Dir::ALL.into_iter().filter(|d| digging.is_none_or(|dug| dug == *d)) {
            let Some(at) = sq.step(dir, -1) else { continue };
            // On through rock in one line, and by a turn.
            for dug in [digging.filter(|_| self.rock(at)), None] {
                let Some((step, _)) = self.step(at, dug, dir, sq) else {
                    break;
                };
                let known = &mut self.cost[Tunnels::state(at, dug)];
                if cost + step < *known {
                    *known = cost + step;
                    self.open.push(Reverse((*known, at, dug)));
                }
            }
        }
    }
}

/// Through Water, whose portal drifts with its bubble: aimed anew at every step or two. A step into the water is taken only
/// after `m`, and drowns a hero that cannot breathe it: that one goes as far as its bubble does, and waits for another. Each set of copies looks
/// on from where the last one left off: of 439 of their flights 189 ended where they had been before.
async fn water(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let mut tried = false;
    let (mut last, mut held, mut sticks) = (g.state.hero.at, 0, false);
    // The portal's bubble floats in the third across from where the hero comes in.
    let entry = g.state.level().map_or(g.state.hero.at, |l| l.entry);
    let across = if entry.x < 40 { 50 } else { 3 };
    let finds = g.state.ruleset.finds_gear;
    let mut looked = {
        let shared = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
        if finds && shared.here(&g.state) {
            shared.looks
        } else {
            0
        }
    };
    // It floats on a square a turn, and by then is anywhere (`mkmaze.c` `mv_bubble`): of 65 portals that heroes took 51 were in their first 60 turns there, in
    // 46 s, and 14 in the 241 s after that.
    const DRIFTED: i64 = 50;
    let drifted = finds
        && g.state
            .found
            .waded
            .is_some_and(|turn| g.state.hero.turn > turn + DRIFTED);
    let spot = |nth: usize| match nth {
        nth if drifted => Square::new(3 + (nth * 31 % 74) as u8, 2 + (nth * 7 % 18) as u8),
        0 => Square::new(across + 14, 10),
        nth => Square::new(across + (nth * 11 % 28) as u8, 2 + (nth * 7 % 18) as u8),
    };
    let mut to = spot(looked);
    if !known(&g.state) {
        // Before the first step into the water, which blanks scrolls. A game that parted from its copy may have none left.
        match read(g).await {
            Ok(traps) => to = traps.first().copied().unwrap_or(to),
            Err(Halt::Stopped(_)) => {}
            Err(halt) => return Err(halt),
        }
    }
    // Where the last copy that saw it did.
    to = spotted(&g.state, t).filter(|_| finds).unwrap_or(to);
    drink_healing(g).await?;
    while g.state.depth() == WATER {
        let at = g.state.hero.at;
        // It drifts out of sight, and is seen again from inside its bubble: the plane's one trap, whether or not she knows its kind.
        if let Some(near) = g.state.shown('^').first().copied() {
            to = near;
            if finds {
                t.bare.lock().unwrap_or_else(PoisonError::into_inner).portal = Some(near);
            }
        } else if at.dist(to) <= 1 {
            // The hero looks here and there for it.
            let mut shared = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
            let (been, mut seen) = (looked + 1, None);
            looked += t.index + 1;
            if finds && shared.here(&g.state) {
                shared.looks = shared.looks.max(been);
                // It has drifted away from where one saw it, and another may have seen it since.
                shared.portal = shared.portal.filter(|p| *p != to);
                seen = shared.portal;
            }
            to = seen.unwrap_or_else(|| spot(looked));
        }
        let left = u32::from(at.dist(to));
        t.mark(g, if finds { 5 * left } else { left }).await?;
        // With its head spinning it can read no scroll for an amulet that is stuck.
        let stuck = |i: &Item| i.on() && i.cursed() && i.kind.class() == Class::Amulet;
        let waits = dulled(&g.state) && g.state.pack.items.iter().any(stuck);
        if !tried && !waits && !g.state.pack.wearing(Kind::AMULET_OF_MAGICAL_BREATHING) {
            tried = true;
            breathe(g).await?;
            continue;
        }
        if care(g, LOW).await? {
            continue;
        }
        if regain(g, t.idle).await? {
            continue;
        }
        // Every other copy crosses in conflict, but none comes so to its guardian Angel.
        let on = letter(&g.state, |i| i.on() && i.kind == Kind::RIN_CONFLICT && !i.cursed());
        if at.dist(to) > NEAR && t.index.is_multiple_of(2) {
            rings(g, &[Kind::RIN_CONFLICT, Kind::RIN_FREE_ACTION]).await?;
        } else if let Some(on) = on.filter(|_| !sticks) {
            g.keys(format!(r"R{on}\e")).await?;
            // Cursed gloves or a cursed weapon hold a ring on, and the hero goes on with it.
            sticks = g.state.pack.wearing(Kind::RIN_CONFLICT);
        }
        held = if at == last { held + 1 } else { 0 };
        last = at;
        swim(g, to, held).await?;
    }
    Ok(())
}

/// Drinks the potions of full healing before the Plane of Water turns them to water. Each raises the most HP by 8, and winners of
/// races came here with a dozen, to cross the Astral Plane with none and 60% of their HP. Two were kept for the way, and in 29 of 30
/// wins they were water by its end.
async fn drink_healing(g: &mut Game) -> Result<(), Halt> {
    let is = |i: &Item| i.kind == Kind::POT_FULL_HEALING && !i.cursed();
    // Hands that are both cursed to what they hold open no bag.
    match take_out(g, is, u32::MAX).await {
        Ok(_) | Err(Halt::Stopped(_)) => {}
        Err(halt) => return Err(halt),
    }
    let sack = g.state.pack.find(|i| i.kind == Kind::OILSKIN_SACK && !i.cursed());
    if let Some(sack) = sack.and_then(|i| i.letter).filter(|_| g.state.pack.free_hand()) {
        // Dry they are worth more on the Astral Plane.
        if g.state.hero.below(80)
            && let Some(potion) = letter(&g.state, is)
        {
            g.keys(format!(r"q{potion}\e")).await?;
        }
        while let Some(potion) = letter(&g.state, is) {
            g.keys(format!("a{sack}s{potion}")).await?;
            if letter(&g.state, is) == Some(potion) {
                break;
            }
        }
        return Ok(());
    }
    if let Some((letter, count)) = g.state.pack.find(is).and_then(|i| Some((i.letter?, i.count))) {
        g.keys(format!(r"q{letter}\e").repeat(count as usize)).await?;
    }
    Ok(())
}

/// Puts on the amulet of magical breathing, lifting the curse that holds the one worn.
async fn breathe(g: &mut Game) -> Result<(), Halt> {
    land(g).await?;
    uncurse(g).await?;
    wear_amulet(g, Kind::AMULET_OF_MAGICAL_BREATHING).await?;
    if !g.state.pack.wearing(Kind::AMULET_OF_MAGICAL_BREATHING) && prayer_heard(&g.state) {
        // A curse holds the other one on, and a prayer lifts it.
        g.keys(r"#pray\ry").await?;
        wear_amulet(g, Kind::AMULET_OF_MAGICAL_BREATHING).await?;
    }
    Ok(())
}

/// Puts an amulet on in place of the one worn, out of the bag if need be.
async fn wear_amulet(g: &mut Game, kind: Kind) -> Result<(), Halt> {
    if g.state.pack.wearing(kind) || !g.state.pack.holds(kind) {
        return Ok(());
    }
    // Cursed, it works as well.
    let is = |i: &Item| i.kind == kind;
    let new = match letter(&g.state, is) {
        Some(l) => Some(l),
        None => take_out(g, is, 1).await?,
    };
    let Some(new) = new else { return Ok(()) };
    let off = g.state.pack.find(|i| i.on() && i.kind.class() == Class::Amulet);
    match off.map(Item::cursed) {
        Some(true) => Ok(()),
        _ => {
            let off = g.state.pack.amulet_off();
            g.keys(format!(r"{off}P{new}\e")).await
        }
    }
}

/// The altars that may be the hero's own. Whose one is shows only from beside it, and what one copy found there all the others go
/// by.
fn altars(s: &State, t: &Trail) -> Vec<Square> {
    let own = match s.hero.alignment {
        Alignment::Chaotic => -1,
        Alignment::Neutral => 0,
        Alignment::Lawful => 1,
    };
    let Some(level) = s.level() else { return Vec::new() };
    let altars: Vec<Square> = level.squares(Terrain::Altar).collect();
    let mut shared = t.bare.lock().unwrap_or_else(PoisonError::into_inner);
    let mut unshared = BTreeSet::new();
    let others = shared.of(s).unwrap_or(&mut unshared);
    for known in &altars {
        if let Some(whose) = level.cell(*known).altar() {
            others.extend(altars.iter().filter(|a| (*a == known) != (whose == own)));
        }
    }
    altars.into_iter().filter(|a| !others.contains(a)).collect()
}

/// Finds out whose altar the hero stands beside or on, where the map does not say: all three are drawn alike. The game names the god
/// of one she stands on by itself, but for the words that crowd it out, and that of one beside her to a look.
async fn whose(g: &mut Game) -> Result<(), Halt> {
    let at = g.state.hero.at;
    let unknown = |s: &State, a: Square| {
        s.level()
            .is_some_and(|l| l.terrain(a) == Terrain::Altar && l.cell(a).altar().is_none())
    };
    // "high altar to Anhur (chaotic)".
    if unknown(&g.state, at) {
        belongs(g, at, |god| format!("({god})"));
    }
    // An open question would take the look's keys for its answer.
    if g.state.view.prompt.is_some() {
        return Ok(());
    }
    if unknown(&g.state, at) {
        // Blind she feels for it, and for a cockatrice's corpse with bare hands too.
        if !g.state.hero.is(Conditions::BLIND) || g.state.pack.armor(Slot::Gloves).is_some() {
            g.keys(r":\e").await?;
            belongs(g, at, |god| format!("({god})"));
        }
        return Ok(());
    }
    let beside = |(dir, a): (Dir, Square)| {
        let looks = unknown(&g.state, a) && g.state.monster_at(a).is_none();
        looks.then_some((dir, a))
    };
    let Some((dir, a)) = at.around().find_map(beside) else {
        return Ok(());
    };
    g.keys(format!(r";{}.\e", dir.key())).await?;
    belongs(g, a, |god| format!("{god} high altar"));
    Ok(())
}

/// Takes in whose an altar is, where the game's last words on it name the god's side as `words` has it.
fn belongs(g: &mut Game, at: Square, words: impl Fn(&str) -> String) {
    const SIDES: [(&str, i8); 3] = [("chaotic", -1), ("neutral", 0), ("lawful", 1)];
    let view = &g.state.view;
    let says = |side: &str| {
        let mut told = view.messages.iter().chain(&view.here);
        told.any(|m| m.contains("altar") && m.contains(&words(side)))
    };
    if let Some((_, side)) = SIDES.into_iter().find(|(side, _)| says(side)) {
        let place = g.state.hero.place;
        Arc::make_mut(&mut g.state.dungeon).altar(place, at, side);
    }
}

/// To the hero's own altar, and the offering.
async fn astral(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let (mut saved, mut dazzled) = (false, Vec::new());
    // Three copies in four trade the guardian Angel for a crowd that fights itself: of 2,000 in the winning lines of five races 2.6%
    // came to the altar so, and 0.1% without.
    let mut defies = !t.index.is_multiple_of(4) && !g.state.pack.wearing(Kind::RIN_CONFLICT);
    let mut aim: Option<Square> = None;
    let (mut blinks, mut wrung) = (BLINKS, 0);
    loop {
        whose(g).await?;
        // As many copies make for one as for another, two and two, so that those in conflict do not all make for the same.
        let altars = altars(&g.state, t);
        // Blind from its arrival on, it knows nothing of the way the level lies.
        if altars.is_empty() && g.state.hero.is(Conditions::BLIND) {
            t.mark(g, 300).await?;
            sharpen(g).await?;
            continue;
        }
        let next = altars.get(t.index / 2 % altars.len().max(1)).copied();
        let altar = *aim.insert(
            aim.filter(|a| altars.contains(a))
                .or(next)
                .ok_or_else(|| Stop::NoWay("your own altar".to_owned()))?,
        );
        let riders: Vec<Square> = g
            .state
            .view
            .monsters
            .iter()
            .filter(|m| m.rider())
            .map(|m| m.at)
            .collect();
        let ring: Vec<Square> = (0..CELLS)
            .map(Square::of_cell)
            .filter(|s| riders.iter().any(|r| r.dist(*s) <= RING))
            .collect();
        let at = g.state.hero.at;
        // As far as to the hero's own altar, or, while that may be any of them, to all on the average: a game that came only a
        // part of the way must not have gone off to one side.
        let far = |avoid: &[Square]| {
            let reach = Reach::new(g.state.level()?, at, &g.state.way(avoid));
            let costs = altars.iter().map(|a| reach.cost(*a));
            Some(costs.sum::<Option<u32>>()? / altars.len() as u32)
        };
        let round = far(&ring);
        let near = riders.iter().any(|r| r.dist(at) <= RING);
        let left = round.or(far(&[]).map(|c| c + 20)).unwrap_or(300) + if near { 20 } else { 0 };
        t.mark(g, if g.state.ruleset.finds_gear { 5 * left } else { left })
            .await?;
        // An arch-lich teleports here (`teleport.c` `noteleport_level`), and some copy comes down beside an altar: heroes that offered the Amulet
        // within the minute so stood here for five without.
        let nearest = altars.iter().copied().min_by_key(|a| a.dist(at)).unwrap_or(altar);
        let beside = nearest
            .around()
            .map(|(_, s)| s)
            .find(|s| g.state.bare(*s))
            .unwrap_or(nearest);
        if blinks > 0 && at.dist(nearest) > CLOSE && jump::blinks(&g.state) {
            blinks -= 1;
            aim = None;
            let turn = g.state.hero.turn;
            if jump::blink(g, beside).await? || g.state.hero.turn > turn {
                continue;
            }
            blinks = 0;
        }
        // With only an empty wand for that half of them wrest its last charge: of 27 heroes 18 won so within six minutes, and 9 of 27 on foot.
        if t.index.is_multiple_of(2)
            && wrung < WRINGS
            && at.dist(nearest) > CLOSE
            && let Some(wand) = jump::dregs(&g.state)
        {
            wrung += 1;
            if jump::wrest(g, wand, beside).await? {
                (blinks, aim) = (0, None);
            }
            continue;
        }
        let altar = if blinks < BLINKS { *aim.insert(nearest) } else { altar };
        // Beaten out of one body it takes the next at once: in its own, at AC 10, it lives three turns.
        if g.state.hero.form.is_none() && at != altar && change_again(g).await? {
            continue;
        }
        if regain(g, t.idle).await? {
            continue;
        }
        if at == altar && g.state.view.prompt.is_none() && !g.state.hero.is(Conditions::ASTRAY) {
            let amulet = letter(&g.state, |i| i.kind == Kind::AMULET_OF_YENDOR);
            let amulet = amulet.ok_or_else(|| Stop::Lacks("Amulet".to_owned()))?;
            // `m` passes over what lies on the altar.
            g.keys(format!(r"m#offer\r{amulet}")).await?;
            continue;
        }
        if care(g, LOW).await? {
            continue;
        }
        if t.index % 4 != 3
            && let Some(keys) = dazzles(&g.state, &mut dazzled)
        {
            g.keys(keys).await?;
            continue;
        }
        // The hero is helpless for five turns meanwhile, so one copy in four goes without: in conflict 60% came to the altar with
        // it, and 40% without. Once all 32 did it first, beside a tourist it could not see, and died of his Frost Brand
        // alike.
        if !saved && t.index % 8 < 6 && !g.state.pressed(1) {
            saved = true;
            // With no armor half of them are better off with what turns the Angels' bolts away.
            let turns = g.state.swore(Conduct::Nudist) && t.index.is_multiple_of(2);
            wear_amulet(
                g,
                if turns {
                    Kind::AMULET_OF_REFLECTION
                } else {
                    Kind::AMULET_OF_LIFE_SAVING
                },
            )
            .await?;
            continue;
        }
        if defies {
            defies = false;
            rings(g, &[Kind::RIN_FREE_ACTION, Kind::RIN_CONFLICT]).await?;
            continue;
        }
        let avoid = if round.is_some() { &ring[..] } else { &[] };
        let way = Way {
            floats: g.state.hero.floats(),
            avoid,
            ..Way::default()
        };
        if let Some(ray) = strikes_rider(&g.state) {
            g.keys(ray).await?;
            continue;
        }
        advance(g, altar, way, t.idle).await?;
    }
}

/// The keys of a camera's flash at the worst that stands beside the hero, once for each square: an Angel, a Rider, and those two that wait on Earth. Nothing resists it: whoever stands so
/// near is blind for good, and three in four flee (`uhitm.c` `flash_hits_mon`).
fn dazzles(s: &State, dazzled: &mut Vec<(Square, i64)>) -> Option<String> {
    const LASTS: i64 = 12;
    let shown = s.view.prompt.is_none() && !s.view.engulfed && s.hero.form.is_none_or(Form::hands);
    let camera = letter(s, |i| i.kind == Kind::EXPENSIVE_CAMERA).filter(|_| shown && s.swore(Conduct::Nudist))?;
    let turn = s.hero.turn;
    dazzled.retain(|(_, since)| turn - since < LASTS);
    const WAIT: [Species; 2] = [Species::MINOTAUR, Species::ELVEN_MONARCH];
    let worst = |m: &&Monster| m.hostile() && (m.rider() || m.class() == "ANGEL" || m.is(&WAIT));
    let mut near = s.view.monsters.iter().filter(worst).filter(|m| m.at.beside(s.hero.at));
    let at = near.find(|m| dazzled.iter().all(|(at, _)| *at != m.at))?.at;
    dazzled.push((at, turn));
    Some(format!(r"a{camera}{}\e", s.hero.at.toward(at)?.key()))
}

/// Takes a new body for the Astral Plane, for a hero that finds its gear and has one left. Says whether it did.
async fn change_again(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let may = s.ruleset.finds_gear && s.chooses() && s.alters();
    if !may || s.hero.is(Conditions::STUNNED) || s.view.engulfed || s.view.prompt.is_some() {
        return Ok(false);
    }
    shape::turn(g, Form::Lich).await
}

/// The keys of a death ray at Pestilence or Famine, through whoever stands before them. They take 40 HP a turn from whom they reach,
/// and struck dead they lie for twelve turns at the least. From seven bad arrivals 41 plays of 52 won at their first moment with it,
/// and 34 without.
fn strikes_rider(s: &State) -> Option<String> {
    const NEAR: u8 = 4;
    let at = s.hero.at;
    let wand = letter(s, |i| i.kind == Kind::WAN_DEATH && i.spe > 0)?;
    let due = |m: &&Monster| m.rider() && !m.death_proof() && at.dist(m.at) <= NEAR && s.clear_to(m.at);
    let mut dirs = s.view.monsters.iter().filter(due).filter_map(|m| at.toward(m.at));
    // The guard refuses a ray at what it does nothing to, and Death would be healed by it.
    let proof = |d: Dir| {
        let on = |m: &Monster| m.death_proof() && at.toward(m.at) == Some(d) && at.dist(m.at) <= RAY;
        s.view.monsters.iter().any(on)
    };
    let dir = dirs.find(|d| !s.in_line(*d, RAY).1 && !proof(*d))?;
    Some(format!("z{wand}{}", dir.key()))
}
