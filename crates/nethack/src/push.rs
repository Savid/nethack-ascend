//! Through a crowd: a few steps a request along the shortest way, and blows only at what stands on it. What stands beside
//! it is left behind, not beaten.

use std::sync::Arc;

use futures::FutureExt;
use futures::future::BoxFuture;

use crate::conduct::{Conduct, body};
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, Dir, Spot, Square};
use crate::legs::fit::{Chore, dress};
use crate::legs::planes::EARTH;
use crate::look::toward;
use crate::map::route::{Way, drowns, route};
use crate::map::{Door, Level, Terrain};
use crate::moves::{beside, drink_letter, eat, heal, land, pick_up, put_away, take_out, tried_door, walk};
use crate::no_wishscum::shape;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::proto::request::WAIT;
use crate::state::{Bless, Deed, Form, Item, State, Worn};
use crate::text::{Conditions, Hunger, Load};

/// Steps of one request with something near, and with nothing.
const STRIDE: usize = 4;
/// Squares from Water's portal within which each step is aimed anew.
const DRIFT: u8 = 3;
const RUN: usize = 12;
/// The squares worth walking further round something that stands in the way.
const ROUND: usize = 4;
const WIZARD: Species = Species::WIZARD_OF_YENDOR;

/// Has a hidden door of the Sanctum show: a wand of striking breaks it down from any distance (`lock.c` `doorlock`), and a
/// ring of the Bell finds all that are in reach, as a wand of secret door detection does. A search takes seven turns on
/// the average, and most visits ended by the first three of those doors, among whoever had come along. Says whether it
/// tried.
pub async fn opens(g: &mut Game, dir: Option<Dir>) -> Result<bool, Halt> {
    let s = &g.state;
    let below = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    let able = s.ruleset.finds_gear && below && s.hero.form.is_none_or(Form::hands) && !s.view.engulfed;
    let left = |i: &&Item| i.spe != 0 && !s.found.dull.contains(&i.id);
    let find = |k: Kind| s.pack.items.iter().filter(left).find(|i| i.kind == k);
    let wand = find(Kind::WAN_OPENING).or_else(|| find(Kind::WAN_STRIKING));
    let bell = find(Kind::BELL_OF_OPENING).filter(|i| !i.cursed());
    let shows = find(Kind::WAN_SECRET_DOOR_DETECTION);
    let (tool, keys) = match (dir, wand, shows, bell) {
        (Some(dir), Some(w), _, _) => (w, w.letter.map(|l| format!("z{l}{}", dir.key()))),
        (_, _, Some(w), _) => (w, w.letter.map(|l| format!("z{l}"))),
        (_, _, _, Some(b)) => (b, b.letter.map(|l| format!("a{l}"))),
        _ => return Ok(false),
    };
    let id = tool.id;
    let Some(keys) = keys.filter(|_| able) else {
        return Ok(false);
    };
    g.keys(keys).await?;
    if g.state.view.messages.iter().any(|m| m.contains("othing happens")) {
        g.state.found.dull.insert(id);
    }
    Ok(true)
}

/// Questions no step answers: a `y` that steps north-west would be a yes.
fn walk_keys(keys: String) -> Request {
    Request::Send {
        keys,
        repeat: None,
        guard: vec!["Really".to_owned(), "into that".to_owned(), "do you wish".to_owned()],
        at: Vec::new(),
    }
}

/// Sees to what stops any step: a question, an engulfer, a spinning head, HP, hunger. Says whether it took a move.
pub async fn care(g: &mut Game, low: i32) -> Result<bool, Halt> {
    /// Without armor a crowd takes half of her HP in a turn or two, and she has the potions.
    const BARE: i32 = 60;
    if shape::asked(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    if s.view.prompt.is_some() || s.view.status.is_none() || s.ruleset.finds_gear && !s.view.menu().is_empty() {
        g.keys(r"\e\e").await?;
        return Ok(true);
    }
    if g.copy && s.wanes() {
        return shape::flitted(g).await.map(|()| true);
    }
    let low = if s.swore(Conduct::Nudist) { low.max(BARE) } else { low };
    if s.hero.below(low) && ready(heal(g).await)? {
        return Ok(true);
    }
    if g.state.pinned() {
        unburden(g).await?;
        return Ok(true);
    }
    if body::ready(g).await? {
        return Ok(true);
    }
    // A step onto what nobody sees is a blow at it with the pick it dug with. Earth alone is dug on.
    if g.state.lays_down().is_some() && g.state.in_branch(Branch::Planes) && g.state.depth() != EARTH {
        if g.state.pack.wielded().is_some_and(Item::cursed) {
            // It clings to her hand, and every blow would be one with it.
            if g.state.pack.all().any(lifts) && !g.state.hero.is(Conditions::ASTRAY) {
                lift_curses(g).await?;
                return Ok(true);
            }
        } else {
            g.keys("w-").await?;
            return Ok(true);
        }
    }
    if g.state.view.engulfed {
        // Swallowed again and again over Air, she fainted for want of food in what held her.
        let starves = g.state.swore(Conduct::Nudist) && g.state.hero.hunger >= Hunger::Weak;
        if !(starves && fed(eat(g).await)?) {
            break_out(g, low).await?;
        }
        return Ok(true);
    }
    // What holds the hero lets it neither walk nor reach the floor until it is dead.
    let s = &g.state;
    if let Some(dir) = s.around.holder().and_then(|at| s.hero.at.toward(at)) {
        strike(g, dir, 4).await?;
        return Ok(true);
    }
    let s = &g.state;
    const HEAD: Conditions = Conditions(Conditions::ASTRAY.0 | Conditions::SICK.0);
    // A blind hero walks on, unless it must see what holds it.
    let held = || s.view.messages.iter().any(|m| m.contains("cannot escape from it"));
    if (s.hero.is(HEAD) || s.hero.is(Conditions::BLIND) && held())
        && let Some(horn) = g.state.horn()
    {
        g.keys(format!("a{horn}")).await?;
        return Ok(true);
    }
    // Left alone an illness kills, and a hero with an amulet of life saving pays that for it.
    if g.state.hero.is(Conditions::SICK) && ready(heal(g).await)? {
        return Ok(true);
    }
    if dress(g).await? {
        return Ok(true);
    }
    // A faint among thieves costs the Amulet.
    let hungry = match g.state.hero.hunger {
        Hunger::Weak | Hunger::Fainting => true,
        Hunger::Hungry => !g.state.pressed(1),
        _ => false,
    };
    if !hungry {
        return Ok(false);
    }
    fed(eat(g).await)
}

/// Whether it ate. What it lacked for that is no reason to stand still.
fn fed(done: Result<bool, Halt>) -> Result<bool, Halt> {
    match done {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => Ok(false),
        done => done,
    }
}

/// Out of what has swallowed the hero: by one zap, where a purple worm digests it in a few turns, as it did 62 copies of 64, set
/// after set. What that leaves it inside of is fought.
async fn break_out(g: &mut Game, low: i32) -> Result<(), Halt> {
    const BLOWS: usize = 8;
    let s = &g.state;
    let zap = |k| letter(s, |i| i.kind == k && i.spe > 0);
    // Teleportation takes the hero along with it, but on a level where nobody teleports, where it only lets go. Digging opens
    // nothing in a vortex or an air elemental, and the Quest's guard refuses it.
    let bottom = s.dungeon.bottom(Branch::Gehennom);
    let stays = s.in_branch(Branch::Planes) || bottom == Some(s.hero.place);
    let sends = zap(Kind::WAN_TELEPORTATION).filter(|_| stays);
    let digs = || zap(Kind::WAN_DIGGING).filter(|_| !s.in_branch(Branch::Quest));
    // Death takes an elemental, but no vortex. The last charges are for who stands on the Astral Plane.
    const RAYS: u32 = 5;
    const AGAIN: i64 = 40;
    let bare = s.swore(Conduct::Nudist) && s.in_branch(Branch::Planes);
    let ray = bare && s.pack.charges(Kind::WAN_DEATH) > RAYS && s.hero.turn >= s.legs.rayed + AGAIN;
    let wand = match sends {
        None if ray => {
            let wand = zap(Kind::WAN_DEATH);
            g.state.legs.rayed = g.state.hero.turn;
            wand
        }
        None if bare && s.at_special("air") => None,
        sends => sends.or_else(digs),
    };
    if let Some(wand) = wand {
        g.keys(format!("z{wand}j")).await?;
    }
    for _ in 0..BLOWS {
        if !g.state.view.engulfed || g.state.hero.below(low) {
            break;
        }
        // A `fight` does nothing at the map's top, whose row the view then does not show.
        g.keys("FjFjFj").await?;
    }
    Ok(())
}

/// Whether something was done. What it lacked for it is no reason to stand still.
fn ready(done: Result<(), Halt>) -> Result<bool, Halt> {
    match done {
        Ok(()) => Ok(true),
        Err(Halt::Stopped(_) | Halt::Refused(_)) => Ok(false),
        Err(halt) => Err(halt),
    }
}

/// The letter of the first in the open pack that `is`.
pub fn letter(s: &State, is: impl Fn(&Item) -> bool) -> Option<char> {
    s.pack.find(is).and_then(|i| i.letter)
}

/// One move toward `to` on the way that `cross` takes: a few steps, a blow at what stands on it, a door or what hides one.
/// `idle` is how many moves before it came to nothing: then it goes any way round.
pub async fn advance(g: &mut Game, to: Square, cross: Way<'_>, idle: u16) -> Result<(), Halt> {
    let s = &g.state;
    let at = s.hero.at;
    let level = s.level().ok_or_else(|| Stop::NoWay("a level not seen".to_owned()))?;
    // Round what stands there where that is no great way, else through it.
    let mut held = cross.avoid.to_vec();
    let straight = route(level, at, to, &cross);
    held.extend(s.view.monsters.iter().map(|m| m.at).filter(|m| *m != to));
    held.extend(s.boulders());
    let round = route(level, at, to, &Way { avoid: &held, ..cross });
    let pick = s.pick();
    // Out of a pocket by the pick, unless the hero has yet to float over what shuts it.
    let sinks = idle < 2 && !s.hero.floats() && s.pack.ring(Kind::RIN_LEVITATION);
    let digs = || {
        let digs = pick.is_some() && !sinks;
        route(level, at, to, &Way { digs, ..cross })
    };
    // Through a crowd that leaves no way round it.
    let on = || toward(level, at, to, &Way { avoid: &held, ..cross }).or_else(|| toward(level, at, to, &cross));
    // An elemental flies round whatever way is open sooner than it gets past anything.
    let unsolid = s.hero.form == Some(Form::Air);
    let path = match (straight.or_else(digs).or_else(on), round) {
        (Some(a), Some(b)) if idle > 1 || unsolid || b.len() <= a.len() + ROUND => b,
        (Some(a), _) => a,
        (None, Some(b)) => b,
        // One that is blind has not seen the ground about it.
        (None, None) if s.hero.is(Conditions::BLIND) && s.folded().is_none() => return sharpen(g).await,
        // Nor does anybody see the ground under a monster.
        (None, None) => match beside(s) {
            Some(dir) => return strike(g, dir, 4).await,
            None => return Err(Stop::NoWay(format!("{},{}", to.x, to.y)).into()),
        },
    };
    let Some(&(dir, next)) = path.first() else {
        return Ok(());
    };
    if let Some(m) = s.monster_at(next).filter(|m| m.hostile()) {
        if m.is(&[WIZARD])
            && !s.barred.contains(&s.hero.place)
            && let Some(wand) = letter(s, |i| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0)
        {
            return g.keys(format!("z{wand}{}", dir.key())).await;
        }
        return strike(g, dir, 3).await;
    }
    let boulder = !cross.phases && s.boulders().contains(&next);
    let locked = !cross.phases && level.terrain(next) == Terrain::Door(Door::Locked);
    let rock = !cross.phases
        && matches!(
            level.terrain(next),
            Terrain::Unseen | Terrain::Rock | Terrain::Wall | Terrain::Tree
        );
    // Whoever levitates has no hold to push or kick, and whoever flies has (`dokick.c`, `hack.c` `moverock`). A vampire stood before a locked door
    // of the Valley for minutes, with no ring to take off.
    let loose = s.hero.is(Conditions::LEVITATING) && (boulder || locked);
    // A way that another line had there may have been one that something dug. A Caveman at the Castle searched before a wall for 4,000 turns.
    let hidden = !cross.phases && matches!(level.terrain(next), Terrain::SecretDoor | Terrain::SecretCorridor);
    let digs = s.ruleset.finds_gear && (!level.undiggable(next) || cross.mazes && level.castle_maze(next));
    if (rock || loose || idle > 1 && boulder || hidden && digs)
        && let Some(pick) = pick
    {
        return g.keys(format!(r"a{pick}{}\e", dir.key())).await;
    }
    if loose && s.ruleset.finds_gear {
        // From the air a wand opens what no foot does.
        if let Some(wand) = s.breaker(locked) {
            return g.keys(format!("z{wand}{}", dir.key())).await;
        }
        // Its gauntlets cursed over a cursed ring, a Barbarian tried to come down 57 times before one door.
        if !s.comes_down() {
            return Err(Stop::NoWay("a door it cannot kick".to_owned()).into());
        }
    }
    if loose {
        return land(g).await;
    }
    // Under more than a burden nobody kicks (`dokick.c`): a wand opens it, or what it digs with.
    if locked && s.ruleset.finds_gear && s.hero.load > Load::Burdened {
        if let Some(wand) = s.breaker(true) {
            return g.keys(format!("z{wand}{}", dir.key())).await;
        }
        if let Some(pick) = pick {
            return g.keys(format!(r"a{pick}{}\e", dir.key())).await;
        }
    }
    if locked {
        return g.play(walk_keys(format!(r"\x04{}", dir.key()))).await;
    }
    if hidden {
        if opens(g, Some(dir)).await? {
            return Ok(());
        }
        return g.play(Request::search(5)).await;
    }
    // From rock nobody is seen who waits outside of it. Xorns came whole to the edge of the high priest's hall, and were dead three steps on, their
    // wand full, with no look between them.
    let blind = s.ruleset.finds_gear && s.burrows() && s.invoked() && !s.pack.relics().amulet;
    // Straight on only: a blow in place of a step then leaves the hero short of the way, not off it.
    let most = match idle {
        0 if blind => 1,
        0 if s.pressed(3) => STRIDE,
        0 => RUN,
        // The key of a second step south-east says no to a question that the first one opens, past the reader's guard.
        _ => 1,
    };
    let open = |sq: Square| cross.phases || !matches!(level.terrain(sq), Terrain::Door(Door::Closed | Door::Locked));
    let run = path
        .iter()
        .take(most)
        .take_while(|(d, sq)| *d == dir && (*sq == next || open(*sq)));
    let keys: String = run.map(|(d, _)| d.key()).collect();
    let keys = if cross.wades(level, next) {
        format!("m{}", dir.key())
    } else {
        keys
    };
    let (place, turn) = (s.hero.place, s.hero.turn);
    step(g, keys).await?;
    // Elsewhere the game marks the square of who is not seen, and the next step at it is a blow. Air and Water keep no marks (`mkmaze.c` `movebubbles`).
    let told = |m: &String| m.contains("something there you can't see");
    let markless = ["air", "water"].iter().any(|p| g.state.at_special(p));
    if markless && g.state.ruleset.finds_gear && g.state.hero.form != Some(Form::Air) && g.state.view.prompt.is_none() {
        let blow = g.state.view.messages.iter().any(told) && !g.state.gazes(dir);
        if blow {
            return lunge(g, dir, 2).await;
        }
    }
    tried_door(g, place, next);
    let s = &g.state;
    // A thing may lie in a wall, and that passes no time and says nothing either: a Valkyrie with the Amulet stood under a box by a doorway.
    let still = s.hero.at == at && s.hero.place == place && s.hero.turn == turn && s.view.messages.is_empty();
    let shown = s.level().map(|l| l.terrain(next));
    let bare = shown == Some(Terrain::Floor);
    // Past the edge of NetHack's own map the rock lets no xorn through, and says nothing: one took four keys for each square along it, and 39 of 53 copies had
    // made their last move six squares from the stairs. No reader stops this step for who is near, as it does those of a walk (`balks`).
    let free = s.monster_at(next).is_none() && s.view.prompt.is_none() && !s.view.engulfed;
    if still && free && cross.phases && s.ruleset.finds_gear && shown.is_some_and(Terrain::firms) {
        Arc::make_mut(&mut g.state.dungeon).firm(place, next);
        return Ok(());
    }
    // What lies in a doorway hides it, and nobody steps through one aslant: 487 copies of one game pushed so at a temple's on the Astral Plane.
    if still && dir.diagonal() && !cross.phases && s.monster_at(next).is_none() && s.view.prompt.is_none() {
        Arc::make_mut(&mut g.state.dungeon).refused(place, at, dir);
        return Ok(());
    }
    // A push in vain takes a turn, so nothing told that it came to nothing: a Rogue with three wands of striking pushed at one boulder for a
    // whole game. It is dug through or broken, or else the way is another one.
    let vain = |m: &String| m.contains("to move the boulder") || m.contains("why you cannot move it");
    let vain = s.view.messages.iter().any(vain);
    if boulder && vain && s.ruleset.finds_gear && s.hero.at == at && s.hero.place == place {
        let force = letter(s, |i| i.kind == Kind::WAN_STRIKING && i.spe != 0);
        return match (s.pick(), force.or_else(|| s.recasts())) {
            (Some(pick), _) => g.keys(format!(r"a{pick}{}\e", dir.key())).await,
            (None, Some(wand)) => g.keys(format!("z{wand}{}", dir.key())).await,
            (None, None) => {
                // The wall beside it opens to a wand, and the corner past it is one step on.
                let solid = |l: &Level, q: Square| {
                    matches!(l.terrain(q), Terrain::Unseen | Terrain::Rock | Terrain::Wall)
                        && !l.undiggable(q)
                        && q.beside(next)
                };
                let aside = |l: &Level| at.around().find(|(d, q)| d.diagonal() && solid(l, *q)).map(|(d, _)| d);
                let digs = letter(s, |i| i.kind == Kind::WAN_DIGGING && i.spe != 0);
                if let (Some(wand), Some(dir)) = (digs, s.level().and_then(aside)) {
                    return g.keys(format!("z{wand}{}", dir.key())).await;
                }
                Arc::make_mut(&mut g.state.dungeon).firm(place, next);
                Ok(())
            }
        };
    }
    let walks = s.ruleset.finds_gear && !cross.phases && !s.in_branch(Branch::Planes);
    // The map took one of the two corners for open, and copies of an Archeologist stepped at the gap till they were given up.
    let narrow = |m: &String| m.contains("too much to get through") || m.contains("too large to fit through");
    if walks && s.hero.at == at && s.hero.place == place && s.view.messages.iter().any(narrow) {
        Arc::make_mut(&mut g.state.dungeon).firm(place, next);
        return Ok(());
    }
    if walks && idle > 0 && still && bare && s.monster_at(next).is_none() && s.view.prompt.is_none() {
        Arc::make_mut(&mut g.state.dungeon).firm(place, next);
    }
    // Rock that lets nobody through says nothing.
    let s = &g.state;
    if cross.phases && idle > 2 && s.hero.at == at && s.hero.place == place && s.monster_at(next).is_none() {
        Arc::make_mut(&mut g.state.dungeon).firm(place, next);
    }
    Ok(())
}

impl State {
    /// The wand that opens a locked `door` before it, or else breaks a boulder. The Quest's walls and doors stay as they are.
    fn breaker(&self, door: bool) -> Option<char> {
        const DOORS: [Kind; 3] = [Kind::WAN_OPENING, Kind::WAN_STRIKING, Kind::WAN_DIGGING];
        let quest = self.in_branch(Branch::Quest);
        let is = |i: &Item| i.spe > 0 && (i.kind == Kind::WAN_STRIKING || door && !quest && DOORS.contains(&i.kind));
        letter(self, is).filter(|_| self.hero.form.is_none_or(Form::hands))
    }

    /// The wand that makes another thing of a boulder, where it has a few charges left: nine times in ten that is a statue, which bars nobody (`zap.c`
    /// `poly_obj`, `objects.h`). A Caveman with eight of them stood for 343 s behind the one before Vlad's hall.
    fn recasts(&self) -> Option<char> {
        const KEPT: i16 = 2;
        letter(self, |i| i.kind == Kind::WAN_POLYMORPH && i.spe > KEPT)
            .filter(|_| self.hero.form.is_none_or(Form::hands))
    }

    /// Whether the ring that lifts it comes off its hand.
    fn comes_down(&self) -> bool {
        let ring = self
            .pack
            .items
            .iter()
            .find(|i| i.kind == Kind::RIN_LEVITATION && i.on());
        let bound = |ring: &Item| ring.cursed() || self.pack.items.iter().any(|i| i.cursed() && i.on() && gloves(i));
        let frees = |i: &Item| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed();
        ring.is_some_and(|ring| !bound(ring) || self.pack.find(frees).is_some())
    }
}

/// Takes a boulder that nothing moved for one in the way again, once the hero holds what breaks it or digs through it. A Valkyrie stood behind one on the
/// lowest level of Vlad's Tower for 139 s with six charges of striking, which a pile had given her a second after she pushed at it.
pub fn loosens(g: &mut Game) {
    let s = &g.state;
    let force = || letter(s, |i| i.kind == Kind::WAN_STRIKING && i.spe > 0);
    if g.copy || !s.ruleset.finds_gear || s.burrows() || s.pick().or_else(force).or_else(|| s.recasts()).is_none() {
        return;
    }
    let (place, boulders) = (s.hero.place, s.boulders());
    if boulders.iter().any(|q| s.level().is_some_and(|l| l.firm(*q))) {
        Arc::make_mut(&mut g.state.dungeon).loosens(place, &boulders);
    }
}

/// Blows at what stands beside the hero, until it stands there no more.
pub async fn strike(g: &mut Game, direction: Dir, count: u8) -> Result<(), Halt> {
    // Frozen by its gaze, a hero is anybody's.
    if g.state.gazes(direction) {
        return Err(Stop::Stuck("a floating eye".to_owned()).into());
    }
    // The pick it dug with is no weapon.
    if let Some(Chore::Wield(sword)) = g.state.arms().filter(|_| !g.state.by_pudding()) {
        g.keys(format!("w{sword}")).await?;
    }
    // The reader strikes no blow at or under the HP it is to stop at.
    let third = g.state.hero.hp_max / 3;
    let hp = if g.state.hero.hp > third && !g.state.hero.spends_body() {
        third
    } else {
        0
    };
    g.play(Request::Fight { direction, count, hp }).await
}

/// Blows in a direction where nobody is shown. A `fight` makes none there, as the reader refuses it, and a refused one leaves no trace: a copy asked for
/// the same one again and again.
pub async fn lunge(g: &mut Game, direction: Dir, count: usize) -> Result<(), Halt> {
    g.keys(format!("F{}", direction.key()).repeat(count)).await
}

/// Takes steps, on through a trap, a portal or a cloud of gas, which the way crosses only where it must.
pub async fn step(g: &mut Game, keys: String) -> Result<(), Halt> {
    g.play(walk_keys(keys)).await?;
    let asks = |p: &str| (p.starts_with("Really ") || p.contains("into that")) && !p.contains("attack");
    // For a trap under a cloud of gas it asks twice.
    for _ in 0..2 {
        if g.state.view.prompt.as_deref().is_some_and(asks) {
            g.answer("[yn]", "y").await?;
        }
    }
    Ok(())
}

/// Drinks a potion of invisibility, for a hero that is seen and holds one. Most of what stands on the Planes and in the
/// Sanctum cannot see an invisible hero, and then walks at random.
pub async fn vanish(g: &mut Game) -> Result<(), Halt> {
    if g.state.hero.invisible {
        return Ok(());
    }
    let is = |i: &Item| i.kind == Kind::POT_INVISIBILITY && !i.cursed();
    let found = match letter(&g.state, is) {
        Some(l) => Some(l),
        None => take_out(g, is, 1).await?,
    };
    match found {
        Some(l) => g.keys(format!(r"q{l}\e")).await,
        None => Ok(()),
    }
}

/// Whether something cursed keeps the rings as they are: gauntlets on both hands, a weapon on one or both.
pub fn held(s: &State) -> bool {
    let rings: Vec<&Item> = s.pack.items.iter().filter(|i| i.worn.has(HANDS)).collect();
    let grips = |i: &Item| i.cursed() && (i.worn.has(Worn::WIELDED) || gloves(i));
    s.pack.items.iter().any(grips) || rings.len() == 2 && rings.iter().all(|i| i.cursed())
}

pub const HANDS: Worn = Worn(Worn::LEFT_RING.0 | Worn::RIGHT_RING.0);

pub fn gloves(i: &Item) -> bool {
    i.on() && i.slot() == Some(Slot::Gloves)
}

/// Lifts the curse on what is worn where another thing is to go: a ring, an amulet, or the gloves or weapon that hold a ring
/// on.
pub async fn uncurse(g: &mut Game) -> Result<(), Halt> {
    let holds = |i: &Item| {
        let hand = i.worn.has(Worn::WIELDED) || gloves(i);
        i.cursed() && (hand || i.on() && matches!(i.kind.class(), Class::Ring | Class::Amulet))
    };
    if g.state.pack.items.iter().any(holds) {
        lift_curses(g).await?;
    }
    Ok(())
}

pub fn lifts(i: &Item) -> bool {
    i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed()
}

/// What a blessed scroll of remove curse spoils in the open pack: the scrolls that leave a level and the potions of the climb.
pub fn spoils(i: &Item) -> bool {
    i.is(Kind::SCR_TELEPORTATION, Bless::Cursed) || i.is(Kind::POT_GAIN_LEVEL, Bless::Cursed)
}

/// Reads a scroll of remove curse, out of the bag if need be.
pub async fn lift_curses(g: &mut Game) -> Result<(), Halt> {
    if g.state.hero.is(Conditions::ASTRAY) {
        return Ok(());
    }
    let scroll = match letter(&g.state, lifts) {
        Some(l) => Some(l),
        None => take_out(g, lifts, 1).await?,
    };
    let Some(l) = scroll else { return Ok(()) };
    let blessed = g.state.pack.letter(l).is_some_and(|i| i.bless == Bless::Blessed);
    // Past the climb nothing is lost by it.
    if blessed && !g.state.in_branch(Branch::Planes) && !shelter(g).await? {
        return Ok(());
    }
    g.keys(format!(r"r{l}\e")).await
}

impl State {
    /// Whether a curse has made its load too much, and it can lift that: in a cursed bag all weighs twice what it does, and not a
    /// quarter. Nothing else makes a hero Overtaxed. It then has to put the bag down and open it, which takes a hand, a clear
    /// head and firm ground. Nobody beside it takes the bag, which lies under it.
    pub fn overborne(&self) -> bool {
        if self.hero.load >= Load::Overtaxed && self.dips().is_some() {
            return true;
        }
        let hexed = match self.hero.load {
            Load::Overtaxed | Load::Overloaded => {
                let sinks = self.hero.floats() && drowns(self.underfoot());
                // A Knight's ring of levitation did not come off under his cursed gauntlets.
                let aloft = self.pack.wearing(Kind::RIN_LEVITATION)
                    && (self.pack.items.iter()).any(|i| i.cursed() && gloves(i));
                self.pack.free_hand() && !self.hero.is(Conditions::ASTRAY) && !sinks && !aloft
            }
            load => load >= Load::Stressed && self.hero.cursed_turn.is_some(),
        };
        hexed && self.pack.all().any(lifts)
    }

    /// Whether that load lets it do nothing else first. What it drops inside a monster is the monster's.
    pub fn pinned(&self) -> bool {
        let opens = || self.pack.bag().is_some() && !self.view.engulfed;
        self.hero.load >= Load::Overtaxed && self.overborne() && (self.dips().is_some() || opens())
    }

    /// The keys that dip the bag into holy water. That lifts its curse, and asks for no free hand, clear head or firm ground.
    fn dips(&self) -> Option<String> {
        let water = letter(self, |i| i.is(Kind::POT_WATER, Bless::Blessed))?;
        Some(format!(r"#dip\r{}{water}\e", self.pack.bag()?.letter?))
    }
}

/// Lifts the curse of the bag that bears the hero down. The Wizard's curse left a line with 56 potions of the climb unable to
/// take a step. A line that does not have its bag back is given up.
pub async fn unburden(g: &mut Game) -> Result<(), Halt> {
    let Some(bag) = g.state.pack.bag().cloned() else {
        return Ok(());
    };
    // Put down and opened while cursed, a bag may lose any stack in it, and a Priest's 58 potions of the climb broke on the hot ground.
    if let Some(dip) = g.state.dips() {
        g.keys(dip).await?;
        if g.state.hero.load < Load::Overtaxed {
            g.state.pack.learn(|i| {
                if i.id == bag.id {
                    i.bless = Bless::Uncursed;
                }
            });
            return Ok(());
        }
    }
    let at = g.state.spot();
    let relieved = relieve(g, &bag, at).await;
    if g.state.pack.bag().is_none() {
        relieved?;
        return Err(Stop::Stuck("lifting its bag again".to_owned()).into());
    }
    // One that is not blessed lifts the curse only of what she wears or wields. The blessed ones had gone with the cursed bag, a Monk
    // read such a one, and was borne down again as his potions went back in.
    let scroll = g.state.pack.items.iter().find(|i| lifts(i)).map(|i| i.bless);
    let bag = g.state.pack.bag().and_then(|b| b.letter);
    if let Some(l) = bag.filter(|_| scroll == Some(Bless::Uncursed)) {
        let weapon = g.state.pack.wielded().and_then(|w| w.letter);
        g.keys(format!("w{l}")).await?;
        let lifted = lift_curses(g).await;
        g.keys(format!("w{}", weapon.unwrap_or('-'))).await?;
        lifted?;
    } else {
        lift_curses(g).await?;
    }
    go_back(g, at).await?;
    pick_up(g, &["potion", "scroll"]).await?;
    bear(g).await?;
    shelter(g).await?;
    relieved
}

/// Takes the potions out of the bag and lifts it again, light enough to read a scroll with. Overtaxed, the hero can neither read
/// nor open what it carries, but it can put the bag down and open it there. On the floor stays only what the scroll would spoil:
/// one stack in two breaks on Gehennom's hot ground.
async fn relieve(g: &mut Game, bag: &Item, at: Spot) -> Result<(), Halt> {
    let Some(l) = bag.letter else { return Ok(()) };
    // Afloat it reaches nothing it has dropped.
    let ring = |i: &Item| i.kind == Kind::RIN_LEVITATION && i.on();
    if let Some(ring) = letter(&g.state, ring) {
        g.keys(format!("R{ring}")).await?;
    }
    if g.state.hero.is(Conditions::LEVITATING) {
        return Err(Stop::Stuck("coming down to its bag".to_owned()).into());
    }
    g.keys(format!("d{l}")).await?;
    if g.state.pack.bag().is_some() {
        return Err(Stop::Stuck("putting its bag down".to_owned()).into());
    }
    // Keys typed with no menu open are commands.
    g.keys(r"#loot\r").await?;
    if !g.state.view.menu().is_empty() {
        let kinds = |i: &Item| i.kind.class() != bag.contents[0].kind.class();
        // o: take out, a: of all kinds, which the game asks only where there is more than one.
        let mixed = bag.contents.iter().any(kinds);
        g.keys(if mixed { r"oa\r" } else { "o" }).await?;
        if !g.state.view.menu().is_empty() {
            let scroll = bag.contents.iter().find(|i| lifts(i));
            let scroll = scroll.map_or(String::new(), |i| format!(r":{}\r", i.name));
            g.keys(format!(r":potion\r{scroll}\r")).await?;
            bear(g).await?;
        }
    }
    for i in g.state.pack.items.clone().into_iter().filter(spoils) {
        lay_down(g, i).await?;
    }
    go_back(g, at).await?;
    pick_up(g, &["bag"]).await?;
    bear(g).await?;
    for _ in 0..4 {
        let heavy = g.state.hero.load >= Load::Overtaxed;
        let stacks = g
            .state
            .pack
            .items
            .iter()
            .filter(|i| i.kind.class() == Class::Potion && i.count > 1);
        let Some(most) = stacks.max_by_key(|i| i.count).filter(|_| heavy).cloned() else {
            break;
        };
        lay_down(g, most).await?;
    }
    Ok(())
}

/// Back to where its things lie, if a blow has thrown it off them. Two Knights read the scroll two squares on, found nothing to pick up
/// there, and left 57 and 60 potions of the climb behind.
fn go_back(g: &mut Game, at: Spot) -> BoxFuture<'_, Result<(), Halt>> {
    async move {
        if g.state.on_level(at.place) && g.state.hero.at != at.at {
            walk(g, at.at, "what it put down").await?;
        }
        Ok(())
    }
    .boxed()
}

async fn lay_down(g: &mut Game, i: Item) -> Result<(), Halt> {
    match i.letter {
        Some(l) => g.keys(format!("d{l}")).await,
        None => Ok(()),
    }
}

/// Lifts all the same what the game calls heavy: it asks about each stack that makes the load worse.
async fn bear(g: &mut Game) -> Result<(), Halt> {
    const HEAVY: &str = "Continue?";
    let asks = |s: &State| s.view.prompt.as_deref().is_some_and(|p| p.contains(HEAVY));
    // One longer than the screen's top line, as for 56 potions, is told as a message. Knights left it open, and their bags behind.
    let long = |s: &State| s.view.messages.last().is_some_and(|m| m.ends_with("Continue? [ynq]"));
    loop {
        if asks(&g.state) {
            if !g.answer(HEAVY, "y").await? {
                return Ok(());
            }
        } else if long(&g.state) {
            g.keys("y").await?;
        } else {
            return Ok(());
        }
    }
}

/// Puts away what a blessed scroll of remove curse [`spoils`]. Says whether none is left.
pub async fn shelter(g: &mut Game) -> Result<bool, Halt> {
    let loose = g.state.pack.items.iter().filter(|i| spoils(i)).filter_map(|i| i.letter);
    for l in loose.collect::<Vec<_>>() {
        put_away(g, l).await?;
    }
    Ok(!g.state.pack.items.iter().any(spoils))
}

/// Whether the game lets the hero walk into water unasked: it does not see it, or does not know where it goes.
pub fn dulled(s: &State) -> bool {
    s.hero.is(Conditions(Conditions::ASTRAY.0 | Conditions::BLIND.0))
}

/// Clears such a head by the horn, or a blind one's eyes by a full healing, or waits.
pub async fn sharpen(g: &mut Game) -> Result<(), Halt> {
    let s = &g.state;
    if let Some(horn) = letter(s, |i| i.kind == Kind::UNICORN_HORN && !i.cursed()) {
        return g.keys(format!("a{horn}")).await;
    }
    if s.hero.is(Conditions::BLIND) {
        let is = |i: &Item| i.kind == Kind::POT_FULL_HEALING;
        let potion = match letter(s, is) {
            Some(l) => Some(l),
            None => take_out(g, is, 1).await?,
        };
        if let Some(potion) = potion {
            return drink_letter(g, potion).await;
        }
    }
    let s = &g.state;
    if let Some(dir) = beside(s) {
        return strike(g, dir, 4).await;
    }
    g.play(Request::after(4, WAIT)).await
}

/// One step or blow toward a square of the Plane of Water, whose bubbles drift: aimed anew each time. A step into the water is
/// taken only after `m`, and drowns a hero that cannot breathe it: that one waits for a bubble. `held` is how often it moved
/// nothing before.
pub async fn swim(g: &mut Game, to: Square, held: u16) -> Result<(), Halt> {
    // None of the bodies it chooses for the way breathes.
    let breathes = g.state.pack.wearing(Kind::AMULET_OF_MAGICAL_BREATHING) || g.state.hero.form.is_some();
    if !breathes && dulled(&g.state) {
        return sharpen(g).await;
    }
    // The steps nearest the straight way first; one that moved nothing is not tried twice running.
    let at = g.state.hero.at;
    let mut ways: Vec<(Dir, Square)> = at.around().collect();
    ways.sort_by_key(|(_, sq)| {
        let (dx, dy) = (i32::from(sq.x.abs_diff(to.x)), i32::from(sq.y.abs_diff(to.y)));
        dx * dx + dy * dy
    });
    if !breathes && let Some(dir) = hop(&g.state, to) {
        return g.keys(format!("m{}", dir.key())).await;
    }
    let (dir, sq) = ways[usize::from(held / 2) % ways.len()];
    if g.state.monster_at(sq).is_some_and(|m| m.hostile()) {
        return strike(g, dir, 2).await;
    }
    // The portal drifts, and far from it that is no matter for some steps.
    let aslant = if dir.diagonal() {
        at.x.abs_diff(to.x).min(at.y.abs_diff(to.y))
    } else {
        u8::MAX
    };
    let far = usize::from(at.dist(to).saturating_sub(DRIFT).min(aslant)).clamp(1, STRIDE);
    let dir = dir.key();
    // The game asks before a step onto a trap that is seen, but not after `m`. Heroes with no such amulet stood beside the portal till
    // the elementals had them.
    let portal = g.state.shown('^').contains(&sq);
    g.keys(if !breathes && !portal {
        format!("{dir}{WAIT}")
    } else if held == 0 {
        format!("m{dir}").repeat(far)
    } else {
        format!("m{dir}")
    })
    .await
}

/// The way of a leap over one square of water to the next bubble. On the Plane of Water whoever goes under crawls out unhurt onto any dry
/// square beside (`trap.c` `drown`), and one in a few is on the far side.
fn hop(s: &State, to: Square) -> Option<Dir> {
    let level = s.level().filter(|_| s.ruleset.finds_gear)?;
    let at = s.hero.at;
    let dry = |q: Square| level.terrain(q) == Terrain::Air && s.monster_at(q).is_none();
    let wet = |q: Square| matches!(level.terrain(q), Terrain::Water | Terrain::WaterWall) && s.monster_at(q).is_none();
    let near = at.around().filter(|(_, q)| dry(*q)).map(|(_, q)| q.dist(to)).min();
    // What a wait or a step would do as well is no leap.
    let least = near.map_or(at.dist(to), |n| n.min(at.dist(to)));
    let odds = |q: Square| {
        let (all, far) = q
            .around()
            .filter(|(_, r)| *r == at || dry(*r))
            .fold((0, 0), |(all, far), (_, r)| {
                (all + 1, far + i32::from(r != at && r.dist(to) < least))
            });
        (far > 0).then(|| 100 * far / all)
    };
    let ways = at.around().filter(|(_, q)| wet(*q));
    ways.filter_map(|(dir, q)| Some((odds(q)?, dir)))
        .max_by_key(|(odds, _)| *odds)
        .map(|(_, dir)| dir)
}

/// One move toward a thief or what he let fall.
pub async fn after(g: &mut Game, at: Square, idle: u16) -> Result<(), Halt> {
    if g.state.at_special("water") {
        return swim(g, at, idle).await;
    }
    let way = g.state.way(&[]);
    advance(g, at, way, idle).await
}

/// Where the Amulet lies on this level: in sight, or where its last holder died a short while ago. Later something unseen may
/// have taken it from there.
pub fn lies(s: &State) -> Option<Square> {
    const FRESH: i64 = 30;
    let seen = s.view.items.iter().find(|i| i.label.contains("Amulet of Yendor"));
    let dropped = || {
        let fell = s.dropped_by(Kind::AMULET_OF_YENDOR)?;
        let here = fell.at.place == s.hero.place && s.hero.turn - fell.turn < FRESH;
        here.then_some(fell.at.at)
    };
    seen.map(|i| i.at).or_else(dropped)
}

/// Who in sight has the Amulet: the high priest until he falls, then whoever was seen to take it.
pub fn holder(s: &State) -> Option<&Monster> {
    let his = s.has_it(Kind::AMULET_OF_YENDOR)?;
    let his = s.view.monsters.iter().filter(|m| m.is(&[his]));
    his.min_by_key(|m| m.at.dist(s.hero.at))
}

/// Goes after an Amulet that was stolen. Off the stairs' levels the Wizard keeps coming back beside the hero with it, and it
/// falls where he dies. Says whether there was cause to.
pub async fn regain(g: &mut Game, idle: u16) -> Result<bool, Halt> {
    let s = &g.state;
    if s.pack.relics().amulet {
        return Ok(false);
    }
    // Not again at once where nothing was.
    let there = lies(s).filter(|at| *at != s.hero.at || idle == 0);
    match (there, holder(s).map(|m| m.at)) {
        (Some(at), _) if at == s.hero.at => lift(g).await?,
        (Some(at), _) => after(g, at, idle).await?,
        (None, Some(at)) => at_thief(g, at, idle, 0).await?,
        (None, None) => bide(g).await?,
    }
    Ok(true)
}

/// A turn while whoever took the Amulet is out of sight, spent on what stands beside the hero.
pub async fn bide(g: &mut Game) -> Result<(), Halt> {
    // A blind one does not see the thief come back beside it.
    if g.state.hero.is(Conditions::BLIND) {
        return sharpen(g).await;
    }
    match beside(&g.state) {
        Some(dir) => strike(g, dir, 4).await,
        None => g.keys(WAIT).await,
    }
}

/// A death ray at whoever has what the hero is after, if more than `keep` are left, a blow, or a move to him.
pub async fn at_thief(g: &mut Game, at: Square, idle: u16, keep: u32) -> Result<(), Halt> {
    let s = &g.state;
    match s.hero.at.toward(at).filter(|_| at.beside(s.hero.at)) {
        _ if let Some(ray) = s.death_ray(at, keep) => g.keys(ray).await,
        Some(dir) => strike(g, dir, 4).await,
        None => after(g, at, idle).await,
    }
}

/// Meets the Wizard while the hero still holds the Amulet: each of his blows may take it. Says whether he was near.
pub async fn ward(g: &mut Game, fights: bool) -> Result<bool, Halt> {
    let s = &g.state;
    let Some(at) = s.view.monsters.iter().find(|m| m.is(&[WIZARD])).map(|m| m.at) else {
        return Ok(false);
    };
    if s.death_ray(at, 0).is_none() && !(fights && at.beside(s.hero.at)) {
        return Ok(false);
    }
    at_thief(g, at, 0, 0).await?;
    Ok(true)
}

/// Picks up every amulet that lies here: the list's `"` takes them, and one thing alone opens none.
pub async fn lift(g: &mut Game) -> Result<(), Halt> {
    // In air and water a floating hero reaches all there is.
    if !["air", "water"].iter().any(|p| g.state.at_special(p)) {
        land(g).await?;
    }
    // Where nothing else lies it is taken without a menu, and what is typed after that is the answer to its wish: a quote brought one Amulet
    // in four some amulet or other.
    let mut take = walk_keys(r#","\r"#.to_owned());
    if let Request::Send { guard, .. } = &mut take {
        guard.retain(|t| t == "do you wish");
    }
    let had = g.state.hero.did(Deed::Amulet);
    g.play(take).await?;
    // The Wizard's doubles drop plastic ones, and only the first time does the game say which is the Amulet.
    if had { sort_amulets(g).await } else { Ok(()) }
}

/// Puts what may be the Amulet in the bag. The real one goes into none ("cannot be confined in such trappings"), and a plastic one
/// does no harm there: eight copies had left the dungeon with one, and ended.
async fn sort_amulets(g: &mut Game) -> Result<(), Halt> {
    let pack = &g.state.pack;
    let Some(bag) = pack.bag().and_then(|b| b.letter).filter(|_| pack.free_hand()) else {
        return Ok(());
    };
    let doubtful = pack.items.iter().filter(|i| i.may_be_amulet() && !i.on());
    let keys: String = doubtful.filter_map(|i| Some(format!("a{bag}s{}", i.letter?))).collect();
    if keys.is_empty() { Ok(()) } else { g.keys(keys).await }
}

/// Wears these rings and no other, as far as they are held and curses allow.
pub async fn rings(g: &mut Game, wanted: &[Kind]) -> Result<(), Halt> {
    // One hand of a hero that lives by the rings that give it bodies is for the one that says into what, and none is for free action: a Monk who had put
    // on two others for a crossing had no body by his rings for the rest of his 172 s.
    let s = &g.state;
    let bodies = s.ruleset.finds_gear && !s.in_branch(Branch::Planes) && s.pack.gives_bodies();
    for &kind in wanted {
        if g.state.pack.wearing(kind) || !g.state.pack.holds(kind) || bodies && kind == Kind::RIN_FREE_ACTION {
            continue;
        }
        // To read beside a monster costs more than the ring is worth.
        if held(&g.state) && !g.state.pressed(1) {
            ready(uncurse(g).await)?;
        }
        if g.state.pack.items.iter().any(|i| i.cursed() && gloves(i)) {
            continue;
        }
        let gripped = g.state.pack.wielded().is_some_and(Item::cursed);
        let is = |i: &Item| i.kind == kind && !i.cursed();
        let Some(ring) = (match letter(&g.state, is) {
            Some(l) => Some(l),
            None => take_out(g, is, 1).await?,
        }) else {
            continue;
        };
        let on: Vec<&Item> = g
            .state
            .pack
            .items
            .iter()
            .filter(|i| i.on() && i.kind.class() == crate::data::Class::Ring)
            .collect();
        let off = on
            .iter()
            // What is wanted more than this one stays: with a cursed ring on, free action was in the way of levitation.
            .filter(|i| !i.cursed() && !wanted.iter().take_while(|k| **k != kind).any(|k| *k == i.kind))
            // Without it a hero who eats nothing starves.
            .filter(|i| g.state.fasts().is_none_or(|w| w.wish.kind != i.kind))
            .filter(|i| !(bodies && i.kind == Kind::RIN_POLYMORPH_CONTROL))
            // The one on the hand of a cursed weapon stays.
            .filter(|i| !(gripped && i.worn.has(Worn::RIGHT_RING)))
            // Beside monsters the guard keeps this one on.
            .min_by_key(|i| (wanted.contains(&i.kind), i.kind == Kind::RIN_FREE_ACTION))
            .and_then(|i| i.letter);
        let keys = match (on.len(), off) {
            (2, None) => continue,
            (2, Some(o)) => format!("R{o}P{ring}"),
            // With both hands free the game asks which.
            (1, _) => format!("P{ring}"),
            _ => format!("P{ring}{}", if gripped { "l" } else { "r" }),
        };
        ready(g.keys(keys + r"\e").await)?;
    }
    Ok(())
}
