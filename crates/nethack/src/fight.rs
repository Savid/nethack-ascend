//! A fight judged in copies: each copy fights it from its own dice, and the game then plays the one that came out best, in
//! one run. A copy only fights: it makes no copies of its own.

use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;

use crate::copies::{Harm, Tried, Verdict};
use crate::data::{Kind, Species};
use crate::geom::{Branch, Spot, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::planes::EARTH;
use crate::moves::{rest, steady, walk_until};
use crate::no_wishscum::shape;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::proto::request::WAIT;
use crate::state::foes::RAY;
use crate::state::{Form, State};
use crate::text::Conditions;

/// Copies a fight is tried in.
const TRIES: usize = 8;
/// How many are asked for first, where the hero is in no danger. In twenty plays one of three was played in 92 of 100 fights, and over 26
/// races four in ten copies made for fights never answered once.
const FIRST: usize = 3;
/// What a full healing drunk, and a harm no gain is worth, count beside a hundredth of the hero's HP.
const POTION: i64 = 40;
const GRAVE: i64 = 1000;
/// The same of a point of enchantment, which does not come back as HP does. In a Gehennom with more disenchanters 30 Monks came to the
/// Amulet 6 points short of what they had at the Castle, and 30 others 2 with this.
const DRAINED: i64 = 20;
/// What a copy that stopped short of its leg's end counts less.
const STOPPED: i64 = 100;
/// The hundredths of its HP a copy may lose and still be played before the rest have landed.
const CHEAP: i64 = 10;
/// Death rays kept from any fight they are not for: the Wizard's, the high priest's two and two more for the Plane of Earth.
const RAYS_KEPT: u32 = 5;

/// How long a game waits for room for its copies, and how often it asks.
const ROOM: Duration = Duration::from_secs(20);
const SOON: Duration = Duration::from_millis(500);
/// How long for the rest of them, once the first have all died.
const SHORT: Duration = Duration::from_secs(3);

/// HP in hundredths of the most. A body she chose is worth something beside her own.
fn share(s: &State) -> i64 {
    if s.hero.spends_body() {
        return 100 + i64::from(s.hero.hp) * 50 / i64::from(s.hero.hp_max.max(1));
    }
    i64::from(s.hero.hp) * 100 / i64::from(s.hero.hp_max.max(1))
}

/// What a copy is worth to the game `before` it: the HP it ended with, less what it spent and lost. `None` for a dead one.
pub fn worth<T>(before: &State, t: &Tried<T>) -> Option<i64> {
    let held = |s: &State| i64::from(s.pack.count(Kind::POT_FULL_HEALING));
    let harms = t.harms(before);
    let grave = harms.iter().filter(|h| h.grave(before.pack.relics())).count() as i64;
    let drained = |h: &Harm| if let Harm::Drained(n) = h { i64::from(*n) } else { 0 };
    let drained: i64 = harms.iter().map(drained).sum();
    let drunk = (held(before) - held(&t.state)).max(0);
    let turns = (t.state.hero.turn - before.hero.turn) / 20;
    (!t.died()).then(|| share(&t.state) - drunk * POTION - grave * GRAVE - drained * DRAINED - turns)
}

impl Game {
    /// Plays `leg` in `n` copies, the `i`th from `i` dice further on, and then in the game as the best of them went. `gain`
    /// is what a copy did for the leg, in hundredths of HP; one that gained `enough` and lost little ends the search. The `first`
    /// of them are asked for alone, and the others only if none of those ends it.
    /// Answers what the leg did there, or `None` when the game went another way than its copy.
    pub async fn rehearse<T, F>(
        &mut self,
        (first, n): (usize, usize),
        why: &'static str,
        enough: i64,
        gain: impl Fn(&Tried<T>) -> i64,
        leg: F,
    ) -> Result<Option<T>, Halt>
    where
        T: Send + 'static,
        F: for<'g> Fn(usize, &'g mut Game) -> BoxFuture<'g, Result<T, Halt>> + Send + Sync + 'static,
    {
        let before = self.state.clone();
        let leg = Arc::new(leg);
        let mut began = self.clock.now();
        let mut best = None;
        let mut from = 0;
        let best = loop {
            let leg = leg.clone();
            let mut landed = 0;
            let part = if from == 0 { first } else { n - from };
            let set = self.copies_from(from, part, why, move |i, c| {
                let leg = leg.clone();
                Box::pin(async move {
                    c.copy = true;
                    // A line in the dust takes one turn however many letters it has, and a hero that steps aside to write takes
                    // more.
                    if i > 0 && c.state.bare(c.state.hero.at) {
                        c.play(c.state.shifted(i, r"\e")).await?;
                    } else if i > 0 {
                        c.play(Request::after(i as u16 - 1, WAIT)).await?;
                    }
                    leg(i, c).await
                })
            });
            let judge = |t: &Tried<T>| {
                landed += 1;
                match (worth(&before, t), gain(t)) {
                    (None, _) => Verdict::Never,
                    (Some(w), g) if t.out.is_err() => Verdict::Worth(w + g - STOPPED),
                    (Some(w), g) if g >= enough && w >= share(&before) - CHEAP => Verdict::Take,
                    (Some(w), g) => Verdict::Worth(w + g),
                }
            };
            let taken = set.better(&mut best, judge).await;
            if !taken && landed > 0 && from + part < n {
                (from, began) = (from + part, self.clock.now());
                continue;
            }
            match best.take() {
                // One of the first is worth playing though there is no room for the others now.
                Some((_, best)) => break best,
                None if landed > 0 => return Err(Stop::Fight.into()),
                // The game stands still till there is room, which costs it no turn.
                None if from > 0 && self.past(began, SHORT) => return Err(Stop::Fight.into()),
                None if self.past(began, ROOM) => return Err(Stop::Alone.into()),
                None => self.clock.sleep(SOON).await,
            }
        };
        if !self.replay(best.log).await? {
            return Ok(None);
        }
        // What the leg noted is in no row.
        self.state.legs = best.state.legs;
        match best.out {
            // Where no copy may go first, the game goes on by itself.
            Err(Halt::Refused(Refusal::Fishes)) => leg(0, self).await.map(Some),
            out => out.map(Some),
        }
    }
}

/// Fights what stands beside the hero, in copies first where it may cost more than HP to spare.
pub async fn fight(g: &mut Game) -> Result<(), Halt> {
    // What is near and not yet beside the hero gives copies nothing to try.
    let met = g.state.view.engulfed || g.state.foes_in(1).next().is_some();
    if g.copy || !g.state.ruleset.copies || !met || g.state.outclasses() && !g.state.by_water() {
        return steady(g).await;
    }
    // A hero in found gear loses fights that one with all it wished for does not, so it chooses again every few turns.
    if g.state.ruleset.finds_gear {
        return match Box::pin(crate::no_wishscum::brawl::out(g)).await {
            // Nothing there to strike, then.
            Err(Halt::Stopped(Stop::Fight)) if !g.state.endangered() => steady(g).await,
            fought => fought,
        };
    }
    let first = if g.state.endangered() { TRIES } else { FIRST };
    g.rehearse((first, TRIES), "fight", 0, |_| 0, |i, c| Box::pin(brawl(c, i)))
        .await
        .map(|_| ())
}

/// One way to fight it: the second copy zaps first, where there is something in line to zap.
async fn brawl(g: &mut Game, i: usize) -> Result<(), Halt> {
    let ray = g.state.foes_in(RAY).find_map(|m| g.state.death_ray(m.at, RAYS_KEPT));
    if let Some(keys) = ray.filter(|_| i == 1) {
        g.keys(keys).await?;
    }
    steady(g).await
}

impl State {
    pub fn kills_of(&self, foe: Species) -> usize {
        self.kills.iter().filter(|k| k.species == foe).count()
    }

    /// Whether the hero may fight what is near with no copy: it has HP to spare for some rounds of it, and nothing near takes
    /// more than HP.
    pub fn outclasses(&self) -> bool {
        let rounds = if self.ruleset.finds_gear { 10 } else { 3 };
        !self.view.engulfed && !self.danger_beside() && self.hero.hp - self.hit() * rounds > self.low()
    }

    /// Whether a fight may be lost before more copies come: it has lost half its HP, something digests or holds it, or what is near
    /// can take the rest in two rounds or cost it more than HP.
    fn endangered(&self) -> bool {
        const ROUNDS: i32 = 2;
        let bound = self.view.engulfed || self.hero.is(Conditions(Conditions::HELD.0 | Conditions::STUNNED.0));
        bound || self.hero.below(50) || self.danger_beside() || self.hit() * ROUNDS >= self.hero.hp
    }

    /// How much what is near hits for in a round.
    fn hit(&self) -> i32 {
        let hits = self
            .foes_in(2)
            .map(|m| m.species.map_or(40, |s| i32::from(s.info().hit)));
        hits.sum()
    }

    /// Where the last of a kind died.
    pub fn fell(&self, foe: Species) -> Option<Spot> {
        self.killed(foe).map(|k| k.at)
    }

    /// The rays of death that it has for whoever stands in its way. A hero that finds its gear keeps the last two from the Castle's wand on for the Wizard on
    /// Earth, who is there whatever it did to him before, and whom nothing else ends without a charge of polymorph.
    pub fn spare_rays(&self) -> u32 {
        const KEPT: u32 = 2;
        const WIZARD: Species = Species::WIZARD_OF_YENDOR;
        let earth = self.depth() == EARTH && self.killed(WIZARD).is_none_or(|k| k.at.place != self.hero.place);
        let before = self.reached.contains(&Goal::Wand) && !self.in_branch(Branch::Planes);
        let due = self.ruleset.finds_gear && (before || earth);
        let kept = if due { KEPT } else { 0 };
        self.pack.charges(Kind::WAN_DEATH).saturating_sub(kept)
    }

    /// The keys that zap a wand of death at a monster in line and in sight, when more than `keep` charges are held.
    pub fn death_ray(&self, at: Square, keep: u32) -> Option<String> {
        let m = self.monster_at(at)?;
        let proof = m.death_proof() || m.species.is_some_and(|s| self.ray_proof.contains(&s));
        let dir = self.hero.at.toward(at).filter(|_| !proof)?;
        let (first, spared) = self.in_line(dir, RAY);
        if spared || first?.at != at || !self.clear_to(at) || self.pack.charges(Kind::WAN_DEATH) <= keep {
            return None;
        }
        let wand = self.pack.find(|i| i.kind == Kind::WAN_DEATH && i.spe > 0)?;
        Some(format!("z{}{}", wand.letter?, dir.key()))
    }

    /// The keys that zap with death what is not to come near or to go on: a nymph awake, whoever robbed the hero, and what calls up
    /// more than she can kill. A Rogue saw a nymph for 38 turns, 2 to 8 squares off, with two such wands, and walked on till she had
    /// it. One asleep wakes on one turn in 350, however near the hero passes.
    pub fn first_ray(&self) -> Option<String> {
        const LAST: u32 = 3;
        // A Healer beat what a ki-rin called up, 45 times, for 520 turns. On the Planes they are too many, and an Archon's shield sends
        // the ray back.
        let calls = |m: &Monster| m.is(&[Species::KI_RIN]) && !m.still && !self.in_branch(Branch::Planes);
        self.foes_in(RAY).find_map(|m| {
            let keep = match m.class() {
                _ if self.took(m).is_some() => LAST,
                "NYMPH" if !m.still && !m.name.is_empty() => RAYS_KEPT,
                _ if calls(m) => RAYS_KEPT,
                _ => return None,
            };
            self.death_ray(m.at, keep)
        })
    }

    /// Whether one of a kind is in view, `r` squares off at most.
    pub fn sees(&self, kind: Species, r: u8) -> bool {
        let near = |at: Square| at.dist(self.hero.at) <= r;
        self.view.monsters.iter().any(|m| m.is(&[kind]) && near(m.at))
    }

    /// Whether nothing solid stands on the straight line to a square.
    pub fn clear_to(&self, to: Square) -> bool {
        self.level().is_some_and(|l| l.clear(self.hero.at, to))
    }
}

/// Fights one monster to its death, in copies first, and says whether it died: not when it is nowhere to be seen. One that
/// waits for the hero is gone to, at `lair` while out of sight. `keep` death rays are not for it.
pub async fn duel(g: &mut Game, foe: Species, lair: Option<Square>, keep: u32) -> Result<bool, Halt> {
    const DUELS: usize = 6;
    /// What its death counts, in hundredths of HP.
    const KILL: i64 = 300;
    /// What a blow at it counts for a hero in found gear, whose copies seldom see the end of it.
    const BLOW: i64 = 6;
    /// The rounds such copies fight for. All 16 that fought the Wizard to the end died, set after set, and he took the Bell.
    const BOUTS: [usize; 4] = [4, 8, 16, ROUNDS];
    let dead = g.state.kills_of(foe);
    let finds = g.state.ruleset.finds_gear;
    let (copies, duels) = if finds { (64, 4 * DUELS) } else { (2 * TRIES, DUELS) };
    let mut seen = g.state.hero.turn;
    tracing::info!(%foe, sighted = ?g.state.sighting(foe), form = ?g.state.hero.form, text = %g.state.progress().summary, "a duel");
    let hunts = finds && foe == Species::WIZARD_OF_YENDOR && !g.state.pack.relics().book && !g.state.invoked();
    for _ in 0..duels {
        // A worm has him at one blow of two, and the bodies that a duel takes leave no charge for that one.
        if hunts && shape::devour(g, foe, Kind::SPE_BOOK_OF_THE_DEAD).await? {
            return Ok(true);
        }
        let last = hunts && g.state.hero.form.is_some() && g.state.pack.charges(Kind::WAN_POLYMORPH) == 1;
        let turn = g.state.hero.turn;
        let gain = move |t: &Tried<bool>| match () {
            _ if t.state.kills_of(foe) > dead => KILL,
            _ if finds => BLOW * t.log.iter().filter(|s| s.request.contains("\"fight\"")).count() as i64,
            _ => 0,
        };
        let met = g
            .rehearse((copies, copies), "duel", KILL, gain, move |i, c| {
                let rounds = if finds { BOUTS[i % BOUTS.len()] } else { ROUNDS };
                Box::pin(async move {
                    // A mind flayer hits twice as hard as an arch-lich, which the touch of death does nothing to. The Wizard calls for help
                    // till he is dead, so most strike hard.
                    let body = if i / BOUTS.len() % 4 == 3 {
                        Form::Lich
                    } else {
                        Form::Flayer
                    };
                    if finds && !last {
                        shape::turn(c, body).await?;
                    }
                    slay(c, foe, lair, keep, rounds).await
                })
            })
            .await?;
        if g.state.kills_of(foe) > dead {
            return Ok(true);
        }
        // A short bout ends before it knows that he left: 44 in a row waited at his tower while he healed at the stairs.
        let last = g.state.sighting(foe).map_or(0, |s| s.turn);
        seen = seen.max(last);
        if met == Some(false) || finds && g.state.hero.turn > seen + AWAY {
            return Ok(false);
        }
        // No copy did a thing, and none would the next time.
        if g.state.hero.turn == turn {
            break;
        }
    }
    Err(Stop::Stuck(format!("the fight with {foe}")).into())
}

/// The rounds of a duel.
const ROUNDS: usize = 40;
/// Turns it may stay out of sight. One that wants what the hero has, or is wanted by it, comes in a few. A lich that had taken the Book
/// came back after 23.
const AWAY: i64 = 40;

/// One try at it. Says whether it was there.
async fn slay(g: &mut Game, foe: Species, lair: Option<Square>, keep: u32, rounds: usize) -> Result<bool, Halt> {
    let (dead, place) = (g.state.kills_of(foe), g.state.hero.place);
    let (mut seen, mut woken) = (g.state.hero.turn, false);
    // A fast hero's blow may pass no turn, but not one after another.
    let (mut turn, mut still) = (0, 0);
    for _ in 0..rounds {
        let s = &g.state;
        still = if s.hero.turn == turn { still + 1 } else { 0 };
        turn = s.hero.turn;
        if s.kills_of(foe) > dead || !s.on_level(place) || still > 6 {
            return Ok(true);
        }
        let him = s.view.monsters.iter().find(|m| m.is(&[foe]));
        let at = him.map(|m| m.at);
        woken |= him.is_some_and(|m| !m.still);
        seen = if at.is_some() { turn } else { seen };
        if turn > seen + AWAY {
            return Ok(false);
        }
        let dir = at.filter(|at| at.beside(s.hero.at)).and_then(|at| s.hero.at.toward(at));
        if s.ruleset.finds_gear && s.hero.form.is_none() && s.hero.below(60) && shape::turn(g, Form::Lich).await? {
            continue;
        }
        let s = &g.state;
        let fit = s.view.prompt.is_none() && s.view.status.is_some() && (!s.hurt() || s.spent());
        let to = at.or(lair).filter(|_| !woken);
        if let Some(keys) = at.filter(|_| fit).and_then(|at| s.death_ray(at, keep)) {
            g.keys(keys).await?;
        } else if let Some(direction) = dir.filter(|_| fit) {
            let hp = s.floor();
            g.play(Request::Fight {
                direction,
                count: 4,
                hp,
            })
            .await?;
        } else if !fit || s.pressed(1) {
            steady(g).await?;
        } else if let Some(to) = to.filter(|to| *to != s.hero.at) {
            let from = s.hero.at;
            let near = |s: &State| s.hero.at.dist(from) > 2 || !woken && s.sees(foe, 1);
            match walk_until(g, to, &foe.to_string(), near).await {
                // Shut in, it is waited for: the Wizard comes to the hero through any wall.
                Err(Halt::Stopped(Stop::NoWay(_))) => woken = true,
                done => {
                    done?;
                    seen = g.state.hero.turn;
                }
            }
        } else {
            rest(g, 5, 1).await?;
        }
    }
    Ok(true)
}
