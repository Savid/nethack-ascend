//! ascend: wins a game of NetHack on this machine, with nothing but this machine.

mod attach;
mod eyes;
mod farm;
mod fetch;
mod game;
mod own;
mod ptrace;
mod queue;
mod race;
mod session;
mod sys;
mod watch;

use std::io::{Error, Result};
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::Instant;

use attach::{Attached, Theirs, become_player, give_up_rights, running};
use farm::Shown;
use game::Games;
use nethack::data::role::Role;
use nethack::ruleset::{ANY, ONE_LIFE, Ruleset};
use own::Child;
use race::{Race, play};
use watch::{Hero, Watch};

const USAGE: &str = "\
ascend                  starts NetHack with a random hero in this terminal, wins it, and ends it. You press nothing. The first time
                        it puts it in ~/.local/share/ascend, apart from any other you have
ascend --pick           the same, once you have chosen who you are
ascend COMMAND...       the same with a NetHack of yours, as `ascend nethack`
ascend --attach [PID]   takes over a NetHack that runs in another terminal, wins it, and hands it back there
ascend --open COMMAND.. starts a NetHack as you would, which `ascend --attach` may take over later from another terminal

  --plain               shows NetHack alone, without its copies and what goes on beside it
  --finish              with a COMMAND: ends the game too once it is won, where it else leaves you to read its end
  --rules NAME          what she may do: any% (copies, saves and fishing for wishes) or one-life (none of it, and no win yet)
  --threads N           how many copies play at once (this machine's threads)
  --copies N            how many copies may stand by at once (199)
  --minutes N           how long it tries (15)
  --record DIR          keeps what happened there";

/// How many keys are left for the questions after a game's end: more than it asks, and with the offering's few no more than it reads
/// at once.
const LAST: usize = 100;

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ascend: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let (mut pid, mut record) = (None, None);
    let (mut attach, mut front, mut pick, mut finish, mut plain, mut command) =
        (false, false, false, false, false, None);
    let threads = std::thread::available_parallelism()?.get();
    let (mut places, mut copies, mut minutes) = (threads, 199, 15);
    let mut ruleset: &'static Ruleset = &ANY;
    let all: Vec<String> = std::env::args().skip(1).collect();
    let mut args = all.iter().cloned();
    while let Some(arg) = args.next() {
        let at = all.len() - args.len();
        if arg == "--open" && at < all.len() {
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
            // What this program starts itself as, to win its own child.
            "--front" => front = true,
            "--rules" => {
                let name = value()?;
                let named = [&ANY, &ONE_LIFE].into_iter().find(|r| r.name == name);
                ruleset = named.ok_or_else(|| Error::other(format!("no rules are called {name}")))?;
            }
            "--threads" => places = count(value()?)?.max(1),
            "--copies" => copies = count(value()?)?.max(1),
            "--minutes" => minutes = count(value()?)?.max(1),
            "--record" => record = Some(PathBuf::from(value()?)),
            _ => {
                println!("{USAGE}");
                return Ok(());
            }
        }
    }
    if let Some(at) = command {
        give_up_rights()?;
        let mut game = Command::new(&all[at]);
        game.args(&all[at + 1..]);
        return Child::start(game)?.play(&all[..at], finish);
    }
    if !attach {
        give_up_rights()?;
        own::room()?;
        let newer = fetch::newer();
        let game = Child::start(fetch::game(pick)?)?;
        game.play(&[&all[..], &["--finish".to_owned()]].concat(), true)?;
        newer.try_iter().for_each(|told| eprintln!("ascend: {told}"));
        return Ok(());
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
        return child.play(&options.collect::<Vec<_>>(), false);
    }
    become_player(theirs)?;
    let _games = Games::open()?;
    let mut attached = Attached::new(theirs)?;
    if front {
        own::take_front();
    }
    let game = Arc::new(Theirs::new(&attached)?);
    let hero = &game.hero;
    let who = [&hero.align, &hero.gender, &hero.race, &hero.role]
        .map(String::as_str)
        .join(" ");
    // The copies are made of one that has the size it is to be read at.
    attached.widen()?;
    let attached = Arc::new(attached);
    let mut watch = None;
    let shown = if plain {
        Shown::Plain(attached.clone())
    } else {
        let hero = Hero {
            is: who.clone(),
            god: game.god(),
            nemesis: Role::named(&hero.role).map_or("", |role| role.info().nemesis.info().names[0]),
        };
        Shown::Watch(watch.insert(Watch::open(&attached.tty, hero)?).teller.clone())
    };
    let began = Instant::now();
    let won = play(Race {
        dir: record.clone(),
        minutes,
        copies,
        places,
        theirs: game,
        ruleset,
        shown,
    })?;
    let took = began.elapsed().as_secs_f64();
    let card = watch.map(|watch| watch.close(won.as_ref().map(|_| took)));
    print!("{}", card.as_deref().unwrap_or_default());
    let Some((mut eve, keys)) = won else {
        let kept = record.map_or(String::new(), |dir| format!(": see {}", dir.display()));
        return Err(Error::other(format!("not won in {took:.1} s{kept}")));
    };
    let mut keys = eve.game().typed_as(&keys);
    if finish {
        // To each question after the end that is its own answer, which leaves it.
        keys.extend(eve.game().typed_as(&[b'\r'; LAST]));
    }
    // The game goes on from the winner's picture.
    if let Some(picture) = eve.game().picture()? {
        attached.draw(&picture)?;
    }
    attached.becomes(eve.game(), &keys)?;
    // In the game's own terminal this is read once it has ended.
    let rest = if front {
        who
    } else {
        "the Amulet is offered, and the rest is yours to read".to_owned()
    };
    println!("won in {took:.1} s: {rest}");
    Ok(())
}
