//! Another body, by a wand of polymorph and a ring of polymorph control. What hits the hero wears that body down first, with HP that grow
//! back, and leaves it as it was before. One zap in five makes it a new human whatever it asks for (`polyself.c`), so copies zap first.

use super::live::shifted;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Slot, Species};
use crate::geom::Branch;
use crate::moves::put_on;
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Form, Item, State};
use crate::text::Conditions;

const COPIES: usize = 12;
/// Charges it keeps for when it is in need: one becomes the mind flayer that wakes the Wizard.
const KEPT: u32 = 2;
/// Sickness does nothing to this one, and to become it ends one that is there already.
const CURED: &str = "ghoul";
/// What burns off slime.
const BURNS: &str = "salamander";
const ILL: Conditions = Conditions(Conditions::SICK.0 | Conditions::SLIMED.0);

impl State {
    /// The wand that changes it, where it can say into what.
    pub fn shifter(&self) -> Option<char> {
        let wand = |i: &Item| i.kind == Kind::WAN_POLYMORPH && i.spe > 0;
        let steers = self.pack.ring(Kind::RIN_POLYMORPH_CONTROL);
        self.pack.find(wand).filter(|_| steers).and_then(|i| i.letter)
    }
}

/// Sees to the body it goes through Gehennom in, once it is in need of it. Says whether it changed.
pub async fn shift(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // Rock is the safest way through the Valley, whose walls no tool opens.
    let valley = s.dungeon.special("valley") == Some(s.hero.place) && !s.hero.is(ILL);
    if valley && turn(g, Form::Xorn).await? {
        return Ok(true);
    }
    let s = &g.state;
    // From Vlad's Tower on what comes at it comes in crowds, and a hero that changed among them had lost half its HP by then.
    let deep = s.pack.relics().candelabrum && !s.in_branch(Branch::Vlad) && s.pack.charges(Kind::WAN_POLYMORPH) > KEPT;
    let bare = s.hero.form.is_none() && (s.pressed(6) || s.hero.below(60) || deep);
    // The ways to the Amulet and up with it lead through rock too (`past.rs`).
    let sanctum = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place) || s.pack.relics().amulet;
    let due = s.in_gehennom() && (bare && !sanctum || s.hero.is(ILL));
    if due { turn(g, Form::Lich).await } else { Ok(false) }
}

/// Turns it into `form`, where it has the means and is not in it. It is to be asked for again whenever the body is due: each lasts till
/// its HP are gone. What sickens or slimes the hero is cured first, by a body that ends it. Says whether it changed.
pub async fn turn(g: &mut Game, form: Form) -> Result<bool, Halt> {
    let s = &g.state;
    let ill = s.hero.is(ILL);
    let bound = !ill && (s.hero.form == Some(form) || s.view.engulfed) || s.view.prompt.is_some();
    if s.shifter().is_none() || bound {
        return Ok(false);
    }
    if g.copy {
        return zap(g, form).await;
    }
    // A xorn has 8 to 64 HP, and the walk to the Amulet takes most of them.
    let copies = if s.invoked() { 4 * COPIES } else { COPIES };
    let set = g.copies(copies, "another body", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            zap(c, form).await
        })
    });
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() => Verdict::Worth(t.state.hero.hp.into()),
        _ => Verdict::Never,
    };
    let Some(best) = set.best(judge).await else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    let h = &g.state.hero;
    tracing::info!(form = ?h.form, hp = h.hp, ac = h.ac, said = ?g.state.view.messages.first(), "another body");
    Ok(true)
}

/// Brings out one that sleeps or waits within 8 squares the straight way (`polyself.c` `domindblast`), through any wall. A blast reaches a mind 1 time in 10, and one that is hurt
/// waits no longer (`monmove.c` `m_move`), so copies send them out till it comes in sight. Says whether it did.
pub async fn rouse(g: &mut Game, foe: Species) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    let set = g.copies(COPIES, "a blast", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            blast(c, foe).await
        })
    });
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() => Verdict::Worth(t.state.hero.hp.into()),
        _ => Verdict::Never,
    };
    let Some(best) = set.best(judge).await else {
        return Ok(false);
    };
    let copy = best.index;
    let same = g.replay(best.log).await?;
    tracing::info!(copy, same, hp = g.state.hero.hp, foes = %g.state.about(), "a blast");
    Ok(g.state.sees(foe, u8::MAX))
}

async fn blast(c: &mut Game, foe: Species) -> Result<bool, Halt> {
    /// Each takes 10 points of energy.
    const BLASTS: usize = 12;
    /// The turns he takes to come.
    const COMES: usize = 4;
    let said = |s: &State, what: &str| s.view.messages.iter().any(|m| m.contains(what));
    let mut shaped = false;
    for _ in 0..BLASTS {
        if c.state.sees(foe, u8::MAX) {
            return Ok(true);
        }
        c.keys(r"#monster\r").await?;
        if !said(&c.state, "psychic energy") {
            if shaped || said(&c.state, "lack the energy") || !zap(c, Form::Flayer).await? {
                return Ok(false);
            }
            shaped = true;
            continue;
        }
        if said(&c.state, "lock in on") {
            for _ in 0..COMES {
                if c.state.sees(foe, u8::MAX) {
                    return Ok(true);
                }
                c.play(Request::search(1)).await?;
            }
        }
    }
    Ok(c.state.sees(foe, u8::MAX))
}

async fn zap(g: &mut Game, form: Form) -> Result<bool, Halt> {
    if !g.state.pack.wearing(Kind::RIN_POLYMORPH_CONTROL) {
        match put_on(g, Kind::RIN_POLYMORPH_CONTROL).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => return Ok(false),
            on => on?,
        }
    }
    if form == Form::Xorn {
        // A blow stops it. After the ritual no armor is worth what waiting for it costs, and what is left on bursts.
        let tries = if g.state.invoked() { 3 } else { 1 };
        for slot in [Slot::Cloak, Slot::Suit].repeat(tries) {
            let Some(l) = g.state.pack.armor(slot).and_then(|a| a.letter) else {
                continue;
            };
            match g.keys(format!(r"T{l}\e")).await {
                Err(Halt::Refused(_)) => {}
                off => off?,
            }
            if g.state.pack.armor(slot).is_some() && !g.state.invoked() {
                return Ok(false);
            }
        }
    }
    let steers = g.state.pack.wearing(Kind::RIN_POLYMORPH_CONTROL);
    let Some(wand) = g.state.shifter().filter(|_| steers) else {
        return Ok(false);
    };
    match g.keys(format!("z{wand}.")).await {
        Err(Halt::Refused(_)) => return Ok(false),
        zapped => zapped?,
    }
    let ill = g.state.hero.is(ILL);
    let body = match () {
        _ if g.state.hero.is(Conditions::SLIMED) => BURNS,
        _ if ill => CURED,
        _ => form.name(),
    };
    g.answer("Become what kind of monster", format!(r"{body}\r")).await?;
    if g.state.view.prompt.is_some() || g.state.view.status.is_none() {
        g.keys(r"\e").await?;
    }
    let h = &g.state.hero;
    Ok(if ill { !h.is(ILL) } else { h.form == Some(form) })
}
