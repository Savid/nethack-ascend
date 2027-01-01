//! How it gets away from a fight it is losing: up the stairs, where only what stands beside it follows, or behind a name in the
//! dust.

use super::live::shifted;
use super::loot::{brass, plays};
use super::quest::undead;
use super::scribe;
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, Dir, Place, Square};
use crate::guard::prayer_heard;
use crate::kit::Goal;
use crate::legs::climb;
use crate::map::route::route;
use crate::map::{Level, Terrain};
use crate::moves::beside;
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::state::{Bless, Form, Item, State};
use crate::text::{Conditions, Hunger};

/// How far the stairs may be.
const FAR: usize = 14;

impl State {
    /// The stairs up, if it is safe up there: those to Medusa's level end before her.
    pub fn refuge(&self) -> Option<Square> {
        let place = self.hero.place;
        let above = Place::new(place.branch, place.level.saturating_sub(1));
        let hers = self.dungeon.level(above).is_some_and(|l| l.isles());
        // Those out of the Valley end before the Castle's moat, with all of the Castle to cross again.
        let gate = place == Place::new(Branch::Gehennom, 1);
        self.level().and_then(|l| l.up()).filter(|_| !hers && !gate)
    }

    /// Whether all that it wants next lies further down: out of Vlad's Tower with what he had, and on to the vibrating square.
    pub fn bound_down(&self) -> bool {
        let relics = self.pack.relics();
        let there = matches!(self.hero.place.branch, Branch::Vlad | Branch::Gehennom);
        there && relics.candelabrum && !relics.amulet && !self.invoked() && !self.climbs_back()
    }

    /// Who stands about the hero, for the log.
    pub fn about(&self) -> String {
        let name = |s: Option<Species>| s.map_or("?", |s| s.info().names[0]);
        self.foes_in(5)
            .map(|m| format!("{} {}", name(m.species), m.at.dist(self.hero.at)))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// What stands about the hero takes in a few turns of the HP it has, in hundredths.
    pub fn risk(&self) -> i64 {
        let hits: i64 = self
            .foes_in(2)
            .map(|m| m.species.map_or(20, |s| i64::from(s.info().hit)))
            .sum();
        (200 * hits / i64::from(self.hero.hp.max(1))).min(400)
    }

    /// Whether something strikes it that it does not see. A search shows where that stands. A fall to a level hurts too.
    pub fn beset(&self) -> bool {
        let struck = |t| self.hero.turn <= t + 2 && t > self.shown.arrived;
        self.hero.struck.is_some_and(struck) && !self.pressed(2)
    }

    /// Whether one is near whose touch and hiss turn to stone.
    pub fn petrifies(&self, r: u8) -> bool {
        self.foes_in(r).any(|m| m.stones())
    }

    fn loses(&self) -> bool {
        // One that takes a fifth of its HP a turn is left while there is HP to get away with.
        // A worm turns to stone at its first bite of a cockatrice: one stood beside one, by the ladder, for four minutes.
        let stones = self.hero.form == Some(Form::Worm) && self.foes_in(1).any(Monster::stones);
        (self.hero.below(45) || self.risk() >= 40 || stones) && self.pressed(2) && !self.view.engulfed
    }

    /// Whether it stands on that name, and nobody beside it strikes all the same.
    pub fn warded(&self) -> bool {
        self.here("Elbereth") && !self.view.engulfed && !self.foes_in(1).any(Monster::defies_elbereth)
    }

    /// Whether what is near keeps off that name (`monmove.c` `onscary`).
    pub fn heeds(&self) -> bool {
        let bold = |s: Species| s.info().class == "HUMAN" || s.info().names[0] == "minotaur";
        let mut near = self.foes_in(3);
        near.all(|m| !m.species.is_some_and(bold)) && self.bare(self.hero.at) && self.pack.free_hand()
    }
}

/// Whether a vault's guard asks who it is: the one name he takes sends him off again (`vault.c`).
pub fn guarded(s: &State) -> bool {
    s.view.prompt.as_deref().is_some_and(|p| p.contains("who are you"))
}

impl Level {
    /// Whether it is Medusa's: water all round.
    pub fn isles(&self) -> bool {
        self.place.branch == Branch::Doom
            && self.place.level >= 21
            && self.special != "castle"
            && (self.special == "medusa" || self.squares(Terrain::Water).count() > 90)
    }
}

/// Gets away, if it has to and can, by the stairs up first if it `rises`. Says whether it did something.
pub async fn away(g: &mut Game, rises: bool) -> Result<bool, Halt> {
    if !g.state.loses() {
        return Ok(false);
    }
    // Back up to his throne leads nowhere: heroes with the candles went from one ladder to the other till they died.
    let done = g.state.in_branch(Branch::Vlad) && g.state.bound_down() && g.state.candled();
    if rises && !done && up(g).await? || down(g).await? || !done && up(g).await? {
        return Ok(true);
    }
    // One that is whole gains nothing behind a name. It wrote on beside a foe asleep, turn after turn.
    if !g.state.heeds() || !g.state.hero.below(80) || !g.state.engraves() {
        return Ok(false);
    }
    write(g).await?;
    for _ in 0..10 {
        let hp = g.state.hero.hp;
        if !g.state.hero.below(80) || g.state.hero.hunger >= Hunger::Weak {
            break;
        }
        g.play(Request::Rest { count: 10, near: None }).await?;
        if g.state.hero.hp < hp - 5 {
            break;
        }
    }
    Ok(true)
}

/// Zaps a wand of digging at the floor of a fight that it is losing till turn `end`, an empty one, too: one zap in 121 has a charge more
/// (`zap.c` `zappable`). Heroes came to the mazes with all their wands spent, and nothing else gets one away from a minotaur.
pub async fn wrest(c: &mut Game, end: i64) -> Result<(), Halt> {
    let place = c.state.hero.place;
    let wand = |s: &State| {
        let hands = s.hero.form.is_none_or(Form::hands) && s.view.prompt.is_none();
        let bores = hands && s.level().is_some_and(Level::digs_down) && !s.pack.relics().amulet;
        s.pack
            .find(|i| i.kind == Kind::WAN_DIGGING)
            .filter(|_| bores && s.loses() && s.hero.turn < end && s.hero.place == place)
            .and_then(|i| i.letter)
    };
    while let Some(l) = wand(&c.state) {
        c.keys(format!("z{l}>")).await?;
    }
    Ok(())
}

/// Goes up the stairs, where only what stands beside it follows. Says whether it did.
pub async fn up(g: &mut Game) -> Result<bool, Halt> {
    let from = g.state.hero.place;
    // Out of a besieged Quest the portal is the way, and nobody follows through that but who stands beside it.
    if from == Place::new(Branch::Quest, 1) {
        let Some(portal) = g.state.portal_here() else {
            return Ok(false);
        };
        dash(g, portal).await?;
        return Ok(g.state.hero.place != from);
    }
    let Some(up) = g.state.refuge().filter(|_| from.level > 1) else {
        return Ok(false);
    };
    if !dash(g, up).await? {
        return Ok(false);
    }
    g.keys("<").await?;
    Ok(g.state.hero.place != from)
}

/// Goes down in Vlad's Tower with what he had, and further on in Gehennom, where only what stands beside it follows. No stairs lead up
/// from his throne: heroes with all seven candles stood on the ladder there and fought a dragon till they died. Says whether it did.
pub async fn down(g: &mut Game) -> Result<bool, Halt> {
    let (s, from) = (&g.state, g.state.hero.place);
    let last = s.dungeon.vibrating() == Some(from);
    let way = s
        .level()
        .and_then(|l| l.way(false).map(|w| w.at).or_else(|| l.way_into(Branch::Gehennom)));
    let Some(way) = way.filter(|_| s.bound_down() && !last) else {
        return Ok(false);
    };
    if !dash(g, way).await? {
        return Ok(false);
    }
    g.keys(">").await?;
    Ok(g.state.hero.place != from)
}

/// Goes straight to a square, past what stands beside it, and cuts down what stands in the way.
pub async fn dash(g: &mut Game, to: Square) -> Result<bool, Halt> {
    let from = g.state.hero.place;
    for _ in 0..FAR {
        let s = &g.state;
        if s.hero.at == to {
            return Ok(true);
        }
        let Some(path) = s.level().and_then(|l| route(l, s.hero.at, to, &s.way(&s.boulders()))) else {
            return Ok(false);
        };
        let open = |q: &Square| {
            let shut = matches!(s.level().map(|l| l.terrain(*q)), Some(Terrain::Door(_)));
            s.monster_at(*q).is_none() && !shut
        };
        if path.len() > FAR || s.spared().contains(&path[0].1) {
            return Ok(false);
        }
        let first = path[0].0;
        let request = if s.monster_at(path[0].1).is_some() {
            let hp = 0;
            Request::Fight {
                direction: first,
                count: 2,
                hp,
            }
        } else if !open(&path[0].1) {
            Request::keys(first.key())
        } else {
            let keys = path.iter().take_while(|(_, q)| open(q)).map(|(d, _)| *d).collect();
            Request::Steps { keys, near: None }
        };
        g.play(request).await?;
        if g.state.hero.place != from {
            return Ok(false);
        }
    }
    Ok(false)
}

/// Writes the name in the dust underfoot.
pub async fn write(g: &mut Game) -> Result<(), Halt> {
    g.keys("E-").await?;
    for _ in 0..5 {
        let Some(asked) = g.state.view.prompt.clone() else {
            break;
        };
        let keys = match () {
            _ if asked.contains("add to the current") => "n",
            _ if asked.contains("want to write") || asked.contains("want to engrave") => r"Elbereth\r",
            _ if asked.contains('?') => r"\e",
            _ => " ",
        };
        g.keys(keys).await?;
    }
    Ok(())
}

/// Rests behind that name till it has `part` hundredths of its HP, with no blow, which would wipe it out. Says whether it did.
pub async fn shelter(g: &mut Game, part: i32) -> Result<bool, Halt> {
    let (turn, mut written, hp) = (g.state.hero.turn, 0, g.state.hero.hp);
    for _ in 0..80 {
        if !g.state.hero.below(part) || g.state.hero.hunger >= Hunger::Weak {
            break;
        }
        // Somebody strikes it all the same.
        if g.state.hero.hp < hp - 15 {
            break;
        }
        if !g.state.warded() {
            if written >= 5 || !ward(g).await? {
                break;
            }
            written += 1;
            continue;
        }
        match g.play(Request::Rest { count: 20, near: None }).await {
            // Near is not beside: a minotaur over the moat is no reason to stay hurt.
            Err(Halt::Refused(_)) => match g.keys("ssss").await {
                Err(Halt::Refused(_)) => break,
                waited => waited?,
            },
            rested => rested?,
        }
    }
    Ok(g.state.hero.turn > turn)
}

/// Writes it where it stands, unless it reads it there or somebody near does not heed it. Says whether it did.
pub async fn ward(g: &mut Game) -> Result<bool, Halt> {
    // A dragon tried it again and again, and took what never happened for its move.
    if g.state.here("Elbereth") || !g.state.heeds() || !g.state.engraves() {
        return Ok(false);
    }
    write(g).await?;
    Ok(true)
}

impl State {
    /// The instrument that it blows at who comes, a bugle only where it `wakes` soldiers or nobody that minds.
    fn loud(&self, wakes: bool) -> Option<char> {
        self.pack.find(|i| self.sounds(i, wakes)).and_then(|i| i.letter)
    }

    fn sounds(&self, i: &Item, wakes: bool) -> bool {
        let plain = [Kind::BUGLE, Kind::WOODEN_FLUTE, Kind::WOODEN_HARP];
        let bugle = i.name.contains("bugle");
        // A Valkyrie in a crowd played a wooden harp in 53 of 173 sets of copies, 79 s: the copies that did had lost the least by their first turn.
        let dull = plain.contains(&i.kind) || self.found.toneless.contains(&i.id);
        plays(i) && (wakes && bugle || !dull && !bugle)
    }

    /// The bugle, or else the horn, that it blows at the crowd of Orcus' town on the way up. Of 42 heroes that came into the Valley with one 32 had none
    /// any more as they took the Amulet: they laid it down with what weighed on them, as the drawbridge was behind them.
    pub fn trumpet(&self) -> Option<&Item> {
        let blown = |i: &&Item| brass(&i.name) && self.sounds(i, true) && !i.name.contains("unpaid");
        let all = self.pack.items.iter().filter(blown);
        all.min_by_key(|i| (!i.name.contains("bugle"), i.id))
    }

    /// Whether that town is still before a hero that finds its gear, or about it.
    fn town_to_come(&self) -> bool {
        self.ruleset.finds_gear && (!self.pack.relics().amulet || climb::town_ahead(self))
    }

    /// Whether it lacks one, with the Castle's wand in hand or used up. Before that it looks for whatever plays the tune.
    pub fn mute(&self) -> bool {
        self.town_to_come() && self.reached.contains(&Goal::Wand) && self.trumpet().is_none()
    }

    /// Whether it keeps a thing for that crowd: that bugle or horn, and scrolls of taming with what confuses it.
    pub fn for_town(&self, i: &Item) -> bool {
        let tames = |i: &Item| i.kind == Kind::SCR_TAMING && !i.cursed();
        let dazes = i.kind == Kind::POT_CONFUSION || i.kind == Kind::SCR_CONFUSE_MONSTER && !i.cursed();
        let calms = || tames(i) || dazes && self.pack.find(tames).is_some();
        self.town_to_come() && (self.trumpet().is_some_and(|t| t.id == i.id) || calms())
    }
}

/// Blows an instrument at who comes, with no tune in mind. What a horn sends to flight for tens of turns is all within some eleven
/// squares, soldiers and minotaurs too (`music.c`). The hero does not know which horn, flute or harp it holds. A bugle only `wakes` soldiers. For copies alone.
pub async fn blow(c: &mut Game, wakes: bool) -> Result<bool, Halt> {
    let s = &c.state;
    let near = s.foes_in(7).min_by_key(|m| m.at.dist(s.hero.at));
    let dir = near.and_then(|m| s.hero.at.toward(m.at)).unwrap_or(Dir::J);
    let Some(l) = s.loud(wakes).filter(|_| !s.view.engulfed) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    match c.keys(format!("a{l}")).await {
        Err(Halt::Refused(_)) => return Ok(false),
        taken => taken?,
    }
    for _ in 0..3 {
        let Some(asked) = c.state.view.prompt.clone() else {
            break;
        };
        let keys = match () {
            _ if asked.contains("Improvise") => "y".to_owned(),
            _ if asked.contains("direction") => dir.key().to_string(),
            _ => r"\e".to_owned(),
        };
        c.keys(keys).await?;
    }
    Ok(c.state.hero.turn > turn)
}

/// What the game says was done to a crowd just now.
pub fn calmed(s: &State) -> Option<&'static str> {
    const TOLD: [(&str, &str); 5] = [
        ("neighborhood ", "taming"),
        ("Nothing interesting ", "taming"),
        ("You turn the pages of the Book of the Dead", "the Book"),
        ("You extract a loud", "a bugle"),
        ("You produce a frightful, grave", "a horn"),
    ];
    let said = |w: &str| s.view.messages.iter().any(|m| m.contains(w));
    TOLD.iter().find(|(w, _)| said(w)).map(|(_, by)| *by)
}

impl State {
    /// The blessed Book of the Dead, where it makes peace in Orcus' town: one of the undead, or what may be a vampire in another shape, is hostile and
    /// within two squares. None of those that it sees resists that, and in the dark it sees only what is beside it (`spell.c` `deadbook`).
    pub fn recites(&self) -> Option<char> {
        let shapes = [Species::VAMPIRE_BAT, Species::FOG_CLOUD, Species::WOLF];
        // One that it cannot name, as it sees things or sees nobody there, is most likely one of them too.
        let may = |m: &Monster| m.species.is_none() || undead(m) || m.is(&shapes);
        let shown = self.view.prompt.is_none() && !self.view.engulfed && !self.hero.is(Conditions::BLIND);
        let near = || self.foes_in(2).any(may);
        let book = self.pack.find(|i| i.is(Kind::SPE_BOOK_OF_THE_DEAD, Bless::Blessed))?;
        book.letter.filter(|_| climb::in_town(self) && shown && near())
    }
}

/// Reads that book till none of them is hostile. A blow breaks off the reading, and the book stays what it is. For copies alone.
pub async fn recite(c: &mut Game, read: &mut i64) -> Result<bool, Halt> {
    const READS: usize = 6;
    /// What is no vampire after all is no reason to read again at once.
    const LASTS: i64 = 5;
    let turn = c.state.hero.turn;
    if turn < *read + LASTS {
        return Ok(false);
    }
    for _ in 0..READS {
        let Some(l) = c.state.recites() else { break };
        c.keys(format!("r{l}")).await?;
    }
    *read = c.state.recites().map_or(0, |_| c.state.hero.turn);
    Ok(c.state.hero.turn > turn)
}

/// The next move by which a copy calms the crowd about it in Orcus' town, if it holds what does that. Says whether it made one.
pub async fn quiet(c: &mut Game, read: &mut i64) -> Result<bool, Halt> {
    Ok(scribe::soothe(c).await? || recite(c, read).await?)
}

/// Has copies calm the crowd about it in Orcus' town, and sees how they fare for some turns beside others that only wait. Where its stairs up are not known
/// no copy walks to them, and heroes stood by the stairs down till they were dead. Says whether the game did as one that calmed it.
pub async fn hush(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 32;
    const MOVES: usize = 4;
    const STAYS: usize = 4;
    /// The turns till it asks again.
    const AGAIN: i64 = 5;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let town = shown && s.pack.relics().amulet && climb::in_town(s);
    let blows = s.loud(true).is_some() && s.foes_in(2).count() > 1;
    let holds = s.soothes_by().is_some() || s.recites().is_some() || blows;
    if g.copy || !town || !holds || s.hero.turn < s.found.hushed {
        return Ok(false);
    }
    let set = g.copies(COPIES, "a crowd calmed", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let (mut read, mut blown) = (0, 0);
            for _ in 0..MOVES {
                if i % 4 == 0 || !quiet(c, &mut read).await? && !scare(c, &mut blown).await? {
                    break;
                }
            }
            let steps = c.log().len();
            for _ in 0..STAYS {
                c.keys("ms").await?;
            }
            Ok(steps)
        })
    });
    let judge = |t: &Tried<usize>| match t.out {
        Ok(_) if !t.died() => Verdict::Worth(i64::from(t.state.hero.hp) - t.state.harm()),
        _ => Verdict::Never,
    };
    let best = set.best(judge).await;
    let calms = best.as_ref().is_some_and(|t| t.index % 4 > 0);
    tracing::info!(calms, lives = best.is_some(), foes = %g.state.about(), hp = g.state.hero.hp, "copies calm a crowd");
    if let Some(best) = best.filter(|_| calms) {
        let mut log = best.log;
        log.truncate(best.out.unwrap_or(0));
        g.replay(log).await?;
    }
    g.state.found.hushed = g.state.hero.turn + AGAIN;
    Ok(calms)
}

/// Blows a horn where a crowd stands about a hero that finds its gear, and none was blown for some turns. What flees strikes no blow. In Orcus' town a
/// bugle does as well: no soldier is there to wake, and what else hears it near by flees as from a horn (`music.c` `awaken_soldiers`).
pub async fn scare(c: &mut Game, blown: &mut i64) -> Result<bool, Halt> {
    /// One in 25 that flee stops at it each turn (`monmove.c` `m_move`), and others come.
    const LASTS: i64 = 8;
    let s = &c.state;
    let hands = s.hero.form != Some(Form::Worm);
    if !s.ruleset.finds_gear || !hands || s.hero.turn < *blown + LASTS || s.foes_in(2).count() < 2 {
        return Ok(false);
    }
    *blown = s.hero.turn;
    let wakes = climb::in_town(s);
    blow(c, wakes).await
}

/// Zaps a ray of sleep, or else of death or cold, the way where most that are awake stand in line: priests have nothing against sleep but
/// their luck, and lie for some eighty turns (`zap.c` `sleep_monst`). The `nth` best way, for copies alone.
pub async fn lull(c: &mut Game, nth: usize) -> Result<bool, Halt> {
    const FAR: u8 = 8;
    let s = &c.state;
    let kinds = [Kind::WAN_SLEEP, Kind::WAN_DEATH, Kind::WAN_COLD];
    let wand = |k: &Kind| s.pack.find(|i| i.kind == *k && i.spe != 0).and_then(|i| i.letter);
    let Some(l) = kinds
        .iter()
        .find_map(wand)
        .filter(|_| !s.view.engulfed && s.view.prompt.is_none())
    else {
        return Ok(false);
    };
    let at = s.hero.at;
    let awake = |m: &&Monster| m.hostile() && !m.still && m.at.dist(at) <= FAR;
    let mut ways: Vec<(usize, Dir)> = Vec::new();
    // In the rock a ray turns back at once.
    for m in s.view.monsters.iter().filter(awake).filter(|m| s.clear_to(m.at)) {
        let Some(dir) = at.toward(m.at) else { continue };
        match ways.iter_mut().find(|w| w.1 == dir) {
            Some(w) => w.0 += 1,
            None => ways.push((1, dir)),
        }
    }
    ways.sort_by_key(|w| std::cmp::Reverse(w.0));
    let beside = s.foes_in(1).any(|m| awake(&m));
    let Some((_, dir)) = ways.get(nth % 2).or(ways.first()).filter(|w| w.0 > 1 || beside) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    match c.keys(format!("z{l}{}", dir.key())).await {
        Err(Halt::Refused(_)) => {}
        zapped => zapped?,
    }
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    Ok(c.state.hero.turn > turn)
}

/// The charges of a wand of striking that no fight has: the hidden doors around the Amulet open to its force. Fights that had none of it cost
/// ten of 62 heroes the Castle's wand, and those that leave two cost none.
const SPARED: i16 = 2;

/// Zaps a wand at who comes, the `nth` of all it may be good for: most of them it does not know till then. For copies alone.
pub async fn zap(c: &mut Game, nth: usize) -> Result<bool, Halt> {
    let s = &c.state;
    if s.view.engulfed || !s.pressed(4) {
        return Ok(false);
    }
    let idle = [
        Kind::WAN_DIGGING,
        Kind::WAN_WISHING,
        Kind::WAN_OPENING,
        Kind::WAN_CREATE_MONSTER,
        // Its charges are the bodies the hero goes on in, and what it hits here comes back as a dragon as well as a newt. Heroes with two such wands or
        // more kept one, and put 302 of 1,402 charges into the crowd.
        Kind::WAN_POLYMORPH,
    ];
    let good = |i: &&Item| {
        i.kind.class() == Class::Wand
            && !idle.contains(&i.kind)
            && i.spe != 0
            && (i.kind != Kind::WAN_STRIKING || i.spe > SPARED)
            && s.granter().is_none_or(|w| w.id != i.id)
    };
    let of = |fit: &dyn Fn(&Item) -> bool| {
        let all = s.pack.items.iter().filter(good).filter(|i| fit(i));
        all.filter_map(|i| i.letter).collect()
    };
    // Its force is kept for the Castle by one with nothing to play a tune on: a real hero stood there with an empty wand. And a stray
    // blow of it would break the bridge that a tune lets down and shuts. Past the Castle it is for the hidden doors of the Sanctum.
    let plays = s.pack.find(plays).is_some() && !s.reached.contains(&Goal::Wand);
    let wands: Vec<char> = match (plays, s.at_castle()) {
        (false, _) => of(&|i| i.kind != Kind::WAN_STRIKING),
        (true, true) => of(&|i| i.kind != Kind::WAN_STRIKING && !i.kind.is_unknown()),
        (true, false) => of(&|_| true),
    };
    let near = s.foes_in(4).filter_map(|m| s.hero.at.toward(m.at));
    let line = near.max_by_key(|d| s.foes_in(7).filter(|m| s.hero.at.toward(m.at) == Some(*d)).count());
    let (Some(l), Some(dir)) = (wands.get(nth % wands.len().max(1)).copied(), line) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    match c.keys(format!("z{l}")).await {
        Err(Halt::Refused(_)) => return Ok(false),
        zapped => zapped?,
    }
    if c.state.view.prompt.as_deref().is_some_and(|p| p.contains("direction")) {
        // The last rays of death are kept for others than who stands there.
        match c.keys(dir.key()).await {
            Err(Halt::Refused(_)) => {}
            zapped => zapped?,
        }
    }
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    Ok(c.state.hero.turn > turn)
}

/// Takes its own weapon in hand again, after a dig: a pick-axe hits seldom and lightly.
pub async fn arm(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let held = s.pack.wielded();
    let free = held.is_none_or(|w| !w.cursed()) && !s.hero.polymorphed && !s.view.engulfed;
    // Nobody strikes a cockatrice with a bare hand, and heroes with nothing in theirs stood beside one till they were stone. Anything
    // will do.
    if s.petrifies(3) && s.pack.armor(Slot::Gloves).is_none() {
        let any = s
            .pack
            .items
            .iter()
            .filter(|i| !i.on() && i.letter.is_some() && !i.name.contains("unpaid"));
        let any = any.filter(|i| matches!(i.kind.class(), Class::Weapon | Class::Tool | Class::Wand));
        let best = any.max_by_key(|i| (s.cuts(i), i.kind.class() == Class::Weapon, i.weight()));
        let Some(l) = best.and_then(|i| i.letter).filter(|_| free && held.is_none()) else {
            return Ok(false);
        };
        g.keys(format!("w{l}")).await?;
        return Ok(g.state.pack.wielded().is_some());
    }
    if s.pressed(6) { ready(g).await } else { Ok(false) }
}

/// Sees in a copy whether the weapon that it would take in hand next sticks to that, and counts that one as cursed. Twelve heroes of 104 had such a one
/// in hand, that kept them from digging with what they carried.
pub async fn prove(g: &mut Game) -> Result<(), Halt> {
    let s = &g.state;
    let held = s.pack.wielded();
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let free = shown && held.is_none_or(|w| !w.cursed()) && !s.hero.polymorphed;
    let now = held.map_or(0, |w| s.cuts(w));
    let told = |i: &Item| ["uncursed", "blessed"].iter().any(|w| i.name.contains(w));
    let new = |i: &&Item| !g.copy && free && s.cuts(i) > now && !told(i) && !s.found.plain.contains(&i.id);
    let Some((id, l)) = s.weapon().filter(new).and_then(|i| Some((i.id, i.letter?))) else {
        return Ok(());
    };
    let mut sticks = false;
    let set = g.copies(1, "a weapon", move |_, c| {
        Box::pin(async move {
            c.copy = true;
            c.keys(format!("w{l}")).await
        })
    });
    let judge = |t: &Tried<()>| {
        sticks = t.state.clings();
        Verdict::Never
    };
    set.best(judge).await;
    if sticks {
        tracing::info!(weapon = %l, text = %g.state.progress().summary, "a weapon that would stick to its hand");
        g.state.pack.learn(|i| {
            if i.id == id {
                i.bless = Bless::Cursed;
            }
        });
    } else {
        g.state.found.plain.insert(id);
    }
    Ok(())
}

/// Takes its own weapon in hand, whoever is near. Says whether it did.
pub async fn ready(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let held = s.pack.wielded();
    let free = held.is_none_or(|w| !w.cursed()) && !s.hero.polymorphed && !s.view.engulfed;
    let now = held.map_or(0, |w| s.cuts(w));
    // A bow is no weapon either: two Monks beat about them with theirs at half of all their saves.
    if s.martial() && free && held.is_some() {
        g.keys("w-").await?;
        return Ok(g.state.pack.wielded().is_none());
    }
    // Iron makes two of a pudding.
    let now = if s.by_pudding() && held.is_some_and(Item::iron) {
        0
    } else {
        now
    };
    let own = s
        .weapon_now()
        .filter(|w| free && s.cuts(w) > now)
        .and_then(|i| i.letter);
    let Some(l) = own else { return Ok(false) };
    g.keys(format!("w{l}")).await?;
    Ok(g.state.pack.wielded().is_some_and(|w| w.letter == Some(l)))
}

/// Fights what stands beside the hero, and gets away from it when that goes badly.
pub async fn stand(g: &mut Game) -> Result<bool, Halt> {
    if guarded(&g.state) {
        g.keys(r"Croesus\r").await?;
        return Ok(true);
    }
    if away(g, false).await? {
        return Ok(true);
    }
    // A god cures it of the beast it turns into, whose load would crush it, and of what kills it soon (`pray.c`).
    let beast = g.state.hero.lycanthrope && !g.state.pressed(3);
    let dying = g.state.hero.is(Conditions::DEADLY);
    if (beast || dying) && prayer_heard(&g.state) {
        g.keys(r"#pray\ry").await?;
        return Ok(true);
    }
    arm(g).await?;
    match crate::moves::steady(g).await {
        Err(Halt::Stopped(why)) if beside(&g.state).is_some() => {
            if away(g, false).await? {
                Ok(true)
            } else {
                Err(why.into())
            }
        }
        done => done.map(|()| false),
    }
}
