//! The candles of the ritual: two of the six chests about Vlad's own floor hold four to eight each (`tower1.lua`). They stand in
//! niches behind hidden doors, some with a vampire.

use super::{brawl, shape, trek};
use crate::data::Kind;
use crate::geom::{Branch, Place, Square};
use crate::look;
use crate::moves::{mend, take_stairs};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Form, Item, State};

impl State {
    /// Whether it stands in the tower without the candles it needs.
    pub fn wants_candles(&self) -> bool {
        self.in_branch(Branch::Vlad) && !self.candled() && self.found.niches.len() < NICHES
    }
}

const NICHES: usize = 6;

/// Puts out the candles that a flame lit in its pack. Seven of them burned out on the way from Vlad to the Book, 600 turns after he fell.
/// Says whether it did.
pub async fn snuff(g: &mut Game) -> Result<bool, Halt> {
    let lit = |s: &State| s.pack.find(|i: &Item| i.candle() && i.lit).and_then(|i| i.letter);
    let s = &g.state;
    let hands = s.hero.form.is_none_or(Form::hands) && !s.view.engulfed && s.view.prompt.is_none();
    let Some(l) = lit(s).filter(|_| hands && !s.invoked()) else {
        return Ok(false);
    };
    g.keys(format!("a{l}")).await?;
    // On the Candelabrum a flame lights them again.
    g.answer("Attach", "n").await?;
    tracing::info!(said = ?g.state.view.messages, "put its candles out");
    Ok(lit(&g.state).is_none())
}

/// Goes from one chest to the next till it has seven candles.
pub async fn candles(g: &mut Game) -> Result<(), Halt> {
    let top = Place::new(Branch::Vlad, 1);
    while !g.state.on_level(top) {
        let ladder = look::way(g, true).await?;
        take_stairs(g, ladder, true).await?;
    }
    let mut shut: Vec<Square> = Vec::new();
    while !g.state.candled() {
        // A worm opens no chest: one went to all six and took none of their candles.
        if g.state.hero.form.is_some_and(|f| !f.hands()) {
            if g.state.pressed(2) {
                brawl::out(g).await?;
            } else {
                g.play(Request::search(20)).await?;
            }
            continue;
        }
        let at = g.state.hero.at;
        let all = g.state.level().map_or(Vec::new(), |l| l.places("niche"));
        let left = all.into_iter().filter(|q| !g.state.found.niches.contains(q));
        let Some(next) = left.min_by_key(|q| (shut.contains(q), at.dist(*q))) else {
            return Err(Stop::Lacks(Kind::WAX_CANDLE.to_string()).into());
        };
        // Through the walls to all of them, where the hidden doors of the niches held others up. In its own body it goes there whole.
        let spare = g.state.pack.charges(Kind::WAN_POLYMORPH) > 2;
        if !(g.state.chooses() && spare && shape::turn(g, Form::Xorn).await?)
            && g.state.hero.form.is_none()
            && !g.state.pressed(4)
        {
            mend(g, 70).await?;
        }
        let open = match trek::over(g, next).await {
            Err(Halt::Stopped(why)) => {
                tracing::info!(%why, ?next, "no way to a chest");
                false
            }
            went => {
                went?;
                open(g).await?
            }
        };
        // One that is still shut is come back to, after the others.
        if open || shut.contains(&next) {
            g.state.found.niches.push(next);
        } else {
            shut.push(next);
        }
        tracing::info!(?next, candled = g.state.candled(), here = ?g.state.view.here, said = ?g.state.view.messages, "a chest of Vlad's");
    }
    Ok(())
}

/// Forces the chest underfoot with what does not break, tips it over and takes the candles. Says whether nothing is left in it.
async fn open(g: &mut Game) -> Result<bool, Halt> {
    let place: Square = g.state.hero.at;
    let mut forced = 0;
    for _ in 0..40 {
        // Each blow it takes breaks off the forcing.
        if g.state.foes_in(1).any(|m| !g.state.spare(m)) || g.state.view.engulfed {
            match brawl::out(g).await {
                Err(Halt::Stopped(_)) => return Ok(false),
                fought => fought?,
            }
        }
        if g.state.candled() {
            return Ok(true);
        }
        if g.state.hero.at != place || g.state.hero.below(40) {
            return Ok(false);
        }
        g.keys(":").await?;
        let lies = g.state.here("candle");
        if !lies && !g.state.here("chest") {
            return Ok(true);
        }
        if forced > 12 {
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
        if g.state.here("candle") || !g.state.here("chest") {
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
        if let Some(l) = pick.and_then(|i| i.letter) {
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
