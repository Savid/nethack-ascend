//! A NetHack in this process's own terminal: one it starts, or one that the shell it took the place of had started. Linux lets a process
//! look into its children without asking for more, so nobody needs any rights of root's here.

use std::io::{Error, ErrorKind, IsTerminal, Result, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::attach::{begun, erase, fits};
use crate::game::Games;
use crate::system::{self, folder, parent, processes};
use crate::{sys, watch};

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
    // SAFETY: the calls take plain values. In a sandbox its group may be one from outside, which has no number and cannot be in front.
    #[allow(unsafe_code)]
    front(unsafe {
        if libc::getpgrp() == 0 {
            libc::setpgid(0, 0);
        }
        libc::getpgrp()
    });
}

/// Whether this process has a terminal of its own that a game fits in.
pub fn room() -> Result<()> {
    std::fs::File::open(TTY).map_err(|e| Error::new(e.kind(), "NetHack is played in a terminal, and here is none"))?;
    fits(Path::new(TTY)).map(drop)
}

/// Becomes the game `command` starts, which any process of its player's may take over later. Comes back only when it cannot.
pub fn open(command: &[String]) -> Error {
    let mut game = Command::new(&command[0]);
    game.args(&command[1..]);
    match system::readies(&mut game, system::ANYONE, None).map(|()| game.exec()) {
        Ok(e) | Err(e) => failed(&command[0], &e),
    }
}

fn failed(name: &str, e: &Error) -> Error {
    Error::other(match e.kind() {
        ErrorKind::NotFound => {
            format!(
                "there is no program {name}. `ascend` alone plays its own NetHack, and `ascend --help` lists the options"
            )
        }
        _ => format!("{name} does not start: {e}"),
    })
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
        game.process_group(0);
        system::readies(&mut game, std::process::id().into(), Some(end))?;
        // SAFETY: between the fork and the exec only system calls are made.
        unsafe {
            game.pre_exec(move || {
                front(libc::getpid());
                Ok(())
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
    /// with `finish` by itself once it is won. One that ascend itself keeps, which `keeps` says, ends if it is not won too: false then.
    pub fn play(self, options: &[String], finish: bool, keeps: bool) -> Result<bool> {
        let deaf = [libc::SIGINT, libc::SIGQUIT, libc::SIGTSTP];
        deaf.iter().for_each(|s| handle(*s, libc::SIG_IGN));
        self.resume();
        if self.adopted {
            heed(self.pid);
            system::lets_in(self.pid, std::process::id().into())?;
        }
        fits(Path::new(TTY))?;
        let (mut told, mut log) = (Vec::new(), None);
        let ended = loop {
            if let Some(status) = self.waited(libc::WNOHANG)? {
                break status;
            }
            match self.game() {
                Ok(Some(game)) => {
                    log = Log::of(game).ok();
                    system::buries(game, self.pid);
                    let won;
                    (told, won) = win(game, options)?;
                    if !won && keeps {
                        self.quit(game)?;
                        std::io::stderr().write_all(&told)?;
                        return Ok(false);
                    }
                    if !won {
                        // It is read again once the game has ended, but nobody should have to guess till then.
                        let why = String::from_utf8_lossy(&told);
                        let why: String = why.lines().last().unwrap_or_default().chars().take(79).collect();
                        let _ = watch::give_back(Path::new(TTY), format!("\x1b7\x1b[H\x1b[K{why}\x1b8").as_bytes());
                    }
                    // What ended the winner was meant for the game too, which was not in front.
                    let told = TOLD.load(Relaxed);
                    self.resume();
                    if told {
                        hang_up(self.pid);
                    }
                    break self.ended()?;
                }
                Ok(None) => std::thread::sleep(POLL),
                Err(_) => {
                    // It saves what it may have restored.
                    hang_up(self.pid);
                    self.ended()?;
                    self.tidy()?;
                    return Err(Error::other(
                        "this NetHack plays as another user or group than you, as those of most Linux systems do, and only root may \
                         look into it. `ascend` alone wins the same game. Or start yours without ascend, and in another terminal: \
                         sudo ascend --attach. That is for NetHack 5.0, and many systems still have 3.6",
                    ));
                }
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
        Ok(true)
    }

    /// Ends the game, whose process is `game`, where it stands, with nothing saved, and leaves the terminal as it was before.
    #[allow(unsafe_code)]
    fn quit(&self, game: i32) -> Result<()> {
        let play = folder(game);
        // SAFETY: the calls take plain values. Its wrapper, if it has one, is in its group. One that has ended may have none.
        unsafe {
            let group = libc::getpgid(self.pid);
            if group > 1 {
                libc::kill(-group, libc::SIGKILL);
            }
        }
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
        watch::give_back(Path::new(TTY), LEAVES.as_bytes())
    }

    /// The game's process, whatever its name is, once it has begun. That may be one that its wrapper started. An error if it may not be
    /// looked into.
    fn game(&self) -> Result<Option<i32>> {
        for pid in processes().filter(|pid| self.leads_to(*pid)) {
            match begun(pid) {
                Ok(true) => return Ok(Some(pid)),
                Err(e) if e.kind() == ErrorKind::PermissionDenied => return Err(e),
                // Any other has ended since, or has yet to begin.
                _ => {}
            }
        }
        Ok(None)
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
        let at = folder(game)?.join("xlogfile");
        let was = std::fs::read(&at)?.len();
        Ok(Log { at, was })
    }

    /// What it says of the game, in its own words.
    fn said(&self) -> Option<String> {
        let all = String::from_utf8(std::fs::read(&self.at).ok()?).ok()?;
        // The game wrote it as it ended. Others may have ended in other terminals before.
        let line = all.get(self.was..)?.lines().next_back()?;
        let fields = || line.split('\t').filter_map(|field| field.split_once('='));
        let is = |name| fields().find(|(key, _)| *key == name).map(|(_, value)| value);
        let (points, turns, wishes) = (is("points")?, is("turns")?, is("wish_cnt")?);
        // It names every voluntary challenge that was kept, some of them for want of a cause to break it.
        let kept = is("conductX").filter(|kept| !kept.is_empty());
        let kept = kept.map_or(String::new(), |kept| {
            format!(". Conducts kept: {}", kept.replace(',', ", "))
        });
        Some(format!(
            "NetHack's own log: {}, {points} points, {turns} turns, {wishes} wishes{kept}",
            is("death")?
        ))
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
    // Linux lets nobody be stopped by this one who has no shell to go on by, as after `xterm -e`.
    handle(libc::SIGTSTP, libc::SIG_DFL);
    // SAFETY: it only stops this process until its shell lets it go on.
    unsafe { libc::raise(libc::SIGTSTP) };
    handle(libc::SIGTSTP, libc::SIG_IGN);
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
    let me = std::process::id().to_string();
    winner
        .args(options)
        .args(["--front", &me, "--attach", &game.to_string()])
        .args((!std::io::stderr().is_terminal()).then_some("--piped"));
    // SAFETY: between the fork and the exec only system calls are made.
    #[allow(unsafe_code)]
    unsafe {
        winner.pre_exec(|| {
            handle(libc::SIGINT, libc::SIG_DFL);
            ends(libc::SIG_UNBLOCK);
            Ok(())
        });
    }
    let playing = winner
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    WINNER.store(playing.id() as i32, Relaxed);
    if TOLD.load(Relaxed) {
        // It came as nobody played yet.
        // SAFETY: it takes plain values.
        #[allow(unsafe_code)]
        unsafe {
            libc::kill(playing.id() as i32, libc::SIGINT)
        };
    }
    let done = playing.wait_with_output();
    WINNER.store(0, Relaxed);
    let done = done?;
    // However it ended, the terminal is as it was.
    let _ = watch::give_back(Path::new(TTY), watch::RESET.as_bytes());
    let mut told = done.stdout;
    told.extend(done.stderr);
    // It may not have come to hear Ctrl-C itself.
    if done.status.signal() == Some(libc::SIGINT) {
        told.extend(b"ascend: stopped\n");
    }
    if done.status.signal() == Some(libc::SIGKILL) {
        Games::sweep();
        told.extend(b"ascend: something killed it, as Linux does where memory runs out: it needs up to 1 GB\n");
    }
    Ok((told, done.status.success()))
}
