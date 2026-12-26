//! ascend: wins a game of NetHack on this machine, with nothing but this machine.

mod attach;
mod eyes;
mod farm;
mod fetch;
mod game;
mod note;
mod own;
#[cfg(target_os = "linux")]
mod ptrace;
mod queue;
mod race;
mod session;
mod sys;
#[cfg_attr(target_os = "linux", path = "system/linux.rs")]
#[cfg_attr(target_os = "macos", path = "system/mac.rs")]
mod system;
mod watch;

use std::ffi::OsString;
use std::io::{Error, ErrorKind, IsTerminal, Result, Write};
use std::os::unix::process::parent_id;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::Instant;

use attach::{Attached, Theirs};
use eyes::Memory;
use farm::Shown;
use game::Games;
use nethack::conduct::{Conduct, Conducts, Info};
use nethack::data::role::Role;
use nethack::ruleset::{self, ANY, Ruleset};
use nethack::state::State;
use note::Note;
use own::Child;
use race::{Race, play};
use screen::vt::Vt;
use system::{become_player, give_up_rights, running};
use watch::{Hero, Watch, replay, themes, words};

const USAGE: &str = "\
ascend                  starts NetHack with a random hero in this terminal,
                        wins it, and ends it. You press nothing. It keeps its
                        NetHack in ~/.local/share/ascend, apart from yours
ascend --pick           the same, once you have chosen who you are
ascend COMMAND...       the same with a NetHack of yours, as `ascend nethack`,
                        and at its end you read on by yourself
ascend --attach [PID]   takes over a NetHack that runs in another terminal,
                        wins it, and hands it back there
ascend --open COMMAND.. starts a NetHack as you would, which `ascend --attach`
                        may take over later from another terminal

  --plain               shows NetHack alone, without its copies and what goes on
                        beside it
  --theme NAME          how it looks (swarm). `random` takes any theme, and
                        Enter goes on to the next one while it runs
  --themes              lists them
  --finish              with a COMMAND: ends the game too once it is won
  --rules NAME          what is allowed: any% (copies, saves and fishing for
                        wishes), unarmed-naked-vegan (the same with no weapon,
                        no armor and nothing to eat that comes of an animal),
                        no-wishscum (copies and saves, but no wish fished for:
                        copies help only with what pays out once, like the last
                        wish of the Castle's wand; wins are rare, and take
                        hours) or one-life (none of it, and no win yet)
  --conduct NAME,...    what the hero does without beside that, by NetHack's
                        own count: a copy that breaks one never goes on
  --conducts            lists them
  --threads N           how many copies play at once (this machine's threads)
  --copies N            how many copies are for trying things (199). Some more
                        stand by, and on levels the hero may come back to
  --minutes N           how long it tries (5)
  --record DIR          keeps what happened there, the player's name with it,
                        and of ascend's own NetHack saves too
  --replay FILE         shows a win again from its record's watch.jsonl
  --speed N             with --replay: so many times as fast (1)
  --at SECONDS          with --replay: prints how it stood then, and no more
  --version             says which ascend this is

More: https://github.com/Savid/nethack-ascend/blob/master/docs/more.md";

/// How many keys are left for the questions after a game's end: more than it asks, and with the offering's few no more than it reads
/// at once.
const LAST: usize = 100;

/// What stands in a game's terminal where that is handed back at a question or a --More--.
const WAITS: &[u8] = b"\x1b[2J\x1b[2HNetHack waits for a key: press Enter, and then Ctrl-R to see all of the map.";

fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        // It was said why.
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("ascend: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Does what the arguments ask for. False where a game was not won, which is told of by then.
fn run() -> Result<bool> {
    let (mut pid, mut record, mut from) = (None, None, None::<(State, Memory)>);
    let (mut attach, mut pick, mut finish, mut plain) = (false, false, false, false);
    let (mut front, mut command, mut piped) = (None, None, false);
    let (mut theme, mut again, mut speed, mut moment) = (None, None, None, None);
    let threads = std::thread::available_parallelism()?.get();
    let (mut places, mut copies, mut minutes) = (threads, 199, 5);
    let (mut ruleset, mut conducts): (&'static Ruleset, _) = (&ANY, Conducts::default());
    let text = |arg: OsString| {
        let odd = |arg: OsString| Error::other(format!("{} is not UTF-8", arg.display()));
        arg.into_string().map_err(odd)
    };
    let all: Vec<String> = std::env::args_os().skip(1).map(text).collect::<Result<_>>()?;
    let mut args = all.iter().cloned();
    while let Some(arg) = args.next() {
        let at = all.len() - args.len();
        if arg == "--open" {
            if at == all.len() {
                return Err(Error::other("--open needs a command, as `ascend --open nethack`"));
            }
            give_up_rights()?;
            return Err(own::open(&all[at..]));
        }
        if !arg.starts_with('-') {
            command = Some(at - 1);
            break;
        }
        let mut value = || args.next().ok_or_else(|| Error::other(format!("{arg} needs a value")));
        let count = |v: String| {
            v.parse::<usize>()
                .map_err(|_| Error::other(format!("{v} is no number")))
        };
        let number = |v: String| v.parse::<f64>().map_err(|_| Error::other(format!("{v} is no number")));
        match arg.as_str() {
            "--pick" => pick = true,
            "--finish" => finish = true,
            "--plain" => plain = true,
            "--attach" => {
                attach = true;
                pid = all.get(at).and_then(|a| a.parse::<i32>().ok());
                if pid.is_some() {
                    args.next();
                }
            }
            // What was known of a game that is played on from a record. For `scripts/play-on`.
            "--from" => from = Some(serde_json::from_slice(&std::fs::read(value()?)?)?),
            // What this program starts itself as, to win its own child.
            "--front" => front = Some(count(value()?)? as u32),
            // What that one says then goes to no terminal.
            "--piped" => piped = true,
            "--rules" => {
                let name = value()?;
                ruleset = Ruleset::named(&name).ok_or_else(|| {
                    let all: Vec<&str> = ruleset::ALL.iter().map(|rules| rules.name).collect();
                    Error::other(format!("no rules are called {name}. There are: {}", all.join(", ")))
                })?;
            }
            "--conduct" => {
                conducts = Conducts::read(&value()?)
                    .map_err(|name| Error::other(format!("no conduct is called {name}: see `ascend --conducts`")))?;
            }
            "--conducts" => {
                let mut out = std::io::stdout();
                for Info { name, says, .. } in Conduct::ALL.map(Conduct::info) {
                    let _ = writeln!(out, "{name:<14} {says}");
                }
                return Ok(true);
            }
            "--threads" => places = count(value()?)?.max(1),
            "--copies" => copies = count(value()?)?.max(1),
            "--minutes" => minutes = count(value()?)?.clamp(1, 24 * 60),
            "--record" => record = Some(PathBuf::from(value()?)),
            "--theme" => {
                let name = value()?;
                theme = Some(themes::named(&name).ok_or_else(|| {
                    let all: Vec<&str> = themes::ALL.iter().map(|theme| theme.name).collect();
                    Error::other(format!("no theme is called {name}. There are: {}", all.join(", ")))
                })?);
            }
            "--themes" => {
                // Whoever reads them may have enough of it before the last.
                let mut out = std::io::stdout();
                for theme in themes::ALL {
                    let _ = writeln!(out, "{:<10} {}", theme.name, theme.says);
                }
                let _ = writeln!(out, "{:<10} any of them", themes::RANDOM);
                return Ok(true);
            }
            "--replay" => again = Some(PathBuf::from(value()?)),
            "--speed" => speed = Some(number(value()?)?),
            "--at" => moment = Some(number(value()?)?),
            "--version" => {
                println!("ascend {}", env!("CARGO_PKG_VERSION"));
                return Ok(true);
            }
            "--help" | "-h" => {
                let _ = writeln!(std::io::stdout(), "{USAGE}");
                return Ok(true);
            }
            _ => return Err(Error::other(format!("there is no option {arg}: see `ascend --help`"))),
        }
    }
    let theme = theme.unwrap_or_else(themes::default);
    if !ruleset.copies && !conducts.is_empty() {
        return Err(Error::other(format!(
            "--conduct needs copies, and {} has none: a copy that breaks one never goes on, but a hero with one life would lose it",
            ruleset.name
        )));
    }
    let sworn = ruleset.conducts.and(conducts);
    if let Some(file) = again {
        return replay::play(&file, theme, speed.unwrap_or(1.0), moment).map(|()| true);
    }
    if speed.is_some() || moment.is_some() {
        return Err(Error::other("--speed and --at go with --replay"));
    }
    if let Some(at) = command {
        give_up_rights()?;
        let mut game = Command::new(&all[at]);
        game.args(&all[at + 1..]);
        return Child::start(game, libc::SIGHUP)?.play(&all[..at], finish, from.is_some());
    }
    if !attach {
        give_up_rights()?;
        own::room()?;
        // Nobody but this program has played it: there is nothing to save.
        let game = Child::start(fetch::game(pick, sworn)?, libc::SIGKILL)?;
        return game.play(&[&all[..], &["--finish".to_owned()]].concat(), true, true);
    }
    let theirs = match (pid, &running()[..]) {
        (Some(pid), _) => pid,
        (None, &[only]) => only,
        (None, []) => {
            return Err(Error::other(
                "no NetHack runs here: start one in another terminal, or with `ascend nethack`",
            ));
        }
        (None, several) => return Err(Error::other(format!("say which NetHack to win: {several:?}"))),
    };
    if let Some(child) = Child::adopt(theirs) {
        let options = all
            .into_iter()
            .filter(|a| a != "--attach" && pid.is_none_or(|p| *a != p.to_string()));
        return child.play(&options.collect::<Vec<_>>(), false, false);
    }
    become_player(theirs)?;
    if let Some(parent) = front {
        system::ends_with(parent);
        if parent_id() != parent {
            return Err(Error::other("what started it has ended"));
        }
    }
    system::goes_first(std::process::id() as i32);
    let copies = copies.min(game::open_files()?);
    let _games = Games::open()?;
    // With a front it is that which writes what is said here.
    piped |= front.is_none() && !std::io::stdout().is_terminal();
    // From here on the terminal is not as it was. What ends this process waits till it is told in time to put that right.
    own::hold(libc::SIG_BLOCK);
    let mut attached = Attached::new(theirs)?;
    if front.is_some() {
        own::take_front();
    }
    // A copy of a player's own NetHack might write its save beside the player's.
    let saves = record.is_some() && (from.is_some() || fetch::keeps(&system::folder(theirs)?));
    let (from, memory) = from.map_or_else(Default::default, |(state, memory)| (Some(state), memory));
    let game = Arc::new(Theirs::new(&attached, memory, sworn, ruleset.finds_gear)?);
    let hero = &game.hero;
    let who = eyes::called(hero);
    // The copies are made of one that has the size it is to be read at.
    attached.widen()?;
    let attached = Arc::new(attached);
    let mut watch = None;
    if let Some(dir) = &record {
        let at = |e| Error::other(format!("--record {}: {e}", dir.display()));
        std::fs::create_dir_all(dir).map_err(at)?;
    }
    let told = record.as_ref().map(|dir| dir.join("watch.jsonl"));
    let shown = if plain {
        Shown::Plain(attached.clone())
    } else {
        let hero = Hero {
            is: who.clone(),
            god: game.god(),
            nemesis: Role::named(&hero.role).map_or("", |role| words::boss(role.info().nemesis.info().names[0])),
            rules: ruleset,
            sworn,
        };
        Shown::Watch(
            watch
                .insert(Watch::open(&attached.tty, hero, theme, told.as_deref())?)
                .teller
                .clone(),
        )
    };
    let (note, began) = (Arc::new(Note::default()), Instant::now());
    let won = play(Race {
        dir: record.clone(),
        minutes,
        copies,
        places,
        theirs: game,
        ruleset,
        sworn,
        shown,
        saves,
        from,
        note: note.clone(),
    });
    let took = began.elapsed().as_secs_f64();
    // The picture of a win may stand for long: what is to end this process ends that.
    own::hold(libc::SIG_BLOCK);
    let card = watch.map(|watch| watch.close(took, won.as_ref().err(), piped));
    let _ = write!(std::io::stdout(), "{}", card.as_deref().unwrap_or_default());
    if front.is_some_and(|parent| parent_id() != parent) {
        // Nobody is left to do it.
        attached.draw(own::LEAVES.as_bytes());
    } else if won.is_err() {
        // The player goes on where the game was taken over. At a --More-- it draws nothing anew.
        let own = attached.copy().and_then(|mut copy| copy.picture());
        let own = own.ok().flatten().filter(|picture| {
            let mut screen = Vt::new();
            screen.feed(picture);
            // The line above the map and the two below it may stand there without it.
            screen.grid().cells[1..22].iter().flatten().any(|cell| cell.ch != ' ')
        });
        attached.draw(own.as_deref().unwrap_or(WAITS));
    }
    let (mut eve, keys) = won.map_err(|why| {
        if why.kind() == ErrorKind::Interrupted {
            // Whoever did that knows why.
            return Error::other(format!("stopped after {took:.1} s"));
        }
        let text = note.text(&who, took, threads, &why.to_string());
        let kept = note::keep(record.as_deref(), &text);
        let refused = note
            .refused()
            .filter(|e| *e != why.to_string())
            .map_or(String::new(), |e| format!(". It could not copy the game: {e}"));
        let kept = kept.map_or(String::new(), |at| format!(". What happened is in {}", at.display()));
        Error::other(format!("not won in {took:.1} s: {why}{refused}{kept}"))
    })?;
    let mut keys = eve.game().typed_as(&keys);
    if finish {
        // To each question after the end that is its own answer, which leaves it.
        keys.extend(eve.game().typed_as(&[b'\r'; LAST]));
    }
    // The game goes on from the winner's picture.
    if let Ok(Some(picture)) = eve.game().picture() {
        attached.draw(&picture);
    }
    attached.becomes(eve.game(), &keys)?;
    let version = env!("CARGO_PKG_VERSION");
    if front.is_none() {
        println!("won in {took:.1} s: the Amulet is offered, and the rest is yours to read (ascend {version})");
    } else if plain {
        // In the game's own terminal this is read once it has ended. The last page says as much by itself.
        println!("won in {took:.1} s: {who} (ascend {version})");
    }
    Ok(true)
}
