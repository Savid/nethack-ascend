//! The Quest: to its first level, past its leader, down to the nemesis in the middle of the last, and out with the Bell.

use std::cmp::Reverse;
use std::ops::RangeInclusive;

use crate::conduct::{Conduct, body};
use crate::copies::{Tried, Verdict};
use crate::data::role::Role;
use crate::data::{Kind, Species};
use crate::fight::{duel, fight};
use crate::geom::{Branch, Place, Square};
use crate::kit::{Wish, XL};
use crate::legs::invoke::{aim, hop};
use crate::legs::stock::down;
use crate::legs::{lose, recover};
use crate::look;
use crate::map::route::{Reach, Way};
use crate::map::{Dungeon, Level, Stairs, Terrain, TrapKind};
use crate::moves::{
    back, clear_head, drink_to, float_by_water, float_to, heal, jump, obtain, rest, see, seek, sit_out, steady,
    take_portal, take_stairs, unsteer, walk_until,
};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::request::WAIT;
use crate::state::foes::death_proof;
use crate::state::{Bless, Item, State};

const BELL: Kind = Kind::BELL_OF_OPENING;

/// Comes to the Quest's first level from anywhere above its portal's.
pub async fn arrive(g: &mut Game) -> Result<(), Halt> {
    /// The portal stands so many levels below the Oracle, and she lives on Dlvl 5 to 9.
    const BELOW: RangeInclusive<u8> = 6..=7;
    if g.state.swore(Conduct::Nudist) {
        bide(g).await?;
    }
    while !g.state.in_branch(Branch::Quest) {
        steady(g).await?;
        if g.state.in_branch(Branch::Mines) {
            back(g).await?;
        }
        let Some((outside, _)) = g.state.dungeon.way_into(Branch::Quest) else {
            let oracle = g.state.dungeon.special("oracle").map_or(5..=9, |p| p.level..=p.level);
            let levels = oracle.start() + BELOW.start()..=oracle.end() + BELOW.end();
            let known = |d: &Dungeon| d.way_into(Branch::Quest).is_some();
            match seek(g, Branch::Doom, levels.clone(), "the Quest's portal", known).await {
                Err(Halt::Stopped(Stop::Lacks(_) | Stop::Held))
                    if g.state.in_branch(Branch::Doom) && g.state.hero.place.level < *levels.end() =>
                {
                    down(g).await?;
                }
                sought => sought?,
            }
            continue;
        };
        if !g.state.on_level(outside) {
            let depth = g.state.dungeon.depth(outside);
            match jump(g, depth).await {
                // With no scroll it digs, or no ring to steer it by.
                Err(Halt::Stopped(Stop::Lacks(_) | Stop::Held))
                    if g.state.in_branch(Branch::Doom) && g.state.depth() < depth =>
                {
                    down(g).await?;
                }
                came => came?,
            }
        } else {
            if let Some(before) = g.state.legs.quest.refused {
                earn(g, before + DEEDS, 24).await?;
            }
            if g.state.on_level(outside) {
                // On the other side she is dizzy for a while, and has company.
                if g.state.may_change() {
                    body::change(g).await?;
                }
                take_portal(g).await?;
            }
        }
    }
    Ok(())
}

/// Lets the turns till the leader lets anyone in pass on the second level, where little comes that hurts. In the siege of his gate a hero
/// with no armor bled for each of them.
async fn bide(g: &mut Game) -> Result<(), Halt> {
    const CALM: i16 = 2;
    /// Turns the way there takes.
    const WAY: i64 = 60;
    let left = |s: &State| OPEN - WAY - s.hero.turn;
    if left(&g.state) <= WAY || !g.state.in_branch(Branch::Doom) {
        return Ok(());
    }
    if g.state.depth() > CALM {
        match jump(g, CALM).await {
            Err(Halt::Stopped(_)) => return Ok(()),
            came => came?,
        }
    }
    for _ in 0..40 {
        if left(&g.state) <= 0 || g.state.depth() > CALM {
            break;
        }
        steady(g).await?;
        sit_out(g, left(&g.state)).await?;
    }
    Ok(())
}

/// Takes the Bell from the nemesis, from anywhere in the Quest.
pub async fn bell(g: &mut Game) -> Result<(), Halt> {
    let who = g.state.hero.role.info().nemesis;
    if !g.state.legs.quest.admitted {
        leader(g).await?;
    }
    // A step or a jump gone astray: where the hero stands now says what is next.
    if !g.state.in_branch(Branch::Quest) || !g.state.legs.quest.admitted {
        return Ok(());
    }
    g.state.hunts(BELL);
    let changed = g.state.legs.holder(BELL).is_some_and(|h| h.dead || h.species != who);
    if g.state.killed(who).is_none() && !(changed && g.state.ruleset.finds_gear) {
        // Hurt, he may take the stairs up. One came back beside a hero that looked for him on the level below, and cut it in two.
        let his = g.state.sighting(who).map(|s| s.at.place);
        let his = his.filter(|p| p.branch == Branch::Quest);
        let his = his.or(g.state.dungeon.bottom(Branch::Quest));
        let Some(his) = his else {
            // The Quest has seven levels at the most, and a jump past the last lands on it.
            return jump(g, g.state.dungeon.depth(Place::new(Branch::Quest, 9))).await;
        };
        let goal = g.state.dungeon.bottom(Branch::Quest).unwrap_or(his);
        let parted = g.state.hero.role == Role::Rogue && his == goal;
        if parted && g.state.on_level(his) && !leads_to(&g.state, seat) {
            jump(g, g.state.depth() - 1).await?;
        }
        if !g.state.on_level(his) {
            let stairs = g
                .state
                .level()
                .and_then(|l| l.way(his.level < g.state.hero.place.level));
            // Fled by the stairs, he is still near them on the next level.
            let fled = g.state.sighting(who).is_some();
            let by = |s: &Stairs| (fled || s.at == g.state.hero.at) && s.to == Some(his) && !parted;
            let walked = match stairs.filter(by) {
                Some(s) => take_stairs(g, s.at, s.up).await,
                None => Err(Stop::NoWay("the stairs".to_owned()).into()),
            };
            match walked {
                // Under a load no hero climbs. Ixoth takes the blessing off the bag, and a Knight tried his stairs 36 times.
                Err(Halt::Stopped(_)) if parted => land_by(g, his, seat).await?,
                Err(Halt::Stopped(_)) => jump(g, g.state.dungeon.depth(his)).await?,
                walked => walked?,
            }
        }
        nemesis(g).await?;
    }
    let bell = BELL.info();
    // It blasts who has angered his god, and a Barbarian died of the Heart of Ahriman five times. Who walks takes the Bell alone.
    let relic = g.state.hero.role.info().relic;
    // The Orb of Detection weighs 150, and what an Archeologist without armor wished for keeps magic off as well.
    let heavy = g.state.swore(Conduct::Nudist) && g.state.hero.role == Role::Archeologist;
    let names: &[&str] = if g.state.ruleset.finds_gear || heavy {
        &[bell.name, bell.look]
    } else {
        &[bell.name, bell.look, relic]
    };
    for _ in 0..12 {
        if g.state.pack.holds(BELL) {
            g.state.legs.hunt = None;
            // Its ring left in the open pack burned up in Vlad's Tower. As a Priest put it away beside the Bell, an elf's wand of
            // teleportation sent both of them off.
            unsteer(g, None).await?;
            return Ok(());
        }
        let holder = g.state.legs.holder(BELL).filter(|h| h.dead || h.species != who);
        let Some(at) = holder.map(|h| h.at).or(g.state.fell(who)) else {
            return Ok(());
        };
        if !g.state.on_level(at.place) {
            jump(g, g.state.dungeon.depth(at.place)).await?;
        }
        // Another may have picked it up where he fell.
        if let Some(h) = holder.filter(|h| !h.dead) {
            if !duel(g, h.species, Some(at.at), RAYS_KEPT).await? {
                g.state.legs.felled(h.species, h.at);
            }
            continue;
        }
        g.state.legs.forget(BELL);
        // Lord Surtur's keep has one bridge over its lava. A giant's wand broke it with the hero outside, and the Bell within.
        for _ in 0..2 {
            let to = g
                .state
                .level()
                .and_then(|l| landing(&g.state, l, at.at, 0))
                .filter(|_| cut_off(&g.state, at.at));
            let Some(to) = to else { break };
            hop(g, to).await?;
        }
        let found = recover(g, BELL, names, at.at, '(', true).await;
        // What breaks the search off does not tell that the Bell is gone. A Monk forgot where the gecko fell that his nemesis had become, for
        // the elementals about it, and hunted a dead man for the rest of his game.
        if found.is_err()
            && g.state.ruleset.finds_gear
            && !g.state.pack.holds(BELL)
            && g.state.legs.holder(BELL).is_none()
        {
            g.state.legs.holders.extend(holder);
        }
        if !found? {
            break;
        }
    }
    Err(lose(g, BELL))
}

impl State {
    /// The keys that zap the Quest's nemesis with death, where he is near and in line.
    pub fn nemesis_ray(&self) -> Option<String> {
        let who = self.hero.role.info().nemesis;
        let him = self.view.monsters.iter().find(|m| m.is(&[who]))?;
        let near = him.at.dist(self.hero.at) <= SURE;
        near.then(|| self.death_ray(him.at, RAYS_KEPT)).flatten()
    }

    /// Whether the Quest's leader is an enemy before he let the hero in, or finds it on another side than it was born to: he never will.
    pub fn spurned(&self) -> bool {
        let angry = (self.sighting(self.hero.role.info().leader)).is_some_and(|s| !s.peaceful);
        let shut = angry || self.ruleset.finds_gear && self.turned() && self.in_branch(Branch::Quest);
        shut && !self.legs.quest.admitted && !self.pack.relics().bell
    }

    /// Whether it has a helm of opposite alignment on, which is cursed as it goes on. The leader sends away whoever is not of its first alignment, whatever
    /// it kills to please him (`quest.c` `is_pure`): a Caveman came to him for 230 s, from saves that all had the helm on.
    pub fn turned(&self) -> bool {
        let helm = |i: &Item| i.kind == Kind::HELM_OF_OPPOSITE_ALIGNMENT && i.on();
        self.pack.items.iter().any(helm)
    }
}

/// Kills that mend the alignment before a visit to the leader, and before one more. He asks for 20, and the game holds it under 10 and
/// one more for each 200 turns (`align.h`), so 20 comes only by a deed after turn 2,000. No player is shown how far short a hero is.
/// Of 182 visits in 20 races of five classes, 103 of 104 heroes with two such kills since were let in, 15 of 28 with one, and 2 of 50
/// with none, whatever else they had killed. A visit in vain costs a second, and the wait for a second kill 4.
const DEEDS: usize = 1;

/// Fights what mends the hero's alignment until it has made `kills` of that sort. More comes in time, or none: so many rests in a
/// row with nothing to walk to end it.
async fn earn(g: &mut Game, kills: usize, rests: usize) -> Result<(), Halt> {
    let mut idle = 0;
    for _ in 0..40 {
        let made = g.state.hero.slain.len();
        if made >= kills || idle >= rests {
            break;
        }
        let Some(foe) = besieger(&g.state, |k| g.state.mends(k)) else {
            idle += 1;
            rest(g, 20, 3).await?;
            continue;
        };
        idle = 0;
        walk_until(g, foe, "the siege", |s| s.hero.slain.len() > made || s.pressed(1)).await?;
        fight(g).await?;
    }
    Ok(())
}

/// The nearest foe of those that are `worth` a walk that the hero can come to.
fn besieger(s: &State, worth: impl Fn(Species) -> bool) -> Option<Square> {
    let boulders = s.boulders();
    let ways = Reach::new(s.level()?, s.hero.at, &s.way(&boulders));
    let foes = s.foes().filter(|m| m.species.is_some_and(&worth));
    let near = foes.filter_map(|m| Some((ways.cost(m.at)?, m.at))).min()?;
    Some(near.1)
}

/// The first turn he lets anyone in. He asks for an alignment of 20, and the game holds it under 10 and one more for each 200
/// turns (`align.h`). Lines that came at turn 1,000 were sent out through the portal ten times over.
const OPEN: i64 = 2000;

/// Walks to the leader, who lets in only a hero that has spoken with him.
async fn leader(g: &mut Game) -> Result<(), Halt> {
    let home = g.state.hero.place;
    let role = g.state.hero.role.info();
    let who = role.leader;
    while g.state.hero.turn < OPEN && g.state.on_level(home) {
        let turn = g.state.hero.turn;
        float_by_water(g).await?;
        fight(g).await?;
        // What hurts it from afar ends no wait: a pyrolisk's gaze burned a hero to death from full HP, and two more whose alignment
        // its death would not have mended.
        if g.state.hurt() && !g.state.spent() {
            heal(g).await?;
        }
        if g.state.hero.below(80)
            && let Some(foe) = besieger(&g.state, |_| true)
        {
            match walk_until(g, foe, "the siege", |s| s.pressed(1) || s.hurt()).await {
                Err(Halt::Stopped(_)) => {}
                came => came?,
            }
            // No rule strikes a unicorn of the hero's own colour, and beside one no turn went by.
            if g.state.pressed(1) && g.state.hero.turn > turn {
                continue;
            }
        }
        sit_out(g, OPEN - g.state.hero.turn).await?;
    }
    // Nor one under level 14: a Wizard drained to 13 on the way was sent out 28 times with two potions that would have done.
    drink_to(g, XL).await?;
    let slain = &g.state.hero.slain;
    let since = slain.iter().filter(|t| **t >= OPEN).count();
    let due = slain.len() + DEEDS.saturating_sub(since);
    earn(g, due, 6).await?;
    // The zombies round the temple of a chaotic Priest mend nothing: she was sent away six times. Other kinds come outside.
    // With none out there either she asks all the same.
    if g.state.hero.slain.len() < due && g.state.on_level(home) && g.state.legs.quest.refused.is_none() {
        g.state.legs.quest.refused = Some(due - DEEDS);
        return take_portal(g).await;
    }
    let seen = |s: &State| s.view.monsters.iter().find(|m| m.is(&[who])).map(|m| m.at);
    /// He may be at so many squares, by the ways a level may lie.
    const POSTS: usize = 4;
    // Seen and lost through the walls of his court on the way, he is only walked to again.
    let mut vain = 0;
    for _ in 0..60 {
        if vain >= 12 {
            break;
        }
        let turn = g.state.hero.turn;
        // The portal leaves a head that spins, and one step astray leads back through it.
        clear_head(g).await?;
        // A vortex swallowed a hero there, and let it go on the other side.
        if !g.state.on_level(home) {
            return Ok(());
        }
        let s = &g.state;
        // One whose post is no use to walk to is looked for elsewhere.
        let first = s.legs.quest.searched.len() < POSTS;
        let post = post(s, "leader", &s.legs.quest.searched).filter(|_| first);
        let to = seen(s).or(post).or_else(|| unsearched(s));
        let to = to.ok_or_else(|| Stop::NoWay("your Quest leader".to_owned()))?;
        // A hero went on talking to him while he struck it dead.
        if s.spurned() {
            return Err(Stop::NoWay("a Quest leader who is angry".to_owned()).into());
        }
        let near = |s: &State| seen(s).is_some_and(|at| at.beside(s.hero.at) || at != to);
        // He speaks first to a hero that comes beside him, and one he will not have yet is back outside the portal. One he sent
        // away earns his alignment before it goes back to him, so it is asked twice at most.
        if let Some(before) = g.state.legs.quest.refused {
            earn(g, before + DEEDS, 6).await?;
        }
        // A Rogue followed a besieger into the room behind his portal, which has no other way out. He is soon back on the portal.
        if behind_portal(&g.state, to) {
            return take_portal(g).await;
        }
        // Hippocrates has an island.
        float_to(g, to).await?;
        walk_until(g, to, "your Quest leader", near).await?;
        if !g.state.on_level(home) {
            g.state.legs.quest.refused = Some(g.state.hero.slain.len());
            return Ok(());
        }
        let beside = seen(&g.state).filter(|at| at.beside(g.state.hero.at));
        let Some(dir) = beside.and_then(|at| g.state.hero.at.toward(at)) else {
            if seen(&g.state).is_none() {
                let at = g.state.hero.at;
                g.state.legs.quest.searched.push(at);
                vain += 1;
            } else if g.state.hero.turn == turn {
                vain += 1;
            }
            continue;
        };
        vain += 1;
        g.keys(format!(r"#chat\r{}", dir.key())).await?;
        for _ in 0..6 {
            if g.state.legs.quest.admitted || g.state.view.status.is_some() {
                break;
            }
            g.keys(r"\r").await?;
        }
        if g.state.legs.quest.admitted {
            g.state.legs.quest.searched.clear();
            g.state.legs.quest.refused = None;
            return Ok(());
        }
        if !g.state.on_level(home) {
            g.state.legs.quest.refused = Some(g.state.hero.slain.len());
            return Ok(());
        }
    }
    g.state.legs.quest.searched.clear();
    Err(Stop::Stuck("the talk with your Quest leader".to_owned()).into())
}

/// The nearest square that a thing of the Quest may be at and that is out of sight of all those looked from.
fn post(s: &State, thing: &str, looked: &[Square]) -> Option<Square> {
    let all = s.level()?.places(thing);
    all.into_iter()
        .filter(|q| looked.iter().all(|p| p.dist(*q) > SURE))
        .min_by_key(|q| q.dist(s.hero.at))
}

/// How far off he is zapped at. A ray flies 7 squares at least.
const SURE: u8 = 7;

/// Death rays he is not zapped with: the guard keeps them for the Wizard and the high priest.
const RAYS_KEPT: u32 = 3;

/// Turns on the stairs up without him that show he is on another level.
const AWAY: i64 = 20;

/// Kills the nemesis. He waits at his post until he sees the hero, and hurt he goes to the up stairs to heal.
async fn nemesis(g: &mut Game) -> Result<(), Halt> {
    let place = g.state.hero.place;
    let who = g.state.hero.role.info().nemesis;
    let seen = |s: &State| s.view.monsters.iter().find(|m| m.is(&[who])).map(|m| m.at);
    let done = |s: &State| s.killed(who).is_some() || !s.on_level(place);
    // He waits until he sees the hero. A giant on the square sends the hero elsewhere, and is off it the next time.
    let mut looked = Vec::new();
    while g.state.sighting(who).is_none()
        && let Some(his) = post(&g.state, "boss", &looked)
    {
        looked.push(his);
        for _ in 0..2 {
            // Four squares off behind the walls of his tomb, an Archeologist went by him, and searched for 800 turns.
            let near = |s: &State| s.hero.at.dist(his) <= SURE && s.clear_to(his);
            let far = |s: &State| seen(s).is_none() && !near(s);
            let level = g.state.level().map(|l| l.supposing("boss", his));
            let near_him = level.and_then(|l| landing(&g.state, &l, his, 2));
            if let Some(at) = near_him.filter(|_| far(&g.state)) {
                // He may come while the ring goes on, and is fought where the hero stands: Kaen struck a Monk for 145 HP as she
                // went on with the hop, and it took her among his xorns.
                if aim(g).await?.is_some() && far(&g.state) {
                    hop(g, at).await?;
                }
            }
        }
    }
    if !done(&g.state) {
        float_by_water(g).await?;
    }
    // Hurt, he goes to the stairs, heals there and leaves by them: four games of one Knight followed Ixoth up and down for 1,000
    // turns. With the hero on them he comes to its side (`wizard.c` `tactics`). One that a ray kills is dead before.
    // On a level above it is the same at one of the two, the same each time (`choose_stairs`): from beside her on those he goes
    // nowhere, so it is the others once he blinked off from her there. Two Archeologists fought him at the wrong ones for 300 and 200
    // turns, whole again each time.
    let bottom = g.state.dungeon.bottom(Branch::Quest) == Some(place);
    let here = g.state.sighting(who).is_some_and(|s| s.at.place == place);
    let from = g.state.legs.quest.blinked_from.filter(|f| here && f.place == place);
    let stands = death_proof(who) && (bottom || from.is_some());
    let down = !bottom && from.is_some_and(|f| stairs_up(&g.state) == Some(f.at));
    if stands && !bottom && g.state.level().is_some_and(|l| l.way(!down).is_none()) {
        match look::way(g, !down).await {
            Err(Halt::Stopped(_)) => {}
            found => drop(found?),
        }
    }
    let his = |s: &State| match down {
        true => s.level()?.way(false).map(|w| w.at),
        false => stairs_up(s),
    };
    // Whether he has gone from her to heal since, above the bottom, which tells where he does.
    let since = g.state.legs.quest.blinked;
    let tells = |s: &State| !bottom && death_proof(who) && s.legs.quest.blinked > since && s.on_level(place);
    let stand = his(&g.state).filter(|_| stands);
    let mut comes = true;
    if let Some(up) = stand
        && g.state.hero.at != up
    {
        if bottom {
            comes = rouse(g, who).await?;
        }
        if done(&g.state) {
            return Ok(());
        }
        hop(g, up).await?;
    }
    // The published map may leave two squares for them, and now she sees which.
    let stand = stand.and_then(|_| his(&g.state));
    // Invisible, he is neither found nor zapped, and he cut a hero in two.
    if seen(&g.state).is_none() {
        see(g).await?;
    }
    if let Some(up) = stand {
        walk_until(g, up, "the stairs", done).await?;
        const TRIES: usize = 16;
        /// What his death counts, in hundredths of HP.
        const KILL: i64 = 300;
        let gain = move |t: &Tried<()>| if t.state.killed(who).is_some() { KILL } else { 0 };
        for _ in 0..3 {
            let left = g.state.sighting(who).is_none_or(|s| s.at.place != place);
            if done(&g.state) || left || !comes {
                break;
            }
            if tells(&g.state) && g.state.legs.quest.blinked_from.is_some_and(|f| f.at == up) {
                return Ok(());
            }
            match g
                .rehearse((TRIES, TRIES), "duel", KILL, gain, move |_, c| {
                    Box::pin(hold(c, up, who))
                })
                .await
            {
                // One that does not come is looked for.
                Err(Halt::Stopped(_)) => break,
                fought => drop(fought?),
            }
        }
    }
    // Since when she has stood on the stairs up without him.
    let mut stood = None;
    for _ in 0..24 {
        if done(&g.state) {
            return Ok(());
        }
        // Hurt below a third he flees up them. Six seats of a Knight's race searched a level he had left, through 29 games.
        if g.state.sighting(who).is_some_and(|s| s.at.place != place) || tells(&g.state) {
            return Ok(());
        }
        let last = g.state.sighting(who).filter(|s| s.at.place == place);
        // From stairs he blinked off he did not leave: an Archeologist went down for him from the level he was on, and up again.
        let blinked = last.is_some_and(|s| g.state.legs.quest.blinked.is_some_and(|t| t >= s.turn));
        let last = last.map(|s| s.at.at);
        let saw = seen(&g.state).is_some();
        let up = stairs_up(&g.state);
        if g.state.eluded() {
            break;
        }
        if saw {
            g.state.legs.quest.searched.clear();
        }
        // The stairs of the Rogue's last level are in another part of it than his nemesis, who comes to a hero that waits in his.
        let new = |at: &Square| !g.state.legs.quest.searched.contains(at) && comes_to(&g.state, *at);
        // One that never saw the hero is still at his post, and in a dark room is not seen from its door. Hurt, he comes to the
        // stairs, and healed to the hero, wherever it is.
        let post = seat(&g.state).filter(|at| last.is_none_or(|l| l == *at)).filter(new);
        let waits = !saw && last.is_some() && post.is_none() && up == Some(g.state.hero.at);
        let turn = g.state.hero.turn;
        let since = if waits { *stood.get_or_insert(turn) } else { turn };
        if !waits {
            stood = None;
        }
        let known = post.or(up.filter(|at| last.is_some() && (waits || new(at))));
        // Neither there nor where he was last, he is looked for all over: one that heals comes back to them.
        let to = seen(&g.state)
            .filter(|at| comes_to(&g.state, *at))
            .or(known.filter(|at| waits || new(at)))
            .or(last.filter(new));
        let to = to.or_else(|| unsearched(&g.state));
        // He is not here: he took the stairs, and comes to a hero on his own level. One was looked for here for 14,000 turns,
        // and stood on the level above. He heals on the same stairs each time, up or down: a Caveman looked for a Chromatic
        // Dragon that left by those down here and above, for 850 turns.
        let ways = [true, false].into_iter();
        let ways = ways.filter_map(|up| g.state.level().and_then(|l| l.way(up)));
        // Those down count once the hero has seen them: where he was last is gone to first, and shows them.
        let below = g.state.stairs(false).into_iter().map(|w| w.at);
        let below: Vec<Square> = below.chain([g.state.hero.at]).collect();
        let ways = ways.filter(|w| (w.up || below.contains(&w.at)) && comes_to(&g.state, w.at));
        let ways: Vec<Stairs> = ways.collect();
        // An Archeologist searched for the Minion of Huhetotl for 600 turns where he no longer was, in 4 games of 16.
        let gone = ways.iter().find(|w| w.up && turn >= since + AWAY);
        let out = gone
            .or_else(|| ways.iter().min_by_key(|w| last.map(|at| w.at.dist(at))))
            .copied();
        // Nor always does the game say so: Nalzok was last seen on the stairs themselves, and looked for here for 900 turns.
        let left = out.is_some_and(|w| last == Some(w.at)) && !saw && !blinked;
        if let Some(out) = out.filter(|w| (to.is_none() || left || gone.is_some()) && w.at == g.state.hero.at) {
            let gone = gone.is_some();
            g.state.legs.quest.searched.clear();
            take_stairs(g, out.at, out.up).await?;
            if gone {
                g.state.comes(who, g.state.hero.turn);
            }
            return rest(g, 20, 2).await;
        }
        let Some(to) = to.or(out.map(|w| w.at)) else {
            g.state.legs.quest.searched.clear();
            rest(g, 20, 2).await?;
            continue;
        };
        if !seen(&g.state).is_some_and(|at| at.beside(g.state.hero.at)) {
            // The lava round Surtur's castle keeps a hero in or out while both its bridges are up.
            if cut_off(&g.state, to)
                && let Some(at) = g.state.level().and_then(|l| landing(&g.state, l, to, 2))
            {
                hop(g, at).await?;
            }
            // The levels above Ixoth's are a swamp.
            float_to(g, to).await?;
            float_by_water(g).await?;
            if seen(&g.state).is_none() {
                see(g).await?;
            }
        }
        let near = |s: &State| {
            done(s)
                || s.nemesis_ray().is_some()
                || seen(s).is_some_and(|at| at.beside(s.hero.at) || !saw && at.dist(to) > 1)
        };
        match walk_until(g, to, "the Quest's nemesis", near).await {
            // A boulder that does not move shuts one room, not the others.
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) if !saw => {
                g.state.legs.quest.searched.push(to);
                continue;
            }
            went => went?,
        }
        for _ in 0..12 {
            if done(&g.state) {
                return Ok(());
            }
            // A Monk's sword misses him 93 times in 100. Her seat goes on from before he put that cloak on.
            if g.state.hero.role == Role::Monk && g.state.ray_proof.contains(&who) {
                return Err(lose(g, BELL));
            }
            if g.state.hurt() && !g.state.spent() {
                heal(g).await?;
            } else if let Some(keys) = g.state.nemesis_ray() {
                g.keys(keys).await?;
            } else if g.state.foes_in(1).next().is_some() {
                fight(g).await?;
            } else {
                break;
            }
        }
        if seen(&g.state).is_none() {
            let at = g.state.hero.at;
            g.state.legs.quest.searched.push(at);
            if Some(at) == up {
                rest(g, 20, 2).await?;
            }
        }
    }
    g.state.legs.quest.searched.clear();
    Err(Stop::Stuck("the search for the Quest's nemesis".to_owned()).into())
}

/// The stairs up of this level, as seen or as NetHack's own map of it has them.
fn stairs_up(s: &State) -> Option<Square> {
    let seen = s.level()?.way(true).map(|w| w.at);
    seen.or_else(|| post(s, "up", &[]))
}

/// Stays by him until he moves. A hero gone before that waited for him on the stairs in vain. Says whether it saw him: an Archeologist
/// made him out only as she landed by him, and waited on the stairs for 150 turns.
async fn rouse(g: &mut Game, who: Species) -> Result<bool, Halt> {
    let mut first = None;
    for _ in 0..8 {
        let s = &g.state;
        let him = s.view.monsters.iter().find(|m| m.is(&[who]));
        let Some(at) = him.map(|m| m.at) else {
            rest(g, 1, 1).await?;
            continue;
        };
        if at != *first.get_or_insert(at) {
            break;
        }
        let from = s.hero.at;
        if let Some(direction) = from.toward(at).filter(|_| at.beside(from)) {
            let hp = s.floor();
            g.play(Request::Fight {
                direction,
                count: 1,
                hp,
            })
            .await?;
        } else {
            walk_until(g, at, "the Quest's nemesis", |s| s.hero.at != from).await?;
        }
    }
    Ok(first.is_some())
}

/// Fights him from the stairs.
async fn hold(g: &mut Game, up: Square, who: Species) -> Result<(), Halt> {
    const ROUNDS: usize = 60;
    /// Turns he may stay away.
    const AWAY: i64 = 40;
    let (place, mut met, mut walks) = (g.state.hero.place, g.state.hero.turn, false);
    for _ in 0..ROUNDS {
        let s = &g.state;
        let turn = s.hero.turn;
        if s.killed(who).is_some() || !s.on_level(place) || turn > met + AWAY {
            break;
        }
        let his = s.view.monsters.iter().find(|m| m.is(&[who])).map(|m| m.at);
        let fit = s.view.prompt.is_none() && s.view.status.is_some() && (!s.hurt() || s.spent());
        let beside = his
            .filter(|at| at.beside(s.hero.at))
            .and_then(|at| s.hero.at.toward(at));
        met = if beside.is_some() { turn } else { met };
        let off = s.hero.at.dist(up);
        let taken = s.monster_at(up).is_some();
        if !fit {
            steady(g).await?;
        } else if let Some(back) = s.hero.at.toward(up).filter(|_| off == 1) {
            // Knocked off them, or bitten off by a tengu. A quasit may have them by now.
            if taken {
                let hp = s.floor();
                g.play(Request::Fight {
                    direction: back,
                    count: 4,
                    hp,
                })
                .await?;
            } else {
                g.keys(back.key()).await?;
            }
        } else if off > 1 && !taken && !walks {
            let at = s.hero.at;
            hop(g, up).await?;
            // With no wand left to hop by, it walks.
            walks = g.state.hero.at == at;
            see(g).await?;
        } else if off > 1 && !taken && beside.is_none() {
            float_to(g, up).await?;
            walk_until(g, up, "the stairs", |s| s.pressed(1)).await?;
        } else if let Some(direction) = beside {
            let hp = s.floor();
            g.play(Request::Fight {
                direction,
                count: 4,
                hp,
            })
            .await?;
        } else if s.pressed(1) {
            steady(g).await?;
        } else {
            rest(g, 5, 1).await?;
        }
    }
    Ok(())
}

/// The next square to look for him from: of those the hero can come to, out of sight of all it has looked from, the nearest
/// to the middle of the level, and those behind a boulder last. The Minion of Huhetotl waited in a room whose one door had a boulder
/// before it, and an Archeologist went round the rest six times over: 22 games of 32 gave up on the Bell there.
fn unsearched(s: &State) -> Option<Square> {
    /// How far a lit or a felt monster is made out.
    const SIGHT: u8 = 7;
    let level = s.level()?;
    let middle = level.middle()?;
    let map = s.view.map();
    let drawn = |q: Square| map.as_ref().map_or(' ', |m| m.at(q));
    let wall = |q: Square| matches!(drawn(q), '|' | '-');
    let looked = |p: &Square, q: Square| p.dist(q) <= SIGHT && (drawn(q) != ' ' || !between(*p, q).any(wall));
    let new = |q: &Square| !s.legs.quest.searched.iter().any(|p| looked(p, *q));
    let next = |boulders: &[Square]| {
        let ways = search_ways(s, level, s.hero.at, boulders);
        let open = level.squares(Terrain::Floor).filter(|q| ways.cost(*q).is_some());
        open.filter(new).min_by_key(|q| q.dist(middle))
    };
    next(&s.boulders()).or_else(|| next(&[]))
}

/// The squares on the line from one to another.
fn between(from: Square, to: Square) -> impl Iterator<Item = Square> {
    let far = i16::from(from.dist(to));
    let on = move |a: u8, b: u8, n: i16| {
        let (a, b) = (i16::from(a), i16::from(b));
        (2 * (a * (far - n) + b * n) + far) / (2 * far)
    };
    (1..far).filter_map(move |n| Square::on_map(on(from.x, to.x, n), on(from.y, to.y, n)))
}

/// Where the nemesis waits.
fn seat(s: &State) -> Option<Square> {
    post(s, "boss", &[])
}

/// Where to teleport to for a square: `off` squares from it, in line with it, and as far from water and lava as may be, or some
/// squares further off where all the near ones lie beside them. Three heroes landed with Surtur's lava beside them, and a giant's
/// first blow knocked them into it. No one lands on a trap, and who aims at a boulder or a monster lands anywhere: one hero was
/// thrown out of the keep it stood in.
fn landing(s: &State, level: &Level, by: Square, off: u8) -> Option<Square> {
    let boulders = s.boulders();
    let free = |q: &Square| level.trap(*q).is_none() && !boulders.contains(q) && s.monster_at(*q).is_none();
    // Surtur's castle is the same in every game, 17 rows of it, but the lava around falls anew: there only what was seen counts.
    let (unseen, middle) = (s.unseen(), level.middle());
    let known = |q: &Square| !unseen.contains(q) || middle.is_some_and(|m| q.dist(m) <= 8);
    let wet: Vec<Square> = (level.squares(Terrain::Lava))
        .chain(level.squares(Terrain::Water))
        .filter(known)
        .collect();
    let shore = |q: &Square| wet.iter().map(|w| w.dist(*q)).min().unwrap_or(u8::MAX);
    let far = |q: &Square| q.dist(by) + if shore(q) < 2 { 3 } else { 0 };
    let floor = level.squares(Terrain::Floor).filter(|q| q.dist(by) >= off && free(q));
    // The side of the middle, where all else is alike. The Minion of Huhetotl's altar is by the outer wall of its room, and an
    // Archeologist landed behind that wall, two squares from him, and saw nothing.
    let out = |q: &Square| middle.map(|m| q.dist(m));
    floor.min_by_key(|q| (far(q), by.toward(*q).is_none(), Reverse(shore(q)), out(q)))
}

/// Whether lava, water or walls lie on every way to a square. A boulder only wants a push.
fn cut_off(s: &State, to: Square) -> bool {
    let way = Way {
        secrets: true,
        ..s.way(&[])
    };
    s.level()
        .is_some_and(|l| Reach::new(l, s.hero.at, &way).cost(to).is_none())
}

/// Jumps to a level in parts that no way joins, as a copy did that landed where it can come to a square. The stairs of the
/// Rogue's nemesis come out in another part than his, and one jump in three lands in it: three games were lost there.
async fn land_by(g: &mut Game, place: Place, to: fn(&State) -> Option<Square>) -> Result<(), Halt> {
    const LANDINGS: usize = 8;
    const SETS: usize = 4;
    let depth = g.state.dungeon.depth(place);
    // No copy wishes.
    if g.state.pack.count(Kind::SCR_TELEPORTATION) == 0 {
        obtain(g, Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION)).await?;
    }
    for _ in 0..SETS {
        let set = g.copies(LANDINGS, "jump", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                if i > 0 {
                    c.play(Request::after(i as u16 - 1, WAIT)).await?;
                }
                jump(c, depth).await
            })
        });
        let right = |t: &Tried<()>| !t.died() && t.state.on_level(place) && leads_to(&t.state, to);
        let best = set
            .hurried()
            .best(|t| if right(t) { Verdict::Take } else { Verdict::Never });
        if let Some(landed) = best.await {
            return g.replay(landed.log).await.map(|_| ());
        }
        // A jump out of the wrong part and in again takes longer than another set.
        rest(g, LANDINGS as u8, 1).await?;
    }
    jump(g, depth).await
}

/// Whether the hero can walk or float to a square of its level.
fn leads_to(s: &State, to: fn(&State) -> Option<Square>) -> bool {
    let leads = |l: &Level| to(s).is_some_and(|to| afloat(s, l, s.hero.at).cost(to).is_some());
    s.level().is_some_and(leads)
}

/// Whether the portal, which no walk steps on, is on the only way to a square.
pub fn behind_portal(s: &State, to: Square) -> bool {
    let leads = |l: &Level, from: Square| search_ways(s, l, from, &s.boulders()).cost(to).is_some();
    s.level().is_some_and(|l| {
        let portal = l.trap_of(TrapKind::MagicPortal);
        !leads(l, s.hero.at) && portal.is_some_and(|p| leads(l, p.at))
    })
}

/// Whether the hero can come to a square: by the wand, on foot or afloat. Only the Rogue's last level is in parts: the gaps in the
/// rings round the Samurai's nemesis are not seen till she stands before them.
fn comes_to(s: &State, at: Square) -> bool {
    let leads = |l: &Level| afloat(s, l, s.hero.at).cost(at).is_some();
    s.hero.role != Role::Rogue || !s.barred.contains(&s.hero.place) || s.level().is_some_and(leads)
}

/// Every way from a square of a level, over water where the hero has the ring for it.
fn afloat(s: &State, level: &Level, from: Square) -> Reach {
    Reach::new(
        level,
        from,
        &Way {
            floats: s.hero.floats() || s.pack.ring(Kind::RIN_LEVITATION),
            secrets: true,
            ..s.way(&[])
        },
    )
}

/// Every way the hero can walk from a square here, by hidden doors too, and not past these boulders.
fn search_ways(s: &State, level: &Level, from: Square, boulders: &[Square]) -> Reach {
    Reach::new(
        level,
        from,
        &Way {
            secrets: true,
            ..s.way(boulders)
        },
    )
}

/// Leaves the Quest for the level its portal stands on.
pub async fn leave(g: &mut Game) -> Result<(), Halt> {
    let home = Place::new(Branch::Quest, 1);
    let portal = |s: &State| Some(s.level()?.trap_of(TrapKind::MagicPortal)?.at);
    // The caves of the Caveman's first level are in parts, the same in every game (`Cav-strt.lua`), and two games of two races
    // landed in the wrong one.
    let parted = g.state.hero.role == Role::Caveman;
    for again in [true, false] {
        if parted && g.state.on_level(home) && !leads_to(&g.state, portal) {
            jump(g, g.state.depth() + 1).await?;
        }
        if !g.state.on_level(home) {
            if parted {
                land_by(g, home, portal).await?;
            } else {
                jump(g, g.state.dungeon.depth(home)).await?;
            }
        }
        match take_portal(g).await {
            // It lands elsewhere the next time.
            Err(Halt::Stopped(Stop::NoWay(_))) if again => jump(g, g.state.depth() + 1).await?,
            took => return took,
        }
    }
    Ok(())
}
