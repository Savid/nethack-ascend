//! The way up on its own feet and with no copies, for a hero that little can hurt: to the stairs, or to where more of the level will show, with
//! a blow at whatever stands in the way. Each stop looks again at who is about it, and where one of them is dangerous copies go first as ever.

use std::collections::BTreeSet;

use super::past;
use crate::data::{Kind, Slot, Species};
use crate::geom::{Dir, Square};
use crate::guard;
use crate::legs::planes::crossed;
use crate::legs::{climb, sanctum};
use crate::map::Terrain;
use crate::map::route::{Reach, Way};
use crate::moves::{clear, heal};
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{advance, care, rings, strike};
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

    /// The HP that all within two squares take from it in a turn, by their blows, their spells and its AC (`mhitu.c` `mattacku`, `hitmu`). `None` where
    /// one of them may cost it more than HP, or its life at one blow.
    pub fn bleeds(&self) -> Option<f64> {
        let breath = !self.has(Prop::Reflection);
        if self
            .foes_in(RAY)
            .filter_map(|m| m.species)
            .any(|s| breath && s.info().costs.contains(&"DISN"))
            || self.foes_in(2).any(|m| self.halts(m))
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
        let shield = if self.has(Prop::MagicResistance) { 2.0 } else { 1.0 };
        let all = self.foes_in(2).map(|m| {
            // Something that it does not see.
            let (level, speed, hit, casts) = m.species.map_or((15, 12, 40, false), |s| {
                let i = s.info();
                (
                    i.level,
                    i.speed,
                    i.hit,
                    i.costs.iter().any(|c| matches!(*c, "SPEL" | "CLRC")),
                )
            });
            // So many dice of six are in the table for a caster's spells, of which one in twelve strikes (`mcastu.c`).
            let dice = if casts { f64::from(level / 2 + 1) } else { 0.0 };
            let spell = dice * 3.5 / 12.0 / shield;
            let hit = (f64::from(hit) - 6.0 * dice).max(0.0);
            let lands = mean(&|r| (9.0 + f64::from(level) - r).clamp(0.0, 20.0) / 20.0);
            // The table has the sum of its attacks, and each of them is softened by itself.
            let blows = if hit > 12.0 { 3.0 } else { 1.0 };
            let half = hit / blows / 2.0;
            let blow = if hit > 0.0 {
                mean(&|r| if ac < 0.0 { (half - r).max(1.0) } else { half })
            } else {
                0.0
            };
            (lands * blows * blow + spell) * f64::from(speed) / 12.0
        });
        Some(all.sum())
    }

    /// Whether copies go before it past that one. What only takes long to do harm to one so well armored it kills itself: a cockatrice turns to stone one
    /// in thirty that it hits, a mind flayer finds the way through one helmet in eight, and what a purple worm swallows at such an AC has thirty turns
    /// to cut its way out.
    fn halts(&self, m: &Monster) -> bool {
        // The Wizard takes the Amulet at one blow in twenty that hits, and comes along whatever it does.
        let fatal = |c: &&str| match *c {
            "DETH" | "PEST" | "FAMN" | "SSEX" => true,
            "PLYS" => !self.has(Prop::FreeAction),
            "SLEE" => !self.has(Prop::SleepResistance),
            "POLY" => !self.has(Prop::MagicResistance),
            "SLIM" => !guard::slime_cure(self),
            "DRIN" => self.pack.armor(Slot::Helm).is_none(),
            "STON" => !m.stones() || self.pack.wielded().is_none() && self.pack.armor(Slot::Gloves).is_none(),
            "DRST" | "DRDX" | "DRCO" => !self.has(Prop::PoisonResistance) && self.hero.hp <= 34,
            _ => false,
        };
        // The frost of one took 100 HP a turn, and what the other has swallowed is deadly ill.
        let lord = m.is(&[Species::ASMODEUS, Species::JUIBLEX]);
        lord || m.steals() || m.species.is_some_and(|s| s.info().costs.iter().any(fatal))
    }

    /// The way to one beside it that is best dead before it goes on: such as only takes long to do its harm, and comes along.
    fn slays(&self) -> Option<Dir> {
        let worst = |s: Species| s.info().costs.iter().any(|c| matches!(*c, "STON" | "DRIN" | "DRLI"));
        let foe = self
            .foes_in(1)
            .find(|m| m.species.is_some_and(worst) && !self.spare(m) && guard::strikes(self, m, true).is_none())?;
        self.hero.at.toward(foe.at)
    }

    /// Whether it is one to go up on its own feet, and stands where that is the way.
    fn walks(&self) -> bool {
        let hands = matches!(self.hero.form, None | Some(Form::Xorn | Form::Lich | Form::Vampire));
        let dazed = Conditions(Conditions::ASTRAY.0 | Conditions::SICK.0);
        let own = hands && !self.hero.polymorphed && !self.hero.is(dazed);
        // In the temple the way out is another one, until its door is found. Medusa's gaze is death to who meets it.
        let gaze = climb::by_medusa(self) && !self.faces_medusa();
        let apart = sanctum::inside(self) && stairs(self).is_none() || gaze;
        self.sturdy() && own && !apart && !self.view.engulfed && self.pack.relics().amulet
    }

    /// Whether it does so from here with no copy before it.
    pub fn strolls(&self) -> bool {
        let floor = if self.renews() { DEEP } else { FLOOR };
        let spare = f64::from(self.hero.hp - self.hero.hp_max * floor / 100);
        self.walks() && spare > 0.0 && self.bleeds().is_some_and(|n| n * TURNS <= spare)
    }

    /// Whether Medusa's gaze does nothing to it: it sees nothing, throws it back, or is of stone, or she is dead.
    pub fn faces_medusa(&self) -> bool {
        self.hero.is(Conditions::BLIND) || !self.minds_medusa()
    }

    /// Whether it is her that it has to cover its eyes from.
    pub fn minds_medusa(&self) -> bool {
        let stone = matches!(self.hero.form, Some(Form::Xorn | Form::Air));
        !stone && !self.has(Prop::Reflection) && self.killed(Species::MEDUSA).is_none()
    }

    /// Whether it covers its eyes on the stairs that lead up to her before it takes them.
    pub fn covers_up(&self) -> bool {
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands) && !self.view.engulfed;
        hands && !self.faces_medusa() && self.fold().is_some() && climb::beneath_medusa(self)
    }

    /// The keys of a death ray at Medusa: she has no defense against one (`monsters.h`). With its eyes covered the hero zaps at what it feels beside it by
    /// her stairs, where she waits for whoever comes up.
    pub fn slays_medusa(&self) -> Option<String> {
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        if !hands || !self.minds_medusa() || !climb::by_medusa(self) {
            return None;
        }
        let her = self.around.nearest(Species::MEDUSA, self.hero.at);
        let ray = her.and_then(|her| self.death_ray(her, 0));
        let hers = self.level().and_then(|l| l.way(false));
        let by_stairs = hers.is_some_and(|w| w.at.dist(self.hero.at) <= 1);
        let felt = || {
            let mut near = self.foes_in(1).filter(|m| m.species.is_none());
            near.find_map(|m| self.death_ray(m.at, 0))
        };
        ray.or_else(|| felt().filter(|_| by_stairs && self.folded().is_some()))
    }

    /// What covers its eyes.
    pub fn folded(&self) -> Option<&Item> {
        self.pack.items.iter().find(|i| i.on() && folds(i))
    }

    /// The letter of what it could cover them with.
    pub fn fold(&self) -> Option<char> {
        self.pack.find(|i| folds(i) && !i.cursed() && !i.on())?.letter
    }

    /// Whether it has a potion at hand that gives it all its own HP back.
    fn renews(&self) -> bool {
        let whole = |i: &Item| i.kind == Kind::POT_FULL_HEALING && !i.cursed();
        self.hero.form.is_none() && self.pack.find(whole).is_some()
    }
}

fn folds(i: &Item) -> bool {
    matches!(i.kind, Kind::BLINDFOLD | Kind::TOWEL)
}

/// What it crosses on its feet, and searches where a door is hidden.
fn afoot<'a>(s: &State, avoid: &'a [Square]) -> Way<'a> {
    Way {
        secrets: true,
        ..s.way(avoid)
    }
}

/// The stairs up, if a way that is known leads there, over water by a ring at hand.
fn stairs(s: &State) -> Option<Square> {
    let level = s.level()?;
    let way = climb::aloft(s, &[]).unwrap_or_else(|| afoot(s, &[]));
    let reach = Reach::new(level, s.hero.at, &way);
    level.ups().into_iter().find(|up| reach.cost(*up).is_some())
}

/// Where more of the level will show: a square with something unseen beside it that it has not stood on yet, near here and near the stairs, and
/// whether it takes the ring of levitation to come there. What stays unseen from beside it is rock.
fn edge(s: &State, trod: &BTreeSet<Square>) -> Option<(Square, bool)> {
    const PULL: u32 = 2;
    let level = s.level()?;
    let boulders = s.boulders();
    let up = level.up();
    let dark = |q: Square| q.around().any(|(_, n)| level.terrain(n) == Terrain::Unseen);
    let far = |q: Square| up.map_or(0, |up| PULL * u32::from(q.dist(up)));
    let nearest = |way: &Way| {
        let reach = Reach::new(level, s.hero.at, way);
        let all = level.known().filter(|q| !trod.contains(q) && dark(*q));
        let all = all.filter_map(|q| Some((reach.cost(q)? + far(q), q)));
        all.min().map(|w| w.1)
    };
    let walked = nearest(&afoot(s, &boulders));
    // On its feet it pushes a boulder, and from the air it does not.
    let walked = walked.or_else(|| nearest(&afoot(s, &[])).filter(|_| !s.hero.floats()));
    let flown = || climb::aloft(s, &boulders).and_then(|way| nearest(&way));
    walked.map(|q| (q, false)).or_else(|| flown().map(|q| (q, true)))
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
            // A blindfold is on for a reason, and the horn does nothing against it.
            Ok(false)
                if g.state.hero.is(Conditions::BLIND) && g.state.folded().is_none() && g.state.horn().is_some() =>
            {
                clear(g, Conditions::BLIND).await
            }
            Ok(false) => {
                let blocked = |m: &String| m.contains("is in your way");
                if let Some(dir) = g.state.slays() {
                    strike(g, dir, 4).await
                } else if trail.idle > 2 && g.state.view.messages.iter().any(blocked) {
                    // A peaceful one goes on by itself.
                    g.play(Request::search(5)).await
                } else if let Some(up) = stairs(&g.state) {
                    // A mysterious force may throw it back down there, and copies tell when it does not. Medusa may stand by the next ones.
                    let s = &g.state;
                    if up == at && (s.in_gehennom() || climb::beneath_medusa(s) || climb::wades(s)) {
                        break ("the stairs", true);
                    }
                    climb::by_stairs(g, &trail).await
                } else if let Some((next, flies)) = edge(&g.state, &trod) {
                    to = Some(next);
                    if flies {
                        // Water or lava lies between.
                        rings(g, &[Kind::RIN_LEVITATION, Kind::RIN_FREE_ACTION]).await
                    } else {
                        let way = afoot(&g.state, &[]);
                        advance(g, next, way, trail.idle).await
                    }
                } else {
                    break ("nothing more to see", false);
                }
            }
            cared => cared.map(|_| ()),
        };
        match went {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => break ("stopped", false),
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
