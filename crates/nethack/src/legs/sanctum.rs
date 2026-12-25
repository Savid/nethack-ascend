//! The Sanctum: down into it, across to the high priest's temple, and the Amulet off him.
//!
//! The level is made as the hero first comes to it, so copies that wait before they go down each find another. The first to
//! hold the Amulet is the one the game plays, which draws a good arrival with no rule for what one is.

use crate::data::{Kind, Species};
use crate::geom::{Branch, Place, Square};
use crate::guard::hurt_down;
use crate::legs::stock;
use crate::map::route::{Reach, Way};
use crate::map::{Level, Terrain};
use crate::moves::{fit_down, jump, land, put_away, take_out, walk};
use crate::no_wishscum::{flee, shape};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{advance, bide, care, holder, letter, lies, lift, rings, vanish};
use crate::scout::{Trail, scout};
use crate::state::{Artifact, Bless, Form, State};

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
    if let Some(artifact) = letter(&g.state, |i| i.artifact == Some(Artifact::Quest) && i.worn.0 == 0) {
        put_away(g, artifact).await?;
    }
    const DONE: [Kind; 3] = [
        Kind::SPE_BOOK_OF_THE_DEAD,
        Kind::CANDELABRUM_OF_INVOCATION,
        Kind::BELL_OF_OPENING,
    ];
    for kind in DONE {
        if let Some(relic) = letter(&g.state, |i| i.kind == kind) {
            g.keys(format!("d{relic}")).await?;
        }
    }
    Ok(())
}

/// The most wands a copy zaps on its way.
const ZAPS: usize = 6;

/// A copy's whole way, from where the hero stands to the Amulet in its pack.
async fn to_amulet(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let home = t.before.hero.place;
    let (mut dressed, mut searched, mut zaps, mut blown) = (false, Vec::new(), 0, 0);
    // The first to lift it is granted a wish.
    while !g.state.pack.relics().amulet && !stock::asked(&g.state) {
        let below = g.state.dungeon.bottom(Branch::Gehennom) == Some(g.state.hero.place);
        let Some(to) = target(&g.state).filter(|_| below) else {
            t.mark(g, u32::MAX >> 8).await?;
            if below || g.state.hero.place != home {
                return Err(Stop::NoWay("the temple".to_owned()).into());
            }
            unseen(g).await?;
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
        t.mark(g, left.unwrap_or(500) + fight).await?;
        if care(g, LOW).await? {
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
        if !dressed {
            dressed = true;
            unseen(g).await?;
            rings(g, &[Kind::RIN_CONFLICT, Kind::RIN_FREE_ACTION]).await?;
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
        // The last rays are for whoever has it: the guard refuses them to anyone else that stands on the way's end.
        let his = holder(&g.state).is_some_and(|m| m.at == to);
        let keep = if his { 0 } else { RAYS };
        if let Some(keys) = g.state.death_ray(to, keep).filter(|_| entered) {
            g.keys(keys).await?;
            continue;
        }
        match wall {
            Some(wall) if wall == g.state.hero.at => {
                searched.push(wall);
                g.play(Request::search(5)).await?;
            }
            _ => advance(g, wall.unwrap_or(to), cross, t.idle).await?,
        }
    }
    Ok(())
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
