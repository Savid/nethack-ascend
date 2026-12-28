//! What the hero does with what it was granted: wears it, reads it, drinks it, and puts the rest in the bag.

use crate::conduct::Conduct;
use crate::copies::Verdict;
use crate::data::role::{Race, Role};
use crate::data::{Class, Kind, Slot, Species};
use crate::guard::{kept, refuse};
use crate::kit::{HP, Phase, XL};
use crate::legs::planes::PLANES;
use crate::map::Terrain;
use crate::moves::ring_on;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::push::{lift_curses, lifts, spoils};
use crate::state::{Bless, Form, Item, State, Worn};
use crate::text::{Conditions, Load};

/// One thing to see to between other moves.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Chore {
    TakeOff(char),
    Wear(char),
    Wield(char),
    Amulet(char),
    Ring(Kind),
    Drink(char),
    /// A scroll whose blessing or enchantment falls where the dice say.
    ReadArmor(char),
    LiftCurses,
    /// Takes a class of monsters out of the game, by a word of its description.
    Genocide(char, &'static str),
    Enhance,
    /// So many of what is at a letter goes in the bag.
    Stash(char, u32),
    Drop(char),
}

/// The classes to take, in order: the casters of the Sanctum's crowd, what priests summon, and mind flayers, which kill through an
/// amulet of life saving. With the ants gone priests summon snakes, so those two go together. A Monk takes xorns too: her Quest is
/// full of them. The earth elementals there no scroll takes. One who strikes with bare hands takes what turns them to stone, and one
/// without armor what digests her in a few turns.
const CLASSES: [(Species, &str); 7] = [
    (Species::LICH, "lich"),
    (Species::GIANT_ANT, "ant"),
    (Species::COBRA, "snake"),
    (Species::MIND_FLAYER, "humanoid"),
    (Species::XORN, "xorn"),
    (Species::COCKATRICE, "cockatrice"),
    (Species::PURPLE_WORM, "worm"),
];

/// Full healing kept at hand. The bag holds the rest, out of the cold.
const AT_HAND: u32 = 2;

/// What cures lycanthropy. It is kept at hand, for the next bite.
fn holy(i: &Item) -> bool {
    i.is(Kind::POT_WATER, Bless::Blessed)
}

impl State {
    /// The classes still to take, by a word of each. A scroll that takes the hero's own kills it.
    pub fn to_genocide(&self) -> impl Iterator<Item = &'static str> {
        let own = self.hero.race == Race::Dwarf;
        let monk = self.hero.role == Role::Monk;
        CLASSES
            .iter()
            .filter(move |(s, w)| !self.hero.genocided.contains(s) && !(own && *w == "humanoid"))
            .filter(move |(_, w)| match *w {
                // One without armor goes through the Sanctum and the Plane of Earth in that body.
                "xorn" => monk && !self.swore(Conduct::Nudist),
                "cockatrice" => self.swore(Conduct::Weaponless),
                "worm" => self.swore(Conduct::Nudist),
                _ => true,
            })
            .map(|(_, w)| *w)
            .chain(self.takes_besiegers())
    }

    /// Whether it is what the hero's role fights with.
    pub fn is_weapon(&self, i: &Item) -> bool {
        self.blade_rank(i).is_some()
    }

    /// The next thing to see to, `None` when the hero is fitted out with all it holds.
    pub fn chore(&self) -> Option<Chore> {
        if self.hero.lycanthrope
            && let Some(l) = self.pack.find(holy).and_then(|i| i.letter)
        {
            return Some(Chore::Drink(l));
        }
        let ways: [fn(&State) -> Option<Chore>; 5] =
            [State::arms, State::dress, State::dose, State::study, State::stow];
        let (near, stock) = (self.met(3), self.phase() == Phase::Stock);
        // Once it has left it only sees that it does not go Burdened, which costs one step in four. Armor lost goes back on in
        // [`dress`].
        let ways = match self.hero.load {
            // A wolf has no hands. What one turns into, a potion turns back.
            _ if self.hero.polymorphed => &ways[2..4],
            _ if stock && !near => &ways[..],
            // What stands two squares off may never come. A hero made nine wishes beside two centaurs, 11 potions undrunk.
            _ if stock && !self.met(1) => &ways[2..],
            Load::Free if near || !self.brims() => &[],
            // The game drops a stack that was wished for when it is too much for a Stressed hero. One with a crowd two squares
            // off had a single potion of each wish for 1600 turns.
            load if !near || load > Load::Burdened && !self.met(1) => &ways[4..],
            _ => &[],
        };
        ways.iter().filter_map(|way| way(self)).find(|c| self.lets(c))
    }

    /// Whether the pack's 52 letters are all but taken. With none free nothing comes out of the bag: a Tourist without armor kept 18 empty wands
    /// of polymorph, and stood in Gehennom for three minutes with her ring of teleport control in it. Of 1,100 other games none had more than
    /// 48 things.
    fn brims(&self) -> bool {
        const ROOMY: usize = 44;
        !self.ruleset.finds_gear && self.pack.items.len() > ROOMY
    }

    fn lets(&self, c: &Chore) -> bool {
        c.keys(self).is_none_or(|k| refuse(self, &Request::keys(k)).is_none())
    }

    /// The weapon to take in hand again, or for the first time.
    pub fn arms(&self) -> Option<Chore> {
        if self.lays_down().is_some_and(|i| !i.cursed()) {
            return Some(Chore::Wield('-'));
        }
        let wielded = self.pack.wielded();
        let takes = |i: &&Item| (self.is_weapon(i) || self.stands_in(i)) && self.bears() && !self.sears(i);
        let swords = self.pack.items.iter().filter(takes).filter(|_| !self.hero.polymorphed);
        let sword = swords.min_by_key(|i| self.blade_rank(i).unwrap_or(usize::MAX))?;
        (wielded.is_none_or(|w| w.id != sword.id && !w.cursed())).then_some(Chore::Wield(sword.letter?))
    }

    /// Whether a thing is of silver, which no hero with lycanthropy can take in hand. One tried to put its shield on for 70 turns,
    /// turned into a werewolf, and the line was given up.
    fn sears(&self, i: &Item) -> bool {
        let ring = i.kind.class() == Class::Ring && i.look == "silver";
        self.hero.lycanthrope && (ring || matches!(i.kind, Kind::SHIELD_OF_REFLECTION | Kind::SILVER_SABER))
    }

    /// The armor to put on, or to take off for it.
    fn armor_chore(&self) -> Option<Chore> {
        self.puts_on(Slot::Suit).or_else(|| self.quick_chore())
    }

    /// The same for what goes on in a turn or two. A dragon's mail takes five.
    fn quick_chore(&self) -> Option<Chore> {
        const QUICK: [Slot; 5] = [Slot::Cloak, Slot::Shield, Slot::Helm, Slot::Gloves, Slot::Boots];
        QUICK.into_iter().find_map(|slot| self.puts_on(slot))
    }

    fn puts_on(&self, slot: Slot) -> Option<Chore> {
        if !self.wears(slot) {
            return None;
        }
        let fits = |i: &&Item| i.kind.info().slot == Some(slot) && !i.cursed() && kept(self, i) && !self.sears(i);
        let new = self.pack.items.iter().filter(|i| !i.on()).find(fits)?;
        // No shield goes on beside a weapon that takes both hands.
        if slot == Slot::Shield && self.pack.wielded().is_some_and(|w| w.kind.two_handed()) {
            return None;
        }
        // Under one that clings to the hand no gloves come off or go on. The scroll that frees it is read after all armor is on.
        if slot == Slot::Gloves && self.pack.wielded().is_some_and(|w| w.cursed()) {
            return None;
        }
        let old = self.pack.armor(slot);
        if old.is_some_and(|o| o.cursed() || kept(self, o)) {
            return None;
        }
        // A cloak covers the suit.
        let cloak = self.pack.armor(Slot::Cloak).filter(|_| slot == Slot::Suit);
        match cloak.or(old) {
            Some(o) if o.cursed() => None,
            Some(o) => Some(Chore::TakeOff(o.letter?)),
            None => Some(Chore::Wear(new.letter?)),
        }
    }

    fn dress(&self) -> Option<Chore> {
        if let Some(c) = self.armor_chore() {
            return Some(c);
        }
        let spare = |k: Kind| self.pack.find(|i| i.kind == k && !i.cursed()).and_then(|i| i.letter);
        let worn = self.pack.items.iter().find(|i| i.worn.has(Worn::AMULET));
        let first = spare(Kind::AMULET_OF_REFLECTION).filter(|_| self.swore(Conduct::Nudist));
        let next = match worn {
            // With no armor she wears what turns rays and gazes away.
            Some(on) => first.filter(|_| on.kind != Kind::AMULET_OF_REFLECTION && !on.cursed()),
            None => first.or_else(|| spare(Kind::AMULET_OF_LIFE_SAVING)),
        };
        if let Some(l) = next {
            return Some(Chore::Amulet(l));
        }
        let hands = self
            .pack
            .items
            .iter()
            .filter(|i| i.worn.has(Worn(Worn::LEFT_RING.0 | Worn::RIGHT_RING.0)));
        let free = hands.count() < 2;
        let sears = |k: Kind| self.pack.all().any(|i| i.kind == k && self.sears(i));
        let ring = |k: &Kind| !self.pack.wearing(*k) && self.pack.ring(*k) && !sears(*k);
        let fasts = self.fasts().map(|w| w.wish.kind);
        let worth = fasts
            .into_iter()
            .chain([Kind::RIN_FREE_ACTION, Kind::RIN_SEE_INVISIBLE])
            .find(ring);
        worth.filter(|_| free).map(Chore::Ring)
    }

    fn dose(&self) -> Option<Chore> {
        let has = |k: Kind, keep: u32| {
            let over =
                |i: &Item| i.kind == k && !i.cursed() && i.count > if i.djinni() { self.loop_kept() } else { keep };
            self.pack.find(over).and_then(|i| i.letter)
        };
        if self.hero.xl < XL
            && let Some(l) = has(Kind::POT_GAIN_LEVEL, 0)
        {
            return Some(Chore::Drink(l));
        }
        // Each heals by 400 before it raises the most HP by 8, so it does as much for a hurt hero.
        // In another body it would raise that one's.
        let raises = self.raises() && self.hero.form.is_none();
        has(Kind::POT_FULL_HEALING, AT_HAND)
            .filter(|_| raises)
            .map(Chore::Drink)
    }

    /// Whether its potions are to raise its HP: once it is equipped, or for that where it wears nothing.
    pub fn raises(&self) -> bool {
        (self.equipped() || self.swore(Conduct::Nudist) && self.has_core()) && self.hero.hp_max < HP
    }

    fn study(&self) -> Option<Chore> {
        // A blind hero reads nothing. It passes while the line goes on wishing.
        let sees = !self.hero.is(Conditions::BLIND);
        let scroll = |k: Kind| self.pack.find(|i| i.kind == k && !i.cursed()).filter(|_| sees);
        let clings = |i: &Item| i.cursed() && (i.on() || i.worn.has(Worn::WIELDED) || i.kind == Kind::LOADSTONE);
        let astray = self.hero.is(Conditions::ASTRAY);
        if self.pack.items.iter().any(clings) && self.lifts_curses() && sees && !astray {
            return Some(Chore::LiftCurses);
        }
        if let Some(l) = scroll(Kind::SCR_ENCHANT_ARMOR).and_then(|i| i.letter)
            && self.has_core()
            && !self.armor_topped()
        {
            return Some(Chore::ReadArmor(l));
        }
        if let (Some(s), Some(word)) = (scroll(Kind::SCR_GENOCIDE), self.to_genocide().next())
            && s.bless == Bless::Blessed
            && (word != "ant" || s.count > 1)
        {
            return Some(Chore::Genocide(s.letter?, word));
        }
        let ripe = self
            .hero
            .skills
            .iter()
            .find(|k| k.ripe)
            .filter(|_| self.hero.form.is_none());
        ripe.map(|_| Chore::Enhance)
    }

    /// Whether it has a scroll of remove curse to read, and nothing in the open pack that one would spoil and no bag takes.
    fn lifts_curses(&self) -> bool {
        let opens = self.pack.bag().is_some() && self.pack.free_hand() && self.hero.load < Load::Overtaxed;
        match self.pack.find(lifts) {
            Some(l) => opens || l.bless != Bless::Blessed || !self.pack.items.iter().any(spoils),
            None => opens && self.pack.all().any(lifts),
        }
    }

    fn stow(&self) -> Option<Chore> {
        // The game lets neither relic into a bag. A new game slips on the amulet (`vary`), once the other's type is known by the
        // life it saved, or on the key.
        const OUT: [Kind; 10] = [
            Kind::BELL_OF_OPENING,
            Kind::CANDELABRUM_OF_INVOCATION,
            Kind::SCR_ENCHANT_ARMOR,
            Kind::SCR_GENOCIDE,
            Kind::UNICORN_HORN,
            Kind::BAG_OF_HOLDING,
            Kind::AMULET_OF_MAGICAL_BREATHING,
            Kind::SKELETON_KEY,
            Kind::OILSKIN_SACK,
            Kind::EXPENSIVE_CAMERA,
        ];
        const RELICS: [Kind; 2] = [Kind::BELL_OF_OPENING, Kind::CANDELABRUM_OF_INVOCATION];
        let left = self.phase() != Phase::Stock;
        let clings = |i: &Item| i.kind == Kind::LOADSTONE && i.cursed();
        // Smoky potions are at hand for the wishes in them, but too heavy to climb with: a Healer stood under Vlad's stairs with
        // 14 of them.
        let climbs = !left || self.hero.load < Load::Stressed;
        let used = |i: &Item| {
            i.worn != Worn::default() || i.djinni() && climbs || clings(i) || holy(i) || OUT.contains(&i.kind)
        };
        let bagged = |i: &Item| match i.kind.class() {
            Class::Potion | Class::Scroll | Class::Ring | Class::Amulet => true,
            Class::Food => i.kind != Kind::CORPSE,
            // A shop's keeper bars its door to a hero with a pick in hand's reach. What needs it takes it out again.
            Class::Tool if self.guards(i) => false,
            Class::Tool if i.kind.digs() => self.in_shop() || left && self.hero.load > Load::Free,
            Class::Tool => kept(self, i) && !RELICS.contains(&i.kind),
            _ => false,
        };
        let idle = |i: &&Item| !used(i) && i.letter.is_some();
        // One that finds its gear looks for its paper in the open pack: a Priest took two scrolls out of a bag every other turn, and put them back.
        let bags = !self.ruleset.finds_gear && self.pack.free_hand();
        if bags && self.pack.bag().is_some_and(|b| !b.cursed()) {
            let at_hand = |i: &Item| match i.kind {
                Kind::POT_FULL_HEALING => AT_HAND,
                _ if i.djinni() => self.loop_kept(),
                _ => 0,
            };
            // Where the smoky ones confuse, those that the Planes take come out of the stack: one lost all its ten in the Sanctum.
            let confuses = |i: &&Item| i.djinni() && i.kind == Kind::POT_CONFUSION;
            if let Some(i) = self.pack.items.iter().find(confuses).filter(|_| left) {
                let open = self.pack.items.iter().filter(|o| o.kind == i.kind).map(|o| o.count);
                let more = (PLANES + open.sum::<u32>())
                    .saturating_sub(self.pack.count(i.kind))
                    .min(i.count);
                if more > 0 {
                    return Some(Chore::Stash(i.letter?, more));
                }
            }
            let over = |i: &&Item| idle(i) && bagged(i) && kept(self, i) && i.count > at_hand(i);
            if let Some(i) = self.pack.items.iter().find(over) {
                return Some(Chore::Stash(i.letter?, i.count - at_hand(i)));
            }
        }
        // Old arms and armor weigh the hero down. On a throne they would bury it. So does more, in her own body, to one who is strong in another: an
        // Archeologist kept her tinning kit and five rations, and threw a dozen potions of full healing away on Vlad's stairs.
        const HEAVY: u32 = 40;
        let brims = self.brims();
        let old = |i: &&Item| {
            let arms = matches!(i.kind.class(), Class::Weapon | Class::Armor);
            let heavy = self.swore(Conduct::Nudist) && u32::from(i.kind.info().weight) * i.count >= HEAVY;
            idle(i) && (arms || heavy || brims || self.hero.load > Load::Free) && !kept(self, i)
        };
        let room = !matches!(self.underfoot(), Terrain::Throne | Terrain::Stairs | Terrain::Altar) && !self.in_shop();
        let armed = self.armed();
        let old = self
            .pack
            .items
            .iter()
            .find(|i| old(i) || armed && i.worn.has(Worn(Worn::ALTERNATE.0 | Worn::QUIVERED.0)) && !kept(self, i));
        old.filter(|_| room && armed && (!left || brims))
            .and_then(|i| i.letter)
            .map(Chore::Drop)
    }
}

/// Sees to one chore after another, until none is left or the game asks something.
pub async fn fit(g: &mut Game) -> Result<(), Halt> {
    let (mut last, mut again) = (None, 0);
    while let Some(c) = g.state.chore().filter(|_| g.state.view.prompt.is_none()) {
        let same = last.as_ref() == Some(&(c.clone(), g.state.pack.weight()));
        again = if same { again + 1 } else { 0 };
        // A set of copies that bettered no armor leaves the game other dice, and the scroll still to read.
        if again > if matches!(c, Chore::ReadArmor(_)) { 3 } else { 0 } {
            return Err(Stop::Stuck(format!("{c:?}")).into());
        }
        last = Some((c.clone(), g.state.pack.weight()));
        see_to(g, c).await?;
    }
    Ok(())
}

/// Puts armor back on that a foe took off, its mail with nothing near. Says whether it did. A succubus undressed a hero, and one
/// call of a leg went on for 400 turns without his armor, to his death. In Gehennom something is always near: a Priest fought on
/// for 60 turns so and a Caveman for 100, both to their deaths.
pub async fn dress(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let bare = |slot| s.pack.armor(slot).is_none();
    let back = |c: &Chore| matches!(c, Chore::Wear(_)) || matches!(c, Chore::TakeOff(_)) && bare(Slot::Suit);
    let calm = !s.met(3);
    // Beside a succubus it would come off again.
    let able = calm || !s.met(1) || !s.hero.below(50) && !s.sees(Species::AMOROUS_DEMON, 1);
    let chore = if calm { s.armor_chore() } else { s.quick_chore() };
    let chore = chore.filter(|c| able && back(c) && s.lets(c));
    let Some(keys) = chore
        .and_then(|c| c.keys(s))
        // A jackal's body wears nothing, nor a xorn's what it has off.
        .filter(|_| s.phase() != Phase::Stock && !s.hero.polymorphed && s.hero.form.is_none_or(Form::dresses))
    else {
        return Ok(false);
    };
    let worn = |s: &State| s.pack.items.iter().filter(|i| i.on()).count();
    let before = worn(s);
    g.keys(keys).await?;
    Ok(worn(&g.state) != before)
}

impl Chore {
    /// What it types first, but for what a leg of its own does.
    pub fn keys(&self, s: &State) -> Option<String> {
        Some(match self {
            Chore::TakeOff(l) => format!("T{l}"),
            Chore::Wear(l) => format!("W{l}"),
            Chore::Wield(l) => format!("w{l}"),
            Chore::Amulet(l) => format!("{}P{l}", s.pack.amulet_off()),
            Chore::ReadArmor(l) | Chore::Genocide(l, _) => format!("r{l}"),
            Chore::Drink(l) => format!("q{l}"),
            Chore::Enhance => r"#enhance\r".to_owned(),
            Chore::Stash(l, n) => format!("a{}s{n}{l}", s.pack.bag()?.letter?),
            Chore::Drop(l) => format!("d{l}"),
            Chore::Ring(_) | Chore::LiftCurses => return None,
        })
    }
}

/// Raises the first skill that may be, which takes no time.
pub async fn enhance(g: &mut Game) -> Result<(), Halt> {
    g.keys(Chore::Enhance.keys(&g.state).unwrap_or_default()).await?;
    let first = g.state.view.menu().first().map(|(k, _)| *k);
    g.keys(first.map_or(r"\e".to_owned(), String::from)).await
}

async fn see_to(g: &mut Game, c: Chore) -> Result<(), Halt> {
    let keys = c.keys(&g.state).unwrap_or_default();
    match c {
        Chore::Ring(k) => ring_on(g, k).await.map(|_| ()),
        Chore::LiftCurses => lift_curses(g).await,
        Chore::Drink(l) => crate::moves::drink_letter(g, l).await,
        Chore::ReadArmor(l) => {
            let ac = g.state.hero.ac;
            let worn = |s: &State| s.pack.items.iter().filter(|i| i.on()).count();
            let (before, mut cursed) = (worn(&g.state), false);
            let set = g.copies(16, "armor", move |i, c| {
                let first = Request::after(i as u16, keys.clone());
                Box::pin(async move { c.play(first).await })
            });
            // It may take a piece rather than better it, and such a copy is worth nothing.
            let best = set.best(|t| {
                // A cursed one lowers a piece and takes none.
                cursed |= t.state.hero.ac > ac && worn(&t.state) == before;
                match ac - t.state.hero.ac {
                    _ if t.died() => Verdict::Never,
                    2.. => Verdict::Take,
                    gain @ 1.. => Verdict::Worth(gain.into()),
                    _ => Verdict::Never,
                }
            });
            let best = best.await;
            if cursed {
                // One left of a wish on bad Luck was tried in 260 sets, and the line given up.
                g.state.pack.learn(|i| {
                    if i.letter == Some(l) {
                        i.bless = Bless::Cursed;
                    }
                });
            }
            match best {
                None if cursed => Ok(()),
                Some(t) => g.replay(t.log).await.map(|_| ()),
                None => g.play(g.state.shifted(16, r"\e")).await,
            }
        }
        Chore::Genocide(_, word) => {
            g.keys(keys).await?;
            g.answer("class of monsters", format!(r"{word}\r")).await.map(|_| ())
        }
        Chore::Enhance => enhance(g).await,
        _ => g.keys(keys).await,
    }
}
