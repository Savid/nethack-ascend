//! A fight, a few turns at a time: copies strike whoever stands beside them in one order or another, and the hero goes on as the
//! one that came out best. The sooner it chooses again, the more often the dice are with it.

use std::time::Duration;

use futures::future::BoxFuture;

use super::{castle, flee, loot, shape, shots, tower};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Species};
use crate::dice;
use crate::geom::{Branch, Dir, Place, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::machine::Step;
use crate::map::route::{Reach, route};
use crate::map::{Level, Terrain};
use crate::moves::{beside, climb, heal};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::{Monster, Mood};
use crate::state::{Form, Relics, State};
use crate::text::{Conditions, Hunger, Load};

/// Fights take half of all the time up to the Castle's wand. With 64 copies 49 of 78 heroes had it in a quarter of an hour and 22 the Book in twenty
/// minutes, and with 32 of them 66 and 36, though a third more lives ended.
const COPIES: usize = 32;
/// The turns a copy fights for.
const TURNS: i64 = 8;
const LONGEST: Duration = Duration::from_secs(3);
/// What it counts to be gone from a fight that is being lost, through the floor.
const AWAY: i64 = 400;
/// The wands that it looks for on whom it kills. Each is a chance of one that puts to sleep, teleports, digs or makes monsters into others.
const WANDS: u32 = 10;

/// What its speed boots are worth, as much as the ring that says into what it changes: heroes that had them came 17 levels further up, more than by anything
/// else that they wear.
pub const SHOES: i64 = 2000;

impl State {
    /// Whether it has lost its speed boots since `from`: burst in lava, or to a nymph. What fell off a body too large lies there, and is gone back for.
    pub fn barefoot(&self, from: &State) -> bool {
        let lies = |(at, _, names): &(Place, Square, Vec<String>)| {
            *at == self.hero.place && names.iter().any(|n| n.contains("speed boots"))
        };
        let had = from.pack.holds(Kind::SPEED_BOOTS) && !self.pack.holds(Kind::SPEED_BOOTS);
        had && !self.found.shed.as_ref().is_some_and(lies)
    }

    /// What the relics are worth that it has no more, and the wand and the rings that give it its bodies, beside a fight's thousand for all its HP. A thief is gone at once with what he took,
    /// and nobody stands beside a copy that he robbed: it looked better than the others. Lives in 38 games ended for the want of an Amulet that was
    /// lost, and 24 of 172 heroes lost the ring that says into what they change.
    pub(super) fn robbed_of(&self, from: &State) -> i64 {
        let rings = |s: &State| {
            2000 * i64::from(s.pack.ring(Kind::RIN_POLYMORPH_CONTROL))
                + 1000 * i64::from(s.pack.ring(Kind::RIN_POLYMORPH))
        };
        let had = Relics {
            amulet: from.pack.relics().amulet,
            ..if self.invoked() {
                Relics::default()
            } else {
                from.pack.relics()
            }
        };
        3000 * (had.of(had) - self.pack.relics().of(had)) as i64
            + (rings(from) - rings(self)).max(0)
            + 2000 * i64::from(self.burst(from))
            + SHOES * i64::from(self.barefoot(from))
            + self.blinks_lost(from)
    }

    /// Whether the wand that gives it its bodies is gone.
    pub(super) fn burst(&self, from: &State) -> bool {
        from.pack.holds(Kind::WAN_POLYMORPH) && !self.pack.holds(Kind::WAN_POLYMORPH)
    }
}

impl State {
    /// How well it stands in a fight that began at `from`.
    fn fares(&self, from: &State) -> i64 {
        let h = &self.hero;
        let hp = 1000 * i64::from(h.hp) / i64::from(h.hp_max.max(1));
        let kills = self.kills.len().saturating_sub(from.kills.len()) as i64;
        let worn = |s: &State| 110 * i64::from(10 - s.hero.ac);
        let ill = h.polymorphed || h.is(Conditions::DEADLY) || h.is(Conditions::HELD) || h.is(Conditions::BLIND);
        // Another body ends either, and little else does: one that Juiblex has swallowed is dead in some turns. Each of his blows
        // brings that nearer, and to stay by him with a wand to spare ended one line in five.
        let sick = h.is(Conditions(Conditions::SICK.0 | Conditions::SLIMED.0));
        let lost = sick && !self.alters();
        // A lich burns slowly there, and fought on till it went under.
        let lost = lost || self.in_lava();
        // The body that flies over it gives out sooner or later, and the hero falls in: a Knight fought on so in 67 lives.
        let aloft = if self.aloft() {
            600 + if hp < 600 { 1200 } else { 0 }
        } else {
            0
        };
        let famished = match h.hunger {
            Hunger::Weak => 250,
            h if h > Hunger::Weak => 600,
            _ => 0,
        };
        let raised = 400 * i64::from(h.xl) - 400 * i64::from(from.hero.xl);
        // What a thief takes counts as much as what it wears.
        let kept = 110 * (self.wardrobe() - from.wardrobe()).min(0) + (self.gear() - from.gear()).min(0);
        // A scroll of charging is eight bodies, and counts as a quarter of its HP. More than three are worth no death.
        // A wand that is gone counts by itself, with its charges.
        let gone = self.burst(from).then(|| from.pack.charges(Kind::WAN_POLYMORPH) / 8);
        let burnt = 240 * (self.forfeits(from) - i64::from(gone.unwrap_or(0))).clamp(0, 3);
        let kept = kept - self.robbed_of(from);
        // A were's bite turns it into a beast, whose load would crush it, and which wears nothing.
        let bitten = 1500 * i64::from(h.lycanthrope && !from.hero.lycanthrope);
        let welds = |s: &State| s.pack.wielded().is_some_and(|w| w.cursed());
        let welded = 400 * i64::from(welds(self) && !welds(from));
        // One that breaks off beside its foe has only put the fight off.
        let brief = h.turn - from.hero.turn < TURNS / 2 && kills == 0 && self.pressed(1) && h.place == from.hero.place;
        // Who goes up the stairs from the same foe over and over starves on them.
        let again = from.found.fled > 0 && from.hero.turn < from.found.fled + 200;
        let fled = kills == 0 && h.place != from.hero.place && again;
        // With the Book each stair up is one to go down again, among the same foes: a Knight took one of them up and down for four minutes.
        let back = if self.pack.relics().book { 600 } else { 150 };
        let down = match (self.depth() - from.depth()).signum() {
            _ if !self.bound_down() => 0,
            1 => 150,
            -1 => -back,
            _ => 0,
        };
        hp + kept - burnt - bitten - welded - if brief { 250 } else { 0 } - if fled { 300 } else { 0 }
            + down
            + 80 * kills
            + raised
            + worn(self)
            + 40 * self.edge()
            - self.risk()
            + if self.shut_out() { 100 } else { 0 }
            - self.wronged(from)
            - if hp < 250 { 400 } else { 0 }
            - famished
            - if ill { 200 } else { 0 }
            - if sick { 1500 } else { 0 }
            - if self.petrifies(1) { 300 } else { 0 }
            - if lost { 4000 } else { 0 }
            - aloft
            // Thrown out of Gehennom by a scroll, a line goes back to its last save.
            - if from.in_gehennom() && !self.in_gehennom() { 3000 } else { 0 }
            // A Monk fell from the Castle into the Valley with one wish to come, and zapped for it among the crowd there till the end.
            - if from.at_castle() && from.grants() && self.in_gehennom() { 4000 } else { 0 }
    }
}

impl State {
    /// Whether it killed all who were near, where it stood, for a tenth of its HP at the most and with nothing lost.
    pub(super) fn cleared(&self, from: &State) -> bool {
        let (h, was) = (&self.hero, &from.hero);
        let whole = h.hp + h.hp_max / 10 >= was.hp && h.ac <= was.ac && h.conditions == was.conditions;
        let holds = self.wardrobe() >= from.wardrobe() && self.gear() >= from.gear();
        let bitten = h.lycanthrope && !was.lycanthrope;
        self.kills.len() > from.kills.len()
            && h.place == was.place
            && !self.pressed(5)
            && whole
            && holds
            && !bitten
            && self.wronged(from) == 0
    }

    /// The first step of the way to the nearest that may harm it.
    fn toward_foe(&self) -> Option<Dir> {
        let foes = self.foes_in(6).filter(|m| !self.spare(m));
        let at = foes.min_by_key(|m| m.at.dist(self.hero.at))?.at;
        let (boulders, spared) = (self.boulders(), self.spared());
        let avoid = [boulders, spared].concat();
        let path = crate::map::route::route(self.level()?, self.hero.at, at, &self.way(&avoid))?;
        let (dir, first) = *path.first()?;
        self.monster_at(first).is_none().then_some(dir)
    }

    /// Whether a borrowed body holds it over lava.
    fn aloft(&self) -> bool {
        self.ruleset.finds_gear && self.hero.form.is_some() && self.underfoot() == Terrain::Lava
    }

    /// The first step to the nearest rock, for one that flies over lava.
    fn landward(&self) -> Option<Dir> {
        let level = self.level()?;
        let held: Vec<Square> = self.view.monsters.iter().map(|m| m.at).collect();
        let way = self.way(&held);
        let reach = Reach::new(level, self.hero.at, &way);
        let dry = level.squares(Terrain::Floor).filter(|q| !held.contains(q));
        let (_, to) = dry.filter_map(|q| Some((reach.cost(q)?, q))).min()?;
        let path = route(level, self.hero.at, to, &way)?;
        path.first().map(|p| p.0)
    }

    /// The step away from a cockatrice beside it, which is half as fast, or from Juiblex, who is slower still.
    fn off(&self) -> Option<Dir> {
        let level = self.level()?;
        let flees = |m: &&Monster| m.stones() || m.is(&[Species::JUIBLEX]) || self.leaves_pudding(m.at);
        let from = self.foes_in(1).find(flees)?.at;
        let boulders = self.boulders();
        let free = |at: Square| {
            let plain = level.terrain(at) == Terrain::Floor && level.trap(at).is_none() && !boulders.contains(&at);
            plain && self.monster_at(at).is_none() && at.dist(from) > 1
        };
        let steps = self.hero.at.around().filter(|(_, q)| free(*q));
        let room = |at: Square| at.around().filter(|(_, q)| level.open(*q)).count();
        steps.max_by_key(|(_, q)| room(*q)).map(|(d, _)| d)
    }

    /// The step to where fewer can stand beside it.
    fn nook(&self) -> Option<Dir> {
        let level = self.level()?;
        let room = |at: Square| at.around().filter(|(_, q)| level.open(*q)).count();
        let boulders = self.boulders();
        let free = |at: Square| {
            let plain = level.terrain(at) == Terrain::Floor && level.trap(at).is_none() && !boulders.contains(&at);
            plain && self.monster_at(at).is_none()
        };
        let steps = self
            .hero
            .at
            .around()
            .filter(|(_, q)| free(*q))
            .map(|(d, q)| (room(q), d));
        let (least, dir) = steps.min_by_key(|(room, _)| *room)?;
        (least + 1 < room(self.hero.at)).then_some(dir)
    }
}

impl State {
    /// What it holds of what the way to the Castle and past it takes, for a choice between copies that all did well. A lost leap counts in the fight
    /// itself: here it would be worth eight times as much, more than all its HP.
    fn hoard(&self) -> i64 {
        let some = |class: Class, most: u32| i64::from(self.pack.sum(|i| i.kind.class() == class).min(most));
        let pen = i64::from(self.pack.holds(Kind::MAGIC_MARKER));
        let wands = i64::from(self.wands().min(WANDS));
        // Of 49 heroes 17 lost lives to hunger before the Castle's wand, most with nothing to eat in their packs. One kill in thirty of those that
        // take things up leaves food that keeps (`mon.c` `xkilled`), and copies passed it over for a potion.
        let fed = 200 * i64::from(self.has_food()) + 90 * i64::from(self.rations() > 0);
        // A zap makes the ring that chooses a body of any other.
        let rest = fed + 300 * pen + 100 * some(Class::Ring, 2) + 20 * some(Class::Amulet, 1);
        4 * self.wares() + 100 * wands + 200 * i64::from(self.teleports()) + rest
    }

    /// Whether it holds what it is known to teleport by.
    fn teleports(&self) -> bool {
        self.pack.holds(Kind::WAN_TELEPORTATION) || self.pack.holds(Kind::SCR_TELEPORTATION)
    }

    /// Whether it lacks what one kill in some hundred leaves: something to put on, wands, or a teleport whose look it knows.
    fn seeks(&self) -> bool {
        let known = |k: &Kind| matches!(*k, Kind::WAN_TELEPORTATION | Kind::SCR_TELEPORTATION);
        let leaps = self.teleports() || !self.dungeon.looks.values().any(known);
        self.gaps() > 0 || self.wands() < WANDS || !leaps
    }

    /// The way to whom it can kill at little risk, and who may leave something that he did not carry: Kops don't, nor does who leaves no body
    /// (`mon.c` `xkilled`).
    fn prey(&self) -> Option<Dir> {
        let calm = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let own = !self.hero.polymorphed;
        let able = calm
            && (own || self.hero.form.is_some_and(Form::hands))
            && !self.hero.below(50)
            && self.hero.load <= Load::Burdened;
        let early = self.in_branch(Branch::Doom) || self.in_branch(Branch::Mines);
        let easy = self.risk() < 60 && !self.danger_beside() && !self.foes_in(5).any(Monster::steals);
        let silent = !self.plays() && !self.reached.contains(&Goal::Wand);
        // At the Castle, on its Quest and in the bodies that it goes there in a sheet for its armor is all that it stops for, and a ration for the
        // Valley where it has none.
        let hungers = self.gears_up() && self.rations() == 0;
        let due = match own && early && !self.at_castle() {
            true => silent || self.takes_paper() || self.seeks(),
            false => (early || self.in_branch(Branch::Quest)) && (self.wants_sheets() || hungers),
        };
        if !able || !easy || !due || self.hero.turn < self.found.spoiled {
            return None;
        }
        let dir = beside(self)?;
        let foe = self.monster_at(self.hero.at.step(dir, 1)?)?;
        let leaves = foe.species.is_some_and(|s| !s.is("G_NOCORPSE")) && foe.class() != "KOP";
        // He has what the Quest is for, and copies fight him for that.
        (leaves && !foe.is(&[self.hero.role.info().nemesis])).then_some(dir)
    }

    /// Whether it has yet to enter the Valley, and fewer old sheets than its light armor takes to come to +5: each makes one point there or more.
    pub fn wants_sheets(&self) -> bool {
        const MOST: i16 = 5;
        let light = self.pack.items.iter().filter(|i| loot::clings(i));
        let lacks: i16 = light.map(|i| (MOST - i.spe).max(0)).sum();
        let up = self.reached.contains(&Goal::Valley) || self.in_gehennom();
        self.ruleset.finds_gear && !up && self.takes_paper() && i64::from(self.pile()) < i64::from(lacks)
    }
}

/// Kills whom it can kill with ease in many copies, and goes on as the one that found most on him: one in six that a hero kills leaves something that
/// he did not carry (`mon.c` `xkilled`), of any kind that lies about in the dungeon. Heroes went back up for an instrument eleven times in a quarter of
/// an hour, and killed more than a hundred on the way. Says whether it killed him.
pub fn spoil(g: &mut Game) -> BoxFuture<'_, Result<bool, Halt>> {
    Box::pin(kill(g))
}

async fn kill(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    /// The parts of such a set for one that has no instrument, which one kill in 3,000 leaves (`mon.c` `xkilled`, `mkobj.c`).
    const PARTS: usize = 2;
    /// And of one that has no dust to write in, whose copies part by slips or by waits.
    const FEW: usize = 2;
    /// What a scroll, or any better thing, adds to its hoard.
    const SCROLL: i64 = 160;
    /// And a wand to one that has few.
    const WAND: i64 = 300;
    /// And a point of armor that it can put on. One in nine of the things that a kill leaves is armor (`mkobj.c` `mkobjprobs`).
    const ARMOR: i64 = 120;
    const LONGEST: Duration = Duration::from_secs(2);
    /// The turns after which it tries again where none of them killed.
    const AGAIN: i64 = 15;
    let Some(dir) = g.state.prey().filter(|_| !g.copy) else {
        return Ok(false);
    };
    let from = g.state.clone();
    // With the Castle's wand no tune is worth a set twice as large.
    let silent = !from.plays() && !from.reached.contains(&Goal::Wand);
    let kills = from.kills.len();
    // Not where the armor weighs it down.
    let clad = |s: &State| {
        if s.hero.load <= from.hero.load {
            ARMOR * (s.dressed() - from.dressed()).max(0)
        } else {
            0
        }
    };
    let gain = |s: &State| s.hoard() - from.hoard() + clad(s);
    // The first scroll of a set is not enough for one that has bare hands or few wands, nor the first wand for bare hands: a copy more may
    // cover them.
    let enough = match () {
        () if from.gaps() > 0 => 3 * ARMOR,
        () if from.seeks() => WAND,
        () => SCROLL,
    };
    let parts = match from.scrawl(1) {
        _ if !silent => 1,
        Some(_) => PARTS,
        None if from.slips_on().is_some() => FEW,
        None => 1,
    };
    let began = g.clock.now();
    let (mut best, mut most, mut killed): (Option<(i64, Tried<()>)>, i64, usize) = (None, 0, 0);
    for part in 0..parts {
        let set = g.copies_from(part * COPIES, COPIES, "a kill", move |i, c| {
            Box::pin(slay(c, dir, i, kills))
        });
        let judge = |t: &Tried<()>| match &t.out {
            Err(Halt::Over(_) | Halt::Lost(_)) => Verdict::Never,
            _ if t.died() || t.state.kills.len() == kills || t.state.hero.below(50) => Verdict::Never,
            // Its own body has all of its HP when the last one is gone.
            _ if t.state.hero.form != from.hero.form => Verdict::Never,
            _ if silent && t.state.plays() => Verdict::Take,
            _ if !silent && gain(&t.state) >= enough && 10 * t.state.hero.hp >= 9 * from.hero.hp => Verdict::Take,
            // A scroll is for good, and a tenth of its HP is back in some turns.
            _ => {
                (most, killed) = (most.max(gain(&t.state)), killed + 1);
                Verdict::Worth(t.state.fares(&from) + 2 * gain(&t.state))
            }
        };
        if set.within(LONGEST).better(&mut best, judge).await || best.is_none() {
            break;
        }
    }
    let Some((_, best)) = best else {
        g.state.found.spoiled = from.hero.turn + AGAIN;
        return Ok(false);
    };
    let (found, copy) = (gain(&best.state), best.index);
    g.replay(best.log).await?;
    tracing::info!(found, most, killed, parts, ms = g.clock.now().saturating_sub(began).as_millis(), copy, gaps = g.state.gaps(), plays = g.state.plays(), turns = g.state.hero.turn - from.hero.turn, hp = g.state.hero.hp, said = ?g.state.view.messages, text = %g.state.progress().summary, "a kill");
    Ok(g.state.kills.len() > kills)
}

/// The slips of the hand of one copy, less one, after which it waits a turn in their place.
const WAITED: usize = 32;

/// The letters in the dust from one copy of a kill to the next.
const APART: usize = 3;

/// Strikes whom stands that way after three letters in the dust for each number, 77 to a line and a turn each. What a kill leaves hangs on how much of
/// the dice is used by then, and copies that are close by soon use as much. At 17 kills 384 copies that wrote lines of ten letters came to six
/// different finds each in 1,680 ms, and 128 of these to four in 640. The last line and the blow go in one request.
async fn strew(c: &mut Game, dir: Dir, i: usize) -> Result<(), Halt> {
    let mut left = APART * i + 13 * usize::from(c.state.course.dice % 64);
    while left > dice::LINE {
        left -= dice::LINE;
        let Some(keys) = c.state.strewn(dice::LINE) else {
            return Ok(());
        };
        c.play(Request::keys(keys)).await?;
    }
    match c.state.strewn(left).filter(|_| left > 0) {
        Some(keys) => c.play(Request::keys(format!("{keys}F{}", dir.key()))).await,
        None => Ok(()),
    }
}

/// One copy's kill of whom stands that way, and what it takes up of what he leaves.
async fn slay(c: &mut Game, dir: Dir, i: usize, kills: usize) -> Result<(), Halt> {
    c.copy = true;
    // In the dust, at a turn or three: by slips of the hand, which take none and 24 keys each, a set took 500 ms and not 146. A corridor takes no
    // letters.
    if c.state.scrawl(1).is_none() && c.state.slips_on().is_some() {
        for _ in 0..i / WAITED {
            c.keys("ms").await?;
        }
        if !i.is_multiple_of(WAITED) {
            crate::call::slip(c, (i % WAITED) as u16).await?;
        }
    } else if c.state.strewn(1).is_some() {
        strew(c, dir, i).await?;
    } else {
        super::live::shifted(c, i).await?;
    }
    for _ in 0..3 {
        let at = c.state.hero.at.step(dir, 1);
        let there = at.is_some_and(|q| c.state.monster_at(q).is_some());
        if c.state.kills.len() > kills || !there || c.state.view.prompt.is_some() || c.state.hero.below(50) {
            break;
        }
        let (direction, count, hp) = (dir, 4, c.state.hero.hp_max / 2);
        c.play(Request::Fight { direction, count, hp }).await?;
    }
    if c.state.kills.len() > kills {
        loot::uncovers(c, dir).await?;
    }
    Ok(())
}

/// Fights on for a few turns. Says whether a copy lived through it.
pub async fn on(g: &mut Game) -> Result<bool, Halt> {
    if spoil(g).await? {
        return Ok(true);
    }
    // Every copy takes the best weapon in hand first: a Rogue took up a flail that the last one he killed had left, and it stuck to his hand.
    Box::pin(flee::prove(g)).await?;
    let from = g.state.clone();
    // One that is all but won asks for few.
    let costly = from.danger_beside() || from.foes_in(5).any(Monster::steals);
    let count = if from.risk() < 60 && !costly {
        COPIES / 4
    } else {
        COPIES
    };
    let set = g.slipping(
        count,
        "a brawl",
        |i| slips(&from, i),
        |i, c| {
            Box::pin(async move {
                c.copy = true;
                match bout(c, i, TURNS).await {
                    Err(Halt::Refused(Refusal::Fishes)) => Ok(c.brink.take()),
                    fought => fought.map(|()| None),
                }
            })
        },
    );
    let judge = |t: &Tried<Option<Step>>| match &t.out {
        Err(Halt::Over(_) | Halt::Lost(_)) => Verdict::Never,
        // It is as it stood before it fell. Nobody follows it down, and nothing is known of where it comes to.
        Ok(Some(_)) => Verdict::Worth(t.state.fares(&from) + t.state.risk() + AWAY),
        _ if t.died() || t.log.is_empty() => Verdict::Never,
        // One in which no time passed has all its HP, and has done nothing.
        _ if t.state.hero.turn == from.hero.turn && t.state.kills.len() == from.kills.len() => Verdict::Never,
        // It could hardly come out better: whoever was near is dead, and that cost next to nothing.
        _ if t.state.cleared(&from) => Verdict::Take,
        _ => Verdict::Worth(t.state.fares(&from)),
    };
    let Some(best) = set.within(LONGEST).best(judge).await else {
        return Ok(false);
    };
    let worth = best.state.fares(&from);
    let copy = best.index;
    let log = tracing::enabled!(tracing::Level::DEBUG).then(|| format!("{:?}", best.log));
    let mut steps = best.log;
    steps.extend(best.out.ok().flatten());
    g.replay(steps).await?;
    let turns = g.state.hero.turn - from.hero.turn;
    let killed = g.state.kills.len().saturating_sub(from.kills.len());
    if turns == 0 && killed == 0 {
        return Ok(false);
    }
    let flights = g.state.found.flights;
    if killed == 0 && g.state.hero.place != from.hero.place {
        (g.state.found.fled, g.state.found.flights) = (g.state.hero.turn, flights.saturating_add(1));
    } else {
        g.state.found.flights = flights.saturating_sub(killed as u8);
    }
    tracing::info!(worth, turns, killed, copy, hp = g.state.hero.hp, foes = %g.state.about(), "a brawl");
    tracing::debug!(?log, held = ?g.state.pack.wielded().map(|w| w.name.clone()), said = ?g.state.view.messages, "blows");
    Ok(true)
}

/// How often the hand of one copy slips before its bout. The first four have the dice of the moment, but in a life that begins again: there they won the
/// fight that the last life had won, and it went on as that.
fn slips(s: &State, index: usize) -> u16 {
    let life = usize::from(s.course.dice % 64);
    let own = (index >= 4 || life > 0) && s.view.prompt.is_none();
    if own { (index / 4 + life) as u16 } else { 0 }
}

/// One copy's bout, of so many turns.
pub async fn bout(c: &mut Game, index: usize, turns: i64) -> Result<(), Halt> {
    let (place, end) = (c.state.hero.place, c.state.hero.turn + turns);
    let life = usize::from(c.state.course.dice % 64);
    // What was typed for it already counts, whatever that left on the screen: some of a set went without the blank after it, and fought as if they had
    // not slipped.
    let often = if c.slipped > 0 {
        c.slipped
    } else {
        slips(&c.state, index)
    };
    let mut draw = ((index + 64 * life) as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    // Copies that do the same come to the same. A slip of the hand takes no turn. Those who hold nothing for it part by what they
    // do: half of them by letters in the dust, for one turn, and the rest by a pause or a kick now and then.
    let own = often > 0;
    let slips = own && crate::call::slip(c, often).await?;
    let writes = c.state.scrawl(1).is_some() || !c.state.steps().is_empty();
    let shifts = own && writes && index >= COPIES / 2;
    let parted = slips || shifts && super::live::shifted(c, index - COPIES / 2 + 1).await.is_ok();
    let mut acts = 0;
    if index % 8 == 6 {
        for _ in 0..2 {
            let Some(dir) = c.state.nook() else { break };
            c.keys(dir.key()).await?;
        }
    }
    // At Medusa's a flock of ravens comes at once, and no dig is done among them.
    let isle = c.state.level().is_some_and(|l| l.isles()) || c.state.hero.place == Place::new(Branch::Quest, 1);
    // It eats between two blows, as nobody lets it be: heroes fainted in long fights with rations in the pack. Of 71 heroes that ate then 67 had
    // the Castle's wand in twenty minutes, and 56 of those that did not.
    if index % 3 == 1 && loot::bite(c).await? {
        loot::bite(c).await?;
    }
    match index % 4 {
        0 if isle && index % 8 == 4 && flee::up(c).await? => return Ok(()),
        1 if flee::away(c, index % 8 == 5).await? => return Ok(()),
        2 if castle::shut(c).await? => {}
        2 if index % 8 == 2 && flee::blow(c, false).await? => {}
        3 if index % 8 == 7 && c.state.hero.below(50) && loot::try_out(c, index / 8).await? => {}
        3 if flee::zap(c, index / 4).await? => {}
        _ => {}
    }
    if c.copy && index % 2 == 1 {
        flee::wrest(c, end).await?;
    }
    // Those it cannot strike where it stands, as past a door's corner.
    let mut vain: Vec<Dir> = Vec::new();
    for n in 0..24 {
        if c.state.hero.turn >= end || c.state.hero.place != place {
            break;
        }
        if flee::guarded(&c.state) {
            c.keys(r"Croesus\r").await?;
            continue;
        }
        if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
            c.keys(r"\e").await?;
            continue;
        }
        if c.state.view.engulfed {
            c.keys("FjFj").await?;
            continue;
        }
        if !index.is_multiple_of(4) && shape::scorch(c).await? {
            continue;
        }
        if climb(c).await? {
            continue;
        }
        if index % 4 < 3 && c.state.wanes() {
            shape::flitted(c).await?;
            continue;
        }
        if index % 8 < 6
            && c.state.aloft()
            && let Some(dir) = c.state.landward()
        {
            c.keys(dir.key()).await?;
            continue;
        }
        // Three steps from it are three turns in which it does nothing.
        let leaves = c.state.foes_in(1).any(|m| c.state.leaves_pudding(m.at));
        if (index % 4 == 1 || leaves && index % 4 > 1)
            && let Some(dir) = c.state.off()
        {
            c.keys(dir.key()).await?;
            continue;
        }
        if c.state.hero.below(60) && index % 4 < 2 && shots::mend(c).await? {
            continue;
        }
        if c.state.hurt() {
            match heal(c).await {
                Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
                healed => {
                    healed?;
                    continue;
                }
            }
        }
        if index.is_multiple_of(2) && shots::shoot(c, index / 2 + n / 6).await? {
            continue;
        }
        if n == 0 && flee::arm(c).await? {
            continue;
        }
        let at = c.state.hero.at;
        let mut foes: Vec<(u16, Dir)> = c
            .state
            .foes_in(1)
            .filter(|m| !c.state.spare(m))
            // Some lay the iron down and strike it all the same.
            .filter(|m| index.is_multiple_of(4) || !c.state.leaves_pudding(m.at))
            .filter_map(|m| Some((m.species.map_or(0, |s| s.info().hit), at.toward(m.at)?)))
            .collect();
        foes.retain(|(_, dir)| !vain.contains(dir));
        foes.sort_by_key(|(hit, _)| std::cmp::Reverse(*hit));
        draw ^= draw << 13;
        draw ^= draw >> 7;
        draw ^= draw << 17;
        // A life that begins again differs from the last by which of its first moves are a blow, a pause or a kick.
        let other = match life / 3usize.pow(acts) % 3 {
            _ if !own || parted => 7,
            _ if life == 0 || acts >= 3 => draw >> 20 & 7,
            0 => 7,
            1 => 0,
            _ => 1,
        };
        acts = (acts + 1).min(3);
        if other == 0 {
            c.play(Request::search(1)).await?;
            continue;
        }
        let kicks = other == 1 && !c.state.hero.is(Conditions::WOUNDED_LEGS);
        let pick = if draw.is_multiple_of(3) {
            draw as usize / 3 % foes.len().max(1)
        } else {
            0
        };
        match foes.get(pick) {
            Some((_, direction)) => {
                let (direction, count, hp) = (*direction, 1, 0);
                let turn = c.state.hero.turn;
                let blow = if kicks {
                    Request::keys(format!(r"\x04{}", direction.key()))
                } else {
                    Request::Fight { direction, count, hp }
                };
                match c.play(blow).await {
                    Err(Halt::Refused(_)) => {}
                    struck => struck?,
                }
                if c.state.hero.turn == turn && c.state.hero.at == at {
                    vain.push(direction);
                }
            }
            None if shots::shoot(c, index / 2 + n).await? => {}
            None if c.state.pressed(4) || c.state.beset() => match c.state.toward_foe().filter(|_| index % 4 < 2) {
                // Those that throw and shoot stay off.
                Some(dir) => c.keys(dir.key()).await?,
                None => c.play(Request::search(1)).await?,
            },
            None => break,
        }
    }
    Ok(())
}

impl State {
    /// The nearest that harms nobody who lets it be, as a mold or a floating eye, and that fills a corridor or a door, or stands where all
    /// ways to the stairs lead. A Healer had 25 lines end before a floating eye that sat between two boulders at the only door.
    fn cork(&self) -> Option<Square> {
        const FAR: u8 = 10;
        let level = self.level()?;
        let narrow = |at: Square| at.around().filter(|(_, q)| level.open(*q)).count() <= 2;
        let all = self.view.monsters.iter();
        let still = all.filter(|m| m.hostile() && m.quiet() && m.glyph != '~' && !m.steals());
        let still: Vec<Square> = still.map(|m| m.at).collect();
        let near = still.iter().filter(|at| at.dist(self.hero.at) <= FAR && narrow(**at));
        let near = near.min_by_key(|at| at.dist(self.hero.at)).copied();
        near.or_else(|| {
            let (down, mut shut) = (level.way(false)?.at, self.boulders());
            let path = route(level, self.hero.at, down, &self.way(&shut))?;
            let on = path.iter().map(|p| p.1).find(|at| still.contains(at))?;
            shut.extend(&still);
            route(level, self.hero.at, down, &self.way(&shut))
                .is_none()
                .then_some(on)
        })
    }
}

/// One copy's try to kill what bars a way, by blows or by what it can throw.
async fn unbar(c: &mut Game, at: Square, i: usize) -> Result<(), Halt> {
    for n in 0..40 {
        let light = |k: &crate::state::Item| !k.on() && !k.worn.has(crate::state::Worn::WIELDED);
        let all = c.state.pack.items.iter().filter(|k| light(k));
        let throws: Vec<char> = all.filter_map(|k| k.letter).collect();
        if c.state.view.prompt.is_some() {
            c.keys(r"\e").await?;
        }
        if c.state.monster_at(at).is_none() {
            break;
        }
        let (hero, boulders) = (c.state.hero.at, c.state.boulders());
        let path = c
            .state
            .level()
            .and_then(|l| route(l, hero, at, &c.state.way(&boulders)));
        let Some((dir, first)) = path.and_then(|p| p.first().copied()) else {
            break;
        };
        let missile = throws.get((i + n) % throws.len().max(1)).filter(|_| i % 2 == 1);
        match missile {
            _ if first != at => c.keys(dir.key()).await?,
            Some(l) => c.keys(format!("t{l}{}", dir.key())).await?,
            None => c.keys(format!("F{}", dir.key())).await?,
        }
    }
    Ok(())
}

/// The same in a copy that looks for hidden ways: what is behind such a one is new to it.
pub async fn unbars(c: &mut Game, i: usize) -> Result<(), Halt> {
    match c.state.cork() {
        Some(at) => unbar(c, at, i).await,
        None => Ok(()),
    }
}

/// Clears a way that such a one bars, by blows and by what it can throw, in copies: what a blow at it costs only a try tells. Says
/// whether it did.
pub async fn clear(g: &mut Game) -> Result<bool, Halt> {
    const AGAIN: i64 = 50;
    let from = g.state.clone();
    let Some(at) = from.cork().filter(|_| from.hero.turn > from.found.cleared + AGAIN) else {
        return Ok(false);
    };
    g.state.found.cleared = from.hero.turn;
    let set = g.copies(COPIES / 2, "a way that is barred", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            unbar(c, at, i).await
        })
    });
    let judge = |t: &Tried<()>| match &t.out {
        _ if t.died() || t.state.hero.below(40) => Verdict::Never,
        _ if t.state.kills.len() == from.kills.len() => Verdict::Never,
        _ => Verdict::Worth(t.state.fares(&from) + t.state.wares()),
    };
    let best = set.within(LONGEST).best(judge).await;
    tracing::info!(cleared = best.is_some(), ?at, "a way that is barred");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    Ok(true)
}

impl State {
    /// Whether it may strike a peaceful one for what that digs with, as it has nothing that does. The Mines are full of dwarves who are friends
    /// of a gnome's, or of a lawful hero's, and three in five carry a pick-axe. Angered he fights as any other does, for one point of alignment
    /// and none of Luck (`mon.c` `setmangry`): a gnomish Healer who let them be had the Castle's wand in 7 of 42 games, and in 14 since.
    pub fn robs(&self, m: &Monster) -> bool {
        let watched = self.view.monsters.iter().any(|w| w.name.contains("watch"));
        self.ruleset.finds_gear && m.is(&[Species::DWARF]) && m.mood == Mood::Peaceful && !watched && !self.bores()
    }

    /// The nearest such one.
    pub fn victim(&self) -> Option<&Monster> {
        let all = self.view.monsters.iter().filter(|m| self.robs(m));
        all.min_by_key(|m| m.at.dist(self.hero.at))
    }
}

/// One copy's try: goes to the dwarf, strikes him, fights whom that angers, and takes what he had. Says whether that digs.
async fn waylay(c: &mut Game, index: usize) -> Result<bool, Halt> {
    for n in 0..60 {
        let s = &c.state;
        if s.digs() {
            return Ok(true);
        }
        if s.hero.below(30) {
            break;
        }
        if s.view.prompt.is_some() {
            c.keys(r"\e").await?;
            continue;
        }
        if s.foes_in(2).any(|m| !s.spare(m)) {
            bout(c, index + n, 3).await?;
            continue;
        }
        if s.fallen().is_some() {
            loot::gather(c).await?;
            continue;
        }
        let Some(at) = s.victim().map(|m| m.at) else { break };
        let others = s.view.monsters.iter().map(|m| m.at).filter(|q| *q != at);
        let shut: Vec<Square> = others.chain(s.boulders()).collect();
        let path = s.level().and_then(|l| route(l, s.hero.at, at, &s.way(&shut)));
        match path.and_then(|p| p.first().copied()) {
            Some((dir, first)) if first == at => {
                c.keys(format!("F{}", dir.key())).await?;
                if c.state
                    .view
                    .prompt
                    .as_deref()
                    .is_some_and(|p| p.contains("Really attack"))
                {
                    c.keys("y").await?;
                }
            }
            Some((dir, _)) => c.keys(dir.key()).await?,
            None => c.play(Request::search(1)).await?,
        }
    }
    Ok(c.state.digs())
}

/// Takes what a peaceful dwarf digs with, where copies came out of that well. Says whether it did.
pub async fn rob(g: &mut Game) -> Result<bool, Halt> {
    const AGAIN: i64 = 40;
    let s = &g.state;
    let calm = !s.pressed(4) && !s.view.engulfed && s.view.prompt.is_none() && !s.hero.below(70) && !s.hero.polymorphed;
    let due = s.victim().is_some() && s.hero.turn > s.found.robbed + AGAIN;
    if g.copy || !calm || !due {
        return Ok(false);
    }
    g.state.found.robbed = s.hero.turn;
    let from = g.state.clone();
    let set = g.copies(COPIES, "a peaceful dwarf", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            waylay(c, i).await
        })
    });
    let judge = |t: &Tried<bool>| match t.out {
        Ok(true) if !t.died() && !t.state.hero.below(40) => Verdict::Worth(t.state.fares(&from)),
        _ => Verdict::Never,
    };
    let best = set.within(LONGEST).best(judge).await;
    tracing::info!(digs = best.is_some(), text = %from.progress().summary, "a peaceful dwarf");
    let Some(best) = best else { return Ok(false) };
    g.replay(best.log).await?;
    Ok(true)
}

/// Fights while there is something to fight.
pub async fn out(g: &mut Game) -> Result<(), Halt> {
    let place = g.state.hero.place;
    for _ in 0..12 {
        if !g.copy && Box::pin(shape::unbow(g)).await? {
            continue;
        }
        // Its own body is worn down as fast as the last one, and no copy of a fight takes another.
        if g.state.in_gehennom() && !g.copy && g.state.hero.form.is_none() && shape::shift(g).await? {
            continue;
        }
        // With the Amulet's own wish in hand, a wand of polymorph, a Monk fought beside the high priest's altar from 21 HP down to 2.
        let below = g.state.dungeon.bottom(Branch::Gehennom) == Some(g.state.hero.place);
        let bare = g.state.hero.form.is_none() && !g.state.hero.polymorphed && !g.state.view.engulfed;
        if below && bare && !g.copy && g.state.pack.relics().amulet && shape::turn(g, Form::Xorn).await? {
            continue;
        }
        if !g.copy && g.state.eats_kin() && shape::turn(g, Form::Vampire).await? {
            continue;
        }
        if !g.copy && tower::snuff(g).await? {
            continue;
        }
        let kills = g.state.kills.len();
        if !loot::appease(g).await? && !loot::beg(g).await? && !on(g).await? {
            // No copy may look at the level below first, but where all of them died it is the better one.
            // What lava is beside a hole runs into it.
            let at = g.state.hero.at;
            let dry = |l: &Level| l.digs_down() && !at.around().any(|(_, q)| l.terrain(q) == Terrain::Lava);
            let bound = g.state.view.engulfed || g.state.pack.relics().amulet;
            let down = g.state.level().is_some_and(dry) && !bound;
            if let Some(l) = g
                .state
                .digger()
                .filter(|_| down && g.state.hero.below(50) && !g.state.hero.polymorphed)
            {
                tracing::info!(foes = %g.state.about(), "out through the floor");
                let turn = g.state.hero.turn;
                g.keys(format!("z{l}>")).await?;
                // A body without hands zaps nothing, and one held falls through no hole.
                if g.state.hero.turn > turn || g.state.hero.place != place {
                    return Ok(());
                }
            }
            return Err(Stop::Fight.into());
        }
        let gone = !g.state.pressed(2) && !g.state.beset() || g.state.hero.place != place;
        if gone || !g.state.pressed(1) && !g.state.beset() && g.state.kills.len() == kills {
            break;
        }
    }
    Ok(())
}
