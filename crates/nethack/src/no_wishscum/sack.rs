//! A sack for what fire boils: its potions of gain level, and the water that a zap makes such of. A cursed one lifts it over Orcus' town with the
//! Amulet. Each hit by fire takes one in three of a stack in the open pack, and nothing of what lies in a bag (`zap.c` `destroy_items`): between the
//! Valley and the Book 28 heroes lost 66 potions of 93.

use super::live::shifted;
use super::shape::try_tools;
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::kit::XL;
use crate::map::Terrain;
use crate::moves::take_out;
use crate::play::{Game, Halt};
use crate::state::{Bless, Form, Item, State};
use crate::text::{Conditions, Load};

/// After so many times that nothing went in it leaves its sack alone.
const VAIN: u8 = 3;

pub fn boils(i: &Item) -> bool {
    let kept = i.is(Kind::POT_WATER, Bless::Uncursed) || i.kind == Kind::POT_GAIN_LEVEL;
    kept && !i.name.contains("unpaid")
}

impl State {
    /// The sack that it keeps them in. One of holding eats what is in it once it is cursed, and one that nobody knows may be a bag of tricks.
    fn satchel(&self) -> Option<char> {
        let sacks = [Kind::OILSKIN_SACK, Kind::SACK];
        let of = |kind| {
            self.pack
                .find(move |i: &Item| i.kind == kind && !i.name.contains("unpaid"))
        };
        sacks.into_iter().find_map(of).and_then(|i| i.letter)
    }

    /// Whether that goes into its sack: what still gives it a level that it needs is drunk.
    fn stows(&self, i: &Item) -> bool {
        boils(i) && (i.kind != Kind::POT_GAIN_LEVEL || i.cursed() || self.hero.xl >= XL)
    }

    /// Whether it has something to go into a sack, and a charge to spare for one. A Ranger dropped his bugle for its weight before he had a quiet
    /// turn for that.
    pub fn wants_sack(&self) -> bool {
        const LEAST: u32 = 2;
        let holds =
            self.pack.sum(|i| self.stows(i) && i.kind == Kind::POT_GAIN_LEVEL) > 0 || self.pack.sum(boils) >= LEAST;
        let rich = self.pack.charges(Kind::WAN_POLYMORPH) > 2 || self.shifter().is_some() && self.fills() > 0;
        holds && rich && self.satchel().is_none() && !self.pack.relics().amulet && self.found.sewn == 0
    }

    /// Whether it has hands, eyes and a quiet moment for a sack. In water all that comes out of one is wet at once.
    fn sorts(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let sees = !self.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands) && self.pack.free_hand();
        let dry = !matches!(self.underfoot(), Terrain::Water | Terrain::Raised | Terrain::WaterWall);
        shown && sees && hands && dry && self.hero.load < Load::Overtaxed && !self.pressed(3) && !self.hero.below(50)
    }
}

/// Puts them into its sack. With the Amulet it keeps one that lifts it at hand: on the level where it wants that it has no turn for a sack. Says
/// whether it did something.
pub async fn stash(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let loose = |s: &State| -> u32 { s.pack.items.iter().filter(|i| s.stows(i)).map(|i| i.count).sum() };
    let had = loose(s);
    let climbs = s.pack.relics().amulet;
    let able = !g.copy && s.sorts() && s.found.unbagged < VAIN;
    let Some(bag) = s.satchel().filter(|_| able) else {
        return Ok(false);
    };
    let lifts = |i: &Item| i.is(Kind::POT_GAIN_LEVEL, Bless::Cursed);
    if climbs && s.pack.find(lifts).is_none() && s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0 {
        let took = take_out(g, lifts, 1).await?;
        g.state.found.unbagged = if took.is_some() { 0 } else { VAIN };
        tracing::info!(took = took.is_some(), text = %g.state.progress().summary, "a potion out of its sack for the way up");
        return Ok(true);
    }
    let over = |i: &&Item| s.stows(i) && !(climbs && lifts(i) && i.count == 1);
    let next = s.pack.items.iter().find(over);
    let next = next.and_then(|i| Some((i.letter?, i.count - u32::from(climbs && lifts(i)))));
    let Some((l, n)) = next else { return Ok(false) };
    let n = if n > 1 { n.to_string() } else { String::new() };
    g.keys(format!(r"a{bag}s{n}{l}\e")).await?;
    let went = loose(&g.state) < had;
    g.state.found.unbagged = if went { 0 } else { g.state.found.unbagged + 1 };
    tracing::info!(went, had, left = loose(&g.state), said = ?g.state.view.messages, text = %g.state.progress().summary, "potions into its sack");
    Ok(true)
}

/// Makes a sack of a tool that it can spare, once its instrument has opened the drawbridge for the last time. One tool in 21 comes out as a sack or
/// an oilskin one (`objects.h`). Copies look into it, as one of tricks bites. It tries once. Says whether it did something.
pub async fn sew(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 4;
    const COPIES: usize = 64;
    let s = &g.state;
    let tools = s.junk_tools();
    let due = s.in_gehennom() && s.wants_sack() && !tools.is_empty();
    let ready = due && s.sorts() && s.hero.reaches_floor() && !s.may_be_swamp();
    let Some(wand) = s.shifter().filter(|_| ready && !g.copy) else {
        return Ok(false);
    };
    if let Some(went) = super::scribe::to_floor(g).await? {
        return Ok(went);
    }
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let sack = |n: &str| (n.contains("sack") || n.contains("bag")) && !n.contains("bagpipe");
    g.state.found.sewn = tools.len();
    for n in (0..SETS).map(|n| n * COPIES) {
        let (tools, had) = (tools.clone(), had.clone());
        let set = g.copies_from(n, COPIES, "a sack", move |i, c| {
            let (tools, had) = (tools.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if !try_tools(c, wand, &tools, sack).await? {
                    return Ok(None);
                }
                let steps = c.log().len();
                let new = c.state.pack.find(|i| !had.contains(&i.id) && sack(&i.name));
                let Some(l) = new.and_then(|i| i.letter) else {
                    return Ok(None);
                };
                c.keys(format!("a{l}")).await?;
                let opens = |t: &str| t.contains("Do what with") || t.contains(" is empty");
                let view = &c.state.view;
                let asked = view.prompt.as_deref().is_some_and(opens) || !view.menu().is_empty();
                let opened = asked || view.messages.iter().any(|m| opens(m));
                Ok(opened.then_some((l, steps)))
            })
        });
        let judge = |t: &Tried<Option<(char, usize)>>| match &t.out {
            Ok(Some(_)) if !t.died() && !t.state.hero.below(50) => Verdict::Worth(t.state.hero.hp.into()),
            _ => Verdict::Never,
        };
        let Some(best) = set.best(judge).await else { continue };
        let Ok(Some((l, steps))) = best.out else { continue };
        if g.replay(best.log[..steps].to_vec()).await? {
            g.state.pack.learn(|i| {
                if i.letter == Some(l) && i.kind.is_unknown() {
                    i.kind = Kind::SACK;
                }
            });
        }
        tracing::info!(tools = g.state.found.sewn, said = ?g.state.view.messages, text = %g.state.progress().summary, "a sack of another tool");
        return Ok(true);
    }
    tracing::info!(tools = g.state.found.sewn, text = %g.state.progress().summary, "no copy made a sack");
    Ok(false)
}
