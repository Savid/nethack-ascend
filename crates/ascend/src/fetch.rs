//! The newest NetHack that this program was tried on, in the player's home, apart from any other. A released program holds it built, and
//! any other fetches it from its makers and builds it there.

use std::fs::File;
use std::io::{Error, ErrorKind, IsTerminal, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::attach::erase;

/// It won 20 random heroes here before it was written in. The sum is the one its makers list (`v501/md5sums.txt`, which are SHA-256).
const VERSION: [u32; 3] = [5, 0, 1];
const SOURCE: &str = "https://www.nethack.org/download/5.0.1/nethack-501-src.tgz";
const SUM: &str = "4cf201bd1871ae3124d15ebe7d4189af03a0909a13a524f42e383e6fb610745e";
/// What the archive unpacks to, and its settings for Linux.
const TREE: &str = "NetHack-5.0.1";
const HINTS: &str = "hints/linux.501";
const HOME_PAGE: &str = "https://www.nethack.org/";

/// The built game's folder, file by file, in a program that `scripts/release` made. The last ones are empty: the game writes them.
#[cfg(feature = "whole")]
const BUILT: &[(&str, &[u8])] = {
    macro_rules! files {
        ($($name:literal)*) => { &[$(($name, include_bytes!(concat!(env!("ASCEND_NETHACK"), "/", $name)))),*] };
    }
    files!("nethack" "nhdat" "symbols" "sysconf" "license" "NOTICE" "terminfo/x/xterm-256color" "perm" "record" "logfile" "xlogfile" "livelog")
};
#[cfg(not(feature = "whole"))]
const BUILT: &[(&str, &[u8])] = &[];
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
    Ok(data.ok_or_else(|| Error::other("HOME is not set"))?.join("ascend"))
}

/// Names that NetHack takes for no player's, and asks for another.
const NOBODY: [&str; 7] = ["", "play", "player", "game", "games", "nethack", "nethacker"];

/// How the game is started, which is put in its place where it is not yet. Who the hero is is the player's to `pick`, or else the
/// game's own dice's, and it then asks nothing.
pub fn game(pick: bool) -> Result<Command> {
    let home = home()?;
    let play = home.join(format!("nethack-{}", named(VERSION)));
    std::fs::create_dir_all(&home)?;
    // Another may be at it in another terminal.
    let lock = File::create(home.join("lock"))?;
    lock.lock()?;
    if !BUILT.is_empty() {
        unpack(&play)?;
    } else if !play.join("nethack").exists() {
        build(&home, &play)?;
    }
    drop(lock);
    erase(&play, |pid| !Path::new(&format!("/proc/{pid}")).exists())?;
    let options = home.join("options");
    if !options.exists() {
        std::fs::write(&options, OPTIONS)?;
    }
    let mut game = Command::new(play.join("nethack"));
    // One that was built elsewhere takes the folder it is started in for its own.
    game.current_dir(&play);
    let terminals = play.join(TERMINALS);
    if terminals.exists() {
        game.env("TERMINFO", terminals).env("TERM", TERMINAL);
    }
    let mut file = std::ffi::OsString::from("--nethackrc=");
    file.push(&options);
    game.arg(file).env("NETHACKOPTIONS", "!legacy,!tutorial");
    let name = ["USER", "LOGNAME"].iter().find_map(|n| std::env::var(n).ok());
    let name = name.unwrap_or_default();
    if NOBODY.contains(&&*name) || !pick && saved(&play, &name) {
        game.env("USER", "ascend");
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

/// Whether a game of `name`'s is saved there, which NetHack would go on with in place of a new one.
fn saved(play: &Path, name: &str) -> bool {
    // SAFETY: it takes nothing and cannot fail.
    #[allow(unsafe_code)]
    let own = format!("{}{name}", unsafe { libc::getuid() });
    let mut saves = std::fs::read_dir(play.join("save")).into_iter().flatten().flatten();
    saves.any(|e| e.file_name().to_string_lossy().starts_with(&own))
}

/// Puts the built game that this program holds in the folder `play`, or what of it is not there or is another's.
fn unpack(play: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(play.join("save"))?;
    for (name, held) in BUILT {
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
    let sum: String = Sha256::digest(&source).iter().map(|b| format!("{b:02x}")).collect();
    if sum != SUM {
        return Err(Error::other(format!(
            "{SOURCE} is not what its makers released: its SHA-256 is {sum}, not {SUM}. Nothing was unpacked"
        )));
    }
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
            run("make", &[&jobs, &place, what], &tree, None).or_else(|_| run("make", &[&place, what], &tree, None))?;
        }
        run(
            "make",
            &[&format!("HACKDIR={}", made.display()), "install"],
            &tree,
            None,
        )
    })?;
    std::fs::rename(&made, play)?;
    std::fs::remove_dir_all(&work)?;
    std::fs::remove_file(&log)?;
    println!("NetHack {version} is in {}", play.display());
    Ok(())
}

/// Whether the machine has what NetHack is built with, or else what to install.
fn needs() -> Result<()> {
    let works = |what: &str, args: &[&str], input: &str| {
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
    };
    let compiles = |code: &str, with: &[&str]| {
        let args = [&["-x", "c", "-", "-o", "/dev/null"], with].concat();
        works("cc", &args, code)
    };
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

/// Asks beside the game whether its makers have a newer one out, which is told of once that is known.
pub fn newer() -> Receiver<String> {
    let (tell, told) = channel();
    std::thread::spawn(move || {
        let page = fetch(HOME_PAGE, Duration::from_secs(20)).unwrap_or_default();
        if let Some(out) = version(&String::from_utf8_lossy(&page)).filter(|v| *v > VERSION) {
            let _ = tell.send(format!(
                "NetHack {} is out. This ascend was tried on none newer than {}, so that is what it plays. A newer ascend may know it",
                named(out),
                named(VERSION)
            ));
        }
    });
    told
}

/// The version that NetHack's home page is titled with: `<title>NetHack 5.0.1: NetHack Home Page</title>`.
fn version(page: &str) -> Option<[u32; 3]> {
    let (_, title) = page.split_once("<title>NetHack ")?;
    let numbers = title.split_once(':')?.0.split('.').map(|n| n.trim().parse().ok());
    numbers.collect::<Option<Vec<u32>>>()?.try_into().ok()
}
