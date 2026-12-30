//! The newest NetHack that this program was tried on, in the player's home, apart from any other. A released program holds it built, and
//! any other fetches it from its makers and builds it there.

use std::fs::File;
use std::io::{Error, ErrorKind, IsTerminal, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use nethack::conduct::Conducts;
use sha2::{Digest, Sha256};

use crate::attach::erase;
use crate::system::lives;

/// It won 20 random heroes here before it was written in. The sum is the one its makers list (`v501/md5sums.txt`, which are SHA-256).
const VERSION: [u32; 3] = [5, 0, 1];
const SOURCE: &str = "https://www.nethack.org/download/5.0.1/nethack-501-src.tgz";
const SUM: &str = "4cf201bd1871ae3124d15ebe7d4189af03a0909a13a524f42e383e6fb610745e";
/// What the archive unpacks to, and its settings for Linux.
const TREE: &str = "NetHack-5.0.1";
const LINUX: &str = "hints/linux.501";
const MACOS: &str = "hints/macOS.501";
const HINTS: &str = if MAC { MACOS } else { LINUX };
const MAC: bool = cfg!(target_os = "macos");
/// What its makefiles are told beside: macOS has all that the game is linked with, and is to need no more.
const TOLD: &[&str] = if MAC {
    &[FAST, "CURSES_UNICODE=sys", "SHELLDIR=."]
} else {
    &[FAST]
};
/// Its makefiles have the compiler make it as it is written, and name this in a comment beside that. It plays the same, at half the
/// time. `scripts/release` says so too.
const FAST: &str = "CCFLAGS=-O2 -I../nhlua/lua/src";
/// The same where the system has its libraries for that: the game with all it needs in one file. A copy of a process takes a list of all
/// that it is loaded from along, and five libraries make that five times as long.
const ALONE: &str = "LFLAGS=-static";

/// The built game's folder, file by file, in a program that `scripts/release` made.
#[cfg(feature = "whole")]
macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_bytes!(concat!(env!("ASCEND_NETHACK"), "/", $name)))),*] };
}
#[cfg(not(feature = "whole"))]
macro_rules! files {
    ($($name:literal)*) => {
        &[]
    };
}
/// The last ones are empty: the game writes them.
const BUILT: &[(&str, &[u8])] =
    files!("nethack" "nhdat" "symbols" "sysconf" "license" "NOTICE" "perm" "record" "logfile" "xlogfile" "livelog");
/// What it has on this system alone.
#[cfg(target_os = "linux")]
const OWN: &[(&str, &[u8])] = files!("terminfo/x/xterm-256color");
#[cfg(target_os = "macos")]
const OWN: &[(&str, &[u8])] = files!("copies.dylib");
/// What the game takes the terminal for where its folder tells of terminals: every one of today knows what it draws for this one.
const TERMINALS: &str = "terminfo";
const TERMINAL: &str = "xterm-256color";

const OPTIONS: &str = "\
# The options of the NetHack that ascend plays, in place of those in ~/.nethackrc, which it does not read.
# One a line, as OPTIONS=name:Croesus
";

fn named(version: [u32; 3]) -> String {
    version.map(|n| n.to_string()).join(".")
}

/// Where all of it lies.
pub fn home() -> Result<PathBuf> {
    let set = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let data = set("XDG_DATA_HOME").or_else(|| Some(set("HOME")?.join(".local/share")));
    Ok(data
        .ok_or_else(|| Error::other("HOME is not set to a folder"))?
        .join("ascend"))
}

/// Whether the game that plays in this folder is one of those.
pub fn keeps(play: &Path) -> bool {
    home()
        .and_then(|home| home.canonicalize())
        .is_ok_and(|home| play.starts_with(home))
}

/// Names that NetHack takes for no player's (`GENERICUSERS` in its `sysconf`), and asks for another.
const NOBODY: [&str; 8] = [
    "",
    "play",
    "player",
    "game",
    "games",
    "nethack",
    "nethacker",
    "ec2-user",
];

/// Who plays where the player's own name can't.
const OWN_NAME: &str = "ascend";

/// The library that has a game copy itself, where the system lets nobody else do that.
#[cfg(target_os = "macos")]
pub const COPIES: &str = "copies.dylib";

/// The folder of the game and all that is with it, which is put there where it is not yet.
pub fn place() -> Result<PathBuf> {
    let home = home()?;
    let play = home.join(format!("nethack-{}", named(VERSION)));
    let at = |e: Error| {
        Error::new(
            e.kind(),
            format!(
                "NetHack is kept in {}: {e}. XDG_DATA_HOME may name another folder",
                home.display()
            ),
        )
    };
    std::fs::create_dir_all(&home).map_err(at)?;
    // Another may be at it in another terminal.
    let lock = File::create(home.join("lock")).map_err(at)?;
    lock.lock()?;
    if !BUILT.is_empty() {
        unpack(&play).map_err(at)?;
    } else {
        if !play.join("nethack").exists() {
            build(&home, &play)?;
        }
        #[cfg(target_os = "macos")]
        library(&play)?;
    }
    Ok(play)
}

/// Makes the library that a game copies itself with, unless the one that is there was made of the same source, which lies beside it.
#[cfg(target_os = "macos")]
fn library(play: &Path) -> Result<()> {
    const SOURCE: &[u8] = include_bytes!("system/copies.c");
    let (at, made_of, new) = (play.join(COPIES), play.join("copies.c"), play.join("new"));
    if at.exists() && std::fs::read(&made_of).is_ok_and(|was| was == SOURCE) {
        return Ok(());
    }
    let mut cc = Command::new("cc")
        .args(["-O2", "-dynamiclib", "-x", "c", "-", "-o"])
        .arg(&new)
        .stdin(Stdio::piped())
        .spawn()?;
    if let Some(mut to) = cc.stdin.take() {
        to.write_all(SOURCE)?;
    }
    if !cc.wait()?.success() {
        return Err(Error::other(format!("{COPIES} did not build")));
    }
    // A game that runs keeps the one it was started with.
    std::fs::rename(&new, &at)?;
    std::fs::write(made_of, SOURCE)
}

/// How the game is started, which is put in its place where it is not yet. Who the hero is is the player's to `pick`, or else the
/// game's own dice's, and it then asks nothing. What she swore off may take an option from the start.
pub fn game(pick: bool, sworn: Conducts) -> Result<Command> {
    let play = place()?;
    erase(&play, |pid| !lives(pid))?;
    let options = play.with_file_name("options");
    if !options.exists() {
        std::fs::write(&options, OPTIONS)?;
    }
    let mut game = Command::new(play.join("nethack"));
    // One that was built elsewhere takes the folder it is started in for its own.
    game.current_dir(&play);
    let terminals = play.join(TERMINALS);
    if terminals.exists() {
        game.env("TERMINFO", &terminals);
    }
    if terminals.exists() || MAC {
        game.env("TERM", TERMINAL);
    }
    let own = sworn.iter().filter_map(|conduct| conduct.info().option);
    let options: Vec<&str> = ["!legacy", "!tutorial"].into_iter().chain(own).collect();
    // By its way from there: NetHack takes no name of 100 letters.
    game.arg("--nethackrc=../options")
        .env("NETHACKOPTIONS", options.join(","));
    let name = ["USER", "LOGNAME"].iter().find_map(|n| std::env::var(n).ok());
    let mut name = name.unwrap_or_default();
    // NetHack takes no more of it.
    name.truncate(name.floor_char_boundary(31));
    if NOBODY.contains(&&*name) || !pick && !saves(&play, &name).is_empty() {
        game.env("USER", OWN_NAME);
    }
    if !pick {
        // A terminal that is closed as a game begins leaves a save, which may be cut short. NetHack would ask about that for ever.
        for save in saves(&play, OWN_NAME) {
            std::fs::remove_file(save)?;
        }
    }
    if std::env::var_os("MAIL").is_none() {
        // It looks for its player's own else, and dies where the system's list of users is not a plain file.
        game.env("MAIL", play.join("mail"));
    }
    if !pick {
        game.arg("-@");
    }
    // These would have it play in another NetHack's folder.
    game.env_remove("NETHACKDIR").env_remove("HACKDIR");
    Ok(game)
}

/// The saved games of `name`'s there, which NetHack would go on with in place of a new one.
fn saves(play: &Path, name: &str) -> Vec<PathBuf> {
    // SAFETY: it takes nothing and cannot fail.
    #[allow(unsafe_code)]
    let own = format!("{}{name}", unsafe { libc::getuid() }).replace(['.', '/', ' ', ','], "_");
    let saves = std::fs::read_dir(play.join("save")).into_iter().flatten().flatten();
    // One that is packed, or was found broken, has an ending.
    let its = |file: &str| {
        file.strip_prefix(&own)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
    };
    let its = saves.filter(|e| its(&e.file_name().to_string_lossy()));
    its.map(|e| e.path()).collect()
}

/// Puts the built game that this program holds in the folder `play`, or what of it is not there or is another's.
fn unpack(play: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(play.join("save"))?;
    for (name, held) in BUILT.iter().chain(OWN) {
        let at = play.join(name);
        // What it holds nothing for the game writes itself.
        if at.exists() && (held.is_empty() || std::fs::read(&at)? == *held) {
            continue;
        }
        at.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        // One that runs keeps the file it was started from.
        let new = play.join("new");
        std::fs::write(&new, held)?;
        std::fs::set_permissions(
            &new,
            PermissionsExt::from_mode(if *name == "nethack" { 0o755 } else { 0o644 }),
        )?;
        std::fs::rename(&new, &at)?;
        // The library may no longer be the one that was made of this.
        let _ = std::fs::remove_file(play.join("copies.c"));
    }
    Ok(())
}

/// Builds the game for the folder `play` and puts it there whole, or not at all.
fn build(home: &Path, play: &Path) -> Result<()> {
    // The makefiles take a path in words, and remove what is there before they install.
    let odd = |c: char| !c.is_ascii_alphanumeric() && !"/._-+@".contains(c);
    if play.to_str().is_none_or(|path| path.contains(odd)) {
        return Err(Error::other(format!(
            "NetHack cannot be built in {}: set XDG_DATA_HOME to a folder without spaces in its name",
            home.display()
        )));
    }
    needs()?;
    let version = named(VERSION);
    let work = home.join("build");
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work)?;
    let source = busy(&format!("Fetching NetHack {version} from nethack.org"), || {
        fetch(SOURCE, Duration::from_secs(600))
    })?;
    genuine(&source)?;
    let log = home.join("build.log");
    let out = File::create(&log)?;
    let run = |what: &str, args: &[&str], dir: &Path, input: Option<&[u8]>| -> Result<()> {
        let mut c = Command::new(what);
        c.args(args)
            .current_dir(dir)
            .stdout(out.try_clone()?)
            .stderr(out.try_clone()?);
        // Flags of a make that this may run under are not for the game's.
        c.env_remove("MAKEFLAGS").env_remove("MAKELEVEL");
        c.stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() });
        let mut c = c.spawn()?;
        if let (Some(mut to), Some(input)) = (c.stdin.take(), input) {
            to.write_all(input)?;
        }
        if c.wait()?.success() {
            return Ok(());
        }
        let mut told = String::new();
        File::open(&log)?.read_to_string(&mut told)?;
        // Beside the job that failed others went on, so it may stand far from the end.
        let wrong: Vec<&str> = told.lines().filter(|l| l.contains("rror")).take(8).collect();
        Err(Error::other(format!(
            "NetHack did not build ({what}). All it said is in {}. What went wrong:\n{}",
            log.display(),
            wrong.join("\n")
        )))
    };
    let libraries = "#include <curses.h>\nint main(void) { return !initscr(); }";
    let alone = !MAC && compiles(libraries, &["-static", "-lncursesw", "-ltinfo"]);
    let told = [TOLD, if alone { &[ALONE] } else { &[] }].concat();
    let tree = work.join(TREE);
    // The game knows its folder by name from the first, and is moved there once all of it is made.
    let made = work.join("made");
    busy("Building it, once", || {
        run("tar", &["xzf", "-"], &work, Some(&source))?;
        run("sh", &["setup.sh", HINTS], &tree.join("sys/unix"), None)?;
        let jobs = format!("-j{}", std::thread::available_parallelism()?);
        let place = format!("HACKDIR={}", play.display());
        // Its makefiles do not name all that a part is made of, such as Lua, and jobs side by side may come to one too early: the rest
        // is made one by one then.
        for what in ["luabin", "all"] {
            let told = [&[&*place, what], &*told].concat();
            run("make", &[&[&*jobs], &*told].concat(), &tree, None).or_else(|_| run("make", &told, &tree, None))?;
        }
        let place = format!("HACKDIR={}", made.display());
        run("make", &[&[&*place, "install"], &*told].concat(), &tree, None)?;
        Ok::<_, Error>(())
    })?;
    std::fs::rename(&made, play)?;
    std::fs::remove_dir_all(&work)?;
    std::fs::remove_file(&log)?;
    println!("NetHack {version} is in {}", play.display());
    Ok(())
}

/// Whether that is what the game's makers released.
fn genuine(source: &[u8]) -> Result<()> {
    let sum: String = Sha256::digest(source).iter().map(|b| format!("{b:02x}")).collect();
    if sum == SUM {
        return Ok(());
    }
    Err(Error::other(format!(
        "{SOURCE} is not what its makers released: its SHA-256 is {sum}, not {SUM}. Nothing was unpacked"
    )))
}

fn works(what: &str, args: &[&str], input: &str) -> bool {
    let c = Command::new(what)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    c.is_ok_and(|mut c| {
        // One that reads nothing may be gone by now.
        let _ = c.stdin.take().map(|mut to| to.write_all(input.as_bytes()));
        c.wait().is_ok_and(|s| s.success())
    })
}

fn compiles(code: &str, with: &[&str]) -> bool {
    works("cc", &[&["-x", "c", "-", "-o", "/dev/null"], with].concat(), code)
}

/// Whether the machine has what NetHack is built with, or else what to install.
fn needs() -> Result<()> {
    let mut lacks = Vec::new();
    if !compiles("int main(void) { return 0; }", &[]) {
        lacks.push("a C compiler");
    } else if !compiles("#include <curses.h>\nint main(void) { return !initscr; }", &["-c"]) {
        lacks.push("the ncurses library's headers");
    }
    if !works("make", &["--version"], "") {
        lacks.push("make");
    }
    if lacks.is_empty() {
        return Ok(());
    }
    let system = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    let is = |name: &str| {
        let ids = system
            .lines()
            .filter_map(|l| l.strip_prefix("ID=").or(l.strip_prefix("ID_LIKE=")));
        ids.flat_map(|l| l.trim_matches('"').split(' ')).any(|id| id == name)
    };
    let how = match () {
        _ if MAC => "xcode-select --install",
        _ if is("debian") || is("ubuntu") => "sudo apt install build-essential libncurses-dev",
        _ if is("fedora") || is("rhel") => "sudo dnf install gcc make ncurses-devel",
        _ if is("arch") => "sudo pacman -S --needed base-devel ncurses",
        _ if is("suse") || is("opensuse") => "sudo zypper install gcc make ncurses-devel",
        _ => "your system's packages of gcc, make and ncurses with its headers",
    };
    Err(Error::other(format!(
        "NetHack is built from source, and this machine lacks {}. Install it once with:\n  {how}\nand run this again",
        lacks.join(" and ")
    )))
}

/// What lies at `url`, by curl or else wget: one of them is on nearly every machine, and a library for it would double this program.
fn fetch(url: &str, within: Duration) -> Result<Vec<u8>> {
    let within = within.as_secs().to_string();
    let curl = ["curl", "-fsSL", "--proto", "=https", "--max-time", &within, url];
    let wget = ["wget", "-q", "--https-only", "-T", &within, "-O", "-", url];
    for how in [&curl[..], &wget[..]] {
        let done = Command::new(how[0]).args(&how[1..]).stdin(Stdio::null()).output();
        let done = match done {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            done => done?,
        };
        if done.status.success() {
            return Ok(done.stdout);
        }
        let why = String::from_utf8_lossy(&done.stderr);
        return Err(Error::other(format!("{url} did not come: {}", why.trim_end())));
    }
    Err(Error::other(format!(
        "{url} is fetched with curl or wget, and this machine has neither"
    )))
}

/// Does `work`, and counts the seconds it takes behind `what`, for whoever would take it for stuck.
fn busy<T>(what: &str, work: impl FnOnce() -> T + Send) -> T
where
    T: Send,
{
    let began = Instant::now();
    if !std::io::stdout().is_terminal() {
        println!("{what}");
        return work();
    }
    std::thread::scope(|scope| {
        let work = scope.spawn(work);
        loop {
            print!("\r{what}: {:.1} s", began.elapsed().as_secs_f64());
            let _ = std::io::stdout().flush();
            if work.is_finished() {
                println!();
                break work.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_archive_is_not_unpacked() {
        assert!(genuine(b"another").is_err());
    }
}
