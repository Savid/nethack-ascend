//! Up with the Amulet to Dlvl 1: by cursed potions of gain level, many levels a request, and by the stairs without them.
//!
//! In Gehennom one rise in four meets a force that throws the hero back down instead, so of many copies one is spared it
//! all the way. A copy the Amulet was stolen from is never played.

use std::collections::BTreeMap;
use std::time::Duration;

use crate::conduct::Conduct;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Species};
use crate::geom::{Branch, Dir, Place, Square};
use crate::guard::leads;
use crate::legs::planes::to_astral;
use crate::legs::sanctum::hurry;
use crate::look::{look_about, map, toward};
use crate::map::route::{Reach, Way, shut_off};
use crate::map::{Level, Terrain};
use crate::moves::{back, drink_letter, take_out, walk};
use crate::no_wishscum::live::shifted;
use crate::no_wishscum::{flee, jump, loot, shape};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push::{advance, at_thief, care, letter, regain, rings, strike};
use crate::scout::{Trail, scout};
use crate::state::{Bless, Form, Item, State};
use crate::text::Conditions;

/// Potions drunk in one request: few enough that frost or a thief takes little of what is out of the bag.
const RISES: u32 = 16;
const COPIES: usize = 32;
/// The share of HP a copy drinks under.
const LOW: i32 = 40;
/// What a level is worth in steps, and all that lies above Dlvl 1.
const LEVEL: u32 = 12;
const TOP: u32 = 500;
/// Potions kept back for the levels the stairs are no way out of, where there are too few to leave Gehennom with.
const KEPT: u32 = 5;
/// The demon lords come straight to whoever holds the Amulet. Asmodeus' frost took 100 HP a turn from heroes in cloak and
/// shield, and killed six in one race.
pub const LORDS: [Species; 5] = [
    Species::JUIBLEX,
    Species::YEENOGHU,
    Species::ORCUS,
    Species::ASMODEUS,
    Species::BAALZEBUB,
];

/// Whether it stands in the rock, where nobody flies (`hack.c` `switch_terrain`), and the game lets who does not onto no water. A Monk that was a xorn
/// below Medusa's sea became a vampire there, found no way for wings, and was told that there is one, for seven minutes.
/// Its wings tell more than its map: thrown out of a xorn's body in the Castle's outer wall, which the map had for a corridor, a Barbarian looked for the
/// way over the moat for 114 s.
pub fn entombed(s: &State) -> bool {
    // Whoever holds it keeps it down as well, and so does lava that it is stuck in, or a wall of lava or water.
    const BOUND: Conditions =
        Conditions(Conditions::HELD.0 | Conditions::GRABBED.0 | Conditions::TRAPPED.0 | Conditions::IN_LAVA.0);
    let shown = s.view.status.is_some() && !s.view.engulfed && !s.hero.is(BOUND);
    let walls = [Terrain::WaterWall, Terrain::LavaWall];
    let grounded = s.ruleset.finds_gear && winged(s) && shown && !s.hero.floats();
    if grounded && s.level().is_some_and(|l| !walls.contains(&l.terrain(s.hero.at))) {
        return true;
    }
    let solid = [
        Terrain::Rock,
        Terrain::Wall,
        Terrain::SecretDoor,
        Terrain::SecretCorridor,
    ];
    s.level().is_some_and(|l| solid.contains(&l.terrain(s.hero.at)))
}

/// Whether it is in a body that flies.
fn winged(s: &State) -> bool {
    matches!(
        s.hero.form,
        Some(Form::Vampire | Form::Flayer | Form::Air | Form::Titan)
    )
}

/// Steps out of the rock in a body that flies: over the next square it does so again (`hack.c` `spoteffects`), and `m` takes it there though that is
/// water. A Monk that had lost wand and rings stood as a vampire in the rock beside Medusa's sea for two minutes and more. Says whether it did.
pub async fn emerge(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if !s.ruleset.finds_gear || !winged(s) || !shown || s.hero.floats() || !entombed(s) {
        return Ok(false);
    }
    let Some(level) = s.level() else { return Ok(false) };
    let up = level.up().or_else(|| level.shores().first().copied());
    let free = |q: Square| {
        let open = matches!(level.terrain(q), Terrain::Floor | Terrain::Water);
        open && level.trap(q).is_none() && s.monster_at(q).is_none()
    };
    let ways = s.hero.at.around().filter(|(_, q)| free(*q));
    let Some((dir, _)) = ways.min_by_key(|(_, q)| up.map_or(0, |up| up.dist(*q))) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    g.keys(format!("m{}", dir.key())).await?;
    tracing::info!(copy = g.copy, floats = g.state.hero.floats(), at = ?g.state.hero.at, said = ?g.state.view.messages, "out of the rock on wings");
    Ok(g.state.hero.turn > turn)
}

/// Whether its stairs up are to be come to in a body.
pub fn open(s: &State, form: Option<Form>) -> bool {
    comes(s, form, &s.boulders())
}

/// The same with these squares shut.
fn comes(s: &State, form: Option<Form>, held: &[Square]) -> bool {
    let way = Way {
        floats: matches!(form, Some(Form::Vampire | Form::Air | Form::Titan)) && (s.burrows() || !entombed(s)),
        phases: false,
        wet: false,
        handless: form == Some(Form::Air),
        // Only what these levels' own maps hide is there for certain: the Valley's stairs from below are in a closet with a locked door, and on
        // one of Medusa's four levels those up are behind a hidden one.
        secrets: form != Some(Form::Air) && (s.dungeon.special("valley") == Some(s.hero.place) || by_medusa(s)),
        avoid: held,
        ..s.gait(&[])
    };
    let reach = s.level().map(|l| Reach::new(l, s.hero.at, &way));
    let near = |u: &Square| reach.as_ref().is_some_and(|r| r.cost(*u).is_some());
    s.level()
        .is_some_and(|l| l.ups().is_empty() || l.ups().iter().any(near))
}

/// Whether it knows the stairs up and its feet take it there.
pub fn afoot(s: &State) -> bool {
    s.level().is_some_and(|l| !l.ups().is_empty()) && open(s, None)
}

/// The body it goes up in where no rock is in its way. An air elemental, four times as fast, never had more HP than it came with. A lich has
/// twice those of a vampire, but the vampire has wings, and all its HP again whenever it wants them.
pub fn body(s: &State) -> Form {
    // On its feet the way out of the Sanctum leads through the graveyard there: a Monk and a Samurai with a xorn's charge left each went into
    // that as a vampire, and died in it in every line.
    if s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place) {
        return Form::Xorn;
    }
    if s.goes_as_lich() {
        return Form::Lich;
    }
    // The last charge is for that one: it outlasts any crowd that it can leave.
    if s.remakes() > 1 && open(s, None) {
        Form::Lich
    } else {
        Form::Vampire
    }
}

/// Whether the stairs up are to be come to on wings alone, as over lava.
pub fn parted(s: &State) -> bool {
    open(s, Some(Form::Vampire)) && !open(s, None)
}

/// Whether it stands so and has no wings nor any way to some: no charge, no scroll that gives one and no ink for it, no ring that changes or lifts it.
pub fn marooned(s: &State) -> bool {
    let crosses = s.hero.floats() || s.burrows() || s.hero.form == Some(Form::Tengu) || aloft(s, &[]).is_some();
    !crosses && !s.alters() && !s.fills_wands() && parted(s)
}

pub fn lifts(i: &Item) -> bool {
    i.is(Kind::POT_GAIN_LEVEL, Bless::Cursed)
}

/// Goes up by `n` of its potions, a level for each.
pub async fn by_potions(g: &mut Game, n: u32) -> Result<(), Halt> {
    let n = n.min(RISES).min((g.state.depth() - 1) as u32);
    scout(g, COPIES, "rise", move |g, t| Box::pin(drink_up(g, t, n)))
        .await
        .map(|_| ())
}

/// Goes up as far as one set of copies takes it: to the Astral Plane where there are potions for the whole climb.
pub async fn rise(g: &mut Game) -> Result<(), Halt> {
    let held = g.state.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed);
    let left = (g.state.depth() - 1) as u32;
    if held >= left {
        return scout(g, COPIES, "climb", |g, t| Box::pin(to_astral(g, t)))
            .await
            .map(|_| ());
    }
    let above = g.state.dungeon.bottom(Branch::Doom);
    let out = above.map_or(0, |p| g.state.depth() - g.state.dungeon.depth(p));
    // Too few to leave Gehennom with: some are kept for where the stairs are no way.
    let spare = if i32::from(out) > held as i32 {
        held.saturating_sub(KEPT)
    } else {
        held
    };
    let n = spare.min(left).min(RISES);
    // One that finds its gear drank them before (`past.rs`).
    if n > 0 && !g.state.ruleset.finds_gear {
        match scout(g, COPIES, "rise", move |g, t| Box::pin(drink_up(g, t, n))).await {
            // No copy rose: what is left is to walk.
            Err(Halt::Stopped(_)) => {}
            done => return done.map(|_| ()),
        }
    }
    // She came down by holes and jumps, and has seen few stairs.
    if !shored(&g.state) {
        let known = |s: &State| s.level().and_then(Level::up).is_some();
        // Nobody looks about from inside of what swallowed him, or while somebody holds him: a Priest and a Tourist stood so for 40 s each.
        let s = &g.state;
        let held = s.view.engulfed || s.around.holder().is_some();
        if s.ruleset.finds_gear && held && !known(s) && care(g, LOW).await? {
            return Ok(());
        }
        Box::pin(look_about(g, "the stairs up", known)).await?;
    }
    let n = if g.state.ruleset.finds_gear { 2 * COPIES } else { COPIES };
    scout(g, n, "stairs up", |g, t| Box::pin(walk_up(g, t))).await?;
    Ok(())
}

/// All the way to Dlvl 1 in one copy: by its potions as long as they last, then by the stairs.
pub async fn to_top(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let mut held = g.state.depth();
    while g.state.depth() > 1 {
        // A thief is left behind by who rises, and one without armor stood there and waited for him till her moves were spent.
        if g.state.pack.relics().amulet {
            held = g.state.depth();
        } else if g.copy && g.state.swore(Conduct::Nudist) && g.state.depth() < held {
            return Err(Stop::Stuck("the Amulet, which was left below".to_owned()).into());
        }
        t.mark(g, TOP + g.state.depth() as u32 * LEVEL).await?;
        // The force that throws a hero back cost it the last of them, or its hands are both cursed to what they hold and open
        // no bag.
        let pack = &g.state.pack;
        if !pack.items.iter().any(lifts) && !(pack.free_hand() && pack.all().any(lifts)) {
            walk_up(g, t).await?;
            continue;
        }
        let n = (g.state.depth() - 1) as u32;
        if !care(g, LOW).await? && !regain(g, t.idle).await? {
            drink(g, n.min(RISES), t.index).await?;
        }
    }
    Ok(())
}

async fn drink_up(g: &mut Game, t: &mut Trail, n: u32) -> Result<(), Halt> {
    let goal = g.state.depth() - n as i16;
    care(g, LOW).await?;
    let leaves = g.copy && g.state.ruleset.finds_gear;
    // Its dice first, and then away from who would come along: a line in the dust gives those time to come up to it again. One in four drinks at once all
    // the same: beside Orcus none of a set came up that stepped away.
    let shift = if leaves && g.state.trailed() && !t.index.is_multiple_of(4) {
        g.play(g.state.shifted(t.index, r"\e")).await?;
        sidestep(g, t.index).await?;
        0
    } else {
        t.index
    };
    drink(g, n, shift).await?;
    if g.state.depth() <= goal && !(leaves && g.state.trailed()) {
        return Ok(());
    }
    // One that brought somebody up with it is played where none came alone.
    t.mark(g, g.state.depth() as u32 * LEVEL).await?;
    Err(Stop::Stuck("the rise".to_owned()).into())
}

impl State {
    /// Whether somebody stands beside it who comes along to any level that it goes to (`mondata.c` `levl_follower`, `dog.c` `keepdogs`): not who sleeps
    /// or is held.
    pub fn trailed(&self) -> bool {
        self.trailing(self.hero.at) > 0
    }

    /// How many of those would stand beside it at a square.
    fn trailing(&self, at: Square) -> usize {
        let stalks = |s: Species| s.is("M2_STALK");
        let comes = |m: &&Monster| m.at.dist(at) <= 1 && !m.still && m.species.is_some_and(stalks);
        self.foes().filter(comes).count()
    }

    /// The step after which the fewest of them stand beside it, one or another of those by `nth`. A xorn takes it through rock, where hardly any of them
    /// goes.
    pub fn sidles(&self, nth: usize) -> Option<Dir> {
        let steps = self.steps();
        let rock = |q: Square| {
            let solid = |l: &Level| matches!(l.terrain(q), Terrain::Rock | Terrain::Wall);
            self.burrows() && self.level().is_some_and(solid) && self.monster_at(q).is_none()
        };
        let open = |(d, q): &(Dir, Square)| steps.contains(&d.key().to_string()) || rock(*q);
        let ways = self.hero.at.around().filter(open);
        let mut ways: Vec<(usize, Dir)> = ways.map(|(d, q)| (self.trailing(q), d)).collect();
        let least = ways.iter().map(|(n, _)| *n).min()?;
        ways.retain(|(n, _)| *n == least);
        Some(ways[nth % ways.len()].1)
    }
}

/// Goes some steps off from who would come along with it. For copies alone: where none gets clear of them it goes up as it stands.
async fn sidestep(c: &mut Game, nth: usize) -> Result<(), Halt> {
    const STEPS: usize = 5;
    for n in 0..STEPS {
        let s = &c.state;
        if !s.trailed() || s.view.engulfed || s.view.prompt.is_some() {
            break;
        }
        let Some(dir) = s.sidles(nth + n) else { break };
        let (at, turn) = (s.hero.at, s.hero.turn);
        loot::quiet(c.keys(dir.key()).await)?;
        // Held, or before what it cannot pass.
        if c.state.hero.at == at && c.state.hero.turn == turn {
            break;
        }
    }
    Ok(())
}

/// Drinks `n` potions in one request, `shift` letters in the dust later.
async fn drink(g: &mut Game, mut n: u32, mut shift: usize) -> Result<(), Halt> {
    let out: u32 = g.state.pack.items.iter().filter(|i| lifts(i)).map(|i| i.count).sum();
    if out < n {
        take_out(g, lifts, n - out).await?;
    }
    let potion = letter(&g.state, lifts).ok_or_else(|| Stop::Lacks(Kind::POT_GAIN_LEVEL.to_string()))?;
    // Under water the game asks first whether to drink that. A xorn stood in a moat with 56 of them for a minute, and no copy got one down.
    if g.state.underfoot() == Terrain::Water {
        g.play(g.state.shifted(shift, r"\e")).await?;
        drink_letter(g, potion).await?;
        (n, shift) = (n - 1, 0);
    }
    // The Escape closes whatever a level asks on arrival, and the sight of the level that the Amulet opens on some turns.
    let drinks = format!(r"\eq{potion}").repeat(n as usize) + r"\e";
    g.play(g.state.shifted(shift, &drinks)).await
}

/// Whether a demon lord is about. While one is on a level of Gehennom nobody else teleports there (`teleport.c` `noteleport_level`), and he
/// is beside whoever holds the Amulet one turn in five, wherever it goes: by him it has to be quick.
pub fn hunted(s: &State) -> bool {
    LORDS.iter().any(|l| s.around.nearest(*l, s.hero.at).is_some())
}

/// The first level of Gehennom that Orcus' town may be.
const TOWN: u8 = 10;

/// Which level of Gehennom is Orcus' town, by the game's own map of it or by who lives there.
fn town(s: &State) -> Option<u8> {
    let named = s.dungeon.special("orcus").map(|p| p.level);
    named.or(s.found.town)
}

/// Whether Orcus' level is this one or still above, by where he was seen, or else by where his town may be (`dungeon.lua`).
pub fn beneath_orcus(s: &State) -> bool {
    let seen = || s.sighting(Species::ORCUS).map(|seen| seen.at.place.level);
    let least = town(s).or_else(seen).unwrap_or(TOWN);
    s.in_gehennom() && s.hero.place.level >= least && !s.kills.iter().any(|k| k.species == Species::ORCUS)
}

impl State {
    /// Whether it has the Amulet and all of Orcus' town before it, or is in the midst of that.
    pub fn below_town(&self) -> bool {
        self.pack.relics().amulet && beneath_orcus(self)
    }

    /// The potions that it has for a level each.
    pub fn lifts_held(&self) -> u32 {
        self.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed)
    }
}

/// Whether the rock shuts it in on all sides in a body that does not go through it.
fn walled_up(s: &State) -> bool {
    let solid = |q| {
        let walls = [
            Terrain::Rock,
            Terrain::Wall,
            Terrain::SecretDoor,
            Terrain::SecretCorridor,
        ];
        s.level().is_some_and(|l| walls.contains(&l.terrain(q)))
    };
    let sees = !s.hero.is(Conditions::BLIND) && !s.view.engulfed;
    sees && !s.burrows() && solid(s.hero.at) && s.hero.at.around().all(|(_, q)| solid(q))
}

impl State {
    /// Whether it leaves this level by a potion as it gets no further on it. Of two one goes where three sets of copies or three lives in a row came to
    /// nothing: a Ranger stood below Orcus' town for 272 s and kept both of his. The last one goes only where three lives did or the rock shuts it in: a
    /// Samurai was held on one level for 170 s with it in his pack. A set of copies that all died beside a crowd is no reason yet: a Ranger drank hers nine
    /// times for that. Nor does it go right below the town, where it would set the hero in that with none: of 14 visits that began so three got over it.
    pub fn rises_on(&self) -> bool {
        const SETS: u8 = 3;
        let climbs = self.ruleset.finds_gear && self.pack.relics().amulet && beneath_orcus(self);
        // Off the lowest level it has a rule of its own ([`spares`]).
        if !climbs || self.dungeon.bottom(Branch::Gehennom) == Some(self.hero.place) {
            return false;
        }
        let under = town(self).is_some_and(|town| town + 1 == self.hero.place.level);
        let vain = self.course.vain >= SETS || self.course.doomed >= SETS;
        match self.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) {
            0 => false,
            1 => self.balked() && !under || walled_up(self),
            _ => self.balked() || vain || walled_up(self),
        }
    }
}

/// Notes which level is Orcus' town, by those who live there: shades are made nowhere else, and no human zombie so deep (`orcus.lua`,
/// `makemon.c`). Some follow whoever goes back down, so it is the first level where one is seen. The Wizard's Tower has graves too.
pub fn spots_town(s: &mut State) {
    const THEIRS: [Species; 3] = [Species::ORCUS, Species::SHADE, Species::HUMAN_ZOMBIE];
    let (place, at) = (s.hero.place, s.hero.at);
    let may = s.ruleset.finds_gear && place.branch == Branch::Gehennom && (TOWN..TOWN + 6).contains(&place.level);
    let tower = || ["wizard1", "wizard2", "wizard3"].iter().any(|n| s.at_special(n));
    if may && s.found.town.is_none() && !tower() && THEIRS.iter().any(|k| s.around.nearest(*k, at).is_some()) {
        s.found.town = Some(place.level);
    }
}

/// Whether it stands in Orcus' town.
fn in_town(s: &State) -> bool {
    s.ruleset.finds_gear && s.in_branch(Branch::Gehennom) && town(s) == Some(s.hero.place.level)
}

/// Whether its last potion is kept for that town where the Amulet was lifted. In recorded games heroes without one that had lost two lives there came out
/// once in 42 s all the same, in 14 of 15 games, and after five lives once in 52 s. Those with one drank it after three lives, or two sets of copies that
/// all died, and came out in 8 s. In the town it is worth far more: of 39 heroes that were granted a single one 20 of the 21 that still had it above the
/// Sanctum came past the town, once in 81 s from the Amulet on, and 9 of the 18 that had none by then, once in 307 s.
///
/// It goes in the end: a few came out no other way, and a Valkyrie stood in the crowd there for 170 s and lost no life.
pub fn spares(s: &State) -> bool {
    // After six lives a save counts a goal less, and one from before the Amulet is next.
    const LIVES: usize = 5;
    const SETS: u8 = 8;
    let last = s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) == 1;
    let stuck = (s.course.fruitless).is_some_and(|(place, lives)| place == s.hero.place && lives >= LIVES);
    s.ruleset.finds_gear && last && beneath_orcus(s) && !stuck && s.course.doomed < SETS
}

/// Whether the hero of `now` lost its last potion of that kind below the town, and did not drink it there. Of 29 climbs with one left above the
/// Sanctum 18 came to the town with none, most of them within one way up, for which copies paid no more than for 20 steps. One that drinks it as
/// nothing else leads on pays nothing for that.
pub fn spilt(before: &State, now: &State) -> bool {
    let held = |s: &State| s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0;
    let below = now.hero.place.level >= town(now).unwrap_or(TOWN);
    beneath_orcus(before) && now.in_gehennom() && below && held(before) && !held(now) && !before.found.drunk
}

/// Whether the hero had better leave this level by a potion than cross it: a demon lord's at once, another one hale.
pub fn flees(s: &State) -> bool {
    let held = s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed);
    // Of 57 tries to drink one in the town 45 took the hero over it, and of 1,955 visits without one 25 came through. Heroes that waited till Orcus was
    // in sight died there with it, 260 times of 328. The last is for nowhere else below the town: of 18 that were drunk on the level under it, where
    // he had followed, two brought the hero past.
    if held > 0 && in_town(s) || s.rises_on() {
        return true;
    }
    let crowd = s.foes_in(1).count();
    // The last two are for Orcus and the lords above him: of 18 heroes that came from Dlvl 41 to the stairs below him in a minute or so 10
    // stayed there, and two had drunk four each on the way, where copies need seconds for a level.
    // One that has no other body left drinks one of them where it is stuck: three Monks stood for minutes below the Wizard's Tower with two.
    let kept = if s.alters() || s.charger().is_some() { 2 } else { 1 };
    if s.ruleset.finds_gear && held <= kept && beneath_orcus(s) {
        return false;
    }
    hunted(s) || !s.hero.below(LOW) && (crowd > 2 || crowd > 0 && s.hero.below(60))
}

/// Rises by one potion, if one is left.
pub async fn drink_one(g: &mut Game) -> Result<bool, Halt> {
    if g.copy && g.state.ruleset.finds_gear && !g.state.hero.below(50) {
        sidestep(g, g.state.hero.turn as usize).await?;
    }
    let potion = match letter(&g.state, lifts) {
        Some(l) => Some(l),
        None => take_out(g, lifts, KEPT).await?,
    };
    if let Some(l) = potion {
        g.keys(format!(r"\eq{l}\e")).await?;
    }
    Ok(potion.is_some())
}

/// Whether it is in a branch that is no way out.
fn aside(s: &State) -> bool {
    s.in_branch(Branch::Sokoban) || s.in_branch(Branch::Vlad)
}

/// Whether it needs a body too large for Juiblex before it goes up: he comes beside whoever holds the Amulet and swallows it, and what he
/// has swallowed is dead of it in thirty turns.
pub fn wades(s: &State) -> bool {
    let able = s.chooses() && (s.remakes() > 0 || s.charger().is_some());
    able && s.below_swamp() && s.pack.relics().amulet && !s.hero.form.is_some_and(Form::huge)
}

/// Whether Medusa may stand by the stairs that it comes up, one to four levels above the Castle (`dungeon.lua`): her gaze does nothing to what
/// is of stone, and an orc met it in five lines of seven.
pub fn beneath_medusa(s: &State) -> bool {
    let above = s.hero.place.level.saturating_sub(1);
    let last = s.dungeon.bottom(Branch::Doom).map_or(above, |p| p.level);
    let may = s.in_branch(Branch::Doom) && (last.saturating_sub(4)..last).contains(&above);
    may && s.dungeon.special("medusa").is_none_or(|p| p.level == above)
}

/// Whether one that finds its gear stands on Medusa's own level with the Amulet.
pub fn by_medusa(s: &State) -> bool {
    s.ruleset.finds_gear && s.pack.relics().amulet && s.dungeon.special("medusa") == Some(s.hero.place)
}

/// The squares to the stairs up of Medusa's level that are worth another body.
const SEA: u8 = 15;

/// The dry square by Medusa's sea where a xorn is to take wings, by what the way there and the flight from it cost together, and that cost. In her house with
/// walls all about the stairs down the shortest way leads through the rock and the wall straight under the sea: a Priest with both rings on waded in so in
/// 312 legs, never stood on the strip of land before the house, and was on her level for 170 s in each of three games.
fn lands(s: &State) -> Option<(Square, u32)> {
    let level = s.level().filter(|_| by_medusa(s) && s.burrows() && s.morphs())?;
    let at = s.hero.at;
    let up = level.up().or_else(|| level.shores().first().copied())?;
    if up.dist(at) <= SEA {
        return None;
    }
    let wet = |q: Square| level.terrain(q) == Terrain::Water;
    let held = s.boulders();
    // One that is in the water already may wade to the next land.
    let feet = Way {
        wet: wet(at),
        ..s.gait(&held)
    };
    let wings = Way {
        floats: true,
        phases: false,
        wet: false,
        secrets: true,
        ..feet
    };
    let (feet, wings) = (Reach::new(level, at, &feet), Reach::new(level, up, &wings));
    let free = |q: Square| q == at || s.monster_at(q).is_none();
    let shore = |q: &Square| q.around().any(|(_, n)| wet(n)) && free(*q) && s.molts_at(*q);
    let all = level.squares(Terrain::Floor).filter(shore);
    let costs = all.filter_map(|q| Some((feet.cost(q)? + wings.cost(q)?, q)));
    costs.min().map(|(cost, q)| (q, cost))
}

/// The same while it is on its way there.
pub fn landing(s: &State) -> Option<Square> {
    lands(s).map(|(q, _)| q).filter(|q| *q != s.hero.at)
}

/// Whether it goes over Medusa's sea on wings, or is on them there. On the sea's bottom a xorn makes two squares in five turns, among eels and
/// trolls: on the level whose stairs up are behind a hidden door, where no way for wings was known, 6 of 76 lines came to them, and on one as
/// wide 19 of 66, 16 of them on wings. She turns a vampire to stone, so it takes them on the shore, out of her sight.
pub fn soars(s: &State) -> bool {
    let Some(level) = s.level().filter(|_| by_medusa(s) && s.chooses()) else {
        return false;
    };
    let at = s.hero.at;
    let up = level.up().or_else(|| level.shores().first().copied());
    let far = up.is_some_and(|up| up.dist(at) > SEA);
    let solid = matches!(level.terrain(at), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
    let wet = |q: Square| level.terrain(q) == Terrain::Water;
    let shore = !solid && !wet(at) && at.around().any(|(_, q)| wet(q));
    let seen = s.around.nearest(Species::MEDUSA, at).is_some_and(|her| s.clear_to(her));
    let takes = s.hero.form == Some(s.takes_for(Form::Vampire)) || far && shore && !seen;
    // A boulder on the stairs themselves shuts the way for the last step alone: there a xorn goes through, or wings push it off. One lay so on the stairs
    // of a Priest, and he waded through that sea in three games.
    let held = || {
        let ups = level.ups();
        s.boulders()
            .into_iter()
            .filter(|b| !ups.contains(b))
            .collect::<Vec<_>>()
    };
    let beside = || up.is_some_and(|up| up.dist(at) > 1) && comes(s, Some(Form::Vampire), &held());
    takes && (open(s, Some(Form::Vampire)) || beside())
}

/// Whether the Castle and its moat may lie between it and the stairs up.
pub fn moated(s: &State) -> bool {
    s.dungeon.special("castle") == Some(s.hero.place) && s.pack.relics().amulet && s.chooses()
}

/// Whether it needs a body of stone before it goes up.
pub fn stares(s: &State) -> bool {
    let able = s.chooses() && (s.pack.holds(Kind::WAN_POLYMORPH) || s.morphs()) && s.pack.relics().amulet;
    let proof = matches!(s.hero.form, Some(Form::Xorn | Form::Air));
    able && beneath_medusa(s) && !proof && !s.hero.is(Conditions::BLIND)
}

/// The stairs up. Where two are seen, and nobody knows which are the way out, every other copy takes the others.
fn way_up(s: &State, index: usize) -> Option<Square> {
    let mut ups = s.level()?.ups();
    if s.ruleset.finds_gear && ups.len() > 1 {
        // A map shows those inside of the Wizard's Tower too, which nothing leads to.
        let reach = Reach::new(s.level()?, s.hero.at, &s.way(&[]));
        if ups.iter().any(|u| reach.cost(*u).is_some()) {
            ups.retain(|u| reach.cost(*u).is_some());
        }
    }
    ups.get(index % ups.len().max(1)).copied()
}

/// How far it is to a square. In a maze the way there may begin away from it.
fn left(s: &State, to: Square) -> u32 {
    if let Some((_, cost)) = lands(s) {
        return cost.min(200);
    }
    let straight = u32::from(s.hero.at.dist(to));
    if !s.ruleset.finds_gear {
        return straight;
    }
    // What a ring at hand crosses counts before it is on, so that a door kicked open on the shore is a gain.
    let way = aloft(s, &[]).unwrap_or(Way {
        secrets: true,
        ..s.way(&[])
    });
    let cost = s.level().and_then(|l| Reach::of(l, s.hero.at, to, &way));
    // Fifteen charges went on hops that each ended a little nearer, and none where the stairs could be walked to.
    let hops = s.pack.charges(Kind::WAN_TELEPORTATION) > 0;
    let apart = if hops { 200 } else { 2 * straight };
    cost.unwrap_or(apart).min(200)
}

/// To the way up and up it, teleporting there where the level and the kit allow.
async fn walk_up(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    walk_till(g, t, i64::MAX).await
}

/// The same till a turn, for copies that are held against others of as many.
pub async fn walk_till(g: &mut Game, t: &mut Trail, end: i64) -> Result<(), Halt> {
    let (mut from, mut blown, mut changed, mut hops, mut dazed) = (g.state.depth(), 0, false, 0, false);
    let begun = g.state.hero.turn;
    while g.state.hero.turn < end && (g.state.depth() >= from || aside(&g.state)) {
        // By stairs that nobody had taken.
        if aside(&g.state) {
            back(g).await?;
            // Sokoban lies above the level it is left for: a Valkyrie with the Amulet stood there for 500 turns, as each copy gave up below.
            from = g.state.depth();
            continue;
        }
        if g.state.depth() > from {
            return Err(Stop::Stuck("the climb".to_owned()).into());
        }
        let up = way_up(&g.state, t.index);
        // The hero takes its body on the stairs itself.
        if g.copy && up == Some(g.state.hero.at) && g.state.hero.turn > begun && halts(&g.state) {
            return Ok(());
        }
        // Nor does anybody go up to Medusa with open eyes and a blindfold in the pack: heroes that walked to those stairs and took them in one go were stone
        // 53 times.
        if up == Some(g.state.hero.at) && g.state.covers_up() {
            return Ok(());
        }
        // And its wings on Medusa's shore.
        let bare = g.state.hero.form != Some(g.state.takes_for(Form::Vampire)) && g.state.molts();
        if g.copy && g.state.hero.turn > begun && bare && soars(&g.state) {
            return Ok(());
        }
        let left = up.map_or(100, |at| left(&g.state, at));
        t.mark(g, TOP + left + from as u32 * LEVEL).await?;
        let asked = g.state.view.prompt.is_some() || g.state.view.engulfed;
        spots_town(&mut g.state);
        if g.state.pack.relics().amulet && !asked && flees(&g.state) && drink_one(g).await? {
            continue;
        }
        if g.copy && g.state.ruleset.finds_gear && !asked && wing(g, t, &mut hops).await? {
            continue;
        }
        // Its own HP are few when a body ends on it, and above Gehennom a god may give them back: a Valkyrie died so on the stairs past Medusa.
        let prays = g.copy && g.state.ruleset.finds_gear && g.state.pack.relics().amulet && !g.state.in_gehennom();
        let h = &g.state.hero;
        let dying = h.form.is_none() && !h.polymorphed && h.hp <= g.state.prayer_line();
        if prays && dying && !asked && h.turn > g.state.found.begged + 25 {
            g.state.found.begged = h.turn;
            g.keys(r"#pray\ry").await?;
            continue;
        }
        let bottom = g.state.dungeon.bottom(Branch::Gehennom) == Some(g.state.hero.place);
        if g.copy && bottom && !dazed && !asked && t.index % 4 == 2 && g.state.ruleset.finds_gear {
            dazed = shape::daze(g, 0).await?;
            if dazed {
                continue;
            }
        }
        // A copy whose body gave out went on in its own, and was dead in some turns.
        if g.copy && g.state.ruleset.finds_gear && !asked && other(g, t, &mut changed).await? {
            continue;
        }
        if g.copy && !t.index.is_multiple_of(4) && shape::scorch(g).await? {
            continue;
        }
        if care(g, LOW).await? {
            continue;
        }
        if regain(g, t.idle).await? || t.index % 2 == 1 && flee::scare(g, &mut blown).await? {
            continue;
        }
        by_stairs(g, t).await?;
    }
    if g.copy && g.state.ruleset.finds_gear {
        outlasts(g).await?;
    }
    Ok(())
}

/// Stays with Medusa for some turns where she is by the stairs that it came up, and kills her if it can: her gaze comes after the step. Copies had come
/// through with that, and heroes were stone eight and three times one after another.
async fn outlasts(g: &mut Game) -> Result<(), Halt> {
    const TURNS: i64 = 3;
    let end = g.state.hero.turn + TURNS;
    for _ in 0..2 * TURNS {
        let s = &g.state;
        let her = s
            .around
            .nearest(Species::MEDUSA, s.hero.at)
            .filter(|her| s.clear_to(*her));
        let Some(her) = her.filter(|_| !s.faces_medusa() && s.hero.turn < end) else {
            break;
        };
        match at_thief(g, her, 0, 0).await {
            Err(Halt::Stopped(_) | Halt::Refused(_)) => g.play(Request::search(1)).await?,
            went => went?,
        }
    }
    Ok(())
}

/// Finds out whether a lord of demons is on the level above, which the hero crossed on its way down: some copies go up and look. Once for
/// each level.
pub async fn peek(g: &mut Game) -> Result<(), Halt> {
    const COPIES: usize = 16;
    let s = &g.state;
    let here = s.hero.place;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let known = s.level().and_then(Level::up).is_some() && above(s).is_some();
    let vain = s
        .found
        .unseen
        .is_some_and(|(place, turn)| place == here && s.hero.turn < turn + 30);
    let new = s.found.lorded.is_none_or(|(place, _)| place != here) && !vain;
    if g.copy || !shown || !known || !new || !s.in_gehennom() {
        return Ok(());
    }
    let (mut came, mut lords) = (0, 0);
    let set = g.copies(COPIES, "a look at the level above", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            c.state.found.lorded = Some((here, false));
            let mut t = Trail::of(c, i);
            walk_up(c, &mut t).await
        })
    });
    let judge = |t: &Tried<()>| {
        if t.out.is_ok() && !t.died() && t.state.hero.place != here {
            came += 1;
            lords += usize::from(hunted(&t.state));
        }
        Verdict::Never
    };
    set.best(judge).await;
    if came > 0 {
        g.state.found.lorded = Some((here, 3 * lords > came));
    } else {
        g.state.found.unseen = Some((here, g.state.hero.turn));
    }
    tracing::info!(came, lords, text = %g.state.progress().summary, "a look at the level above");
    Ok(())
}

/// Straight to the stairs up and up them, as a tengu: that says where to. It teleports at will while its power lasts, and one turn in 85
/// without any (`allmain.c` `moveloop_core`), so some copy does at once. A copy goes on so for as many levels as its turns last. Says whether
/// it went up.
pub async fn flit(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 128;
    const TURNS: i64 = 8;
    const LONGEST: Duration = Duration::from_secs(12);
    /// The steps that it walks sooner.
    const NEAR: u32 = 6;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let bound = s.ruleset.finds_gear && s.pack.relics().amulet && !g.copy && shown;
    let below = s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place);
    let shut = below
        || s.barred.contains(&s.hero.place)
        || hunted(s)
        || s.found
            .grounded
            .is_some_and(|(p, t)| p == s.hero.place && s.hero.turn < t);
    let tengu = s.hero.form == Some(Form::Tengu);
    // Beneath Orcus two are kept for him and his town.
    let ghosts = warps(s) && (ghostly(s, Some(s.hero.place)) || at_stairs(s) && ghostly(s, above(s)));
    // Nothing else takes it over his town once he is dead: of 76 Knights that came there on their feet, or on wings, 4 left it.
    let kept = match beneath_orcus(s) {
        true => 2,
        false if ghosts => 0,
        false => 1,
    };
    let able = s.chooses() && s.in_gehennom() && s.hero.form.is_none_or(Form::hands);
    let turns = tengu || able && s.remakes() > kept;
    let far = s
        .level()
        .and_then(Level::up)
        .is_some_and(|up| tengu || left(s, up) > NEAR);
    let far = far || ghosts;
    // Copies look first whether a lord of demons is about up there.
    let beneath = !ghosts && at_stairs(s) && above(s).is_some() && s.found.lorded != Some((s.hero.place, false));
    // It has some 25 HP, and two beside it have them before the first teleport.
    let beset = !tengu && !ghosts && s.foes_in(2).count() > if warps(s) { 3 } else { 1 };
    if !bound || shut || !turns || !far || beneath || beset {
        return Ok(false);
    }
    let (from, place, fills, begun) = (s.depth(), s.hero.place, s.fills(), g.clock.now());
    let light = loot::light(s);
    let saved = s.pack.holds(Kind::AMULET_OF_LIFE_SAVING);
    let (mut ends, mut barred) = (BTreeMap::new(), false);
    // From where it is calm it can wait for one that comes through a crowd above.
    let sets = if g.state.pressed(3) { 4 } else { 10 };
    let mut best = None;
    for n in 0..sets {
        let set = g.copies_from(n * COPIES, COPIES, "a tengu's teleport", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if !jump::light(c, true, false).await? {
                    return Ok(false);
                }
                hover(c, i, TURNS * (1 + n as i64 % 3)).await?;
                Ok(true)
            })
        });
        let judge = |t: &Tried<bool>| {
            let s = &t.state;
            let up = i64::from(from - s.depth());
            barred |= s.barred.contains(&place);
            let end = match &t.out {
                _ if t.died() => "died",
                // It has some 25 HP: one that came up into a crowd is no better off.
                Ok(_) if (up > 0 || at_stairs(s)) && s.pack.relics().amulet && s.hero.form == Some(Form::Tengu) => {
                    let crowd = s.foes_in(2).count() as i64;
                    let worth = 100 * (up - 1).max(0) + i64::from(s.hero.hp) - 20 * crowd - 60 * i64::from(hunted(s));
                    if worth > 0 {
                        // A scroll of charging that burnt or was cursed on the way is eight bodies, and worth a level.
                        let lost = i64::from(fills.saturating_sub(s.fills()));
                        // And its light armor is what it goes on in up there.
                        let bared = shape::PIECE * (light - loot::light(s)).max(0);
                        // A Barbarian laid down ten such scrolls and the amulet that saves a life for one level, and hung there with one charge.
                        const LEVEL: i64 = 50;
                        let life = if saved && !s.pack.holds(Kind::AMULET_OF_LIFE_SAVING) {
                            200
                        } else {
                            0
                        };
                        let paid = 100 * lost + bared + life;
                        if paid < worth + LEVEL {
                            return Verdict::Worth((worth - paid).max(1));
                        }
                        "paid too much"
                    } else {
                        "up in a crowd"
                    }
                }
                Ok(false) => "heavy",
                Ok(true) if s.barred.contains(&place) => "barred",
                Ok(true) if s.hero.form != Some(Form::Tengu) => "beaten",
                Ok(true) => "waited",
                Err(_) => "stopped",
            };
            *ends.entry(end).or_insert(0u32) += 1;
            Verdict::Never
        };
        let took = set.better(&mut best, judge).await;
        // None was light enough, or lived for it. Ten sets of 64 beside a crowd took a Healer over a minute.
        let vain = !ends.contains_key("waited") && !ends.contains_key("up in a crowd") && n > 0;
        let vain = vain || g.past(begun, LONGEST);
        if took || barred || vain || best.is_some() {
            break;
        }
    }
    let went = best.is_some();
    if let Some((_, best)) = best {
        let flits = best.state.found.flits;
        g.replay(best.log).await?;
        g.state.found.flits = flits;
    } else {
        // Where no lord of demons keeps it from that the level does, for good.
        let wait = if barred { 10_000 } else { 40 };
        g.state.found.grounded = Some((place, g.state.hero.turn + wait));
    }
    let laid = light - loot::light(&g.state);
    tracing::info!(went, flits = g.state.found.flits, ?ends, hp = g.state.hero.hp, weight = g.state.pack.weight(), text = %g.state.progress().summary, light, laid, "a tengu's teleport");
    Ok(went)
}

/// Whether Orcus is dead, and `at` one of the levels that his town may be.
fn ghostly(s: &State, at: Option<Place>) -> bool {
    let town = at.is_some_and(|p| p.branch == Branch::Gehennom && (TOWN..TOWN + 6).contains(&p.level));
    town && s.kills.iter().any(|k| k.species == Species::ORCUS)
}

/// Whether its last charge is the tengu that crosses the town of a dead Orcus, right above.
pub fn saves(s: &State) -> bool {
    s.remakes() == 1 && warps(s) && ghostly(s, above(s)) && open(s, None) && !s.hero.below(40)
}

/// Whether it has the power for a tengu's teleport at will (`teleport.c` `dotele`). The last one is for Orcus' town, once he is dead: heroes slew
/// him from below, and died among his ghosts on the sixty squares from there to the stairs up.
fn warps(s: &State) -> bool {
    s.wills() && (!beneath_orcus(s) || s.energy() >= 2 * jump::WARP)
}

/// A copy's `turns` as a tengu: it waits for each teleport, which takes it to the stairs up, and goes on so from the next level.
async fn hover(c: &mut Game, i: usize, turns: i64) -> Result<(), Halt> {
    let end = c.state.hero.turn + turns;
    let mut refused = false;
    // What takes no turn is no way on: on stairs that it could not take a hero's copies pressed the same key for minutes.
    for _ in 0..3 * turns {
        if c.state.hero.turn >= end || c.state.hero.form != Some(Form::Tengu) {
            break;
        }
        let s = &c.state;
        let Some(up) = way_up(s, i) else { break };
        if s.hero.at == up {
            // In the Dungeon the hero is the first on each level itself.
            let above = s.hero.place.level.checked_sub(1);
            let known = above.map(|l| Place::new(s.hero.place.branch, l));
            if known.is_none_or(|p| s.dungeon.level(p).is_none() && !leads(s, p.branch)) {
                break;
            }
            let turn = s.hero.turn;
            c.keys("<").await?;
            if c.state.hero.turn == turn && c.state.hero.at == up {
                break;
            }
            continue;
        }
        if s.barred.contains(&s.hero.place) || hunted(s) {
            break;
        }
        if warps(s) && !refused {
            let turn = s.hero.turn;
            if jump::warp(c, up).await? {
                c.keys(":").await?;
            }
            // Who is about to faint from hunger is refused too. It waits for one by chance then.
            refused = c.state.hero.turn == turn && c.state.hero.at != up;
            continue;
        }
        let to = c.state.hero.at.cursor_to(up);
        // Beside a foe the game searches only for one that insists.
        c.keys("ms").await?;
        // Something lies on the stairs as often as not: `<` finds only those that are seen, and a look down tells of the rest.
        if c.answer("Where do you want to be teleported", format!("@{to}."))
            .await?
        {
            c.state.found.flits += 1;
            c.keys(":").await?;
        }
    }
    Ok(())
}

/// Whether it stops on the stairs up till copies have looked for a lord of demons above, and goes past him by [`through`]. Heroes that came
/// to those stairs from afar went on up them as the best of their copies, and stood beside Orcus with four charges and no plan.
fn wary(s: &State) -> bool {
    let told = s.found.lorded == Some((s.hero.place, false));
    s.ruleset.finds_gear && s.pack.relics().amulet && s.in_gehennom() && above(s).is_some() && !told
}

/// Whether it stops on the stairs up, for a body that it needs above or for a look there.
pub fn halts(s: &State) -> bool {
    s.ruleset.finds_gear && (wades(s) || stares(s) || wary(s))
}

/// Whether copies saw a lord of demons by the stairs that lead up from here.
fn lorded(s: &State) -> bool {
    s.found.lorded == Some((s.hero.place, true))
}

/// Whether it stands on the stairs up.
fn at_stairs(s: &State) -> bool {
    s.level().and_then(Level::up) == Some(s.hero.at)
}

/// The level above, where the hero knows the way up from it, or has to be rid of Orcus first: in his town, while he lives, for who holds no potion that
/// lifts it over that. In 208 recorded games 13 of 550 such ways up came over the town, and of those to a dead Orcus 26 of 90. In 379 of the 550 no copy
/// had looked before, for the most part as heroes that fell past the town didn't know its stairs up: a Samurai with six charges went up 81 times so.
fn above(s: &State) -> Option<Place> {
    let place = Place::new(s.hero.place.branch, s.hero.place.level.checked_sub(1)?);
    let known = s.dungeon.level(place).is_some_and(|l| l.up().is_some());
    let his = s.in_gehennom() && town(s) == Some(place.level) && beneath_orcus(s) && s.lifts_held() == 0;
    (known || his).then_some(place)
}

/// Over a demon lord's level at one go, from the calm of the one below: he is beside whoever holds the Amulet in a turn or two, and heroes that
/// went on up there as the best of their copies were dead beside Orcus in 900 lines. Says whether it is past him, or on its way to the stairs.
pub async fn through(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 8;
    const EACH: usize = 64;
    /// How many more sets it may look on for a better one.
    const KEPT: usize = 2;
    /// How often it asks its ring for the dragon: where the game's dice fall otherwise than its copy's did it is something else, or itself again.
    const MOLTS: usize = 3;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let due = lorded(s);
    let (Some(up), Some(above)) = (s.level().and_then(Level::up), above(s)) else {
        return Ok(false);
    };
    if g.copy || !shown || !due {
        return Ok(false);
    }
    let turn = s.hero.turn;
    if s.hero.at != up {
        return match hurry(g, up).await {
            Err(Halt::Stopped(_)) => Ok(g.state.hero.turn > turn),
            went => went.map(|_| true),
        };
    }
    // With an empty wand each copy waited eight turns for a ring that changes it one turn in a hundred, and eight in a hundred went up as a dragon: 8 of 38
    // such calls slew him, and 36 of 56 with charges. So the hero is the dragon, and every copy goes up as one.
    let whole = s.hero.form == Some(Form::Dragon) && !s.hero.below(95);
    let mut dragon = whole;
    for _ in 0..MOLTS {
        if dragon || g.state.shifter().is_some() || !shape::molt(g, Form::Dragon).await? {
            break;
        }
        dragon = g.state.hero.form == Some(Form::Dragon);
    }
    let s = &g.state;
    if !dragon && s.hero.form.is_some() && s.hero.below(95) && !s.pressed(4) {
        g.play(Request::search(20)).await?;
        return Ok(g.state.hero.turn > turn);
    }
    let here = s.hero.place;
    let (over, mut lost) = (g.state.dungeon.depth(above), BTreeMap::new());
    let light = loot::light(&g.state);
    let mut judge = |t: &Tried<()>| {
        let s = &t.state;
        if t.out.is_ok() && !t.died() && s.depth() < over && s.pack.relics().amulet {
            let bodies = i64::from(s.remakes()) + 4 * i64::from(s.fills());
            // What falls off a cockatrice or a dragon before the stairs is left behind.
            let bared = shape::PIECE * (light - loot::light(s)).max(0);
            return Verdict::Worth(400 + i64::from(s.hero.hp) + 40 * bodies - bared);
        }
        let slain = s.kills.iter().any(|k| LORDS.contains(&k.species) && k.turn > turn);
        let hale = s.hero.hp > 30 || s.hero.form == Some(Form::Cockatrice) && s.hero.own_hp().0 > 30;
        let back = s.hero.place == here && hale && s.pack.relics().amulet;
        if t.out.is_ok() && !t.died() && slain && back {
            // Whoever stood beside it up there came down with it.
            let crowd = s.foes_in(4).count() as i64 + 9 * i64::from(hunted(s));
            // A dragon keeps its body, which has no hands for a wand and is slow, and those by his stairs had it in some turns. A cockatrice is
            // soon itself again.
            let hp = match s.hero.form {
                Some(Form::Dragon) => s.hero.hp / 2,
                Some(Form::Cockatrice) => s.hero.own_hp().0,
                _ => s.hero.hp,
            };
            return Verdict::Worth(i64::from(hp) - 30 * crowd);
        }
        let far = s.level().and_then(Level::up).map_or(99, |u| u.dist(s.hero.at));
        let end = format!(
            "{} slain {slain} depth {} {} off",
            t.index % 8,
            s.depth(),
            far / 10 * 10
        );
        *lost.entry(end).or_insert(0u32) += 1;
        Verdict::Never
    };
    let (mut best, mut since) = (None, 0);
    for n in 0..SETS {
        let set = g.copies_from(n * EACH, EACH, "past a demon lord", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                // What has no hands for the dust gets its dice by a step or two. 511 of a Healer's 512 dragons came to nothing below the stairs, and of a Rogue's
                // that were sent back onto them about half slew him.
                if c.state.hero.at != up {
                    loot::quiet(walk(c, up, "back onto the stairs").await)?;
                }
                c.state.found.lorded = Some((here, false));
                // Whoever strikes a cockatrice turns to stone on it, and he does so each turn.
                let stony = i % 8 > 4 || i % 4 == 3;
                // An empty wand has one more in it, one time in 121 (`zap.c` `zappable`), and down here there is time to look for it.
                const WRESTS: usize = 30;
                let empty = !c.state.alters();
                match i % 4 {
                    _ if empty && !c.state.pressed(1) => {
                        let body = if stony { Form::Cockatrice } else { Form::Dragon };
                        shape::strain(c, body, WRESTS).await?;
                    }
                    _ if stony => _ = shape::burst(c, Form::Cockatrice).await?,
                    0 => _ = shape::burst(c, Form::Dragon).await?,
                    // He stumbles about for some fifty turns after one gaze, and so do those about him.
                    2 if i % 8 == 2 && c.state.remakes() > 1 => {
                        _ = shape::burst(c, Form::Hulk).await?;
                    }
                    2 => _ = shape::turn(c, Form::Vampire).await?,
                    _ => {}
                }
                // A cockatrice that is itself again by now takes up what fell off it: on the way past him three pieces lay by the stairs for good.
                shape::regain(c).await?;
                c.keys("<").await?;
                // Whoever comes up a stair stands on the one down.
                let down = (c.state.hero.place != here).then_some(c.state.hero.at);
                if c.state.hero.form == Some(Form::Hulk) {
                    shape::gaze(c).await?;
                    shape::burst(c, Form::Vampire).await?;
                }
                let stony = stony && c.state.hero.form == Some(Form::Cockatrice);
                if i % 4 < 2 || stony || c.state.hero.form == Some(Form::Dragon) {
                    if stony {
                        sit(c).await?;
                    } else {
                        slay(c).await?;
                    }
                    // With him gone it can teleport up there, once it has hands again. What else is by the stairs is left for that.
                    c.state.found.dares = true;
                    // Where he fell some wait for the end of that body, and flit on as a tengu.
                    if stony && i % 16 > 10 && c.state.alters() {
                        for _ in 0..12 {
                            if c.state.hero.form.is_none() {
                                break;
                            }
                            c.keys("ms").await?;
                        }
                        shape::regain(c).await?;
                        if c.state.hero.form.is_none() && jump::light(c, true, false).await? {
                            return hover(c, i, 12).await;
                        }
                    }
                    // The hero goes on over his town from below, whole. Of 11,264 copies that slew him as a dragon and went on at once 26 came over it, and of
                    // 1,222 that were to go straight back down 298 were there as good as new. Two heroes' maps had more than one way down by those stairs, and
                    // of 5,731 such copies of theirs one came back: they went by the first on the map.
                    if down == Some(c.state.hero.at) {
                        c.keys(">").await?;
                        if c.state.hero.place == here {
                            return Ok(());
                        }
                    }
                }
                let mut t = Trail::of(c, i);
                walk_up(c, &mut t).await
            })
        });
        // One that is over is worth more than any that is back below, and of those a whole one lives to cross his town.
        const WHOLE: i64 = 85;
        let had = best.as_ref().map(|(worth, _)| *worth);
        let took = set.better(&mut best, &mut judge).await;
        let now = best.as_ref().map(|(worth, _)| *worth);
        if now != had {
            since = n;
        }
        let good = now.is_some_and(|worth| worth > if n < 3 { 300 } else { WHOLE });
        // NetHack rolls fresh dice on each level, so the game comes there as its copy did only by becoming it, and the farm keeps the last 256.
        // Of 274 heroes whose copy had slain him or come past him 72 had lost it, and stood beside him with none of that.
        if took || good || now.is_some() && n >= since + KEPT {
            break;
        }
    }
    let went = best.is_some();
    let copy = best.as_ref().map(|(_, t)| t.index);
    if let Some((_, best)) = best {
        let flits = best.state.found.flits;
        g.state.found.dares = true;
        let played = g.replay(best.log).await;
        g.state.found.flits = flits;
        g.state.found.dares = false;
        played?;
    }
    // It goes on as it does on any other level.
    if g.state.hero.place == here {
        g.state.found.lorded = Some((here, false));
    }
    tracing::info!(went, ?copy, ?lost, text = %g.state.progress().summary, "past a demon lord");
    Ok(went)
}

/// A copy's few turns as a cockatrice, till the lord of demons that is about has turned to stone on it. An error where he lives.
async fn sit(c: &mut Game) -> Result<(), Halt> {
    const TURNS: i64 = 12;
    let begun = c.state.hero.turn;
    let slain = |s: &State| s.kills.iter().any(|k| LORDS.contains(&k.species) && k.turn >= begun);
    while c.state.hero.turn < begun + TURNS && c.state.hero.form == Some(Form::Cockatrice) && !slain(&c.state) {
        c.keys("ms").await?;
    }
    if slain(&c.state) {
        Ok(())
    } else {
        Err(Stop::Hurt.into())
    }
}

/// A copy's few turns as a black dragon, till the lord of demons that is about is no more: he comes beside whoever holds the Amulet, and his
/// magic resistance does not help him. An error where he lives.
async fn slay(c: &mut Game) -> Result<(), Halt> {
    const TURNS: i64 = 20;
    let begun = c.state.hero.turn;
    if c.state.hero.form != Some(Form::Dragon) && !shape::burst(c, Form::Dragon).await? {
        return Err(Stop::Lacks("a dragon's body".to_owned()).into());
    }
    while c.state.hero.turn < begun + TURNS && c.state.hero.form == Some(Form::Dragon) {
        let s = &c.state;
        let lord = LORDS.iter().find_map(|l| s.view.monsters.iter().find(|m| m.is(&[*l])));
        let Some(at) = lord.map(|m| m.at) else {
            // He stands by the stairs in some games, and comes to them in others.
            const COMES: i64 = 8;
            let slain = s.kills.iter().any(|k| LORDS.contains(&k.species) && k.turn >= begun);
            if slain || !hunted(s) && s.hero.turn > begun + COMES {
                return Ok(());
            }
            if s.energy() < 3 * shape::BREATH || !shape::scorch(c).await? {
                c.keys("ms").await?;
            }
            continue;
        };
        if s.energy() < shape::BREATH {
            break;
        }
        if !shape::breathe(c, at).await? {
            c.play(Request::search(1)).await?;
        }
    }
    let slain = c
        .state
        .kills
        .iter()
        .any(|k| LORDS.contains(&k.species) && k.turn >= begun);
    if slain { Ok(()) } else { Err(Stop::Hurt.into()) }
}

/// Across the level by the wand of teleportation, and from where it lands to the stairs: the copy that is played is one that came down beside
/// them. Where nothing is about, most walk. Says whether it zapped.
async fn wing(g: &mut Game, t: &Trail, hops: &mut usize) -> Result<bool, Halt> {
    /// The steps that are worth a charge.
    const FAR: u32 = 12;
    let s = &g.state;
    let wand = letter(s, |i| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0);
    // No way but this leads to some stairs.
    let shut = !open(s, s.hero.form);
    let far = way_up(s, t.index).is_some_and(|up| shut || left(s, up) > FAR);
    let due = shut || s.pressed(2) || s.hero.below(60);
    let most = if due {
        1 + t.index % 3
    } else {
        usize::from(t.index % 4 == 3)
    };
    let able = !hunted(s) && s.hero.form.is_none_or(Form::hands) && !s.barred.contains(&s.hero.place);
    // Heroes whose wand was empty after 20 s stood in crowds with up to 15 scrolls.
    // And the scrolls go first: a stroke of a curse took them all at once from three of four, and does a wand no harm.
    let keys = s
        .hopper()
        .map(|l| format!("r{l}"))
        .or_else(|| wand.map(|l| format!("z{l}.")));
    let Some(keys) = keys.filter(|_| far && able && *hops < most) else {
        return Ok(false);
    };
    *hops += 1;
    // Most copies come to other dice some moves later, and 60 of 64 came down on the same square.
    if *hops == 1 && t.index % 32 >= 8 {
        shifted(g, t.index).await?;
    }
    g.keys(keys).await?;
    // With the ring of teleport control it asks.
    g.answer("Where do you want to be teleported", "@<.").await?;
    Ok(true)
}

/// Another body, for a copy that has none or is hard pressed: some go on as they are, some on the quickest wings, and some in a whole body of
/// the kind they are in. Says whether it changed.
async fn other(g: &mut Game, t: &Trail, changed: &mut bool) -> Result<bool, Halt> {
    let s = &g.state;
    let (charges, lord) = (s.remakes(), hunted(s));
    // Above the Castle it has its own feet, and the Planes want every charge.
    if !s.in_gehennom() && open(s, None) {
        return Ok(false);
    }
    // A xorn in the rock of the Sanctum was a vampire again at each walk, and the hero a xorn after it: four charges went on two squares.
    let whole = if open(s, Some(Form::Vampire)) && !entombed(s) {
        body(s)
    } else {
        Form::Xorn
    };
    // Where Juiblex may be a titan stays one while it can: a copy of one that a ghost touched was an arch-lich again at his very stairs.
    let wades = s.hero.form == Some(Form::Titan) && (s.below_swamp() || s.may_be_swamp());
    if wades && !s.hero.below(35) {
        return Ok(false);
    }
    // Where nobody teleports for a demon lord it is wings, or the rock of his town, in which he comes beside nobody.
    let quick = match s.level().and_then(Level::up).is_some() {
        true if lord && !open(s, Some(Form::Air)) => Form::Xorn,
        // It came up four levels as one, and had 10 HP on each.
        true if lord => Form::Air,
        _ => whole,
    };
    if s.hero.form.is_none() && !s.hero.polymorphed {
        // It is the set of copies before a walk that wrests the last one.
        if charges <= u32::from(!s.in_gehennom()) {
            return Ok(false);
        }
        let form = match t.index % 4 {
            1 => quick,
            2 if lord => Form::Xorn,
            _ => whole,
        };
        return shape::turn(g, form).await;
    }
    if s.burrows() && s.hero.below(40) && charges > 1 && s.in_gehennom() {
        return shape::remake(g, Form::Xorn).await;
    }
    if *changed || charges < if lord { 1 } else { 3 } || t.index.is_multiple_of(4) || !lord && !s.pressed(1) {
        return Ok(false);
    }
    *changed = true;
    match t.index % 4 {
        1 => shape::turn(g, quick).await,
        2 if lord => shape::turn(g, Form::Xorn).await,
        _ if s.hero.below(60) => shape::remake(g, whole).await,
        _ => Ok(false),
    }
}

/// What it crosses once a ring that it has at hand lifts it.
pub fn aloft<'a>(s: &State, avoid: &'a [Square]) -> Option<Way<'a>> {
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    let able = s.ruleset.finds_gear && hands && !s.hero.floats() && !s.burrows();
    (able && s.pack.ring(Kind::RIN_LEVITATION)).then(|| Way {
        floats: true,
        secrets: true,
        ..s.way(avoid)
    })
}

/// What it sees to on its feet before that ring goes on, where nothing else brings it to a square ([`shut_off`]).
fn lifted(s: &State, to: Square) -> Option<Option<Square>> {
    let afoot = Way {
        secrets: true,
        ..s.way(&[])
    };
    shut_off(s.level()?, s.hero.at, to, &afoot, &aloft(s, &[])?, &s.boulders())
}

/// Whether that ring brings it to where more of the level will show.
fn spans(s: &State, to: Square) -> bool {
    let boulders = s.boulders();
    let way = aloft(s, &boulders);
    let onward = |level: &Level| toward(level, s.hero.at, to, &way?).map(|_| ());
    s.level().and_then(onward).is_some()
}

/// Whether its feet take it nowhere on a level whose stairs up it has not seen, and that ring does. Who looks about never puts it on: a Barbarian
/// stood behind the Castle's trap doors for 195 s with one in his pack.
fn shored(s: &State) -> bool {
    let any = Square::new(40, 10);
    let unseen = s.level().is_some_and(|l| l.up().is_none());
    s.ruleset.finds_gear && unseen && s.brink(any, 1).is_none() && spans(s, any)
}

/// One move to the stairs up, or up them, or in search of them.
pub async fn by_stairs(g: &mut Game, t: &Trail) -> Result<(), Halt> {
    let up = way_up(&g.state, t.index);
    if up == Some(g.state.hero.at) {
        let here = (g.state.hero.place, g.state.hero.at);
        g.keys("<").await?;
        // Whoever comes by stairs that somebody stands on is put beside them, and that square passes for them: a Monk tried one 24 times on Dlvl 36, in 49 s,
        // with the stairs beside it.
        if g.state.finds_none(here) {
            return Ok(());
        }
        // Asked on Dlvl 1.
        return g.answer("no return", "y").await.map(|_| ());
    }
    if t.idle == 0 && emerge(g).await? {
        return Ok(());
    }
    // Thrown back too often, a copy with 48 potions for 47 levels ends a few short, on levels the hero fell through. The map she
    // kept for her copies has no other use by now.
    if up.is_none()
        && t.idle == 0
        && !g.state.ruleset.finds_gear
        && g.state.pack.holds(Kind::SCR_MAGIC_MAPPING)
        && !g.state.hero.is(Conditions::ASTRAY)
    {
        return map(g).await.map(|_| ());
    }
    // Every other copy looks on another side first, where nothing tells the side.
    let told = g.state.level().filter(|_| up.is_none()).and_then(Level::upward);
    let side = match told {
        Some(x) => Square::new(x, [10, 4, 16][t.index % 3]),
        None => Square::new(if t.index.is_multiple_of(2) { 8 } else { 72 }, 10),
    };
    let Some(up) = up.or_else(|| g.state.brink(side, 1)) else {
        if spans(&g.state, side) {
            return rings(g, &[Kind::RIN_LEVITATION, Kind::RIN_FREE_ACTION]).await;
        }
        return g.play(Request::search(5)).await;
    };
    if hop(g).await? {
        return Ok(());
    }
    // One put the ring on for the sea, took it off at a locked door that it could not kick from the air, and so on for minutes.
    match lifted(&g.state, up) {
        Some(Some(shut)) => {
            let way = Way {
                secrets: true,
                ..g.state.way(&[])
            };
            return advance(g, shut, way, t.idle).await;
        }
        Some(None) => return rings(g, &[Kind::RIN_LEVITATION, Kind::RIN_FREE_ACTION]).await,
        None => {}
    }
    // An elemental has no eyes for what stands on the stairs, and turned about before them for minutes.
    let next = g.state.hero.at.around().find(|(_, q)| *q == up);
    if let Some((dir, _)) = next.filter(|_| g.state.hero.form == Some(Form::Air) && t.idle % 2 == 1) {
        return strike(g, dir, 3).await;
    }
    /// The steps that the way round is worth.
    const ROUND: u32 = 40;
    // Round the boulders, where a way leads there: one that would not move held a Monk on Dlvl 45 for ten minutes, a turn at each look.
    let s = &g.state;
    let mut held = Vec::new();
    if s.ruleset.finds_gear {
        held.extend(s.boulders());
        // And in the rock out of the reach of those in a passage: a xorn went along the wall of a full one, and lost four bodies there.
        if s.burrows() {
            let foes = s.view.monsters.iter().filter(|m| m.hostile());
            held.extend(foes.flat_map(|m| m.at.around().map(|(_, q)| q)).filter(|q| *q != up));
        }
    }
    let round = Way {
        secrets: true,
        ..g.state.way(&held)
    };
    let plain = Way { avoid: &[], ..round };
    let cost = |way: &Way| {
        let level = g.state.level();
        level.and_then(|l| Reach::of(l, g.state.hero.at, up, way))
    };
    let way = match (cost(&round), cost(&plain)) {
        (Some(far), Some(near)) if far > near + ROUND => plain,
        (Some(_), _) => round,
        _ => plain,
    };
    // Over Medusa's sea it goes on wings, which it takes on dry land.
    if let Some(shore) = landing(&g.state) {
        let dry = Way {
            wet: g.state.underfoot() == Terrain::Water,
            ..way
        };
        match advance(g, shore, dry, t.idle).await {
            Err(Halt::Stopped(Stop::NoWay(_))) => {}
            went => return went,
        }
    }
    let Err(halt) = advance(g, up, way, t.idle).await else {
        return Ok(());
    };
    if !matches!(halt, Halt::Stopped(Stop::NoWay(_))) {
        return Err(halt);
    }
    // Rivers of lava cross the mazes, and water lies round some stairs. A hero that floats takes the stairs as well.
    let helps = !g.state.ruleset.finds_gear || spans(&g.state, up);
    if t.idle < 2 && helps && !g.state.hero.floats() && g.state.pack.ring(Kind::RIN_LEVITATION) {
        return rings(g, &[Kind::RIN_LEVITATION, Kind::RIN_FREE_ACTION]).await;
    }
    let saves = g.state.ruleset.finds_gear && beneath_orcus(&g.state);
    if !saves && drink_one(g).await? || take_out(g, |i| i.kind.digs(), 1).await?.is_some() {
        return Ok(());
    }
    Err(halt)
}

/// Teleports onto the stairs up with a wand and a ring of teleport control. Says whether it zapped: one in three, with the
/// Amulet, only makes the hero's head spin.
async fn hop(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let near = |s: &State| s.level().and_then(Level::up).is_none_or(|at| at.dist(s.hero.at) < 8);
    let wand = letter(s, |i| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0);
    // What has no hands zaps nothing, and it has to walk: a Wizard tried it 143 times as a worm, and swayed between two squares for 84 and 111 s.
    let able = s.hero.form.is_none_or(Form::hands) && !s.barred.contains(&s.hero.place);
    let Some(wand) = wand.filter(|_| able && !near(s) && s.underfoot() != Terrain::Stairs) else {
        return Ok(false);
    };
    if !s.pack.ring(Kind::RIN_TELEPORT_CONTROL) {
        return Ok(false);
    }
    if !s.pack.wearing(Kind::RIN_TELEPORT_CONTROL) {
        rings(g, &[Kind::RIN_TELEPORT_CONTROL, Kind::RIN_FREE_ACTION]).await?;
    }
    g.keys(format!("z{wand}.")).await?;
    // The cursor starts from the hero, and `<` moves it to the stairs up.
    g.answer("Where do you want to be teleported", "@<.").await?;
    Ok(true)
}
