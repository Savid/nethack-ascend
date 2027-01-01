//! One game at a key wait, or a copy of one: the process, and the terminal or the pipes it is played through.
#![allow(unsafe_code)]

use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Result, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use screen::link::{LinkError, Wire};

use crate::sys;
use crate::system::{self, Made};

pub struct Game {
    /// Its process, which ends before its directory goes.
    made: Made,
    dir: Dir,
    /// What the terminal would make of its keys and its screen: it has pipes in place of one.
    wires: Wires,
    out: Vec<u8>,
    given: Vec<u8>,
    /// Every key typed since the game was started or forked.
    pub typed: Vec<u8>,
    /// The last keys and what it drew at each, for [`Game::ended`].
    last: VecDeque<(Vec<u8>, Vec<u8>)>,
    pub exited: bool,
    buf: Vec<u8>,
}

/// What a terminal's driver does that a pipe does not, as the game set its own.
#[derive(Clone, Copy, Default)]
pub struct Wires {
    /// Turns Return into a line feed on the way in.
    pub returns: bool,
    /// Puts a carriage return before a line feed on the way out.
    pub feeds: bool,
}

impl Wires {
    /// Those of an open terminal.
    pub fn of(tty: &impl AsRawFd) -> Wires {
        // SAFETY: the settings are a plain struct, which the call fills if it can.
        let term = unsafe {
            let mut term: libc::termios = std::mem::zeroed();
            libc::tcgetattr(tty.as_raw_fd(), &mut term);
            term
        };
        Wires {
            returns: term.c_iflag & libc::ICRNL != 0,
            feeds: term.c_oflag & libc::OPOST != 0 && term.c_oflag & libc::ONLCR != 0,
        }
    }
}

fn failed(e: std::io::Error) -> LinkError {
    LinkError::Closed(e.to_string())
}

const MEMORY: &str = "/dev/shm";

/// Where games are kept: in memory, or on the disk where that place is small. A container's has 64 megabytes, which a game fills. Ask
/// only once what others left there is gone.
fn place() -> &'static Path {
    static PLACE: OnceLock<PathBuf> = OnceLock::new();
    PLACE.get_or_init(|| {
        const ROOM: u64 = 512 << 20;
        if free(MEMORY).is_some_and(|free| free >= ROOM) {
            MEMORY.into()
        } else {
            // The system tells of open files by where they are in the end.
            let at = std::env::temp_dir();
            at.canonicalize().unwrap_or(at)
        }
    })
}

/// How many bytes `dir` has room for.
#[allow(unsafe_code)]
fn free(dir: &str) -> Option<u64> {
    let dir = std::ffi::CString::new(dir).ok()?;
    // SAFETY: the name lasts through the call, which fills a plain struct.
    unsafe {
        let mut is: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(dir.as_ptr(), &mut is) == 0).then(|| is.f_bavail as u64 * is.f_frsize as u64)
    }
}

/// Where this process keeps its games.
pub fn root() -> PathBuf {
    place().join(format!("ascend-{}", std::process::id()))
}

/// A file that lies there as long as nobody deletes the games.
const FIRST: &str = "first";
/// What the folders are named that copies leave to one another. Nothing may be removed from them while somebody plays there.
pub const FOLDER: &str = "folder-";
/// How many exchanges a game remembers: those of two or three requests, with the looks after each.
const LAST: usize = 16;

/// This process's games, all gone when it ends. It locks their folder, since its number may be another's in a container that has the same
/// memory.
pub struct Games {
    _lock: File,
}

impl Games {
    pub fn open() -> Result<Games> {
        Games::sweep();
        // An earlier process of this number may have left one. It is made anew, and is the player's alone.
        Games::clear(&root());
        let made = std::fs::DirBuilder::new().mode(0o700).create(root());
        made.map_err(|e| Error::new(e.kind(), format!("{}: {e}", root().display())))?;
        let lock = File::open(root())?;
        lock.try_lock()?;
        File::create(root().join(FIRST))?;
        Ok(Games { _lock: lock })
    }

    /// Whether they are still there. Once their folder is deleted, anybody may make one by its name, and nothing may be written there.
    #[allow(unsafe_code)]
    pub fn stand() -> Result<()> {
        // SAFETY: it takes nothing and cannot fail.
        let me = unsafe { libc::geteuid() };
        let ours = std::fs::symlink_metadata(root()).is_ok_and(|is| is.uid() == me);
        if ours && root().join(FIRST).exists() {
            return Ok(());
        }
        let why = "something deleted the files of its copies, as systemd does once you are logged out everywhere";
        Err(Error::new(ErrorKind::NotFound, why))
    }

    /// Removes a folder of games that nobody holds. Anybody may leave something else by such a name, and a pipe would be waited at for ever.
    fn clear(old: &Path) {
        let folder = libc::O_DIRECTORY | libc::O_NOFOLLOW;
        let held = OpenOptions::new().read(true).custom_flags(folder).open(old);
        if held.is_ok_and(|old| old.try_lock().is_ok()) {
            Games::remove(old);
        }
    }

    fn remove(old: &Path) {
        for one in std::fs::read_dir(old).into_iter().flatten().flatten() {
            if one.file_name().as_encoded_bytes().starts_with(FOLDER.as_bytes()) {
                let _ = std::fs::set_permissions(one.path(), std::fs::Permissions::from_mode(0o700));
            }
        }
        let _ = std::fs::remove_dir_all(old);
    }

    /// Removes what processes that were killed left behind, half a gigabyte of memory each.
    pub fn sweep() {
        let places = [MEMORY.into(), std::env::temp_dir()];
        let all = places.iter().filter_map(|place| std::fs::read_dir(place).ok());
        for old in all.flatten().flatten() {
            let name = old.file_name();
            let pid = name
                .to_str()
                .and_then(|n| n.strip_prefix("ascend-")?.parse::<i32>().ok());
            if pid.is_some_and(|pid| !system::lives(pid)) {
                Games::clear(&old.path());
            }
        }
    }
}

impl Drop for Games {
    fn drop(&mut self) {
        Games::remove(&root());
    }
}

/// A game's own directory, which goes with this.
pub struct Dir(PathBuf);

impl Dir {
    pub fn fresh() -> Result<Dir> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Games::stand()?;
        let dir = root().join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
        std::fs::create_dir(&dir)?;
        Ok(Dir(dir))
    }

    /// The directory the game plays in.
    pub fn play(&self) -> PathBuf {
        self.0.join("play")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        if Games::stand().is_ok() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

impl Game {
    pub fn over(made: Made, dir: Dir, wires: Wires) -> Game {
        Game {
            made,
            dir,
            wires,
            out: Vec::new(),
            given: Vec::new(),
            typed: Vec::new(),
            last: VecDeque::new(),
            exited: false,
            buf: vec![0; 65536],
        }
    }

    /// `n` copies of the game as it waits now, each with pipes and a directory of its own. The error `BrokenPipe` is of a game that has
    /// ended, of which there will never be any.
    pub fn fork(&mut self, n: usize) -> Result<Vec<Game>> {
        if self.exited {
            return Err(self.ended("it had closed its screen before"));
        }
        let dirs = (0..n).map(|_| Dir::fresh()).collect::<Result<Vec<_>>>()?;
        let to: Vec<PathBuf> = dirs.iter().map(Dir::play).collect();
        let made = self.made.fork(&self.play(), &to).map_err(|e| {
            // Its screen closes as it ends.
            self.drain();
            if self.exited { self.ended(&e.to_string()) } else { e }
        })?;
        let over = |(dir, made)| Game::over(made, dir, self.wires);
        Ok(dirs.into_iter().zip(made).map(over).collect())
    }

    /// Why there are no more copies of it. What it was typed and drew last, with the player's name on it, is for the log of `--record` alone: the
    /// error stands in the note that a player may send on.
    fn ended(&self, why: &str) -> Error {
        let text = |of: &[u8]| String::from_utf8_lossy(of).into_owned();
        let last: Vec<_> = self.last.iter().map(|(keys, drew)| (text(keys), text(drew))).collect();
        let then = text(&self.out);
        tracing::warn!(why, process = %self.made.told(), ?last, ?then, "the game has ended");
        Error::new(ErrorKind::BrokenPipe, "the game has ended")
    }

    /// The directory it plays in.
    pub fn play(&self) -> PathBuf {
        #[cfg(target_os = "linux")]
        return self.made.plays_in().to_owned();
        #[cfg(not(target_os = "linux"))]
        self.dir.play()
    }

    pub fn made(&mut self) -> &mut Made {
        &mut self.made
    }

    /// Reads all the game has written; whether it wrote anything.
    fn drain(&mut self) -> bool {
        let mut buf = std::mem::take(&mut self.buf);
        let mut any = false;
        while let Ok(n) = sys::read(self.made.screen(), &mut buf) {
            if n == 0 {
                self.exited = true;
                break;
            }
            any = true;
            for line in buf[..n].split_inclusive(|b| *b == b'\n') {
                match line.strip_suffix(b"\n") {
                    Some(line) if self.wires.feeds => {
                        self.out.extend_from_slice(line);
                        self.out.extend_from_slice(b"\r\n");
                    }
                    _ => self.out.extend_from_slice(line),
                }
            }
        }
        self.buf = buf;
        any
    }

    /// Runs the game until it waits for a key: true once it does and everything it wrote is read.
    pub fn settle(&mut self, bound: Duration) -> bool {
        let until = Instant::now() + bound;
        let mut idle = 0;
        loop {
            if self.made.waits() {
                self.drain();
                return true;
            }
            idle = if self.drain() { 0 } else { idle + 1 };
            if self.exited || Instant::now() >= until {
                return false;
            }
            if idle < 10 {
                sys::give_way();
            } else {
                self.made.nap(Duration::from_micros(200));
            }
        }
    }

    /// Writes keys as the terminal would hand them on.
    fn write(&mut self, keys: &[u8]) -> Result<()> {
        let keys = self.typed_as(keys);
        self.made.types(&keys)
    }

    /// The bytes that draw its whole screen, as a copy of it draws it anew. Nothing while it shows what it draws only once.
    pub fn picture(&mut self) -> Result<Option<Vec<u8>>> {
        let Some(mut copy) = self.fork(1)?.pop() else {
            return Ok(None);
        };
        const REDRAW: &[u8] = b"\x12";
        const CLEARS: &[u8] = b"\x1b[2J";
        const ERASES: &[u8] = b"\x1b[J";
        copy.write(REDRAW)?;
        copy.settle(Duration::from_secs(1));
        let whole = |of: &[u8]| copy.out.windows(of.len()).any(|w| w == of);
        Ok((whole(CLEARS) || whole(ERASES)).then(|| std::mem::take(&mut copy.out)))
    }

    /// `keys` as its terminal hands them on.
    pub fn typed_as(&self, keys: &[u8]) -> Vec<u8> {
        let turned = |k: &u8| if *k == b'\r' && self.wires.returns { b'\n' } else { *k };
        keys.iter().map(turned).collect()
    }
}

#[derive(Clone)]
pub enum Kept {
    Link(PathBuf),
    Dir,
    File(Arc<[u8]>),
}

/// When a file was last written that is as it was laid out. A game that writes it since makes it a later one.
pub const UNTOUCHED: SystemTime = SystemTime::UNIX_EPOCH;

/// Puts `files` into the folder `dir`.
pub fn lay_out(files: &[(OsString, Kept)], dir: &Path) -> Result<()> {
    for (name, kept) in files {
        let at = dir.join(name);
        match kept {
            Kept::Link(to) => std::os::unix::fs::symlink(to, at)?,
            Kept::Dir => std::fs::create_dir(at)?,
            Kept::File(data) => {
                let mut file = File::create(at)?;
                file.write_all(data)?;
                file.set_modified(UNTOUCHED)?;
            }
        }
    }
    Ok(())
}

impl Wire for Game {
    fn exchange(&mut self, input: &[u8], wait_ms: u32) -> std::result::Result<bool, LinkError> {
        if self.exited {
            return Err(LinkError::Closed("game has exited".to_owned()));
        }
        if !input.is_empty() {
            self.typed.extend_from_slice(input);
            self.write(input).map_err(failed)?;
        }
        let waiting = self.settle(Duration::from_millis(u64::from(wait_ms)));
        self.given = std::mem::take(&mut self.out);
        if !input.is_empty() || !self.given.is_empty() {
            if self.last.len() == LAST {
                self.last.pop_front();
            }
            self.last.push_back((input.to_vec(), self.given.clone()));
        }
        Ok(waiting)
    }

    fn output(&self) -> &[u8] {
        &self.given
    }
}

/// Raises this process's limit of open files as far as it may go, and says how many copies of a game that is enough for.
pub fn open_files() -> Result<usize> {
    /// What a copy holds, with the spares and the levels it leaves behind, and what else there is.
    const EACH: usize = 24;
    const LEAST: usize = 256;
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: both calls only read or write `limit`.
    let raised = unsafe {
        libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) == 0 && {
            // macOS says that there is no limit, and takes no more than this.
            let most = if cfg!(target_os = "macos") {
                10240
            } else {
                limit.rlim_max
            };
            limit.rlim_cur = limit.rlim_max.min(most);
            libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) == 0
        }
    };
    if !raised {
        return Err(std::io::Error::last_os_error());
    }
    let files = usize::try_from(limit.rlim_cur).unwrap_or(usize::MAX);
    if files < LEAST {
        return Err(std::io::Error::other(format!(
            "no more than {files} files may be open here, and the copies need {LEAST}: see `ulimit -n`"
        )));
    }
    Ok(files / EACH)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What lies where the games are to be kept, a link in it too, is not written through or kept, and nobody else gets in.
    #[test]
    fn the_games_have_a_folder_of_their_own() -> Result<()> {
        let others = std::env::temp_dir().join(format!("ascend-others-{}", std::process::id()));
        std::fs::write(&others, "theirs")?;
        let play = root().join("1/play");
        std::fs::create_dir_all(&play)?;
        std::os::unix::fs::symlink(&others, play.join("record"))?;

        let pipe = std::env::temp_dir().join("ascend-2147483647");
        let _ = std::fs::remove_file(&pipe);
        assert!(std::process::Command::new("mkfifo").arg(&pipe).status()?.success());

        let games = Games::open()?;
        std::fs::remove_file(pipe)?;
        let dir = Dir::fresh()?;
        assert_eq!(dir.play(), play);
        std::fs::create_dir(&play)?;
        lay_out(&[("record".into(), Kept::File(b"ours"[..].into()))], &play)?;
        let mode = std::fs::metadata(root())?.permissions().mode();
        let left = std::fs::read(&others)?;
        // Not even one of the same number takes them away.
        assert!(Games::open().is_err() && root().exists());
        // Once it was deleted, nothing is written into another by its name.
        std::fs::remove_dir_all(root())?;
        std::fs::create_dir(root())?;
        assert!(Dir::fresh().is_err());
        drop((dir, games));
        std::fs::remove_file(&others)?;
        assert_eq!((left.as_slice(), mode & 0o777), (&b"theirs"[..], 0o700));
        assert!(!root().exists());
        Ok(())
    }
}
