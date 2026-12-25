//! Another body for the way through Gehennom. As an arch-lich the armor a hero found counts from -6 and not from 10, what hits it wears
//! the lich down first, some 110 HP that grow back, and neither the touch of death nor a drain of levels does a thing to it.

use super::live::shifted;
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::moves::put_on;
use crate::play::{Game, Halt};
use crate::state::{Item, State};
use crate::text::Conditions;

const COPIES: usize = 12;
const BODY: &str = "arch-lich";
/// Sickness does nothing to this one, and to become it ends one that is there already.
const CURED: &str = "ghoul";
/// What burns off slime.
const BURNS: &str = "salamander";

impl State {
    /// The wand that changes it, where it can say into what.
    fn shifter(&self) -> Option<char> {
        let wand = |i: &Item| i.kind == Kind::WAN_POLYMORPH && i.spe > 0;
        let steers = self.pack.ring(Kind::RIN_POLYMORPH_CONTROL);
        self.pack.find(wand).filter(|_| steers).and_then(|i| i.letter)
    }
}

/// Takes that body, where it has the means and is in need of it: copies zap first, for one zap in five makes it a new human
/// whatever it asks for (`polyself.c`). Says whether it did.
pub async fn shift(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let ill = s.hero.is(Conditions(Conditions::SICK.0 | Conditions::SLIMED.0));
    let due = s.in_gehennom() && (s.pressed(6) || s.hero.below(60) || ill);
    let bound = s.hero.lich && !ill || s.view.engulfed && !ill || s.view.prompt.is_some();
    if s.shifter().is_none() || !due || bound {
        return Ok(false);
    }
    if g.copy {
        return zap(g, ill).await;
    }
    let set = g.copies(COPIES, "another body", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            zap(c, ill).await
        })
    });
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() => Verdict::Take,
        _ => Verdict::Never,
    };
    let Some(best) = set.best(judge).await else {
        return Ok(false);
    };
    // A form it chose is told of by the hero alone.
    let (lich, other) = (best.state.hero.lich, best.state.hero.polymorphed);
    g.state.hero.lich = lich;
    let same = g.replay(best.log).await?;
    (g.state.hero.lich, g.state.hero.polymorphed) = (lich && same, other && same || g.state.hero.polymorphed && !lich);
    tracing::info!(lich, same, hp = g.state.hero.hp, ac = g.state.hero.ac, said = ?g.state.view.messages.first(), "another body");
    Ok(true)
}

async fn zap(g: &mut Game, ill: bool) -> Result<bool, Halt> {
    if !g.state.pack.wearing(Kind::RIN_POLYMORPH_CONTROL) {
        match put_on(g, Kind::RIN_POLYMORPH_CONTROL).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => return Ok(false),
            on => on?,
        }
    }
    let Some(wand) = g
        .state
        .shifter()
        .filter(|_| g.state.pack.wearing(Kind::RIN_POLYMORPH_CONTROL))
    else {
        return Ok(false);
    };
    match g.keys(format!("z{wand}.")).await {
        Err(Halt::Refused(_)) => return Ok(false),
        zapped => zapped?,
    }
    let body = match () {
        _ if g.state.hero.is(Conditions::SLIMED) => BURNS,
        _ if ill => CURED,
        _ => BODY,
    };
    g.state.hero.lich = true;
    g.answer("Become what kind of monster", format!(r"{body}\r")).await?;
    if g.state.view.prompt.is_some() || g.state.view.status.is_none() {
        g.keys(r"\e").await?;
    }
    let is = g.state.hero.lich;
    if ill && is {
        // It is a weak one, to be left at the next need.
        (g.state.hero.lich, g.state.hero.polymorphed) = (false, true);
    }
    Ok(is)
}
