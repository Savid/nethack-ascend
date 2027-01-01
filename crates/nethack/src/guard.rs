//! What the rules never let a game be told: keys that kill the hero, or cost the line what it cannot get back.

pub mod keys;

use std::fmt;

use serde::Deserialize;

use keys::{Aim, Command, Verb, commands};

use crate::conduct::Conduct;
use crate::data::role::Race;
use crate::data::{Class, Kind as K, Slot, Species};
use crate::geom::{Branch, Dir, Place, Square};
use crate::kit::{AC, Phase};
use crate::legs::climb;
use crate::legs::stock::asked;
use crate::map::{Door, Level, Terrain};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::push;
use crate::state::foes::RAY;
use crate::state::{Alignment, Artifact, Bless, Deed, Form, Item, Prop, State, Worn};
use crate::text::{Conditions, Hunger, Load};

/// Why a request is not sent. Its text says so in the log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoKeys,
    NoSuchItem(char),
    LeavesTheDungeon,
    OfferInGehennom,
    OfferElsewhere,
    OffersItsOwnRace,
    EatsItsOwnRace(Species),
    Chokes,
    StrikesPriest,
    StrikesOwnUnicorn,
    StrikesFriend(String),
    StrikesLastWizard,
    TouchesSlime,
    TouchesCockatrice,
    WaitsNearWizard,
    WaitsOnThePlanes,
    WaitsNearRider,
    WaitsNearThief,
    RestsHurt,
    SuitOff,
    FreeActionOff,
    LiftOff(Terrain),
    LastLifeSavingOff,
    HealingKept {
        hp: i32,
        most: i32,
    },
    RiseKept,
    PrayerUnheard,
    QuestWallsHold,
    FireBurnsPack,
    FireWandKept,
    DeathWandKept,
    DeathProof(Dir),
    EmptyWand(String),
    BreaksWand(String),
    StrayWand,
    UncursesJumps,
    JumpsUncontrolled,
    RelicEarly(String),
    BagExplodes(String),
    Keeps(String),
    HardFloor,
    ElberethInGehennom,
    SitsAtVlads,
    Begs,
    DownHurt,
    DownWithAmulet,
    /// Up out of the Sanctum with the Amulet still in it.
    UpWithoutAmulet,
    /// Up a stair where the mysterious force may throw the Amulet's holder back down.
    ForceAbove,
    /// Levitation off on the climb.
    FloatKept,
    Unstocked {
        short: String,
    },
    Unready(&'static str),
    /// A copy may not try for a wish, nor be the first on a level ([`fishes`]).
    Fishes,
}

impl Refusal {
    /// Whether it is a risk a copy may take, since what comes of it is seen before the game plays it.
    pub fn borne_by_copies(&self) -> bool {
        use Refusal::*;
        matches!(self, FloatKept | ForceAbove | LastLifeSavingOff)
    }
}

impl State {
    /// The deepest Dlvl a line stocks up on. Each new one has a throne in most sets of copies, and a hero that is up to it
    /// goes on down to the last before Medusa's for them. One of 128 HP and AC -18 fell to a court on Dlvl 22; until it is
    /// stronger than that the stack buys what it lacks.
    pub fn first_levels(&self) -> i16 {
        let hardy = self.equipped() && self.hero.own_hp().1 >= 180 && (self.hero.ac <= AC + 4 || self.armor_topped());
        // She waits on Dlvl 21 at the highest.
        let medusa = self.dungeon.special("medusa").map_or(21, |p| self.dungeon.depth(p));
        if hardy { medusa - 1 } else { 10 }
    }
}

/// Why `request` is not sent in the game as `s` knows it.
pub fn refuse(s: &State, request: &Request) -> Option<Refusal> {
    match request {
        Request::Send { keys, repeat, .. } => {
            if keys::decode(keys).is_empty() && repeat.is_none() {
                return Some(Refusal::NoKeys);
            }
            let first = repeat.iter().flat_map(|r| commands(s, &r.keys));
            let mut at = s.hero.at;
            let mut asked = Vec::new();
            for c in first.chain(commands(s, keys)) {
                asked.extend(command(s, at, &c));
                if let Command::Step { dir, .. } = c {
                    at = at.step(dir, 1).filter(|to| s.monster_at(*to).is_none()).unwrap_or(at);
                }
            }
            asked.into_iter().next()
        }
        Request::Rest { .. } => rests(s),
        Request::Fight { direction, .. } => command(s, s.hero.at, &Command::Fight(*direction)),
        Request::Steps { keys, .. } => command(
            s,
            s.hero.at,
            &Command::Step {
                dir: *keys.first()?,
                careful: false,
            },
        )
        .filter(|_| keys.len() == 1),
        Request::Look | Request::Go { .. } | Request::Explore { .. } => None,
    }
}

/// Whether a copy that plays `request` fishes: tries for a wish, by a fountain, a throne, a smoky potion or the words of one, or
/// comes `to` a level that its game has not made yet, where each copy finds another. No ruleset without
/// [`wish_fishing`](crate::ruleset::Ruleset::wish_fishing) lets one, whatever leg it plays: [`Game::step`](crate::play::Game)
/// asks this of all that a copy sends, before and after. From the ritual on copies may be the first on a level ([`leads`]).
pub fn fishes(s: &State, request: &str, to: Place) -> bool {
    #[derive(Deserialize)]
    struct Typed {
        #[serde(default)]
        keys: String,
        repeat: Option<Box<Typed>>,
    }
    // Even an Escape uses the wish up.
    if asked(s) {
        return true;
    }
    let new = to != s.hero.place && s.dungeon.level(to).is_none() && !leads(s, to.branch);
    let typed = serde_json::from_str::<Typed>(request)
        .ok()
        .filter(|t| !t.keys.is_empty());
    let all = typed.iter().flat_map(|t| t.repeat.as_deref().into_iter().chain([t]));
    let mut walked = false;
    let asks = |what: &str| s.view.prompt.as_deref().is_some_and(|p| p.contains(what));
    let on = |what: Terrain| s.underfoot() == what;
    let castle = |l: char| s.granter().is_some_and(|w| w.letter == Some(l));
    let grants = |l: char| castle(l) || s.pack.letter(l).is_some_and(|i| s.stray(i));
    // Its last wish comes 1 time in 121 and turns the wand to dust. As it pays out once, copies may zap for that one, and for no other: the
    // game alone zaps while it has a charge.
    let lasts = |l: char| castle(l) && s.found.bridge.dry;
    let gambles = |c: Command| match c {
        Command::Step { .. } => {
            walked = true;
            false
        }
        Command::Sip => on(Terrain::Fountain),
        Command::Sit => walked || on(Terrain::Throne) || s.in_branch(Branch::Vlad),
        // A letter the pack does not have answers a fountain that it walked to.
        Command::Use {
            verb: Verb::Drink,
            item: Some(l),
            ..
        } => s.pack.letter(l).is_none_or(Item::smoky),
        Command::Use {
            verb: Verb::Zap,
            item: Some(l),
            ..
        } => grants(l) && !lasts(l),
        Command::Use {
            verb: Verb::Apply,
            item: Some(l),
            ..
        } => grants(l),
        Command::Answer(text) => asks("rink from the fountain") && text.starts_with('y'),
        _ => false,
    };
    new || all.flat_map(|t| commands(s, &t.keys)).any(gambles)
}

/// Whether copies may be the first on a level of that branch, and the game go on as the best of them: from the ritual on, in Gehennom and on the
/// Planes. In the Dungeon, where shops and a magic lamp may be, the hero stays the first.
pub fn leads(s: &State, to: Branch) -> bool {
    s.ruleset.finds_gear && s.invoked() && matches!(to, Branch::Gehennom | Branch::Planes)
}

/// Whether a step that ended the game had taken the hero off its level first, where nothing it showed says so. To drop a copy for that
/// is to know what waits below.
pub fn left_first(before: &State, request: &str, after: &State) -> bool {
    const FALLS: [&str; 4] = ["fall through", "through the floor", "trap door", "through the ceiling"];
    let told = after.view.messages.iter().any(|m| FALLS.iter().any(|f| m.contains(f)));
    let keys = serde_json::from_str::<serde_json::Value>(request).ok();
    let keys = keys.as_ref().and_then(|r| r["keys"].as_str()).unwrap_or_default();
    told || before.underfoot() == Terrain::Stairs
        && commands(before, keys)
            .iter()
            .any(|c| matches!(c, Command::Up | Command::Down))
}

/// Why the rules' own ideas are not let stand still. A leg may: it waits a turn or two for other dice, and judges the wait in copies.
pub fn idles(s: &State, request: &Request) -> Option<Refusal> {
    if !matches!(request, Request::Rest { .. }) {
        return None;
    }
    // One asleep is no foe. A leg rests until something is near, and fights it.
    let thief = s.foes().any(Monster::steals);
    waits(s).or_else(|| thief.then_some(Refusal::WaitsNearThief))
}

fn command(s: &State, at: Square, c: &Command) -> Option<Refusal> {
    let beside = |dir: Dir| at.step(dir, 1).and_then(|to| s.monster_at(to));
    match c {
        Command::Step { dir, careful: false } => {
            let m = beside(*dir)?;
            if m.hostile() { strikes(s, m, true) } else { None }
        }
        Command::Fight(dir) | Command::Kick(dir) => strikes(s, beside(*dir)?, true),
        Command::Up => climbs(s),
        Command::Down => {
            let stairs = s.level()?.stairs.iter().find(|x| x.at == at && !x.up)?;
            let Place { branch, level } = s.hero.place;
            descends(s, stairs.to.unwrap_or(Place::new(branch, level + 1)))
        }
        Command::Use { verb, item, aim } => uses(s, *verb, *item, *aim),
        Command::Offer { item } => offers(s, item.and_then(|l| s.pack.letter(l))),
        Command::Engrave(text) if text.contains("Elbereth") && s.in_gehennom() => Some(Refusal::ElberethInGehennom),
        Command::Pray if !prayer_heard(s) => Some(Refusal::PrayerUnheard),
        // Vlad's throne grants its one wish for certain, sooner or later (`sit.c`). Any other gives one to few, and vanishes.
        Command::Sit | Command::Sip if begs(s) => Some(Refusal::Begs),
        Command::Sit if s.in_branch(Branch::Vlad) && !(s.ruleset.finds_gear && s.pack.relics().candelabrum) => {
            Some(Refusal::SitsAtVlads)
        }
        Command::Answer(text) => answers(s, text),
        _ => None,
    }
}

/// Whether a hero that finds its gear stands on what it asks for no wish: a fountain, or a throne that is not Vlad's.
fn begs(s: &State) -> bool {
    let throne = s.underfoot() == Terrain::Throne && !s.in_branch(Branch::Vlad);
    s.ruleset.finds_gear && (throne || s.underfoot() == Terrain::Fountain)
}

/// A blow at `m`: with the hand or what it wields when `close`, else by a ray, a missile or a thrown thing.
pub fn strikes(s: &State, m: &Monster, close: bool) -> Option<Refusal> {
    let r = s.pack.relics();
    if m.is(&[Species::HIGH_CLERIC, Species::ALIGNED_CLERIC]) && !m.hostile() {
        return Some(Refusal::StrikesPriest);
    }
    if s.own_unicorn(m) {
        return Some(Refusal::StrikesOwnUnicorn);
    }
    if !m.hostile() && !s.robs(m) {
        return Some(Refusal::StrikesFriend(m.name.clone()));
    }
    // With the only one dead, the next harassment makes a new one awake beside whoever holds the Book or the Amulet.
    let last = s.killed(Species::WIZARD_OF_YENDOR).is_some() && !s.in_branch(Branch::Planes);
    if m.is(&[Species::WIZARD_OF_YENDOR]) && last && (r.book || r.amulet) && s.pack.charges(K::WAN_TELEPORTATION) > 0 {
        return Some(Refusal::StrikesLastWizard);
    }
    if close && m.is(&[Species::GREEN_SLIME]) && !slime_cure(s) {
        return Some(Refusal::TouchesSlime);
    }
    let bare = s.pack.wielded().is_none() && s.pack.armor(Slot::Gloves).is_none();
    (close && m.stones() && bare).then_some(Refusal::TouchesCockatrice)
}

pub fn slime_cure(s: &State) -> bool {
    s.pack.charges(K::WAN_FIRE) > 0 || s.pack.holds(K::SCR_FIRE) || prayer_heard(s)
}

/// Whether a prayer would be answered: no god hears one from Gehennom, and one too soon angers it. On the Planes one is: it
/// saved four of the wins there, from HP 6 to 32.
pub fn prayer_heard(s: &State) -> bool {
    !s.swore(Conduct::Atheist) && !s.in_gehennom() && !s.hero.favor.angry && s.luck() >= 0 && s.hero.favor.most() <= 200
}

/// A turn spent where the hero stands.
fn waits(s: &State) -> Option<Refusal> {
    let wizard = |r: u8| {
        s.view
            .monsters
            .iter()
            .any(|m| m.is(&[Species::WIZARD_OF_YENDOR]) && m.at.dist(s.hero.at) <= r)
    };
    let astral = s.at_special("astral");
    let rider = s.view.monsters.iter().any(|m| m.rider() && m.at.dist(s.hero.at) <= 2);
    match () {
        _ if !s.pack.relics().amulet => None,
        _ if wizard(3) => Some(Refusal::WaitsNearWizard),
        _ if astral && rider => Some(Refusal::WaitsNearRider),
        _ if s.in_branch(Branch::Planes) && !astral => Some(Refusal::WaitsOnThePlanes),
        _ => None,
    }
}

/// A rest of many turns.
fn rests(s: &State) -> Option<Refusal> {
    let holds_off = s.view.here.as_deref().is_some_and(|h| h.contains("Elbereth")) && !s.in_gehennom();
    let safe = holds_off && !s.foes_in(3).any(Monster::defies_elbereth);
    (!safe && s.hero.below(50) && s.pressed(3)).then_some(Refusal::RestsHurt)
}

fn climbs(s: &State) -> Option<Refusal> {
    let Place { branch, level } = s.hero.place;
    let amulet = s.pack.relics().amulet;
    let lowest = || s.dungeon.bottom(Branch::Gehennom).map(|p| p.level);
    match branch {
        Branch::Doom if level == 1 && !amulet => Some(Refusal::LeavesTheDungeon),
        // Hurt, the hero may rest above.
        Branch::Gehennom if lowest() == Some(level) && !amulet && !s.hero.below(50) && !s.sallies() => {
            Some(Refusal::UpWithoutAmulet)
        }
        // From above the Valley one in found gear is sent back to a save: a Rogue fled up there 14 times in 5 minutes.
        Branch::Gehennom if level == 1 && s.ruleset.finds_gear && !amulet => Some(Refusal::UpWithoutAmulet),
        // The force acts above the four lowest levels (`do.c`).
        Branch::Gehennom if lowest().is_some_and(|l| level + 3 < l) && amulet => Some(Refusal::ForceAbove),
        _ => None,
    }
}

/// Whether the hero is too hurt to land among what it has not seen. Down is also the way off a square that is killing it, but
/// not with all three relics in Gehennom: two lines that went on down so at a third of their HP were lost. One that finds its gear has no potions to
/// drink there first. Heroes stood on the stairs down from the Wizard's level with foes about them, and fought till they were dead.
pub fn hurt_down(s: &State) -> bool {
    let relics = s.pack.relics().invoke() && s.in_gehennom() && !s.invoked() && !s.ruleset.finds_gear;
    // At Medusa's one that finds its gear has no rest to come: what flies, spits and swims there wore it down between two digs.
    let isle = s.level().is_some_and(|l| l.isles());
    // Nor has it in Gehennom while something strikes it that it may not see: a Knight stood there with a wand to dig with.
    let struck = s.in_gehennom() && s.hero.struck.is_some_and(|t| s.hero.turn <= t + 20);
    let restless = s.ruleset.finds_gear && (isle || struck);
    s.hero.below(50) && (relics || !s.pressed(3) && !restless)
}

/// A way down to `into`, whatever makes it.
pub fn descends(s: &State, into: Place) -> Option<Refusal> {
    let depth = s.dungeon.depth(into);
    if depth <= s.depth() {
        return None;
    }
    // Sokoban and Vlad's Tower are no way out.
    let aside = matches!(s.hero.place.branch, Branch::Planes | Branch::Sokoban | Branch::Vlad);
    if s.pack.relics().amulet && !aside && !s.found.dares {
        return Some(Refusal::DownWithAmulet);
    }
    if hurt_down(s) {
        return Some(Refusal::DownHurt);
    }
    // Down is still the way off a level that is killing it.
    let beset = s.hurt() && s.pressed(3);
    if s.phase() == Phase::Stock && depth > s.first_levels() && !s.stocked() && !beset {
        let short = s
            .short()
            .map(|w| w.wish.to_string())
            .take(4)
            .collect::<Vec<_>>()
            .join(", ");
        return Some(Refusal::Unstocked { short });
    }
    // Once there it goes on without them: a Healer lost her cloak, and all forks of her line stood at the top of Vlad's Tower. And
    // all three are armor.
    if into.branch != Branch::Gehennom || s.hero.did(Deed::Gehennom) || s.swore(Conduct::Nudist) {
        return None;
    }
    let lacks = [
        (!s.has(Prop::MagicResistance), "magic resistance worn"),
        (!s.has(Prop::Reflection), "reflection worn"),
        (s.hero.ac > AC + 4, "AC -24 or better"),
    ];
    lacks.into_iter().find(|l| l.0).map(|l| Refusal::Unready(l.1))
}

fn uses(s: &State, verb: Verb, letter: Option<char>, aim: Option<Aim>) -> Option<Refusal> {
    let letter = letter?;
    // `-` is the hands, `*` and `?` a list, `$` gold.
    if !letter.is_ascii_alphabetic() {
        return None;
    }
    let Some(i) = s.pack.letter(letter) else {
        // A letter at a floor question answers it: "There is a corpse here; eat it?"
        let floor = verb == Verb::Eat && matches!(letter, 'y' | 'n');
        return if floor && letter == 'y' {
            eats(s, None)
        } else {
            (!floor && !s.pack.items.is_empty()).then_some(Refusal::NoSuchItem(letter))
        };
    };
    match verb {
        Verb::Eat => eats(s, Some(i)),
        Verb::Drink => drinks(s, i),
        Verb::Read => reads(s, i),
        Verb::Zap => zaps(s, i, aim),
        Verb::Apply => applies(s, i, aim),
        Verb::Remove | Verb::TakeOff => takes_off(s, i),
        Verb::Drop | Verb::Throw | Verb::Quiver => parts_with(s, i, verb, aim),
        Verb::Stash => stashes(i),
        Verb::PutOn | Verb::Wear | Verb::Wield => None,
    }
}

fn eats(s: &State, i: Option<&Item>) -> Option<Refusal> {
    // The game itself refuses what is no food.
    if i.is_some_and(|i| i.kind.class() != Class::Food) {
        return None;
    }
    if s.hero.hunger == Hunger::Satiated && !s.hero.is(Conditions::STONING) {
        return Some(Refusal::Chokes);
    }
    let here = s.view.here.as_deref().or(s.view.prompt.as_deref()).unwrap_or_default();
    let of = match i {
        Some(i) if i.kind == K::CORPSE && kept(s, i) => return Some(Refusal::Keeps(i.name.clone())),
        Some(i) if i.kind == K::CORPSE => i.of,
        Some(_) => None,
        None => corpse(here),
    };
    // Orcs eat each other.
    let kin = |c: &Species| s.hero.race != Race::Orc && s.hero.race.owns(*c);
    of.filter(|c| kin(c) || c.is("M2_WERE")).map(Refusal::EatsItsOwnRace)
}

/// The species of the corpse `words` name: "You see here a partly eaten wolf corpse."
fn corpse(words: &str) -> Option<Species> {
    let before: Vec<&str> = words.split(" corpse").next()?.split(' ').collect();
    // The longest name that ends there.
    (0..before.len()).find_map(|n| Species::named(&before[n..].join(" ")))
}

fn drinks(s: &State, i: &Item) -> Option<Refusal> {
    let h = &s.hero;
    // A djinni's wish is worth its potion, and the Sanctum asks more HP than a hero has by then.
    let loops = i.djinni();
    let raises = s.raises() && !s.in_gehennom();
    let sick = h.is(Conditions::SICK) && s.horn().is_none();
    let climbing = s.pack.relics().amulet;
    let low = h.below(if climbing { 67 } else { 50 }) || s.hurt() || hurt_down(s);
    // The Plane of Water turns what is left of them to water.
    let due = low || sick || loops || raises || s.at_special("water");
    // Cursed, it lifts the hero a level and teaches nothing: the climb needs one a level.
    if i.is(K::POT_GAIN_LEVEL, Bless::Cursed) && !climbing {
        return Some(Refusal::RiseKept);
    }
    (i.kind == K::POT_FULL_HEALING && !due).then_some(Refusal::HealingKept {
        hp: h.hp,
        most: h.hp_max,
    })
}

fn reads(s: &State, i: &Item) -> Option<Refusal> {
    let slimed = s.hero.is(Conditions::SLIMED);
    match i.kind {
        // The blast burns the open pack and the armor worn, whatever the hero resists.
        K::SCR_FIRE if !slimed => Some(Refusal::FireBurnsPack),
        // Blessed, it reaches the whole open pack, and an uncursed scroll of teleportation leaves no level. But there is no ritual with a cursed relic:
        // for one such leap a Priest's copies made the scroll that freed his Candelabrum 1,781 times in five minutes, and none might read it.
        K::SCR_REMOVE_CURSE if i.bless == Bless::Blessed && !s.invoked() && s.cursed_relics() == 0 => {
            let jumps = s.pack.items.iter().any(|p| p.is(K::SCR_TELEPORTATION, Bless::Cursed));
            jumps.then_some(Refusal::UncursesJumps)
        }
        K::SCR_TELEPORTATION if i.cursed() => {
            // A tengu says where it goes.
            let steers = s.has(Prop::TeleportControl) || s.hero.form == Some(Form::Tengu);
            let steered = steers && !s.hero.is(Conditions::ASTRAY);
            // Anywhere else may be better than here, as past the hard floor of the Quest's third level, but not out of Gehennom: a Ranger with
            // the Bell threw herself out of the Valley 9 times.
            let quest = s.in_branch(Branch::Quest) && s.hero.place.level > 1;
            let better = s.hurt() && !(s.ruleset.finds_gear && s.in_gehennom())
                || s.ruleset.finds_gear && (s.strands() || quest || s.found.dares);
            (!steered && !better).then_some(Refusal::JumpsUncontrolled)
        }
        K::SPE_BOOK_OF_THE_DEAD if !vibrates(s) => Some(Refusal::RelicEarly(i.name.clone())),
        _ => None,
    }
}

/// Whether the hero stands where the invocation is made.
pub fn vibrates(s: &State) -> bool {
    use crate::map::TrapKind::VibratingSquare;
    s.level()
        .is_some_and(|l| l.trap_of(VibratingSquare).is_some_and(|t| t.at == s.hero.at))
}

fn zaps(s: &State, i: &Item, aim: Option<Aim>) -> Option<Refusal> {
    let foe = |d: Dir| s.in_line(d, RAY).0;
    // Its cure for sliming, and what the high priest and the Wizard on Earth are met with, but for a hero about to die.
    let last = |kind: K, keep: u32| s.pack.charges(kind) <= keep && !s.hero.below(20);
    let down = matches!(aim, Some(Aim::Down));
    match (i.kind, aim) {
        (K::WAN_WISHING, _) if s.ruleset.finds_gear && s.stray(i) => Some(Refusal::StrayWand),
        (K::WAN_WISHING, _) => None,
        // One that nobody has named is known by its chest: a Wizard was refused the zaps that wrest its last wish 864 times.
        _ if i.kind.is_unknown() && s.granter().is_some_and(|w| w.id == i.id) => None,
        // The Castle's bridge is worth the turns it takes to wrest one more from these, and so is the way out of a maze's closed part.
        (K::WAN_STRIKING | K::WAN_OPENING | K::WAN_POLYMORPH | K::WAN_TELEPORTATION, _)
            if i.spe == 0 && s.ruleset.finds_gear =>
        {
            None
        }
        (kind, _) if i.spe <= 0 && kind != K::WAN_DIGGING => Some(Refusal::EmptyWand(i.name.clone())),
        // The ray goes on past each to whoever has the Amulet.
        (K::WAN_DEATH, Some(Aim::At(d))) if s.ruleset.finds_gear && beyond(s, d) => None,
        (K::WAN_DEATH, Some(Aim::At(d))) if foe(d).is_some_and(Monster::death_proof) => Some(Refusal::DeathProof(d)),
        (K::WAN_DEATH, Some(aim)) if last(K::WAN_DEATH, 3) && !s.pack.relics().amulet => {
            // Whoever has the Amulet too: with a red dragon as its thief every copy ended at this, for 300 s.
            let thief = push::holder(s).map(|m| m.at);
            let due = |m: &Monster| {
                thief == Some(m.at)
                    || m.is(&[
                        Species::WIZARD_OF_YENDOR,
                        Species::HIGH_CLERIC,
                        Species::VLAD_THE_IMPALER,
                        Species::GREEN_SLIME,
                    ])
            };
            let met = matches!(aim, Aim::At(d) if foe(d).is_some_and(due));
            (!met).then_some(Refusal::DeathWandKept)
        }
        // At the hero itself it is the cure.
        (K::WAN_FIRE, Some(Aim::At(_) | Aim::Down)) if last(K::WAN_FIRE, 1) => Some(Refusal::FireWandKept),
        (K::WAN_DIGGING, _) if down => digs_down(s),
        // Its trees fall, but for those of a leader's own woods.
        (K::WAN_DIGGING, Some(Aim::At(d))) if s.in_branch(Branch::Quest) => {
            let tree = |l: &Level| s.hero.at.step(d, 1).is_some_and(|q| l.terrain(q) == Terrain::Tree);
            (!s.level().is_some_and(tree)).then_some(Refusal::QuestWallsHold)
        }
        // It does no monster harm.
        (K::WAN_DIGGING, _) => None,
        // It sends the last Wizard off alive, which is all the hero may do to him.
        (K::WAN_TELEPORTATION, Some(Aim::At(d))) => {
            shot_at(s, d).filter(|why| !matches!(why, Refusal::StrikesLastWizard))
        }
        (_, Some(Aim::At(d))) => shot_at(s, d),
        _ => None,
    }
}

/// Whether whoever has the Amulet stands that way, within reach of a ray.
fn beyond(s: &State, d: Dir) -> bool {
    let at = s.hero.at;
    push::holder(s).is_some_and(|m| at.toward(m.at) == Some(d) && at.dist(m.at) <= RAY && !m.death_proof())
}

/// A ray, a missile or a thrown thing goes on to a friend past the foe it was meant for.
fn shot_at(s: &State, d: Dir) -> Option<Refusal> {
    let at = s.hero.at;
    let mut line: Vec<&Monster> = s
        .view
        .monsters
        .iter()
        .filter(|m| at.toward(m.at) == Some(d) && at.dist(m.at) <= RAY)
        .collect();
    line.sort_by_key(|m| at.dist(m.at));
    line.first().and_then(|m| strikes(s, m, false)).or_else(|| {
        let unicorn = line.iter().any(|m| s.own_unicorn(m));
        unicorn.then_some(Refusal::StrikesOwnUnicorn)
    })
}

fn digs_down(s: &State) -> Option<Refusal> {
    let level = s.level()?;
    if !level.digs_down() {
        return Some(Refusal::HardFloor);
    }
    let Place { branch, level } = s.hero.place;
    descends(s, Place::new(branch, level + 1))
}

fn applies(s: &State, i: &Item, aim: Option<Aim>) -> Option<Refusal> {
    match i.kind {
        k if k.class() == Class::Wand => Some(Refusal::BreaksWand(i.name.clone())),
        k if k.picks() && aim == Some(Aim::Down) => digs_down(s),
        // Each burns down, or loses a charge, before the square.
        K::BELL_OF_OPENING | K::CANDELABRUM_OF_INVOCATION if !vibrates(s) && !i.lit => {
            Some(Refusal::RelicEarly(i.name.clone()))
        }
        _ => None,
    }
}

fn takes_off(s: &State, i: &Item) -> Option<Refusal> {
    let over = s.underfoot();
    let below = s.in_gehennom() && !s.at_special("valley") || s.invoked();
    let others = s
        .pack
        .items
        .iter()
        .any(|o| o.id != i.id && o.on() && (o.kind.gives(Prop::Levitation) || o.kind.gives(Prop::Flying)));
    let lifts = i.kind.gives(Prop::Levitation) || i.kind.gives(Prop::Flying) || i.kind.gives(Prop::WaterWalking);
    match i.kind {
        _ if !i.on() => None,
        _ if lifts
            && !others
            // A bubble in the wall of water holds no one up.
            && !s.at_special("water")
            && matches!(
                over,
                Terrain::Water | Terrain::Lava | Terrain::LavaWall | Terrain::WaterWall | Terrain::Raised | Terrain::Air
            ) =>
        {
            Some(Refusal::LiftOff(over))
        }
        // But no foot kicks a door from the air, and no hand pushes a boulder.
        _ if lifts && s.ruleset.finds_gear && shut_beside(s) => None,
        // Where its feet take it to the stairs that hand is for the ring that gives bodies.
        _ if lifts && s.ruleset.finds_gear && s.pack.gives_bodies() && climb::afoot(s) => None,
        _ if lifts && !others && s.pack.relics().amulet && !s.in_branch(Branch::Planes) => Some(Refusal::FloatKept),
        k if k.info().slot == Some(Slot::Suit) && below && !s.ruleset.finds_gear => Some(Refusal::SuitOff),
        // The Planes are crossed in conflict, whose ring takes its hand.
        // And a new body is worth more than free action: every copy of a Monk that was to take the one ring off for the other was refused.
        K::RIN_FREE_ACTION if s.ruleset.finds_gear && s.pack.gives_bodies() => None,
        K::RIN_FREE_ACTION if below && s.pressed(8) && !s.in_branch(Branch::Planes) => Some(Refusal::FreeActionOff),
        K::AMULET_OF_LIFE_SAVING if s.hero.below(50) && s.pressed(3) => Some(Refusal::LastLifeSavingOff),
        _ => None,
    }
}

/// Whether a locked door or a boulder is beside it.
fn shut_beside(s: &State) -> bool {
    let boulders = s.boulders();
    let shut = |l: &Level, q: Square| l.terrain(q) == Terrain::Door(Door::Locked) || boulders.contains(&q);
    s.level()
        .is_some_and(|l| s.hero.at.around().any(|(d, q)| !d.diagonal() && shut(l, q)))
}

/// What the line leaves with and never sets down.
pub fn kept(s: &State, i: &Item) -> bool {
    let relic = matches!(
        i.kind,
        K::BELL_OF_OPENING | K::CANDELABRUM_OF_INVOCATION | K::SPE_BOOK_OF_THE_DEAD | K::AMULET_OF_YENDOR
    );
    let empty = i.kind.class() == Class::Wand && i.spe <= 0;
    // The climb's own amulet comes with the Amulet's wish.
    let takes = |k| {
        [Phase::Stock, Phase::Climb]
            .iter()
            .flat_map(|p| p.list())
            .chain(s.fasts())
            .chain(s.instead().0)
            .chain(s.instead().1)
            .any(|w| w.serves(k))
    };
    // It weighs 100, a tenth of what the hero carries unburdened.
    let second = i.kind.digs() && s.pack.all().any(|o| o.kind.digs() && o.id != i.id);
    // Black mail takes the place of the green once a thief has Excalibur.
    let old = i.kind == K::GREEN_DRAGON_SCALE_MAIL && s.pack.holds(K::BLACK_DRAGON_SCALE_MAIL);
    let listed = !empty && !second && !old && takes(i.kind) || s.is_weapon(i);
    let lizard = i.kind == K::CORPSE && i.of.is_some_and(|c| c.info().names[0] == s.unstoner());
    let armed = i.worn.has(Worn::WIELDED) && i.kind.class() == Class::Weapon;
    // Spent on purpose once their legs are done.
    !s.is_done_with(i) && (relic || lizard || armed || i.artifact.is_some_and(|a| a != Artifact::Other) || listed)
}

fn parts_with(s: &State, i: &Item, verb: Verb, aim: Option<Aim>) -> Option<Refusal> {
    // Too much to climb the stairs with, something has to go.
    // A tengu carries a fifth of that, and flits up with the Amulet and what changes it.
    let flits = s.hero.form == Some(Form::Tengu) && s.pack.relics().amulet && i.kind != K::AMULET_OF_YENDOR;
    let shed = verb == Verb::Drop && s.hero.load >= Load::Stressed && (i.count > 1 || flits);
    // A bag it cannot lift is put down to be opened, and what was in it beside that ([`push::unburden`]).
    let bagged =
        i.kind == K::BAG_OF_HOLDING && s.hero.load >= Load::Overtaxed || push::spoils(i) && s.pack.bag().is_none();
    // No keeper lets a hero in or out with what digs. One without a wish lays it down before the shop.
    let digs = i.kind.digs() && s.ruleset.finds_gear;
    let shed = shed || verb == Verb::Drop && (bagged || digs);
    // Ten of weight is no load, even to a tengu.
    let blown = s.for_town(i) && s.trumpet().is_some_and(|t| t.id == i.id);
    if blown && !i.worn.has(Worn::QUIVERED) {
        return Some(Refusal::Keeps(i.name.clone()));
    }
    // A keeper in his door lets out nobody who has what is his.
    let owed = verb == Verb::Drop && i.name.contains("(unpaid, ");
    if (kept(s, i) || i.smoky()) && !shed && !owed && !i.worn.has(Worn::QUIVERED) {
        return Some(Refusal::Keeps(i.name.clone()));
    }
    match aim {
        Some(Aim::At(d)) => shot_at(s, d),
        _ => None,
    }
}

fn stashes(i: &Item) -> Option<Refusal> {
    let explodes = matches!(i.kind, K::BAG_OF_HOLDING | K::BAG_OF_TRICKS) || i.kind == K::WAN_CANCELLATION && i.spe > 0;
    explodes.then(|| Refusal::BagExplodes(i.name.clone()))
}

fn offers(s: &State, i: Option<&Item>) -> Option<Refusal> {
    if s.in_gehennom() {
        return Some(Refusal::OfferInGehennom);
    }
    let own = match s.hero.alignment {
        Alignment::Chaotic => -1,
        Alignment::Neutral => 0,
        Alignment::Lawful => 1,
    };
    let altar = s.level().and_then(|l| l.cell(s.hero.at).altar());
    if s.pack.relics().amulet && !(s.at_special("astral") && altar == Some(own)) {
        return Some(Refusal::OfferElsewhere);
    }
    let of = i.filter(|i| i.kind == K::CORPSE).and_then(|i| i.of);
    let of = of.or_else(|| corpse(s.view.here.as_deref()?));
    of.filter(|c| s.hero.race.owns(*c)).map(|_| Refusal::OffersItsOwnRace)
}

fn answers(s: &State, text: &str) -> Option<Refusal> {
    let prompt = s.view.prompt.as_deref().unwrap_or_default();
    if prompt.contains("To what level") {
        let level = text.trim_end().parse::<i16>().ok()?;
        // A leap past all the mazes to the vibrating square is worth more than its HP: 63 of a Rogue's 64 copies were asked where to, 39 times, and
        // were kept from it.
        let last = s.ruleset.finds_gear && s.pack.relics().book && !s.pack.relics().amulet;
        return (s.in_gehennom() && level > s.depth() && !last && hurt_down(s)).then_some(Refusal::DownHurt);
    }
    if !text.starts_with('y') {
        return None;
    }
    match () {
        _ if prompt.contains("Continue eating") => Some(Refusal::Chokes),
        _ if prompt.contains("eat it?") || prompt.contains("eat one?") => eats(s, None),
        // Whatever the map says is there.
        _ if prompt.contains("rink from the fountain") && s.ruleset.finds_gear => Some(Refusal::Begs),
        _ if prompt.contains("no return") => climbs(s),
        _ if prompt.contains("Really attack") && !(prompt.contains("peaceful dwarf?") && s.victim().is_some()) => {
            let who = prompt
                .trim_start_matches("Really attack ")
                .split('?')
                .next()
                .unwrap_or_default();
            Some(Refusal::StrikesFriend(who.trim_start_matches("the ").to_owned()))
        }
        _ => None,
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use Refusal::*;
        f.write_str("refused, and no game time passed: ")?;
        match self {
            NoKeys => f.write_str("no keys were given"),
            NoSuchItem(l) => write!(f, "your pack holds nothing at {l}"),
            LeavesTheDungeon => f.write_str("leaving the dungeon without the Amulet of Yendor ends the game"),
            OfferInGehennom => f.write_str("Moloch's altar kills whoever offers on it"),
            OfferElsewhere => f.write_str("the Amulet is offered only on the Astral Plane's high altar of your own alignment"),
            OffersItsOwnRace => f.write_str("offering your own race costs 5 Luck and summons a demon lord"),
            EatsItsOwnRace(c) => write!(f, "eating a {c} is cannibalism: up to 5 Luck, and every monster hunts you for good"),
            Chokes => f.write_str("a meal now chokes you to death"),
            StrikesPriest => f.write_str("the priest is peaceful until you enter his temple, and striking him is murder"),
            StrikesOwnUnicorn => f.write_str("killing a unicorn of your own alignment costs 5 Luck, and below 0 a wish may come cursed"),
            StrikesFriend(who) => write!(f, "the {who} is no enemy, and killing one costs Luck: swap places or go round"),
            StrikesLastWizard => f.write_str(
                "he is the last Wizard alive, and with him dead a new one appears awake beside you: zap teleportation at him, or leave him",
            ),
            TouchesSlime => f.write_str("a green slime's touch turns you to slime, and you carry no fire: step two squares off"),
            TouchesCockatrice => f.write_str("a bare hand on a cockatrice turns to stone: wield something first"),
            WaitsNearWizard => f.write_str("the Wizard is near, and each blow of his may take the Amulet: fight him, zap him, or move on"),
            WaitsOnThePlanes => f.write_str("the Wizard appears beside whoever waits here with the Amulet: move on"),
            WaitsNearRider => f.write_str("a Rider is beside you: step away from him"),
            WaitsNearThief => f.write_str("a thief is in view and comes for what you wear: kill it first"),
            RestsHurt => f.write_str("a rest under half HP beside a monster takes its blows: fight it, leave, or heal first"),
            SuitOff => f.write_str("your body armor stays on below the Valley: taking it off costs five turns with no AC"),
            FreeActionOff => f.write_str("the ring of free action stays on beside monsters down here: one that paralyses you kills you"),
            LiftOff(over) => write!(f, "it keeps you above {}", format!("{over:?}").to_lowercase()),
            LastLifeSavingOff => f.write_str("hurt and beside a monster, your amulet of life saving stays on"),
            HealingKept { hp, most } => write!(f, "HP {hp} of {most} is not low enough for a potion of full healing the Sanctum needs"),
            RiseKept => f.write_str("your cursed potions of gain level are for the climb with the Amulet"),
            PrayerUnheard => f.write_str("no god would hear a prayer here and now, and one unheard angers yours"),
            QuestWallsHold => f.write_str("the Quest's walls do not dig"),
            FireBurnsPack => f.write_str("the blast burns the armor you wear and boils the potions in your open pack"),
            FireWandKept => f.write_str("that is your wand of fire's last charge, the only cure you hold for sliming"),
            DeathWandKept => f.write_str("its last three death rays are for the Wizard and the high priest"),
            DeathProof(d) => write!(f, "the nearest monster toward {} does not die of a death ray", d.key()),
            EmptyWand(i) => write!(f, "{i} is empty"),
            BreaksWand(i) => write!(f, "applying {i} breaks it: zap it with z"),
            UncursesJumps => f.write_str(
                "a blessed scroll of remove curse uncurses your scrolls of teleportation too, and only cursed ones leave a level: \
                 put them in the bag first",
            ),
            JumpsUncontrolled => f.write_str("without your ring of teleport control worn, or confused, that lands you on a random level"),
            RelicEarly(i) => write!(f, "{i} is used only on the vibrating square"),
            BagExplodes(i) => write!(f, "putting {i} in a bag of holding blows it up with everything in it"),
            Keeps(i) => write!(f, "the line keeps {i}"),
            StrayWand => f.write_str("no wish comes of a wand of wishing that is not the Castle's"),
            HardFloor => f.write_str("this level's floor cannot be dug through: take its stairs"),
            ElberethInGehennom => f.write_str("Elbereth scares nothing in Gehennom"),
            SitsAtVlads => f.write_str("the throne here is on Vlad's square"),
            Begs => f.write_str("of all thrones and fountains this hero asks Vlad's throne alone for a wish"),
            DownHurt => f.write_str("going down under half HP: rest or drink first"),
            DownWithAmulet => f.write_str("with the Amulet the way out is up"),
            UpWithoutAmulet => f.write_str("the hero goes up from here with the Amulet alone"),
            ForceAbove => f.write_str("a mysterious force may throw you back down from here"),
            FloatKept => f.write_str("with the Amulet it carries you over water and traps to the stairs up"),
            Unstocked { short } => write!(f, "this deep the line still lacks {short}"),
            Unready(need) => write!(f, "Gehennom needs {need}"),
            Fishes => f.write_str("a copy may not try for a wish, nor be the first on a level"),
        }
    }
}
