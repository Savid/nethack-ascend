//! What a player sees of a game, told to the rules in the rows they read (`nethack::proto::seen`), and made from the screen alone: any
//! NetHack 5.0's, over any terminal. What the screen does not show a few looks tell that take no game time.
//!
//! [`Eyes`] stands beside a [`Play`] for as long as its game lives, and is cloned with it. After every request it tells in one row
//! what changed.

mod around;
mod deeds;
mod ground;
mod item;
mod options;
mod pack;
mod peek;
mod place;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use nethack::conduct::Conducts;
use nethack::data::role::Role;
use nethack::data::{Class, Kind, Species};
use nethack::geom::{Branch, Place, Square};
use nethack::image::Character;
use nethack::text::{Conditions, Hunger, Load, Said};
use screen::glyphs::{BLIND, is_item};
use screen::link::{LinkError, Term, Terminal, Wire};
use screen::play::Play;
use screen::screen::{Phase, View};
use screen::types::{MAP_SQUARES, Pos, Reply};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use around::{Around, Since};
use deeds::Deeds;
pub use deeds::called;
use ground::{Ground, News, beside, shown, square};
use item::Thing;
use pack::{Pack, takes_out};
use peek::{Peek, page};
use place::{Label, Overview, label};

/// A row of the player's view, or a part of one.
type Row = serde_json::Map<String, Value>;

/// What one request came to.
#[derive(Clone, Debug, Default)]
pub struct Told {
    /// Rows, a line each.
    pub rows: Vec<u8>,
}

/// Where a game stands, by which a replay tells that it goes as the one it repeats.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stands {
    pub turn: i64,
    pub hp: i32,
    pub x: u8,
    pub y: u8,
}

#[derive(Clone, Debug, Default)]
pub struct Eyes {
    /// Whether it has looked at its game yet.
    open: bool,
    hero: Arc<Hero>,
    now: Body,
    /// The hero's part of the last row, by [`HERO`].
    told: [i32; HERO.len()],
    /// The last messages told, each with its turn.
    heard: VecDeque<(i64, Arc<str>)>,
    /// The turn of the last row.
    turn: i64,
    place: Place,
    depth: i16,
    /// The status line's name for the level.
    location: String,
    first: BTreeMap<Branch, i16>,
    levels: BTreeMap<Place, Arc<Ground>>,
    around: Around,
    pack: Pack,
    deeds: Deeds,
    /// Whether anything was ever stolen from the hero.
    robbed: bool,
    /// Whether the Quest's leader called or spoke to the hero since the overview was read, which says on which level he waits and whether he let the
    /// hero in.
    called: bool,
    /// Whether it looks at what lies about.
    seeks: bool,
    /// What a request with a window or a question left open keeps for later.
    late: Late,
    again: bool,
}

/// Who the hero is.
#[derive(Clone, Debug, Default)]
struct Hero {
    role: Role,
    character: Character,
    /// The gods of its faith, each with its side.
    gods: Vec<(String, &'static str)>,
    /// What the game said as it began, which one that is under way has said long since: its greeting, and what its day does to Luck.
    /// Every whole row says it again, as the rules take who the hero is from it, and hearing it twice changes nothing.
    opening: Vec<String>,
}

/// How many messages a whole row repeats.
const REPEATED: usize = 50;

/// What still has to be looked at.
#[derive(Clone, Debug, Default)]
struct Late {
    pack: bool,
    bags: bool,
    /// Whether the hero opened one.
    opened: bool,
    fell: Vec<Species>,
    messages: Vec<String>,
    keys: String,
    blanks: Vec<Pos>,
}

impl Late {
    /// Whether the hero took stairs last, and those up.
    fn climbs(&self) -> Option<bool> {
        // One who tears through a web on the way there, or falls down the stairs, takes them all the same.
        const FELL: [&str; 5] = [
            "You fall through",
            "opens up under you",
            "gaping hole",
            "shaft!",
            "through the trap door!",
        ];
        let fell = |m: &String| FELL.iter().any(|w| m.contains(w));
        let last = self.keys.chars().rev().find(|c| matches!(c, '<' | '>'))?;
        (!self.messages.iter().any(fell)).then_some(last == '<')
    }
}

/// How the hero came to a level.
struct Came {
    from: Place,
    at: Square,
    /// By stairs or a ladder, and those up.
    stairs: Option<bool>,
    /// Whether the game says that it stands on their other end, where it was asked.
    stands: Option<bool>,
    /// Through a hole it made where it stood.
    dug: bool,
}

/// The status line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Body {
    turn: i64,
    at: Square,
    hp: i32,
    most: i32,
    ac: i32,
    level: u8,
    hunger: u8,
    load: u8,
    conditions: u32,
    changed: bool,
    swallowed: bool,
    /// -1 for chaotic, 0 for neutral, 1 for lawful.
    align: i8,
}

/// What a row tells of the hero, by the game's names.
const HERO: [&str; 17] = [
    "x",
    "y",
    "dn",
    "dl",
    "dep",
    "hp",
    "hpmax",
    "ac",
    "xl",
    "hs",
    "cap",
    "cond",
    "poly",
    "invis",
    "held",
    "swallowed",
    "align",
];

/// What the game says as the fountain or the throne the hero is on goes.
const VANISHED: [&str; 3] = ["fountain dries up", "fountain disappears", "in a puff of logic"];
/// Traps the hero sets off or makes under itself, which show once it leaves them.
const SPRUNG: [(&str, u8); 8] = [
    ("You dig a pit", 11),
    ("You fall into a pit", 11),
    ("There's a pit", 11),
    ("You land on a set of sharp iron spikes", 12),
    ("A bear trap closes on", 5),
    ("You stumble into a spider web", 18),
    ("You are caught in the web", 18),
    // A copy whose last square to look at was this one did not know that it had found it, and one that died there told nobody.
    ("You feel a strange vibration", 23),
];

/// The screen's reader counts hunger and load before the conditions, and those in the order of the game's bits (`botl.h`).
const CONDITIONS: u32 = 11;

/// Writes a row down, its kind first, by which readers know it.
fn line(body: Row) -> Vec<u8> {
    let body = Value::Object(body).to_string();
    format!("{{\"k\":\"view\",{}\n", &body[1..]).into_bytes()
}

/// What it knows that another look at the game does not tell.
#[derive(Default, Serialize, Deserialize)]
pub struct Memory {
    place: Place,
    depth: i16,
    location: String,
    first: BTreeMap<Branch, i16>,
    levels: Vec<Arc<Ground>>,
    pack: Pack,
    deeds: Deeds,
    heard: VecDeque<(i64, Arc<str>)>,
    robbed: bool,
}

impl Eyes {
    /// Those of a game that is looked at for the first time, by whoever remembers this of it. For a hero that finds its gear
    /// (`seeks`) they look at each thing that comes to lie on the map.
    pub fn new(memory: Memory, seeks: bool) -> Eyes {
        let levels = memory.levels.into_iter().map(|g| (g.place, g)).collect();
        Eyes {
            place: memory.place,
            depth: memory.depth,
            location: memory.location,
            first: memory.first,
            levels,
            pack: memory.pack.unread(),
            deeds: memory.deeds,
            heard: memory.heard,
            robbed: memory.robbed,
            seeks,
            ..Eyes::default()
        }
    }

    pub fn memory(&self) -> Memory {
        Memory {
            place: self.place,
            depth: self.depth,
            location: self.location.clone(),
            first: self.first.clone(),
            levels: self.levels.values().cloned().collect(),
            pack: self.pack.clone(),
            deeds: self.deeds.clone(),
            heard: self.heard.clone(),
            robbed: self.robbed,
        }
    }

    /// Where the hero stands, as last seen.
    pub fn stands(&self) -> Stands {
        Stands {
            turn: self.now.turn,
            hp: self.now.hp,
            x: self.now.at.x,
            y: self.now.at.y,
        }
    }

    /// The level it stands on, as last seen.
    pub fn place(&self) -> Place {
        self.place
    }

    /// How far that is below the surface: the planes over it count from -1.
    pub fn depth(&self) -> i16 {
        self.depth
    }

    /// The name of each thing in the open pack, and the game's bits for where it is worn.
    pub fn pack(&self) -> impl Iterator<Item = (&str, u32)> {
        self.pack.items.iter().map(|t| (t.name.as_str(), t.worn))
    }

    /// The god of the hero's own side.
    pub fn god(&self) -> Option<&str> {
        let own = |(_, side): &&(String, &str)| *side == self.hero.character.align;
        self.hero.gods.iter().find(own).map(|(god, _)| god.as_str())
    }

    /// Who the hero is, known once [`Eyes::open`] has succeeded.
    pub fn hero(&self) -> &Character {
        &self.hero.character
    }

    /// Looks at a game that is already under way, whoever started it: dismisses what it waits with, sets the options the screen must
    /// be drawn with, and tells all of it. Do this before its first request, whose reply lacks the turn otherwise. The game must wait for a command, not for an answer to a question.
    pub fn open<W: Wire>(&mut self, play: &mut Play<Term<W>>) -> Result<Told, LinkError> {
        play.sync()?;
        let mut peek = Peek::new(play.term_mut());
        let version = peek.read(b"v").join(" ");
        peek.close();
        // The rules are those of 5.0, which its makers called 3.7 while they worked on it.
        let known = |v: &str| v.starts_with("5.") || v.starts_with("3.7");
        let number = version.split("Version ").nth(1);
        if let Some(number) = number.and_then(|v| v.split_whitespace().next()).filter(|v| !known(v)) {
            return Err(LinkError::Protocol(format!(
                "this is NetHack {number}, and only 5.0 is known here"
            )));
        }
        if play.term_mut().view().phase() == Phase::Play {
            let mut peek = Peek::new(play.term_mut());
            let unfit = options::unfit(&mut peek);
            peek.close();
            if let Some(option) = unfit {
                return Err(LinkError::Protocol(format!(
                    "can't play with {option}. Change it with O, then retry"
                )));
            }
        }
        let reply = play.show();
        let told = self.after(play, "", &reply);
        if self.open {
            Ok(told)
        } else {
            let view = play.term_mut().view();
            Err(LinkError::Protocol(format!(
                "the game waits at {:?}: {}",
                view.phase().name(),
                view.msg
            )))
        }
    }

    /// The conducts that the game says are kept, which it tells at no game time. None where it waits for something else than a command.
    pub fn conducts<W: Wire>(play: &mut Play<Term<W>>) -> Option<Conducts> {
        let term = play.term_mut();
        if term.view().phase() != Phase::Play {
            return None;
        }
        let mut peek = Peek::new(term);
        let lines = peek.read(b"#conduct\r");
        peek.close();
        Some(Conducts::kept(&lines))
    }

    /// Has the next answer tell the whole game again: whoever plays on knows less than was told.
    pub fn again(&mut self) {
        self.again = true;
    }

    /// Looks at what `request` came to, which `play` answered with `reply`.
    pub fn after<W: Wire>(&mut self, play: &mut Play<Term<W>>, request: &str, reply: &Reply) -> Told {
        let term = play.term_mut();
        let keys = keys_of(request, reply);
        self.late.keys.push_str(&keys);
        if !self.open && term.view().phase() == Phase::Play {
            let mut peek = Peek::new(term);
            options::set(&mut peek);
            self.meet(&mut peek);
            self.deeds.recall(&mut peek);
            peek.close();
        }
        let turn = term.view().status.turn.map_or(self.now.turn, i64::from);
        let mut touched = false;
        for message in &reply.facts.msgs {
            touched |= !idle(message);
            self.hear(message);
        }
        let said = self.say(turn, &reply.facts.msgs);
        let mut row = Row::new();
        if !said.is_empty() {
            row.insert("said".to_owned(), json!(said));
        }
        for a in &reply.facts.answered {
            self.deeds.answered(&a.prompt, &a.key);
        }
        self.late.messages.extend(reply.facts.msgs.iter().cloned());
        // What is used may tell what others that look so in a bag are.
        let pairs = || keys.chars().zip(keys.chars().skip(1));
        self.late.bags |= pairs().any(|(verb, l)| "rqPWz".contains(verb) && self.pack.alike_in_bag(l));
        // Water or fire gets at what is in a bag, and a thief at the bag.
        self.late.bags |= reply.facts.msgs.iter().any(|m| m.contains("bag"));
        let blank = |m: &&screen::types::Monster| m.glyph == ' ';
        self.late.blanks = reply
            .facts
            .monsters
            .iter()
            .filter(blank)
            .map(|m| Pos::new(m.y, m.x))
            .collect();
        let view = term.view();
        let shows = view.phase() == Phase::Play && view.hero.is_some() && view.status.turn.is_some();
        self.late.pack |= touched || uses(&keys);
        self.late.opened |= pairs().any(|(a, l)| a == 'a' && self.pack.bag(l));
        if !shows {
            let lists = |view: &View| view.menu && page(view).iter().any(|l| takes_out(l).is_some());
            if self.open && lists(term.view()) {
                let lines = Peek::new(term).listed();
                if self.pack.listed(&lines, self.hero.role == Role::Priest) {
                    self.pack.tell(false, &mut row);
                }
            }
            if !self.open {
                // The first row holds all that was said before it.
                return Told::default();
            }
            self.glance(term.view(), &mut row);
            return self.told(turn, row);
        }
        let late = std::mem::take(&mut self.late);
        let mut peek = Peek::new(term);
        let whole = std::mem::take(&mut self.again) || !self.open;
        if whole {
            let opening = self.hero.opening.iter().map(|text| json!([turn, text]));
            let all: Vec<Value> = if self.open {
                row.insert("heard".to_owned(), json!(self.heard));
                opening.chain(said).collect()
            } else {
                opening.chain(self.heard.iter().map(|m| json!(m))).collect()
            };
            row.insert("whole".to_owned(), json!(1));
            row.insert("said".to_owned(), Value::Array(all));
        }
        self.look(&mut peek, late, whole, &mut row);
        peek.close();
        self.open = true;
        self.told(turn, row)
    }

    /// The row, if it tells anything.
    fn told(&mut self, turn: i64, mut row: Row) -> Told {
        if row.is_empty() && self.turn == turn {
            return Told::default();
        }
        self.turn = turn;
        row.insert("t".to_owned(), json!(turn));
        Told { rows: line(row) }
    }

    /// What was said, as a row has it.
    fn say(&mut self, turn: i64, messages: &[String]) -> Vec<Value> {
        let mut said: Vec<Value> = messages.iter().map(|text| json!([turn, text])).collect();
        // The words of the Quest come in a window, and which of the messages those are nobody can tell.
        if self.place.branch == Branch::Quest && !messages.is_empty() {
            said.push(json!({"text": messages}));
        }
        self.heard
            .extend(messages.iter().map(|text| (turn, text.as_str().into())));
        let over = self.heard.len().saturating_sub(REPEATED);
        self.heard.drain(..over);
        said
    }

    /// Takes in what a screen shows with a window or a question open. The rest is looked at once that is gone.
    fn glance(&mut self, view: &View, row: &mut Row) {
        if view.status.hp.is_some() && view.status.turn.is_some() && !view.menu {
            let at = self.now.at;
            self.read_status(view);
            self.now.at = at;
            // A question at the top leaves the map as it is. A scroll that shows every trap asks at once what to call it, and whoever
            // read it wants to know them before it answers.
            if !view.more && view.status.location.as_ref() == Some(&self.location) {
                let was = shown(self.now.at);
                let all = (0..MAP_SQUARES).map(Pos::from_index).filter(|p| view.ch(*p) == '@');
                if let Some(p) = all.min_by_key(|p| p.chebyshev(was)) {
                    self.now.at = square(p);
                }
                // Whoever is swallowed sees no ground. The walls about it were taken for the level's: a Priest had one before the door of the
                // Castle's last tower.
                let swallowed = self.now.swallowed || view.stomach();
                if let Some(g) = self.levels.get_mut(&self.place).filter(|_| !swallowed) {
                    let mut news = News::default();
                    let g = Arc::make_mut(g);
                    g.observe(view, &mut news);
                    locked(view, g, &mut news, self.now.at, &self.late);
                    g.tell(&news, false, row);
                }
            }
        }
        self.tell_hero(false, row);
        self.deeds.tell(false, row);
    }

    /// Learns who the hero is (`^X`).
    fn meet<W: Wire>(&mut self, peek: &mut Peek<W>) {
        const DAYS: [(&str, &str); 2] = [
            ("full moon in effect", "You are lucky!  Full moon tonight."),
            (
                "Friday the 13th",
                "Watch out!  Bad things can happen on Friday the 13th.",
            ),
        ];
        let lines = peek.read(b"\x18");
        peek.close();
        let character = deeds::character(&lines);
        let mut opening = vec![format!("Hello, welcome to NetHack!  You are a {}.", called(&character))];
        let days = DAYS.iter().filter(|(words, _)| lines.iter().any(|l| l.contains(words)));
        opening.extend(days.map(|(_, says)| (*says).to_owned()));
        self.hero = Arc::new(Hero {
            role: Role::named(&character.role).unwrap_or_default(),
            gods: deeds::gods(&lines, &character.align),
            character,
            opening,
        });
    }

    /// Everything the map and the looks tell.
    fn look<W: Wire>(&mut self, peek: &mut Peek<W>, late: Late, whole: bool, row: &mut Row) {
        let before = self.now;
        self.read_status(peek.view());
        let turns = self.now.turn - before.turn;
        let from = self.place;
        let new_level = self.travel(peek, &late, before.at, row);
        // Whoever plays on from an older save may know a false level.
        if self.called || whole {
            self.overview(peek, row);
        }
        // Where somebody's wand sent the hero as it came, no stairs are: a Monk went for four false ones.
        let sent = late.messages.iter().any(|m| m.contains("in a different location"));
        // The Amulet's force throws who climbs in Gehennom down again, beside no stairs (`do.c` `goto_level`): one had 43 false ones on a level.
        let stairs = late.climbs().filter(|up| {
            let (low, high) = if *up { (self.place, from) } else { (from, self.place) };
            !sent && (from.branch != self.place.branch || low.level + 1 == high.level)
        });
        let stands = stairs
            .filter(|_| new_level && self.open)
            .and_then(|up| self.on_stairs(peek, !up));
        peek.close();
        let mut news = News::default();
        let mut ground = self
            .levels
            .remove(&self.place)
            .unwrap_or_else(|| Arc::new(Ground::new(self.place)));
        let g = Arc::make_mut(&mut ground);
        if new_level {
            let came = Came {
                from,
                at: before.at,
                stairs,
                stands,
                dug: late.messages.iter().any(|m| m.contains("You dig a hole through")),
            };
            self.arrive(g, &mut news, self.open.then_some(came));
        }
        if !self.now.swallowed {
            g.observe(peek.view(), &mut news);
        }
        for message in late.messages.iter().filter(|_| !new_level) {
            if let Some((_, kind)) = SPRUNG.iter().find(|(words, _)| message.contains(words)) {
                g.name_trap(&mut news, self.now.at, *kind);
            }
        }
        if !new_level {
            g.sinks(&mut news, self.now.at, &late.messages);
        }
        // Under the hero, or what lies there, no glyph shows it.
        if !new_level
            && late
                .messages
                .iter()
                .any(|m| m.contains("There is") && m.contains(" throne here"))
        {
            g.throne(&mut news, self.now.at);
        }
        if !new_level
            && late
                .messages
                .iter()
                .any(|m| m.contains("top of a stairwell leading down"))
        {
            g.came_by(&mut news, self.now.at, false, false, None);
        }
        // Where a monster stood on them, the hero came out beside them, and a corpse on them shows in their place: a Rogue found no way
        // out of Vlad's Tower in 150 games.
        if let Some((up, ladder)) = late
            .messages
            .iter()
            .filter_map(|m| steps_told(m))
            .next_back()
            .filter(|_| !sent)
        {
            g.steps(&mut news, self.now.at, up, ladder);
        }
        // It came out beside them, then.
        let none = |m: &String| m.contains("can't go up here") || m.contains("can't go down here");
        if !new_level && late.keys.ends_with(['<', '>']) && late.messages.last().is_some_and(none) {
            g.no_steps(&mut news, self.now.at);
        }
        let gone = |m: &String| VANISHED.iter().any(|words| m.contains(words));
        if !new_level && late.messages.iter().any(gone) {
            g.vanish(&mut news, self.now.at);
        }
        if !new_level {
            locked(peek.view(), g, &mut news, self.now.at, &late);
        }
        // A step that takes no time and says nothing met rock.
        let still = !new_level && turns == 0 && before.at == self.now.at && late.messages.is_empty();
        let steps = beside(shown(self.now.at)).find(|(key, _)| late.keys.ends_with(char::from(*key)));
        if let Some((_, to)) = steps.filter(|(_, to)| still && peek.view().ch(*to) == ' ') {
            g.rock(&mut news, square(to));
        }
        self.study(peek, g, &mut news);
        let held = self.now.conditions & (Conditions::HELD.0 | Conditions::GRABBED.0) != 0;
        const ANGER: [&str; 6] = ["angry", "Infidel", "infidel", "caitiff", "Thief", "How dare"];
        let since = Since {
            turns,
            fell: &late.fell,
            held,
            struck: self.now.hp < before.hp,
            blanks: &late.blanks,
            ghosts: late
                .messages
                .iter()
                .any(|m| m.contains("shade") || m.contains(" ghost")),
            calm: late
                .messages
                .iter()
                .any(|m| m.contains("friendlier") || m.contains("more amiable")),
            anger: late.messages.iter().any(|m| ANGER.iter().any(|w| m.contains(w))),
            gods: &self.hero.gods,
        };
        self.around.watch(peek, g, &since);
        // What a thief drops as it dies beside the hero, a glyph alone does not name.
        for at in self.around.left(self.now.at).into_iter().filter(|_| self.robbed) {
            if is_item(peek.view().ch(shown(at))) {
                let thing = peek
                    .farlook(shown(at))
                    .map(|words| Thing::read(None, &words, None, false));
                news.lies(at, thing.and_then(|t| t.lying()));
            }
        }
        if self.seeks {
            self.seek(peek, g, &mut news);
        }
        if late.pack || !self.pack.read {
            self.pack
                .look(peek, late.bags, late.opened, self.hero.role == Role::Priest);
        }
        self.deeds.look(peek, &self.pack, self.place);
        self.tell_hero(whole, row);
        g.tell(&news, whole || new_level, row);
        self.levels.insert(self.place, ground);
        if whole {
            self.around.again();
        }
        let blurred = self.now.swallowed || self.now.conditions & Conditions::HALLUCINATING.0 != 0;
        self.around.tell(blurred, row);
        self.pack.tell(whole, row);
        self.deeds.tell(whole, row);
    }

    /// Looks at what lies about anew. The letter alone tells the class of a thing, which is all that is asked of most.
    fn seek<W: Wire>(&self, peek: &mut Peek<W>, g: &mut Ground, news: &mut News) {
        if self.now.swallowed || self.now.conditions & Conditions::HALLUCINATING.0 != 0 {
            return;
        }
        peek.close();
        let new = g.new_things(peek.view(), news);
        for (at, mark) in new {
            let class = match mark.0 {
                '$' => Some(Kind::GOLD_PIECE),
                '!' => Some(Kind::unknown(Class::Potion)),
                '?' => Some(Kind::unknown(Class::Scroll)),
                '/' => Some(Kind::unknown(Class::Wand)),
                '=' => Some(Kind::unknown(Class::Ring)),
                '"' | ',' => Some(Kind::unknown(Class::Amulet)),
                _ => None,
            };
            let named = |words: String| Thing::read(None, &words, None, false).lying();
            let what = match class {
                Some(kind) => Some(i32::from(kind.0)),
                None => peek.farlook(shown(at)).and_then(named),
            };
            // Something lies there, whatever it is, and may hide what is under it.
            let what = what.filter(|w| *w != 0).unwrap_or_else(|| {
                let class = match mark.0 {
                    '%' | ':' => Class::Food,
                    ')' => Class::Weapon,
                    '[' | ']' => Class::Armor,
                    '(' => Class::Tool,
                    _ => Class::Other,
                };
                i32::from(Kind::unknown(class).0)
            });
            g.things.insert(at.cell() as u16, (mark, what));
            news.lies(at, Some(what));
        }
    }

    fn read_status(&mut self, view: &View) {
        let s = &view.status;
        let line = &view.rows[view.rows.len() - 1];
        let changed = s.xl.is_none();
        let most = s.hpmax.unwrap_or(self.now.most);
        self.now = Body {
            turn: s.turn.map_or(self.now.turn, i64::from),
            at: view.hero.filter(|p| p.on_map()).map_or(self.now.at, square),
            hp: s.hp.unwrap_or(self.now.hp),
            most,
            ac: s.ac.unwrap_or(self.now.ac),
            level: s.xl.and_then(|l| u8::try_from(l).ok()).unwrap_or(self.now.level),
            hunger: Hunger::of_words(line) as u8,
            load: Load::of_words(line) as u8,
            conditions: ((view.cond.0 >> CONDITIONS) & 0x3fff_ffff) as u32,
            changed,
            swallowed: view.engulfed,
            align: match s.alignment {
                Some("Chaotic") => -1,
                Some("Neutral") => 0,
                Some("Lawful") => 1,
                _ => self.now.align,
            },
        };
    }

    /// Tells what changed of the hero since it was last told, or `all`.
    fn tell_hero(&mut self, all: bool, row: &mut Row) {
        let b = &self.now;
        let now: [i32; HERO.len()] = [
            b.at.x.into(),
            b.at.y.into(),
            u8::from(self.place.branch).into(),
            self.place.level.into(),
            self.depth.into(),
            b.hp,
            b.most,
            b.ac,
            b.level.into(),
            b.hunger.into(),
            b.load.into(),
            b.conditions as i32,
            // Which form it is the status line does not say.
            if b.changed { 0 } else { -1 },
            self.deeds.invisible.into(),
            self.around.held(),
            b.swallowed.into(),
            b.align.into(),
        ];
        let news = HERO
            .iter()
            .zip(now)
            .zip(self.told)
            .filter(|((_, now), was)| all || now != was);
        let news: Row = news.map(|((name, now), _)| ((*name).to_owned(), json!(now))).collect();
        if !news.is_empty() {
            row.insert("hero".to_owned(), Value::Object(news));
        }
        self.told = now;
    }

    /// Takes in one line of the game's own words.
    fn hear(&mut self, message: &str) {
        self.deeds.hear(message);
        // The leader speaks in quotes, and has more to say to one he has let in (`quest.lua`, `encourage`). The words he does that with come once, and
        // a Caveman who had missed them went after him for 200 seconds: whether he did stands in the overview.
        self.called |= self.place == Place::new(Branch::Quest, 1) && message.starts_with('"');
        for said in Said::read(message) {
            match said {
                Said::CursedItems => self.pack.doubted = true,
                Said::CursesLifted => self.pack.doubted = false,
                Said::Stole { .. } => self.robbed = true,
                Said::QuestCalled => self.called = true,
                // Vlad's bites had cost a Barbarian four levels as a jabberwock. She played the drum where only her old level would have woken the
                // Wizard, again and again for 40 s.
                Said::Level(n) => self.now.level = n,
                _ => {}
            }
            if let Said::Killed(Some(who)) | Said::Died(Some(who)) = said {
                self.late.fell.push(who);
            }
        }
    }

    /// Finds out which level this is, and whether it is another than the last.
    fn travel<W: Wire>(&mut self, peek: &mut Peek<W>, late: &Late, from: Square, row: &mut Row) -> bool {
        let Some(location) = peek.view().status.location.clone() else {
            return false;
        };
        if location == self.location {
            return false;
        }
        let (was, depth) = (self.place, self.depth);
        self.location.clone_from(&location);
        self.around.leave();
        let first = |b: Branch| self.first.get(&b).copied();
        match label(&location) {
            Some(Label::Is(place)) => {
                self.place = place;
                self.depth = match place.branch {
                    // A portal's two ends lie equally deep.
                    Branch::Quest => first(Branch::Quest).unwrap_or(depth) + i16::from(place.level) - 1,
                    Branch::Planes => i16::from(place.level) - 6,
                    Branch::Ludios => depth,
                    _ => i16::from(place.level),
                };
                if place.level == 1 || first(place.branch).is_none() {
                    self.first
                        .entry(place.branch)
                        .or_insert(self.depth - i16::from(place.level) + 1);
                }
            }
            Some(Label::Depth(n)) => {
                let stair = self.levels.get(&was).and_then(|g| g.stair(from)).and_then(|w| w.to);
                // The lowest level of Vlad's Tower lies as deep as the one above its stairs. A Samurai took it for that, and looked for the
                // tower till the end.
                let sure = was.branch != Branch::Gehennom || n > self.depth;
                let known = stair.filter(|to| sure && late.climbs().is_some() && self.depth_of(*to) == Some(n));
                let told = known.or_else(|| self.fell_to(late, n));
                self.depth = n;
                match told {
                    Some(place) => self.place = place,
                    None => {
                        let over = self.overview(peek, row);
                        self.place = over
                            .here
                            .unwrap_or(Place::new(was.branch, u8::try_from(n).unwrap_or(1)));
                    }
                }
            }
            None => return false,
        }
        true
    }

    /// Reads the overview, and tells what it notes of the levels.
    fn overview<W: Wire>(&mut self, peek: &mut Peek<W>, row: &mut Row) -> Overview {
        let over = Overview::read(&peek.read(b"\x0f"));
        self.called = false;
        self.first.extend(over.first.iter().copied());
        let note = |(p, note): &(Place, &str)| {
            let depth = self.depth_of(*p).unwrap_or(self.depth);
            json!([u8::from(p.branch), p.level, depth, {*note: 1}])
        };
        if !over.notes.is_empty() {
            row.insert("over".to_owned(), over.notes.iter().map(note).collect());
        }
        over
    }

    fn depth_of(&self, p: Place) -> Option<i16> {
        Some(self.first.get(&p.branch)? + i16::from(p.level) - 1)
    }

    /// The level at a depth, where the way the hero came leaves only one. Stairs may lead into another branch.
    fn fell_to(&self, late: &Late, depth: i16) -> Option<Place> {
        let was = self.place;
        let first = |b: Branch| self.first.get(&b).copied();
        let top = first(was.branch)?;
        let on = |b: Branch, top: i16| {
            u8::try_from(depth - top + 1)
                .ok()
                .filter(|l| *l > 0)
                .map(|l| Place::new(b, l))
        };
        let hell = first(Branch::Gehennom);
        if late.climbs().is_some() {
            let may_part = match was.branch {
                Branch::Doom => {
                    let (low, high) = (self.depth.min(depth), self.depth.max(depth));
                    low <= 4 && high >= 2 && depth > self.depth || low <= 9 && high >= 6 && depth < self.depth
                }
                // The Tower leaves from one of its levels, and all it takes is one flight.
                Branch::Gehennom => depth < self.depth,
                _ => true,
            };
            if may_part {
                return None;
            }
        }
        match (was.branch, hell) {
            (Branch::Doom, Some(hell)) if depth >= hell => on(Branch::Gehennom, hell),
            // Gehennom may begin here.
            (Branch::Doom, None) if depth >= 26 => None,
            (Branch::Doom, _) => on(Branch::Doom, 1),
            (Branch::Gehennom, Some(hell)) if depth < hell => on(Branch::Doom, 1),
            (Branch::Vlad | Branch::Planes, _) => None,
            (Branch::Mines | Branch::Sokoban | Branch::Quest | Branch::Ludios, _) if depth < top => on(Branch::Doom, 1),
            (Branch::Quest | Branch::Ludios, _) => on(Branch::Doom, 1),
            (b, _) => on(b, top),
        }
    }

    /// Whether the hero, who came by stairs, stands on their other end, which go `up` or down: a look at what is under it takes no time, but for a
    /// blind one. `None` where it need not ask or cannot tell.
    fn on_stairs<W: Wire>(&self, peek: &mut Peek<W>, up: bool) -> Option<bool> {
        let known = self.levels.get(&self.place).and_then(|g| g.stair(self.now.at));
        if known.is_some_and(|w| w.up == up) || self.now.swallowed || peek.view().cond.contains(BLIND) {
            return None;
        }
        let said = peek.read(b":");
        let told = said.iter().any(|m| m.contains(" here"));
        told.then(|| said.iter().filter_map(|m| steps_told(m)).any(|(is, _)| is == up))
    }

    /// The hero has come to a level: by stairs it stands on their other end.
    fn arrive(&mut self, g: &mut Ground, news: &mut News, came: Option<Came>) {
        let Some(came) = came else {
            // A new game begins on the stairs up.
            if self.now.turn == 1 {
                g.came_by(news, self.now.at, true, false, None);
            }
            return;
        };
        let ladder = || self.levels.get(&came.from)?.stair(came.at).map(|w| w.ladder);
        // The stairs up out of the Valley end anywhere on the Castle's level, which has none down (`do.c` `goto_level`, `castle.lua`). Taken for some they made
        // another maze of it, and its stairs up and its trap doors were forgotten.
        let bare = came.from.branch == Branch::Gehennom && self.place.branch == Branch::Doom;
        if let Some(up) = came.stairs.filter(|_| !bare) {
            // Who comes to stairs that a monster stands on may end up beside them (`do.c` `u_collide_m`). Stairs noted where none are stood for the
            // stairs up that a Rogue was put down on, and he looked for those for 110 s.
            let known = match came.stands {
                Some(true) => {
                    g.steps(news, self.now.at, !up, ladder().unwrap_or(false));
                    Some(self.now.at)
                }
                Some(false) => g.beside(self.now.at, !up).map(|w| w.at),
                None => Some(g.beside(self.now.at, !up).map_or(self.now.at, |w| w.at)),
            };
            if let Some(known) = known {
                g.came_by(news, known, !up, ladder().unwrap_or(false), Some(came.from));
            }
        } else if self.place.branch != came.from.branch && came.from.branch != Branch::Planes {
            // A portal's other end is one too.
            if [Branch::Quest, Branch::Ludios]
                .iter()
                .any(|b| [came.from.branch, self.place.branch].contains(b))
            {
                g.name_trap(news, self.now.at, ground::PORTAL);
            }
        }
        let place = self.place;
        if let Some(from) = self.levels.get_mut(&came.from) {
            let from = Arc::make_mut(from);
            if came.dug {
                from.name_trap(&mut News::default(), came.at, ground::HOLE);
            }
            if let Some(up) = came.stairs {
                from.leads(came.at, up, place, came.from.branch != place.branch);
            }
        }
    }

    /// Looks at what a glance does not tell: which trap a `^` is, and which way the stairs of the Rogue level lead.
    fn study<W: Wire>(&mut self, peek: &mut Peek<W>, g: &mut Ground, news: &mut News) {
        for at in std::mem::take(&mut news.stairs) {
            let words = peek.farlook(shown(at)).unwrap_or_default();
            if words.contains("stair") || words.contains("ladder") {
                g.steps(news, at, words.contains(" up"), words.contains("ladder"));
            }
        }
        let unnamed: Vec<Square> = g.traps.iter().filter(|t| t.kind == 0).map(|t| t.at).collect();
        for at in unnamed {
            if peek.view().ch(shown(at)) != '^' {
                continue;
            }
            if let Some(kind) = peek.farlook(shown(at)).and_then(|words| ground::trap_named(&words)) {
                g.name_trap(news, at, kind);
            }
        }
    }
}

/// The stairs or the ladder that the game says the hero stands on, whether those go up, and whether it is a ladder.
fn steps_told(said: &str) -> Option<(bool, bool)> {
    let ladder = said.contains(" ladder ");
    let is = |way: &str| said.contains("There is a") && (ladder || said.contains(" staircase ")) && said.contains(way);
    let up = is("case up") || is("ladder up");
    (up || is("case down") || is("ladder down")).then_some((up, ladder))
}

/// Takes a `+` for the door it is once the game says that it is locked. One whose walls are not seen looks like a book on the floor, and
/// the rules walked at one 9 times over, up to the question whether to unlock it.
fn locked(view: &View, g: &mut Ground, news: &mut News, from: Square, late: &Late) {
    let says = |m: &String| m.contains("door is locked");
    if !late.messages.iter().any(says) {
        return;
    }
    let shut: Vec<(u8, Pos)> = shown(from).neighbours().filter(|(_, p)| view.ch(*p) == '+').collect();
    let step = late.keys.bytes().rev().find(|k| b"hjklyubn".contains(k));
    let pointed = shut.iter().find(|(key, _)| Some(*key) == step);
    let only = || shut.first().filter(|_| shut.len() == 1);
    if let Some((_, at)) = pointed.or_else(only) {
        g.door(news, square(*at));
    }
}

/// The keys of a request that types them, repeated ones once.
fn keys_of(request: &str, reply: &Reply) -> String {
    let Ok(request) = serde_json::from_str::<Value>(request) else {
        return String::new();
    };
    let of = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    match request["cmd"].as_str() {
        Some("send") => of(&request["repeat"]["keys"]) + &of(&request["keys"]),
        // As far as it came: the last one may be what a locked door or a question stopped.
        Some("steps") => {
            let took = reply.facts.report.as_ref().map_or(0, |r| r.steps as usize);
            of(&request["keys"]).chars().take(took).collect()
        }
        _ => String::new(),
    }
}

/// Whether keys may change the pack without a word: any that are no steps, waits, looks, words in the dust or sitting down.
fn uses(keys: &str) -> bool {
    let mut keys = keys.replace("\\e", "").replace("#sit\\r", "");
    while let Some(at) = keys.find("E-n") {
        let end = keys[at..].find("\\r").map_or(keys.len(), |i| at + i + 2);
        keys.replace_range(at..end, "");
    }
    !keys.chars().all(|c| "hjklyubnHJKLYUBNms.0123456789F:;<>".contains(c))
}

/// Whether all that a message says leaves the pack as it was. One that is not known to counts as touching it.
fn idle(message: &str) -> bool {
    const FIRST: [&str; 37] = [
        "You hit",
        "You kill",
        "You miss",
        "You write",
        "You finish writing",
        "You sit",
        "You may wish",
        "You rise",
        "You stop",
        "You continue",
        "You start",
        "You dig",
        "You see",
        "You hear",
        "You smell",
        "You materialize",
        "You fall through",
        "You find a hidden",
        "You feel more experienced",
        "You feel completely healed",
        "You feel somehow",
        "You read: ",
        "Something is written",
        "There are",
        "There is",
        "Things that are here",
        "Your movements",
        "Welcome to experience",
        "It is ",
        "The djinni speaks",
        "In a cloud of smoke",
        "I am in your debt",
        "I will grant",
        "While engraving",
        "You engrave",
        "You climb",
        "Wait",
    ];
    const LAST: [&str; 9] = [
        "misses",
        "misses you",
        "hits",
        "hits again",
        "bites",
        "butts",
        "kicks",
        "casts a spell",
        "whizzes by you",
    ];
    const WITHIN: [&str; 4] = [" swings ", " thrusts ", " vanishes and reappears", " gas cloud"];
    let quiet = |s: &str| {
        FIRST.iter().any(|w| s.starts_with(w))
            || LAST.iter().any(|w| s.ends_with(w))
            || WITHIN.iter().any(|w| s.contains(w))
    };
    let all = message
        .split(['.', '!', '?', '"'])
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let mut all = all.filter(|s| s.contains(char::is_alphabetic));
    all.all(quiet)
}

#[cfg(test)]
mod tests {
    use nethack::state::State;
    use screen::types::{Cell, Grid};

    use super::*;

    /// A swallowed hero that is asked something is still in there. What is drawn around it was taken for walls, floor and two thrones.
    #[test]
    fn what_swallowed_the_hero_is_no_ground() {
        let ask = "What do you want to zap? [a or ?*] ";
        let land = |map: [&str; 3]| {
            let mut grid = Grid::new();
            let status = [
                "Test the Aspirant         St:18 Dx:10 Co:16 In:9 Wi:18 Ch:7  Lawful",
                "Dlvl:25 $:0 HP:94(94) Pw:30(30) AC:-6 Xp:14/21000 T:4900",
            ];
            let rows = [(0, 0, ask), (6, 16, map[0]), (7, 16, map[1]), (8, 16, map[2])];
            for (y, x, text) in rows.into_iter().chain([(22, 0, status[0]), (23, 0, status[1])]) {
                for (i, ch) in text.chars().enumerate() {
                    grid.cells[y][x + i] = Cell { ch, ..Cell::BLANK };
                }
            }
            let view = View::parse(&grid, Pos::new(0, ask.len() as u8));
            assert_eq!(view.phase(), Phase::Item);
            let place = Place::new(Branch::Doom, 25);
            let mut eyes = Eyes::new(Memory::default(), true);
            (eyes.place, eyes.open) = (place, true);
            eyes.location = view.status.location.clone().expect("a level");
            eyes.now.at = Square::new(18, 6);
            eyes.levels.insert(place, Arc::new(Ground::new(place)));
            let mut row = Row::new();
            eyes.glance(&view, &mut row);
            row.contains_key("land")
        };
        assert!(land(["---", ".@.", "---"]), "a hall");
        assert!(!land(["/-\\", "|@|", "\\-/"]), "a stomach");
    }

    /// It took the square that it landed on for stairs down.
    #[test]
    fn nobody_comes_out_of_the_valley_on_stairs() {
        let stairs = |from: Place, to: Place, up: bool| {
            let mut eyes = Eyes::new(Memory::default(), false);
            (eyes.place, eyes.now.at, eyes.now.turn) = (to, Square::new(5, 14), 900);
            let mut ground = Ground::new(to);
            let came = Came {
                from,
                at: Square::new(69, 18),
                stairs: Some(up),
                stands: None,
                dug: false,
            };
            eyes.arrive(&mut ground, &mut News::default(), Some(came));
            ground.stair(eyes.now.at).map(|w| w.up)
        };
        let (castle, valley) = (Place::new(Branch::Doom, 27), Place::new(Branch::Gehennom, 1));
        assert_eq!(stairs(valley, castle, true), None);
        assert_eq!(stairs(Place::new(Branch::Gehennom, 2), valley, true), Some(false));
        assert_eq!(
            stairs(Place::new(Branch::Mines, 1), Place::new(Branch::Doom, 2), true),
            Some(false)
        );
        assert_eq!(stairs(castle, Place::new(Branch::Doom, 26), true), Some(false));
    }

    /// Who comes to stairs that a monster stands on is put down on them or beside them, and the game says nothing of it. Up to six squares of Orcus' town were
    /// taken for stairs down.
    #[test]
    fn whoever_is_put_down_beside_the_stairs_notes_none_under_it() {
        let (below, place) = (Place::new(Branch::Gehennom, 19), Place::new(Branch::Gehennom, 18));
        let (at, near) = (Square::new(69, 14), Square::new(69, 15));
        let come = |said: &str, known: Option<Square>| {
            let mut eyes = Eyes::new(Memory::default(), false);
            (eyes.place, eyes.now.at, eyes.now.turn) = (place, at, 900);
            let mut ground = Ground::new(place);
            if let Some(known) = known {
                ground.came_by(&mut News::default(), known, false, false, None);
            }
            let stands = (!said.is_empty()).then(|| steps_told(said) == Some((false, false)));
            let came = Came {
                from: below,
                at: Square::new(41, 13),
                stairs: Some(true),
                stands,
                dug: false,
            };
            eyes.arrive(&mut ground, &mut News::default(), Some(came));
            let found = [at, near].map(|s| ground.stair(s).map(|w| (w.up, w.to)));
            found.map(|w| w == Some((false, Some(below))))
        };
        let (on, off) = (
            "There is a staircase down to level 44 here.",
            "You see no objects here.",
        );
        assert_eq!(come(on, None), [true, false]);
        assert_eq!(come(off, None), [false, false]);
        assert_eq!(come(off, Some(near)), [false, true]);
        assert_eq!(
            come(on, Some(near)),
            [true, false],
            "what was noted beside it was false"
        );
        assert_eq!(come("There is a staircase up to level 42 here.", None), [false, false]);
        assert_eq!(come("", None), [true, false], "nobody asked");
    }

    /// What the program knew of a saved game comes back from its record. Three games played on without that were all lost.
    #[test]
    fn a_saved_moment_loads_with_what_was_known() {
        let place = Place::new(Branch::Gehennom, 3);
        let (mut eyes, mut state) = (Eyes::new(Memory::default(), false), State::default());
        (eyes.place, eyes.depth, eyes.location, eyes.robbed) = (place, 28, "Dlvl:28".to_owned(), true);
        eyes.first.insert(Branch::Gehennom, 26);
        eyes.heard.push_back((7, "You hear a door open.".into()));
        eyes.deeds.answered("For what do you wish?", "blessed bag of holding");
        let at = Square::new(12, 8);
        let mut ground = Ground::new(place);
        ground.name_trap(&mut News::default(), at, ground::PORTAL);
        eyes.levels.insert(place, Arc::new(ground));
        let mut bag = Thing::read(Some('a'), "a bag containing 1 item", None, false);
        (bag.id, bag.contents) = (
            41,
            vec![Thing::read(None, "a cursed potion of gain level", None, false)],
        );
        eyes.pack.items.push(bag);
        state.hero.place = place;
        state.saved_life = 1;

        let text = serde_json::to_string(&(&state, eyes.memory())).expect("a text");
        let (known, memory): (State, Memory) = serde_json::from_str(&text).expect("the same");
        let loaded = Eyes::new(memory, false);
        assert_eq!((known.hero.place, known.saved_life), (place, 1));
        assert_eq!(
            (loaded.place, loaded.depth, &*loaded.location, loaded.robbed),
            (place, 28, "Dlvl:28", true)
        );
        assert_eq!((&loaded.first, &loaded.heard), (&eyes.first, &eyes.heard));
        let traps: Vec<_> = loaded.levels[&place].traps.iter().map(|t| (t.at, t.kind)).collect();
        assert_eq!(traps, [(at, ground::PORTAL)]);
        assert_eq!(loaded.pack.items, eyes.pack.items);
        let told = |deeds: &Deeds| {
            let mut row = Row::new();
            deeds.clone().tell(true, &mut row);
            row
        };
        assert_eq!(told(&loaded.deeds), told(&eyes.deeds));
        // It is looked at anew all the same.
        assert!(!loaded.open && !loaded.pack.read);
    }

    /// Whatever the leader says on his level has the overview read, which tells whether he has let the hero in. What others say has not.
    #[test]
    fn the_leaders_words_are_looked_up_in_the_overview() {
        let advice = "\"Your best chance with the Chromatic Dragon will be to keep moving.\"";
        let hears = |place, words| {
            let mut eyes = Eyes::new(Memory::default(), false);
            eyes.place = place;
            eyes.hear(words);
            eyes.called
        };
        assert!(hears(Place::new(Branch::Quest, 1), advice));
        assert!(!hears(Place::new(Branch::Quest, 1), "You hit the bugbear!"));
        assert!(!hears(Place::new(Branch::Doom, 1), advice));
    }
}
