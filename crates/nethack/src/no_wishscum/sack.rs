//! A sack for what fire boils: its water, and the cursed potions of gain level that a zap makes of that. Each hit by fire takes one in three of a
//! stack in the open pack, and nothing of what lies in a bag (`zap.c` `destroy_items`): between the Valley and the Book 28 heroes lost 66 potions of
//! 93, and on the way up two lost most of 16 in four minutes.

use super::live::shifted;
use super::shape::try_tools;
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::map::Terrain;
use crate::play::{Game, Halt};
use crate::state::{Bless, Form, Item, State};
use crate::text::{Conditions, Load};

/// After so many times that nothing went in it leaves its sack alone.
const VAIN: u8 = 3;

pub fn boils(i: &Item) -> bool {
    i.is(Kind::POT_WATER, Bless::Uncursed) || i.is(Kind::POT_GAIN_LEVEL, Bless::Cursed)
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

    /// Whether it has too many of them to go without a sack, and a wand to make one with. A Ranger dropped his bugle for its weight before he
    /// had a quiet turn for that, and had 6 of 9 waters left at Vlad's.
    pub fn wants_sack(&self) -> bool {
        const LEAST: u32 = 4;
        let rich = self.pack.sum(boils) >= LEAST && self.pack.charges(Kind::WAN_POLYMORPH) > 1;
        rich && self.satchel().is_none() && !self.pack.relics().amulet && self.found.sewn == 0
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

/// Puts them into its sack. Says whether it did something.
pub async fn stash(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let loose = |s: &State| -> u32 { s.pack.items.iter().filter(|i| boils(i)).map(|i| i.count).sum() };
    let had = loose(s);
    let next = s.pack.find(boils).and_then(|i| i.letter);
    let able = !g.copy && s.sorts() && s.found.unbagged < VAIN;
    let Some((bag, l)) = s.satchel().zip(next).filter(|_| able) else {
        return Ok(false);
    };
    g.keys(format!(r"a{bag}s{l}\e")).await?;
    let went = loose(&g.state) < had;
    g.state.found.unbagged = if went { 0 } else { g.state.found.unbagged + 1 };
    tracing::info!(went, had, left = loose(&g.state), said = ?g.state.view.messages, text = %g.state.progress().summary, "potions into its sack");
    Ok(true)
}

/// Makes a sack of a tool that it can spare, once its instrument has opened the drawbridge for the last time. One tool in 21 comes out as a sack or
/// an oilskin one (`objects.h`). It takes a charge, so a hero with few potions does without. Copies look into it, as one of tricks bites. It
/// tries once. Says whether it did something.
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
