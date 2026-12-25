//! What the Castle's wand is for: the levels the Quest asks. It is good for one wish, for two cursed scrolls of genocide. Each,
//! read and answered with "wraith", sends in 4 to 6 (`read.c` `do_genocide`), one in two leaves a corpse (`mon.c`
//! `corpse_chance`), and a corpse eaten raises the hero a level.

use super::live::shifted;
use super::loot::devour;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Species};
use crate::kit::{Wish, XL};
use crate::moves::{mend, steady, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Bless, State};
use crate::text::Hunger;

pub const WRAITHS: Wish = Wish::stack(2, Bless::Cursed, Kind::SCR_GENOCIDE);

/// The copies of a fight with what a scroll sends in.
const COPIES: usize = 64;

impl State {
    fn sends(&self) -> Option<char> {
        let scroll = |i: &crate::state::Item| i.is(Kind::SCR_GENOCIDE, Bless::Cursed);
        self.pack.find(scroll).and_then(|i| i.letter)
    }
}

/// Uses the wand, once it is held: to grow, and else for what is most wanted. Says whether there was anything to do.
pub async fn grow(g: &mut Game) -> Result<bool, Halt> {
    let small = g.state.hero.xl < XL;
    // Four to six at once are too much for a hero of the first levels.
    if small && g.state.sends().is_some() && g.state.hero.xl >= 10 {
        mend(g, 90).await?;
        return call(g).await.map(|()| true);
    }
    let Some(wand) = g.state.granter().and_then(|i| i.letter).filter(|_| g.state.grants()) else {
        return Ok(false);
    };
    mend(g, 60).await?;
    // The game itself asks for the one wish: no copy sees what comes of it.
    g.keys(format!("z{wand}")).await?;
    if g.state.view.messages.iter().any(|m| m.contains("othing happens")) {
        wrest(g, wand).await?;
    }
    tracing::info!(said = ?g.state.view.messages, asked = ?g.state.view.prompt, "a zap of the wand");
    steady(g).await?;
    Ok(true)
}

/// Wrests the last wish from a wand with no charge left, which a zap does 1 time in 121 (`zap.c` `zappable`). The game itself zaps
/// on for it, a turn each, and no copy does.
async fn wrest(g: &mut Game, wand: char) -> Result<(), Halt> {
    const MOST: i64 = 700;
    let begun = g.state.hero.turn;
    while g.state.view.prompt.is_none() {
        if g.state.hero.turn - begun > MOST || g.state.hero.hunger >= Hunger::Weak {
            g.state.found.spent = true;
            break;
        }
        if g.state.pressed(2) {
            // It is held on to, for later.
            return Ok(());
        }
        g.keys(format!("z{wand}")).await?;
    }
    tracing::info!(
        turns = g.state.hero.turn - begun,
        spent = g.state.found.spent,
        "wrested the wand"
    );
    Ok(())
}

/// Reads the scroll and beats what comes, in copies first.
async fn call(g: &mut Game) -> Result<(), Halt> {
    let xl = g.state.hero.xl;
    let set = g.copies(COPIES, "wraiths", |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            feast(c).await
        })
    });
    let judge = |t: &Tried<()>| match &t.out {
        _ if t.died() || t.state.hero.below(20) => Verdict::Never,
        Err(Halt::Lost(_)) => Verdict::Never,
        _ => {
            let h = &t.state.hero;
            Verdict::Worth(100 * i64::from(h.xl) + 30 * i64::from(h.hp) / i64::from(h.hp_max.max(1)))
        }
    };
    let best = set.best(judge).await.ok_or(Stop::Fight)?;
    let copy = best.index;
    g.replay(best.log).await?;
    tracing::info!(from = xl, to = g.state.hero.xl, copy, text = %g.state.progress().summary, "ate of the wraiths");
    Ok(())
}

async fn feast(c: &mut Game) -> Result<(), Halt> {
    let Some(scroll) = c.state.sends() else { return Ok(()) };
    c.keys(format!("r{scroll}")).await?;
    c.answer("What type of monster do you want to genocide", r"wraith\r")
        .await?;
    let begun = c.state.hero.turn;
    for _ in 0..80 {
        steady(c).await?;
        if devour(c, Some(Species::WRAITH)).await? {
            continue;
        }
        let next = c.state.around.nearest(Species::WRAITH, c.state.hero.at);
        match next {
            Some(at) => match walk(c, at, "a wraith").await {
                Err(Halt::Stopped(_)) => c.play(Request::search(2)).await?,
                went => went?,
            },
            None if c.state.hero.turn - begun > 20 => break,
            None => c.play(Request::search(3)).await?,
        }
        if c.state.hero.turn - begun > 150 {
            break;
        }
    }
    Ok(())
}
