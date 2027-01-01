//! Going to look: what nobody has seen yet of a level is found by copies, which walk about it and tell the game what they saw.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt;
use futures::future::{Either, select};

use crate::copies::{Copies, Tried, Verdict};
use crate::data::Kind;
use crate::fight::fight;
use crate::geom::{Branch, CELLS, Dir, Place, Square};
use crate::kit::Wish;
use crate::legs::invoke::hop;
use crate::legs::planes;
use crate::legs::stock::dig;
use crate::map::route::{Reach, Way, route};
use crate::map::{Level, Room, Terrain, Trap, TrapKind};
use crate::moves::{fit_down, jump, leap, obtain, steerable, take_out, walk, walk_to, walk_until};
use crate::no_wishscum::live::shifted;
use crate::no_wishscum::{past, scribe, shape, trek};
use crate::play::{Game, Halt, Stop, VAIN};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{advance, letter};
use crate::state::{Bless, Deed, Form, Item, State};
use crate::text::Conditions;

/// The copies that go, and how often anew from what the last ones saw.
const COPIES: usize = 16;
const SETS: usize = 3;
/// The copies that go for the first fountain, on which all else waits.
const FIRST: usize = 64;
/// How many stretches one walks, and how often it searches once all is seen.
const STRETCHES: usize = 120;
const SEARCHES: usize = 24;

/// How long one looks. It tells what it saw then, and the next set goes on from that: one line stood for 100 s while a set walked on,
/// and a seat is taken from it after 60.
pub const LOOK: Duration = Duration::from_secs(12);
/// How long a set looks that something else may take the place of. Three finds in four came within a second of race time, and copies
/// that found nothing fought on for twelve.
pub const SHORT: Duration = Duration::from_secs(2);

/// Has the level looked over until what the hero knows of it is `found`. The game itself stays where it is, but for one with no
/// room for copies.
pub async fn look_about<F>(g: &mut Game, what: &str, found: F) -> Result<(), Halt>
where
    F: Fn(&State) -> bool + Clone + Send + Sync + 'static,
{
    if !found(&g.state) {
        map_told(g).await;
    }
    if g.state.ruleset.finds_gear && g.state.in_gehennom() && !g.copy {
        if trek::explore(g, &found).await? {
            return Ok(());
        }
        // Nobody finds stairs by a walk that something lies on, and the bare map of what it saw shows them at no time.
        if g.state.view.prompt.is_none() && g.state.view.status.is_some() && !g.state.view.engulfed {
            past::bare(g).await?;
        }
    }
    for _ in 0..SETS {
        if found(&g.state) {
            return Ok(());
        }
        if g.machine().room("a look about") == 0 {
            return roam(g, 0, STRETCHES, None, found, |_| false).await;
        }
        // Where every copy came to a stand the next set would too.
        let (mut came, mut stood) = (0, 0);
        let judge = |t: &Tried<()>| {
            came += 1;
            stood += usize::from(matches!(&t.out, Err(Halt::Lost(why)) if why == VAIN));
            first(t)
        };
        about(g, found.clone()).best(judge).await;
        g.hear();
        if came > 0 && stood == came {
            break;
        }
    }
    if found(&g.state) {
        return Ok(());
    }
    Err(Stop::NoWay(what.to_owned()).into())
}

/// Copies that walk about the level until it is `found`.
fn about<F>(g: &Game, found: F) -> Copies<()>
where
    F: Fn(&State) -> bool + Clone + Send + Sync + 'static,
{
    g.copies(COPIES, "a look about", move |i, c| {
        let is = found.clone();
        Box::pin(async move {
            c.copy = true;
            roam_for(c, i, LOOK, None, is).await
        })
    })
}

/// As [`roam`], in a copy: it ends after `longest` at the most, to tell what it saw.
async fn roam_for<F>(
    c: &mut Game,
    index: usize,
    longest: Duration,
    toward: Option<Square>,
    found: F,
) -> Result<(), Halt>
where
    F: Fn(&State) -> bool + Send,
{
    let end = c.clock.sleep(longest);
    match select(Box::pin(roam(c, index, STRETCHES, toward, found, |_| false)), end).await {
        Either::Left((looked, _)) => looked,
        Either::Right(_) => Err(Stop::NoWay("what it looks for".to_owned()).into()),
    }
}

/// The first that comes through is enough.
fn first<T>(t: &Tried<T>) -> Verdict {
    if t.out.is_ok() { Verdict::Take } else { Verdict::Never }
}

/// Looks for stairs of this level that the hero has not seen, each for so `long` at the most. Says whether it found any.
pub async fn more_stairs(g: &mut Game, long: Duration) -> bool {
    let count = |s: &State| s.level().map_or(0, |l| l.stairs.len());
    let before = count(&g.state);
    map_told(g).await;
    // A level has two, but for Vlad's Tower above one.
    let tower = g.state.dungeon.way_into(Branch::Vlad);
    let all = 2 + usize::from(tower.is_some_and(|(below, _)| g.state.on_level(below)));
    for _ in before..all {
        let known = count(&g.state);
        if known < all {
            about(g, move |s| count(s) > known).within(long).best(first).await;
            g.hear();
        }
    }
    count(&g.state) > before
}

/// The copies that read a scroll: one is enough, and one may never come.
const READERS: usize = 2;
/// How often they are asked for, and how long it waits where there is no room for them.
const READINGS: usize = 8;
const SOON: Duration = Duration::from_millis(250);

/// Has a copy read the magic mapping the hero holds, if it does, and else make one of its own, and takes in what it saw. The hero keeps the
/// scroll. Says whether one came back.
pub async fn map_told(g: &mut Game) -> bool {
    let scroll = |i: &Item| i.kind == Kind::SCR_MAGIC_MAPPING;
    let finds = g.state.ruleset.finds_gear;
    if g.state.pack.all().any(|i| scroll(i) && !(finds && i.cursed())) {
        let set = g.copies(READERS, "a map read", |_, c| {
            Box::pin(async move {
                let whole = map(c).await?;
                // It draws what lies on the stairs in their place: heroes looked for those under a coin till they were dead.
                let deep = c.state.in_gehennom();
                let hides = |l: &Level| l.up().is_none() || l.way(false).is_none() || deep && l.stairs.len() < 3;
                if c.state.ruleset.finds_gear && c.state.level().is_some_and(hides) {
                    past::bare(c).await?;
                }
                Ok(whole)
            })
        });
        let told = set.best(first).await.and_then(|t| t.out.ok());
        g.hear();
        match told {
            Some(Some(true)) => mapped(g),
            // A cursed one shows one square in seven: a Monk with it looked for Vlad's Tower on five levels for five minutes.
            Some(Some(false)) if finds && !g.state.hero.is(Conditions::CONFUSED) => g.state.pack.learn(|i| {
                if scroll(i) && i.bless == Bless::Uncursed {
                    i.bless = Bless::Cursed;
                }
            }),
            _ => {}
        }
        if !finds || told != Some(Some(false)) {
            return told.is_some();
        }
    }
    let sees = !g.state.hero.is(Conditions::BLIND) && !g.state.view.engulfed;
    if finds && sees && !g.copy && g.state.pack.all().any(scroll) && patched(g).await {
        mapped(g);
        return true;
    }
    // It takes a sheet, a pen and some turns. With a foe beside it on Earth 60 or more of the 64 copies died in 222 sets of 279, a quarter of one hero's
    // time there, and two came back with a map.
    let beset = finds && g.state.in_branch(Branch::Planes) && g.state.pressed(1);
    let told = finds && !beset && matches!(scribe::trace(g).await, Ok(true));
    if told {
        mapped(g);
    }
    told
}

/// Has many copies read a map that is cursed, or that a confused hero reads: each square shows in one of seven (`detect.c` `show_map_spot`), and
/// together they saw the level. Two Cavemen went up through rock with such a scroll, and looked for the stairs of one level for minutes. Says
/// whether enough read it.
async fn patched(g: &mut Game) -> bool {
    const PATCHES: usize = 40;
    const ENOUGH: usize = 20;
    let mut read = 0;
    let set = g.copies(PATCHES, "a map in patches", |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let whole = map(c).await?;
            past::bare(c).await?;
            Ok(whole)
        })
    });
    let judge = |t: &Tried<Option<bool>>| {
        read += usize::from(matches!(t.out, Ok(Some(_))));
        Verdict::Never
    };
    set.best(judge).await;
    g.hear();
    let stairs = g.state.level().map(|l| l.stairs.len());
    tracing::info!(read, ?stairs, text = %g.state.progress().summary, "a map in patches");
    read >= ENOUGH
}

/// Takes in that all of the level is known from a map.
fn mapped(g: &mut Game) {
    let place = g.state.hero.place;
    let read = &mut g.state.found.mapped;
    if !read.contains(&place) {
        read.push(place);
    }
}

/// Reads a scroll of magic mapping, if it holds one. Says whether it showed the whole level, once it showed any: the blind read none. Whoever is
/// confused sees one square in seven, and is not told so as with a cursed one (`read.c` `seffect_magic_mapping`, `detect.c` `do_mapping`).
pub async fn map(c: &mut Game) -> Result<Option<bool>, Halt> {
    let mut dazed = false;
    if let Some(scroll) = at_hand(c, Kind::SCR_MAGIC_MAPPING).await? {
        dazed = c.state.hero.is(Conditions::CONFUSED);
        c.keys(format!(r"r{scroll}\e")).await?;
    }
    let said = |what: &str| c.state.view.messages.iter().any(|m| m.contains(what));
    Ok(said("map coalesces in your mind").then(|| !dazed && !said("can't grasp the details")))
}

/// Finds the trap of a kind on this level. A copy reads the hero's scroll of gold detection, confused by her potion, and tells what
/// each trap is; she keeps both. A cursed scroll only marks them, and copies step on the marks, each on another, until one is it.
pub async fn trap(g: &mut Game, kind: TrapKind, what: &str) -> Result<Square, Halt> {
    let at = move |s: &State| s.level().and_then(|l| l.trap_of(kind)).map(|t| t.at);
    if at(&g.state).is_none() {
        let gold = |i: &Item| i.kind == Kind::SCR_GOLD_DETECTION;
        if !g.state.pack.all().any(gold) {
            obtain(g, Wish::plain(Kind::SCR_GOLD_DETECTION)).await?;
        }
        let marks = |s: &State| s.pack.all().any(|i| gold(i) && i.cursed());
        if !marks(&g.state) && g.state.dazes() == 0 {
            obtain(g, Wish::plain(Kind::POT_CONFUSION)).await?;
        }
        // Hers is not spent for want of a copy: two lines read their last on the Plane of Air, and stood on Fire's.
        let (mut marks, mut died) = (None, false);
        for _ in 0..if g.copy { 0 } else { READINGS } {
            if g.machine().room("a scroll read") == 0 {
                g.clock.sleep(SOON).await;
                continue;
            }
            let set = g.copies(READERS, "a scroll read", move |_, c| {
                Box::pin(async move {
                    c.copy = true;
                    let read = find_traps(c).await;
                    // What a copy saw counts, whatever became of it: among foes each died as it cleared its head again.
                    match (seen(&c.state, kind), read) {
                        (seen, read) if seen.is_empty() => read.map(|marks| (marks, false)),
                        (seen, Ok(_) | Err(Halt::Over(_))) => Ok((seen, true)),
                        (_, Err(halt)) => Err(halt),
                    }
                })
            });
            let read = set.best(|t| {
                died |= t.died();
                first(t)
            });
            marks = read.await.and_then(|t| t.out.ok());
            g.hear();
            if marks.is_some() {
                break;
            }
        }
        let marks = match marks {
            Some((marks, sure)) => {
                // No trap but the portal lies on Earth, Air or Water (`earth.lua`, `air.lua`, `water.lua`).
                if let ([mark], true, TrapKind::MagicPortal, true) =
                    (&marks[..], sure, kind, g.state.in_branch(Branch::Planes))
                {
                    let place = g.state.hero.place;
                    Arc::make_mut(&mut g.state.dungeon).portal(place, *mark);
                }
                marks
            }
            // The hero does not do what killed each of them: a Valkyrie read beside the Wizard and an Elvenking in 142 lives, and died of it in all.
            None if died && g.state.ruleset.finds_gear => return Err(Stop::NoWay(what.to_owned()).into()),
            None => find_traps(g).await?,
        };
        if at(&g.state).is_none() {
            let set = g.copies(marks.len(), "a look at the marks", move |i, c| {
                let mark = marks[i];
                Box::pin(async move {
                    c.copy = true;
                    hop(c, mark).await?;
                    walk(c, mark, "a mark").await
                })
            });
            let mut set = set.hurried();
            while at(&g.state).is_none() && set.next().await.is_some() {
                g.hear();
            }
        }
    }
    at(&g.state).ok_or_else(|| Stop::NoWay(what.to_owned()).into())
}

impl State {
    /// The scrolls of gold detection of its open pack that may be cursed: a name says so only once the hero has seen it, and any other counts as uncursed
    /// till then. Some lay so, and the Wizard curses a few things of a pack and names none (`sit.c` `rndcurse`). By the bytes of 113 games on the Plane
    /// of Earth nine heroes held one that was cursed, and none knew. Five of them had nothing to confuse themselves with and never read it, one of
    /// those for 164 s on that plane.
    fn doubtful(&self) -> Vec<char> {
        let told = |i: &Item| i.cursed() || ["uncursed", "blessed"].iter().any(|w| i.name.contains(w));
        let gold = |i: &&Item| i.kind == Kind::SCR_GOLD_DETECTION && !told(i);
        self.pack.items.iter().filter(gold).filter_map(|i| i.letter).collect()
    }

    /// Whether its copies are to read such a scroll for the portal of its plane, unconfused: on Earth and on Air, once on each. On Fire a cursed one
    /// marks forty traps, and on Water each copy reads its own.
    pub fn doubts_scroll(&self) -> bool {
        let here = [planes::EARTH, planes::AIR].contains(&self.depth());
        let tried = self.found.doubted == Some(self.hero.place);
        here && !tried && self.ruleset.finds_gear && self.dazes() == 0 && !self.doubtful().is_empty()
    }
}

/// Has copies read each scroll that may be cursed. One that is marks the portal, the one trap of its plane, and is known for cursed from then on.
/// Says whether one did.
pub async fn doubted(g: &mut Game) -> bool {
    let place = g.state.hero.place;
    g.state.found.doubted = Some(place);
    let scrolls = g.state.doubtful();
    let n = scrolls.len().max(READERS);
    let gold = g.state.shown('$');
    let set = g.copies(n, "a scroll read", move |i, c| {
        let (scroll, gold) = (scrolls[i % scrolls.len()], gold.clone());
        Box::pin(async move {
            c.copy = true;
            c.keys(format!("r{scroll}")).await?;
            let mut marks = c.state.shown('$');
            marks.retain(|m| !gold.contains(m));
            match (greedy(&c.state), &marks[..]) {
                (true, [mark]) => Ok((scroll, *mark)),
                _ => Err(Stop::NoWay("a mark".to_owned()).into()),
            }
        })
    });
    let read = set.best(first).await.and_then(|t| t.out.ok());
    if let Some((scroll, mark)) = read {
        Arc::make_mut(&mut g.state.dungeon).portal(place, mark);
        g.state.pack.learn(|i| {
            if i.letter == Some(scroll) {
                i.bless = Bless::Cursed;
            }
        });
    }
    tracing::info!(n, portal = ?read, text = %g.state.progress().summary, "a scroll that may be cursed");
    read.is_some()
}

/// The trap of that kind on its level, or what a cursed scroll of gold detection marked there as one of some kind.
fn seen(s: &State, kind: TrapKind) -> Vec<Square> {
    if let Some(trap) = s.level().and_then(|l| l.trap_of(kind)) {
        return vec![trap.at];
    }
    let marked = s.found.marked.iter().filter(|(at, _)| *at == s.hero.place);
    marked.flat_map(|(_, all)| all.iter().copied()).collect()
}

/// Whether the hero holds what [`trap`] reads.
pub fn reads(s: &State) -> bool {
    let gold = |i: &Item| i.kind == Kind::SCR_GOLD_DETECTION;
    let cursed = |i: &Item| gold(i) && i.cursed();
    s.pack.all().any(cursed) || s.pack.all().any(gold) && s.dazes() > 0
}

/// Finds the vibrating square with nothing to read: copies step on every square that may be it, each on its own share of them.
pub async fn tread(g: &mut Game) -> Result<(), Halt> {
    const TREADS: usize = 48;
    /// It is never nearer to the level's edge (`mkinvokearea` in `mkmaze.c`).
    const MAY: Room = Room {
        low: Square::new(7, 6),
        high: Square::new(73, 16),
    };
    const LONG: Duration = Duration::from_secs(40);
    const STOPS: usize = 30;
    const IDLE: u16 = 6;
    let is = |s: &State| {
        s.level()
            .is_some_and(|l| l.trap_of(TrapKind::VibratingSquare).is_some())
    };
    map_told(g).await;
    // Nor is it in line with the stairs up, or within 11 squares of them.
    const OFF: u8 = 11;
    let clear = |up: Option<Square>, s: &Square| {
        up.is_none_or(|up| {
            let (x, y) = (s.x.abs_diff(up.x), s.y.abs_diff(up.y));
            x > 0 && y > 0 && x != y && s.dist(up) > OFF
        })
    };
    let place = g.state.hero.place;
    // Gold lies over what a cursed scroll of gold detection marked, and hides what ground that is.
    let up = g.state.level().and_then(Level::up);
    let marked = g.state.found.marked.iter().filter(|(at, _)| *at == place);
    let marked = marked
        .flat_map(|(_, marks)| marks)
        .filter(|s| MAY.holds(**s) && clear(up, s));
    let marked: Arc<[Square]> = marked.copied().collect();
    let may = move |l: &Level, s: &Square| match &marked[..] {
        [] => MAY.holds(*s) && l.traps_may(*s) && clear(l.up(), s),
        marked => marked.contains(s),
    };
    // What earlier copies stood on.
    let mut trodden = match g.state.found.trodden.take() {
        Some((at, trodden)) if at == place => trodden,
        _ => BTreeSet::new(),
    };
    let level = g.state.level().ok_or_else(|| Stop::NoWay("a level".to_owned()))?;
    let new = |s: &Square| !trodden.contains(&(s.cell() as u16));
    let mut squares: Vec<Square> = (0..CELLS)
        .map(Square::of_cell)
        .filter(|s| may(level, s) && new(s))
        .collect();
    if squares.is_empty() {
        trodden.clear();
        squares = (0..CELLS).map(Square::of_cell).filter(|s| may(level, s)).collect();
    }
    squares.sort_unstable_by_key(|s| (s.x / 6, s.y, s.x));
    // With room for one or two copies, those walk over all of it: they went over their 48th of it alone, and gave up.
    let walkers = g.machine().room("a walk over the level").clamp(1, TREADS);
    let size = squares.len().div_ceil(walkers).max(1);
    let mut shares: Vec<Vec<Square>> = squares.chunks(size).map(<[Square]>::to_vec).collect();
    // The last squares are those among a crowd, where one copy to each died before it stood there, set after set.
    let each = shares.len().max(1);
    shares = shares.into_iter().cycle().take(walkers).collect();
    // Rock is no wall to a xorn, and the copies' charges are not the hero's.
    let digs = g.state.chooses() && g.state.alters() && g.state.hero.form.is_none_or(Form::hands);
    let stood = Arc::new(Mutex::new(Vec::new()));
    let told = stood.clone();
    let set = g.copies(shares.len(), "a walk over the level", move |i, c| {
        let mut left = shares[i].clone();
        let (told, may) = (told.clone(), may.clone());
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            // A river of lava or water parts some of these levels, and wings go over it.
            let body = match (i + i / each) % 4 {
                1 => Some(Form::Xorn),
                3 => Some(if c.state.hero.floats() {
                    Form::Xorn
                } else {
                    Form::Vampire
                }),
                _ => None,
            };
            if let Some(body) = body.filter(|b| digs && c.state.hero.form != Some(*b)) {
                shape::turn(c, body).await?;
            }
            let (mut stops, mut idle) = (0, 0);
            while !is(&c.state) {
                let at = c.state.hero.at;
                if c.state.hero.place != place {
                    return Err(Stop::NoWay("the vibrating square".to_owned()).into());
                }
                told.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(at.cell() as u16);
                left.retain(|s| *s != at && c.state.level().is_some_and(|l| may(l, s)));
                let next = left.iter().copied().min_by_key(|s| at.dist(*s));
                let next = next.ok_or_else(|| Stop::NoWay("the vibrating square".to_owned()))?;
                // Who stops to fight on the way is dead ten turns later.
                // What the water spoils of a copy's is not the hero's.
                let way = Way {
                    wet: c.state.breathless(),
                    ..c.state.way(&[])
                };
                match advance(c, next, way, idle).await {
                    Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => left.retain(|s| *s != next),
                    // What is about it hurts a copy, and not the hero: it goes on till it is dead.
                    Err(Halt::Stopped(_)) if stops < STOPS => stops += 1,
                    went => went?,
                }
                idle = if c.state.hero.at == at { idle + 1 } else { 0 };
                if idle > IDLE {
                    left.retain(|s| *s != next);
                    idle = 0;
                }
            }
            Ok(())
        })
    });
    let all = squares.len();
    let mut ends: BTreeMap<String, u32> = BTreeMap::new();
    let mut sample: Vec<String> = Vec::new();
    let judge = |t: &Tried<()>| {
        let end = match &t.out {
            Ok(()) => "found".to_owned(),
            Err(halt) => format!("{halt}").chars().take(40).collect(),
        };
        *ends.entry(end).or_default() += 1;
        if t.died() && sample.len() < 6 {
            let h = &t.state.hero;
            let said = t.state.view.messages.iter().rev().take(3).cloned().collect::<Vec<_>>();
            sample.push(format!("T{} {:?} {}({}) {said:?}", h.turn, h.form, h.hp, h.hp_max));
        }
        first(t)
    };
    set.within(LONG).best(judge).await;
    g.hear();
    trodden.extend(stood.lock().unwrap_or_else(PoisonError::into_inner).iter());
    let trod = trodden.len();
    g.state.found.trodden = Some((place, trodden));
    tracing::info!(found = is(&g.state), all, size, trod, ?ends, ?sample, turn = g.state.hero.turn, form = ?g.state.hero.form, "a walk over the level");
    if is(&g.state) {
        return Ok(());
    }
    Err(Stop::NoWay("the vibrating square".to_owned()).into())
}

/// How often copies go to look for a level. A set takes two seconds, and a look over one level after another half a minute each: two
/// hunts for Vlad that went on to that after three sets took 133 and 145 s.
pub const SEEKS: usize = 8;

impl State {
    /// Whether a level has not `what` it looks for, as a map of it was read: heroes went back up to levels that they had one of. Once none of the levels
    /// had it a map proves nothing, as something may lie on what it did not show: a Samurai had read one of all five that Vlad's Tower may rise from, and
    /// went to none of them again for 9,000 turns. Nor does one with holes that a walk leads to: a Healer's two had 500 squares in them that nobody had seen.
    pub fn ruled_out(&self, what: &str, depth: i16) -> bool {
        let missed = self.found.missed.iter().any(|m| m == what);
        let told = |p: &&Place| self.dungeon.depth(**p) == depth && self.gap(**p).is_none();
        !missed && self.found.mapped.iter().any(|p| told(&p))
    }
}

/// Jumps to the one of some levels, by their depths, that holds what is to be `found`, and goes to where it shows. A level is
/// made as the hero first comes to it, so every copy gets another one there. The game lands as the copy that found it did, which
/// gives it the same level, and is told what that copy saw of it. A copy that has seen `enough` of a level tells of it and is done,
/// and `depths` says from all that was told which are left. It looks `toward` where such a level has what it looks for. After fewer
/// `sets` than [`SEEKS`] the hero does not go on foot.
pub async fn seek_out<F>(
    g: &mut Game,
    what: &str,
    depths: fn(&State) -> Vec<i16>,
    toward: Option<Square>,
    found: F,
    enough: fn(&State) -> bool,
    sets: usize,
) -> Result<(), Halt>
where
    F: Fn(&State) -> bool + Clone + Send + Sync + 'static,
{
    /// The landings on all the levels together, and in how many parts a set asks for them. Of 37 levels found in play, 36
    /// were found in the first half.
    const PARTS: usize = 2;
    const LANDINGS: usize = 48 / PARTS;
    const MOST: usize = 12;
    /// How long it looks before it begins on no other level.
    const WHILE: Duration = Duration::from_secs(40);
    // How long it waits for room for copies, less for fewer sets: the Wizard's Tower is looked for twice.
    let wait = Duration::from_millis(2500) * sets as u32;
    const WHY: &str = "a look for a level";
    // From above Gehennom a scroll goes no deeper than the Valley (`teleport.c` `level_tele`). All copies of a Priestess who had wished
    // for new potions up there looked for Vlad's Tower in it, for four minutes.
    let finds = g.state.ruleset.finds_gear;
    if !finds && !g.state.in_gehennom() && g.state.hero.did(Deed::Gehennom) {
        let valley = g.state.dungeon.depth(Place::new(Branch::Gehennom, 1));
        jump(g, valley).await?;
    }
    let began = g.clock.now();
    let mut set = 0;
    // No copy is the first on a level where the hero's gear is found: it goes to each itself, from the top one down.
    while !finds && set < MOST.min(PARTS * sets) {
        if found(&g.state) {
            return Ok(());
        }
        // The guard lets no copy jump down hurt.
        fit_down(g).await?;
        if !steerable(g).await? {
            break;
        }
        if g.machine().room(WHY) == 0 {
            if g.past(began, wait) {
                break;
            }
            g.clock.sleep(SOON).await;
            continue;
        }
        let (is, to) = (found.clone(), depths(&g.state));
        if to.is_empty() {
            break;
        }
        let copies = g.copies(LANDINGS, WHY, move |i, c| {
            let (is, depth, index) = (is.clone(), to[(i + set) % to.len()], i / to.len());
            // With one or two copies to a set, each set looks on other levels. Those that jump to other levels may roll the same
            // dice, but no two sets.
            let slips = index + set * LANDINGS.div_ceil(to.len());
            Box::pin(async move {
                c.copy = true;
                if slips > 0 {
                    c.play(c.state.shifted(slips, r"\e")).await?;
                }
                // Every other one of those there already lands anew: walls or lava may shut it in.
                if c.state.depth() == depth && index % 2 == 1 {
                    leap(c, depth - 1).await?;
                }
                if c.state.depth() != depth {
                    leap(c, depth).await?;
                }
                let landed = c.log().len();
                map(c).await?;
                roam_for(c, index, SHORT, toward, |s| is(s) || enough(s)).await?;
                if is(&c.state) {
                    Ok(landed)
                } else {
                    Err(Stop::NoWay("what it looks for".to_owned()).into())
                }
            })
        });
        let mut landed = 0;
        let judge = |t: &Tried<usize>| {
            landed += 1;
            match t.out {
                Ok(_) if !t.state.hurt() => Verdict::Take,
                Ok(_) => Verdict::Worth(t.state.hero.hp.into()),
                Err(_) => Verdict::Never,
            }
        };
        let best = copies.within(2 * SHORT).best(judge).await;
        // All of them were refused. Two games spent eight such sets in 0.4 s.
        if landed == 0 && !g.past(began, wait) {
            g.clock.sleep(SOON).await;
            continue;
        }
        set += 1;
        g.hear();
        if let Some(Tried {
            out: Ok(landed),
            state,
            mut log,
            ..
        }) = best
        {
            log.truncate(landed);
            g.replay(log).await?;
            Arc::make_mut(&mut g.state.dungeon).hear(&state.dungeon);
        }
    }
    // With nothing to jump by it looks on one level after another.
    let mut gone = g.state.found.vain.get(what).cloned().unwrap_or_default();
    while (sets >= SEEKS || finds) && !found(&g.state) && (finds || !g.past(began, WHILE)) {
        let here = g.state.depth();
        let read = |s: &State, d: i16| s.ruled_out(what, d);
        let left = depths(&g.state)
            .into_iter()
            .filter(|d| !gone.contains(d) && !read(&g.state, *d));
        // Once all were looked over in vain those come first that it has not seen all of.
        let again = g.state.found.missed.iter().any(|m| m == what);
        let seen = |d: i16| again && !g.state.gaps_at(d);
        let Some(depth) = left.min_by_key(|d| {
            if finds {
                let off = (*d - here).unsigned_abs() + if *d < here { 9 } else { 0 };
                (seen(*d), off)
            } else {
                (false, d.abs_diff(here))
            }
        }) else {
            break;
        };
        if !finds {
            gone.push(depth);
        }
        // A jump to the level she stands on comes to nothing.
        if finds && depth.abs_diff(here) <= 2 {
            walk_to(g, depth).await?;
        } else if depth != here {
            jump(g, depth).await?;
        }
        let is = found.clone();
        if finds && !found(&g.state) {
            map_told(g).await;
        }
        if !read(&g.state, g.state.depth()) {
            match look_about(g, what, move |s| is(s) || enough(s)).await {
                Err(Halt::Stopped(Stop::NoWay(_))) => {}
                looked => looked?,
            }
        }
        // A level is not done with while a walk leads to where nobody has seen what is there. In a crowd such a look is over in a moment: a Wizard went
        // round over five levels for 227 s, and for 300 s in another game, each struck off with most of its squares unseen and the stairs on one of them.
        if finds && !found(&g.state) && g.state.depth() == depth && trek::peeks(g).await? {
            return Err(Stop::Alone.into());
        }
        if finds && !found(&g.state) {
            g.state.found.vain.entry(what.to_owned()).or_default().push(depth);
            return Err(Stop::Alone.into());
        }
    }
    if found(&g.state) {
        return Ok(());
    }
    // Once all are looked over in vain they are looked over again, and on foot.
    g.state.found.vain.remove(what);
    g.state.found.peeked.clear();
    if finds && !g.state.found.missed.iter().any(|m| m == what) {
        g.state.found.missed.push(what.to_owned());
    }
    Err(Stop::NoWay(what.to_owned()).into())
}

/// Where a hero with nothing to wish by goes on.
pub enum Onward {
    /// To a place of this level to wish at.
    Place,
    /// To the next level, by its stairs, or through the floor where it digs.
    Down(Option<Square>),
}

/// Looks for a place to wish at, and else for the stairs down. Half the copies stay on this level. The others go on down as soon as
/// they can, by the stairs or through the floor where the hero `digs`, and look there. A level is made as the hero first comes to
/// it, so each of them gets another, and soon one stands on a level with a fountain. The hero goes down as that one did, which gives
/// it the same level, and is told what that one saw.
pub async fn onward(g: &mut Game, digs: bool) -> Result<Onward, Halt> {
    let place = |s: &State| s.place_left();
    for _ in 0..SETS {
        if place(&g.state) {
            return Ok(Onward::Place);
        }
        if g.machine().room("a look about") == 0 {
            let is = move |s: &State| place(s) || digs || s.stairs_down().is_some();
            roam(g, 0, STRETCHES, None, is, |_| false).await?;
            break;
        }
        let mut set = g.copies(FIRST, "a look about", move |i, c| Box::pin(ahead(c, i, digs)));
        let mut end = g.clock.sleep(LONGEST);
        while let Either::Left((Some(t), rest)) = select(set.next(), end).await {
            end = rest;
            g.hear();
            if place(&g.state) {
                return Ok(Onward::Place);
            }
            if let Ok(landed) = t.out
                && !t.state.hurt()
            {
                let mut log = t.log;
                // One that found a place on this level has a way there that the hero does not know.
                if landed > 0 {
                    log.truncate(landed);
                }
                g.replay(log).await?;
                Arc::make_mut(&mut g.state.dungeon).hear(&t.state.dungeon);
                return Ok(Onward::Place);
            }
        }
        if digs || g.state.stairs_down().is_some() {
            break;
        }
    }
    match g.state.stairs_down() {
        _ if place(&g.state) => Ok(Onward::Place),
        None if !digs => Err(Stop::NoWay("a fountain or the stairs down".to_owned()).into()),
        at => Ok(Onward::Down(at)),
    }
}

/// Looks for a place to wish at in a copy, every other one on the levels below too. Answers how much it had played when it came to
/// the level where it saw one.
async fn ahead(c: &mut Game, index: usize, digs: bool) -> Result<usize, Halt> {
    /// How many stretches one that digs looks about on a level before it digs on.
    const LOOKS: usize = 12;
    c.copy = true;
    let place = |s: &State| s.place_left();
    let goes = index.is_multiple_of(2);
    let mut landed = 0;
    if digs && goes && index > 0 {
        c.play(c.state.shifted(index / 2, r"\e")).await?;
    }
    loop {
        // Heroes of the first levels die on the fifth.
        let on = goes && c.state.depth() < 4;
        let looks = match () {
            _ if digs && on && landed == 0 => 0,
            _ if digs && on => LOOKS,
            _ => STRETCHES,
        };
        let is = move |s: &State| place(s) || on && !digs && s.stairs_down().is_some();
        // One with nothing left to see that knows a way down searches for no hidden way.
        let looked = roam(c, index, looks, None, is, move |s| digs || s.stairs_down().is_some()).await;
        if place(&c.state) {
            return Ok(landed);
        }
        match looked {
            Err(Halt::Stopped(Stop::NoWay(_))) if digs && on => {}
            looked => looked?,
        }
        let from = c.state.hero.place;
        match c.state.stairs_down() {
            _ if !on => return Err(Stop::NoWay("a fountain".to_owned()).into()),
            Some(at) if !digs => {
                walk(c, at, "the stairs down").await?;
                c.keys(">").await?;
            }
            _ => dig(c).await?,
        }
        // The Mines have no fountain this far up. Whoever comes to them tells which stairs lead there.
        if c.state.hero.place == from || c.state.in_branch(Branch::Mines) {
            return Err(Stop::NoWay("a level below".to_owned()).into());
        }
        landed = c.log().len();
    }
}

/// How long the copies look at the most.
const LONGEST: Duration = Duration::from_secs(20);

/// Walks about the level until it is `found`, each of a set another way. Once nothing is left to see it searches for hidden ways,
/// unless it is `over`. What stands at a square of every such level is looked for `toward` it.
pub async fn roam<F>(
    g: &mut Game,
    index: usize,
    stretches: usize,
    toward: Option<Square>,
    found: F,
    over: impl Fn(&State) -> bool + Send,
) -> Result<(), Halt>
where
    F: Fn(&State) -> bool + Send,
{
    roam_on(g, index, stretches, toward, found, over, &mut vec![0u8; CELLS]).await
}

/// The same with what was searched so far, by the turns each square was searched for.
pub async fn roam_on<F>(
    g: &mut Game,
    index: usize,
    stretches: usize,
    toward: Option<Square>,
    found: F,
    over: impl Fn(&State) -> bool + Send,
    searched: &mut [u8],
) -> Result<(), Halt>
where
    F: Fn(&State) -> bool + Send,
{
    let place = g.state.hero.place;
    let mut draw = draws(index);
    let mut searches = 0;
    let mut dry = false;
    for stretch in 0..stretches {
        if found(&g.state) {
            return Ok(());
        }
        if g.state.hero.place != place {
            break;
        }
        fight(g).await?;
        // The first of a set goes to what is nearest. The others go another way first, and at times later.
        let strays = toward.is_some() || index > 0 && (stretch < 2 || draw(4) == 0);
        let (at, turn) = (g.state.hero.at, g.state.hero.turn);
        if !strays && !dry {
            let count = 1 + draw(3) as u8;
            g.play(Request::Explore { count, near: Some(2) }).await?;
            // It knows of no locked doors, and of nothing behind them.
            dry = (g.state.hero.at, g.state.hero.turn) == (at, turn);
            continue;
        }
        let any = Square::new(1 + draw(78) as u8, 1 + draw(20) as u8);
        let to = toward.filter(|_| draw(4) > 0).unwrap_or(any);
        match g.state.brink(to, if strays { 1 } else { 0 }) {
            Some(next) => {
                let went = walk_until(g, next, "what is unseen", |s| found(s)).await;
                match went {
                    Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => g.play(Request::search(3)).await?,
                    went => went?,
                }
                dry = false;
            }
            None if searches < SEARCHES && !over(&g.state) => {
                searches += 1;
                let Some(spot) = g.state.hides(searched, &mut draw) else {
                    break;
                };
                match walk(g, spot, "where a way may be hidden").await {
                    Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {}
                    went => went?,
                }
                const TURNS: u8 = 8;
                g.play(Request::search(TURNS.into())).await?;
                for (_, q) in g.state.hero.at.around() {
                    searched[q.cell()] = searched[q.cell()].saturating_add(TURNS);
                }
                dry = false;
            }
            None => break,
        }
    }
    if found(&g.state) {
        return Ok(());
    }
    Err(Stop::NoWay("what it looks for".to_owned()).into())
}

/// Draws of its own for each of a set, so that no two go the same way.
fn draws(index: usize) -> impl FnMut(usize) -> usize + Send {
    let mut x = (index as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    move |n| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 20) as usize % n.max(1)
    }
}

impl State {
    /// How often it can confuse itself: by its potions, or in a monster's body by scrolls of confuse monster (`read.c`).
    pub fn dazes(&self) -> u32 {
        let monster = self.ruleset.finds_gear && self.hero.form.is_some();
        let scrolls = if monster {
            self.pack.count(Kind::SCR_CONFUSE_MONSTER)
        } else {
            0
        };
        self.pack.count(Kind::POT_CONFUSION) + scrolls
    }
}

/// Reads a scroll of gold detection for the traps of this level, portals and the vibrating square among them, and answers their
/// squares. A cursed one marks each with gold, trapped doors and chests too, and tells none from another. Any other wants the
/// hero confused, so a potion goes before it; then the level holds each trap for what it is.
pub async fn find_traps(g: &mut Game) -> Result<Vec<Square>, Halt> {
    let lacks = |k: Kind| Stop::Lacks(k.to_string());
    let scroll = at_hand(g, Kind::SCR_GOLD_DETECTION).await?;
    let scroll = scroll.ok_or_else(|| lacks(Kind::SCR_GOLD_DETECTION))?;
    let cursed = g.state.pack.letter(scroll).is_some_and(Item::cursed);
    let mut drink = String::new();
    if !cursed && !g.state.hero.is(Conditions::CONFUSED) {
        drink = match at_hand(g, Kind::POT_CONFUSION).await? {
            Some(l) => format!(r"q{l}\e"),
            None if g.state.dazes() > 0 => {
                let l = letter(&g.state, |i| i.kind == Kind::SCR_CONFUSE_MONSTER);
                l.map(|l| format!(r"r{l}\e")).unwrap_or_default()
            }
            None => return Err(lacks(Kind::POT_CONFUSION).into()),
        };
    }
    // The horn does nothing one time in five.
    let horn = letter(&g.state, |i| i.kind == Kind::UNICORN_HORN && !i.cursed());
    let clear = horn.filter(|_| !cursed);
    let clear = clear.map_or(String::new(), |h| format!(r"a{h}\e").repeat(2));
    let gold = g.state.shown('$');
    // The first Escape closes the map, the second the question what to call a scroll that did not make itself known, as a cursed
    // one does not. One that a monster has cursed shows as much only now. Its marks go from the map again where that changes by itself, as on
    // the Planes of Air and Water, so that they are read before the Escape.
    let mut marks = Vec::new();
    // There no more is known than what is in sight, and the one trap is the portal: the mark is gone with the map. By the player's view
    // all copies of a race read their scrolls there and saw no portal.
    let fades = g.state.level().is_some_and(Level::fades);
    if cursed || g.state.hero.cursed_turn.is_some() || fades || g.state.ruleset.finds_gear {
        g.keys(format!("{drink}r{scroll}")).await?;
        let greedy = greedy(&g.state);
        let (new, traps) = (g.state.shown('$').len(), g.state.shown('^').len());
        tracing::info!(cursed, greedy, gold = gold.len(), new, traps, said = ?g.state.view.prompt, "read a scroll of gold detection");
        marks = if fades { g.state.shown('^') } else { Vec::new() };
        if marks.is_empty() {
            marks = g.state.shown('$');
            if greedy {
                let new = marks.iter().copied().filter(|m| !gold.contains(m));
                g.state.found.marked = Some((g.state.hero.place, new.collect()));
            }
        }
        g.keys(format!(r"\e\e{clear}")).await?;
        if let ([at], true) = (&marks[..], fades) {
            let place = g.state.hero.place;
            Arc::make_mut(&mut g.state.dungeon).portal(place, *at);
        }
    } else {
        g.keys(format!(r"{drink}r{scroll}\e\e{clear}")).await?;
    }
    marks.retain(|m| !gold.contains(m));
    if marks.is_empty()
        && let Some(level) = g.state.level()
    {
        marks.extend(level.traps.iter().map(|t| t.at));
    }
    Ok(marks)
}

/// Whether the game says that a scroll of gold detection was cursed, and marked traps with gold (`detect.c` `display_trap_map`). One that shows gold
/// itself says "very greedy, and sense gold".
pub fn greedy(s: &State) -> bool {
    told(s, "very greedy") && !told(s, "sense gold")
}

/// Whether the game says so, in a message or before the question for a place on the map that a scroll of detection ends with: copies heard no scroll
/// of gold detection for what it was where gold lay on the level, and made one after another.
pub fn told(s: &State, what: &str) -> bool {
    let mut said = s.view.messages.iter().chain(&s.view.prompt);
    said.any(|m| m.contains(what))
}

/// The letter of one in the open pack, or taken out of the bag.
async fn at_hand(g: &mut Game, kind: Kind) -> Result<Option<char>, Halt> {
    let is = |i: &Item| i.kind == kind;
    // A blessed map shows the hidden doors too.
    let open = g.state.pack.items.iter().filter(|i| is(i)).max_by_key(|i| i.bless);
    match open.and_then(|i| i.letter) {
        Some(l) => Ok(Some(l)),
        None => take_out(g, is, 1).await,
    }
}

/// The stairs of this branch that lead up or down, which copies look for where nobody has seen them.
pub async fn way(g: &mut Game, up: bool) -> Result<Square, Halt> {
    let what = if up { "the stairs up" } else { "the stairs down" };
    // A map may show stairs that nothing seen leads to: a Tourist stood before them for 1,600 turns, behind a hidden door.
    let leads = |s: &State, at: Square| s.pack.all().any(|i| i.kind.digs()) || s.comes_to(at);
    let at = move |s: &State| {
        let way = s.level().and_then(|l| l.way(up)).map(|w| w.at);
        way.filter(|at| leads(s, *at))
    };
    look_about(g, what, move |s| at(s).is_some()).await?;
    at(&g.state).ok_or_else(|| Stop::NoWay(what.to_owned()).into())
}

impl State {
    /// The stairs down of this level, or a hole to the next, if the hero knows a way to them.
    pub fn stairs_down(&self) -> Option<Square> {
        let level = self.level()?;
        let Place { branch, level: n } = self.hero.place;
        let next = Place::new(branch, n + 1);
        // One lay right behind the only door on. A Healer went round it to look for stairs, for 300 s on Dlvl 1.
        let hole =
            |t: &&Trap| matches!(t.kind, TrapKind::Hole | TrapKind::TrapDoor) && t.to.is_none_or(|to| to == next);
        let holes = level.traps.iter().filter(hole).map(|t| t.at);
        let mut ways = level.way(false).map(|w| w.at).into_iter().chain(holes);
        ways.find(|at| self.comes_to(*at))
    }

    /// Whether a way there is known that nothing stands on for good, such as a floating eye in a corridor.
    pub(crate) fn comes_to(&self, to: Square) -> bool {
        let bars = |m: &&Monster| m.quiet() && self.missile().is_none();
        let quiet: Vec<Square> = self.view.monsters.iter().filter(bars).map(|m| m.at).collect();
        let way = Way {
            secrets: true,
            ..self.way(&quiet)
        };
        !quiet.contains(&to) && self.level().is_some_and(|l| route(l, self.hero.at, to, &way).is_some())
    }

    /// A square to search from, drawn by how likely a turn there is to find a hidden way: every wall may hide a door, the more so
    /// the more unseen ground lies behind it, and a corridor that ends goes on. A turn finds what is beside it 1 time in 7.
    pub(crate) fn hides(&self, searched: &[u8], draw: &mut impl FnMut(usize) -> usize) -> Option<Square> {
        const END: f64 = 6.0;
        let level = self.level()?;
        let ways = Reach::new(level, self.hero.at, &self.way(&[]));
        let at = |x: i16, y: i16| Square::on_map(x, y).map(|q| level.terrain(q));
        let unseen = |x: i16, y: i16| at(x, y) == Some(Terrain::Unseen);
        let open = |q: Square| ways.cost(q).is_some();
        let hidden = |q: Square| -> f64 {
            let (x, y) = (i16::from(q.x), i16::from(q.y));
            let sides = q.around().filter(|(d, _)| !d.diagonal());
            let worth = match level.terrain(q) {
                // The ground behind it, 9 squares deep and 7 wide.
                Terrain::Wall => {
                    let blank = |(_, from): (Dir, Square)| {
                        let (dx, dy) = (x - i16::from(from.x), y - i16::from(from.y));
                        let behind = (1..=9i16).flat_map(|n| (-3..=3i16).map(move |w| (n, w)));
                        let blank = |(n, w): &(i16, i16)| unseen(x + dx * n + dy * w, y + dy * n + dx * w);
                        // The map of a level that is the same in every game shows ground that no way leads to yet, stairs too. A
                        // Wizard searched every wall about those of his third Quest level for 8,000 turns, but the one beside them.
                        let apart = Square::on_map(x + dx, y + dy);
                        let ground = |q| matches!(level.terrain(q), Terrain::Floor | Terrain::Stairs);
                        let apart = apart.is_some_and(|q| ground(q) && !open(q));
                        if apart && self.ruleset.finds_gear {
                            1.0
                        } else if unseen(x + dx, y + dy) {
                            behind.filter(blank).count() as f64 / 63.0
                        } else {
                            0.0
                        }
                    };
                    sides.filter(|(_, n)| open(*n)).map(blank).fold(0.0, f64::max).powi(2)
                }
                Terrain::Unseen | Terrain::Rock => {
                    let ends = |(_, n): (Dir, Square)| {
                        open(n)
                            && level.terrain(n) == Terrain::Floor
                            && n.around().filter(|(_, m)| open(*m)).count() <= 1
                    };
                    if sides.into_iter().any(ends) { END } else { 0.0 }
                }
                _ => 0.0,
            };
            worth * (6.0f64 / 7.0).powi(searched[q.cell()].into())
        };
        let hidden: Vec<f64> = (0..CELLS).map(|c| hidden(Square::of_cell(c))).collect();
        let worth = |q: Square| {
            let all: f64 = q.around().map(|(_, n)| hidden[n.cell()]).sum();
            Some((q, (all / f64::from(12 + ways.cost(q)?) * 1e4) as usize))
        };
        let spots: Vec<(Square, usize)> = level.known().filter_map(worth).filter(|w| w.1 > 0).collect();
        let mut left = draw(spots.iter().map(|w| w.1).sum());
        let drawn = |w: &&(Square, usize)| {
            let hit = left < w.1;
            left = left.saturating_sub(w.1);
            hit
        };
        spots.iter().find(drawn).map(|w| w.0)
    }

    /// The nearest square with something unseen beside it that it can walk to.
    pub fn unwalked(&self) -> Option<Square> {
        let boulders = self.boulders();
        brink(self.level()?, self.hero.at, self.hero.at, 0, &self.way(&boulders))
    }

    /// The square to go on from: one the hero can come to that has something unseen beside it, near here and near `to`, which
    /// weighs as much as `pull` steps a square.
    pub fn brink(&self, to: Square, pull: u32) -> Option<Square> {
        let level = self.level()?;
        let boulders = self.boulders();
        let on_foot = Way {
            secrets: true,
            ..self.way(&boulders)
        };
        let digs = self.pack.all().any(|i| i.kind.digs());
        let at = self.hero.at;
        brink(level, at, to, pull, &on_foot)
            .or_else(|| {
                let past = Way { digs: true, ..on_foot };
                digs.then(|| brink(level, at, to, pull, &past))?
            })
            // The traps of a room full of them lead each to a square of its own, and that may be the only way on.
            .or_else(|| {
                let ways = Reach::new(level, at, &on_foot);
                let new = |t: &&Trap| t.kind == TrapKind::Teleport && t.at != at && !level.sent(t.at);
                let traps = level.traps.iter().filter(new);
                traps.filter_map(|t| Some((ways.cost(t.at)?, t.at))).min().map(|t| t.1)
            })
    }
}

fn brink(level: &Level, at: Square, to: Square, pull: u32, way: &Way) -> Option<Square> {
    let ways = Reach::new(level, at, way);
    let dark = |s: Square| s.around().any(|(_, n)| level.terrain(n) == Terrain::Unseen);
    let all = level.known().filter(|s| *s != at && dark(*s));
    let worth = |s: Square| Some((ways.cost(s)? + pull * u32::from(s.dist(to)), s));
    all.filter_map(worth).min().map(|w| w.1)
}

/// The steps toward a square that no way leads to as far as is seen, to where more of the level will show.
pub fn toward(level: &Level, at: Square, to: Square, way: &Way) -> Option<Vec<(Dir, Square)>> {
    let next = brink(level, at, to, 2, way)?;
    Reach::new(level, at, way).path(next)
}
