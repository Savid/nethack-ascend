//! An ordinary NetHack that somebody started: held still at its wait for a key while copies of it play, and made the one that won.

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Error, Result, Write};
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use nethack::image::Character;
use nethack::race::PROVED;
use serde_json::json;

use crate::game::{Dir, Ends, Game, Kept, NAMED, Wires, lay_out};
use crate::own;
use crate::ptrace::{Made, Origin};
use crate::session::Session;

/// Files every game of a playground writes to. A copy has its own, empty, so that no score of a copy's ever counts.
const KEPT: [&str; 7] = [
    "record", "logfile", "xlogfile", "livelog", "paniclog", "perm", "dumplog",
];

/// Goes on as the user and the group that the game `pid` plays as, with nothing left of root's rights but those of looking into other
/// processes. Its copies then find all that is made for them theirs. Call it before there is a second thread: each has its own rights.
#[allow(unsafe_code)]
pub fn become_player(pid: i32) -> Result<()> {
    // SAFETY: the calls read only plain values and the two structs of the capset below, which outlive it.
    unsafe {
        if libc::geteuid() != 0 {
            return Ok(());
        }
        let status = std::fs::read_to_string(format!("/proc/{pid}/status"))?;
        // Of the four of each, the one it acts by.
        let acts = |what: &str| {
            let line = status.lines().find_map(|l| l.strip_prefix(what))?;
            line.split_ascii_whitespace().nth(1)?.parse::<u32>().ok()
        };
        let (Some(user), Some(group)) = (acts("Uid:"), acts("Gid:")) else {
            return Err(Error::other(format!("process {pid} is nobody's")));
        };
        if user == 0 {
            return Ok(());
        }
        let done = |n: i64| if n == 0 { Ok(()) } else { Err(Error::last_os_error()) };
        done(libc::prctl(libc::PR_SET_KEEPCAPS, 1, 0, 0, 0).into())?;
        done(libc::setgroups(0, std::ptr::null()).into())?;
        done(libc::setresgid(group, group, group).into())?;
        done(libc::setresuid(user, user, user).into())?;
    }
    // What Linux keeps of a game with a group of its own, such as its memory, belongs to root: the first two open that.
    keep_rights(1 << 1 | 1 << 2 | 1 << 19)?;
    NAMED.store(true, Relaxed);
    Ok(())
}

/// Leaves this thread, and those it starts from now on, no more than these of root's rights.
#[allow(unsafe_code)]
fn keep_rights(rights: u32) -> Result<()> {
    const VERSION: u32 = 0x2008_0522;
    let head = [VERSION, 0];
    let rights = [rights, rights, 0, 0, 0, 0];
    // SAFETY: the call reads only the two, which outlive it.
    match unsafe { libc::syscall(libc::SYS_capset, head.as_ptr(), rights.as_ptr()) } {
        0 => Ok(()),
        _ => Err(Error::last_os_error()),
    }
}

/// A line of what Linux tells of a process, after its name.
fn status(pid: i32, what: &str) -> Option<String> {
    let all = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = all.lines().find_map(|l| l.strip_prefix(what))?;
    Some(line.trim().to_owned())
}

/// The process that started `pid`.
pub fn parent(pid: i32) -> Option<i32> {
    status(pid, "PPid:")?.parse().ok()
}

/// Whether this program's file was given a right of root's (`setcap`), which it uses once, to take hold of its player's own game.
fn lent() -> bool {
    let rights = status(std::process::id() as i32, "CapPrm:");
    // SAFETY: it takes nothing and cannot fail.
    #[allow(unsafe_code)]
    let root = unsafe { libc::geteuid() } == 0;
    !root && !NAMED.load(Relaxed) && rights.is_some_and(|r| !r.trim_start_matches('0').is_empty())
}

/// Gives up what the program's file was lent. Its other threads must have done so, or have begun after it.
#[allow(unsafe_code)]
pub fn give_up_rights() -> Result<()> {
    if lent() {
        keep_rights(0)?;
        // SAFETY: it takes plain values. The copies open the pipes that this process holds, which Linux keeps from them till then.
        unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 1, 0, 0, 0) };
    }
    Ok(())
}

/// Whether the game `pid` has begun: it writes how it stands beside its process's number then, past the questions who the hero is.
pub fn begun(pid: i32) -> Result<bool> {
    let play = std::fs::read_link(format!("/proc/{pid}/cwd"))?;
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
    pub fn new(game: &Attached) -> Result<Theirs> {
        let mut game = Session::of(game.copy()?);
        game.open()?;
        let hero = game.hero().clone();
        Ok(Theirs {
            game: Mutex::new(game),
            hero,
        })
    }

    /// Who the hero is, as the rules read it.
    pub fn app(&self) -> String {
        let header = json!({"k": "hdr", "build": PROVED, "character": self.hero});
        format!("{header}\n{}\n", json!({"k": "symbols"}))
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

enum Ask {
    Copy(PathBuf, Ends, Sender<Result<(Made, Ends)>>),
    Become(i32, Vec<u8>, Sender<Result<()>>),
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
                std::fs::remove_file(play.join(file))?;
            }
        }
    }
    Ok(())
}

/// Has a game draw all of its screen anew, which takes no time in it. NetHack 5.0.1 looks at how big its terminal is only once it has
/// got a key.
const REDRAW: &[u8] = b"\x12";

/// The game, by way of the one thread that may ask anything of it.
pub struct Attached {
    pub pid: i32,
    /// The directory it plays in.
    play: PathBuf,
    /// Its terminal.
    pub tty: PathBuf,
    asks: Option<Sender<Ask>>,
    holds: Option<JoinHandle<()>>,
    /// What size its terminal was, where it had to be another.
    was: Option<libc::winsize>,
}

impl Drop for Attached {
    /// Lets the game go before this process may end.
    fn drop(&mut self) {
        let _ = self.widen();
        self.asks = None;
        let _ = self.holds.take().map(JoinHandle::join);
    }
}

/// The processes of this machine that play NetHack.
pub fn running() -> Vec<i32> {
    let named = |pid: &i32| {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        let at = std::fs::read_link(format!("/proc/{pid}/fd/0")).unwrap_or_default();
        name.starts_with("nethack") && at.starts_with("/dev")
    };
    processes().filter(named).collect()
}

/// All processes of this machine.
pub fn processes() -> impl Iterator<Item = i32> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|e| e.file_name().to_str()?.parse().ok())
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

fn serve(pid: i32, play: PathBuf, held: Sender<Result<()>>, asks: Receiver<Ask>) {
    let origin = Origin::hold(pid).and_then(|origin| origin.types(REDRAW));
    // What it may do from now on, it may because it holds the game.
    let less = if lent() { keep_rights(0) } else { Ok(()) };
    let mut origin = match less.and(origin) {
        Ok(origin) => Some(origin),
        Err(e) => return drop(held.send(Err(e))),
    };
    let _ = held.send(Ok(()));
    for ask in asks {
        match ask {
            Ask::Copy(dir, ends, tell) => {
                let gone = || Error::other("the game plays on by itself");
                let made = origin
                    .as_ref()
                    .ok_or_else(gone)
                    .and_then(|o| o.copy(&play, &ends.own(&dir)));
                let _ = tell.send(made.map(|made| (made, ends)));
            }
            Ask::Become(copy, keys, tell) => {
                let gone = || Error::other("the game plays on by itself");
                let done = origin.as_mut().ok_or_else(gone).and_then(|o| o.becomes(copy, &keys));
                let _ = tell.send(done);
            }
        }
    }
    // What was drawn over it goes, where it plays on as it was.
    let _ = origin.map(|origin| origin.leaves(REDRAW));
}

impl Attached {
    /// Takes hold of a game that waits for a key. It stands still until this is dropped, or becomes a copy of it.
    pub fn new(pid: i32) -> Result<Attached> {
        if !Path::new(&format!("/proc/{pid}")).exists() {
            return Err(Error::other(format!("there is no process {pid}")));
        }
        let link = |what: &str| std::fs::read_link(format!("/proc/{pid}/{what}"));
        let apart = |e: Error| {
            Error::other(format!(
                "process {pid} plays as another user or group than you ({e}): only root may take it over"
            ))
        };
        let denied = |e: Error| match e.raw_os_error() {
            Some(libc::EPERM) => {
                let me = std::env::current_exe().unwrap_or_default();
                let me = me.display();
                Error::other(format!(
                    "Linux lets only what started process {pid} take it over (kernel.yama.ptrace_scope). Without root:\n\
                     - this game: kill -STOP {pid}, then type in its terminal: disown; exec {me} --attach\n\
                     - the next one: start it with `{me} nethack`, or with `{me} --open nethack` to call `ascend --attach` later\n\
                     Or once with root: sudo setcap cap_sys_ptrace=ep {me}"
                ))
            }
            _ => e,
        };
        let (play, tty) = (link("cwd").map_err(apart)?, link("fd/0").map_err(apart)?);
        let lent = lent();
        if lent {
            // Linux asks no more of who holds that right, so this does: it is for games that the player started and could take over
            // were it their parent.
            let mine =
                |what: &str, id: u32| status(pid, what).is_some_and(|l| l.split('\t').all(|n| n.parse() == Ok(id)));
            #[allow(unsafe_code)]
            // SAFETY: they take nothing and cannot fail.
            let (user, group) = unsafe { (libc::getuid(), libc::getgid()) };
            if !mine("Uid:", user) || !mine("Gid:", group) {
                return Err(apart(Error::from_raw_os_error(libc::EPERM)));
            }
        }
        // A client of a game on another machine has none: its copies would all type into the one game there.
        if locks(&play, pid)?.is_empty() {
            return Err(Error::other(format!(
                "process {pid} is no NetHack with a game begun on this machine"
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
        let (asks, asked) = channel();
        let (tell, told) = channel();
        let at = play.clone();
        let holds = std::thread::Builder::new()
            .name("origin".to_owned())
            .spawn(move || serve(pid, at, tell, asked))?;
        let held = told.recv().map_err(Error::other)?;
        // The thread that holds the game has none left by now.
        if lent {
            give_up_rights()?;
        }
        held.map_err(denied)?;
        Ok(Attached {
            pid,
            play,
            tty,
            asks: Some(asks),
            holds: Some(holds),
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

    fn ask(&self, ask: Ask) -> Result<()> {
        let asks = self.asks.as_ref().ok_or_else(|| Error::other("the game is not held"))?;
        asks.send(ask).map_err(|_| Error::other("the game is not held"))
    }

    /// The first copy of it, which the others are made of.
    pub fn copy(&self) -> Result<Game> {
        let own = locks(&self.play, self.pid)?;
        let mut files = Vec::new();
        for entry in std::fs::read_dir(&self.play)?.flatten() {
            let (name, at) = (entry.file_name(), entry.path());
            let text = name.to_string_lossy();
            let kept = if own.contains(&name) {
                Kept::File(std::fs::read(&at)?)
            } else if KEPT.contains(&&*text) {
                Kept::File(Vec::new())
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
        let dir = Dir::fresh();
        let play = dir.play();
        lay_out(&files, &play)?;
        let wires = Wires::of(&OpenOptions::new().read(true).open(&self.tty)?);
        let (tell, told) = channel();
        let ends = Ends::new(&play)?;
        let ask = Ask::Copy(play, ends, tell);
        self.ask(ask)?;
        let (made, ends) = told.recv().map_err(Error::other)??;
        Game::over(made, dir, ends, wires)
    }

    /// Makes the game what `copy` is now, with the files it wrote, and hands it `keys` to play on with in its own terminal. Where that
    /// fails, as on a full disk, the game has its own files again and is held as before.
    pub fn becomes(&self, copy: &Game, keys: &[u8]) -> Result<()> {
        let from = copy.play();
        let (old, new) = (locks(&self.play, self.pid)?, locks(&from, self.pid)?);
        // Names that no game reads.
        let aside = |name: &OsString, end: &str| {
            let mut name = name.clone();
            name.push(end);
            self.play.join(name)
        };
        let (kept, came) = (".kept", ".won");
        let becomes = || {
            for name in &new {
                std::fs::copy(from.join(name), aside(name, came))?;
            }
            for name in &old {
                std::fs::rename(self.play.join(name), aside(name, kept))?;
            }
            for name in &new {
                std::fs::rename(aside(name, came), self.play.join(name))?;
            }
            let (tell, told) = channel();
            self.ask(Ask::Become(copy.pid(), keys.to_vec(), tell))?;
            told.recv().map_err(Error::other)?
        };
        let done = becomes();
        for name in &new {
            let _ = std::fs::remove_file(aside(name, came));
            // A level that only the winner has been on.
            if done.is_err() && !old.contains(name) {
                let _ = std::fs::remove_file(self.play.join(name));
            }
        }
        for name in &old {
            let _ = match done {
                Ok(()) => std::fs::remove_file(aside(name, kept)),
                Err(_) => std::fs::rename(aside(name, kept), self.play.join(name)),
            };
        }
        done.map_err(|e: Error| {
            Error::other(format!(
                "it was won, and your game could not be made the winner: {e}. It goes on as it was"
            ))
        })
    }

    /// Draws on its terminal.
    pub fn draw(&self, bytes: &[u8]) -> Result<()> {
        OpenOptions::new().write(true).open(&self.tty)?.write_all(bytes)
    }
}
