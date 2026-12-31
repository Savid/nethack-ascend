//! Up with the Amulet to Dlvl 1: by cursed potions of gain level, many levels a request, and by the stairs without them.
//!
//! In Gehennom one rise in four meets a force that throws the hero back down instead, so of many copies one is spared it
//! all the way. A copy the Amulet was stolen from is never played.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::conduct::Conduct;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Slot, Species};
use crate::geom::{Branch, Place, Square};
use crate::guard::leads;
use crate::legs::planes::to_astral;
use crate::legs::sanctum::hurry;
use crate::look::{look_about, map};
use crate::map::route::{Reach, Way, route};
use crate::map::{Level, Terrain, TrapKind};
use crate::moves::{back, drink_letter, take_out, take_portal};
use crate::no_wishscum::live::shifted;
use crate::no_wishscum::{brawl, flee, jump, orcus, shape};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::push::{advance, care, letter, regain, rings, strike};
use crate::scout::{Trail, scout, scout_alive};
use crate::state::{Bless, Form, Item, Sighting, State};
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
pub fn entombed(s: &State) -> bool {
    let solid = [
        Terrain::Rock,
        Terrain::Wall,
        Terrain::SecretDoor,
        Terrain::SecretCorridor,
    ];
    s.level().is_some_and(|l| solid.contains(&l.terrain(s.hero.at)))
}

/// Whether a body that is no xorn's may not leave this square. What the map does not show counts as rock, but in a maze whose walls are of water.
fn solid(s: &State, at: Square) -> bool {
    let solid = [
        Terrain::Rock,
        Terrain::Wall,
        Terrain::SecretDoor,
        Terrain::SecretCorridor,
    ];
    s.level().is_some_and(|l| match l.terrain(at) {
        Terrain::Unseen => !s.in_watery_maze(),
        terrain => solid.contains(&terrain),
    })
}

/// Whether it is a xorn inside of the rock with the Amulet, where it becomes nothing else: a Barbarian that got no further on Dlvl 47 became a vampire
/// there, and never left the square. Before that a worm's body swallows the high priest from inside of his walls.
pub fn burrowed(s: &State) -> bool {
    s.burrows() && s.pack.relics().amulet && solid(s, s.hero.at)
}

/// Whether the rock shuts it in on all sides in a body that does not go through it.
pub fn shut_in(s: &State) -> bool {
    let sees = !s.hero.is(Conditions::BLIND) && !s.view.engulfed;
    let all = || s.hero.at.around().all(|(_, q)| solid(s, q));
    s.ruleset.finds_gear && s.in_gehennom() && sees && !s.burrows() && solid(s, s.hero.at) && all()
}

/// Whether its wings do not carry it for the rock that it stands in. By water that is so whatever the map has there: below Medusa's sea a Monk's
/// showed a corridor where the game had rock, and she stood in it for five minutes. In a trap nobody flies either.
pub fn grounded(s: &State) -> bool {
    let wings = matches!(
        s.hero.form,
        Some(Form::Vampire | Form::Flayer | Form::Air | Form::Titan)
    );
    let shore = || {
        let Some(level) = s.level() else { return false };
        let wet = |(_, q)| level.terrain(q) == Terrain::Water;
        level.trap(s.hero.at).is_none() && s.hero.at.around().any(wet)
    };
    wings && !s.hero.floats() && (entombed(s) || shore())
}

/// Steps out of the rock in a body that flies: over the next square it does so again (`hack.c` `spoteffects`), and `m` takes it there though that is
/// water. A Monk that had lost wand and rings stood as a vampire in the rock beside Medusa's sea for two minutes and more. Says whether it did.
pub async fn emerge(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if !s.ruleset.finds_gear || !shown || !grounded(s) {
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
    let held: Vec<Square> = s.boulders();
    let here = |name: &str| s.dungeon.special(name) == Some(s.hero.place);
    // Three hidden doors in a row part the stairs down of these two from the rest. Whoever can be a xorn goes through the rock instead.
    let lair = (here("baalz") || here("asmodeus")) && s.ruleset.finds_gear && !s.alters();
    let way = Way {
        floats: matches!(form, Some(Form::Vampire | Form::Air | Form::Titan)) && (s.burrows() || !entombed(s)),
        phases: false,
        wet: form == Some(Form::Lich) && s.fords()
            || matches!(form, Some(Form::Lich | Form::Vampire)) && s.in_watery_maze(),
        handless: form == Some(Form::Air),
        // Only what these levels' own maps hide is there for certain: the Valley's stairs from below are in a closet with a locked door, and on
        // one of Medusa's four levels those up are behind a hidden one.
        secrets: form != Some(Form::Air) && (here("valley") || by_medusa(s) || lair),
        avoid: &held,
        ..s.gait(&[])
    };
    let reach = s.level().map(|l| Reach::new(l, s.hero.at, &way));
    let near = |u: &Square| reach.as_ref().is_some_and(|r| r.cost(*u).is_some());
    s.level()
        .is_some_and(|l| l.ups().is_empty() || l.ups().iter().any(near))
}

/// Whether it is on its way up through the Valley with the Amulet.
pub fn in_valley(s: &State) -> bool {
    let there = s.dungeon.special("valley") == Some(s.hero.place);
    there && s.ruleset.finds_gear && s.pack.relics().amulet
}

/// The body it goes up in where no rock is in its way. An air elemental, four times as fast, never had more HP than it came with. A lich has
/// twice those of a vampire, but the vampire has wings, and all its HP again whenever it wants them.
pub fn body(s: &State) -> Form {
    if burrowed(s) || shut_in(s) {
        return Form::Xorn;
    }
    // On its feet the way out of the Sanctum leads through the graveyard there: a Monk and a Samurai with a xorn's charge left each went into
    // that as a vampire, and died in it in every line.
    if s.dungeon.bottom(Branch::Gehennom) == Some(s.hero.place) {
        return Form::Xorn;
    }
    // Never a xorn's where there is no rock.
    if s.in_watery_maze() {
        let round = s.found.held.as_ref().filter(|h| h.place == s.hero.place);
        let next = round.is_some_and(|h| h.round % 2 == 1);
        return if s.remakes() < 2 || next {
            Form::Vampire
        } else {
            Form::Lich
        };
    }
    let shut = !open(s, Some(Form::Vampire)) || entombed(s);
    // Juiblex swallows a vampire, and what a titan flies over a xorn has to wade.
    let wings = if s.level().is_some_and(Level::swamp) {
        Form::Titan
    } else {
        Form::Vampire
    };
    // A xorn sinks into what it hovers over, and lava ends it there.
    let hovers = s.hero.floats() && matches!(s.underfoot(), Terrain::Water | Terrain::Raised | Terrain::Lava);
    let over = hovers || !shut && !open(s, None);
    let round = s.found.held.as_ref().filter(|h| h.place == s.hero.place);
    let round = round.map(|h| h.round % 3);
    // Nobody teleports in the Valley, and the cold of an arch-lich does nothing to most of its dead: a Knight went into them as one in each life, and
    // became a xorn in their midst.
    if in_valley(s) {
        return match round {
            _ if hovers => wings,
            Some(1) if !shut && !over => Form::Lich,
            Some(1 | 2) if !shut => wings,
            _ => Form::Xorn,
        };
    }
    match round {
        Some(1) if over => return Form::Titan,
        Some(2) if over => return wings,
        Some(1) => return Form::Xorn,
        Some(2) => return if shut { Form::Xorn } else { wings },
        _ => {}
    }
    // No wings carry it past a boulder that shuts the only way, nor through rock.
    if shut && !hovers {
        return Form::Xorn;
    }
    // The last charge is for that one: it outlasts any crowd that it can leave.
    if s.remakes() > 1 && open(s, None) {
        Form::Lich
    } else {
        wings
    }
}

/// How near it came to the stairs up of a level, and how many sets of copies in a row brought it no nearer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Held {
    pub place: Place,
    form: Option<Form>,
    best: u32,
    vain: u8,
    /// The lives that ended on it one after another.
    #[serde(default)]
    lives: u8,
    /// How often it was given up as it was: each time another body is tried ([`body`]).
    pub round: u8,
    /// The sets in a row that it made in another body than the one it was to have, as no copy got that.
    #[serde(default)]
    missed: u8,
    /// Whether it ever was, by a hero that chooses its body or by one that does not.
    #[serde(default)]
    stuck: bool,
    /// Whether three lives in a row ended on it.
    #[serde(default)]
    deadly: bool,
}

impl State {
    /// Whether it takes another body here than it would, as it got no further in that.
    pub fn swaps_body(&self) -> bool {
        let here = |h: &Held| h.place == self.hero.place && !h.round.is_multiple_of(3);
        // In the Valley the first one is a xorn's too, where that costs no charge.
        let other = |f: Form| f.hands() && f != self.takes_for(body(self));
        self.found.held.as_ref().is_some_and(here)
            || self.hero.form == Some(Form::Xorn) && self.in_watery_maze()
            || in_valley(self) && self.morphs() && self.hero.form.is_some_and(other)
    }

    /// Whether it leaves this level by a potion as it gets no further on it. A Ranger without a ring to choose bodies by stood below Orcus' town for 272 s and
    /// kept both of his. The last one goes only where the rock shuts it in or three lives in a row ended: a Wizard lost those to one crowd with it in his
    /// pack. A set of copies that all died beside a crowd is no reason yet: a Ranger drank hers nine times for that.
    pub fn rises_on(&self) -> bool {
        let here = self.found.held.as_ref().filter(|h| h.place == self.hero.place);
        // Right below the town it would set the hero in it with none: of 14 visits that began so three got over it, and
        // of 369 that came up the stairs with one 232.
        let lost = here.is_some_and(|h| h.deadly) && !next_to_town(self) || shut_in(self);
        // Past the town each of them is for such a level.
        let lost = lost || above_town(self) && self.gave_up(ACROSS);
        let climbs = self.ruleset.finds_gear && self.pack.relics().amulet && self.in_gehennom();
        // Off the lowest level it has a rule of its own ([`spares`]).
        let above = self.dungeon.bottom(Branch::Gehennom) != Some(self.hero.place);
        let last = self.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0;
        climbs && above && (self.spare_rise() && here.is_some_and(|h| h.stuck) || last && lost)
    }

    fn spare_rise(&self) -> bool {
        self.ruleset.finds_gear && self.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 1
    }

    /// Whether somebody stands beside it to whom the touch of an arch-lich, which is cold and nothing else, does no harm (`monsters.h`). A hero that is
    /// one casts no spell (`uhitm.c` `hmonas`).
    fn chills_none(&self) -> bool {
        const COLD: [&str; 5] = ["GHOST", "WRAITH", "ZOMBIE", "MUMMY", "LICH"];
        let proof = |s: Species| COLD.contains(&s.info().class) || s.info().names[0] == "earth elemental";
        // What it holds it strikes with, and the cold comes on top.
        let bare = self.hero.form == Some(Form::Lich) && self.pack.wielded().is_none();
        bare && self.foes_in(1).any(|m| m.species.is_some_and(proof))
    }

    /// Notes how a set of copies on its way up left it. A Barbarian stood as an arch-lich on one square of the Valley for 854 s, among wraiths and ghosts,
    /// with seven bodies left that all became arch-liches again.
    pub fn holds_up(&mut self) {
        const VAIN: u8 = 3;
        /// The sets after which it gives up a body that no copy gets.
        const MISSES: u8 = 2;
        let place = self.hero.place;
        // What has no hands waits for its own body instead.
        let able = self.chooses() && self.alters() || self.hero.form.is_some_and(|f| !f.hands());
        let counts = self.in_gehennom() && (able || self.spare_rise());
        let up = self.level().and_then(Level::up).filter(|_| counts);
        let Some(up) = up.filter(|_| self.pack.relics().amulet) else {
            return;
        };
        let (now, form) = (left(self, up), self.hero.form);
        let most = if self.chills_none() { 1 } else { VAIN };
        // One that never had the body it was to have next has not tried that.
        let asked = able && (self.swaps_body() || in_valley(self));
        let got = !asked || form == Some(self.takes_for(body(self)));
        let was = self.found.held.take().filter(|h| h.place == place);
        let (round, lives, stuck) = was.as_ref().map_or((0, 0, false), |h| (h.round, h.lives, h.stuck));
        let deadly = was.as_ref().is_some_and(|h| h.deadly);
        let new = Held {
            place,
            form,
            best: now,
            vain: 0,
            lives,
            round,
            missed: 0,
            stuck,
            deadly,
        };
        // How far it is depends on the body.
        self.found.held = Some(match was {
            Some(h) if h.form == form && now + 1 >= h.best => {
                let (vain, missed) = (h.vain + 1, if got { 0 } else { h.missed + 1 });
                if got && vain >= most || missed >= MISSES {
                    Held {
                        round: round.wrapping_add(u8::from(able)),
                        lives: 0,
                        stuck: true,
                        ..new
                    }
                } else {
                    Held { vain, missed, ..h }
                }
            }
            _ => Held {
                missed: u8::from(!got),
                ..new
            },
        });
    }

    /// Takes over how the life before it got on, where that ended on the level it begins on again: three of those are worth as much as three vain sets. An
    /// Archeologist's lives in the Wizard's Tower ended after one set each, 24 to 129 of them in the same body.
    pub fn holds_on(&mut self, line: &State) {
        const LIVES: u8 = 3;
        let place = self.hero.place;
        let known = self.level().and_then(Level::up).is_some();
        let bound = self.in_gehennom()
            && self.pack.relics().amulet
            && (known || self.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0);
        if !bound || line.hero.place != place {
            return;
        }
        let here = |s: &State| s.found.held.clone().filter(|h| h.place == place);
        let was = here(line).or_else(|| here(self));
        let deadly = was.as_ref().is_some_and(|h| h.deadly);
        let (round, lives, stuck) = was.map_or((0, 1, false), |h| (h.round, h.lives + 1, h.stuck));
        let vain = lives >= LIVES;
        // How near it came in another life says nothing of this one.
        self.found.held = Some(Held {
            place,
            form: None,
            best: u32::MAX,
            vain: 0,
            lives: if vain { 0 } else { lives },
            round: round.wrapping_add(u8::from(vain && known)),
            missed: 0,
            stuck: stuck || vain,
            deadly: deadly || vain,
        });
    }
}

pub fn lifts(i: &Item) -> bool {
    i.is(Kind::POT_GAIN_LEVEL, Bless::Cursed)
}

/// Goes up by `n` of its potions, a level for each. Where every copy died of that it is no way, and the hero drinks none.
pub async fn by_potions(g: &mut Game, n: u32) -> Result<(), Halt> {
    let n = n.min(RISES).min((g.state.depth() - 1) as u32);
    scout_alive(g, COPIES, "rise", move |g, t| Box::pin(drink_up(g, t, n)))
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
    look_about(g, "the stairs up", |s| s.level().and_then(Level::up).is_some()).await?;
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
    dress(g, t.index).await?;
    drink(g, n, t.index).await?;
    if g.copy && trailed(&t.before, &g.state) {
        return Err(Stop::Stuck("the rise alone".to_owned()).into());
    }
    if g.state.depth() <= goal {
        return Ok(());
    }
    t.mark(g, g.state.depth() as u32 * LEVEL).await?;
    Err(Stop::Stuck("the rise".to_owned()).into())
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

/// The levels that may be his town, for one that knows nobody of those. Its stairs down lie on one of four squares, and those up at the other end, where
/// whoever falls or leaps into it comes down too (`orcus.lua`). No level of the Wizard's Tower is one, and none that nobody has seen is ruled out.
pub fn towns(s: &State) -> Vec<u8> {
    const DOWN: [Square; 4] = [
        Square::new(14, 4),
        Square::new(14, 18),
        Square::new(66, 4),
        Square::new(66, 18),
    ];
    let (west, east) = (|q: Square| q.x <= 12, |q: Square| q.x >= 68);
    let told = |l: &Level| {
        let ends = |up: bool| l.stairs.iter().filter(move |w| w.up == up && !w.ladder).map(|w| w.at);
        ends(false)
            .find(|q| DOWN.contains(q))
            .ok_or(ends(false).next().is_some())
    };
    let may = |l: &Level| {
        let ups: Vec<Square> = l.stairs.iter().filter(|w| w.up && !w.ladder).map(|w| w.at).collect();
        let at = |ends: &dyn Fn(Square) -> bool| ups.is_empty() || ups.iter().any(|q| ends(*q));
        match told(l) {
            Ok(down) if down.x < 40 => at(&east),
            Ok(_) => at(&west),
            Err(other) => !other && at(&|q| west(q) || east(q)) && (west(l.entry) || east(l.entry)),
        }
    };
    let tower = |level: u8| {
        let place = Place::new(Branch::Gehennom, level);
        let mut firsts = s.dungeon.first_towers().peekable();
        let sure = firsts.peek().is_some() && firsts.all(|f| (f..f + 3).contains(&level));
        sure || s.dungeon.seems_tower(place)
    };
    if let Some(level) = town(s) {
        return vec![level];
    }
    let mut all = Vec::new();
    for level in (TOWN..TOWN + 6).filter(|l| !tower(*l)) {
        match s.dungeon.level(Place::new(Branch::Gehennom, level)) {
            None => all.push((level, false)),
            Some(l) if l.special.is_empty() && may(l) => all.push((level, told(l).is_ok())),
            Some(_) => {}
        }
    }
    // Of 40 heroes one knew of stairs down a square beside the true ones alone.
    let beside = |l: &&Arc<Level>| {
        let downs = l.stairs.iter().filter(|w| !w.up).map(|w| w.at);
        let may =
            l.place.branch == Branch::Gehennom && (TOWN..TOWN + 6).contains(&l.place.level) && l.special.is_empty();
        may && !tower(l.place.level) && downs.into_iter().any(|q| DOWN.iter().any(|d| d.dist(q) <= 1))
    };
    if all.is_empty() {
        return s
            .dungeon
            .levels()
            .find(beside)
            .map(|l| l.place.level)
            .into_iter()
            .collect();
    }
    // Stairs down on such a square are chance on hardly any other level.
    let sure: Vec<u8> = all.iter().filter(|(_, sure)| *sure).map(|(l, _)| *l).collect();
    match sure[..] {
        [one] => vec![one],
        _ => all.into_iter().map(|(l, _)| l).collect(),
    }
}

/// Whether it stands above Orcus' town, by where that may be if nobody has seen it.
pub fn above_town(s: &State) -> bool {
    !s.in_gehennom() || s.hero.place.level < town(s).unwrap_or(TOWN)
}

/// Whether Orcus' level is this one or still above, by where he was seen, or else by where his town may be (`dungeon.lua`).
pub fn beneath_orcus(s: &State) -> bool {
    let seen = || s.sighting(Species::ORCUS).map(|seen| seen.at.place.level);
    let least = town(s).or_else(seen).unwrap_or(TOWN);
    s.in_gehennom() && s.hero.place.level >= least && !s.kills.iter().any(|k| k.species == Species::ORCUS)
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

/// Whether the level above is Orcus' town, by its map or as copies saw him by the stairs there, or slew him.
fn next_to_town(s: &State) -> bool {
    let above = s.hero.place.level.saturating_sub(1);
    // Below any other level a look that no copy lived through counts as a lord's too.
    let right = match town(s) {
        Some(level) => s.in_branch(Branch::Gehennom) && level == above,
        None => lorded(s) && beneath_orcus(s),
    };
    right || beneath_ghosts(s)
}

/// Whether the last potions are for Orcus' town, which it has not come to yet. His ghosts are there when he is dead too: a Tourist whose copies had slain him
/// from below went up and drank it beside them, and was over the town in a second.
pub fn keeps_potion(s: &State) -> bool {
    beneath_orcus(s) || beneath_ghosts(s)
}

/// Whether it stands in Orcus' town.
pub fn in_town(s: &State) -> bool {
    s.ruleset.finds_gear
        && s.in_branch(Branch::Gehennom)
        && town(s).or_else(|| Some(slain_at(s)?.level)) == Some(s.hero.place.level)
}

/// The HP with fewer of which a hero mostly dies above Orcus' town: 12 of 33 that came there so with none of him got off that level, and 116 of 200 with
/// more. A tengu that is whole may have no more.
pub const FRAIL: i32 = 20;

/// Whether Orcus came along with the hero of `now` that rose out of his town: whoever stands beside it does (`dog.c` `keepdogs`). Of 32 that he came with
/// two got off the level above, and of 233 others 128. He had stood beside 143 of those too, a turn or some before.
pub fn trailed(before: &State, now: &State) -> bool {
    in_town(before) && now.depth() < before.depth() && now.foes_in(5).any(|m| m.is(&[Species::ORCUS]))
}

/// Whether its last potion is kept for that town where the Amulet was lifted: of 38 heroes those that drank none there were out of the Sanctum in
/// half a minute, three or four lives in. Two never came out, so it is for where three lines in a row came to nothing, or two sets of any kind in one
/// life of which nobody lived: a Valkyrie stood in the crowd there for 170 seconds and lost no life, and was up at once when she drank.
pub fn spares(s: &State) -> bool {
    const LINES: usize = 3;
    const SETS: u8 = 2;
    let last = s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) == 1;
    s.ruleset.finds_gear && last && beneath_orcus(s) && s.course.balked < LINES && s.course.doomed < SETS
}

/// Whether the hero of `now` lost its last potion of that kind below the town, and did not drink it there. Of 29 climbs with one left above the
/// Sanctum 18 came to the town with none, most of them within one way up, for which copies paid no more than for 20 steps.
pub fn spilt(before: &State, now: &State) -> bool {
    let held = |s: &State| s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0;
    let below = now.hero.place.level >= town(now).unwrap_or(TOWN);
    keeps_potion(before) && now.in_gehennom() && below && held(before) && !held(now)
}

/// Whether the hero had better leave this level by a potion than cross it: a demon lord's at once, another one hale.
pub fn flees(s: &State) -> bool {
    // Nobody rises off a branch's first level (`dungeon.c` `Can_rise_up`).
    if ported(s) {
        return false;
    }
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
    if s.ruleset.finds_gear && held <= kept && keeps_potion(s) {
        return false;
    }
    hunted(s) || !s.hero.below(LOW) && (crowd > 2 || crowd > 0 && s.hero.below(60))
}

/// A copy's fresh body in Orcus' town before the last potion takes it over that: a Ranger came out above with 4 and with 35 HP, and died there at once.
async fn dress(c: &mut Game, index: usize) -> Result<(), Halt> {
    let s = &c.state;
    let last = in_town(s) && s.pack.relics().amulet && s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) == 1;
    let worn = s.hero.below(50) || s.hero.hp < FRAIL || s.hero.form.is_none() && !s.hero.polymorphed;
    if c.copy && last && worn && s.alters() && s.chooses() && !index.is_multiple_of(4) {
        let form = body(s);
        shape::remake(c, form).await?;
    }
    Ok(())
}

/// Rises by one potion, if one is left.
pub async fn drink_one(g: &mut Game) -> Result<bool, Halt> {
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
    s.in_branch(Branch::Sokoban) || s.in_branch(Branch::Vlad) || ported(s)
}

/// Whether no stairs lead up from its level, and a magic portal alone leads off it: Fort Ludios is one level, and the Quest's first has its portal
/// (`dungeon.lua`). A Samurai with the Amulet looked for stairs in the fort till his time was up.
pub fn ported(s: &State) -> bool {
    s.in_branch(Branch::Ludios) || s.hero.place == Place::new(Branch::Quest, 1)
}

/// Back through the portal that it came by, in a xorn's body where no way for its own leads there: the fort's walls are not to be dug through, and a moat
/// lies about them. Says whether it did anything.
pub async fn leave(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let portal = s.level().and_then(|l| l.trap_of(TrapKind::MagicPortal)).map(|t| t.at);
    let walks = |l: &Level, to: Square| route(l, s.hero.at, to, &s.way(&[])).is_some();
    let shut = portal.is_some_and(|to| s.level().is_some_and(|l| !walks(l, to)));
    if shut && !s.view.engulfed && shape::turn(g, Form::Xorn).await? {
        return Ok(true);
    }
    let turn = g.state.hero.turn;
    let went = scout(g, 2 * COPIES, "the portal back", |g, _| Box::pin(take_portal(g))).await;
    let (at, turns) = (g.state.hero.place, g.state.hero.turn - turn);
    tracing::info!(?went, ?portal, ?at, turns, text = %g.state.progress().summary, "back through a portal");
    match went {
        Err(Halt::Stopped(_)) => Ok(turns > 0),
        went => went.map(|_| turns > 0),
    }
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

/// Whether it goes over Medusa's sea on wings, or is on them there. On the sea's bottom a xorn makes two squares in five turns, among eels and
/// trolls: on the level whose stairs up are behind a hidden door, where no way for wings was known, 6 of 76 lines came to them, and on one as
/// wide 19 of 66, 16 of them on wings. She turns a vampire to stone, so it takes them on the shore, out of her sight.
pub fn soars(s: &State) -> bool {
    /// The squares that are worth another body.
    const FAR: u8 = 15;
    let Some(level) = s.level().filter(|_| by_medusa(s) && s.chooses()) else {
        return false;
    };
    let at = s.hero.at;
    let up = level.up().or_else(|| level.shores().first().copied());
    let far = up.is_some_and(|up| up.dist(at) > FAR);
    let solid = matches!(level.terrain(at), Terrain::Unseen | Terrain::Rock | Terrain::Wall);
    let wet = |q: Square| level.terrain(q) == Terrain::Water;
    let shore = !solid && !wet(at) && at.around().any(|(_, q)| wet(q));
    let seen = s.around.nearest(Species::MEDUSA, at).is_some_and(|her| s.clear_to(her));
    let takes = s.hero.form == Some(s.takes_for(Form::Vampire)) || far && shore && !seen;
    takes && open(s, Some(Form::Vampire))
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
    let straight = u32::from(s.hero.at.dist(to));
    if !s.ruleset.finds_gear {
        return straight;
    }
    let far = s.level().and_then(|l| Reach::of(l, s.hero.at, to, &s.way(&[])));
    // Fifteen charges went on hops that each ended a little nearer, and none where the stairs could be walked to.
    let hops = s.pack.charges(Kind::WAN_TELEPORTATION) > 0;
    let apart = if hops { 200 } else { 2 * straight };
    far.unwrap_or(apart).min(200)
}

/// To the way up and up it, teleporting there where the level and the kit allow.
async fn walk_up(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let (mut from, mut blown, mut changed, mut hops, mut dazed) = (g.state.depth(), 0, false, 0, false);
    let begun = g.state.hero.turn;
    while g.state.depth() >= from || aside(&g.state) {
        // By stairs that nobody had taken.
        if aside(&g.state) {
            if ported(&g.state) {
                take_portal(g).await?;
            } else {
                back(g).await?;
            }
            // Sokoban lies above the level it is left for: a Valkyrie with the Amulet stood there for 500 turns, as each copy gave up below.
            from = g.state.depth();
            continue;
        }
        if g.state.depth() > from {
            return Err(Stop::Stuck("the climb".to_owned()).into());
        }
        let up = way_up(&g.state, t.index);
        // The hero takes its body on the stairs itself.
        let dresses = g.state.ruleset.finds_gear
            && (wades(&g.state) || stares(&g.state) || wary(&g.state) || beneath_foes(&g.state));
        if g.copy && up == Some(g.state.hero.at) && g.state.hero.turn > begun && dresses {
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
        if g.state.pack.relics().amulet && !asked && flees(&g.state) {
            dress(g, t.index).await?;
            if drink_one(g).await? {
                continue;
            }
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
    Ok(())
}

/// Finds out whether a lord of demons is on the level above, which the hero crossed on its way down: some copies go up and look. Once for
/// each level.
pub async fn peek(g: &mut Game) -> Result<(), Halt> {
    const COPIES: usize = 16;
    let s = &g.state;
    let here = s.hero.place;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let known = s.level().and_then(Level::up).is_some() && looms(s).is_some();
    let vain = s
        .found
        .unseen
        .is_some_and(|(place, turn)| place == here && s.hero.turn < turn + 30);
    let new = s.found.lorded.is_none_or(|(place, _)| place != here) && !vain;
    if g.copy || !shown || !known || !new || !s.in_gehennom() {
        return Ok(());
    }
    let (mut landed, mut came, mut lords) = (0, 0, 0);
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
        landed += 1;
        if t.out.is_ok() && !t.died() && t.state.hero.place != here {
            came += 1;
            lords += usize::from(hunted(&t.state));
        }
        Verdict::Never
    };
    set.best(judge).await;
    if came > 0 {
        g.state.found.lorded = Some((here, 3 * lords > came));
    } else if at_stairs(&g.state) && landed > 0 {
        // None lived to look: he is by those stairs, or a crowd as bad. A Knight went up beside Asmodeus so for 452 s and 37 lives. Of 70 such looks from the
        // stairs of Gehennom's lower levels eight came to a way past the level above, and of 843 that saw no lord there 534.
        g.state.found.lorded = Some((here, true));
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
    let beneath = !ghosts && at_stairs(s) && looms(s).is_some() && s.found.lorded != Some((s.hero.place, false));
    // It has some 25 HP, and two beside it have them before the first teleport.
    let beset = !tengu && !ghosts && s.foes_in(2).count() > if warps(s) { 3 } else { 1 };
    if !bound || shut || !turns || !far || beneath || beset {
        return Ok(false);
    }
    // One that comes up beside his ghosts and no further has 25 HP among them.
    let beside = at_stairs(s) && beneath_ghosts(s);
    let (from, place, fills, begun) = (s.depth(), s.hero.place, s.fills(), g.clock.now());
    let (mut ends, mut barred) = (BTreeMap::new(), false);
    // From where it is calm it can wait for one that comes through a crowd above.
    let sets = if g.state.pressed(3) { 4 } else { 10 };
    let mut best = None;
    for n in 0..sets {
        let set = g.copies_from(n * COPIES, COPIES, "a tengu's teleport", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if !jump::light(c, true).await? {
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
                Ok(_)
                    if (up > i64::from(beside) || at_stairs(s))
                        && s.pack.relics().amulet
                        && s.hero.form == Some(Form::Tengu) =>
                {
                    let crowd = s.foes_in(2).count() as i64;
                    let worth = 100 * (up - 1).max(0) + i64::from(s.hero.hp) - 20 * crowd - 60 * i64::from(hunted(s));
                    if worth > 0 {
                        // A scroll of charging that burnt or was cursed on the way is eight bodies, and worth a level.
                        let lost = i64::from(fills.saturating_sub(s.fills()));
                        return Verdict::Worth((worth - 100 * lost).max(1));
                    }
                    "up in a crowd"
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
        // Where nine in ten never became one, as with an empty wand, no later set ever went: a Tourist asked for them for two minutes.
        let tried: u32 = ends.values().sum();
        let heavy = ends.get("heavy").is_some_and(|h| 10 * h > 9 * tried);
        let vain = vain || heavy || g.past(begun, LONGEST);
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
    tracing::info!(went, flits = g.state.found.flits, ?ends, hp = g.state.hero.hp, weight = g.state.pack.weight(), text = %g.state.progress().summary, "a tengu's teleport");
    Ok(went)
}

/// Whether Orcus is dead, and `at` one of the levels that his town may be.
fn ghostly(s: &State, at: Option<Place>) -> bool {
    let town = at.is_some_and(|p| p.branch == Branch::Gehennom && (TOWN..TOWN + 6).contains(&p.level));
    town && s.kills.iter().any(|k| k.species == Species::ORCUS)
}

/// The level where it slew Orcus.
fn slain_at(s: &State) -> Option<Place> {
    let kill = s.kills.iter().rev().find(|k| k.species == Species::ORCUS)?;
    Some(kill.at.place).filter(|p| p.branch == Branch::Gehennom)
}

/// Whether the level above is Orcus' town, and he is dead. Copies slay him there but for the times that he came down after the hero.
pub fn beneath_ghosts(s: &State) -> bool {
    let above = s.hero.place.level.saturating_sub(1);
    let climbs = s.ruleset.finds_gear && s.pack.relics().amulet && s.in_branch(Branch::Gehennom);
    climbs && slain_at(s).is_some_and(|p| town(s).unwrap_or(p.level) == above)
}

/// Whether it goes up from here as a copy that came away from the stairs above: into that town, or where no copy came past a lord or a crowd by them.
pub fn beneath_foes(s: &State) -> bool {
    let climbs = s.ruleset.finds_gear && s.pack.relics().amulet && s.in_branch(Branch::Gehennom);
    beneath_ghosts(s) || climbs && s.came_to_nothing(PAST)
}

/// What it gives up where no copy came past the lord above, or away from the stairs there.
const PAST: &str = "past a demon lord";
const ACROSS: &str = "away from the stairs above";

/// Up into Orcus' town once he is dead, as a copy that came away from its stairs. His shades and vampires stand about those: of 193 sets of copies that began
/// there as an arch-lich 24 came further than ten squares, nearly all of them the first set of a visit, and of 214 as a dragon four. So the copies go up
/// from the calm below, whole, and are judged by how far they came. So they do beneath any other lord whom none slew. Says whether it did something.
pub async fn crosses(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    if g.copy || !shown || !beneath_foes(s) || !at_stairs(s) || s.is_dud(ACROSS) {
        return Ok(false);
    }
    let turn = s.hero.turn;
    let hands = s.hero.form.map_or(!s.hero.polymorphed, Form::hands);
    let beset = s.pressed(4);
    // The potion takes it over the town at once.
    if s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) == 0 {
        let crosses = matches!(s.hero.form, Some(Form::Lich | Form::Xorn));
        let changes = hands && s.chooses() && (s.morphs() || s.remakes() > 1);
        let worn = s.hero.below(if beset { 40 } else { 70 });
        if changes && (!crosses || worn) && shape::remake(g, Form::Lich).await? {
            return Ok(true);
        }
        let s = &g.state;
        // A xorn has its HP back one in twenty turns.
        let least = match s.hero.form {
            Some(Form::Xorn) => 0,
            Some(_) => 95,
            None => 70,
        };
        // A dragon that slew him waits for its own body.
        if beset && !hands {
            match brawl::out(g).await {
                Err(Halt::Stopped(_)) => {}
                fought => fought?,
            }
        } else if !beset && (!hands || s.hero.below(least)) {
            g.play(Request::search(20)).await?;
        }
        if g.state.hero.turn > turn {
            return Ok(true);
        }
        if !hands {
            g.keys("ms").await?;
            return Ok(true);
        }
    }
    let from = g.state.depth();
    let went = scout(g, 2 * COPIES, ACROSS, |g, t| Box::pin(cross_town(g, t))).await;
    let over = went.is_ok() && g.state.depth() < from;
    tracing::info!(over, ?went, form = ?g.state.hero.form, turns = g.state.hero.turn - turn, at = ?g.state.hero.at, foes = %g.state.about(), text = %g.state.progress().summary, "away from the stairs above");
    match went {
        Err(Halt::Stopped(_)) if !over => {
            g.state.gives_up(ACROSS, false);
            // Another turn has other dice.
            g.play(Request::search(1)).await?;
            Ok(true)
        }
        went => went.map(|_| true),
    }
}

/// A copy's way up the stairs and away from them. Some go as a xorn, through its walls.
async fn cross_town(g: &mut Game, t: &mut Trail) -> Result<(), Halt> {
    let here = g.state.hero.place;
    if g.copy {
        shifted(g, t.index).await?;
        let other = g.state.hero.form != Some(Form::Xorn) && g.state.remakes() > 1;
        if t.index % 4 == 1 && other {
            shape::turn(g, Form::Xorn).await?;
        }
    }
    g.keys("<").await?;
    if g.state.hero.place == here {
        return Err(Stop::Stuck("the stairs above".to_owned()).into());
    }
    t.apart = Some((g.state.hero.place, g.state.hero.at));
    walk_up(g, t).await
}

/// Goes back down the stairs of Orcus' town, where he is dead and it stands on them with no potion: of 165 sets of copies that began by them after
/// a first one five came away. From below each copy comes up anew ([`crosses`]). Says whether it went.
pub async fn backs_off(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let here = s.hero.place;
    let below = Place::new(here.branch, here.level + 1);
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let climbs = shown && s.ruleset.finds_gear && s.pack.relics().amulet && s.in_branch(Branch::Gehennom);
    let there = slain_at(s).is_some_and(|p| town(s).unwrap_or(p.level) == here.level);
    let on = s.level().and_then(|l| l.way(false)).is_some_and(|w| w.at == s.hero.at);
    let drinks = s.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed) > 0;
    let due = climbs && there && on && !drinks && s.hero.form != Some(Form::Tengu);
    if g.copy || !due || s.gave_up_at(ACROSS, below) {
        return Ok(false);
    }
    g.state.found.dares = true;
    let went = g.keys(">").await;
    g.state.found.dares = false;
    match went {
        Err(Halt::Refused(_) | Halt::Stopped(_)) => {}
        went => went?,
    }
    let back = g.state.hero.place == below;
    tracing::info!(back, form = ?g.state.hero.form, foes = %g.state.about(), text = %g.state.progress().summary, "back from Orcus' stairs");
    Ok(back)
}

/// Whether its last charge is the tengu that crosses the town of a dead Orcus, right above.
pub fn saves(s: &State) -> bool {
    s.remakes() == 1 && warps(s) && ghostly(s, above(s)) && open(s, None) && !s.hero.below(40)
}

/// Whether it has the power for a tengu's teleport at will (`teleport.c` `dotele`). The last one is for Orcus' town, once he is dead: heroes slew
/// him from below, and died among his ghosts on the sixty squares from there to the stairs up.
fn warps(s: &State) -> bool {
    s.energy() >= if beneath_orcus(s) { 2 * jump::WARP } else { jump::WARP }
}

/// A copy's `turns` as a tengu: it waits for each teleport, which takes it to the stairs up, and goes on so from the next level.
async fn hover(c: &mut Game, i: usize, turns: i64) -> Result<(), Halt> {
    let end = c.state.hero.turn + turns;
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
        if warps(s) {
            if jump::warp(c, up).await? {
                c.keys(":").await?;
            }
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
    s.ruleset.finds_gear && s.pack.relics().amulet && s.in_gehennom() && looms(s).is_some() && !told
}

/// Whether copies saw a lord of demons by the stairs that lead up from here.
fn lorded(s: &State) -> bool {
    s.found.lorded == Some((s.hero.place, true))
}

/// Whether it stands on the stairs up.
fn at_stairs(s: &State) -> bool {
    s.level().and_then(Level::up) == Some(s.hero.at)
}

/// The level above, where the hero knows the way up from it.
fn above(s: &State) -> Option<Place> {
    let place = Place::new(s.hero.place.branch, s.hero.place.level.checked_sub(1)?);
    s.dungeon.level(place).and_then(|l| l.up()).map(|_| place)
}

/// The level above, where a lord of demons may be: one that the hero knows the way up from, or one that may be Orcus' town. Of eight wins five came past
/// him in one go from below, and one that had fallen past his town and knew no stairs there never tried and took nine minutes.
pub fn looms(s: &State) -> Option<Place> {
    let place = Place::new(s.hero.place.branch, s.hero.place.level.checked_sub(1)?);
    let may = (TOWN..TOWN + 6).contains(&place.level) && town(s).is_none_or(|l| l == place.level);
    let lives = !s.kills.iter().any(|k| k.species == Species::ORCUS);
    above(s).or_else(|| (s.ruleset.finds_gear && s.in_gehennom() && may && lives).then_some(place))
}

/// Slays the lord of demons that is on the level right above, at `depth`, where the Wizard is to be woken: while one is about nobody else teleports there
/// (`teleport.c` `noteleport_level`), so that he comes to no hero. A Barbarian came up beside Yeenoghu 26 times on the way to him, and 54 of its 145
/// lives ended by that one. Once in a life, from the stairs below. Says whether it did something.
pub async fn unwards(g: &mut Game, depth: i16) -> Result<bool, Halt> {
    let here = g.state.hero.place;
    if g.state.found.lorded == Some((here, false)) || !warded(&g.state, depth) {
        return Ok(false);
    }
    slays(g).await
}

/// The same for whichever is up there. Says whether it did something.
pub async fn slays(g: &mut Game) -> Result<bool, Halt> {
    let here = g.state.hero.place;
    if g.state.found.lorded == Some((here, false)) {
        return Ok(false);
    }
    g.state.found.lorded = Some((here, true));
    let went = through(g).await?;
    if !went {
        g.state.found.lorded = Some((here, false));
    }
    Ok(went)
}

/// Forgets what came of that on this level.
pub fn forgets_lord(s: &mut State) {
    s.found.lorded = None;
    s.clears_dud(PAST);
}

/// Whether the hero saw one that is hostile and lives on the level right above it, at `depth`.
pub fn warded(s: &State, depth: i16) -> bool {
    let above = Place::new(s.hero.place.branch, s.hero.place.level.saturating_sub(1));
    let there = |l: &Sighting| LORDS.contains(&l.species) && l.at.place == above && !l.peaceful;
    let lives = |l: &Sighting| s.killed(l.species).is_none();
    s.dungeon.depth(above) == depth && s.alters() && s.sighted.iter().any(|l| there(l) && lives(l))
}

/// Over a demon lord's level at one go, from the calm of the one below: he is beside whoever holds the Amulet in a turn or two, and heroes that
/// went on up there as the best of their copies were dead beside Orcus in 900 lines. Says whether it is past him, or on its way to the stairs.
pub async fn through(g: &mut Game) -> Result<bool, Halt> {
    const SETS: usize = 8;
    const EACH: usize = 64;
    /// The sets of a hero that has yet to get the Amulet.
    const FIRST: usize = 4;
    /// How many more sets it may look on for a better one.
    const KEPT: usize = 2;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let due = lorded(s);
    let (Some(up), Some(above)) = (s.level().and_then(Level::up), looms(s)) else {
        return Ok(false);
    };
    if g.copy || !shown || !due {
        return Ok(false);
    }
    // Every copy of all those sets died of it a life ago, and this one has no more to try it with.
    if s.is_dud(PAST) {
        g.state.found.lorded = Some((s.hero.place, false));
        return Ok(false);
    }
    let turn = s.hero.turn;
    if s.hero.at != up {
        return match hurry(g, up).await {
            Err(Halt::Stopped(_)) => Ok(g.state.hero.turn > turn),
            went => went.map(|_| true),
        };
    }
    if s.hero.form.is_some() && s.hero.below(95) && !s.pressed(4) {
        g.play(Request::search(20)).await?;
        return Ok(g.state.hero.turn > turn);
    }
    let here = s.hero.place;
    // On its way to the Wizard it wants him dead, and nothing further up.
    let climbs = s.pack.relics().amulet;
    // Before the ritual he is worth neither its last charge nor more than a minute.
    let errand = s.found.stale.errand.begun.filter(|_| s.found.stale.errand.on());
    let had = s.pack.charges(Kind::WAN_POLYMORPH);
    let suit = s.pack.armor(Slot::Suit).is_some();
    let (over, mut lost) = (g.state.dungeon.depth(above), BTreeMap::new());
    let mut whys: BTreeMap<String, u32> = BTreeMap::new();
    let mut judge = |t: &Tried<()>| {
        let s = &t.state;
        if climbs && t.out.is_ok() && !t.died() && s.depth() < over && s.pack.relics().amulet {
            let bodies = i64::from(s.remakes()) + 4 * i64::from(s.fills());
            // With its last charge gone a dragon is one for some 750 turns, and the lairs above have walls that it does not get through.
            let bound = if s.hero.form == Some(Form::Dragon) && !s.alters() {
                100
            } else {
                0
            };
            return Verdict::Worth(400 + i64::from(s.hero.hp) + 40 * bodies - bound);
        }
        let slain = s.kills.iter().any(|k| LORDS.contains(&k.species) && k.turn > turn);
        let hale = s.hero.hp > 30 || s.hero.form == Some(Form::Cockatrice) && s.hero.own_hp().0 > 30;
        let there = s.hero.place == here || !climbs && s.hero.place == above;
        let back = there && hale && (s.pack.relics().amulet || !climbs);
        let left = s.pack.charges(Kind::WAN_POLYMORPH) > 0 || had == 0 || s.charges();
        let back = back && (errand.is_none() || left);
        if t.out.is_ok() && !t.died() && slain && back {
            // Whoever stood beside it up there came down with it.
            let crowd = s.foes_in(4).count() as i64 + 9 * i64::from(hunted(s));
            // A dragon keeps its body, which has no hands for a wand and is slow, and those by his stairs had it in some turns. A cockatrice is
            // soon itself again.
            let hp = match s.hero.form {
                // It bursts the suit that it wears too, which the hero wants for all that is ahead before the ritual.
                Some(Form::Dragon) => s.hero.hp / 2 - if suit && errand.is_some() { 100 } else { 0 },
                Some(Form::Cockatrice) => s.hero.own_hp().0,
                _ => s.hero.hp,
            };
            // Those who stayed in the town were dead within a second or two of it.
            let stays = if s.hero.place == here { 0 } else { 200 };
            return Verdict::Worth(i64::from(hp) - 30 * crowd - stays);
        }
        let far = s.level().and_then(Level::up).map_or(99, |u| u.dist(s.hero.at));
        let end = format!(
            "{} slain {slain} depth {} {} off",
            t.index % 8,
            s.depth(),
            far / 10 * 10
        );
        *lost.entry(end).or_insert(0u32) += 1;
        if s.hero.place == here {
            let said = s.view.messages.last().map_or("", String::as_str);
            let why = format!("{:?} {:?} {:?} {said}", s.hero.form, s.hero.load, t.out);
            *whys.entry(why.chars().take(110).collect()).or_default() += 1;
        }
        Verdict::Never
    };
    let (mut best, mut since) = (None, 0);
    for n in 0..if errand.is_some() { FIRST } else { SETS } {
        if errand.is_some_and(|begun| g.past(begun, orcus::LONG)) {
            break;
        }
        let set = g.copies_from(n * EACH, EACH, PAST, move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                c.state.found.lorded = Some((here, false));
                // Whoever strikes a cockatrice turns to stone on it, and he does so each turn.
                // A cockatrice carries 20, and nobody climbs with half as much again as it can carry (`do.c` `doup`), so it becomes one up there: 206 of 256
                // copies of a Caveman with the Amulet stood below, overloaded. The ring by itself takes too long beside him, so with that the change comes
                // first. Before the ritual the last charge is kept.
                let kept = u32::from(!climbs);
                let ring = c.state.morphs() && c.state.pack.charges(Kind::WAN_POLYMORPH) <= kept;
                let stony = !ring && (i % 4 == 3 || climbs && i % 8 > 4);
                // An empty wand has one more in it, one time in 121 (`zap.c` `zappable`), and down here there is time to look for it.
                const WRESTS: usize = 30;
                let empty = !c.state.alters();
                // The ring by itself changes one copy in a hundred a turn, and here there is time for that too.
                const WEARS: u8 = 40;
                if ring && !c.state.pressed(1) {
                    c.state.found.waits = WEARS;
                }
                match i % 4 {
                    _ if empty && !c.state.pressed(1) => {
                        shape::strain(c, Form::Dragon, WRESTS).await?;
                    }
                    _ if stony => {}
                    _ if ring && !climbs => _ = shape::burst(c, Form::Dragon).await?,
                    0 => _ = shape::burst(c, Form::Dragon).await?,
                    // He stumbles about for some fifty turns after one gaze, and so do those about him.
                    2 if i % 8 == 2 && c.state.remakes() > if climbs { 1 } else { 3 } => {
                        _ = shape::burst(c, Form::Hulk).await?;
                    }
                    2 if climbs => _ = shape::turn(c, Form::Vampire).await?,
                    _ => {}
                }
                c.state.found.waits = 0;
                regains(c, up).await?;
                c.keys("<").await?;
                let downs = if c.state.hero.place == here {
                    Vec::new()
                } else {
                    landed(&c.state)
                };
                if c.state.hero.form == Some(Form::Hulk) {
                    shape::gaze(c).await?;
                    shape::burst(c, Form::Vampire).await?;
                }
                if stony && c.state.hero.place != here {
                    shape::burst(c, Form::Cockatrice).await?;
                }
                let stony = stony && c.state.hero.form == Some(Form::Cockatrice);
                if !climbs || i % 4 < 2 || stony || c.state.hero.form == Some(Form::Dragon) {
                    if stony {
                        sit(c).await?;
                    } else {
                        slay(c).await?;
                    }
                    // With him gone it can teleport up there, once it has hands again. What else is by the stairs is left for that.
                    c.state.found.dares = true;
                    // Where he fell some wait for the end of that body, and flit on as a tengu.
                    if climbs && stony && i % 16 > 10 && c.state.alters() {
                        for _ in 0..12 {
                            if c.state.hero.form.is_none() {
                                break;
                            }
                            c.keys("ms").await?;
                        }
                        if c.state.hero.form.is_none() && jump::light(c, true).await? {
                            return hover(c, i, 12).await;
                        }
                    }
                    // The hero goes on over his town from below, whole. Of 11,264 copies that slew him as a dragon and went on at once 26 came over it, and of
                    // 1,222 that were to go straight back down 298 were there as good as new. Two heroes' maps had more than one way down by those stairs, and
                    // of 5,731 such copies of theirs one came back: they went by the first on the map.
                    for down in downs {
                        if down.dist(c.state.hero.at) > 2 {
                            continue;
                        }
                        if down != c.state.hero.at {
                            _ = regains(c, down).await;
                        }
                        c.keys(">").await?;
                        if c.state.hero.place == here {
                            return Ok(());
                        }
                    }
                    if !climbs {
                        return Ok(());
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
    } else {
        g.state.notes_dud(PAST);
    }
    // It goes on as it does on any other level.
    if g.state.hero.place == here {
        g.state.found.lorded = Some((here, false));
    }
    tracing::info!(went, ?copy, ?whys, ?lost, text = %g.state.progress().summary, "past a demon lord");
    Ok(went)
}

/// Where the stairs down may be by which it came up, the likeliest first. Where somebody stood on them it may be put beside them (`do.c` `u_collide_m`), and
/// its map then has them where it stands: three of the five copies that slew Orcus for an Archeologist stayed in his town so, a square from the stairs,
/// and were dead in a second.
fn landed(s: &State) -> Vec<Square> {
    /// Those of his town are on one of these (`orcus.lua`).
    const TOWNS: [Square; 4] = [
        Square::new(14, 4),
        Square::new(14, 18),
        Square::new(66, 4),
        Square::new(66, 18),
    ];
    let at = s.hero.at;
    let mut known: Vec<Square> = s
        .level()
        .into_iter()
        .flat_map(|l| l.stairs.iter())
        .filter(|w| !w.up)
        .map(|w| w.at)
        .collect();
    known.sort_by_key(|q| q.dist(at));
    let mut all: Vec<Square> = TOWNS.into_iter().chain(known).filter(|q| q.dist(at) <= 1).collect();
    all.push(at);
    all.dedup();
    all
}

/// A copy's way to a stair near by, mostly back to the one up. In a body that cannot write it steps about for dice of its own, and by the ring it waits where a tengu's flesh
/// takes it away: of 256 copies of a Barbarian all were told that they can't go up there.
async fn regains(c: &mut Game, to: Square) -> Result<(), Halt> {
    const MOVES: u16 = 30;
    let here = c.state.hero.place;
    for idle in 0..MOVES {
        if c.state.hero.at == to || c.state.hero.place != here {
            break;
        }
        let way = c.state.way(&[]);
        advance(c, to, way, idle).await?;
    }
    Ok(())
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
    let far = way_up(s, t.index).is_some_and(|up| left(s, up) > FAR || !open(s, s.hero.form));
    let wand = letter(s, |i| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0);
    // No way but this leads to some stairs.
    let shut = !open(s, s.hero.form);
    let due = shut || s.pressed(2) || s.hero.below(60);
    let most = if due {
        1 + t.index % 3
    } else {
        usize::from(t.index % 4 == 3)
    };
    let able = !hunted(s) && s.hero.form.is_none_or(Form::hands) && !s.barred.contains(&s.hero.place);
    let Some(wand) = wand.filter(|_| far && able && *hops < most) else {
        return Ok(false);
    };
    *hops += 1;
    // Most copies come to other dice some moves later, and 60 of 64 came down on the same square.
    if *hops == 1 && t.index % 32 >= 8 {
        shifted(g, t.index).await?;
    }
    g.keys(format!("z{wand}.")).await?;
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

/// One move to the stairs up, or up them, or in search of them.
pub async fn by_stairs(g: &mut Game, t: &Trail) -> Result<(), Halt> {
    let up = way_up(&g.state, t.index);
    if up == Some(g.state.hero.at) {
        g.keys("<").await?;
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
        return g.play(Request::search(5)).await;
    };
    if hop(g).await? {
        return Ok(());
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
    let Err(halt) = advance(g, up, way, t.idle).await else {
        return Ok(());
    };
    if !matches!(halt, Halt::Stopped(Stop::NoWay(_))) {
        return Err(halt);
    }
    // Rivers of lava cross the mazes, and water lies round some stairs. A hero that floats takes the stairs as well.
    if t.idle < 2 && !g.state.hero.floats() && g.state.pack.ring(Kind::RIN_LEVITATION) {
        // One that has its bodies by two rings takes one of them off for this, not both.
        let both = [Kind::RIN_LEVITATION, Kind::RIN_FREE_ACTION];
        let wanted = if g.state.morphs() { &both[..1] } else { &both[..] };
        return rings(g, wanted).await;
    }
    let saves = g.state.ruleset.finds_gear && keeps_potion(&g.state);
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
    let Some(wand) = wand.filter(|_| !s.barred.contains(&s.hero.place) && !near(s) && s.underfoot() != Terrain::Stairs)
    else {
        return Ok(false);
    };
    if !s.pack.ring(Kind::RIN_TELEPORT_CONTROL) {
        return Ok(false);
    }
    if !s.pack.wearing(Kind::RIN_TELEPORT_CONTROL) {
        let both = [Kind::RIN_TELEPORT_CONTROL, Kind::RIN_FREE_ACTION];
        let wanted = if s.morphs() { &both[..1] } else { &both[..] };
        rings(g, wanted).await?;
    }
    g.keys(format!("z{wand}.")).await?;
    // The cursor starts from the hero, and `<` moves it to the stairs up.
    g.answer("Where do you want to be teleported", "@<.").await?;
    Ok(true)
}
