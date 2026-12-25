//! The way back up past Medusa's level, for one that took the Castle before the Quest: by a scroll of teleportation that is cursed, or read
//! in confusion, which a scroll of confuse monster brings on whoever reads it in a monster's body (`read.c`). That takes it to any level
//! down to a little below where it stands (`teleport.c` `random_teleport_level`), and copies read it for one that takes it near the
//! Quest's portal. They tell of levels it has been on alone: where none comes to such a one, the game itself reads, and goes above hers
//! three times in five.

use super::live::shifted;
use super::{ink, shape};
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::Branch;
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::machine::Step;
use crate::play::{Game, Halt};
use crate::state::{Bless, Form, State};
use crate::text::Conditions;

/// What a confused hero reads when it lands somewhere else than it asked for, before it goes.
pub const STRAYS: &str = "Oops...";
const SETS: usize = 3;
const COPIES: usize = 64;

impl State {
    /// Whether Medusa's level lies between it and the Bell. One that has had the wand strands on that level itself: a Monk whose jump
    /// ended there stood on it for the rest of the game.
    pub fn strands(&self) -> bool {
        let isle = || self.reached.contains(&Goal::Wand) && self.level().is_some_and(|l| l.isles());
        !self.reached.contains(&Goal::Bell) && self.in_branch(Branch::Doom) && (self.past_medusa() || isle())
    }

    pub fn jumper(&self) -> Option<char> {
        let dazed = self.hero.is(Conditions::CONFUSED);
        let jumps = |i: &crate::state::Item| {
            i.is(Kind::SCR_TELEPORTATION, Bless::Cursed) || dazed && i.kind == Kind::SCR_TELEPORTATION
        };
        self.pack.find(jumps).and_then(|i| i.letter)
    }

    /// The scroll that confuses it in another body, and the plain one that it reads then.
    fn pair(&self) -> Option<[char; 2]> {
        let letter = |kind| self.pack.find(|i| i.kind == kind).and_then(|i| i.letter);
        Some([letter(Kind::SCR_CONFUSE_MONSTER)?, letter(Kind::SCR_TELEPORTATION)?])
    }

    /// Whether it holds what takes it up.
    pub fn bears_up(&self) -> bool {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        cursed || self.pair().is_some()
    }

    /// Whether it can go straight to a level of the dungeon it is in, by its depth.
    pub fn leaps(&self, depth: i16) -> bool {
        let near = self.in_branch(Branch::Gehennom) || self.in_branch(Branch::Doom);
        let bound = near && !self.pack.relics().amulet && depth != self.depth();
        let shown = self.view.prompt.is_none() && !self.view.engulfed && !self.hero.is(Conditions::BLIND);
        let bodies = self.pack.charges(Kind::WAN_POLYMORPH);
        let tengu =
            self.hero.form == Some(Form::Tengu) || self.chooses() && (bodies > 1 || bodies > 0 && self.charges());
        bound && shown && tengu && (self.jumper().is_some() || self.pair().is_some() || self.unwritten().is_some())
    }

    /// The scroll of the pair that it lacks and can write.
    fn unwritten(&self) -> Option<Kind> {
        // The dearer first: where the ink does not do for that, the other is of no use.
        let kinds = [Kind::SCR_TELEPORTATION, Kind::SCR_CONFUSE_MONSTER];
        let lacks = || kinds.into_iter().filter(|k| !self.pack.holds(*k));
        let next = lacks().next()?;
        (self.blanks() as usize >= lacks().count() && self.writes(next)).then_some(next)
    }

    /// Whether it goes up again now: once all that is left in the wand is the wish to be wrested. That takes some 120 zaps, and heroes died
    /// at them in the Castle's tower with the scrolls for the way out unread.
    pub fn jumps(&self) -> bool {
        let granted = self.reached.contains(&Goal::Wand) && self.found.wished && !self.recharges();
        let body = self.hero.form.is_some_and(Form::hands) || self.hero.form.is_none() && self.shifter().is_some();
        let pair = body && (self.pair().is_some() || self.unwritten().is_some());
        self.strands() && (self.grown_up() || granted) && (self.jumper().is_some() || pair)
    }
}

/// Writes what it lacks of the two scrolls that take it up together. Says whether it wrote one.
pub async fn write(g: &mut Game) -> Result<bool, Halt> {
    match g.state.unwritten() {
        Some(kind) if g.state.strands() && g.state.jumper().is_none() => ink::write(g, kind).await,
        _ => Ok(false),
    }
}

/// Reads one of them, and goes where it wants to if it has the say: a Rogue who had learned that by what he ate read four in vain.
async fn read(g: &mut Game, l: char, to: Option<i16>) -> Result<(), Halt> {
    /// Above Medusa's level in every game, and no higher than the Quest's portal ever is (`dungeon.lua`).
    const ABOVE: i16 = 11;
    g.keys(format!("r{l}")).await?;
    g.answer("To what level", format!(r"{}\r", to.unwrap_or(ABOVE)))
        .await
        .map(|_| ())
}

/// Jumps, and stays where that takes it. Says whether it read.
pub async fn up(g: &mut Game) -> Result<bool, Halt> {
    let blind = g.state.hero.is(Conditions::BLIND);
    if blind || !g.state.jumps() {
        return Ok(false);
    }
    if write(g).await? {
        return Ok(true);
    }
    let reads = match (g.state.jumper(), g.state.pair()) {
        (Some(l), _) => vec![l],
        (None, Some(_)) if g.state.hero.form.is_none() => return shape::turn(g, Form::Lich).await,
        (None, Some(pair)) => pair.to_vec(),
        (None, None) => return Ok(false),
    };
    let portal = g.state.dungeon.way_into(Branch::Quest).map(|(from, _)| from.level);
    let from = g.state.hero.place;
    // Each level that it has to go up costs more than one down, which it digs through.
    let judge = |t: &Tried<()>| {
        let (to, portal) = (t.state.hero.place, portal.unwrap_or_default());
        match i64::from(to.level) - i64::from(portal) {
            _ if t.out.is_err() || t.died() || to.branch != Branch::Doom || to == from || t.state.past_medusa() => {
                Verdict::Never
            }
            0 => Verdict::Take,
            n if n > 0 => Verdict::Worth(-3 * n),
            n => Verdict::Worth(n),
        }
    };
    let mut best = None;
    for n in 0..if portal.is_some() { SETS } else { 0 } {
        let reads = reads.clone();
        let set = g.copies_from(n * COPIES, COPIES, "a jump", move |i, c| {
            let reads = reads.clone();
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                for l in reads {
                    read(c, l, portal.map(i16::from)).await?;
                }
                Ok(())
            })
        });
        if set.better(&mut best, judge).await {
            break;
        }
    }
    let told = best.is_some();
    match best {
        Some((_, best)) => {
            g.replay(best.log).await?;
        }
        // Once confused it has a scroll that takes it up by itself.
        None => read(g, reads[0], portal.map(i16::from)).await?,
    }
    tracing::info!(told, ?portal, from = from.level, to = g.state.hero.place.level, text = %g.state.progress().summary, said = ?g.state.view.messages, "a jump past Medusa's level");
    Ok(true)
}

/// Goes straight to a level of the dungeon it is in, by its depth: a tengu says where a level teleport takes it, and is heard one time in
/// five while it is confused (`teleport.c` `level_tele`). It takes a charge for the body, and a scroll of teleportation that is cursed or
/// one of confuse monster beside it, which it writes if it lacks them. Says whether it went.
pub async fn leap(g: &mut Game, depth: i16) -> Result<bool, Halt> {
    if !g.state.leaps(depth) {
        return Ok(false);
    }
    while g.state.jumper().is_none()
        && let Some(kind) = g.state.unwritten()
    {
        if !ink::write(g, kind).await? {
            return Ok(false);
        }
    }
    let reads = match (g.state.jumper(), g.state.pair()) {
        (Some(l), _) => vec![l],
        (None, Some(pair)) => pair.to_vec(),
        (None, None) => return Ok(false),
    };
    if g.state.hero.form != Some(Form::Tengu) && !shape::turn(g, Form::Tengu).await? {
        return Ok(false);
    }
    let from = g.state.depth();
    let set = g.copies(COPIES, "a leap", move |i, c| {
        let reads = reads.clone();
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            for l in reads {
                match read(c, l, Some(depth)).await {
                    Err(Halt::Refused(Refusal::Fishes)) => return Ok(c.brink.take()),
                    went => went?,
                }
            }
            Ok(None)
        })
    });
    let judge = |t: &Tried<Option<Step>>| match &t.out {
        Ok(Some(_)) => Verdict::Take,
        Ok(None) if t.state.depth() != from && !t.state.view.messages.iter().any(|m| m.contains(STRAYS)) => {
            Verdict::Take
        }
        _ => Verdict::Never,
    };
    let Some(best) = set.best(judge).await else {
        tracing::info!(depth, "no copy leapt");
        return Ok(false);
    };
    let mut log = best.log;
    log.extend(best.out.ok().flatten());
    g.replay(log).await?;
    let went = g.state.depth() != from;
    tracing::info!(depth, from, to = g.state.depth(), hp = g.state.hero.hp, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a leap");
    Ok(went)
}
