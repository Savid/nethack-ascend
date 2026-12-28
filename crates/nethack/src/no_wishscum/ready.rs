//! Whether a hero is geared well enough for the next part of the way: one table of what each part asks for. Whoever holds that goes on, and
//! waits for nothing better. What sends a hero down, what sends it on a trip for gear and what a save is worth all read this table.

use crate::data::{Class, Kind};
use crate::geom::Branch;
use crate::kit::Goal;
use crate::state::{Bless, Item, State};
use crate::text::Hunger;

/// A part of the way, by what it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Past Medusa to the Castle's wand.
    Castle,
    /// Through Gehennom to the Book and the ritual.
    Gehennom,
    /// The ritual itself.
    Ritual,
    /// Up with the Amulet, and over the Planes.
    Planes,
}

/// A thing that a part asks for.
struct Need {
    part: Part,
    what: &'static str,
    /// What it counts beside the others.
    weight: i64,
    /// Whether nobody gets through without it.
    least: bool,
    /// How much of it a hero holds, in hundredths.
    held: fn(&State) -> i64,
}

const fn need(part: Part, what: &'static str, weight: i64, least: bool, held: fn(&State) -> i64) -> Need {
    Need {
        part,
        what,
        weight,
        least,
        held,
    }
}

/// So much of what is enough, in hundredths.
fn of(held: i64, enough: i64) -> i64 {
    (100 * held / enough).clamp(0, 100)
}

fn whole(held: bool) -> i64 {
    100 * i64::from(held)
}

/// The table. Of 90 whole games those that came to the Castle with 13 scrolls or more had the Candelabrum within 18 minutes in 14 of 17, with 9
/// to 12 in 10 of 18, and with fewer in 15 of 50: a zap makes scrolls of charging of them. Armor and wands told a little, HP next to nothing.
const NEEDS: [Need; 19] = [
    need(Part::Castle, "something to dig with", 4, true, |s| whole(s.digs())),
    need(Part::Castle, "an instrument", 5, true, |s| whole(s.plays())),
    need(Part::Castle, "level 10", 3, false, |s| of(i64::from(s.hero.xl), 10)),
    need(Part::Castle, "scrolls", 4, false, |s| of(i64::from(s.papers()), 10)),
    need(Part::Castle, "armor", 2, false, |s| of(10 - i64::from(s.hero.ac), 13)),
    need(Part::Castle, "wands", 1, false, |s| of(i64::from(s.wands()), 6)),
    need(Part::Castle, "a meal", 1, false, |s| whole(s.provided())),
    need(Part::Gehennom, "a ring of polymorph control", 4, true, |s| {
        whole(s.chooses())
    }),
    need(Part::Gehennom, "charges of polymorph", 5, true, |s| {
        of(i64::from(s.bodies()), 6)
    }),
    need(Part::Gehennom, "scrolls", 4, false, |s| of(i64::from(s.papers()), 6)),
    // From saves with two scrolls of teleportation or more 12 of 24 heroes came to the next goal in five minutes, with one 6 of 15, and with
    // none 27 of 189.
    need(Part::Gehennom, "leaps", 4, false, |s| of(i64::from(s.leaps_held()), 2)),
    need(Part::Gehennom, "something to dig with", 2, false, |s| whole(s.digs())),
    need(Part::Gehennom, "a meal", 1, false, |s| whole(s.provided())),
    // In 130 games 1,723 lines began past the Book without one of these, for a quarter of the time there, and two came to the ritual: 49 did of the
    // 3,441 others. None of a hundred that were back in Vlad's Tower for candles had more of them after it.
    need(Part::Ritual, "seven candles", 1, true, |s| {
        whole(s.candled() || s.has_chests_left())
    }),
    need(Part::Ritual, "a Bell that rings", 1, true, |s| {
        let rings = |i: &Item| i.spe > 0;
        whole(s.pack.find(|i| i.kind == Kind::BELL_OF_OPENING).is_none_or(rings) || s.fills() > 0)
    }),
    need(Part::Ritual, "what lifts the curse of a relic", 1, true, |s| {
        whole(!s.jinxed() || s.may_lift())
    }),
    need(Part::Planes, "a ring of polymorph control", 4, true, |s| {
        whole(s.chooses())
    }),
    // With two charges or three on Dlvl 1 heroes reached Fire in 13 of 21, with four in 12 of 12, and with one in none of 13.
    need(Part::Planes, "charges of polymorph", 5, true, |s| {
        of(i64::from(s.bodies()), 4)
    }),
    need(Part::Planes, "a meal", 1, false, |s| whole(s.provided())),
];

/// How a hero stands to a part of the way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ready {
    /// How much it holds of all that the part asks for, in hundredths.
    pub share: u8,
    /// What it lacks, or has less than half of.
    pub lacks: Vec<&'static str>,
    /// Whether it lacks what nobody gets through without.
    pub barred: bool,
}

impl State {
    /// The part of the way that lies before it.
    pub fn part(&self) -> Part {
        match () {
            _ if self.pack.relics().amulet => Part::Planes,
            _ if self.reached.contains(&Goal::Wand) || self.in_gehennom() => Part::Gehennom,
            _ => Part::Castle,
        }
    }

    pub fn ready_for(&self, part: Part) -> Ready {
        let asked = || NEEDS.iter().filter(|n| n.part == part);
        let all: i64 = asked().map(|n| n.weight).sum();
        let held: i64 = asked().map(|n| n.weight * (n.held)(self)).sum();
        let short = || asked().filter(|n| (n.held)(self) < 50);
        Ready {
            share: (held / all.max(1)) as u8,
            lacks: short().map(|n| n.what).collect(),
            barred: short().any(|n| n.least),
        }
    }

    /// What there is no ritual without and it cannot come by any more, once it has the Candelabrum.
    pub fn unready_for_ritual(&self) -> Option<&'static str> {
        // Whoever took it may be caught yet, with the candles on it.
        let holds = self.reached.contains(&Goal::Candelabrum) && self.pack.relics().candelabrum;
        let due = self.ruleset.finds_gear && holds && !self.invoked();
        let ready = due.then(|| self.ready_for(Part::Ritual))?;
        ready.lacks.first().copied()
    }

    pub fn wands(&self) -> u32 {
        self.pack
            .sum(|i| i.kind.class() == Class::Wand && !i.name.contains("unpaid") && !self.stray(i))
    }

    /// The bodies it may yet take: a scroll of charging fills the wand to 4 at the least.
    fn bodies(&self) -> u32 {
        let wand = self.pack.holds(Kind::WAN_POLYMORPH);
        self.pack.charges(Kind::WAN_POLYMORPH) + if wand { 4 * self.fills() } else { 0 }
    }

    /// Whether it is short of the changes of body that a hero leaves the Castle with: the charges of its wand, and eight for each scroll that fills
    /// it. Of 88 heroes that had so many after the Quest 44 came to the Amulet, and 20 of 65 with fewer.
    pub fn wants_bodies(&self) -> bool {
        self.outfits() && self.short_of_bodies()
    }

    /// The same before its last wish too, which may be for them.
    pub fn short_of_bodies(&self) -> bool {
        const ENOUGH: u32 = 24;
        self.pack.charges(Kind::WAN_POLYMORPH) + 8 * self.fills() < ENOUGH
    }

    /// Whether each scroll is worth more to it as paper than as what it is: one more may become a scroll of charging. That is so from the Castle's
    /// wand on till it has the bodies that it needs.
    pub fn saves_paper(&self) -> bool {
        self.reached.contains(&Goal::Wand) && self.short_of_bodies()
    }

    /// Whether it has fewer scrolls than it keeps as paper beside those that charge its wand.
    pub fn wants_spare(&self) -> bool {
        self.papers().saturating_sub(self.fills()) < super::scribe::SPARE
    }

    /// Whether it has nothing to teleport by, for the way from the Castle on: of 67 heroes with that 40 did the ritual in half an hour, and 33 of 86
    /// without.
    pub fn wants_teleport(&self) -> bool {
        let wand = self.pack.charges(Kind::WAN_TELEPORTATION) > 0;
        self.outfits() && !self.strands() && !wand && !self.pack.holds(Kind::SCR_TELEPORTATION)
    }

    /// Whether it has all that the Castle's wand grants, and nothing behind it yet that takes more than that.
    pub fn outfits(&self) -> bool {
        self.grown_up() && self.in_branch(Branch::Doom) && !self.pack.relics().candelabrum
    }

    /// Whether it has fewer than `least` bodies left for the way through Gehennom, and no leap.
    pub fn runs_dry(&self, least: u32) -> bool {
        self.bodies() < least && self.leaps_held() == 0
    }

    /// What it has to go on by under the Sanctum's roof and on the way up: its bodies, and the potions that lift it a level.
    pub fn means(&self) -> u32 {
        self.bodies() + 2 * self.pack.count_of(Kind::POT_GAIN_LEVEL, Bless::Cursed)
    }

    /// Whether it can go for long where there is little to eat: it has a meal, or ate not long ago.
    pub fn provided(&self) -> bool {
        const SOON: i64 = 500;
        self.meal_here().is_some() || self.hero.hunger < Hunger::Hungry && self.hero.turn <= self.found.ate + SOON
    }
}
