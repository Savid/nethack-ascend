//! Watch mode: NetHack as it is played, with its copies over the map and what goes on beside it.
//!
//! The games' threads tell a [`Teller`] what happened, and none of them ever waits for that. One thread gathers it in a [`Story`], and
//! another draws that some times a second on the player's terminal, however slow that is.

mod canvas;
mod card;
mod ink;
mod scenes;
mod stage;
mod story;
mod tell;
mod view;
mod words;

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Result, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use canvas::{Canvas, Shades};
use story::{Event, Story};
pub use story::{Hero, Who};
pub use tell::{Teller, cause};
use view::View;

/// How long a picture stands.
const FRAME: Duration = Duration::from_millis(40);
/// How long the picture of a win stands, for it to be seen. The clock has stopped by then.
const WON: Duration = Duration::from_millis(2500);
/// How much of what is told may wait to be gathered. Past it what is told is lost, and the picture wrong for a while.
const ROOM: usize = 4096;
/// What gives a terminal back as it was: out of any sequence begun, in its own colours, with its cursor.
pub const RESET: &str = "\x18\x1b[?2026l\x1b[0m\x1b[?25h";
const HIDE: &str = "\x1b[?25l";
/// Between these a terminal that knows them shows nothing by halves.
const BEGIN: &str = "\x1b[?2026h";
const END: &str = "\x1b[?2026l";

pub struct Watch {
    pub teller: Teller,
    story: Arc<Mutex<Story>>,
    over: Arc<AtomicBool>,
    draws: Option<JoinHandle<()>>,
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn shades() -> Shades {
    Shades::of(|name| std::env::var(name).ok())
}

impl Watch {
    /// Takes over the terminal `tty`, on which nothing else may write till this is closed.
    pub fn open(tty: &Path, hero: Hero) -> Result<Watch> {
        // Someone at the other end of a slow line must not keep this from its end.
        let tty = nonblocking(tty)?;
        let (to, told) = sync_channel(ROOM);
        let began = Instant::now();
        let (story, over) = (Arc::new(Mutex::new(Story::new(hero))), Arc::new(AtomicBool::new(false)));
        let gathers = story.clone();
        std::thread::Builder::new().name("watch".to_owned()).spawn(move || {
            crate::sys::come_last();
            gather(&told, &gathers);
        })?;
        let (shown, ends) = (story.clone(), over.clone());
        let draws = std::thread::Builder::new().name("draw".to_owned()).spawn(move || {
            // The copies come before the picture of them.
            crate::sys::come_last();
            draw(tty, &shown, &ends, began);
        })?;
        Ok(Watch {
            teller: Teller::new(to, began),
            story,
            over,
            draws: Some(draws),
        })
    }

    /// The card of how it went, once the terminal is given back: of a win that took so many seconds, or of none.
    pub fn close(mut self, won: Option<f64>) -> String {
        if won.is_some() {
            std::thread::sleep(WON);
        }
        self.stop();
        let story = held(&self.story);
        let card = match won {
            Some(took) => card::won(&story, took),
            None => card::lost(&story),
        };
        card.lines(shades())
    }

    fn stop(&mut self) {
        self.over.store(true, Relaxed);
        let _ = self.draws.take().map(JoinHandle::join);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop();
    }
}

fn gather(told: &Receiver<(f64, Event)>, story: &Mutex<Story>) {
    while let Ok((at, event)) = told.recv() {
        let mut story = held(story);
        story.take(at, event);
        told.try_iter().take(ROOM).for_each(|(at, event)| story.take(at, event));
    }
}

fn draw(mut tty: File, story: &Mutex<Story>, over: &AtomicBool, began: Instant) {
    let (shades, mut view, mut shown) = (shades(), View::default(), None::<Canvas>);
    view.ascii = !shades.unicode;
    // It gives up a while after all is over.
    let waits = |naps| naps < 20 || !over.load(Relaxed);
    let _ = write(&mut tty, HIDE, waits);
    while !over.load(Relaxed) {
        let next = Instant::now() + FRAME;
        let Ok(size) = crate::attach::size(&tty, None) else {
            break;
        };
        let mut canvas = Canvas::new(size.ws_col.into(), size.ws_row.into(), ink::TEXT, ink::GROUND);
        {
            let mut story = held(story);
            story.tick(began.elapsed().as_secs_f64());
            view.draw(&story, &mut canvas);
        }
        let changed = canvas.draw(shown.as_ref(), shades);
        if !changed.is_empty() && write(&mut tty, &format!("{BEGIN}{changed}{END}"), waits).is_err() {
            break;
        }
        shown = Some(canvas);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    // Keys typed at the picture are none of the game's.
    crate::sys::forget_keys(&tty);
    let _ = write(&mut tty, &format!("{RESET}\x1b[2J\x1b[H"), LAST);
}

/// So long a terminal has to take what gives it back. One that takes nothing till then is read by nobody.
const LAST: fn(u32) -> bool = |naps| naps < 400;

/// Writes the `last` of all to a terminal, however full of pictures it is.
pub fn give_back(tty: &Path, last: &str) -> Result<()> {
    write(&mut nonblocking(tty)?, last, LAST)
}

fn nonblocking(tty: &Path) -> Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(tty)
}

/// Writes all of `text` as fast as the terminal takes it, for as many naps of 5 ms as it `waits`.
fn write(tty: &mut File, text: &str, waits: impl Fn(u32) -> bool) -> Result<()> {
    const NAP: Duration = Duration::from_millis(5);
    let (mut left, mut naps) = (text.as_bytes(), 0);
    while !left.is_empty() {
        match tty.write(left) {
            Ok(n) => left = &left[n..],
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock && waits(naps) => {
                naps += 1;
                std::thread::sleep(NAP);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use screen::vt::Vt;

    use super::canvas::{Colours, Rgb};
    use super::story::{COLS, Fate, Glyph, ROWS, Stand};
    use super::*;

    const SHADES: Shades = Shades {
        colours: Colours::All,
        unicode: true,
    };

    fn stand(depth: i16, level: u32, at: (u8, u8)) -> Stand {
        Stand {
            depth,
            level,
            turn: 1,
            hp: 9,
            hp_max: 10,
            at: Some(at),
        }
    }

    /// The game, or a copy, comes to a level, on squares it crossed.
    fn plays(who: Option<Who>, stand: Stand, walked: &[(u8, u8)]) -> Event {
        let mut screen = Box::new(
            [[Glyph {
                ch: ' ',
                ink: 0,
                reversed: false,
            }; COLS]; ROWS],
        );
        stand
            .at
            .into_iter()
            .for_each(|(x, y)| screen[usize::from(y)][usize::from(x)].ch = '@');
        let walked = walked.to_vec();
        Event::Played {
            who,
            line: 1,
            stand,
            screen,
            keys: String::new(),
            walked,
        }
    }

    /// A game on level 9, and of its copies one on the same level, one that left it and one that died.
    fn story() -> Story {
        let mut story = Story::new(Hero::default());
        story.take(0.1, plays(None, stand(9, 9, (10, 10)), &[]));
        story.take(
            0.2,
            Event::Set {
                set: 1,
                why: "climb",
                count: 5,
                line: 1,
            },
        );
        story.take(0.3, plays(Some((1, 0)), stand(9, 9, (12, 10)), &[(11, 10), (12, 10)]));
        story.take(0.3, plays(Some((1, 1)), stand(8, 8, (30, 5)), &[(30, 5)]));
        story.take(0.4, plays(Some((1, 1)), stand(9, 109, (31, 5)), &[(31, 5)]));
        story.take(0.4, plays(Some((1, 2)), stand(9, 9, (14, 10)), &[(14, 10)]));
        story.take(
            0.5,
            Event::Died {
                who: (1, 2),
                cause: "a newt".to_owned(),
            },
        );
        story
    }

    /// Only a copy that never left the game's level has the same map.
    #[test]
    fn a_copy_that_left_the_level_is_not_drawn_on_its_map() {
        let mut story = story();
        story.tick(0.5);
        let crossed: Vec<usize> = (0..COLS * ROWS).filter(|i| story.crowd[*i].steps > 0).collect();
        assert_eq!(crossed, [11, 12, 14].map(|x| 10 * COLS + x));
        assert_eq!((story.at_play().count(), story.died), (2, 1));
        // Let go of, it stays dead and is counted once.
        story.take(0.6, Event::Dropped((1, 2)));
        story.take(0.6, Event::Kept((1, 0)));
        story.tick(1.0);
        assert_eq!((story.at_play().count(), story.died, story.kept), (0, 1, 1));
    }

    /// Another line plays beside the game's own, and one takes over from one that was lost.
    #[test]
    fn what_is_told_is_the_games_own() {
        let mut story = story();
        story.take(
            0.6,
            Event::Set {
                set: 2,
                why: "sanctum",
                count: 9,
                line: 2,
            },
        );
        story.take(0.6, plays(Some((2, 0)), stand(40, 40, (1, 1)), &[]));
        assert_eq!(story.focus().map(|s| s.why), Some("climb"));
        // It comes further, and is shown from then on with the way it went.
        story.take(
            0.7,
            Event::Beside {
                line: 2,
                stand: stand(30, 30, (1, 1)),
            },
        );
        let mut ahead = plays(None, stand(31, 31, (1, 1)), &[]);
        if let Event::Played { line, .. } = &mut ahead {
            *line = 2;
        }
        story.take(0.8, ahead);
        assert_eq!(story.focus().map(|s| s.why), Some("sanctum"));
        assert_eq!(story.trail, [(0.1, 9), (0.7, 30), (0.8, 31)]);
        let goals = |game, all: &[&str]| Event::Goals {
            game,
            reached: all.iter().map(|g| (*g).to_owned()).collect(),
        };
        story.take(1.0, goals(1, &["wish"]));
        story.take(2.0, goals(1, &["wish", "xl"]));
        story.take(3.0, Event::Lost(1));
        assert_eq!(story.next(), Some("kit"));
        // It is one that was saved, from before the last goal, which it has yet to reach.
        story.take(4.0, goals(2, &["wish"]));
        story.take(5.0, goals(2, &["wish", "xl"]));
        assert_eq!(story.reached, [("wish".to_owned(), 1.0), ("xl".to_owned(), 5.0)]);
    }

    /// Whatever a terminal shows, the bytes that change one picture into the next leave the next.
    #[test]
    fn a_terminal_shows_each_picture_whole_after_what_changed() {
        let (mut vt, mut view, mut shown) = (Vt::new(), View::default(), None);
        let mut story = story();
        for tenth in 5..40 {
            story.tick(f64::from(tenth) / 10.0);
            let mut canvas = Canvas::new(80, 24, ink::TEXT, ink::GROUND);
            view.draw(&story, &mut canvas);
            vt.feed(canvas.draw(shown.as_ref(), SHADES).as_bytes());
            let rows = canvas.lines(Shades {
                colours: Colours::None,
                ..SHADES
            });
            for (y, row) in rows.lines().enumerate() {
                let on: String = vt.grid().cells[y].iter().map(|c| c.ch).collect();
                assert_eq!(on.trim_end(), row.trim_end(), "row {y} at {tenth}");
            }
            shown = Some(canvas);
        }
    }

    /// What a copy's own small screen says of it stays between its corners, however long, and always says where it is.
    #[test]
    fn a_label_ends_before_its_tile_does() {
        const LEFT: usize = 3;
        let mut copy = story().sets[0].copies[1].clone();
        copy.cause = "a killer whose name is far too long for any of them".to_owned();
        let fates = [
            Fate::Waiting,
            Fate::Playing,
            Fate::Back,
            Fate::Died,
            Fate::Dropped,
            Fate::Kept,
        ];
        for (depth, w) in [-4, -3, -2, -1, 0, 1, 52]
            .into_iter()
            .flat_map(|depth| (13..=40).map(move |w| (depth, w)))
        {
            copy.stand.depth = depth;
            for (number, fate) in [1, 64, 199, 99_999]
                .into_iter()
                .flat_map(|n| fates.map(|fate| (n, fate)))
            {
                copy.fate = fate;
                let area = canvas::Area::new(LEFT, 0, w, 6);
                let (mut bare, mut c) = (
                    Canvas::new(50, 6, ink::TEXT, ink::GROUND),
                    Canvas::new(50, 6, ink::TEXT, ink::GROUND),
                );
                bare.frame(LEFT, 0, w, 6, ink::TEXT);
                stage::window(&mut c, area, &copy, number, 9.0);
                let mut at = |x, y| (c.at(x, y).map(|k| k.ch), bare.at(x, y).map(|k| k.ch));
                for (x, y) in (0..=LEFT).chain(LEFT + w - 1..50).flat_map(|x| [(x, 0), (x, 5)]) {
                    let (drawn, frame) = at(x, y);
                    assert_eq!(drawn, frame, "depth {depth}, copy {number}, {w} wide, column {x}");
                }
                let title: String = (LEFT + 1..LEFT + w - 1).filter_map(|x| at(x, 0).0).collect();
                assert!(title.contains(&format!("{} ", words::place(depth))), "{title}");
            }
        }
    }

    /// A window may be dragged to any size while it is drawn, on any leg.
    #[test]
    fn every_size_is_drawn() {
        let widths = [
            0, 1, 7, 10, 11, 12, 40, 79, 80, 81, 118, 119, 120, 121, 132, 133, 169, 170, 300,
        ];
        let heights = [0, 1, 10, 11, 12, 13, 23, 24, 25, 26, 27, 32, 33, 34, 37, 38, 39, 90];
        let mut story = story();
        for (leg, reached) in ["wish", "gear", "square", "amulet", "ascension"]
            .into_iter()
            .enumerate()
        {
            let mut goals: Vec<String> = story.reached.iter().map(|(goal, _)| goal.clone()).collect();
            goals.push(reached.to_owned());
            story.take(
                6.0,
                Event::Goals {
                    game: 1,
                    reached: goals,
                },
            );
            if leg == 4 {
                story.take(6.0, plays(None, stand(-4, 900, (10, 10)), &[]));
                story.take(6.0, Event::Won);
            }
            story.tick(7.0);
            for (w, h) in widths.iter().flat_map(|w| heights.map(|h| (*w, h))) {
                let mut canvas = Canvas::new(w, h, ink::TEXT, ink::GROUND);
                View::default().draw(&story, &mut canvas);
                canvas.draw(None, SHADES);
            }
        }
        let card = card::won(&story, 6.0).lines(Shades {
            colours: Colours::None,
            unicode: false,
        });
        assert!(card.is_ascii() && card.lines().all(|l| l.len() <= 80), "{card}");
    }

    #[test]
    fn colours_are_as_the_player_asked() {
        let of = |vars: &'static [(&str, &str)]| {
            let shades = Shades::of(|name| vars.iter().find(|(n, _)| *n == name).map(|(_, v)| (*v).to_owned()));
            (shades.colours, shades.unicode)
        };
        assert_eq!(
            of(&[("TERM", "tmux-256color"), ("LANG", "C.UTF-8")]),
            (Colours::Many, true)
        );
        assert_eq!(
            of(&[("TERM", "xterm"), ("COLORTERM", "truecolor")]),
            (Colours::All, false)
        );
        assert_eq!(
            of(&[("COLORTERM", "truecolor"), ("NO_COLOR", "1")]),
            (Colours::None, false)
        );
        assert_eq!(
            of(&[("TERM", "linux"), ("LANG", "en_US.UTF-8")]),
            (Colours::Sixteen, false)
        );
        // Nothing of a picture without colours needs one.
        let mut canvas = Canvas::new(3, 1, Rgb(255, 0, 0), ink::GROUND);
        canvas.text(0, 0, "ab", Rgb(0, 255, 0));
        let plain = Shades {
            colours: Colours::None,
            unicode: true,
        };
        assert!(!canvas.draw(None, plain).contains("38;"));
    }
}
