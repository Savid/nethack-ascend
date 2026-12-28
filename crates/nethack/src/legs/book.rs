//! The Book of the Dead: a drum of earthquake played outside the Wizard's Tower wakes the Wizard, who comes through its walls
//! with the Book for the relics the hero holds, and dies of a death ray beside it.

use std::sync::Arc;
use std::time::Duration;

use crate::data::{Kind, Species};
use crate::fight::duel;
use crate::geom::{Branch, Place, Spot, Square};
use crate::legs::vlad::{DEEPEST, at_stairs, leave_tower};
use crate::legs::{Holder, pursue, sought};
use crate::look;
use crate::map::route::{Reach, Way};
use crate::map::{Level, Terrain, published};
use crate::moves::{clear_head, cross, drink_to, land, mend, pick_up, put_on, see, take_out, walk_to, walk_until};
use crate::no_wishscum::{shape, trap, trek};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Form, Item, Sighting, State};
use crate::text::Said;

const WIZARD: Species = Species::WIZARD_OF_YENDOR;
const BOOK: Kind = Kind::SPE_BOOK_OF_THE_DEAD;

/// Death rays he is not zapped with: the high priest's.
const RAYS_KEPT: u32 = 2;

/// The experience level from which the drum wakes him from a square the hero can reach. Below it the drum reaches 6 squares,
/// and on the tower's top level in five dungeons no way led so near.
pub const DRUMMER: u8 = 10;

/// The one from which it wakes him in any maze. From outside his tower looks the same turned top for bottom, so he may be 7 or 9
/// squares from the nearest corridor, and one level lower the drum reaches 8. A Healer of XL 12, with 59 potions of gain level in
/// her bag, stood on his level and gave the search up.
const SURE: u8 = 13;

/// About where his tower stands on each of its levels (`wizard1.lua`).
const MIDDLE: Square = Square::new(40, 11);

/// The sets of copies that look for a square with no lava beside it before any other will do. A Wizard who died above lava left the
/// Book in it.
const DRY: usize = 3;

/// How often it waits before him for other dice to make a leap by.
const LAGS: u8 = 3;

/// Takes the Book of the Dead from the Wizard, from anywhere in Gehennom.
pub async fn book(g: &mut Game) -> Result<(), Halt> {
    // It may lie underfoot already, where he fell to a fight no leg fought.
    if g.state.here("papyrus") {
        pick_up(g, &["papyrus"]).await?;
    }
    let taken = (g.state.legs.holder(BOOK)).is_some_and(|h| h.dead || h.species != WIZARD);
    let done = g.state.drummed() || g.state.pack.relics().book;
    let drums = g.state.pack.all().any(|i| i.kind == Kind::DRUM_OF_EARTHQUAKE);
    if !done && !taken && g.state.fell(WIZARD).is_none() && g.state.ruleset.finds_gear && !drums {
        // One seen in the middle of his tower, by a blind mind flayer, sleeps there.
        let sleeps = |s: &State| s.sighting(WIZARD).is_none_or(|w| w.at.at.dist(MIDDLE) <= 6);
        if sleeps(&g.state) {
            draw_out(g).await?;
        }
    } else if !done && !taken && g.state.fell(WIZARD).is_none() {
        // A drained hero's drum reaches too few squares.
        drink_to(g, SURE).await?;
        let dry = |s: &State| drum_square(s, false).is_some();
        let any = |s: &State| drum_square(s, true).is_some();
        if !dry(&g.state) {
            leave_tower(g, DEEPEST).await?;
            // Where a copy lands walls or lava may shut it in, with nothing to dig with. Others land elsewhere.
            let what = "the Wizard's Tower";
            let mut found = look::seek_out(g, what, depths, Some(MIDDLE), dry, other, DRY).await;
            if matches!(found, Err(Halt::Stopped(Stop::NoWay(_)))) {
                found = look::seek_out(g, what, depths, Some(MIDDLE), any, other, look::SEEKS).await;
            }
            sought(g, BOOK, found)?;
        }
        wake(g).await?;
    }
    g.state.hunts(BOOK);
    let fell = g.state.fell(WIZARD);
    for _ in 0..3 {
        // He may have been met already, or something else than he has it.
        if g.state.sighting(WIZARD).is_some() || fell.is_some() || taken {
            break;
        }
        unward(g).await?;
        let drums = g.state.pack.charges(Kind::DRUM_OF_EARTHQUAKE) > 0;
        if !duel(g, WIZARD, None, RAYS_KEPT).await? && drums {
            wake(g).await?;
        }
    }
    if g.state.legs.holder(BOOK).is_none() && !g.state.pack.relics().book {
        // He comes to a hero on his own level only.
        let last = || g.state.sighting(WIZARD).map(|s| s.at);
        let fell = g.state.fell(WIZARD);
        let at = fell.or_else(last);
        let at = at.unwrap_or(Spot {
            place: g.state.dungeon.special("wizard1").unwrap_or(g.state.hero.place),
            at: g.state.hero.at,
        });
        g.state.legs.holders.push(Holder {
            relic: BOOK,
            species: WIZARD,
            at,
            stolen: false,
            dead: fell.is_some(),
        });
    }
    let went = pursue(g, BOOK).await;
    // On foot one that is missed is not lost: awake, he comes again, or a blast draws him out.
    if g.state.ruleset.finds_gear
        && matches!(went, Err(Halt::Stopped(Stop::Stuck(_))))
        && g.state.fell(WIZARD).is_none()
    {
        tracing::info!(last = ?g.state.sighting(WIZARD), text = %g.state.progress().summary, "the Wizard is looked for anew");
        g.state.legs.forget(BOOK);
        g.state.legs.hunt = None;
        g.state.legs.book.drummed = None;
        g.state.sighted.retain(|s| s.species != WIZARD);
        return Err(Stop::Alone.into());
    }
    went
}

/// Kills the demon lord that keeps the Wizard from coming, where the hero saw one on this level. Says whether it did. Yeenoghu was, and
/// a hero who had woken the Wizard with four drums stood in Yeenoghu's blows for 900 turns.
pub async fn unward(g: &mut Game) -> Result<bool, Halt> {
    let here = g.state.hero.place;
    let hostile = |s: &&Sighting| s.species.wards() && s.at.place == here && !s.peaceful;
    let mut lords = g.state.sighted.iter().filter(hostile).map(|s| s.species);
    let lord = lords.find(|l| g.state.killed(*l).is_none());
    // A Wizard she can walk to is fought first. One in sight may be shut in his tower: he stood so for 700 turns.
    let Some(lord) = lord.filter(|_| !g.state.reached_by(WIZARD, 8)) else {
        return Ok(false);
    };
    match at_stairs(g, lord, 1).await {
        Err(Halt::Stopped(_)) => Ok(false),
        Ok(false) => {
            // It is off the level, till it is seen again.
            g.state.sighted.retain(|s| s.species != lord);
            Ok(false)
        }
        died => died,
    }
}

/// Two squares above the middle of his tower, and two below. He sleeps in the column of one or the other, 6 or 8 squares off by the way
/// his level is turned, and a blast goes 8: the two of one side do for all four ways. Between them it falls short of him on two, and
/// heroes died on the way round the tower.
const SIDES: [[Square; 2]; 2] = [
    [Square::new(41, 4), Square::new(39, 4)],
    [Square::new(41, 18), Square::new(39, 18)],
];

/// Goes to where a blast reaches him if this is his level, and has copies send them out. The three levels of his tower look alike from
/// outside, so it does that on each that may be the first, the nearest one down before any above.
async fn draw_out(g: &mut Game) -> Result<(), Halt> {
    const TOWER: &str = "the Wizard's Tower";
    leave_tower(g, DEEPEST).await?;
    if g.state.wants_trap() {
        trap::change(g, Form::Flayer).await?;
        return Err(Stop::Alone.into());
    }
    let vain = g.state.found.vain.get(TOWER).cloned().unwrap_or_default();
    tracing::info!(?vain, depths = ?depths(&g.state), text = %g.state.progress().summary, "draws the Wizard out");
    if pace(g).await? {
        return Err(Stop::Alone.into());
    }
    let here = g.state.depth();
    let left = depths(&g.state).into_iter().filter(|d| !vain.contains(d));
    // One that can go to any lands where a look tells most: each level of the tower tells which it is.
    let firsts = g.state.dungeon.first_towers();
    let firsts: Vec<i16> = firsts
        .map(|l| g.state.dungeon.depth(Place::new(Branch::Gehennom, l)))
        .collect();
    let tells = |d: i16| firsts.iter().filter(|f| (**f..**f + 3).contains(&d)).count();
    let order = |d: &i16| match g.state.leaps(*d) {
        true => (usize::MAX - tells(*d), false, d.abs_diff(here)),
        false => (usize::MAX, *d < here, d.abs_diff(here)),
    };
    let Some(depth) = left.min_by_key(order) else {
        // The blasts that failed may have been the dice's fault.
        g.state.found.vain.remove(TOWER);
        return Err(Stop::Alone.into());
    };
    if depth != here {
        walk_to(g, depth).await?;
        // On his level it goes on with this. It took to a duel with nobody there, and spent the charges that wake him and swallow him.
        return Err(Stop::Alone.into());
    }
    // A map that copies read tells whether his tower stands here at all, and with one or two more which of its levels it is.
    let tells = |s: &State| s.dungeon.tower(s.hero.place);
    if tells(&g.state).is_none() && look::map_told(g).await && tells(&g.state).is_some() {
        tracing::info!(depth, tower = ?tells(&g.state), named = ?g.state.level().map(|l| l.special.clone()), first = ?g.state.dungeon.special("wizard1"), "a map of a level that may have the Wizard's Tower");
        return Err(Stop::Alone.into());
    }
    let near = |side: &[Square; 2]| side[0].dist(g.state.hero.at);
    let mut sides = SIDES;
    sides.sort_by_key(near);
    let mut stood = 0;
    for at in sides.concat() {
        // Those of the other side reach no further.
        if stood == 2 {
            break;
        }
        // Lava and walls lie about his tower, and rock is the way round them.
        // Two are for him.
        let spare = g.state.pack.charges(Kind::WAN_POLYMORPH) > 2 || g.state.charges();
        if spare && g.state.chooses() {
            shape::turn(g, Form::Xorn).await?;
        }
        match trek::over(g, at).await {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => continue,
            went => went?,
        }
        stood += 1;
        let place = g.state.hero.place;
        if g.state.depth() != depth {
            return Err(Stop::Alone.into());
        }
        mend(g, 80).await?;
        if g.state.shifter().is_none() {
            shape::wrest(g, Form::Flayer).await?;
        }
        // Without the body nothing told whether he is here, and the level passed for another's.
        if g.state.shifter().is_none() && g.state.hero.form != Some(Form::Flayer) {
            return Err(Stop::Stuck("the blast that wakes the Wizard".to_owned()).into());
        }
        // Once he is about there is no calm to make a leap in, which takes it from the Book past all the levels below.
        if g.state.may_leap() && g.state.found.lagged < LAGS && !g.state.pressed(2) {
            let found = &mut g.state.found;
            (found.lagged, found.hauled, found.brewed, found.flown) = (found.lagged + 1, None, 0, 0);
            g.play(Request::search(10)).await?;
            return Err(Stop::Alone.into());
        }
        if shape::rouse(g, WIZARD).await? {
            Arc::make_mut(&mut g.state.dungeon).names(place, "wizard1");
            g.state.legs.book.drummed = Some(place);
            shape::devour(g, WIZARD, BOOK).await?;
            return Ok(());
        }
    }
    // Heroes who came to neither square left his level for the next, and looked for a way down till the end.
    if stood < 2 {
        // With no other way there it goes as that, and has one charge left for the blast.
        if g.state.pack.charges(Kind::WAN_POLYMORPH) > 1 && shape::turn(g, Form::Xorn).await? {
            return Err(Stop::Alone.into());
        }
        return Err(Stop::Stuck("the way to where a blast reaches the Wizard".to_owned()).into());
    }
    g.state.found.vain.entry(TOWER.to_owned()).or_default().push(depth);
    Err(Stop::Alone.into())
}

/// Looks for the stairs down of all three levels of his tower while he sleeps, where it will have no leap from there. Their floors are too hard to
/// dig, and the liches come for whoever has the Book: of 17 heroes with no leap who knew the way down from the second level as they took it 11 did the
/// ritual, and of 71 who knew that of the first alone 23. Says whether it went or looked.
async fn pace(g: &mut Game) -> Result<bool, Halt> {
    const FLOORS: u8 = 3;
    /// The time that it gives to it in all.
    const LONG: Duration = Duration::from_secs(120);
    /// The zaps it keeps for him, beside one.
    const LEAST: u32 = 2;
    let (s, now) = (&g.state, g.clock.now());
    let Some(first) = s.dungeon.special("wizard1").filter(|p| s.hero.place.level >= p.level) else {
        return Ok(false);
    };
    let waits = s.may_leap() && s.found.lagged < LAGS;
    let late = s.found.paced.is_some_and(|t| now.saturating_sub(t) > LONG);
    let due = !g.copy && !waits && !late && s.plods_on() && s.zaps() >= LEAST;
    let mut floors = (0..FLOORS).map(|n| Place::new(first.branch, first.level + n));
    let hides = |p: &Place| s.dungeon.level(*p).is_none_or(|l| l.way(false).is_none());
    let Some(next) = floors.find(hides).filter(|_| due) else {
        return Ok(false);
    };
    g.state.found.paced.get_or_insert(now);
    tracing::info!(?next, zaps = g.state.zaps(), text = %g.state.progress().summary, "looks for the stairs below the Wizard");
    if g.state.hero.place != next {
        let depth = g.state.dungeon.depth(next);
        walk_to(g, depth).await?;
        return Ok(true);
    }
    let found = |s: &State| s.level().is_some_and(|l| l.way(false).is_some());
    match look::look_about(g, "the stairs down", found).await {
        Err(Halt::Stopped(_)) => {}
        looked => looked?,
    }
    Ok(true)
}

/// The depths to look for his first level at.
fn depths(s: &State) -> Vec<i16> {
    let d = &s.dungeon;
    if let Some(first) = d.special("wizard1") {
        return vec![d.depth(first)];
    }
    let depth = |l| d.depth(Place::new(Branch::Gehennom, l));
    if s.ruleset.finds_gear && !s.pack.holds(Kind::SCR_MAGIC_MAPPING) {
        return d.first_towers().map(depth).collect();
    }
    d.tells_towers().into_iter().map(depth).collect()
}

/// Whether it is seen that the hero stands on another level than the Wizard's, or on one that looks like it from outside.
fn other(s: &State) -> bool {
    let first = s.dungeon.special("wizard1");
    first.is_none_or(|first| !s.on_level(first)) && s.dungeon.tower(s.hero.place).is_some()
}

/// Plays the drum within its reach of him.
async fn wake(g: &mut Game) -> Result<(), Halt> {
    let at = drum_square(&g.state, true)
        .ok_or_else(|| Stop::NoWay("a square in the drum's reach of the Wizard".to_owned()))?;
    cross(g, at, "the drum's square").await?;
    let wet = by_water(g.state.level(), at);
    if !wet {
        land(g).await?;
    }
    mend(g, 80).await?;
    clear_head(g).await?;
    // He turns invisible as he comes.
    see(g).await?;
    let drum = |i: &Item| i.kind == Kind::DRUM_OF_EARTHQUAKE && i.spe > 0;
    let letter = match g.state.pack.find(drum).and_then(|i| i.letter) {
        Some(l) => l,
        None => take_out(g, drum, 1)
            .await?
            .ok_or_else(|| Stop::Lacks(Kind::DRUM_OF_EARTHQUAKE.to_string()))?,
    };
    if wet {
        put_on(g, Kind::RIN_LEVITATION).await?;
    }
    g.keys(format!("a{letter}")).await?;
    let rumbled = |m: &String| Said::read(m).any(|s| s == Said::Rumbled);
    if g.state.view.messages.iter().any(rumbled) {
        g.state.legs.book.drummed = Some(g.state.hero.place);
    } else {
        return Err(Stop::Stuck("the drum of earthquake".to_owned()).into());
    }
    if let Some(dry) = dry_ground(&g.state).filter(|_| wet) {
        // What he drops above lava no hero takes up. Once he is beside the hero he is fought there.
        match walk_until(g, dry, "dry ground", |s| s.sees(WIZARD, 1)).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
            walked => walked?,
        }
        if g.state.hero.at == dry {
            land(g).await?;
        }
    }
    Ok(())
}

impl State {
    /// Whether the drum woke the Wizard: a level where it was played may be found not to be his after all.
    pub fn drummed(&self) -> bool {
        let at = self.legs.book.drummed;
        at.is_some() && at == self.dungeon.special("wizard1")
    }
}

/// Whether water or lava lies beside a square.
pub fn by_water(level: Option<&Level>, at: Square) -> bool {
    let wet = |l: &Level, q: Square| matches!(l.terrain(q), Terrain::Water | Terrain::Lava);
    level.is_some_and(|l| at.around().any(|(_, n)| wet(l, n)))
}

/// The nearest floor with no water, lava or trap to it.
fn dry_ground(s: &State) -> Option<Square> {
    let level = s.level()?;
    let boulders = s.boulders();
    let ways = Reach::new(level, s.hero.at, &s.way(&boulders));
    let dry = level
        .squares(Terrain::Floor)
        .filter(|q| level.trap(*q).is_none() && !by_water(Some(level), *q));
    dry.filter_map(|q| Some((ways.cost(q)?, q))).min().map(|(_, q)| q)
}

/// The nearest square the drum wakes him from. It wakes what is so near on either axis (`music.c`), and digs pits, which flood
/// beside water: there the hero plays afloat, and only where no other square will do.
fn drum_square(s: &State, wet_too: bool) -> Option<Square> {
    let level = s.level().filter(|l| l.special == "wizard1")?;
    // Until enough was seen to tell which way the tower lies, he may be at one of four squares two apart.
    let fits = published::fitting(&level.special, level.entry, |q| {
        Some(level.terrain(q)).filter(|t| *t != Terrain::Unseen)
    });
    let around = published::places(&fits, "board");
    let him = |q: Square| around.iter().map(|b| b.dist(q)).max();
    let reach = 2 * ((s.hero.xl.max(1) - 1) / 3 + 1);
    let boulders = s.boulders();
    let on_foot = s.way(&boulders);
    // A Monk's ring had gone to dust in a shocking sphere. Sent across the lava all the same, it dug nowhere.
    let afloat = Way {
        floats: s.hero.floats() || s.pack.ring(Kind::RIN_LEVITATION),
        ..on_foot
    };
    let near = level
        .squares(Terrain::Floor)
        .filter(|q| him(*q).is_some_and(|far| far <= reach + 1) && level.trap(*q).is_none());
    let (wet, dry): (Vec<Square>, Vec<Square>) = near.partition(|q| by_water(Some(level), *q));
    let pushing = Way { avoid: &[], ..on_foot };
    let digging = Way {
        secrets: true,
        digs: s.pack.all().any(|i| i.kind.digs()),
        ..pushing
    };
    let both = Way {
        floats: afloat.floats,
        ..digging
    };
    // Gehennom walls some corridors with lava, and a boulder fills others. One line stood shut in by both. Once lava ran
    // along the tower on both sides, and no square in reach of him was dry.
    let ways = [on_foot, afloat, pushing, digging, both].map(|way| (way, &dry));
    let floats = [afloat, both]
        .into_iter()
        .filter(|w| wet_too && w.floats)
        .map(|way| (way, &wet));
    ways.into_iter()
        .chain(floats)
        .find_map(|(way, squares)| {
            let ways = Reach::new(level, s.hero.at, &way);
            squares.iter().filter_map(|q| Some((ways.cost(*q)?, *q))).min()
        })
        .map(|(_, q)| q)
}
