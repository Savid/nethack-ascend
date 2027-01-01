//! The Sanctum: down into it, across to the high priest's temple, and the Amulet off him.
//!
//! The level is made as the hero first comes to it, so copies that wait before they go down each find another. The first to
//! hold the Amulet is the one the game plays, which draws a good arrival with no rule for what one is.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::conduct::Conduct;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Slot, Species};
use crate::geom::{Branch, CELLS, Place, Square};
use crate::guard::{Refusal, hurt_down};
use crate::legs::stock;
use crate::machine::Step;
use crate::map::route::{Reach, Way};
use crate::map::{Level, Terrain};
use crate::moves::{fit_down, jump, land, put_away, take_out, walk};
use crate::no_wishscum::live::{apart, shifted};
use crate::no_wishscum::{flee, jump as leap, loot, scribe, shape};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{advance, bide, care, holder, letter, lies, lift, opens, rings, strike, vanish};
use crate::scout::{Trail, scout};
use crate::state::foes::RAY;
use crate::state::{Artifact, Bless, Form, Item, State};
use crate::text::Conditions;

const COPIES: usize = 32;
/// Death rays kept for the priest and the Wizard.
const RAYS: u32 = 3;
/// The share of HP a copy drinks under.
const LOW: i32 = 40;

/// Comes to the Amulet from the vibrating square's level or anywhere in the Sanctum.
pub async fn take(g: &mut Game) -> Result<(), Halt> {
    let bottom = g.state.dungeon.bottom(Branch::Gehennom);
    let bottom = bottom.ok_or_else(|| Stop::NoWay("the Sanctum".to_owned()))?;
    // Thrown up after the invocation, it goes back down first.
    let above = Place::new(bottom.branch, bottom.level - 1);
    if g.state.depth() < g.state.dungeon.depth(above) {
        let depth = g.state.dungeon.depth(above);
        return jump(g, depth).await;
    }
    if !g.state.on_level(bottom) {
        unburden(g).await?;
        // Its copies dig, and so does the way up after it.
        if g.state.pack.find(|i| i.kind.digs()).is_none() {
            take_out(g, |i| i.kind.digs(), 1).await?;
        }
        let stairs = g.state.level().and_then(|l| l.way(false));
        if !holds_jump(&g.state) || g.state.hero.floats() {
            let stairs = stairs.ok_or_else(|| Stop::NoWay("the stairs to the Sanctum".to_owned()))?;
            walk(g, stairs.at, "the stairs to the Sanctum").await?;
            if g.state.sallies() {
                return Ok(());
            }
        }
        // The guard lets no copy go down hurt.
        if hurt_down(&g.state) {
            fit_down(g).await?;
        }
    }
    let copies = if g.state.ruleset.finds_gear { 2 * COPIES } else { COPIES };
    scout(g, copies, "sanctum", |g, t| Box::pin(to_amulet(g, t))).await?;
    if stock::asked(&g.state)
        && let Some(wish) = g.state.next_wish()
    {
        // It is the last one of use. A set of copies for one potion more took 0.6 to 1.8 s of a race.
        g.answer(stock::ASKS, format!(r"{wish}\r")).await?;
    }
    Ok(())
}

fn holds_jump(s: &State) -> bool {
    s.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0 && s.pack.ring(Kind::RIN_TELEPORT_CONTROL)
}

/// Leaves the relics, which did their work: the Wizard and the liches come to whoever carries one. He wants the hero's own
/// Quest artifact before any of them, and in the bag he does not see it.
pub async fn unburden(g: &mut Game) -> Result<(), Halt> {
    // A master lich that wants the Book warps beside a hero even in the rock, and calls more there than it can beat.
    if g.state.pressed(3) && !g.state.ruleset.finds_gear {
        return Ok(());
    }
    if g.state.view.prompt.is_some() {
        g.keys(r"\e\e").await?;
    }
    if let Some(artifact) = letter(&g.state, |i| {
        // In the bag it keeps no magic off.
        let wards = g.state.ruleset.finds_gear && i.wards();
        i.artifact == Some(Artifact::Quest) && i.worn.0 == 0 && !g.state.guards(i) && !wards
    }) {
        put_away(g, artifact).await?;
    }
    // The Bell shows the hidden doors on the way to the temple.
    let s = &g.state;
    let rings =
        |i: &Item| s.ruleset.finds_gear && i.kind == Kind::BELL_OF_OPENING && i.spe > 0 && !s.pack.relics().amulet;
    let done = s.pack.items.iter().filter(|i| s.is_done_with(i) && !rings(i));
    for letter in done.filter_map(|i| i.letter).collect::<Vec<_>>() {
        g.keys(format!("d{letter}")).await?;
    }
    Ok(())
}

/// How far the altar is from the hall, over the temple's wall.
const WALL: u8 = 5;
/// How far from the altar the half of it begins.
const ACROSS: u8 = 24;
/// The most wands a copy zaps on its way.
const ZAPS: usize = 6;

/// A copy's whole way, from where the hero stands to the Amulet in its pack.
async fn to_amulet(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let home = t.before.hero.place;
    // The Sanctum is another one each time a hero comes down to it first. One without armor who went a part of the way was among the crowd there for
    // good: of 293 sets of copies made from inside one had the Amulet, and of 30 from above 17.
    t.whole = g.state.swore(Conduct::Nudist) && g.state.dungeon.bottom(Branch::Gehennom) != Some(home);
    /// About what the high priest has to lose, and what the copy that struck him hardest is that much nearer by.
    const FELL: u32 = 110;
    let (mut dressed, mut searched, mut zaps, mut blown, mut dazed) = (false, Vec::new(), 0, 0, false);
    let mut dealt: i32 = 0;
    // The first to lift it is granted a wish.
    while !g.state.pack.relics().amulet && !stock::asked(&g.state) {
        // His death is worth going on from: of 512 copies that all felled him none came away with it, and the hero went on as none of them.
        if g.copy && g.state.ruleset.finds_gear && felled(&g.state) && !felled(&t.before) {
            return Ok(());
        }
        let below = g.state.dungeon.bottom(Branch::Gehennom) == Some(g.state.hero.place);
        let Some(to) = target(&g.state).filter(|_| below) else {
            t.mark(g, u32::MAX >> 8).await?;
            if below || g.state.hero.place != home {
                return Err(Stop::NoWay("the temple".to_owned()).into());
            }
            unseen(g).await?;
            if g.copy && t.index % 4 < 2 && g.state.delves() {
                shape::turn(g, Form::Xorn).await?;
            }
            enter(g, t.index % 2 == 1).await?;
            continue;
        };
        // The temple's door is a secret in one of its four walls, and no map tells where: it is searched for from outside.
        let walls = g.state.level().map_or(Vec::new(), |l| l.places("search"));
        // Half of them go straight through the hall, on the side where no priest stands, and half keep to the rock as far as they can.
        let cross = Way {
            secrets: true,
            bold: t.index % 2 == 1,
            ..g.state.way(&[])
        };
        let reach = g.state.level().map(|l| Reach::new(l, g.state.hero.at, &cross));
        let cost = |q: Square| reach.as_ref().and_then(|r| r.cost(q));
        // The nearest wall first, and none again before the others.
        let times = |w: &Square| searched.iter().filter(|s| *s == w).count();
        let wall = walls.iter().copied().filter(|w| cost(*w).is_some());
        let wall = wall.min_by_key(|w| (times(w), cost(*w))).filter(|_| cost(to).is_none());
        let left = cost(to).or(wall.and_then(cost).map(|c| c + 30));
        // The priest's own fight is worth no less than the way to him. A demon prince that has it warps off hurt and comes back
        // healed: his death is worth the way across the level.
        let last = g.state.legs.holder(Kind::AMULET_OF_YENDOR).map(|h| h.species);
        let fight = match last {
            _ if lies(&g.state).is_some() => 0,
            Some(thief) if thief != Species::HIGH_CLERIC => 150,
            _ => 30,
        };
        // Among the priests HP only go: what counts is how near it comes, by the shortest way.
        let left = if cross.phases {
            away(&g.state).map(|n| 3 * n)
        } else {
            left
        };
        let hale = if g.state.ruleset.finds_gear {
            FELL.saturating_sub(dealt.unsigned_abs())
        } else {
            0
        };
        t.mark(g, left.unwrap_or(500) + fight + hale).await?;
        // A black dragon's breath takes his shield, then his armor, and then him, from some squares off and through whoever stands before him.
        let him = holder(&g.state).filter(|m| m.is(&[Species::HIGH_CLERIC])).map(|m| m.at);
        let deadly = g.copy && g.state.ruleset.finds_gear && g.state.legs.sanctum.entered;
        if let Some(him) = him.filter(|at| deadly && g.state.breath_to(*at).is_some()) {
            if shape::breathe(g, him).await? {
                continue;
            }
            let turns = t.index % 8 < 4 && g.state.energy() >= 2 * shape::BREATH;
            if turns && !t.dressed && shape::burst(g, Form::Dragon).await? {
                continue;
            }
        }
        // Swallowed by a purple worm he is dead at once, and what he carries lies there (`uhitm.c` `gulpum`). It does not take its armor off
        // for that, which took the turns that an arch-lich beside him had.
        let beside = holder(&g.state).is_some_and(|m| m.is(&[Species::HIGH_CLERIC]) && m.at.beside(g.state.hero.at));
        let swallows = beside
            && g.copy
            && g.state.ruleset.finds_gear
            && g.state.legs.sanctum.entered
            && t.index % 8 < 7
            && !t.dressed;
        // With a scroll to charge it that takes three turns, and he lives through as many of a lich's.
        if swallows && g.state.shifter().is_none() && g.state.charges() {
            shape::refill(g).await?;
            if g.state.shifter().is_some() {
                continue;
            }
        }
        // An empty wand has one zap more in it, one time in 121, and beside him it has turns for some.
        let most = if t.index % 8 < 5 { 40 } else { 3 };
        if swallows && (shape::burst(g, Form::Worm).await? || shape::strain(g, Form::Worm, most).await?) {
            continue;
        }
        if g.copy && g.state.ruleset.finds_gear && g.state.legs.sanctum.entered && fells(g, t.index).await? {
            dealt = (dealt + blows(&g.state)).max(0);
            continue;
        }
        let bare = g.state.hero.form.is_none() && g.state.remakes() > 1;
        let again = bare && g.copy && g.state.ruleset.finds_gear && t.index % 4 < 3;
        if again && shape::turn(g, Form::Lich).await? {
            continue;
        }
        // The last charge is the worm that swallows the high priest.
        if g.copy && !dazed && below && t.index % 8 > 5 && g.state.ruleset.finds_gear {
            dazed = shape::daze(g, 1).await?;
            if dazed {
                continue;
            }
        }
        if care(g, LOW).await? {
            continue;
        }
        // The graveyard between the two halves is full to its walls, and no way on foot leads round it. A xorn's goes through the rock and by its
        // far door.
        let s = &g.state;
        let digs = g.copy && below && s.ruleset.finds_gear && t.index % 4 < 2 && !s.legs.sanctum.entered;
        let spare = s.hero.form == Some(Form::Lich) && s.pack.charges(Kind::WAN_POLYMORPH) > 1;
        // Its some 40 HP are worn through before it is across, and its own under them are a blow or two: many died so with six charges left.
        let off = to.dist(s.hero.at);
        let worn = g.copy
            && below
            && s.ruleset.finds_gear
            && s.burrows()
            && s.pack.charges(Kind::WAN_POLYMORPH) > 1
            && s.hero.below([80, 65, 50, 35][t.index / 4 % 4]);
        // In the open it is an arch-lich, with three times the HP, but for the last steps, which lead through the temple's wall.
        let open = !matches!(s.underfoot(), Terrain::Rock | Terrain::Unseen | Terrain::Wall) && off > WALL + 2;
        let body = if open && t.index % 8 < 4 {
            Form::Lich
        } else {
            Form::Xorn
        };
        if digs && spare && off > ACROSS && shape::turn(g, Form::Xorn).await? || worn && shape::remake(g, body).await? {
            continue;
        }
        if g.copy && t.index % 4 < 3 && g.state.ruleset.finds_gear && scribe::soothe(g).await? {
            continue;
        }
        // All that walks there gathers where the hero is to come out of the rock.
        if !t.index.is_multiple_of(4) && flee::scare(g, &mut blown).await? {
            continue;
        }
        // The priests call insects without end, which a ray of sleep stops.
        let hands = g.state.hero.form != Some(Form::Worm);
        let crowd = || g.state.foes_in(2).filter(|m| m.hostile()).count() > 1;
        if g.state.ruleset.finds_gear && t.index % 4 > 1 && hands && zaps < ZAPS && crowd() {
            zaps += 1;
            if flee::zap(g, t.index / 4 + zaps).await? {
                continue;
            }
        }
        // A xorn gets out of the crowd first, into the rock.
        let hurries = !g.state.ruleset.finds_gear && g.state.burrows() && g.state.pressed(1) && t.idle == 0;
        if !dressed && !hurries {
            dressed = true;
            unseen(g).await?;
            rings(g, &[Kind::RIN_CONFLICT, Kind::RIN_FREE_ACTION]).await?;
            continue;
        }
        // The high priest is dead, and the Amulet alone would come along.
        if g.copy && g.state.ruleset.finds_gear && lies(&g.state).is_some() && shape::regain(g).await? {
            continue;
        }
        if g.state.hero.at == to {
            // Bare, or out of the reach of a hero that is held.
            if t.idle > 0 {
                bide(g).await?
            } else {
                lift(g).await?
            }
            continue;
        }
        // Once he is an enemy: at peace, his death is murder.
        let entered = g.state.legs.sanctum.entered;
        // The high priest has 110 HP, and what comes to his help in the turns that takes killed whoever stayed for it.
        let free = g.state.underfoot() == Terrain::Floor && g.state.hero.form == Some(Form::Xorn);
        let body = if t.index % 4 < 2 { Form::Worm } else { Form::Flayer };
        if entered && free && t.index % 4 != 3 && shape::turn(g, body).await? {
            continue;
        }
        // Nothing but the wall is left: an arch-lich stood by it for a hundred turns, and found no door.
        let by_wall = !entered && cost(to).is_none() && to.dist(g.state.hero.at) <= WALL;
        if by_wall && g.state.ruleset.finds_gear && shape::turn(g, Form::Xorn).await? {
            continue;
        }
        // The last rays are for whoever has it: the guard refuses them to anyone else that stands on the way's end.
        let his = holder(&g.state).is_some_and(|m| m.at == to);
        let keep = if his { 0 } else { RAYS };
        let ray = g
            .state
            .death_ray(to, keep)
            .or_else(|| through(&g.state, to).filter(|_| his));
        if let Some(keys) = ray.filter(|_| entered) {
            g.keys(keys).await?;
            continue;
        }
        match wall {
            Some(wall) if wall == g.state.hero.at => {
                searched.push(wall);
                if !opens(g, None).await? {
                    g.play(Request::search(5)).await?;
                }
            }
            _ => advance(g, wall.unwrap_or(to), cross, t.idle).await?,
        }
    }
    Ok(())
}

/// The HP that the last blows took from the high priest, by about what each is worth, less those he gave himself back.
fn blows(s: &State) -> i32 {
    // A lich's touch is five dice of cold, and a Monk's hand is as good.
    const EACH: i32 = 17;
    const HEALS: i32 = 30;
    let of = |m: &&String| m.contains("high priest");
    let told = |f: &dyn Fn(&str) -> bool| s.view.messages.iter().filter(of).filter(|m| f(m)).count() as i32;
    let hits = told(&|m| m.starts_with("You ") && !m.contains("miss"));
    EACH * hits - HEALS * told(&|m| m.contains("looks better"))
}

/// Whether the high priest is dead.
fn felled(s: &State) -> bool {
    s.kills.iter().any(|k| k.species == Species::HIGH_CLERIC)
}

/// Goes for the high priest himself, whoever else stands about: a copy that a flash blinded no longer knew where he was, and one that a devil
/// held struck at the devil till it was dead. Says whether it did something.
async fn fells(g: &mut Game, index: usize) -> Result<bool, Halt> {
    let s = &g.state;
    if s.view.prompt.is_some() || s.view.engulfed || s.burrows() {
        return Ok(false);
    }
    if let Some(horn) = s
        .horn()
        .filter(|_| s.hero.is(Conditions::BLIND) && !index.is_multiple_of(4))
    {
        g.keys(format!("a{horn}")).await?;
        return Ok(true);
    }
    let him = holder(s).filter(|m| m.at.beside(s.hero.at) && index % 4 != 1);
    let Some(dir) = him.and_then(|m| s.hero.at.toward(m.at)) else {
        return Ok(false);
    };
    strike(g, dir, 2).await?;
    Ok(true)
}

/// The keys that send a ray of death through whoever stands before him: it goes on past each (`zap.c` `dobuzz`).
fn through(s: &State, him: Square) -> Option<String> {
    let proof = s.monster_at(him).is_none_or(Monster::death_proof);
    let near = s.hero.at.dist(him) <= RAY && s.clear_to(him) && s.ruleset.finds_gear;
    let dir = s.hero.at.toward(him).filter(|_| near && !proof)?;
    let wand = s.pack.find(|i| i.kind == Kind::WAN_DEATH && i.spe > 0)?;
    Some(format!("z{}{}", wand.letter?, dir.key()))
}

/// The rock from which the least of the hall lies before the altar, where nothing that stands on a floor comes beside a xorn.
pub fn nest(s: &State) -> Option<Square> {
    let altar = target(s)?;
    let way = s.way(&[]);
    let level = s.level()?;
    let (reach, hall) = (Reach::new(level, s.hero.at, &way), Reach::new(level, altar, &way));
    let all = (0..CELLS).map(Square::of_cell);
    let rock = all.filter(|q| q.y > 0 && level.buried(*q) && !level.firm(*q));
    let near = rock.filter_map(|q| Some((reach.cost(q)? + hall.cost(q)?, q)));
    near.min().map(|(_, q)| q)
}

/// Goes through the rock to a square of it.
pub async fn settle(g: &mut Game, nest: Square) -> Result<bool, Halt> {
    scout(g, 2 * COPIES, "the rock by the temple", move |g, t| {
        Box::pin(async move {
            let mut blown = 0;
            while g.state.hero.at != nest {
                let cross = Way {
                    secrets: true,
                    bold: t.idle > 2,
                    ..g.state.way(&[])
                };
                let reach = g.state.level().map(|l| Reach::new(l, g.state.hero.at, &cross));
                let left = reach.and_then(|r| r.cost(nest));
                t.mark(g, left.unwrap_or(500)).await?;
                if mended(g, t.index).await? {
                    continue;
                }
                if g.state.hero.form != Some(Form::Xorn) {
                    return Err(Stop::Hurt.into());
                }
                if t.index.is_multiple_of(4) || !flee::scare(g, &mut blown).await? {
                    advance(g, nest, cross, t.idle).await?;
                }
            }
            Ok(())
        })
    })
    .await
}

/// Goes to a square of the level past whoever stands about it, by copies that fight only who bars the way.
pub async fn hurry(g: &mut Game, to: Square) -> Result<bool, Halt> {
    scout(g, 2 * COPIES, "the stairs down", move |g, t| {
        Box::pin(async move {
            let (place, mut blown) = (g.state.hero.place, 0);
            while g.state.hero.at != to {
                if g.state.hero.place != place {
                    return Err(Stop::Alone.into());
                }
                let cross = Way {
                    secrets: true,
                    ..g.state.way(&[])
                };
                let reach = g.state.level().map(|l| Reach::new(l, g.state.hero.at, &cross));
                let left = reach.and_then(|r| r.cost(to));
                t.mark(g, left.unwrap_or(500)).await?;
                if care(g, LOW).await? || t.index % 4 > 1 && flee::scare(g, &mut blown).await? {
                    continue;
                }
                advance(g, to, cross, t.idle).await?;
            }
            Ok(())
        })
    })
    .await
}

/// Another xorn's body for one that is nearly worn through, or is gone: each zap is as many HP as it had at first.
async fn mended(g: &mut Game, i: usize) -> Result<bool, Halt> {
    let s = &g.state;
    let gone = s.hero.form.is_none();
    let worn = s.hero.form == Some(Form::Xorn) && s.hero.below(if i.is_multiple_of(2) { 50 } else { 30 });
    let able = s.alters() && !s.view.engulfed;
    if !able || !gone && !worn {
        return Ok(false);
    }
    shape::remake(g, Form::Xorn).await
}

/// Some squares between two that the `nth` way goes round.
fn shuns(from: Square, to: Square, nth: usize) -> Vec<Square> {
    const EACH: u64 = 6;
    let (low, high) = (from.x.min(to.x), from.x.max(to.x));
    let (top, deep) = (from.y.min(to.y), from.y.max(to.y));
    let draw = |k: u64| (nth as u64 * EACH + k + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 20;
    let one = |k: u64| {
        let (x, y) = (
            draw(2 * k) % u64::from(high - low + 1),
            draw(2 * k + 1) % u64::from(deep - top + 1),
        );
        Square::new(low + x as u8, top + y as u8)
    };
    let some = (0..EACH).map(one).filter(|q| *q != from && *q != to);
    if nth == 0 { Vec::new() } else { some.collect() }
}

/// Out of the rock and into the temple at one go, by copies alone: a hero that went a step of it at a time stood by the hall's edge till it was
/// dead. Says whether it is there, or has the Amulet.
pub async fn dash(g: &mut Game) -> Result<bool, Halt> {
    // With the crowd calmed one copy in some hundreds comes through, and the calm does not last.
    let sets = if g.state.foes_in(5).count() < 7 { 4 } else { 2 };
    const COPIES: usize = 64;
    /// The steps from the altar that are the temple's floor.
    const FLOOR: u8 = 3;
    const MOVES: usize = 60;
    /// The most rays of sleep.
    const LULLS: usize = 12;
    let mut ends: Vec<(u8, bool, i32, usize, usize)> = Vec::new();
    let mut fates: BTreeMap<String, u32> = BTreeMap::new();
    let mut came = 0;
    let mut judge = |t: &Tried<bool>| {
        let s = &t.state;
        came += u32::from(s.legs.sanctum.entered);
        let fate = match &t.out {
            _ if t.died() => {
                let told = s.view.messages.iter().rev().find(|m| !m.contains("You die"));
                told.cloned().unwrap_or_default()
            }
            Ok(there) => format!("{there} {:?}", s.view.prompt),
            Err(halt) => format!("{halt:?}"),
        };
        *fates.entry(fate.chars().take(90).collect()).or_default() += 1;
        let off = target(s).map_or(u8::MAX, |to| to.dist(s.hero.at));
        ends.push((
            off,
            s.legs.sanctum.entered,
            if t.died() { 0 } else { s.hero.hp },
            s.foes_in(5).filter(|m| m.still).count(),
            s.foes_in(5).count(),
        ));
        match t.out {
            Ok(true) if s.pack.relics().amulet || stock::asked(s) => Verdict::Take,
            // Whoever came in with no charge left died there in its own body, by the insects.
            Ok(true) if !t.died() => Verdict::Worth(i64::from(s.hero.hp) + 40 * i64::from(s.remakes().min(3))),
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in 0..sets {
        let set = g.copies_from(n * COPIES, COPIES, "a dash", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                // In the rock other dice cost a turn each, and each turn brings more of them back that are not calm. So copies part by the
                // turns they wait, a few, by what they do in those, and by the way they take.
                shifted(c, i % 8).await?;
                for _ in 0..i / 8 % 4 {
                    let horn = letter(&c.state, |i| i.kind == Kind::UNICORN_HORN);
                    c.keys(horn.map_or("s".to_owned(), |l| format!("a{l}"))).await?;
                }
                let shunned: Vec<Square> = target(&c.state).map_or(Vec::new(), |to| shuns(c.state.hero.at, to, i / 32));
                let (mut blown, mut idle, mut zaps, mut lulls) = (0, 0, 0, 0);
                // What waits for it at the rock's edge flees first.
                if i % 4 > 0 && flee::blow(c, false).await? {
                    blown = c.state.hero.turn;
                }
                for _ in 0..MOVES {
                    let s = &c.state;
                    if s.pack.relics().amulet || stock::asked(s) {
                        return Ok(true);
                    }
                    if shape::asked(c).await? {
                        continue;
                    }
                    let s = &c.state;
                    let Some(to) = target(s) else { break };
                    let floor = s.underfoot() != Terrain::Wall && s.hero.at.dist(to) <= FLOOR;
                    if s.legs.sanctum.entered && floor && !s.hero.below(20) {
                        return Ok(true);
                    }
                    if scribe::soothe(c).await? || mended(c, i).await? {
                        continue;
                    }
                    // One ray fells him, and whoever holds the way to him.
                    let s = &c.state;
                    let him = s.legs.sanctum.entered && holder(s).is_some_and(|m| m.at == to);
                    if let Some(keys) = through(s, to).filter(|_| him && !s.burrows()) {
                        c.keys(keys).await?;
                        continue;
                    }
                    if !i.is_multiple_of(8) && lulls < LULLS && flee::lull(c, i / 8 + lulls).await? {
                        lulls += 1;
                        continue;
                    }
                    if i % 4 > 0 && flee::scare(c, &mut blown).await? {
                        continue;
                    }
                    let crowd = c.state.foes_in(2).filter(|m| m.hostile()).count() > 1;
                    if i % 4 > 1 && crowd && zaps < ZAPS {
                        zaps += 1;
                        if flee::zap(c, i / 4 + zaps).await? {
                            continue;
                        }
                    }
                    let cross = Way {
                        secrets: true,
                        bold: true,
                        ..c.state.way(if idle == 0 { &shunned } else { &[] })
                    };
                    let turn = c.state.hero.turn;
                    advance(c, to, cross, idle).await?;
                    idle = if c.state.hero.turn > turn { 0 } else { idle + 1 };
                }
                Ok(false)
            })
        });
        if set.better(&mut best, &mut judge).await || best.is_some() {
            break;
        }
    }
    ends.sort_unstable();
    ends.truncate(6);
    let went = best.is_some();
    if let Some((_, best)) = best {
        g.replay(best.log).await?;
    }
    tracing::info!(went, came, ?ends, ?fates, hp = g.state.hero.hp, "a dash for the temple");
    Ok(went)
}

/// Teleports to the high priest's temple, or with the Amulet to the stairs up and up them, as an arch-lich ([`leap::land`]). Says whether it did.
pub async fn blink(g: &mut Game) -> Result<bool, Halt> {
    /// The steps from the stairs that it walks.
    const NEAR: u8 = 6;
    let s = &g.state;
    let below = s.ruleset.finds_gear && s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    if !below {
        return Ok(false);
    }
    if s.pack.relics().amulet {
        let up = s.level().and_then(Level::up);
        return match up {
            Some(up) => leap::land(g, up, move |s| s.hero.at.dist(up) <= NEAR, true).await,
            None => Ok(false),
        };
    }
    match target(s) {
        Some(to) if !inside(s) => leap::land(g, to, inside, false).await,
        _ => Ok(false),
    }
}

/// The squares of the high priest's temple along its walls, where it stands in there and knows of no door. That is a hidden one, in any of the four
/// walls (`sanctum.lua`).
fn shut_in(s: &State) -> Option<Vec<Square>> {
    /// Its floor is seven squares by four.
    const FLOOR: usize = 28;
    let level = s.level()?;
    let by_altar = level.places("altar").iter().any(|a| a.dist(s.hero.at) <= FAR);
    let reach = Reach::new(level, s.hero.at, &s.way(&[]));
    let inside: Vec<Square> = (level.squares(Terrain::Floor))
        .filter(|q| *q == s.hero.at || reach.cost(*q).is_some())
        .collect();
    let by = |q: &Square, is: fn(Terrain) -> bool| q.around().any(|(_, o)| is(level.terrain(o)));
    let door = inside.iter().any(|q| by(q, |t| matches!(t, Terrain::Door(_))));
    let shut = by_altar && !door && !inside.is_empty() && inside.len() <= FLOOR;
    shut.then(|| inside.into_iter().filter(|q| by(q, |t| t == Terrain::Wall)).collect())
}

/// How far from its altar the temple reaches.
const FAR: u8 = 4;

/// Finds the temple's hidden door from inside, for one with the Amulet that has no body to go through the wall in: by a wand or the Bell, which show
/// all that is near, or else by copies that search along the walls. A Ranger looked for the stairs up in there for 240 s. Says whether it did something.
pub async fn unshut(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 36;
    /// One search in seven finds what is beside it.
    const ROUNDS: usize = 5;
    const TURNS: u16 = 10;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if g.copy || !shown || !s.ruleset.finds_gear || s.burrows() || s.alters() {
        return Ok(false);
    }
    let Some(walls) = shut_in(s).filter(|w| !w.is_empty()) else {
        return Ok(false);
    };
    if opens(g, None).await? {
        tracing::info!(found = shut_in(&g.state).is_none(), said = ?g.state.view.messages, "a look for the temple's door");
        return Ok(true);
    }
    let set = g.copies(COPIES, "the temple's door", move |i, c| {
        // Neighbours in the list see much the same wall.
        let to = walls[i * 5 % walls.len()];
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if c.state.hero.at != to {
                walk(c, to, "the temple's wall").await?;
            }
            for _ in 0..ROUNDS {
                if shut_in(&c.state).is_none() {
                    return Ok(true);
                }
                c.play(Request::search(TURNS)).await?;
            }
            Ok(shut_in(&c.state).is_none())
        })
    });
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() && t.state.pack.relics().amulet => Verdict::Worth(t.state.hero.hp.into()),
        _ => Verdict::Never,
    };
    let best = set.within(Duration::from_secs(5)).best(judge).await;
    tracing::info!(found = best.is_some(), text = %g.state.progress().summary, "a search for the temple's door");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    Ok(true)
}

/// Has the Amulet from the stairs above, by copies that go down first, each to a Sanctum of its own ([`leads`](crate::guard::leads)), and see it
/// through: teleport to the temple as an arch-lich, or get there on foot, and take it off the high priest. All or nothing, so the hero stands above
/// till one of them did. Says whether it did.
pub async fn lead(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 6;
    const COPIES: usize = 64;
    /// How often a copy teleports, as long as what it does so by lasts.
    const BLINKS: usize = 6;
    /// The zaps of an empty wand.
    const WRINGS: usize = 24;
    /// The sets more for a hero of its own body that would come out with few HP, or with no hands to put its armor on: then no copy takes such a body.
    const DRESSED: usize = 2;
    let s = &g.state;
    let above = s.dungeon.vibrating() == Some(s.hero.place) && s.underfoot() == Terrain::Stairs;
    // The level that it has been on is made no more.
    let new = s
        .dungeon
        .bottom(Branch::Gehennom)
        .is_some_and(|p| s.dungeon.level(p).is_none());
    if g.copy || !s.ruleset.finds_gear || !s.invoked() || s.pack.relics().amulet || !above || !new {
        return Ok(false);
    }
    let mut fates: BTreeMap<String, u32> = BTreeMap::new();
    let says = s.ruleset.own_body && s.pack.ring(Kind::RIN_POLYMORPH_CONTROL);
    // One of its own body goes up in its suit, which a worm's and a dragon's body burst. So its copies go down with that in the pack: all where nobody is
    // near, every other one where somebody is, and none with a foe beside it, as most suits take five turns.
    let handless = |s: &State| s.hero.form.is_some_and(|f| !f.hands());
    let suit = s.pack.armor(Slot::Suit).filter(|_| s.ruleset.own_body);
    let suit = suit.map(|i| (i.id, i64::from(i.ac())));
    let brings = move |s: &State| suit.is_some_and(|(id, _)| s.pack.items.iter().any(|i| i.id == id));
    let (strips, calm) = (s.lays_suit_by(), !s.pressed(3));
    // Those of a life before count for a win and not for this set.
    let jumped = s.found.crossed + s.found.strayed;
    let mut judge = |t: &Tried<Option<Step>>| {
        let s = &t.state;
        let lifts = matches!(t.out, Ok(Some(_))) || s.pack.relics().amulet || stock::asked(s);
        let off = target(s).map_or(u8::MAX, |to| to.dist(s.hero.at));
        let end = match &t.out {
            _ if t.died() => "died",
            _ if lifts => "lifts",
            Ok(_) => "stands",
            Err(halt) => &format!("{halt:?}").chars().take(50).collect::<String>(),
        };
        let jumps = (s.found.crossed + s.found.strayed).saturating_sub(jumped);
        let end = format!(
            "{end} jumps {} in {} {} as {:?}{}",
            jumps.min(3),
            s.legs.sanctum.entered,
            if off < 5 {
                "near"
            } else if off < 27 {
                "half"
            } else {
                "far"
            },
            s.hero.form,
            // One that was a worm in between is a lich again by then, and its suit is gone all the same.
            if lifts && brings(s) { " with its suit" } else { "" }
        );
        *fates.entry(end).or_default() += 1;
        if t.died() || !lifts {
            return Verdict::Never;
        }
        // Without that ring a hero of its own body has no other one in need: a Caveman lost his there, and climbed for 465 s with five charges unused.
        let ring = if says && !s.pack.ring(Kind::RIN_POLYMORPH_CONTROL) {
            300
        } else {
            0
        };
        if s.ruleset.own_body {
            return Verdict::Worth(climbs(s, suit.filter(|_| brings(s)).map_or(0, |(_, ac)| ac)) - ring);
        }
        // What light armor it leaves on the floor there nobody fetches.
        let light = shape::PIECE * loot::light(s);
        Verdict::Worth(i64::from(s.hero.hp) + 40 * i64::from(s.pack.charges(Kind::WAN_POLYMORPH).min(5)) + light)
    };
    let mut best: Option<(i64, Tried<Option<Step>>)> = None;
    let (began, mut sets, mut more) = (g.clock.now(), 0, 0);
    // Those that may come to the temple by a jump are worth more tries: each set is a chance of its own, and none costs the hero anything.
    let jumps = g.state.leaps_as_lich();
    let most = if jumps { 2 * SETS } else { SETS };
    for n in 0..most + DRESSED {
        let dressed = best.as_ref().is_some_and(|(_, t)| handless(&t.state));
        if best.is_none() && n == most {
            break;
        }
        sets += 1;
        let set = g.copies_from(n * COPIES, COPIES, "down first", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                let holds = c.state.pack.holds(Kind::WAN_TELEPORTATION) || c.state.pack.holds(Kind::SCR_TELEPORTATION);
                let rich = c.state.pack.charges(Kind::WAN_POLYMORPH) > 2;
                if (holds || rich) && c.state.hero.form != Some(Form::Lich) {
                    shape::turn(c, Form::Lich).await?;
                }
                if strips && !dressed && (calm || i.is_multiple_of(2)) {
                    shape::undress(c).await?;
                }
                // With that ring it says where each jump goes, and the ring of polymorph makes room for it. Down there each turn is a blow. With nothing to
                // jump by that one stays on: the Wizard curses what is worn when it comes up.
                if holds && c.state.pack.ring(Kind::RIN_TELEPORT_CONTROL) {
                    rings(c, &[Kind::RIN_POLYMORPH_CONTROL, Kind::RIN_TELEPORT_CONTROL]).await?;
                }
                enter(c, false).await?;
                // An empty wand has a last charge one time in 121, and each copy has some turns before the crowd at the stairs is too much.
                let (mut blinks, mut wrung) = (0, 0);
                while let Some(to) = target(&c.state).filter(|_| !inside(&c.state)) {
                    let to = landing(&c.state, to, i + blinks);
                    if blinks < BLINKS && leap::blink(c, to).await? {
                        blinks += 1;
                        continue;
                    }
                    blinks = BLINKS;
                    let Some(wand) = leap::dregs(&c.state).filter(|_| wrung < WRINGS && i % 8 < 7) else {
                        break;
                    };
                    wrung += 1;
                    if leap::wrest(c, wand, to).await? {
                        break;
                    }
                }
                // Once for the high priest's death, and once more for what he leaves.
                for _ in 0..2 {
                    let mut t = Trail::of(c, i);
                    // 499 of 768 of a Wizard's gave up there with 4 HP in 10 left.
                    t.rash = true;
                    t.dressed = dressed;
                    match to_amulet(c, &mut t).await {
                        // A scroll read in a daze stops it as well: a Knight's copy came to a new level that way, was taken to have the Amulet, and he
                        // read himself out of Gehennom by it, with nothing left to come back by.
                        Err(Halt::Refused(Refusal::Fishes)) if c.lifts => return Ok(c.brink.take()),
                        went => went?,
                    }
                }
                Ok(None)
            })
        });
        if set.better(&mut best, &mut judge).await {
            break;
        }
        match &best {
            Some((_, t))
                if t.state.ruleset.own_body && (handless(&t.state) || t.state.hero.hp < FIT) && more < DRESSED =>
            {
                more += 1;
            }
            Some(_) => break,
            None => {}
        }
    }
    let went = best.is_some();
    if let Some((_, best)) = best {
        let mut log = best.log;
        log.extend(best.out.ok().flatten());
        g.replay(log).await?;
    }
    let took = g.clock.now().saturating_sub(began);
    tracing::info!(went, sets, more, on = loot::light_on(&g.state), ?took, ?fates, led = g.state.found.led, hp = g.state.hero.hp, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), foes = %g.state.about(), text = %g.state.progress().summary, "down first");
    Ok(went)
}

/// The HP from which on gear brings whoever has the Amulet any further.
const FIT: i32 = 40;

/// How good a place a hero of its own body begins its way up from, as it has the Amulet: what it wears and its hands help who lives to use them. `suit` is
/// the AC of the one that it carries out.
///
/// From 40 such saves heroes came up 13 levels with a charge left, as far as their games went, and 6 with none; with a charge and fewer than 40 HP 11. By
/// the levels that lives climbed within a minute of 155 saves on the three lowest levels: with fewer than 10 HP 0.4, than 20 1.7, than 40 2.6, than 70 3.0,
/// and 5.5 with more. With a charge and 40 HP a suit brought 8.2 in place of 2.9, and nothing where either lacked. A charge wants hands to be zapped: 4.5
/// with such and 2.7 without, and with none they were no gain.
pub fn climbs(s: &State, suit: i64) -> i64 {
    const WHOLE: i64 = 100;
    let hp = i64::from(s.hero.hp);
    let charges = i64::from(s.pack.charges(Kind::WAN_POLYMORPH).min(5));
    let hands = charges > 0 && s.hero.form.is_none_or(Form::hands);
    let gear = 10 * suit + 5 * (loot::light(s) + loot::light_on(s));
    let gear = if charges > 0 && s.hero.hp >= FIT {
        gear
    } else {
        gear / 5
    };
    hp.min(WHOLE) + (hp - WHOLE).max(0) / 2 + 80 * charges.min(1) + 20 * charges + if hands { 50 } else { 0 } + gear
}

/// Where the `n`th jump to a square goes that somebody is likely to stand on: beside it. The level is made with a devil on the altar itself, and whoever
/// says a square that is taken lands anywhere (`sanctum.lua`, `teleport.c` `scrolltele`). Of heroes with a ring of teleport control one copy in thirty
/// came into the temple by its first jump, as many as without it, and one in three by a third, when the devil had gone.
pub fn landing(s: &State, to: Square, n: usize) -> Square {
    let level = s.level();
    let free = |q: &Square| {
        let shut = level.is_some_and(|l| matches!(l.terrain(*q), Terrain::Wall | Terrain::Rock));
        !shut && s.monster_at(*q).is_none()
    };
    if lies(s) == Some(to) && free(&to) {
        return to;
    }
    let beside: Vec<Square> = to.around().map(|(_, q)| q).filter(free).collect();
    beside.get(n % beside.len().max(1)).copied().unwrap_or(to)
}

/// Whether it is in his temple, or by the wall of it.
pub fn inside(s: &State) -> bool {
    s.legs.sanctum.entered && target(s).is_some_and(|to| to.dist(s.hero.at) <= FAR)
}

/// Has the Amulet off the high priest, from inside of his temple: all or nothing, by copies that see it through. Says whether it did.
pub async fn seize(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 8;
    const COPIES: usize = 64;
    let mut fates: BTreeMap<String, u32> = BTreeMap::new();
    let mut judge = |t: &Tried<Option<Step>>| {
        let s = &t.state;
        let told = s.view.messages.iter().rev().find(|m| !m.contains("You die"));
        let told = told.map_or(String::new(), |m| m.chars().take(60).collect());
        let end = match &t.out {
            _ if t.died() => format!("died {:?} {} {told}", s.hero.form, felled(s)),
            Ok(lift) => if lift.is_some() { "lifts" } else { "there" }.to_owned(),
            Err(halt) => format!("{halt:?}").chars().take(80).collect(),
        };
        *fates.entry(end).or_default() += 1;
        match t.out {
            Ok(ref lift) if !t.died() => {
                // One without hands is shut in there till its body ends, for hundreds of turns.
                let hands = if s.hero.form.is_none_or(Form::hands) { 100 } else { 0 };
                let has = if s.pack.relics().amulet || lift.is_some() {
                    1000
                } else {
                    0
                };
                if has > 0 && s.ruleset.own_body {
                    let suits = |i: &&Item| i.slot() == Some(Slot::Suit);
                    let suit = s.pack.items.iter().filter(suits).map(|i| i64::from(i.ac())).max();
                    return Verdict::Worth(has + climbs(s, suit.unwrap_or(0)));
                }
                Verdict::Worth(i64::from(s.hero.hp) + hands + has + shape::PIECE * loot::light(s))
            }
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "the high priest", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                apart(c, i).await?;
                let mut t = Trail::of(c, i);
                match to_amulet(c, &mut t).await {
                    // It lifts the Amulet, which is the game's own to do: sets of copies in which a hundred did so were taken for lost.
                    Err(Halt::Refused(Refusal::Fishes)) if c.lifts => Ok(c.brink.take()),
                    went => went.map(|()| None),
                }
            })
        });
        set.better(&mut best, &mut judge).await;
        if best.as_ref().is_some_and(|(worth, _)| *worth > 1000 || n > 0) {
            break;
        }
    }
    let went = best.is_some();
    if let Some((_, best)) = best {
        let mut log = best.log;
        log.extend(best.out.ok().flatten());
        g.replay(log).await?;
    }
    tracing::info!(went, ?fates, hp = g.state.hero.hp, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), fills = g.state.charges(), felled = felled(&g.state), foes = %g.state.about(), "at the high priest");
    Ok(went)
}

/// Drinks a potion of invisibility where another is left for the Planes: one does not last so long.
async fn unseen(g: &mut Game) -> Result<(), Halt> {
    if g.state.pack.count(Kind::POT_INVISIBILITY) > 1 {
        vanish(g).await?;
    }
    Ok(())
}

/// Down to the Sanctum: by its stairs, or by a jump, which lands nearer the temple.
async fn enter(g: &mut Game, by_jump: bool) -> Result<(), Halt> {
    let depth = g.state.depth() + 1;
    if by_jump && holds_jump(&g.state) || g.state.underfoot() != Terrain::Stairs {
        return jump(g, depth).await;
    }
    land(g).await?;
    g.keys(">").await
}

/// How far it is to where the hero goes, by the shortest way.
pub fn away(s: &State) -> Option<u32> {
    let way = Way {
        bold: true,
        ..s.way(&[])
    };
    Reach::new(s.level()?, s.hero.at, &way).cost(target(s)?)
}

/// Where the hero goes: the Amulet where it lies, whoever carries it, or the high priest's altar.
fn target(s: &State) -> Option<Square> {
    let fair = |m: &&Monster| s.legs.sanctum.entered || !m.is(&[Species::HIGH_CLERIC]);
    let held = || holder(s).filter(fair).map(|m| m.at);
    // However the level is turned the temple lies farthest from the stairs up. One hero that knew them went for the nearest square its
    // altar might be at, among the graves, and waited there for a priest who was 36 squares off.
    let ups = s.level().and_then(Level::up).filter(|_| s.ruleset.finds_gear);
    let across = |a: &Square| ups.map(|up| (a.x.abs_diff(up.x), a.y.abs_diff(up.y)));
    let far = || {
        let all = s.level()?.places("altar").into_iter().filter(|_| ups.is_some());
        all.max_by_key(across)
    };
    lies(s)
        .or_else(held)
        .or_else(far)
        // Until she has seen enough to tell which way the level lies, the nearest of the squares it may be at.
        .or_else(|| s.level()?.places("altar").into_iter().min_by_key(|a| a.dist(s.hero.at)))
}
