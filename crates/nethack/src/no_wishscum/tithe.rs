//! What it pays Minetown's priest for protection (`priest.c` `priest_talk`): the only armor that costs gold, weighs nothing and stays on in every
//! body. He asks for twice 150 to 250 pieces for each experience level, so it is cheapest early, and gives 2 to 4 points the first time and one
//! each time after.

use std::time::Duration;

use super::live::{DRY, shifted};
use crate::copies::{Tried, Verdict};
use crate::data::Species;
use crate::data::role::{Race, Role};
use crate::geom::{Branch, Place, Square};
use crate::kit::Goal;
use crate::map::route::Reach;
use crate::map::{Level, Terrain};
use crate::moves::walk;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::State;

/// The least he asks for, for each experience level.
const LEAST: u32 = 300;
/// The levels of the Mines that Minetown is on one of (`dungeon.lua`).
const TOWN: std::ops::RangeInclusive<u8> = 3..=4;
/// How often it goes about for him before it lets him be.
const TRIES: u8 = 12;

impl State {
    /// Whether it has the gold for him, and he may still be found.
    pub fn tithes(&self) -> bool {
        let able = self.ruleset.finds_gear && !self.reached.contains(&Goal::Wand) && !self.hero.polymorphed;
        let past = |(p, been): (&Place, &super::Been)| {
            let done = been.dry >= DRY && (p.level == *TOWN.end() || self.town(*p));
            p.branch == Branch::Mines && (p.level > *TOWN.end() || done || self.overrun(*p))
        };
        able && self.found.tithed < TRIES
            && self.gold() >= LEAST * u32::from(self.hero.xl)
            && !self.found.levels.iter().any(past)
    }

    /// Whether it goes to the Mines for him before it is grown for them: a Healer from the first turn, who sees what comes to sleep with a wand
    /// and heals by a spell, and others at the third level, or at the first where their people are its friends.
    pub fn pilgrim(&self) -> bool {
        let friends = matches!(self.hero.race, Race::Dwarf | Race::Gnome);
        let early = friends || self.hero.role == Role::Healer;
        self.tithes() && self.hero.xl >= if early { 1 } else { 3 }
    }

    /// Whether it leaves a level on its way to him as soon as it knows how: each level of experience that it gains there costs it a point or two of
    /// his protection. One with 1,322 pieces went into the Mines on the 4th level, and stood in Minetown on the 6th, where he asks for 1,800.
    pub fn hurries(&self) -> bool {
        let Some(level) = self.level().filter(|_| self.pilgrim()) else {
            return false;
        };
        let place = self.hero.place;
        let down = level.way(false).is_some();
        match place.branch {
            Branch::Doom if place.level == 1 => down,
            Branch::Doom => match self.dungeon.way_into(Branch::Mines) {
                Some((from, _)) => from == place,
                None => (2..=4).contains(&place.level) && self.stairs(false).len() > 1,
            },
            Branch::Mines => down && (place.level < *TOWN.start() || place.level == *TOWN.start() && !self.town(place)),
            _ => false,
        }
    }

    /// Whether a level of the Mines is Minetown, by what it has seen of it: no other above their end has doors (`minefill.lua`).
    fn town(&self, place: Place) -> bool {
        let built = |l: &Level| {
            l.known()
                .any(|q| matches!(l.terrain(q), Terrain::Door(_) | Terrain::Altar))
        };
        place.branch == Branch::Mines
            && TOWN.contains(&place.level)
            && self.dungeon.level(place).is_some_and(|l| built(l))
    }

    /// Whether orcs have the town, who left no priest in it (`minetn-1.lua`). One looked for him there for 1,500 turns.
    fn overrun(&self, place: Place) -> bool {
        const MANY: usize = 4;
        let slain = self.kills.iter().filter(|k| k.at.place == place);
        let slain = slain.filter(|k| k.species.info().class == "ORC").count();
        let all = self.foes().filter(|m| m.class() == "ORC").count();
        let here = if place == self.hero.place { all } else { 0 };
        slain + here >= MANY && self.town(place)
    }

    /// What a level of experience is worth less to one on its way to him that has too little gold for him after it. It comes later as well, and the
    /// protection does not: one with 1,766 pieces killed four gnomes in Minetown, and he asked for 1,800.
    pub fn forfeits(&self, from: &State) -> i64 {
        /// Worth 15 hundredths of its HP and no more: it still kills who would kill it.
        const LOST: i64 = 150;
        let grown = i64::from(self.hero.xl) - i64::from(from.hero.xl);
        let short = self.gold() < LEAST * u32::from(self.hero.xl);
        if grown > 0 && short && from.pilgrim() {
            400 * grown + LOST
        } else {
            0
        }
    }

    /// Whether it stands where Minetown may be, and looks for him.
    pub fn in_town(&self) -> bool {
        self.in_branch(Branch::Mines) && TOWN.contains(&self.hero.place.level) && self.tithes()
    }

    /// Where he is, once it has seen him.
    pub fn priest(&self) -> Option<Square> {
        let at = self.around.nearest(Species::ALIGNED_CLERIC, self.hero.at)?;
        let calm = self.around.peaceful(Species::ALIGNED_CLERIC, self.hero.at);
        (calm && self.in_town()).then_some(at)
    }

    /// The nearest square beside him, or on the altar that he stays by while nobody has seen him.
    fn temple(&self) -> Option<Square> {
        let level = self.level().filter(|_| self.in_town())?;
        let ways = Reach::new(level, self.hero.at, &self.way(&self.boulders()));
        let free = |q: &Square| *q == self.hero.at || self.monster_at(*q).is_none();
        let near: Vec<Square> = match self.priest() {
            Some(at) => at.around().map(|(_, q)| q).collect(),
            None => level.squares(Terrain::Altar).collect(),
        };
        let all = near.into_iter().filter(free);
        all.filter_map(|q| Some((ways.cost(q)?, q))).min().map(|w| w.1)
    }
}

impl State {
    /// Where it goes now to pay him.
    pub fn alms(&self) -> Option<Square> {
        let calm = !self.pressed(4) && !self.view.engulfed && self.view.prompt.is_none() && !self.hero.below(40);
        self.temple().filter(|_| calm)
    }
}

/// Goes to him and pays him, as the best of some copies did. Says whether it did something.
pub async fn pay(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 32;
    let Some(to) = g.state.alms().filter(|_| !g.copy) else {
        return Ok(false);
    };
    g.state.found.tithed += 1;
    if to != g.state.hero.at {
        match walk(g, to, "a priest").await {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
                g.state.found.tithed += TRIES / 4;
                return Ok(false);
            }
            went => went?,
        }
    }
    let Some(him) = g.state.priest() else {
        return Ok(true);
    };
    // He goes about his temple, and may be a step off again.
    if !him.beside(g.state.hero.at) {
        return Ok(true);
    }
    let from = g.state.clone();
    let set = g.copies(COPIES, "a priest", |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            give(c).await
        })
    });
    let judge = |t: &Tried<()>| match from.hero.ac - t.state.hero.ac {
        gain if gain > 0 && !t.died() && t.state.wronged(&from) == 0 => {
            Verdict::Worth(10_000 * i64::from(gain) + i64::from(t.state.gold()))
        }
        _ => Verdict::Never,
    };
    let best = set.within(Duration::from_secs(2)).best(judge).await;
    let paid = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    tracing::info!(paid, had = from.gold(), left = g.state.gold(), ac = from.hero.ac, now = g.state.hero.ac, text = %g.state.progress().summary, "a priest");
    Ok(true)
}

/// One copy's gifts, each of as much as he names for protection, while it has that.
async fn give(c: &mut Game) -> Result<(), Halt> {
    for _ in 0..12 {
        let s = &c.state;
        if s.pressed(2) || s.gold() < LEAST * u32::from(s.hero.xl) {
            break;
        }
        let Some(him) = s.priest() else { break };
        let Some(dir) = s.hero.at.toward(him).filter(|_| him.beside(s.hero.at)) else {
            // He comes back, or it goes after him.
            match s.temple().filter(|to| *to != s.hero.at) {
                Some(to) => walk(c, to, "a priest").await?,
                None => c.play(Request::search(1)).await?,
            }
            continue;
        };
        c.keys(format!(r"#chat\r{}", dir.key())).await?;
        for _ in 0..6 {
            let Some(asked) = c.state.view.prompt.clone() else {
                if c.state.view.status.is_some() {
                    break;
                }
                c.keys(r"\r").await?;
                continue;
            };
            // "How much will you offer (suggested: 400 or 800)?" The second is for protection.
            let price = asked
                .rsplit(" or ")
                .next()
                .and_then(|p| p.split(')').next()?.trim().parse::<u32>().ok());
            match price.filter(|p| asked.contains("suggested") && *p <= c.state.gold()) {
                Some(price) => c.keys(format!(r"{price}\r")).await?,
                None => return c.keys(r"\e").await,
            }
        }
    }
    Ok(())
}
