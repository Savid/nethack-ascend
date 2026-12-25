//! The candles of the ritual: two of the six chests about Vlad's own floor hold four to eight each (`tower1.lua`). They stand in
//! niches behind hidden doors, some with a vampire.

use super::trek;
use crate::data::Kind;
use crate::geom::{Branch, Place, Square};
use crate::look;
use crate::moves::take_stairs;
use crate::play::{Game, Halt, Stop};
use crate::state::State;

impl State {
    /// Whether it stands in the tower without the candles it needs.
    pub fn wants_candles(&self) -> bool {
        self.in_branch(Branch::Vlad) && !self.candled() && self.found.niches.len() < NICHES
    }
}

const NICHES: usize = 6;

/// Goes from one chest to the next till it has seven candles.
pub async fn candles(g: &mut Game) -> Result<(), Halt> {
    let top = Place::new(Branch::Vlad, 1);
    while !g.state.on_level(top) {
        let ladder = look::way(g, true).await?;
        take_stairs(g, ladder, true).await?;
    }
    while !g.state.candled() {
        let at = g.state.hero.at;
        let all = g.state.level().map_or(Vec::new(), |l| l.places("niche"));
        let left = all.into_iter().filter(|q| !g.state.found.niches.contains(q));
        let Some(next) = left.min_by_key(|q| at.dist(*q)) else {
            return Err(Stop::Lacks(Kind::WAX_CANDLE.to_string()).into());
        };
        match trek::over(g, next).await {
            Err(Halt::Stopped(why)) => tracing::info!(%why, ?next, "no way to a chest"),
            went => {
                went?;
                open(g).await?;
            }
        }
        g.state.found.niches.push(next);
        tracing::info!(?next, candled = g.state.candled(), here = ?g.state.view.here, said = ?g.state.view.messages, "a chest of Vlad's");
    }
    Ok(())
}

/// Forces the chest underfoot with what does not break, tips it over and takes the candles.
async fn open(g: &mut Game) -> Result<(), Halt> {
    let place: Square = g.state.hero.at;
    let mut forced = 0;
    for _ in 0..12 {
        if g.state.hero.at != place || g.state.candled() {
            break;
        }
        g.keys(":").await?;
        let lies = g.state.here("candle");
        if !lies && (!g.state.here("chest") || forced > 5) {
            break;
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
                _ if asked.contains("tip it") => "y".to_owned(),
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
        forced += 1;
        let pick = g
            .state
            .pack
            .find(|i| i.kind.digs() && !i.cursed())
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
    Ok(())
}
