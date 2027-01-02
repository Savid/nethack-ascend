//! The Book of the Dead: a drum of earthquake played outside the Wizard's Tower wakes the Wizard, who comes through its walls
//! with the Book for the relics the hero holds, and dies of a death ray beside it.

use std::cmp::Reverse;
use std::sync::Arc;

use crate::data::{Kind, Species};
use crate::fight::duel;
use crate::geom::{Branch, CELLS, Place, Spot, Square};
use crate::legs::vlad::{DEEPEST, at_stairs, leave_tower};
use crate::legs::{Holder, pursue, sought};
use crate::look;
use crate::map::route::{Reach, Way};
use crate::map::{Level, Terrain, published};
use crate::moves::{
    clear_head, cross, drink_to, land, mend, pick_up, put_on, rest, see, take_out, walk_to, walk_until,
};
use crate::no_wishscum::{shape, trap, trek};
use crate::play::{Game, Halt, Stop};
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

/// Takes the Book of the Dead from the Wizard, from anywhere in Gehennom.
pub async fn book(g: &mut Game) -> Result<(), Halt> {
    // It may lie underfoot already, where he fell to a fight no leg fought.
    if g.state.here("papyrus") {
        pick_up(g, &["papyrus"]).await?;
    }
    let taken = (g.state.legs.holder(BOOK)).is_some_and(|h| h.dead || h.species != WIZARD);
    let done = g.state.drummed() || g.state.pack.relics().book;
    // One that finds its gear draws him out with a drum in its pack as well: to look for a square in the drum's reach takes copies that go first
    // to levels nobody has seen, and a hero with one went to and fro above his tower with all it needed until the time was up.
    if !done && !taken && g.state.fell(WIZARD).is_none() && g.state.ruleset.finds_gear {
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

/// Where he sleeps, by the four ways that his level may be turned (`wizard1.lua`), which look alike from outside his tower.
pub const BEDS: [Square; 4] = [
    Square::new(39, 10),
    Square::new(41, 10),
    Square::new(39, 12),
    Square::new(41, 12),
];

/// How often the way to one square comes to nothing before that is left out, and how many ways do in one leg and on one level before they are given up.
const TWICE: usize = 2;
const MISSES: usize = 4;
const LOST: usize = 12;

/// Whether a blast from a square reaches one that is asleep on another: 8 squares the straight way, through any wall (`polyself.c` `domindblast`).
pub fn reaches(from: Square, to: Square) -> bool {
    let (dx, dy) = (u32::from(from.x.abs_diff(to.x)), u32::from(from.y.abs_diff(to.y)));
    dx * dx + dy * dy <= 64
}

/// The square outside of his tower to send the next blast from, for one that has yet to reach these `beds`. Two above its middle, 39,4 and 41,4, do for all
/// four ways, and so do 39,18 and 41,18 below it: between them it falls short of him on two ways, and heroes died on the way round the tower. Any other
/// does for the two ways of its own side at the most. A Monk on whose level all four were lava knew of no other, and asked for them 416 times in 260 s.
pub fn vantage(s: &State, beds: &[Square], vain: &[Square], missed: &[Square]) -> Option<Square> {
    let level = s.level()?;
    let all = (0..CELLS).map(Square::of_cell);
    let outside = all.filter(|q| matches!(q.y, 2..=4 | 18..=19) && !vain.contains(q));
    let may = outside.filter_map(|q| {
        let near = |beds: &[Square]| beds.iter().filter(|b| reaches(q, **b)).count();
        let times = missed.iter().filter(|m| **m == q).count();
        let (best, seen) = (near(&BEDS) > 2, level.terrain(q));
        let dry = seen != Terrain::Lava && (best || matches!(seen, Terrain::Floor | Terrain::Stairs | Terrain::Unseen));
        let dark = !best && seen == Terrain::Unseen;
        let order = (times, Reverse(near(beds)), dark, q.dist(s.hero.at));
        (dry && times < TWICE && near(beds) > 0).then_some((order, q))
    });
    may.min().map(|(_, q)| q)
}

/// The squares that a list of what was in vain holds.
fn listed(s: &State, key: &str) -> Vec<Square> {
    let cells = s.found.vain.get(key).into_iter().flatten();
    cells.map(|c| Square::of_cell(*c as usize)).collect()
}

/// Goes to where a blast reaches him if this is his level, and has copies send them out. The three levels of his tower look alike from
/// outside, so it does that on each that may be the first, the nearest one down before any above.
async fn draw_out(g: &mut Game) -> Result<(), Halt> {
    /// The turns after which copies look for a body by the ring once more.
    const WAITS: u8 = 15;
    const TOWER: &str = "the Wizard's Tower";
    leave_tower(g, DEEPEST).await?;
    if g.state.wants_trap() {
        trap::change(g, Form::Flayer).await?;
        return Err(Stop::Alone.into());
    }
    let vain = g.state.found.vain.get(TOWER).cloned().unwrap_or_default();
    tracing::info!(?vain, depths = ?depths(&g.state), text = %g.state.progress().summary, "draws the Wizard out");
    let here = g.state.depth();
    let left = depths(&g.state).into_iter().filter(|d| !vain.contains(d));
    // One that can go to any lands where a look tells most: each level of the tower tells which it is.
    let firsts = g.state.dungeon.first_towers();
    let firsts: Vec<i16> = firsts
        .map(|l| g.state.dungeon.depth(Place::new(Branch::Gehennom, l)))
        .collect();
    let tells = |d: i16| firsts.iter().filter(|f| (**f..**f + 3).contains(&d)).count();
    // This one counts like those: a Monk who could leap ranked each of two levels before the one he stood on, and walked up and down between them
    // 59,750 times, for six minutes.
    let order = |d: &i16| match *d == here || g.state.leaps(*d) {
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
    // After one side in vain it takes the other: a Valkyrie sent 1,146 blasts from the two squares above the tower, for all the 350 s that she had.
    let [vain, missed] = ["blasts", "ways"].map(|what| format!("{what} by the Wizard's Tower on Dlvl {depth}"));
    let notes = |g: &mut Game, key: &str, at: Square| {
        let all = g.state.found.vain.entry(key.to_owned()).or_default();
        all.push(at.cell() as i16);
    };
    let blasted = listed(&g.state, &vain);
    let times = BEDS.map(|b| blasted.iter().filter(|q| reaches(**q, b)).count());
    let least = times.into_iter().min().unwrap_or(0);
    if least >= TWICE {
        // None of them brought him, which may have been the dice's fault.
        g.state.found.vain.remove(&vain);
    }
    let due = BEDS
        .into_iter()
        .zip(times)
        .filter(|(_, n)| *n == least || least >= TWICE);
    let mut beds: Vec<Square> = due.map(|(b, _)| b).collect();
    let next = |s: &State, beds: &[Square]| vantage(s, beds, &listed(s, &vain), &listed(s, &missed));
    let (mut stood, mut misses) = (false, 0);
    while let Some(at) = next(&g.state, &beds).filter(|_| misses < MISSES) {
        // Lava and walls lie about his tower, and rock is the way round them.
        // Two are for him.
        let spare = g.state.remakes() > 2 || g.state.charges();
        if spare && g.state.chooses() {
            shape::turn(g, Form::Xorn).await?;
        }
        match trek::over(g, at).await {
            Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
                notes(g, &missed, at);
                misses += 1;
                continue;
            }
            went => went?,
        }
        stood = true;
        beds.retain(|b| !reaches(at, *b));
        let place = g.state.hero.place;
        if g.state.depth() != depth {
            return Err(Stop::Alone.into());
        }
        mend(g, 80).await?;
        if !g.state.alters() {
            shape::wrest(g, Form::Flayer).await?;
        }
        // The copies take that body by the wand alone. With an empty one and the ring an Archeologist sent none in 206 tries, for 153 s.
        if g.state.shifter().is_none() && g.state.hero.form != Some(Form::Flayer) && g.state.morphs() {
            shape::turn(g, Form::Flayer).await?;
            if g.state.hero.form != Some(Form::Flayer) {
                rest(g, WAITS, 3).await?;
                return Err(Stop::Alone.into());
            }
        }
        // Without the body nothing told whether he is here, and the level passed for another's. A zap makes no such thing of a vampire that has no say
        // (`polyself.c` `polyself`): a Priest in that body tried it 96 times, for 91 s.
        let bat = g.state.hero.form == Some(Form::Vampire) && !g.state.chooses();
        if (!g.state.alters() || bat) && g.state.hero.form != Some(Form::Flayer) {
            // A drum wakes him as well, for one that has no body left: a hero with one stood on his level in good health until the time was up.
            if g.state.pack.charges(Kind::DRUM_OF_EARTHQUAKE) > 0 && drum_square(&g.state, true).is_some() {
                return wake(g).await;
            }
            return Err(Stop::Stuck("the blast that wakes the Wizard".to_owned()).into());
        }
        if shape::rouse(g, WIZARD).await? {
            Arc::make_mut(&mut g.state.dungeon).names(place, "wizard1");
            g.state.legs.book.drummed = Some(place);
            shape::devour(g, WIZARD, BOOK).await?;
            return Ok(());
        }
        notes(g, &vain, at);
    }
    // Heroes who came to neither square left his level for the next, and looked for a way down till the end.
    if beds.is_empty() {
        g.state.found.vain.entry(TOWER.to_owned()).or_default().push(depth);
        return Err(Stop::Alone.into());
    }
    if next(&g.state, &beds).is_some() && listed(&g.state, &missed).len() < LOST {
        // With no other way there it goes as that, and has one charge left for the blast.
        if !stood && g.state.remakes() > 1 && shape::turn(g, Form::Xorn).await? {
            return Err(Stop::Alone.into());
        }
        return Err(Stop::Stuck("the way to where a blast reaches the Wizard".to_owned()).into());
    }
    g.state.found.vain.remove(&missed);
    if g.state.pack.charges(Kind::DRUM_OF_EARTHQUAKE) > 0 && drum_square(&g.state, true).is_some() {
        return wake(g).await;
    }
    let vain = g.state.found.vain.entry(TOWER.to_owned()).or_default();
    vain.push(depth);
    let vain = vain.clone();
    // His level is made anew for a life from a save above it, and its lava lies elsewhere then.
    g.state.legs.book.cut_off = depths(&g.state).iter().all(|d| vain.contains(d));
    tracing::info!(depth, cut_off = g.state.legs.book.cut_off, text = %g.state.progress().summary, "no way to where a blast reaches the Wizard");
    Err(Stop::Alone.into())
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
