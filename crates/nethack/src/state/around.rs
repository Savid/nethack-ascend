//! The monsters on show, as the player's view names them. They name the ones on the screen, so the reader is asked for no farlook: in
//! one race those were two keys in five of the winning line.

use std::collections::BTreeMap;

use crate::data::Species;
use crate::geom::Square;
use crate::proto::reply::{self, Mood};
use crate::proto::seen::Monster;

#[derive(Clone, Debug, Default)]
pub struct Around {
    /// By their squares' cells.
    list: BTreeMap<u16, Monster>,
    /// The cell of the monster that holds the hero, 0 for none.
    pub grip: u16,
    /// Whether the view has told of them yet. Until then more may stand here than the list tells.
    pub told: bool,
}

impl Around {
    /// Before a view tells of all that stand here.
    pub fn clear(&mut self) {
        self.list.clear();
        self.told = true;
    }

    /// Takes in those that came or changed, and then those gone. One that is only a number now, or of no known kind, is no longer who
    /// was seen there.
    pub fn change(&mut self, seen: &[Monster], gone: &[u16]) {
        self.list
            .retain(|i, _| !gone.contains(i) && seen.iter().all(|m| m.i != *i));
        self.list
            .extend(seen.iter().filter(|m| m.mnum.is_some()).map(|m| (m.i, *m)));
    }

    /// Where the nearest of a kind to a square was last made out.
    pub fn nearest(&self, species: Species, to: Square) -> Option<Square> {
        let his = self.list.values().filter(|m| m.mnum == Some(species)).map(Monster::at);
        his.min_by_key(|at| at.dist(to))
    }

    /// What nymph stands beside a square.
    pub fn nymph(&self, to: Square) -> Option<Species> {
        let near = self.list.values().filter(|m| m.at().beside(to));
        near.filter_map(|m| m.mnum).find(|s| s.info().class == "NYMPH")
    }

    /// Whether the nearest of a kind to a square is peaceful, and no pet.
    pub fn peaceful(&self, species: Species, to: Square) -> bool {
        let his = self.list.values().filter(|m| m.mnum == Some(species));
        his.min_by_key(|m| m.at().dist(to))
            .is_some_and(|m| m.peace > 0 && m.tame == 0)
    }

    /// Where the monster stands that holds the hero.
    pub fn holder(&self) -> Option<Square> {
        self.list.get(&self.grip).map(Monster::at)
    }

    /// Says what a monster on the screen is, and whether it is one: a statue has the letter of what it is of, and in a race a
    /// hero struck one 1,956 times. The view lists no worm's tail, nothing for where an unseen one was, and none that the hero
    /// can no longer make out, as in water: the game calls that one "it".
    pub fn name(&self, m: &mut reply::Monster) -> bool {
        // One the hero is only warned of is a number.
        if m.glyph == '~' || m.glyph == 'I' || m.glyph.is_ascii_digit() {
            return true;
        }
        let known = self.list.values().find(|k| k.at() == m.at);
        let Some((seen, species)) = known.and_then(|k| Some((k, k.mnum?))) else {
            return !self.told || m.name.split([' ', ',']).any(|w| w == "it");
        };
        m.species = Some(species);
        m.mood = match (seen.tame, seen.peace) {
            (0, 0) => Mood::Hostile,
            (0, _) => Mood::Peaceful,
            _ => Mood::Tame,
        };
        m.still = seen.asleep != 0 || seen.stuck != 0 || seen.waits != 0;
        m.name = species.to_string();
        true
    }
}
