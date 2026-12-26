//! An ordinary NetHack that somebody started: held still at its wait for a key while copies of it play, and made the one that won.

use std::ffi::OsString;
use std::fs::{DirEntry, File, OpenOptions};
use std::io::{Error, ErrorKind, Result};
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use nethack::conduct::Conducts;
use nethack::image::Character;

use crate::eyes::Memory;
use crate::game::{Dir, Game, Games, Kept, Wires, lay_out};
use crate::own;
use crate::session::Session;
use crate::system::{self, Held, folder, terminal};

/// Files every game of a playground writes to. A copy has its own, empty, so that no score of a copy's ever counts.
const KEPT: [&str; 7] = [
    "record", "logfile", "xlogfile", "livelog", "paniclog", "perm", "dumplog",
];

/// Whether the game `pid` has begun: it writes how it stands beside its process's number then, past the questions who the hero is.
pub fn begun(pid: i32) -> Result<bool> {
    let play = folder(pid)?;
    let own = locks(&play, pid)?;
    let size = |name: &OsString| std::fs::metadata(play.join(name)).map_or(0, |m| m.len());
    Ok(own.iter().any(|name| size(name) > 64))
}

/// The first copy of a game somebody started, which each new game of a run is made of.
pub struct Theirs {
    game: Mutex<Session>,
    /// Who plays it.
    pub hero: Character,
}

impl Theirs {
    pub fn new(game: &Attached, memory: Memory, sworn: Conducts, seeks: bool) -> Result<Theirs> {
        let mut game = Session::of(game.copy()?, memory, sworn, seeks);
        game.open()?;
        let hero = game.hero().clone();
        Ok(Theirs {
            game: Mutex::new(game),
            hero,
        })
    }

    /// Whom the hero plays for.
    pub fn god(&self) -> Option<String> {
        let game = self.game.lock().unwrap_or_else(PoisonError::into_inner);
        game.god().map(str::to_owned)
    }

    /// A copy of it as it was when it was taken hold of.
    pub fn copy(&self) -> Result<Session> {
        let mut game = self.game.lock().unwrap_or_else(PoisonError::into_inner);
        let copy = game.fork(1)?.pop();
        copy.ok_or_else(|| Error::other("the game was not copied"))
    }
}

/// The terminal a game is read on.
const ROWS: u16 = 24;
const COLUMNS: u16 = 80;

/// How big the terminal `tty` is said to be, and with `new` what it is said to be from now on, which its game is told of.
#[allow(unsafe_code)]
pub fn size(tty: &File, new: Option<libc::winsize>) -> Result<libc::winsize> {
    use std::os::fd::AsRawFd;
    // SAFETY: a size is a plain struct, which the first call fills and the second reads.
    unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        let done = match &new {
            Some(new) => libc::ioctl(tty.as_raw_fd(), libc::TIOCSWINSZ, new),
            None => libc::ioctl(tty.as_raw_fd(), libc::TIOCGWINSZ, &mut size),
        };
        if done == 0 {
            Ok(new.unwrap_or(size))
        } else {
            Err(Error::last_os_error())
        }
    }
}

/// How big a terminal is, which must be no smaller than a game is read on.
pub fn fits(tty: &Path) -> Result<libc::winsize> {
    let is = size(&File::open(tty)?, None)?;
    if is.ws_row < ROWS || is.ws_col < COLUMNS {
        return Err(Error::other(format!(
            "this terminal is {}x{}: make it {COLUMNS}x{ROWS} at least, and start again",
            is.ws_col, is.ws_row
        )));
    }
    Ok(is)
}

/// Removes the level files in `play` of games that were killed, which are those of the processes that are `gone`. NetHack counts them as
/// played for three days, and starts no more than ten.
pub fn erase(play: &Path, gone: impl Fn(i32) -> bool) -> Result<()> {
    for entry in std::fs::read_dir(play)?.flatten() {
        if entry.path().extension().is_some_and(|e| e == "0")
            && let Ok(first) = std::fs::read(entry.path())
            && let Some(pid) = first.first_chunk().map(|p| i32::from_ne_bytes(*p)).filter(|p| gone(*p))
        {
            for file in locks(play, pid)? {
                match std::fs::remove_file(play.join(file)) {
                    // Another ascend was faster.
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    done => done?,
                }
            }
        }
    }
    Ok(())
}

/// Has a game draw all of its screen anew, which takes no time in it. NetHack 5.0.1 looks at how big its terminal is only once it has
/// got a key.
pub const REDRAW: &[u8] = b"\x12";

/// Why a process of somebody else's is not looked into.
pub fn apart(pid: i32, e: &Error) -> Error {
    Error::other(format!(
        "process {pid} plays as another user or group than you ({e}): only root may take it over"
    ))
}

/// The game, which stands still.
pub struct Attached {
    pub pid: i32,
    /// The directory it plays in.
    play: PathBuf,
    /// Its terminal.
    pub tty: PathBuf,
    held: Held,
    /// What size its terminal was, where it had to be another.
    was: Option<libc::winsize>,
}

impl Drop for Attached {
    fn drop(&mut self) {
        let _ = self.widen();
    }
}

/// The level files and locks in `play` of the game `pid`: a name's file 0 begins with its game's process.
fn locks(play: &Path, pid: i32) -> Result<Vec<OsString>> {
    let mut stems = Vec::new();
    let names: Vec<String> = std::fs::read_dir(play)?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .collect();
    for name in &names {
        let Some(stem) = name.strip_suffix(".0") else { continue };
        let owner = std::fs::read(play.join(name)).unwrap_or_default();
        if owner.first_chunk().is_some_and(|p| i32::from_ne_bytes(*p) == pid) {
            stems.push(stem.to_owned());
        }
    }
    let of = |name: &&String| {
        let level = |stem: &String| {
            let rest = name.strip_prefix(stem.as_str())?.strip_prefix('.')?;
            rest.parse::<u16>().ok()
        };
        stems.iter().any(|stem| level(stem).is_some())
    };
    Ok(names.iter().filter(of).map(OsString::from).collect())
}

impl Attached {
    /// Takes hold of a game that waits for a key. It stands still until this is dropped, or becomes a copy of it.
    pub fn new(pid: i32) -> Result<Attached> {
        if !system::lives(pid) {
            return Err(Error::other(format!("there is no process {pid}")));
        }
        let apart = |e: Error| apart(pid, &e);
        let (play, tty) = (folder(pid).map_err(apart)?, terminal(pid).map_err(apart)?);
        system::mine(pid)?;
        // A client of a game on another machine has none: its copies would all type into the one game there.
        if locks(&play, pid)?.is_empty() {
            return Err(Error::other(format!(
                "process {pid} is no NetHack 5.0 with a game begun on this machine"
            )));
        }
        if !std::fs::metadata(&tty)?.file_type().is_char_device() {
            return Err(Error::other(format!("process {pid} plays in no terminal")));
        }
        // After `su` a terminal still belongs to who it was opened for, and opens for nobody else by its own name.
        // SAFETY: the calls take plain values.
        #[allow(unsafe_code)]
        let own = unsafe { libc::getsid(pid) == libc::getsid(0) };
        let tty = if own { own::TTY.into() } else { tty };
        let was = fits(&tty)?;
        let was = (was.ws_row != ROWS || was.ws_col != COLUMNS).then_some(was);
        if was.is_some() {
            let new = libc::winsize {
                ws_row: ROWS,
                ws_col: COLUMNS,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            size(&File::open(&tty)?, Some(new))?;
            // The game hears of it before it is held.
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(Attached {
            pid,
            held: Held::new(pid, &play)?,
            play,
            tty,
            was,
        })
    }

    /// Gives the terminal its own size again. The game hears of it once it plays on, and its copies have theirs from the first.
    pub fn widen(&mut self) -> Result<()> {
        let Some(was) = self.was.take() else { return Ok(()) };
        let tty = File::open(&self.tty)?;
        let is = size(&tty, None)?;
        // One whose window was dragged meanwhile has its own already.
        if (is.ws_row, is.ws_col) == (ROWS, COLUMNS) {
            size(&tty, Some(was))?;
        }
        Ok(())
    }

    /// The first copy of it, which the others are made of.
    pub fn copy(&self) -> Result<Game> {
        let own = locks(&self.play, self.pid)?;
        let mut files = Vec::new();
        // One that writes elsewhere than where it stands has what never changes there.
        let stands = system::stands(self.pid)?;
        let data = (stands != self.play).then(|| std::fs::read_dir(&stands)).transpose()?;
        let missing = |e: &DirEntry| !self.play.join(e.file_name()).exists();
        let data = data.into_iter().flatten().flatten().filter(missing);
        for entry in std::fs::read_dir(&self.play)?.flatten().chain(data) {
            let (name, at) = (entry.file_name(), entry.path());
            let text = name.to_string_lossy();
            let kept = if own.contains(&name) {
                Kept::File(std::fs::read(&at)?.into())
            } else if KEPT.contains(&&*text) {
                Kept::File([].into())
            } else if text == "save" {
                Kept::Dir
            } else if text.contains("lock") || text.ends_with(|c: char| c.is_ascii_digit()) && text.contains('.') {
                // Another game's.
                continue;
            } else {
                Kept::Link(at)
            };
            files.push((name, kept));
        }
        let dir = Dir::fresh()?;
        let play = dir.play();
        std::fs::create_dir(&play)?;
        lay_out(&files, &play)?;
        let wires = Wires::of(&OpenOptions::new().read(true).open(&self.tty)?);
        Ok(Game::over(self.held.copy(&play)?, dir, wires))
    }

    /// Makes the game what `copy` is now, with the files it wrote, and hands it `keys` to play on with in its own terminal. Where that
    /// fails, as on a full disk, the game has its own files again and is held as before.
    pub fn becomes(&self, copy: &mut Game, keys: &[u8]) -> Result<()> {
        copy.made().lands()?;
        let from = copy.play();
        let made = || self.held.becomes(copy.made(), keys);
        let done = Games::stand().and_then(|()| with_levels(&self.play, &from, self.pid, made));
        done.map_err(|e| {
            if system::stands(self.pid).is_err() {
                return Error::other("it was won, but something ended your game meanwhile");
            }
            let why = match e.raw_os_error() {
                Some(libc::ESRCH) => "something ended the copy that won".to_owned(),
                _ => e.to_string(),
            };
            // `InvalidData` is of one whose memory is the winner's in part.
            let now = match e.kind() {
                ErrorKind::InvalidData => "It is broken now",
                _ => "It goes on as it was",
            };
            Error::other(format!(
                "it was won, and your game could not be made the winner: {why}. {now}"
            ))
        })
    }

    /// Draws on its terminal, as much as that takes: one that nobody reads must not keep the game held.
    pub fn draw(&self, bytes: &[u8]) {
        let _ = crate::watch::give_back(&self.tty, bytes);
    }
}

/// Puts the level files of the game `pid` that lie in `from` in place of those in `play`, and does `then`. If any of that fails those in
/// `play` are as they were.
fn with_levels(play: &Path, from: &Path, pid: i32, then: impl FnOnce() -> Result<()>) -> Result<()> {
    let (old, new) = (locks(play, pid)?, locks(from, pid)?);
    // Names that no game reads.
    let aside = |name: &OsString, end: &str| {
        let mut name = name.clone();
        name.push(end);
        play.join(name)
    };
    let (kept, came) = (".kept", ".won");
    // What this has moved. A name set aside may also be there from an ascend that was killed at this, and is none of this game's.
    let (mut away, mut placed) = (Vec::new(), Vec::new());
    let becomes = || {
        for name in &new {
            std::fs::copy(from.join(name), aside(name, came))?;
        }
        for name in &old {
            std::fs::rename(play.join(name), aside(name, kept))?;
            away.push(name);
        }
        for name in &new {
            std::fs::rename(aside(name, came), play.join(name))?;
            placed.push(name);
        }
        then()
    };
    let done = becomes();
    for name in &new {
        let _ = std::fs::remove_file(aside(name, came));
    }
    if done.is_err() {
        for name in placed {
            let _ = std::fs::remove_file(play.join(name));
        }
    }
    for name in away {
        let _ = match done {
            Ok(()) => std::fs::remove_file(aside(name, kept)),
            Err(_) => std::fs::rename(aside(name, kept), play.join(name)),
        };
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A game has the winner's levels once it is that, and its own again if it could not be.
    #[test]
    fn a_game_keeps_its_levels_unless_it_becomes_the_winner() -> Result<()> {
        let top = std::env::temp_dir().join(format!("ascend-swap-{}", std::process::id()));
        let (play, from) = (top.join("play"), top.join("from"));
        let level = |dir: &Path, n: u8, whose: &str| {
            let text = [&7i32.to_ne_bytes()[..], whose.as_bytes()].concat();
            std::fs::write(dir.join(format!("1ann.{n}")), text)
        };
        let all = |dir: &Path| -> Result<Vec<(OsString, Vec<u8>)>> {
            let files = std::fs::read_dir(dir)?.flatten();
            let mut files: Vec<_> = files
                .map(|f| Ok((f.file_name(), std::fs::read(f.path())?)))
                .collect::<Result<_>>()?;
            files.sort();
            Ok(files)
        };
        for dir in [&play, &from] {
            std::fs::create_dir_all(dir)?;
        }
        for (n, dir, whose) in [
            (0, &play, "own"),
            (1, &play, "own"),
            (0, &from, "won"),
            (2, &from, "won"),
        ] {
            level(dir, n, whose)?;
        }
        let (own, won) = (all(&play)?, all(&from)?);
        assert!(with_levels(&play, &from, 7, || Err(Error::other("no"))).is_err());
        assert_eq!(all(&play)?, own);
        // An ascend that was killed left a level of another game aside, and nothing may be written now.
        let (left, full) = (play.join("1ann.1.kept"), play.join("1ann.0.won"));
        std::fs::write(&left, "another's")?;
        std::fs::create_dir(&full)?;
        assert!(with_levels(&play, &from, 7, || Ok(())).is_err());
        std::fs::remove_dir(full)?;
        std::fs::remove_file(left)?;
        assert_eq!(all(&play)?, own);
        with_levels(&play, &from, 7, || Ok(()))?;
        assert_eq!(all(&play)?, won);
        std::fs::remove_dir_all(top)
    }

    /// A folder has the levels of several games, and only those of one are its own, or go with it.
    #[test]
    fn a_games_levels_are_told_from_anothers() -> Result<()> {
        let play = std::env::temp_dir().join(format!("ascend-levels-{}", std::process::id()));
        std::fs::create_dir_all(&play)?;
        for (name, pid) in [("1ann.0", 11), ("1ann.7", 0), ("1bob.0", 12), ("1bob.7", 0)] {
            std::fs::write(play.join(name), i32::to_ne_bytes(pid))?;
        }
        let sorted = |pid| {
            locks(&play, pid).map(|mut names| {
                names.sort();
                names
            })
        };
        assert_eq!(sorted(11)?, ["1ann.0", "1ann.7"]);
        erase(&play, |pid| pid == 12)?;
        assert_eq!((sorted(11)?.len(), sorted(12)?.len()), (2, 0));
        assert!(!play.join("1bob.7").exists());
        std::fs::remove_dir_all(play)
    }
}
