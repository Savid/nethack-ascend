//! What it makes for the way up out of what it has: one zap of the wand of polymorph at a pile changes each stack in it into another of its
//! class, and a stack stays a stack (`zap.c` `poly_obj`). The blank scrolls that water left it become scrolls of charging, and the water
//! that was its potions becomes potions of gain level. Cursed, each of those takes it up a level, with the Amulet too. Copies zap first
//! and read or drink one of what came of it, and the hero zaps as the copy did that has what it wants.

use super::live::shifted;
use super::{ink, shape};
use crate::copies::{Tried, Verdict};
use crate::data::{Class, Kind};
use crate::geom::{Branch, Square};
use crate::guard::Refusal;
use crate::kit::Goal;
use crate::machine::Step;
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Bless, Form, Item, State};
use crate::text::Conditions;

/// The blank scrolls it keeps to write on, or half of them where they are few, and the fewest that are worth a charge.
const PAPER: u32 = 5;
const LEAST: u32 = 3;
/// Sets of copies in vain, after which it goes on without.
const VAIN: u8 = 3;
const SETS: usize = 3;
const COPIES: usize = 64;

impl Item {
    fn water(&self) -> bool {
        self.kind == Kind::POT_WATER && self.bless == Bless::Uncursed && !self.name.contains("unpaid")
    }

    fn lifts(&self) -> bool {
        self.kind == Kind::POT_GAIN_LEVEL && !self.cursed()
    }
}

impl State {
    /// Whether nothing keeps it from its papers and its potions.
    fn brews(&self) -> bool {
        let shown = self.view.prompt.is_none() && self.view.status.is_some() && !self.view.engulfed;
        let sees = !self.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        shown && sees && !self.pressed(1) && !self.hero.floats() && self.hero.form.is_none_or(Form::hands)
    }
}

impl State {
    /// Whether it has less to write on than two leaps past the mazes take.
    fn lacks_paper(&self) -> bool {
        const LEAPS: u32 = 4;
        self.blanks() < LEAPS && self.pack.holds(Kind::MAGIC_MARKER) && !self.pack.relics().amulet
    }
}

/// Dips scrolls that are of no use to it here into plain water, which leaves them blank (`potion.c` `dip_potion_ok`, `trap.c` `water_damage`).
/// Says whether it has more to write on.
pub async fn wash(g: &mut Game) -> Result<bool, Halt> {
    const USED: [Kind; 7] = [
        Kind::SCR_BLANK_PAPER,
        Kind::SCR_CHARGING,
        Kind::SCR_TELEPORTATION,
        Kind::SCR_CONFUSE_MONSTER,
        Kind::SCR_MAGIC_MAPPING,
        Kind::SCR_REMOVE_CURSE,
        Kind::SCR_GOLD_DETECTION,
    ];
    let s = &g.state;
    let spare = |i: &&Item| i.kind.class() == Class::Scroll && !USED.contains(&i.kind) && !i.name.contains("unpaid");
    let most = s.pack.items.iter().filter(spare).max_by_key(|i| i.count);
    let (scroll, water) = (
        most.and_then(|i| i.letter),
        s.pack.find(Item::water).and_then(|i| i.letter),
    );
    let (Some(scroll), Some(water)) = (scroll, water) else {
        return Ok(false);
    };
    let blanks = s.blanks();
    g.keys(r"#dip\r").await?;
    g.answer("want to dip?", scroll).await?;
    // A fountain or a pool underfoot is asked about first.
    g.answer(" into the ", "n").await?;
    g.answer("into?", water).await?;
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    tracing::info!(blanks, now = g.state.blanks(), said = ?g.state.view.messages, "washed a scroll");
    Ok(g.state.blanks() > blanks)
}

/// Makes what it goes up with, a thing at a time. Says whether it did something.
pub async fn supply(g: &mut Game) -> Result<bool, Halt> {
    // Nobody lingers where Juiblex may come: what he has swallowed is deadly ill.
    if !g.state.brews() || g.state.may_be_swamp() && g.state.shifter().is_some() {
        return Ok(false);
    }
    // What takes it past the mazes comes before all else, and then the minotaurs: a Caveman whose last paper told him the portals of the
    // Planes died of four of them.
    let last = g.state.dungeon.vibrating() == Some(g.state.hero.place);
    let leap = g.state.pack.relics().candelabrum && !g.state.invoked() && !last;
    if g.state.lacks_paper() && wash(g).await? {
        return Ok(true);
    }
    let pair = [Kind::SCR_TELEPORTATION, Kind::SCR_CONFUSE_MONSTER];
    if let Some(kind) = pair
        .into_iter()
        .find(|k| leap && !g.state.bears_up() && !g.state.pack.holds(*k) && g.state.writes(*k))
    {
        return ink::write(g, kind).await;
    }
    if ink::purge(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    let sum = |is: fn(&Item) -> bool| s.pack.items.iter().filter(|i| is(i)).map(|i| i.count).sum::<u32>();
    let bodies = s.pack.charges(Kind::WAN_POLYMORPH);
    let (water, lifts) = (sum(Item::water), sum(Item::lifts));
    let paper = s.blanks();
    let keeps = PAPER.min(paper / 2);
    // The last charge too: each of those scrolls gives it more.
    if bodies > 0 && paper >= keeps + LEAST && s.pack.count(Kind::SCR_CHARGING) < 2 && s.found.scribed < VAIN {
        return change(g, Kind::SCR_BLANK_PAPER, paper - keeps, Kind::SCR_CHARGING).await;
    }
    if chart(g).await? {
        return Ok(true);
    }
    let s = &g.state;
    // A zap down is a hole at once, where a pick takes twenty turns for each floor of Gehennom.
    let bores = |i: &Item| i.kind == Kind::WAN_DIGGING && i.spe <= 0 && !i.name.contains("unpaid");
    let sinks = s.reached.contains(&Goal::Bell) && !s.invoked() && s.digger().is_none() && !(leap && s.bears_up());
    let wand = s.pack.find(bores).and_then(|i| i.letter);
    let mapped = s.pack.holds(Kind::SCR_MAGIC_MAPPING) || !s.writes(Kind::SCR_MAGIC_MAPPING);
    let spare = s.pack.count(Kind::SCR_CHARGING) > 2 || bodies > 1 && mapped && s.charges();
    if let Some(l) = wand.filter(|_| sinks && spare) {
        return shape::charge(g, l).await.map(|()| true);
    }
    let pen = s.pack.find(|i| i.kind == Kind::MAGIC_MARKER).and_then(|i| i.letter);
    // Full again it writes three such scrolls for the one it takes, and a map tells the way to Vlad's stairs at once, where a look for
    // them took minutes.
    let kept = u32::from(if leap { paper < 2 } else { bodies < 3 || paper == 0 });
    let refills = s.pack.count(Kind::SCR_CHARGING) > kept;
    if let Some(l) = pen.filter(|_| s.found.dry.is_some() && !s.found.inked && refills) {
        shape::charge(g, l).await?;
        (g.state.found.inked, g.state.found.dry) = (true, None);
        return Ok(true);
    }
    // What it goes up with can wait till it has the Book: at the start of the way down that took a hero half a minute.
    let up = s.pack.relics().book || s.pack.relics().amulet || s.invoked();
    if up && bodies > 1 && water >= LEAST && s.found.brewed < VAIN {
        return change(g, Kind::POT_WATER, water, Kind::POT_GAIN_LEVEL).await;
    }
    let lifts = lifts > 0;
    // The last paper is for a charge. Gold detection shows a confused reader the portals of the Planes.
    let spare = !leap || paper > 1 || s.charger().is_some();
    let booked = s.pack.relics().book;
    let wants = [
        // The liches and the Wizard curse the relics, and the ritual fails.
        (Kind::SCR_REMOVE_CURSE, 1, booked && !s.invoked()),
        (Kind::SCR_MAGIC_MAPPING, 1, spare),
        (Kind::SCR_REMOVE_CURSE, 1, up && lifts),
        (Kind::SCR_CONFUSE_MONSTER, 2, up && lifts),
        (Kind::SCR_GOLD_DETECTION, 1, up),
        (Kind::SCR_CONFUSE_MONSTER, 1, up),
    ];
    let next = wants
        .into_iter()
        .find(|(k, n, due)| *due && s.pack.count(*k) < *n && s.writes(*k));
    if let Some((kind, ..)) = next {
        return ink::write(g, kind).await;
    }
    if up { curse(g).await } else { Ok(false) }
}

/// Makes a scroll of magic mapping of blank ones where it has no ink for that, once it is past Juiblex's water: copies read it on every
/// level, and it is never spent. Of eight heroes without a marker five came to the depth of Vlad's stairs, and only one found them in five
/// minutes; with one it was seven of eight. Says whether it did something.
pub async fn chart(g: &mut Game) -> Result<bool, Halt> {
    /// The last level that Juiblex's may be (`dungeon.lua`), and the most it lays down for it.
    const SWAMP: u8 = 7;
    const FEW: u32 = 4;
    let s = &g.state;
    let kind = Kind::SCR_MAGIC_MAPPING;
    let deep = s.in_branch(Branch::Gehennom) && s.hero.place.level > SWAMP && !s.pack.relics().candelabrum;
    let lacks = !s.pack.holds(kind) && !s.writes(kind) && s.pack.charges(Kind::WAN_POLYMORPH) > 1;
    let paper = s.blanks().min(FEW);
    if g.copy || !deep || !lacks || paper == 0 || !s.brews() || s.found.charted >= VAIN {
        return Ok(false);
    }
    change(g, Kind::SCR_BLANK_PAPER, paper, kind).await
}

/// Lays so many of a kind at its feet and changes them.
async fn change(g: &mut Game, from: Kind, mut n: u32, to: Kind) -> Result<bool, Halt> {
    let s = &g.state;
    let at = s.hero.at;
    let free = |q: Square| {
        let clear = !s.found.things.contains_key(&(q.cell() as u16)) && s.monster_at(q).is_none();
        s.bare(q) && clear && !s.boulders().contains(&q)
    };
    // What else lies there would change too.
    if !free(at) {
        let Some((dir, _)) = at.around().find(|(_, q)| free(*q)) else {
            tracing::info!(?at, "no floor for a pile");
            return Ok(false);
        };
        let turn = s.hero.turn;
        return g.keys(dir.key()).await.map(|()| g.state.hero.turn > turn);
    }
    match to {
        Kind::SCR_CHARGING => g.state.found.scribed += 1,
        Kind::SCR_MAGIC_MAPPING => g.state.found.charted += 1,
        _ => g.state.found.brewed += 1,
    }
    let mine = |i: &&Item| i.kind == from && (from != Kind::POT_WATER || i.water());
    let laid = n;
    let mut lays = Vec::new();
    for i in g.state.pack.items.iter().filter(mine) {
        let few = i.count.min(n);
        n -= few;
        if let Some(l) = i.letter.filter(|_| few > 0) {
            lays.push(if few == i.count {
                format!("d{l}")
            } else {
                format!("d{few}{l}")
            });
        }
    }
    let had: Vec<(u32, u32)> = g.state.pack.items.iter().map(|i| (i.id, i.count)).collect();
    let mut empty = false;
    let mut judge = |t: &Tried<Made>| match &t.out {
        Ok(made) if made.count > 0 && !t.died() => Verdict::Worth(made.count.into()),
        Ok(made) => {
            empty |= made.empty;
            Verdict::Never
        }
        _ => Verdict::Never,
    };
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let (lays, had) = (lays.clone(), had.clone());
        let set = g.copies_from(n, COPIES, "another pile", move |i, c| {
            let (lays, had) = (lays.clone(), had.clone());
            Box::pin(async move {
                c.copy = true;
                // Nobody writes in the dust under a pile, so that comes first.
                shifted(c, i).await?;
                // Past the guard, which keeps what may be holy.
                for keys in lays {
                    let request = Request::keys(keys).json();
                    c.replay(vec![Step { request, expect: None }]).await?;
                }
                zapped(c, &had, to).await
            })
        });
        set.better(&mut best, &mut judge).await;
        // A stack of one that came right is one scroll, and the whole pile lies there but once.
        if best.as_ref().is_some_and(|(worth, _)| 2 * worth >= i64::from(laid)) {
            break;
        }
    }
    let Some((made, log)) = best.and_then(|(_, t)| Some((t.out.ok()?, t.log))) else {
        tracing::info!(%from, %to, empty, "no copy made it");
        if empty {
            g.state.pack.learn(|i| {
                if i.kind == Kind::WAN_POLYMORPH {
                    i.spe = 0;
                }
            });
        }
        // Another turn has other dice.
        return g.play(Request::search(1)).await.map(|()| true);
    };
    let same = g.replay(log[..made.steps].to_vec()).await?;
    if same {
        learn(g, &made.letters, |i| i.kind = to);
    }
    tracing::info!(%to, count = made.count, same, said = ?g.state.view.messages, text = %g.state.progress().summary, "another pile");
    Ok(true)
}

/// What a copy made of a pile: where that is in its pack, how many, and how much of the log leads there.
#[derive(Default)]
struct Made {
    letters: Vec<char>,
    count: u32,
    steps: usize,
    /// The wand it counted on had nothing left.
    empty: bool,
}

fn learn(g: &mut Game, letters: &[char], tell: impl Fn(&mut Item)) {
    g.state.pack.learn(|i| {
        if i.letter.is_some_and(|l| letters.contains(&l)) {
            tell(i);
        }
    });
    g.state.learn_looks();
}

async fn take_up(g: &mut Game) -> Result<(), Halt> {
    g.keys(",").await?;
    if !g.state.view.menu().is_empty() {
        g.keys(r".\r").await?;
    }
    // So much is heavy, and it asks for each.
    for _ in 0..4 {
        let heavy = |p: &str| ["trouble", "difficulty", "Continue"].iter().any(|w| p.contains(w));
        if !g.state.view.prompt.as_deref().is_some_and(heavy) {
            break;
        }
        g.keys("y").await?;
    }
    Ok(())
}

async fn zapped(c: &mut Game, had: &[(u32, u32)], to: Kind) -> Result<Made, Halt> {
    let Some(wand) = c.state.shifter() else {
        return Ok(Made::default());
    };
    c.keys(format!("z{wand}")).await?;
    if c.state.view.prompt.is_none() {
        let empty = c.state.view.messages.iter().any(|m| m.contains("othing happens"));
        return Ok(Made {
            empty,
            ..Made::default()
        });
    }
    c.keys(">").await?;
    take_up(c).await?;
    let mut made = Made {
        steps: c.log().len(),
        ..Made::default()
    };
    // What it has of the kind already takes the new in: heroes with one such potion made more in copies again and again, and none counted.
    let more = |i: &Item| {
        i.count
            - had
                .iter()
                .find(|(id, _)| *id == i.id)
                .map_or(0, |(_, n)| *n)
                .min(i.count)
    };
    let new: Vec<(char, u32, Kind)> = c
        .state
        .pack
        .items
        .iter()
        .filter(|i| i.kind.class() == to.class() && more(i) > 0)
        .filter_map(|i| Some((i.letter?, more(i), i.kind)))
        .collect();
    for (l, count, kind) in new {
        if kind == to || kind.is_unknown() && proves(c, l, to).await? {
            made.letters.push(l);
            made.count += count;
        }
    }
    Ok(made)
}

/// A copy's use of one, to see whether it is of that kind.
async fn proves(c: &mut Game, l: char, kind: Kind) -> Result<bool, Halt> {
    let (verb, told) = match kind {
        Kind::SCR_MAGIC_MAPPING => ('r', "A map coalesces in your mind"),
        _ if kind.class() == Class::Potion => ('q', "more experienced"),
        _ => ('r', "This is a charging scroll"),
    };
    c.keys(format!("{verb}{l}")).await?;
    let is = c.state.view.messages.iter().any(|m| m.contains(told));
    for _ in 0..3 {
        if c.state.view.prompt.is_none() && c.state.view.status.is_some() {
            break;
        }
        c.keys(r"\e").await?;
    }
    Ok(is)
}

/// Curses its potions of gain level: a scroll of remove curse that is read in confusion curses one thing in four of those in hand
/// (`read.c` `seffect_remove_curse`). A copy that then rises has them cursed.
async fn curse(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let letter = |is: &dyn Fn(&Item) -> bool| s.pack.find(is).and_then(|i| i.letter);
    let potion = letter(&Item::lifts);
    let scroll = letter(&|i| i.kind == Kind::SCR_REMOVE_CURSE && !i.cursed());
    let (Some(potion), Some(scroll)) = (potion, scroll) else {
        return Ok(false);
    };
    if s.dazes() == 0 {
        let sound = s.pack.holds(Kind::SCR_CONFUSE_MONSTER) && s.hero.form.is_none();
        return if sound {
            shape::turn(g, Form::Lich).await
        } else {
            Ok(false)
        };
    }
    let dazer = letter(&|i| i.kind == Kind::POT_CONFUSION).map(|l| format!("q{l}"));
    let dazer = dazer.or_else(|| letter(&|i| i.kind == Kind::SCR_CONFUSE_MONSTER).map(|l| format!("r{l}")));
    let Some(dazer) = dazer else { return Ok(false) };
    let judge = |t: &Tried<Option<usize>>| match t.out {
        Ok(Some(_)) if !t.died() => Verdict::Take,
        _ => Verdict::Never,
    };
    let set = g.copies(COPIES, "a curse", move |i, c| {
        let dazer = dazer.clone();
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            for keys in [format!("w{potion}"), dazer, format!("r{scroll}")] {
                c.keys(keys).await?;
            }
            let steps = c.log().len();
            let rose = match c.keys(format!("q{potion}")).await {
                // To a level where it has not been, or by a potion that a Priest sees the curse of.
                Err(Halt::Refused(Refusal::Fishes | Refusal::RiseKept)) => true,
                went => {
                    went?;
                    c.state.view.messages.iter().any(|m| m.contains("rise up, through"))
                }
            };
            Ok(rose.then_some(steps))
        })
    });
    let best = set.best(judge).await;
    let Some((steps, log)) = best.and_then(|t| Some((t.out.ok()??, t.log))) else {
        tracing::info!("no copy cursed them");
        return Ok(false);
    };
    let same = g.replay(log[..steps].to_vec()).await?;
    if same {
        learn(g, &[potion], |i| i.bless = Bless::Cursed);
    }
    tracing::info!(same, count = g.state.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed), said = ?g.state.view.messages, "cursed potions");
    Ok(true)
}
