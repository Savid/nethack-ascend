//! Another body, for a hero with no armor that it would burst: four bites and claws of 2d10 each in place of her fists, wings, and HP
//! that go before her own do. Taken by a wand of polymorph and a ring of polymorph control, it lasts 470 turns or more (`polyself.c` `polymon`).

use crate::conduct::Conduct;
use crate::copies::Verdict;
use crate::data::Kind;
use crate::geom::Branch;
use crate::kit::Phase;
use crate::legs::planes::EARTH;
use crate::map::Terrain;
use crate::moves::{drink_letter, put_on, take_out};
use crate::play::{Game, Halt};
use crate::push::vanish;
use crate::state::{Form, Item, State};
use crate::text::Conditions;

const ASKS: &str = "Become what kind of monster";

impl State {
    /// Whether she can drink a potion of `kind` now. One without hands opens no bag: a Knight's copies tried it at each step over Air.
    fn may_drink(&self, kind: Kind) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let is = |i: &Item| i.kind == kind && !i.cursed();
        let hands = self.hero.form.is_none_or(Form::hands);
        let holds = || self.pack.items.iter().any(is) || hands && self.pack.all().any(is);
        self.swore(Conduct::Nudist) && shown && holds()
    }

    /// Whether she is to drink speed now. A blessed potion lasts 160 turns at the least.
    pub fn hastes(&self) -> bool {
        let on = self.in_gehennom() || self.in_branch(Branch::Vlad) || self.in_branch(Branch::Planes);
        let on = on || self.in_branch(Branch::Quest) && self.legs.quest.admitted;
        on && self.hero.turn >= self.legs.hasty && self.may_drink(Kind::POT_SPEED)
    }

    /// Whether she is to drink what shows the invisible now, on her way to the Amulet or with it. A potion lasts 750 turns.
    pub fn peers(&self) -> bool {
        let on = self.invoked() && (self.in_gehennom() || self.in_branch(Branch::Planes));
        on && self.hero.turn >= self.legs.sighted && self.may_drink(Kind::POT_SEE_INVISIBLE)
    }

    /// Whether she is to vanish from sight now. For some 400 turns a potion two blows in three of whoever does not see her miss.
    pub fn fades(&self) -> bool {
        let on = [Branch::Quest, Branch::Vlad, Branch::Planes]
            .iter()
            .any(|b| self.in_branch(*b))
            || self.in_gehennom();
        on && !self.hero.invisible && self.may_drink(Kind::POT_INVISIBILITY)
    }

    /// Whether she is to take another body now: on the levels above Gehennom once something comes at her, and elsewhere always.
    pub fn changes(&self) -> bool {
        const NEAR: u8 = 5;
        self.may_change()
            && match self.phase() {
                // A wererat bit one with bare fists again each time she was cured, for 60 s.
                Phase::Stock => (self.equipped() || self.hero.lycanthrope) && self.met(NEAR),
                Phase::Below if self.in_branch(Branch::Doom) => self.met(NEAR),
                _ => true,
            }
    }

    /// Whether she can take one, and has none that is worth keeping.
    pub fn may_change(&self) -> bool {
        let h = &self.hero;
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        /// The hundredths of its HP under which a body is left for a new one.
        const SPENT: i32 = 50;
        self.swore(Conduct::Nudist)
            && !self.swore(Conduct::Polyselfless)
            && (h.form.is_none() && !self.hurt()
                || h.form.is_some() && 100 * h.hp < SPENT * h.hp_max && !self.pressed(1))
            && !h.polymorphed
            && h.form.is_none_or(Form::hands)
            && !h.is(Conditions::ASTRAY)
            && shown
            && self.shifter().is_some()
            && self.pack.ring(Kind::RIN_POLYMORPH_CONTROL)
    }

    /// Whether she can take whatever body she likes: a xorn's goes through the Sanctum's rock, past the graves and into the temple by any wall.
    pub fn delves(&self) -> bool {
        let shown = self.view.prompt.is_none() && !self.view.engulfed && !self.hero.is(Conditions::ASTRAY);
        let may = self.swore(Conduct::Nudist) && !self.swore(Conduct::Polyselfless) && shown;
        may && self.shifter().is_some() && self.pack.ring(Kind::RIN_POLYMORPH_CONTROL)
    }

    /// The body to take. In rock no other than a xorn's moves. In the Sanctum one that lost it among those who met her there takes another: no
    /// other gets into the temple so soon.
    fn shape(&self) -> Form {
        let rock = matches!(self.underfoot(), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
        let sanctum = self.dungeon.bottom(Branch::Gehennom) == Some(self.hero.place) && !self.pack.relics().amulet;
        let earth = self.in_branch(Branch::Planes) && self.depth() == EARTH;
        let delves = sanctum && self.hero.form != Some(Form::Jabberwock) || earth && self.burrows();
        let through = delves || rock && (earth || !self.in_branch(Branch::Planes));
        if through && self.hero.body(Form::Xorn).is_some() {
            Form::Xorn
        } else {
            Form::Jabberwock
        }
    }
}

/// Takes it, in copies first: one zap in some makes a new hero of her instead, and its HP are rolled.
pub async fn change(g: &mut Game) -> Result<(), Halt> {
    const COPIES: usize = 12;
    if g.copy {
        return zap(g).await;
    }
    let set = g.copies(COPIES, "another body", |i, c| {
        Box::pin(async move {
            c.copy = true;
            if i > 0 {
                c.play(c.state.shifted(i, r"\e")).await?;
            }
            zap(c).await
        })
    });
    let judge = |t: &crate::copies::Tried<()>| match t.out {
        Ok(()) if t.state.hero.form.is_some() => Verdict::Worth(t.state.hero.hp.into()),
        _ => Verdict::Never,
    };
    match set.hurried().best(judge).await {
        Some(best) => g.replay(best.log).await.map(drop),
        None => Ok(()),
    }
}

/// Drinks a potion of speed.
pub async fn haste(g: &mut Game) -> Result<(), Halt> {
    g.state.legs.hasty = g.state.hero.turn + 160;
    drink(g, Kind::POT_SPEED).await
}

async fn drink(g: &mut Game, kind: Kind) -> Result<(), Halt> {
    let is = move |i: &Item| i.kind == kind && !i.cursed();
    let letter = match g.state.pack.find(is).and_then(|i| i.letter) {
        Some(l) => Some(l),
        None => take_out(g, is, 1).await?,
    };
    match letter {
        Some(l) => drink_letter(g, l).await,
        None => Ok(()),
    }
}

/// All of these, where they are due. Says whether any was. What keeps her from it is no reason not to go on.
pub async fn ready(g: &mut Game) -> Result<bool, Halt> {
    let done = if g.state.changes() {
        change(g).await
    } else if g.state.peers() {
        drink(g, Kind::POT_SEE_INVISIBLE).await
    } else if g.state.fades() {
        vanish(g).await
    } else if g.state.hastes() {
        haste(g).await
    } else {
        return Ok(false);
    };
    match done {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => Ok(false),
        done => done.map(|()| true),
    }
}

async fn zap(g: &mut Game) -> Result<(), Halt> {
    put_on(g, Kind::RIN_POLYMORPH_CONTROL).await?;
    let (Some(wand), Some(body)) = (g.state.shifter(), g.state.hero.body(g.state.shape())) else {
        return Ok(());
    };
    g.keys(format!("z{wand}.")).await?;
    g.answer(ASKS, format!(r"{body}\r")).await?;
    // What the new body says may fill more than a line.
    if g.state.view.prompt.is_some() || g.state.view.status.is_none() {
        g.keys(r"\e").await?;
    }
    Ok(())
}
