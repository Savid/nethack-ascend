//! The scrolls it needs on the way up, out of those it has: copies read what it does not know, and one zap of the wand of polymorph at
//! its feet makes other scrolls of a pile (`zap.c` `poly_obj`), a stack staying a stack. Copies zap first and read what came of it.

use super::live::shifted;
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind};
use crate::geom::Square;
use crate::play::{Game, Halt};
use crate::state::{Item, State};
use crate::text::Conditions;

const WANTED: [Kind; 2] = [Kind::SCR_MAGIC_MAPPING, Kind::SCR_CHARGING];

/// What a scroll was, by the words that came of reading it.
fn read_as(s: &State) -> Option<Kind> {
    let said = |w: &str| s.view.messages.iter().any(|m| m.contains(w));
    if said("A map coalesces") {
        Some(Kind::SCR_MAGIC_MAPPING)
    } else if said("This is a charging scroll") {
        Some(Kind::SCR_CHARGING)
    } else {
        None
    }
}

/// Reads one in a copy, and answers what it asks with nothing.
async fn read(c: &mut Game, l: char) -> Result<Option<Kind>, Halt> {
    c.keys(format!("r{l}")).await?;
    let kind = read_as(&c.state);
    for _ in 0..3 {
        if c.state.view.prompt.is_none() && c.state.view.status.is_some() {
            break;
        }
        c.keys(r"\e").await?;
    }
    Ok(kind.or(read_as(&c.state)))
}

impl State {
    /// Its scrolls that nothing says are worth keeping, by their letters.
    fn waste(&self) -> Vec<char> {
        let is = |i: &&Item| i.kind.class() == Class::Scroll && !WANTED.contains(&i.kind) && !i.name.contains("unpaid");
        self.pack.items.iter().filter(is).filter_map(|i| i.letter).collect()
    }
}

fn learn(g: &mut Game, told: &[(char, Kind)]) {
    g.state.pack.learn(|i| {
        if let Some((_, kind)) = told
            .iter()
            .find(|(l, _)| i.letter == Some(*l) && i.kind.class() == Class::Scroll)
        {
            i.kind = *kind;
        }
    });
    g.state.learn_looks();
}

/// Finds a scroll of magic mapping among those it has, or makes one of them. Says whether anything came of it.
pub async fn maps(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    const COPIES: usize = 64;
    let s = &g.state;
    let calm = !s.pressed(4) && !s.view.engulfed && s.view.prompt.is_none() && s.view.status.is_some();
    let able =
        !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::CONFUSED.0)) && s.hero.form.is_none_or(|f| f.hands());
    if !calm || !able || s.pack.holds(Kind::SCR_MAGIC_MAPPING) || s.found.scribed >= 2 {
        return Ok(false);
    }
    // Those it has first.
    let new = |i: &&Item| i.kind.class() == Class::Scroll && i.kind.is_unknown();
    let new: Vec<char> = s.pack.items.iter().filter(new).filter_map(|i| i.letter).collect();
    if s.found.scribed == 0 && !new.is_empty() {
        g.state.found.scribed = 1;
        let mut told = Vec::new();
        let of = new.clone();
        let mut set = g.copies(2 * new.len(), "a scroll read", move |i, c| {
            let l = of[i % of.len()];
            Box::pin(async move {
                c.copy = true;
                shifted(c, i / 16).await?;
                Ok(read(c, l).await?.map(|k| (l, k)))
            })
        });
        while let Some(t) = futures::StreamExt::next(&mut set).await {
            if let Ok(Some(it)) = t.out
                && !told.contains(&it)
            {
                told.push(it);
            }
        }
        drop(set);
        g.hear();
        learn(g, &told);
        tracing::info!(scrolls = new.len(), ?told, "copies read what it does not know");
        if g.state.pack.holds(Kind::SCR_MAGIC_MAPPING) {
            return Ok(true);
        }
    }
    let s = &g.state;
    let at = s.hero.at;
    let free = |q: Square| {
        s.bare(q)
            && !s.found.things.contains_key(&(q.cell() as u16))
            && s.monster_at(q).is_none()
            && !s.boulders().contains(&q)
    };
    let waste = s.waste();
    let charges = s.pack.charges(Kind::WAN_POLYMORPH);
    if waste.len() < 2 || charges < 2 || s.hero.floats() {
        return Ok(false);
    }
    if !free(at) {
        let Some((dir, _)) = at.around().find(|(_, q)| free(*q)) else {
            return Ok(false);
        };
        g.keys(dir.key()).await?;
        return Ok(true);
    }
    g.state.found.scribed = 2;
    let ids: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    for l in &waste {
        g.keys(format!("d{l}")).await?;
        if g.state.pressed(2) {
            break;
        }
    }
    type Made = (Vec<(char, Kind)>, usize);
    let judge = |t: &Tried<Made>| match &t.out {
        Ok((told, _)) if !told.is_empty() && !t.died() => {
            let count = |k: Kind| told.iter().filter(|(_, is)| *is == k).count() as i64;
            Verdict::Worth(100 * count(Kind::SCR_MAGIC_MAPPING).min(1) + 40 * count(Kind::SCR_CHARGING))
        }
        _ => Verdict::Never,
    };
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let ids = ids.clone();
        let set = g.copies_from(n, COPIES, "other scrolls", move |i, c| {
            let ids = ids.clone();
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                pile(c, &ids).await
            })
        });
        set.better(&mut best, judge).await;
        if best.as_ref().is_some_and(|(worth, _)| *worth >= 100) {
            break;
        }
    }
    let Some((worth, best)) = best else {
        tracing::info!(scrolls = waste.len(), "no copy made a scroll it needs");
        // They may be worth as much another time.
        g.keys(",").await?;
        if !g.state.view.menu().is_empty() {
            g.keys(r".\r").await?;
        }
        return Ok(true);
    };
    let Ok((told, steps)) = best.out else { return Ok(true) };
    let mut log = best.log;
    log.truncate(steps);
    let same = g.replay(log).await?;
    if same {
        learn(g, &told);
    }
    tracing::info!(worth, ?told, same, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "other scrolls");
    Ok(true)
}

/// A copy's zap at the pile it stands on: which of what came of it are the scrolls it wants, and how much of the log leads to where it
/// has them.
async fn pile(c: &mut Game, had: &[u32]) -> Result<(Vec<(char, Kind)>, usize), Halt> {
    let none = Ok((Vec::new(), 0));
    let Some(wand) = c.state.shifter() else { return none };
    c.keys(format!("z{wand}>")).await?;
    c.keys(",").await?;
    if !c.state.view.menu().is_empty() {
        c.keys(r".\r").await?;
    }
    let steps = c.log().len();
    let new = |i: &&Item| i.kind.class() == Class::Scroll && !had.contains(&i.id);
    let made: Vec<(char, Kind)> = c
        .state
        .pack
        .items
        .iter()
        .filter(new)
        .filter_map(|i| Some((i.letter?, i.kind)))
        .collect();
    let mut told: Vec<(char, Kind)> = made.iter().filter(|(_, k)| WANTED.contains(k)).copied().collect();
    for (l, _) in made.iter().filter(|(_, k)| k.is_unknown()) {
        if c.state.pack.letter(*l).is_none_or(|i| i.kind.class() != Class::Scroll) {
            continue;
        }
        if let Some(kind) = read(c, *l).await? {
            told.push((*l, kind));
        }
    }
    Ok((told, steps))
}
