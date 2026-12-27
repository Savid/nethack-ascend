//! A body for a hero with no charge of polymorph left: by a trap that changes whoever steps on it, and asks one with the ring on into what.
//! A maze of Gehennom has eight to twelve traps, and every other one has such a trap. Copies step on every square for it.

use std::time::Duration;

use super::live::shifted;
use super::{brawl, shape, trek};
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Slot};
use crate::geom::{Branch, CELLS, Place, Spot, Square};
use crate::look;
use crate::map::Terrain;
use crate::map::route::Reach;
use crate::moves::{mend, put_on, walk, walk_to, walk_until};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Form, State};
use crate::text::Conditions;

const WHAT: &str = "a trap that changes it";
/// The squares that a copy goes to one after another, each those of a part of the level.
const COPIES: usize = 64;
const LONG: Duration = Duration::from_secs(30);
/// Sets of copies for one that cannot say what it is to be.
const SETS: usize = 6;
/// How far off its square a copy may be before it looks.
const FAR: u8 = 16;

impl State {
    /// Whether only such a trap gives it another body: a Monk stood before the Wizard's Tower for twenty minutes with no wand for it.
    pub fn wants_trap(&self) -> bool {
        // Its last charge is wrested from an empty wand sooner than a trap is found, and is any body without the ring.
        let wrests = self.chooses() && self.pack.holds(Kind::WAN_POLYMORPH);
        !matches!(self.hero.form, Some(Form::Flayer | Form::Worm)) && self.shifter().is_none() && !wrests
    }

    fn sipped(&mut self, at: Place, n: u8) {
        let sips = &mut self.found.sips;
        match sips.iter_mut().find(|(p, _)| *p == at) {
            Some((_, had)) => *had = had.saturating_add(n),
            None => sips.push((at, n)),
        }
    }

    /// The levels of Gehennom that chance alone filled, the nearest first.
    fn mazes(&self) -> Vec<i16> {
        let d = &self.dungeon;
        let last = d.vibrating().map_or(u8::MAX, |v| v.level);
        let vain = self.found.vain.get(WHAT);
        let plain = |p: &Place| d.level(*p).is_none_or(|l| l.special.is_empty()) && d.tower(*p) != Some(true);
        let mazes = (2..last.min(20)).map(|l| Place::new(Branch::Gehennom, l)).filter(plain);
        let mut depths: Vec<i16> = mazes.map(|p| d.depth(p)).collect();
        depths.retain(|d| vain.is_none_or(|v| !v.contains(d)));
        depths.sort_by_key(|d| (d.abs_diff(self.depth()), *d));
        depths
    }
}

/// Drinks from a sink on its way up with the Amulet till that changes it. One sip in 20 does, and says into what with the ring on, and one in 20
/// breaks the sink (`fountain.c` `drinksink`): of 44 sinks 27 changed a hero first. The game itself drinks, and no copy. Says whether it did
/// something.
pub async fn drink(g: &mut Game) -> Result<bool, Halt> {
    /// One in 60 has done neither by then.
    const MOST: u8 = 40;
    let s = &g.state;
    let place = s.hero.place;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    // In its own body with no charge left. What it knows of the Planes asks for one in another.
    let bare = s.hero.form.is_none() && !s.hero.polymorphed && s.shifter().is_none() && !s.charges();
    let due = shown && bare && !g.copy && s.pack.relics().amulet && s.chooses() && !s.in_gehennom();
    let sips = s.found.sips.iter().find(|(p, _)| *p == place).map_or(0, |(_, n)| *n);
    let at = s.hero.at;
    let sink = s
        .level()
        .and_then(|l| l.squares(Terrain::Sink).min_by_key(|q| q.dist(at)));
    let Some(sink) = sink.filter(|_| due && sips < MOST) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    if s.pressed(1) {
        return match brawl::out(g).await {
            Err(Halt::Stopped(_)) => Ok(g.state.hero.turn > turn),
            fought => fought.map(|()| g.state.hero.turn > turn),
        };
    }
    // Afloat it reaches no water, and dizzy it says nothing of what it is to be.
    if s.hero.below(60) || s.hero.is(Conditions(Conditions::LEVITATING.0 | Conditions::ASTRAY.0)) {
        g.play(Request::search(10)).await?;
        return Ok(g.state.hero.turn > turn);
    }
    if !s.pack.wearing(Kind::RIN_POLYMORPH_CONTROL) {
        match put_on(g, Kind::RIN_POLYMORPH_CONTROL).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
            on => on?,
        }
    }
    if at != sink {
        let went = walk(g, sink, "a sink").await;
        if g.state.hero.at != sink {
            g.state.sipped(place, 5);
        }
        return match went {
            Err(Halt::Stopped(why)) => {
                tracing::info!(%why, text = %g.state.progress().summary, "no way to a sink");
                Ok(g.state.hero.turn > turn)
            }
            went => went.map(|()| true),
        };
    }
    // The game's own question tells what is there: with its pipes broken a sink is a fountain, and that is asked for nothing.
    const ASKS: &str = "rink from the sink";
    g.keys("q").await?;
    if !g.state.view.prompt.as_deref().is_some_and(|p| p.contains(ASKS)) {
        g.state.sipped(place, MOST);
        g.keys(r"\e").await?;
        return Ok(true);
    }
    g.state.sipped(place, 1);
    g.answer(ASKS, "y").await?;
    shape::asked(g).await?;
    let h = &g.state.hero;
    tracing::info!(sips = sips + 1, form = ?h.form, hp = h.hp, said = ?g.state.view.messages, text = %g.state.progress().summary, "a sip from a sink");
    if g.state.hero.form.is_some() {
        g.state.found.washed = Some(g.state.hero.turn);
        // A body is a moment to come back to.
        return Err(Stop::Alone.into());
    }
    // Its stench stays over that one square for some turns.
    if g.state.view.messages.iter().any(|m| m.contains("stench")) {
        let free = |q: &Square| g.state.level().is_some_and(|l| l.open(*q)) && g.state.monster_at(*q).is_none();
        if let Some((dir, _)) = sink.around().find(|(_, q)| free(q)) {
            g.keys(dir.key()).await?;
            g.play(Request::search(6)).await?;
        }
    }
    Ok(true)
}

/// Becomes `form` by a trap: goes to the nearest maze that was not walked over yet, has copies walk over it, and steps on the one that they
/// found. Says whether it is that. Each step on the way there is a moment to come back to.
pub async fn change(g: &mut Game, form: Form) -> Result<bool, Halt> {
    if let Some(trap) = g.state.found.changer.filter(|t| t.place == g.state.hero.place) {
        return step(g, trap.at, form).await;
    }
    let known = g.state.found.changer.map(|t| g.state.dungeon.depth(t.place));
    let Some(depth) = known.or_else(|| g.state.mazes().first().copied()) else {
        g.state.found.vain.remove(WHAT);
        return Err(Stop::NoWay(WHAT.to_owned()).into());
    };
    if depth != g.state.depth() {
        walk_to(g, depth).await?;
        return Err(Stop::Alone.into());
    }
    // Copies that start in a fight die in it.
    if g.state.pressed(3) || g.state.view.engulfed {
        brawl::out(g).await?;
    }
    mend(g, 60).await?;
    look::map_told(g).await;
    let place = g.state.hero.place;
    // The map may show that it is no such level.
    if g.state.dungeon.tower(place) == Some(true) {
        return Err(Stop::Alone.into());
    }
    let about = tread(g).await;
    let found = match about {
        Some(at) => pin(g, at).await,
        None => None,
    };
    tracing::info!(depth, ?about, ?found, text = %g.state.progress().summary, "walked a maze over for a trap that changes it");
    match found {
        Some(at) => g.state.found.changer = Some(Spot { place, at }),
        None => g.state.found.vain.entry(WHAT.to_owned()).or_default().push(depth),
    }
    Err(Stop::Alone.into())
}

/// Where copies that stepped on every square they came to found one.
async fn tread(g: &mut Game) -> Option<Square> {
    let seen = |s: &State| s.found.changes;
    let set = g.copies(COPIES, "a walk over the level", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let mut left: Vec<Square> = c
                .state
                .level()
                .map_or(Vec::new(), |l| l.squares(Terrain::Floor).collect());
            left.sort_unstable_by_key(|s| (s.x / 6, s.y, s.x));
            let size = left.len().div_ceil(COPIES).max(1);
            left = left.into_iter().skip(i * size).take(size).collect();
            while seen(&c.state).is_none() {
                let at = c.state.hero.at;
                left.retain(|s| *s != at);
                let Some(next) = left.iter().copied().min_by_key(|s| at.dist(*s)) else {
                    break;
                };
                match walk_until(c, next, "a square to step on", |s| seen(s).is_some()).await {
                    Err(Halt::Stopped(_)) => left.retain(|s| *s != next),
                    went => went?,
                }
            }
            if seen(&c.state).is_none() {
                look::roam(c, i, 200, None, |s| seen(s).is_some(), |_| false).await?;
            }
            seen(&c.state).ok_or_else(|| Stop::NoWay(WHAT.to_owned()).into())
        })
    });
    // One that the prompt stopped has seen it all the same.
    let judge = |t: &Tried<Square>| match seen(&t.state) {
        Some(_) => Verdict::Take,
        None => Verdict::Never,
    };
    let best = set.within(LONG).best(judge).await;
    g.hear();
    best.and_then(|t| seen(&t.state))
}

/// The square of one that a copy stepped on somewhere near `about`: it walked on some squares before it looked. Copies go to all that are
/// near, the last step of each by itself.
async fn pin(g: &mut Game, about: Square) -> Option<Square> {
    let level = g.state.level()?;
    let may = |q: &Square| q.dist(about) <= FAR && (level.traps_may(*q) || level.terrain(*q) == Terrain::Ice);
    let mut near: Vec<Square> = (0..CELLS).map(Square::of_cell).filter(may).collect();
    near.sort_unstable_by_key(|q| (level.terrain(*q) != Terrain::Floor, q.dist(about)));
    // The question what to become ends the last step of one that has the ring on.
    let judge = |t: &Tried<Square>| if t.out.is_ok() { Verdict::Take } else { Verdict::Never };
    for n in 0..(2 * near.len()).div_ceil(COPIES) {
        let near = near.clone();
        let set = g.copies_from(n * COPIES, COPIES, "a look for a trap", move |i, c| {
            let at = near[i % near.len()];
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                let none = || Stop::NoWay(WHAT.to_owned());
                c.state.found.changes = None;
                let beside = beside(&c.state, at).ok_or_else(none)?;
                walk_until(c, beside, "a square beside a trap", |s| s.found.changes.is_some()).await?;
                let me = c.state.hero.at;
                let dir = me
                    .toward(at)
                    .filter(|_| c.state.found.changes.is_none() && me.beside(at));
                c.keys(dir.ok_or_else(none)?.key()).await?;
                let steps = c.state.view.messages.iter().any(|m| m.contains("a polymorph trap!"));
                if steps { Ok(at) } else { Err(none().into()) }
            })
        });
        if let Some(at) = set.within(LONG).best(judge).await.and_then(|t| t.out.ok()) {
            return Some(at);
        }
    }
    None
}

/// The square beside one that is nearest.
fn beside(s: &State, at: Square) -> Option<Square> {
    let boulders = s.boulders();
    let ways = Reach::new(s.level()?, s.hero.at, &s.way(&boulders));
    let near = at.around().filter_map(|(_, q)| Some((ways.cost(q)?, q)));
    near.min().map(|(_, q)| q)
}

/// Takes off what keeps such a trap from changing it (`trap.c` `trapeffect_poly_trap`): a Monk's iron shoes changed in his stead.
async fn bare(c: &mut Game) -> Result<(), Halt> {
    const RESIST: [Kind; 2] = [Kind::GRAY_DRAGON_SCALE_MAIL, Kind::CLOAK_OF_MAGIC_RESISTANCE];
    let worn = |c: &Game, slot, kinds: &[Kind]| {
        c.state
            .pack
            .armor(slot)
            .filter(|a| kinds.contains(&a.kind))
            .and_then(|a| a.letter)
    };
    let suit = worn(c, Slot::Suit, &RESIST);
    // A cloak lies over the suit.
    let cloak = match suit {
        Some(_) => c.state.pack.armor(Slot::Cloak).and_then(|a| a.letter),
        None => worn(c, Slot::Cloak, &RESIST),
    };
    let shoes = worn(c, Slot::Boots, &[Kind::IRON_SHOES]);
    for l in [cloak, suit, shoes].into_iter().flatten() {
        c.keys(format!(r"T{l}\e")).await?;
    }
    Ok(())
}

/// Steps on it from the square beside it.
async fn step(g: &mut Game, trap: Square, form: Form) -> Result<bool, Halt> {
    // With no way known it goes there itself, and a copy shows how that ends.
    trek::over(g, beside(&g.state, trap).unwrap_or(trap)).await?;
    // Without the ring it is any of 380, and two of them are such a one.
    let rings = g.state.chooses();
    let mut judge = |t: &Tried<()>| match t.state.hero.form == Some(form) && !t.died() {
        true => Verdict::Worth(t.state.hero.hp.into()),
        false => Verdict::Never,
    };
    let mut best = None;
    for n in 0..if rings { 1 } else { SETS } {
        let set = g.copies_from(n * COPIES, COPIES, "a step on a trap", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if rings {
                    put_on(c, Kind::RIN_POLYMORPH_CONTROL).await?;
                }
                bare(c).await?;
                let Some(dir) = c.state.hero.at.toward(trap) else {
                    return Ok(());
                };
                c.keys(dir.key()).await?;
                if rings {
                    c.answer("Become what kind of monster", format!(r"{}\r", form.name()))
                        .await?;
                }
                Ok(())
            })
        });
        set.better(&mut best, &mut judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some((_, best)) = best else {
        tracing::info!(?trap, rings, foes = %g.state.about(), "no copy was changed by the trap");
        return if g.state.pressed(2) || g.state.view.engulfed {
            brawl::out(g).await.map(|()| false)
        } else {
            g.play(Request::search(1)).await.map(|()| false)
        };
    };
    g.replay(best.log).await?;
    g.state.found.changer = None;
    g.state.found.changes = None;
    tracing::info!(form = ?g.state.hero.form, hp = g.state.hero.hp, said = ?g.state.view.messages, text = %g.state.progress().summary, "a step on a trap that changes it");
    Ok(g.state.hero.form == Some(form))
}
