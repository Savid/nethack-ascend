//! What the games' threads say as they play. It is taken from what they have at hand: the screen as it was read, and what was made of
//! it.

use std::collections::BTreeMap;
use std::sync::mpsc::SyncSender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use engine::vms::Share;
use nethack::conduct::Conducts;
use nethack::geom::Branch;
use screen::types::{Cell, ExitCode};
use serde::Deserialize;

use super::story::{COLS, Event, Glyph, ROWS, Screen, Slot, Stand, Thing, Who};
use crate::session::{Answer, Session};

/// What the game asks for a wish with.
const ASKS: &str = "For what do you wish";
/// What it says to a hero who has won.
const WINS: &str = "You ascend to the status of";

#[derive(Clone)]
pub struct Teller {
    to: SyncSender<(f64, Event)>,
    began: Instant,
    lead: Arc<Mutex<Lead>>,
}

/// Which of the lines that play beside one another is shown.
#[derive(Default)]
struct Lead {
    /// The engine's number of the game on a machine, once it made copies there.
    games: BTreeMap<u64, u32>,
    /// How many goals each game has reached.
    reached: BTreeMap<u32, usize>,
    /// The machine of the line that is shown. Till one is known to be ahead of another that is for others to say.
    line: Option<u64>,
}

impl Lead {
    /// Shows another line once it is ahead of the one shown.
    fn follow(&mut self) {
        let reached = |line: &u64| self.games.get(line).and_then(|game| self.reached.get(game)).copied();
        let now = self.line.as_ref().and_then(reached);
        let best = self
            .games
            .keys()
            .filter_map(|line| Some((reached(line)?, std::cmp::Reverse(*line))))
            .max();
        if let Some((goals, line)) = best.filter(|(goals, _)| now.is_none_or(|now| *goals > now)) {
            tracing::debug!(goals, line = line.0, "shown");
            self.line = Some(line.0);
        }
    }
}

/// The number in a machine's name.
fn line(vm: &str) -> u64 {
    let digits = vm.trim_start_matches(|c: char| !c.is_ascii_digit());
    digits.parse().unwrap_or(0)
}

impl Teller {
    pub fn new(to: SyncSender<(f64, Event)>, began: Instant) -> Teller {
        Teller {
            to,
            began,
            lead: Arc::default(),
        }
    }

    /// Nobody waits: with no room for it, it is lost.
    fn tell(&self, event: Event) {
        self.repeat(self.began.elapsed().as_secs_f64(), event);
    }

    /// Tells what was told before, as of then.
    pub fn repeat(&self, at: f64, event: Event) {
        let _ = self.to.try_send((at, event));
    }

    fn lead(&self) -> MutexGuard<'_, Lead> {
        self.lead.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the game of a machine is the one shown, where that is known.
    pub fn leads(&self, vm: &str) -> Option<bool> {
        self.lead().line.map(|shown| shown == line(vm))
    }

    /// Copies are made of the game of a machine. The first of them is given back.
    pub fn made(&self, vm: &str, share: &Share) -> Who {
        let line = line(vm);
        let set = line << 32 | share.set;
        self.lead().games.insert(line, share.game);
        self.tell(Event::Set {
            set,
            why: share.why,
            count: share.of,
            line,
        });
        (set, share.from)
    }

    /// The game that is shown, or a copy, has played a request.
    pub fn played(&self, vm: &str, who: Option<Who>, session: &mut Session, request: &str, answer: &Answer) {
        if answer.code == ExitCode::Over as i32 {
            let how = answer.end.as_deref().unwrap_or_default();
            let won = String::from_utf8_lossy(&answer.out).contains(WINS);
            match who {
                Some(who) if won => self.tell(Event::Back(who)),
                Some(who) => self.tell(Event::Died { who, cause: cause(how) }),
                None if won => {}
                None => self.tell(Event::Fell(how.to_owned())),
            }
            return;
        }
        let stand = stand(session);
        let screen = shown(&session.view().grid.cells);
        let walked = session.walked();
        let keys = keys(request);
        self.tell(Event::Played {
            who,
            line: line(vm),
            stand,
            screen,
            keys,
            walked,
        });
    }

    /// The game that is shown stands so, with nothing played.
    pub fn stands(&self, vm: &str, session: &mut Session) {
        self.tell(Event::Played {
            who: None,
            line: line(vm),
            stand: stand(session),
            screen: shown(&session.view().grid.cells),
            keys: String::new(),
            walked: Vec::new(),
        });
        self.tell(Event::Worn(worn(session)));
    }

    /// The game of a line that is not shown stands so.
    pub fn beside(&self, vm: &str, session: &mut Session) {
        self.tell(Event::Beside {
            line: line(vm),
            stand: stand(session),
        });
    }

    /// The game that is shown was asked for this. Whoever plays it may have been a copy.
    pub fn asked(&self, request: &str) {
        let keys = keys(request);
        let wish = keys.trim_end_matches("\\r");
        if request.contains(ASKS) && !wish.contains('\\') && wish.contains(' ') {
            self.tell(Event::Wished(wish.to_owned()));
        }
    }

    /// Nobody holds the copy any more. One that never played, or was still at it, was not waited for.
    pub fn gone(&self, who: Who, done: bool) {
        self.tell(if done { Event::Back(who) } else { Event::Dropped(who) });
    }

    pub fn kept(&self, who: Who) {
        self.tell(Event::Kept(who));
    }

    /// The game is won, by a hero who did without all this.
    pub fn won(&self, without: Conducts) {
        self.tell(Event::Without(without));
        self.tell(Event::Won);
    }

    /// The last thing there is to tell, which is not to be lost: it waits till there is room for that.
    pub fn last(&self, at: f64, event: Event) {
        let _ = self.to.send((at, event));
    }

    /// What the engine says of its games' goals.
    pub fn engine(&self, event: engine::watch::Event) {
        #[derive(Deserialize)]
        struct Facts {
            goals: Vec<Goal>,
            wish: Option<String>,
            wants: Vec<(String, u32, u32)>,
        }
        #[derive(Deserialize)]
        struct Goal {
            key: String,
            reached: bool,
        }
        match event {
            engine::watch::Event::Stands { game, facts } => {
                let Ok(facts) = serde_json::from_str::<Facts>(facts.get()) else {
                    return;
                };
                let reached: Vec<String> = facts.goals.into_iter().filter(|g| g.reached).map(|g| g.key).collect();
                {
                    let mut lead = self.lead();
                    lead.reached.insert(game, reached.len());
                    lead.follow();
                }
                self.tell(Event::Goals { game, reached });
                self.tell(Event::Wants {
                    next: facts.wish.unwrap_or_default(),
                    list: facts.wants,
                });
            }
            engine::watch::Event::Ended { game } => {
                {
                    let mut lead = self.lead();
                    lead.reached.remove(&game);
                    let over = lead.line.and_then(|line| lead.games.get(&line)) == Some(&game);
                    if over {
                        lead.line = None;
                        lead.follow();
                    }
                }
                self.tell(Event::Lost(game));
            }
            engine::watch::Event::Restored => self.tell(Event::Restored),
        }
    }
}

fn keys(request: &str) -> String {
    #[derive(Deserialize)]
    struct Typed {
        #[serde(default)]
        keys: String,
    }
    serde_json::from_str::<Typed>(request)
        .map(|typed| typed.keys)
        .unwrap_or_default()
}

/// What killed a hero, out of the game's own words.
pub fn cause(end: &str) -> String {
    // Some drown in water, die of starvation or are turned to stone by what they fought.
    let from = [" by ", " in ", " of "].iter().find_map(|word| end.split_once(word));
    let words = from.map_or(end, |(_, words)| words);
    let words = words.split(',').next().unwrap_or_default().trim_end_matches('.');
    let words = words.split(" called ").next().unwrap_or_default();
    words.replace(" (with the Amulet)", "").trim().to_owned()
}

fn shown(cells: &[[Cell; COLS]; ROWS]) -> Screen {
    let glyph = |c: &Cell| Glyph {
        ch: c.ch,
        // Bold in no colour of its own is white.
        ink: if c.bold && c.fg as u8 == 0 { 16 } else { c.fg as u8 },
        reversed: c.rev,
    };
    let mut screen = Box::new([[Glyph::default(); COLS]; ROWS]);
    for (to, from) in screen.iter_mut().flatten().zip(cells.iter().flatten()) {
        *to = glyph(from);
    }
    screen
}

fn stand(session: &mut Session) -> Stand {
    let (place, depth) = (session.place(), session.depth());
    let at = session.view().hero.map(|p| (p.x, p.y));
    let status = &session.view().status;
    let (hp, hp_max) = (status.hp.unwrap_or(0), status.hpmax.unwrap_or(0));
    Stand {
        // The game counts the planes from -1, and there is no level 0.
        depth: if place.branch == Branch::Planes {
            depth + 1
        } else {
            depth
        },
        level: (place.branch as u32) << 8 | u32::from(place.level),
        turn: session.seen().turn,
        hp,
        hp_max,
        at,
    }
}

/// What of the pack is on the hero.
fn worn(session: &Session) -> Vec<Thing> {
    // The game's own bits for where a thing is worn (`prop.h`).
    const SLOTS: [(u32, Slot); 9] = [
        (0x1, Slot::Body),
        (0x2, Slot::Cloak),
        (0x4, Slot::Head),
        (0x8, Slot::Shield),
        (0x10, Slot::Hands),
        (0x20, Slot::Feet),
        (0x100, Slot::Weapon),
        (0x1_0000, Slot::Neck),
        (0x6_0000, Slot::Finger),
    ];
    let slot = |worn: u32| SLOTS.iter().find(|(bits, _)| worn & bits != 0).map(|(_, slot)| *slot);
    let thing = |(name, bits): (&str, u32)| {
        let name = name.split(" (").next().unwrap_or_default().to_owned();
        Some(Thing {
            name,
            slot: slot(bits)?,
        })
    };
    session.pack().filter_map(thing).collect()
}
