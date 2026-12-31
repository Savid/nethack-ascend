//! Wishes, by gambles tried in copies first: a smoky potion's djinni, a throne, a fountain.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::channel::oneshot;
use futures::{FutureExt, StreamExt, stream};

use crate::copies::{Harm, Tried, Verdict};
use crate::data::{Kind, Species};
use crate::dice;
use crate::fight::fight;
use crate::geom::{Branch, Dir, Place, Spot, Square};
use crate::guard::{kept, refuse};
use crate::kit::{Phase, Wish};
use crate::look::{self, Onward};
use crate::machine::Step;
use crate::map::route::{Reach, route};
use crate::map::{Level, Terrain, TrapKind};
use crate::moves::{back, follow, jump, land, sit_out, steady, take_out, walk, walk_until};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Bless, Item, Prop, State, Tries};
use crate::text::{Conditions, Hunger, Said};

/// What a wish may come from where the hero stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The smoky potions at a letter.
    Smoky(char),
    Throne,
    Fountain,
}

pub const ASKS: &str = "For what do you wish";

impl State {
    /// Whether this may be Juiblex's level.
    pub fn may_be_swamp(&self) -> bool {
        let here = self.hero.place;
        let may = here.branch == Branch::Gehennom && (4..=7).contains(&here.level);
        may && self.dungeon.special("juiblex").is_none_or(|p| p == here)
    }

    /// Whether the level above may be that one.
    pub fn below_swamp(&self) -> bool {
        let above = self.hero.place.level.saturating_sub(1);
        let may = self.in_branch(Branch::Gehennom) && (4..=7).contains(&above);
        may && self.dungeon.special("juiblex").is_none_or(|p| p.level == above)
    }

    /// Whether it stands on what looks like his: of the other mazes only those of ice have water, and every other one is hot
    /// or cold, which the game says to whoever comes there.
    pub fn swamped(&self) -> bool {
        let has = |l: &Level, t| l.squares(t).next().is_some();
        let water = |l: &Level| has(l, Terrain::Water) && !has(l, Terrain::Ice);
        let mild = |m: &String| m.contains("heat and smoke are gone") || m.contains("out of the cold");
        let mild = || self.view.messages.iter().any(mild);
        let named = self.dungeon.special("juiblex").is_some();
        self.may_be_swamp() && (named || mild() || self.level().is_some_and(water))
    }
}

impl State {
    /// Where it goes from a square that has a boulder on it as well, for a floor to dig: to a bare one, or else after a boulder that has nothing behind it. A
    /// scroll of earth leaves one on the hero and one on each square beside it. A Wizard in the corner of a room pushed at one with a wall behind it for
    /// 140 seconds, while the one on his other side had room.
    pub fn steps_aside(&self) -> Option<Dir> {
        let boulders = self.boulders();
        let bare = |q: Square| self.bare(q) && self.monster_at(q).is_none();
        let free = |q: Square| bare(q) && !boulders.contains(&q);
        let rolls = |(d, q): &(Dir, Square)| bare(*q) && q.step(*d, 1).is_some_and(free);
        let mut around = self.hero.at.around();
        let aside = around.find(|(_, q)| free(*q));
        aside.or_else(|| self.hero.at.around().find(rolls)).map(|(d, _)| d)
    }
}

/// What digs through a floor: a tool, and what it is used with.
pub fn digger(s: &State) -> Option<String> {
    let pick = s.pack.find(|i| s.digs_with(i)).and_then(|i| i.letter);
    let wand = s
        .pack
        .find(|i| i.kind == Kind::WAN_DIGGING && i.spe > 0)
        .and_then(|i| i.letter);
    let (pick, wand) = (pick.map(|p| format!("a{p}>")), wand.map(|w| format!("z{w}>")));
    // A pick takes five turns and more, and the wand one. A Knight dug on among a dozen nymphs asleep, till they had his sword.
    let thieves = s.view.monsters.iter().any(|m| m.hostile() && m.steals());
    // Nor is there time for one at Medusa's, where a flock of ravens comes at a hero that finds its gear.
    let isle = s.ruleset.finds_gear && s.level().is_some_and(|l| l.isles());
    // Down in Gehennom a pick takes 20 turns or so for each floor, and what comes in them wears a body out.
    let mauls = s.ruleset.finds_gear && s.in_gehennom();
    // The last charge is for Juiblex's level, where who stays 20 turns falls ill, and a cure takes two charges of the other wand.
    let at = s.hero.place;
    let ahead = at.level < 8 && !s.swamped();
    let kept = ahead && at.branch == Branch::Gehennom && s.pack.charges(Kind::WAN_DIGGING) == 1 && !s.pressed(2);
    if thieves || isle || mauls && !(kept && pick.is_some()) {
        wand.or(pick)
    } else {
        pick.or(wand)
    }
}

/// How the line comes to its next wish on the first levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Buy {
    /// By a gamble where it stands.
    Here(Source),
    /// By one at a fountain or a throne of this level.
    At(Square),
    /// By a throne deeper down: a sit there is 1 in 59 whatever came before it, and a djinni is rarer each time.
    Down,
    /// By a fountain on a level above, when nothing else is left.
    Up(Place),
}

/// The deepest Dlvl whose fountains are worth going back for: a water demon grants a wish 1 time in five there, and one in
/// twenty fewer each level down.
const WELLS: i16 = 4;

impl State {
    /// How it comes to its next wish, `None` when none is worth its price any more.
    pub fn buy(&self) -> Option<Buy> {
        if self.ruleset.finds_gear {
            return None;
        }
        let smoky = self.pack.items.iter().filter(|i| i.djinni()).max_by_key(|i| i.bless);
        let stack = smoky.and_then(|i| i.letter).map(|l| Buy::Here(Source::Smoky(l)));
        // The guard keeps some: a potion that is the climb's, or one it could not drink.
        let allowed =
            |b: &Buy| !matches!(b, Buy::Here(from) if refuse(self, &Request::keys(from.keys(self))).is_some());
        let stack = stack.filter(allowed);
        if stack.is_some() && self.djinn_cheap() {
            return stack;
        }
        let (at, place) = (self.hero.at, self.hero.place);
        let near = |of: Terrain, source: Source| {
            let left = |s: &Square| self.left(Spot { place, at: *s });
            let site = self.level()?.squares(of).filter(left).min_by_key(|s| s.dist(at))?;
            Some(if site == at { Buy::Here(source) } else { Buy::At(site) })
        };
        let fountain = || near(Terrain::Fountain, Source::Fountain).filter(|_| stack.is_none() || !self.djinn_last());
        // A hero of the first levels dies on the fifth, and as many fountains stand above it.
        let deepest = if self.hero.xl < 8 { 4 } else { self.first_levels() };
        near(Terrain::Throne, Source::Throne)
            .or_else(|| stack.filter(|_| self.shut_throne()))
            .or_else(|| stack.filter(|_| self.djinn_last() && !self.equipped()))
            .or_else(fountain)
            .or_else(|| self.unsought(deepest).then_some(Buy::Down))
            .or_else(|| stack.filter(|_| self.djinn_last()))
            .or_else(|| (self.unsought(self.first_levels()) && !self.equipped()).then_some(Buy::Down))
            // One that may leave with what it has does that sooner than climb.
            .or_else(|| self.well().filter(|_| !(self.equipped() && self.rises())).map(Buy::Up))
    }

    /// The smoky potion that is left once the stock-up is over, for a wish that a leg cannot do without. [`State::buy`] keeps it.
    pub fn last_smoky(&self) -> Option<Source> {
        let smoky = self
            .pack
            .items
            .iter()
            .filter(|i| i.djinni() && self.phase() != Phase::Stock);
        smoky.max_by_key(|i| i.bless)?.letter.map(Source::Smoky)
    }

    /// Whether a fountain or a throne may still grant a wish. One given up is no hope of a meal either: a Healer stood at a dry
    /// one for 98 sets of copies, till she starved.
    fn left(&self, at: Spot) -> bool {
        let shut = self.wishes.covered == Some(at) && self.pack.charges(Kind::WAN_TELEPORTATION) == 0;
        let (tries, walks) = self.tries(at);
        // Copies tell of what they saw behind a door they broke open, and not that it is open.
        let way = || self.pack.all().any(|i| i.kind.digs()) || self.on_level(at.place) && self.comes_to(at.at);
        !shut && tries < DRY && walks < WALKS && (walks == 0 || way())
    }

    /// Whether a fountain or a throne to try is known on this level.
    pub fn place_left(&self) -> bool {
        let place = self.hero.place;
        let left = |l: &Level, of| l.squares(of).any(|at| self.left(Spot { place, at }));
        self.level()
            .is_some_and(|l| left(l, Terrain::Fountain) || left(l, Terrain::Throne))
    }

    /// Whether a level below, as far as `deepest`, is new or has a wish left in it. One line that found neither on Dlvl 10 took
    /// the stairs up for a fountain and dug down again, seven times.
    pub(crate) fn unsought(&self, deepest: i16) -> bool {
        let Place { branch, level } = self.hero.place;
        let below = (1..=deepest - self.depth()).map(|n| Place::new(branch, level + n as u8));
        let worth = |place: Place| {
            let has = |l: &Arc<Level>| {
                let left = |of| l.squares(of).any(|at| self.left(Spot { place, at }));
                left(Terrain::Throne) || left(Terrain::Fountain)
            };
            self.dungeon.level(place).is_none_or(has)
        };
        below.into_iter().any(worth)
    }

    /// The lowest of the first levels with a fountain left to try.
    fn well(&self) -> Option<Place> {
        let left = |l: &&Arc<Level>| {
            let new = |at: Square| matches!(self.tries(Spot { place: l.place, at }), (..DRY, 0));
            l.depth <= WELLS && l.depth < self.depth() && l.squares(Terrain::Fountain).any(new)
        };
        let first = |l: &&Arc<Level>| l.place.branch == Branch::Doom;
        let wells = self.dungeon.levels().filter(first).filter(left);
        wells.max_by_key(|l| l.depth).map(|l| l.place)
    }

    /// Whether the throne of this level waits for a wand of teleportation that the stack may yet buy.
    pub fn shut_throne(&self) -> bool {
        let here = self.wishes.covered.is_some_and(|c| self.on_level(c.place));
        here && self.pack.charges(Kind::WAN_TELEPORTATION) == 0
            && self.pack.smoky().next().is_some()
            && self.djinn_last()
    }

    /// One wish in so many gambles.
    fn odds(&self, s: Source) -> usize {
        match s {
            // A djinni comes 1 time in 13, and 2 rarer for each before it. A blessed one grants a wish 4 times in 5, an
            // uncursed one 1 in 5, a cursed one 1 in 20.
            Source::Smoky(l) => {
                let rarer = match self.pack.letter(l).map(|i| i.bless) {
                    Some(Bless::Blessed) => 5,
                    Some(Bless::Uncursed) => 20,
                    _ => 80,
                };
                (13 + 2 * self.wishes.djinn as usize) * rarer / 4
            }
            // Something happens 2 times in 3, and a wish is 1 in 13 of that, 2 of 3 of them not a curse (sit.c).
            Source::Throne => 59,
            // A sip in 30 lets a water demon out, which grants a wish 19 times in 100 on Dlvl 1 and once fewer each level down.
            Source::Fountain => 3000 / usize::from(20u16.saturating_sub(self.depth().max(1) as u16).max(1)),
        }
    }
}

/// Lets what is near come up and fights it, but for what never comes.
async fn meet(g: &mut Game) -> Result<(), Halt> {
    for _ in 0..8 {
        fight(g).await?;
        if !g.state.met(3) {
            break;
        }
        g.keys("s").await?;
    }
    Ok(())
}

impl State {
    /// What lies on the throne underfoot, as the game lists it after the throne.
    pub fn lying(&self) -> Vec<&str> {
        let here = self.view.here.as_deref().unwrap_or_default();
        // The square's symbol comes first, and it is the one remembered there: a boulder's, where a blind hero pushed one off a throne.
        let bare = |t: &&str| t.starts_with("There is") || !t.starts_with(char::is_alphanumeric);
        here.split("; ").filter(|t| !bare(t)).collect()
    }
}

/// Clears a throne of what lies on it, which the hero would sit on instead.
pub async fn clear(g: &mut Game) -> Result<(), Halt> {
    let at = g.state.spot();
    let wand = g
        .state
        .pack
        .find(|i| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0)
        .and_then(|i| i.letter);
    let lay = g.state.lying().join("; ");
    if let Some(w) = wand {
        g.keys(format!("z{w}>")).await?;
        // What it sent away is still said to lie there until the hero looks: 19 thrones of six races were left so with wishes in them.
        g.keys(":").await?;
    } else {
        let mut had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
        g.keys(",").await?;
        if !g.state.view.menu().is_empty() {
            g.keys(r".\r").await?;
        }
        // "You have a little trouble lifting", then "trouble", which it bears for a step. With more it could not fight or open
        // its bag: one that lifted an ogre king in the middle of his court died there.
        loop {
            let prompt = g.state.view.prompt.as_deref().unwrap_or_default();
            let bears = !prompt.contains("much trouble") && !prompt.contains("extreme");
            if !g.answer("Continue?", if bears { "y" } else { "n" }).await? {
                break;
            }
        }
        let heavy = !g.state.lying().is_empty();
        let level = g.state.level();
        let floor =
            |(_, s): &(Dir, Square)| level.is_some_and(|l| l.terrain(*s) == Terrain::Floor && l.trap(*s).is_none());
        let aside = at
            .at
            .around()
            .find(floor)
            .ok_or_else(|| Stop::NoWay("a floor to drop it on".to_owned()))?;
        walk(g, aside.1, "a floor to drop it on").await?;
        // The heaviest goes first, and before it whoever is beside the hero. One dropped eight things in ten turns next to a nymph,
        // who took Excalibur.
        loop {
            fight(g).await?;
            // The guard keeps every smoky potion.
            let keeps = |i: &Item| i.smoky() || i.kind == Kind::GOLD_PIECE || kept(&g.state, i);
            let new = g.state.pack.items.iter().filter(|i| !had.contains(&i.id) && !keeps(i));
            let Some((id, l)) = new.max_by_key(|i| i.weight()).and_then(|i| Some((i.id, i.letter?))) else {
                break;
            };
            had.push(id);
            g.keys(format!("d{l}")).await?;
        }
        if heavy || g.state.wishes.covered == Some(at) {
            g.state.wishes.covered = heavy.then_some(at);
        }
        return Ok(());
    }
    let lies = g.state.lying().join("; ");
    // What else fell there since is sent away in its turn: a Rogue left a throne for two arrows shot at her as she zapped.
    if !lies.is_empty() && lies == lay {
        give_up(&mut g.state, at);
    } else if lies.is_empty() && g.state.wishes.covered == Some(at) {
        // It is bare, whatever charges are left.
        g.state.wishes.covered = None;
    }
    Ok(())
}

/// Goes to where the next wish is gambled for.
pub async fn seek(g: &mut Game, buy: Buy) -> Result<(), Halt> {
    // The stairs down of a first level may be the Mines', whose first levels hold no wish.
    if g.state.in_branch(Branch::Mines) && matches!(buy, Buy::Down | Buy::Up(_)) {
        return back(g).await;
    }
    match buy {
        Buy::Here(_) => Ok(()),
        Buy::At(site) => come(g, site).await,
        Buy::Down => down(g).await,
        Buy::Up(place) => {
            let depth = g.state.dungeon.depth(place);
            match jump(g, depth).await {
                // With nothing to jump by it climbs, a level at a time.
                Err(Halt::Stopped(Stop::Lacks(_) | Stop::Held)) => follow(g, true).await,
                done => done,
            }
        }
    }
}

/// Walks to a place of this level to wish at.
async fn come(g: &mut Game, site: Square) -> Result<(), Halt> {
    let at = Spot {
        place: g.state.hero.place,
        at: site,
    };
    let came = walk(g, site, "a place to wish").await;
    if let Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) = came {
        // What stood in the way may be gone the next time. A Wizard gave up all three fountains he knew, the first two for a door and
        // a grid bug behind it, and had no wish in 300 s.
        tries(&mut g.state, at).walks += 1;
        return Ok(());
    }
    came
}

/// Digs down to the next level, in copies: a level is made as the first hero comes to it, so each may find another there, and
/// one with a throne ends the search.
pub async fn down(g: &mut Game) -> Result<(), Halt> {
    meet(g).await?;
    if g.state.hero.below(80) && !g.state.pressed(3) {
        return g
            .play(Request::Rest {
                count: 200,
                near: Some(3),
            })
            .await;
    }
    // Blind it sees no throne below, nor the map that would show it one. An Archeologist dug on so from Dlvl 6 to 8.
    if g.state.hero.is(Conditions::BLIND) && !g.state.pressed(3) {
        return g
            .play(Request::Rest {
                count: 20,
                near: Some(3),
            })
            .await;
    }
    let from = g.state.hero.place;
    let digs = digger(&g.state).is_some() || g.state.pack.all().any(|i| i.kind.digs());
    if !digs || g.state.hero.xl < 8 {
        let stairs = match look::onward(g, digs).await? {
            // The hero goes there at once: a move that only the copies made reads as one that changed nothing.
            Onward::Place => {
                return match g.state.buy() {
                    Some(Buy::At(site)) => come(g, site).await,
                    _ => Ok(()),
                };
            }
            Onward::Down(stairs) => stairs.filter(|_| !digs),
        };
        if let Some(stairs) = stairs {
            walk(g, stairs, "the stairs down").await?;
            return if g.state.on_level(from) {
                g.keys(">").await
            } else {
                Ok(())
            };
        }
    }
    let below = g.state.dungeon.level(Place::new(from.branch, from.level + 1));
    // A throne room takes a level this deep.
    if below.is_none() && from.level >= 4 && g.state.ruleset.wish_fishing {
        return down_to_throne(g).await;
    }
    let gain = move |t: &Tried<()>| match () {
        _ if t.state.hero.place == from => -200,
        _ if keeper(&t.state) => -100,
        _ => 0,
    };
    g.rehearse((4, 4), "dig", 0, gain, |_, c| Box::pin(dig(c)))
        .await
        .map(|_| ())
}

/// In a shop, as its keeper in sight tells. One closed for inventory lets nobody out, and any keeper stands in his door before a
/// hero with a pick-axe (`shk.c`): one hero rested before him for 480 turns, and another had to kill him.
fn keeper(s: &State) -> bool {
    s.view.monsters.iter().any(|m| m.is(&[Species::SHOPKEEPER]))
}

/// How a dig down came out in a copy.
struct Dug {
    /// How many steps it took, before it looked about.
    steps: usize,
    hp: i32,
    down: bool,
    shut: bool,
    throne: bool,
}

/// Digs down as the copy did that found a throne below. Each makes a level of its own, and looks about there, by the hero's map if
/// she has one. The hero digs as that one did, which gives her the same level, and is told what the copy saw of it.
async fn down_to_throne(g: &mut Game) -> Result<(), Halt> {
    /// How many stretches a copy looks about below.
    const LOOKS: usize = 14;
    /// Copies that find nothing fight on for long.
    const LONGEST: Duration = Duration::from_secs(3);
    let from = g.state.hero.place;
    let set = g.copies(16, "dig", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            if i > 0 {
                c.play(c.state.shifted(i, r"\e")).await?;
            }
            dig(c).await?;
            let mut dug = Dug {
                steps: c.log().len(),
                hp: c.state.hero.hp,
                down: c.state.hero.place != from,
                shut: keeper(&c.state),
                throne: false,
            };
            let throne = |s: &State| s.level().is_some_and(|l| l.squares(Terrain::Throne).next().is_some());
            if dug.down && !dug.shut {
                // A map shows all there is, so one that reads it does not look on.
                let looks = if c.state.pack.holds(Kind::SCR_MAGIC_MAPPING) {
                    0
                } else {
                    LOOKS
                };
                let _ = look::map(c).await;
                dug.throne = look::roam(c, i, looks, None, throne, |_| true).await.is_ok();
            }
            Ok(dug)
        })
    });
    let judge = |t: &Tried<Dug>| match &t.out {
        Ok(d) if d.throne => Verdict::Take,
        Ok(d) => Verdict::Worth(i64::from(d.hp) - if d.down { 0 } else { 2000 } - if d.shut { 1000 } else { 0 }),
        Err(_) => Verdict::Never,
    };
    let Some(best) = set.within(LONGEST).best(judge).await else {
        return Err(Stop::Fight.into());
    };
    let Ok(Dug { steps, .. }) = best.out else {
        return Ok(());
    };
    let mut log = best.log;
    log.truncate(steps);
    g.replay(log).await?;
    Arc::make_mut(&mut g.state.dungeon).hear(&best.state.dungeon);
    Ok(())
}

/// Leaves through the floor: by a hole or stairs that are there, or one it digs, elsewhere when it stands on no plain floor or a
/// shop's.
pub async fn dig(g: &mut Game) -> Result<(), Halt> {
    let from = g.state.hero.place;
    let level = g
        .state
        .level()
        .ok_or_else(|| Stop::NoWay("a floor to dig".to_owned()))?;
    let near = Reach::new(level, g.state.hero.at, &g.state.way(&[]));
    // What lies beside a hole runs into it: a hero burned to a crisp in the lava, and water blanks scrolls.
    let beside = |s: &Square, of: Terrain| s.around().any(|(_, q)| level.terrain(q) == of);
    let boulders = g.state.boulders();
    let clear =
        |s: &Square| level.trap(*s).is_none() && !level.too_hard(*s) && !level.shop(*s) && !boulders.contains(s);
    let fit = |s: &Square| clear(s) && !beside(s, Terrain::Lava);
    let far = |s: &Square| near.cost(*s);
    // Two pools beside a hole fill none, and three to five fill one in two (`dig.c` `fillholetyp`). Every floor of Juiblex's level has some, and
    // heroes went about it for a hundred turns after one that had none. In the dark each side it has not seen may be one more.
    let swamp = g.state.ruleset.finds_gear && g.state.may_be_swamp();
    let pools = |l: &Level, s: &Square| s.around().filter(|(_, q)| l.terrain(*q) == Terrain::Water).count();
    let dark = |s: &Square| {
        let sides = s.around().filter(|(_, q)| level.terrain(*q) == Terrain::Unseen).count() as u32;
        // What a hole that fills costs, in steps.
        if swamp {
            sides + [0, 10, 30][pools(level, s) / 3]
        } else {
            0
        }
    };
    let washes = |s: &Square| !swamp && beside(s, Terrain::Water);
    // Blind on a level it has not seen, it digs where it stands.
    let under = Some(g.state.hero.at)
        .filter(|s| matches!(level.terrain(*s), Terrain::Unseen | Terrain::Rock) && !level.too_hard(*s));
    let floor = level
        .squares(Terrain::Floor)
        .chain(under)
        .filter(|s| fit(s) && far(s).is_some())
        .min_by_key(|s| (washes(s), far(s).map(|f| f + dark(s))));
    // One with lava on `n` sides stays open 1 time in `n` + 1 (`dig.c` `fillholetyp`), and the game digs as a copy did that fell through.
    // A Priest among mazes of it went about for an hour, a pick-axe in his pack.
    let molten = |s: &Square| s.around().filter(|(_, q)| level.terrain(*q) == Terrain::Lava).count();
    let brim = || {
        let open = level.squares(Terrain::Floor).filter(|s| clear(s) && far(s).is_some());
        open.min_by_key(|s| (molten(s), far(s)))
    };
    let burns = floor.is_none() && g.copy && g.state.ruleset.finds_gear;
    let floor = floor.or_else(|| brim().filter(|_| burns));
    let was_dry = floor.is_some_and(|s| pools(level, &s) < 3);
    // The square of a way down, and how far it is.
    let below = Place::new(from.branch, from.level + 1);
    let holes = level
        .traps
        .iter()
        .filter(|t| matches!(t.kind, TrapKind::Hole | TrapKind::TrapDoor));
    let holes = holes.filter(|t| t.to.is_none_or(|to| to == below)).map(|t| t.at);
    // The Mines' stairs are on one of Dlvl 2 to 4, and look like any others till somebody takes them: a dig goes where it should.
    let mines = (2..=4).contains(&from.level) && g.state.dungeon.way_into(Branch::Mines).is_none();
    let stairs = level
        .way(false)
        .filter(|s| s.to.is_some() || from.branch != Branch::Doom || !mines);
    let ways = holes.chain(stairs.map(|s| s.at));
    let steps = |to| route(level, g.state.hero.at, to, &g.state.way(&[])).map(|p| (p.len() as u32, to));
    // A dig takes about as many turns.
    const DIG: u32 = 5;
    let nearer = |(steps, _): &(u32, Square)| floor.and_then(|s| near.cost(s)).is_none_or(|f| *steps <= f + DIG);
    if let Some((_, to)) = ways
        .filter_map(steps)
        .min()
        .filter(|w| digger(&g.state).is_none() || nearer(w))
    {
        match walk(g, to, "a way down").await {
            // What bars the way to it, as a mold on the hole, bars no dig.
            Err(Halt::Stopped(_)) => {}
            done => done?,
        }
        if g.state.hero.place == from && g.state.hero.at == to {
            g.keys(">").await?;
        }
        if g.state.hero.place != from {
            return Ok(());
        }
    }
    walk(
        g,
        floor.ok_or_else(|| Stop::NoWay("a floor to dig".to_owned()))?,
        "a floor to dig",
    )
    .await?;
    // In the dark it sees the lava beside that square only from there.
    let at = g.state.hero.at;
    let lava = |l: &Level| !burns && at.around().any(|(_, q)| l.terrain(q) == Terrain::Lava);
    let wet = |l: &Level| swamp && was_dry && pools(l, &at) > 2;
    if g.state.hero.place == from && g.state.level().is_some_and(|l| lava(l) || wet(l)) {
        return Box::pin(dig(g)).await;
    }
    // Afloat she reaches no ground: a Healer dug on so for 280 turns, on Dlvl 1 and 2.
    land(g).await?;
    if g.state.pack.find(|i| i.kind.digs()).is_none() {
        take_out(g, |i| i.kind.digs(), 1).await?;
    }
    // A dig a monster breaks off goes on from where it stopped, so the tries add up: a throne room's court broke off
    // every one after a turn, and six gave up four times on Doom 7.
    let mut zapped = 0;
    let begun = g.state.hero.turn;
    let (mut turn, mut still) = (begun - 1, 0);
    for _ in 0..40 {
        // A dragon zaps nothing, and no pick-axe goes into a hand that a cursed axe sticks to: the game says so, and no turn passes.
        still = if g.state.hero.turn == turn { still + 1 } else { 0 };
        turn = g.state.hero.turn;
        if still > 3 && g.state.ruleset.finds_gear {
            break;
        }
        // Whoever broke the last one off is why it takes the wand now, and does not fight on with a pick in its hands.
        let keys = digger(&g.state).ok_or_else(|| Stop::Lacks(Kind::PICK_AXE.to_string()))?;
        let zaps = keys.starts_with('z');
        g.keys(keys).await?;
        // On wings she hangs over the hole.
        let hangs = if g.state.ruleset.finds_gear {
            g.state.hovers()
        } else {
            g.state.hero.form.is_some()
        };
        if hangs && g.state.hero.place == from {
            g.keys(">").await?;
        }
        if g.state.hero.place != from {
            return Ok(());
        }
        // A Knight who did not know the Wizard's levels by name dug on at each for 20 turns.
        let hard = |m: &String| Said::read(m).any(|s| s == Said::HardFloor);
        if g.state.view.messages.iter().any(hard) {
            let at = g.state.hero.at;
            if g.state.ruleset.finds_gear {
                Arc::make_mut(&mut g.state.dungeon).hard(from, at);
            }
            return Err(Stop::NoWay("a floor to dig".to_owned()).into());
        }
        if g.state.view.messages.iter().any(|m| m.contains("Turbulence torpedoes")) {
            return ashore(g).await;
        }
        // It stands on a boulder, which its square does not show: a Samurai dug on at one for minutes.
        if g.state.view.messages.iter().any(|m| m.contains("isn't enough room to")) {
            let at = g.state.hero.at;
            let aside = g.state.steps_aside();
            let dir = aside.ok_or_else(|| Stop::NoWay("a floor to dig".to_owned()))?;
            g.keys(dir.key()).await?;
            return if g.state.hero.at == at {
                Err(Stop::Stuck("a dig down".to_owned()).into())
            } else {
                Box::pin(dig(g)).await
            };
        }
        // One in found gear fought a troll here with its pick, from 94 HP to none.
        zapped += usize::from(zaps);
        if zapped < 2 && !g.state.view.engulfed && digger(&g.state).is_some_and(|k| k.starts_with('z')) {
            continue;
        }
        // In a body with HP to spare it digs on whatever strikes it. On Juiblex's level those who fought between two strokes died of him.
        if !g.state.ruleset.finds_gear {
            steady(g).await?;
        } else if g.state.hero.is(Conditions(Conditions::SICK.0 | Conditions::SLIMED.0)) && g.state.alters() {
            return Err(Stop::Alone.into());
        } else if !(g.state.presses_on() || swamp && g.state.swamped() && !g.state.hero.below(30))
            || g.state.hero.turn > begun + 60
        {
            fight(g).await?;
        }
    }
    Err(Stop::Stuck("a dig down".to_owned()).into())
}

/// Walks out of water. A body that does not breathe goes on under it, where it sees no further than a step and digs nothing, and drowns
/// as it becomes a hero again.
pub async fn ashore(g: &mut Game) -> Result<(), Halt> {
    const STEPS: usize = 40;
    let from = g.state.hero.at;
    let dry = |s: &State| -> Vec<Square> {
        let level = s.level();
        level.map_or(Vec::new(), |l| {
            l.squares(Terrain::Floor).filter(|q| *q != from).collect()
        })
    };
    let mut shut: Option<Square> = None;
    for _ in 0..STEPS {
        let (at, dry) = (g.state.hero.at, dry(&g.state));
        if dry.contains(&at) {
            break;
        }
        let to = dry
            .into_iter()
            .min_by_key(|q| q.dist(at))
            .unwrap_or(Square::new(40, 10));
        let free = |q: Square| {
            let hard = g
                .state
                .level()
                .is_some_and(|l| matches!(l.terrain(q), Terrain::Wall | Terrain::Lava));
            !hard && g.state.monster_at(q).is_none() && shut != Some(q)
        };
        let next = at
            .around()
            .filter(|(_, q)| free(*q))
            .min_by_key(|(_, q)| (q.dist(to), q.cell()));
        let Some((dir, to)) = next else { break };
        g.keys(format!("m{}", dir.key())).await?;
        // Something unseen may swim there.
        shut = (g.state.hero.at == at).then_some(to);
    }
    Ok(())
}

impl Source {
    /// The keys of one gamble. The game asks of a fountain or a sink underfoot before a potion.
    pub fn keys(self, s: &State) -> String {
        match self {
            Source::Smoky(l) if s.over_source() => format!("qn{l}"),
            Source::Smoky(l) => format!("q{l}"),
            Source::Throne => r"#sit\r".to_owned(),
            Source::Fountain => "qy".to_owned(),
        }
    }

    /// How many gambles a copy makes, for a few keys each. A sit in 3 makes a throne vanish, and Vlad's curses and drains instead. A
    /// sip in 3 dries a fountain up.
    fn tries(self, s: &State) -> usize {
        match self {
            Source::Throne if !s.in_branch(Branch::Vlad) => 4,
            Source::Fountain => 6,
            _ => 1,
        }
    }
}

/// Copies that find no wish at a fountain or a throne before the line looks for another: ten times the odds.
const DRY: u16 = 600;
/// Walks there that may fail before it is given up. After one the line goes there only by a way it knows.
const WALKS: u8 = 4;

/// Gambles for `wish` where the hero stands until it comes, or the line had better look elsewhere, or `wants` it no more.
pub async fn gamble(g: &mut Game, from: Source, wish: Wish, wants: fn(&State, Wish) -> bool) -> Result<(), Halt> {
    let hungry = |s: &State| s.hero.hunger >= Hunger::Hungry && s.fed();
    let on = |g: &Game| !hungry(&g.state) && !g.state.stalled(g.clock.now());
    // Afloat she reaches neither fountain nor throne: an Archeologist asked over one in the Quest for minutes, and a Healer back out
    // of hers for 6,000 turns.
    while g.state.buy() == Some(Buy::Here(from)) && wants(&g.state, wish) && on(g) {
        if !matches!(from, Source::Smoky(_)) {
            land(g).await?;
            if g.state.hero.is(Conditions::LEVITATING) {
                if g.state.pack.gives(Prop::Levitation) {
                    let at = g.state.spot();
                    give_up(&mut g.state, at);
                    break;
                }
                // A potion's wears off.
                meet(g).await?;
                sit_out(g, 20).await?;
                continue;
            }
        }
        if round(g, from, wish).await? > 0 {
            break;
        }
    }
    Ok(())
}

/// One set of copies, and the play of the one it comes to. Says how many of the wish came, 0 when no copy was granted any:
/// the game has then used up the dice those copies tried, so the next round has others.
pub async fn round(g: &mut Game, from: Source, wish: Wish) -> Result<u32, Halt> {
    // The copies wait their turns beside whatever is there, and it reads as bad luck.
    meet(g).await?;
    if g.state.buy() != Some(Buy::Here(from)) && g.state.last_smoky() != Some(from) {
        return Ok(0);
    }
    if from == Source::Throne && !g.state.lying().is_empty() {
        return clear(g).await.map(|()| 0);
    }
    // The potion the djinni comes out of is gone.
    let drunk = matches!(from, Source::Smoky(_)) && wish.smoky;
    let had = count(&g.state, wish) - u32::from(drunk);
    let at = g.state.spot();
    // With no copy to try it in, the hero takes what comes.
    if !g.state.ruleset.wish_fishing {
        g.keys(from.keys(&g.state)).await?;
        if asked(&g.state) {
            return answer(g, wish).await;
        }
        note_miss(&mut g.state, at, 1);
        return Ok(0);
    }
    match fish(g, from, wish, had).await {
        Fished::Nothing {
            tried,
            landed,
            covered,
            vain,
        } => {
            if vain {
                g.state.wishes.vain.extend(wish.artifact);
            }
            if !matches!(from, Source::Smoky(_)) {
                note_miss(&mut g.state, at, landed);
            }
            if covered {
                return clear(g).await.map(|()| 0);
            }
            // The dice those copies tried must be behind the next set, which has the same wish to come if this one was in vain.
            let tried = if vain { 1 } else { tried };
            // Few foes that far off shoot, so it is for who has died twice from the same moment.
            let warned = g.state.course.nth > 1;
            if warned && matches!(from, Source::Smoky(_)) && g.state.may_be_shot() {
                return dodge(g, tried).await.map(|()| 0);
            }
            match g.state.scrawl(tried) {
                Some(lines) => g.keys(lines).await?,
                None => pass(g, tried as u32).await?,
            }
            Ok(0)
        }
        // Other seats hold all the copies there are. Nothing was tried, so nothing was missed.
        Fished::NoRoom => {
            g.clock.sleep(Duration::from_secs(1)).await;
            Err(Stop::Alone.into())
        }
        Fished::Granted(log) => {
            g.replay(log).await?;
            let came = count(&g.state, wish).saturating_sub(had);
            if came > 0 && !matches!(from, Source::Smoky(_)) {
                g.state.wishes.tries.retain(|t| t.at != at);
            }
            Ok(came)
        }
    }
}

/// How long a set of gambles is waited for. It is through in a second or two, but for a copy that never answers.
const LONGEST: Duration = Duration::from_secs(12);

/// What a set of gambles came to.
enum Fished {
    /// What the copy to play did.
    Granted(Vec<Step>),
    /// No wish in the copies that `landed`, from so many dice on.
    Nothing {
        tried: usize,
        landed: u16,
        /// They sat on what lies on the throne.
        covered: bool,
        /// One that was granted the hero's own weapon got a plain one.
        vain: bool,
    },
    NoRoom,
}

/// Whether an earlier gamble than the one that was granted a wish did the hero harm that no state shows, or used up what it holds.
fn soured(s: &State) -> bool {
    const SAID: [&str; 9] = [
        "A curse upon thee",
        "You feel threatened",
        "audience hath been summoned",
        "By thine Imperious order",
        "wrenching sensation",
        "turns into a pretzel",
        "A terrible drone",
        "This water's no good",
        "is contaminated",
    ];
    // "You feel weak!", or "very weak" by more than a point.
    const LOST: [&str; 6] = ["weak", "stupid", "foolish", "clumsy", "fragile", "repulsive"];
    let felt = |m: &str, w: &str| {
        ["", "very "]
            .iter()
            .any(|very| m.contains(&format!("You feel {very}{w}!")))
    };
    let lost = |m: &str| LOST.iter().any(|w| felt(m, w));
    let said = |m: &String| SAID.iter().any(|w| m.contains(w)) || lost(m);
    s.view.messages.iter().any(said)
}

/// Gambles in copies, each from a die further on. The game rolls for a wish's count once its words are in, so copies made
/// beside the set play the same as the first one granted, each to ask in other words ([`Wish::asks`]).
async fn fish(g: &Game, from: Source, wish: Wish, had: u32) -> Fished {
    let gambles = from.tries(&g.state);
    let key = from.keys(&g.state);
    // A fountain that dried up is not drunk from: the game would ask for a potion.
    let (keys, sips) = match from {
        Source::Fountain => (key.clone(), gambles),
        _ => (key.repeat(gambles), 1),
    };
    let mut asks = wish.asks(from == Source::Throne);
    let more = asks.split_off(1);
    let most: Arc<str> = asks.remove(0).into();
    // The later gambles of a copy come on dice that others have too.
    let apart = if gambles > 1 { 2 } else { 1 };
    // A set tries as many dice as its odds: at a throne's 1 in 59, 29 copies of four sits each, two dice apart. A bigger one misses
    // less, but has more copies under way when its wish comes, and a computer launches only so many a second. This size was best at 80,
    // and twice that where six computers share a set.
    let n = (g.state.odds(from) * g.machine().hosts().min(2) / apart).min((dice::MOST - gambles * 3) / apart);
    let guarded = |r: Request| match r {
        Request::Send { keys, repeat, at, .. } => {
            // A potion thrown at a hero on a throne asks for its name, and the next sit named eight smoky ones "#sit": to her they
            // were gone.
            let guard = vec![ASKS.to_owned(), "Call ".to_owned()];
            Request::Send {
                keys,
                repeat,
                guard,
                at,
            }
        }
        other => other,
    };
    let first = (0..n).map(|i| guarded(g.state.shifted(i * apart, &keys)));
    let first: Arc<Vec<Request>> = Arc::new(first.collect());
    // The Escape closes what a sip had the game show.
    let next = guarded(Request::keys(format!(r"\e{key}")));
    let beside = g.machine().room("count") >= n + more.len();
    let (tell, told) = oneshot::channel::<Vec<Step>>();
    let (tell, told) = (Arc::new(Mutex::new(Some(tell))), told.shared());
    // Asked for first: a big set lands in parts, and these would wait behind it.
    let spare = g.copies(if beside { more.len() } else { 0 }, "count", move |i, c| {
        let (told, words) = (told.clone(), more[i].clone());
        Box::pin(async move {
            let Ok(granted) = told.await else { return Ok(0) };
            c.replay(granted).await?;
            if asked(&c.state) {
                say(c, wish, &words, had).await
            } else {
                Ok(0)
            }
        })
    });
    let tries = g.copies(n, "fish", move |i, c| {
        let (first, tell, most, next) = (first.clone(), tell.clone(), most.clone(), next.clone());
        Box::pin(async move {
            c.play(first[i].clone()).await?;
            for _ in 1..sips {
                let s = &c.state;
                let dry = s
                    .view
                    .messages
                    .iter()
                    .any(|m| Said::read(m).any(|w| w == Said::SourceGone));
                if asked(s) || soured(s) || s.pressed(1) || dry {
                    break;
                }
                c.play(next.clone()).await?;
            }
            if !asked(&c.state) || soured(&c.state) {
                return Ok(0);
            }
            if !beside {
                return answer(c, wish).await;
            }
            if let Some(tell) = tell.lock().ok().and_then(|mut t| t.take()) {
                let _ = tell.send(c.log().to_vec());
            }
            say(c, wish, &most, had).await
        })
    });
    let (mut tries, spare) = (tries.within(LONGEST).hurried(), spare.within(LONGEST).hurried());
    let (tried, cut) = (tries.len(), tries.cut());
    let relics = g.state.pack.relics();
    let good = |t: &Tried<u32>| {
        // What waiting there a while costs, every copy pays.
        let mut harms = t.harms(&g.state).into_iter();
        let harmed = harms.any(|h| h.grave(relics) && h != Harm::Blind);
        // One sit in three makes the throne vanish, which only the wish that leaves nothing to wish for is worth: a stack of the last
        // thing on the list was often too few, and the next throne up to 7 s away.
        let mut said = t.state.view.messages.iter().flat_map(|m| Said::read(m));
        let gone = from == Source::Throne && said.any(|s| s == Said::SourceGone);
        !harmed && (!gone || t.state.short().next().is_none())
    };
    // Each set says when it is through.
    let through = |fewer: bool| stream::once(async move { (fewer, None) }).boxed();
    let mut landing = stream::select(
        tries.map(|t| (false, Some(t))).chain(through(false)),
        spare.map(|t| (true, Some(t))).chain(through(true)),
    );
    // Its wish came beside a foe that all but killed it: one that waited for its die beside a jackal had 1 HP left.
    let beaten = |t: &Tried<u32>| t.state.hurt() && !g.state.hurt() && t.state.pressed(1);
    let (mut best, mut landed, mut granted) = (None::<(u32, Vec<Step>)>, 0, false);
    // A blind hero is not told what lies there: one sat on a corpse in 11 sets, and gave the throne up. What is
    // thrown there while a copy waits lies there for that one alone.
    let (mut throned, mut elsewhere) = (false, false);
    let (mut worst, mut vain) = (None, false);
    let (mut trying, mut sparing) = (true, true);
    while (trying && !vain || (granted || vain) && sparing) && (sparing || best.is_none()) {
        let Some((fewer, t)) = landing.next().await else { break };
        let Some(t) = t else {
            if fewer {
                sparing = false
            } else {
                trying = false
            }
            continue;
        };
        let came = *t.out.as_ref().unwrap_or(&0);
        landed += u16::from(!fewer);
        for said in t.state.view.messages.iter().flat_map(|m| Said::read(m)) {
            throned |= said == Said::Enthroned;
            elsewhere |= said == Said::SatOnThing;
        }
        granted |= came > 0;
        vain |= wish.artifact.is_some_and(|a| t.state.wishes.vain.contains(&a));
        if came > 0 && good(&t) && beaten(&t) {
            worst = worst.or(Some((came, t.log)));
        } else if came > best.as_ref().map_or(0, |(n, _)| *n) && good(&t) {
            best = Some((came, t.log));
            if came == wish.most() {
                break;
            }
            // Only its spare copies are waited for now.
            cut();
        }
    }
    match best.or(worst) {
        Some((_, log)) => Fished::Granted(log),
        None if landed > 0 => Fished::Nothing {
            tried: tried * apart,
            landed,
            covered: elsewhere && !throned,
            vain,
        },
        None => Fished::NoRoom,
    }
}

/// How far off a monster zaps a wand or throws what it has.
const SHOT: u8 = 8;

impl State {
    /// The nearest square to walk to that is not seen from another.
    fn hidden_from(&self, foe: Square) -> Option<Square> {
        let level = self.level()?;
        let ways = Reach::new(level, self.hero.at, &self.way(&[]));
        let near = level.known().filter(|q| !level.clear(foe, *q));
        near.filter_map(|q| Some((ways.cost(q)?, q))).min().map(|(_, q)| q)
    }

    /// Whether one shot may be her death, from a foe in sight that stands off.
    pub fn may_be_shot(&self) -> bool {
        /// The most that a wand of striking takes (`muse.c`).
        const STRIKES: i32 = 24;
        self.ruleset.copies && self.hero.hp <= STRIKES && self.foes_in(SHOT).any(|m| self.clear_to(m.at))
    }
}

/// Goes on to other dice, in copies first: some do it where they stand, some go at the foe, and some go where it does not see them. She may
/// drink anywhere. A Tourist whose own potion was smoky stood at 10 HP in line with a goblin that had a wand of striking, wrote in the dust
/// there, and lost 21 lives of 21.
async fn dodge(g: &mut Game, tried: usize) -> Result<(), Halt> {
    const SAFE: i64 = 50;
    let gain = |t: &Tried<()>| if t.state.may_be_shot() { 0 } else { SAFE };
    let tried = tried as u32;
    let done = g.rehearse((9, 27), "fight", SAFE, gain, move |i, c| {
        Box::pin(async move {
            let foes = c.state.foes_in(SHOT).filter(|m| c.state.clear_to(m.at));
            let Some(foe) = foes.map(|m| m.at).min_by_key(|at| at.dist(c.state.hero.at)) else {
                return pass(c, 1).await;
            };
            let to = match i % 3 {
                0 => None,
                1 => Some(foe),
                _ => c.state.hidden_from(foe),
            };
            match to {
                Some(to) => walk_until(c, to, "a place out of its line", |s| !s.may_be_shot()).await,
                None => pass(c, tried.min(10)).await,
            }
        })
    });
    match done.await {
        // All of them died, or none came: what they tried is behind the next set all the same.
        Err(Halt::Stopped(_)) => pass(g, 1).await,
        done => done.map(drop),
    }
}

/// Searches `turns` times, past what cuts a rest short: the turns a set of copies tried must be behind the next one.
async fn pass(g: &mut Game, turns: u32) -> Result<(), Halt> {
    let mut left = turns;
    for _ in 0..12 {
        // A rest takes 200 turns at most.
        let count = left.min(200) as u8;
        g.play(Request::Rest { count, near: Some(3) }).await?;
        let searched = g.state.view.report.as_ref().map_or(0, |r| r.steps);
        left = left.saturating_sub(searched.max(1));
        if left == 0 {
            break;
        }
        meet(g).await?;
    }
    Ok(())
}

/// Whether the game is asking for a wish.
pub fn asked(s: &State) -> bool {
    s.view.prompt.as_deref().is_some_and(|p| p.contains(ASKS))
}

/// How many of what `wish` names the hero holds.
fn count(s: &State, wish: Wish) -> u32 {
    match wish {
        w if w.smoky => s.pack.smoky().map(|i| i.count).sum(),
        w if w.artifact.is_some() => s.pack.sum(|i| i.artifact == w.artifact),
        w => s.pack.sum(|i| i.kind == w.kind),
    }
}

/// Answers the open wish: in copies first, each in other words, and then in the game as the one that brought most.
pub async fn answer(g: &mut Game, wish: Wish) -> Result<u32, Halt> {
    let had = count(&g.state, wish);
    // Where no copy may try the words out it asks for as many as it wants: for five it was granted one, five times in six.
    let asks = Arc::new(if g.state.ruleset.wish_fishing {
        wish.asks(false)
    } else {
        vec![wish.to_string()]
    });
    let mut best = 0;
    if asks.len() > 1 {
        let words = asks.clone();
        let set = g.copies(asks.len(), "count", move |i, c| {
            let words = words.clone();
            Box::pin(async move { say(c, wish, &words[i], had).await })
        });
        let most = |t: &Tried<u32>| match t.out {
            Ok(n) => Verdict::Worth(n.into()),
            Err(_) => Verdict::Never,
        };
        best = set.best(most).await.map_or(0, |t| t.index);
    }
    say(g, wish, &asks[best], had).await
}

/// Types a wish's words, and says how many of it came beside the `had` held.
async fn say(g: &mut Game, wish: Wish, words: &str, had: u32) -> Result<u32, Halt> {
    let (charges, amulet) = (g.state.pack.charges(Kind::WAN_POLYMORPH), g.state.pack.relics().amulet);
    let invoked = g.state.invoked();
    g.answer(ASKS, format!(r"{words}\r")).await?;
    let came = count(&g.state, wish).saturating_sub(had);
    tracing::info!(words, came, charges, amulet, invoked, said = ?g.state.view.messages, text = %g.state.progress().summary, "asked for a wish");
    let plain = |i: &Item| i.kind == wish.kind && i.artifact.is_none();
    if came == 0 && g.state.pack.find(plain).is_some() {
        g.state.wishes.vain.extend(wish.artifact);
    }
    Ok(came)
}

/// Has the line look for wishes elsewhere from now on.
fn give_up(s: &mut State, at: Spot) {
    note_miss(s, at, u16::MAX);
}

fn note_miss(s: &mut State, at: Spot, copies: u16) {
    let tries = tries(s, at);
    tries.count = tries.count.saturating_add(copies);
}

/// The count kept of the tries at a place, which has one now.
fn tries(s: &mut State, at: Spot) -> &mut Tries {
    let turn = s.hero.turn;
    let all = &mut s.wishes.tries;
    let i = all.iter().position(|t| t.at == at).unwrap_or_else(|| {
        all.push(Tries {
            at,
            count: 0,
            walks: 0,
            turn,
        });
        all.len() - 1
    });
    all[i].turn = turn;
    &mut all[i]
}
