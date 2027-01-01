//! Everything the rules know of a game: one struct with a part per concern. It lives in memory as long as the game does,
//! and a copy of the game starts with a clone of it. JSON is made of it only for a point, a fork and the record.
//!
//! Only [`State::read`] changes it, but for a leg's own part, which that leg may write. What can be worked out from the
//! view, the pack or a level is a method, never a field.

pub mod around;
pub mod favor;
pub mod foes;
pub mod hero;
pub mod pack;
pub mod shown;

use std::collections::BTreeSet;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use hero::{Alignment, Deed, Form, Hero, Prop};
pub use pack::{Artifact, Bless, Item, Pack, Relics, Wished, Worn};

use crate::conduct::Conducts;
use crate::data::role::Role;
use crate::data::{Class, Kind, Slot, Species};
use crate::geom::{Branch, Dir, Place, Spot, Square};
use crate::guard::kept;
use crate::guard::keys::{self, Aim, Command, Verb};
use crate::kit::Goal;
use crate::legs::{Holder, Hunt, Legs, climb};
use crate::map::{Dungeon, Level, Terrain, TrapKind};
use crate::no_wishscum::Notes;
use crate::proto::seen::{Monster, Thing};
use crate::proto::{Answer, PRICE, View};
use crate::race::watch::Course;
use crate::ruleset::{self, Ruleset};
use crate::text::{Conditions, Said};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct State {
    /// What the hero may do, and what she does next.
    #[serde(serialize_with = "ruleset::write", deserialize_with = "ruleset::read")]
    pub ruleset: &'static Ruleset,
    /// How many copies of its game play at once.
    #[serde(default)]
    pub threads: u32,
    /// What a hero that finds its gear notes.
    #[serde(default)]
    pub found: Notes,
    /// What she swore off, by the ruleset and beside it.
    #[serde(default)]
    pub sworn: Conducts,
    /// What the last reply showed. A state read back from JSON has none until its game's first look.
    #[serde(skip)]
    pub view: View,
    /// Filled by the next row, as the view is by the next look.
    #[serde(skip)]
    pub around: Arc<around::Around>,
    /// What the player's view adds up to, whole again as a restored game is told all of it.
    #[serde(skip)]
    pub shown: shown::Shown,
    pub hero: Hero,
    pub pack: Pack,
    /// What the last wish asked for, until it comes.
    #[serde(default)]
    pub wished: Option<Wished>,
    /// What the step being answered uses up.
    #[serde(skip)]
    pub used: Vec<Used>,
    /// The square it digs at.
    #[serde(skip)]
    pub digs: Option<Square>,
    /// The square that its last blow went to.
    #[serde(skip)]
    pub blow: Option<Square>,
    /// Whether it is shut in on the Plane of Air or Fire by what an air elemental can do nothing to ([`planes::hems`](crate::legs::planes)).
    #[serde(skip)]
    pub hemmed: bool,
    /// Shared with the other seats of its dungeon until one learns something.
    pub dungeon: Arc<Dungeon>,
    /// The levels the game has let the hero teleport nowhere on.
    pub barred: BTreeSet<Place>,
    /// Every death the game told the hero of, oldest first.
    pub kills: Vec<Kill>,
    /// Where the monsters worth finding again were last seen, each once.
    pub sighted: Vec<Sighting>,
    /// Those of them that a death ray hit and did not kill. Master Kaen puts on a cloak of magic resistance he finds, and a Monk
    /// zapped him six times in it, to her death.
    #[serde(default)]
    pub ray_proof: BTreeSet<Species>,
    /// What the line keeps that is no longer in the pack, by its number: a thief may have it.
    pub robbed: Vec<Item>,
    /// Those of them that fell beside the hero.
    pub dropped: Vec<(Spot, Item)>,
    /// What it put down, and where. The game gives a thing picked up again a new number, and nothing says that it is cursed.
    #[serde(default)]
    pub laid: Vec<(Spot, Item)>,
    /// What the words said somebody took, and who, till one of the kind dies.
    #[serde(default)]
    pub taken: Vec<(Species, Item)>,
    pub wishes: Wishes,
    /// The goals reached, which what they were reached with may be spent on: none is ever worked toward twice.
    pub reached: BTreeSet<Goal>,
    /// The turn it took the Amulet at. Games with the same turn are taken for one line, whose thief comes at the same turn in
    /// each.
    pub amulet_at: Option<i64>,
    /// How often an amulet has saved the hero's life.
    pub saved_life: u32,
    pub course: Course,
    pub legs: Legs,
}

/// An item a step uses, by its number.
#[derive(Clone, Copy, Debug)]
pub struct Used {
    id: u32,
    how: Use,
}

#[derive(Clone, Copy, Debug)]
enum Use {
    Zap,
    Apply,
    /// A scroll of remove curse, for all that is in the open pack when blessed.
    Lift {
        all: bool,
    },
    /// A unicorn horn.
    Cure,
    Drop,
    /// What a scroll of charging goes to.
    Charge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kill {
    pub species: Species,
    pub turn: i64,
    pub at: Spot,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sighting {
    pub species: Species,
    pub turn: i64,
    pub at: Spot,
    pub peaceful: bool,
}

/// What the game's wishes came from and may come from again. How many were granted is [`Hero::wishes`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Wishes {
    /// Djinn met, wish or none: each makes the next one rarer (`potion.c`: 1 in 13 + 2 a djinni).
    pub djinn: u32,
    /// Gambles that gave no wish, by the fountain or throne they were made at.
    pub tries: Vec<Tries>,
    /// A throne under more than the hero can lift, which a wand of teleportation clears.
    pub covered: Option<Spot>,
    /// Whether a wish for the hero's own weapon brought a plain one, as copies found: there is one in the dungeon. A race had 22,500
    /// copies ask for the sword a thief had taken, for 190 s, and threw away each plain one they were given.
    #[serde(default)]
    pub vain: BTreeSet<Artifact>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tries {
    pub at: Spot,
    /// The copies that found nothing.
    pub count: u16,
    /// The walks there that failed.
    #[serde(default)]
    pub walks: u8,
    pub turn: i64,
}

/// The monsters whose last place a rule asks for.
const WATCHED: [Species; 6] = [
    Species::WIZARD_OF_YENDOR,
    Species::VLAD_THE_IMPALER,
    Species::HIGH_CLERIC,
    Species::ORACLE,
    Species::MASTER_LICH,
    Species::ARCH_LICH,
];

impl State {
    /// Takes in what a step answered. A view with a menu drawn over the map shows no status line and no monsters: what was
    /// last known of them stands.
    pub fn read(&mut self, mut a: Answer) {
        let before = self.hero.conditions;
        for row in a.rows {
            self.take(row);
        }
        // The screen has no word for being inside a monster, and its bottom line may have no room for them all.
        a.view.engulfed = self.shown.swallowed;
        if let Some(status) = &mut a.view.status {
            status.conditions = self.hero.conditions;
        }
        self.name_level();
        // Past the leader, he has let the hero in.
        let Place { branch, level } = self.hero.place;
        if branch == Branch::Quest && !self.legs.quest.admitted {
            // Nor does the hero ever stand on the square of a leader who lives: he never leaves it.
            let leader = self.hero.role.info().leader;
            let gone = self
                .sighting(leader)
                .is_some_and(|s| s.at.place == self.hero.place && s.at.at == self.hero.at);
            self.legs.quest.admitted = level > 1 || self.ruleset.finds_gear && gone;
        }
        self.see(a.view);
        crate::map::Dungeon::treads(&mut self.dungeon, self.hero.place, self.hero.at);
        // One that it wrests is dust as it should be. The watch looks once a turn, and the next message had covered this one by then: heroes
        // who had just had their last wish were taken for robbed of it, and sent back.
        if self.view.messages.iter().any(|m| m.contains("turns to dust")) {
            (self.course.wishing, self.course.shifted) = (false, false);
        }
        if self.ruleset.finds_gear && self.view.messages.iter().any(|m| m.contains("a polymorph trap!")) {
            self.found.changes = Some(self.hero.at);
        }
        // It learns of the curse when it is to swing something else: a Barbarian tried its pick-axe so for minutes.
        if self
            .view
            .messages
            .iter()
            .any(|m| m.contains("your weapon is welded to your"))
        {
            let held = self.pack.wielded().map(|i| i.id);
            self.pack.learn(|i| {
                if Some(i.id) == held {
                    i.bless = Bless::Cursed;
                }
            });
        }
        const LASTS: [&str; 3] = ["burned into", "melted into", "engraved "];
        if (self.view.messages.iter()).any(|m| m.contains(" here") && LASTS.iter().any(|l| m.contains(l))) {
            self.found.scorched = Some((self.hero.place, self.hero.at));
        }
        // A cursed horn does this. The Wizard curses what is in the pack untold: 25 copies on the Plane of Earth cleared their
        // heads by it, and by it again once it had poisoned them. So does Pestilence's touch, and a black light's end
        // brings visions: NetHack always tells of both.
        let cured = self.used.iter().find(|u| matches!(u.how, Use::Cure)).map(|u| u.id);
        const TOLD: [&str; 2] = ["fever and chills", "kaleidoscopic light"];
        let touched = || TOLD.iter().any(|t| self.view.messages.iter().any(|m| m.contains(t)));
        // It makes ill one time in seven. Others blind, confuse or stun, as much else does: a Knight whose things
        // Ixoth had cursed cleared his head with it for 200 s.
        let new = self.hero.conditions.beyond(before);
        // Deafness and visions tell too: on the Plane of Earth one blew it to clear her head, again and again, till she died.
        let tells = [Conditions::SICK, Conditions::DEAF, Conditions::HALLUCINATING]
            .iter()
            .any(|c| new.has(*c));
        let ails = tells || self.hero.cursed_turn.is_some() && new.has(Conditions::CURABLE);
        if ails && cured.is_some() && !touched() {
            self.pack.learn(|i| {
                if Some(i.id) == cured {
                    i.bless = Bless::Cursed;
                }
            });
        }
        // A Knight killed "it", was told of Ixoth's end, and looked for him for 870 turns.
        let quest = self.hero.role.info();
        if self.killed(quest.nemesis).is_none() && self.view.messages.join(" ").contains(quest.dies) {
            let (species, turn) = (quest.nemesis, self.hero.turn);
            // Where he fell unseen a hero that beat him knows. A Knight looked for the Bell one square off, and it lay in the water.
            let beat = |m: &String| m.contains("You kill it") || m.contains("You destroy it");
            let beat = self.ruleset.finds_gear && self.view.messages.iter().any(beat);
            if let Some(at) = self.blow.filter(|_| beat) {
                let at = Spot {
                    place: self.hero.place,
                    at,
                };
                self.sight(Sighting {
                    species,
                    turn,
                    at,
                    peaceful: false,
                });
            } else {
                self.comes(species, turn);
            }
            self.falls(species, turn);
        }
        // Who had it died unseen. A Barbarian flew over the Bell beside a small dragon's corpse, and looked for Thoth Amon, who had been that
        // dragon, for the rest of his game.
        let bell = Kind::BELL_OF_OPENING;
        let lies = |m: &String| {
            m.trim_start()
                .trim_start_matches("You see here ")
                .starts_with("a silver bell")
        };
        let new = || !self.pack.holds(bell) && self.legs.holder(bell).is_none_or(|h| !h.dead);
        if self.ruleset.finds_gear && self.in_branch(Branch::Quest) && self.view.messages.iter().any(lies) && new() {
            let at = self.spot();
            self.legs.forget(bell);
            self.legs.holders.push(Holder {
                relic: bell,
                species: quest.nemesis,
                at,
                stolen: false,
                dead: true,
            });
        }
        self.reach();
        let whole = !self.ruleset.finds_gear || self.pack.relics().cover(self.relics_due());
        self.legs.robbed_at = self.legs.robbed_at.or(Some(self.hero.turn)).filter(|_| !whole);
    }

    /// What a replay compares with the copy it replays, `None` when a menu or a prompt hides the hero's HP.
    pub fn shows(&self) -> Option<crate::machine::Seen> {
        let status = self.view.status.as_ref()?;
        Some(crate::machine::Seen {
            turn: self.hero.turn,
            hp: status.hp,
            x: self.hero.at.x.into(),
            y: self.hero.at.y.into(),
        })
    }

    /// Notes a step whose answer was lost. It was asked what it answers, as far as anyone can tell: a gamble and the wish it was
    /// granted go out in one run.
    pub fn may_have_done(&mut self, request: &str) {
        #[derive(Deserialize)]
        struct At {
            at: Vec<String>,
        }
        if let Ok(At { mut at }) = serde_json::from_str(request) {
            self.view.prompt = at.pop();
        }
        self.does(request);
    }

    /// Notes what a step is about to use, by its keys: the words of a wish, a charge, a scroll that lifts curses.
    pub fn does(&mut self, request: &str) {
        self.used.clear();
        self.digs = None;
        self.blow = None;
        if let Some(w) = &mut self.wished {
            w.waits();
        }
        #[derive(Deserialize)]
        struct Keys {
            #[serde(default)]
            cmd: String,
            #[serde(default)]
            keys: String,
            direction: Option<Dir>,
        }
        let Ok(step) = serde_json::from_str::<Keys>(request) else {
            return;
        };
        let typed = step
            .keys
            .rsplit_once('F')
            .and_then(|(_, k)| Dir::of_key(k.chars().next()?));
        self.blow = step.direction.or(typed).and_then(|d| self.hero.at.step(d, 1));
        if step.cmd != "send" {
            return;
        }
        if self
            .view
            .prompt
            .as_deref()
            .is_some_and(|p| p.contains("For what do you wish"))
        {
            let words: String = keys::decode(&step.keys)
                .into_iter()
                .take_while(|k| !k.is_control())
                .collect();
            self.wished = (!words.is_empty()).then(|| Wished::new(&words, self.luck()));
            return;
        }
        let charges = |p: &str| p.contains("want to charge");
        if self.view.prompt.as_deref().is_some_and(charges) {
            let to = keys::decode(&step.keys).first().and_then(|l| self.pack.letter(*l));
            self.used.extend(to.map(|i| Used {
                id: i.id,
                how: Use::Charge,
            }));
            return;
        }
        for c in keys::commands(self, &step.keys) {
            let Command::Use {
                verb,
                item: Some(l),
                aim,
            } = c
            else {
                continue;
            };
            let Some(i) = self.pack.letter(l) else { continue };
            if let Some(Aim::At(dir)) = aim
                && (i.kind.picks() || i.kind == Kind::WAN_DIGGING)
            {
                self.digs = self.hero.at.step(dir, 1);
            }
            let charged = matches!(i.kind, Kind::BELL_OF_OPENING | Kind::DRUM_OF_EARTHQUAKE);
            let how = match verb {
                Verb::Zap => Use::Zap,
                Verb::Apply if charged => Use::Apply,
                Verb::Apply if i.kind == Kind::UNICORN_HORN => Use::Cure,
                Verb::Drop => Use::Drop,
                Verb::Drink if i.kind == Kind::POT_SEE_INVISIBLE => {
                    // It lasts 750 turns at the least (`potion.c`).
                    self.legs.sighted = self.hero.turn + 750;
                    continue;
                }
                Verb::Read if i.kind == Kind::SCR_REMOVE_CURSE => Use::Lift {
                    all: i.bless == Bless::Blessed,
                },
                _ => continue,
            };
            self.used.push(Used { id: i.id, how });
        }
        for u in &self.used {
            // A wand is not empty until the game says so, or its last charge was counted (`shape.rs` `sound`): a Caveman went up through rock with
            // one that was gone, and 320 copies of his zapped it for a map of each level.
            let refills = self.found.refills.get(&u.id).copied().unwrap_or(0);
            let least = match u.how {
                Use::Zap if self.found.counted.contains(&(u.id, refills, true)) => 0,
                Use::Zap => 1,
                Use::Apply => 0,
                Use::Lift { .. } | Use::Cure | Use::Drop | Use::Charge => continue,
            };
            self.pack.learn(|i| {
                if i.id == u.id {
                    i.spe = (i.spe - 1).max(least.min(i.spe));
                }
            });
        }
    }

    /// The wand that the last step zapped.
    pub fn zapped(&self) -> Option<u32> {
        self.used.iter().find(|u| matches!(u.how, Use::Zap)).map(|u| u.id)
    }

    /// What was used last was empty.
    fn spent_out(&mut self) {
        let last = self.used.iter().rev().find(|u| matches!(u.how, Use::Zap | Use::Apply));
        if let Some(id) = last.map(|u| u.id) {
            self.pack.learn(|i| {
                if i.id == id {
                    i.spe = 0;
                }
            });
        }
    }

    /// A scroll lifted the curses of the open pack, or, not blessed, of what is worn and wielded. It may have been blessed untold: so scrolls of
    /// charging are tried again, which costs one set of copies. A Ranger climbed with an empty wand, and five good ones in his pack held for cursed.
    fn uncursed(&mut self) {
        // A cursed one says the same and does nothing (`read.c` `seffect_remove_curse`).
        if self.view.messages.iter().any(|m| m.contains("scroll disintegrates")) {
            return;
        }
        let Some(all) = self.used.iter().find_map(|u| match u.how {
            Use::Lift { all } => Some(all),
            _ => None,
        }) else {
            return;
        };
        self.hero.cursed_turn = self.hero.cursed_turn.filter(|_| !all);
        self.pack.learn(|i| {
            let tried = matches!(i.kind, Kind::LOADSTONE | Kind::SCR_CHARGING);
            if i.cursed() && (all || i.worn != Worn::default() || tried) {
                i.bless = Bless::Uncursed;
            }
        });
    }

    /// Counts Luck and the wait for a prayer on to a turn.
    fn count(&mut self, turn: i64) {
        let amulet = self.pack.relics().amulet;
        self.hero.favor.pass(turn, amulet, self.fated());
    }

    /// The gold a demon lord asks for, or all there is where his words were missed. It is always a part of what the hero
    /// carries (`minion.c` `demon_talk`).
    pub fn demanded(&self) -> Option<u32> {
        self.view.prompt.as_deref().filter(|p| p.contains(PRICE))?;
        let gold = self.pack.sum(|i| i.kind == Kind::GOLD_PIECE);
        let price = |m: &String| m.split_once(" demands ")?.1.split_whitespace().next()?.parse().ok();
        Some(self.view.messages.iter().rev().find_map(price).unwrap_or(gold))
    }

    /// The blessing of the Quest artifact in the open pack, of a role whose moves Luck: the Tsurugi, the Orb of Fate or the Heart of
    /// Ahriman.
    fn fated(&self) -> Option<Bless> {
        let quest = |i: &&Item| i.artifact == Some(Artifact::Quest);
        let lucky = matches!(self.hero.role, Role::Samurai | Role::Valkyrie | Role::Barbarian);
        let lucky = |i: &&Item| lucky || i.name.contains("Orb of Fate");
        self.pack.items.iter().filter(quest).find(lucky).map(|i| i.bless)
    }

    /// The hero's Luck, by its own count.
    pub fn luck(&self) -> i8 {
        self.hero.favor.luck
            + match self.fated() {
                Some(Bless::Cursed) => -3,
                Some(_) => 3,
                None => 0,
            }
    }

    /// The turns till its bad Luck goes back a point, where nothing that it carries holds that: a cursed or plain artifact of its Quest, or a gray
    /// stone that may be a luckstone.
    pub fn luck_mends(&self) -> Option<i64> {
        let gray = |i: &&Item| i.name.contains("gray stone") || i.name.contains("luckstone");
        let held = self.fated().is_some_and(|b| b != Bless::Blessed) || self.pack.items.iter().any(|i| gray(&i));
        let amulet = self.pack.relics().amulet;
        self.hero.favor.mends(amulet).filter(|_| !held)
    }

    /// Takes in a new pack, and which of what the line keeps is no longer in it.
    fn repack(&mut self, items: Vec<Thing>) {
        let here = self.spot();
        let laid = self.laid.iter().filter(|(at, _)| *at == here).map(|(_, i)| i);
        let had: Vec<Item> = self.robbed.iter().chain(laid).cloned().collect();
        let fishes = self.ruleset.wish_fishing;
        let asked = self.wished.as_ref().filter(|w| w.now()).and_then(Wished::kind);
        let new = self
            .pack
            .next(items, &had, &mut self.wished, &self.dungeon.looks, fishes);
        // The Amulet and its imitations look the same, but the game says when the hero takes the one.
        let new = new.with_amulet(self.hero.deeds.contains(&Deed::Amulet), &self.pack, &self.robbed);
        let old = std::mem::replace(&mut self.pack, new);
        let wore = |i: &Item| old.items.iter().any(|o| o.id == i.id && o.on());
        let dons = |i: &Item| i.on() && matches!(i.slot(), Some(Slot::Gloves | Slot::Boots)) && !wore(i);
        self.found.donned = self.pack.find(dons).map(|i| i.id).or(self.found.donned);
        let came = |i: &&Item| old.all().all(|o| o.id != i.id || o.count < i.count) && !i.look.is_empty();
        if let Some(kind) = asked.filter(|k| k.shuffled() && self.wished.is_none())
            && let Some(wish) = self.pack.all().filter(came).find(|i| i.kind == kind)
        {
            Arc::make_mut(&mut self.dungeon).looks_so(wish.known_by(), kind);
        }
        self.learn_looks();
        self.passes_wicks(&old);
        let gone = |i: &Item| self.pack.all().all(|n| n.id != i.id);
        self.laid.retain(|(_, i)| gone(i));
        let down = |i: &&Item| self.used.iter().any(|u| u.id == i.id && matches!(u.how, Use::Drop));
        let down = old.items.iter().filter(down).filter(|i| gone(i));
        self.laid.extend(down.map(|i| (here, i.clone())));
        let gone = |i: &&Item| i.count == 1 && self.pack.all().all(|n| n.id != i.id) && kept(self, i);
        let gone: Vec<Item> = old.all().filter(gone).cloned().collect();
        self.robbed.extend(gone);
        // What it had back was of plastic: the thief has the real one still.
        let had = |p: &Pack| p.all().find(|i| i.kind == Kind::AMULET_OF_YENDOR).cloned();
        let fake = |i: &Item| self.pack.all().any(|n| n.id == i.id);
        if let (Some(real), None) = (had(&old).filter(fake), had(&self.pack)) {
            self.robbed.push(Item { id: u32::MAX, ..real });
        }
        let back = &self.pack;
        self.robbed.retain(|r| back.all().all(|i| i.id != r.id));
        self.dropped.retain(|(_, d)| back.all().all(|i| i.id != d.id));
        self.taken.retain(|(_, t)| back.all().all(|i| i.id != t.id));
        self.legs.holders.retain(|h| !back.holds(h.relic));
        // That hunt is over. One for what is stolen again begins anew.
        if self.ruleset.finds_gear {
            self.legs.hunt = self.legs.hunt.filter(|h| !back.holds(h.relic));
        }
    }

    /// Takes in how the kinds look that the hero holds and knows: the next that looks so is one of them.
    pub fn learn_looks(&mut self) {
        // Wax and tallow look alike, and either serves. A Knight's seven candles came back to him as he knew not what, and so did those he
        // wished for once they lay with the others: with 21 in the bag he went back 210 times for want of them.
        let candle = |k: Kind| [Kind::WAX_CANDLE, Kind::TALLOW_CANDLE].contains(&k);
        let known = |i: &&Item| (i.kind.shuffled() || candle(i.kind)) && !i.look.is_empty();
        let new = |i: &&Item| self.dungeon.looks.get(&i.known_by()) != Some(&i.kind);
        let learned = self.pack.all().filter(known).filter(new);
        let learned: Vec<_> = learned.map(|i| (i.known_by(), i.kind)).collect();
        if learned.is_empty() && self.dungeon.twice().is_empty() {
            return;
        }
        let twice = Arc::make_mut(&mut self.dungeon).guesses(learned);
        if twice.is_empty() {
            return;
        }
        // A Tourist took his scroll of remove curse for a map, as he had named another look so, and zapped paper for such a one 169 times.
        let looks = &self.dungeon.looks;
        let forgets = |i: &mut Item| {
            if twice.contains(&i.kind) && !i.look.is_empty() && !looks.contains_key(&i.known_by()) {
                i.kind = Kind::unknown(i.kind.class());
            }
        };
        let held = self.pack.items.iter_mut().chain(&mut self.robbed);
        let away = self.laid.iter_mut().chain(&mut self.dropped).map(|(_, i)| i);
        for i in held.chain(away).chain(self.taken.iter_mut().map(|(_, i)| i)) {
            forgets(i);
            i.contents.iter_mut().for_each(forgets);
        }
    }

    /// Whether the hero has a property, of its own or by its gear.
    pub fn has(&self, p: Prop) -> bool {
        self.hero.own.contains(&p) || self.pack.gives(p)
    }

    fn hear(&mut self, turn: i64, message: &str) {
        for said in Said::read(message) {
            match said {
                Said::Gained(p) => drop(self.hero.own.insert(p)),
                Said::Lost(p) => drop(self.hero.own.remove(&p)),
                Said::Djinni => self.wishes.djinn += 1,
                // The square under the hero is not drawn, so that no look tells.
                Said::PipesBroke => {
                    let (place, at) = (self.hero.place, self.hero.at);
                    Arc::make_mut(&mut self.dungeon).broken_sink(place, at);
                }
                Said::LifeSaved => self.saved_life += 1,
                Said::CursedItems => {
                    self.hero.cursed_turn = Some(turn);
                    self.found.plain.clear();
                }
                Said::CursesLifted => self.uncursed(),
                Said::Amiss => self.hero.cursed_turn = Some(turn),
                Said::Fumbled => self.fumbles(),
                Said::Flickered => self.pack.learn(|i| {
                    if i.kind == Kind::CANDELABRUM_OF_INVOCATION {
                        i.bless = Bless::Cursed;
                    }
                }),
                Said::Wick(left) => self.burns_low(left, message),
                Said::Jinxed => self.pack.learn(|i| {
                    if i.kind == Kind::BELL_OF_OPENING {
                        i.bless = Bless::Cursed;
                    }
                }),
                Said::Scrambled => self.pack.learn(|i| {
                    if i.kind == Kind::SPE_BOOK_OF_THE_DEAD {
                        i.bless = Bless::Cursed;
                    }
                }),
                // A Priest took 58 that had broken for lying there, and was not given up: he walked about the Sanctum for three minutes.
                Said::Shattered => {
                    let known = self.pack.all().chain(self.laid.iter().map(|(_, i)| i));
                    let potions: Vec<u32> = known
                        .filter(|i| i.kind.class() == Class::Potion)
                        .map(|i| i.id)
                        .collect();
                    let broke = |u: &mut Used| matches!(u.how, Use::Drop) && potions.contains(&u.id);
                    let broke: Vec<u32> = self.used.extract_if(.., broke).map(|u| u.id).collect();
                    self.laid.retain(|(_, i)| !broke.contains(&i.id));
                }
                // Monsters curse what she holds untold. An Archeologist and a Barbarian asked the bag again and again till they were
                // given up.
                Said::HandsStuck => self.pack.learn(|i| {
                    let shield = i.on() && i.slot() == Some(Slot::Shield);
                    if shield || i.worn.has(Worn::WIELDED) {
                        i.bless = Bless::Cursed;
                    }
                }),
                Said::NothingHappens | Said::Deafening => self.spent_out(),
                Said::Plain(what) => {
                    let mut all = self.pack.items.iter().filter(|i| i.name.contains(what));
                    // Of two nobody tells which it was.
                    if let (Some(one), None) = (all.next(), all.next()) {
                        self.found.toneless.insert(one.id);
                    }
                }
                // A blessed scroll gives it 4 at the least.
                Said::Recharged => {
                    // Of several it is the one that was named: a Valkyrie with three filled one of them again and again, and each time another
                    // was counted.
                    let named = self.used.iter().find(|u| matches!(u.how, Use::Charge)).map(|u| u.id);
                    let wand = named.or_else(|| self.pack.find(|i| i.kind == Kind::WAN_POLYMORPH).map(|i| i.id));
                    if let Some(id) = wand {
                        *self.found.refills.entry(id).or_default() += 1;
                    }
                    self.pack.learn(|i| {
                        if Some(i.id) == wand {
                            i.spe = i.spe.max(4);
                        }
                    });
                }
                Said::ShopClosed => self.found.closed = turn,
                Said::HardWall => {
                    if let Some(at) = self.digs {
                        Arc::make_mut(&mut self.dungeon).holds(self.hero.place, at);
                    }
                }
                Said::Prayed => {
                    self.hero.prayed = Some(turn);
                    // A blind hero sees no light.
                    self.hero.favor.prays(self.hero.is(Conditions::BLIND));
                }
                Said::Heard => self.hero.favor.lit(),
                Said::PrayerOver => {
                    let hunted = self.killed(Species::WIZARD_OF_YENDOR).is_some();
                    self.hero.favor.prayed(hunted);
                }
                Said::Luck(by) => self.hero.favor.fell(-by),
                // For its leader's death `regrets` counts the rest.
                Said::Betrayal => {
                    self.hero.favor.fell(4);
                    self.hero.favor.angry = true;
                }
                Said::Moon(by) => self.hero.favor.born_under(by),
                Said::Killed(who) => {
                    self.found.earns(who);
                    self.regrets(who);
                    if who.is_some_and(|s| self.mends(s)) {
                        self.hero.slain.push(turn);
                    }
                    self.dies(who, turn);
                }
                Said::Died(who) => self.dies(who, turn),
                Said::Came(Some(species)) => self.comes(species, turn),
                // An Archeologist climbed after the Minion of Huhetotl, read there that he vanished, and went back down for him.
                Said::Vanished(Some(species)) => {
                    if species == self.hero.role.info().nemesis {
                        self.legs.quest.blinked = Some(turn);
                        self.legs.quest.blinked_from = Some(self.spot());
                    }
                    if self.sighting(species).is_none_or(|s| s.at.place != self.hero.place) {
                        self.comes(species, turn);
                    }
                }
                // Of the Wizard's doubles one may wear such a cloak, and the others die.
                Said::Withstood(Some(species)) if species == self.hero.role.info().nemesis => {
                    self.ray_proof.insert(species);
                }
                Said::Spared(Some(species)) => self.lives(species),
                Said::AmuletTaken => drop(self.hero.deeds.insert(Deed::Amulet)),
                Said::Stairwell => {
                    let at = self.spot();
                    Arc::make_mut(&mut self.dungeon).opens(at);
                }
                Said::Were(is) => self.hero.lycanthrope = is,
                // Heard late, it may be of a level she has left.
                Said::NoTeleport if self.shown.unsure => {}
                Said::NoTeleport => drop(self.barred.insert(self.hero.place)),
                Said::Teleports(has) => self.found.power = Some(has),
                // In Gehennom only the Valley, the three levels of the Wizard and the vibrating square's have such a floor, and his end on
                // 18 at the lowest (`dungeon.lua`). A Knight with no scroll of teleportation left dug at that one in five places, and was
                // given up.
                Said::HardFloor if !self.shown.unsure => self.floor_is_hard(),
                Said::Infidel => self.legs.sanctum.entered = true,
                Said::PickedUp { what, by: Some(by) } => {
                    let at = self.spot();
                    self.legs.taken(&what, by, at, false);
                }
                // Heard late, it may lie on the level she has left: she looks once. A balrog had a Rogue's on the turn he came, and he
                // left it.
                Said::Disarmed { under } => {
                    let to = self.hero.at;
                    let at = under.map_or(Some(to), |s| self.around.nearest(s, to).filter(|q| q.beside(to)));
                    if let Some(lost) = self.weapon_lost().cloned() {
                        match (at, under) {
                            (Some(at), _) => self.dropped.push((Spot { at, ..self.spot() }, lost)),
                            // Nobody knows where he stands, as with a menu over the map, and it lies under him till he is off it. A horned
                            // devil had a Samurai's Excalibur so while she was at her bag, and she was given up two turns later.
                            (None, Some(by)) => self.taken.push((by, lost)),
                            (None, None) => {}
                        }
                    }
                }
                // "She stole" it: the nymph beside the hero.
                Said::Stole { what, by } => {
                    let Some(by) = by
                        .or_else(|| self.around.nymph(self.hero.at))
                        .or_else(|| self.unseen_thief(&what))
                    else {
                        continue;
                    };
                    let at = self.spot();
                    if let Some(lost) = self.lost(&what).filter(|_| !self.shown.unsure) {
                        self.taken.push((by, lost.clone()));
                    }
                    self.legs.taken(&what, by, at, true);
                }
                Said::Wielded { what, by: Some(by) } if what.contains("Tsurugi of Muramasa") => {
                    self.legs.blade = Some(by)
                }
                // Changed, he has the Bell all the same, and leaves it where he falls.
                Said::Turned(Some(was), Some(is))
                    if self.ruleset.finds_gear && was == self.foe() && !self.reached.contains(&Goal::Bell) =>
                {
                    let at = self.around.nearest(is, self.hero.at);
                    let at = at.map(|at| Spot { at, ..self.spot() });
                    let at = at.or(self.sighting(was).map(|s| s.at)).unwrap_or(self.spot());
                    self.legs.forget(Kind::BELL_OF_OPENING);
                    self.legs.holders.push(Holder {
                        relic: Kind::BELL_OF_OPENING,
                        species: is,
                        at,
                        stolen: false,
                        dead: false,
                    });
                }
                Said::Rose(Some(species)) => self.moves_to(species, true, turn),
                Said::Sank(Some(species)) => self.moves_to(species, false, turn),
                Said::Scrolled(Some(Species::VLAD_THE_IMPALER)) => {
                    let his = |h: &&mut Hunt| h.relic == Kind::CANDELABRUM_OF_INVOCATION;
                    self.legs
                        .hunt
                        .iter_mut()
                        .filter(his)
                        .for_each(|h| h.scrolled = Some(turn))
                }
                Said::Doubled => self.legs.book.doubles += 1,
                // Of himself: a quantum mechanic that touched the hero there took a line's search for him on for 800 turns.
                Said::Stayed(Some(Species::VLAD_THE_IMPALER)) => {
                    self.legs.hunt.iter_mut().for_each(|h| h.scrolled = None)
                }
                _ => {}
            }
        }
    }

    /// Knows by its stumbles what the gloves or the boots are that it wears, of two that it does not know those that it put on last. Where there is ice that may
    /// be what it slips on. An Archeologist wore gauntlets of fumbling from the first box on Dlvl 2 for 600 s, and his pick-axe fell from his hands as he dug.
    fn fumbles(&mut self) {
        const KINDS: [Kind; 2] = [Kind::GAUNTLETS_OF_FUMBLING, Kind::FUMBLE_BOOTS];
        let icy = self.level().is_some_and(|l| l.squares(Terrain::Ice).next().is_some());
        let known = |i: &Item| i.on() && KINDS.contains(&i.kind);
        if icy || self.pack.items.iter().any(known) {
            return;
        }
        let may = |i: &Item| {
            let hidden = i.on() && i.kind.is_unknown() && i.kind.class() == Class::Armor;
            KINDS.into_iter().find(|k| hidden && k.may_look(&i.look))
        };
        let worn = self.pack.items.iter().filter_map(|i| Some((i.id, may(i)?)));
        let Some((id, kind)) = worn.max_by_key(|(id, _)| Some(*id) == self.found.donned) else {
            return;
        };
        self.pack.learn(|i| {
            if i.id == id {
                i.kind = kind;
            }
        });
        self.learn_looks();
    }

    /// Whether the kill of a hostile one of a kind mends the hero's alignment.
    pub fn mends(&self, species: Species) -> bool {
        species.earns(self.hero.alignment.number())
    }

    /// Counts what killing one of a kind costs in Luck (`mon.c` `xkilled`), but for a pet's, which the game
    /// tells by itself. A peaceful one's costs a point half the time.
    fn regrets(&mut self, who: Option<Species>) {
        let Some(species) = who.filter(|_| !self.hero.is(Conditions::HALLUCINATING)) else {
            return;
        };
        let info = self.hero.role.info();
        let own = species == self.hero.alignment.unicorn();
        let cost = match species {
            s if s == info.leader => 20,
            _ if own => 5,
            _ if self.around.peaceful(species, self.hero.at) => 1,
            _ => 0,
        };
        self.hero.favor.fell(cost);
    }

    /// Notes a death the game told of, about where it was last made out. A hallucinating hero is told any name.
    fn dies(&mut self, who: Option<Species>, turn: i64) {
        let Some(species) = who.filter(|_| !self.hero.is(Conditions::HALLUCINATING)) else {
            return;
        };
        self.falls(species, turn);
    }

    /// Notes the death of `foe` by the hero, where it fell unseen.
    pub fn slain(&mut self, foe: Species) {
        let turn = self.hero.turn;
        if self.killed(foe).is_none_or(|k| k.turn < turn - 1) {
            self.falls(foe, turn);
        }
    }

    pub fn falls(&mut self, species: Species, turn: i64) {
        const FRESH: i64 = 20;
        let place = self.hero.place;
        // A hero blinded by Master Kaen beat him to death beside itself, and looked for the Bell where it had last seen him, for 11,000 turns.
        let fresh = |s: &Sighting| !self.ruleset.finds_gear || s.turn + 3 >= turn;
        let last = || {
            let seen = self.sighting(species).filter(|s| s.at.place == place && fresh(s));
            seen.map(|s| s.at.at)
        };
        let at = self.around.nearest(species, self.hero.at).or_else(last);
        let mut at = Spot {
            place,
            at: at.unwrap_or(self.hero.at),
        };
        // Told late, of this level or one she has left: where he was just seen is the better guess.
        if self.shown.unsure
            && let Some(seen) = self.sighting(species).filter(|s| s.turn + FRESH >= turn)
        {
            at = seen.at;
        }
        self.legs.felled(species, at);
        // The way down is open once he is dead, whoever killed him (`quest.c` `ok_to_quest`): a dragon's breath did, and a Healer waited on his square
        // to the end of her game.
        if self.ruleset.finds_gear && species == self.hero.role.info().leader {
            self.legs.quest.admitted = true;
        }
        let his = self.taken.extract_if(.., |(thief, _)| *thief == species);
        self.dropped.extend(his.map(|(_, lost)| (at, lost)));
        self.kills.push(Kill { species, turn, at });
        // A lord of demons kept everybody from teleporting where he was (`teleport.c` `noteleport_level`), and one who fell beside the hero had come
        // with it from the level above or below.
        if climb::LORDS.contains(&species) {
            let near = |p: &Place| p.branch == place.branch && p.level.abs_diff(place.level) < 2;
            self.barred.retain(|p| !near(p));
            self.found.refused = self.found.refused.filter(|p| !near(p));
        }
    }

    /// The weapon it wielded. Only the words tell that it fell or was taken, and the pack still has it till the next look.
    fn weapon_lost(&self) -> Option<&Item> {
        let had = self.pack.wielded().into_iter().chain(self.robbed.iter().rev());
        had.filter(|i| self.is_weapon(i)).find(|i| self.unmarked(i))
    }

    /// What the hero keeps by these words, such as "a +4 pair of speed boots".
    fn lost(&self, words: &str) -> Option<&Item> {
        let bare = ["a ", "an ", "the "]
            .iter()
            .find_map(|a| words.strip_prefix(a))
            .unwrap_or(words);
        let had = self.pack.items.iter().chain(self.robbed.iter().rev());
        had.filter(|i| kept(self, i) && i.name.contains(bare))
            .find(|i| self.unmarked(i))
    }

    fn unmarked(&self, i: &Item) -> bool {
        let taken = self.taken.iter().map(|(_, t)| t);
        self.dropped.iter().map(|(_, d)| d).chain(taken).all(|d| d.id != i.id)
    }

    /// Takes back a death that an amulet of life saving undid. Lord Surtur's Bell was looked for on the floor while he fought on.
    fn lives(&mut self, species: Species) {
        if let Some(i) = self.kills.iter().rposition(|k| k.species == species) {
            self.kills.remove(i);
        }
        let his = self.legs.holders.iter_mut().filter(|h| h.species == species);
        his.for_each(|h| h.dead = false);
    }

    /// Notes one that the game says is beside the hero, whom it may not see, or that it followed to this level.
    pub fn comes(&mut self, species: Species, turn: i64) {
        if self.watches(species) && !self.hero.is(Conditions::HALLUCINATING) {
            let Spot { place, at } = self.spot();
            // Unseen he is on one of the squares around: on the hero's own he would have left by its stairs.
            let beside = || at.around().map(|(_, at)| at).next();
            let at = self.around.nearest(species, at).or_else(beside).unwrap_or(at);
            self.sight(Sighting {
                species,
                turn,
                at: Spot { place, at },
                peaceful: false,
            });
        }
    }

    /// Notes where one that left through the ceiling or by the stairs is now. The Wizard rose in the turn he came, and a hero
    /// waited for him where he had been for 1,500 turns.
    fn moves_to(&mut self, species: Species, up: bool, turn: i64) {
        let Place { branch, level } = self.hero.place;
        let sighted = self.sighting(species).filter(|s| s.at.place == self.hero.place);
        let last = sighted.map_or(self.hero.at, |s| s.at.at);
        let next = if up { level.saturating_sub(1) } else { level + 1 };
        // The hero came into Vlad's Tower by its stairs, so it knows those.
        let tower = self.level().and_then(|l| l.way_into(Branch::Vlad));
        // One seen in that turn or the one before left from there, by stairs that it stood on and the screen does not show. Two hunts
        // went up the tower after a Vlad who had left the level below it by its own stairs, and waited there for 700 turns.
        let fresh = sighted.is_some_and(|s| s.turn + 1 >= turn);
        let from_tower = tower.is_some_and(|t| {
            let off = t.dist(last);
            let mut others = self.stairs(up).into_iter().map(|w| w.at).filter(|at| *at != t);
            off == 0 || others.all(|at| off < at.dist(last)) && (!fresh || off == 1)
        });
        let place = match self.dungeon.way_into(Branch::Vlad) {
            Some((below, first)) if !up && self.hero.place == first => below,
            Some((below, first)) if up && self.hero.place == below && from_tower => first,
            _ => Place::new(branch, next),
        };
        if place.level > 0 && self.watches(species) {
            let at = Spot {
                place,
                at: self.hero.at,
            };
            self.sight(Sighting {
                species,
                turn,
                at,
                peaceful: false,
            });
        }
    }

    /// Notes a monster on show. A reply shows only where all stand at its end: Nalzok came to the stairs and
    /// climbed them within one, and was looked for where the screen last had him.
    fn told_of(&mut self, m: &Monster, turn: i64) {
        let Some(species) = m.mnum else { return };
        let sane = !self.hero.is(Conditions::HALLUCINATING);
        // Its last row may come after the words that it left. A Caveman's Chromatic Dragon escaped downstairs, and he looked for it
        // where he stood, and then on the levels above, for 1,500 turns.
        let left = |s: &Sighting| s.turn >= turn && s.at.place != self.hero.place;
        if sane && self.watches(species) && !self.sighting(species).is_some_and(left) {
            self.sight(Sighting {
                species,
                turn,
                at: Spot {
                    place: self.hero.place,
                    at: m.at(),
                },
                peaceful: m.peace != 0,
            });
        }
    }

    fn sight(&mut self, seen: Sighting) {
        self.legs.follow(seen.species, seen.at);
        self.sighted.retain(|s| s.species != seen.species);
        self.sighted.push(seen);
    }

    /// Whether a rule asks for its last place.
    fn watches(&self, species: Species) -> bool {
        let quest = self.hero.role.info();
        let robs = self.legs.holders.iter().any(|h| !h.dead && h.species == species);
        robs || species.wards() || WATCHED.contains(&species) || [quest.leader, quest.nemesis].contains(&species)
    }

    fn see(&mut self, mut view: View) {
        let Some(status) = view.status else {
            // The menu's or the prompt's text is still what the next keys answer.
            let View {
                text,
                prompt,
                messages,
                answered,
                report,
                ..
            } = view;
            // A request refused for the prompt that is open does not say which.
            let open = text
                .contains("a prompt is open")
                .then(|| self.view.prompt.take())
                .flatten();
            let prompt = prompt.or(open);
            self.view = View {
                text,
                prompt,
                messages,
                answered,
                report,
                // Whoever types next knows that a screen hides the game.
                status: None,
                ..std::mem::take(&mut self.view)
            };
            return;
        };
        self.hero.show(&status);
        // Its title tells what body it is in, one that a copy took too, or one it took in place of another it chose.
        // A lich that became a ghoul to be rid of a sickness was taken for a lich still, and fought a bat for 50 s with 16 HP.
        let titled = || view.text.lines().any(|l| l.contains(" the ") && l.contains("St:"));
        if self.hero.polymorphed || self.hero.form.is_some() {
            let form = (Form::ALL.into_iter()).find(|f| f.titles().iter().any(|t| view.text.contains(t)));
            if form.is_some() || titled() {
                (self.hero.form, self.hero.polymorphed) = (form, form.is_none());
            }
        }
        // A hallucinating hero sees any monster as any other, and is told any name.
        let sane = !self.hero.is(Conditions::HALLUCINATING);
        if sane {
            view.monsters.retain_mut(|m| self.around.name(m));
        }
        if let (Some(at), false) = (view.at, view.engulfed) {
            self.hero.at = at;
        }
        let wizards = view
            .monsters
            .iter()
            .filter(|m| m.is(&[Species::WIZARD_OF_YENDOR]))
            .count();
        if wizards > 0 {
            let died = self
                .kills
                .iter()
                .filter(|k| k.species == Species::WIZARD_OF_YENDOR)
                .count();
            self.legs.book.doubles = self.legs.book.doubles.max(died + wizards - 1);
        }
        for m in view.monsters.iter().filter(|_| sane) {
            let Some(species) = m.species.filter(|s| self.watches(*s)) else {
                continue;
            };
            let seen = Sighting {
                species,
                turn: status.turn,
                at: Spot {
                    place: self.hero.place,
                    at: m.at,
                },
                peaceful: !m.hostile(),
            };
            self.sight(seen);
        }
        if sane {
            let place = self.hero.place;
            if let Some(keeper) = self.around.nearest(Species::SHOPKEEPER, self.hero.at) {
                Arc::make_mut(&mut self.dungeon).keeps(place, keeper);
            }
        }
        self.view = view;
    }

    /// Names the level the hero is on, by the branch, by the Oracle, and by NetHack's own maps: never by the game's word.
    fn name_level(&mut self) {
        let Place { branch, level } = self.hero.place;
        let code = self.hero.role.code();
        // A hallucinating hero sees any monster as any other.
        let sane = !self.hero.is(Conditions::HALLUCINATING);
        // Not by her fountains: two games shopped where three stood, and looked for the Quest's portal on the wrong levels.
        let oracle = || sane && self.around.nearest(Species::ORACLE, self.hero.at).is_some();
        let fixed = match (branch, level) {
            (Branch::Quest, 1) => Some(format!("{code}-strt")),
            (Branch::Quest, 3) => Some(format!("{code}-loca")),
            // It has five levels or six (`dungeon.lua`).
            (Branch::Quest, 6) if self.ruleset.finds_gear => Some(format!("{code}-goal")),
            (Branch::Vlad, n) => Some(format!("tower{n}")),
            (Branch::Gehennom, 1) => Some("valley".to_owned()),
            (Branch::Planes, n @ 1..=5) => {
                Some(["astral", "water", "fire", "air", "earth"][usize::from(n) - 1].to_owned())
            }
            (Branch::Doom, 5..=9) if oracle() => Some("oracle".to_owned()),
            (Branch::Gehennom, 4..=7) if self.ruleset.finds_gear && self.swamped() => Some("juiblex".to_owned()),
            // Below the vibrating square.
            (Branch::Gehennom, _) if self.dungeon.bottom(Branch::Gehennom) == Some(self.hero.place) => {
                Some("sanctum".to_owned())
            }
            _ => None,
        };
        let place = self.hero.place;
        let dungeon = Arc::make_mut(&mut self.dungeon);
        match fixed {
            Some(name) => dungeon.names(place, &name),
            None => dungeon.fits(place, code),
        }
    }

    /// The level the hero stands on, once it was seen.
    pub fn level(&self) -> Option<&Level> {
        self.dungeon.level(self.hero.place).map(Arc::as_ref)
    }

    pub fn spot(&self) -> Spot {
        Spot {
            place: self.hero.place,
            at: self.hero.at,
        }
    }

    pub fn in_branch(&self, b: Branch) -> bool {
        self.hero.place.branch == b
    }

    pub fn depth(&self) -> i16 {
        self.dungeon.depth(self.hero.place)
    }

    /// What is underfoot by the level's own map.
    pub fn underfoot(&self) -> Terrain {
        self.level().map_or(Terrain::Floor, |l| l.terrain(self.hero.at))
    }

    pub fn on_portal(&self) -> bool {
        let trap = self.level().and_then(|l| l.trap(self.hero.at));
        trap.is_some_and(|t| t.kind == TrapKind::MagicPortal)
    }

    /// Whether the game asks of a fountain or a sink underfoot before a potion. One that levitates reaches neither.
    pub fn over_source(&self) -> bool {
        matches!(self.underfoot(), Terrain::Fountain | Terrain::Sink) && !self.hero.is(Conditions::LEVITATING)
    }

    /// Whether the game names `what` among the things underfoot.
    pub fn here(&self, what: &str) -> bool {
        self.view.here.as_deref().is_some_and(|h| h.contains(what))
    }

    pub fn in_shop(&self) -> bool {
        self.level().is_some_and(|l| l.shop(self.hero.at))
    }

    pub fn killed(&self, species: Species) -> Option<&Kill> {
        self.kills.iter().rev().find(|k| k.species == species)
    }

    /// Who has the Bell in the Quest: its nemesis, or what he was changed into.
    pub fn foe(&self) -> Species {
        let changed = self.legs.holder(Kind::BELL_OF_OPENING).filter(|h| !h.dead);
        changed.map_or(self.hero.role.info().nemesis, |h| h.species)
    }

    /// Who has a relic by the game's rules until it is won from him.
    fn keeper(&self, relic: Kind) -> Option<Species> {
        Some(match relic {
            Kind::BELL_OF_OPENING => self.hero.role.info().nemesis,
            Kind::CANDELABRUM_OF_INVOCATION => Species::VLAD_THE_IMPALER,
            Kind::SPE_BOOK_OF_THE_DEAD => Species::WIZARD_OF_YENDOR,
            Kind::AMULET_OF_YENDOR if self.amulet_at.is_none() => Species::HIGH_CLERIC,
            _ => return None,
        })
    }

    /// Who has a relic that the hero has not, as far as it was told.
    pub fn has_it(&self, relic: Kind) -> Option<Species> {
        match self.legs.holder(relic) {
            Some(h) => (!h.dead).then_some(h.species),
            // Nobody but the Wizard comes for the Amulet, and a blind hero is told that "it" stole.
            None if relic == Kind::AMULET_OF_YENDOR && self.hero.did(Deed::Amulet) => Some(Species::WIZARD_OF_YENDOR),
            None => self.keeper(relic).filter(|k| self.killed(*k).is_none()),
        }
    }

    /// The death of whoever had a relic.
    pub fn dropped_by(&self, relic: Kind) -> Option<&Kill> {
        let who = match self.legs.holder(relic) {
            Some(h) => h.species,
            None => self.keeper(relic)?,
        };
        self.killed(who)
            .filter(|_| self.legs.holder(relic).is_none_or(|h| h.dead))
    }

    pub fn sighting(&self, species: Species) -> Option<&Sighting> {
        self.sighted.iter().find(|s| s.species == species)
    }

    pub fn in_gehennom(&self) -> bool {
        // Vlad's Tower stands in it, and no god hears a prayer from either.
        matches!(self.hero.place.branch, Branch::Gehennom | Branch::Vlad)
    }

    /// Whether the hero stands at a special level, by the game's name for it.
    pub fn at_special(&self, name: &str) -> bool {
        self.dungeon.special(name) == Some(self.hero.place)
    }

    /// Takes in that no dig goes through the floor of its level, which in the depths of Gehennom is the vibrating square's.
    pub fn floor_is_hard(&mut self) {
        if self.in_branch(Branch::Gehennom) && !self.invoked() {
            let here = self.hero.place;
            Arc::make_mut(&mut self.dungeon).deepest(here);
        }
    }

    pub fn invoked(&self) -> bool {
        self.hero.did(Deed::Invoked)
    }

    /// How many copies gambled at a fountain or throne for nothing, and how many walks there failed.
    pub fn tries(&self, at: Spot) -> (u16, u8) {
        let tries = self.wishes.tries.iter().find(|t| t.at == at);
        tries.map_or((0, 0), |t| (t.count, t.walks))
    }

    pub fn on_level(&self, place: Place) -> bool {
        self.hero.place == place
    }
}
