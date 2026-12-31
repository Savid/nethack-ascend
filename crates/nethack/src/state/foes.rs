//! What the monsters in view may do to the hero.

use crate::data::Species;
use crate::geom::{Branch, Dir, Square};
use crate::map::route::{Reach, Way};
use crate::proto::reply::{Monster, Mood};
use crate::state::{Form, Item, Prop, State};
use crate::text::Conditions;

/// A death ray, a sleep ray or a dig reaches so far.
pub const RAY: u8 = 13;

impl Monster {
    pub fn hostile(&self) -> bool {
        self.mood == Mood::Hostile
    }

    pub fn is(&self, any: &[Species]) -> bool {
        self.species.is_some_and(|s| any.contains(&s))
    }

    pub fn class(&self) -> &'static str {
        self.species.map_or("", |s| s.info().class)
    }

    /// Whether it may harm a hero that leaves it alone: not a mold, a jelly or a worm's tail. A lichen only holds on.
    pub fn harms(&self) -> bool {
        self.hostile() && !self.quiet()
    }

    /// A hostile one that hurts only who hits it, as a mold does, or a thief asleep. A line that fell among a dozen nymphs struck
    /// one, and her scream woke the rest: they had its boots, its amulet and its sword.
    pub fn quiet(&self) -> bool {
        let idle = |s: Species| s != Species::LICHEN && s.info().hit == 0 && s.info().costs.is_empty();
        let asleep = self.still && self.steals();
        self.hostile() && (self.glyph == '~' || asleep || self.species.is_some_and(idle))
    }

    pub fn steals(&self) -> bool {
        self.class() == "NYMPH" || self.is(&[Species::LEPRECHAUN]) || self.name.contains("monkey")
    }

    /// Whether it lives in the water, and drowns who stands beside that.
    pub fn swims(&self) -> bool {
        self.class() == "EEL"
    }

    pub fn rider(&self) -> bool {
        self.is(&[Species::DEATH, Species::PESTILENCE, Species::FAMINE])
    }

    /// Whether its touch turns a bare hand to stone.
    pub fn stones(&self) -> bool {
        self.is(&[Species::COCKATRICE, Species::CHICKATRICE])
    }

    /// Whether it would turn to stone at the touch of a cockatrice (`monsters.h` `MR_STONE`; a golem only turns into another).
    pub fn petrifies(&self) -> bool {
        const PROOF: [&str; 10] = [
            "GOLEM",
            "GHOST",
            "VORTEX",
            "ELEMENTAL",
            "XORN",
            "PUDDING",
            "JELLY",
            "BLOB",
            "COCKATRICE",
            "LIGHT",
        ];
        let named = ["skeleton", "gargoyle", "black naga", "yellow dragon", "Juiblex"];
        self.species.is_some() && !PROOF.contains(&self.class()) && !named.iter().any(|n| self.name.contains(n))
    }

    /// Whether a written Elbereth does not hold it off.
    pub fn defies_elbereth(&self) -> bool {
        matches!(self.glyph, '@' | 'A') || self.name.contains("minotaur") || self.rider()
    }

    pub fn death_proof(&self) -> bool {
        self.species.is_some_and(death_proof)
    }
}

/// Whether a death ray does nothing to a kind: the undead, demons, Death alone of the Riders, and what resists magic (`mondata.c`
/// `resists_magm`). The mirror a Knight's nemesis carries gives it that, and so does the card of a Tourist's. Of 233 rays that
/// hit those two and the Caveman's none killed, while Ixoth cursed the hero's bag.
pub fn death_proof(s: Species) -> bool {
    const PROOF: [Species; 4] = [
        Species::DEATH,
        Species::IXOTH,
        Species::MASTER_OF_THIEVES,
        Species::CHROMATIC_DRAGON,
    ];
    s.is("M2_UNDEAD") || s.is("M2_DEMON") || s.is("MR_DEATH") || PROOF.contains(&s)
}

impl State {
    /// The monsters in view that may harm the hero, nearest first.
    pub fn foes(&self) -> impl Iterator<Item = &Monster> {
        // A mark of something unseen stays where it was: it is a foe only while it may still be beside the hero.
        // A Priest fought such a mark in 23 sets of copies while nothing hurt it.
        let harmless = self.ruleset.finds_gear && self.hero.struck.is_none_or(|t| self.hero.turn > t + 4);
        let gone = move |m: &Monster| m.glyph == 'I' && (harmless || m.at.dist(self.hero.at) > 1);
        self.view.monsters.iter().filter(move |m| m.harms() && !gone(m))
    }

    /// Those within `r` squares. An engulfer lists none: see [`State::pressed`].
    pub fn foes_in(&self, r: u8) -> impl Iterator<Item = &Monster> {
        let at = self.hero.at;
        self.foes().filter(move |m| m.at.dist(at) <= r)
    }

    /// Whether something that may harm the hero is within `r` squares, or holds it.
    pub fn pressed(&self, r: u8) -> bool {
        self.view.engulfed || self.foes_in(r).next().is_some()
    }

    /// Whether one within `r` squares is soon beside the hero, and not shut off by walls or boulders: a hero wished for 500 turns
    /// behind a row of them, a crowd on the other side, and drank and wore nothing it was granted.
    pub fn met(&self, r: u8) -> bool {
        self.view.engulfed || self.comes_near(r, |_| true)
    }

    /// Whether one of a kind is.
    pub fn reached_by(&self, kind: Species, r: u8) -> bool {
        self.comes_near(r, |m| m.is(&[kind]))
    }

    fn comes_near(&self, r: u8, of: impl Fn(&Monster) -> bool) -> bool {
        let all: Vec<&Monster> = self.foes_in(r).filter(|m| of(m)).collect();
        // Mostly nobody is, and a search of the level is dear.
        let Some(level) = self.level().filter(|_| !all.is_empty()) else {
            return !all.is_empty();
        };
        let boulders = self.boulders();
        let way = Way {
            avoid: &boulders,
            ..Way::default()
        };
        let far = 3 * u32::from(r);
        let near = Reach::within(level, self.hero.at, far, &way);
        all.iter().any(|m| near.cost(m.at).is_some_and(|c| c <= far))
    }

    /// Whether what stands beside the hero can cost it more than HP: a level, an item, its life in the water.
    pub fn danger_beside(&self) -> bool {
        let drain_proof = self.has(Prop::DrainResistance);
        // The most that one poisoning takes (`attrib.c` `poisoned`).
        const POISON: i32 = 34;
        let poison_proof = self.has(Prop::PoisonResistance) || self.hero.hp > POISON;
        self.foes_in(1).any(|m| {
            let costs = m.species.map_or(&[][..], |s| &s.info().costs);
            // A sphere explodes, and turns rings and wands to dust.
            let sphere = |s: Species| s.info().names.iter().any(|n| n.ends_with(" sphere"));
            // The Quest's nemesis has a blade that cuts a hero in two, whatever its HP. Killed from afar he drops it: a samurai
            // took it up, and cut one in two twice in three turns.
            m.class() == "EEL"
                || self.in_branch(Branch::Quest) && self.legs.blade.is_some() && self.legs.blade == m.species
                || m.is(&[self.hero.role.info().nemesis])
                || m.species.is_some_and(sphere)
                || costs.iter().any(|c| match *c {
                    "DRLI" => !drain_proof,
                    "DRST" | "DRDX" | "DRCO" => !poison_proof,
                    // Rust and rot take a point of armor. A caster has more than one spell, and curses are waited out.
                    "RUST" | "CORR" | "DCAY" | "SPEL" | "CLRC" | "SLEE" => false,
                    "PLYS" => !self.has(Prop::FreeAction),
                    _ => true,
                })
        })
    }

    pub fn monster_at(&self, s: Square) -> Option<&Monster> {
        self.view.monsters.iter().find(|m| m.at == s)
    }

    /// Whether a blow at it costs Luck, alignment or a friend: a pet, a peaceful one, or a unicorn of the hero's own
    /// kind. Or the hero's life: a green slime, with no fire at hand, and what drowns whoever stands by its water for the blow.
    pub fn spare(&self, m: &Monster) -> bool {
        // A hallucinating hero cannot tell the peaceful ones. What strikes it is not one of them.
        let struck = self.hero.struck.is_some_and(|t| self.hero.turn <= t + 3);
        // At the Quest's home one blow at a guardian turns them all, whoever struck it.
        let home = self.in_branch(Branch::Quest) && self.hero.place.level == 1;
        let unsure = self.hero.is(Conditions::HALLUCINATING) && (home || !struck);
        unsure
            || !m.hostile()
            || self.own_unicorn(m)
            || self.ruleset.finds_gear && m.swims() && !self.hero.is(Conditions::HELD)
            || m.is(&[Species::GREEN_SLIME]) && !crate::guard::slime_cure(self)
    }

    /// Where a floating eye is, which freezes whoever strikes it and sees.
    pub fn gazers(&self) -> Vec<Square> {
        let sees = !self.hero.is(Conditions::BLIND) && !self.view.engulfed && self.ruleset.finds_gear;
        let eyes = self
            .view
            .monsters
            .iter()
            .filter(|m| sees && m.is(&[Species::FLOATING_EYE]));
        eyes.map(|m| m.at).collect()
    }

    /// Whether one is there.
    pub fn gazes(&self, dir: Dir) -> bool {
        let at = self.hero.at.step(dir, 1);
        at.is_some_and(|at| self.gazers().contains(&at))
    }

    /// Whether a pudding stands there, of the two that a blow with iron makes two of (`uhitm.c` `hmon_hitmon_splitmon`). A Ranger with a pick-axe for a
    /// weapon came among five of them, had twenty about him, and lost thirteen lives and his mail to them.
    pub fn pudding(&self, at: Square) -> bool {
        const BOTH: [Species; 2] = [Species::BLACK_PUDDING, Species::BROWN_PUDDING];
        self.ruleset.finds_gear && self.monster_at(at).is_some_and(|m| m.is(&BOTH))
    }

    /// Whether one is beside the hero.
    pub fn by_pudding(&self) -> bool {
        self.hero.at.around().any(|(_, q)| self.pudding(q))
    }

    /// Whether what it has in hand would split the pudding there. What has no hands strikes with none.
    fn splits(&self, at: Square) -> bool {
        let hands = self.hero.form.is_none_or(Form::hands);
        hands && self.pudding(at) && self.pack.wielded().is_some_and(Item::iron)
    }

    /// Whether it lays down what it has in hand before it strikes there.
    pub fn bares_hand(&self, dir: Dir) -> bool {
        let at = self.hero.at.step(dir, 1);
        at.is_some_and(|at| self.splits(at)) && !self.pack.wielded().is_some_and(Item::cursed)
    }

    /// Whether its blows pass through the shade there: only silver strikes one, or what was made against the undead (`uhitm.c` `shade_miss`), and most
    /// of its bodies strike with neither.
    pub fn misses(&self, at: Square) -> bool {
        let shade = self.monster_at(at).is_some_and(|m| m.is(&[Species::SHADE]));
        let armed = matches!(self.hero.form, None | Some(Form::Titan | Form::Flayer));
        let strikes = |i: &Item| {
            ["silver ", "Grayswandir", "Sunsword"]
                .iter()
                .any(|n| i.name.contains(n))
        };
        self.ruleset.finds_gear && shade && !(armed && self.pack.wielded().is_some_and(strikes))
    }

    /// Whether it does best to walk away from the pudding there, which is slower than a hero: it has iron in hand, or nothing at all in its own body.
    pub fn leaves_pudding(&self, at: Square) -> bool {
        let fists = self.pack.wielded().is_none() && self.hero.form.is_none() && !self.martial();
        self.splits(at) || fists && self.pudding(at)
    }

    /// Whether it does so from who stands there, a pudding or a shade that it strikes for nothing.
    pub fn shuns(&self, at: Square) -> bool {
        self.misses(at) || self.leaves_pudding(at)
    }

    /// How many blows in a row it is safe to strike in a direction. The reader strikes on while the square shows the same letter:
    /// a peaceful roshi took a dead ninja's place there, and the blow at him made the whole Quest an enemy.
    pub fn blows(&self, dir: Dir) -> u8 {
        // The Quest's nemesis comes beside a hero in the middle of a fight, and his blade cuts it in two.
        let stalked = self.dungeon.bottom(Branch::Quest) == Some(self.hero.place)
            && self.killed(self.hero.role.info().nemesis).is_none();
        let most = if stalked { 2 } else { u8::MAX };
        let at = self.hero.at.step(dir, 1);
        let Some(foe) = at.and_then(|at| self.monster_at(at)) else {
            return most;
        };
        let alike = self
            .view
            .monsters
            .iter()
            .filter(|m| m.glyph == foe.glyph && self.spare(m));
        let near = alike.map(|m| m.at.dist(foe.at)).min();
        near.map_or(most, |d| d.saturating_sub(1).clamp(1, most))
    }

    /// Its kill costs 5 Luck, and below 0 every wish may come cursed.
    pub fn own_unicorn(&self, m: &Monster) -> bool {
        m.species == Some(self.hero.alignment.unicorn())
    }

    /// The nearest monster on the line from the hero in a direction, and whether one to spare is on it.
    pub fn in_line(&self, d: Dir, reach: u8) -> (Option<&Monster>, bool) {
        let at = self.hero.at;
        let on = |m: &&Monster| at.toward(m.at) == Some(d) && at.dist(m.at) <= reach;
        let mut line: Vec<&Monster> = self.view.monsters.iter().filter(on).collect();
        line.sort_by_key(|m| at.dist(m.at));
        (
            line.iter().copied().find(|m| m.harms()),
            line.iter().any(|m| self.spare(m)),
        )
    }
}
