//! A NetHack in this process's own terminal: one it starts, or one that the shell it took the place of had started. Linux lets a process
//! look into its children without asking for more, so nobody needs any rights of root's here.

use std::io::{Error, ErrorKind, IsTerminal, Result, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::attach::{begun, erase, fits, parent, processes};
use crate::game::Games;
use crate::{ptrace, sys, watch};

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
    /// Starts `game` in this terminal. Where this process is killed the game ends by the signal `end`, for the shell has the terminal then.
    #[allow(unsafe_code)]
    pub fn start(mut game: Command, end: i32) -> Result<Child> {
        room()?;
        let was = settings();
        let me = std::process::id();
        game.process_group(0);
        // SAFETY: between the fork and the exec only system calls are made.
        unsafe {
            game.pre_exec(move || {
                front(libc::getpid());
                libc::prctl(libc::PR_SET_PDEATHSIG, end);
                ptrace::let_in(me.into())
            });
        }
        let name = game.get_program().to_string_lossy().into_owned();
        let game = game.spawn().map_err(|e| failed(&name, &e))?;
        let pid = game.id() as i32;
        heed(pid);
        Ok(Child {
            pid,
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
    /// with `finish` by itself once it is won. One that ascend itself keeps, which `keeps` says, ends if it is not won too.
    pub fn play(self, options: &[String], finish: bool, keeps: bool) -> Result<()> {
        let deaf = [libc::SIGINT, libc::SIGQUIT, libc::SIGTSTP];
        deaf.iter().for_each(|s| handle(*s, libc::SIG_IGN));
        self.resume();
        if self.adopted {
            heed(self.pid);
            ptrace::lets_in(self.pid, std::process::id().into())?;
        }
        fits(Path::new(TTY))?;
        let (mut told, mut log, mut kept_out) = (Vec::new(), None, None);
        let ended = loop {
            if let Some(status) = self.waited(libc::WNOHANG)? {
                if let Some(e) = kept_out {
                    told = format!("ascend: the game keeps others out ({e}), so nobody helped you\n").into();
                }
                break status;
            }
            match self.game(&mut kept_out) {
                Some(game) => {
                    log = Log::of(game).ok();
                    let won;
                    (told, won) = win(game, options)?;
                    if !won && keeps {
                        self.quit(game)?;
                        std::io::stderr().write_all(&told)?;
                        return Err(Error::other("that game is gone. Call it again for another"));
                    }
                    // What ended the winner was meant for the game too, which was not in front.
                    let told = TOLD.load(Relaxed);
                    self.resume();
                    if told {
                        hang_up(self.pid);
                    }
                    break self.ended()?;
                }
                None => std::thread::sleep(POLL),
            }
        };
        if TOLD.load(Relaxed) || ended.signal().is_some() {
            // It had no time to tidy up.
            self.tidy()?;
        }
        take_front();
        if finish {
            sys::forget_keys(&std::io::stdin());
        }
        std::io::stderr().write_all(&told)?;
        if let Some(said) = log.and_then(|log| log.said()) {
            let _ = writeln!(std::io::stderr(), "{said}");
        }
        if self.adopted {
            // The terminal is left with the shell it had.
            deaf.iter().for_each(|s| handle(*s, libc::SIG_DFL));
            ends(libc::SIG_UNBLOCK);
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
        self.tidy()
    }

    /// Leaves the terminal as it was before the game.
    #[allow(unsafe_code)]
    fn tidy(&self) -> Result<()> {
        take_front();
        // SAFETY: the settings are those the terminal had.
        unsafe { libc::tcsetattr(0, libc::TCSANOW, &self.was) };
        sys::forget_keys(&std::io::stdin());
        watch::give_back(Path::new(TTY), LEAVES)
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

/// What NetHack itself writes down of each game that ends, a line each, in its `xlogfile`.
struct Log {
    at: PathBuf,
    /// How long it was before the game's own end.
    was: usize,
}

impl Log {
    fn of(game: i32) -> Result<Log> {
        let at = std::fs::read_link(format!("/proc/{game}/cwd"))?.join("xlogfile");
        let was = std::fs::read(&at)?.len();
        Ok(Log { at, was })
    }

    /// What it says of the game, in its own words.
    fn said(&self) -> Option<String> {
        let all = String::from_utf8(std::fs::read(&self.at).ok()?).ok()?;
        // The game wrote it as it ended. Others may have ended in other terminals before.
        let line = all.get(self.was..)?.lines().next_back()?;
        let fields = || line.split('\t').filter_map(|field| field.split_once('='));
        let told = ["death", "points", "turns", "wish_cnt"];
        let told = told.iter().filter_map(|name| fields().find(|(key, _)| key == name));
        let told: Vec<String> = told.map(|(key, value)| format!("{key}={value}")).collect();
        Some(format!("NetHack's own log: {}", told.join(" ")))
    }
}

/// Ends the game's own screen, its colors and its hidden cursor.
pub const LEAVES: &str = "\x1b[H\x1b[2J\x1b[?1049l\x1b[0m\x1b[?25h";
/// This process's own terminal.
pub const TTY: &str = "/dev/tty";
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

/// The process that wins the game, while there is one.
static WINNER: AtomicI32 = AtomicI32::new(0);

/// Whether this process was told to end.
static TOLD: AtomicBool = AtomicBool::new(false);

/// Blocks the signals that end a process, by a closed terminal or because it is told to, or no longer does. Gives them back.
#[allow(unsafe_code)]
fn ends(how: i32) -> libc::sigset_t {
    // SAFETY: the set is a plain struct that the first call fills.
    unsafe {
        let mut ends = std::mem::zeroed();
        libc::sigemptyset(&mut ends);
        libc::sigaddset(&mut ends, libc::SIGTERM);
        libc::sigaddset(&mut ends, libc::SIGHUP);
        libc::pthread_sigmask(how, &ends, std::ptr::null_mut());
        ends
    }
}

/// Whether the game was told that its player is gone.
static HUNG_UP: AtomicBool = AtomicBool::new(false);

/// Tells the game `child` that its player is gone, on which it saves and ends. Told a second time it would begin to save within its save,
/// and never end.
fn hang_up(child: i32) {
    // SAFETY: the calls take plain values.
    #[allow(unsafe_code)]
    unsafe {
        let group = libc::getpgid(child);
        if group > 1 && !HUNG_UP.swap(true, Relaxed) {
            libc::kill(-group, libc::SIGHUP);
        }
    }
}

/// From now on passes what would end this process on to who plays, the winner or else the game `child`. This process ends after them, as
/// it always does, and leaves the terminal as it was.
fn heed(child: i32) {
    let ends = ends(libc::SIG_BLOCK);
    std::thread::spawn(move || {
        for time in 1.. {
            let mut signal = 0;
            // SAFETY: the calls take plain values, and the signal outlives the call that fills it.
            #[allow(unsafe_code)]
            unsafe {
                libc::sigwait(&ends, &mut signal);
                TOLD.store(true, Relaxed);
                match WINNER.load(Relaxed) {
                    // In the player's hands it sees by itself that its terminal is closed, and Linux may tell it too. A save takes no
                    // time to speak of: a game that is still there has seen nothing.
                    0 if signal == libc::SIGHUP => {
                        let since = Instant::now();
                        while since.elapsed() < Duration::from_secs(5) && libc::getpgid(child) >= 0 {
                            std::thread::sleep(POLL);
                        }
                        hang_up(child);
                    }
                    0 => hang_up(child),
                    winner => drop(libc::kill(winner, libc::SIGINT)),
                }
                // Told twice, it waits for nobody but the game: a terminal that takes nothing more holds it for good.
                if time > 1 && WINNER.load(Relaxed) == 0 && libc::getpgid(child) < 0 {
                    std::process::exit(128 + signal);
                }
            }
        }
    });
}

/// Holds back what would end this process, or no longer does, and then lets come what came.
#[allow(unsafe_code)]
pub fn hold(how: i32) {
    ends(how);
    // SAFETY: the set is a plain struct that the first call fills.
    unsafe {
        let mut keys = std::mem::zeroed();
        libc::sigemptyset(&mut keys);
        libc::sigaddset(&mut keys, libc::SIGINT);
        libc::pthread_sigmask(how, &keys, std::ptr::null_mut());
    }
}

/// Has another process of this program win the game. Gives back what it said, and whether it won. It ends by Ctrl-C, and the game goes
/// on from where it was.
fn win(game: i32, options: &[String]) -> Result<(Vec<u8>, bool)> {
    let mut winner = Command::new(std::env::current_exe()?);
    winner.args(options).args(["--front", "--attach", &game.to_string()]);
    // SAFETY: between the fork and the exec only system calls are made.
    #[allow(unsafe_code)]
    unsafe {
        winner.pre_exec(|| {
            handle(libc::SIGINT, libc::SIG_DFL);
            ends(libc::SIG_UNBLOCK);
            // Where this process is killed, nobody is left to end that one.
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGINT);
            Ok(())
        });
    }
    let playing = winner
        .stdin(Stdio::null())
        .envs((!std::io::stderr().is_terminal()).then_some(("NO_COLOR", "1")))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    WINNER.store(playing.id() as i32, Relaxed);
    let done = playing.wait_with_output();
    WINNER.store(0, Relaxed);
    let done = done?;
    // However it ended, the terminal is as it was.
    let _ = watch::give_back(Path::new(TTY), watch::RESET);
    let mut told = done.stdout;
    told.extend(done.stderr);
    // It may not have come to hear Ctrl-C itself.
    if done.status.signal() == Some(libc::SIGINT) {
        told.extend(b"ascend: stopped\n");
    }
    if done.status.signal() == Some(libc::SIGKILL) {
        Games::sweep();
        told.extend(b"ascend: something killed it, as Linux does where memory runs out\n");
    }
    Ok((told, done.status.success()))
}
