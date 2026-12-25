//! The way back up past Medusa's level, for one that took the Castle before the Quest: by a scroll of teleportation that is cursed, or read
//! in confusion, which a scroll of confuse monster brings on whoever reads it in a monster's body (`read.c`). That takes it to any level
//! down to a little below where it stands (`teleport.c` `random_teleport_level`), and copies read it for one that takes it near the
//! Quest's portal. They tell of levels it has been on alone: where none comes to such a one, the game itself reads, and goes above hers
//! three times in five.

use std::sync::Arc;

use super::live::shifted;
use super::{ink, loot, shape};
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::{Branch, Place, Spot};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::machine::Step;
use crate::play::{Game, Halt};
use crate::state::{Bless, Form, State};
use crate::text::{Conditions, Load};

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

    /// The depth that it leaps to in the Quest, over the levels between its leader and its nemesis, and back over them with the Bell. Its price
    /// is a charge and a written pair of scrolls or a cursed one: two of those are for the way from Vlad's Tower and the Wizard's.
    pub fn vaults(&self) -> Option<i16> {
        // No Quest has more than seven levels, and one that names a deeper one comes to the last (`dungeon.c` `get_level`).
        const LAST: u8 = 9;
        const NEAR: u8 = 2;
        const AGAIN: i64 = 300;
        let place = self.hero.place;
        let quest = &self.legs.quest;
        let (home, admitted) = (self.homeward(), quest.admitted);
        let goal = self.dungeon.bottom(Branch::Quest);
        let to = match home {
            true if place.level > 1 + NEAR => 1,
            // What it cannot carry it lays down on the first level, and comes by there again.
            false if admitted && place.level == 1 => goal.map_or(LAST, |p| p.level),
            _ => return None,
        };
        let shut = quest.grounded.is_some_and(|t| self.hero.turn < t + AGAIN);
        // One for that body, one for the nemesis if he is still to be met, one to leap out again and one to spare. Who leapt in and cannot
        // leap out has to look for the stairs up of levels it never saw: Wizards did that for minutes.
        let above = self.dungeon.level(Place::new(Branch::Quest, place.level - 1)).is_some();
        let price = if home { 1 + u32::from(above) } else { 4 };
        let paid = self.pack.charges(Kind::WAN_POLYMORPH) >= price || self.hero.form == Some(Form::Tengu);
        // On its way out it lays its mail down for good.
        const SPARE: u32 = 150;
        let light = !home || self.pack.weight() <= self.reads_under() + SPARE;
        let calm = !self.pressed(1) && !self.hero.below(50);
        let due = self.in_branch(Branch::Quest)
            && !shut
            && paid
            && light
            && calm
            && self.leaps_left() >= if home { 1 } else { 2 };
        due.then(|| self.dungeon.depth(Place::new(Branch::Quest, to)))
    }

    /// Whether it holds what it takes to leap back out of the Quest.
    pub(super) fn bears_back(&self) -> bool {
        self.leaps_left() > 0
    }

    /// How often it can leap: by each cursed scroll beyond the two that its later leaps take, and by each pair of the others.
    fn leaps_left(&self) -> u32 {
        let plain = |kind| self.pack.sum(|i| i.kind == kind && !i.cursed());
        let pairs = plain(Kind::SCR_CONFUSE_MONSTER).min(plain(Kind::SCR_TELEPORTATION));
        self.spare_scrolls() + pairs
    }

    fn spare_scrolls(&self) -> u32 {
        const LATER: u32 = 2;
        self.pack
            .count_of(Kind::SCR_TELEPORTATION, Bless::Cursed)
            .saturating_sub(LATER)
    }

    /// The scroll that confuses it in another body, and the plain one that it reads then.
    fn pair(&self) -> Option<[char; 2]> {
        let letter = |kind| self.pack.find(|i| i.kind == kind && !i.cursed()).and_then(|i| i.letter);
        Some([letter(Kind::SCR_CONFUSE_MONSTER)?, letter(Kind::SCR_TELEPORTATION)?])
    }

    /// Whether it holds what takes it up.
    pub fn bears_up(&self) -> bool {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        cursed || self.pair().is_some()
    }

    /// Whether it can go straight to a level of the dungeon it is in, by its depth: with its last charge too.
    pub fn leaps(&self, depth: i16) -> bool {
        let near = self.in_branch(Branch::Gehennom) || self.in_branch(Branch::Doom) || self.in_branch(Branch::Quest);
        let bound = near && !self.pack.relics().amulet && depth != self.depth();
        let shown = self.view.prompt.is_none() && !self.view.engulfed && !self.hero.is(Conditions::BLIND);
        let tengu = self.hero.form == Some(Form::Tengu) || self.chooses() && self.shifter().is_some();
        bound && shown && tengu && (self.obeyed().is_some() || self.pair().is_some() || self.unwritten().is_some())
    }

    /// The one scroll that takes a tengu there: a cursed one, or any while it is confused already. That passes before another body has it.
    fn obeyed(&self) -> Option<char> {
        // In the Quest it reads none that a later leap takes.
        let kept = self.in_branch(Branch::Quest) && self.spare_scrolls() == 0 && !self.hero.is(Conditions::CONFUSED);
        if kept {
            return None;
        }
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        self.jumper().filter(|_| cursed || self.hero.form == Some(Form::Tengu))
    }

    /// The most that it can carry as a tengu and read: that is small, and one that is overtaxed does nothing (`hack.c` `weight_cap`,
    /// `check_capacity`).
    fn reads_under(&self) -> u32 {
        let ability = |name: &str| {
            let (_, rest) = self.view.text.split_once(name)?;
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u32>().ok()
        };
        let whole = 25 * (ability("St:").unwrap_or(16).min(18) + ability("Co:").unwrap_or(14)) + 50;
        whole.min(1000) * 300 / 1450 * 5 / 2 - 3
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

const ASKS: &str = "To what level";

/// Reads one of them, and goes where it wants to if it has the say: a Rogue who had learned that by what he ate read four in vain. Says
/// whether it had.
async fn read(g: &mut Game, l: char, to: Option<i16>) -> Result<bool, Halt> {
    /// Above Medusa's level in every game, and no higher than the Quest's portal ever is (`dungeon.lua`).
    const ABOVE: i16 = 11;
    g.keys(format!("r{l}")).await?;
    // It asks what to call one that nobody knows by its look, and took the next scroll's letter for that name.
    if g.state.view.prompt.as_deref().is_some_and(|p| !p.contains(ASKS)) {
        g.keys(r"\e").await?;
    }
    g.answer(ASKS, format!(r"{}\r", to.unwrap_or(ABOVE))).await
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
        None => {
            read(g, reads[0], portal.map(i16::from)).await?;
        }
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
    while g.state.obeyed().is_none()
        && let Some(kind) = g.state.unwritten()
    {
        if !ink::write(g, kind).await? {
            return Ok(false);
        }
    }
    let tengu = |s: &State| s.hero.form == Some(Form::Tengu);
    // In the Quest copies see first whether it can: what it throws off for this is lost.
    let quest = g.state.in_branch(Branch::Quest);
    let most = g.state.reads_under();
    if !quest && !tengu(&g.state) {
        if !loot::slim(g, most).await? {
            tracing::info!(most, weight = g.state.pack.weight(), "too much for a tengu");
            return Ok(false);
        }
        // What cures it first makes something else of it.
        let turned = shape::turn(g, Form::Tengu).await?;
        if !turned || !tengu(&g.state) {
            tracing::info!(turned, form = ?g.state.hero.form, weight = g.state.pack.weight(), said = ?g.state.view.messages, "no tengu");
            return Ok(turned);
        }
    }
    // A bag that nobody looked into weighs more than it seems, and the load it shows is what counts.
    while g.state.hero.load >= Load::Overtaxed {
        let had = g.state.pack.weight();
        if had == 0 || !loot::slim(g, had - 1).await? {
            tracing::info!(had, load = ?g.state.hero.load, "too much for a tengu still");
            return Ok(false);
        }
    }
    let (from, below) = (g.state.depth(), g.state.in_gehennom());
    // The Quest's levels are asked for by their numbers on the status line (`teleport.c` `level_tele`).
    let name = if quest {
        depth - g.state.dungeon.depth(Place::new(Branch::Quest, 1)) + 1
    } else {
        depth
    };
    let weight = g.state.pack.weight();
    let start = Spot {
        place: g.state.hero.place,
        at: g.state.hero.at,
    };
    let set = g.copies(COPIES, "a leap", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if quest && !tengu(&c.state) {
                if !loot::slim(c, most).await? || !shape::turn(c, Form::Tengu).await? {
                    return Ok((false, None));
                }
                // A xorn is stronger than the hero in it.
                let most = c.state.reads_under();
                if !loot::slim(c, most).await? {
                    return Ok((false, None));
                }
            }
            // It may have come to its senses meanwhile.
            let one = c.state.obeyed().map(|l| vec![l]);
            for l in one.or(c.state.pair().map(Vec::from)).unwrap_or_default() {
                match read(c, l, Some(name)).await {
                    // One that was beaten out of that body on the way has no say.
                    Err(Halt::Refused(Refusal::Fishes))
                        if c.state.view.prompt.as_deref().is_some_and(|p| p.contains(ASKS)) =>
                    {
                        return Ok((true, c.brink.take()));
                    }
                    asked => {
                        if asked? {
                            return Ok((true, None));
                        }
                    }
                }
            }
            Ok((false, None))
        })
    });
    let strays = |s: &State| s.view.messages.iter().any(|m| m.contains(STRAYS));
    let mut last = String::new();
    let judge = |t: &Tried<(bool, Option<Step>)>| match t.out {
        Ok((true, Some(_))) => Verdict::Take,
        Ok((true, None)) if t.state.depth() != from && !strays(&t.state) => Verdict::Take,
        _ => {
            last = format!("{:?} {:?} {:?}", t.out, t.state.view.answered, t.state.view.messages);
            Verdict::Never
        }
    };
    let Some(best) = set.best(judge).await else {
        let h = &g.state.hero;
        tracing::info!(depth, last, load = ?h.load, weight = g.state.pack.weight(), most = g.state.reads_under(), view = %g.state.view.text, "no copy leapt");
        return Ok(false);
    };
    let mut log = best.log;
    log.extend(best.out.ok().and_then(|(_, last)| last));
    g.replay(log).await?;
    let went = g.state.depth() != from;
    // Before the ritual none goes deeper than the vibrating square's level.
    if went && below && g.state.in_gehennom() && g.state.depth() < depth && !g.state.invoked() {
        let here = g.state.hero.place;
        Arc::make_mut(&mut g.state.dungeon).deepest(here);
    }
    if went && quest {
        g.state.sheds_armor();
        if start.place.level == 1 && g.state.pack.weight() + 20 < weight {
            g.state.legs.quest.pile = Some(start.at);
        }
    }
    if went && quest && g.state.in_branch(Branch::Quest) && g.state.depth() > from {
        let (here, goal) = (g.state.hero.place, format!("{}-goal", g.state.hero.role.code()));
        Arc::make_mut(&mut g.state.dungeon).names(here, &goal);
    }
    tracing::info!(depth, from, to = g.state.depth(), hp = g.state.hero.hp, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a leap");
    Ok(went)
}
