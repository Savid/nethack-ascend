//! Forks a game at a key wait from outside it: the game is stopped in its ppoll, made to call clone(CLONE_PARENT),
//! and the child given its own session, terminal, directory and open files before either runs on. The game's
//! program is unchanged, and the child belongs to the process that started the game.
#![allow(unsafe_code)]

use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind, Result};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use libc::{c_long, c_void};

#[cfg_attr(target_arch = "x86_64", path = "ptrace/x86_64.rs")]
#[cfg_attr(target_arch = "aarch64", path = "ptrace/aarch64.rs")]
mod machine;
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
compile_error!("ascend runs on x86-64 and on 64-bit ARM");

pub use machine::POLLS;
use machine::{CALL, Regs, STUB, VECTORS, WAITS};

/// What a request is numbered with, which musl and glibc declare unlike.
#[cfg(target_env = "musl")]
type Asks = libc::c_int;
#[cfg(not(target_env = "musl"))]
type Asks = libc::c_uint;

fn pt(req: Asks, pid: i32, addr: usize, data: usize) -> Result<c_long> {
    let n = unsafe { libc::ptrace(req, pid, addr as *mut c_void, data as *mut c_void) };
    if n == -1 { Err(Error::last_os_error()) } else { Ok(n) }
}
fn stopped(pid: i32) -> Result<i32> {
    let mut st = 0;
    loop {
        let n = unsafe { libc::waitpid(pid, &mut st, libc::__WALL) };
        if n == pid {
            break;
        }
        let e = Error::last_os_error();
        if e.raw_os_error() == Some(libc::ECHILD) {
            return Err(Error::other("the game has ended"));
        }
        if e.kind() != std::io::ErrorKind::Interrupted {
            return Err(e);
        }
    }
    if libc::WIFSTOPPED(st) {
        Ok(st)
    } else {
        Err(Error::other(format!("the game ended: {st:x}")))
    }
}
const PAGE: usize = 4096;
/// The set of a process's general registers.
const GENERAL: usize = 1;

/// Has the kernel fill `len` bytes at `to` with a stopped process's registers of a set, or take them from there: how many it did.
fn registers(way: Asks, pid: i32, set: usize, to: *mut c_void, len: usize) -> Result<usize> {
    let mut at = libc::iovec {
        iov_base: to,
        iov_len: len,
    };
    pt(way, pid, set, &mut at as *mut _ as usize)?;
    Ok(at.iov_len)
}
fn regs(pid: i32) -> Result<Regs> {
    let mut r: Regs = unsafe { std::mem::zeroed() };
    registers(
        libc::PTRACE_GETREGSET,
        pid,
        GENERAL,
        (&raw mut r).cast(),
        size_of::<Regs>(),
    )?;
    Ok(r)
}
fn set(pid: i32, r: &Regs) -> Result<()> {
    let mut r = *r;
    registers(
        libc::PTRACE_SETREGSET,
        pid,
        GENERAL,
        (&raw mut r).cast(),
        size_of::<Regs>(),
    )
    .map(drop)
}
fn mem(pid: i32, at: u64, buf: &mut [u8], write: bool) -> Result<()> {
    let l = libc::iovec {
        iov_base: buf.as_mut_ptr().cast(),
        iov_len: buf.len(),
    };
    let r = libc::iovec {
        iov_base: at as *mut c_void,
        iov_len: buf.len(),
    };
    let n = unsafe {
        if write {
            libc::process_vm_writev(pid, &l, 1, &r, 1, 0)
        } else {
            libc::process_vm_readv(pid, &l, 1, &r, 1, 0)
        }
    };
    if n == buf.len() as isize {
        Ok(())
    } else {
        Err(Error::last_os_error())
    }
}

/// A process stopped at the instruction of a system call, whose registers `at` are those it is to run on from.
struct Stopped {
    pid: i32,
    at: Regs,
    /// Where it holds [`STUB`]. The player's own game has none, and the copies made of it get one.
    stub: Option<u64>,
}

impl Stopped {
    /// Has it make the system call that its registers are set for, and holds it behind that, before it runs anything of its own: what
    /// it answered, and the child it made. Should this process die, the kernel lets the game run on from `at`, which a step of one
    /// instruction does not: its trap outlives whoever asked for it, and kills the game.
    fn makes(&self) -> Result<(u64, i32)> {
        const CALLS: i32 = libc::SIGTRAP | 0x80;
        let (mut within, mut child, mut signals) = (false, 0, Vec::new());
        loop {
            pt(libc::PTRACE_SYSCALL, self.pid, 0, 0)?;
            let st = stopped(self.pid)?;
            match (st >> 16, libc::WSTOPSIG(st)) {
                (libc::PTRACE_EVENT_FORK | libc::PTRACE_EVENT_CLONE, _) => {
                    let mut id: libc::c_ulong = 0;
                    pt(libc::PTRACE_GETEVENTMSG, self.pid, 0, &mut id as *mut _ as usize)?;
                    child = id as i32;
                }
                (0, CALLS) if within => break,
                (0, CALLS) => within = true,
                // These come of its copies: of one that ended, and of one that gave up, which knows itself by the number of the game it was
                // made of.
                (0, libc::SIGCHLD | libc::SIGABRT) => {}
                (0, signal) => signals.push(signal),
                _ => {}
            }
        }
        let answer = machine::answer(&regs(self.pid)?);
        set(self.pid, &self.at)?;
        // Out of the call too, where not every register can be set.
        pt(libc::PTRACE_INTERRUPT, self.pid, 0, 0)?;
        pt(libc::PTRACE_CONT, self.pid, 0, 0)?;
        let st = stopped(self.pid)?;
        if st >> 16 != libc::PTRACE_EVENT_STOP {
            return Err(Error::other(format!("the game was stopped by {st:x}")));
        }
        for signal in signals {
            // SAFETY: it takes plain values. The game gets it once it runs on.
            unsafe { libc::kill(self.pid, signal) };
        }
        Ok((answer, child))
    }
    /// Runs one system call in it.
    fn call(&self, nr: c_long, a: [u64; 4]) -> Result<(u64, i32)> {
        set(self.pid, &machine::calls(&self.at, nr, [a[0], a[1], a[2], a[3], 0, 0]))?;
        let (answer, child) = self.makes()?;
        if (answer as i64) < 0 && (answer as i64) > -4096 {
            return Err(Error::from_raw_os_error(-(answer as i64) as i32));
        }
        Ok((answer, child))
    }
    /// Maps memory of nobody's, as `mmap` takes its first four arguments, and says where. The last two are left as none.
    fn map(&self, a: [u64; 4]) -> Result<u64> {
        let nobodys = [a[0], a[1], a[2], a[3], u64::MAX, 0];
        set(self.pid, &machine::calls(&self.at, libc::SYS_mmap, nobodys))?;
        let at = self.makes()?.0;
        if a[0] == at || a[0] == 0 && (at as i64) > 0 {
            Ok(at)
        } else {
            Err(Error::other("the game's memory does not grow"))
        }
    }
    /// Its memory, to be written where the game itself may not.
    fn memory(&self) -> Result<File> {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(format!("/proc/{}/mem", self.pid))
    }
    /// Gives it a page with [`STUB`], for itself and for all copies made of it.
    fn lays_stub(&mut self) -> Result<u64> {
        let way = (libc::PROT_READ | libc::PROT_EXEC) as u64;
        let at = self.map([0, PAGE as u64, way, (libc::MAP_PRIVATE | libc::MAP_ANONYMOUS) as u64])?;
        self.memory()?.write_all_at(&STUB, at)?;
        self.stub = Some(at);
        Ok(at)
    }
    /// Puts all memory of its own in the place of itself, page by page as it is. Linux ties each part of a copy's memory to the same part
    /// of every game it comes from that a copy still lives of, and each new copy to all of those: after a quarter of an hour, with some
    /// hundred moments kept, that took a fourth of all the time.
    fn renews(&self) -> Result<()> {
        let parts = parts(self.pid)?;
        let read = |part: &Part| {
            let mut bytes = vec![0; (part.to - part.from) as usize];
            mem(self.pid, part.from, &mut bytes, false).map(|()| bytes)
        };
        let bytes = parts.iter().map(read).collect::<Result<Vec<_>>>()?;
        let to = self.memory()?;
        // The kernel writes what processor it runs on into that memory, and ends a process that has something else there.
        let (shared, len, signature) = shared(self.pid);
        let tells = |on: bool| match len {
            0 => Ok(()),
            _ => {
                let own = [shared, len as u64, u64::from(!on), signature.into()];
                self.call(libc::SYS_rseq, own).map(drop)
            }
        };
        tells(false)?;
        for (part, bytes) in parts.iter().zip(&bytes) {
            let grows = if part.stack { libc::MAP_GROWSDOWN } else { 0 };
            let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED | grows;
            self.map([part.from, part.to - part.from, part.way, flags as u64])?;
            // What is empty is so already, and takes no room.
            for (i, page) in bytes.chunks(PAGE).enumerate() {
                if page.iter().any(|b| *b != 0) {
                    to.write_all_at(page, part.from + (i * PAGE) as u64)?;
                }
            }
        }
        tells(true)
    }
    fn go(self) -> Result<()> {
        set(self.pid, &self.at)?;
        pt(libc::PTRACE_DETACH, self.pid, 0, 0).map(drop)
    }
}

/// A file the game holds open: its descriptor, where a child opens it, its flags and offset.
struct Held {
    fd: i32,
    path: CString,
    flags: i32,
    pos: u64,
}

/// How many descriptors a child is given: what it reads and what it writes.
const GIVEN: i32 = 3;

/// The files `pid` holds open past those.
fn held(pid: i32) -> Result<Vec<Held>> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(format!("/proc/{pid}/fd"))? {
        let e = e?;
        let fd: i32 = e.file_name().to_string_lossy().parse().unwrap_or(-1);
        let path = std::fs::read_link(e.path())?;
        // What it was handed by whoever started it, such as a terminal, a pipe or a file that is deleted since, stays shared. The game
        // knows nothing of it, and it cannot be opened again.
        if fd < GIVEN || !std::fs::metadata(e.path())?.is_file() || !path.exists() {
            continue;
        }
        let info = std::fs::read_to_string(format!("/proc/{pid}/fdinfo/{fd}"))?;
        let field = |n: &str| {
            info.lines()
                .find_map(|l| l.strip_prefix(n))
                .unwrap_or("0")
                .trim()
                .to_owned()
        };
        out.push(Held {
            fd,
            path: CString::new(path.to_string_lossy().as_bytes())?,
            flags: i32::from_str_radix(&field("flags:"), 8).unwrap_or(0),
            pos: field("pos:").parse().unwrap_or(0),
        });
    }
    Ok(out)
}

/// What a child gets of its own.
pub struct Own<'a> {
    /// What it reads its keys from and draws its screen on: one terminal, or a pipe each.
    pub keys: PathBuf,
    pub screen: PathBuf,
    pub dir: &'a Path,
}

/// Whoever is of the same user, for [`let_in`].
pub const ANYONE: u64 = u64::MAX;
/// The name of what [`let_in`] asks for: to be looked into by a process that did not start this one (`kernel.yama.ptrace_scope`).
const PTRACER: u64 = libc::PR_SET_PTRACER as u64;

/// Lets the process `who` and its children take hold of this process, and of what it becomes by `exec`, though they did not start it.
#[allow(unsafe_code)]
pub fn let_in(who: u64) -> Result<()> {
    // SAFETY: it takes plain values.
    match unsafe { libc::prctl(libc::PR_SET_PTRACER, who, 0, 0, 0) } {
        0 => Ok(()),
        // A kernel without that rule knows nothing of it.
        _ => Some(Error::last_os_error())
            .filter(|e| e.raw_os_error() != Some(libc::EINVAL))
            .map_or(Ok(()), Err),
    }
}

/// Has the game `pid`, once it waits for a key, let `who` in.
pub fn lets_in(pid: i32, who: u64) -> Result<()> {
    let game = settled(pid)?;
    // It fails where there is no such rule.
    let _ = game.call(libc::SYS_prctl, [PTRACER, who, 0, 0]);
    game.go()
}

/// Stops `pid`, which waits for a key. Run on, it waits again.
fn hold(pid: i32) -> Result<Stopped> {
    let opts = libc::PTRACE_O_TRACEFORK | libc::PTRACE_O_TRACECLONE | libc::PTRACE_O_TRACESYSGOOD;
    pt(libc::PTRACE_SEIZE, pid, 0, opts as usize)?;
    pt(libc::PTRACE_INTERRUPT, pid, 0, 0)?;
    // A signal may stop it first, as when its terminal's size has just changed. That goes on to the game, and its own stop follows.
    let mut st = stopped(pid)?;
    while st >> 16 != libc::PTRACE_EVENT_STOP {
        pt(libc::PTRACE_CONT, pid, 0, libc::WSTOPSIG(st) as usize)?;
        st = stopped(pid)?;
    }
    // The wait starts over in the parent and in each child, as after any interrupted call. A call that was answered must not run again:
    // a game that starts reads its own files too. A game stopped again before it ran on from the last fork is about to wait already. One
    // at work may have such a number there too.
    let waits = |at: &Regs| {
        let (nr, [first, ..]) = machine::asks(at);
        let mut code = [0; CALL.len()];
        WAITS.iter().any(|w| *w as u64 == nr)
            && (nr != libc::SYS_read as u64 || first == 0)
            && mem(pid, machine::place(at), &mut code, false).is_ok()
            && code == CALL
    };
    let was = regs(pid)?;
    let Some(at) = machine::starts_over(was).filter(waits) else {
        pt(libc::PTRACE_DETACH, pid, 0, 0)?;
        return Err(Error::other(format!(
            "the game is not at a key wait: it is at {:x}",
            machine::place(&was)
        )));
    };
    Ok(Stopped { pid, at, stub: None })
}

/// How many games in a row are made one of another before the next has its memory renewed, of which copies are made. That takes as long as
/// some ten copies more, and what is kept of the games in between shares no memory with later ones.
const LINE: u32 = 16;

/// Forks `game`, blocked in its wait for a key, a child for each of `owns`; every one waits for a key as it does.
pub fn fork(game: &mut Made, from: &Path, owns: &[Own]) -> Result<Vec<Made>> {
    let parent = Stopped {
        stub: game.stub,
        ..hold(game.pid)?
    };
    if game.line >= LINE {
        if let Err(e) = parent.renews() {
            // Part of its memory may be lost.
            game.kill();
            return Err(e);
        }
        game.line = 0;
    }
    let made = parent.fork(from, owns, libc::CLONE_PARENT);
    parent.go()?;
    let mut made = made?;
    made.iter_mut().for_each(|copy| copy.line = game.line + 1);
    Ok(made)
}

/// Has the game `pid`, which waits for a key, play in the folder `dir` from now on.
pub fn goes_to(pid: i32, dir: &Path) -> Result<()> {
    use std::os::unix::ffi::OsStrExt;
    let game = settled(pid)?;
    let mut path = dir.as_os_str().as_bytes().to_vec();
    path.push(0);
    let at = (machine::stack(&game.at) - 1024 - path.len() as u64) & !15;
    let mut kept = vec![0; path.len()];
    let goes = || {
        mem(pid, at, &mut kept, false)?;
        mem(pid, at, &mut path, true)?;
        let went = game.call(libc::SYS_chdir, [at, 0, 0, 0]);
        mem(pid, at, &mut kept, true)?;
        went.map(drop)
    };
    let went = { goes }();
    game.go()?;
    went
}

impl Stopped {
    /// A child for each of `owns`, whose parent is this game's own with `CLONE_PARENT` among the `flags`.
    fn fork(&self, from: &Path, owns: &[Own], flags: i32) -> Result<Vec<Made>> {
        use std::os::unix::ffi::OsStrExt;
        let at = self.at;
        let held = held(self.pid)?;
        // The child's lowest free descriptor, which each open of the setup takes and gives back.
        let open = |fd: &i32| {
            Path::new(&format!("/proc/{}/fd/{fd}", self.pid))
                .symlink_metadata()
                .is_ok()
        };
        let free = (GIVEN..).find(|fd| !open(fd)).unwrap_or(GIVEN) as u64;
        let mut out = Vec::new();
        for own in owns {
            let (_, child) = self.call(libc::SYS_clone, [(flags | libc::SIGCHLD) as u64, 0, 0, 0])?;
            let mut made = Made::new(child);
            stopped(child)?;
            let mut copy = Stopped {
                pid: child,
                at,
                stub: self.stub,
            };
            let stub = copy.stub.map_or_else(|| copy.lays_stub(), Ok)?;
            made.stub = Some(stub);
            // The setup's system calls as a table below the stack, which the stub runs in one go; the stack is put back after. The game's
            // own code is not written to: each copy would have to be given all of it that was ever run.
            let cwd = libc::AT_FDCWD as u64;
            let mut paths: Vec<u8> = Vec::new();
            let mut path = |p: &Path| {
                let at = paths.len() as u64;
                paths.extend_from_slice(p.as_os_str().as_bytes());
                paths.push(0);
                at
            };
            const PATH: u64 = 1 << 40; // marks a path's offset until the table's own size is known
            let mut calls: Vec<[u64; 6]> = Vec::new();
            let mut call = |nr: c_long, a: [u64; 4]| calls.push([nr as u64, a[0], a[1], a[2], a[3], 0]);
            call(libc::SYS_setsid, [0; 4]);
            // Whoever may hold this game may hold its copies too.
            call(libc::SYS_prctl, [PTRACER, std::process::id().into(), 0, 0]);
            let mut gives = |file: &Path, flags: i32, fds: &[u64]| {
                call(libc::SYS_openat, [cwd, PATH + path(file), flags as u64, 0]);
                for fd in fds {
                    call(libc::SYS_dup3, [free, *fd, 0, 0]);
                }
                call(libc::SYS_close, [free, 0, 0, 0]);
            };
            gives(&own.keys, libc::O_RDONLY, &[0]);
            gives(&own.screen, libc::O_WRONLY, &[1, 2]);
            call(libc::SYS_chdir, [PATH + path(own.dir), 0, 0, 0]);
            for h in &held {
                // An open file is shared across a fork, its offset with it: each child opens its own.
                let p = Path::new(std::ffi::OsStr::from_bytes(h.path.as_bytes()));
                let p = p.strip_prefix(from).map_or(p.to_owned(), |rest| own.dir.join(rest));
                let flags = h.flags & !(libc::O_CREAT | libc::O_TRUNC | libc::O_EXCL);
                call(libc::SYS_openat, [cwd, PATH + path(&p), flags as u64, 0]);
                call(libc::SYS_lseek, [free, h.pos, 0, 0]);
                call(libc::SYS_dup3, [free, h.fd as u64, (flags & libc::O_CLOEXEC) as u64, 0]);
                call(libc::SYS_close, [free, 0, 0, 0]);
            }
            let table = calls.len() * 48;
            let size = table + paths.len();
            let scratch = (machine::stack(&at) - 1024 - size as u64) & !15;
            let mut data: Vec<u8> = Vec::with_capacity(size);
            for c in &calls {
                for v in c {
                    let v = if (PATH..2 * PATH).contains(v) {
                        scratch + table as u64 + v - PATH
                    } else {
                        *v
                    };
                    data.extend_from_slice(&v.to_le_bytes());
                }
            }
            data.extend_from_slice(&paths);
            let mut kept = vec![0u8; size];
            mem(child, scratch, &mut kept, false)?;
            mem(child, scratch, &mut data, true)?;
            set(child, &machine::runs(&at, stub, scratch, calls.len() as u64))?;
            pt(libc::PTRACE_CONT, child, 0, 0)?;
            let st = stopped(child)?;
            if libc::WSTOPSIG(st) != libc::SIGTRAP {
                return Err(Error::other(format!("the child's setup stopped by {st:x}")));
            }
            mem(child, scratch, &mut data, false)?;
            for (i, c) in calls.iter().enumerate() {
                let got = i64::from_le_bytes(data[i * 48 + 40..i * 48 + 48].try_into().unwrap_or_default());
                let fails = got < 0 && c[0] != libc::SYS_prctl as u64;
                if fails || c[0] == libc::SYS_openat as u64 && got as u64 != free {
                    return Err(Error::other(format!(
                        "the child's setup call {i} ({}) answered {got}",
                        c[0]
                    )));
                }
            }
            mem(child, scratch, &mut kept, true)?;
            copy.go()?;
            out.push(made);
        }
        Ok(out)
    }
}

/// A range of a process's memory of its own that it writes, whether it is its heap, and what it is named.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Range {
    from: u64,
    to: u64,
    heap: bool,
    stack: bool,
    /// Whether no file is behind it.
    bare: bool,
}

/// The ranges of `pid` that it writes and shares with nobody.
fn ranges(pid: i32) -> Result<Vec<Range>> {
    let maps = std::fs::read_to_string(format!("/proc/{pid}/maps"))?;
    let range = |line: &str| {
        let mut words = line.split_ascii_whitespace();
        let (from, to) = words.next()?.split_once('-')?;
        let way = words.next()?;
        let name = words.nth(3).unwrap_or_default();
        let hex = |s| u64::from_str_radix(s, 16).ok();
        (way.starts_with("rw") && way.ends_with('p')).then_some(Range {
            from: hex(from)?,
            to: hex(to)?,
            heap: name == "[heap]",
            stack: name == "[stack]",
            bare: name.is_empty(),
        })
    };
    Ok(maps.lines().filter_map(range).collect())
}

/// A part of a process's memory with pages of its own, and how it may use it.
struct Part {
    from: u64,
    to: u64,
    way: u64,
    stack: bool,
}

/// The parts of `pid`'s memory that hold pages of its own, those of the heap in one.
fn parts(pid: i32) -> Result<Vec<Part>> {
    let smaps = std::fs::read_to_string(format!("/proc/{pid}/smaps"))?;
    let hex = |s| u64::from_str_radix(s, 16).ok();
    let mut parts: Vec<Part> = Vec::new();
    let mut last = None;
    for line in smaps.lines() {
        let mut words = line.split_ascii_whitespace();
        let Some(first) = words.next() else { continue };
        if first == "Anonymous:" {
            let Some((part, heap)) = last.take().filter(|_| words.next() != Some("0")) else {
                continue;
            };
            let part: Part = part;
            match parts.last_mut().filter(|before| heap && before.to == part.from) {
                Some(before) => before.to = part.to,
                None => parts.push(part),
            }
        } else if let Some((from, to)) = first.split_once('-')
            && let (Some(from), Some(to), Some(way)) = (hex(from), hex(to), words.next())
        {
            let may = |what: char, flag: i32| if way.contains(what) { flag as u64 } else { 0 };
            let name = words.nth(3).unwrap_or_default();
            let part = Part {
                from,
                to,
                way: may('r', libc::PROT_READ) | may('w', libc::PROT_WRITE) | may('x', libc::PROT_EXEC),
                stack: name == "[stack]",
            };
            last = way.ends_with('p').then_some((part, name == "[heap]"));
        }
    }
    Ok(parts)
}

/// Writes whole pages into the memory of `to`, each only where it differs from what is there.
fn carry(new: &[u8], to: i32, at: u64) -> Result<()> {
    let mut old = vec![0; new.len()];
    mem(to, at, &mut old, false)?;
    for (i, page) in new.chunks(PAGE).enumerate() {
        let from = i * PAGE;
        if *page != old[from..from + PAGE] {
            mem(to, at + from as u64, &mut page.to_vec(), true)?;
        }
    }
    Ok(())
}

/// Where a stopped process and the kernel share what processor it runs on (`rseq(2)`), which glibc sets up as a program starts, how
/// long that is, and what it is signed with: nothing where it has none.
fn shared(pid: i32) -> (u64, usize, u32) {
    /// `PTRACE_GET_RSEQ_CONFIGURATION`, whose answer is a pointer, the size, a signature, flags and four bytes of nothing.
    const RSEQ: Asks = 0x420f;
    let mut own = [0u32; 6];
    match pt(RSEQ, pid, size_of_val(&own), own.as_mut_ptr() as usize) {
        Ok(_) => (u64::from(own[0]) | u64::from(own[1]) << 32, own[2] as usize, own[3]),
        Err(_) => (0, 0, 0),
    }
}

/// The state of a stopped process's floating point and vector registers.
fn vectors(pid: i32, write: Option<&mut Vec<u8>>) -> Result<Vec<u8>> {
    let way = if write.is_some() {
        libc::PTRACE_SETREGSET
    } else {
        libc::PTRACE_GETREGSET
    };
    let mut own = vec![0u8; 1 << 14];
    let buf = write.unwrap_or(&mut own);
    let len = registers(way, pid, VECTORS, buf.as_mut_ptr().cast(), buf.len())?;
    Ok(buf[..len].to_vec())
}

/// A copy's process, which ends with this: also where making it, or another of its set, failed halfway.
pub struct Made {
    pub pid: i32,
    file: Option<OwnedFd>,
    /// See [`Stopped`].
    stub: Option<u64>,
    /// How many games in a row were made one of another since one had its memory renewed, down to this.
    line: u32,
}

impl Made {
    /// The process `pid`, which cannot have ended yet.
    fn new(pid: i32) -> Made {
        // SAFETY: the calls take plain values, and the descriptor is nobody else's. Linux has it since 5.3.
        unsafe {
            let fd = libc::syscall(libc::SYS_pidfd_open, pid, 0) as i32;
            Made {
                pid,
                file: (fd >= 0).then(|| OwnedFd::from_raw_fd(fd)),
                stub: None,
                line: 0,
            }
        }
    }

    fn kill(&self) {
        // SAFETY: the calls take plain values.
        unsafe {
            // By its number another might be meant, which has got it since this one ended.
            let none = std::ptr::null::<libc::siginfo_t>();
            match &self.file {
                Some(fd) => libc::syscall(libc::SYS_pidfd_send_signal, fd.as_raw_fd(), libc::SIGKILL, none, 0),
                None => libc::kill(self.pid, libc::SIGKILL).into(),
            };
        }
    }
}

impl Made {
    /// Ends it, and waits till it has.
    pub fn ends(&mut self) {
        self.kill();
        let mut status = 0;
        // One that is held tells of its stop first.
        // SAFETY: it takes plain values, and the status outlives it.
        while unsafe { libc::waitpid(self.pid, &mut status, libc::__WALL) } == self.pid && libc::WIFSTOPPED(status) {}
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        self.ends();
    }
}

/// Has Linux end the process `pid` before others where memory runs out: a player's own game is a little bigger than each of its copies,
/// and would go first.
pub fn goes_first(pid: i32) {
    // Without it the game is won all the same.
    let _ = std::fs::write(format!("/proc/{pid}/oom_score_adj"), "1000");
}

/// A game somebody else started, held still at its wait for a key as long as this lives. Only the thread that holds a process may ask
/// anything of it.
pub struct Origin {
    game: Option<Stopped>,
}

impl Origin {
    pub fn hold(pid: i32) -> Result<Origin> {
        Ok(Origin {
            game: Some(settled(pid)?),
        })
    }

    fn game(&self) -> &Stopped {
        self.game.as_ref().expect("it is held till it is dropped")
    }

    /// A copy of the game, which is a child of neither it nor its shell: copies end by the thousand, and neither would ever know them.
    pub fn copy(&self, from: &Path, own: &Own) -> Result<Made> {
        let made = self.game().fork(
            from,
            &[Own {
                keys: own.keys.clone(),
                screen: own.screen.clone(),
                dir: own.dir,
            }],
            0,
        )?;
        let none = || Error::other("the game was not copied");
        let between = made.first().ok_or_else(none)?;
        let game = Stopped {
            stub: between.stub,
            ..settled(between.pid)?
        };
        let (between, copies) = (between.pid, game.fork(own.dir, std::slice::from_ref(own), 0));
        // The game made it, and would come upon its end where it waits for a child of its own, such as a shell.
        drop(made);
        let _ = self.game().call(libc::SYS_wait4, [between as u64, 0, 0, 0]);
        let made = copies?.pop().ok_or_else(none)?;
        // All later ones are made of this one, and take that from it.
        goes_first(made.pid);
        Ok(made)
    }

    /// Makes the held game what `copy`, made of it, is now, hands it `keys`, as if they had been typed at it, and lets it play on in its
    /// own terminal. Where that fails it is held as before.
    pub fn becomes(&mut self, copy: i32, keys: &[u8]) -> Result<()> {
        let at = self.takes(copy, keys)?;
        self.game.take().map_or(Ok(()), |game| Stopped { at, ..game }.go())
    }

    /// Gives the held game the memory of `copy`, with `keys` in it, and how far it has read in its files: the registers it is to run on
    /// from. All of the copy is read before anything of the game's own is changed: Linux ends a copy first where memory runs out. The
    /// error `InvalidData` is of a game that was changed in part.
    fn takes(&self, copy: i32, keys: &[u8]) -> Result<Regs> {
        let winner = settled(copy)?;
        let at = typed(copy, winner.at, keys)?;
        let game = self.game();
        let pid = game.pid;
        let (new, old) = (ranges(copy)?, ranges(pid)?);
        let read = |r: &Range| {
            let mut bytes = vec![0; (r.to - r.from) as usize];
            mem(copy, r.from, &mut bytes, false).map(|()| bytes)
        };
        let mut memory = new.iter().map(read).collect::<Result<Vec<_>>>()?;
        let (mut vector, files) = (vectors(copy, None)?, held(copy)?);
        // Whether it still lives matters no more.
        let _ = winner.go();
        // A copy's heap is in parts: what it grew by since it was forked is a range of its own.
        let heap = |of: &[Range]| of.iter().filter(|r| r.heap).map(|r| r.to).max();
        if let (Some(new), true) = (heap(&new), heap(&new) != heap(&old)) {
            let (end, _) = game.call(libc::SYS_brk, [new, 0, 0, 0])?;
            if end != new {
                return Err(Error::other("the game's heap does not grow"));
            }
        }
        // What malloc mapped apart from the heap since, or let go of.
        let within = |r: &Range, of: &[Range]| {
            // Parts that lie side by side in one may be one in the other. Linux tells of them in their order.
            let end = of
                .iter()
                .fold(r.from, |end, o| if o.from <= end { end.max(o.to) } else { end });
            r.to <= end
        };
        for more in new.iter().filter(|r| r.bare && !within(r, &old)) {
            // The parts it has are written over below.
            let flags = (libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_FIXED) as u64;
            let way = (libc::PROT_READ | libc::PROT_WRITE) as u64;
            game.map([more.from, more.to - more.from, way, flags])?;
        }
        // Newer kernels end a process that says there that it runs on another processor than it does, as its copy did.
        let (own, len, _) = shared(pid);
        let there = new.iter().zip(&mut memory);
        if let Some((range, bytes)) = there.into_iter().find(|(r, _)| (r.from..r.to).contains(&own)) {
            let from = (own - range.from) as usize;
            mem(pid, own, &mut bytes[from..from + len], false)?;
        }
        let had = ranges(pid)?;
        let mut write = || {
            for (range, bytes) in new.iter().zip(&memory) {
                // The kernel grows a stack as it is touched, and a debugger's write does not touch it so.
                let from = had
                    .iter()
                    .find(|r| r.stack && range.stack)
                    .map_or(range.from, |r| r.from.max(range.from));
                carry(&bytes[(from - range.from) as usize..], pid, from)?;
            }
            vectors(pid, Some(&mut vector))
        };
        write().map_err(|e: Error| Error::new(ErrorKind::InvalidData, e))?;
        for file in files {
            // One it has not open is one the game opens anew each time.
            let _ = game.call(libc::SYS_lseek, [file.fd as u64, file.pos, 0, 0]);
        }
        for gone in old
            .iter()
            .filter(|r| r.bare && !new.iter().any(|n| n.from < r.to && r.from < n.to))
        {
            let _ = game.call(libc::SYS_munmap, [gone.from, gone.to - gone.from, 0, 0]);
        }
        Ok(at)
    }

    /// Lets the game play on in its own terminal, with `keys` as if they had been typed at it.
    pub fn leaves(mut self, keys: &[u8]) -> Result<()> {
        let Some(game) = &self.game else { return Ok(()) };
        // What its copies sent it goes with that.
        game.call(libc::SYS_getpid, [0; 4])?;
        let at = typed(game.pid, game.at, keys)?;
        self.game.take().map_or(Ok(()), |game| Stopped { at, ..game }.go())
    }

    /// Has the game take `keys` as if they had been typed at it, and holds it again where it waits for the next.
    pub fn types(self, keys: &[u8]) -> Result<Origin> {
        let pid = self.game().pid;
        self.leaves(keys)?;
        Origin::hold(pid)
    }
}

/// The registers `pid` runs on from as if the read it waits in at `at` had just answered with `keys`.
fn typed(pid: i32, at: Regs, keys: &[u8]) -> Result<Regs> {
    if keys.is_empty() {
        return Ok(at);
    }
    let (nr, [_, to, room]) = machine::asks(&at);
    if nr != libc::SYS_read as u64 || keys.len() as u64 > room {
        return Err(Error::other("the game takes no keys this way"));
    }
    mem(pid, to, &mut keys.to_vec(), true)?;
    Ok(machine::answered(&at, keys.len() as u64))
}

impl Drop for Origin {
    fn drop(&mut self) {
        if let Some(game) = self.game.take() {
            let _ = game.call(libc::SYS_getpid, [0; 4]);
            let _ = game.go();
        }
    }
}

/// Stops a game that has just run on, once it waits for a key again.
fn settled(pid: i32) -> Result<Stopped> {
    let mut tries = 0;
    loop {
        match hold(pid) {
            Err(e) if tries < 1000 && e.raw_os_error().is_none() => {
                tries += 1;
                // At first it is a matter of microseconds, and a game that was suspended draws itself anew.
                std::thread::sleep(std::time::Duration::from_micros(if tries < 200 { 200 } else { 2000 }));
                tracing::debug!(%e, "a game is not at its wait yet");
            }
            done => return done,
        }
    }
}
