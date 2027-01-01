//! Whole races of a counting game, in VMs that answer late and refuse some of what they are asked.
#![allow(clippy::unwrap_used)]

mod game;
mod world;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use engine::config::{Config, Forks};
use engine::log::Row;
use engine::{Playing, World};
use proptest::prelude::*;
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::time::{sleep, timeout};

use game::Counting;
use world::{Fake, Keeps};

const CONFIG: Config = Config {
    deadline: Duration::from_secs(20 * 60),
    games: 5,
    copies: 16,
    forks: Forks {
        beam: 2,
        turns: 30,
        calls: 12,
        play: Duration::from_secs(120),
    },
};

/// How many random races are played: `PROPTEST_CASES`, or so `few` that the suite takes seconds.
fn cases(few: u32) -> u32 {
    let asked = std::env::var("PROPTEST_CASES").ok();
    asked.and_then(|n| n.parse().ok()).unwrap_or(few)
}

/// Plays a race on `fake`, on a clock that waits for nothing, until it is over or `within` has passed, and says what ended it.
fn race(fake: &Fake, config: Config, within: Duration) -> String {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_all().start_paused(true).build().unwrap();
    runtime.block_on(async {
        let (log, mut rows) = mpsc::unbounded_channel();
        let world = World {
            vms: Arc::new(fake.clone()),
            log,
            watch: None,
        };
        let mut run: Playing = engine::start(world, config, Counting::new(fake.clone()));
        let by = match timeout(within, run.over()).await {
            Ok(by) => by,
            Err(_) => {
                run.stop("request");
                timeout(Duration::from_secs(20), run.over())
                    .await
                    .expect("a stopped run lets go of everything")
            }
        };
        while let Some(row) = rows.recv().await {
            fake.state().rows.push(row);
        }
        // What was asked for as it ended.
        sleep(Duration::from_secs(10)).await;
        by.unwrap()
    })
}

fn json(row: &Row) -> Value {
    serde_json::from_str(&row.row).unwrap()
}

/// How each game ended that was the line's own, in turn.
fn line(fake: &Fake) -> Vec<String> {
    let state = fake.state();
    let units = state.rows.iter().filter(|row| row.kind == "unit");
    let ends: BTreeMap<_, _> = units
        .map(|row| (&row.unit, json(row)["end"]["reason"].clone()))
        .collect();
    let line = state.rows.iter().filter(|row| row.kind == "seat");
    line.map(|row| ends[&row.unit].as_str().unwrap_or_default().to_owned())
        .collect()
}

/// What holds for every race.
fn check(fake: &Fake) -> Result<(), TestCaseError> {
    let state = fake.state();
    prop_assert!(
        state.wrong.is_empty(),
        "{:#?}",
        &state.wrong[..state.wrong.len().min(5)]
    );
    prop_assert!(state.vms.is_empty(), "games are left: {:?}", state.vms);
    prop_assert!(state.rows.is_sorted_by_key(|row| row.at));
    let mut units: BTreeMap<&str, Value> = BTreeMap::new();
    for row in &state.rows {
        let value = json(row);
        // A line that died is not taken over by a fork that stands behind another that it could have been, unless its rules could
        // not say.
        if state.trouble == 0
            && row.kind == "adoption"
            && value["by"] == "inherit"
            && units[&*row.unit]["end"]["died"] == true
        {
            let at = |game: &Value| game["rank"][1].as_u64().unwrap_or(0);
            let (line, all) = (at(&value["line"]), value["candidates"].as_array().unwrap());
            let ahead = |game: &Value| at(game) > line + game::AHEAD;
            let could = |game: &&Value| {
                let unit = units.get(game["game"].as_str().unwrap());
                ahead(game) && !at(game).is_multiple_of(5) && unit.is_some_and(|unit| unit["state"] == "live")
            };
            let chosen = all.iter().find(|game| game["game"] == value["chosen"]).unwrap();
            prop_assert!(
                ahead(chosen) || !all.iter().any(|game| could(&game)),
                "the best fork was ended: {}",
                value
            );
        }
        if row.kind == "unit" {
            units.insert(&row.unit, value);
        }
    }
    prop_assert!(units.values().all(|unit| unit["state"] == "ended"), "a game has no end");
    prop_assert_eq!(
        state.rows.last().map(|row| (row.kind, json(row)["state"].clone())),
        Some(("run", "stopped".into()))
    );
    Ok(())
}

/// Every race plays the first dungeon it is given, unless nothing of it can be kept, and goes on after its game ended.
#[test]
fn a_race_keeps_to_its_first_dungeon() {
    use Keeps::*;
    #[rustfmt::skip]
    let cases = [
        ("the start is kept", &["walk", "die"][..], &[][..], 1),
        ("the start is not kept, and a later point is", &["walk", "keep", "die"], &[Refused], 1),
        ("the start is gone when its game ends", &["walk", "walk", "die"], &[Lost], 2),
        ("no point is kept", &["walk", "die"], &[Refused], 2),
    ];
    for (what, script, keeps, dungeons) in cases {
        let fake = Fake::new(0, 0);
        fake.state().pace = Some(Duration::from_millis(300));
        fake.plan(script, keeps);
        assert_eq!(race(&fake, CONFIG, Duration::from_secs(60)), "request");
        check(&fake).unwrap();
        assert_eq!(fake.state().begun, dungeons, "{what}");
        assert_eq!(line(&fake).last().unwrap(), "request", "{what}: {:?}", line(&fake));
    }
}

/// A game that nothing comes of for long is given up, and the line goes on from its point.
#[test]
fn a_game_that_stands_still_is_given_up() {
    let fake = Fake::new(0, 0);
    fake.state().pace = Some(Duration::from_secs(1));
    fake.plan(&["walk", "hang"], &[]);
    race(&fake, CONFIG, Duration::from_secs(100));
    check(&fake).unwrap();
    let line = line(&fake);
    assert!(line.len() == 2 && line[0].starts_with("stalled for "), "{line:?}");
    assert_eq!(fake.state().begun, 1);
}

/// One that asks for set after set of copies is not, however long they take together, till it has asked for more than any needs.
#[test]
fn a_game_that_makes_slow_sets_is_not_given_up() {
    for (how, ends) in [("sets", 1), ("endless", 2)] {
        let fake = Fake::new(0, 0);
        fake.state().pace = Some(Duration::from_secs(1));
        fake.plan(&[&["walk", how][..], &["walk"; 400]].concat(), &[]);
        race(&fake, CONFIG, Duration::from_secs(400));
        check(&fake).unwrap();
        let line = line(&fake);
        assert_eq!(line.len(), ends, "{how}: {line:?}");
        assert!(ends == 1 || line[0].starts_with("stalled for "), "{line:?}");
        assert_eq!(fake.state().begun, 1);
    }
}

/// A game whose process has ended is not asked for copies till it is given up for standing still.
#[test]
fn a_game_whose_process_ends_is_given_up_at_once() {
    let fake = Fake::new(0, 0);
    fake.state().pace = Some(Duration::from_secs(1));
    fake.plan(&["walk", "fail"], &[]);
    race(&fake, CONFIG, Duration::from_secs(15));
    check(&fake).unwrap();
    let line = line(&fake);
    assert!(line.len() == 2 && line[0].starts_with("something ended"), "{line:?}");
    assert_eq!(fake.state().begun, 1);
}

/// The first to climb goes first only while it plays. One that was over, or a fork that was refused another call, once did for 10 s
/// more, in which the next game had no copies.
#[test]
fn a_game_waits_for_none_that_is_over() {
    let climbs = ["nest"; 400];
    for (ends, seeds) in [(&["keep", "nest", "die"][..], 1), (&["keep"], 3)] {
        for seed in 0..seeds {
            let fake = Fake::new(seed, 0);
            fake.state().strict = true;
            fake.plan(&[ends, &climbs].concat(), &[]);
            let mut config = CONFIG;
            config.forks.calls = 3;
            if ends.contains(&"die") {
                config.games = 1;
            }
            race(&fake, config, Duration::from_secs(60));
            check(&fake).unwrap();
        }
    }
}

/// The rules here ask for copies and points whether they may or not.
#[test]
fn rules_that_may_not_copy_get_no_copy_and_no_second_game() {
    for (script, end) in [
        (
            &["search", "nest", "keep", "long", "search", "die"][..],
            "its game ended: it lost count",
        ),
        (&["keep", "restore"], "its game ended: restore: it went the wrong way"),
        (&["keep"], "won"),
    ] {
        let fake = Fake::new(5, 0);
        fake.state().alone = true;
        fake.plan(&[script, &["search", "keep"].repeat(200)].concat(), &[]);
        assert_eq!(race(&fake, CONFIG, Duration::from_secs(600)), end);
        check(&fake).unwrap();
        let state = fake.state();
        assert_eq!((state.begun, state.made_of), (1, 0), "games, and forks and snapshots");
        let told = |row: &Row| matches!(row.kind, "point" | "round" | "respawn");
        assert!(!state.rows.iter().any(told));
    }
}

#[test]
fn a_race_ends_at_its_deadline() {
    let fake = Fake::new(1, 0);
    fake.state().pace = Some(Duration::from_secs(1));
    let mut config = CONFIG;
    config.deadline = Duration::from_secs(30);
    assert_eq!(race(&fake, config, Duration::from_secs(60)), "deadline");
    check(&fake).unwrap();
}

/// Rules that cannot play a game at all, as with some options of NetHack, are not left to it till the deadline.
#[test]
fn a_race_that_gets_nowhere_is_over_soon() {
    // The start is kept, or each line begins anew.
    for keeps in [Keeps::Well, Keeps::Refused] {
        let fake = Fake::new(0, 0);
        fake.plan(&["restore"; 200], &[keeps; 200]);
        let by = race(&fake, CONFIG, Duration::from_secs(60));
        assert_eq!(by, "it gets nowhere: it went the wrong way");
        check(&fake).unwrap();
    }
}

/// A hero may begin beside what kills her. One that got away in none of her first lines still may.
#[test]
fn a_race_that_begins_badly_is_played_on() {
    let fake = Fake::new(0, 0);
    fake.plan(&["restore"; 22], &[Keeps::Well; 200]);
    let by = race(&fake, CONFIG, Duration::from_secs(60));
    assert!(!by.starts_with("it gets nowhere"), "{by}");
    check(&fake).unwrap();
}

/// The system may end the copies that all others are made of. Nothing is waited for then that cannot come.
#[test]
fn a_race_with_nothing_left_to_play_is_over_at_once() {
    let fake = Fake::new(0, 0);
    fake.state().begins = 1;
    fake.state().pace = Some(Duration::from_millis(300));
    fake.plan(&["walk", "walk", "die"], &[Keeps::Lost]);
    let by = race(&fake, CONFIG, Duration::from_secs(30));
    assert_eq!(by, "no other game can be made: it has ended");
    check(&fake).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(20), failure_persistence: None, ..ProptestConfig::default() })]

    /// Would have caught forks and points whose game was one call later than their state, and games that were never let go of.
    /// `PROPTEST_CASES=10000` in a release build is worth its time after a change of who does what when.
    #[test]
    fn no_race_loses_count(seed: u64, trouble in 0u32..5, within in 5u64..90) {
        let fake = Fake::new(seed, trouble);
        let by = race(&fake, CONFIG, Duration::from_secs(within));
        check(&fake)?;
        let won = line(&fake).last().is_some_and(|end| end.starts_with("won: "));
        prop_assert_eq!(by == "won", won);
        prop_assert!(by == "won" || by == "request", "{}", by);
    }
}
