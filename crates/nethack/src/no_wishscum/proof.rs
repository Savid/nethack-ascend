//! Armor that no rust, fire or rot wears down. The spell of the liches that destroys armor takes one to four steps of wear at a time from what a hero
//! wears, and what is worn through is gone, but it passes over what is proof (`do_wear.c` `destroy_arm`): it was the end of most of the light armor that
//! heroes went up in. A scroll of enchant armor that is read in confusion makes one worn piece proof, and as good as new (`read.c`
//! `seffect_enchant_armor`).

use super::live::shifted;
use super::{loot, scribe, shape};
use crate::copies::{Tried, Verdict};
use crate::data::Kind;
use crate::kit::Goal;
use crate::play::{Game, Halt};
use crate::proto::Request;
use crate::state::{Bless, Form, Item, State};
use crate::text::Conditions;
use std::time::Duration;

/// How often it makes a scroll that confuses for this, or has copies read in vain, in one game.
const TRIES: u8 = 4;

impl Item {
    /// Whether the game calls it proof, as it does once the hero saw it made so (`objnam.c` `add_erosion_words`).
    pub fn proof(&self) -> bool {
        const WORDS: [&str; 6] = [
            "rustproof",
            "corrodeproof",
            "fireproof",
            "tempered",
            "rotproof",
            "fixed",
        ];
        self.name.split(' ').any(|w| WORDS.contains(&w))
    }

    /// Whether it is light armor that stays on through its changes, has it on, and can be worn down. Nothing wears silver down.
    pub fn frail(&self) -> bool {
        self.on() && loot::clings(self) && !self.proof() && self.kind != Kind::SHIELD_OF_REFLECTION
    }
}

impl State {
    /// How many of the pieces that it goes up in the spell of the liches would wear down. With magic resistance from what no change of body takes off
    /// it does nothing to any of them (`mcastu.c`), and then only those count that wear has cost two points: read in confusion the scroll gives both
    /// back, and else it adds one or two (`read.c` `seffect_enchant_armor`). The Castle's moat and its rust monsters leave most heroes such a piece.
    pub fn frail(&self) -> usize {
        let items = || self.pack.items.iter();
        // The Sceptre falls with each body that has no hands, and the Orb is too heavy for the way up.
        match items().any(|i| i.wards() && (i.on() || i.stops_magic())) {
            true => items().filter(|i| i.frail() && i.ac_new() - i.ac() > 1).count(),
            false => items().filter(|i| i.frail()).count(),
        }
    }

    fn scrolls(&self) -> u32 {
        self.pack.sum(|i| i.kind == Kind::SCR_ENCHANT_ARMOR && !i.cursed())
    }

    /// Those that no piece under +3 waits for.
    pub fn spare_scrolls(&self) -> u32 {
        self.scrolls().saturating_sub(self.low_pieces())
    }

    /// The scroll that confuses it for this: one that no leap needs, or one that it made for it.
    fn dazer(&self) -> Option<char> {
        let dazes = self.pack.count(Kind::SCR_CONFUSE_MONSTER);
        let cursed = self.pack.count_of(Kind::SCR_TELEPORTATION, Bless::Cursed);
        let leaps = self.pack.count(Kind::SCR_TELEPORTATION) - cursed;
        let free = dazes > leaps.max(self.leaps_due()) || self.found.dazing;
        let scroll = self.pack.find(|i| i.kind == Kind::SCR_CONFUSE_MONSTER);
        scroll.filter(|_| free).and_then(|i| i.letter)
    }

    /// Whether the way to the ritual leaves it the sheets for that, and the charge where it takes one: in its own body each copy zaps itself first.
    pub fn spares_proof(&self) -> bool {
        let zaps = self.hero.form.is_none() && !self.morphs();
        self.invoked() || if zaps { self.affords() } else { self.spares_sheet() }
    }

    /// Whether it may still make some of its armor proof: in a body that is no human's the scroll that confuses does so (`read.c`).
    pub fn tempers(&self) -> bool {
        // After the ritual its last body is for the way up.
        let own = self.hero.form.is_none() && !self.hero.polymorphed && (!self.invoked() || self.remakes() > 1);
        let body = self.hero.form.is_some_and(Form::dresses) || own && self.chooses() && self.alters();
        self.reached.contains(&Goal::Wand) && self.found.tempers < TRIES && body && self.frail() > 0
    }
}

/// Reads its scrolls of enchant armor in confusion, one for each piece of light armor that is not proof, once it has one for each piece under +3 besides:
/// that is two points there or three, and wear takes no more than one or two off a piece. Of 300 pieces that heroes lost between the Valley and their last
/// save that spell had two, and heroes read 43 scrolls for this in 52 games, with 67 pieces under +3 on them. It makes the scroll that confuses where it has none
/// to spare. The game picks the piece, a cloak most often, so copies
/// read, wait till their heads are clear, and the hero goes on as the one with the most of it proof. Says whether it did something.
pub async fn harden(g: &mut Game) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    let s = &g.state;
    let shown = s.view.prompt.is_none() && s.view.status.is_some() && !s.view.engulfed && !s.in_shop();
    let sees = !s.hero.is(Conditions(Conditions::BLIND.0 | Conditions::ASTRAY.0));
    let spare = s.spare_scrolls() as usize;
    let goal = s.frail().min(spare);
    if g.copy || !shown || !sees || goal == 0 || !s.tempers() || !s.spares_proof() || s.pressed(3) {
        return Ok(false);
    }
    let Some(daze) = s.dazer() else {
        // One piece is not worth a zap and a sheet.
        return if goal > 1 { scribe::dazer(g).await } else { Ok(false) };
    };
    let mine = |i: &Item| i.kind == Kind::SCR_ENCHANT_ARMOR && !i.cursed() && !i.name.contains("unpaid");
    let Some(id) = s.pack.find(mine).map(|i| i.id) else {
        return Ok(false);
    };
    let proof = |s: &State| s.pack.items.iter().filter(|i| loot::clings(i) && i.proof()).count();
    let (had, turn, hp) = (proof(s), s.hero.turn, s.hero.hp);
    let set = g.copies(COPIES, "armor made proof", move |i, c| {
        Box::pin(async move {
            c.copy = true;
            shifted(c, i).await?;
            if c.state.hero.form.is_none() && !shape::turn(c, Form::Lich).await? {
                return Ok(());
            }
            c.keys(format!("r{daze}")).await?;
            for _ in 0..spare {
                if c.state.frail() == 0 || !c.state.hero.is(Conditions::CONFUSED) {
                    break;
                }
                let (turn, next) = (c.state.hero.turn, c.state.pack.find(mine).and_then(|i| i.letter));
                let Some(l) = next else { break };
                c.keys(format!("r{l}")).await?;
                if c.state.hero.turn == turn {
                    break;
                }
            }
            // It walks astray as long as that lasts, up to a hundred turns.
            for _ in 0..12 {
                if !c.state.hero.is(Conditions::CONFUSED) || c.state.pressed(2) {
                    break;
                }
                c.play(Request::Rest {
                    count: 10,
                    near: Some(3),
                })
                .await?;
            }
            Ok(())
        })
    });
    let mut black = false;
    let judge = |t: &Tried<()>| {
        let s = &t.state;
        black |= s.view.messages.iter().any(|m| m.contains("mottled"));
        let made = proof(s).saturating_sub(had);
        if t.out.is_err() || t.died() || made == 0 {
            return Verdict::Never;
        }
        let clear = !s.hero.is(Conditions::CONFUSED);
        if made >= goal && clear && s.hero.hp >= hp {
            return Verdict::Take;
        }
        let lost = 200 * i64::from((hp - s.hero.hp).max(0)) / i64::from(hp.max(1));
        let astray = if clear { 0 } else { 60 };
        Verdict::Worth(400 * made as i64 + 20 * i64::from(s.scrolls()) - lost - astray)
    };
    let best = set.within(Duration::from_secs(5)).best(judge).await;
    let read = best.is_some();
    g.state.found.dazing = false;
    if let Some(best) = best {
        g.replay(best.log).await?;
    } else {
        g.state.found.tempers += 1;
        if black {
            g.state.pack.learn(|i| {
                if i.id == id {
                    i.bless = Bless::Cursed;
                }
            });
        }
    }
    let now = &g.state;
    let worn: Vec<&str> = (now.pack.items.iter().filter(|i| i.on() && i.slot().is_some()))
        .map(|i| i.name.as_str())
        .collect();
    tracing::info!(read, black, goal, had, proof = proof(now), left = now.scrolls(), turns = now.hero.turn - turn, hp = now.hero.hp, worn = %worn.join("; "), text = %now.progress().summary, "armor made proof");
    Ok(read)
}
