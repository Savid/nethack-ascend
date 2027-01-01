//! What the hero holds, as the pack's own list (`i`) and a look into its bags tell it.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hasher};

use nethack::data::{Class, Kind};
use screen::link::Wire;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::Row;
use super::item::{Thing, heading, look_of, many};
use super::peek::Peek;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Pack {
    pub items: Vec<Thing>,
    /// The number given last. What was gone and comes back has a new one.
    next: u32,
    /// How the kinds look that the hero knows, whose names no longer tell it. None where the game does not say.
    looks: BTreeMap<Kind, Option<u16>>,
    /// Whether more was learned of them since they were told.
    learned: bool,
    /// The lines told last, by their numbers, and a hash of each.
    told: Vec<(u32, u64)>,
    /// Whether something may have cursed it. A cursed bag loses things each time it is opened, and rolls dice for them.
    pub doubted: bool,
    /// Whether it was ever read.
    pub read: bool,
}

impl Pack {
    /// The same, to be looked at anew.
    pub fn unread(self) -> Pack {
        Pack { read: false, ..self }
    }

    /// Lists it, and what is in each bag that may hold something else than it did: any, once the hero `opened` one or what they hold
    /// may have `changed`.
    pub fn look<W: Wire>(&mut self, peek: &mut Peek<W>, changed: bool, opened: bool, priest: bool) {
        let list = peek.read(b"i");
        let (mut class, mut items) = (None, Vec::new());
        for line in &list {
            let line = line.trim_start();
            if let Some(c) = heading(line) {
                class = Some(c);
                continue;
            }
            if let Some((letter, name)) = entry(line) {
                items.push(Thing::read(Some(letter), name, class, priest));
            }
        }
        if items.is_empty() && !list.iter().any(|l| l.contains("Not carrying anything")) {
            return;
        }
        let old = std::mem::take(&mut self.items);
        let mut inside: Vec<Thing> = Vec::new();
        let mut all: Vec<Thing> = Vec::new();
        for thing in old {
            inside.append(&mut thing.contents.clone());
            all.push(thing);
        }
        self.learn(peek, &mut items);
        let (mut taken, mut moved) = (Vec::new(), Vec::new());
        number(&mut items, &all, &mut taken, &[same_letter]);
        for bag in items.iter_mut().filter(|t| t.holds.is_some_and(|n| n > 0)) {
            let was = all.iter().find(|t| t.id == bag.id);
            let same = was.is_some_and(|w| w.holds == bag.holds && !w.contents.is_empty());
            // Only a bag of holding does so. Heroes stood on the Astral Plane with 20 potions of full healing in an oilskin sack, and drank none.
            let risky = !matches!(bag.kind_known(), Some(Kind::SACK | Kind::OILSKIN_SACK))
                && (bag.bless == Some(-1) || self.doubted && bag.bless.is_none());
            let keeps = same && !opened && !changed || risky;
            let letter = bag.letter.filter(|_| !keeps);
            let lines = letter.map(|l| peek.read(format!("a{l}:").as_bytes()));
            // Under too much the game lets nothing be applied, and shows none of it. A Tourist's 59 cursed potions of gain level were forgotten
            // so. As she saw them again they were like any others, and she went up from Dlvl 47 by the stairs, till her time was up.
            let Some(lines) = lines.filter(|l| l.iter().any(|l| l.contains("Contents of "))) else {
                bag.contents = was.map(|w| w.contents.clone()).unwrap_or_default();
                // What the hero took out or put in is counted, the first thing in a bag that nobody had looked into too.
                if opened || was.is_some_and(|w| w.holds != bag.holds) {
                    moved.push(bag.id);
                }
                taken.extend(bag.contents.iter().map(|c| c.id));
                continue;
            };
            let held = lines.iter().skip_while(|l| !l.contains("Contents of ")).skip(1);
            let held = held.map(|l| l.trim()).filter(|l| !l.is_empty() && *l != "(end)");
            bag.contents = held.map(|l| Thing::read(None, l, None, priest)).collect();
            self.learn(peek, &mut bag.contents);
        }
        // What stayed in a bag first, then what went into it, and at last what came out. Of those that look alike a bag lists the one
        // put in last first.
        inside.reverse();
        for bag in &mut items {
            bag.contents.reverse();
            number(
                &mut bag.contents,
                &inside,
                &mut taken,
                &[same, as_told, as_many, alike, now_known],
            );
            number(&mut bag.contents, &all, &mut taken, &[same, as_told, as_many, alike]);
            bag.contents.reverse();
        }
        for from in [&all, &inside] {
            number(
                &mut items,
                from,
                &mut taken,
                &[same, as_told, as_many, alike, now_known],
            );
        }
        for t in items
            .iter_mut()
            .flat_map(|i| std::iter::once(&mut i.id).chain(i.contents.iter_mut().map(|c| &mut c.id)))
        {
            if *t == 0 {
                self.next += 1;
                *t = self.next;
            }
        }
        // A kind that the list of discoveries leaves out looks as it did before the hero knew it.
        let bare = |t: &&mut Thing| t.look.is_none() && t.known;
        let was = |t: &Thing| all.iter().chain(&inside).find(|o| o.id == t.id).and_then(|o| o.look);
        for item in &mut items {
            item.contents.iter_mut().filter(bare).for_each(|t| t.look = was(t));
            Some(item).filter(bare).into_iter().for_each(|t| t.look = was(t));
        }
        for id in moved {
            count_moved(&mut items, &all, id);
        }
        self.items = items;
        self.read = true;
    }

    /// Takes in the list of what a bag holds, which the hero opened to take something out. Says whether it was one.
    pub fn listed(&mut self, lines: &[String], priest: bool) -> bool {
        let Some(title) = lines.iter().find_map(|l| takes_out(l)) else {
            return false;
        };
        let named = self.items.iter().position(|t| t.name == title);
        let bag = named.or_else(|| self.items.iter().position(|t| t.holds.is_some_and(|n| n > 0)));
        let Some(bag) = bag else { return false };
        let (mut class, mut held) = (None, Vec::new());
        for line in lines.iter().map(|l| l.trim_start()) {
            if let Some(c) = heading(line) {
                class = Some(c);
            } else if let Some((_, name)) = entry(line) {
                held.push(Thing::read(None, name, class, priest));
            }
        }
        if held.is_empty() {
            return false;
        }
        for t in held.iter_mut().filter(|t| needs_look(t)) {
            t.look = self.looks.get(&t.kind).copied().flatten();
        }
        let mut taken: Vec<u32> = self.items.iter().map(|t| t.id).collect();
        let was = std::mem::take(&mut self.items[bag].contents);
        number(&mut held, &was, &mut taken, &[same, as_told, as_many, alike, now_known]);
        for t in held.iter_mut().filter(|t| t.id == 0) {
            self.next += 1;
            t.id = self.next;
        }
        self.items[bag].contents = held;
        true
    }

    /// Fills in how the known ones look, which the list of discoveries tells (`\\`).
    fn learn<W: Wire>(&mut self, peek: &mut Peek<W>, items: &mut [Thing]) {
        let known: Vec<Kind> = items.iter().filter(|t| needs_look(t)).map(|t| t.kind).collect();
        if known.iter().any(|k| !self.looks.contains_key(k)) {
            // "  potion of gain level (emerald)", or with a star for one known from the start.
            for line in peek.read(b"\\") {
                // A shop's price stays behind it: "potion of gain level (dark) {buy 400}". A Caveman's lost their look so, and then their curse.
                let line = line.split(" {").next().unwrap_or(&line);
                let Some((name, look)) = line.trim().trim_end_matches(')').rsplit_once(" (") else {
                    continue;
                };
                // A Samurai's own words have ours behind them: "* potion of sake [booze] (smoky)".
                let name = name.split(" [").next().unwrap_or(name).trim_start_matches(['*', ' ']);
                if let Some(kind) = Thing::read(None, name, None, false).kind_known() {
                    self.looks.insert(kind, look_of(kind.class(), look));
                }
            }
            self.learned = true;
            for kind in known {
                self.looks.entry(kind).or_default();
            }
        }
        for t in items.iter_mut().filter(|t| needs_look(t)) {
            t.look = self.looks.get(&t.kind).copied().flatten();
        }
    }

    pub fn all(&self) -> impl Iterator<Item = &Thing> {
        self.items.iter().chain(self.items.iter().flat_map(|i| &i.contents))
    }

    /// Whether it holds a thing of a kind, by its name or by a look no other kind has.
    pub fn holds(&self, kind: Kind) -> bool {
        let look = look_of(kind.class(), kind.info().look).filter(|_| !kind.shuffled());
        let is = |t: &Thing| t.known && t.kind == kind || t.look.is_some() && t.look == look;
        self.all().any(is)
    }

    /// Whether a bag holds something that looks as what goes by this letter and is as unknown.
    pub fn alike_in_bag(&self, letter: char) -> bool {
        let used = self.items.iter().find(|i| i.letter == Some(letter) && !i.known);
        let like = |t: &Thing| used.is_some_and(|u| !t.known && t.look == u.look && t.kind.class() == u.kind.class());
        self.items.iter().flat_map(|i| &i.contents).any(like)
    }

    pub fn bag(&self, letter: char) -> bool {
        self.items
            .iter()
            .any(|i| i.letter == Some(letter) && i.kind.class() == Class::Tool && i.holds.is_some())
    }

    /// Tells what changed of it since it was last told, and which looks the hero learned, or `all`.
    pub fn tell(&mut self, all: bool, row: &mut Row) {
        let mut new = Vec::new();
        let now = self.items.iter().map(|t| {
            let mut hash = DefaultHasher::new();
            t.shown(&mut hash);
            let told = (t.id, hash.finish());
            if all || !self.told.contains(&told) {
                new.push(t.json());
            }
            told
        });
        let now: Vec<(u32, u64)> = now.collect();
        let less = self.told.iter().filter(|t| now.iter().all(|n| n.0 != t.0));
        let less: Vec<u32> = less.map(|t| t.0).collect();
        if !less.is_empty() && !all {
            row.insert("less".to_owned(), json!(less));
        }
        if !new.is_empty() {
            row.insert("inv".to_owned(), Value::Array(new));
        }
        self.told = now;
        if std::mem::take(&mut self.learned) || all {
            let known = self.looks.iter().filter_map(|(kind, look)| Some(((*look)?, *kind)));
            row.insert("disc".to_owned(), json!(known.collect::<Vec<_>>()));
        }
    }
}

/// Whether two things of a name lie apart by what the game shows of them: only one is known to be blessed, or is diluted.
fn apart_from(a: &Thing, b: &Thing) -> bool {
    (a.bless, a.erode) != (b.bless, b.erode)
}

/// Moves between the open pack and a bag's contents what the pack has lost or gained since it was `old`.
fn count_moved(items: &mut [Thing], old: &[Thing], bag: u32) {
    let Some(at) = items.iter().position(|t| t.id == bag) else {
        return;
    };
    let mut held = std::mem::take(&mut items[at].contents);
    // Of two stacks that look the same the number of things in the bag tells whether all of one left it. A Monk drank his one blessed potion
    // of gain level, it was counted to the 57 cursed ones, and he took them for blessed: he was sent back 124 times for want of them.
    let whole = items[at].holds.is_some_and(|n| (n as usize) < held.len());
    for t in items.iter().filter(|t| t.id != bag) {
        let had = old.iter().find(|o| o.id == t.id).map_or(0, |o| o.count);
        let mut more = t.count.saturating_sub(had);
        // Of 58 cursed potions of gain level 16 came out, and were counted to three blessed ones first. The rules knew them for none of theirs,
        // and a Valkyrie with all she needed to rise by stood on Dlvl 50 for a minute.
        let mut like: Vec<_> = held.iter_mut().filter(|c| c.stem == t.stem).collect();
        like.sort_by_key(|c| (apart_from(c, t), if whole { c.count != more } else { c.count <= more }));
        for c in like {
            let out = more.min(c.count);
            (c.count, more) = (c.count - out, more - out);
        }
    }
    held.retain(|c| c.count > 0);
    for c in &mut held {
        let rest = c.name.trim_start_matches(|d: char| d.is_ascii_digit());
        if rest.len() < c.name.len() && c.count > 1 {
            c.name = format!("{}{rest}", c.count);
        } else if rest.len() < c.name.len() {
            let one = rest.trim_start().replacen(&many(&c.stem), &c.stem, 1);
            let vowel = one.starts_with(['a', 'e', 'i', 'o', 'u']) && !one.starts_with("uni");
            c.name = format!("{} {one}", if vowel { "an" } else { "a" });
        }
    }
    let left = |o: &Thing| items.iter().find(|t| t.id == o.id).map_or(0, |t| t.count);
    let into = old.iter().filter(|o| o.id != bag && o.worn == 0);
    let into = into.map(|o| (o, o.count.saturating_sub(left(o))));
    let into: Vec<_> = into
        .filter(|(o, gone)| *gone > 0 && held.iter().all(|c| c.id != o.id))
        .collect();
    // What looks alike lies apart where one is cursed and the other is not, which only the number of things in the bag tells: scrolls
    // wished for cursed were counted to one that was not, and wished for again until the throne was gone.
    let new = into
        .iter()
        .filter(|(o, _)| held.iter().all(|c| c.stem != o.stem))
        .count();
    let mut apart = items[at]
        .holds
        .map_or(0, |n| n as usize)
        .saturating_sub(held.len() + new);
    for (o, gone) in into {
        let like = held.iter_mut().filter(|c| c.stem == o.stem);
        match like.min_by_key(|c| apart_from(c, o)) {
            Some(c) if apart == 0 => c.count += gone,
            like => {
                apart -= usize::from(like.is_some());
                held.insert(
                    0,
                    Thing {
                        letter: None,
                        count: gone,
                        ..o.clone()
                    },
                );
            }
        }
    }
    items[at].contents = held;
}

/// Which bag a line asks what to take out of, by its name. 5.0.0 does not name it.
pub fn takes_out(line: &str) -> Option<&str> {
    let line = line.trim();
    let named = || line.strip_prefix("Take what out of ")?.strip_suffix('?');
    if line == "Take out what?" { Some("") } else { named() }
}

/// Whether its name no longer tells how it looks.
fn needs_look(t: &Thing) -> bool {
    t.known && t.kind.shuffled() && t.art.is_none()
}

fn same_letter(old: &Thing, t: &Thing) -> bool {
    old.letter == t.letter && old.may_be(t)
}

/// Those that the game tells apart by a blessing are two things, though their names are alike. A throne had shown a Monk one blessed potion of
/// gain level in her bag, a wish brought one that was cursed, and each was taken for the other: she wished for 177 more that she took for
/// blessed ones, till her time was up.
fn same(old: &Thing, t: &Thing) -> bool {
    as_told(old, t) && old.count == t.count
}

fn as_told(old: &Thing, t: &Thing) -> bool {
    old.stem == t.stem && !apart_from(old, t)
}

fn as_many(old: &Thing, t: &Thing) -> bool {
    old.stem == t.stem && old.count == t.count
}

fn alike(old: &Thing, t: &Thing) -> bool {
    old.stem == t.stem
}

fn now_known(old: &Thing, t: &Thing) -> bool {
    old.count == t.count && old.may_be(t)
}

/// Gives each of `new` that has none yet the number of the first of `from` that it `is`, unless another has it.
fn number(new: &mut [Thing], from: &[Thing], taken: &mut Vec<u32>, is: &[fn(&Thing, &Thing) -> bool]) {
    for is in is {
        for t in new.iter_mut().filter(|t| t.id == 0) {
            if let Some(old) = from.iter().find(|o| !taken.contains(&o.id) && is(o, t)) {
                t.id = old.id;
                taken.push(old.id);
            }
        }
    }
}

/// A menu's line: its key, a dash and its text.
pub fn entry(line: &str) -> Option<(char, &str)> {
    let mut chars = line.chars();
    let key = chars.next()?;
    let text = chars.as_str().strip_prefix(" - ")?;
    Some((key, text))
}

#[cfg(test)]
mod tests {
    use screen::link::{LinkError, Term, Wire};

    use super::*;

    /// A game that shows a window for each key, or none.
    struct Windows(fn(&[u8]) -> &'static str, Vec<u8>);

    impl Wire for Windows {
        fn exchange(&mut self, input: &[u8], _: u32) -> Result<bool, LinkError> {
            self.1 = format!("\x1b[H\x1b[2J{}", (self.0)(input)).into_bytes();
            Ok(true)
        }

        fn output(&self) -> &[u8] {
            &self.1
        }
    }

    #[test]
    fn what_a_sack_holds_is_known_once_something_may_have_cursed_it() {
        let shown = |now: &'static str, game| {
            let thing = |id, name| Thing {
                id,
                ..Thing::read(Some(char::from(b'a' + id as u8)), name, None, false)
            };
            let mut pack = Pack {
                doubted: true,
                items: vec![thing(1, now), thing(2, "20 potions of full healing")],
                ..Pack::default()
            };
            pack.look(
                &mut Peek::new(&mut Term::over(Windows(game, Vec::new()))),
                false,
                false,
                false,
            );
            let held = |t: &Thing| t.contents.iter().map(|c| (c.count, c.stem.clone())).collect::<Vec<_>>();
            pack.items.first().map(held).unwrap_or_default()
        };
        let potions = vec![(20, "potion of full healing".to_owned())];
        // An oilskin sack is looked into.
        let sack = shown("an oilskin sack", |keys| match keys.last() {
            Some(b':') => " Contents of your oilskin sack:\r\n\r\n 20 potions of full healing\r\n (end)",
            _ => " b - an oilskin sack containing 1 item\r\n (end)",
        });
        assert_eq!(sack, potions);
        // One that the game does not open holds what it did.
        let shut = shown("an oilskin sack", |keys| match keys.last() {
            Some(b':') => "You cannot do that while carrying so much stuff.",
            _ => " b - an oilskin sack containing 1 item\r\n (end)",
        });
        assert_eq!(shut, potions);
        // What went into a bag that may be one of holding is counted.
        let bag = shown("a bag", |_| " b - a bag containing 1 item\r\n (end)");
        assert_eq!(bag, potions);
    }

    #[test]
    fn what_the_game_tells_apart_keeps_its_number_in_a_bag() {
        // The blessed ones and the others that the bag held, and what went in. The game lists those that it calls blessed first.
        type Game = fn(&[u8]) -> &'static str;
        let put_in = |blessed: &str, others: Option<&str>, new: &str, game: Game| {
            let thing = |id, letter, name: &str| Thing {
                id,
                ..Thing::read(letter, name, None, false)
            };
            let bag = Thing {
                contents: [Some(thing(2, None, blessed)), others.map(|o| thing(4, None, o))]
                    .into_iter()
                    .flatten()
                    .collect(),
                ..thing(1, Some('b'), "a bag containing 2 items")
            };
            let mut pack = Pack {
                next: 9,
                items: vec![bag, thing(3, Some('c'), new)],
                ..Pack::default()
            };
            let mut term = Term::over(Windows(game, Vec::new()));
            pack.look(&mut Peek::new(&mut term), true, true, false);
            let ids = pack.items[0].contents.iter().map(|c| (c.id, c.count, c.bless));
            ids.collect::<Vec<_>>()
        };
        let one = put_in(
            "a blessed potion of gain level",
            None,
            "a potion of gain level",
            |keys| match keys.last() {
                Some(b':') => {
                    " Contents of your bag:\r\n\r\n a blessed potion of gain level\r\n a potion of gain level\r\n (end)"
                }
                _ => " b - a bag containing 2 items\r\n (end)",
            },
        );
        assert_eq!(one, [(2, 1, Some(1)), (3, 1, None)]);
        // The blessed ones stay what they were where the others come to be as many.
        let many = put_in(
            "5 blessed potions of gain level",
            Some("2 potions of gain level"),
            "3 potions of gain level",
            |keys| match keys.last() {
                Some(b':') => {
                    " Contents of your bag:\r\n\r\n 5 blessed potions of gain level\r\n 5 potions of gain level\r\n (end)"
                }
                _ => " b - a bag containing 2 items\r\n (end)",
            },
        );
        assert_eq!(many, [(2, 5, Some(1)), (4, 5, None)]);
    }

    #[test]
    fn the_look_of_a_kind_is_read_past_a_shops_price() {
        let lists = |keys: &[u8]| match keys.last() {
            Some(b'\\') => {
                " Discoveries\r\n\r\n   potion of gain level (dark) {buy 400}\r\n   potion of speed (puce)\r\n (end)"
            }
            _ => " a - 57 potions of gain level\r\n b - a potion of speed\r\n (end)",
        };
        let mut pack = Pack::default();
        pack.look(
            &mut Peek::new(&mut Term::over(Windows(lists, Vec::new()))),
            false,
            false,
            false,
        );
        let looks: Vec<_> = pack.items.iter().map(|t| t.look).collect();
        assert_eq!(looks, ["dark", "puce"].map(|look| look_of(Class::Potion, look)));
    }

    #[test]
    fn a_line_cut_off_at_the_edge_of_the_screen_tells_what_is_worn_and_wielded() {
        let read = |line: &str| Thing::read(None, line, None, false);
        for (name, remark) in [
            (
                "a cursed thoroughly rusty thoroughly corroded double-headed axe",
                "weapon in hands",
            ),
            ("an uncursed greased +3 gray dragon scale mail", "being worn"),
            ("a cursed ring of teleportation", "on right hand"),
            ("a +1 orcish bow", "alternate weapon; not wielded"),
            ("54 +2 orcish arrows", "in quiver"),
        ] {
            let whole = read(&format!("{name} ({remark})"));
            assert_ne!(whole.worn, 0, "{remark}");
            for end in 4..=remark.len() {
                let cut = read(&format!("{name} ({}", &remark[..end]));
                assert_eq!((cut.worn, cut.kind), (whole.worn, whole.kind), "{}", cut.name);
            }
        }
        let gloves = "an uncursed thoroughly rusty very corroded +0 pair of gauntlets of power";
        let read_as = |line: String, class| Thing::read(None, &line, Some(class), false).worn;
        assert_eq!(
            read_as(format!("{gloves} ("), Class::Armor),
            0x10,
            "nothing is left but the bracket"
        );
        assert_eq!(read_as(gloves.to_owned(), Class::Armor), 0);
        assert_eq!(read_as("a cursed pick-axe (".to_owned(), Class::Tool), 0);
        // A number that is cut off is none.
        assert_eq!(read("a wand of digging (0:12)").spe, Some(12));
        assert_eq!(read("a wand of digging (0:1").spe, None);
    }

    #[test]
    fn what_came_out_of_a_bag_is_counted_to_the_stack_it_looks_like() {
        let thing = |id, letter, name| Thing {
            id,
            ..Thing::read(letter, name, None, false)
        };
        let bag = |contents| Thing {
            contents,
            ..thing(1, Some('E'), "a bag containing 2 items")
        };
        let held = |one, other| vec![thing(2, None, one), thing(3, None, other)];
        let three = "3 blessed potions of gain level";
        // The second hero does not see that hers is blessed, and the third's are not diluted either.
        for (one, other, out, left) in [
            (
                "a potion of gain level",
                "57 potions of gain level",
                "a potion of gain level",
                [0, 57],
            ),
            (
                "57 potions of gain level",
                "a potion of gain level",
                "a potion of gain level",
                [57, 0],
            ),
            (
                "57 potions of gain level",
                "a potion of gain level",
                "2 potions of gain level",
                [55, 1],
            ),
            (three, "58 potions of gain level", "16 potions of gain level", [3, 42]),
            (
                three,
                "58 potions of gain level",
                "2 blessed potions of gain level",
                [1, 58],
            ),
            (
                "a potion of gain level",
                "56 diluted potions of gain level",
                "a diluted potion of gain level",
                [1, 55],
            ),
            (
                "a potion of gain level",
                "56 potions of gain level",
                "16 potions of gain level",
                [1, 40],
            ),
        ] {
            let old = [bag(held(one, other))];
            let mut items = [old[0].clone(), thing(4, Some('N'), out)];
            items[0].holds = Some(left.iter().filter(|n| **n > 0).count() as u32);
            count_moved(&mut items, &old, 1);
            let count = |id| items[0].contents.iter().find(|t| t.id == id).map_or(0, |t| t.count);
            assert_eq!([count(2), count(3)], left, "{out}");
        }
        // And what goes in.
        let old = [
            bag(held(three, "58 potions of gain level")),
            thing(4, Some('N'), "5 potions of gain level"),
        ];
        let mut items = [old[0].clone()];
        count_moved(&mut items, &old, 1);
        let counts: Vec<_> = items[0].contents.iter().map(|t| t.count).collect();
        assert_eq!(counts, [3, 63]);
    }
}
