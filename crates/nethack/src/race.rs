//! The race: [`Rules`] for a run of stock NetHack. How a call plays is [`call`]'s; what stands here is the run's part.

pub mod forks;
pub mod ground;
pub mod points;
pub mod watch;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use futures::FutureExt;
use futures::future::BoxFuture;
use serde_json::value::{RawValue, to_raw_value};
use serde_json::{Value, json};

use crate::call;
use crate::data::role::Role;
use crate::image::Character;
use crate::kit::Phase;
use crate::machine::Reply;
use crate::rules::{
    Archive, Ask, Beside, Game, GameId, Image, Keep, Move, Offer, PointId, Release, Restore, Rules, Turn,
};
use crate::ruleset::Ruleset;
use crate::state::State;

/// The largest save, in digits, that goes into the record.
const SAVE: usize = 8 << 20;

pub struct Race {
    pub image: Image,
    hero: Character,
    /// Whether its lines may jump out of Gehennom with the Amulet.
    jumps: AtomicBool,
    /// Whether the run's NetHack is the [`PROVED`] one.
    proved: AtomicBool,
    ruleset: &'static Ruleset,
    /// What was known of the run's game, where it is one that was played before and saved.
    pub from: Option<State>,
}

/// The NetHack that jump was proved on, and that "wet" in a wish only moves the dice ([`crate::kit::Wish::asks`]). A later one may
/// close the way, or refuse the wish.
pub const PROVED: &str = "04e961ae276bade026106db9c81690d60c629a8f";

impl Race {
    /// The rules for games of `hero`, whose machines run `image`'s commands.
    pub fn new(image: Image, hero: Character, jumps: bool, ruleset: &'static Ruleset) -> Race {
        Race {
            image,
            hero,
            jumps: jumps.into(),
            proved: true.into(),
            ruleset,
            from: None,
        }
    }
}

impl Rules for Race {
    type State = State;

    fn image(&self) -> &Image {
        &self.image
    }

    fn copies(&self) -> bool {
        self.ruleset.copies
    }

    fn app(&self, printed: &Reply) -> Result<Box<RawValue>, String> {
        let dump = printed_text(printed)?;
        let row = |k: &str| {
            let mut rows = dump.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok());
            rows.find(|r| r["k"] == k)
                .ok_or_else(|| format!("the app lines have no {k} line"))
        };
        row("symbols")?;
        let header = row("hdr")?;
        let proved = header["build"] == PROVED;
        self.proved.store(proved, Relaxed);
        let jumps = self.jumps.fetch_and(proved, Relaxed) && proved;
        let hero = &header["character"];
        // NetHack draws a facet it does not know at random, and says nothing.
        let Character {
            role,
            race,
            gender,
            align,
        } = &self.hero;
        Role::named(role).ok_or_else(|| format!("no line has played a {role} yet: it needs a row in `data::role`"))?;
        for (facet, want) in [("role", role), ("race", race), ("gender", gender), ("align", align)] {
            let got = hero[facet].as_str().unwrap_or_default();
            let same = facet == "role" && Role::named(got) == Role::named(want);
            if !same && !got.eq_ignore_ascii_case(want) {
                return Err(format!("the run's {facet} is {want}, and the game's hero has {got}"));
            }
        }
        to_raw_value(&json!({ "dump": dump, "amuletJump": jumps })).map_err(|e| e.to_string())
    }

    fn save(&self, point: &str, printed: &Reply) -> Result<Option<Box<RawValue>>, String> {
        let text = printed_text(printed)?;
        if text.is_empty() {
            return Ok(None);
        }
        let [name, version, bytes, seen] = text.lines().collect::<Vec<_>>()[..] else {
            return Err("the save is not four lines".to_owned());
        };
        if bytes.len() > SAVE {
            return Err(format!("the save is {} digits", bytes.len()));
        }
        let build = version.split(',').next();
        let row = json!({"point": point, "build": build, "version": version, "name": name, "bytes": bytes,
            "seen": seen});
        to_raw_value(&row).map(Some).map_err(|e| e.to_string())
    }

    fn play(&self, mut game: Game<State>, ask: Ask) -> BoxFuture<'_, Turn<State>> {
        let new = game.state.hero.turn == 0;
        if let Some(from) = self.from.as_ref().filter(|_| new) {
            game.state = ground::again(from, game.clock.now());
        }
        game.state.ruleset = self.ruleset;
        game.state.legs.climb.jumps = self.jumps.load(Relaxed);
        game.state.wishes.rerolls = self.proved.load(Relaxed);
        let hero = Role::named(&self.hero.role);
        let playing = async move {
            let turn = call::play(game, ask, new).await;
            let reads = turn.state.hero.role;
            if new && turn.state.hero.turn > 0 && hero != Some(reads) {
                tracing::error!(?hero, ?reads, "a hero takes itself for another than the race's");
            }
            turn
        };
        playing.boxed()
    }

    fn lead(&self) -> Ask {
        call::Move::Steady.ask()
    }

    fn forked(&self, state: &State, _plan: &str, nth: usize) -> State {
        let mut state = state.clone();
        // Between the counts of the games restored from the same moment ([`ground::slips`]), and as far apart as those.
        state.course.vary = ground::slips(nth as u16) - 2;
        state
    }

    fn keep(&self, run: &Archive<State>, game: GameId, _offer: &Offer) -> Keep {
        points::keep(run, game)
    }

    fn evict(&self, run: &Archive<State>) -> Vec<Release> {
        points::evict(run)
    }

    fn restore(&self, run: &Archive<State>, ended: GameId) -> Option<Restore<State>> {
        ground::restore(run, ended)
    }

    fn opening(&self, run: &Archive<State>, start: PointId) -> Restore<State> {
        ground::opening(run, start)
    }

    /// Its gear is bought. A line that left the first levels without it buys no more either.
    fn parts(&self, state: &State) -> bool {
        state.phase() != Phase::Stock
    }

    fn moves(&self, run: &Archive<State>) -> Vec<Move<State>> {
        ground::moves(run)
    }

    fn loses(&self, run: &Archive<State>, _game: GameId, state: &State) -> Option<String> {
        ground::loses(run, state)
    }

    fn plan(&self, state: &State) -> Option<String> {
        // A fork finds levels of its own, and the best of them takes the seat.
        forks::plan(state).filter(|_| self.ruleset.wish_fishing)
    }

    fn compare(&self, line: &State, fork: &State, _died: bool) -> Beside {
        forks::compare(line, fork)
    }

    fn heir(&self, run: &Archive<State>, ended: GameId) -> bool {
        forks::heir(run, ended)
    }
}

fn printed_text(r: &Reply) -> Result<&str, String> {
    if r.code != 0 {
        let why = String::from_utf8_lossy(&r.stderr);
        return Err(format!("it exited {}: {}", r.code, why.trim_end()));
    }
    std::str::from_utf8(&r.stdout).map_err(|e| e.to_string())
}
