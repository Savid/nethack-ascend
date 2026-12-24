//! A NetHack in this process's own terminal: one it starts, or one that the shell it took the place of had started. Linux lets a process
//! look into its children without asking for more, so nobody needs any rights of root's here.

use std::io::{Error, ErrorKind, Result, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;

use crate::attach::{begun, erase, fits, parent, processes};
use crate::ptrace;

/// Has the terminal's keys and its Ctrl-C go to the processes of `group`.
#[allow(unsafe_code)]
fn front(group: i32) {
    // SAFETY: the calls take plain values and a name that lasts. Who is not in front may only change that with SIGTTOU ignored.
    unsafe {
        let was = libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        let tty = libc::open(c"/dev/tty".as_ptr(), libc::O_RDWR | libc::O_CLOEXEC);
        libc::tcsetpgrp(tty, group);
        libc::close(tty);
        libc::signal(libc::SIGTTOU, was);
    }
}

/// Takes the terminal's Ctrl-C from the game, which is held, for whoever plays on.
pub fn take_front() {
    // SAFETY: it takes nothing and cannot fail.
    #[allow(unsafe_code)]
    front(unsafe { libc::getpgrp() });
}

/// Drops what was typed while nobody read it: the shell would take it for commands.
#[allow(unsafe_code)]
fn forget_keys() {
    // SAFETY: the call takes plain values.
    unsafe { libc::tcflush(0, libc::TCIFLUSH) };
}

/// Whether this process has a terminal of its own that a game fits in.
pub fn room() -> Result<()> {
    std::fs::File::open(TTY).map_err(|e| Error::new(e.kind(), "NetHack is played in a terminal, and here is none"))?;
    fits(Path::new(TTY)).map(drop)
}

/// Becomes the game `command` starts, which any process of its player's may take over later. Comes back only when it cannot.
pub fn open(command: &[String]) -> Error {
    match ptrace::let_in(ptrace::ANYONE).map(|()| Command::new(&command[0]).args(&command[1..]).exec()) {
        Ok(e) | Err(e) => failed(&command[0], &e),
    }
}

fn failed(name: &str, e: &Error) -> Error {
    Error::new(e.kind(), format!("{name} does not start: {e}"))
}

/// A game that is a child of this process, in a group of its own.
pub struct Child {
    pid: i32,
    /// Whether it was a job of the shell that this process was.
    adopted: bool,
    /// How the terminal was set before it.
    was: libc::termios,
}

impl Child {
    /// Starts `game` in this terminal.
    #[allow(unsafe_code)]
    pub fn start(mut game: Command) -> Result<Child> {
        room()?;
        let was = settings();
        let me = std::process::id();
        game.process_group(0);
        // SAFETY: between the fork and the exec only system calls are made.
        unsafe {
            game.pre_exec(move || {
                front(libc::getpid());
                ptrace::let_in(me.into())
            });
        }
        let name = game.get_program().to_string_lossy().into_owned();
        let game = game.spawn().map_err(|e| failed(&name, &e))?;
        Ok(Child {
            pid: game.id() as i32,
            adopted: false,
            was,
        })
    }

    /// The game `pid`, where this process took the place of the shell that started it.
    pub fn adopt(pid: i32) -> Option<Child> {
        (parent(pid) == Some(std::process::id() as i32)).then(|| Child {
            pid,
            adopted: true,
            was: settings(),
        })
    }

    /// Lets the game begin, has another process of this program win it with `options`, and stays until it is left: by the player, or
    /// with `finish` by itself, whether it was won or not.
    pub fn play(self, options: &[String], finish: bool) -> Result<()> {
        let deaf = [libc::SIGINT, libc::SIGQUIT, libc::SIGTSTP];
        deaf.iter().for_each(|s| handle(*s, libc::SIG_IGN));
        self.resume();
        if self.adopted {
            ptrace::lets_in(self.pid, std::process::id().into())?;
        }
        fits(Path::new(TTY))?;
        let (mut told, mut kept_out) = (Vec::new(), None);
        let ended = loop {
            if let Some(status) = self.waited(libc::WNOHANG)? {
                if let Some(e) = kept_out {
                    told = format!("ascend: the game keeps others out ({e}), so nobody helped you\n").into();
                }
                break status;
            }
            match self.game(&mut kept_out) {
                Some(game) => {
                    let won;
                    (told, won) = win(game, options)?;
                    if !won && finish {
                        self.quit(game)?;
                        std::io::stderr().write_all(&told)?;
                        return Err(Error::other("that game is gone. Call it again for another"));
                    }
                    self.resume();
                    break self.ended()?;
                }
                None => std::thread::sleep(POLL),
            }
        };
        take_front();
        if finish {
            forget_keys();
        }
        std::io::stderr().write_all(&told)?;
        if self.adopted {
            // The terminal is left with the shell it had.
            deaf.iter().for_each(|s| handle(*s, libc::SIG_DFL));
            let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
            return Err(Command::new(shell).exec());
        }
        if told.is_empty() && !ended.success() {
            return Err(Error::other(format!("the game ended: {ended}")));
        }
        Ok(())
    }

    /// Ends the game, whose process is `game`, where it stands, with nothing saved, and leaves the terminal as it was before.
    #[allow(unsafe_code)]
    fn quit(&self, game: i32) -> Result<()> {
        let play = std::fs::read_link(format!("/proc/{game}/cwd"));
        // SAFETY: the calls take plain values. Its wrapper, if it has one, is in its group.
        unsafe { libc::kill(-libc::getpgid(self.pid), libc::SIGKILL) };
        self.waited(0)?;
        // One that has ended by itself has no folder any more, and the next game removes what it left.
        let _ = play.and_then(|play| erase(&play, |pid| pid == game));
        take_front();
        // SAFETY: the settings are those the terminal had.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.was) };
        forget_keys();
        // Its own screen, colors and hidden cursor go with it.
        let mut out = std::io::stdout();
        out.write_all(b"\x1b[H\x1b[2J\x1b[?1049l\x1b[0m\x1b[?25h")?;
        out.flush()
    }

    /// The game's process, whatever its name is, once it has begun. That may be one that its wrapper started, and so may others that
    /// may not be looked into, which `kept_out` tells of.
    fn game(&self, kept_out: &mut Option<Error>) -> Option<i32> {
        let mut own = processes().filter(|pid| self.leads_to(*pid));
        own.find(|pid| {
            begun(*pid).unwrap_or_else(|e| {
                // Any other has ended since, or has yet to begin.
                if e.kind() == ErrorKind::PermissionDenied {
                    *kept_out = Some(e);
                }
                false
            })
        })
    }

    /// Whether `pid` is the game, or one its wrapper started.
    fn leads_to(&self, pid: i32) -> bool {
        std::iter::successors(Some(pid), |p| parent(*p).filter(|p| *p > 1)).any(|p| p == self.pid)
    }

    /// Gives the game the terminal, and lets it go on where it was stopped.
    #[allow(unsafe_code)]
    fn resume(&self) {
        // SAFETY: the calls take plain values.
        let group = unsafe { libc::getpgid(self.pid) };
        if group > 1 {
            front(group);
            // SAFETY: as above.
            unsafe { libc::kill(-group, libc::SIGCONT) };
        }
    }

    #[allow(unsafe_code)]
    fn waited(&self, flags: i32) -> Result<Option<ExitStatus>> {
        let mut status = 0;
        // SAFETY: the status outlives the call that fills it.
        match unsafe { libc::waitpid(self.pid, &mut status, flags) } {
            0 => Ok(None),
            n if n > 0 => Ok(Some(ExitStatus::from_raw(status))),
            _ => Err(Error::last_os_error()),
        }
    }

    /// Waits for the game's end. One that is suspended suspends this process too, where there is a shell to come back to.
    fn ended(&self) -> Result<ExitStatus> {
        loop {
            let Some(status) = self.waited(libc::WUNTRACED)? else {
                continue;
            };
            if status.stopped_signal().is_none() {
                return Ok(status);
            }
            if !self.adopted {
                take_front();
                stop();
            }
            self.resume();
        }
    }
}

/// This process's own terminal.
const TTY: &str = "/dev/tty";
const POLL: Duration = Duration::from_millis(100);

/// How this process's terminal is set.
#[allow(unsafe_code)]
fn settings() -> libc::termios {
    // SAFETY: the settings are a plain struct that the call fills, and all of it zero where there is no terminal.
    unsafe {
        let mut term = std::mem::zeroed();
        libc::tcgetattr(0, &mut term);
        term
    }
}

#[allow(unsafe_code)]
fn handle(signal: i32, how: libc::sighandler_t) {
    // SAFETY: it is ignored or handled as by default: no function of ours runs.
    unsafe { libc::signal(signal, how) };
}

#[allow(unsafe_code)]
fn stop() {
    // SAFETY: it only stops this process until its shell lets it go on.
    unsafe { libc::raise(libc::SIGSTOP) };
}

/// Has another process of this program win the game. Gives back what it said, and whether it won. It ends by Ctrl-C, and the game goes
/// on from where it was.
fn win(game: i32, options: &[String]) -> Result<(Vec<u8>, bool)> {
    let mut winner = Command::new(std::env::current_exe()?);
    winner.args(options).args(["--front", "--attach", &game.to_string()]);
    // SAFETY: between the fork and the exec only a system call is made.
    #[allow(unsafe_code)]
    unsafe {
        winner.pre_exec(|| {
            handle(libc::SIGINT, libc::SIG_DFL);
            Ok(())
        });
    }
    let done = winner
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;
    let mut told = done.stdout;
    told.extend(done.stderr);
    // It may not have come to hear Ctrl-C itself.
    if done.status.signal() == Some(libc::SIGINT) {
        told.extend(b"ascend: stopped\n");
    }
    Ok((told, done.status.success()))
}
