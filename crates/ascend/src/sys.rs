//! The few system calls made here without the standard library.
#![allow(unsafe_code)]

use std::io::{Error, Result};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

use libc::c_int;

fn check(n: c_int) -> Result<c_int> {
    if n < 0 { Err(Error::last_os_error()) } else { Ok(n) }
}

fn owned(fd: c_int) -> Result<OwnedFd> {
    check(fd).map(|fd| unsafe { OwnedFd::from_raw_fd(fd) })
}

pub fn nonblocking(fd: RawFd) -> Result<()> {
    unsafe {
        let flags = check(libc::fcntl(fd, libc::F_GETFL))?;
        check(libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK)).map(drop)
    }
}

/// A pipe closed on exec, its read end nonblocking.
pub fn pipe() -> Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    #[cfg(target_os = "linux")]
    check(unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) })?;
    #[cfg(target_os = "macos")]
    unsafe {
        check(libc::pipe(fds.as_mut_ptr()))?;
        check(libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC))?;
        check(libc::fcntl(fds[1], libc::F_SETFD, libc::FD_CLOEXEC))?;
    }
    let (r, w) = (owned(fds[0])?, owned(fds[1])?);
    nonblocking(r.as_raw_fd())?;
    Ok((r, w))
}

pub fn read(fd: RawFd, buf: &mut [u8]) -> Result<usize> {
    let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 {
        Err(Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

#[cfg(target_os = "linux")]
pub fn write(fd: RawFd, buf: &[u8]) -> Result<usize> {
    let n = unsafe { libc::write(fd, buf.as_ptr().cast(), buf.len()) };
    if n < 0 {
        Err(Error::last_os_error())
    } else {
        Ok(n as usize)
    }
}

pub fn poll(fds: &mut [libc::pollfd], timeout: Option<std::time::Duration>) -> Result<usize> {
    #[cfg(target_os = "macos")]
    return {
        let ms = timeout.map_or(-1, |t| t.as_micros().div_ceil(1000) as c_int);
        check(unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, ms) }).map(|n| n as usize)
    };
    #[cfg(target_os = "linux")]
    poll_until(fds, timeout)
}

#[cfg(target_os = "linux")]
fn poll_until(fds: &mut [libc::pollfd], timeout: Option<std::time::Duration>) -> Result<usize> {
    let ts = timeout.map(|t| libc::timespec {
        tv_sec: t.as_secs() as _,
        tv_nsec: t.subsec_nanos() as _,
    });
    let ts = ts.as_ref().map_or(std::ptr::null(), |t| t as *const _);
    check(unsafe { libc::ppoll(fds.as_mut_ptr(), fds.len() as _, ts, std::ptr::null()) }).map(|n| n as usize)
}

/// Forgets the keys that were typed at a terminal and nobody has read.
pub fn forget_keys(tty: &impl AsRawFd) {
    unsafe { libc::tcflush(tty.as_raw_fd(), libc::TCIFLUSH) };
}

/// Has a terminal hand on each key at once and unseen, but for those that end or stop who reads it. Gives back how it was.
pub fn keys_raw(tty: RawFd) -> Result<libc::termios> {
    let mut was = unsafe { std::mem::zeroed() };
    check(unsafe { libc::tcgetattr(tty, &mut was) })?;
    let mut raw = was;
    raw.c_lflag &= !(libc::ICANON | libc::ECHO);
    keys_as(tty, &raw)?;
    Ok(was)
}

pub fn keys_as(tty: RawFd, how: &libc::termios) -> Result<()> {
    check(unsafe { libc::tcsetattr(tty, libc::TCSANOW, how) }).map(drop)
}

/// Whether a signal waits that would end this process, where those are held back.
pub fn told_to_end() -> bool {
    unsafe {
        let mut wait = std::mem::zeroed();
        libc::sigpending(&mut wait);
        [libc::SIGINT, libc::SIGTERM, libc::SIGHUP]
            .iter()
            .any(|s| libc::sigismember(&wait, *s) == 1)
    }
}

/// Has the thread that calls this run only on what cores the others leave.
pub fn come_last() {
    #[cfg(target_os = "linux")]
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 19)
    };
    // There that would be for all threads.
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0)
    };
}

pub fn give_way() {
    unsafe { libc::sched_yield() };
}

/// Keeps this thread on the core it is on for as long as this lives. A game and who plays it take turns: on one core each goes on where
/// the other waits, while another core has to be woken for every key, which in a virtual machine takes longer than most turns.
#[cfg(target_os = "linux")]
pub struct Stays {
    cores: Option<libc::cpu_set_t>,
    pub core: usize,
}

#[cfg(target_os = "linux")]
impl Stays {
    pub fn here() -> Stays {
        let (cores, core) = unsafe {
            let mut cores: libc::cpu_set_t = std::mem::zeroed();
            let had = libc::sched_getaffinity(0, size_of_val(&cores), &mut cores) == 0;
            // One that is woken by what the game draws lets it play on to its wait.
            libc::sched_setscheduler(0, libc::SCHED_BATCH, &std::mem::zeroed());
            (had.then_some(cores), libc::sched_getcpu().max(0) as usize)
        };
        let stays = Stays { cores, core };
        if cores.is_some() {
            stays.brings(0);
        }
        stays
    }

    /// Has the process `pid`, or this thread if 0, run on that core alone. Without it all is played too, but slower.
    pub fn brings(&self, pid: i32) {
        unsafe {
            let mut cores: libc::cpu_set_t = std::mem::zeroed();
            if self.core < libc::CPU_SETSIZE as usize {
                libc::CPU_SET(self.core, &mut cores);
                libc::sched_setaffinity(pid, size_of_val(&cores), &cores);
            }
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for Stays {
    fn drop(&mut self) {
        if let Some(cores) = &self.cores {
            unsafe { libc::sched_setaffinity(0, size_of_val(cores), cores) };
        }
    }
}
