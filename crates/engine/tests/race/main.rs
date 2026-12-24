//! Whole races, played against services that answer late, fail and lose connections, and against a process that dies.
#![allow(clippy::unwrap_used)]

mod game;
mod world;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use engine::config::Config;
use engine::log::Body;
use engine::watch::{Event, Fate};
use engine::{Engine, Phase, Playing, Races, World};
use proptest::prelude::*;
use serde_json::Value;

use game::Counting;
use world::{Fake, Store};

const CONFIG: &str = r#"{
"app": "counting", "players": ["one", "two", "three"], "deadline": "20m",
"pools": {"run": {"vms": 14, "copies": 48}, "seat": {"vms": 5, "copies": 16}},
"sets": {"fork": 2, "atOnce": 2},
"forks": {"turns": 30, "play": "2m", "calls": 12, "beam": 2, "plans": ["on"]}
}"#;

/// How many random races the suite plays: `PROPTEST_CASES`, or so `few` that it takes seconds.
fn cases(few: u32) -> u32 {
    let asked = std::env::var("PROPTEST_CASES").ok();
    asked.and_then(|n| n.parse().ok()).unwrap_or(few)
}

/// The seeds a planned race is played with, up to ten where many random ones are asked for.
fn seeds(few: u32) -> std::ops::Range<u64> {
    0..u64::from(cases(few).clamp(few, 10.max(few)))
}

const MINUTE: Duration = Duration::from_secs(60);

/// Runs `work` on a clock that waits for nothing.
fn clocked(work: impl Future<Output = ()>) {
    let mut runtime = tokio::runtime::Builder::new_current_thread();
    let runtime = runtime.enable_all().start_paused(true).build().unwrap();
    runtime.block_on(work);
}

/// The config for one seat.
fn of_one() -> String {
    CONFIG.replace(r#"["one", "two", "three"]"#, r#"["one"]"#)
}

/// The config for six seats.
fn of_six() -> String {
    let config = CONFIG.replace(r#""three""#, r#""three", "four", "five", "six""#);
    config.replace(r#""vms": 14, "copies": 48"#, r#""vms": 40, "copies": 96"#)
}

/// The config with more members.
fn with(config: &str, more: &str) -> String {
    let open = config.trim_end().trim_end_matches('}');
    format!("{open}, {more}}}")
}

fn world(fake: &Fake) -> World {
    World {
        vms: Arc::new(fake.clone()),
        sink: Arc::new(fake.clone()),
        watch: None,
    }
}

/// Plays a race on `fake` until it is won or `within` has passed, then stops it unless the process is to die there. The log
/// is `away` for its start, which does not count.
fn race(fake: &Fake, within: Duration, dies: bool, away: Duration) {
    clocked(async {
        let world = world(fake);
        let quiet = fake.state().pace.is_some();
        // What a process that died knew died with it.
        fake.state().vms.values_mut().for_each(|vm| vm.known = None);
        // One that hears nothing of the service exits, and is started again.
        let engine = loop {
            if let Ok(engine) = Engine::open(world.clone(), "test").await {
                break engine;
            }
        };
        assert_eq!(fake.vms(), 0, "a new engine leaves no VM of the one before it");
        fake.state().away = Some(tokio::time::Instant::now() + away);
        let config = if fake.state().solo { of_one() } else { CONFIG.to_owned() };
        let config = config.replace("20m", if quiet { "5h" } else { "20m" });
        let config = config.replace(
            r#"{"vms": 5"#,
            if fake.state().lone {
                r#"{"vms": 1"#
            } else {
                r#"{"vms": 5"#
            },
        );
        let config = with(&config, &format!(r#""together": {}"#, fake.state().together));
        let started = engine.start(Config::parse(&config).unwrap(), Counting::new(fake.clone()));
        let (run, done) = started.unwrap();
        let won = async {
            while !fake.state().won {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        };
        // A second engine, started by mistake while the first plays, does not sweep its VMs.
        let beside = async {
            tokio::time::sleep(away + Duration::from_secs(20)).await;
            fake.state().beside = true;
            // Nor does one that was given another log, which knows nothing of the race.
            let blind = World {
                sink: Arc::new(Fake::new(0, 0)),
                ..world.clone()
            };
            let there = fake.kept() > 0;
            let opened = Engine::open(blind.clone(), "test").await.is_ok();
            let ended = Engine::end(blind, "test", &run.id).await.is_ok();
            let over = !matches!(run.phase(), Phase::Live);
            // It can know of the race only by its VMs.
            assert!(
                !there || fake.kept() == 0 || !ended && (!opened || over),
                "an engine ended a race it knows nothing of"
            );
            // Before the race has a VM, the log may not know it yet.
            let there = fake.kept() > 0;
            let opened = Engine::open(world, "test").await;
            let over = !matches!(run.phase(), Phase::Live);
            assert!(!there || opened.is_err() || over, "two engines play in one namespace");
            fake.state().beside = false;
        };
        let _ = tokio::time::timeout(away + within, async { tokio::join!(won, beside) }).await;
        if !dies {
            // Every VM is one the run knows, but for those on their way: nobody else deletes what it forgot.
            let mut forgotten = 0;
            for _ in 0..600 {
                // One that is over has let go of all it had, or the last look says so.
                let Some(shown) = run.show().await else {
                    forgotten = 0;
                    break;
                };
                let used = &shown["pools"][0]["use"];
                let known = used["vms"].as_u64().unwrap() + used["copies"].as_u64().unwrap();
                forgotten = (fake.kept() as u64).saturating_sub(known);
                if forgotten == 0 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            assert_eq!(forgotten, 0, "VMs the run has forgotten");
            run.stop("request");
            fake.state().stops.notify_one();
            let bound = if fake.state().trouble == 0 { 20 } else { 240 };
            tokio::time::timeout(Duration::from_secs(bound), done)
                .await
                .expect("a stopped run lets go of everything")
                .unwrap();
        }
        fake.gone();
    });
}

/// How many dungeons were begun, and how each game ended that took each seat.
fn begun(fake: &Fake) -> (usize, BTreeMap<u64, Vec<String>>) {
    let (mut dungeons, mut seats, mut ends) = (BTreeSet::new(), BTreeMap::new(), BTreeMap::new());
    for row in fake.state().rows.values() {
        let Body::Event { kind, row: text, .. } = &row.body else {
            continue;
        };
        let value: Value = serde_json::from_str(text).unwrap();
        if *kind == "unit" {
            ends.insert(
                row.unit.clone(),
                value["end"]["reason"].as_str().unwrap_or_default().to_owned(),
            );
            if value["origin"] == "image" {
                dungeons.insert(row.unit.clone());
            }
        }
        if *kind == "seat" {
            let games: &mut Vec<_> = seats.entry(value["n"].as_u64().unwrap()).or_default();
            games.push(row.unit.clone());
        }
    }
    let ended = |games: Vec<_>| games.iter().map(|game| ends[game].clone()).collect();
    (
        dungeons.len(),
        seats.into_iter().map(|(n, games)| (n, ended(games))).collect(),
    )
}

/// Whether every number in a row can be read exactly as a float: readers refuse a row with any other, and with it the race.
fn exact(value: &Value) -> bool {
    match value {
        Value::Number(n) => n.as_f64().is_some_and(|n| n.abs() < (1_u64 << 53) as f64),
        Value::Array(all) => all.iter().all(exact),
        Value::Object(all) => all.values().all(exact),
        _ => true,
    }
}

/// Everything a reader relies on, in the rows of every race played on `fake`.
fn check(fake: &Fake) -> Result<bool, TestCaseError> {
    let state = fake.state();
    prop_assert!(
        state.wrong.is_empty(),
        "{:#?}",
        &state.wrong[..state.wrong.len().min(5)]
    );
    for row in state.rows.values() {
        let (Body::Event { row: text, .. } | Body::Feed { row: text, .. }) = &row.body;
        let value: Value = serde_json::from_str(text).unwrap();
        prop_assert!(exact(&value), "a number no reader takes: {}", text);
    }
    let mut seqs: BTreeMap<&str, u64> = BTreeMap::new();
    // Each game's last feed row, and its last word on itself.
    let (mut fed, mut units): (BTreeMap<&str, u64>, BTreeMap<&str, Value>) = Default::default();
    let mut last: BTreeMap<&str, (String, &str)> = BTreeMap::new();
    for ((owner, _, _, _), row) in &state.rows {
        let Body::Event {
            seq, kind, row: text, ..
        } = &row.body
        else {
            continue;
        };
        let before = seqs.insert(owner, *seq).unwrap_or(0);
        prop_assert_eq!(*seq, before + 1, "the events of {} have a gap", owner);
        let value: Value = serde_json::from_str(text).unwrap();
        last.insert(owner, (value["state"].as_str().unwrap_or_default().into(), kind));
        // A race here is over before any game may be given up on for its VM, or any seat begins a dungeon of its own.
        prop_assert!(
            !text.contains("s: it waited for its VM"),
            "{} was given up on: {}",
            row.unit,
            text
        );
        if *kind == "seat" && value["why"] == "start" && value["n"] != 1 {
            let begun = units.get(&*row.unit).map(|unit| unit["origin"] == "image");
            prop_assert!(begun != Some(true), "{} began a dungeon of its own", row.unit);
        }
        // A line that died is not taken over by one that stands behind another that it could have been, unless its rules could not
        // say.
        if state.trouble == 0
            && *kind == "adoption"
            && value["by"] == "inherit"
            && units[&*row.unit]["end"]["died"] == true
        {
            let at = |game: &Value| game["rank"][1].as_u64().unwrap_or(0);
            let (line, all) = (at(&value["line"]), value["candidates"].as_array().unwrap());
            let ahead = |game: &Value| at(game) > line + game::AHEAD;
            let could = |game: &&Value| {
                let name = game["game"].as_str().unwrap();
                ahead(game)
                    && !at(game).is_multiple_of(5)
                    && units.get(name).is_some_and(|unit| unit["state"] == "live")
            };
            let chosen = all.iter().find(|game| game["game"] == value["chosen"]).unwrap();
            prop_assert!(
                ahead(chosen) || !all.iter().any(|game| could(&game)),
                "the best fork was ended: {}",
                value
            );
        }
        if *kind == "unit" {
            if !units.contains_key(&*row.unit) {
                fed.insert(&row.unit, value["from"]["n"].as_u64().unwrap_or(0));
            }
            units.insert(&row.unit, value);
        }
    }
    prop_assert!(
        last.values().all(|end| *end == ("stopped".into(), "run")),
        "a race has no end: {:?}",
        last
    );
    prop_assert!(units.values().all(|unit| unit["state"] == "ended"), "a game has no end");
    for ((_, _, unit, n), row) in &state.rows {
        let Body::Feed { row: text, .. } = &row.body else {
            continue;
        };
        // A row says the number its game stood at, so a fork whose feed's place was of another moment than its VM shows here.
        prop_assert_eq!(text, &world::row(*n), "{}'s row {} is another moment's", unit, n);
        let before = fed.insert(unit, *n);
        prop_assert_eq!(before, Some(n - 1), "the feed of {} has a gap", unit);
    }
    Ok(units.values().any(|unit| {
        unit["end"]["outcome"]
            .as_str()
            .is_some_and(|end| end.starts_with("won: "))
    }))
}

/// Races follow one another with nobody watching. A stop while none played once held nothing, and a race whose end the log was
/// away for kept its readers for good.
#[test]
fn races_follow_one_another_until_they_are_stopped() {
    let fake = Fake::new(3, 0);
    // Too slow to win within a minute, or later within the deadline.
    fake.state().pace = Some(Duration::from_secs(5));
    race(&fake, MINUTE, true, Duration::ZERO);
    clocked(async {
        // The log is away as this engine closes the race of the one before.
        fake.state().away = Some(tokio::time::Instant::now() + MINUTE * 4);
        let world = world(&fake);
        let engine = Engine::open(world.clone(), "test").await.unwrap();
        let config = with(&of_one(), r#""repeat": true, "repeatAfter": "12m""#).replace("20m", "3m");
        let rules = fake.clone();
        let races = Arc::new(Races::new(engine, move |_| {
            Ok((Config::parse(&config)?, Counting::new(rules.clone())))
        }));
        let repeats = races.clone();
        let repeats = tokio::spawn(async move { repeats.repeat().await });
        let live = |run: &Playing| run.phase() == Phase::Live;
        let ended = |run: &Playing, by: &str| run.phase() == Phase::Stopped(by.into());
        let after = async |minutes: u32, count: usize| {
            tokio::time::sleep(MINUTE * minutes).await;
            let all = races.all().await;
            assert_eq!(all.len(), count, "after {minutes} minutes more");
            all.last().cloned()
        };

        let open = async || world.sink.unfinished("test").await.unwrap();
        assert_eq!(open().await.len(), 1);
        assert!(after(11, 0).await.is_none());
        assert!(open().await.is_empty(), "the race of the process before has no end");
        let first = after(2, 1).await.unwrap();
        assert!(live(&first));
        // The log is away from before its end until after the next was due.
        fake.state().away = Some(tokio::time::Instant::now() + MINUTE * 17);
        assert!(ended(&after(5, 1).await.unwrap(), "deadline"));
        assert!(!open().await.is_empty());
        after(11, 1).await;
        // It comes once the first has its end, which takes a try or two.
        let next = async {
            while races.all().await.len() < 2 {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        };
        tokio::time::timeout(MINUTE * 8, next).await.expect("another race");
        let second = after(1, 2).await.unwrap();
        assert!(live(&second));
        let left = open().await;
        assert!(left.iter().all(|run| run.owner == second.id), "{} has no end", first.id);

        // A stop holds the next: between two runs, and of one that plays. One started by hand lets them go on.
        assert!(ended(&after(5, 2).await.unwrap(), "deadline"));
        assert_eq!(races.stop(&second.id, true).await, Some(true));
        after(60, 2).await;
        let third = races.start(None).await.ok().unwrap();
        assert!(live(&after(1, 3).await.unwrap()));
        fake.state().away = Some(tokio::time::Instant::now() + MINUTE * 5);
        assert_eq!(races.stop(&third.id, true).await, Some(true));
        assert!(ended(&after(60, 3).await.unwrap(), "request"));
        assert!(open().await.is_empty(), "a held run has no end");
        let fourth = races.start(None).await.ok().unwrap();
        while live(&fourth) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        // Its last rows land after it has given them up. Closed before that, it has two ends under the same numbers.
        fake.state().lag = MINUTE * 3 / 2;
        after(2, 4).await;
        fake.state().lag = Duration::ZERO;
        assert!(ended(&after(5, 4).await.unwrap(), "deadline"));
        assert_eq!(fake.state().wrong, Vec::<String>::new());
        assert!(open().await.is_empty());
        // An older one holds nothing.
        assert_eq!(races.stop(&first.id, true).await, Some(false));
        assert!(live(&after(7, 5).await.unwrap()));

        // One started by hand while the log is asked which runs have no end has none yet, and plays on. The next waits for it,
        // even if it is over before the log answers.
        fake.state().slow = MINUTE * 4;
        let asked = fake.state().asked;
        while fake.state().asked == asked {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        assert!(races.start(None).await.is_ok());
        assert!(live(&after(1, 6).await.unwrap()));
        // Closed as it played, it would have written its next events over that end.
        assert_eq!(fake.state().wrong, Vec::<String>::new());
        fake.state().slow = Duration::ZERO;
        after(12, 6).await;
        let last = after(4, 7).await.unwrap();
        assert!(live(&last));

        // One stopped for its own sake holds nothing.
        assert_eq!(races.stop(&last.id, false).await, Some(false));
        assert!(ended(&after(11, 7).await.unwrap(), "request"));
        assert!(live(&after(2, 8).await.unwrap()));

        // The process is to stop: this one ends by itself if it is soon enough, and none follows.
        races.close(MINUTE * 10).await;
        assert!(ended(&after(60, 8).await.unwrap(), "deadline"));
        assert!(races.start(None).await.is_err());
        assert!(repeats.is_finished());
        assert_eq!(fake.vms(), 0, "a VM was left");
    });
}

/// A process that is to stop may have a race that goes on for longer than anybody waits.
#[test]
fn a_race_that_outlasts_its_process_ends_for_it() {
    let fake = Fake::new(4, 0);
    fake.state().pace = Some(Duration::from_secs(5));
    clocked(async {
        let engine = Engine::open(world(&fake), "test").await.unwrap();
        let rules = fake.clone();
        let races = Races::new(engine, move |_| {
            Ok((Config::parse(CONFIG)?, Counting::new(rules.clone())))
        });
        let run = races.start(None).await.ok().unwrap();
        tokio::time::sleep(MINUTE).await;
        assert!(fake.vms() > 0);
        races.close(MINUTE / 2).await;
        run.over().await;
        assert_eq!(run.phase(), Phase::Stopped("shutdown".into()));
        assert_eq!(fake.vms(), 0, "a VM was left");
    });
    check(&fake).unwrap();
}

/// VMs live for two hours unless the run renews them, and a race may last a day.
#[test]
fn a_quiet_race_keeps_its_vms() {
    let fake = Fake::new(2, 0);
    (fake.state().solo, fake.state().pace) = (true, Some(Duration::from_secs(40)));
    race(&fake, MINUTE * 130, false, Duration::ZERO);
    check(&fake).unwrap();
    let oldest = fake.state().oldest;
    assert!(oldest > MINUTE * 122, "no VM lived for long: {oldest:?}");
    assert_eq!(fake.vms(), 0, "a VM was left");
}

/// Every race plays the first dungeon it is given, unless nothing of it can be stored, and every seat goes on.
#[test]
fn a_race_keeps_to_its_first_dungeon() {
    use Store::*;
    let dies = [&["walk", "die"][..], &["walk"; 400]].concat();
    let late = [&["walk"; 150][..], &["keep"], &["walk"; 400]].concat();
    let early = [&["walk", "keep"][..], &["walk"; 1000]].concat();
    #[rustfmt::skip]
    let cases = [
        ("the start is never stored, and a later point is", &["walk", "keep"][..], &[Fails][..], 1),
        ("the start fails at once, and its game ends while its next point is stored", &["walk", "keep", "die"], &[Refuses, Keeps], 1),
        ("the start is gone, and two seats wait for the next", &dies, &[Loses, Keeps], 2),
        ("the same, and the run stops as they wait", &dies, &[Loses, Stops], 2),
        ("a VM made from the start is deleted, and seat 1 plays on", &late, &[Trips], 1),
        ("the start takes too long to be stored, and a later point is", &early, &[Crawls], 1),
    ];
    for (what, script, stores, dungeons) in cases {
        for seed in seeds(1) {
            let fake = Fake::new(seed, 0);
            fake.state().lone = true;
            // At full speed its games write their feeds faster than these VMs are read, and then take long to end.
            fake.state().pace = Some(Duration::from_millis(300));
            fake.plan(script, stores);
            let stops = stores.contains(&Stops);
            let within = match stores {
                [.., Stops] => 65,
                [Crawls] => 200,
                _ => 110,
            };
            race(&fake, Duration::from_secs(within), false, Duration::ZERO);
            check(&fake).unwrap();
            let (begun, seats) = begun(&fake);
            assert_eq!(begun, dungeons, "{what}, seed {seed}: {seats:?}");
            let plays = |ends: &Vec<String>| {
                ends.last()
                    .is_some_and(|end| end == "request" || end.starts_with("won: "))
            };
            let all = seats.len() == 3 && seats.values().all(plays);
            assert!(all || stops, "{what}, seed {seed}: {seats:?}");
        }
    }
}

/// Two games whose VMs had failed once stood still for a minute: the rules waited for copies of them
/// that could not come. The game of every seat fails here as its rules wait, and each seat goes on from its point at once.
#[test]
fn a_game_whose_vm_fails_ends_at_once() {
    let fake = Fake::new(7, 0);
    clocked(async {
        fake.state().pace = Some(Duration::from_secs(2));
        let world = world(&fake);
        let engine = Engine::open(world, "test").await.unwrap();
        let config = Config::parse(CONFIG).unwrap();
        let (run, _done) = engine.start(config, Counting::new(fake.clone())).unwrap();
        tokio::time::sleep(MINUTE * 2).await;
        // Longer than a game may stand still.
        fake.state().pace = Some(MINUTE * 30);
        tokio::time::sleep(Duration::from_secs(10)).await;
        let failed = fake.fail_games();
        assert!(failed.len() >= 3, "{failed:?}");
        tokio::time::sleep(Duration::from_secs(8)).await;
        let held = failed.iter().filter(|vm| fake.state().vms.contains_key(*vm)).count();
        assert_eq!(
            (held, fake.games().len()),
            (0, 3),
            "VMs that failed and are held, and games"
        );
        run.stop("request");
        run.over().await;
    });
    check(&fake).unwrap();
}

/// With an older image than the rules are for they would hear the feed, or nothing, and each race would last until it was given up
/// on. Two slow VMs would have held all races just so, though the image is good.
#[test]
fn a_race_stops_for_its_image_and_not_for_two_slow_vms() {
    for image in [true, false] {
        let fake = Fake::new(3, 0);
        fake.state().blind = Some(image);
        clocked(async {
            let engine = Engine::open(world(&fake), "test").await.unwrap();
            let (run, _done) = engine
                .start(Config::parse(CONFIG).unwrap(), Counting::new(fake.clone()))
                .unwrap();
            let ended = tokio::time::timeout(Duration::from_secs(20), run.over()).await;
            if image {
                ended.expect("it goes on");
            } else {
                run.stop("test");
                run.over().await;
            }
            let unfit = Phase::Stopped("its game image cannot be played".into());
            assert_eq!(run.phase() == unfit, image);
            assert_eq!(fake.state().created == 2, image, "{} VMs", fake.state().created);
        });
        check(&fake).unwrap();
        assert_eq!(fake.vms(), 0, "a VM was left");
    }
}

/// A sixth seat once got no VM for 5 minutes: five forks had taken their seats by their wins, and the
/// hosts of those five were kept from it for good.
#[test]
fn a_seat_that_loses_its_game_after_the_others_won_goes_on() {
    let fake = Fake::new(1, 0);
    (fake.state().sixth, fake.state().pace) = (Some(Default::default()), Some(Duration::from_millis(300)));
    clocked(async {
        let engine = Engine::open(world(&fake), "test").await.unwrap();
        let config = Config::parse(&of_six()).unwrap();
        let (run, _done) = engine.start(config, Counting::new(fake.clone())).unwrap();
        let _ = tokio::time::timeout(MINUTE * 2, run.over()).await;
        assert_eq!(run.phase(), Phase::Stopped("every seat won".into()));
    });
    check(&fake).unwrap();
    // Each seat's first, and the sixth's second.
    assert_eq!(fake.state().created, 7, "VMs were turned down");
}

/// A seat that shares a host is slow, and one with no VM stalls its race.
#[test]
fn seats_that_get_no_host_of_their_own_play() {
    let fake = Fake::new(2, 0);
    (fake.state().crowds, fake.state().pace) = (true, Some(Duration::from_secs(1)));
    clocked(async {
        let engine = Engine::open(world(&fake), "test").await.unwrap();
        let config = Config::parse(&of_six()).unwrap();
        let (run, _done) = engine.start(config, Counting::new(fake.clone())).unwrap();
        tokio::time::sleep(MINUTE).await;
        assert_eq!(fake.games().len(), 6, "seats that play");
        run.stop("request");
        run.over().await;
    });
    check(&fake).unwrap();
    // The first seat keeps its first, and the others the fifth.
    assert_eq!(fake.state().created, 1 + 5 * 5);
}

/// The first to climb keeps its host only while it plays. One that was over, or a fork that was refused another call, kept it for
/// 10 s more, in which the next game of its seat had no copies.
#[test]
fn a_seat_waits_for_no_game_that_is_over() {
    let climbs = ["nest"; 400];
    for (ends, few) in [(&["keep", "nest", "die"][..], 1), (&["keep", "fork"], 3)] {
        for seed in seeds(few) {
            let fake = Fake::new(seed, 0);
            fake.state().lone = ends.contains(&"die");
            fake.state().stopping = Duration::from_secs(8);
            fake.plan(&[ends, &climbs].concat(), &[]);
            clocked(async {
                let config = of_one().replace(r#""calls": 12"#, r#""calls": 3"#);
                let engine = Engine::open(world(&fake), "test").await.unwrap();
                let started = engine.start(Config::parse(&config).unwrap(), Counting::new(fake.clone()));
                tokio::time::sleep(MINUTE).await;
                let (run, _) = started.unwrap();
                run.stop("request");
                run.over().await;
            });
            check(&fake).unwrap();
        }
    }
}

/// One hero for every seat until it has come some way is worth 20 s a race only if they then do go on from there, each with a feed
/// of its own that begins where they parted.
#[test]
fn seats_that_keep_one_hero_part_from_it() {
    let mut kept = 0;
    let seeds = seeds(3);
    for seed in seeds.clone() {
        let fake = Fake::new(seed, 0);
        (fake.state().lone, fake.state().together) = (true, true);
        fake.plan(&["search", "keep"].repeat(400), &[]);
        race(&fake, Duration::from_secs(300), false, Duration::ZERO);
        assert!(check(&fake).unwrap(), "nobody won");
        let (mut parted, mut lost) = (BTreeMap::new(), u64::MAX);
        for row in fake.state().rows.values() {
            if let Body::Event {
                kind: "unit",
                seat,
                seq,
                row: text,
            } = &row.body
            {
                let unit: Value = serde_json::from_str(text).unwrap();
                if *seat > 1 {
                    let up = unit["vms"]["game"].is_string();
                    parted
                        .entry(row.unit.clone())
                        .or_insert((*seq, unit["from"]["n"].as_u64(), up));
                } else if row.unit.ends_with("-1") && unit["state"] == "ending" {
                    lost = *seq;
                }
            }
        }
        let parted: Vec<_> = parted.into_values().take(2).collect();
        assert!(
            // With its hero lost before that, nobody has come as far.
            matches!(parted[..], [(at, Some(a), _), (_, Some(b), _)] if a == b && (a >= game::GOAL / 3 || lost < at)),
            "seed {seed}: {parted:?}"
        );
        kept += parted.iter().filter(|(_, _, up)| *up).count();
    }
    // A seat that is late restores the point. The others have their VMs as they begin.
    let all = 2 * seeds.end as usize;
    assert!(4 * kept >= 3 * all, "{kept} of {all} seats went on in the VM they had");
}

/// Seats that kept one hero have no game of their own when something goes wrong, and none may wait long for one or begin another
/// dungeon.
#[test]
fn seats_that_kept_one_hero_go_on_whatever_becomes_of_it() {
    use Store::*;
    // Turns that follow one another at once, so that they part after some 50, or as soon as they may.
    let once = [&["long"; 48][..], &["keep"], &["long"; 4000]].concat();
    let more = [&once[..49], &["long"; 6], &["keep"; 4], &["long"; 4000]].concat();
    let third = game::GOAL / 3;
    let often = ["keep"; 4000];
    #[rustfmt::skip]
    let cases = [
        ("where they parted takes too long to be stored, and a seat has lost its VM", &once[..], &[Trips, Crawls][..], None, 1200, 160, 0),
        ("it takes long, and no newer point is stored", &once, &[Trips, Drags], None, 1200, 160, third),
        ("it takes too long, and a newer point is stored", &more, &[Trips, Crawls], None, 1200, 120, third),
        ("the start is stored after they parted", &once, &[Keeps], None, 200, 60, third),
        ("the start is never stored", &once, &[Crawls], None, 200, 60, third),
        ("the hero's VM says nothing more as a point is kept", &often, &[], Some(20), 200, 60, 0),
        ("the same, and the run stops as it is given up", &often, &[], Some(20), 200, 28, 0),
        ("the same as they part", &often, &[], Some(third), 200, 180, 0),
    ];
    for (what, script, stores, stops_at, pace, within, from) in cases {
        for seed in seeds(1) {
            let fake = Fake::new(seed, 0);
            fake.plan(script, stores);
            {
                let mut state = fake.state();
                (state.lone, state.together, state.stops_at) = (true, true, stops_at);
                state.pace = Some(Duration::from_millis(pace));
            }
            race(&fake, Duration::from_secs(within), false, Duration::ZERO);
            check(&fake).unwrap();
            if within < 45 {
                continue;
            }
            let (dungeons, seats) = begun(&fake);
            assert_eq!((dungeons, seats.len()), (1, 3), "{what}, seed {seed}: {seats:?}");
            let plays = |ends: &Vec<String>| ends.last().is_some_and(|end| end == "request");
            assert!(seats.values().all(plays), "{what}, seed {seed}: {seats:?}");
            for row in fake.state().rows.values() {
                if let Body::Event {
                    kind: "unit",
                    seat: 2..,
                    row: text,
                    ..
                } = &row.body
                {
                    let unit: Value = serde_json::from_str(text).unwrap();
                    assert!(unit["from"]["n"].as_u64() >= Some(from), "{what}, seed {seed}: {text}");
                }
            }
        }
    }
}

/// The rules here ask for copies, forks and points whether they may or not.
#[test]
fn rules_that_may_not_copy_get_no_copy_and_no_second_game() {
    for script in [
        &["search", "nest", "keep", "fork", "long", "search", "die"][..],
        &["keep", "fork", "restore"],
        &["keep"],
    ] {
        let fake = Fake::new(5, 0);
        fake.state().alone = true;
        fake.plan(&[script, &["search", "keep", "fork"].repeat(200)].concat(), &[]);
        clocked(async {
            let engine = Engine::open(world(&fake), "test").await.unwrap();
            let rules = || Counting::new(fake.clone());
            assert!(engine.start(Config::parse(CONFIG).unwrap(), rules()).is_err());
            let config = of_one();
            let (run, _done) = engine.start(Config::parse(&config).unwrap(), rules()).unwrap();
            tokio::time::timeout(MINUTE * 10, run.over()).await.expect("it ends");
            let Phase::Stopped(by) = run.phase() else { panic!() };
            let ends = [
                "its game ended: it lost count",
                "its game ended: restore: it went the wrong way",
                "every seat won",
            ];
            assert!(
                by == ends[if script.len() == 1 {
                    2
                } else {
                    usize::from(script.len() == 3)
                }],
                "{by}"
            );
        });
        check(&fake).unwrap();
        let state = fake.state();
        assert_eq!((state.created, state.made_of), (1, 0), "games, and forks and snapshots");
        let told = |row: &engine::log::Row| {
            matches!(
                row.body,
                Body::Event {
                    kind: "point" | "round" | "respawn",
                    ..
                }
            )
        };
        assert!(!state.rows.values().any(told));
    }
}

/// Every copy that is asked for comes to an end that a watcher is told of, and what is told agrees with the record.
#[test]
fn a_watcher_can_count() {
    let mut all = (0, 0, 0);
    for seed in seeds(2) {
        let fake = Fake::new(seed, seed as u32 % 5);
        let (tell, mut told) = tokio::sync::mpsc::channel(100_000);
        clocked(async {
            let world = World {
                watch: Some(tell),
                ..world(&fake)
            };
            let engine = loop {
                if let Ok(engine) = Engine::open(world.clone(), "test").await {
                    break engine;
                }
            };
            drop(world);
            let (run, _done) = engine
                .start(Config::parse(CONFIG).unwrap(), Counting::new(fake.clone()))
                .unwrap();
            let _ = tokio::time::timeout(MINUTE * 2, run.over()).await;
            run.stop("request");
            run.over().await;
        });
        // Of each set: asked for, landed, lost before that or after, lost in their games' ends, and picked.
        let mut sets: BTreeMap<(u32, u64), [usize; 4]> = BTreeMap::new();
        let (mut born, mut ended, mut last) = (0, 0, Duration::ZERO);
        let (mut kept, mut picks) = (BTreeSet::new(), 0);
        while let Ok(event) = told.try_recv() {
            match event {
                Event::Copies { game, set, n, .. } => sets.entry((game, set)).or_default()[0] += n,
                Event::Landed { game, set, n, .. } => sets.entry((game, set)).or_default()[1] += n,
                Event::Lost { game, set, n, how, .. } => {
                    assert!(how != Fate::Died, "no copy's game ends here");
                    sets.entry((game, set)).or_default()[2] += n;
                }
                Event::Picked { game, set, .. } => {
                    picks += 1;
                    sets.entry((game, set)).or_default()[3] += 1;
                }
                Event::Born { at, .. } => (born, last) = (born + 1, last.max(at)),
                Event::Ended { .. } => ended += 1,
                Event::Kept { point, .. } => drop(kept.insert(point)),
                Event::Restored { point, .. } => assert!(kept.contains(&point), "{point} was not kept"),
                Event::Stands { said, turn, .. } => assert_eq!(said, format!("at {turn}")),
                Event::Won { .. } | Event::Stuck { .. } => {}
            }
        }
        assert_eq!(born, ended, "games, and their ends");
        assert!(last < MINUTE * 3, "{last:?}");
        all = (all.0 + born, all.1 + sets.len(), all.2 + picks);
        for (of, [asked, landed, lost, picked]) in sets {
            assert!(
                asked == lost + picked && landed <= asked && picked <= 1,
                "{of:?}: {asked} {landed} {lost} {picked}"
            );
        }
    }
    assert!(all.0 > 6 && all.1 > 10 && all.2 > 5, "games, sets and picks: {all:?}");
}

proptest! {
    #![proptest_config(ProptestConfig { cases: cases(6), failure_persistence: None, ..ProptestConfig::default() })]

    /// Would have caught forks whose game was one call later than their state, the seat that got no VM
    /// for four hours once a request had failed, the rounds that stopped runs left open, and the forks that
    /// held a place for 40 s without a VM.
    /// `PROPTEST_CASES=1000` in a release build takes a few minutes, and is worth it after a change of who does what when.
    #[test]
    fn no_race_loses_count(seed: u64, trouble in 0u32..5, dies in proptest::option::of(1u64..100), within in 5u64..90, away: bool, trip: Option<bool>, together: bool) {
        let fake = Fake::new(seed, trouble);
        fake.state().together = together;
        if let Some(after) = dies {
            race(&fake, Duration::from_millis(after * 500), true, Duration::ZERO);
        }
        // The first game ends before the run's start is stored.
        if let Some(can) = trip {
            fake.plan(&["walk", "die"], &[if can { Store::Keeps } else { Store::Fails }]);
        }
        race(&fake, Duration::from_secs(within), false, Duration::from_secs(if away { 200 } else { 0 }));
        prop_assert_eq!(fake.vms(), 0, "a VM was left");
        check(&fake)?;
        if let (Some(can), 0, None, 60..) = (trip, trouble, dies, within) {
            let (dungeons, seats) = begun(&fake);
            // A fork may have played what was planned for it.
            let plays = seats[&1].len() == 1 && seats[&1][0] == "request";
            prop_assert!(seats[&1].len() > 1 || plays, "seat 1 did not go on");
            prop_assert!(!can || (dungeons, seats.len()) == (1, 3), "{} dungeons, and the seats {:?}", dungeons, seats);
        }
    }
}
