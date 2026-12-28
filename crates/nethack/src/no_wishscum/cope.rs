//! A cloak of magic resistance without a wish: a zap of the wand of polymorph makes another piece of armor of one, and tries three times for a
//! magic one of a magic one (`zap.c` `poly_obj`). Of a thousand pieces 241 are magic, and six are that cloak (`objects.h`).

use super::live::shifted;
use super::scribe;
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Slot};
use crate::machine::Step;
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Bless, Form, Item, Prop, State};
use crate::text::Conditions;

const COPIES: usize = 64;
/// One copy in 87 sees the cloak, and not all of them have dice of their own.
const SETS: usize = 8;
/// Zaps of so many sets that brought nothing.
const VAIN: u8 = 2;

impl Item {
    /// Whether it is a piece of magic armor that the hero does as well without.
    fn copes(&self) -> bool {
        const MAGIC: [&str; 13] = [
            "elven cloak",
            "robe",
            "alchemy smock",
            "cloak of invisibility",
            "cloak of displacement",
            "elven boots",
            "kicking boots",
            "jumping boots",
            "fumble boots",
            "levitation boots",
            "water walking boots",
            "gauntlets of fumbling",
            "dunce cap",
        ];
        // The four cloaks and the seven boots whose looks change places are all magic, whatever they are.
        const LOOKS: [&str; 11] = [
            "tattered cape",
            "opera cloak",
            "ornamental cope",
            "piece of cloth",
            "combat boots",
            "jungle boots",
            "hiking boots",
            "mud boots",
            "buckled boots",
            "riding boots",
            "snow boots",
        ];
        let magic = match self.kind.is_unknown() {
            true => LOOKS.contains(&self.look.as_str()),
            false => MAGIC.contains(&self.kind.info().name),
        };
        self.kind.class() == Class::Armor && magic && !self.cursed() && !self.name.contains("unpaid")
    }
}

impl State {
    /// Whether nothing that it has stops magic.
    pub fn lacks_resistance(&self) -> bool {
        let stops = |i: &Item| i.slot().is_some() && i.kind.gives(Prop::MagicResistance);
        !self.has(Prop::MagicResistance) && !self.pack.items.iter().any(stops)
    }

    /// What it lays down for the zap: all that it carries of such armor and does not wear, or else the one piece it wears that covers it least.
    fn copes(&self) -> Vec<char> {
        let all = || self.pack.items.iter().filter(|i| i.copes());
        let spare: Vec<char> = all().filter(|i| !i.on()).filter_map(|i| i.letter).collect();
        if !spare.is_empty() {
            return spare;
        }
        let worn = all()
            .filter(|i| i.on())
            .min_by_key(|i| (i.slot() != Some(Slot::Cloak), i.ac()));
        worn.and_then(|i| i.letter).into_iter().collect()
    }
}

/// Makes the cloak of a piece of its magic armor by one zap, once it has a body to spare for that. Says whether it did something.
pub async fn make(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let cloaked = s.pack.armor(Slot::Cloak).is_some_and(Item::cursed);
    let rich = s.pack.charges(Kind::WAN_POLYMORPH) > 2 || s.shifter().is_some() && s.charges();
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::dresses);
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let calm = shown && sees && hands && !s.met(3) && s.hero.reaches_floor();
    let pieces = s.copes();
    let due = s.lacks_resistance() && !cloaked && !pieces.is_empty() && s.found.coped < VAIN;
    if g.copy || !calm || !due || !rich || s.recharges() {
        return Ok(false);
    }
    if let Some(went) = scribe::to_floor(g).await? {
        return Ok(went);
    }
    g.state.found.coped += 1;
    let had: Vec<u32> = g.state.pack.items.iter().map(|i| i.id).collect();
    let judge = |t: &Tried<Option<(char, usize)>>| match t.out {
        Ok(Some(_)) if !t.died() => Verdict::Take,
        _ => Verdict::Never,
    };
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let (pieces, had) = (pieces.clone(), had.clone());
        let set = g.copies_from(n, COPIES, "a cloak", move |i, c| {
            let (pieces, had) = (pieces.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                recast(c, &pieces, &had).await
            })
        });
        best = set.best(judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some(((letter, steps), log)) = best.and_then(|t| Some((t.out.ok()??, t.log))) else {
        tracing::info!(?pieces, text = %g.state.progress().summary, "no copy made the cloak");
        return g.play(Request::search(1)).await.map(|()| true);
    };
    if g.replay(log[..steps].to_vec()).await? {
        g.state.pack.learn(|i| {
            if i.letter == Some(letter) {
                i.kind = Kind::CLOAK_OF_MAGIC_RESISTANCE;
            }
        });
        g.state.learn_looks();
    }
    tracing::info!(made = !g.state.lacks_resistance(), charges = g.state.pack.charges(Kind::WAN_POLYMORPH), text = %g.state.progress().summary, "a cloak of magic resistance");
    Ok(true)
}

/// A copy's zap at those pieces. The letter of the cloak, where it made that, and how much of the log leads there.
async fn recast(c: &mut Game, pieces: &[char], had: &[u32]) -> Result<Option<(char, usize)>, Halt> {
    for l in pieces {
        if c.state.pack.letter(*l).is_some_and(Item::on) {
            c.keys(format!(r"T{l}\e")).await?;
        }
        if c.state.pack.letter(*l).is_none_or(Item::on) {
            return Ok(None);
        }
        let request = Request::keys(format!("d{l}")).json();
        c.replay(vec![Step { request, expect: None }]).await?;
    }
    let Some(wand) = c.state.shifter() else { return Ok(None) };
    c.keys(format!("z{wand}")).await?;
    if c.state.view.prompt.is_none() {
        return Ok(None);
    }
    c.keys(">").await?;
    scribe::take_up(c).await?;
    let steps = c.log().len();
    let new = |i: &&Item| i.slot() == Some(Slot::Cloak) && !had.contains(&i.id) && i.bless != Bless::Cursed;
    let new: Vec<char> = c.state.pack.items.iter().filter(new).filter_map(|i| i.letter).collect();
    for l in new {
        if resists(c, l).await? {
            return Ok(Some((l, steps)));
        }
    }
    Ok(None)
}

/// Whether a cloak is the one, by its name or as a copy has it on: the other three whose looks change places with it tell what they are as they go on
/// (`do_wear.c` `Cloak_on`), and a wand of striking zapped at whoever resists it goes "Boing!".
async fn resists(c: &mut Game, l: char) -> Result<bool, Halt> {
    const CLOAK: Kind = Kind::CLOAK_OF_MAGIC_RESISTANCE;
    let kind = |c: &Game| c.state.pack.letter(l).map(|i| (i.kind, i.kind.is_unknown()));
    match kind(c) {
        Some((CLOAK, _)) => return Ok(true),
        Some((_, true)) => {}
        _ => return Ok(false),
    }
    if let Some(on) = c.state.pack.armor(Slot::Cloak).and_then(|i| i.letter) {
        c.keys(format!(r"T{on}\e")).await?;
    }
    c.keys(format!(r"W{l}\e")).await?;
    if !c.state.pack.letter(l).is_some_and(Item::on) {
        return Ok(false);
    }
    // One that a curse holds on it is no armor to change bodies in.
    c.keys(format!(r"T{l}\e")).await?;
    if c.state.pack.letter(l).is_some_and(Item::on) {
        return Ok(false);
    }
    c.keys(format!(r"W{l}\e")).await?;
    match kind(c) {
        Some((CLOAK, _)) => return Ok(true),
        Some((_, true)) => {}
        _ => return Ok(false),
    }
    let strikes = |i: &Item| i.kind == Kind::WAN_STRIKING && i.spe > 0;
    let Some(wand) = c.state.pack.find(strikes).and_then(|i| i.letter) else {
        // An invisible hero sees nothing of what two of them do.
        return Ok(!c.state.hero.invisible);
    };
    c.keys(format!("z{wand}")).await?;
    c.answer("In what direction", ".").await?;
    Ok(c.state.view.messages.iter().any(|m| m.contains("Boing!")))
}
