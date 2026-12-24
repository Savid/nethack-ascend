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
mod parts;
mod record;
pub mod replay;
mod story;
mod tell;
#[cfg(test)]
mod tests;
pub mod themes;
mod words;

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Result, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use canvas::{Canvas, Shades};
use record::Record;
use story::{Event, Story};
pub use story::{Hero, Who};
pub use tell::{Teller, cause};
use themes::{Named, Painter};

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
        let gathers = story.clone();
        std::thread::Builder::new().name("watch".to_owned()).spawn(move || {
            crate::sys::come_last();
            gather(&told, &gathers, &mut record);
        })?;
        let (shown, ends, painter) = (story.clone(), over.clone(), Painter::new(theme, shades()));
        let draws = std::thread::Builder::new().name("draw".to_owned()).spawn(move || {
            // The copies come before the picture of them.
            crate::sys::come_last();
            draw(tty, &shown, &ends, began, painter)
        })?;
        Ok(Watch {
            teller: Teller::new(to, began),
            story,
            over,
            draws: Some(draws),
        })
    }

    /// The last page, once the terminal is given back: of a win that took so many seconds, or of none.
    pub fn close(mut self, won: Option<f64>) -> String {
        // The clock stops at what is said to have been the time.
        held(&self.story).won = won;
        // The picture of a win ends by itself.
        self.over.store(won.is_none(), Relaxed);
        let drawn = self.draws.take().and_then(|draws| draws.join().ok());
        let story = held(&self.story);
        match (won, drawn) {
            (Some(_), Some((mut painter, [w, h]))) => painter.leaves(&story, w, h).lines(painter.shades),
            (Some(_), None) => card::won(&story, story::ROWS).lines(shades()),
            (None, _) => card::lost(&story).lines(shades()),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.over.store(true, Relaxed);
        let _ = self.draws.take().map(JoinHandle::join);
    }
}

fn gather(told: &Receiver<(f64, Event)>, story: &Mutex<Story>, record: &mut Option<Record>) {
    while let Ok((at, event)) = told.recv() {
        // A disk that is full ends the record, and not the game.
        if record.as_mut().is_some_and(|record| record.note(at, &event).is_err()) {
            *record = None;
        }
        held(story).take(at, event);
    }
}

/// Draws till it is over: when it is told so, or once a win has stood for as long as its theme says or till a key is pressed. Enter goes on
/// to the next theme at any time.
fn draw(
    mut tty: File,
    story: &Mutex<Story>,
    over: &AtomicBool,
    began: Instant,
    mut painter: Painter,
) -> (Painter, [usize; 2]) {
    let (mut shown, mut since, mut at) = (None::<Canvas>, None::<Instant>, [story::COLS, story::ROWS]);
    // It gives up a while after all is over.
    let waits = |naps| naps < 20 || !over.load(Relaxed);
    let _ = write(&mut tty, HIDE, waits);
    while !over.load(Relaxed) {
        let next = Instant::now() + FRAME;
        let Ok(size) = crate::attach::size(&tty, None) else {
            break;
        };
        at = [size.ws_col.into(), size.ws_row.into()];
        let mut keys = [0; 64];
        let keys = tty.read(&mut keys).map_or(&[][..], |n| &keys[..n]);
        let another = keys.iter().any(|key| matches!(key, b'\r' | b'\n'));
        let (mut canvas, won) = {
            let mut story = held(story);
            story.tick(began.elapsed().as_secs_f64());
            if let Some(shown) = shown.clone().filter(|_| another) {
                painter.next(shown, story.now);
            }
            let mut canvas = painter.draw(&story, at[0], at[1]);
            painter.hint(&story, &mut canvas);
            (canvas, story.won.is_some())
        };
        let changed = canvas.change(shown.as_mut(), painter.shades);
        if !changed.is_empty() && write(&mut tty, &format!("{BEGIN}{changed}{END}"), waits).is_err() {
            break;
        }
        shown = Some(canvas);
        match since {
            None if won => {
                // Those typed before are no answer to it.
                crate::sys::forget_keys(&tty);
                since = Some(Instant::now());
            }
            // This one is to be seen as long.
            Some(_) if another => since = Some(Instant::now()),
            Some(since)
                if !keys.is_empty()
                    || crate::sys::told_to_end()
                    || since.elapsed().as_secs_f64() > painter.stands() =>
            {
                break;
            }
            _ => {}
        }
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    // Keys typed at the picture are none of the game's.
    crate::sys::forget_keys(&tty);
    let _ = write(&mut tty, &format!("{RESET}\x1b[2J\x1b[H"), LAST);
    (painter, at)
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
