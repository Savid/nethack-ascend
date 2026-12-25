//! What it takes up, wears and eats of what it finds.

use std::time::Duration;

use crate::copies::{Tried, Verdict};
use crate::data::role::Role;
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::Square;
use crate::guard::kept;
use crate::map::Terrain;
use crate::map::route::Reach;
use crate::moves::{SLIM, walk};
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::state::{Item, State, Worn};
use crate::text::{Conditions, Hunger, Load};

/// How far it goes for a thing.
const FAR: u32 = 40;

/// The gold it goes for a shop's goods with: what a wand of striking or of opening is asked for at the least.
const CHEAP: u32 = 150;

/// What may open a drawbridge: any instrument that plays a tune.
pub const PLAYS: [Kind; 8] = [
    Kind::TOOLED_HORN,
    Kind::FROST_HORN,
    Kind::FIRE_HORN,
    Kind::WOODEN_FLUTE,
    Kind::MAGIC_FLUTE,
    Kind::WOODEN_HARP,
    Kind::MAGIC_HARP,
    Kind::BUGLE,
];

/// Whether an item plays a tune, as far as its look tells.
pub fn plays(i: &Item) -> bool {
    let named = |w: &str| i.name.contains(w);
    PLAYS.contains(&i.kind) || ["horn", "flute", "harp", "bugle"].iter().any(|w| named(w)) && !named("unicorn")
}

/// The kind a mark on the map stands for, as far as its look tells.
fn of(what: i32) -> Option<Kind> {
    const LAST: u16 = 480;
    Some(Kind(u16::try_from(what.unsigned_abs()).ok()?)).filter(|k| k.0 < LAST)
}

/// The kind a name in a list tells, or one that looks so.
fn told(name: &str) -> Option<Kind> {
    let is = |k: &Kind| {
        let i = k.info();
        let word = |w: &str| w.len() > 3 && w != "NONE" && name.contains(w);
        matches!(i.class, Class::Weapon | Class::Armor | Class::Tool | Class::Food) && (word(i.name) || word(i.look))
    };
    (18..480).map(Kind).filter(is).max_by_key(|k| k.info().name.len())
}

/// How well a Barbarian hits with a weapon, about: what a blow does to what is large, and how it is skilled with it. A pick-axe
/// ranks below all that are meant for a fight.
pub fn blade(kind: Kind) -> i64 {
    if kind.digs() {
        return 3;
    }
    if kind.class() != Class::Weapon {
        return 0;
    }
    match kind.info().name {
        "two-handed sword" | "tsurugi" => 12,
        "battle-axe" => 11,
        "dwarvish mattock" => 9,
        "broadsword" | "elven broadsword" => 8,
        "axe" | "morning star" | "trident" | "crysknife" => 7,
        "scimitar" | "silver saber" | "long sword" | "katana" | "runesword" | "mace" | "silver mace" | "flail" => 6,
        "short sword" | "elven short sword" | "dwarvish short sword" | "orcish short sword" | "war hammer" => 5,
        "spear" | "elven spear" | "dwarvish spear" | "orcish spear" | "silver spear" => 5,
        _ => 0,
    }
}

impl State {
    /// The best weapon it holds to fight with.
    pub fn weapon(&self) -> Option<&Item> {
        if self.martial() {
            return None;
        }
        let one = self.pack.armor(Slot::Shield).is_some_and(Item::cursed);
        let fit = |i: &&Item| blade(i.kind) > 0 && !i.cursed() && !i.name.contains("unpaid");
        let own = self.pack.items.iter().filter(fit);
        own.filter(|i| !(one && i.kind.two_handed()))
            .max_by_key(|i| blade(i.kind))
    }

    /// Whether it fights best with nothing in its hands, on its body or on its arm, as a Monk does.
    pub fn martial(&self) -> bool {
        self.hero.role == Role::Monk
    }

    /// How well it is armed.
    pub fn edge(&self) -> i64 {
        if self.martial() {
            return 12;
        }
        self.weapon().map_or(0, |i| blade(i.kind))
    }

    /// What taking a thing up is worth, 0 for nothing.
    fn wants_kind(&self, kind: Kind) -> u32 {
        let pack = &self.pack;
        let info = kind.info();
        match kind.class() {
            Class::Wand | Class::Amulet | Class::Ring => 60,
            _ if kind == Kind::GOLD_PIECE => 5,
            Class::Potion | Class::Scroll => 30,
            Class::Armor => {
                let Some(slot) = info.slot else { return 0 };
                if self.martial() && matches!(slot, Slot::Suit | Slot::Shield) {
                    return 0;
                }
                let worn = pack.armor(slot).map_or(0, Item::ac);
                let better = i32::from(info.ac) > worn && !(slot == Slot::Shield && self.two_handed());
                if better && slot != Slot::Shirt { 40 } else { 0 }
            }
            Class::Weapon if blade(kind) > self.edge() => 90,
            Class::Weapon if self.shoots(kind) => {
                let held: u32 = pack.sum(|i| i.kind == kind);
                if held < if super::shots::flies(kind) { 15 } else { 60 } && self.hero.load == Load::Free {
                    15
                } else {
                    0
                }
            }
            Class::Food => {
                let light = info.weight <= 20 && !matches!(kind, Kind::EGG | Kind::TIN | Kind::CORPSE);
                if light && self.hero.load == Load::Free { 10 } else { 0 }
            }
            Class::Tool if kind.digs() => {
                if pack.all().any(|i| i.kind.digs()) {
                    0
                } else {
                    100
                }
            }
            Class::Tool if PLAYS.contains(&kind) => {
                if pack.all().any(|i| PLAYS.contains(&i.kind)) {
                    0
                } else {
                    80
                }
            }
            Class::Tool => match kind {
                Kind::UNICORN_HORN | Kind::MAGIC_MARKER => 80,
                Kind::BAG_OF_HOLDING | Kind::SACK | Kind::OILSKIN_SACK => 20,
                _ => 0,
            },
            _ => 0,
        }
    }

    /// Whether its best weapon takes both hands, in hand or not.
    fn two_handed(&self) -> bool {
        self.weapon().is_some_and(|i| i.kind.two_handed())
    }

    /// Whether it is hungry with nothing to eat in its pack.
    pub fn starves(&self) -> bool {
        self.hero.hunger >= Hunger::Hungry && self.meal_here().is_none()
    }

    /// What it eats next of what it carries: what spoils or feeds little goes first.
    pub fn meal_here(&self) -> Option<&Item> {
        let food = |i: &&Item| {
            let odd = matches!(i.kind, Kind::CORPSE | Kind::TIN | Kind::EGG);
            i.kind.class() == Class::Food && !odd && !i.kind.is_unknown() && !i.name.contains("unpaid")
        };
        self.pack.items.iter().filter(food).min_by_key(|i| i.kind.info().weight)
    }

    /// The nearest thing worth going for.
    fn worth_going(&self) -> Option<Square> {
        let level = self.level()?;
        if self.hero.load > Load::Burdened {
            return None;
        }
        // What a keeper watches over is not free.
        let keeper = self.around.nearest(Species::SHOPKEEPER, self.hero.at);
        let kept = |at: Square| level.shop(at) || keeper.is_some_and(|k| k.dist(at) <= 10);
        let buys = |k: Kind| self.gold() >= CHEAP && (k.class() == Class::Wand || PLAYS.contains(&k));
        let boulders = self.boulders();
        let ways = Reach::new(level, self.hero.at, &self.way(&boulders));
        let new = self
            .found
            .things
            .iter()
            .filter(|(cell, _)| !self.found.left.contains(cell));
        let worth = new.filter_map(|(cell, what)| {
            let at = Square::of_cell((*cell).into());
            let kind = of(*what).filter(|k| !kept(at) || buys(*k));
            let worth = kind.map_or(0, |k| self.wants_kind(k));
            let cost = ways
                .cost(at)
                .filter(|_| worth > 0 && level.terrain(at) != Terrain::Water)?;
            (cost <= FAR).then_some((cost, at))
        });
        worth.min().map(|w| w.1)
    }

    pub fn gold(&self) -> u32 {
        self.pack.sum(|i| i.kind == Kind::GOLD_PIECE)
    }

    /// What its gear is worth beside what it wears: what may open the Castle above all.
    pub fn gear(&self) -> i64 {
        let any = |is: &dyn Fn(&Item) -> bool| i64::from(self.pack.all().any(is));
        let mine = |i: &Item| !i.name.contains("unpaid");
        let wands = self.pack.sum(|i| i.kind.class() == Class::Wand && mine(i));
        let papers = self
            .pack
            .sum(|i| matches!(i.kind.class(), Class::Potion | Class::Scroll) && mine(i));
        50 * self.edge()
            + 50 * i64::from(wands)
            + 60 * any(&|i| plays(i) && mine(i))
            + 100 * any(&|i| i.kind.digs() && mine(i))
            + 4 * i64::from(papers.min(10))
            + i64::from(self.gold() / 40).min(30)
    }

    /// Whether a line of a list names something it wants.
    fn wants_name(&self, name: &str) -> bool {
        if name.contains("for sale") || name.contains("zorkmid") {
            return name.contains(" wand") || ["horn", "flute", "harp", "bugle"].iter().any(|w| name.contains(w));
        }
        const WORDS: [&str; 7] = ["gold piece", "scroll", "potion", " wand", " ring", "amulet", "ration"];
        let has = |w: &str| name.contains(w);
        if has("corpse") || has("statue") || has("boulder") || has("ring mail") && !has(" ring ") {
            return told(name).is_some_and(|k| k.class() == Class::Armor && self.wants_kind(k) > 0);
        }
        WORDS.iter().any(|w| has(w)) || told(name).is_some_and(|k| self.wants_kind(k) > 0)
    }
}

/// Goes for the nearest thing worth it and takes it up. Says whether there was one.
pub async fn gather(g: &mut Game) -> Result<bool, Halt> {
    let Some(at) = g.state.worth_going() else {
        return Ok(false);
    };
    match walk(g, at, "what lies there").await {
        Err(Halt::Stopped(Stop::NoWay(_) | Stop::Stuck(_))) => {
            g.state.found.left.insert(at.cell() as u16);
            return Ok(true);
        }
        went => went?,
    }
    if g.state.hero.at != at {
        return Ok(true);
    }
    g.state.found.left.insert(at.cell() as u16);
    g.keys(",").await?;
    let menu: Vec<(char, String)> = g
        .state
        .view
        .menu()
        .into_iter()
        .map(|(k, n)| (k, n.to_owned()))
        .collect();
    if !menu.is_empty() {
        let keys: String = menu
            .iter()
            .filter(|(_, n)| g.state.wants_name(n))
            .map(|(k, _)| *k)
            .collect();
        g.keys(format!(r"{keys}\r")).await?;
    }
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    Ok(true)
}

/// Sees to itself where nothing is near: eats, dresses, and takes up what lies there. Says whether it did something.
pub async fn tidy(g: &mut Game) -> Result<bool, Halt> {
    if g.state.pressed(4) || g.state.hero.polymorphed {
        return Ok(false);
    }
    Ok(give_back(g).await? || feed(g).await? || dress(g).await? || shed(g).await? || gather(g).await?)
}

/// Sets down what a shop would have it pay for: its keeper stands in the door till then.
pub async fn give_back(g: &mut Game) -> Result<bool, Halt> {
    let unpaid = |i: &Item| i.name.contains("unpaid") || i.name.contains("no charge");
    let Some((l, on, name)) = g
        .state
        .pack
        .find(unpaid)
        .and_then(|i| Some((i.letter?, i.on(), i.name.clone())))
    else {
        return Ok(false);
    };
    let price = name
        .split("unpaid, ")
        .nth(1)
        .and_then(|p| p.split(' ').next()?.parse::<u32>().ok());
    let wanted = name.contains(" wand") || g.state.pack.letter(l).is_some_and(plays);
    if wanted && price.is_some_and(|p| p <= g.state.gold()) {
        pay(g).await?;
        if g.state.pack.letter(l).is_some_and(|i| !unpaid(i)) {
            tracing::info!(copy = g.copy, %name, "it bought");
            return Ok(true);
        }
    }
    g.keys(if on { format!(r"T{l}\e") } else { format!(r"d{l}\r\e") })
        .await?;
    Ok(true)
}

/// Settles with a keeper who stands in the shop's one door over a debt: sells him what he takes, and pays. Says whether it could try.
pub async fn settle(g: &mut Game) -> Result<bool, Halt> {
    if !g.state.in_shop() {
        return Ok(false);
    }
    let sells = |i: &&Item| {
        let class = matches!(
            i.kind.class(),
            Class::Ring | Class::Wand | Class::Gem | Class::Scroll | Class::Potion
        );
        class && !i.on() && !i.name.contains("unpaid")
    };
    let all: Vec<char> = g
        .state
        .pack
        .items
        .iter()
        .filter(sells)
        .filter_map(|i| i.letter)
        .collect();
    pay(g).await?;
    for l in all {
        g.keys(format!("d{l}")).await?;
        for _ in 0..3 {
            let asked = g.state.view.prompt.clone().unwrap_or_default();
            let keys = match () {
                _ if asked.is_empty() => break,
                _ if asked.contains("ell") => "y",
                _ => r"\r",
            };
            g.keys(keys).await?;
        }
        pay(g).await?;
    }
    tracing::info!(said = ?g.state.view.messages, gold = g.state.gold(), "it settled with a keeper");
    Ok(true)
}

async fn pay(g: &mut Game) -> Result<(), Halt> {
    g.keys("p").await?;
    for _ in 0..5 {
        let asked = g.state.view.prompt.clone().unwrap_or_default();
        let keys = match () {
            _ if asked.contains("Pay?") || asked.contains("temized") => "y",
            _ if !g.state.view.menu().is_empty() => r",\r",
            _ if asked.is_empty() => break,
            _ => r"\e",
        };
        g.keys(keys).await?;
    }
    Ok(())
}

/// Puts on what is better than what it wears. Says whether it did something.
pub async fn dress(g: &mut Game) -> Result<bool, Halt> {
    if g.state.pressed(6) || g.state.hero.is(Conditions::BLIND) {
        return Ok(false);
    }
    const SLOTS: [Slot; 6] = [
        Slot::Helm,
        Slot::Gloves,
        Slot::Boots,
        Slot::Suit,
        Slot::Cloak,
        Slot::Shield,
    ];
    let s = &g.state;
    let shield = s
        .pack
        .armor(Slot::Shield)
        .filter(|i| s.two_handed() && !i.cursed())
        .and_then(|i| i.letter);
    let keys = SLOTS.into_iter().find_map(|slot| {
        let sound = |i: &&Item| !i.on() && !i.cursed() && !i.name.contains("unpaid");
        let fits = |i: &&Item| i.kind.info().slot == Some(slot) && sound(i);
        if s.martial() && matches!(slot, Slot::Suit | Slot::Shield) {
            return None;
        }
        let new = s.pack.items.iter().filter(fits).max_by_key(|i| i.ac())?;
        let old = s.pack.armor(slot);
        if old.is_some_and(|o| o.cursed() || o.ac() >= new.ac()) || slot == Slot::Shield && s.two_handed() {
            return None;
        }
        if slot == Slot::Gloves && s.pack.wielded().is_some_and(Item::cursed) {
            return None;
        }
        let cloak = s.pack.armor(Slot::Cloak).filter(|_| slot == Slot::Suit);
        match cloak.or(old) {
            Some(o) if o.cursed() => None,
            Some(o) => Some(format!(r"T{}\e", o.letter?)),
            None => Some(format!(r"W{}\e", new.letter?)),
        }
    });
    let keys = shield.map(|l| format!(r"T{l}\e")).or(keys);
    let Some(keys) = keys else { return Ok(false) };
    let turn = g.state.hero.turn;
    g.keys(keys).await?;
    Ok(g.state.hero.turn != turn)
}

/// Steps on a trap that changes the hero into another, with nothing on that the new body could burst, and dresses again. It is tried
/// in copies first, and says whether one came out well.
pub async fn undressed(g: &mut Game, trap: Square) -> Result<bool, Halt> {
    if g.state.pressed(4) || g.state.hero.polymorphed || g.state.hero.below(60) {
        return Ok(false);
    }
    let from = g.state.clone();
    let set = g.copies(48, "a change", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            // What lies over another comes off first.
            const ORDER: [Slot; 6] = [
                Slot::Cloak,
                Slot::Suit,
                Slot::Shield,
                Slot::Helm,
                Slot::Gloves,
                Slot::Boots,
            ];
            for slot in ORDER {
                let Some(l) = c.state.pack.armor(slot).filter(|a| !a.cursed()).and_then(|a| a.letter) else {
                    continue;
                };
                c.keys(format!(r"T{l}\e")).await?;
                if c.state.pressed(3) {
                    return Ok(());
                }
            }
            walk(c, trap, "a trap that changes it").await?;
            let turn = c.state.hero.turn;
            while c.state.hero.polymorphed && c.state.hero.turn < turn + 400 {
                super::flee::stand(c).await?;
                c.play(Request::Rest {
                    count: 20,
                    near: Some(2),
                })
                .await?;
            }
            for _ in 0..8 {
                if !dress(c).await? {
                    break;
                }
            }
            Ok(())
        })
    });
    let worth = move |s: &State| 4 * s.grown().min(1400) + 110 * i64::from(10 - s.hero.ac) + 2 * i64::from(s.hero.hp);
    let before = worth(&from);
    let judge = |t: &Tried<()>| match worth(&t.state) - before {
        gain if t.out.is_ok() && !t.state.hero.polymorphed && gain > 0 => Verdict::Worth(gain),
        _ => Verdict::Never,
    };
    let Some(best) = set.within(Duration::from_secs(10)).best(judge).await else {
        return Ok(false);
    };
    g.replay(best.log).await?;
    tracing::info!(copy = best.index, text = %g.state.progress().summary, "a change with its armor off");
    Ok(true)
}

/// Reads or drinks a thing it does not know, the `nth` of them, to see what it does, or what may get it out of a fight it is
/// losing. For copies alone.
pub async fn try_out(c: &mut Game, nth: usize) -> Result<bool, Halt> {
    let s = &c.state;
    let losing = s.pressed(4) && s.hero.below(50);
    if s.pressed(4) && !losing || s.in_shop() || s.hero.polymorphed {
        return Ok(false);
    }
    let blind = s.hero.is(Conditions::BLIND);
    let fits = |i: &&Item| {
        let class = i.kind.class();
        let new = i.kind.is_unknown() || losing && i.kind == Kind::SCR_TELEPORTATION;
        new && (class == Class::Potion || class == Class::Scroll && !blind)
    };
    let all: Vec<&Item> = s.pack.items.iter().filter(fits).collect();
    let Some((l, class)) = all
        .get(nth % all.len().max(1))
        .and_then(|i| Some((i.letter?, i.kind.class())))
    else {
        return Ok(false);
    };
    if class == Class::Scroll {
        c.keys(format!("r{l}")).await?;
    } else {
        crate::moves::drink_letter(c, l).await?;
    }
    Ok(true)
}

/// Drops what only weighs it down, once it goes slower for it. Says whether it did.
pub async fn shed(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // Under more than a burden it hits nothing.
    let loaded = s.hero.load > Load::Burdened && !s.pressed(1);
    if s.hero.load == Load::Free || s.pressed(3) && !loaded || s.in_shop() {
        return Ok(false);
    }
    let useless = |i: &&Item| {
        let idle = !i.on() && !i.worn.has(Worn::WIELDED) && !kept(s, i);
        idle && match i.kind.class() {
            // Its own weapon, laid by for the pick-axe.
            Class::Weapon if s.weapon().is_some_and(|w| w.id == i.id) || s.shoots(i.kind) => false,
            Class::Weapon | Class::Armor | Class::Gem | Class::Spellbook | Class::Other => true,
            // They weigh 20 each, and few of those it never tried would help it now.
            Class::Potion => s.in_gehennom() && s.hero.load > Load::Burdened && i.kind.is_unknown(),
            // The drawbridge is behind it.
            Class::Tool if s.in_gehennom() && plays(i) => true,
            Class::Tool => s.wants_kind(i.kind) == 0 && !i.kind.digs() && !plays(i) && i.contents.is_empty(),
            Class::Food => i.kind.info().weight > 20,
            _ => false,
        }
    };
    let heavy = s.pack.items.iter().filter(useless).max_by_key(|i| i.weight());
    let Some((l, n)) = heavy.and_then(|i| Some((i.letter?, i.count))) else {
        return Ok(false);
    };
    let turn = s.hero.turn;
    g.keys(if n > 1 {
        format!(r"d{n}{l}\e")
    } else {
        format!(r"d{l}\e")
    })
    .await?;
    Ok(g.state.hero.turn > turn)
}

/// Drops what it can spare till its pack is light enough to squeeze between two corners of rock. Says whether it is.
pub async fn slim(g: &mut Game) -> Result<bool, Halt> {
    while g.state.pack.weight() > SLIM {
        let s = &g.state;
        let digs = s.pack.items.iter().filter(|i| i.kind.digs()).count();
        let spare = |i: &&Item| {
            let own = i.on() || i.worn.has(Worn::WIELDED) || kept(s, i) || i.kind.digs() && digs < 2;
            !own && !matches!(i.kind.class(), Class::Wand | Class::Amulet | Class::Ring)
        };
        let heavy = s.pack.items.iter().filter(spare).max_by_key(|i| i.weight());
        let had = s.pack.weight();
        let Some((l, n)) = heavy.and_then(|i| Some((i.letter?, i.count))) else {
            // The lightest thing it wears that is enough stays behind.
            let worn =
                |i: &&Item| i.on() && !i.cursed() && matches!(i.kind.info().slot, Some(Slot::Helm | Slot::Boots));
            let enough = s.pack.items.iter().filter(worn).filter(|i| had - i.weight() <= SLIM);
            let Some(l) = enough.min_by_key(|i| i.weight()).and_then(|i| i.letter) else {
                return Ok(false);
            };
            g.keys(format!(r"T{l}\e")).await?;
            g.keys(format!(r"d{l}\e")).await?;
            return Ok(g.state.pack.weight() <= SLIM);
        };
        let count = if n > 1 { n.to_string() } else { String::new() };
        g.keys(format!(r"d{count}{l}\e")).await?;
        if g.state.pack.weight() >= had {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether a corpse does no harm to eat, or less than to starve.
fn wholesome(s: Species, hero: &State) -> bool {
    let i = s.info();
    let starves = hero.hero.hunger >= Hunger::Weak;
    let bad = [
        "ZOMBIE",
        "MUMMY",
        "VAMPIRE",
        "COCKATRICE",
        "BAT",
        "LICH",
        "GHOST",
        "GOLEM",
        "MIMIC",
    ];
    let named = |w: &str| i.names.iter().any(|n| n.contains(w));
    !(bad.contains(&i.class)
        || [
            "were",
            "Medusa",
            "slime",
            "doppelganger",
            "disenchanter",
            "nurse",
            "violet",
        ]
        .iter()
        .any(|w| named(w))
        || !starves && !hero.has(crate::state::Prop::PoisonResistance) && s.is("M1_POIS")
        || !starves && ["dog", "cat", "kitten"].iter().any(|w| named(w)))
}

/// Eats what it just killed, or `only` such a corpse. Says whether it ate.
pub async fn devour(g: &mut Game, only: Option<Species>) -> Result<bool, Halt> {
    let s = &g.state;
    let lies = |at: Square| s.found.things.get(&(at.cell() as u16)) == Some(&Kind::CORPSE.0.into());
    let fit = |k: Species| only.map_or_else(|| wholesome(k, s), |o| k == o);
    let fresh = s.kills.iter().rev().take(8).find(|k| {
        let near = k.at.place == s.hero.place && k.at.at.dist(s.hero.at) < 14;
        // What dies in a shop is its keeper's.
        let free = !s.level().is_some_and(|l| l.shop(k.at.at)) && !s.in_shop();
        k.turn + 40 > s.hero.turn && near && free && fit(k.species) && lies(k.at.at)
    });
    let Some((at, name)) = fresh.map(|k| (k.at.at, k.species.info().names[0])) else {
        return Ok(false);
    };
    match walk(g, at, "a meal").await {
        Err(Halt::Stopped(_)) => return Ok(false),
        went => went?,
    }
    if g.state.hero.at != at {
        return Ok(false);
    }
    let ask = format!("{name} corpse here; eat it?");
    let turn = g.state.hero.turn;
    g.keys("e").await?;
    for _ in 0..6 {
        let Some(asked) = g.state.view.prompt.clone() else {
            break;
        };
        if asked.contains(&ask) {
            g.answer("eat it?", "y").await?;
        } else if asked.contains("eat it?") || asked.contains("eat one?") {
            g.answer("eat", "n").await?;
        } else {
            g.keys(r"\e").await?;
        }
    }
    let ate = g.state.hero.turn > turn;
    // A meal that was broken off is gone on with.
    let done = g.state.view.messages.iter().any(|m| m.contains("finish eating"));
    if ate && (done || g.state.hero.turn > turn + 40) {
        g.state.found.ate = g.state.hero.turn;
    } else if !ate {
        // There is none after all.
        g.state.found.things.remove(&(at.cell() as u16));
    }
    Ok(ate)
}

/// Prays once a copy that did was heard, weak with hunger and nothing to eat or near death, as even a prayer in time may
/// mend nothing. Says whether it did.
pub async fn beg(g: &mut Game) -> Result<bool, Halt> {
    const AGAIN: i64 = 15;
    let s = &g.state;
    let hungry = s.hero.hunger >= Hunger::Weak && s.meal_here().is_none();
    // Another body's HP are few, and it leaves the hero's own when they are gone.
    let dying = s.hero.hp <= s.prayer_line() && !s.hero.polymorphed;
    let asks = (hungry || dying) && !s.in_gehennom() && !s.view.engulfed;
    if !asks || s.view.prompt.is_some() || s.hero.turn < s.found.begged + AGAIN {
        return Ok(false);
    }
    let turn = s.hero.turn;
    let set = g.copies(8, "a prayer", |i, c| {
        Box::pin(async move {
            c.copy = true;
            super::live::shifted(c, i).await?;
            c.keys(r"#pray\ry").await
        })
    });
    let judge = |t: &Tried<()>| {
        let h = &t.state.hero;
        let helped = if hungry {
            h.hunger < Hunger::Hungry
        } else {
            !h.below(90)
        };
        if t.out.is_ok() && helped {
            Verdict::Take
        } else {
            Verdict::Never
        }
    };
    let heard = set.within(Duration::from_secs(3)).best(judge).await;
    tracing::info!(turn, hungry, heard = heard.is_some(), "a prayer");
    let Some(heard) = heard else {
        g.state.found.begged = turn;
        return Ok(false);
    };
    g.replay(heard.log).await?;
    if hungry {
        g.state.found.ate = g.state.hero.turn;
    }
    Ok(true)
}

/// Eats when hungry: what it just killed, else what it carries. Says whether it ate.
pub async fn feed(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    // It eats what it killed before it has to: the food it carries is all it has for the long way down.
    const SOON: i64 = 60;
    let hungry = s.hero.hunger >= Hunger::Hungry;
    let due = hungry || s.hero.hunger != Hunger::Satiated && s.hero.turn > s.found.ate + SOON;
    if !due || s.pressed(2) || s.hero.polymorphed {
        return Ok(false);
    }
    if devour(g, None).await? {
        return Ok(true);
    }
    if !hungry {
        return Ok(false);
    }
    let meal = g.state.meal_here();
    let Some(l) = meal.and_then(|i| i.letter) else {
        return Ok(false);
    };
    g.keys("me").await?;
    g.answer("What do you want to eat", l).await?;
    g.state.found.ate = g.state.hero.turn;
    Ok(true)
}

/// Asked of a request that may be refused for what it is.
pub fn quiet(done: Result<(), Halt>) -> Result<(), Halt> {
    match done {
        Err(Halt::Refused(_)) => Ok(()),
        done => done,
    }
}

pub fn look() -> Request {
    Request::Look
}
