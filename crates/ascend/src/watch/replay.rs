//! Draws a win again that was played before, to see how a theme looks without playing a new one.

use std::fs::File;
use std::io::{Error, ErrorKind, IsTerminal, Result};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

use super::story::{Event, Hero, Story};
use super::themes::{Named, Painter};
use super::{FRAME, Watch, record, shades};
use crate::{own, sys};

const TTY: &str = "/dev/tty";

/// A run as it was told, some times as fast as it was.
pub struct Film {
    hero: Hero,
    told: Vec<(f64, Event)>,
}

impl Film {
    pub fn new(text: String, speed: f64) -> Result<Film> {
        let (hero, mut told) = record::read(text)?;
        told.iter_mut().for_each(|(at, _)| *at /= speed);
        // A day is more than anybody watches, and no clock takes any number.
        if told.iter().any(|(at, _)| !(0.0..86400.0).contains(at)) {
            return Err(Error::other("its times are none that can be shown"));
        }
        // The last that is told of a win is what it took.
        let won = told.iter().rev().find(|(_, event)| matches!(event, Event::Won));
        let won = won.map(|(at, _)| (*at, Event::Won));
        told.extend(won);
        Ok(Film { hero, told })
    }

    /// Shows the story as it stands at each picture, till `see` has enough or a win has stood for some seconds. Gives it
    /// back as it stands then.
    pub fn run(self, stands: f64, mut see: impl FnMut(&Story) -> bool) -> Story {
        let (mut story, mut told) = (Story::new(self.hero), self.told.into_iter().peekable());
        for frame in 0.. {
            let now = f64::from(frame) * FRAME.as_secs_f64();
            while let Some((at, event)) = told.next_if(|(at, _)| *at <= now) {
                story.take(at, event);
            }
            story.tick(now);
            let stood = story.over().map_or(told.peek().is_none(), |won| now > won + stands);
            if !see(&story) || stood {
                break;
            }
        }
        story
    }
}

/// Draws the record `file` in this terminal, `speed` times as fast as it was, or only how it stood `at` a time.
pub fn play(file: &Path, theme: &Named, speed: f64, at: Option<f64>) -> Result<()> {
    if speed.is_nan() || speed <= 0.0 {
        return Err(Error::other("--speed takes a number above 0"));
    }
    let name = file.display();
    let text = std::fs::read_to_string(file).map_err(|e| match e.kind() {
        ErrorKind::NotFound => Error::other(format!("there is no {name}")),
        _ => Error::other(format!("{name}: {e}")),
    });
    let film = Film::new(text?, speed)
        .map_err(|e| Error::other(format!("{name} is no watch.jsonl, which --record keeps: {e}")))?;
    if let Some(at) = at {
        let tty = File::open(TTY)?;
        let size = crate::attach::size(&tty, None)?;
        let (mut painter, mut last) = (Painter::new(theme, shades()), None);
        film.run(painter.stands(), |story| {
            last = Some(painter.draw(story, size.ws_col.into(), size.ws_row.into()));
            story.now < at
        });
        print!("{}", last.map_or(String::new(), |canvas| canvas.lines(painter.shades)));
        return Ok(());
    }
    let tty = File::open(TTY)?;
    own::hold(libc::SIG_BLOCK);
    // What was on the screen comes back at the end.
    print!("\x1b[?1049h");
    std::io::Write::flush(&mut std::io::stdout())?;
    let watch = Watch::open(Path::new(TTY), film.hero, theme, None)?;
    let was = sys::keys_raw(tty.as_raw_fd())?;
    let began = Instant::now();
    let (mut took, mut lost) = (0.0, Some(Error::other("the record ends here")));
    for (at, event) in film.told {
        while began.elapsed().as_secs_f64() < at && !sys::told_to_end() {
            std::thread::sleep(Duration::from_secs_f64(at).saturating_sub(began.elapsed()).min(FRAME));
        }
        if sys::told_to_end() {
            lost = Some(ErrorKind::Interrupted.into());
            break;
        }
        took = at;
        match event {
            // The last thing that is told of a run is how it ended.
            Event::Over(why) => lost = Some(Error::other(why)),
            event => {
                if matches!(event, Event::Won) {
                    lost = None;
                }
                watch.teller.repeat(at, event);
            }
        }
    }
    let card = watch.close(took, lost.as_ref(), !std::io::stdout().is_terminal());
    print!("\x1b[?1049l{card}");
    sys::keys_as(tty.as_raw_fd(), &was)
}
