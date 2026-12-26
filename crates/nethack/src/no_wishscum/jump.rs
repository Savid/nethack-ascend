//! The way back up past Medusa's level, for one that took the Castle before the Quest: by a scroll of teleportation that is cursed, or read
//! in confusion, which a scroll of confuse monster brings on whoever reads it in a monster's body (`read.c`). That takes it to any level
//! down to a little below where it stands (`teleport.c` `random_teleport_level`), and copies read it for one that takes it near the
//! Quest's portal. They tell of levels it has been on alone: where none comes to such a one, the game itself reads, and goes above hers
//! three times in five.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::live::shifted;
use super::{ink, loot, shape};
use crate::copies::{Tried, Verdict};
use crate::data::role::Role;
use crate::data::{Class, Kind};
use crate::geom::{Branch, Place, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::climb;
use crate::machine::Step;
use crate::moves::{put_on, walk};
use crate::play::{Game, Halt};
use crate::state::{Bless, Form, Item, State};
use crate::text::{Conditions, Load};

/// What a confused hero reads when it lands somewhere else than it asked for, before it goes.
pub const STRAYS: &str = "Oops...";
const SETS: usize = 3;
const COPIES: usize = 64;
/// The sets that look for a ring of teleport control: each has two of them, on the average.
const STEERS: usize = 4;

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

    /// Whether it has forgotten the spell it began with, which it did 20,000 turns into the game (`spell.c`): to cast one that is confuses nine
    /// in ten who try, for no paper and no ink.
    fn forgets(&self) -> bool {
        const KEEN: i64 = 20_000;
        let caster = [Role::Wizard, Role::Priest, Role::Healer, Role::Monk].contains(&self.hero.role);
        caster && self.hero.turn > KEEN && self.hero.form.is_none_or(Form::hands)
    }

    /// How many leaps it holds: a scroll of teleportation that is cursed is one, and so is a plain one with one of confuse monster.
    pub fn leaps_held(&self) -> u32 {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed);
        let plain = self.pack.count(Kind::SCR_TELEPORTATION) - cursed;
        cursed + plain.min(self.pack.count(Kind::SCR_CONFUSE_MONSTER))
    }

    /// Whether it keeps the leap that it has for the way down from the Book, which goes past two floors that no pick opens and all the mazes
    /// below: of 29 heroes with one six did the ritual within two minutes, and of 14 without two within ten.
    pub fn keeps_leap(&self) -> bool {
        let quests = self.quests() && !self.reached.contains(&Goal::Bell);
        !quests && !self.pack.relics().book && self.leaps_held() < 2
    }

    /// Whether it holds what takes it up.
    pub fn bears_up(&self) -> bool {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        cursed || self.pair().is_some()
    }

    /// Whether it can go straight to a level of the dungeon it is in, by its depth: with its last charge too.
    pub fn leaps(&self, depth: i16) -> bool {
        let near = self.in_branch(Branch::Gehennom) || self.in_branch(Branch::Doom);
        let bound = near && !self.pack.relics().amulet && depth != self.depth();
        // A worm reads as well as anybody (`read.c` `doread`), and puts no ring on.
        let steers = self.pack.wearing(Kind::RIN_TELEPORT_CONTROL);
        let hands = self.hero.form.is_none_or(Form::hands);
        let shown =
            (hands || steers) && self.view.prompt.is_none() && !self.view.engulfed && !self.hero.is(Conditions::BLIND);
        let steers = steers || self.pack.ring(Kind::RIN_TELEPORT_CONTROL);
        let tengu = self.chooses() && self.shifter().is_some();
        let tengu = tengu || self.hero.form == Some(Form::Tengu) || steers || self.molds_control();
        let alone = || self.forgets() && self.pack.holds(Kind::SCR_TELEPORTATION);
        // Where only a leap leads that its load keeps it from it goes on foot: a Samurai went up and down one stair 1,770 times, because from
        // below alone the level above seemed a leap away.
        // With the Book it tries again some turns later: what shut the leap may have been a foe, and nothing else is worth as much there.
        const AGAIN: i64 = 20;
        let lately = self
            .found
            .unleapt
            .is_some_and(|t| t <= self.hero.turn && self.hero.turn < t + AGAIN);
        let light = match self.pack.relics().book {
            true => !lately,
            false => self.found.heavy.is_none_or(|w| self.pack.weight() < w),
        };
        bound
            && light
            && shown
            && tengu
            && (self.obeyed().is_some() || self.pair().is_some() || alone() || self.unwritten().is_some())
    }

    /// Whether it may make a ring of teleport control of a spare one for its next leap.
    fn molds_control(&self) -> bool {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        let lacks = !self.pack.ring(Kind::RIN_TELEPORT_CONTROL) && self.hero.form != Some(Form::Tengu);
        cursed && lacks && self.shifter().is_some() && !self.junk_rings().is_empty()
    }

    /// The one scroll that takes a tengu there: a cursed one, or any while it is confused already. That passes before another body has it.
    fn obeyed(&self) -> Option<char> {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        self.jumper().filter(|_| cursed || self.hero.form == Some(Form::Tengu))
    }

    /// The most that it can carry as a tengu and read: that is small, and one that is overtaxed does nothing (`hack.c` `weight_cap`,
    /// `check_capacity`).
    fn reads_under(&self) -> u32 {
        self.carries_free() * 5 / 2 - 3
    }

    /// The most that it can carry as a tengu and go up a stair.
    pub fn climbs_under(&self) -> u32 {
        self.carries_free() * 3 / 2
    }

    /// What a tengu carries at no cost.
    fn carries_free(&self) -> u32 {
        let ability = |name: &str| {
            let (_, rest) = self.view.text.split_once(name)?;
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            digits.parse::<u32>().ok()
        };
        let whole = 25 * (ability("St:").unwrap_or(16).min(18) + ability("Co:").unwrap_or(14)) + 50;
        whole.min(1000) * 300 / 1450
    }

    /// The scroll of the pair that it lacks and can write.
    fn unwritten(&self) -> Option<Kind> {
        // The dearer first: where the ink does not do for that, the other is of no use.
        // One that is dazed still from the last pair needs no other to daze it.
        let kinds = [Kind::SCR_TELEPORTATION, Kind::SCR_CONFUSE_MONSTER];
        let dazed = self.forgets() || self.hero.form == Some(Form::Tengu) && self.hero.is(Conditions::CONFUSED);
        let lacks = || {
            kinds
                .into_iter()
                .take(if dazed { 1 } else { 2 })
                .filter(|k| !self.pack.holds(*k))
        };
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
    // With that ring on it comes to the portal's level itself, and has the ring for each leap after this one.
    let steers = g.state.molds_control() || g.state.pack.ring(Kind::RIN_TELEPORT_CONTROL);
    if let Some(to) = portal.map(i16::from).filter(|to| steers && g.state.leaps(*to))
        && leap(g, to).await?
    {
        return Ok(true);
    }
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

/// Sees in copies whether a scroll that it holds is cursed: no other leaves a level that nobody teleports on. Says whether one is.
pub async fn tell(g: &mut Game) -> Result<bool, Halt> {
    const FEW: usize = 8;
    let s = &g.state;
    let sure = |i: &Item| i.cursed() || ["uncursed", "blessed"].iter().any(|w| i.name.contains(w));
    let new = |i: &Item| i.kind == Kind::SCR_TELEPORTATION && !sure(i) && !s.found.plain.contains(&i.id);
    let Some((id, l)) = s.pack.find(new).and_then(|i| Some((i.id, i.letter?))) else {
        return Ok(false);
    };
    let from = s.hero.place;
    let set = g.copies(FEW, "a scroll", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            match c.keys(format!("r{l}")).await {
                Err(Halt::Refused(Refusal::Fishes)) => Ok(true),
                read => read.map(|()| c.state.hero.place != from),
            }
        })
    });
    let mut stays = false;
    let leaves = |t: &Tried<bool>| {
        stays |= matches!(t.out, Ok(false));
        if matches!(t.out, Ok(true)) {
            Verdict::Take
        } else {
            Verdict::Never
        }
    };
    let cursed = set.best(leaves).await.is_some();
    tracing::info!(scroll = %l, cursed, "what a scroll of teleportation does");
    if cursed {
        g.state.pack.learn(|i| {
            if i.id == id {
                i.bless = Bless::Cursed;
            }
        });
    } else if stays {
        g.state.found.plain.insert(id);
    }
    Ok(cursed)
}

/// Jumps down from the Valley by a scroll that is cursed. One in ten goes to one of the three levels below (`teleport.c`
/// `random_teleport_level`), and that is a level nobody has seen, where it knows all that lie above. Says whether it went.
pub async fn down(g: &mut Game) -> Result<bool, Halt> {
    /// Vlad's Tower stands 8 levels below it at the least, for one that has the say.
    const TOWER: i16 = 8;
    let s = &g.state;
    let castle = s.dungeon.special("castle").map_or(0, |p| p.level);
    let known = |level| s.dungeon.level(Place::new(Branch::Doom, level)).is_some();
    let knows = castle > 0 && (1..=castle).all(known);
    let free = s.view.prompt.is_none() && !s.view.engulfed && s.hero.form.is_none_or(Form::hands);
    // A tengu leaps down to Vlad's levels by the same scroll, once she sees again.
    let leaps = s.chooses() && s.shifter().is_some() && s.found.dived != Some(s.hero.place);
    if !knows || !free || leaps || g.copy || !s.at_special("valley") {
        return Ok(false);
    }
    let Some(l) = s.jumper() else { return tell(g).await };
    let (from, to) = (s.hero.place, s.depth() + TOWER);
    let mut best = None;
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "a jump", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                c.state.found.dares = true;
                match read(c, l, Some(to)).await {
                    Err(Halt::Refused(Refusal::Fishes)) => Ok(c.brink.take()),
                    read => read.map(|_| None),
                }
            })
        });
        // Copies never choose among levels that nobody has seen. The first that came to one is played, its last step undone, and the hero
        // takes that step itself, as into a hole. No copy tells how deep that level is or what is on it, none is weighed against another, and
        // no more are made because of where the first led.
        let judge = |t: &Tried<Option<Step>>| {
            let at = t.state.hero.place;
            match &t.out {
                Ok(Some(_)) => Verdict::Take,
                Ok(None) if !t.died() && at.branch == from.branch && at.level > from.level => Verdict::Take,
                _ => Verdict::Never,
            }
        };
        if set.better(&mut best, judge).await {
            break;
        }
    }
    let Some((_, best)) = best else { return Ok(false) };
    let mut log = best.log;
    log.extend(best.out.ok().flatten());
    g.state.found.dares = true;
    let went = g.replay(log).await;
    g.state.found.dares = false;
    went?;
    tracing::info!(copy = best.index, to = ?g.state.hero.place, hp = g.state.hero.hp, said = ?g.state.view.messages, text = %g.state.progress().summary, "a jump down from the Valley");
    Ok(g.state.hero.place != from)
}

/// What a teleport at will takes of a tengu's energy.
pub const WARP: i32 = 30;

/// Teleports to a square of its level that it knows, as a tengu, at will: 30 energy and one turn, whatever its own level (`teleport.c` `dotele`).
/// With the Amulet, or on a level of the Wizard's Tower, one try in three but makes its head spin. Nobody does so where a lord of demons is, or
/// where the level bars it. Says whether it came there.
pub async fn warp(g: &mut Game, to: Square) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if !shown || s.hero.form != Some(Form::Tengu) || s.energy() < WARP {
        return Ok(false);
    }
    let cursor = s.hero.at.cursor_to(to);
    g.keys(r"#teleport\r").await?;
    g.answer("Where do you want to be teleported", format!("@{cursor}."))
        .await?;
    Ok(g.state.hero.at == to)
}

/// What an arch-lich has to teleport with, the cheapest first: its own power, if it has that, its wand, and a scroll that is not cursed.
fn slips(s: &State) -> Vec<String> {
    let wand = s.pack.find(|i| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0);
    let scroll = s.pack.find(|i| i.kind == Kind::SCR_TELEPORTATION && !i.cursed());
    let scroll = scroll.filter(|_| !s.hero.is(Conditions(Conditions::CONFUSED.0 | Conditions::BLIND.0)));
    let power = (s.energy() >= WARP).then(|| r"#teleport\r".to_owned());
    power
        .into_iter()
        .chain(wand.and_then(|i| i.letter).map(|l| format!("z{l}.")))
        .chain(scroll.and_then(|i| i.letter).map(|l| format!("r{l}")))
        .collect()
}

/// Whether nobody teleports on this level but what covets a relic.
pub fn barred(s: &State) -> bool {
    let special = ["valley", "castle", "medusa", "wizard1", "wizard2", "wizard3"];
    let bottom = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    bottom || s.in_branch(Branch::Planes) || s.in_branch(Branch::Vlad) || special.iter().any(|n| s.at_special(n))
}

/// Whether it may teleport where the level bars that: what covets a relic does (`teleport.c` `noteleport_level`), as an arch-lich does the Book.
/// Only a lord of demons that is about keeps it from it.
pub fn blinks(s: &State) -> bool {
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    shown && s.hero.form == Some(Form::Lich) && !climb::hunted(s) && !slips(s).is_empty()
}

/// Teleports as an arch-lich, to `to` if it has the say. Says whether it stands elsewhere.
pub async fn blink(c: &mut Game, to: Square) -> Result<bool, Halt> {
    let at = c.state.hero.at;
    if !blinks(&c.state) {
        return Ok(false);
    }
    for keys in slips(&c.state) {
        let turn = c.state.hero.turn;
        c.keys(keys).await?;
        let cursor = at.cursor_to(to);
        c.answer("Where do you want to be teleported", format!("@{cursor}."))
            .await?;
        if c.state.hero.at != at || c.state.hero.turn > turn {
            break;
        }
    }
    let went = c.state.hero.at != at;
    c.state.found.blinks += u32::from(went && barred(&c.state));
    c.state.found.slips |= went;
    Ok(went)
}

/// Teleports as an arch-lich ([`blink`]) till it stands where it is `good`, by `to`: the game goes on as a copy that came there, whether it has the
/// say or not. One that `climbs` walks on to the stairs up there and takes them. Says whether it did.
pub async fn land(
    g: &mut Game,
    to: Square,
    good: impl Fn(&State) -> bool + Copy + Send + Sync + 'static,
    climbs: bool,
) -> Result<bool, Halt> {
    const SETS: usize = 3;
    const COPIES: usize = 128;
    /// How often a copy tries, as long as what it teleports by lasts.
    const TRIES: usize = 4;
    let s = &g.state;
    let (place, turn, amulet) = (s.hero.place, s.hero.turn, s.pack.relics().amulet);
    let vain = s.found.grounded.is_some_and(|(p, t)| p == place && turn < t);
    // Copies that all stood where they were had no such power, nor a wand or a scroll.
    if g.copy || vain || s.found.rooted && slips(s).len() < 2 || good(s) && !climbs || !blinks(s) {
        return Ok(false);
    }
    let (mut ends, mut best, mut moved) = (BTreeMap::new(), None, false);
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "a teleport", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                c.state.found.slips = false;
                shifted(c, i).await?;
                for _ in 0..TRIES {
                    if good(&c.state) || !blink(c, to).await? && !blinks(&c.state) {
                        break;
                    }
                }
                if climbs && good(&c.state) {
                    walk(c, to, "the stairs up").await?;
                    c.keys("<").await?;
                }
                Ok(())
            })
        });
        let judge = |t: &Tried<()>| {
            let s = &t.state;
            moved |= s.found.slips;
            let there = if climbs { s.hero.place != place } else { good(s) };
            let end = match t.out {
                _ if t.died() => "died",
                _ if there => "there",
                Ok(()) => "elsewhere",
                Err(_) => "stopped",
            };
            *ends.entry(end).or_insert(0u32) += 1;
            if there && !t.died() && s.pack.relics().amulet == amulet {
                Verdict::Worth(i64::from(s.hero.hp) - 10 * s.foes_in(1).count() as i64)
            } else {
                Verdict::Never
            }
        };
        if set.better(&mut best, judge).await || best.is_some() || !moved {
            break;
        }
    }
    let went = best.is_some();
    g.state.found.rooted = !moved;
    if let Some((_, best)) = best {
        let count = best.state.found.blinks;
        g.replay(best.log).await?;
        g.state.found.blinks = count;
    } else {
        g.state.found.grounded = Some((place, turn + 40));
    }
    tracing::info!(went, blinks = g.state.found.blinks, ?ends, turns = g.state.hero.turn - turn, at = ?g.state.hero.at, foes = %g.state.about(), text = %g.state.progress().summary, "a lich's teleport");
    Ok(went)
}

/// Makes a tengu of a copy with a pack that is light enough for one to read, or to go up a stair with the Amulet. Says whether it is.
pub async fn light(c: &mut Game, climbs: bool) -> Result<bool, Halt> {
    if c.state.hero.form != Some(Form::Tengu) {
        let most = c.state.reads_under();
        // What cures it first makes something else of it.
        let turned = (climbs || loot::slim(c, most).await?) && shape::turn(c, Form::Tengu).await?;
        if !turned || c.state.hero.form != Some(Form::Tengu) {
            return Ok(false);
        }
    }
    // A bag that nobody looked into weighs more than it seems, and the load it shows is what counts.
    while c.state.hero.load >= if climbs { Load::Stressed } else { Load::Overtaxed } {
        let had = c.state.pack.weight();
        let lighter = had > 0
            && if climbs {
                loot::cast(c).await?
            } else {
                loot::slim(c, had - 1).await?
            };
        if !lighter {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Goes straight to a level of the dungeon it is in, by its depth: a tengu says where a level teleport takes it, and is heard one time in
/// five while it is confused (`teleport.c` `level_tele`). It takes a charge for the body, and a scroll of teleportation that is cursed or
/// one of confuse monster beside it, which it writes if it lacks them. Copies do all of that first: of 44 heroes that changed before a copy had
/// read, 6 leapt, and the rest had lost the charge, and most of them their lives in a body of 25 HP. Says whether it went.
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
    let (from, below) = (g.state.depth(), g.state.in_gehennom());
    // A zap makes a ring of teleport control of a spare one 1 time in 28, and whoever has it on goes in the body that it is in, with all that
    // it carries. A copy learns that it is that ring as the scroll asks where to. A tengu has 25 HP, and most copies died in it or could not
    // read under their load.
    let rings = if g.state.molds_control() {
        g.state.junk_rings()
    } else {
        Vec::new()
    };
    let steers = g.state.pack.ring(Kind::RIN_TELEPORT_CONTROL);
    let rounds = if rings.is_empty() { 1 } else { STEERS + 1 };
    let mut best = None;
    let strays = |s: &State| s.view.messages.iter().any(|m| m.contains(STRAYS));
    let (mut last, mut lifts, mut sags) = (String::new(), false, false);
    let mut held: Vec<String> = Vec::new();
    let had = g.state.pack.count(Kind::SCR_TELEPORTATION);
    let mut plain = false;
    let mut duds = 0;
    let mut ends: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for n in 0..rounds {
        let rings = if n + 1 == rounds { Vec::new() } else { rings.clone() };
        let set = g.copies_from(n * COPIES, COPIES, "a leap", move |i, c| {
            let rings = rings.clone();
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                let ready = match rings.get(i % rings.len().max(1)) {
                    Some(ring) => shape::remold(c, *ring).await?,
                    None if steers => put_on(c, Kind::RIN_TELEPORT_CONTROL).await.map(|()| true)?,
                    None => light(c, false).await?,
                };
                if !ready {
                    return Ok((false, None));
                }
                for _ in 0..3 {
                    if c.state.obeyed().is_none() && c.state.pair().is_none() && c.state.forgets() {
                        c.keys(r"Za\e").await?;
                    }
                }
                // It may have come to its senses meanwhile.
                let one = c.state.obeyed().map(|l| vec![l]);
                for l in one.or(c.state.pair().map(Vec::from)).unwrap_or_default() {
                    match read(c, l, Some(depth)).await {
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
        let judge = |t: &Tried<(bool, Option<Step>)>| match t.out {
            Ok((true, Some(_))) => Verdict::Take,
            Ok((true, None)) if t.state.depth() != from && !strays(&t.state) => Verdict::Take,
            _ => {
                let out = match &t.out {
                    Ok((asked, _)) => format!("{asked}"),
                    Err(halt) => format!("{halt}").chars().take(50).collect(),
                };
                let h = &t.state.hero;
                *ends
                    .entry(format!(
                        "{out} {:?} {:?} died {} near {}",
                        h.form,
                        h.load,
                        t.died(),
                        t.state.pressed(1)
                    ))
                    .or_default() += 1;
                // Read, it left them where they were.
                let read = t.state.pack.count(Kind::SCR_TELEPORTATION) < had;
                plain |= matches!(t.out, Ok((false, None))) && read && t.state.depth() == from;
                duds += usize::from(t.state.view.messages.iter().any(|m| m.contains("othing happens")));
                let tengu = t.state.hero.form == Some(Form::Tengu);
                lifts |= tengu && t.state.hero.load < Load::Overtaxed;
                if tengu && t.state.hero.load >= Load::Overtaxed && !sags {
                    sags = true;
                    let items = t.state.pack.items.iter().filter(|i| i.weight() > 9);
                    held = items.map(|i| format!("{} {}", i.name, i.weight())).collect();
                }
                last = format!("{:?} {:?} {:?}", t.out, t.state.view.answered, t.state.view.messages);
                Verdict::Never
            }
        };
        best = set.best(judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some(best) = best else {
        let weight = g.state.pack.weight();
        // One that struck it out of that body says nothing of its load.
        if !lifts && sags {
            g.state.found.heavy = Some(weight);
        }
        g.state.found.unleapt = Some(g.state.hero.turn);
        // Its wand has less than it counted: an Archeologist set out for the same leap again and again, and every copy's zap came to nothing.
        if duds > COPIES / 2 {
            g.state.pack.learn(|i| {
                if i.kind == Kind::WAN_POLYMORPH && i.spe > 0 {
                    i.spe = 0;
                }
            });
        }
        // No scroll that is cursed does that but to one that is confused already.
        if plain && !g.state.hero.is(Conditions::ASTRAY) {
            g.state.pack.learn(|i| {
                if i.is(Kind::SCR_TELEPORTATION, Bless::Cursed) {
                    i.bless = Bless::Uncursed;
                }
            });
            g.state.found.unleapt = None;
        }
        tracing::info!(depth, ?ends, plain, ?held, last, lifts, weight, most = g.state.reads_under(), text = %g.state.progress().summary, "no copy leapt");
        return Ok(false);
    };
    let ring = best.state.pack.find(|i| i.kind == Kind::RIN_TELEPORT_CONTROL && i.on());
    let ring = ring.and_then(|i| i.letter);
    let mut log = best.log;
    log.extend(best.out.ok().and_then(|(_, last)| last));
    g.replay(log).await?;
    g.state.pack.learn(|i| {
        if i.letter == ring && i.on() && i.kind.class() == Class::Ring {
            i.kind = Kind::RIN_TELEPORT_CONTROL;
        }
    });
    let went = g.state.depth() != from;
    // Before the ritual none goes deeper than the vibrating square's level.
    if went && below && g.state.in_gehennom() && g.state.depth() < depth && !g.state.invoked() {
        let here = g.state.hero.place;
        Arc::make_mut(&mut g.state.dungeon).deepest(here);
    }
    tracing::info!(depth, from, to = g.state.depth(), hp = g.state.hero.hp, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, "a leap");
    // A tengu has some 25 HP, and the liches that want the Book land beside it.
    if went && g.state.pack.relics().book && g.state.hero.form == Some(Form::Tengu) {
        shape::turn(g, Form::Vampire).await?;
    }
    Ok(went)
}
