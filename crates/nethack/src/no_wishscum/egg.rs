//! Eggs that a heroine lays as a cockatrice (`sit.c` `lay_an_egg`), and throws: whoever one hits turns to stone, but for the few that resist it
//! (`uhitm.c` `case EGG`). The game itself lays them, and copies throw them as they fight with anything else. Each that breaks on somebody costs
//! a point of Luck, which comes back every 600 turns: from two down a dazed leap goes where it was asked to one time in 200 in place of one in
//! five (`teleport.c`, `rnd.c` `rnl`), and with any less than none what is wished for as blessed comes cursed (`objnam.c`).

use super::{brawl, loot, shape};
use crate::data::Kind;
use crate::geom::{Dir, Spot, Square};
use crate::machine::Step;
use crate::map::Terrain;
use crate::map::route::Reach;
use crate::moves::{take_out, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Form, Item, State};
use crate::text::{Conditions, Hunger, Load};

/// A loose one hatches after 151 turns or a few more (`timeout.c` `attach_egg_hatch_timeout`), and it takes some 60 to be fit to go on. One in a
/// bag never does.
const LOOSE: u32 = 4;
const BAGGED: u32 = 10;
/// How far one is thrown.
const FAR: u8 = 6;

impl Item {
    fn stones(&self) -> bool {
        self.kind == Kind::EGG && self.name.contains("cockatrice")
    }

    /// Whether it is a bag that eggs keep in.
    fn keeps(&self) -> bool {
        matches!(self.kind, Kind::SACK | Kind::OILSKIN_SACK | Kind::BAG_OF_HOLDING) && !self.cursed()
    }
}

impl State {
    /// The eggs it holds that turn to stone whom they hit.
    pub fn eggs(&self) -> u32 {
        self.pack.sum(Item::stones)
    }

    /// The way an egg goes to a square, with nobody and no wall before it.
    pub fn throw_to(&self, at: Square) -> Option<Dir> {
        let me = self.hero.at;
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        let able = hands && self.view.prompt.is_none() && !self.view.engulfed && self.eggs() > 0;
        let dir = me.toward(at).filter(|_| able && me != at && me.dist(at) <= FAR)?;
        let level = self.level()?;
        let free = |q: Square| level.open(q) && self.monster_at(q).is_none();
        (1..i16::from(me.dist(at)))
            .all(|n| me.step(dir, n).is_some_and(free))
            .then_some(dir)
    }

    /// Whether it lays some now: with a charge for the next body too, and nobody near.
    pub fn broods(&self) -> bool {
        let able = self.ruleset.finds_gear && self.chooses();
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        let rich = self.pack.charges(Kind::WAN_POLYMORPH) > 1;
        let calm = !self.met(3) && self.view.prompt.is_none() && !self.view.engulfed && !self.hero.floats();
        let sees = !self.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        able && hands && rich && calm && sees && self.hero.hunger < Hunger::Hungry && self.eggs() == 0
    }

    /// The nearest bare square for her pack, with another beside it to lay on.
    fn nest(&self) -> Option<Square> {
        const NEAR: u32 = 30;
        let level = self.level()?;
        let reach = Reach::new(level, self.hero.at, &self.way(&[]));
        let floor = level.squares(Terrain::Floor).filter(|q| self.lays_on(*q));
        let floor = floor.filter(|q| self.beside_nest(*q).is_some());
        let near = floor.filter_map(|q| Some((reach.cost(q)?, q))).min();
        near.filter(|(cost, _)| *cost < NEAR).map(|(_, q)| q)
    }

    fn lays_on(&self, q: Square) -> bool {
        self.bare(q) && !self.found.things.contains_key(&(q.cell() as u16)) && !self.boulders().contains(&q)
    }

    /// The square she lays on, with a wall to kick: what lies underfoot is sat upon, and no egg comes of that.
    fn beside_nest(&self, nest: Square) -> Option<Square> {
        let fits = |q: &Square| self.lays_on(*q) && self.wall_by(*q).is_some();
        nest.around().map(|(_, q)| q).find(fits)
    }

    fn wall_by(&self, q: Square) -> Option<Dir> {
        let level = self.level()?;
        let wall = |(_, w): &(Dir, Square)| level.terrain(*w) == Terrain::Wall;
        q.around().find(wall).map(|(d, _)| d)
    }
}

/// Lays eggs, and is herself again: she puts her pack down, for so small a body does not move under it, lays beside it, kicks a wall till the
/// body is gone, and takes up what she had. Whatever breaks it off, the next call goes on from there. Says whether it did something.
pub async fn brood(g: &mut Game) -> Result<bool, Halt> {
    const ROUNDS: usize = 150;
    if g.copy {
        return Ok(false);
    }
    if g.state.found.nest.is_none() && !g.state.broods() {
        tracing::debug!(eggs = g.state.eggs(), near = g.state.met(3), hunger = ?g.state.hero.hunger, charges = g.state.pack.charges(Kind::WAN_POLYMORPH), "lays no eggs now");
        return Ok(false);
    }
    if g.state.found.nest.is_none() {
        let Some(at) = g.state.nest() else {
            tracing::info!(text = %g.state.progress().summary, "no floor to lay on");
            return Ok(false);
        };
        if g.state.hero.at != at {
            walk(g, at, "floor to lay on").await?;
        }
        if g.state.hero.at != at || !g.state.broods() || !shape::turn(g, Form::Cockatrice).await? {
            return Ok(false);
        }
        g.state.found.nest = Some(g.state.spot());
    }
    let begun = g.state.hero.turn;
    for _ in 0..ROUNDS {
        let Some(nest) = g.state.found.nest else { break };
        if !g.state.on_level(nest.place) {
            (g.state.found.nest, g.state.found.laid_eggs) = (None, 0);
            break;
        }
        if g.state.view.prompt.is_some() {
            g.keys(r"\e").await?;
        }
        if g.state.hero.form == Some(Form::Cockatrice) {
            sit(g, nest).await?;
        } else if !gather(g, nest).await? {
            break;
        }
    }
    tracing::info!(turns = g.state.hero.turn - begun, eggs = g.state.eggs(), done = g.state.found.nest.is_none(), form = ?g.state.hero.form, hunger = ?g.state.hero.hunger, foes = %g.state.about(), text = %g.state.progress().summary, "laid eggs");
    Ok(true)
}

/// One step of hers as a cockatrice.
async fn sit(g: &mut Game, nest: Spot) -> Result<(), Halt> {
    let s = &g.state;
    let at = s.hero.at;
    if at == nest.at && s.pack.items.iter().any(|i| !i.on()) {
        if g.state.found.hoard.is_empty() {
            g.state.found.hoard = g.state.pack.items.clone();
        }
        // Past the guard, which keeps the relics.
        for keys in [r"Da\r", r".\r"] {
            let request = Request::keys(keys).json();
            g.replay(vec![Step { request, expect: None }]).await?;
        }
        tracing::info!(left = g.state.pack.items.len(), laid = g.state.found.laid_eggs, said = ?g.state.view.messages, "laid her pack down");
        return Ok(());
    }
    if at == nest.at {
        let to = s.beside_nest(at).and_then(|q| at.toward(q));
        let to = to.ok_or_else(|| Stop::NoWay("a square to lay on".to_owned()))?;
        return g.keys(to.key()).await;
    }
    let most = if s.found.hoard.iter().any(Item::keeps) {
        BAGGED
    } else {
        LOOSE
    };
    // A few eggs are a load for her.
    if s.hero.hunger < Hunger::Hungry && s.found.laid_eggs < most && s.hero.load < Load::Stressed {
        g.keys(r"#sit\r").await?;
        let said = |s: &State, what: &str| s.view.messages.iter().any(|m| m.contains(what));
        if said(&g.state, "You lay an egg") {
            g.state.found.laid_eggs += 1;
        }
        if said(&g.state, "You lay an egg") || said(&g.state, "You sit on") {
            g.keys(",").await?;
        }
        tracing::debug!(eggs = g.state.eggs(), said = ?g.state.view.messages, "sat");
        return Ok(());
    }
    if let Some(dir) = at.toward(nest.at).filter(|_| s.eggs() > 0 && at.beside(nest.at)) {
        return g.keys(dir.key()).await;
    }
    // Her own body comes back once the HP of this one are gone.
    let (turn, hp) = (s.hero.turn, s.hero.hp);
    if let Some(dir) = s.wall_by(at) {
        g.keys(format!(r"\x04{}", dir.key())).await?;
    }
    tracing::debug!(hp, now = g.state.hero.hp, turns = g.state.hero.turn - turn, said = ?g.state.view.messages, "kicked a wall");
    if g.state.hero.turn == turn && g.state.hero.hp == hp {
        // She kicks nothing on a leg that hurts.
        g.play(Request::search(3)).await?;
    }
    Ok(())
}

/// One step of hers once she is herself again. Says whether there is another.
async fn gather(g: &mut Game, nest: Spot) -> Result<bool, Halt> {
    if g.state.foes_in(1).any(|m| !g.state.spare(m)) {
        let turn = g.state.hero.turn;
        brawl::out(g).await?;
        if g.state.hero.turn > turn {
            return Ok(false);
        }
    }
    let at = g.state.hero.at;
    match at.toward(nest.at) {
        // Her own HP are what they were when she last left her body, and a walk ends for want of them.
        Some(dir) if at.beside(nest.at) => {
            g.keys(dir.key()).await?;
            return Ok(true);
        }
        _ if at != nest.at => {
            walk(g, nest.at, "her pack").await?;
            return Ok(true);
        }
        _ => {}
    }
    g.keys(",").await?;
    if !g.state.view.menu().is_empty() {
        g.keys(r".\r").await?;
    }
    for _ in 0..8 {
        if g.state.view.prompt.is_none() {
            break;
        }
        g.keys("y").await?;
    }
    g.keys(":").await?;
    if !g.state.view.messages.iter().any(|m| m.contains("no objects here")) && g.state.view.here.is_some() {
        tracing::info!(here = ?g.state.view.here, form = ?g.state.hero.form, said = ?g.state.view.messages, "some of her pack is left");
        return Ok(true);
    }
    g.state.found.nest = None;
    g.state.found.laid_eggs = 0;
    // What she never saw the name or the charges of she knows from before.
    let hoard = std::mem::take(&mut g.state.found.hoard);
    g.state.pack.learn(|i| {
        if let Some(old) = hoard.iter().find(|old| old.id == i.id) {
            (i.kind, i.bless, i.spe) = (old.kind, old.bless, old.spe);
        }
    });
    let loose = |s: &State| {
        let eggs = s.pack.items.iter().filter(|i| i.stones());
        eggs.filter_map(|i| i.letter).collect::<String>()
    };
    let eggs = loose(&g.state);
    if let Some(bag) = g
        .state
        .pack
        .items
        .iter()
        .find(|i| i.keeps())
        .and_then(|i| i.letter)
        .filter(|_| !eggs.is_empty())
    {
        g.keys(format!(r"a{bag}i%\r")).await?;
        g.keys(format!(r"{eggs}\r")).await?;
        if g.state.view.prompt.is_some() || !g.state.view.menu().is_empty() {
            g.keys(r"\e\e").await?;
        }
        tracing::info!(said = ?g.state.view.messages, left = loose(&g.state), eggs = g.state.eggs(), "eggs in her bag");
    }
    for _ in 0..10 {
        if !loot::dress(g).await? {
            break;
        }
    }
    Ok(false)
}

/// Throws an egg at a square. Says whether it did.
pub async fn throw(c: &mut Game, at: Square) -> Result<bool, Halt> {
    let Some(dir) = c.state.throw_to(at) else {
        return Ok(false);
    };
    let loose = c.state.pack.items.iter().find(|i| i.stones()).and_then(|i| i.letter);
    let letter = match loose {
        Some(l) => Some(l),
        None => take_out(c, Item::stones, 1).await?,
    };
    let Some(l) = letter else { return Ok(false) };
    let had = c.state.eggs();
    c.keys(format!("t{l}{}", dir.key())).await?;
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    Ok(c.state.eggs() < had)
}
