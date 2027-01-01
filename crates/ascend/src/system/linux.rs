//! What ascend asks of Linux: to look into the game's process, to hold it, and to copy it. `mac.rs` has the same for macOS.
#![allow(unsafe_code)]

use std::collections::{HashMap, HashSet};
use std::ffi::{CString, OsStr, OsString};
use std::fs::{File, OpenOptions, Permissions};
use std::io::{Error, ErrorKind, Read, Result};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use crate::attach::{REDRAW, apart};
use crate::game::{FOLDER, Kept, UNTOUCHED, lay_out, root};
use crate::ptrace::let_in;
use crate::ptrace::{self, Origin};
pub use crate::ptrace::{ANYONE, goes_first, lets_in};
use crate::sys;

/// The folder `pid` plays in.
pub fn folder(pid: i32) -> Result<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/cwd"))
}

/// The folder `pid` is in, which is the same: a NetHack that writes elsewhere runs as another group on Linux.
pub use folder as stands;

/// What `pid` reads its keys from.
pub fn terminal(pid: i32) -> Result<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/fd/0"))
}

/// Gives the system back what this process has freed.
pub fn gives_back() {
    // SAFETY: it takes a plain value.
    #[cfg(target_env = "gnu")]
    unsafe {
        libc::malloc_trim(0);
    }
}

pub fn lives(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// Readies a game that is to be started: `who` may take hold of it, and of what it becomes by `exec`. Where this process is killed it
/// ends by the signal `end`.
pub fn readies(game: &mut Command, who: u64, end: Option<i32>) -> Result<()> {
    let ready = move || {
        // SAFETY: it takes plain values.
        end.map(|end| unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, end) });
        let_in(who)
    };
    // SAFETY: between the fork and the exec only system calls are made.
    unsafe { game.pre_exec(ready) };
    Ok(())
}

/// Has this process end as by Ctrl-C where `parent`, which started it, is killed: nobody else is left to end it. One that has ended before
/// is not told of.
pub fn ends_with(_: u32) {
    // SAFETY: it takes plain values.
    unsafe { libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGINT) };
}

/// Has the copies that end come to this process, which started the game they are made of, and waits for them. The first process of a
/// container may wait for nobody: they would pile up there by the thousand, till no more could be made. The game may be one that the
/// process `started` started in its turn.
pub fn buries(game: i32, started: i32) {
    // SAFETY: it takes plain values.
    unsafe { libc::prctl(libc::PR_SET_CHILD_SUBREAPER, 1, 0, 0, 0) };
    std::thread::spawn(move || {
        let named = |pid| status(pid, "Name:");
        loop {
            // Linux names one child that has ended. To look for them among all processes of the machine took a twentieth of the time of a game,
            // and more where several are played.
            while let Some(pid) = ended() {
                // Whoever started one of the others waits for it.
                if pid == game || pid == started || named(pid) != named(game) {
                    break;
                }
                // SAFETY: as above.
                unsafe { libc::waitpid(pid, std::ptr::null_mut(), libc::WNOHANG) };
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// A child of this process that has ended and that nobody has waited for yet. It is left as it is.
fn ended() -> Option<i32> {
    // SAFETY: the call fills the plain struct, which outlives it, or leaves it all zero.
    unsafe {
        let mut one: libc::siginfo_t = std::mem::zeroed();
        let how = libc::WEXITED | libc::WNOHANG | libc::WNOWAIT;
        let done = libc::waitid(libc::P_ALL, 0, &mut one, how);
        Some(one.si_pid()).filter(|pid| done == 0 && *pid > 0)
    }
}

/// Goes on as the user and the group that the game `pid` plays as, with nothing left of root's rights but those of looking into other
/// processes. Its copies then find all that is made for them theirs. Call it before there is a second thread: each has its own rights.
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

/// The file of the program that `pid` runs.
fn program(pid: i32) -> Option<PathBuf> {
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

/// The process that started `pid`.
pub fn parent(pid: i32) -> Option<i32> {
    status(pid, "PPid:")?.parse().ok()
}

/// Whether this program's file was given a right of root's (`setcap`), which it uses once, to take hold of its player's own game.
fn lent() -> bool {
    let rights = status(std::process::id() as i32, "CapPrm:");
    // SAFETY: it takes nothing and cannot fail.
    let root = unsafe { libc::geteuid() } == 0;
    !root && !NAMED.load(Relaxed) && rights.is_some_and(|r| !r.trim_start_matches('0').is_empty())
}

/// Gives up what the program's file was lent. Its other threads must have done so, or have begun after it.
pub fn give_up_rights() -> Result<()> {
    if lent() {
        keep_rights(0)?;
        // SAFETY: it takes plain values. The copies open the pipes that this process holds, which Linux keeps from them till then.
        unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 1, 0, 0, 0) };
    }
    Ok(())
}

/// The processes of this machine that play NetHack.
pub fn running() -> Vec<i32> {
    let named = |pid: &i32| {
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).unwrap_or_default();
        // Into one that plays as another group its player may not look: `Attached::new` says so. Nor into one that ends, which has no
        // memory any more.
        // SAFETY: it takes nothing and cannot fail.
        let me = unsafe { libc::getuid() }.to_string();
        let mine = || status(*pid, "Uid:").is_some_and(|ids| ids.split_whitespace().next() == Some(&me));
        let there = match terminal(*pid) {
            Ok(at) => at.starts_with("/dev"),
            Err(e) => e.kind() == ErrorKind::PermissionDenied && mine() && status(*pid, "VmSize:").is_some(),
        };
        name.starts_with("nethack") && there
    };
    processes().filter(named).collect()
}

/// All processes of this machine.
pub fn processes() -> impl Iterator<Item = i32> {
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|e| e.file_name().to_str()?.parse().ok())
}

enum Ask {
    Copy(PathBuf, Sender<Result<Made>>),
    Become(i32, Vec<u8>, Sender<Result<()>>),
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
            Ask::Copy(dir, tell) => {
                let gone = || Error::other("the game plays on by itself");
                let copy = |o: &Origin| {
                    let ends = Ends::new(&dir)?;
                    let made = o.copy(&play, &ends.own(&dir))?;
                    Made::over(made, ends, &dir, Files::default(), true)
                };
                let _ = tell.send(origin.as_ref().ok_or_else(gone).and_then(copy));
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

/// A game that waits for a key and stands still until this is dropped, or until it becomes a copy of it. Only one thread may ask
/// anything of it.
pub struct Held {
    asks: Option<Sender<Ask>>,
    holds: Option<JoinHandle<()>>,
}

impl Drop for Held {
    /// Lets the game go before this process may end.
    fn drop(&mut self) {
        self.asks = None;
        let _ = self.holds.take().map(JoinHandle::join);
    }
}

/// Whether the game `pid` is one that this process may hold. Linux asks no more of who was lent that right, so this does: it is for games
/// that the player started and could take over were it their parent.
pub fn mine(pid: i32) -> Result<()> {
    let is = |what: &str, id: u32| status(pid, what).is_some_and(|l| l.split('\t').all(|n| n.parse() == Ok(id)));
    // SAFETY: they take nothing and cannot fail.
    let (user, group) = unsafe { (libc::getuid(), libc::getgid()) };
    if lent() && !(is("Uid:", user) && is("Gid:", group)) {
        return Err(apart(pid, &Error::from_raw_os_error(libc::EPERM)));
    }
    Ok(())
}

impl Held {
    /// Holds the game `pid`, which plays in the folder `play`.
    pub fn new(pid: i32, play: &Path) -> Result<Held> {
        let taken = |by: String| by != "0";
        // An ascend that started both the game and this process has let this one in.
        let ours = |by: &i32| program(*by).is_some_and(|its| Some(its) == program(std::process::id() as i32));
        let ours = parent(pid).filter(ours).is_some();
        let denied = |e: Error| match e.raw_os_error() {
            Some(libc::EPERM) if status(pid, "TracerPid:").is_some_and(taken) => {
                Error::other(format!("another ascend, or a debugger, has hold of process {pid}"))
            }
            Some(libc::EPERM) if ours => {
                Error::other("this system or container forbids ptrace, without which ascend cannot copy a game")
            }
            Some(libc::EPERM) => {
                let me = std::env::current_exe().unwrap_or_default();
                let me = me.display();
                Error::other(format!(
                    "Linux lets only what started process {pid} take it over (kernel.yama.ptrace_scope). Without root:\n\
                     - this game: kill -STOP {pid}, then type in its terminal: disown; exec {me} --attach {pid}\n\
                     - the next one: start it with `{me} nethack`, or with `{me} --open nethack` to call `ascend --attach` later\n\
                     Or once with root: sudo setcap cap_sys_ptrace=ep {me}"
                ))
            }
            _ => e,
        };
        let (asks, asked) = channel();
        let (tell, told) = channel();
        let at = play.to_owned();
        let holds = std::thread::Builder::new()
            .name("origin".to_owned())
            .spawn(move || serve(pid, at, tell, asked))?;
        let held = told.recv().map_err(Error::other)?;
        // The thread that holds the game has none left by now.
        give_up_rights()?;
        held.map_err(denied)?;
        Ok(Held {
            asks: Some(asks),
            holds: Some(holds),
        })
    }

    fn ask<T>(&self, ask: impl FnOnce(Sender<Result<T>>) -> Ask) -> Result<T> {
        let free = || Error::other("the game is not held");
        let (tell, told) = channel();
        let asks = self.asks.as_ref().ok_or_else(free)?;
        asks.send(ask(tell)).map_err(|_| free())?;
        told.recv().map_err(Error::other)?
    }

    /// A copy of it that plays in the folder `dir`, which is laid out.
    pub fn copy(&self, dir: &Path) -> Result<Made> {
        self.ask(|tell| Ask::Copy(dir.to_owned(), tell))
    }

    /// Makes it what `copy` is now, whose files are in its folder already, and hands it `keys` to play on with in its own terminal.
    pub fn becomes(&self, copy: &mut Made, keys: &[u8]) -> Result<()> {
        self.ask(|tell| Ask::Become(copy.pid(), keys.to_vec(), tell))
    }
}

/// A copy's process, which ends with this, and the pipes that it is played through.
pub struct Made {
    made: ptrace::Made,
    /// Where its keys go in and its screen comes out.
    keys: OwnedFd,
    screen: OwnedFd,
    /// The game's own end of `keys`.
    peer: OwnedFd,
    /// What it waits for, as the kernel tells.
    syscall: File,
    /// The folder it was made for, the one it plays in, and what is in that.
    own: PathBuf,
    dir: PathBuf,
    files: Files,
    watch: Option<Watch>,
    /// Whether they lie there. A copy that nobody has typed to needs none of them, and shares what is in them with the others that hold the
    /// same: late in a game they are two megabytes, and hundreds of moments are kept.
    laid: bool,
}

type Files = Arc<Vec<(OsString, Kept)>>;

/// A folder with what a copy needs in it, as one that rests or is gone left it, for the next copy that needs the same. To write and to remove
/// the levels of each copy took a third of all the time late in a game, where there are fifty of them.
struct Folder {
    at: PathBuf,
    files: Files,
    watch: Option<Watch>,
}

/// What Linux tells of a folder: the files in it that were written, made or removed since it was asked last.
struct Watch(OwnedFd);

impl Watch {
    fn of(dir: &Path) -> Option<Watch> {
        let name = CString::new(dir.as_os_str().as_bytes()).ok()?;
        // SAFETY: the name ends in a zero byte and lasts through the call, and the descriptor is nobody else's.
        unsafe {
            let fd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
            let watch = (fd >= 0).then(|| Watch(OwnedFd::from_raw_fd(fd)))?;
            let what = libc::IN_MODIFY | libc::IN_CREATE | libc::IN_DELETE | libc::IN_MOVE;
            (libc::inotify_add_watch(fd, name.as_ptr(), what) >= 0).then_some(watch)
        }
    }

    /// Their names. `None` where it can't be told.
    fn told(&self) -> Option<HashSet<OsString>> {
        const HEAD: usize = size_of::<libc::inotify_event>();
        let (mut names, mut buf) = (HashSet::new(), [0u8; 4096]);
        loop {
            let n = match sys::read(self.0.as_raw_fd(), &mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Some(names),
                Err(_) => return None,
            };
            let mut rest = &buf[..n];
            while rest.len() >= HEAD {
                let word = |at: usize| rest[at..at + 4].try_into().map_or(0, u32::from_ne_bytes);
                let (what, len) = (word(4), word(12) as usize);
                if what & libc::IN_Q_OVERFLOW != 0 {
                    return None;
                }
                let name = rest.get(HEAD..HEAD + len)?.split(|b| *b == 0).next()?;
                names.insert(OsStr::from_bytes(name).to_owned());
                rest = &rest[HEAD + len..];
            }
        }
    }
}

static FOLDERS: Mutex<Vec<Folder>> = Mutex::new(Vec::new());
/// How many wait at most, of two megabytes each late in a game. Copies rest and play by turns.
const ROOM: usize = 12;
/// How many levels a game may have a file of.
const LEVELS: u32 = 100;

fn folders() -> MutexGuard<'static, Vec<Folder>> {
    FOLDERS.lock().unwrap_or_else(PoisonError::into_inner)
}

fn same(one: &Kept, other: &Kept) -> bool {
    match (one, other) {
        (Kept::File(one), Kept::File(other)) => Arc::ptr_eq(one, other),
        (Kept::Link(one), Kept::Link(other)) => one == other,
        (Kept::Dir, Kept::Dir) => true,
        _ => false,
    }
}

/// What the files of a game's levels are named before the number, where this is one.
fn level_of(name: &OsStr) -> Option<&str> {
    let (game, number) = name.to_str()?.rsplit_once('.')?;
    (!number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())).then_some(game)
}

/// Whether whoever plays in the folder may make new files there, and remove them.
fn lets(dir: &Path, may: bool) -> Result<()> {
    std::fs::set_permissions(dir, Permissions::from_mode(if may { 0o700 } else { 0o500 }))
}

/// Leaves an empty file where a level has none yet.
fn empties(at: &Path) -> Result<()> {
    File::create(at)?.set_modified(UNTOUCHED)
}

impl Folder {
    /// One that holds `files` and that nobody plays in: the one that was left with the most of them, or a new one beside the folder `own`.
    fn with(files: &Files, own: &Path) -> Result<Folder> {
        let left = {
            let mut folders = folders();
            let held = |f: &Folder| {
                let had: HashMap<_, _> = f.files.iter().map(|(name, kept)| (name, kept)).collect();
                let has = |(name, kept): &&(OsString, Kept)| had.get(name).is_some_and(|had| same(had, kept));
                files.iter().filter(has).count()
            };
            let whole = folders.iter().rposition(|f| Arc::ptr_eq(&f.files, files));
            let most = || (0..folders.len()).max_by_key(|i| held(&folders[*i]));
            whole.or_else(most).map(|i| folders.remove(i))
        };
        let Some(mut folder) = left else {
            let at = Folder::name(own);
            std::fs::create_dir(&at)?;
            lay_out(files, &at)?;
            let mut folder = Folder {
                at,
                files: files.clone(),
                watch: None,
            };
            folder.keeps()?;
            folder.watch = Watch::of(&folder.at);
            return Ok(folder);
        };
        if !Arc::ptr_eq(&folder.files, files) {
            folder.becomes(files)?;
        }
        Ok(folder)
    }

    /// A name of its own, beside those of the copies.
    fn name(own: &Path) -> PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let beside = if own.starts_with(root()) {
            root()
        } else {
            own.with_file_name("")
        };
        beside.join(format!("{FOLDER}{}", NEXT.fetch_add(1, Relaxed)))
    }

    /// Has nothing there be removed. A game whose hero dies removes its levels before it says so, and the next copy needs them again. So that it
    /// may write a level that had no file yet, there is an empty one for each.
    fn keeps(&self) -> Result<()> {
        let names: HashSet<&str> = self.files.iter().filter_map(|(name, _)| level_of(name)).collect();
        // One that comes upon the bones of another hero removes those, and takes none that it can't remove.
        if names.is_empty() || self.files.iter().any(|(name, _)| name.as_bytes().starts_with(b"bon")) {
            return Ok(());
        }
        for name in names {
            let all = (0..LEVELS).map(|n| self.at.join(format!("{name}.{n}")));
            all.filter(|at| !at.exists()).try_for_each(|at| empties(&at))?;
        }
        lets(&self.at, false)
    }

    /// Changes what is there into `files`.
    fn becomes(&mut self, files: &Files) -> Result<()> {
        let had: HashMap<_, _> = self.files.iter().map(|(name, kept)| (name, kept)).collect();
        let lacks: Vec<_> = (files.iter())
            .filter(|(name, kept)| !had.get(name).is_some_and(|had| same(had, kept)))
            .cloned()
            .collect();
        let stay: HashSet<&OsString> = files.iter().map(|(name, _)| name).collect();
        let over: Vec<_> = had.iter().filter(|(name, _)| !stay.contains(**name)).collect();
        let writes = |name: &OsString, kept: &Kept| matches!(kept, Kept::File(_)) && level_of(name).is_some();
        let shut =
            lacks.iter().all(|(name, kept)| writes(name, kept)) && over.iter().all(|(name, kept)| writes(name, kept));
        if !shut {
            lets(&self.at, true)?;
        }
        for (name, kept) in over {
            let at = self.at.join(name);
            match kept {
                Kept::File(_) if level_of(name).is_some() => empties(&at)?,
                Kept::Dir => std::fs::remove_dir_all(at)?,
                _ => std::fs::remove_file(at)?,
            }
        }
        for (name, _) in &lacks {
            match had.get(name) {
                Some(Kept::Dir) => std::fs::remove_dir_all(self.at.join(name))?,
                Some(Kept::Link(_)) => std::fs::remove_file(self.at.join(name))?,
                _ => {}
            }
        }
        lay_out(&lacks, &self.at)?;
        self.files = files.clone();
        if !shut {
            self.keeps()?;
        }
        // That was no game's doing.
        self.watch = self.watch.take().filter(|watch| watch.told().is_some());
        Ok(())
    }

    /// Leaves it to the next.
    fn waits(self) {
        let over = {
            let mut folders = folders();
            folders.push(self);
            (folders.len() > ROOM).then(|| folders.remove(0))
        };
        if let Some(Folder { at, .. }) = over {
            let _ = lets(&at, true).and_then(|()| std::fs::remove_dir_all(at));
        }
    }
}

impl Made {
    /// The game's own end of its screen is let go of here: that closes with the game, and so tells of its end.
    fn over(made: ptrace::Made, ends: Ends, dir: &Path, files: Files, laid: bool) -> Result<Made> {
        Ok(Made {
            own: dir.to_owned(),
            dir: dir.to_owned(),
            files,
            watch: None,
            laid,
            syscall: File::open(format!("/proc/{}/syscall", made.pid))?,
            made,
            keys: ends.keys,
            screen: ends.screen,
            peer: ends.peer,
        })
    }

    pub fn pid(&self) -> i32 {
        self.made.pid
    }

    /// What Linux tells of how it ended: the last field has the signal or the code.
    pub fn told(&self) -> String {
        let told = std::fs::read_to_string(format!("/proc/{}/stat", self.pid()));
        told.map_or_else(|e| e.to_string(), |told| told.trim_end().to_owned())
    }

    /// A copy of it as it waits now for each of the folders `to`, with all that is in its own, `from`.
    pub fn fork(&mut self, from: &Path, to: &[PathBuf]) -> Result<Vec<Made>> {
        self.reads()?;
        // One that holds a file open there needs its own from the first.
        let laid = self.laid && opens_in(self.pid(), from)?;
        let mut ends = Vec::with_capacity(to.len());
        for dir in to {
            std::fs::create_dir(dir)?;
            if laid {
                lay_out(&self.files, dir)?;
            }
            ends.push(Ends::new(dir)?);
        }
        let _stays = self.comes();
        let owns: Vec<_> = ends.iter().zip(to).map(|(ends, dir)| ends.own(dir)).collect();
        let made = ptrace::fork(&mut self.made, from, &owns)?;
        drop(owns);
        made.into_iter()
            .zip(ends)
            .zip(to)
            .map(|((made, ends), dir)| Made::over(made, ends, dir, self.files.clone(), laid))
            .collect()
    }

    /// Takes in what the game wrote to its folder since.
    fn reads(&mut self) -> Result<()> {
        if self.laid {
            let told = self.watch.as_ref().and_then(Watch::told);
            if told.as_ref().is_some_and(HashSet::is_empty) {
                return Ok(());
            }
            let now = files(&self.dir, &self.files, told.as_ref())?;
            let before: HashMap<_, _> = self.files.iter().map(|(name, kept)| (name, kept)).collect();
            let stays = |(name, kept): &(OsString, Kept)| before.get(name).is_some_and(|had| same(had, kept));
            if now.len() != before.len() || !now.iter().all(stays) {
                self.files = Arc::new(now);
            }
        }
        Ok(())
    }

    /// The folder it plays in, where that is not the one that it was made for.
    pub fn plays_in(&self) -> Option<PathBuf> {
        (self.dir != self.own).then(|| self.dir.clone())
    }

    /// Puts its files into its folder, and nothing else, if they are not there.
    pub fn lands(&mut self) -> Result<()> {
        self.comes_to()?;
        self.watch = None;
        lets(&self.dir, true)?;
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            if untold(&entry.file_name(), &entry.metadata()?) {
                std::fs::remove_file(entry.path())?;
            }
        }
        Ok(())
    }

    /// Has it play in a folder with its files, if it is in none.
    fn comes_to(&mut self) -> Result<()> {
        if !self.laid {
            let folder = Folder::with(&self.files, &self.own)?;
            ptrace::goes_to(self.pid(), &folder.at)?;
            (self.dir, self.watch) = (folder.at, folder.watch);
            self.laid = true;
        }
        Ok(())
    }

    /// Leaves its folder to another till it plays on.
    pub fn rests(&mut self) -> Result<()> {
        if !self.laid || !self.waits() || opens_in(self.pid(), &self.dir)? {
            return Ok(());
        }
        self.reads()?;
        self.laid = false;
        let (at, files, watch) = (self.dir.clone(), self.files.clone(), self.watch.take());
        let folder = if at == self.own {
            // That goes with the copy.
            let at = Folder::name(&self.own);
            std::fs::rename(&self.own, &at)?;
            let mut folder = Folder { at, files, watch };
            folder.keeps()?;
            folder.watch = Watch::of(&folder.at);
            folder
        } else {
            Folder { at, files, watch }
        };
        folder.waits();
        Ok(())
    }

    /// Has it run on the core of this thread, and both stay there till what this gives is dropped.
    pub fn comes(&self) -> sys::Stays {
        let stays = sys::Stays::here();
        stays.brings(self.pid());
        stays
    }

    /// Hands it keys as its terminal would.
    pub fn types(&mut self, keys: &[u8]) -> Result<()> {
        self.comes_to()?;
        sys::write(self.keys.as_raw_fd(), keys)?;
        // It draws something for every key, if only its cursor.
        self.nap(Duration::from_micros(200));
        Ok(())
    }

    /// Where what it draws comes out.
    pub fn screen(&self) -> RawFd {
        self.screen.as_raw_fd()
    }

    /// Whether the game has read every key and waits for the next, as the kernel tells.
    pub fn waits(&mut self) -> bool {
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

    /// Sleeps until the game draws something, or `bound` passes.
    pub fn nap(&self, bound: Duration) {
        let mut fds = [libc::pollfd {
            fd: self.screen(),
            events: libc::POLLIN,
            revents: 0,
        }];
        let _ = sys::poll(&mut fds, Some(bound));
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        let _ = self.rests();
        if self.laid && self.dir != self.own {
            self.made.ends();
            let _ = lets(&self.dir, true).and_then(|()| std::fs::remove_dir_all(&self.dir));
        }
    }
}

/// What a copy's own ends are, and where it finds the game's.
struct Ends {
    keys: OwnedFd,
    peer: OwnedFd,
    screen: OwnedFd,
    draws: OwnedFd,
    /// Where the game finds its keys and its screen, where they have names.
    names: Option<(PathBuf, PathBuf)>,
}

/// Whether a copy's pipes have names in its directory: set where the game belongs to somebody else than this process.
static NAMED: AtomicBool = AtomicBool::new(false);
const KEYS: &str = ".keys";
const SCREEN: &str = ".screen";

impl Ends {
    /// Those of a game that is to play in `dir`.
    fn new(dir: &Path) -> Result<Ends> {
        if NAMED.load(Relaxed) {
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
                return Err(Error::last_os_error());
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

    fn own<'a>(&self, dir: &'a Path) -> ptrace::Own<'a> {
        let ours = |fd: &OwnedFd| PathBuf::from(format!("/proc/{}/fd/{}", std::process::id(), fd.as_raw_fd()));
        let (keys, screen) = match &self.names {
            Some((keys, screen)) => (keys.clone(), screen.clone()),
            None => (ours(&self.peer), ours(&self.draws)),
        };
        ptrace::Own { keys, screen, dir }
    }
}

/// Whether `pid` holds a file open that lies in the folder `dir`, beside its own ends.
fn opens_in(pid: i32, dir: &Path) -> Result<bool> {
    let open = std::fs::read_dir(format!("/proc/{pid}/fd"))?.flatten();
    let mut open = open.filter_map(|fd| std::fs::read_link(fd.path()).ok());
    Ok(open.any(|at| at.starts_with(dir) && at != dir.join(KEYS) && at != dir.join(SCREEN)))
}

/// The files of the game's directory, whole, and its links. What nobody wrote since is as it was `before`, and not read again: what is not among those
/// that are `told` of, or any where none are.
fn files(dir: &Path, before: &[(OsString, Kept)], told: Option<&HashSet<OsString>>) -> Result<Vec<(OsString, Kept)>> {
    let had: HashMap<_, _> = before.iter().map(|(name, kept)| (name, kept)).collect();
    let (names, mut all): (Vec<OsString>, Vec<_>) = match told {
        Some(told) => {
            let stays = before.iter().filter(|(name, _)| !told.contains(name));
            (told.iter().cloned().collect(), stays.cloned().collect())
        }
        None => {
            let names = std::fs::read_dir(dir)?.map(|entry| Ok(entry?.file_name()));
            (names.collect::<Result<_>>()?, Vec::new())
        }
    };
    for name in names
        .into_iter()
        .filter(|name| !name.is_empty() && name != KEYS && name != SCREEN)
    {
        let at = dir.join(&name);
        let is = match std::fs::symlink_metadata(&at) {
            Err(e) if e.kind() == ErrorKind::NotFound && told.is_some() => continue,
            is => is?,
        };
        if untold(&name, &is) {
            continue;
        }
        let kept = if is.is_symlink() {
            Kept::Link(std::fs::read_link(at)?)
        } else if is.is_dir() {
            Kept::Dir
        } else if let Some(kept @ Kept::File(_)) = had.get(&name)
            && is.modified().is_ok_and(|at| at == UNTOUCHED)
        {
            (*kept).clone()
        } else {
            let mut file = File::open(at)?;
            let mut data = Vec::new();
            file.read_to_end(&mut data)?;
            // Of a file that is not this user's it cannot be noted, and it is read again.
            let _ = file.set_modified(UNTOUCHED);
            Kept::File(data.into())
        };
        all.push((name, kept));
    }
    Ok(all)
}

/// Whether it is the empty file of a level that has none ([`Folder::keeps`]).
fn untold(name: &OsStr, is: &std::fs::Metadata) -> bool {
    is.is_file() && is.len() == 0 && level_of(name).is_some() && is.modified().is_ok_and(|at| at == UNTOUCHED)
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

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;

    use super::*;

    /// Has a copy take a line, and gives back what it says to that.
    fn asks(copy: &mut Made, line: &str) -> Result<String> {
        copy.types(format!("{line}\n").as_bytes())?;
        while !copy.waits() {
            copy.nap(Duration::from_millis(1));
        }
        let (mut said, mut buf) = (Vec::new(), [0; 4096]);
        while let Ok(n @ 1..) = sys::read(copy.screen(), &mut buf) {
            said.extend_from_slice(&buf[..n]);
        }
        Ok(String::from_utf8_lossy(&said).trim().to_owned())
    }

    /// It has its files only while somebody plays it, and what it wrote is there for its own copies, a file of the same length too.
    #[test]
    fn a_copy_gets_its_files_when_it_is_played() -> Result<()> {
        let top = std::env::temp_dir().join(format!("ascend-files-{}", std::process::id()));
        let dirs = ["own", "first", "a", "b"].map(|name| top.join(name));
        let [own, first, a, b] = &dirs;
        std::fs::create_dir_all(own)?;
        std::fs::write(own.join("level"), "one\n")?;
        let mut game = Command::new("sh")
            .args(["-c", r#"while read -r keys; do eval "$keys"; done"#])
            .current_dir(own)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let held = Held::new(game.id() as i32, own)?;
        std::fs::create_dir(first)?;
        lay_out(&files(own, &[], None)?, first)?;
        let mut source = held.copy(first)?;
        asks(&mut source, "")?;
        const READ: &str = "read -r l <level; echo $l";
        let one = |made: Vec<Made>| made.into_iter().next().ok_or_else(|| Error::other("no copy"));
        let mut copy = one(source.fork(first, std::slice::from_ref(a))?)?;
        assert!(!a.join("level").exists());
        assert_eq!(asks(&mut copy, READ)?, "one");
        asks(&mut copy, "echo two >level; echo new >other")?;
        let mut its = one(copy.fork(a, std::slice::from_ref(b))?)?;
        while !copy.waits() {
            copy.nap(Duration::from_millis(1));
        }
        copy.rests()?;
        assert!(!a.join("level").exists() && !a.join("other").exists());
        // Whoever plays on with the files that one left writes to no other's.
        let c = top.join("c");
        let mut next = one(copy.fork(a, std::slice::from_ref(&c))?)?;
        assert_eq!(asks(&mut next, READ)?, "two");
        asks(&mut next, "echo six >level; echo six >other")?;
        while !next.waits() {
            next.nap(Duration::from_millis(1));
        }
        next.rests()?;
        assert_eq!(asks(&mut next, READ)?, "six");
        for made in [&mut its, &mut copy] {
            assert_eq!(asks(made, READ)?, "two");
            assert_eq!(asks(made, "read -r l <other; echo $l")?, "new");
        }
        assert_eq!(asks(&mut source, READ)?, "one");
        // One that was kept goes on as it was once the game it is of played on, ended and left no folder.
        let (kept, again) = (top.join("kept"), top.join("again"));
        let mut save = one(copy.fork(a, std::slice::from_ref(&kept))?)?;
        asks(&mut copy, "echo six >level; rm other")?;
        drop(copy);
        std::fs::remove_dir_all(a)?;
        let mut back = one(save.fork(&kept, std::slice::from_ref(&again))?)?;
        for made in [&mut back, &mut save] {
            assert_eq!(asks(made, READ)?, "two");
            assert_eq!(asks(made, "read -r l <other; echo $l")?, "new");
        }
        // A game that removes its levels as its hero dies leaves them to the next, and what it wrote on a level that had none yet to nobody but
        // its own copies.
        let all = ["d", "e", "f"].map(|name| top.join(name));
        asks(&mut save, "echo one >game.0; echo two >game.12")?;
        let mut others = save.fork(&kept, &all[..2])?;
        let (mut last, mut dies) = (one(others.split_off(1))?, one(others)?);
        const FIRST: &str = "read -r l <game.12; echo $l";
        assert_eq!(asks(&mut dies, FIRST)?, "two");
        asks(&mut dies, "rm -f game.0 game.12 2>&1; echo six >game.13")?;
        let mut heir = one(dies.fork(&all[0], std::slice::from_ref(&all[2]))?)?;
        while !dies.waits() {
            dies.nap(Duration::from_millis(1));
        }
        dies.rests()?;
        assert_eq!(asks(&mut last, FIRST)?, "two");
        assert_eq!(asks(&mut last, "[ -s game.13 ] || echo empty")?, "empty");
        last.lands()?;
        assert_eq!(asks(&mut last, "[ -e game.13 ] || echo none")?, "none");
        assert_eq!(asks(&mut heir, "read -r l <game.13; echo $l")?, "six");
        drop((last, dies, heir));
        drop((back, save, its, next, source, held));
        game.kill()?;
        game.wait()?;
        for folder in folders().drain(..) {
            lets(&folder.at, true)?;
        }
        std::fs::remove_dir_all(top)
    }

    /// A shell stands in for the game: it waits at a read of its keys, holds a file open, and its variables are its memory.
    #[test]
    fn a_process_becomes_what_its_copy_came_to() -> Result<()> {
        // A megabyte.
        const DOUBLE: &str = "x=0123456789abcdef; for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16; do x=$x$x; done";
        let top = std::env::temp_dir().join(format!("ascend-copies-{}", std::process::id()));
        let dirs = ["own", "first", "a", "b"].map(|name| top.join(name));
        let [own, first, a, b] = &dirs;
        std::fs::create_dir_all(own)?;
        std::fs::write(own.join("level"), "one\ntwo\nthree\nfour\n")?;
        let mut game = Command::new("sh")
            .args([
                "-c",
                r#"exec 3<level; read -r l <&3; while read -r keys; do eval "$keys"; done"#,
            ])
            .current_dir(own)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let held = Held::new(game.id() as i32, own)?;
        std::fs::create_dir(first)?;
        lay_out(&files(own, &[], None)?, first)?;
        let mut source = held.copy(first)?;
        asks(&mut source, "")?;
        let mut copies = source.fork(first, &[a.clone(), b.clone()])?;
        // Each goes on from where it was copied, in a folder and with a file of its own.
        for (copy, dir) in copies.iter_mut().zip([a, b]) {
            let said = asks(copy, "m=$l; read -r l <&3; : >here; echo $m $l")?;
            assert_eq!(said, "one two");
            assert!(dir.join("here").exists());
            let open = std::fs::read_link(format!("/proc/{}/fd/3", copy.pid()))?;
            assert_eq!(open, dir.join("level"));
        }
        let mut best = copies.pop().ok_or_else(|| Error::other("no copy"))?;
        // It is the last of a line so long that its memory was renewed on the way, some of it from before and some since.
        let mut at = b.clone();
        for i in 0..40 {
            asks(&mut best, if i == 3 { "z=$m$l" } else { "" })?;
            let to = top.join(format!("line-{i}"));
            best = best
                .fork(&at, std::slice::from_ref(&to))?
                .pop()
                .ok_or_else(|| Error::other("no copy"))?;
            at = to;
        }
        assert_eq!(asks(&mut best, "echo $z")?, "onetwo");
        asks(&mut best, DOUBLE)?;
        assert_eq!(asks(&mut source, "echo $l")?, "one");
        held.becomes(&mut best, b"\n")?;
        let gone = best.pid();
        drop((best, copies, source, held));
        // A dropped copy is gone.
        assert!((0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(10));
            // The first process of a container may wait for nobody.
            status(gone, "State:").is_none_or(|s| s.starts_with('Z'))
        }));
        // The first process has its copy's memory, and has read as far.
        let mut keys = game.stdin.take().ok_or_else(|| Error::other("no keys"))?;
        writeln!(
            keys,
            r#"read -r n <&3; y=$x; {DOUBLE}; [ "$x" = "$y" ]; echo $m $l $n ${{#y}} $?"#
        )?;
        let mut said = String::new();
        BufReader::new(game.stdout.take().ok_or_else(|| Error::other("no screen"))?).read_line(&mut said)?;
        assert_eq!(said.trim(), "one two three 1048576 0");
        drop(keys);
        assert!(game.wait()?.success());
        std::fs::remove_dir_all(top)
    }
}
