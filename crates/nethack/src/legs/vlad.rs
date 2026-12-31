//! Past the Dungeons' bottom by one jump, and on to Vlad's Tower: up its ladders, the fight with him, the Candelabrum and its
//! candles.

use std::ops::RangeInclusive;
use std::sync::Arc;

use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Species};
use crate::fight::duel;
use crate::geom::{Branch, Dir, Place, Square};
use crate::kit::Wish;
use crate::legs::invoke::hop;
use crate::legs::{lose, quest, recover, sought};
use crate::look;
use crate::map::route::route;
use crate::map::{Door, Stairs, Terrain};
use crate::moves::{jump, mend, obtain, rest, see, steady, take_out, take_stairs, tried_door, walk_to, walk_until};
use crate::no_wishscum::{castle, scribe, shape};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::request::WAIT;
use crate::state::{Bless, Form, Prop, State};
use crate::text::Hunger;

/// A jump from the Dungeons that asks for a level past their last lands in the Valley, and one from Gehennom above the Sanctum.
pub const DEEPEST: i16 = 60;

/// With the Bell to the Valley, from the Quest or above.
pub async fn valley(g: &mut Game) -> Result<(), Halt> {
    if g.state.in_branch(Branch::Quest) {
        quest::leave(g).await?;
    }
    if g.state.ruleset.finds_gear {
        return castle::fall(g).await;
    }
    jump(g, DEEPEST).await
}

/// The levels of Gehennom Vlad's Tower may rise from (`dungeon.lua`).
const BELOW: RangeInclusive<u8> = 9..=13;

/// The stairs of this level that lead up to it, or the two that may, those first that lead nowhere yet: only one of them leads to the level above.
/// A Valkyrie had both down for that, and looked for the way up for a minute.
pub fn ways_up(s: &State) -> Vec<Square> {
    let below = s
        .dungeon
        .way_into(Branch::Vlad)
        .is_some_and(|(below, _)| s.on_level(below));
    let Some(level) = s.level().filter(|_| below) else {
        return Vec::new();
    };
    if let Some(known) = level.way_into(Branch::Vlad) {
        return vec![known];
    }
    let mut ups: Vec<_> = level
        .stairs
        .iter()
        .filter(|w| w.up && !w.ladder && level.leads_on(w))
        .collect();
    // Where both are down for it, the one it came back by goes last: no copy looks first where wishes are not fished for.
    ups.sort_unstable_by_key(|w| (w.to.is_some(), w.at == s.hero.at, w.at));
    if ups.len() > 1 {
        ups.into_iter().map(|w| w.at).collect()
    } else {
        Vec::new()
    }
}

fn rises(s: &State) -> bool {
    !ways_up(s).is_empty()
}

/// Goes up into it. Of the level's two stairs up NetHack shows no difference, so copies go up both, and the hero up those that led
/// there.
async fn go_up(g: &mut Game) -> Result<(), Halt> {
    let ways = ways_up(&g.state);
    let first = *ways.first().ok_or_else(|| Stop::NoWay("Vlad's Tower".to_owned()))?;
    if ways.len() > 1 {
        const EACH: usize = 4;
        let set = g.copies(EACH * ways.len(), "a look up the stairs", move |i, c| {
            let (way, slips) = (ways[i % ways.len()], i / ways.len());
            Box::pin(async move {
                c.copy = true;
                // All four of one hero rolled the same dice, and died on the way of the same fire vortex.
                if slips > 0 {
                    c.play(c.state.shifted(slips, r"\e")).await?;
                }
                take_stairs(c, way, true).await
            })
        });
        let there = |t: &Tried<()>| match t.out {
            Ok(()) if t.state.in_branch(Branch::Vlad) => Verdict::Take,
            _ => Verdict::Never,
        };
        let best = set.best(there).await;
        g.hear();
        if let Some(best) = best {
            return g.replay(best.log).await.map(|_| ());
        }
    }
    take_stairs(g, first, true).await
}

/// Takes the Candelabrum from Vlad, from anywhere in Gehennom: from where he fell, or from whoever took it up there.
pub async fn candelabrum(g: &mut Game) -> Result<(), Halt> {
    g.state.hunts(CANDELABRUM);
    if g.state.dungeon.way_into(Branch::Vlad).is_none() {
        let levels = |s: &State| {
            BELOW
                .map(|l| s.dungeon.depth(Place::new(Branch::Gehennom, l)))
                .collect()
        };
        let found = look::seek_out(g, "Vlad's Tower", levels, None, rises, |_| false, look::SEEKS).await;
        sought(g, CANDELABRUM, found)?;
    }
    for _ in 0..40 {
        if g.state.pack.relics().candelabrum {
            g.state.legs.hunt = None;
            return Ok(());
        }
        if g.state.eluded() {
            break;
        }
        let holder = g.state.legs.holder(CANDELABRUM);
        let fell = match holder {
            Some(h) => h.dead.then_some(h.at),
            None => g.state.fell(VLAD),
        };
        if let Some(fell) = fell {
            travel(g, fell.place).await?;
            g.state.legs.forget(CANDELABRUM);
            if !recover(g, CANDELABRUM, &["candelabrum"], fell.at, '(', true).await? {
                return Err(lose(g, CANDELABRUM));
            }
        } else if let Some(h) = holder.filter(|h| h.species != VLAD) {
            travel(g, h.at.place).await?;
            if !duel(g, h.species, Some(h.at.at), u32::MAX).await? {
                g.state.legs.felled(h.species, h.at);
            }
        } else if let Some(there) = whereabouts(&g.state) {
            travel(g, there).await?;
            // Out of his tower he leaves by stairs the hero may not have seen: lines went up and down in it for 900 turns.
            if !g.state.in_branch(Branch::Vlad) {
                look::more_stairs(g, look::SHORT).await;
            }
            mend(g, 80).await?;
            // A stuffed worm swallows nobody (`uhitm.c` `gulpum`): a Tourist fought him as a lich and died of that eight times. A new body's
            // stomach is but full.
            let s = &g.state;
            if s.ruleset.finds_gear && s.hero.hunger == Hunger::Satiated && s.remakes() > 2 {
                shape::renew(g).await?;
            }
            // The last charge may go on him, and one on its paper brings more.
            if g.state.ruleset.finds_gear {
                scribe::stock(g).await?;
            }
            // He may have died in that already. A line then waited for him 200 turns, and something took what he left.
            if g.state.fell(VLAD).is_none() {
                vlad(g).await?;
            }
        } else {
            g.state.legs.vlad.missed.clear();
        }
    }
    Err(Stop::Stuck("the search for Vlad".to_owned()).into())
}

impl State {
    /// Whether it can jump, and holds a scroll for that beside those for the Wizard's level and the square's. A hunt for Vlad
    /// read six, and the line died on its way down to the square without one. A jump out of the tower takes another after it: to
    /// where he is.
    fn spares_jump(&self) -> bool {
        let relics = self.pack.relics();
        let hunts = !relics.candelabrum && self.in_branch(Branch::Vlad);
        let kept = 1 + u32::from(!relics.book) + u32::from(hunts);
        self.steers() && self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > kept
    }
}

/// Goes to a level of his tower or of Gehennom.
pub async fn travel(g: &mut Game, to: Place) -> Result<(), Halt> {
    let no_way = || Stop::NoWay("Vlad's Tower".to_owned());
    let (below, _) = g.state.dungeon.way_into(Branch::Vlad).ok_or_else(no_way)?;
    while !g.state.on_level(to) {
        // On the way to look for him elsewhere. The Healer climbed on past him to his tower.
        if g.state.sees(VLAD, 8) {
            let here = g.state.hero.place;
            g.state.legs.vlad.missed.retain(|m| *m != here);
            return Ok(());
        }
        let level = g.state.level();
        if g.state.in_branch(Branch::Vlad) && to.branch == Branch::Vlad {
            let up = to.level < g.state.hero.place.level;
            let ladder = look::way(g, up).await?;
            take_stairs(g, ladder, up).await?;
        } else if g.state.in_branch(Branch::Vlad) {
            leave_tower(g, g.state.dungeon.depth(to)).await?;
        } else if to.branch == Branch::Vlad && g.state.on_level(below) {
            let looked = look::look_about(g, "the stairs to Vlad's Tower", rises).await;
            // A mimic had looked like a second stair up, and a Caveman looked for it for minutes one level above the true ones.
            if matches!(looked, Err(Halt::Stopped(Stop::NoWay(_)))) && !rises(&g.state) {
                Arc::make_mut(&mut g.state.dungeon).unlearn(Branch::Vlad);
                g.state.found.vain.remove("Vlad's Tower");
            }
            looked?;
            go_up(g).await?;
        } else if let Some(way) = level.and_then(|l| l.stairs.iter().copied().find(|w| w.to == Some(to))) {
            take_stairs(g, way.at, way.up).await?;
        } else {
            let next = if to.branch == Branch::Vlad { below } else { to };
            let depth = g.state.dungeon.depth(next);
            // The way to him from afar is worth one all the same.
            if g.state.spares_jump() || g.state.depth().abs_diff(depth) > 2 {
                jump(g, depth).await?;
            } else {
                walk_to(g, depth).await?;
            }
        }
    }
    Ok(())
}

/// Leaves his tower for the way to a level of Gehennom. A jump from it goes no deeper than its last level, but one to above its
/// top lands in Gehennom.
pub async fn leave_tower(g: &mut Game, to: i16) -> Result<(), Halt> {
    while g.state.in_branch(Branch::Vlad) {
        let above = g.state.dungeon.depth(Place::new(Branch::Vlad, 1)) - 1;
        let level = g.state.level();
        let down = level.and_then(|l| l.way(false).map(|s| s.at).or_else(|| l.way_into(Branch::Gehennom)));
        match down {
            _ if g.state.spares_jump() && level.is_none_or(|l| l.way_into(Branch::Gehennom).is_none()) => {
                jump(g, above.min(to)).await?
            }
            Some(at) => match take_stairs(g, at, false).await {
                // Two boulders shut a Tourist in on its lowest level. She kept her two scrolls for the way after it, and was given up.
                Err(Halt::Stopped(Stop::NoWay(_))) => jump(g, above.min(to)).await?,
                // The next is by a leap, if it has one to spare (`tower.rs` `vault`).
                Err(Halt::Stopped(why @ Stop::Stuck(_))) => {
                    g.state.found.hemmed = Some(g.state.hero.place);
                    return Err(why.into());
                }
                done => done?,
            },
            None => return Err(Stop::NoWay("the way out of Vlad's Tower".to_owned()).into()),
        }
    }
    Ok(())
}

const VLAD: Species = Species::VLAD_THE_IMPALER;
const CANDELABRUM: Kind = Kind::CANDELABRUM_OF_INVOCATION;

/// The level to look for him on: where he was last seen, else at the top, on his throne. Hurt he leaves by a stair to heal, out
/// of his tower too, so where the stairs of that level lead is next, the nearest to him first. `None` once he was missed on all.
fn whereabouts(s: &State) -> Option<Place> {
    let floor = |l: u8| Place::new(Branch::Vlad, l);
    let tower = (1..=s.dungeon.bottom(Branch::Vlad)?.level).map(floor);
    let (below, _) = s.dungeon.way_into(Branch::Vlad)?;
    let last = s.sighting(VLAD).map(|v| v.at);
    let ways = last.map_or(Vec::new(), |v| stairs(s, v.place, v.at));
    let led = ways.into_iter().filter_map(|w| w.to);
    let mut order = last.map(|v| v.place).into_iter().chain(led).chain(tower).chain([below]);
    order.find(|l| !s.legs.vlad.missed.contains(l))
}

/// The stairs and ladders of a level, the nearest to a square first.
fn stairs(s: &State, place: Place, at: Square) -> Vec<Stairs> {
    let mut all = s.dungeon.level(place).map_or(Vec::new(), |l| l.stairs.clone());
    all.sort_by_key(|w| w.at.dist(at));
    all
}

/// Fights him on this level, and notes one he is not met on.
async fn vlad(g: &mut Game) -> Result<(), Halt> {
    let here = g.state.hero.place;
    let seen = |s: &State| s.sighting(VLAD).map(|s| s.turn);
    loop {
        let (before, turn) = (seen(&g.state), g.state.hero.turn);
        if at_stairs(g, VLAD, 6).await? {
            return Ok(());
        }
        // He was beside her a moment ago. A Healer took the stairs all the same, and fought what was below for 340 turns.
        let now = g.state.hero.turn;
        let about = (g.state.sighting(VLAD)).is_some_and(|v| v.turn >= now - 5 && v.at.place == here);
        if now > turn && about && g.state.on_level(here) && !g.state.eluded() {
            continue;
        }
        // Seen since, he is still about: at stairs of this level that the hero has not seen, or just off it. A Healer who knew two of
        // three left him on such a level, and looked for him for 700 turns.
        if seen(&g.state) != before {
            g.state.legs.vlad.missed.clear();
            if !g.state.in_branch(Branch::Vlad) && look::more_stairs(g, look::LOOK).await {
                continue;
            }
        }
        g.state.legs.vlad.missed.push(here);
        return Ok(());
    }
}

/// Fights one that heals at its stairs, on this level. Struck, it is at them the next turn, one set on each level, and leaves by them
/// when it is all but dead. From on top of them it is struck again and again, for it then comes beside the hero. Says whether it
/// died: not when it is not on the level.
pub async fn at_stairs(g: &mut Game, foe: Species, fights: usize) -> Result<bool, Halt> {
    /// What its death counts, and that it is gone, in hundredths of HP.
    const KILL: i64 = 300;
    /// For one in found gear it is worth the armor that falls off a worm, and a level or two.
    const DEAR: i64 = 10_000;
    const GONE: i64 = 50;
    /// One of the eight or so blows it takes to kill him, for a hero in found gear.
    const BLOW: i64 = 8;
    /// The body it fights him in, once that is worn down.
    const BODY: i64 = 100;
    let dead = g.state.kills_of(foe);
    // One in found gear wins no such fight at one go. It goes on every few turns as the copy that hurt him most for the least.
    let finds = g.state.ruleset.finds_gear;
    let (copies, fights, kill) = if finds { (64, 40, DEAR) } else { (16, fights, KILL) };
    for _ in 0..fights {
        if finds && foe == VLAD {
            // Apart from this one, whose own frame is large enough: a test ran out of stack.
            Box::pin(unshut(g)).await?;
            shape::wrest(g, Form::Worm).await?;
        }
        if finds && g.state.hero.form.is_none() {
            shape::turn(g, Form::Lich).await?;
        }
        let changed = g.state.hero.form.is_some();
        let gain = move |t: &Tried<(bool, i64)>| match t.out {
            _ if t.state.kills_of(foe) > dead => kill,
            Ok((false, _)) => -GONE,
            Ok((_, blows)) if finds => {
                BLOW * blows
                    - if changed && t.state.hero.form.is_none() {
                        BODY
                    } else {
                        0
                    }
            }
            _ => 0,
        };
        let turn = g.state.hero.turn;
        let met = g
            .rehearse((copies, copies), "a fight at its stairs", kill, gain, move |i, c| {
                Box::pin(corner(c, i, foe))
            })
            .await?;
        // No copy that ends as one missed him.
        if g.state.hero.form == Some(Form::Worm) {
            g.state.slain(foe);
        }
        tracing::info!(?met, hp = g.state.hero.hp, form = ?g.state.hero.form, at = ?g.state.hero.at, holds = ?holds(&g.state, foe), turn = g.state.hero.turn, said = ?g.state.view.messages, foes = %g.state.about(), "a fight at its stairs");
        if g.state.kills_of(foe) > dead {
            return Ok(true);
        }
        if met.is_some_and(|(met, _)| !met) {
            return Ok(false);
        }
        // The best of them had not moved, and the next ones would not either: a Tourist stood so for a minute, Vlad out of sight.
        if finds && g.state.hero.turn == turn && g.state.view.prompt.is_none() {
            g.play(Request::search(5)).await?;
        }
    }
    Err(Stop::Stuck(format!("the fight with {foe}")).into())
}

/// Opens the one way out of a closet that it waits in. He comes beside whoever has a free square beside it (`wizard.c` `tactics`), and with the door
/// closed there is none: a Tourist who had come in through the wall as a xorn waited there for four minutes as a worm, which opens nothing.
async fn unshut(g: &mut Game) -> Result<(), Halt> {
    const TRIES: usize = 10;
    for _ in 0..TRIES {
        let s = &g.state;
        let free = s.view.prompt.is_none() && !s.view.engulfed;
        let Some((dir, at, locked)) = s.shut_in().filter(|_| free) else {
            return Ok(());
        };
        if s.hero.form.is_some_and(|f| !f.hands()) && !shape::remake(g, Form::Lich).await? {
            return Ok(());
        }
        let place = g.state.hero.place;
        // Walked at, it opens, and one that is locked says so.
        let keys = if locked {
            format!(r"\x04{}", dir.key())
        } else {
            dir.key().to_string()
        };
        g.keys(keys).await?;
        tried_door(g, place, at);
        tracing::info!(?dir, locked, said = ?g.state.view.messages, text = %g.state.progress().summary, "opens its closet");
    }
    Ok(())
}

impl State {
    /// The closed door beside it, and whether that is locked, where no other square about it is open.
    pub fn shut_in(&self) -> Option<(Dir, Square, bool)> {
        let level = self.level()?;
        let mut door = None;
        for (dir, at) in self.hero.at.around() {
            match level.terrain(at) {
                Terrain::Door(d @ (Door::Closed | Door::Locked)) => door = Some((dir, at, d == Door::Locked)),
                _ if level.open(at) => return None,
                _ => {}
            }
        }
        // No door is gone through aslant.
        door.filter(|(_, at, _)| at.x == self.hero.at.x || at.y == self.hero.at.y)
    }
}

/// One try at him: wakes him, takes his stairs and strikes him from there. Every other copy goes to them without a blow, for he
/// leaves by them all but dead, and stands beside them till then. Says whether he is on the level, and how many blows hit him. One in
/// found gear stops soon after the first.
async fn corner(g: &mut Game, i: usize, foe: Species) -> Result<(bool, i64), Halt> {
    /// Turns that one in found gear fights on for.
    const TURNS: i64 = 4;
    const ROUNDS: usize = 60;
    /// How long it stands in one place on its way to them, in turns that pass and moves that pass none.
    const STANDS: usize = 12;
    let (here, dead) = (g.state.hero.place, g.state.kills_of(foe));
    let throne = g.state.level().and_then(|l| l.squares(Terrain::Throne).next());
    let mut holds = holds(&g.state, foe);
    // He sits on his throne till he sees the hero.
    let mut woken = throne.is_none() || g.state.sighting(foe).is_some_and(|v| Some(v.at.at) != throne);
    // Whether the first of them is known for his, a blow from there was the last thing done, and how often he then stayed away.
    let (mut known, mut struck, mut strayed) = (false, false, 0);
    let (mut rests, mut stood, mut stands) = (0, (g.state.hero.at, 0), 0);
    let mut hopped = false;
    let (mut blows, mut first) = (0, None);
    let finds = g.state.ruleset.finds_gear;
    for _ in 0..ROUNDS {
        let s = &g.state;
        let over = first.is_some_and(|t| finds && s.hero.turn >= t + TURNS);
        if over || s.kills_of(foe) > dead || !s.on_level(here) {
            return Ok((true, blows));
        }
        let Some(&hold) = holds.first().filter(|_| !s.eluded()) else {
            return Ok((false, blows));
        };
        let him = s.view.monsters.iter().find(|m| m.is(&[foe]));
        woken |= him.is_some_and(|m| !m.still);
        let (at, me) = (him.map(|m| m.at), s.hero.at);
        let beside = at.filter(|at| at.beside(me)).and_then(|at| me.toward(at));
        // It may be he that strikes it unseen.
        let unseen = || s.foes_in(1).find(|m| m.species.is_none()).and_then(|m| me.toward(m.at));
        let beside = beside.or_else(|| unseen().filter(|_| finds));
        first = first.or(beside.map(|_| s.hero.turn));
        // By other stairs than those the hero is on, he shows which are his.
        let his = at.and_then(|at| {
            stairs(s, here, at)
                .first()
                .map(|w| w.at)
                .filter(|w| w.dist(at) <= 1 && *w != me)
        });
        if let Some(w) = his.filter(|_| woken) {
            holds.retain(|h| *h != w);
            holds.insert(0, w);
            known = true;
            struck = false;
            if w != hold {
                continue;
            }
        }
        strayed += usize::from(std::mem::take(&mut struck) && at.is_none_or(|at| at.dist(me) > 2));
        if strayed > 1 {
            (strayed, rests, known) = (0, 0, false);
            holds.remove(0);
            continue;
        }
        // Awake he comes beside the hero every few turns, wherever it is, and strikes and bites: a worm swallows him at a blow.
        let near = s
            .sighting(foe)
            .is_some_and(|v| v.at.place == here && s.hero.turn <= v.turn + 20);
        // What strikes it here unseen is he, by a wand or a potion.
        let bitten = s.hero.struck.is_some_and(|t| s.hero.turn <= t + 10);
        let unseen = him.is_none() && bitten && !s.foes_in(1).any(|m| m.species.is_some());
        let worm = s.hero.form == Some(Form::Worm);
        let comes = (woken || worm && beside.is_some()) && near || unseen;
        if finds && foe == VLAD && i % 4 != 3 && comes && (worm || s.chooses() && s.alters()) {
            // One that spent the charge for nothing is played only where no other lives.
            return if shape::swallow(g, foe, Kind::CANDELABRUM_OF_INVOCATION, false).await? {
                Ok((true, blows))
            } else {
                Err(Stop::Fight.into())
            };
        }
        let fit = s.view.prompt.is_none() && s.view.status.is_some() && (!s.hurt() || s.spent());
        let now = (me, s.hero.turn);
        stands += match (now.0 == stood.0, now.1 == stood.1) {
            (true, true) => STANDS / 4,
            (true, false) => 1,
            _ => 0,
        };
        stood = now;
        // No one teleports in his tower, nor where a demon lord is.
        let hops = foe == VLAD && !s.in_branch(Branch::Vlad);
        if fit && hops && !hopped && i % 4 < 2 && me.dist(hold) > 2 {
            // In a maze he had 40 turns of free blows as a Valkyrie dug her way to them, and drank her from XL 14 to 6.
            hopped = true;
            hop(g, hold).await?;
        } else if woken && fit && me != hold && (i.is_multiple_of(2) || finds && i % 8 != 1) && stands < STANDS {
            let keys = way_past(s, hold);
            let request = keys.map_or_else(|| Request::keys(WAIT), |keys| Request::Steps { keys, near: None });
            g.play(request).await?;
        } else if let Some(direction) = beside.filter(|_| fit) {
            (struck, rests) = (me == hold, 0);
            let hp = s.floor();
            g.play(Request::Fight {
                direction,
                count: 4,
                hp,
            })
            .await?;
            let name = if at.is_some() {
                foe.to_string()
            } else {
                " it".to_owned()
            };
            let said = g.state.view.messages.iter().flat_map(|m| m.split("  "));
            let hit = |m: &&str| m.starts_with("You ") && !m.contains(" miss ") && m.contains(&name);
            blows += said.filter(hit).count() as i64;
        } else if !fit || s.pressed(1) {
            steady(g).await?;
        } else if !woken {
            let to = at.or(throne).unwrap_or(hold);
            let near = |s: &State| s.hero.at.dist(me) > 2 || s.sees(foe, 1);
            walk_until(g, to, &foe.to_string(), near).await?;
            // Not to be seen on it: he is up, and an invisible one is met like any other.
            woken = g.state.hero.at == to;
        } else if me != hold {
            // Below his tower some are shut in by water and walls.
            match walk_until(g, hold, "the foe's stairs", |s| s.hero.at.dist(me) > 2).await {
                Err(Halt::Stopped(Stop::NoWay(_))) => drop(holds.remove(0)),
                done => done?,
            }
        } else {
            // Hurt, he is beside the hero at once, and unhurt he comes in a few turns. By stairs of his that he is not at he left.
            let most = match (known, holds.len()) {
                (true, _) => 2,
                (false, 1) => 6,
                _ => 3,
            };
            // Or he is there, invisible by a wand or a potion. Heroes took his level for empty, and looked for him for 900 turns.
            if !s.has(Prop::SeeInvisible) && see(g).await? {
                continue;
            }
            rests += 1;
            if rests > most {
                if known {
                    return Ok((false, blows));
                }
                (rests, strayed) = (0, 0);
                holds.remove(0);
                continue;
            }
            rest(g, 5, 1).await?;
        }
    }
    Ok((true, blows))
}

/// The next few steps to a square that lead past every monster, where there is a way.
fn way_past(s: &State, to: Square) -> Option<Vec<Dir>> {
    const STRIDE: usize = 3;
    let mut held = s.boulders();
    held.extend(s.view.monsters.iter().map(|m| m.at));
    let path = route(s.level()?, s.hero.at, to, &s.way(&held))?;
    let free = path.iter().take(STRIDE).take_while(|(_, q)| !held.contains(q));
    Some(free.map(|(d, _)| *d).collect()).filter(|keys: &Vec<Dir>| !keys.is_empty())
}

/// The stairs he may keep to, the likeliest first: the nearest to where he was last seen here, else the ladder down, or under
/// his tower the stairs the hero came by. With none known, as after a jump, he is fought where he was seen.
fn holds(s: &State, foe: Species) -> Vec<Square> {
    let here = s.hero.place;
    let ladder = s.level().and_then(|l| l.way(false)).map(|w| w.at);
    let ladder = ladder.filter(|_| s.in_branch(Branch::Vlad));
    let seen = s.sighting(foe).filter(|v| v.at.place == here).map(|v| v.at.at);
    let near = seen.or(ladder).unwrap_or(s.hero.at);
    let mut all: Vec<Square> = stairs(s, here, near).into_iter().map(|w| w.at).collect();
    if all.is_empty() {
        all.push(near);
    }
    all
}

/// Puts the seven candles on the Candelabrum, just before its ritual. A flame lights it with candles on, and they burned out
/// on the way to the square.
pub async fn candles(g: &mut Game) -> Result<(), Halt> {
    let candle = crate::state::Item::candle;
    if !g.state.pack.all().any(candle) {
        obtain(g, Wish::stack(7, Bless::Blessed, Kind::WAX_CANDLE)).await?;
    }
    let letter = match g.state.pack.find(candle).and_then(|i| i.letter) {
        Some(l) => Some(l),
        None => take_out(g, candle, 7).await?,
    };
    let Some(l) = letter else {
        return Err(Stop::Lacks(Kind::WAX_CANDLE.to_string()).into());
    };
    g.keys(format!("a{l}")).await?;
    g.answer("Attach", "y").await.map(|_| ())
}
