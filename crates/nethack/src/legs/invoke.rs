//! The invocation: down to the vibrating square, the relics made clean, and the ritual. It is played whole in copies first.
//!
//! The Wizard and the liches call up more than a hero can beat, so it goes through what comes and stops for nothing. Lines that
//! fought all that stood beside them drank fourteen potions where they had landed, or fought a hundred turns one step from the
//! square.

use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::geom::Square;
use crate::guard::hurt_down;
use crate::kit::Wish;
use crate::legs::RELICS;
use crate::legs::vlad::{DEEPEST, candles, leave_tower};
use crate::look;
use crate::map::TrapKind;
use crate::map::route::{Reach, Way};
use crate::moves::{CONTROL, clear_head, fit_down, jump, land, obtain, put_on, rest, steady, take_out};
use crate::no_wishscum::{ink, loot, scribe, trek};
use crate::play::{Game, Halt, Stop};
use crate::push::{advance, care, rings, shelter};
use crate::scout::{Trail, scout};
use crate::state::{Bless, Form, Item, State};
use crate::text::Conditions;

const COPIES: usize = 16;
/// The share of HP a copy drinks under.
const LOW: i32 = 40;
/// What a level above it counts in steps, where there is no scroll to jump by, and what any level does where there is one.
const FAR: u32 = 300;

/// Opens the way to the Sanctum, from anywhere in Gehennom with the three relics.
pub async fn invoke(g: &mut Game) -> Result<(), Halt> {
    leave_tower(g, DEEPEST).await?;
    if square(&g.state).is_none() && hurt_down(&g.state) && !g.state.pressed(3) {
        fit_down(g).await?;
    }
    // Only the game may wish. Five lines that set out with no scroll left walked four to eight levels down in 10 to 35 s.
    if square(&g.state).is_none() && g.state.pack.count(Kind::SCR_TELEPORTATION) == 0 {
        obtain(g, Wish::stack(3, Bless::Cursed, Kind::SCR_TELEPORTATION)).await?;
    }
    // A cursed bag had lost the ring, and 464 copies walked down with the scrolls in hand, for 166 s.
    if square(&g.state).is_none() && !g.state.steers() {
        obtain(g, CONTROL).await?;
    }
    if square(&g.state).is_none() {
        // Asked for a level past the vibrating square's, the game says "Sorry..." and lands the hero on that one.
        let there = |s: &State| s.dungeon.vibrating() == Some(s.hero.place);
        if !there(&g.state) {
            match jump(g, DEEPEST).await {
                Err(Halt::Stopped(_)) if there(&g.state) => {}
                done => done?,
            }
        }
        if g.state.ruleset.finds_gear {
            scribe::reads_traps(g).await?;
        }
        // Heroes whose last scroll burned or was stolen were given up here. Copies that step about take no longer than a wish.
        let mut found = Err(Stop::NoWay(String::new()).into());
        for reads in [look::reads(&g.state), !look::reads(&g.state)] {
            // That it reads itself.
            if reads && g.state.ruleset.finds_gear {
                continue;
            }
            if square(&g.state).is_some() {
                found = Ok(());
            } else if let Err(Halt::Stopped(Stop::Lacks(_) | Stop::NoWay(_))) = found {
                found = match reads {
                    true => look::trap(g, TrapKind::VibratingSquare, "the vibrating square")
                        .await
                        .map(|_| ()),
                    false => look::tread(g).await,
                };
            }
        }
        found?;
    }
    see(g).await?;
    // Copies that played the ritual whole went a step in four seconds from the far side of the maze.
    if let Some(to) = square(&g.state).filter(|q| g.state.ruleset.finds_gear && *q != g.state.hero.at)
        && (!scribe::lands(g, to).await? || g.state.hero.at != to)
    {
        Box::pin(trek::over(g, to)).await?;
    }
    if square(&g.state) == Some(g.state.hero.at) {
        see(g).await?;
        ready(g).await?;
        if g.state.ruleset.finds_gear && probe(g).await? {
            clean(g).await?;
        }
    }
    let went = scout(g, COPIES, "invocation", |g, t| Box::pin(open(g, t))).await;
    if g.state.ruleset.finds_gear && matches!(went, Ok(_) | Err(Halt::Stopped(_))) {
        douse(g).await?;
    }
    went.map(|_| ())
}

/// Waits till it sees again, where that comes of itself and nobody is near. A Valkyrie that made the ritual blind lost 40 lives by the Sanctum's stairs, and a
/// Healer had 72 sets of copies there that did nothing.
async fn see(g: &mut Game) -> Result<(), Halt> {
    const RESTS: usize = 30;
    const NEAR: u8 = 8;
    let covered = |i: &Item| i.on() && matches!(i.kind, Kind::BLINDFOLD | Kind::TOWEL);
    for _ in 0..RESTS {
        let s = &g.state;
        let blind = s.hero.is(Conditions::BLIND) && !s.pack.items.iter().any(covered);
        if !s.ruleset.finds_gear || !blind || s.pressed(NEAR) || s.view.engulfed || s.view.prompt.is_some() {
            break;
        }
        let (hp, form, turn) = (s.hero.hp, s.hero.form, s.hero.turn);
        rest(g, 10, NEAR).await?;
        // Who strikes it is not seen. Beaten out of a body it may have more HP than before.
        let h = &g.state.hero;
        if h.hp < hp || h.form != form || h.struck.is_some_and(|t| t >= turn) {
            break;
        }
    }
    Ok(())
}

/// Puts the Candelabrum out where the ritual came to nothing. A Monk fought on beside his till its seven candles had burned away, and stood on the
/// square with three.
async fn douse(g: &mut Game) -> Result<(), Halt> {
    let lit = |i: &Item| i.kind == RELICS[0] && i.lit;
    let s = &g.state;
    let free = !s.invoked() && s.view.prompt.is_none() && !s.view.engulfed && s.hero.form.is_none_or(Form::hands);
    match s.pack.find(lit).filter(|_| free).and_then(|i| i.letter) {
        Some(l) => g.keys(format!(r"a{l}\e")).await,
        None => Ok(()),
    }
}

/// The vibrating square of its level, once it is known.
pub fn square(s: &State) -> Option<Square> {
    s.level()?.trap_of(TrapKind::VibratingSquare).map(|t| t.at)
}

/// A copy's whole way, from where the hero stands to the end of the ritual.
async fn open(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let (mut hopped, mut read) = (false, false);
    while !g.state.invoked() {
        let s = &g.state;
        let way = Way {
            secrets: true,
            ..s.way(&[])
        };
        let to = square(s);
        let steps = |to: Square| Reach::new(s.level()?, s.hero.at, &way).cost(to);
        let jumps = s.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed);
        // Gehennom has 24 levels at the most.
        let levels = u32::from(24u8.saturating_sub(s.hero.place.level).max(1));
        let off = if jumps > 0 { FAR } else { FAR * levels };
        t.mark(g, to.map_or(off, |to| steps(to).unwrap_or(FAR / 2))).await?;
        // The guard lets no copy go down hurt.
        if care(g, if to.is_some() { LOW } else { 50 }).await? {
            continue;
        }
        let Some(to) = to else {
            // Asked for a level past the vibrating square's, the game says "Sorry..." and lands the hero on that one.
            jump(g, if jumps > 0 { DEEPEST } else { g.state.depth() + 1 }).await?;
            continue;
        };
        // Every other copy leaves a crowd that has hurt it, and lands somewhere else.
        if t.index % 2 == 1 && jumps > 1 && g.state.hero.below(70) && g.state.foes_in(1).count() > 2 {
            jump(g, g.state.depth() - 1).await?;
            continue;
        }
        if g.state.hero.at != to {
            if !hopped {
                hopped = true;
                hop(g, to).await?;
            } else {
                approach(g, to, t.idle).await?;
            }
            continue;
        }
        land(g).await?;
        ready(g).await?;
        // What stands beside the hero breaks off its reading. Every other copy beats it before it reads again.
        if read && t.index.is_multiple_of(2) {
            steady(g).await?;
        }
        read = true;
        if g.state.hero.at == to {
            ritual(g).await?;
        }
    }
    Ok(())
}

/// One move to the square, afloat where rivers of lava leave no other way.
async fn approach(g: &mut Game, to: Square, idle: u16) -> Result<(), Halt> {
    let way = Way {
        secrets: true,
        ..g.state.way(&[])
    };
    match advance(g, to, way, idle).await {
        Err(Halt::Stopped(Stop::NoWay(_))) if !g.state.hero.floats() && g.state.pack.ring(Kind::RIN_LEVITATION) => {
            rings(g, &[Kind::RIN_LEVITATION, Kind::RIN_FREE_ACTION]).await
        }
        done => done,
    }
}

/// Makes the relics fit for the ritual: the candles on, a charge in the Bell, and no curse on any.
async fn ready(g: &mut Game) -> Result<(), Halt> {
    // Those that were found may be of two kinds, in two stacks.
    let dark = |s: &State| s.pack.find(|i| i.kind == RELICS[0]).is_some_and(|i| i.spe < 7);
    if dark(&g.state) && g.state.ruleset.finds_gear {
        loot::collect(g).await?;
    }
    for n in 0..4 {
        if dark(&g.state) && (n == 0 || g.state.pack.all().any(Item::candle)) {
            candles(g).await?;
        }
    }
    charge(g).await?;
    clean(g).await?;
    clear_head(g).await
}

/// Puts teleport control on for a [`hop`], and gives the wand's letter. None where there is no wand or ring for one, or the level
/// has let no one teleport.
pub async fn aim(g: &mut Game) -> Result<Option<char>, Halt> {
    if g.state.barred.contains(&g.state.hero.place) {
        return Ok(None);
    }
    let wand = |i: &Item| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0;
    let letter = match g.state.pack.find(wand).and_then(|i| i.letter) {
        Some(l) => Some(l),
        None => take_out(g, wand, 1).await?,
    };
    if letter.is_none() {
        return Ok(None);
    }
    clear_head(g).await?;
    if !g.state.pack.ring(Kind::RIN_TELEPORT_CONTROL) {
        return Ok(None);
    }
    match put_on(g, Kind::RIN_TELEPORT_CONTROL).await {
        Err(Halt::Stopped(_) | Halt::Refused(_)) => Ok(None),
        on => on.map(|()| letter),
    }
}

/// Teleports onto a square of this level by the wand, teleport control on, where there is one: the walk would be fought. Where
/// the level or the wand does not let it, the hero is where it was.
pub async fn hop(g: &mut Game, to: Square) -> Result<(), Halt> {
    let Some(l) = aim(g).await? else {
        return Ok(());
    };
    match g.keys(format!("z{l}.")).await {
        Err(Halt::Refused(_)) => return Ok(()),
        zapped => zapped?,
    }
    if g.state.view.prompt.is_none() && g.state.view.status.is_some() {
        return Ok(());
    }
    let from = g.state.hero.at;
    g.keys(format!("{}.", cursor(from, to))).await
}

/// The keys that move the game's cursor between two squares, eight a capital.
pub fn cursor(from: Square, to: Square) -> String {
    let along = |a: u8, b: u8, less: &str, more: &str| {
        let (n, key) = (usize::from(a.abs_diff(b)), if b < a { less } else { more });
        key.to_uppercase().repeat(n / 8) + &key.repeat(n % 8)
    };
    along(from.x, to.x, "h", "l") + &along(from.y, to.y, "k", "j")
}

/// Whether a curse spoils the ritual, by copies that try it, and on which relic it lies: the candles of a cursed Candelabrum go out as they
/// are lit, the runes of the Book are scrambled, and past those it is the Bell. A Ranger with all it takes rang her Bell empty.
async fn probe(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 16;
    let set = g.copies(COPIES, "the ritual tried", |_, c| {
        Box::pin(async move {
            c.copy = true;
            ritual(c).await
        })
    });
    let mut bound: Vec<Kind> = Vec::new();
    let judge = |t: &Tried<()>| {
        for i in t
            .state
            .pack
            .items
            .iter()
            .filter(|i| i.cursed() && RELICS.contains(&i.kind))
        {
            if !bound.contains(&i.kind) {
                bound.push(i.kind);
            }
        }
        if t.state.invoked() {
            Verdict::Take
        } else {
            Verdict::Never
        }
    };
    if set.best(judge).await.is_some() || bound.is_empty() {
        return Ok(false);
    }
    tracing::info!(?bound, "a relic is cursed");
    g.state.pack.learn(|i| {
        if bound.contains(&i.kind) {
            i.bless = Bless::Cursed;
        }
    });
    Ok(true)
}

/// Whether a relic is cursed, as a copy uses it away from the square.
pub async fn spoils(c: &mut Game, relic: Kind) -> Result<bool, Halt> {
    let says = |c: &Game, what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
    let find = |c: &Game| c.state.pack.find(|i| i.kind == relic).cloned();
    // What it knew of it may be over: the candles tell anew.
    c.state.pack.learn(|i| {
        if i.kind == relic {
            i.bless = Bless::Uncursed;
        }
    });
    if relic == RELICS[0] && find(c).is_some_and(|i| i.spe <= 0) {
        candles(c).await?;
    }
    let Some(it) = find(c) else { return Ok(true) };
    let letter = it.letter.ok_or_else(|| Stop::Lacks(relic.to_string()))?;
    let near = |c: &Game| c.state.foes_in(2).count();
    let foes = near(c);
    Ok(match relic {
        Kind::SPE_BOOK_OF_THE_DEAD => {
            c.keys(format!("r{letter}")).await?;
            says(c, "You raised the dead")
        }
        Kind::BELL_OF_OPENING => {
            c.keys(format!(r"a{letter}\e\e\e")).await?;
            // It never rang: that tells nothing.
            if says(c, "can't handle") {
                return Err(Stop::Lacks("hand that holds silver".to_owned()).into());
            }
            it.spe > 0 && !says(c, "othing happens") && !says(c, "opens") && near(c) > foes
        }
        _ => {
            if !it.lit {
                c.keys(format!(r"a{letter}\e\e\e")).await?;
            }
            find(c).is_some_and(|i| i.cursed())
        }
    })
}

/// Finds out which relics are cursed, by copies that use them away from the square: the candles of a cursed Candelabrum go out as they are lit,
/// a cursed Book raises the dead (`spell.c` `deadbook`), and so does a cursed Bell with a charge, where another opens something or nothing
/// (`apply.c` `use_bell`).
pub async fn tell(g: &mut Game) -> Result<(), Halt> {
    const COPIES: usize = 12;
    if !RELICS.iter().all(|k| g.state.pack.holds(*k)) {
        return Ok(());
    }
    let set = g.copies(COPIES, "the relics tried", |i, c| {
        Box::pin(async move {
            c.copy = true;
            // One of the three each, as the dead that one raises break off the next.
            spoils(c, RELICS[i % 3]).await
        })
    });
    // As many say so as say no, for each of them.
    let mut votes = [0i32; 3];
    let judge = |t: &Tried<bool>| {
        if let Ok(bad) = t.out {
            votes[t.index % 3] += if bad { 1 } else { -1 };
        }
        Verdict::Never
    };
    set.best(judge).await;
    let bound: Vec<Kind> = (RELICS.into_iter().zip(votes))
        .filter(|(_, n)| *n > 0)
        .map(|(k, _)| k)
        .collect();
    tracing::info!(?bound, ?votes, "the relics tried");
    g.state.pack.learn(|i| {
        if bound.contains(&i.kind) {
            i.bless = Bless::Cursed;
        }
    });
    Ok(())
}

impl State {
    /// Whether it can take the relic in hand that it knows to be cursed. The Bell is of silver: a vampire, or whoever a werebeast has bitten, holds it
    /// on the vibrating square alone (`artifact.c` `retouch_object`). A Tourist read one scroll after another for whatever else she had in hand, and
    /// stood on the square with a cursed Bell.
    pub fn takes_bound(&self) -> bool {
        let bound = self.pack.find(|i| RELICS.contains(&i.kind) && i.cursed());
        let silver = bound.is_some_and(|i| i.kind == Kind::BELL_OF_OPENING);
        !silver || !self.hero.shuns_silver() || square(self) == Some(self.hero.at)
    }
}

/// Whether a relic is cursed, or may be since something cursed what the hero carries.
fn cursed(s: &State) -> bool {
    let hexed = s.hero.cursed_turn.is_some();
    s.pack
        .items
        .iter()
        .any(|i| (i.cursed() || hexed) && RELICS.contains(&i.kind))
}

/// Lifts the curse from the relics, which would spoil the ritual and raise the dead instead.
async fn clean(g: &mut Game) -> Result<(), Halt> {
    for _ in 0..4 {
        if !cursed(&g.state) {
            return Ok(());
        }
        if g.state.ruleset.finds_gear {
            if lift(g).await? {
                continue;
            }
            // Only maybe cursed: the ritual shows it.
            let known = g
                .state
                .pack
                .items
                .iter()
                .any(|i| i.cursed() && RELICS.contains(&i.kind));
            if known {
                break;
            }
            return Ok(());
        }
        let lift = |i: &Item| i.is(Kind::SCR_REMOVE_CURSE, Bless::Blessed);
        let letter = match g.state.pack.find(lift).and_then(|i| i.letter) {
            Some(l) => Some(l),
            None => take_out(g, lift, 1).await?,
        };
        if let Some(l) = letter {
            shelter(g).await?;
            g.keys(format!("r{l}")).await?;
        } else if !g
            .state
            .pack
            .items
            .iter()
            .any(|i| i.cursed() && RELICS.contains(&i.kind))
        {
            // Only maybe cursed: the ritual shows it.
            return Ok(());
        } else {
            obtain(g, Wish::stack(2, Bless::Blessed, Kind::SCR_REMOVE_CURSE)).await?;
        }
    }
    Err(Stop::Lacks(Kind::SCR_REMOVE_CURSE.to_string()).into())
}

/// Reads a scroll of remove curse that it holds or writes. One that is not blessed frees what is worn or wielded alone (`read.c`
/// `seffect_remove_curse`), so it takes a relic in hand. Says whether it read.
pub async fn lift(g: &mut Game) -> Result<bool, Halt> {
    let scroll = |s: &State| {
        s.pack
            .find(|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed())
            .cloned()
    };
    // One in its bag counts as held, and nobody makes another for it: four heroes stood on the square with four or more in there, and none was read
    // for up to half an hour.
    if scroll(&g.state).is_none() {
        let sound = |i: &Item| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed();
        match take_out(g, sound, 1).await {
            Err(Halt::Stopped(_)) => {}
            took => _ = took?,
        }
    }
    if scroll(&g.state).is_none() && Box::pin(bathe(g)).await? {
        return Ok(true);
    }
    if scroll(&g.state).is_none() && !g.copy {
        if g.state.blanks() == 0 {
            scribe::wash(g).await?;
        }
        ink::write(g, Kind::SCR_REMOVE_CURSE).await?;
    }
    clear_head(g).await?;
    if !g.state.takes_bound() {
        return Ok(false);
    }
    let Some((l, blessed)) = scroll(&g.state).and_then(|i| Some((i.letter?, i.bless == Bless::Blessed))) else {
        return Ok(false);
    };
    let relic = |i: &Item| RELICS.contains(&i.kind);
    let bound = g
        .state
        .pack
        .find(|i| relic(i) && i.cursed())
        .or_else(|| g.state.pack.find(relic));
    if let Some(r) = bound.and_then(|i| i.letter).filter(|_| !blessed) {
        g.keys(format!("w{r}")).await?;
    }
    g.keys(format!("r{l}")).await?;
    tracing::info!(blessed, said = ?g.state.view.messages, "lifted the curse of the relics");
    let spoiled = g.state.view.messages.iter().any(|m| m.contains("scroll disintegrates"));
    // Those that lay with it are cursed as well.
    g.state.pack.learn(|i| {
        if spoiled && i.kind == Kind::SCR_REMOVE_CURSE && i.letter == Some(l) {
            i.bless = Bless::Cursed;
        }
    });
    // Nothing tells which of them it was: with one scroll for all of them it goes on.
    if !blessed && !spoiled {
        g.state.hero.cursed_turn = None;
    }
    Ok(true)
}

/// Dips a relic that it knows to be cursed into holy water, which lifts that (`potion.c` `H2Opotion_dip`). A Priest carried four of those past Vlad, and
/// spent a sheet and a charge on a scroll. Says whether it did.
async fn bathe(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let bound = s.pack.find(|i| RELICS.contains(&i.kind) && i.cursed());
    match bound.and_then(|i| i.letter).filter(|_| s.ruleset.finds_gear) {
        Some(relic) => rinse(g, relic).await,
        None => Ok(false),
    }
}

/// Dips a cursed thing into holy water. Says whether it did.
pub async fn rinse(g: &mut Game, what: char) -> Result<bool, Halt> {
    let s = &g.state;
    let Some(water) = s.pack.holy() else {
        return Ok(false);
    };
    let held = s.pack.count_of(Kind::POT_WATER, Bless::Blessed);
    g.keys(r"#dip\r").await?;
    g.answer("want to dip?", what).await?;
    // A fountain or a pool underfoot is asked about first.
    g.answer(" into the ", "n").await?;
    g.answer("into?", water).await?;
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    let freed = g.state.pack.count_of(Kind::POT_WATER, Bless::Blessed) < held;
    g.state.pack.learn(|i| {
        if freed && i.letter == Some(what) {
            i.bless = Bless::Uncursed;
        }
    });
    tracing::info!(freed, said = ?g.state.view.messages, "dipped a cursed thing into holy water");
    Ok(freed)
}

/// Charges a Bell that has none left, by a wished scroll. Each ring at the square spends one of three.
async fn charge(g: &mut Game) -> Result<(), Halt> {
    let empty = |i: &&Item| i.kind == Kind::BELL_OF_OPENING && i.spe <= 0;
    let Some(bell) = g.state.pack.items.iter().find(empty).and_then(|i| i.letter) else {
        return Ok(());
    };
    let scroll = |i: &Item| i.kind == Kind::SCR_CHARGING && !i.cursed();
    if !g.state.pack.all().any(scroll) {
        obtain(g, Wish::stack(2, Bless::Blessed, Kind::SCR_CHARGING)).await?;
    }
    let letter = match g.state.pack.find(scroll).and_then(|i| i.letter) {
        Some(l) => Some(l),
        None => take_out(g, scroll, 1).await?,
    };
    let l = letter.ok_or_else(|| Stop::Lacks(Kind::SCR_CHARGING.to_string()))?;
    g.keys(format!("r{l}")).await?;
    g.answer("want to charge", bell).await.map(|_| ())
}

/// Lights the Candelabrum, rings the Bell and reads the Book in one go: the Bell's ring counts for five turns.
async fn ritual(g: &mut Game) -> Result<(), Halt> {
    let found = |k: Kind| {
        let item = g.state.pack.find(|i| i.kind == k)?;
        Some((item.letter?, item.lit))
    };
    let [Some((candles, lit)), Some((bell, _)), Some((book, _))] = RELICS.map(found) else {
        return Err(Stop::Lacks("relic of the invocation".to_owned()).into());
    };
    let light = if lit {
        String::new()
    } else {
        format!(r"a{candles}\e\e\e")
    };
    let rings = g.state.hero.turn;
    let near = g.state.foes_in(2).count();
    g.keys(format!(r"{light}a{bell}\e\e\e")).await?;
    // Here a cursed Bell raises the dead in place of its shrill sound, and does not count as rung (`apply.c` `use_bell`): the Book then finds
    // "something amiss" and names no curse, whichever of 64 copies reads it. One that was thrown off the square hears no shrill sound either.
    let s = &g.state;
    let says = |what: &str| s.view.messages.iter().any(|m| m.contains(what));
    let sounds = ["shrill sound", "makes no sound", "sound is muffled"]
        .into_iter()
        .any(says);
    let raised = says("You ring") && !sounds && square(s) == Some(s.hero.at) && s.foes_in(2).count() > near;
    if s.ruleset.finds_gear && raised {
        g.state.pack.learn(|i| {
            if i.kind == Kind::BELL_OF_OPENING {
                i.bless = Bless::Cursed;
            }
        });
        return Err(Stop::Lacks(Kind::SCR_REMOVE_CURSE.to_string()).into());
    }
    g.keys(format!("r{book}")).await?;
    // Whatever strikes the hero breaks the reading off, and it reads again while the ring still counts. An Archeologist whom a crowd met on the
    // square read once for each ring, in 64 copies, and none of them did it.
    const RINGS: i64 = 4;
    const READS: usize = 5;
    let reads = |s: &State| s.view.prompt.is_none() && s.view.status.is_some() && !s.invoked();
    for _ in 0..READS {
        if !reads(&g.state) || g.state.hero.turn > rings + RINGS {
            break;
        }
        g.keys(format!("r{book}")).await?;
    }
    Ok(())
}
