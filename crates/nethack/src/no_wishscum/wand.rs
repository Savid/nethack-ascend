//! What the Castle's wand is for: another body to go on in, by a wand and a ring. It is good for one wish, one more once it is charged and one
//! that is wrested.

use super::live::shifted;
use super::{brawl, ink, jump, loot, scribe, shape};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::stock;
use crate::machine::Step;
use crate::moves::{mend, pick_up, steady};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Form, Item, State};
use crate::text::{Conditions, Hunger};

/// Uses the wand, once it is held, for what is most wanted. Says whether there was anything to do.
pub async fn wish(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let stray = s
        .pack
        .items
        .iter()
        .find(|i| s.stray(i) && !s.found.strays.contains(&i.id));
    if let Some(id) = stray.map(|i| i.id) {
        tracing::info!(id, castle = ?s.found.bridge.wand, text = %s.progress().summary, "a wand of wishing that is not the Castle's");
        g.state.found.strays.push(id);
    }
    if g.state.mistakes() && Box::pin(another(g)).await? {
        return Ok(true);
    }
    if Box::pin(guesses(g)).await? {
        return Ok(true);
    }
    let Some(wand) = g.state.granter().and_then(|i| i.letter).filter(|_| g.state.grants()) else {
        return Ok(false);
    };
    if !g.state.pressed(3) {
        mend(g, 60).await?;
    }
    // A wand that digs or teleports need not be wished for where a zap makes it, nor what keeps magic off, nor speed boots.
    if Box::pin(scribe::coat(g)).await? || Box::pin(scribe::cobble(g)).await? || scribe::rearm(g).await? {
        return Ok(true);
    }
    match unlucky(g).await? {
        Luck::Waits => return Ok(true),
        Luck::Bars => return Ok(false),
        Luck::Serves => {}
    }
    // A marker that was found may be dry, so it writes before it counts on it.
    if !g.state.found.wished && g.state.charger().is_none() {
        ink::write(g, Kind::SCR_CHARGING).await?;
    }
    // What it writes for the way up it need not wish for.
    if g.state.found.charged && g.state.shifter().is_some() && jump::write(g).await? {
        return Ok(true);
    }
    if g.state.recharges() {
        if g.state.hero.is(Conditions::ASTRAY) {
            return Ok(false);
        }
        shape::charge(g, wand).await?;
        g.state.found.charged = true;
        g.state.found.bridge.dry = false;
    }
    // The game itself asks for the one wish: no copy sees what comes of it.
    let first = !std::mem::replace(&mut g.state.found.wished, true);
    g.keys(format!("z{wand}")).await?;
    // The charge is gone. That is no empty wand (`zap.c` `zapnodir`).
    if g.state
        .view
        .messages
        .iter()
        .any(|m| m.contains("Unfortunately, nothing happens"))
    {
        let count = g.state.luck();
        g.state.hero.favor.fell((count + 1).max(0));
        tracing::info!(count, text = %g.state.progress().summary, "its Luck lost it a wish");
        return Ok(true);
    }
    // One of wishing asks for no direction (`zap.c` `zapnodir`), at whatever zap.
    let aims = |s: &State| s.view.prompt.as_deref().is_some_and(|p| p.contains("direction"));
    if (first || aims(&g.state)) && Box::pin(another(g)).await? {
        return Ok(true);
    }
    if g.state.view.messages.iter().any(|m| m.contains("othing happens")) {
        g.state.found.bridge.dry = true;
        Box::pin(wrest(g, wand)).await?;
        // A Rogue wrested the last of three wands that he had found there for 62 turns, was asked for a direction, and fell into the Valley with no wish.
        if aims(&g.state) && Box::pin(another(g)).await? {
            return Ok(true);
        }
    }
    tracing::info!(said = ?g.state.view.messages, asked = ?g.state.view.prompt, "a zap of the wand");
    granted(g).await
}

/// Wishes with a wand of wishing that it came across, once the Castle's grants no more ([`State::heir`]). The game itself zaps it, as it is: no scroll
/// charges it, and no copy wrests its last wish. This is asked before the legs, as in Gehennom and with the Amulet a hero never gets to [`wish`]. Nobody
/// tells how many charges it has, so it is zapped till that does nothing. Says whether it did something.
pub async fn inherit(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // It takes one turn, for which a hero that is not hurt needs no peace.
    let able = !g.copy && !s.view.engulfed && s.view.prompt.is_none() && s.hero.form.is_none_or(Form::hands);
    let able = able && !(s.hurt() && s.pressed(1));
    let Some(wand) = s.heir().filter(|_| able).and_then(|i| i.letter) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    match Box::pin(unlucky(g)).await? {
        Luck::Waits => return Ok(true),
        Luck::Bars => return Ok(false),
        Luck::Serves => {}
    }
    g.keys(format!("z{wand}")).await?;
    if g.state
        .view
        .messages
        .iter()
        .any(|m| m.contains("Unfortunately, nothing happens"))
    {
        let count = g.state.luck();
        g.state.hero.favor.fell((count + 1).max(0));
    }
    tracing::info!(said = ?g.state.view.messages, asked = ?g.state.view.prompt, text = %g.state.progress().summary, "a zap of a wand of wishing that is not the Castle's");
    if stock::asked(&g.state) {
        return granted(g).await;
    }
    // Under too great a load, or in a body with no hands that nobody knew of, there is no zap.
    Ok(g.state.hero.turn > turn)
}

/// Answers what the wand asks, and sees that it has what it was granted.
async fn granted(g: &mut Game) -> Result<bool, Halt> {
    let had = g.state.hero.wishes;
    steady(g).await?;
    // A full pack drops what is granted. A Barbarian left the five scrolls that take him back up to the Quest on the floor so.
    let lines = g.state.view.messages.iter().flat_map(|m| m.split("  "));
    let fell = lines
        .filter(|m| m.ends_with("to the floor!"))
        .find_map(|m| m.strip_prefix("The ")?.split_once(" drop"));
    if let Some(name) = fell.map(|(name, _)| name.to_owned()) {
        pick_up(g, &[&name]).await?;
        tracing::info!(%name, said = ?g.state.view.messages, "took up what was granted");
    }
    // What it was granted is a moment to come back to.
    if g.state.hero.wishes > had {
        return Err(Stop::Alone.into());
    }
    Ok(true)
}

impl State {
    /// A wand in its pack that may be the Castle's though it never took it out of the chest: one that it does not know and that came to it on that level, the
    /// last of them first, where the chest was found empty or in no tower. A kick had sent one to the far wall, and a Ranger took it up among other
    /// things and besieged that tower for 538 s with it in her pack.
    pub fn unproven(&self) -> Option<&Item> {
        let bridge = &self.found.bridge;
        let lost = bridge.robbed || bridge.nowhere();
        let seeks = lost && self.granter().is_none() && !self.reached.contains(&Goal::Wand) && self.at_castle();
        let may = |i: &&Item| {
            let kind = i.kind.class() == Class::Wand && (i.kind.is_unknown() || i.kind == Kind::WAN_WISHING);
            kind && i.letter.is_some() && !bridge.guessed.contains(&i.id) && !bridge.brought.contains(&i.id)
        };
        let all = self.pack.items.iter().filter(may).filter(|_| seeks);
        all.filter(|i| !i.name.contains("unpaid")).max_by_key(|i| i.id)
    }
}

/// Zaps such a wand once, before anything is written or charged for it. One of wishing asks for its wish at once, or says that its Luck lost it that, and
/// any other is let go of again. Says whether it did something.
async fn guesses(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let able = !g.copy && !s.view.engulfed && s.view.prompt.is_none() && s.hero.form.is_none_or(Form::hands);
    let Some((id, letter)) = s.unproven().filter(|_| able).and_then(|i| Some((i.id, i.letter?))) else {
        return Ok(false);
    };
    let bridge = &mut g.state.found.bridge;
    (bridge.wand, bridge.letter) = (Some(id), Some(letter));
    let luck = Box::pin(unlucky(g)).await?;
    let bridge = &mut g.state.found.bridge;
    if !matches!(luck, Luck::Waits) {
        bridge.guessed.push(id);
    }
    if !matches!(luck, Luck::Serves) {
        (bridge.wand, bridge.letter) = (None, None);
        return Ok(matches!(luck, Luck::Waits));
    }
    g.keys(format!("z{letter}")).await?;
    let lost = |m: &String| m.contains("Unfortunately, nothing happens");
    let lost = g.state.view.messages.iter().any(lost);
    let asked = stock::asked(&g.state);
    tracing::info!(id, asked, lost, said = ?g.state.view.messages, text = %g.state.progress().summary, "a wand that may be the Castle's");
    if !asked && !lost {
        if g.state.view.prompt.is_some() {
            g.keys(r"\e").await?;
        }
        let bridge = &mut g.state.found.bridge;
        (bridge.wand, bridge.letter) = (None, None);
        return Ok(true);
    }
    let found = &mut g.state.found;
    (found.wished, found.charged) = (true, false);
    (found.bridge.dry, found.bridge.robbed) = (false, false);
    if lost {
        let count = g.state.luck();
        g.state.hero.favor.fell((count + 1).max(0));
        return Ok(true);
    }
    granted(g).await
}

/// Whether its first zap told that the wand is not the Castle's, which grants one wish as it lies in its chest (`mkobj.c`). A Healer's did nothing, in two
/// of her lives, and she zapped on for the wish till she was dead. What a soldier dropped may lie there as well. It takes the next of those that it found
/// there then, or looks again where it has no other.
async fn another(g: &mut Game) -> Result<bool, Halt> {
    let aims = g.state.view.prompt.as_deref().is_some_and(|p| p.contains("direction"));
    let empty = g.state.view.messages.iter().any(|m| m.contains("othing happens"));
    // One that lights, detects or makes something asks for nothing, and the game names it then.
    let known = g.state.mistakes();
    if !aims && !empty && !known {
        return Ok(false);
    }
    if aims {
        g.keys(r"\e").await?;
    }
    let pack = &g.state.pack;
    let held = |id: &u32| pack.find(|i| i.id == *id && !i.on()).is_some();
    let next = g.state.found.bridge.others.iter().copied().find(held);
    // One that found no other there wrests it after all, unless it is known for another or aimed: a Valkyrie took a wand of digging for the Castle's
    // after one of cold, wrested it and fell into the Valley, with no wish and no Bell.
    if next.is_none() && g.state.found.bridge.missed && !aims && !known {
        return Ok(false);
    }
    let found = &mut g.state.found;
    let was = found.bridge.wand;
    found.bridge.others.retain(|id| Some(*id) != next);
    (found.wished, found.bridge.wand) = (false, next);
    (found.charged, found.bridge.dry) = (false, false);
    if next.is_none() {
        found.bridge.missed = true;
        g.state.reached.remove(&Goal::Wand);
    }
    tracing::info!(?was, ?next, aims, known, said = ?g.state.view.messages, "it was not the Castle's wand");
    Ok(true)
}

/// So much bad Luck no die makes up for.
const LOST: i8 = -5;

impl State {
    /// Whether it wins the fight or gets out of it before it zaps for a wish: its Luck is bad by the one point that is over in some hundred turns, and
    /// somebody who can come to it leaves it no rest for them.
    pub fn fights_first(&self) -> bool {
        let comes = self.view.engulfed || self.foes_in(3).any(|m| !self.spare(m)) && self.met(3);
        let rests = self.view.prompt.is_none() && self.hero.hunger < Hunger::Weak;
        self.luck() == -1 && self.luck_mends().is_some() && comes && rests
    }
}

/// What its Luck does to the next wish.
enum Luck {
    Serves,
    /// It let some turns pass, for a point of it to come back.
    Waits,
    /// No zap grants anything.
    Bars,
}

/// Lets the turns pass that bad Luck of one point takes to be over, where it is calm. A zap of the wand does nothing where Luck and a die of five
/// from 0 make less than 0, for the charge that it takes (`zap.c` `zapnodir`), and what is granted comes cursed: of 71 heroes with the wand eight
/// had Luck below 0, six of them by one point.
async fn unlucky(g: &mut Game) -> Result<Luck, Halt> {
    const REST: i64 = 40;
    // A Tourist zapped with 68 of 103 HP and three about him, in life after life from one save, and more than half of those lost the wish.
    if g.state.fights_first() {
        let turn = g.state.hero.turn;
        match Box::pin(brawl::out(g)).await {
            // Where every copy of the fight is lost the wish is all that may help.
            Err(Halt::Stopped(_)) => return Ok(Luck::Serves),
            fought => fought?,
        }
        let passed = g.state.hero.turn > turn;
        tracing::info!(passed, foes = %g.state.about(), text = %g.state.progress().summary, "a fight before the wish, for its Luck");
        return Ok(if passed { Luck::Waits } else { Luck::Serves });
    }
    let s = &g.state;
    let luck = s.luck();
    let bars = luck <= LOST;
    let calm = !s.pressed(3) && !s.view.engulfed && s.view.prompt.is_none() && s.hero.hunger < Hunger::Weak;
    let Some(turns) = s.luck_mends().filter(|_| calm && (luck == -1 || bars)) else {
        return Ok(if bars { Luck::Bars } else { Luck::Serves });
    };
    let turn = s.hero.turn;
    let rest = Request::Rest {
        count: turns.clamp(1, REST) as u8,
        near: Some(3),
    };
    match g.play(rest).await {
        Err(Halt::Refused(_)) => {}
        rested => rested?,
    }
    Ok(match () {
        _ if g.state.hero.turn > turn => Luck::Waits,
        _ if bars => Luck::Bars,
        _ => Luck::Serves,
    })
}

/// Wrests the last wish from a wand with no charge left, which a zap does 1 time in 121 (`zap.c` `zappable`). It comes once, so copies zap for
/// it first, and the game goes on as the one that wrested it soonest. No copy is asked for the wish.
async fn wrest(g: &mut Game, wand: char) -> Result<(), Halt> {
    const MOST: i64 = 700;
    const COPIES: usize = 64;
    /// Four sets in five wrest it within as many turns.
    const ZAPS: usize = 3;
    /// The copies after which the letters in the dust begin again.
    const MOST_COPIES: usize = 4 * COPIES;
    let mut made = 0;
    let (begun, hp) = (g.state.hero.turn, g.state.hero.hp);
    while g.state.view.prompt.is_none() {
        // A Wizard with food in its pack gave its second wish up as it grew hungry.
        if loot::feed(g).await? {
            continue;
        }
        // Three in four gave it up as they fainted, a few turns before a god fed them, and went down without the Bell for want of the wish.
        if g.state.hero.hunger >= Hunger::Weak && loot::beg(g).await? {
            continue;
        }
        if g.state.hero.turn - begun > MOST {
            g.state.found.spent = true;
            break;
        }
        // On its name in the dust few strike it: a Samurai zapped once in two seconds there, for what stood about and never came.
        if g.state.pressed(2) && g.state.hero.hp < hp - g.state.hero.hp_max / 8 {
            // It is held on to, for later.
            return Ok(());
        }
        // Each letter in the dust is one die, and the hero's own zap uses a few. With the same copies again nearly all of their zaps came to dice
        // that had failed: heroes with an empty wand and nobody near made up to 50 sets.
        let set = g.copies_from(made % MOST_COPIES, COPIES, "the last wish", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                for _ in 0..ZAPS {
                    match c.keys(format!("z{wand}")).await {
                        Err(Halt::Refused(Refusal::Fishes)) => return Ok(c.brink.take()),
                        zapped => zapped?,
                    }
                }
                Ok(None)
            })
        });
        made += COPIES;
        let was = g.state.hero.polymorphed;
        let judge = |t: &Tried<Option<Step>>| match t.out {
            Ok(Some(_)) if !t.died() && !scribe::warps(was, &t.state) => Verdict::Worth(-t.state.hero.turn),
            _ => Verdict::Never,
        };
        let mut log = Vec::new();
        if let Some(best) = set.best(judge).await {
            log = best.log;
            log.extend(best.out.ok().flatten());
        }
        if log.is_empty() || !g.replay(log).await? {
            g.keys(format!("z{wand}")).await?;
        }
    }
    tracing::info!(
        turns = g.state.hero.turn - begun,
        spent = g.state.found.spent,
        "wrested the wand"
    );
    Ok(())
}
