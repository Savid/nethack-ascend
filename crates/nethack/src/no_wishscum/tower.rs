//! The candles of the ritual: two of the six chests about Vlad's own floor hold four to eight each (`tower1.lua`). They stand in
//! niches behind hidden doors, some with a vampire.

use std::time::Duration;

use super::live::shifted;
use super::{brawl, jump, loot, scribe, shape, trek};
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::{Branch, Place, Square};
use crate::legs::stock;
use crate::legs::vlad;
use crate::look;
use crate::map::Terrain;
use crate::map::route::Way;
use crate::moves::{beside, mend, put_on, steady, take_stairs};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::push::{advance, care, strike};
use crate::state::{Form, Item, Pack, State};
use crate::text::Conditions;

impl State {
    /// Whether it goes for the candles it needs: while it is in the tower, and back there from below.
    pub fn wants_candles(&self) -> bool {
        !self.candled()
            && self.pack.relics().candelabrum
            && !self.invoked()
            && (self.has_chests_left() || self.climbs_back())
    }

    /// Whether it is in the tower and has yet to look into some chest there.
    pub fn has_chests_left(&self) -> bool {
        self.in_branch(Branch::Vlad) && self.found.niches.len() < NICHES
    }

    /// Whether it goes back up to Vlad's Tower for them: once the Wizard is dead, or before him where it cannot wake him anyhow. Of seven
    /// heroes with the Book four lacked candles, and nobody went back.
    pub fn climbs_back(&self) -> bool {
        let relics = self.pack.relics();
        let wakes = || self.charges() || self.alters() || self.hero.form == Some(Form::Flayer);
        self.in_branch(Branch::Gehennom)
            && relics.candelabrum
            && !relics.amulet
            && !self.invoked()
            && !self.candled()
            && self.found.refetched < SEARCHES
            && self.dungeon.way_into(Branch::Vlad).is_some()
            && (relics.book || !wakes())
    }
}

const NICHES: usize = 6;
/// How often it comes back for them. Two chests always hold four or more each, so one that looked into all six missed some.
const SEARCHES: u8 = 3;
/// How often it goes to a chest that is shut still before it lets it be. Two of six hold candles, and heroes left the tower with four or
/// none, the others marked as looked into while they were locked.
const TRIES: usize = 6;

/// Puts out the candles that a flame lit in its pack. Seven of them burned out on the way from Vlad to the Book, 600 turns after he fell. In a crowd
/// it does so now and then, as the next flame lights them again: there is one about most of the time, and in one save of eight they burned. Says
/// whether it did.
pub async fn snuff(g: &mut Game) -> Result<bool, Halt> {
    const AGAIN: i64 = 20;
    let lit = |s: &State| s.pack.find(|i: &Item| i.candle() && i.lit).and_then(|i| i.letter);
    let s = &g.state;
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands) && !s.view.engulfed && s.view.prompt.is_none();
    let spare = !s.pressed(3) || s.hero.turn >= s.found.snuffed + AGAIN && !s.hero.below(40);
    let Some(l) = lit(s).filter(|_| hands && !s.invoked() && spare) else {
        return Ok(false);
    };
    g.state.found.snuffed = g.state.hero.turn;
    g.keys(format!("a{l}")).await?;
    // On the Candelabrum a flame lights them again.
    g.answer("Attach", "n").await?;
    tracing::info!(said = ?g.state.view.messages, "put its candles out");
    Ok(lit(&g.state).is_none())
}

/// Leaves Vlad's throne room by the ladder it came up, hurt or as the worm that swallowed him. That opens no chest, and where it gave out up there a
/// hero with half its HP and no armor on stood among his guards: half of them never left the tower. Says whether it left.
pub async fn withdraw(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let worn = s.hero.form == Some(Form::Worm) || s.hero.below(45);
    let ladder = s.level().and_then(|l| l.way(false)).map(|w| w.at);
    let up = s.on_level(Place::new(Branch::Vlad, 1)) && s.view.prompt.is_none() && !s.view.engulfed;
    let Some(at) = ladder.filter(|_| worn && up && s.bound_down()) else {
        return Ok(false);
    };
    match take_stairs(g, at, false).await {
        Err(Halt::Stopped(why)) => {
            tracing::info!(%why, text = %g.state.progress().summary, "no way down from Vlad's throne")
        }
        went => went?,
    }
    Ok(!g.state.on_level(Place::new(Branch::Vlad, 1)))
}

impl State {
    /// Whether a crowd keeps it in Vlad's Tower: close about it, or as its last way out of there came to nothing. In rock that a xorn went into none comes
    /// near, and a Healer stood in it for 140 s with three leaps unread, while all that went for the stairs died.
    pub fn hemmed(&self) -> bool {
        const CROWD: usize = 3;
        self.foes_in(2).count() >= CROWD || self.found.hemmed == Some(self.hero.place)
    }
}

/// Leaps out of the tower where a crowd keeps it in and nothing is left to do there. A Barbarian with his candles and the throne's wish stood among
/// Vlad's guards for 27 minutes, life after life, with such a scroll unread. It lands on the level above the tower's top. Says whether it left.
pub async fn vault(g: &mut Game) -> Result<bool, Halt> {
    /// The turns till it tries again what no copy did.
    const AGAIN: i64 = 20;
    const BALKED: usize = 3;
    let s = &g.state;
    let done = s.candled() && (s.found.throned.is_some() || !s.on_level(Place::new(Branch::Vlad, 1)));
    let lately = s.found.unleapt.is_some_and(|t| s.hero.turn < t + AGAIN);
    let due = s.in_branch(Branch::Vlad) && s.bound_down() && done && s.hemmed();
    let above = s.dungeon.depth(Place::new(Branch::Vlad, 1)) - 1;
    // The last one takes it from there to the Wizard, but where lives before this one came to nothing in the tower.
    let kept = if s.course.balked < BALKED { 1 } else { 0 };
    if g.copy || !due || lately || s.leaps_held() <= kept || !s.leaps(above) {
        return Ok(false);
    }
    let went = jump::leap(g, above).await?;
    tracing::info!(went, above, foes = %g.state.about(), text = %g.state.progress().summary, "a leap out of Vlad's Tower");
    Ok(went)
}

/// Sits on Vlad's throne till it grants its wish. Unlike any other it does not vanish before, and does so 4 times in 39 sits (`sit.c`
/// `special_throne_effect`). The game itself sits, and no copy. Says whether it did something.
pub async fn enthrone(g: &mut Game) -> Result<bool, Halt> {
    /// Of a thousand heroes one has none by then.
    const MOST: u8 = 60;
    let s = &g.state;
    // He sits on it, and what he had lies on it once he is gone: it is known by the map of his tower.
    let throne = s.level().and_then(|l| l.places("throne").first().copied());
    let up = s.on_level(Place::new(Branch::Vlad, 1)) && s.view.prompt.is_none() && !s.view.engulfed;
    // Its acid takes up to 80 HP, and those of a borrowed body first.
    let fit = s.hero.polymorphed || s.hero.hp > 40;
    let due = up
        && fit
        && !g.copy
        && s.pack.relics().candelabrum
        && !s.pack.relics().book
        && s.found.throned.is_none()
        && s.found.sits < MOST;
    let Some(at) = throne.filter(|_| due) else {
        return Ok(false);
    };
    if s.pressed(1) {
        let turn = s.hero.turn;
        return match brawl::out(g).await {
            Err(Halt::Stopped(_)) => Ok(g.state.hero.turn > turn),
            fought => fought.map(|()| g.state.hero.turn > turn),
        };
    }
    if s.hero.at != at {
        let turn = s.hero.turn;
        return match trek::over(g, at).await {
            Err(Halt::Stopped(why)) => {
                tracing::info!(%why, text = %g.state.progress().summary, "no way to Vlad's throne");
                g.state.found.sits += 5;
                Ok(g.state.hero.turn > turn)
            }
            went => went.map(|()| g.state.hero.turn > turn),
        };
    }
    g.keys(":").await?;
    // A greased ring slips off turns after the spray too: a Valkyrie's of polymorph control was cleared away with what else lay there, and she blasted for
    // the Wizard in vain for 206 seconds.
    if !g.state.lying().is_empty() && Box::pin(retrieve(g)).await? {
        return Ok(true);
    }
    if !g.state.lying().is_empty() {
        g.state.found.sits += 3;
        stock::clear(g).await?;
        return Ok(true);
    }
    // One such sit in 39 makes another monster of whoever sits there, which is one hero in five before the wish comes. With the ring on it says which.
    let controls = |p: &Pack| p.ring(Kind::RIN_POLYMORPH_CONTROL) && !p.wearing(Kind::RIN_POLYMORPH_CONTROL);
    // Greased, it goes without: some ten more sits are over before that is, and in 200 turns up there one was beaten down to 3 HP.
    if controls(&g.state.pack) && !g.state.greasy() && g.state.hero.form.is_none_or(Form::hands) {
        match put_on(g, Kind::RIN_POLYMORPH_CONTROL).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
            on => on?,
        }
    }
    g.state.found.sits += 1;
    g.state.found.seated = shape::holds(&g.state);
    g.keys(r"#sit\r").await?;
    const BECOMES: &str = "Become what kind of monster";
    if let Some(lich) = g.state.hero.body(Form::Lich)
        && g.state.view.prompt.as_deref().is_some_and(|p| p.contains(BECOMES))
    {
        g.answer(BECOMES, format!(r"{lich}\r")).await?;
    }
    tracing::info!(sits = g.state.found.sits, said = ?g.state.view.messages, asked = ?g.state.view.prompt, text = %g.state.progress().summary, "on Vlad's throne");
    // What it was granted is a moment to come back to. The game's own count of wishes is read at saves alone, and by it a win knew nothing of this one.
    let granted = stock::asked(&g.state);
    if granted {
        g.state.found.throned = Some(g.state.hero.turn);
    }
    if g.state.view.prompt.is_some() {
        steady(g).await?;
    }
    if granted {
        return Err(Stop::Alone.into());
    }
    // One sit in 39 greases it, and its rings and weapon fall onto the throne: its own ring of polymorph control was sent away with what lay
    // there, or left beside it, in 13 games of 32.
    if g.state.view.messages.iter().any(|m| m.contains("greasy liquid")) {
        g.state.found.greased = Some(g.state.hero.turn);
        scribe::take_up(g).await?;
    }
    Ok(true)
}

impl State {
    /// What it held as it last sat on Vlad's throne and holds no more.
    pub fn slipped(&self) -> Vec<(u32, String)> {
        let gone = |(id, _): &&(u32, String)| self.pack.items.iter().all(|i| i.id != *id);
        self.found.seated.iter().filter(gone).cloned().collect()
    }
}

/// Takes up from Vlad's throne what fell off the hero there. Says whether it has any of that again.
async fn retrieve(g: &mut Game) -> Result<bool, Halt> {
    let own = g.state.slipped();
    if own.is_empty() {
        return Ok(false);
    }
    shape::take_up(g, &own).await?;
    // By another name than it had it is taken with all that lies there.
    if g.state.slipped().len() == own.len() && !g.state.lying().is_empty() && g.state.greasy() {
        scribe::take_up(g).await?;
    }
    let left = g.state.slipped();
    tracing::info!(?own, ?left, said = ?g.state.view.messages, "what slipped off onto Vlad's throne");
    // What burnt or was stolen is not there, and is not looked for again.
    g.state.found.seated.retain(|had| !left.contains(had));
    Ok(left.len() < own.len())
}

/// Goes from one chest to the next till it has seven candles.
pub async fn candles(g: &mut Game) -> Result<(), Halt> {
    let top = Place::new(Branch::Vlad, 1);
    let tried = |s: &State, q: Square| s.found.shut.iter().filter(|t| **t == q).count();
    while !g.state.candled() {
        // A worm opens no chest: one went to all six and took none of their candles.
        if g.state.hero.polymorphed || g.state.hero.form.is_some_and(|f| !f.hands()) {
            if g.state.pressed(2) {
                brawl::out(g).await?;
            } else {
                g.play(Request::search(20)).await?;
            }
            continue;
        }
        if !g.state.in_branch(Branch::Vlad) {
            let bottom = g.state.dungeon.bottom(Branch::Vlad).unwrap_or(top);
            vlad::travel(g, bottom).await?;
            if g.state.found.niches.len() >= NICHES {
                g.state.found.refetched += 1;
                g.state.found.niches.clear();
                g.state.found.shut.clear();
            }
            tracing::info!(refetched = g.state.found.refetched, left = ?g.state.found.niches, text = %g.state.progress().summary, "back in Vlad's Tower for candles");
            continue;
        }
        if !g.state.on_level(top) {
            // It goes back up as whole as it gets.
            mend(g, 90).await?;
            for _ in 0..8 {
                if !loot::dress(g).await? {
                    break;
                }
            }
            let ladder = look::way(g, true).await?;
            take_stairs(g, ladder, true).await?;
            continue;
        }
        // Up there no rest is had.
        if g.state.hero.below(45) && withdraw(g).await? {
            continue;
        }
        if raid(g).await? {
            continue;
        }
        let at = g.state.hero.at;
        let all = g.state.level().map_or(Vec::new(), |l| l.places("niche"));
        let left = all.into_iter().filter(|q| !g.state.found.niches.contains(q));
        let Some(next) = left.min_by_key(|q| (tried(&g.state, *q), at.dist(*q))) else {
            return Err(Stop::Lacks(Kind::WAX_CANDLE.to_string()).into());
        };
        // Through the walls to all of them, where the hidden doors of the niches held others up. In its own body it goes there whole.
        let spare = g.state.remakes() > 2;
        if !(g.state.chooses() && spare && shape::turn(g, Form::Xorn).await?)
            && g.state.hero.form.is_none()
            && !g.state.pressed(4)
        {
            mend(g, 70).await?;
        }
        let turn = g.state.hero.turn;
        let open = match trek::over(g, next).await {
            // Where every copy dies the next chest is no nearer: heroes with ten HP stood there for minutes, and tried one after another.
            Err(Halt::Stopped(_)) if g.state.hero.turn == turn && g.state.hero.below(60) => {
                return Err(Stop::Fight.into());
            }
            Err(Halt::Stopped(why)) => {
                tracing::info!(%why, ?next, "no way to a chest");
                false
            }
            went => {
                went?;
                g.state.hero.at == next && open(g, true, false).await?
            }
        };
        // It fled down the ladder on the way.
        if !g.state.on_level(top) {
            continue;
        }
        // One that is still shut is come back to, after the others.
        g.state.found.shut.push(next);
        if open || tried(&g.state, next) >= TRIES {
            g.state.found.niches.push(next);
        }
        tracing::info!(?next, candled = g.state.candled(), here = ?g.state.view.here, said = ?g.state.view.messages, "a chest of Vlad's");
    }
    Ok(())
}

/// Has copies go to the chests and open them, and goes on as one that came by candles. They tell of the chests they found without any too.
/// A hero that went to each himself fought all the way round, and four of seven with the Book had left some out. Says whether it has more.
async fn raid(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const LONGEST: Duration = Duration::from_secs(12);
    let s = &g.state;
    let all = s.level().map_or(Vec::new(), |l| l.places("niche"));
    let left: Vec<Square> = all.into_iter().filter(|q| !s.found.niches.contains(q)).collect();
    if g.copy || left.is_empty() || s.view.prompt.is_some() || s.view.engulfed {
        return Ok(false);
    }
    let had = s.pack.sum(Item::candle);
    let set = g.copies(COPIES, "a chest of Vlad's", move |i, c| {
        let to = left[i % left.len()];
        let (fights, kicks) = ((i / left.len()).is_multiple_of(2), i / left.len() % 4 >= 2);
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            reach(c, to).await?;
            // Where the chest is gone nothing is to be had, and where the copy smashed it the candles may have been crushed with it.
            c.keys(":").await?;
            let gone = bare(&c.state);
            open(c, fights, kicks).await?;
            Ok((to, gone || c.state.here("empty")))
        })
    });
    let mut empty = Vec::new();
    let judge = |t: &Tried<(Square, bool)>| {
        let gained = i64::from(t.state.pack.sum(Item::candle)) - i64::from(had);
        match &t.out {
            Ok(_) if gained > 0 && !t.died() => {
                let h = &t.state.hero;
                Verdict::Worth(
                    100 * i64::from(h.hp) / i64::from(h.hp_max.max(1)) + 20 * gained
                        - 5 * t.state.foes_in(1).count() as i64,
                )
            }
            Ok((at, true)) if gained <= 0 && !empty.contains(at) => {
                empty.push(*at);
                Verdict::Never
            }
            _ => Verdict::Never,
        }
    };
    let best = set.within(LONGEST).best(judge).await;
    for at in &empty {
        if !g.state.found.niches.contains(at) {
            g.state.found.niches.push(*at);
        }
    }
    let Some(best) = best else {
        tracing::info!(?empty, text = %g.state.progress().summary, "no copy came by candles");
        return Ok(false);
    };
    let at = best.out.as_ref().map(|(at, _)| *at);
    g.replay(best.log).await?;
    let held = g.state.pack.sum(Item::candle);
    if let Ok(at) = at
        && held > had
    {
        g.state.found.niches.push(at);
    }
    tracing::info!(?at, ?empty, had, held, text = %g.state.progress().summary, "candles out of a chest of Vlad's");
    Ok(held > had)
}

/// Whether a look told of nothing underfoot. What was seen there last is still remembered then: a Knight came back six times to force a chest he
/// had smashed.
fn bare(s: &State) -> bool {
    s.view.messages.iter().any(|m| m.contains("no objects here"))
}

/// A copy's way to a chest, past what stands there or through it.
async fn reach(c: &mut Game, to: Square) -> Result<(), Halt> {
    const MOVES: u16 = 60;
    const LOW: i32 = 30;
    let (mut turn, mut idle) = (c.state.hero.turn, 0);
    for _ in 0..MOVES {
        if c.state.hero.at == to {
            return Ok(());
        }
        if care(c, LOW).await? {
            continue;
        }
        let eyes = c.state.gazers();
        let on_foot = Way {
            secrets: true,
            ..c.state.way(&eyes)
        };
        advance(c, to, on_foot, idle).await?;
        idle = if c.state.hero.turn == turn { idle + 1 } else { 0 };
        turn = c.state.hero.turn;
    }
    Err(Stop::Stuck("the way to a chest".to_owned()).into())
}

/// Breaks the lock of the chest underfoot by kicks from the door of its niche or a square beside it, one in five of which does it and two in three of
/// a Monk's (`dokick.c`), and steps back onto it. Says whether it had a square to kick from.
pub async fn kick(g: &mut Game, at: Square) -> Result<bool, Halt> {
    const KICKS: usize = 8;
    let s = &g.state;
    let stands = |q: Square| {
        s.level()
            .is_some_and(|l| matches!(l.terrain(q), Terrain::Door(_) | Terrain::Floor))
    };
    let straight = |q: Square| q.x == at.x || q.y == at.y;
    let free = at.around().filter(|(_, q)| stands(*q) && s.monster_at(*q).is_none());
    let door = free.min_by_key(|(_, q)| !straight(*q));
    let Some((out, door)) = door.filter(|_| !s.hero.floats()) else {
        return Ok(false);
    };
    g.keys(out.key()).await?;
    let Some(back) = door.toward(at).filter(|_| g.state.hero.at == door) else {
        return Ok(true);
    };
    for _ in 0..KICKS {
        g.keys(format!(r"\x04{}", back.key())).await?;
        let opens = |m: &String| m.contains("open the lock") || m.contains("lid slams open");
        if g.state.view.messages.iter().any(opens) || g.state.hero.at != door || g.state.view.prompt.is_some() {
            break;
        }
    }
    g.keys(back.key()).await?;
    Ok(true)
}

/// Forces the chest underfoot with what does not break, tips it over and takes the candles. A copy strikes what stands beside it if it
/// `fights`, and else forces on under its blows. Says whether nothing is left in it.
async fn open(g: &mut Game, fights: bool, kicks: bool) -> Result<bool, Halt> {
    /// The turns' work a copy puts into one: a pick-axe breaks a lock one turn in seventeen, and each blow it takes breaks off the forcing.
    const LONG: usize = 90;
    let (rounds, most, low) = if g.copy { (LONG, LONG, 12) } else { (40, 12, 40) };
    let place: Square = g.state.hero.at;
    let mut forced = 0;
    for _ in 0..rounds {
        // Each blow it takes breaks off the forcing.
        if g.copy && !g.state.view.engulfed {
            if let Some(dir) = beside(&g.state).filter(|d| fights && !g.state.gazes(*d)) {
                strike(g, dir, 2).await?;
                continue;
            }
        } else if g.state.foes_in(1).any(|m| !g.state.spare(m)) || g.state.view.engulfed {
            match brawl::out(g).await {
                Err(Halt::Stopped(_)) => return Ok(false),
                fought => fought?,
            }
        }
        if g.state.candled() {
            return Ok(true);
        }
        if g.state.hero.at != place || g.state.hero.below(low) {
            return Ok(false);
        }
        // What a blind hero feels here tells nothing of the chest, which passed for one that is gone.
        if g.state.hero.is(Conditions::BLIND) {
            g.play(Request::search(10)).await?;
            continue;
        }
        g.keys(":").await?;
        let lies = g.state.here("candle");
        if bare(&g.state) || !lies && !g.state.here("chest") {
            return Ok(true);
        }
        if forced > most {
            return Ok(false);
        }
        g.keys(if lies { "," } else { r"#tip\r" }).await?;
        for _ in 0..8 {
            let asked = g.state.view.prompt.clone().unwrap_or_default();
            let menu: Vec<(char, String)> = g
                .state
                .view
                .menu()
                .into_iter()
                .map(|(k, n)| (k, n.to_owned()))
                .collect();
            let floor = menu.iter().find(|(_, n)| n.contains("on the floor"));
            let candles: String = menu
                .iter()
                .filter(|(_, n)| n.contains("candle"))
                .map(|(k, _)| *k)
                .collect();
            let keys = match floor {
                Some((k, _)) => format!(r"{k}\r"),
                None if !candles.is_empty() => format!(r"{candles}\r"),
                _ if !menu.is_empty() => r"\e".to_owned(),
                // It asks before it takes up what weighs a little more, too.
                _ if asked.contains("tip it") || asked.contains("trouble lifting") => "y".to_owned(),
                _ if asked.is_empty() => break,
                _ => r"\e".to_owned(),
            };
            g.keys(keys).await?;
        }
        if lies {
            continue;
        }
        g.keys(":").await?;
        if bare(&g.state) || g.state.here("candle") || !g.state.here("chest") {
            continue;
        }
        if g.state.here("empty") {
            return Ok(true);
        }
        forced += 1;
        let pick = g
            .state
            .pack
            .find(|i| g.state.digs_with(i))
            .filter(|i| i.kind != Kind::WAN_DIGGING);
        let pick = pick.and_then(|i| i.letter);
        // Nobody forces a lock with bare hands: a Monk went to six locked chests 156 times.
        let bare = pick.is_none() && g.state.pack.wielded().is_none();
        if (kicks || bare) && kick(g, place).await? {
            continue;
        }
        if let Some(l) = pick {
            g.keys(format!("w{l}")).await?;
        }
        g.keys(r"#force\r").await?;
        if g.state
            .view
            .prompt
            .as_deref()
            .is_some_and(|p| p.contains("force its lock"))
        {
            g.keys("y").await?;
        }
        tracing::debug!(said = ?g.state.view.messages, here = ?g.state.view.here, "at a chest of Vlad's");
    }
    Ok(false)
}
