//! What a fountain is for: Excalibur, and paper that is all of one stack. The Lady of the Lake gives it once in a game, to a lawful hero of the 5th level that dips a long sword into a fountain: one dip in
//! 6 of a Knight's, and one in 30 of anybody else's (`fountain.c` `dipfountain`). Copies dip, and the hero goes on as one that got it. A demon
//! may come out of the water as well, and grant a wish: a copy that is asked for one ends there, as any does that comes by a wish
//! ([`fishes`](crate::guard::fishes)), and is never the one that the hero goes on as.

use std::time::Duration;

use super::live::shifted;
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::{Branch, Square};
use crate::kit::Goal;
use crate::map::Terrain;
use crate::map::route::Reach;
use crate::moves::walk;
use crate::play::{Game, Halt, Stop};
use crate::state::{Alignment, Artifact, Form, Item, State};
use crate::text::Conditions;

impl Item {
    fn excalibur(&self) -> bool {
        self.artifact == Some(Artifact::Excalibur)
    }
}

impl State {
    /// The long sword that may become Excalibur, where that is better than what it fights with.
    fn brand(&self) -> Option<char> {
        const LEAST: u8 = 5;
        let plain =
            |i: &Item| i.kind == Kind::LONG_SWORD && i.count == 1 && i.artifact.is_none() && !i.name.contains("unpaid");
        let worthy = self.hero.alignment == Alignment::Lawful && self.hero.xl >= LEAST && !self.martial();
        let had = self.found.lady.is_some() || self.pack.all().any(Item::excalibur);
        let sword = self.pack.find(|i| plain(i) && self.cuts(i) > 0)?;
        sword.letter.filter(|_| worthy && !had)
    }

    /// The nearest fountain of its level that it has not dipped into in vain. Minetown's watch minds what becomes of theirs.
    fn lake(&self, far: u32) -> Option<Square> {
        let level = self.level().filter(|_| self.in_branch(Branch::Doom))?;
        let boulders = self.boulders();
        let ways = Reach::new(level, self.hero.at, &self.way(&boulders));
        let new = |q: &Square| !self.found.waters.contains(&(self.hero.place, *q));
        let all = level.squares(Terrain::Fountain).filter(new);
        let near = all.filter_map(|q| Some((ways.cost(q)?, q))).min();
        near.filter(|(cost, _)| *cost <= far).map(|(_, q)| q)
    }
}

/// Goes to a fountain near it with a long sword, and has copies dip that. Says whether it did something.
pub async fn dip(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const SETS: usize = 2;
    const FAR: u32 = 30;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let ill = s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0)) || s.hero.polymorphed;
    if g.copy || !shown || ill || !s.hero.reaches_floor() || s.pressed(4) || s.hero.below(60) {
        return Ok(false);
    }
    let Some((sword, at)) = s.brand().zip(s.lake(FAR)) else {
        return Ok(false);
    };
    let here = (s.hero.place, at);
    match walk(g, at, "a fountain").await {
        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
            g.state.found.waters.push(here);
            return Ok(true);
        }
        went => went?,
    }
    if (g.state.hero.place, g.state.hero.at) != here || g.state.pressed(2) {
        return Ok(true);
    }
    let turn = g.state.hero.turn;
    let (mut wishes, mut died) = (0, 0);
    let mut judge = |t: &Tried<bool>| {
        wishes += usize::from(matches!(&t.out, Err(Halt::Refused(_))));
        died += usize::from(t.died());
        match t.out {
            Ok(true) if !t.died() => {
                Verdict::Worth(i64::from(t.state.hero.hp) - (t.state.hero.turn - turn) - t.state.risk() / 4)
            }
            _ => Verdict::Never,
        }
    };
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let set = g.copies_from(n, COPIES, "Excalibur", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                dipped(c, sword).await
            })
        });
        set.within(Duration::from_secs(4)).better(&mut best, &mut judge).await;
        if best.is_some() {
            break;
        }
    }
    let got = best.is_some();
    if let Some((_, best)) = best {
        g.replay(best.log).await?;
    }
    let got = got && g.state.pack.all().any(Item::excalibur);
    if got {
        g.state.found.lady = Some(g.state.hero.turn);
        let held = g.state.pack.wielded().is_some_and(|i| i.cursed() || i.excalibur());
        if let Some(l) = g
            .state
            .pack
            .find(Item::excalibur)
            .and_then(|i| i.letter)
            .filter(|_| !held)
        {
            g.keys(format!("w{l}")).await?;
        }
    } else {
        g.state.found.waters.push(here);
    }
    tracing::info!(got, wishes, died, turns = g.state.hero.turn - turn, held = ?g.state.pack.wielded().map(|i| &i.name), text = %g.state.progress().summary, "a sword into a fountain");
    Ok(true)
}

/// Dips the sword at a letter till it is Excalibur, the fountain is dry or somebody has come out of it. Says whether it is.
async fn dipped(c: &mut Game, sword: char) -> Result<bool, Halt> {
    const DIPS: usize = 12;
    for _ in 0..DIPS {
        if c.state.underfoot() != Terrain::Fountain || c.state.pressed(1) {
            return Ok(false);
        }
        c.keys(r"#dip\r").await?;
        c.answer("want to dip?", sword).await?;
        c.answer(" into the fountain", "y").await?;
        if c.state.view.prompt.is_some() {
            c.keys(r"\e").await?;
        }
        if c.state.pack.all().any(Item::excalibur) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Goes to the fountain behind the Castle's bridge (`castle.lua`) with its old scrolls, where those are of many kinds, and has copies dip them, a turn for
/// each kind: water leaves them blank (`trap.c` `water_damage`), and blank ones become one stack on the floor. One zap makes one kind of a stack. Of twelve
/// sheets of six kinds it made four scrolls that charge in eight sets of copies, and of twelve blank ones it makes twelve in four. Says whether it did something.
pub async fn rinse(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 32;
    /// The throne room lies between the towers and the fountain.
    const FAR: u32 = 100;
    /// Fewer sheets, or of fewer kinds, are not worth the way.
    const SHEETS: u32 = 8;
    const STACKS: usize = 3;
    /// The times that it sets out for it.
    const TRIES: u8 = 4;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
    let able = shown && sees && s.hero.reaches_floor() && s.hero.form.is_none_or(Form::hands);
    // What takes it up to the Quest one zap makes of unlike stacks, so that comes first.
    let due =
        s.at_castle() && s.reached.contains(&Goal::Wand) && s.shifter().is_some() && (s.bears_up() || !s.strands());
    let old: Vec<u32> = s.pack.items.iter().filter(|i| i.old()).map(|i| i.count).collect();
    let many = old.len() >= STACKS && old.iter().sum::<u32>() >= SHEETS;
    if g.copy || !able || !due || !many || s.found.rinses >= TRIES || s.pressed(3) || s.hero.below(60) {
        return Ok(false);
    }
    let Some(at) = s.lake(FAR) else { return Ok(false) };
    let here = (s.hero.place, at);
    if s.hero.at != at {
        g.state.found.rinses += 1;
        match walk(g, at, "a fountain").await {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
                g.state.found.waters.push(here);
                return Ok(true);
            }
            went => went?,
        }
    }
    if (g.state.hero.place, g.state.hero.at) != here || g.state.pressed(1) {
        return Ok(true);
    }
    let (turn, had) = (g.state.hero.turn, g.state.blanks());
    let set = g.copies(COPIES, "a rinse", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            rinsed(c).await
        })
    });
    let judge = |t: &Tried<()>| match t.state.blanks() {
        now if now > had && t.out.is_ok() && !t.died() => {
            let spent = t.state.hero.turn - turn + t.state.risk() / 4;
            Verdict::Worth(100 * i64::from(now) + i64::from(t.state.hero.hp) - spent)
        }
        _ => Verdict::Never,
    };
    let best = set.within(Duration::from_secs(4)).best(judge).await;
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    // What it did not dip there it goes on with as it is.
    g.state.found.waters.push(here);
    tracing::info!(kinds = old.len(), had, now = g.state.blanks(), turns = g.state.hero.turn - turn, text = %g.state.progress().summary, "its old scrolls into a fountain");
    Ok(true)
}

/// Dips one kind of old scroll after the other till all are blank, the fountain is dry or somebody has come out of it.
async fn rinsed(c: &mut Game) -> Result<(), Halt> {
    const DIPS: usize = 24;
    for _ in 0..DIPS {
        let next = c.state.pack.items.iter().find(|i| i.old()).and_then(|i| i.letter);
        let Some(l) = next.filter(|_| c.state.underfoot() == Terrain::Fountain && !c.state.pressed(1)) else {
            break;
        };
        c.keys(r"#dip\r").await?;
        c.answer("want to dip?", l).await?;
        c.answer(" into the fountain", "y").await?;
        if c.state.view.prompt.is_some() {
            c.keys(r"\e").await?;
        }
    }
    // Those that are cursed alike are one stack in its hand as well, at no time, once it moves a letter to itself (`invent.c` `doorganize_core`).
    if let Some(l) = c.state.pack.items.iter().filter(|i| i.blank()).max_by_key(|i| i.count).and_then(|i| i.letter) {
        c.keys(format!(r"#adjust\r{l}{l}\e")).await?;
    }
    Ok(())
}
