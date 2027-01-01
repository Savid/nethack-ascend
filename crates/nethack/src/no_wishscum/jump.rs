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
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, Place, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::legs::{climb, sanctum};
use crate::machine::Step;
use crate::map::Level;
use crate::moves::{put_on, take_out, walk};
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Artifact, Bless, Form, Item, Prop, State};
use crate::text::{Conditions, Load};

/// What a confused hero reads when it lands somewhere else than it asked for, before it goes.
pub const STRAYS: &str = "Oops...";
const SETS: usize = 3;
const COPIES: usize = 64;
/// The sets that look for a ring of teleport control: each has two of them, on the average.
const STEERS: usize = 4;
/// What a copy eats or drinks at the most to turn its head.
const BITES: usize = 6;

impl Item {
    /// Whether it is the Orb of Fate.
    pub(super) fn leaps(&self) -> bool {
        self.artifact == Some(Artifact::Quest) && self.name.contains("Orb of Fate")
    }

    /// Whether an arch-lich can teleport by it on the Astral Plane: a scroll that is not cursed, or a wand. An empty one has a last charge one
    /// time in 121, and copies find it (`zap.c` `zappable`).
    pub(super) fn blinks(&self) -> bool {
        let scroll = self.kind == Kind::SCR_TELEPORTATION && !self.cursed();
        scroll || self.kind == Kind::WAN_TELEPORTATION && self.spe >= 0
    }
}

impl State {
    /// Whether Medusa's level lies between it and the Bell. One that has had the wand strands on that level itself: a Monk whose jump
    /// ended there stood on it for the rest of the game.
    pub fn strands(&self) -> bool {
        let isle = || self.reached.contains(&Goal::Wand) && self.level().is_some_and(|l| l.isles());
        !self.reached.contains(&Goal::Bell) && self.in_branch(Branch::Doom) && (self.past_medusa() || isle())
    }

    /// Whether it does not use up the last thing it has to teleport by, as that is for the Astral Plane: of 20 heroes there the 12 with one won within
    /// 70 seconds on the average, and the 8 without in 493, or not at all. Without a body of its own choosing it may need it to come out of
    /// Gehennom.
    fn hoards_blink(&self) -> bool {
        self.wants_blink() && (!self.in_gehennom() || self.morphs())
    }

    fn wants_blink(&self) -> bool {
        self.ruleset.finds_gear && self.pack.relics().amulet && !self.at_special("astral")
    }

    /// Whether it has anything to teleport by there.
    pub fn transports(&self) -> bool {
        self.found.power == Some(true) || self.pack.sum(Item::blinks) > 0
    }

    /// The scroll of teleportation that it can read for a hop on the way up, as its wand does: any but the last, which is for the Astral Plane. With the
    /// Amulet none of them leaves the level any more, and two in three still take it across.
    pub fn hopper(&self) -> Option<char> {
        let hops = |i: &Item| i.kind == Kind::SCR_TELEPORTATION && !i.cursed() && !i.name.contains("unpaid");
        let sees = !self.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        let spare = self.ruleset.finds_gear && self.pack.relics().amulet && self.pack.sum(hops) > 1;
        self.pack
            .items
            .iter()
            .find(|i| hops(i))
            .filter(|_| spare && sees)?
            .letter
    }

    /// Whether it has one wand for that and no more, which scrolls don't stand in for: a Rogue wrested his on Dlvl 37 with a scroll in hand, and that was
    /// washed blank on the Plane of Water.
    pub fn saves_wand(&self) -> bool {
        let wand = |i: &Item| i.kind == Kind::WAN_TELEPORTATION && i.blinks();
        self.hoards_blink() && self.pack.sum(wand) == 1
    }

    /// Whether what it has is that last one.
    pub fn saves_blink(&self) -> bool {
        self.hoards_blink() && self.pack.sum(Item::blinks) == 1
    }

    /// What it counts to have none left of those that it had at `from`, beside a fight's thousand for all its HP. An empty wand that is dust is a
    /// loss too, and one that its last charge was zapped from is none.
    pub fn blinks_lost(&self, from: &State) -> i64 {
        let has = |s: &State| s.pack.sum(Item::blinks) > 0;
        match from.wants_blink() && has(from) && !has(self) {
            true if from.hoards_blink() => 1000,
            true => 300,
            false => 0,
        }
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

    /// Whether it has to take another body to leap: it has the pair and no scroll that is cursed, and is not dazed. A worm reads both as it is, and zaps
    /// nothing: a Samurai who had swallowed the Wizard stood there with the pair and a ring of teleport control, and 47 sets of copies stayed.
    fn wants_body(&self) -> bool {
        let own = self.hero.form.is_none();
        own && !self.hero.is(Conditions::CONFUSED) && self.obeyed().is_none() && self.pair().is_some()
    }

    /// Whether it has forgotten the spell it began with, which it did 20,000 turns into the game (`spell.c`): to cast one that is confuses nine
    /// in ten who try, for no paper and no ink.
    pub fn forgets(&self) -> bool {
        const KEEN: i64 = 20_000;
        let caster = [Role::Wizard, Role::Priest, Role::Healer, Role::Monk].contains(&self.hero.role);
        caster && self.hero.turn > KEEN && self.hero.form.is_none_or(Form::hands)
    }

    /// What may turn its head on the way down from the Book, where it holds a scroll of teleportation and nothing else that does: potions that nobody
    /// knows, and old food. That is rotten one time in seven and confuses one time in four then, and cursed food is always rotten (`eat.c`
    /// `rottenfood`).
    fn sours(&self) -> Vec<char> {
        const KEEPS: [Kind; 5] = [
            Kind::CORPSE,
            Kind::TIN,
            Kind::EGG,
            Kind::LEMBAS_WAFER,
            Kind::CRAM_RATION,
        ];
        let odd = |i: &Item| ["glob", "fortune cookie", "unpaid"].iter().any(|w| i.name.contains(w));
        let brew = |i: &Item| i.kind.is_unknown() || i.kind == Kind::POT_CONFUSION || i.kind.info().name == "booze";
        let may = |i: &&Item| match i.kind.class() {
            Class::Potion => brew(i),
            Class::Food => !KEEPS.contains(&i.kind) && !odd(i),
            _ => false,
        };
        let due = self.pack.relics().book && !self.invoked() && self.pack.holds(Kind::SCR_TELEPORTATION);
        let all = self.pack.items.iter().filter(may).filter(|_| due);
        all.filter_map(|i| i.letter).collect()
    }

    /// Whether that is all that it could leap by.
    fn dazes_itself(&self) -> bool {
        self.obeyed().is_none() && self.pair().is_none() && !self.forgets() && !self.sours().is_empty()
    }

    /// The Orb of Fate, a Valkyrie's own: invoked, it takes her to another level as a cursed scroll does, from any level, and is tired for a hundred
    /// turns or so then (`artifact.c` `arti_invoke`). No answer while it is.
    fn orb(&self) -> Option<char> {
        let rested = self.hero.turn >= self.found.tired;
        self.pack.find(Item::leaps).filter(|_| rested).and_then(|i| i.letter)
    }

    /// How many leaps it holds: a scroll of teleportation that is cursed is one, and so is a plain one with one of confuse monster. The Orb is as
    /// good as any number of them. Whoever forgot a spell leaps by a plain one alone: a Priest with four of them fought in the Valley for two minutes.
    pub fn leaps_held(&self) -> u32 {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed);
        let plain = self.pack.count(Kind::SCR_TELEPORTATION) - cursed;
        let orb = self.pack.find(Item::leaps).map_or(0, |_| 2);
        let dazes = if self.forgets() {
            plain
        } else {
            self.pack.count(Kind::SCR_CONFUSE_MONSTER)
        };
        orb + cursed + plain.min(dazes)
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
        let quest = self.in_branch(Branch::Quest) && self.orb().is_some();
        let near = self.in_branch(Branch::Gehennom) || self.in_branch(Branch::Doom) || quest;
        let bound = near && !self.pack.relics().amulet && depth != self.depth();
        // A worm reads as well as anybody (`read.c` `doread`), and puts no ring on.
        let steers = self.has(Prop::TeleportControl);
        let hands = self.hero.form.is_none_or(Form::hands);
        let shown =
            (hands || steers) && self.view.prompt.is_none() && !self.view.engulfed && !self.hero.is(Conditions::BLIND);
        let steers = steers || self.pack.ring(Kind::RIN_TELEPORT_CONTROL);
        let tengu = self.chooses() && self.alters();
        let tengu = tengu || self.hero.form == Some(Form::Tengu) || steers || self.molds_control();
        let alone = || self.forgets() && self.pack.holds(Kind::SCR_TELEPORTATION) || !self.sours().is_empty();
        // Where only a leap leads that its load keeps it from it goes on foot: a Samurai went up and down one stair 1,770 times, because from
        // below alone the level above seemed a leap away.
        // With the Book it tries again some turns later: what shut the leap may have been a foe, and nothing else is worth as much there.
        const AGAIN: i64 = 20;
        let again = if self.dazes_itself() { 5 * AGAIN } else { AGAIN };
        let lately = self
            .found
            .unleapt
            .is_some_and(|t| t <= self.hero.turn && self.hero.turn < t + again);
        // Whoever is overtaxed invokes all the same.
        let lighter = self.found.heavy.is_none_or(|w| self.pack.weight() < w);
        let light = match self.pack.relics().book || self.orb().is_some() {
            true => !lately && (lighter || steers || self.orb().is_some()),
            false => lighter,
        };
        bound
            && light
            && shown
            && tengu
            && (self.obeyed().is_some() || self.pair().is_some() || alone() || self.unwritten().is_some())
    }

    /// Whether it may make a ring of teleport control of a spare one for its next leap.
    fn molds_control(&self) -> bool {
        let cursed = self.orb().is_some() || self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        let has = self.pack.ring(Kind::RIN_TELEPORT_CONTROL) || self.has(Prop::TeleportControl);
        let lacks = !has && self.hero.form != Some(Form::Tengu);
        cursed && lacks && self.shifter().is_some() && !self.junk_rings().is_empty()
    }

    /// Whether it holds what takes it to some other level, with no say in which. The scroll that confuses does so to a hero in a monster's body alone
    /// (`read.c` `seffect_confuse_monster`).
    fn strays(&self) -> bool {
        let alone = self.forgets() && self.pack.holds(Kind::SCR_TELEPORTATION);
        self.jumper().is_some() || self.hero.form.is_some_and(Form::hands) && self.pair().is_some() || alone
    }

    /// The one thing that takes a tengu there: the Orb, a cursed scroll, or any while it is confused already. That passes before another body has it.
    fn obeyed(&self) -> Option<char> {
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0;
        let scroll = || self.jumper().filter(|_| cursed || self.hero.form == Some(Form::Tengu));
        self.orb().or_else(scroll)
    }

    /// The most that it can carry as a tengu and read: that is small, and one that is overtaxed does nothing (`hack.c` `weight_cap`,
    /// `check_capacity`).
    fn reads_under(&self) -> u32 {
        self.carries_free() * 5 / 2 - 3
    }

    /// What it can carry before it turns into a tengu to read: a suit and a cloak fall off so small a body, cursed ones too (`polyself.c`
    /// `break_armor`). An Archeologist in cursed banded mail tried one leap 461 times in vain, for a third of her game.
    fn leaps_under(&self) -> u32 {
        let coats = [Slot::Suit, Slot::Cloak].into_iter().filter_map(|s| self.pack.armor(s));
        self.reads_under() + coats.map(Item::weight).sum::<u32>()
    }

    /// The most that it can carry as a tengu and go up a stair.
    pub fn climbs_under(&self) -> u32 {
        self.carries_free() * 3 / 2
    }

    /// What a tengu carries at no cost. Of a strength of 18 and some hundredths it counts the 18 alone, and in gauntlets of power it has 25
    /// (`hack.c` `weight_cap`, `attrib.c` `acurrstr`).
    fn carries_free(&self) -> u32 {
        let whole = 25 * (self.ability("St:").unwrap_or(16).min(25) + self.ability("Co:").unwrap_or(14)) + 50;
        (whole * 300 / 1450).min(1000)
    }

    /// An ability as the status line shows it.
    fn ability(&self, name: &str) -> Option<u32> {
        let (_, rest) = self.view.text.split_once(name)?;
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    }

    /// Whether it has the power to teleport at will, and the strength: with less than 4 the game refuses it, and no turn goes by (`teleport.c` `dotele`). A
    /// Tourist with 3 asked as a tengu in 166 sets of copies, for 151 s.
    pub fn wills(&self) -> bool {
        const LEAST: u32 = 4;
        self.energy() >= WARP && self.ability("St:").is_none_or(|n| n >= LEAST)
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
        let body = self.hero.form.is_some_and(Form::hands) || self.hero.form.is_none() && self.alters();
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
pub async fn read(g: &mut Game, l: char, to: Option<i16>) -> Result<bool, Halt> {
    /// Above Medusa's level in every game, and no higher than the Quest's portal ever is (`dungeon.lua`).
    const ABOVE: i16 = 11;
    if g.state.orb() == Some(l) {
        g.keys(format!(r"#invoke\r{l}")).await?;
    } else {
        g.keys(format!("r{l}")).await?;
    }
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

impl State {
    /// Whether the game asks to what level, as it does whoever has teleport control and reads a cursed scroll. Nothing has moved by then: three such scrolls
    /// of a Valkyrie with that ring on passed for sound in all of her copies.
    pub fn asks_level(&self) -> bool {
        self.view.prompt.as_deref().is_some_and(|p| p.contains(ASKS))
    }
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
                read => read.map(|()| c.state.hero.place != from || c.state.asks_level()),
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

/// The same of all such scrolls, for the jumps to the temple, once it knows of a curse on what it carries: the Wizard names none of the things that he
/// curses. A cursed one leads off the level there, and a Valkyrie went down with three that she took for sound. Says whether one is.
pub async fn tells(g: &mut Game) -> Result<bool, Halt> {
    const MOST: usize = 4;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
    if g.copy || !shown || !sees || s.hero.cursed_turn.is_none() || !s.hero.form.is_none_or(Form::hands) {
        return Ok(false);
    }
    let mut cursed = false;
    for _ in 0..MOST {
        cursed |= tell(g).await?;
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
    let leaps = s.chooses() && s.alters() && s.found.dived != Some(s.hero.place);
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
    if !shown || s.hero.form != Some(Form::Tengu) || !s.wills() {
        return Ok(false);
    }
    let cursor = s.hero.at.cursor_to(to);
    g.keys(r"#teleport\r").await?;
    g.answer(WHERE, format!("@{cursor}.")).await?;
    Ok(g.state.hero.at == to)
}

pub(super) const WHERE: &str = "Where do you want to be teleported";
const AIM: &str = "In what direction";

/// The keys that zap its wand of teleportation at itself, and those that read a scroll of it that is not cursed.
fn things(s: &State) -> [Option<String>; 2] {
    let wand = s.pack.find(|i| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0);
    let scroll = s.pack.find(|i| i.kind == Kind::SCR_TELEPORTATION && !i.cursed());
    let (wand, scroll) = (wand.and_then(|i| i.letter), scroll.and_then(|i| i.letter));
    [wand.map(|l| format!("z{l}.")), scroll.map(|l| format!("r{l}"))]
}

/// How many teleports it has in scrolls and in charges.
fn stock(s: &State) -> u32 {
    s.pack.sum(|i| i.kind == Kind::SCR_TELEPORTATION && !i.cursed()) + s.pack.charges(Kind::WAN_TELEPORTATION)
}

/// What an arch-lich has to teleport with, the cheapest first: its own power, if it has that, its wand, and a scroll that is not cursed, unless
/// that is the last thing for the Astral Plane. On its way up the scrolls go before the wand, which no curse takes, and one teleport of them all stays:
/// each of twelve heroes that came to the Astral Plane with something to teleport by won there.
fn slips(s: &State) -> Vec<String> {
    let power = s.wills() && s.found.power != Some(false);
    let power = power.then(|| r"#teleport\r".to_owned());
    let [wand, scroll] = things(s);
    let reads = !s.hero.is(Conditions(Conditions::CONFUSED.0 | Conditions::BLIND.0));
    if bars(s) {
        let spare = scroll.filter(|_| reads).or(wand).filter(|_| stock(s) > 1);
        return power.into_iter().chain(spare).collect();
    }
    let scroll = scroll.filter(|_| !s.saves_blink() && reads);
    power.into_iter().chain(wand).chain(scroll).collect()
}

/// Whether it is an arch-lich where the level bars teleports to all but its like: on the Astral Plane, in the Sanctum, and on the way up.
fn covets(s: &State) -> bool {
    let bottom = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place) && !climb::hunted(s);
    s.ruleset.finds_gear && s.hero.form == Some(Form::Lich) && (bottom || s.at_special("astral") || rises(s))
}

/// The levels above the Sanctum whose own files say `noteleport`.
const BARRED: [&str; 6] = ["medusa", "castle", "valley", "wizard1", "wizard2", "wizard3"];

/// Whether it stands on one of these with the Amulet. Medusa turns a lich to stone that sees her.
pub fn bars(s: &State) -> bool {
    let safe = || s.killed(Species::MEDUSA).is_some() || s.hero.is(Conditions::BLIND);
    let here = || BARRED.iter().any(|n| s.at_special(n)) && (!s.at_special("medusa") || safe());
    s.ruleset.finds_gear && s.pack.relics().amulet && here()
}

/// Whether it may teleport there as an arch-lich. That bar is for who covets no relic (`teleport.c` `noteleport_level`: "natural
/// no-teleport level; covetous monsters can bypass these"), and an arch-lich covets the Book (`monsters.h` `M3_WANTSBOOK`). What stops it all the same is
/// a lord of demons anywhere on the level: once it was refused it asks there no more.
fn rises(s: &State) -> bool {
    bars(s) && s.found.refused != Some(s.hero.place) && !climb::hunted(s)
}

/// The steps from the stairs up that it walks.
const NEAR: u8 = 10;

/// Where it teleports to on its way up: the stairs up, or the shore that they are on.
fn aims(s: &State) -> Option<Square> {
    let level = s.level()?;
    let shore = || level.shores().first().copied();
    let bank = || level.banks().first().map(|x| Square::new(*x, 10));
    level.up().or_else(shore).or_else(bank)
}

/// Whether it stands by what it [`aims`] at: of the Castle's bank the columns alone are known.
fn nears(s: &State, to: Square) -> bool {
    const BANK: u8 = 5;
    match s.level().and_then(Level::up) {
        Some(up) => s.hero.at.dist(up) <= NEAR,
        None if s.at_special("castle") => s.hero.at.x.abs_diff(to.x) <= BANK,
        None => s.hero.at.dist(to) <= NEAR,
    }
}

/// Whether it teleports up there next, and is or becomes an arch-lich for it: it has the power and the energy, or what it can spare, a way to go, and no
/// set of copies came to nothing there a moment ago. Another body is worth the last charge of its wand more than that, and for a teleport that costs
/// something too it changes by the ring alone.
pub fn vaults(s: &State) -> bool {
    let vain = (s.found.grounded).is_some_and(|(p, t)| p == s.hero.place && s.hero.turn < t);
    let far = aims(s).is_some_and(|to| !nears(s, to));
    let power = s.found.power == Some(true) && s.wills();
    let changes = s.chooses() && (s.morphs() || power && s.remakes() > 1) && !climb::entombed(s);
    let body = s.hero.form == Some(Form::Lich) || changes;
    rises(s) && (power || slips(s).iter().any(|k| !k.starts_with('#'))) && far && !vain && body
}

/// Has a copy ask for a teleport, where nobody knows whether the hero has the power: who has none is told so and loses no turn (`teleport.c` `dotele`).
/// The power is for good, so it asks once. A tengu has it by its body, which tells nothing of the hero. And it has the charges of its wands counted,
/// each once.
pub async fn learns(g: &mut Game) -> Result<(), Halt> {
    const WANDS: usize = 4;
    for _ in 0..if !g.copy && bars(&g.state) { WANDS } else { 0 } {
        shape::sound(g).await?;
    }
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if g.copy || !shown || !bars(s) || s.found.power.is_some() || s.hero.form == Some(Form::Tengu) {
        return Ok(());
    }
    let set = g.copies(1, "a power of its own", |_, c| {
        Box::pin(async move {
            c.copy = true;
            c.keys(r"#teleport\r").await
        })
    });
    let mut told = None;
    let judge = |t: &Tried<()>| {
        // One that died at it was told nothing.
        told = (t.state.found.power).or(t.out.is_ok().then_some(true));
        Verdict::Never
    };
    set.best(judge).await;
    g.state.found.power = told;
    tracing::info!(?told, energy = g.state.energy(), form = ?g.state.hero.form, text = %g.state.progress().summary, "a power of its own");
    Ok(())
}

/// Teleports to the stairs up as an arch-lich on a level of the way up that bars it to others, and goes up them. Says whether it did something.
pub async fn vault(g: &mut Game) -> Result<bool, Halt> {
    learns(g).await?;
    if g.copy || !vaults(&g.state) {
        return Ok(false);
    }
    if g.state.hero.form != Some(Form::Lich) {
        return shape::turn(g, Form::Lich).await;
    }
    let Some(to) = aims(&g.state) else { return Ok(false) };
    let known = g.state.level().and_then(Level::up).is_some();
    land(g, to, move |s| nears(s, to), known).await
}

/// Whether it has nothing to teleport by but what power it may have itself.
pub fn plods(s: &State) -> bool {
    slips(s).iter().all(|k| k.starts_with('#'))
}

/// Whether it may teleport there and has something to do it by: the level bars that to all but what covets a relic (`teleport.c`
/// `noteleport_level`), as an arch-lich does the Book.
pub fn blinks(s: &State) -> bool {
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    shown && covets(s) && !slips(s).is_empty()
}

/// Whether `request` may be such a teleport, or answers where to. Each that moves the hero is counted, and a win tells of it.
pub fn blinking(s: &State, request: &str) -> bool {
    // The last charge that is wrested asks where to aim it first.
    let aims = |p: &str| p.contains(AIM) && s.pack.holds(Kind::WAN_TELEPORTATION);
    let asked = s.view.prompt.as_deref().is_some_and(|p| p.contains(WHERE) || aims(p));
    let lich = covets(s);
    // On the way up copies that walk use the last of them too.
    let spends = || bars(s) && things(s).iter().flatten().any(|k| request.contains(k));
    lich && (asked || spends() || slips(s).iter().any(|k| request.contains(k.trim_end_matches(r"\r"))))
}

/// Whether it stands as an arch-lich where the level bars teleports to others (`noteleport` in the levels' own files). One that teleports now and
/// then by itself does so there too, and copies go on from where one came down well: each time is counted, and a win tells of it.
pub fn strays(s: &State) -> bool {
    let sanctum = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    let barred =
        sanctum || s.in_branch(Branch::Vlad) || s.in_branch(Branch::Planes) || BARRED.iter().any(|n| s.at_special(n));
    s.ruleset.finds_gear && s.hero.form == Some(Form::Lich) && barred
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
        // Only its own try tells of a lord of demons: one that fell back to its own body may be refused a teleport that came by chance.
        let barred = c
            .state
            .view
            .messages
            .iter()
            .any(|m| m.contains("prevents you from teleporting"));
        if barred && c.state.hero.form == Some(Form::Lich) {
            c.state.found.refused = Some(c.state.hero.place);
        }
        let cursor = at.cursor_to(to);
        c.answer(WHERE, format!("@{cursor}.")).await?;
        if c.state.hero.at != at || c.state.hero.turn > turn {
            break;
        }
    }
    let went = c.state.hero.at != at;
    c.state.found.slips |= went;
    Ok(went)
}

/// The empty wand of teleportation of an arch-lich that has nothing else to teleport with, where the level bars that to others.
pub fn dregs(s: &State) -> Option<char> {
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let able = shown && covets(s);
    let empty = |i: &Item| i.kind == Kind::WAN_TELEPORTATION && i.spe == 0;
    // Nobody knows of a power of its own but by trying: whoever had the energy for one never tried the wand.
    s.pack.find(empty).filter(|_| able && plods(s))?.letter
}

/// Zaps that wand once at itself: one time in 121 it has a last charge (`zap.c` `zappable`). Says whether it stands elsewhere.
pub async fn wrest(c: &mut Game, wand: char, to: Square) -> Result<bool, Halt> {
    let at = c.state.hero.at;
    c.keys(format!("z{wand}")).await?;
    if c.answer(AIM, ".").await? {
        let cursor = at.cursor_to(to);
        c.answer(WHERE, format!("@{cursor}.")).await?;
    }
    // A blow may push it a square.
    Ok(c.state.hero.at.dist(at) > 2)
}

/// Goes from deep in the Quest back to its first level with the Bell, by a scroll of teleportation that is cursed or read in confusion. No say is
/// needed: from its last level one reading in ten comes out there (`teleport.c` `random_teleport_level`), and copies find one, the nearer to the
/// portal the better. They come to no level that the hero has not seen. Says whether it went.
pub async fn home(g: &mut Game) -> Result<bool, Halt> {
    /// Turns after which it tries again what no copy did.
    const AGAIN: i64 = 200;
    const FIRST: u8 = 1;
    let s = &g.state;
    let deep = s.in_branch(Branch::Quest) && s.hero.place.level > FIRST + 1 && s.pack.holds(Kind::BELL_OF_OPENING);
    let shown = s.view.prompt.is_none() && !s.view.engulfed && !s.hero.is(Conditions::BLIND);
    let lately = s.legs.quest.stayed.is_some_and(|t| s.hero.turn < t + AGAIN);
    if !deep || !shown || lately || g.copy {
        return Ok(false);
    }
    // One in its bag is as good: a Rogue with eleven there walked up from the nemesis for six minutes, with the Wizard beside him.
    if !s.strays() && s.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 0 {
        match take_out(g, |i| i.is(Kind::SCR_TELEPORTATION, Bless::Cursed), 1).await {
            Err(Halt::Stopped(_)) => g.state.legs.quest.stayed = Some(g.state.hero.turn),
            done => _ = done?,
        }
    }
    if !g.state.strays() && !tell(g).await? {
        return Ok(false);
    }
    let from = g.state.hero.clone();
    let mut best = None;
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "the way home", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                for _ in 0..3 {
                    if c.state.jumper().is_none() && c.state.forgets() {
                        c.keys(r"Za\e").await?;
                    }
                }
                let one = c.state.jumper().map(|l| vec![l]);
                for l in one.or(c.state.pair().map(Vec::from)).unwrap_or_default() {
                    read(c, l, Some(FIRST.into())).await?;
                }
                Ok(())
            })
        });
        let judge = |t: &Tried<()>| {
            let (s, place) = (&t.state, t.state.hero.place);
            if t.died() || place.branch != Branch::Quest || place.level != FIRST {
                return Verdict::Never;
            }
            let portal = s.portal_here().map_or(40, |at| i64::from(at.dist(s.hero.at)));
            Verdict::Worth(-portal - i64::from(s.hero.hp_max - s.hero.hp) / 2)
        };
        if set.better(&mut best, judge).await || best.is_some() {
            break;
        }
    }
    let went = best.is_some();
    match best {
        Some((_, best)) => {
            g.replay(best.log).await?;
        }
        None => g.state.legs.quest.stayed = Some(from.turn),
    }
    tracing::info!(went, from = from.place.level, to = ?g.state.hero.place, turns = g.state.hero.turn - from.turn, said = ?g.state.view.messages, text = %g.state.progress().summary, "back to the Quest's first level");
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
    /// The HP that a scroll or a charge is worth on the way up.
    const PRICE: i64 = 25;
    let s = &g.state;
    let (place, turn, amulet) = (s.hero.place, s.hero.turn, s.pack.relics().amulet);
    let vain = s.found.grounded.is_some_and(|(p, t)| p == place && turn < t);
    let own = bars(s);
    let had = (
        s.pack.count(Kind::SCR_TELEPORTATION),
        s.pack.charges(Kind::WAN_TELEPORTATION),
    );
    let price = if own { PRICE } else { 0 };
    let stocked = stock(s);
    // Copies that all stood where they were had no such power, nor a wand or a scroll.
    if g.copy || vain || !own && s.found.rooted && slips(s).len() < 2 || good(s) && !climbs || !blinks(s) {
        return Ok(false);
    }
    let depth = s.depth();
    let (mut ends, mut best, mut moved, mut refused) = (BTreeMap::new(), None, false, false);
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "a teleport", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                c.state.found.slips = false;
                shifted(c, i).await?;
                for n in 0..TRIES {
                    let aim = if climbs {
                        to
                    } else {
                        sanctum::landing(&c.state, to, i + n)
                    };
                    if good(&c.state) || !blink(c, aim).await? && !blinks(&c.state) {
                        break;
                    }
                }
                if climbs && good(&c.state) {
                    walk(c, to, "the stairs up").await?;
                    if !own || !climb::halts(&c.state) {
                        c.keys("<").await?;
                    }
                }
                Ok(())
            })
        });
        let judge = |t: &Tried<()>| {
            let s = &t.state;
            moved |= s.found.slips;
            refused |= own && s.found.refused == Some(place);
            // The force that throws whoever has the Amulet back down takes it off the level too.
            let stops = own && s.hero.place == place && s.hero.at == to && climb::halts(s);
            let there = if climbs { s.depth() < depth || stops } else { good(s) };
            let end = match t.out {
                _ if t.died() => "died",
                _ if there => "there",
                Ok(()) => "elsewhere",
                Err(_) => "stopped",
            };
            *ends.entry(end).or_insert(0u32) += 1;
            if there && !t.died() && s.pack.relics().amulet == amulet {
                let spent = price * i64::from(stocked.saturating_sub(stock(s)));
                Verdict::Worth(i64::from(s.hero.hp) - 10 * s.foes_in(1).count() as i64 - spent)
            } else {
                Verdict::Never
            }
        };
        if set.better(&mut best, judge).await || best.is_some() || !moved {
            break;
        }
    }
    let went = best.is_some();
    // Where others got away the lord came only to that copy.
    refused &= !moved;
    if own {
        g.state.found.refused = refused.then_some(place).or(g.state.found.refused);
    } else {
        g.state.found.rooted = !moved;
    }
    if let Some((_, best)) = best {
        g.replay(best.log).await?;
    } else {
        g.state.found.grounded = Some((place, turn + 40));
    }
    let left = (
        g.state.pack.count(Kind::SCR_TELEPORTATION),
        g.state.pack.charges(Kind::WAN_TELEPORTATION),
    );
    tracing::info!(went, refused, ?had, ?left, blinks = g.state.found.blinks, vaulted = g.state.found.vaulted, ?ends, turns = g.state.hero.turn - turn, at = ?g.state.hero.at, foes = %g.state.about(), text = %g.state.progress().summary, "a lich's teleport");
    Ok(went)
}

/// Makes a tengu of a copy with a pack that is light enough for one to read, or to go up a stair with the Amulet. In a `hurry` it takes
/// its cloak up with somebody beside it too. Says whether it is.
pub async fn light(c: &mut Game, climbs: bool, hurry: bool) -> Result<bool, Halt> {
    if c.state.hero.form != Some(Form::Tengu) {
        let most = c.state.leaps_under();
        // In plate mail, which falls off a tengu, that is more than squeezes through a gap in the rock, but what it leaves is the same.
        // What cures it first makes something else of it.
        let lighter = climbs || loot::pare(c, most, true).await?;
        // On the stairs its cloak would fall to the level below.
        if lighter {
            shape::aside(c, Form::Tengu).await?;
        }
        let turned = lighter && shape::turn(c, Form::Tengu).await?;
        if !turned || c.state.hero.form != Some(Form::Tengu) {
            return Ok(false);
        }
        // Its cloak fell off so small a body, and it does not come back here.
        if hurry || !c.state.pressed(1) {
            shape::regain(c).await?;
        }
    }
    // A bag that nobody looked into weighs more than it seems, and the load it shows is what counts.
    while c.state.hero.load >= if climbs { Load::Stressed } else { Load::Overtaxed } {
        let had = c.state.pack.weight();
        let lighter = had > 0
            && if climbs {
                loot::cast(c, true).await?
            } else {
                loot::pare(c, had - 1, true).await?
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
    // What fell off it here would stay behind, and one vain try keeps it from there for fifteen turns, in which it leaps.
    const SEEKS: usize = 3;
    for _ in 0..SEEKS {
        if g.copy || g.state.pressed(1) || !g.state.nears_shed() {
            break;
        }
        g.state.found.undressed = 0;
        if Box::pin(shape::fetch(g)).await? {
            break;
        }
    }
    while g.state.obeyed().is_none()
        && let Some(kind) = g.state.unwritten()
    {
        if !ink::write(g, kind).await? {
            return Ok(false);
        }
    }
    let (from, below) = (g.state.depth(), g.state.in_gehennom());
    // The Quest counts its levels from its own first.
    let named = match g.state.in_branch(Branch::Quest) {
        true => depth - g.state.dungeon.depth(Place::new(Branch::Quest, 1)) + 1,
        false => depth,
    };
    // A zap makes a ring of teleport control of a spare one 1 time in 28, and whoever has it on goes in the body that it is in, with all that
    // it carries. A copy learns that it is that ring as the scroll asks where to. A tengu has 25 HP, and most copies died in it or could not
    // read under their load.
    // The curse of the spare one stays on it. 11 heroes of 52 had such a one on for the rest of their game, where the ring of polymorph was to go, and
    // six of them never made that.
    let rings = if g.state.molds_control() {
        let spare = g.state.junk_rings();
        shape::sound_rings(g, spare).await?
    } else {
        Vec::new()
    };
    let steers = g.state.pack.ring(Kind::RIN_TELEPORT_CONTROL);
    let orb = g.state.orb().is_some();
    let mut tired = false;
    // One copy in some hundreds leaps by what it ate or drank: it must be a tengu, dazed, and heard all the same.
    const SOURED: usize = 8;
    let sours = g.state.dazes_itself();
    let rounds = match sours {
        true => SOURED,
        false if rings.is_empty() => 1,
        false => STEERS + 1,
    };
    let mut best = None;
    let strays = |s: &State| s.view.messages.iter().any(|m| m.contains(STRAYS));
    let (mut last, mut lifts, mut sags) = (String::new(), false, false);
    let mut held: Vec<String> = Vec::new();
    let had = g.state.pack.count(Kind::SCR_TELEPORTATION);
    let armor = loot::light(&g.state);
    let mut plain = false;
    let mut duds = 0;
    // Whether any of them read a scroll, and whether the game asked one where to.
    let (mut reads, mut asks) = (false, false);
    let mut ends: std::collections::BTreeMap<String, u32> = std::collections::BTreeMap::new();
    for n in 0..rounds {
        let rings = if n + 1 == rounds { Vec::new() } else { rings.clone() };
        let set = g.copies_from(n * COPIES, COPIES, "a leap", move |i, c| {
            let rings = rings.clone();
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                let ring = rings.get(i % rings.len().max(1));
                // The scroll that confuses does so in a monster's body alone, whoever has the say of where it goes: all 64 copies of a Ranger with
                // teleport control read both in its own, and stayed on the level.
                let steered = ring.is_some() || steers || c.state.has(Prop::TeleportControl);
                if steered && c.state.wants_body() {
                    let changed = shape::turn(c, Form::Lich).await? || shape::turn(c, Form::Vampire).await?;
                    if !changed {
                        return Ok((false, None));
                    }
                }
                let mut made = None;
                let ready = match ring {
                    Some(ring) => {
                        made = shape::remold(c, *ring).await?;
                        made.is_some()
                    }
                    None if c.state.has(Prop::TeleportControl) => true,
                    None if steers => put_on(c, Kind::RIN_TELEPORT_CONTROL).await.map(|()| true)?,
                    None if orb => shape::turn(c, Form::Tengu).await? || c.state.hero.form == Some(Form::Tengu),
                    None => light(c, false, i % 2 == 1).await?,
                };
                if !ready {
                    return Ok((false, None));
                }
                for _ in 0..3 {
                    if c.state.obeyed().is_none() && c.state.pair().is_none() && c.state.forgets() {
                        c.keys(r"Za\e").await?;
                    }
                }
                for n in 0..if sours { BITES } else { 0 } {
                    let all = c.state.sours();
                    let Some(l) = all
                        .get((i + n) % all.len().max(1))
                        .filter(|_| c.state.jumper().is_none())
                    else {
                        break;
                    };
                    let drinks = c.state.pack.letter(*l).is_some_and(|i| i.kind.class() == Class::Potion);
                    let keys = format!(r"m{}{l}\e", if drinks { 'q' } else { 'e' });
                    // Past the guard, which lets nobody eat that is full.
                    let request = Request::keys(keys).json();
                    c.replay(vec![Step { request, expect: None }]).await?;
                }
                // It may have come to its senses meanwhile.
                let one = c.state.obeyed().or_else(|| c.state.jumper().filter(|_| sours));
                let one = one.map(|l| vec![l]);
                for l in one.or(c.state.pair().map(Vec::from)).unwrap_or_default() {
                    let asked = read(c, l, Some(named)).await;
                    // Only a scroll that asks tells that it is that ring. Every copy took its own for one, the hero heard of up to twenty such
                    // looks, and six of nine late heroes lost sight of the ring that chooses a body, or read with a false one on.
                    if c.state.view.prompt.as_deref().is_some_and(|p| p.contains(ASKS)) || matches!(asked, Ok(true)) {
                        controls(c, made);
                    }
                    match asked {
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
        // The first that leaps with all its light armor goes, and else the one that has the most of it.
        let whole = |s: &State| match loot::light(s) {
            n if n >= armor => Verdict::Take,
            n => Verdict::Worth(shape::PIECE * n + i64::from(s.hero.hp.max(0))),
        };
        let judge = |t: &Tried<(bool, Option<Step>)>| match t.out {
            Ok((true, Some(_))) => whole(&t.state),
            Ok((true, None)) if t.state.depth() != from && !strays(&t.state) => whole(&t.state),
            _ => {
                let out = match &t.out {
                    Ok((asked, _)) => format!("{asked}"),
                    Err(halt) => format!("{halt}").chars().take(50).collect(),
                };
                tired |= orb && t.state.view.messages.iter().any(|m| m.contains("ignoring you"));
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
                reads |= read;
                asks |= matches!(t.out, Ok((true, _)));
                plain |= matches!(t.out, Ok((false, None))) && read && t.state.depth() == from;
                duds += usize::from(t.state.view.messages.iter().any(|m| m.contains("othing happens")));
                let tengu = t.state.hero.form == Some(Form::Tengu);
                // Whoever has teleport control itself reads in any body.
                lifts |= tengu && t.state.hero.load < Load::Overtaxed || t.state.has(Prop::TeleportControl);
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
        if best.is_some() || sours && !lifts {
            break;
        }
    }
    if tired {
        g.state.found.tired = g.state.hero.turn + shape::RESTS / 2;
    }
    let Some(best) = best else {
        let weight = g.state.pack.weight();
        // One that struck it out of that body says nothing of its load, and none came into it that could not lay down enough.
        if !lifts && (sags || weight > g.state.leaps_under()) {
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
        // Of what its level gave it a drain takes that away (`attrib.c`): a Wizard who had lost it so made 217 such sets in vain, in 92 of his 193 s.
        let levels = matches!(g.state.hero.role, Role::Wizard | Role::Monk) && g.state.hero.xl < 17;
        if levels && reads && !asks {
            g.state.hero.own.remove(&Prop::TeleportControl);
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
    controls(g, ring);
    let went = g.state.depth() != from;
    if orb {
        g.state.found.tired = g.state.hero.turn + shape::RESTS;
    }
    // Before the ritual none goes deeper than the vibrating square's level.
    if went && below && g.state.in_gehennom() && g.state.depth() < depth && !g.state.invoked() {
        let here = g.state.hero.place;
        Arc::make_mut(&mut g.state.dungeon).deepest(here);
    }
    tracing::info!(depth, from, to = g.state.depth(), hp = g.state.hero.hp, foes = %g.state.about(), said = ?g.state.view.messages, text = %g.state.progress().summary, light = armor, laid = armor - loot::light(&g.state), "a leap");
    // A tengu has some 25 HP, and the liches that want the Book land beside it.
    let bowed = g.state.hero.load >= Load::Overtaxed;
    // What it left behind to be light enough, or what fell off so small a body, nobody took from it.
    if went {
        g.state.sheds_armor();
    }
    if went && (g.state.pack.relics().book || bowed) && g.state.hero.form == Some(Form::Tengu) {
        shape::turn(g, Form::Vampire).await?;
    }
    // A tengu wears neither suit nor cloak.
    if went && !g.state.pack.relics().candelabrum && g.state.at_special("valley") {
        Box::pin(loot::clothe(g)).await?;
    }
    Ok(went)
}

/// Takes the ring of that letter, which it has on, for one of teleport control.
fn controls(g: &mut Game, ring: Option<char>) {
    g.state.pack.learn(|i| {
        if i.letter == ring && i.on() && i.kind.class() == Class::Ring {
            i.kind = Kind::RIN_TELEPORT_CONTROL;
        }
    });
}

/// Leaps to the first level of the Quest by the Orb of Fate, once she has the Bell. Says whether she went.
pub async fn home_by_orb(g: &mut Game) -> Result<bool, Halt> {
    let home = g.state.dungeon.depth(Place::new(Branch::Quest, 1));
    let due = !g.copy && g.state.pack.holds(Kind::BELL_OF_OPENING) && g.state.orb().is_some();
    Ok(due && leap(g, home).await?)
}
