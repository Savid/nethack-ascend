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
