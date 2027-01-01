//! The Quest of a hero that finds its gear: in poor armor, on foot or by its pick-axe. Each of a set of copies goes after what is
//! next on the level in a way of its own, past what stands about or through it, and the hero goes on as the one that came furthest
//! in good health.

use std::sync::Arc;
use std::time::Duration;

use super::live::{reveal, search, shifted, shows};
use super::{brawl, delve, flee, jump, loot, past, shape, shots};
use crate::copies::{Harm, Tried, Verdict, harms_between};
use crate::data::role::Role;
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, CELLS, Dir, Place, Spot, Square};
use crate::guard::Refusal;
use crate::kit::{Goal, XL};
use crate::legs::{lose, quest, stock};
use crate::look;
use crate::map::route::{Reach, Way, drowns, route};
use crate::map::{Door, Terrain};
use crate::moves::{SLIM, balks, clear_head, mend, pick_up, rest, take_portal, take_stairs, walk_until};
use crate::play::{Game, Halt, Stop, VAIN};
use crate::proto::Request;
use crate::proto::reply::Monster;
use crate::state::{Bless, Form, Item, Prop, Sighting, State};
use crate::text::{Conditions, Hunger};

const BELL: Kind = Kind::BELL_OF_OPENING;

const COPIES: usize = 24;
const DUELISTS: usize = 64;
/// Charges of the wand of polymorph that are kept for the nemesis.
const KEPT: u32 = 2;
/// Turns after which the nemesis, who was seen and has not come, is looked for too.
const STALE: i64 = 300;
/// Turns that he takes to come to a hero he has seen.
const COMES: i64 = 40;
/// Turns after which it gives up one whom it does not find, for a save of before it looked for him. That is time for two rounds of his level and
/// the two above it. A Caveman went about them for 14,000 turns, and from before he came there he had the Bell sooner.
const GONE: i64 = 2000;
/// Turns without a sight of him on his level after which it looks on the one above.
const CLIMBS: i64 = 400;
/// How many levels above his own it looks on.
const ABOVE: u8 = 2;
/// How long the copies of a leg play, and how much longer they are waited for. A leg that gains little ground is given that time once
/// more the next time, up to so many times: a long way with a crowd on it is only crossed whole.
const LEG: Duration = Duration::from_secs(3);
const WAIT: Duration = Duration::from_secs(5);
const SLOW: u8 = 3;
/// The turns a copy goes on for.
const TURNS: i64 = 400;
/// The hundredths of its HP it goes down a level with.
const READY: i32 = 75;

/// What it is after on the level it stands on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Aim {
    /// Whoever lets it in, at a square if that is known.
    Leader(Option<Square>),
    /// Whoever besieges him, for the level or the alignment that he asks for.
    Siege(Option<Square>),
    Down(Square),
    /// Through the floor.
    Dig,
    /// The stairs, up or down, that nobody has seen yet.
    Look(bool),
    Nemesis(Option<Square>),
    /// Where the nemesis fell.
    Bell,
    Up(Square),
    /// Out by the portal, at a square if that is known.
    Portal(Option<Square>),
}

fn undead(m: &Monster) -> bool {
    matches!(m.class(), "ZOMBIE" | "MUMMY" | "WRAITH" | "VAMPIRE" | "GHOST" | "LICH")
}

/// What a copy leaves to the game itself, which comes to a level first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Left {
    Nothing,
    Down,
    /// To a level that the hero fell past, or through the portal to one that it never saw.
    Up,
    Dig,
}

impl State {
    /// Whether it has given up the Quest, till it has the Castle's wand.
    fn quits(&self) -> bool {
        self.found.quits && !self.reached.contains(&Goal::Wand)
    }

    /// Whether it is on its way out: with the Bell, or since the Quest is not its errand yet, or no more. One that stepped into the
    /// portal by chance at level 10 stood on the first level for 19 minutes.
    pub fn homeward(&self) -> bool {
        let errand = self.quests() && self.reached.contains(&Goal::Xl);
        // With the wand behind it there is nothing left to do without the Bell.
        self.pack.holds(BELL) || !errand && !self.reached.contains(&Goal::Bell) && !self.reached.contains(&Goal::Wand)
    }

    /// Whether it is on the nemesis's level and still has to get the Bell from him.
    pub(super) fn duels(&self) -> bool {
        let fled = || self.fled_to() == Some(self.hero.place.level);
        self.in_branch(Branch::Quest) && !self.homeward() && (self.is_last() || fled())
    }

    /// The level above his own that the nemesis went to when he was hurt. Nothing moves on a level that the hero is not on: a Caveman whose
    /// dragon had gone up beside him looked for it on the last level for 9,000 turns. He also goes unseen: then it is where the hero looks next.
    fn fled_to(&self) -> Option<u8> {
        let last = self.dungeon.bottom(Branch::Quest)?.level;
        let his = self.sighting(self.foe());
        let unseen = his.is_none_or(|h| self.legs.quest.climbed.is_some_and(|t| h.turn <= t));
        if let Some(above) = self.legs.quest.above.filter(|_| unseen && self.bell_spot().is_none()) {
            return Some(above);
        }
        let his = his?;
        let there = his.at.place.branch == Branch::Quest && his.at.place.level < last;
        let missed = self.legs.quest.missed.is_some_and(|t| his.turn <= t);
        (there && !missed && self.bell_spot().is_none()).then_some(his.at.place.level)
    }

    /// Whether it had looked for the nemesis in vain when it was kept, and since then has not seen him.
    pub fn misses_him(&self) -> bool {
        let quest = &self.legs.quest;
        let seen = self.sighting(self.foe()).map(|h| h.turn);
        let vain = quest.climbed.is_some_and(|t| seen.is_none_or(|seen| seen <= t));
        self.in_branch(Branch::Quest) && !self.pack.holds(BELL) && self.bell_spot().is_none() && vain
    }

    /// Whether the nemesis does not come any more after it saw him, and its body would not see him if he did. Six of the thirteen make themselves
    /// invisible (`mcastu.c`), and of the bodies that it chooses only a mind flayer sees that. Cavemen and Knights went about his level as an
    /// arch-lich for 7,000 to 18,000 turns, while something cast spells at them.
    pub(super) fn veiled(&self) -> bool {
        let who = self.foe();
        let seen = self.sees(who, u8::MAX) || self.hero.form == Some(Form::Flayer) || self.has(Prop::SeeInvisible);
        let late = |s: &Sighting| s.at.place.branch == Branch::Quest && self.hero.turn > s.turn + COMES;
        self.duels()
            && self.bell_spot().is_none()
            && !seen
            && self.body() == Form::Flayer
            && self.sighting(who).is_some_and(late)
    }

    /// Whether a hero of its own body takes the flayer's for him, with a charge left to save its life by. All its armor stays on. A Caveman looked for a
    /// dragon that went unseen for 414 s, and 34 of his lives ended there.
    pub fn seeks_unseen(&self) -> bool {
        let spare = self.pack.charges(Kind::WAN_POLYMORPH) > 1 || self.charges();
        self.veiled() && self.bears_change() && spare
    }

    /// Whether it needs that body yet.
    pub fn sees_unseen(&self) -> bool {
        self.hero.form == Some(Form::Flayer) && self.duels() && self.bell_spot().is_none()
    }

    /// The body that it fights in here. A human in the flayer's eats the brains of his own kind, which costs 2 to 5 Luck in each turn of it
    /// and wakes all about him for good (`eat.c` `maybe_cannibal`). These two meet human foes all through their Quest: of 18 half left it
    /// with a Luck of -8 or less, and of 18 vampires three, with the Bell as often. The other roles keep theirs.
    fn body(&self) -> Form {
        match self.hero.role {
            Role::Samurai | Role::Tourist => Form::Vampire,
            _ => Form::Flayer,
        }
    }

    fn is_out(&self) -> bool {
        self.homeward() && !self.in_branch(Branch::Quest)
    }

    fn aim(&self) -> Option<Aim> {
        let level = self.level()?;
        let place = self.hero.place;
        let home = place.level == 1;
        let may = |thing: &str| self.soonest(self.may(thing));
        if self.homeward() {
            let up = self.soonest(level.ups()).or_else(|| may("up"));
            return Some(match up {
                _ if home => Aim::Portal(self.portal_here().or_else(|| may("portal"))),
                Some(up) => Aim::Up(up),
                None => Aim::Look(true),
            });
        }
        let role = self.hero.role.info();
        let seen = |who| self.view.monsters.iter().find(|m| m.is(&[who])).map(|m| m.at);
        // Who is out of sight may still stand where the hero saw him: the leader always does, though the map shows bare ground there, and a
        // nemesis that sleeps or waits. An Archeologist looked for his everywhere else for five minutes, and a Valkyrie for the Norn.
        let last = |who| {
            let at = self.sighting(who).filter(|s| s.at.place == place).map(|s| s.at.at);
            at.filter(|at| !self.legs.quest.searched.contains(at))
        };
        if home && !self.legs.quest.admitted {
            let short = self.legs.quest.refused.is_some_and(|had| self.hero.slain.len() <= had);
            if self.hero.xl < XL || short {
                let worth = |m: &&Monster| !self.spare(m) && (!short || m.species.is_some_and(|k| self.mends(k)));
                return Some(Aim::Siege(
                    self.soonest(self.foes().filter(worth).map(|m| m.at).collect()),
                ));
            }
            return Some(Aim::Leader(
                seen(role.leader).or_else(|| self.led()).or_else(|| may("leader")),
            ));
        }
        let who = self.foe();
        let fell = self.legs.holder(BELL).is_some_and(|h| h.dead);
        if fell || who == role.nemesis && self.killed(who).is_some() {
            // A Priest whom a scroll took two levels up from it stood there with all his HP for a minute.
            return Some(match self.bell_spot().map(|s| s.place.level) {
                // Not into a part of the Rogue's last level that has no way out.
                Some(to) if to > place.level && self.digs_here() && self.hero.role != Role::Rogue => Aim::Dig,
                Some(to) if to > place.level => self.descent(),
                Some(to) if to < place.level => {
                    let up = self.soonest(level.ups()).or_else(|| may("up"));
                    up.map_or(Aim::Look(true), Aim::Up)
                }
                _ => Aim::Bell,
            });
        }
        if self.fled_to().is_some_and(|to| to < place.level) {
            let up = self.soonest(level.ups()).or_else(|| may("up"));
            return Some(up.map_or(Aim::Look(true), Aim::Up));
        }
        if self.duels() {
            return Some(Aim::Nemesis(seen(who).or_else(|| last(who)).or_else(|| may("boss"))));
        }
        if let Some(at) = seen(who) {
            return Some(Aim::Nemesis(Some(at)));
        }
        // The Rogue's last level is in parts that nobody walks between (`Rog-goal.lua`). Those that fell into one had the Bell there, and
        // no way out with it: the stairs lead to the part that has them.
        let parts = self.hero.role == Role::Rogue && place.level > 3;
        if self.digs_here() && !parts {
            return Some(Aim::Dig);
        }
        Some(self.descent())
    }

    /// The stairs down, or the look for them.
    fn descent(&self) -> Aim {
        let place = self.hero.place;
        let real = |all: Vec<Square>| -> Vec<Square> {
            let sham = |at: &Square| self.found.sham.contains(&Spot { place, at: *at });
            all.into_iter().filter(|at| !sham(at)).collect()
        };
        let known = self.stairs(false).into_iter().map(|w| w.at).collect();
        let down = self
            .soonest(real(known))
            .or_else(|| self.soonest(real(self.may("down"))));
        down.map_or(Aim::Look(false), Aim::Down)
    }

    /// Where the hero saw its leader here. He never leaves that square, so no look at it that found nobody counts: a Caveman whose had been struck
    /// off so walked about for two minutes.
    fn led(&self) -> Option<Square> {
        let his = self.sighting(self.hero.role.info().leader)?;
        (his.at.place == self.hero.place).then_some(his.at.at)
    }

    /// The squares that a thing of the level may be at by NetHack's own map of it. That may lie one of several ways, and where the
    /// hero sees bare ground the thing is not.
    fn may(&self, thing: &str) -> Vec<Square> {
        let map = self.view.map();
        let bare = |at: &Square| {
            let drawn = map.as_ref().map_or(' ', |m| m.at(*at));
            *at == self.hero.at || matches!(drawn, '.' | '#' | '}' | '|' | '-' | '<')
        };
        let mut all = self.level().map_or(Vec::new(), |l| l.places(thing));
        all.retain(|at| !bare(at) && !self.legs.quest.searched.contains(at));
        all
    }

    /// The one of some squares that is soonest come to.
    fn soonest(&self, all: Vec<Square>) -> Option<Square> {
        let boulders = self.boulders();
        let way = Way {
            secrets: true,
            ..self.way(&boulders)
        };
        let near = Reach::new(self.level()?, self.hero.at, &way);
        all.into_iter()
            .min_by_key(|q| (near.cost(*q).unwrap_or(u32::MAX), q.dist(self.hero.at)))
    }

    /// How well it stands on its way through the Quest, for a hero that was on level `deepest` of it. One that fled from there is
    /// a little worse off than at its start, which was worth `base`.
    fn fares_on(&self, deepest: u8, base: i64) -> i64 {
        // The nemesis is as good as beaten once he is another.
        const CHANGED: i64 = 1500;
        let foe = self.foe();
        let changed = match () {
            () if self.homeward() || foe == self.hero.role.info().nemesis => 0,
            () if eludes(foe) => -CHANGED,
            () => CHANGED,
        };
        self.stage(deepest, base) - self.ails() + changed
    }

    /// Whether it still has to come by the Bell where that may be out of its reach for good: its nemesis is another, or fell and it hasn't got it.
    pub fn may_miss_bell(&self) -> bool {
        let gone = self.bell_spot().is_some() || self.foe() != self.hero.role.info().nemesis;
        self.ruleset.finds_gear && !self.homeward() && !self.reached.contains(&Goal::Bell) && gone
    }

    /// Whether it has met its nemesis and still has to come by the Bell. Once he fell he roams no more: whoever dies by the Bell that lies there may have
    /// it yet, and would have to slay him again.
    pub fn hunts_bell(&self) -> bool {
        let met = self.sighting(self.hero.role.info().nemesis).is_some() && self.bell_spot().is_none();
        self.ruleset.finds_gear && met && !self.homeward() && !self.reached.contains(&Goal::Bell)
    }

    fn stage(&self, deepest: u8, base: i64) -> i64 {
        const LEVEL: i64 = 4000;
        const FLED: i64 = 150;
        let leaves = self.homeward();
        if !self.in_branch(Branch::Quest) {
            return if leaves { 20 * LEVEL } else { base - 2 * FLED };
        }
        // He goes up to heal, and may fall there.
        let own = self.hero.place.level;
        let bell = self.bell_spot().filter(|_| !leaves);
        let after = !leaves && (bell.is_some() || self.fled_to().is_some_and(|to| to <= own));
        if !after && !leaves && own < deepest {
            return base - FLED;
        }
        let last = self.dungeon.bottom(Branch::Quest).filter(|_| after);
        let level = i64::from(last.map_or(own, |p| p.level));
        let apart = bell.map_or(0, |s| i64::from(s.place.level.abs_diff(own)));
        let h = &self.hero;
        let (aim, near) = (
            self.aim(),
            self.level().map(|l| {
                let boulders = self.boulders();
                let way = Way {
                    secrets: true,
                    ..self.way(&boulders)
                };
                Reach::new(l, h.at, &way)
            }),
        );
        let known = self.level().map_or(0, |l| l.known().count() as i64);
        let off = |to: Square| {
            let cost = near.as_ref().and_then(|n| n.cost(to)).map(i64::from);
            // What no way leads to is come to by more of the level, not by going up to the wall before it.
            let far = || 160 + (1500 - known).max(0) / 5 + i64::from(h.at.dist(to)) / 4;
            cost.map_or_else(far, |cost| cost.min(160))
        };
        // The map leaves it one of a few squares. To find that it is not the nearest brings the hero on, though the next is far: four
        // corners had stood out for a Tourist, and none of his copies went and looked into the first.
        let here = self.level();
        let shown = |to: Square| {
            let stairs = here.is_some_and(|l| l.stairs.iter().any(|w| w.at == to));
            stairs || self.monster_at(to).is_some() || self.portal_here() == Some(to)
        };
        let off = |thing: &str, to: Square| {
            let others = if shown(to) {
                0
            } else {
                self.may(thing).iter().filter(|at| **at != to).count()
            };
            off(to) + 160 * others as i64
        };
        let stage = match aim {
            Some(Aim::Leader(None)) => 300 + known.min(1500) / 3,
            Some(Aim::Leader(Some(to))) => 1000 - 10 * off("leader", to),
            Some(Aim::Siege(_)) => 500,
            Some(Aim::Look(false)) => 1500 + known.min(1500) / 3,
            Some(Aim::Dig) => 2000,
            Some(Aim::Down(to)) => 3000 - 10 * off("down", to),
            Some(Aim::Nemesis(None)) => 2500 + known.min(1500) / 3,
            Some(Aim::Nemesis(Some(to))) => 3000 - 6 * off("boss", to),
            Some(Aim::Bell) if self.sunk() => -LEVEL,
            Some(Aim::Bell) => 4500 - 6 * self.bell_at().map_or(0, |to| off("bell", to)),
            Some(Aim::Look(true)) => known.min(1500) / 3,
            Some(Aim::Up(to)) => 2000 - 10 * off("up", to),
            Some(Aim::Portal(to)) => 3000 - 10 * to.map_or(100, |to| off("portal", to)),
            None => 0,
        };
        // On its way to the level where he fell each one counts for less than the fight before did.
        let stage = if apart > 0 {
            3500 - 1200 * apart + stage / 3
        } else {
            stage
        };
        stage + LEVEL * if leaves { 19 - level } else { level }
    }

    /// Whether it can dig down where it is.
    fn digs_here(&self) -> bool {
        let picks = !self.clings() && self.pack.items.iter().any(|i| self.digs_with(i));
        self.level().is_some_and(|l| l.digs_down()) && (picks || self.digger().is_some())
    }

    /// Whether it fell onto a piece of the Quest's last level with lava or water all round, and has nothing to leave it by. A Valkyrie
    /// stood on one at full health for 15,000 turns, and starved.
    pub fn marooned(&self) -> bool {
        let leaves = || {
            let ring = self.pack.ring(Kind::RIN_LEVITATION) || self.alters() || self.bears_change();
            ring || self.pack.holds(Kind::SCR_TELEPORTATION) || self.pack.holds(Kind::POT_LEVITATION)
        };
        let Some(level) = self
            .level()
            .filter(|l| self.in_branch(Branch::Quest) && l.special.ends_with("-goal"))
        else {
            return false;
        };
        if self.hero.floats() || self.view.engulfed || leaves() {
            return false;
        }
        let near = Reach::new(level, self.hero.at, &self.way(&[]));
        let wet = |t| {
            matches!(
                t,
                Terrain::Lava | Terrain::LavaWall | Terrain::Water | Terrain::WaterWall
            )
        };
        let shut = |q: Square| q.around().all(|(_, n)| near.cost(n).is_some() || wet(level.terrain(n)));
        let on = |q: &Square| near.cost(*q).is_some();
        let leads = level.stairs.iter().any(|w| on(&w.at)) || level.places("boss").iter().any(on);
        !leads && (0..CELLS).map(Square::of_cell).filter(on).all(shut)
    }

    /// The square that it is on its way to on this level.
    fn heads_for(&self) -> Option<Square> {
        match self.aim()? {
            Aim::Down(to) | Aim::Up(to) | Aim::Leader(Some(to)) | Aim::Portal(Some(to)) | Aim::Nemesis(Some(to)) => {
                Some(to)
            }
            Aim::Bell => self.bell_at(),
            _ => None,
        }
    }

    /// Whether it is a few steps from what gets it off this level, with the HP to come there.
    fn arrives(&self) -> bool {
        const STEPS: u32 = 12;
        let out = matches!(self.aim(), Some(Aim::Up(_) | Aim::Down(_) | Aim::Portal(Some(_))));
        let boulders = self.boulders();
        let cost = |to| Reach::new(self.level()?, self.hero.at, &self.way(&boulders)).cost(to);
        out && !self.hero.below(35) && self.heads_for().and_then(cost).is_some_and(|n| n <= STEPS)
    }

    /// Where the Bell lies on this level: where he fell who had it. The Cyclops fell on another island of his level than his Healer stood on.
    fn bell_at(&self) -> Option<Square> {
        self.bell_spot()
            .filter(|at| at.place == self.hero.place)
            .map(|at| at.at)
    }

    fn bell_spot(&self) -> Option<Spot> {
        let holder = self.legs.holder(BELL).filter(|h| h.dead).map(|h| h.at);
        holder.or_else(|| self.fell(self.hero.role.info().nemesis))
    }

    /// Whether the Bell lies in lava or deep water, where nobody takes it from: Nalzok fell so, and his Priest looked for it till the line was
    /// given up.
    fn sunk(&self) -> bool {
        let under = |s: Spot| self.dungeon.level(s.place).is_some_and(|l| drowns(l.terrain(s.at)));
        !self.pack.holds(BELL) && self.bell_spot().is_some_and(under)
    }

    /// The keys that put it down elsewhere on its level, where no known way leads on, or a crowd stands before a long one. The stairs of the Wizard's
    /// third level lie within five walls, each with one hidden door (`Wiz-loca.lua`), and a Wizard with a wand of teleportation stood before the first
    /// till it starved. A Priest walked among the dead of his third level for 100 seconds, with four scrolls in his pack.
    pub fn blinks(&self) -> Option<String> {
        /// The charges that are for the climb, where no way is shut and it cannot say where to.
        const CLIMB: u32 = 4;
        let to = self.heads_for()?;
        let wand = |i: &Item| i.kind == Kind::WAN_TELEPORTATION && i.spe > 0;
        let scroll = |i: &Item| i.kind == Kind::SCR_TELEPORTATION && !i.cursed();
        let letter = |i: &Item| i.letter;
        let hands = self.hero.form.map_or(!self.hero.polymorphed, Form::hands);
        let wand = self.pack.find(wand).filter(|_| hands).and_then(letter);
        let sees = !self.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
        let held = self.pack.sum(scroll);
        // What its leaps to the Book and the ritual take it keeps, unless one zap makes another of its paper.
        let spare = sees && (held > self.leaps_due() || held > 0 && self.affords());
        let scroll = self
            .pack
            .find(scroll)
            .filter(|_| spare && self.crosses())
            .and_then(letter);
        if self.holds_fast() || wand.or(scroll).is_none() {
            return None;
        }
        let shut = self.parted(to);
        if !shut && !(self.crosses() && self.thronged(to)) {
            return None;
        }
        let sure = self.has(Prop::TeleportControl) && !self.hero.is(Conditions::ASTRAY);
        let zaps = shut || sure || self.pack.charges(Kind::WAN_TELEPORTATION) > CLIMB;
        let zap = wand.filter(|_| zaps).map(|l| format!("z{l}."));
        zap.or_else(|| scroll.map(|l| format!("r{l}")))
    }

    /// Whether nobody teleports on this level of the Quest: `noteleport` stands in each `*-strt.lua`, and of the last levels in the Rogue's and the
    /// Samurai's.
    fn holds_fast(&self) -> bool {
        let bars = matches!(self.hero.role, Role::Rogue | Role::Samurai) && self.is_last();
        self.hero.place.level == 1 || bars || self.barred.contains(&self.hero.place)
    }

    /// Whether this is the nemesis's own level.
    fn is_last(&self) -> bool {
        let goal = || self.level().is_some_and(|l| l.special.ends_with("-goal"));
        self.dungeon.bottom(Branch::Quest) == Some(self.hero.place) || goal()
    }

    /// Whether it is on one of the two levels that it cannot dig past: the third, whose floor is hard, and the nemesis's.
    fn crosses(&self) -> bool {
        const HARD: u8 = 3;
        self.in_branch(Branch::Quest) && (self.hero.place.level == HARD || self.is_last())
    }

    /// Whether a crowd stands about it, and the stairs that it is after are far.
    fn thronged(&self, to: Square) -> bool {
        const CROWD: usize = 3;
        const FAR: u32 = 10;
        let stairs = matches!(self.aim(), Some(Aim::Down(_) | Aim::Up(_)));
        let near = || {
            let way = Way {
                secrets: true,
                ..self.way(&[])
            };
            self.level()
                .and_then(|l| Reach::of(l, self.hero.at, to, &way))
                .is_some_and(|cost| cost <= FAR)
        };
        stairs && self.foes_in(3).filter(|m| m.hostile()).count() >= CROWD && !near()
    }

    /// Whether no way leads to a square, by hidden doors or with the lightest pack.
    fn parted(&self, to: Square) -> bool {
        let way = Way {
            secrets: true,
            slim: true,
            ..self.way(&[])
        };
        self.level().is_some_and(|l| route(l, self.hero.at, to, &way).is_none())
    }

    /// Whether hidden doors that no map tells of part it from what it is after in the Quest.
    pub(super) fn walled_off(&self) -> bool {
        self.in_branch(Branch::Quest) && self.heads_for().is_some_and(|to| self.parted(to))
    }

    /// Whether what it is after on this level lies behind a gap that its pack does not go through.
    fn squeezes(&self) -> bool {
        let Some(to) = self.heads_for() else {
            return false;
        };
        // A boulder is pushed out of the way or dug through.
        let way = Way {
            secrets: true,
            ..self.way(&[])
        };
        let leads = |slim| {
            let way = Way { slim, ..way };
            self.level().is_some_and(|l| route(l, self.hero.at, to, &way).is_some())
        };
        !leads(way.slim) && leads(true)
    }

    /// Whether it has a long way to go on a level that is no plain one. A xorn goes it through the rock, where few come after it: no wall
    /// of the Quest is closed to one (`dat/*-strt.lua` and so on).
    pub(super) fn wants_rock(&self) -> bool {
        const LONG: u32 = 25;
        let Some(level) = self.level().filter(|l| !l.special.is_empty()) else {
            return false;
        };
        let Some(to) = self.heads_for() else {
            return false;
        };
        // Water it cannot cross.
        let rock = Way {
            phases: true,
            ..self.way(&[])
        };
        let on_foot = route(level, self.hero.at, to, &self.way(&[]));
        self.chooses()
            && self.bares()
            && on_foot.is_none_or(|p| p.len() as u32 > LONG)
            && route(level, self.hero.at, to, &rock).is_some()
    }

    /// Whether it has a charge for another body. The last are for the nemesis: one hero had spent seven of eight on its way to him. But one
    /// that gets no nearer to him in its own body has no use for them: a Wizard kept his three for five minutes, in a crowd that he
    /// did not come through.
    fn spares(&self) -> bool {
        // On the way there one is still for him, since few beat him in their own body. Before him it is worth as much as one of the hero's.
        let his = self.foe() == self.hero.role.info().nemesis && (self.swallows() || !self.keeps_shape());
        let kept = match self.found.slow {
            0 | 1 => KEPT,
            _ => u32::from(!self.duels() || his),
        } + u32::from(self.hero.role == Role::Rogue);
        // The Healer's portal lies on an island, and only one that flies comes back to it (`Hea-strt.lua`).
        let last = u32::from(self.hero.role == Role::Healer && self.hero.place.level > 1);
        let kept = if self.homeward() { last } else { kept };
        self.homeward() && last == 0 || self.remakes() > kept
    }

    /// Whether no zap changes its nemesis: a dragon of all colours resists magic, and some carry an artifact that does it for them (`artilist.h`),
    /// which they pick up as soon as they have seen the hero.
    fn keeps_shape(&self) -> bool {
        use Role::{Archeologist, Caveman, Knight, Tourist};
        match self.hero.role {
            Caveman => true,
            Archeologist | Knight | Tourist => self.legs.quest.withstood.is_some(),
            _ => false,
        }
    }

    /// The charges that its way out takes: only a xorn comes from there to the Rogue's stairs up, and only one that flies over the moat round
    /// the Wizard's.
    fn fare(&self) -> u32 {
        u32::from(matches!(self.hero.role, Role::Rogue | Role::Wizard))
    }

    /// Whether a purple worm swallows its nemesis: not a dragon, nor a giant.
    fn swallows(&self) -> bool {
        use Role::{Caveman, Healer, Knight, Valkyrie};
        // That body bursts what a hero of its own wears: a Tourist lost his dragon's mail so, twice, and with it 44 points of armor.
        !self.stays() && !matches!(self.hero.role, Caveman | Healer | Knight | Valkyrie)
    }

    /// The HP that the last blows took from the nemesis, as far as their words tell.
    fn dealt(&self, who: Species) -> i64 {
        let named = |t: &&str| who.info().names.iter().any(|n| t.contains(n)) && t.starts_with("You ");
        let lines = self.view.messages.iter().flat_map(|m| m.split("  "));
        let worth = |t: &str| match () {
            _ if t.starts_with("You eat") => 8,
            _ if t.contains(" miss") || t.contains("feel") => 0,
            _ => 5,
        };
        lines.filter(named).map(worth).sum()
    }

    /// Whether another body would bring it to what only one that flies comes to.
    pub(super) fn wants_wings(&self) -> bool {
        self.chooses() && self.hangs_over()
    }

    /// Whether only one that flies comes to what it is after, as over the Healer's water, Lord Surtur's lava and the moat of the Wizard's
    /// third level.
    pub(super) fn hangs_over(&self) -> bool {
        // So it is in Gehennom's mazes whose walls are lava: an Archeologist stood three squares from the stairs down for six minutes.
        let down = || self.level()?.way(false).map(|w| w.at).filter(|_| self.in_gehennom());
        let Some(to) = self.heads_for().or_else(down) else {
            return false;
        };
        let way = Way {
            secrets: true,
            slim: true,
            ..self.way(&[])
        };
        let leads = |floats| {
            let way = Way { floats, ..way };
            self.level().is_some_and(|l| route(l, self.hero.at, to, &way).is_some())
        };
        !way.floats && !way.phases && !leads(false) && leads(true)
    }

    /// What it is worse off by than one that is whole and has nothing about it.
    fn ails(&self) -> i64 {
        let h = &self.hero;
        let hp = 100 * i64::from(h.hp) / i64::from(h.hp_max.max(1));
        let hurt = 2 * (85 - hp).max(0) + 4 * (55 - hp).max(0) + 12 * (30 - hp).max(0);
        let ill = h.is(Conditions::DEADLY) || h.polymorphed;
        let asked = self.view.prompt.is_some() || self.view.status.is_none();
        // What it wears and holds is what gets it to the end, and little of that is found again.
        let digs = self.pack.all().any(|i| i.kind.digs());
        let lulls = i64::from(self.pack.charges(Kind::WAN_SLEEP).min(4));
        // A god asked too often takes Luck.
        let blest = 150 * i64::from(h.favor.luck.min(0));
        // The nymphs of two Rogues' Quest took the ring that says what a charge makes of them, and with it their way out with the Bell.
        let each = if self.chooses() { 200 } else { 60 };
        let bodies = each * i64::from(self.shifter().map_or(0, |_| self.pack.charges(Kind::WAN_POLYMORPH)));
        90 * i64::from(h.ac) - blest - if digs { 300 } else { 0 } - 150 * lulls - bodies + hurt + self.risk()
            - 40 * self.kills.len() as i64
            + if ill { 600 } else { 0 }
            // An arch-lich sinks for some turns, and few got out: the line went on as such a copy three times beside the pool where Master Kaen fell.
            + if self.in_lava() { 3000 } else { 0 }
            + if asked { 3000 } else { 0 }
    }

    /// The wand of sleep it holds and the line to zap it along that puts most of those near to sleep, and how many. The Quest's
    /// nemesis counts for many: he is what the wand is for, and most of them do not resist it.
    fn lulls(&self, dozes: bool) -> Option<(char, Dir, usize)> {
        const FAR: u8 = 8;
        const HIS: usize = 10;
        let wand = |i: &crate::state::Item| i.kind == Kind::WAN_SLEEP && i.spe > 0;
        let l = self.pack.find(wand)?.letter?;
        let who = self.foe();
        let falls = |m: &&Monster| {
            let proof = m.species.is_some_and(|s| s.info().resists > 60);
            let his = m.is(&[who]);
            !(proof && !his || m.still && !(his && !dozes)) && self.clear_to(m.at)
        };
        let line = |d: Dir| {
            let on = self.foes_in(FAR).filter(falls);
            let on = on.filter(|m| self.hero.at.toward(m.at) == Some(d));
            on.map(|m| if m.is(&[who]) { HIS } else { 1 }).sum::<usize>()
        };
        let best = Dir::ALL.into_iter().map(|d| (line(d), d)).max_by_key(|(n, _)| *n)?;
        (best.0 > 0).then_some((l, best.1, best.0))
    }

    /// The wand of polymorph it holds and the line to the nemesis, while he is himself. One that `strains` takes an empty wand, too: one zap in
    /// 121 has a charge more, and where nothing happens the direction is a blow at him.
    fn reshapes(&self, strains: bool) -> Option<(char, Dir)> {
        const FAR: u8 = 7;
        let last = self.fare() as i16;
        let wand = |i: &crate::state::Item| i.kind == Kind::WAN_POLYMORPH && (i.spe > last || strains && i.spe == 0);
        let l = self.pack.find(wand)?.letter?;
        let him = self.hero.role.info().nemesis;
        let his = |m: &&Monster| m.is(&[him]) && self.clear_to(m.at);
        let at = self.foes_in(FAR).find(his)?.at;
        Some((l, self.hero.at.toward(at)?))
    }
}

/// Whether a shape of the nemesis is one to look for all over the Quest: what teleports, and the liches, which leave a fight that goes badly by the stairs.
/// Nalzok was made into one, and a Priest hunted him for 243 s and through 14 lives.
pub fn eludes(foe: Species) -> bool {
    foe.is("M1_TPORT") || foe.info().class == "LICH"
}

/// Whether its Quest is one to walk, and it has not given it up. The Healer's is all islands, his leader's too, and he waits for the ring
/// that floats him over, or a body that flies.
pub fn walks(s: &State) -> bool {
    !s.quits()
        && (s.hero.role != Role::Healer
            || s.pack.ring(Kind::RIN_LEVITATION)
            || s.alters() && s.chooses()
            || s.bears_change())
}

/// Gives the Quest up where its leader does not let the hero in for minutes, or it takes too long. Of 16 heroes that were let in without
/// the Castle's wand 9 took the Bell, 8 of them in two minutes. Five stood in there for 800 s or more, and one of them came to the wand.
pub fn tires(g: &mut Game) {
    const LET_IN: Duration = Duration::from_mins(4);
    const DONE: Duration = Duration::from_mins(12);
    const FIRST: Duration = Duration::from_mins(2);
    let now = g.clock.now();
    let since = *g.state.found.quested.get_or_insert(now);
    let long = match (g.state.reached.contains(&Goal::Wand), g.state.legs.quest.admitted) {
        (false, _) => FIRST,
        (true, true) => DONE,
        (true, false) => LET_IN,
    };
    if now > since + long && !g.state.found.quits && !g.state.pack.holds(BELL) {
        tracing::info!(text = %g.state.progress().summary, "it gives up the Quest");
        g.state.found.quits = true;
    }
}

/// Steps into the portal that is known. No copy is the first on the level behind it, so the game goes by itself.
pub async fn enter(g: &mut Game) -> Result<(), Halt> {
    if g.state.pressed(2) {
        brawl::out(g).await?;
    }
    take_portal(g).await
}

impl Role {
    /// Whether its Quest's relic does something for whoever carries it: it leaps, charges or steers a leap, sets foes at each other, or keeps off
    /// magic or blows (`artilist.h`). A Healer's would heal, and with it none of 20 came to the Book, where 6 did without.
    fn values_relic(self) -> bool {
        !matches!(
            self,
            Role::Samurai | Role::Priest | Role::Ranger | Role::Barbarian | Role::Healer
        )
    }

    /// Whether that relic keeps magic off whoever carries it, wears it or has it in hand (`artilist.h`): the spell of the liches and of Orcus, too, that
    /// eats armor away (`mcastu.c` `mcast_destroy_armor`).
    fn warded(self) -> bool {
        matches!(
            self,
            Role::Archeologist | Role::Caveman | Role::Knight | Role::Monk | Role::Tourist | Role::Wizard
        )
    }
}

/// Takes the relic of its own Quest along once it has the Bell. The nemesis takes it up as he sees it, so it lies where he fell. It knows its own
/// hero, whatever his side, and burns only one whom his god is angry with (`artifact.c` `touch_artifact`), so copies touch it first. The copy that
/// got the Bell has mostly walked on from there: of 24 heroes whose relic keeps magic off 13 left without it, and never tried. Says whether it has it.
async fn keepsake(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 16;
    /// Sets of copies each time, and how many times: what none of them brings is left behind.
    const SETS: usize = 2;
    const TRIES: u8 = 2;
    const EACH: Duration = Duration::from_secs(2);
    const NEAR: u32 = 12;
    let s = &g.state;
    let role = s.hero.role;
    let relic = role.info().relic;
    let fell = s.fell(role.info().nemesis).or_else(|| s.bell_spot());
    let shown = s.view.prompt.is_none() && !s.view.engulfed && !s.hero.is(Conditions::BLIND);
    let has = s.pack.all().any(|i| i.name.contains(relic));
    let due = shown && role.values_relic() && s.pack.holds(BELL) && !has && s.found.touched < TRIES && !g.copy;
    let here = fell.filter(|at| due && at.place == s.hero.place).map(|f| f.at);
    let Some((at, level)) = here.zip(s.level()) else {
        return Ok(false);
    };
    let near = || {
        let cost = Reach::new(level, s.hero.at, &s.way(&[])).cost(at);
        cost.is_some_and(|n| n <= NEAR)
    };
    if !role.warded() && !near() {
        return Ok(false);
    }
    g.state.found.touched += 1;
    let from = g.state.clone();
    let mut burns = false;
    let mut judge = |t: &Tried<bool>| {
        burns |= matches!(t.out, Ok(true));
        let has = t.state.pack.items.iter().any(|i| i.name.contains(relic));
        match t.out {
            Ok(false) if has && !t.died() => Verdict::Worth(i64::from(t.state.hero.hp) - t.state.robbed_of(&from) / 10),
            _ => Verdict::Never,
        }
    };
    let (turn, mut best) = (g.state.hero.turn, None);
    for n in 0..SETS {
        let set = g.copies_from(n * COPIES, COPIES, "the relic of its Quest", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                if c.state.hero.at != at {
                    walk_until(c, at, "the relic of its Quest", |_| false).await?;
                }
                pick_up(c, &[relic]).await?;
                // It asks before it takes up what weighs a little more.
                c.answer("Continue?", "y").await?;
                Ok(c.state.view.messages.iter().any(|m| m.contains("blasted by")))
            })
        });
        best = set.within(EACH).best(&mut judge).await;
        if best.is_some() {
            break;
        }
    }
    if burns {
        g.state.found.touched = TRIES;
    }
    let took = best.is_some();
    if let Some(best) = best {
        g.replay(best.log).await?;
    }
    tracing::info!(relic, took, burns, turns = g.state.hero.turn - turn, said = ?g.state.view.messages, text = %g.state.progress().summary, "the relic of its Quest");
    Ok(took)
}

/// Goes from the Quest straight to the Castle by the Eye of the Aethiopica: invoked, it opens a portal to the deepest level that its Wizard has been
/// to in the dungeon he names (`artifact.c` `invoke_create_portal`). Says whether he went.
async fn portal(g: &mut Game) -> Result<bool, Halt> {
    let s = &g.state;
    let eye = |i: &Item| i.name.contains("Eye of the Aethiopica") && !i.on();
    let shown = s.view.prompt.is_none() && !s.view.engulfed && !s.hero.is(Conditions::BLIND);
    // The last wish is wrested above Medusa, and one that came to the Castle with it still in the wand went about there for minutes.
    let past = s.grown_up() && s.dungeon.special("castle").is_some();
    let due = shown && past && !g.copy && s.pack.holds(BELL) && s.hero.turn >= s.found.tired;
    let Some(l) = s.pack.find(eye).filter(|_| due).and_then(|i| i.letter) else {
        return Ok(false);
    };
    let from = s.hero.place;
    g.state.found.tired = s.hero.turn + shape::RESTS;
    g.keys(format!(r"#invoke\r{l}")).await?;
    let named = |(k, name): (char, &str)| name.contains("Dungeons of Doom").then_some(k);
    let doom = g.state.view.menu().into_iter().find_map(named);
    match doom {
        Some(k) => g.keys(format!(r"{k}\r")).await?,
        None if g.state.view.prompt.is_some() || g.state.view.status.is_none() => g.keys(r"\e").await?,
        None => {}
    }
    let went = g.state.hero.place != from;
    tracing::info!(went, to = ?g.state.hero.place, said = ?g.state.view.messages, text = %g.state.progress().summary, "a portal out of the Quest");
    Ok(went)
}

/// Goes on through the Quest.
pub async fn on(g: &mut Game) -> Result<(), Halt> {
    tires(g);
    if !g.copy && loot::reshoe(g).await? {
        return Ok(());
    }
    if keepsake(g).await? || portal(g).await? || jump::home_by_orb(g).await? {
        return Ok(());
    }
    let place = g.state.hero.place;
    let Some(aim) = g.state.aim() else {
        return Err(Stop::NoWay("the Quest's next goal".to_owned()).into());
    };
    if g.state.sunk() {
        g.state.hunts(BELL);
        return Err(lose(g, BELL));
    }
    if let Aim::Down(at) = aim
        && g.state.hero.at == at
        && !g.state.hero.below(READY)
    {
        let went = take_stairs(g, at, false).await;
        if g.state.hero.place == place && g.state.hero.at == at && !g.state.hero.is(Conditions::LEVITATING) {
            g.state.found.sham.push(Spot { place, at });
        }
        return went;
    }
    // What it neither wears nor needs stays on this side of a gap that its pack does not go through. Else each of its copies has to lay that down
    // for itself, a turn a thing, at every fourth step with nobody beside it.
    let free = g.state.view.prompt.is_none() && !g.state.view.engulfed && !g.state.pressed(1);
    if free && g.state.pack.weight() > SLIM && g.state.squeezes() {
        let (turn, weight, suit) = (
            g.state.hero.turn,
            g.state.pack.weight(),
            g.state.pack.armor(Slot::Suit).is_some(),
        );
        let went = loot::slim(g, SLIM).await;
        if suit && g.state.pack.armor(Slot::Suit).is_none() {
            g.state.sheds_armor();
        }
        tracing::info!(?went, from = weight, to = g.state.pack.weight(), text = %g.state.progress().summary, "it lays down what keeps it from a gap");
        if !matches!(went, Err(Halt::Refused(_))) {
            went?;
        }
        if g.state.hero.turn > turn {
            return Ok(());
        }
        // A cursed suit stays on, and is most of what it weighs. A xorn's body bursts that, and goes through the rock itself: a Caveman stood between two
        // boulders for 188 s, his pick-axe kept from his hand by a cursed club.
        let mailed = g.state.pack.armor(Slot::Suit).is_some() && g.state.pack.weight() > SLIM;
        if mailed && g.state.chooses() {
            // It gets nowhere with that on, whatever the last leg gained ([`State::bares`]).
            g.state.found.slow = g.state.found.slow.max(2);
        }
        if mailed && g.state.chooses() && shape::turn(g, Form::Xorn).await? {
            tracing::info!(weight = g.state.pack.weight(), text = %g.state.progress().summary, "out of the suit that keeps it from a gap");
            return Ok(());
        }
    }
    // Where he went up to he is no more.
    if aim == Aim::Nemesis(None) && g.state.fled_to().is_some() && g.state.found.slow >= 2 {
        let seen = g.state.sighting(g.state.foe()).map(|s| s.turn);
        g.state.legs.quest.missed = seen;
        // A Caveman's dragon stood two levels above his own, and four times it turned back on the one between.
        let last = g.state.dungeon.bottom(Branch::Quest).map_or(0, |p| p.level);
        let first = place.level > 2 && place.level + ABOVE > last;
        // One that it saw since it went up, and here, went on up.
        let fled = place.level > 1 && seen > g.state.legs.quest.climbed;
        g.state.legs.quest.above = (first || fled).then(|| place.level - 1);
        if g.state.legs.quest.above.is_some() {
            g.state.legs.quest.climbed = Some(g.state.hero.turn);
        }
        g.state.found.slow = 0;
        return Ok(());
    }
    // No way leads up from here.
    let vain = g.state.found.slow >= SLOW;
    if matches!(aim, Aim::Up(_) | Aim::Look(true)) && g.state.legs.quest.above.is_some() && vain {
        g.state.legs.quest.above = None;
        g.state.found.slow = 0;
        return Ok(());
    }
    let since = |s: &State| {
        let his = s.sighting(s.foe()).filter(|h| h.at.place.branch == Branch::Quest);
        his.map(|h| h.turn).max(s.legs.quest.unveiled)
    };
    let unveils = g.state.veiled()
        && if g.state.stays() {
            !g.copy && g.state.seeks_unseen() && shape::freely(g, |g| Box::pin(shape::turn(g, Form::Flayer))).await?
        } else {
            (g.state.morphs() || g.state.spares()) && shape::turn(g, Form::Flayer).await?
        };
    if unveils {
        if g.state.sighting(g.state.foe()).map(|s| s.turn) == since(&g.state) {
            g.state.legs.quest.unveiled = Some(g.state.hero.turn);
        }
        return Ok(());
    }
    if aim == Aim::Nemesis(None) {
        let turn = g.state.hero.turn;
        let seen = g.state.sighting(g.state.foe()).map(|h| h.turn);
        let from = g.state.legs.quest.sought.filter(|t| seen <= Some(*t)).unwrap_or(turn);
        g.state.legs.quest.sought = Some(from);
        if turn > from + GONE {
            tracing::info!(his = ?g.state.sighting(g.state.foe()), text = %g.state.progress().summary, "the nemesis does not come any more");
            g.state.hunts(BELL);
            return Err(lose(g, BELL));
        }
    }
    // What he became is weak, and falls to whatever strikes it in the dark. A Samurai looked for a gray ooze for 8,000 turns, whose glob he had
    // walked over: the Bell lies about where it was last seen, or an earlier save has him.
    let foe = g.state.foe();
    let last = g.state.sighting(foe).map(|s| s.at);
    if aim == Aim::Nemesis(None)
        && foe != g.state.hero.role.info().nemesis
        && g.state.found.slow >= SLOW
        && let Some(at) = last
    {
        tracing::info!(?foe, ?at, "what the nemesis became is taken for dead");
        g.state.legs.felled(foe, at);
        g.state.found.slow = 0;
        return Ok(());
    }
    // Of eight that were found after a long hunt seven stood on a level above their own, two of them on the second.
    if aim == Aim::Nemesis(None) && g.state.dungeon.bottom(Branch::Quest) == Some(place) {
        let turn = g.state.hero.turn;
        let from = since(&g.state).max(g.state.legs.quest.climbed);
        if g.state.found.slow >= SLOW || from.is_some_and(|t| turn > t + CLIMBS) {
            tracing::info!(his = ?g.state.sighting(foe), text = %g.state.progress().summary, "it looks for the nemesis on the level above");
            g.state.legs.quest.above = Some(place.level - 1);
            g.state.legs.quest.climbed = Some(turn);
            g.state.found.slow = 0;
            return Ok(());
        }
    }
    if aim == Aim::Portal(None) {
        return past::portal(g).await;
    }
    if jump::home(g).await? {
        g.state.found.slow = 0;
        return Ok(());
    }
    // A xorn has few HP to lose in the open before it is in the rock.
    let near = g.state.pressed(4) || g.state.sees(g.state.foe(), 9);
    let spare = g.state.spares();
    if g.state.hero.form.is_none() && !near && spare && g.state.wants_rock() && shape::turn(g, Form::Xorn).await? {
        return Ok(());
    }
    if aim == Aim::Dig {
        match delve::through(g).await? {
            delve::Ended::Through => return Ok(()),
            // Of the levels below its home only the third and the last have such a floor (`dungeon.lua`). Those that did not know it there
            // looked for a way on down for minutes, beside the nemesis.
            delve::Ended::Hard if place.level > 4 => {
                let goal = format!("{}-goal", g.state.hero.role.code());
                Arc::make_mut(&mut g.state.dungeon).names(place, &goal);
                return Ok(());
            }
            _ => {}
        }
    }
    // Past a level with a hard floor a cursed scroll takes it one time in two (`teleport.c` `random_teleport_level`). A Priest with four walked
    // about the graves of his third level for five minutes. The last two are for the leap from Vlad's Tower, if it gets on without them.
    let spare = g.state.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed) > 2 || g.state.found.slow >= SLOW;
    let calm = g.state.view.prompt.is_none() && !g.state.view.engulfed && !g.state.hero.is(Conditions::BLIND);
    if matches!(aim, Aim::Down(_) | Aim::Look(false))
        && g.state.found.slow >= 2
        && spare
        && place.level > 1
        && calm
        && let Some(l) = g.state.jumper()
    {
        // With teleport control it asks to what level, and counts from the Quest's first. No answer means nowhere: nine of nine such scrolls went
        // for nothing.
        jump::read(g, l, Some(i16::from(place.level) + 1)).await?;
        tracing::info!(from = place.level, to = g.state.hero.place.level, said = ?g.state.view.messages, "a jump in the Quest");
        g.state.found.slow = 0;
        if g.state.hero.place != place {
            return Ok(());
        }
    }
    // What stands in the way for long is beaten a few turns at a time, by the best of many tries at each.
    if g.state.found.slow >= 2 && g.state.pressed(1) && !g.state.view.engulfed {
        g.state.found.slow = 1;
        if spare && g.state.hero.form.is_none() && shape::turn(g, g.state.body()).await? {
            return Ok(());
        }
        match brawl::out(g).await {
            Err(Halt::Stopped(_)) => {}
            fought => return fought,
        }
    }
    // What its copies did not find where he fell is gone, and the game itself has to look to know that. A Knight looked for the Bell for
    // 8,000 turns, till it starved.
    if aim == Aim::Bell && g.state.found.slow >= SLOW && !g.state.pressed(3) {
        return quest::bell(g).await;
    }
    // It may have been wrong about the stairs that it did not get down by.
    if matches!(aim, Aim::Look(_)) && g.state.found.slow >= 2 && g.state.found.sham.iter().any(|s| s.place == place) {
        g.state.found.sham.retain(|s| s.place != place);
        g.state.found.slow = 0;
        return Ok(());
    }
    // Its copies look for a way where they walk. A hidden one takes the search that finds the stairs elsewhere: an Archeologist with the
    // Bell walked about below the stairs for 20,000 turns.
    if matches!(aim, Aim::Look(_)) && g.state.found.slow >= 2 && !g.state.pressed(3) {
        let known = g.state.mapped();
        let searched = search(g).await;
        if g.state.mapped() > known {
            g.state.found.slow = 0;
        }
        return searched;
    }
    // Nor do its copies keep in mind where they searched for a hidden door before the stairs that it knows of. One such search, and then they
    // go on as before.
    if g.state.found.slow == 2 && !g.state.pressed(3) && g.state.walled_off() {
        g.state.found.slow = SLOW;
        let searched = search(g).await;
        if !g.state.walled_off() {
            g.state.found.slow = 0;
        }
        return searched;
    }
    if transform(g).await? {
        return Ok(());
    }
    let from = g.state.clone();
    let long = LEG * u32::from(1 + g.state.found.slow);
    let until = g.clock.now() + long;
    let base = from.stage(place.level, 0);
    // A fight with the nemesis is over in some turns, and each of them is chosen from many.
    let duel = !from.homeward() && from.sees(from.foe(), 3) && from.found.slow < SLOW;
    let (copies, turns) = if duel { (DUELISTS, 12) } else { (COPIES, TURNS) };
    let set = g.copies(copies, "the Quest", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let mut marks = Vec::new();
            let out = pursue(c, i, until, turns, base, &mut marks).await;
            let left = match out {
                Ok(left) => left,
                // It came to a stand, and what it did before is as good as it was.
                Err(Halt::Lost(why)) if why == VAIN => Left::Nothing,
                Err(Halt::Over(_) | Halt::Lost(_)) => {
                    // The copy's end is told by its marks.
                    return Ok((Left::Nothing, marks, Some(c.state.hero.turn)));
                }
                Err(_) => Left::Nothing,
            };
            Ok((left, marks, None))
        })
    });
    let start = from.hero.turn;
    let best_mark = move |t: &Tried<Came>| {
        /// Turns before its end that make a moment a bad one.
        const DOOMED: i64 = 60;
        let (left, marks, died) = t.out.as_ref().ok()?;
        let last = marks.last().map_or(0, |m| m.worth);
        // Where the copy that went on from there fared worse, another would too.
        let price = |m: &Mark| match died {
            Some(end) => 500 + (DOOMED - (end - m.turn)).max(0) * 25,
            None => (m.worth - last).max(0) * 3 / 4,
        };
        let fair = |m: &&Mark| m.steps > 0 && died.is_none_or(|end| m.turn + 4 <= end);
        let new = |m: &&Mark| m.turn > start || *left != Left::Nothing;
        let marks = marks.iter().filter(fair).filter(new);
        // A turn or two at a time it gets nowhere.
        let short = |m: &Mark| if duel { 0 } else { 8 * (40 - (m.turn - start)).max(0) };
        marks.map(|m| (m.worth - price(m) - short(m), m.turn, m.steps)).max()
    };
    let (ails, held) = (from.ails(), from.pack.holds(BELL));
    let judge = |t: &Tried<Came>| {
        let Some((worth, _, steps)) = best_mark(t) else {
            return Verdict::Never;
        };
        // One that is through in good health is not bettered by much.
        let left =
            t.out.as_ref().is_ok_and(|o| o.0 != Left::Nothing) || t.state.pack.holds(BELL) && !held || t.state.is_out();
        let sound = steps == t.log.len()
            && t.state.ails() <= ails + 60
            && !t.state.hero.below(READY)
            && t.state.forfeits(&from) == 0
            && t.state.leaps_lost(&from) == 0;
        if left && sound {
            Verdict::Take
        } else {
            Verdict::Worth(worth)
        }
    };
    let best = set.within(long + WAIT).best(judge).await;
    let Some((worth, best, steps)) = best.and_then(|t| best_mark(&t).map(|m| (m.0, t, m.2))) else {
        tracing::info!(?aim, text = %g.state.progress().summary, foes = %g.state.about(), "no copy came further in the Quest");
        if g.state.pressed(2) {
            return brawl::out(g).await;
        }
        if g.state.legs.quest.above.is_some() {
            g.state.found.slow = (g.state.found.slow + 1).min(SLOW);
        }
        g.play(Request::search(10)).await?;
        return search(g).await;
    };
    let left = best.out.as_ref().map_or(Left::Nothing, |o| o.0);
    let whole = steps == best.log.len();
    let mut log = best.log;
    log.truncate(steps);
    let same = g.replay(log).await?;
    if g.state.pack.armor(Slot::Suit).is_none() && from.pack.armor(Slot::Suit).is_some() && from.squeezes() {
        g.state.sheds_armor();
    }
    let gained = g.state.stage(place.level, base) - base;
    g.state.found.slow = if gained > 200 {
        0
    } else {
        (g.state.found.slow + 1).min(SLOW)
    };
    if same {
        g.state.legs.quest.searched = best.state.legs.quest.searched;
        g.state.legs.quest.refused = best.state.legs.quest.refused;
    }
    tracing::info!(?aim, ?left, foe = ?g.state.foe(), shapes = g.state.pack.charges(Kind::WAN_POLYMORPH), form = ?g.state.hero.form, copy = best.index, turns = g.state.hero.turn - from.hero.turn, worth, text = %g.state.progress().summary, harms = ?harms_between(&from, &g.state), his = ?g.state.sighting(g.state.foe()).map(|s| (s.at, s.turn)), foes = %g.state.about(), "a leg of the Quest");
    if !whole || !same || g.state.hero.place != place {
        return Ok(());
    }
    if left != Left::Nothing {
        g.state.legs.quest.searched.clear();
    }
    match left {
        Left::Nothing => Ok(()),
        Left::Up if g.state.hero.place.level == 1 => take_portal(g).await,
        Left::Up => {
            let at = g.state.hero.at;
            match take_stairs(g, at, true).await {
                Err(Halt::Stopped(why)) => tracing::info!(?why, said = ?g.state.view.messages, "no way up"),
                went => went?,
            }
            Ok(())
        }
        Left::Down => {
            let at = g.state.hero.at;
            // Afloat it goes down no stairs, and a Healer that had tried took them for a thing that only looks like some. It looked for others
            // for 3,000 turns.
            match take_stairs(g, at, false).await {
                Err(Halt::Stopped(_)) => {}
                went => went?,
            }
            if g.state.hero.place == place && !g.state.hero.is(Conditions::LEVITATING) {
                g.state.found.sham.push(Spot { place, at });
            }
            Ok(())
        }
        Left::Dig => match stock::dig(g).await {
            Err(Halt::Stopped(_)) => Ok(()),
            dug => dug,
        },
    }
}

/// Spends a charge of polymorph on the nemesis while he is near. Some copies become a purple worm and swallow him, where he is small enough.
/// The others zap him: one zap in 25 that he does not withstand kills him at once (`zap.c` `bhitm`), and the rest make another monster of
/// him, most of them weaker. Says whether he is dead or another.
async fn transform(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const STEPS: usize = 8;
    /// Turns after which it tries again what came to nothing.
    const AGAIN: i64 = 60;
    let s = &g.state;
    let him = s.hero.role.info().nemesis;
    let (swallows, proof) = (s.swallows(), s.keeps_shape());
    let spent = proof && !swallows || s.legs.quest.withstood.is_some_and(|t| s.hero.turn < t + AGAIN);
    let calm = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed;
    let able = s.shifter().is_some() || swallows && s.hero.form == Some(Form::Worm);
    let there = able && s.sees(him, 9) && s.foe() == him;
    if spent || !calm || !there || s.homeward() || s.killed(him).is_some() {
        return Ok(false);
    }
    let done = move |s: &State| s.killed(him).is_some() || s.foe() != him;
    let set = g.copies(COPIES, "another nemesis", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            let zaps = !proof && i % 4 < 2 && c.state.pack.charges(Kind::WAN_POLYMORPH) > c.state.fare();
            if swallows && !zaps {
                return Ok(shape::swallow(c, him, BELL, i % 4 != 2).await? || done(&c.state));
            }
            for _ in 0..STEPS {
                if let Some((l, dir)) = c.state.reshapes(false) {
                    c.keys(format!("z{l}{}", dir.key())).await?;
                    if done(&c.state) {
                        return Ok(true);
                    }
                    continue;
                }
                if c.state.shifter().is_none() || c.state.view.prompt.is_some() {
                    break;
                }
                // He is hit only along a line, and comes to the hero by himself.
                let at = c.state.sighting(him).map(|s| s.at.at);
                let lined = |q: Square| at.is_some_and(|to| q.toward(to).is_some());
                let free = |q: Square| c.state.bare(q) && c.state.monster_at(q).is_none();
                let aside = c.state.hero.at.around().find(|(_, q)| free(*q) && lined(*q));
                match aside.filter(|_| i % 3 != 0) {
                    Some((dir, _)) => c.keys(dir.key()).await?,
                    None => c.play(Request::search(1)).await?,
                }
            }
            Ok(done(&c.state))
        })
    });
    let from = g.state.clone();
    let judge = |t: &Tried<bool>| {
        let s = &t.state;
        let worse = s.ails() + lost(&from, s);
        let foe = s.foe().info();
        match t.out {
            Ok(true) if t.died() || s.sunk() || s.killed(him).is_none() && eludes(s.foe()) => Verdict::Never,
            Ok(true) if s.killed(him).is_some() => Verdict::Worth(5000 - worse),
            // A Barbarian let his mail burst to swallow him, where a zap made a newt of him, and did not come home without it.
            Ok(true) => Verdict::Worth(5000 - worse - 150 * i64::from(foe.level) - 10 * i64::from(foe.hit)),
            _ => Verdict::Never,
        }
    };
    let Some(best) = set.best(judge).await else {
        g.state.legs.quest.withstood = Some(g.state.hero.turn);
        tracing::info!(?him, "he withstands every zap");
        return Ok(false);
    };
    g.replay(best.log).await?;
    tracing::info!(?him, dead = g.state.killed(him).is_some(), foe = ?g.state.foe(), hp = g.state.hero.hp, "another nemesis");
    Ok(true)
}

/// What a copy leaves to do, how it stood on the way, and the turn it died in.
type Came = (Left, Vec<Mark>, Option<i64>);

/// How a copy stood after a step of its own.
#[derive(Clone, Copy, Debug)]
struct Mark {
    turn: i64,
    worth: i64,
    steps: usize,
}

/// What a copy has lost of its gear counts against it. Its armor class and Luck are counted by themselves.
fn lost(from: &State, now: &State) -> i64 {
    /// A scroll of charging. In 11 of 710 sets the hero went on as a copy that had lost some there, up to seven at once, and nothing told of it.
    /// One of teleportation counts as much: it is a leap, and takes a scroll of charging to make anew.
    const SCROLL: i64 = 150;
    /// And one of any kind it needs that is wet: a zap makes one kind again of all of them. A Healer went under in most legs of his Quest.
    const WET: i64 = 50;
    let harms = harms_between(from, now);
    let costs = harms.iter().map(|h| match h {
        Harm::Lost(k) if k.class() == Class::Armor => 200,
        Harm::Lost(_) => 100,
        Harm::Cursed(_) => 50,
        Harm::Levels(n) => 500 * i64::from(*n),
        Harm::Lycanthropy => 600,
        _ => 0,
    });
    // Poison takes HP for good, and the longer it stays the more of what lives there comes at it.
    costs.sum::<i64>()
        + brawl::SHOES * i64::from(now.barefoot(from))
        + SCROLL * (now.forfeits(from) + now.leaps_lost(from))
        + WET * (i64::from(now.soaked(from)) - now.leaps_lost(from)).max(0)
        + (now.hero.turn - from.hero.turn) / 20
        + 8 * i64::from((from.hero.hp_max - now.hero.hp_max).max(0))
}

/// One copy's way on, and how it stood after each step of it.
async fn pursue(
    c: &mut Game,
    i: usize,
    until: Duration,
    turns: i64,
    base: i64,
    marks: &mut Vec<Mark>,
) -> Result<Left, Halt> {
    /// Turns after which he is whole again: he heals on the stairs.
    const HEALS: i64 = 20;
    let (from, first) = (c.state.hero.turn, c.state.clone());
    let begun = c.state.hero.place;
    let (runs, lulls) = (i.is_multiple_of(2), i % 3 != 2);
    let (mut idle, mut mind) = (0, Mind::default());
    let who = c.state.foe();
    let hale = 9 * i64::from(who.info().level).max(1) / 2;
    let mark = |c: &Game, dealt: &[(i64, i64)]| {
        let turn = c.state.hero.turn;
        let hurt: i64 = dealt.iter().filter(|(t, _)| *t + HEALS > turn).map(|(_, n)| n).sum();
        let fights = c.state.foe() == who && !c.state.homeward();
        Mark {
            turn,
            worth: c.state.fares_on(begun.level, base) - lost(&first, &c.state)
                + if fights { 1000 * hurt.min(hale) / hale } else { 0 },
            steps: c.log().len(),
        }
    };
    let mut dealt = Vec::new();
    // Some get out first, and come back for more once whole.
    if i % 8 == 5 && c.state.pressed(3) && flee::up(c).await? {
        mend(c, 90).await?;
    }
    for n in 0..80 {
        if c.state.hero.turn > from + turns || c.clock.now() > until || idle > 4 {
            break;
        }
        let (turn, at) = (c.state.hero.turn, c.state.hero.at);
        let place = c.state.hero.place;
        let stepped = step(c, i, n, begun, (runs, lulls), &mut mind).await;
        // What was looked at is a level's own.
        if c.state.hero.place != place {
            c.state.legs.quest.searched.clear();
        }
        dealt.push((c.state.hero.turn, c.state.dealt(who)));
        marks.push(mark(c, &dealt));
        // It is through, and would step into the portal again.
        if c.state.is_out() {
            break;
        }
        match stepped {
            Ok(Left::Nothing) => {}
            Ok(left) => return Ok(left),
            // The wand shows all that is hidden within eight squares in sight, where a turn's search finds one door in seven beside it.
            Err(Halt::Stopped(Stop::NoWay(_)))
                if i.is_multiple_of(3)
                    && n.is_multiple_of(2)
                    && c.state.walled_off()
                    && c.state.pack.find(shows).is_some() =>
            {
                reveal(c).await?;
            }
            // It may lead on where nobody has looked yet.
            Err(Halt::Stopped(Stop::NoWay(_))) => match look::roam(c, i + 7 * n, 2, None, |_| false, |_| false).await {
                Err(Halt::Stopped(_) | Halt::Refused(_)) | Ok(()) => marks.push(mark(c, &dealt)),
                Err(over) => return Err(over),
            },
            // It came to a level its game has not made: the game goes first.
            Err(Halt::Refused(_)) if c.strayed => break,
            Err(Halt::Stopped(_) | Halt::Refused(_)) => {}
            Err(over) => return Err(over),
        }
        idle = if (c.state.hero.turn, c.state.hero.at) == (turn, at) {
            idle + 1
        } else {
            0
        };
    }
    Ok(Left::Nothing)
}

/// What a copy keeps in mind from one step to the next.
#[derive(Clone, Copy, Debug, Default)]
struct Mind {
    /// When it last put the nemesis to sleep.
    lulled: Option<i64>,
    /// It went up to fall into another part of the level below.
    falls: bool,
    /// How often it waited on the stairs for a crowd.
    waits: u8,
    /// It has tried to swallow the nemesis.
    gaped: bool,
    /// It has teleported out of a crowd.
    blinked: bool,
}

/// Says where it teleports to, if it is asked: onto what it is after on this level. A Wizard with the ring of teleport control on spent seven charges on
/// himself before the walls about the stairs, as nothing here gave an answer, and without one nobody goes anywhere (`teleport.c` `scrolltele`). Says
/// whether it was asked.
pub async fn lands(c: &mut Game) -> Result<bool, Halt> {
    let asked = |p: &str| p.contains(jump::WHERE);
    if !c.state.view.prompt.as_deref().is_some_and(asked) {
        return Ok(false);
    }
    let Some(to) = c.state.heads_for() else {
        return Ok(false);
    };
    let cursor = c.state.hero.at.cursor_to(to);
    c.answer(jump::WHERE, format!("@{cursor}.")).await?;
    Ok(true)
}

async fn step(
    c: &mut Game,
    i: usize,
    n: usize,
    begun: Place,
    (runs, lulls): (bool, bool),
    mind: &mut Mind,
) -> Result<Left, Halt> {
    let none = Ok(Left::Nothing);
    if lands(c).await? {
        return none;
    }
    if c.state.view.prompt.is_some() || c.state.view.status.is_none() {
        c.keys(r"\e").await?;
        return none;
    }
    if c.state.view.engulfed {
        c.keys("FjFj").await?;
        return none;
    }
    let who = c.state.foe();
    let near = c.state.sees(who, 9);
    // Before all else: a Priest turned the undead at each step, and never came to what follows.
    if i % 2 == 1
        && !near
        && !mind.blinked
        && let Some(keys) = c.state.blinks()
    {
        // Behind four walls one leap is seldom enough, and in a crowd another lands in the next.
        mind.blinked = c.state.heads_for().is_some_and(|to| !c.state.parted(to));
        c.keys(keys).await?;
        lands(c).await?;
        return none;
    }
    let many = if near { 1 } else { 3 + i / 3 % 2 };
    if (lulls || near)
        && let Some((l, dir, n)) = c.state.lulls(mind.lulled.is_some_and(|t| c.state.hero.turn < t + 40))
        && n >= many
    {
        c.keys(format!("z{l}{}", dir.key())).await?;
        if n >= 10 {
            mind.lulled = Some(c.state.hero.turn);
        }
        return none;
    }
    // Whom a god hears turns the undead: most of them fall at once (`pray.c`).
    let turns = matches!(c.state.hero.role, Role::Priest | Role::Knight);
    if turns && i % 4 != 1 && c.state.foes_in(7).filter(|m| undead(m)).count() > i % 3 {
        let turn = c.state.hero.turn;
        c.keys(r"#turn\r").await?;
        if c.state.hero.turn > turn {
            return none;
        }
    }
    // Most of what he may turn into is weaker than he, and it falls with the Bell.
    if i % 4 != 3
        && let Some((l, dir)) = c.state.reshapes(i % 4 == 2)
    {
        c.keys(format!("z{l}{}", dir.key())).await?;
        return none;
    }
    if (i % 6 == 1 && n < 4 || near && i % 3 == 1) && flee::zap(c, i / 6 + n).await? {
        return none;
    }
    if i % 4 < 3 && c.state.hero.below(60) && shots::mend(c).await?
        || i % 4 == 2 && shots::shoot(c, i / 4 + n / 4).await?
    {
        return none;
    }
    if i.is_multiple_of(3) && holds(c, &mut mind.waits).await? {
        return none;
    }
    // Another body takes what would wear down its own.
    let beset = c.state.foes_in(3).count();
    let bare = c.state.hero.form.is_none();
    let spare = c.state.spares();
    let crowd = spare && (beset > 0 && c.state.hero.below(60) || beset > 5);
    // Nor does one that gets nowhere for long fare better as it is.
    let wrings = i % 4 == 1 && bare && c.state.strains().is_some();
    // The nemesis comes to who has no way to him, and the last charge is his: a Monk spent it to fly over lava, and fell to Master Kaen.
    let waits = c.state.duels() && c.state.shifter().is_some() && !spare && c.state.found.slow < SLOW;
    let wings = !waits && c.state.wants_wings();
    let due = near && (spare || c.state.keeps_shape() && !c.state.swallows())
        || crowd
        || spare && c.state.found.slow >= 2
        || wrings
        || wings;
    // Only some take the turns that it takes to wrest a charge from an empty wand.
    let due = due && (wrings || c.state.shifter().is_some() || wings);
    // One that came to him by itself swallows him there: the Dark One waits behind three doors, and few that saw him came back to tell.
    let whole = c.state.shifter().is_some() && c.state.foe() == c.state.hero.role.info().nemesis;
    if near && whole && i % 4 != 3 && c.state.duels() && c.state.swallows() && !mind.gaped {
        mind.gaped = true;
        if shape::swallow(c, who, BELL, i % 4 != 1).await? {
            return none;
        }
    }
    // Only through rock did the way up lead on from where a Rogue had the Bell, and there always was something behind the next wall.
    if bare && spare && i % 4 == 1 && !c.state.pressed(1) && c.state.wants_rock() && shape::turn(c, Form::Xorn).await? {
        return none;
    }
    // With the Bell it wants nothing but out.
    let body = if c.state.homeward() && c.state.wants_rock() {
        Form::Xorn
    } else {
        c.state.body()
    };
    if due && (bare || near && c.state.burrows() && i.is_multiple_of(2)) && shape::turn(c, body).await? {
        return none;
    }
    // A Wizard with the Bell looked for a way round the moat for 1,200 turns, with this in his pack.
    let floats = |i: &crate::state::Item| i.kind == Kind::POT_LEVITATION && !i.cursed();
    if i % 3 < 2
        && !c.state.pressed(1)
        && c.state.hangs_over()
        && let Some(l) = c.state.pack.find(floats).and_then(|i| i.letter)
    {
        c.keys(format!("q{l}")).await?;
        return none;
    }
    // Behind the name it is whole again in some hundred turns, whatever stands about and heeds that.
    if c.state.hero.below([45, 60, 75, 85][i / 2 % 4]) && c.state.pressed(4) && shelter(c).await? {
        return none;
    }
    // What runs only gets away from what beats it. The others fight what stands beside them.
    // Nor does one that goes through rock fight on its way.
    if (runs || c.state.burrows()) && !c.state.hero.is(Conditions::DEADLY) {
        // The stairs are the best way from it. A Samurai with the Bell ran from wolves for minutes, four steps from them.
        if !c.state.arrives() && flee::away(c, false).await? {
            return none;
        }
    } else if flee::stand(c).await? {
        return none;
    }
    if loot::feed(c).await? || loot::dress(c).await? || loot::shed(c).await? {
        return none;
    }
    let part = [60, 80, 90, 75][i / 2 % 4];
    if c.state.hero.below(part) && !c.state.pressed(3) {
        return mend(c, 92).await.map(|()| Left::Nothing);
    }
    if !c.state.in_branch(Branch::Quest) {
        clear_head(c).await?;
        return take_portal(c).await.map(|()| Left::Nothing);
    }
    // Back from where it fled to, unless the nemesis fell there. A Knight beat him by the stairs above, and went down again without the Bell.
    if c.state.hero.place.level < begun.level
        && !c.state.homeward()
        && c.state.bell_spot().is_none()
        && !c.state.duels()
    {
        if mind.falls && c.state.digs_here() {
            stock::dig(c).await?;
            return none;
        }
        let down = c.state.stairs(false).first().map(|w| w.at);
        if let Some(down) = down {
            return take_stairs(c, down, false).await.map(|()| Left::Nothing);
        }
    }
    let Some(aim) = c.state.aim() else {
        return Err(Stop::NoWay("the Quest's next goal".to_owned()).into());
    };
    // A dig may come to nothing where it is begun.
    let aim = if aim == Aim::Dig && i % 3 == 2 {
        c.state.descent()
    } else {
        aim
    };
    // Come back through the portal, it may stand in a corner that only leads over it.
    if let Aim::Leader(Some(to)) | Aim::Down(to) = aim
        && c.state.hero.place.level == 1
        && quest::behind_portal(&c.state, to)
    {
        return take_portal(c).await.map(|()| Left::Nothing);
    }
    // Who is not where the map has him is somewhere else.
    if let Aim::Leader(Some(to)) | Aim::Nemesis(Some(to)) = aim
        && (to.dist(c.state.hero.at) <= 1
            || matches!(aim, Aim::Nemesis(_))
                && !c.state.hero.is(Conditions::BLIND)
                && c.state.clear_to(to)
                && c.state.view.map().is_some_and(|m| m.at(to) == '.'))
        && c.state.monster_at(to).is_none()
        && !(matches!(aim, Aim::Leader(_)) && (c.state.led() == Some(to) || c.state.hero.is(Conditions::BLIND)))
    {
        c.state.legs.quest.searched.push(to);
        return none;
    }
    // Those it is only warned of may stand in the rock around: a Caveman with some thirty near him never laid down what kept him from the stairs.
    if n.is_multiple_of(4) && !c.state.pressed(1) && c.state.squeezes() && loot::slim(c, SLIM).await? {
        return none;
    }
    // What lies in a bag weighs too, and nobody told of that: a Cavewoman with 600 by her own count came through no gap for four minutes.
    let told = |m: &String| m.contains("carrying too much to get through");
    let most = SLIM.min(c.state.pack.weight()).saturating_sub(40);
    if c.state.view.messages.iter().any(told) && !c.state.pressed(1) && loot::slim(c, most).await? {
        return none;
    }
    // The nemesis may sit in a part of his level that no way leads to, as Lord Surtur does behind his bridges. Who falls through a
    // hole lands in any part.
    if c.state.hero.place == begun {
        mind.falls = false;
    }
    if let Aim::Nemesis(Some(to)) = aim
        && c.state.monster_at(to).is_none()
        && let Some(up) = c.state.level().and_then(|l| l.up())
        && c.state.pack.all().any(|i| c.state.digs_with(i))
        && !c.state.clings()
        && c.state.parted(to)
    {
        mind.falls = true;
        return take_stairs_on(c, up, runs).await.map(|()| Left::Nothing);
    }
    // Nor is the portal.
    if let Aim::Portal(Some(to)) = aim
        && to == c.state.hero.at
        && c.state.portal_here().is_none()
    {
        c.state.legs.quest.searched.push(to);
        return none;
    }
    // Nor are stairs where the map only may have them, once the hero stands there.
    if let Aim::Down(to) | Aim::Up(to) = aim
        && to.dist(c.state.hero.at) <= 1
        && c.state.level().is_some_and(|l| l.stairs.iter().all(|w| w.at != to))
    {
        c.state.legs.quest.searched.push(to);
        return none;
    }
    // What it cannot do without hands it does once it has them again.
    let shut = |s: &State| s.hero.form == Some(Form::Worm) && s.heads_for().is_some_and(|to| s.parted(to));
    if shut(&c.state) && !c.state.pressed(2) {
        return rest(c, 20, 2).await.map(|()| Left::Nothing);
    }
    match aim {
        Aim::Leader(to) => {
            let leader = c.state.hero.role.info().leader;
            let him = c.state.view.monsters.iter().find(|m| m.is(&[leader]));
            let him = him.filter(|m| m.at.beside(c.state.hero.at) && !m.hostile());
            if let Some(dir) = him.and_then(|m| c.state.hero.at.toward(m.at)) {
                c.keys(format!(r"#chat\r{}", dir.key())).await?;
                for _ in 0..6 {
                    if c.state.view.status.is_some() && c.state.view.prompt.is_none() {
                        break;
                    }
                    c.keys(r"\r").await?;
                }
                if !c.state.in_branch(Branch::Quest) {
                    c.state.legs.quest.refused = Some(c.state.hero.slain.len());
                }
                return none;
            }
            let Some(to) = to else {
                let him = move |s: &State| s.sees(leader, 20);
                return look::roam(c, i + 7 * n, 3, None, him, |_| false)
                    .await
                    .map(|()| Left::Nothing);
            };
            go(c, to, runs, "your Quest leader").await?;
        }
        Aim::Siege(Some(to)) => walk_until(c, to, "the siege", |s| s.pressed(1)).await?,
        Aim::Siege(None) => rest(c, 20, 3).await?,
        Aim::Down(to) => {
            if c.state.hero.at == to {
                if c.state.hero.below(READY) && !c.state.pressed(2) {
                    mend(c, 92).await?;
                }
                if c.state.hero.below(READY - 15) {
                    return flee::stand(c).await.map(|_| Left::Nothing);
                }
                return Ok(Left::Down);
            }
            go(c, to, runs, "the stairs down").await?;
        }
        Aim::Dig => match stock::dig(c).await {
            Err(Halt::Refused(Refusal::Fishes)) => return Ok(Left::Dig),
            dug => dug?,
        },
        Aim::Look(up) => {
            let known = c.state.level().map_or(0, |l| l.known().count());
            // One that is remembered beside it, and does not come, is no news.
            let had = c.state.pressed(2);
            let more = move |s: &State| {
                let now = s.level().map_or(0, |l| l.known().count());
                now > known + 12 || s.level().is_some_and(|l| l.way(up).is_some()) || !had && s.pressed(2)
            };
            look::roam(c, i + 7 * n, 3, None, more, |_| false).await?;
        }
        Aim::Nemesis(to) => {
            let who = c.state.foe();
            let him = c.state.view.monsters.iter().find(|m| m.is(&[who])).map(|m| m.at);
            let beside = him.filter(|at| at.beside(c.state.hero.at));
            // Hurt he goes to the stairs up to heal, and there he fights on with who stands on them.
            // One that was seen long ago and has not come waits at his post: a Wizard stood on the stairs for the Dark One for 4,000 turns.
            let turn = c.state.hero.turn;
            let fresh = |s: &Sighting| s.at.place == c.state.hero.place && turn < s.turn + COMES;
            let met = c.state.sighting(who).is_some_and(fresh);
            let stands = c
                .state
                .level()
                .and_then(|l| l.up())
                .filter(|_| met && i % 4 < 2 && n < 40);
            if let Some(direction) = beside.and_then(|at| c.state.hero.at.toward(at)) {
                c.play(Request::Fight {
                    direction,
                    count: 3,
                    hp: 0,
                })
                .await?;
            } else if let Some(up) = stands.filter(|up| *up != c.state.hero.at) {
                go(c, up, true, "the stairs up").await?;
            } else if stands.is_some() {
                // He comes to a hero that he has seen.
                rest(c, 5, 1).await?;
            } else if let Some(to) = to {
                go(c, to, runs, "the Quest's nemesis").await?;
            } else if c
                .state
                .sighting(who)
                .is_some_and(|s| i.is_multiple_of(2) || c.state.hero.turn < s.turn + STALE)
            {
                lure(c, who).await?;
            } else {
                let known = c.state.level().map_or(0, |l| l.known().count());
                let had = c.state.pressed(1);
                let more = move |s: &State| {
                    let now = s.level().map_or(0, |l| l.known().count());
                    now > known + 8 || s.sees(who, 9) || !had && s.pressed(1)
                };
                look::roam(c, i + 7 * n, 2, None, more, |_| false).await?;
            }
        }
        Aim::Bell => quest::bell(c).await?,
        Aim::Up(to) => match take_stairs_on(c, to, runs).await {
            Err(Halt::Refused(Refusal::Fishes)) => return Ok(Left::Up),
            went => went?,
        },
        Aim::Portal(to) => {
            let went = match to.filter(|to| c.state.hero.at != *to) {
                Some(to) => go(c, to, runs, "the portal").await,
                None => take_portal(c).await,
            };
            match went {
                Err(Halt::Refused(Refusal::Fishes)) => return Ok(Left::Up),
                went => went?,
            }
        }
    }
    none
}

/// Waits on the stairs up for one that saw the hero before: whole he comes to it, and hurt he heals there or on the level above.
async fn lure(c: &mut Game, who: Species) -> Result<(), Halt> {
    let place = c.state.hero.place;
    let Some(up) = c.state.level().and_then(|l| l.up()) else {
        let found = |s: &State| s.level().is_some_and(|l| l.up().is_some()) || s.sees(who, 9);
        return look::roam(c, c.state.hero.turn as usize % 48, 2, None, found, |_| false).await;
    };
    if c.state.hero.at != up {
        return go(c, up, true, "the stairs up").await;
    }
    for _ in 0..5 {
        rest(c, 5, 1).await?;
        if c.state.sees(who, 9) || c.state.pressed(1) {
            return Ok(());
        }
    }
    c.keys("<").await?;
    if c.state.hero.place != place && !c.state.sees(who, 9) {
        rest(c, 10, 2).await?;
    }
    Ok(())
}

async fn take_stairs_on(c: &mut Game, to: Square, runs: bool) -> Result<(), Halt> {
    if c.state.hero.at == to {
        return c.keys("<").await;
    }
    go(c, to, runs, "the stairs up").await
}

/// Fights a crowd from the stairs up: only what stands beside the hero follows it, and it rests above. Says whether it did something.
async fn holds(c: &mut Game, waits: &mut u8) -> Result<bool, Halt> {
    /// Waits for what does not come. A third of a Barbarian's copies stood there for as long as they had.
    const WAITS: u8 = 4;
    /// How far the stairs may be, and who counts as a crowd.
    const FAR: u32 = 30;
    let s = &c.state;
    let crowd = s.foes_in(8).filter(|m| !m.still && !s.spare(m)).count();
    let (Some(up), Some(level)) = (s.level().and_then(|l| l.up()), s.level()) else {
        return Ok(false);
    };
    if s.hero.place.level < 2 || !s.in_branch(Branch::Quest) || crowd == 0 || s.homeward() {
        return Ok(false);
    }
    if s.hero.at == up {
        if s.hero.below(55) || s.foes_in(1).count() > 2 {
            c.keys("<").await?;
        } else if s.foes_in(1).any(|m| !s.spare(m)) {
            flee::stand(c).await?;
        } else if *waits < WAITS {
            *waits += 1;
            c.play(Request::search(3)).await?;
        } else {
            return Ok(false);
        }
        return Ok(true);
    }
    let near = Reach::new(level, s.hero.at, &s.way(&s.boulders())).cost(up);
    if crowd < 2 || near.is_none_or(|n| n > FAR) {
        return Ok(false);
    }
    go(c, up, true, "the stairs up").await?;
    Ok(true)
}

/// Writes the name in the dust and rests there. Says whether it did it some good.
async fn shelter(c: &mut Game) -> Result<bool, Halt> {
    /// HP that a rest may cost before the name is taken for scuffed.
    const HURTS: i32 = 12;
    if !c.state.heeds() || c.state.view.engulfed {
        return Ok(false);
    }
    let (began, place) = (c.state.hero.hp, c.state.hero.place);
    flee::write(c).await?;
    let (mut most, mut wrote) = (c.state.hero.hp, 1);
    for _ in 0..150 {
        let s = &c.state;
        if !s.hero.below(92) || s.hero.place != place || s.hero.hunger >= Hunger::Weak || !s.pressed(6) {
            break;
        }
        if s.view.prompt.is_some() || s.view.status.is_none() {
            c.keys(r"\e").await?;
            continue;
        }
        if s.hero.hp < most - HURTS {
            if wrote == 3 || !s.heeds() {
                break;
            }
            flee::write(c).await?;
            (most, wrote) = (c.state.hero.hp, wrote + 1);
            continue;
        }
        most = most.max(s.hero.hp);
        c.play(Request::search(20)).await?;
    }
    Ok(c.state.hero.hp > began)
}

/// Goes on toward a square. One that `runs` goes round what is near, and strikes only what stands in the way.
async fn go(c: &mut Game, to: Square, runs: bool, what: &str) -> Result<(), Halt> {
    // What stands about it stays behind in the open, and the walk below stops for each.
    let phases = c.state.burrows();
    let runs = runs || phases;
    if !runs || !c.state.pressed(3) {
        let near = if runs { 3 } else { 1 };
        return walk_until(c, to, what, |s| s.pressed(near)).await;
    }
    /// Squares of rock that let it not through, before it gives that way up.
    const TRIES: usize = 24;
    for _ in 0..TRIES {
        let s = &c.state;
        let Some(level) = s.level() else {
            return Err(Stop::NoWay(what.to_owned()).into());
        };
        let mut held = s.boulders();
        held.extend(s.view.monsters.iter().filter(|m| m.at != to).map(|m| m.at));
        let round = Way {
            secrets: true,
            ..s.way(&held)
        };
        let boulders = [s.boulders(), s.spared()].concat();
        let through = Way {
            avoid: &boulders,
            ..round
        };
        let path = route(level, s.hero.at, to, &round)
            .filter(|p| p.len() < 90)
            .or_else(|| route(level, s.hero.at, to, &through));
        // The walk itself pushes boulders and digs.
        let Some(path) = path.filter(|p| !p.is_empty()) else {
            let from = s.hero.at;
            return walk_until(c, to, what, |s| s.hero.at != from).await;
        };
        let (direction, first) = path[0];
        if s.monster_at(first).is_some() {
            return c
                .play(Request::Fight {
                    direction,
                    count: 2,
                    hp: 0,
                })
                .await;
        }
        let open = |q: Square| {
            let shut = matches!(
                level.terrain(q),
                Terrain::Door(Door::Closed | Door::Locked) | Terrain::SecretDoor | Terrain::SecretCorridor
            );
            (phases || !shut) && s.monster_at(q).is_none()
        };
        if !open(first) {
            let from = s.hero.at;
            return walk_until(c, to, what, |s| s.hero.at != from).await;
        }
        let keys = path
            .iter()
            .take_while(|(_, q)| open(*q))
            .take(if phases { 8 } else { 3 })
            .map(|(d, _)| *d);
        let keys = keys.collect();
        let from = (s.hero.place, s.hero.at, s.hero.turn);
        c.play(Request::Steps { keys, near: None }).await?;
        // A thing in a wall hides it, and a Knight walked at it for minutes with the Bell. The walk finds another way.
        let held = (c.state.hero.place, c.state.hero.at, c.state.hero.turn) == from;
        if held && !phases && c.state.view.prompt.is_none() {
            return walk_until(c, to, what, |s| s.hero.at != from.1).await;
        }
        if !phases || !balks(c, from, first) {
            break;
        }
    }
    Ok(())
}
