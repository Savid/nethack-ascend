//! What the games' threads say as they play. It is taken from what they have at hand: the screen as it was read, and what was made of
//! it.

use std::sync::mpsc::SyncSender;
use std::time::Instant;

use engine::vms::Share;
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
}

/// The number that a set has among all of a run: its game's own, and its number there.
fn number(game: &str, set: u64) -> u64 {
    let game = game.trim_start_matches(|c: char| !c.is_ascii_digit()).parse::<u64>();
    game.unwrap_or(0) << 32 | set
}

impl Teller {
    pub fn new(to: SyncSender<(f64, Event)>, began: Instant) -> Teller {
        Teller { to, began }
    }

    /// Nobody waits: with no room for it, it is lost.
    fn tell(&self, event: Event) {
        let _ = self.to.try_send((self.began.elapsed().as_secs_f64(), event));
    }

    /// Copies are made of `game`, and with `aside` that is not the one shown. The first of them is given back.
    pub fn made(&self, game: &str, share: &Share, aside: bool) -> Who {
        let set = number(game, share.set);
        self.tell(Event::Set {
            set,
            why: share.why,
            count: share.of,
            aside,
        });
        (set, share.from)
    }

    /// The game that is shown, or a copy, has played a request.
    pub fn played(&self, who: Option<Who>, session: &mut Session, request: &str, answer: &Answer) {
        if answer.code == ExitCode::Over as i32 {
            if let Some(who) = who {
                self.tell(if String::from_utf8_lossy(&answer.out).contains(WINS) {
                    Event::Back(who)
                } else {
                    let cause = cause(answer.end.as_deref().unwrap_or_default());
                    Event::Died { who, cause }
                });
            }
            return;
        }
        let stand = stand(session);
        let screen = shown(&session.view().grid.cells);
        let walked = session.walked();
        let keys = keys(request);
        self.tell(Event::Played {
            who,
            stand,
            screen,
            keys,
            walked,
        });
    }

    /// The game that is shown stands so, with nothing played.
    pub fn stands(&self, session: &mut Session) {
        self.tell(Event::Played {
            who: None,
            stand: stand(session),
            screen: shown(&session.view().grid.cells),
            keys: String::new(),
            walked: Vec::new(),
        });
        self.tell(Event::Worn(worn(session)));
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

    pub fn won(&self) {
        self.tell(Event::Won);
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
            engine::watch::Event::Stands { game, facts, .. } => {
                let Ok(facts) = serde_json::from_str::<Facts>(facts.get()) else {
                    return;
                };
                let reached = facts.goals.into_iter().filter(|g| g.reached).map(|g| g.key).collect();
                self.tell(Event::Goals { game, reached });
                self.tell(Event::Wants {
                    next: facts.wish.unwrap_or_default(),
                    list: facts.wants,
                });
            }
            engine::watch::Event::Ended { game, .. } => self.tell(Event::Lost(game)),
            engine::watch::Event::Restored { .. } => self.tell(Event::Restored),
            _ => {}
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
fn cause(end: &str) -> String {
    let words = end.split_once("illed by ").map_or("", |(_, words)| words);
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
