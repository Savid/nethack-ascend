//! The newest NetHack that this program was tried on, fetched from its makers and built in the player's home, apart from any other.

use std::fs::File;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::attach::erase;
use crate::show::busy;

/// It won 20 random heroes here before it was written in. The sum is the one its makers list (`v501/md5sums.txt`, which are SHA-256).
const VERSION: [u32; 3] = [5, 0, 1];
const SOURCE: &str = "https://www.nethack.org/download/5.0.1/nethack-501-src.tgz";
const SUM: &str = "4cf201bd1871ae3124d15ebe7d4189af03a0909a13a524f42e383e6fb610745e";
/// What the archive unpacks to, and its settings for Linux.
const TREE: &str = "NetHack-5.0.1";
const HINTS: &str = "hints/linux.501";
const HOME_PAGE: &str = "https://www.nethack.org/";

const OPTIONS: &str = "\
# The options of the NetHack that ascend plays, in place of those in ~/.nethackrc, which it does not read.
# One a line, as OPTIONS=name:Croesus
";

fn named(version: [u32; 3]) -> String {
    version.map(|n| n.to_string()).join(".")
}

/// Where all of it lies.
fn home() -> Result<PathBuf> {
    let set = |name| std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute());
    let data = set("XDG_DATA_HOME").or_else(|| Some(set("HOME")?.join(".local/share")));
    let home = data.ok_or_else(|| Error::other("HOME is not set"))?.join("ascend");
    // The makefiles take a path in words, and remove what is there before they install.
    let odd = |c: char| !c.is_ascii_alphanumeric() && !"/._-+@".contains(c);
    match home.to_str() {
        Some(path) if !path.contains(odd) => Ok(home),
        _ => Err(Error::other(format!(
            "NetHack cannot be built in {}: set XDG_DATA_HOME to a folder without spaces in its name",
            home.display()
        ))),
    }
}

/// Names that NetHack takes for no player's, and asks for another.
const NOBODY: [&str; 7] = ["", "play", "player", "game", "games", "nethack", "nethacker"];

/// How the game is started, which is fetched and built where it is not yet. Who the hero is is the player's to `pick`, or else the
/// game's own dice's, and it then asks nothing.
pub fn game(pick: bool) -> Result<Command> {
    let home = home()?;
    let play = home.join(format!("nethack-{}", named(VERSION)));
    std::fs::create_dir_all(&home)?;
    if !play.join("nethack").exists() {
        // Another may be at it in another terminal.
        let lock = File::create(home.join("lock"))?;
        lock.lock()?;
        if !play.join("nethack").exists() {
            build(&home, &play)?;
        }
    }
    erase(&play, |pid| !Path::new(&format!("/proc/{pid}")).exists())?;
    let options = home.join("options");
    if !options.exists() {
        std::fs::write(&options, OPTIONS)?;
    }
    let mut game = Command::new(play.join("nethack"));
    let mut file = std::ffi::OsString::from("--nethackrc=");
    file.push(&options);
    game.arg(file).env("NETHACKOPTIONS", "!legacy,!tutorial");
    let name = ["USER", "LOGNAME"].iter().find_map(|n| std::env::var(n).ok());
    let name = name.unwrap_or_default();
    if NOBODY.contains(&&*name) || !pick && saved(&play, &name) {
        game.env("USER", "ascend");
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

/// Builds the game for the folder `play` and puts it there whole, or not at all.
fn build(home: &Path, play: &Path) -> Result<()> {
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
        // Its makefiles do not say that the game is linked with Lua, and jobs side by side may come to that too early.
        run("make", &[&jobs, &place, "luabin"], &tree, None)?;
        run("make", &[&jobs, &place, "all"], &tree, None)?;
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
