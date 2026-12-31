//! The way up on its own feet and with no copies, for a hero that little can hurt: to the stairs, or to where more of the level will show, with
//! a blow at whatever stands in the way. Each stop looks again at who is about it, and where one of them is dangerous copies go first as ever.

use std::collections::BTreeSet;

use super::past;
use crate::data::{Kind, Species};
use crate::geom::Square;
use crate::legs::planes::crossed;
use crate::legs::{climb, sanctum};
use crate::map::Terrain;
use crate::map::route::{Reach, Way};
use crate::moves::heal;
use crate::play::{Game, Halt};
use crate::push::{advance, care};
use crate::scout::Trail;
use crate::state::foes::RAY;
use crate::state::{Form, Item, Prop, State};
use crate::text::Conditions;

/// The share of its HP under which copies go first again, with nothing to drink and with a potion that makes it whole.
const FLOOR: i32 = 50;
const DEEP: i32 = 20;
/// The share under which it drinks that.
const LOW: i32 = 40;
/// The turns of blows from all about it that it can take before it is down to that.
const TURNS: f64 = 10.0;

impl State {
    /// Whether it has the HP of its own and the AC to walk among most of what lives in Gehennom.
    pub fn sturdy(&self) -> bool {
        self.ruleset.finds_gear && self.hero.own_hp().1 >= 120 && self.hero.ac <= -20
    }

    /// The HP that all within two squares take from it in a turn, by their blows and its AC (`mhitu.c` `mattacku`, `hitmu`). `None` where one of
    /// them may cost it more than HP, or its life at one blow.
    pub fn bleeds(&self) -> Option<f64> {
        let breath = !self.has(Prop::Reflection);
        let from_afar = |s: Species| climb::LORDS.contains(&s) || breath && s.info().costs.contains(&"DISN");
        if self.foes_in(RAY).filter_map(|m| m.species).any(from_afar) {
            return None;
        }
        let dire = |s: Species| s.info().costs.contains(&"SLEE") && !self.has(Prop::SleepResistance);
        if self
            .foes_in(2)
            .any(|m| self.dire(m) || m.steals() || m.species.is_some_and(dire))
        {
            return None;
        }
        let ac = f64::from(self.hero.ac);
        // Below 0 it is a throw of its size that makes a blow miss, and another one that softens it.
        let throws = || 1..=(-self.hero.ac).max(1);
        let mean = |of: &dyn Fn(f64) -> f64| {
            throws()
                .map(|r| of(if ac < 0.0 { f64::from(r) } else { -ac }))
                .sum::<f64>()
                / throws().count() as f64
        };
        let all = self.foes_in(2).map(|m| {
            // Something that it does not see.
            let (level, speed, hit, casts) = m.species.map_or((15, 12, 40, false), |s| {
                let i = s.info();
                let casts = i.costs.iter().any(|c| matches!(*c, "SPEL" | "CLRC"));
                (i.level, i.speed, i.hit, casts)
            });
            let level = f64::from(level);
            let lands = mean(&|r| (9.0 + level - r).clamp(0.0, 20.0) / 20.0);
            // The table has the sum of its attacks, and each of them is softened by itself.
            let blows = if hit > 12 { 3.0 } else { 1.0 };
            let half = f64::from(hit) / blows / 2.0;
            let blow = if hit == 0 {
                0.0
            } else {
                mean(&|r| if ac < 0.0 { (half - r).max(1.0) } else { half })
            };
            let spell = if casts { level / 2.0 } else { 0.0 };
            lands * (blows * blow + spell) * f64::from(speed) / 12.0
        });
        Some(all.sum())
    }

    /// Whether it is one to go up on its own feet, and stands where that is the way.
    fn walks(&self) -> bool {
        let hands = matches!(self.hero.form, None | Some(Form::Xorn | Form::Lich | Form::Vampire));
        let dazed = Conditions(Conditions::ASTRAY.0 | Conditions::BLIND.0 | Conditions::SICK.0);
        let own = hands && !self.hero.polymorphed && !self.hero.is(dazed);
        // There the way is another one: over water, past a gaze, or out of a temple.
        let castle = self.dungeon.special("castle") == Some(self.hero.place);
        let apart = sanctum::inside(self) || castle || climb::by_medusa(self);
        self.sturdy() && own && !apart && !self.view.engulfed && self.pack.relics().amulet
    }

    /// Whether it does so from here with no copy before it.
    pub fn strolls(&self) -> bool {
        let floor = if self.renews() { DEEP } else { FLOOR };
        let spare = f64::from(self.hero.hp - self.hero.hp_max * floor / 100);
        self.walks() && spare > 0.0 && self.bleeds().is_some_and(|n| n * TURNS <= spare)
    }

    /// Whether it has a potion at hand that gives it all its own HP back.
    fn renews(&self) -> bool {
        let whole = |i: &Item| i.kind == Kind::POT_FULL_HEALING && !i.cursed();
        self.hero.form.is_none() && self.pack.find(whole).is_some()
    }
}

/// The stairs up, if a way that is known leads there.
fn stairs(s: &State) -> Option<Square> {
    let level = s.level()?;
    let way = Way {
        secrets: true,
        ..s.way(&[])
    };
    let reach = Reach::new(level, s.hero.at, &way);
    level.ups().into_iter().find(|up| reach.cost(*up).is_some())
}

/// Where more of the level will show: a square with something unseen beside it that it has not stood on yet, near here and near the stairs.
/// What stays unseen from beside it is rock.
fn edge(s: &State, trod: &BTreeSet<Square>) -> Option<Square> {
    const PULL: u32 = 2;
    let level = s.level()?;
    let boulders = s.boulders();
    let way = Way {
        secrets: true,
        ..s.way(&boulders)
    };
    let reach = Reach::new(level, s.hero.at, &way);
    let up = level.up();
    let dark = |q: Square| q.around().any(|(_, n)| level.terrain(n) == Terrain::Unseen);
    let far = |q: Square| up.map_or(0, |up| PULL * u32::from(q.dist(up)));
    let all = level.known().filter(|q| !trod.contains(q) && dark(*q));
    all.filter_map(|q| Some((reach.cost(q)? + far(q), q)))
        .min()
        .map(|w| w.1)
}

/// Up a level, or as far on the way there as it can go so. Says whether that brought it on: where it did not, copies look for the way.
pub async fn up(g: &mut Game) -> Result<bool, Halt> {
    const MOVES: usize = 300;
    /// Moves in a row that brought it nowhere and killed nobody.
    const VAIN: u16 = 20;
    if g.copy || g.state.view.prompt.is_some() || g.state.view.status.is_none() || !g.state.walks() {
        return Ok(false);
    }
    // Whoever is about: a Samurai fought on in sets of copies from 143 HP down to 26 of 250, a turn or two each, with five of these in his pack.
    if g.state.hero.below(LOW) && g.state.renews() {
        heal(g).await?;
        tracing::info!(text = %g.state.progress().summary, "a drink on the way up");
        return Ok(true);
    }
    if !g.state.strolls() {
        tracing::info!(bleeds = ?g.state.bleeds(), foes = %g.state.about(), text = %g.state.progress().summary, "copies go first");
        return Ok(false);
    }
    let h = &g.state.hero;
    let (from, begun, start, hp) = (h.place, h.turn, h.at, h.hp);
    let mut trail = Trail::of(g, 0);
    let (mut trod, mut vain, mut moves) = (BTreeSet::from([start]), 0, 0);
    let mut told = false;
    let (why, on) = loop {
        if g.state.hero.place != from {
            break ("the next level", true);
        }
        if !g.state.pack.relics().amulet {
            break ("the Amulet is gone", true);
        }
        if moves >= MOVES || vain > VAIN {
            break ("no way on", false);
        }
        moves += 1;
        // What lies on the stairs hides them, and so does the hero: he stood on some and saw nothing more to go to. This costs no turn.
        let unknown = g.state.level().is_some_and(|l| l.up().is_none());
        if unknown && (!told || edge(&g.state, &trod).is_none()) {
            past::bare(g).await?;
            told = true;
        }
        let (turn, at, kills) = (g.state.hero.turn, g.state.hero.at, g.state.kills.len());
        let mut to = None;
        let went = match care(g, LOW).await {
            Ok(false) if !g.state.strolls() => break ("danger", true),
            Ok(false) if g.state.hero.hp < hp - g.state.hero.hp_max / 4 => break ("hurt", true),
            Ok(false) => {
                if let Some(up) = stairs(&g.state) {
                    // A mysterious force may throw it back down there, and copies tell when it does not. Medusa may stand by the next ones.
                    let s = &g.state;
                    if up == at && (s.in_gehennom() || climb::beneath_medusa(s) || climb::wades(s)) {
                        break ("the stairs", true);
                    }
                    climb::by_stairs(g, &trail).await
                } else if let Some(next) = edge(&g.state, &trod) {
                    to = Some(next);
                    let boulders = g.state.boulders();
                    let way = Way {
                        secrets: true,
                        ..g.state.way(&boulders)
                    };
                    advance(g, next, way, trail.idle).await
                } else {
                    break ("nothing more to see", false);
                }
            }
            cared => cared.map(|_| ()),
        };
        match went {
            Err(Halt::Stopped(_)) => break ("stopped", false),
            went => went?,
        }
        let h = &g.state.hero;
        trail.idle = if h.turn == turn { trail.idle + 1 } else { 0 };
        vain = if h.at == at && g.state.kills.len() == kills {
            vain + 1
        } else {
            0
        };
        trod.extend(crossed(at, h.at));
        trod.insert(h.at);
        // It cannot be come to, whatever the map says.
        trod.extend(to.filter(|_| vain > 4));
    };
    let turns = g.state.hero.turn - begun;
    tracing::info!(why, moves, turns, ?from, ?start, at = ?g.state.hero.at, lost = hp - g.state.hero.hp, foes = %g.state.about(), text = %g.state.progress().summary, "a stroll");
    Ok(on && turns > 0)
}
