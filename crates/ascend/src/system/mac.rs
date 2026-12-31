//! What ascend asks of macOS, which lets no program look into another: the game copies itself, by way of the library in `copies.c`.
//! `linux.rs` has the same for Linux.
#![allow(unsafe_code)]

use std::collections::BTreeMap;
use std::ffi::{CStr, c_int, c_void};
use std::io::{Error, ErrorKind, IoSlice, Read, Result, Write};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use crate::attach::REDRAW;
use crate::{fetch, sys};

/// Has the kernel tell of `pid`, or of a file it holds: the call fills what is a plain struct.
fn told<T>(ask: impl FnOnce(*mut c_void, c_int) -> c_int) -> Result<T> {
    let size = size_of::<T>() as c_int;
    // SAFETY: each struct asked for here is one of plain numbers, which the call fills whole or not at all.
    unsafe {
        let mut it: T = std::mem::zeroed();
        if ask((&raw mut it).cast(), size) == size {
            Ok(it)
        } else {
            Err(Error::last_os_error())
        }
    }
}

fn path(of: &libc::vnode_info_path) -> PathBuf {
    // SAFETY: the kernel ends the path in a zero byte.
    let path = unsafe { CStr::from_ptr(of.vip_path.as_ptr().cast()) };
    PathBuf::from(std::ffi::OsStr::from_bytes(path.to_bytes()))
}

/// The folder `pid` plays in: where it is, unless its NetHack was built to write elsewhere, as Homebrew's is.
pub fn folder(pid: i32) -> Result<PathBuf> {
    static TOLD: Mutex<BTreeMap<i32, Option<PathBuf>>> = Mutex::new(BTreeMap::new());
    let at = stands(pid)?;
    let mut name = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the call is told how long what it fills is.
    let n = unsafe { libc::proc_pidpath(pid, name.as_mut_ptr().cast(), name.len() as u32) };
    let program = Path::new(std::ffi::OsStr::from_bytes(&name[..n.max(0) as usize]));
    // Till it is a NetHack it may yet become one.
    if !program
        .file_name()
        .is_some_and(|name| name.as_bytes().starts_with(b"nethack"))
    {
        return Ok(at);
    }
    let mut told = TOLD.lock().unwrap_or_else(PoisonError::into_inner);
    Ok(told
        .entry(pid)
        .or_insert_with(|| elsewhere(program))
        .clone()
        .unwrap_or(at))
}

/// Where the NetHack `program` writes its levels, if that is not where it plays.
fn elsewhere(program: &Path) -> Option<PathBuf> {
    let told = Command::new(program)
        .arg("--showpaths")
        .stdin(Stdio::null())
        .output()
        .ok()?;
    let told = String::from_utf8(told.stdout).ok()?;
    let at = told
        .lines()
        .find_map(|line| line.trim().strip_prefix("[leveldir  ]=\""))?;
    at.strip_suffix("/\"").map(PathBuf::from)
}

/// The folder `pid` is in, and reads what never changes from.
pub fn stands(pid: i32) -> Result<PathBuf> {
    let of: libc::proc_vnodepathinfo =
        told(|to, size| unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDVNODEPATHINFO, 0, to, size) })?;
    Ok(path(&of.pvi_cdir))
}

/// What `pid` reads its keys from.
pub fn terminal(pid: i32) -> Result<PathBuf> {
    #[repr(C)]
    struct Open {
        file: [u64; 3],
        at: libc::vnode_info_path,
    }
    const PROC_PIDFDVNODEPATHINFO: c_int = 2;
    let of: Open = told(|to, size| unsafe { libc::proc_pidfdinfo(pid, 0, PROC_PIDFDVNODEPATHINFO, to, size) })?;
    Ok(path(&of.at))
}

/// The process that started `pid`.
pub fn parent(pid: i32) -> Option<i32> {
    let of: Result<libc::proc_bsdinfo> =
        told(|to, size| unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, to, size) });
    Some(of.ok()?.pbi_ppid as i32)
}

/// macOS takes back what this process has freed by itself.
pub fn gives_back() {}

pub fn lives(pid: i32) -> bool {
    // SAFETY: it takes plain values, and no signal is sent.
    unsafe { libc::kill(pid, 0) == 0 || Error::last_os_error().raw_os_error() == Some(libc::EPERM) }
}

/// The processes of this machine that play NetHack.
pub fn running() -> Vec<i32> {
    let named = |pid: &i32| {
        let mut name = [0u8; 64];
        // SAFETY: the call is told how long what it fills is.
        unsafe { libc::proc_name(*pid, name.as_mut_ptr().cast(), name.len() as u32) };
        name.starts_with(b"nethack") && terminal(*pid).is_ok_and(|at| at.starts_with("/dev"))
    };
    processes().filter(named).collect()
}

/// All processes of this machine.
pub fn processes() -> impl Iterator<Item = i32> {
    let mut pids = vec![0i32; 1 << 16];
    // SAFETY: the call is told how long what it fills is.
    let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), size_of_val(&pids[..]) as c_int) };
    pids.truncate(n.max(0) as usize);
    pids.into_iter()
}

/// Where a game that may be copied is asked for it, by the number of its process.
fn doors() -> PathBuf {
    std::env::temp_dir().join("ascend")
}

/// Readies a game that is to be started: it lets in whoever knocks, and only its player can. Where this process is killed it ends by
/// the signal `end`.
pub fn readies(game: &mut Command, _: u64, end: Option<i32>) -> Result<()> {
    let doors = doors();
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&doors)?;
    // SAFETY: it takes nothing and cannot fail.
    if std::fs::metadata(&doors)?.uid() != unsafe { libc::getuid() } {
        return Err(Error::other(format!("{} is somebody else's", doors.display())));
    }
    for old in std::fs::read_dir(&doors)?.flatten() {
        let pid = old.file_name().to_str().and_then(|n| n.parse().ok());
        if pid.is_some_and(|pid| !lives(pid)) {
            let _ = std::fs::remove_file(old.path());
        }
    }
    game.env("DYLD_INSERT_LIBRARIES", fetch::place()?.join(fetch::COPIES))
        .env("ASCEND_GAMES", doors);
    if let Some(end) = end {
        game.env("ASCEND_ENDS", format!("{} {end}", std::process::id()));
    }
    Ok(())
}

/// Whom Linux is told to let in.
pub const ANYONE: u64 = u64::MAX;

pub fn lets_in(_: i32, _: u64) -> Result<()> {
    Ok(())
}

/// Has this process end as by Ctrl-C where `parent`, which started it, is killed: nobody else is left to end it. One that has ended before
/// is not told of.
pub fn ends_with(parent: u32) {
    std::thread::spawn(move || {
        // SAFETY: the calls take plain values and two events that outlive them, or none.
        unsafe {
            let ends = libc::kevent {
                ident: parent as usize,
                filter: libc::EVFILT_PROC,
                flags: libc::EV_ADD,
                fflags: libc::NOTE_EXIT,
                data: 0,
                udata: std::ptr::null_mut(),
            };
            let mut told = ends;
            libc::kevent(libc::kqueue(), &ends, 1, &mut told, 1, std::ptr::null());
            libc::kill(libc::getpid(), libc::SIGINT);
        }
    });
}

/// macOS asks nobody who is to go first where memory runs out.
pub fn goes_first(_: i32) {}

/// No Mac has this program for its first process.
pub fn buries(_: i32, _: i32) {}

/// Nobody needs root's rights here. But who is not in front of a terminal may only set its size with this signal ignored.
pub fn become_player(_: i32) -> Result<()> {
    // SAFETY: no function of ours runs.
    unsafe { libc::signal(libc::SIGTTOU, libc::SIG_IGN) };
    Ok(())
}

pub fn give_up_rights() -> Result<()> {
    Ok(())
}

pub fn mine(_: i32) -> Result<()> {
    Ok(())
}

/// What a game is asked, as in `copies.c`.
#[derive(Clone, Copy)]
enum Ask {
    Keys = b'k' as isize,
    Copy = b'c' as isize,
    Become = b'b' as isize,
    Leave = b'l' as isize,
}

/// A game, by way of the socket on which it does what it is asked.
struct Line {
    to: UnixStream,
    /// How many keys it was sent, and how many it had taken when it waited last.
    sent: u32,
    taken: Option<u32>,
    pid: i32,
    ended: bool,
}

impl Line {
    fn over(to: UnixStream) -> Line {
        Line {
            to,
            sent: 0,
            taken: None,
            pid: 0,
            ended: false,
        }
    }

    fn asks(&self, what: Ask, words: &[u8], files: Option<[RawFd; 2]>) -> Result<()> {
        let head = [what as u32, words.len() as u32];
        let head = head.map(u32::to_ne_bytes).concat();
        let mut parts = [IoSlice::new(&head), IoSlice::new(words)];
        const SIZE: u32 = size_of::<[RawFd; 2]>() as u32;
        // Aligned as the head of what goes with a message must be.
        let mut with = [0u64; 4];
        // SAFETY: the message is of parts that outlive the call, and there is room for two files beside it.
        let sent = unsafe {
            let mut m: libc::msghdr = std::mem::zeroed();
            m.msg_iov = parts.as_mut_ptr().cast();
            m.msg_iovlen = parts.len() as c_int;
            if let Some(files) = files {
                m.msg_control = with.as_mut_ptr().cast();
                m.msg_controllen = libc::CMSG_SPACE(SIZE);
                let c = libc::CMSG_FIRSTHDR(&m);
                (*c).cmsg_level = libc::SOL_SOCKET;
                (*c).cmsg_type = libc::SCM_RIGHTS;
                (*c).cmsg_len = libc::CMSG_LEN(SIZE);
                libc::CMSG_DATA(c).cast::<[RawFd; 2]>().write_unaligned(files);
            }
            libc::sendmsg(self.to.as_raw_fd(), &m, 0)
        };
        if sent < 0 {
            return Err(Error::last_os_error());
        }
        // The rest of a long one, where the socket was full.
        let all = [&head[..], words].concat();
        (&self.to).write_all(&all[sent as usize..])
    }

    fn types(&mut self, keys: &[u8]) -> Result<()> {
        if !keys.is_empty() {
            self.asks(Ask::Keys, keys, None)?;
            self.sent = self.sent.wrapping_add(keys.len() as u32);
        }
        Ok(())
    }

    /// Whether it has taken every key and waits for the next, as it last told. It is waited for with `bound`.
    fn waits(&mut self, bound: Option<Duration>) -> Result<bool> {
        while !self.ended && self.taken != Some(self.sent) {
            let mut fds = [self.told()];
            if sys::poll(&mut fds, Some(bound.unwrap_or_default()))? == 0 {
                return Ok(false);
            }
            let mut told = [0; 8];
            match (&self.to).read_exact(&mut told) {
                Ok(()) => {
                    let [a, b, c, d, e, f, g, h] = told;
                    self.pid = i32::from_ne_bytes([a, b, c, d]);
                    self.taken = Some(u32::from_ne_bytes([e, f, g, h]));
                }
                Err(_) => self.ended = true,
            }
        }
        Ok(!self.ended)
    }

    /// Asks for what comes with a file, and holds that till it is there: macOS may lose a socket on its way that nobody else holds.
    fn hands(&mut self, what: Ask, words: &[u8], file: &UnixStream) -> Result<()> {
        self.taken = None;
        self.asks(what, words, Some([file.as_raw_fd(); 2]))?;
        self.waits(Some(LONG))?;
        match self.ended {
            true => Err(Error::other("the game ended as it was handed over")),
            false => Ok(()),
        }
    }

    fn told(&self) -> libc::pollfd {
        libc::pollfd {
            fd: self.to.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        }
    }

    /// Asks it for a copy of itself for each of the folders `to`, which are made of its own, `from`, where they are not there.
    fn copies(&self, from: &Path, to: &[PathBuf]) -> Result<Vec<Made>> {
        let mut made = Vec::with_capacity(to.len());
        // The copies' own ends. macOS may lose a socket on its way that nobody else holds.
        let mut theirs = Vec::with_capacity(to.len());
        for dir in to {
            let (ours, its) = UnixStream::pair()?;
            let (screen, draws) = sys::pipe()?;
            self.asks(Ask::Copy, &both(from, dir), Some([its.as_raw_fd(), draws.as_raw_fd()]))?;
            theirs.push((its, draws));
            made.push(Made {
                line: Line::over(ours),
                screen,
            });
        }
        // They are made side by side, and the game must stand where it is till the last has its files.
        for one in &mut made {
            if !one.line.waits(Some(LONG))? {
                return Err(Error::other("the game was not copied"));
            }
        }
        Ok(made)
    }
}

/// How long a game may take to come to its wait for a key.
const LONG: Duration = Duration::from_secs(5);

fn both(from: &Path, to: &Path) -> Vec<u8> {
    [from.as_os_str().as_bytes(), b"\0", to.as_os_str().as_bytes()].concat()
}

/// A copy's process, which ends with this, and what it is played through.
pub struct Made {
    line: Line,
    /// Where what it draws comes out.
    screen: OwnedFd,
}

impl Drop for Made {
    fn drop(&mut self) {
        if !self.line.ended {
            // It ends itself once it is asked nothing more, whatever it is at, and its end of the line closes with it. Its folder goes next.
            let _ = self.line.to.shutdown(std::net::Shutdown::Write);
            let _ = self.line.to.set_read_timeout(Some(LONG));
            let _ = (&self.line.to).read_to_end(&mut Vec::new());
        }
    }
}

impl Made {
    /// What is told of how it ended.
    pub fn told(&self) -> String {
        "not known".to_owned()
    }

    /// A copy of it as it waits now for each of the folders `to`, with all that is in its own, `from`.
    pub fn fork(&self, from: &Path, to: &[PathBuf]) -> Result<Vec<Made>> {
        self.line.copies(from, to)
    }

    /// Its files lie in its folder from the first, and take no room of their own there till it writes them.
    pub fn lands(&mut self) -> Result<()> {
        Ok(())
    }

    pub fn rests(&mut self) -> Result<()> {
        Ok(())
    }

    /// Hands it keys as its terminal would.
    pub fn types(&mut self, keys: &[u8]) -> Result<()> {
        self.line.types(keys)
    }

    pub fn screen(&self) -> RawFd {
        self.screen.as_raw_fd()
    }

    /// Whether the game has read every key and waits for the next.
    pub fn waits(&mut self) -> bool {
        self.line.waits(None).unwrap_or(false)
    }

    /// Sleeps until the game draws something or waits, or `bound` passes.
    pub fn nap(&self, bound: Duration) {
        let screen = libc::pollfd {
            fd: self.screen(),
            events: libc::POLLIN,
            revents: 0,
        };
        let _ = sys::poll(&mut [screen, self.line.told()], Some(bound));
    }
}

/// A game that waits for a key and stands still until this is dropped, or until it becomes a copy of it.
pub struct Held {
    line: Mutex<Line>,
    play: PathBuf,
}

impl Drop for Held {
    fn drop(&mut self) {
        // What was drawn over it goes, where it plays on as it was.
        let mut line = self.line();
        if !line.ended {
            let _ = line.types(REDRAW);
        }
    }
}

impl Held {
    /// Holds the game `pid`, which plays in the folder `play`.
    pub fn new(pid: i32, play: &Path) -> Result<Held> {
        let to = UnixStream::connect(doors().join(pid.to_string())).map_err(|e| match e.kind() {
            ErrorKind::NotFound | ErrorKind::ConnectionRefused => Error::other(format!(
                "macOS lets nobody look into process {pid}. Start it with `ascend nethack`, or with `ascend --open nethack` to call \
                 `ascend --attach` later"
            )),
            _ => e,
        })?;
        let mut line = Line::over(to);
        let mut settles = |keys| {
            line.types(keys)?;
            match line.waits(Some(LONG))? {
                true => Ok(()),
                false => Err(Error::other("the game does not wait for a key")),
            }
        };
        settles(b"")?;
        settles(REDRAW)?;
        Ok(Held {
            line: Mutex::new(line),
            play: play.to_owned(),
        })
    }

    fn line(&self) -> std::sync::MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy of it that plays in the folder `dir`, which is laid out.
    pub fn copy(&self, dir: &Path) -> Result<Made> {
        let made = self.line().copies(&self.play, &[dir.to_owned()])?.pop();
        made.ok_or_else(|| Error::other("the game was not copied"))
    }

    /// Has `copy`, whose files are in this game's folder already, go on in its place and in its terminal, with `keys` to play on with.
    pub fn becomes(&self, copy: &mut Made, keys: &[u8]) -> Result<()> {
        let mut line = self.line();
        let from = stands(copy.line.pid)?;
        // Its far end is the copy's from now on, and closes with its end.
        let (ends, lives) = UnixStream::pair()?;
        copy.line.hands(Ask::Become, &both(&from, &self.play), &lives)?;
        copy.line.types(keys)?;
        line.hands(Ask::Leave, b"", &ends)?;
        line.ended = true;
        copy.line.ended = true;
        Ok(())
    }
}
