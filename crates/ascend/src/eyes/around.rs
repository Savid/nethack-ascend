//! The monsters on the screen: a look names each new one, and its name goes with it while the hero can follow it. They are told by
//! the cells they stand on.

use nethack::data::Species;
use nethack::geom::{Branch, COLS, Place, Square};
use screen::glyphs::{BLIND, HALLU, Shade, is_monster};
use screen::link::Wire;
use screen::types::Pos;
use serde_json::json;

use super::Row;
use super::ground::{Ground, shown, square};
use super::peek::Peek;

#[derive(Clone, Debug, PartialEq)]
struct One {
    species: Species,
    at: Pos,
    glyph: char,
    shade: Shade,
    mood: Mood,
    rest: Rest,
    /// Whose a priest is, by his god's side.
    god: Option<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mood {
    Hostile,
    Peaceful,
    Tame,
}

/// Whether it may act.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rest {
    No,
    Asleep,
    /// It cannot move.
    Stuck,
    /// It meditates until the hero comes.
    Waits,
}

#[derive(Clone, Debug, Default)]
pub struct Around {
    list: Vec<One>,
    /// Where the one stands that holds the hero.
    grip: Option<Pos>,
    /// Those told of last.
    told: Vec<One>,
    /// Whether one that no glyph shows was about as the hero left the last level: whoever stands beside it comes along.
    trailed: bool,
}

/// More blanks than there are ghosts are a map forgotten.
const BLANKS: usize = 8;

/// What happened since the last screen.
pub struct Since<'a> {
    pub turns: i64,
    /// Those the game said died.
    pub fell: &'a [Species],
    /// Whether something holds the hero now.
    pub held: bool,
    /// Whether the hero lost HP.
    pub struck: bool,
    /// Where the hands saw ground go blank within the request, as under a ghost.
    pub blanks: &'a [Pos],
    /// Whether the game spoke of a ghost or a shade.
    pub ghosts: bool,
    /// Whether somebody was angered.
    pub anger: bool,
    /// Whether some may have made their peace: by a scroll, a spell or a harp.
    pub calm: bool,
    /// The three gods of the hero's faith, each with its side.
    pub gods: &'a [(String, &'static str)],
}

/// A look's words for what stands on a square.
enum Look {
    Monster {
        species: Species,
        mood: Mood,
        rest: Rest,
        holds: bool,
        god: Option<&'static str>,
    },
    Statue,
    /// Nothing that lives, or nothing the hero can name.
    Other,
}

impl Look {
    fn read(words: &str, glyph: char, gods: &[(String, &'static str)]) -> Look {
        if words.trim_start_matches("a ").starts_with("statue of") {
            return Look::Statue;
        }
        let (name, notes) = words.split_once(", ").unwrap_or((words, ""));
        let mut mood = Mood::Hostile;
        let mut name = name.strip_prefix("tail of ").unwrap_or(name);
        loop {
            let (word, rest) = name.split_once(' ').unwrap_or((name, ""));
            match word {
                "peaceful" => mood = Mood::Peaceful,
                "tame" => mood = Mood::Tame,
                "invisible" | "saddled" | "a" | "an" | "the" => {}
                _ => break,
            }
            name = rest;
        }
        let Some(species) = species(name, glyph) else {
            return Look::Other;
        };
        let rest = match notes {
            n if n.contains("can't move") => Rest::Stuck,
            n if n.contains("asleep") => Rest::Asleep,
            n if n.contains("meditating") => Rest::Waits,
            _ => Rest::No,
        };
        let of = name.split_once(" of ").map_or("", |(_, god)| god);
        Look::Monster {
            species,
            mood,
            rest,
            holds: ["holding you", "engulfing you", "swallowing you"]
                .iter()
                .any(|w| notes.contains(w)),
            god: gods.iter().find(|(god, _)| of.starts_with(god.as_str())).map(|g| g.1),
        }
    }
}

/// A line of the game's list of monsters: the square, and its glyph and name, such as "<12,4>   d  peaceful jackal".
fn listed(line: &str) -> Option<(Square, &str)> {
    let (at, rest) = line.trim_start().strip_prefix('<')?.split_once('>')?;
    let (x, y) = at.split_once(',')?;
    let at = Square::new(x.trim().parse().ok()?, y.trim().parse().ok()?);
    Some((at, rest.trim()))
}

/// The kind a look's words name.
fn species(name: &str, glyph: char) -> Option<Species> {
    let bare = name.split(" called ").next()?.split(" named ").next()?;
    let bare = bare.split(" - ").next()?;
    let god = |words: &str| bare.split_once(words).map(|(head, _)| head);
    if let Some(head) = god("priestess of ").or_else(|| god("priest of ")) {
        return Some(if head.contains("high") {
            Species::HIGH_CLERIC
        } else {
            Species::ALIGNED_CLERIC
        });
    }
    if bare.ends_with("'s ghost") || bare.ends_with("' ghost") || bare.starts_with("ghost of ") {
        return Some(Species::GHOST);
    }
    // A were in human shape is another kind than the beast.
    if glyph == '@' && bare.starts_with("were") {
        let human = |s: &Species| s.info().class == "HUMAN" && s.info().names.contains(&bare);
        return (0..Species::count()).map(Species).find(human);
    }
    let own = Species::named(bare).or_else(|| Species::named(bare.split(" of ").next()?));
    let ranked = |bare: &str| {
        let rank = bare.rsplit(" the ").next().unwrap_or(bare).to_lowercase();
        let role = RANKS.iter().find(|(_, ranks)| ranks.split('|').any(|r| r == rank))?.0;
        Species::named(role)
    };
    // A shopkeeper goes by its own name alone.
    let keeper = || (glyph == '@' && bare.starts_with(char::is_uppercase)).then_some(Species::SHOPKEEPER);
    own.or_else(|| ranked(bare)).or_else(keeper)
}

/// Another adventurer goes by its rank (`role.c`).
const RANKS: [(&str, &str); 13] = [
    (
        "archeologist",
        "digger|field worker|investigator|exhumer|excavator|spelunker|speleologist|collector|curator",
    ),
    (
        "barbarian",
        "plunderer|plunderess|pillager|bandit|brigand|raider|reaver|slayer|chieftain|chieftainess|conqueror|conqueress",
    ),
    (
        "caveman",
        "troglodyte|aborigine|wanderer|vagrant|wayfarer|roamer|nomad|rover|pioneer",
    ),
    (
        "healer",
        "rhizotomist|empiric|embalmer|dresser|medicus ossium|medica ossium|herbalist|magister|magistra|physician|chirurgeon",
    ),
    (
        "knight",
        "gallant|esquire|bachelor|sergeant|knight|banneret|chevalier|chevaliere|seignieur|dame|paladin",
    ),
    (
        "monk",
        "candidate|novice|initiate|student of stones|student of waters|student of metals|student of winds|student of fire|master",
    ),
    (
        "priest",
        "aspirant|acolyte|adept|priest|priestess|curate|canon|canoness|lama|patriarch|matriarch|high priest|high priestess",
    ),
    (
        "rogue",
        "footpad|cutpurse|rogue|pilferer|robber|burglar|filcher|magsman|magswoman|thief",
    ),
    (
        "ranger",
        "tenderfoot|lookout|trailblazer|reconnoiterer|reconnoiteress|scout|arbalester|archer|sharpshooter|marksman|markswoman",
    ),
    (
        "samurai",
        "hatamoto|ronin|ninja|kunoichi|joshu|ryoshu|kokushu|daimyo|kuge|shogun",
    ),
    (
        "tourist",
        "rambler|sightseer|excursionist|peregrinator|peregrinatrix|traveler|journeyer|voyager|explorer|adventurer",
    ),
    (
        "valkyrie",
        "stripling|skirmisher|fighter|man-at-arms|woman-at-arms|warrior|swashbuckler|hero|heroine|champion|lord|lady",
    ),
    (
        "wizard",
        "evoker|conjurer|thaumaturge|magician|enchanter|enchantress|sorcerer|sorceress|necromancer|wizard|mage",
    ),
];

struct Shown {
    at: Pos,
    glyph: char,
    shade: Shade,
}

impl Around {
    /// All go with the level.
    pub fn leave(&mut self) {
        self.trailed = self.list.iter().any(|m| m.glyph == ' ');
        self.list.clear();
        self.told.clear();
        self.grip = None;
    }

    /// Takes in a screen.
    pub fn watch<W: Wire>(&mut self, peek: &mut Peek<W>, ground: &mut Ground, since: &Since) {
        let Since { turns, held, .. } = *since;
        let view = peek.view();
        // Every monster then looks like another.
        if view.cond.contains(HALLU) || view.engulfed {
            return;
        }
        let sighted = !view.cond.contains(BLIND) && ground.place.branch != Branch::Planes;
        let mut shown: Vec<Shown> = view
            .grid
            .map()
            .filter_map(|(at, cell)| {
                let glyph = cell.ch;
                // A ghost and a shade are drawn as nothing at all.
                let ground_was = || ground.open(square(at)) || since.blanks.contains(&at);
                let blank = glyph == ' ' && sighted && at.x + 1 < COLS as u8 && ground_was();
                let is = (is_monster(glyph) && glyph != '~' || blank) && Some(at) != view.hero;
                if !is {
                    return None;
                }
                let shade = view.shade(at);
                (!ground.statues.contains(&(at, glyph, shade))).then_some(Shown { at, glyph, shade })
            })
            .collect();
        if shown.iter().filter(|s| s.glyph == ' ').count() > BLANKS {
            shown.retain(|s| s.glyph != ' ');
        }
        let hero = view.hero;
        let mut old = std::mem::take(&mut self.list);
        let mut new: Vec<&Shown> = Vec::new();
        // Another may have come to where one fell.
        let doubted = |m: &One| {
            let turned = m.mood == Mood::Peaceful
                && (since.anger || since.struck && hero.is_some_and(|h| h.chebyshev(m.at) <= 2));
            since.fell.contains(&m.species) || turned || since.calm && m.mood == Mood::Hostile
        };
        // A high priest on the Astral Plane is only one of three until the hero stands beside him.
        let nameless = |m: &One| {
            let astral = ground.place == Place::new(Branch::Planes, 1) && m.species == Species::HIGH_CLERIC;
            astral && m.god.is_none() && hero.is_some_and(|h| h.chebyshev(m.at) <= 1)
        };
        old.retain(|m| !nameless(m));
        let place = |s: &Shown, old: &mut Vec<One>, reach: Option<i64>| -> Option<One> {
            let far = |m: &One| i64::from(m.at.chebyshev(s.at));
            let alike = |m: &&One| m.glyph == s.glyph && m.shade == s.shade && !doubted(m);
            let near = |m: &&One| match reach {
                None => m.at == s.at,
                Some(more) => far(m) <= 1 + more * i64::from(m.species.info().speed) / 12,
            };
            let best = old.iter().filter(alike).filter(near).min_by_key(|m| far(m))?;
            // One of a kind that has both foes and friends about is looked at again once it moves.
            // They may have changed places too.
            let mixed = |m: &One| {
                let near = turns > 0 && m.at.chebyshev(best.at) <= 2;
                (m.glyph, m.shade) == (best.glyph, best.shade)
                    && (m.mood, m.species) != (best.mood, best.species)
                    && (near || reach.is_some())
            };
            if old.iter().any(mixed) {
                return None;
            }
            let i = old.iter().position(|m| m.at == best.at)?;
            let one = old.swap_remove(i);
            // One that slept and has moved is awake.
            let rest = if one.at == s.at { one.rest } else { Rest::No };
            Some(One { at: s.at, rest, ..one })
        };
        for s in &shown {
            match place(s, &mut old, None) {
                Some(one) => self.list.push(one),
                None => new.push(s),
            }
        }
        if turns > 0 {
            new.retain(|s| {
                let one = place(s, &mut old, Some(turns.min(20)));
                let found = one.is_some();
                self.list.extend(one);
                !found
            });
        }
        let new: Vec<Shown> = new.into_iter().map(|s| Shown { ..*s }).collect();
        self.name(peek, ground, &new, since);
        // A ghost or a shade is seen only where a blank stands for ground that is known: not in the dark, in a wall or on a level that the hero has just
        // come to. Of 1,051 sets of copies whose last words told of a shade's touch 511 named none.
        const REACH: u8 = 3;
        let near = |m: &One, r| m.glyph == ' ' && hero.is_some_and(|h| h.chebyshev(m.at) <= r);
        old.retain(|m| near(m, REACH));
        let trailed = std::mem::take(&mut self.trailed);
        if turns == 0 && since.fell.is_empty() {
            self.list.append(&mut old);
        } else if sighted && (trailed || !old.is_empty() || since.ghosts && !self.list.iter().any(|m| near(m, 1))) {
            self.haunts(peek, since);
        }
        if !held {
            self.grip = None;
        } else if self.list.iter().all(|m| Some(m.at) != self.grip) {
            self.grip = None;
            // Whoever holds the hero stands beside it.
            let beside: Vec<Shown> = self
                .list
                .iter()
                .filter(|m| hero.is_some_and(|h| h.chebyshev(m.at) == 1))
                .map(|m| Shown {
                    at: m.at,
                    glyph: m.glyph,
                    shade: m.shade,
                })
                .collect();
            self.list.retain(|m| beside.iter().all(|s| s.at != m.at));
            self.name(peek, ground, &beside, since);
        }
    }

    /// Asks the game for those near that are drawn as nothing, a ghost or a shade.
    fn haunts<W: Wire>(&mut self, peek: &mut Peek<W>, since: &Since) {
        let view = peek.view().clone();
        for (at, words) in peek.read(b"/m").iter().filter_map(|line| listed(line)) {
            let at = shown(at);
            let known = Some(at) == view.hero || self.list.iter().any(|m| m.at == at);
            if known || view.ch(at) != ' ' {
                continue;
            }
            if let Look::Monster {
                species, mood, rest, ..
            } = Look::read(words, ' ', since.gods)
            {
                self.list.push(One {
                    species,
                    at,
                    glyph: ' ',
                    shade: view.shade(at),
                    mood,
                    rest,
                    god: None,
                });
            }
        }
    }

    /// Looks at each of `new`.
    fn name<W: Wire>(&mut self, peek: &mut Peek<W>, ground: &mut Ground, new: &[Shown], since: &Since) {
        /// From so many on one list of them all is cheaper than a look at each.
        const LIST: usize = 4;
        let mut words: Vec<(usize, String)> = Vec::new();
        if new.len() >= LIST {
            let list = peek.read(b"/M");
            for (at, what) in list.iter().filter_map(|line| listed(line)) {
                let Some(i) = new.iter().position(|s| square(s.at) == at) else {
                    continue;
                };
                // A shade's glyph is a blank, and its name was read without the first letter: it passed for bare ground from then on.
                let what = if new[i].glyph == ' ' { Some(what) } else { what.get(1..) };
                words.extend(what.map(|what| (i, what.trim().to_owned())));
            }
        } else {
            for (i, s) in new.iter().enumerate() {
                words.extend(peek.farlook(s.at).map(|words| (i, words)));
            }
        }
        for (i, words) in words {
            let s = &new[i];
            match Look::read(&words, s.glyph, since.gods) {
                Look::Monster {
                    species,
                    mood,
                    rest,
                    holds,
                    god,
                } => {
                    if holds {
                        self.grip = Some(s.at);
                    }
                    self.list.push(One {
                        species,
                        at: s.at,
                        glyph: s.glyph,
                        shade: s.shade,
                        mood,
                        rest,
                        god,
                    });
                }
                Look::Statue => ground.statues.push((s.at, s.glyph, s.shade)),
                // Blank ground is that until something else is drawn there.
                Look::Other if s.glyph == ' ' => ground.statues.push((s.at, s.glyph, s.shade)),
                Look::Other => {}
            }
        }
    }

    /// The cell of the one that holds the hero, 0 for none.
    pub fn held(&self) -> i32 {
        self.grip.map_or(0, |at| square(at).cell() as i32)
    }

    /// The cells near the hero that showed a monster when last told, and no longer do.
    pub fn left(&self, hero: Square) -> Vec<Square> {
        let gone = self.told.iter().filter(|t| self.list.iter().all(|m| m.at != t.at));
        gone.map(|t| square(t.at)).filter(|at| at.dist(hero) <= 1).collect()
    }

    /// Tells what changed since it last did. `none` stands on show for a hero that is inside a monster or hallucinates.
    pub fn tell(&mut self, none: bool, row: &mut Row) {
        let now = if none { Vec::new() } else { self.list.clone() };
        let gone = self.told.iter().filter(|t| now.iter().all(|m| m.at != t.at));
        let gone: Vec<usize> = gone.map(|t| square(t.at).cell()).collect();
        if !gone.is_empty() {
            row.insert("gone".to_owned(), json!(gone));
        }
        let new: Vec<Row> = now
            .iter()
            .filter(|m| !self.told.contains(m))
            .map(|m| m.json(self.grip))
            .collect();
        if !new.is_empty() {
            row.insert("mon".to_owned(), json!(new));
        }
        self.told = now;
    }

    /// Has it tell of all again.
    pub fn again(&mut self) {
        self.told.clear();
    }
}

impl One {
    fn json(&self, grip: Option<Pos>) -> Row {
        let marks = [
            ("tame", self.mood == Mood::Tame),
            ("peace", self.mood == Mood::Peaceful),
            ("stuck", self.rest == Rest::Stuck),
            ("asleep", self.rest == Rest::Asleep),
            ("waits", self.rest == Rest::Waits),
            ("holds", grip == Some(self.at)),
        ];
        let mut one = Row::new();
        one.insert("i".to_owned(), json!(square(self.at).cell()));
        one.insert("mnum".to_owned(), json!(self.species));
        for (name, _) in marks.into_iter().filter(|m| m.1) {
            one.insert(name.to_owned(), json!(1));
        }
        if let Some(god) = self.god {
            one.insert("god".to_owned(), json!(god));
        }
        one
    }
}

#[cfg(test)]
mod tests {
    use screen::link::{LinkError, Term, Terminal};

    use super::*;

    /// A dark level with the hero on it, and what the game lists there.
    struct Dark(Vec<u8>);

    const MAP: &str = "\x1b[H\x1b[2J\x1b[11;20H.@d\x1b[12;20Hddd\x1b[23;1HTest the Aspirant         St:18 Dx:10 Co:16 In:9 Wi:18 Ch:7  \
                       Lawful\x1b[24;1HDlvl:42 $:0 HP:94(94) Pw:30(30) AC:-6 Xp:14/21000 T:4900\x1b[11;21H";
    const LIST: &str = "\x1b[H\x1b[2JAll monsters currently shown on the map:\r\n\r\n <21,8>        shade\r\n <22,9>   d  jackal\r\n \
                        <20,10>   d  jackal\r\n <21,10>   d  jackal\r\n <22,10>   d  peaceful jackal\r\n--More--";

    impl Wire for Dark {
        fn exchange(&mut self, input: &[u8], _: u32) -> Result<bool, LinkError> {
            let lists = input.ends_with(b"/m") || input.ends_with(b"/M");
            self.0 = if lists { LIST } else { MAP }.into();
            Ok(true)
        }

        fn output(&self) -> &[u8] {
            &self.0
        }
    }

    /// The square north of the hero shows nothing, whether ground is known there or not, and a shade on it touches him.
    #[test]
    fn a_shade_beside_the_hero_is_known_though_no_glyph_shows_it() {
        let beside = |lit: bool, ghosts| {
            let mut term = Term::over(Dark(Vec::new()));
            term.send(b" ").expect("a screen");
            let mut ground = Ground::new(Place::new(Branch::Gehennom, 13));
            let blanks = if lit {
                vec![shown(Square::new(21, 8))]
            } else {
                Vec::new()
            };
            let since = Since {
                turns: 1,
                fell: &[],
                held: false,
                struck: true,
                blanks: &blanks,
                ghosts,
                anger: false,
                calm: false,
                gods: &[],
            };
            let mut around = Around::default();
            around.watch(&mut Peek::new(&mut term), &mut ground, &since);
            let shade = Species::named("shade");
            let at = around
                .list
                .iter()
                .filter(|m| Some(m.species) == shade)
                .map(|m| square(m.at));
            (at.collect::<Vec<_>>(), around.list.len())
        };
        let there = vec![Square::new(21, 8)];
        assert_eq!(beside(true, false), (there.clone(), 5), "on ground that is known");
        assert_eq!(beside(false, true), (there, 5), "in the dark");
        assert_eq!(beside(false, false), (Vec::new(), 4), "nothing told of it");
    }
}
