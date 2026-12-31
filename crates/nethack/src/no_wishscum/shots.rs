//! What it does to who is not beside it yet, or that it strikes weakly: spells, arrows and what is thrown. And how it heals itself
//! by a spell. All of it is tried in copies.

use crate::data::role::Role;
use crate::data::{Class, Kind};
use crate::geom::{Dir, Square};
use crate::play::{Game, Halt};
use crate::state::{Item, State, Worn};
use crate::text::Conditions;

/// How far it shoots.
const FAR: u8 = 8;
/// Turns after which it may have the energy again that a spell lacked.
const AGAIN: i64 = 15;

/// Spells thrown at a foe, and those that heal.
const HARM: [&str; 7] = [
    "force bolt",
    "magic missile",
    "sleep",
    "cone of cold",
    "drain life",
    "finger of death",
    "slow monster",
];
const HEAL: [&str; 2] = ["extra healing", "healing"];

/// One way to strike from afar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shot {
    Spell(char),
    /// An arrow, and the bow for it where that is not in hand.
    Arrow(char, Option<char>),
    Throw(char),
}

/// Whether it flies well when thrown.
pub fn flies(kind: Kind) -> bool {
    let name = kind.info().name;
    kind.class() == Class::Weapon && (name.contains("dagger") || matches!(name, "dart" | "shuriken"))
}

/// The word an arrow's name and its bow's have in common.
fn string(kind: Kind) -> Option<&'static str> {
    match kind.info().name {
        "arrow" | "elven arrow" | "orcish arrow" | "silver arrow" | "ya" => Some("bow"),
        "bow" | "elven bow" | "orcish bow" | "yumi" => Some("bow"),
        "crossbow bolt" | "crossbow" => Some("crossbow"),
        _ => None,
    }
}

fn bends(kind: Kind) -> bool {
    kind.class() == Class::Weapon && (kind.info().name.contains("bow") || kind.info().name == "yumi") && !shaft(kind)
}

fn shaft(kind: Kind) -> bool {
    let name = kind.info().name;
    kind.class() == Class::Weapon && (name.contains("arrow") || matches!(name, "ya" | "crossbow bolt"))
}

impl State {
    /// Whether it keeps such a thing to shoot with.
    pub fn shoots(&self, kind: Kind) -> bool {
        let twin = |other: &dyn Fn(Kind) -> bool| {
            let fits = |i: &Item| other(i.kind) && string(i.kind) == string(kind);
            self.pack.items.iter().any(fits)
        };
        flies(kind) || shaft(kind) && twin(&bends) || bends(kind) && twin(&shaft)
    }

    /// The spells it knows of some, best first, unless it lacked the energy a moment ago.
    fn casts(&self, some: &[&str]) -> Vec<char> {
        let held = self.hero.is(Conditions::ASTRAY) || self.hero.polymorphed;
        if held || self.found.drained > 0 && self.hero.turn < self.found.drained + AGAIN {
            return Vec::new();
        }
        let of = |w: &&str| self.found.spells.iter().find(|(_, n)| n == *w).map(|(l, _)| *l);
        some.iter().filter_map(of).collect()
    }

    /// The letter of the spell that breaks a bridge, while it still knows it: a spell is forgotten 20,000 turns after it was learned,
    /// and none is learned later than the first turn.
    pub fn bolt(&self) -> Option<char> {
        const KNOWN: i64 = 19_000;
        let fit = !self.hero.is(Conditions::ASTRAY) && !self.hero.polymorphed && self.hero.turn < KNOWN;
        let known = || self.found.spells.iter().find(|(_, n)| n == "force bolt");
        fit.then(known)?.map(|(l, _)| *l)
    }

    /// The direction of the nearest foe in a straight line with nothing between, and how far it is.
    fn line(&self) -> Option<(Dir, u8)> {
        let (level, from) = (self.level()?, self.hero.at);
        let clear = |d: Dir, far: u8| {
            (1..i16::from(far)).all(|n| {
                let at: Option<Square> = from.step(d, n);
                at.is_some_and(|q| level.open(q) && self.monster_at(q).is_none())
            })
        };
        let foes = self.foes_in(FAR).filter(|m| !self.spare(m));
        let lined = foes.filter_map(|m| Some((from.toward(m.at)?, m.at.dist(from))));
        lined.filter(|(d, far)| clear(*d, *far)).min_by_key(|(_, far)| *far)
    }

    /// The bow it would shoot with, by all it knows.
    pub fn bow(&self) -> Option<&Item> {
        let fit = |b: &Item| bends(b.kind) && !b.cursed() && !b.name.contains("unpaid") && self.shoots(b.kind);
        self.pack.find(fit)
    }

    fn shots(&self, far: u8) -> Vec<Shot> {
        let mut all: Vec<Shot> = self.casts(&HARM).into_iter().map(Shot::Spell).collect();
        if self.hero.polymorphed {
            return all;
        }
        let items = || self.pack.items.iter().filter(|i| !i.name.contains("unpaid"));
        let held = self.pack.wielded();
        // One that nobody has tried may be cursed: a Knight took a crossbow in hand for four bolts, and could not use his pick-axe for six minutes.
        let bow = self.bow().filter(|b| b.worn.has(Worn::WIELDED) || !self.unproven(b));
        // To take the bow in hand and lay it down again costs a turn each.
        let draws =
            far > 2 || self.hero.role == Role::Ranger || self.edge() == 0 || held.is_some_and(|w| bends(w.kind));
        if let Some(bow) = bow.filter(|_| draws && held.is_none_or(|w| !w.cursed())) {
            let shafts = items().filter(|i| shaft(i.kind) && string(i.kind) == string(bow.kind) && !i.cursed());
            let best = shafts.max_by_key(|i| i.count).and_then(|i| i.letter);
            let take = bow.letter.filter(|_| held.is_none_or(|w| w.id != bow.id));
            all.extend(best.map(|l| Shot::Arrow(l, take)));
        }
        let thrown = items().filter(|i| flies(i.kind) && !i.worn.has(Worn::WIELDED) && i.artifact.is_none());
        all.extend(thrown.max_by_key(|i| i.count).and_then(|i| i.letter).map(Shot::Throw));
        all
    }
}

/// Learns which spells it knows. That takes no time.
pub async fn learn(g: &mut Game) -> Result<(), Halt> {
    if g.state.found.studied || g.state.view.prompt.is_some() {
        return Ok(());
    }
    g.keys("+").await?;
    let lines = g.state.view.menu().into_iter().map(|(l, n)| (l, n.to_owned()));
    let mut spells = Vec::new();
    for (letter, line) in lines {
        let names = HARM.iter().chain(HEAL.iter());
        if let Some(name) = names.filter(|n| line.starts_with(*n)).max_by_key(|n| n.len()) {
            spells.push((letter, (*name).to_owned()));
        }
    }
    g.state.found.studied = true;
    tracing::info!(?spells, "its spells");
    g.state.found.spells = spells;
    g.keys(r"\e").await
}

/// Casts a spell. Says whether it took a turn.
pub async fn cast(c: &mut Game, spell: char, aim: char) -> Result<bool, Halt> {
    let turn = c.state.hero.turn;
    let hero = c.state.view.status;
    c.keys(format!("Z{spell}")).await?;
    if c.state.view.prompt.as_deref().is_some_and(|p| p.contains("direction")) {
        c.keys(aim).await?;
    }
    let tired =
        |m: &String| m.contains("enough energy") || m.contains("too impaired") || m.contains("strength to cast");
    let lacks = c.state.view.messages.iter().any(tired);
    if c.state.view.prompt.is_some() || !c.state.view.menu().is_empty() {
        c.keys(r"\e").await?;
    }
    if lacks {
        c.state.found.drained = c.state.hero.turn;
    }
    // A fast hero may act twice in a turn.
    Ok(!lacks && (c.state.hero.turn > turn || c.state.view.status != hero))
}

/// Strikes the nearest foe in a line from afar, the `nth` way it can. Says whether it did.
pub async fn shoot(c: &mut Game, nth: usize) -> Result<bool, Halt> {
    if c.state.view.engulfed || c.state.view.prompt.is_some() {
        return Ok(false);
    }
    let Some((dir, far)) = c.state.line() else {
        return Ok(false);
    };
    let all = c.state.shots(far);
    let Some(shot) = all.get(nth % all.len().max(1)).copied() else {
        return Ok(false);
    };
    let (turn, seen) = (c.state.hero.turn, c.state.view.status);
    match shot {
        Shot::Spell(l) => return cast(c, l, dir.key()).await,
        Shot::Arrow(_, Some(bow)) => c.keys(format!("w{bow}")).await?,
        Shot::Arrow(l, None) | Shot::Throw(l) => c.keys(format!("t{l}{}", dir.key())).await?,
    }
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
        return Ok(false);
    }
    Ok(c.state.hero.turn > turn || c.state.view.status != seen)
}

/// Heals itself by a spell, where it knows one and has the energy. Says whether it did.
pub async fn mend(c: &mut Game) -> Result<bool, Halt> {
    let Some(l) = c.state.casts(&HEAL).first().copied() else {
        return Ok(false);
    };
    if c.state.view.engulfed || c.state.view.prompt.is_some() {
        return Ok(false);
    }
    cast(c, l, '.').await
}
