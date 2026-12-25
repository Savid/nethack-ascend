//! Watch mode: NetHack as it is played, with its copies and what goes on, as one of the [`themes`] draws it.
//!
//! The games' threads tell a [`Teller`] what happened, and none of them ever waits for that. One thread gathers it in a [`Story`], and
//! another draws that some times a second on the player's terminal, however slow that is. Whatever a theme does, the terminal, its size,
//! its colours, the clock and the keys are seen to here.

mod art;
mod canvas;
mod card;
mod hud;
mod ink;
mod light;
mod moments;
mod motion;
mod pace;
mod parts;
mod pictures;
mod record;
pub mod replay;
mod story;
mod tell;
#[cfg(test)]
mod tests;
pub mod themes;
pub mod words;

use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use canvas::{Canvas, Shades};
use pace::Pace;
use record::Record;
use story::{Event, Story};
pub use story::{Hero, Who};
pub use tell::{Teller, cause};
use themes::{Named, Painter};

use crate::sys::told_to_end;

/// How long a picture stands: two of a common screen's own, for all to be as long.
const FRAME: Duration = Duration::from_micros(33_333);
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
    /// How many times as fast as is easy to follow a game without copies is shown. At 0 all of it is shown at once.
    speed: Arc<AtomicU32>,
    gathers: Option<JoinHandle<()>>,
    /// It ends with who drew, and on how large a terminal.
    draws: Option<JoinHandle<(Painter, [usize; 2])>>,
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn shades() -> Shades {
    Shades::of(|name| std::env::var(name).ok())
}

impl Watch {
    /// Takes over the terminal `tty`, on which nothing else may write till this is closed. What is told goes to the file `record` too.
    pub fn open(tty: &Path, hero: Hero, theme: &Named, record: Option<&Path>) -> Result<Watch> {
        // Someone at the other end of a slow line must not keep this from its end.
        let tty = nonblocking(tty)?;
        let mut record = record.map(|at| Record::create(at, &hero)).transpose()?;
        let (to, told) = sync_channel(ROOM);
        let began = Instant::now();
        let (story, over) = (Arc::new(Mutex::new(Story::new(hero))), Arc::new(AtomicBool::new(false)));
        let speed = Arc::new(AtomicU32::new(1));
        let (gathers, pace) = (story.clone(), speed.clone());
        let gathers = std::thread::Builder::new().name("watch".to_owned()).spawn(move || {
            crate::sys::come_last();
            gather(&told, &gathers, &mut record, began, &pace);
        })?;
        let (shown, ends, painter) = (story.clone(), over.clone(), Painter::new(theme, shades()));
        let faster = speed.clone();
        let draws = std::thread::Builder::new().name("draw".to_owned()).spawn(move || {
            // The copies come before the picture of them.
            crate::sys::come_last();
            draw(tty, &shown, &ends, &faster, began, painter)
        })?;
        Ok(Watch {
            teller: Teller::new(to, began),
            story,
            over,
            speed,
            gathers: Some(gathers),
            draws: Some(draws),
        })
    }

    /// The last page, once the terminal is given back: of a win that took so many seconds or, with why, of none.
    pub fn close(mut self, took: f64, lost: Option<&Error>) -> String {
        let last = match lost {
            Some(why) => Event::Over(why.to_string()),
            None => Event::Won,
        };
        if lost.is_some_and(|why| why.kind() == ErrorKind::Interrupted) {
            // Whoever ended it wants to see no more of it.
            self.over.store(true, Relaxed);
        }
        self.teller.last(took, last);
        // The picture of the end goes by itself. If somebody had enough of it before, what was yet to be shown is over now.
        let drawn = self.draws.take().and_then(|draws| draws.join().ok());
        self.speed.store(0, Relaxed);
        let _ = self.gathers.take().map(JoinHandle::join);
        let story = held(&self.story);
        match (lost, drawn) {
            (None, Some((mut painter, [w, h]))) => painter.leaves(&story, w, h).lines(painter.shades),
            (None, None) => card::won(&story, story::ROWS).lines(shades()),
            (Some(why), _) if why.kind() == ErrorKind::Interrupted => String::new(),
            (Some(_), _) => card::lost(&story).lines(shades()),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.over.store(true, Relaxed);
        let _ = self.draws.take().map(JoinHandle::join);
    }
}

/// Makes a story of what is told, till all of it is to be shown at once and is.
fn gather(
    told: &Receiver<(f64, Event)>,
    story: &Mutex<Story>,
    record: &mut Option<Record>,
    began: Instant,
    speed: &AtomicU32,
) {
    let slow = !held(story).hero.rules.copies;
    let mut pace = Pace::default();
    loop {
        match told.recv_timeout(FRAME / 2) {
            Ok((at, event)) => {
                // A disk that is full ends the record, and not the game.
                if let Some(Err(e)) = record.as_mut().map(|record| record.note(at, &event)) {
                    eprintln!("ascend: the record ends {at:.1} s into the game: {e}");
                    *record = None;
                }
                if slow {
                    pace.add(at, event);
                } else {
                    held(story).take(at, event);
                }
            }
            Err(RecvTimeoutError::Timeout) if speed.load(Relaxed) == 0 && pace.is_empty() => return,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Some((own, event)) = pace.next(began.elapsed().as_secs_f64(), speed.load(Relaxed)) {
            held(story).take_late(began.elapsed().as_secs_f64(), own, event);
        }
    }
}

/// Draws till it is over: when it is told so, or once the picture of the end has stood for a while or till a key is pressed. Enter goes on
/// to the next theme at any time, and Space shows a game faster that is shown slowly.
fn draw(
    mut tty: File,
    story: &Mutex<Story>,
    over: &AtomicBool,
    speed: &AtomicU32,
    began: Instant,
    mut painter: Painter,
) -> (Painter, [usize; 2]) {
    /// Whoever pressed a key on the way there did not see the end yet.
    const SEEN: f64 = 0.5;
    const FASTEST: u32 = 32;
    let (mut shown, mut since, mut at) = (None::<Canvas>, None::<Instant>, [story::COLS, story::ROWS]);
    // The last picture as it was drawn, which may differ by a shade from what is shown of it.
    let mut before = None::<Canvas>;
    // It gives up a while after all is over.
    let waits = |naps| naps < 20 || !over.load(Relaxed) && !told_to_end();
    let _ = write(&mut tty, HIDE.as_bytes(), waits);
    while !over.load(Relaxed) && !told_to_end() {
        let next = Instant::now() + FRAME;
        let Ok(size) = crate::attach::size(&tty, None) else {
            break;
        };
        at = [size.ws_col.into(), size.ws_row.into()];
        let mut keys = [0; 64];
        let keys = tty.read(&mut keys).map_or(&[][..], |n| &keys[..n]);
        let another = keys.iter().any(|key| matches!(key, b'\r' | b'\n'));
        let (mut canvas, stands) = {
            let mut story = held(story);
            story.tick(began.elapsed().as_secs_f64());
            if story.screen.is_none() && story.over().is_none() {
                // There is nothing to show yet.
                drop(story);
                std::thread::sleep(FRAME / 4);
                continue;
            }
            if keys.contains(&b' ') && !story.hero.rules.copies && story.over().is_none() {
                let faster = (speed.load(Relaxed) * 2).min(FASTEST);
                speed.store(faster, Relaxed);
                painter.faster(faster, story.now);
            }
            if let Some(shown) = shown.clone().filter(|_| another) {
                painter.next(shown, story.now);
            } else if let Some(shown) = shown.clone().filter(|_| story.lost.is_some() && since.is_none()) {
                painter.fades(shown, story.now);
            }
            let mut canvas = painter.draw(&story, at[0], at[1]);
            painter.hint(&story, &mut canvas);
            let stands = match (&story.won, &story.lost) {
                (_, Some(_)) => Some(moments::STANDS),
                (won, None) => won.map(|_| painter.stands()),
            };
            (canvas, stands)
        };
        let picture = canvas.clone();
        let changed = canvas.change(shown.as_mut(), before.as_ref(), painter.shades);
        before = Some(picture);
        if !changed.is_empty() && write(&mut tty, format!("{BEGIN}{changed}{END}").as_bytes(), waits).is_err() {
            break;
        }
        shown = Some(canvas);
        match (since, stands) {
            (None, Some(_)) => {
                // Those typed before are no answer to it.
                crate::sys::forget_keys(&tty);
                since = Some(Instant::now());
            }
            // This one is to be seen as long.
            (Some(_), _) if another => since = Some(Instant::now()),
            (Some(since), Some(stands)) => {
                let stood = since.elapsed().as_secs_f64();
                if stood > stands || !keys.is_empty() && stood > SEEN {
                    break;
                }
            }
            _ => {}
        }
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    // Keys typed at the picture are none of the game's.
    crate::sys::forget_keys(&tty);
    let _ = write(&mut tty, format!("{RESET}\x1b[2J\x1b[H").as_bytes(), LAST);
    (painter, at)
}

/// So long a terminal has to take what gives it back. One that takes nothing till then is read by nobody.
const LAST: fn(u32) -> bool = |naps| naps < 400;

/// Writes the `last` of all to a terminal, however full of pictures it is.
pub fn give_back(tty: &Path, last: &[u8]) -> Result<()> {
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
fn write(tty: &mut File, text: &[u8], waits: impl Fn(u32) -> bool) -> Result<()> {
    const NAP: Duration = Duration::from_millis(5);
    let (mut left, mut naps) = (text, 0);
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
