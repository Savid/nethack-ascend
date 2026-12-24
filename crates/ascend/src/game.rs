//! One game at a key wait, or a copy of one: the process, and the terminal or the pipes it is played through.
#![allow(unsafe_code)]

use std::ffi::{CString, OsString};
use std::fs::{File, OpenOptions};
use std::io::{IsTerminal, Result};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use screen::link::{Exchange, LinkError, Wire};
use screen::types::Tracked;

use crate::{ptrace, sys};

pub struct Game {
    /// Its process, which ends before its directory goes.
    made: ptrace::Made,
    dir: Dir,
    /// Where its keys go in and its screen comes out: both ends of one terminal, or of a pipe each for a copy, which costs less.
    keys: OwnedFd,
    screen: OwnedFd,
    /// The game's own end of `keys`.
    peer: OwnedFd,
    /// What the terminal would make of its keys and its screen, where it has none.
    wires: Wires,
    syscall: File,
    out: Vec<u8>,
    given: Vec<u8>,
    /// Every key typed since the game was started or forked.
    pub typed: Vec<u8>,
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

/// What a copy's own ends are, and where it finds the game's.
pub struct Ends {
    keys: OwnedFd,
    peer: OwnedFd,
    screen: OwnedFd,
    draws: OwnedFd,
    /// Where the game finds its keys and its screen, where they have names.
    names: Option<(PathBuf, PathBuf)>,
}

/// Whether a copy's pipes have names in its directory: set where the game belongs to somebody else than this process.
pub static NAMED: AtomicBool = AtomicBool::new(false);
pub const KEYS: &str = ".keys";
pub const SCREEN: &str = ".screen";

impl Ends {
    /// Those of a game that is to play in `dir`.
    pub fn new(dir: &Path) -> Result<Ends> {
        if NAMED.load(Ordering::Relaxed) {
            return Ends::named(dir);
        }
        let (peer, keys) = sys::pipe()?;
        sys::nonblocking(keys.as_raw_fd())?;
        let (screen, draws) = sys::pipe()?;
        Ok(Ends {
            keys,
            peer,
            screen,
            draws,
            names: None,
        })
    }

    /// Pipes with names in the game's directory, for a game that may not look at what this process holds open.
    fn named(dir: &Path) -> Result<Ends> {
        let names = [KEYS, SCREEN].map(|name| dir.join(name));
        for name in &names {
            let name = CString::new(name.as_os_str().as_bytes())?;
            // SAFETY: the name ends in a zero byte.
            if unsafe { libc::mkfifo(name.as_ptr(), 0o600) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        let open = |name: &Path, writes: bool| {
            let mut file = OpenOptions::new();
            // One end alone opens only once somebody has the other, unless it does not wait for that.
            file.read(!writes).write(writes).custom_flags(libc::O_NONBLOCK);
            file.open(name).map(OwnedFd::from)
        };
        let peer = open(&names[0], false)?;
        let keys = open(&names[0], true)?;
        let screen = open(&names[1], false)?;
        let draws = open(&names[1], true)?;
        let [keys_at, screen_at] = names;
        Ok(Ends {
            keys,
            peer,
            screen,
            draws,
            names: Some((keys_at, screen_at)),
        })
    }

    pub fn own<'a>(&self, dir: &'a Path) -> ptrace::Own<'a> {
        let ours = |fd: &OwnedFd| PathBuf::from(format!("/proc/{}/fd/{}", std::process::id(), fd.as_raw_fd()));
        let (keys, screen) = match &self.names {
            Some((keys, screen)) => (keys.clone(), screen.clone()),
            None => (ours(&self.peer), ours(&self.draws)),
        };
        ptrace::Own { keys, screen, dir }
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
            std::env::temp_dir()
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

/// This process's games, all gone when it ends.
pub struct Games;

impl Games {
    pub fn open() -> Result<Games> {
        Games::sweep();
        std::fs::create_dir_all(root()).map(|()| Games)
    }

    /// Removes what processes that were killed left behind, half a gigabyte of memory each.
    pub fn sweep() {
        let places = [MEMORY.into(), std::env::temp_dir()];
        let all = places.iter().filter_map(|place| std::fs::read_dir(place).ok());
        for old in all.flatten().flatten() {
            let name = old.file_name();
            let pid = name
                .to_str()
                .and_then(|n| n.strip_prefix("ascend-")?.parse::<u32>().ok());
            if pid.is_some_and(|pid| !std::path::Path::new(&format!("/proc/{pid}")).exists()) {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
    }
}

impl Drop for Games {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(root());
    }
}

/// A game's own directory, which goes with this.
pub struct Dir(PathBuf);

impl Dir {
    pub fn fresh() -> Dir {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Dir(root().join(NEXT.fetch_add(1, Ordering::Relaxed).to_string()))
    }

    /// The directory the game plays in.
    pub fn play(&self) -> PathBuf {
        self.0.join("play")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Game {
    pub fn over(made: ptrace::Made, dir: Dir, ends: Ends, wires: Wires) -> Result<Game> {
        Ok(Game {
            syscall: File::open(format!("/proc/{}/syscall", made.0))?,
            made,
            dir,
            keys: ends.keys,
            screen: ends.screen,
            peer: ends.peer,
            wires,
            out: Vec::new(),
            given: Vec::new(),
            typed: Vec::new(),
            exited: false,
            buf: vec![0; 65536],
        })
    }

    /// `n` copies of the game as it waits now, each with pipes and a directory of its own.
    pub fn fork(&mut self, n: usize) -> Result<Vec<Game>> {
        if self.exited {
            return Err(std::io::Error::other("the game has exited"));
        }
        let files = files(&self.play())?;
        let wires = if self.peer.is_terminal() {
            Wires::of(&self.peer)
        } else {
            self.wires
        };
        let mut made = Vec::with_capacity(n);
        for _ in 0..n {
            let dir = Dir::fresh();
            let play = dir.play();
            lay_out(&files, &play)?;
            let ends = Ends::new(&play)?;
            made.push((dir, play, ends));
        }
        let owns: Vec<_> = made.iter().map(|(_, play, ends)| ends.own(play)).collect();
        let pids = ptrace::fork(self.pid(), &self.play(), &owns)?;
        drop(owns);
        made.into_iter()
            .zip(pids)
            .map(|((dir, _, ends), made)| Game::over(made, dir, ends, wires))
            .collect()
    }

    /// The directory it plays in.
    pub fn play(&self) -> PathBuf {
        self.dir.play()
    }

    pub fn pid(&self) -> i32 {
        self.made.0
    }

    /// Reads all the game has written; whether it wrote anything.
    fn drain(&mut self) -> bool {
        let mut buf = std::mem::take(&mut self.buf);
        let mut any = false;
        while let Ok(n) = sys::read(self.screen.as_raw_fd(), &mut buf) {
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

    /// Whether the game has read every key and waits for the next, as the kernel tells.
    fn waits(&mut self) -> bool {
        let mut p = [libc::pollfd {
            fd: self.peer.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }];
        if !matches!(sys::poll(&mut p, Some(Duration::ZERO)), Ok(0)) {
            return false;
        }
        let mut buf = [0u8; 256];
        let n = self.syscall.read_at(&mut buf, 0).unwrap_or(0);
        std::str::from_utf8(&buf[..n]).is_ok_and(reads_key)
    }

    /// Runs the game until it waits for a key: true once it does and everything it wrote is read.
    pub fn settle(&mut self, bound: Duration) -> bool {
        let until = Instant::now() + bound;
        let mut idle = 0;
        loop {
            if self.waits() {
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
                self.nap(libc::POLLIN, Duration::from_micros(200));
            }
        }
    }

    /// Sleeps until the game draws something, its terminal is ready for `events`, or `bound` passes.
    fn nap(&self, events: libc::c_short, bound: Duration) {
        let fd = |f: &OwnedFd, events| libc::pollfd {
            fd: f.as_raw_fd(),
            events,
            revents: 0,
        };
        let keys = if events & libc::POLLOUT != 0 { libc::POLLOUT } else { 0 };
        let mut fds = [fd(&self.screen, libc::POLLIN), fd(&self.keys, keys)];
        let _ = sys::poll(&mut fds, Some(bound));
    }

    /// Writes keys as the terminal would hand them on.
    fn write(&self, keys: &[u8]) -> Result<usize> {
        sys::write(self.keys.as_raw_fd(), &self.typed_as(keys))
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

pub enum Kept {
    Link(PathBuf),
    Dir,
    File(Vec<u8>),
}

/// The files of the game's directory, whole, and its links.
fn files(dir: &Path) -> Result<Vec<(OsString, Kept)>> {
    let own = |entry: &Result<std::fs::DirEntry>| {
        let name = entry.as_ref().map(std::fs::DirEntry::file_name).unwrap_or_default();
        name != KEYS && name != SCREEN
    };
    std::fs::read_dir(dir)?
        .filter(own)
        .map(|entry| {
            let entry = entry?;
            let kind = entry.file_type()?;
            let kept = if kind.is_symlink() {
                Kept::Link(std::fs::read_link(entry.path())?)
            } else if kind.is_dir() {
                Kept::Dir
            } else {
                Kept::File(std::fs::read(entry.path())?)
            };
            Ok((entry.file_name(), kept))
        })
        .collect()
}

pub fn lay_out(files: &[(OsString, Kept)], dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    for (name, kept) in files {
        let at = dir.join(name);
        match kept {
            Kept::Link(to) => std::os::unix::fs::symlink(to, at)?,
            Kept::Dir => std::fs::create_dir(at)?,
            Kept::File(data) => std::fs::write(at, data)?,
        }
    }
    Ok(())
}

impl Wire for Game {
    fn exchange(&mut self, input: &[u8], wait_ms: u32) -> std::result::Result<Exchange, LinkError> {
        if self.exited {
            return Err(LinkError::Closed("game has exited".to_owned()));
        }
        if !input.is_empty() {
            self.typed.extend_from_slice(input);
            self.write(input).map_err(failed)?;
        }
        let waiting = self.settle(Duration::from_millis(u64::from(wait_ms)));
        self.given = std::mem::take(&mut self.out);
        Ok(Exchange { reset: false, waiting })
    }

    fn output(&self) -> &[u8] {
        &self.given
    }

    /// Nobody lists them here: they are read off the screen.
    fn monsters(&mut self) -> Option<Vec<Tracked>> {
        None
    }
}

/// Raises this process's limit of open files as far as it may go: 200 copies hold about 1,000.
pub fn open_files() -> Result<()> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: both calls only read or write `limit`.
    let raised = unsafe {
        libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) == 0 && {
            limit.rlim_cur = limit.rlim_max;
            libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) == 0
        }
    };
    if raised {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Whether `/proc/PID/syscall` says that a process waits for its terminal's next key.
fn reads_key(line: &str) -> bool {
    let fields: Vec<&str> = line.split_ascii_whitespace().collect();
    if fields.len() != 9 {
        return false;
    }
    let arg = |i: usize| u64::from_str_radix(fields[1 + i].trim_start_matches("0x"), 16).unwrap_or(u64::MAX);
    match fields[0].parse::<i64>() {
        Ok(nr) if ptrace::POLLS.contains(&nr) => arg(1) == 1,
        Ok(nr) if nr == libc::SYS_read => arg(0) == 0,
        _ => false,
    }
}
