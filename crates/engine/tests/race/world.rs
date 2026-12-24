//! A service of VMs and a log in memory, which answer late, fail, and keep on when the engine dies. The game they
//! hold is a number: each move adds one to it and writes a feed row that says it, so a game's state, its feed's place and its VM
//! are of one moment just when they are the same number.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use engine::log::{Body, LastGame, Row, Sink, Unfinished};
use engine::vms::{Forked, Heard, Id, Labels, NewFork, NewSnapshot, NewVm, Output, Snapshot, VmError, Vms};
use futures::future::join_all;
use rand::rngs::SmallRng;
use rand::{Rng, SeedableRng};
use serde_json::{Value, json};
use tokio::sync::Notify;
use tokio::time::{Instant, sleep};

/// The feed row a game writes as it comes to stand at `n`.
pub fn row(n: u64) -> String {
    format!("{{\"k\":\"n\",\"t\":{n},\"n\":{n}}}")
}

/// A row of the player's view.
pub const VIEW: &str = "{\"k\":\"view\"}\n";
/// How many hosts there are.
const HOSTS: usize = 6;
const FOREIGN: [&str; 2] = ["foreign", "other"];

/// Rows a feed segment holds.
const SEGMENT: usize = 7;
/// How soon a fork that never comes up is let go of, and a game whose VM has failed is given up.
const SOON: Duration = Duration::from_secs(30);

#[derive(Clone, Default)]
struct Game {
    moves: u64,
    /// Its feed's segments; one read and deleted is empty.
    feed: Vec<Arc<Vec<u64>>>,
    /// The VM its start or after-fork command ran in.
    tended: Id,
    asked: Asked,
    /// The VM whose rules were told all of the player's view.
    told: Id,
    /// The VM it was stopped in. It is no game any more.
    over: Id,
    /// The last of its rows that was read.
    read: u64,
}

/// What a game was asked and answered, by the ids of the requests, the newest first. A copy knows what its source was asked.
#[derive(Clone, Default)]
struct Asked(Option<Arc<(String, Vec<u8>, Asked)>>);

impl Asked {
    fn get(&self, id: &str) -> Option<&Vec<u8>> {
        let mut at = &self.0;
        while let Some(one) = at {
            if one.0 == id {
                return Some(&one.1);
            }
            at = &one.2.0;
        }
        None
    }

    fn insert(&mut self, id: String, answer: Vec<u8>) {
        self.0 = Some(Arc::new((id, answer, self.clone())));
    }
}

impl Game {
    /// Makes a move, and writes its row.
    fn plays(&mut self) {
        self.moves += 1;
        let full = |segment: &Arc<Vec<u64>>| self.moves as usize / SEGMENT >= self.feed.len() && !segment.is_empty();
        if self.feed.last().is_none_or(full) {
            self.feed.push(Arc::default());
        }
        Arc::make_mut(self.feed.last_mut().unwrap()).push(self.moves);
    }
}

pub struct Machine {
    labels: Labels,
    host: usize,
    /// The VM that it comes from by forks, or itself.
    root: Id,
    /// None until it runs.
    game: Option<Game>,
    failed: bool,
    /// When it is deleted if nobody renews it.
    until: Instant,
    born: Instant,
    /// Whether it is a round's fork that never comes up, and never says so.
    lost: bool,
    /// Whether it has failed for good, though it has run, and since when somebody knows.
    dead: bool,
    pub known: Option<Instant>,
    /// Whether work in it never ends, and so holds it for as long as whoever asked waits.
    hangs: bool,
    /// Whether it was asked to be deleted.
    dying: bool,
    changed: Arc<Notify>,
}

impl Machine {
    fn new(labels: Labels, host: usize, expires: SystemTime) -> Self {
        Self {
            labels,
            host,
            root: Id::new(),
            game: None,
            failed: false,
            // By this test's clock, which runs ahead of the world's.
            until: Instant::now() + expires.duration_since(SystemTime::now()).unwrap(),
            born: Instant::now(),
            lost: false,
            dead: false,
            known: None,
            hangs: false,
            dying: false,
            changed: Arc::default(),
        }
    }
}

/// Dice, of a seed.
pub struct Dice(pub SmallRng);

impl Default for Dice {
    fn default() -> Self {
        Self(SmallRng::seed_from_u64(0))
    }
}

#[derive(Default)]
pub struct State {
    pub dice: Dice,
    /// How many requests in a hundred go wrong.
    pub trouble: u32,
    made: u64,
    pub vms: BTreeMap<Id, Machine>,
    /// The games copied on each host, in turn.
    copied: BTreeMap<usize, Vec<Id>>,
    snapshots: BTreeMap<Id, Game>,
    /// Whether the rules may use no copies and no points.
    pub alone: bool,
    /// How many forks and snapshots were asked for.
    pub made_of: usize,
    pub rows: BTreeMap<(String, &'static str, String, u64), Row>,
    pub wrong: Vec<String>,
    /// Whether readers were told of a win.
    pub won: bool,
    /// How long a turn takes in a race that nobody is to win.
    pub pace: Option<Duration>,
    /// What the first turns are to do, whatever they are asked.
    script: VecDeque<&'static str>,
    /// How the first points are stored, each in 30 s.
    stores: VecDeque<Store>,
    /// The VM of each snapshot that is being stored: a service may read one of a VM at a time, and its forks wait for the second.
    storing: BTreeMap<Id, Id>,
    /// Told when the run is to stop.
    pub stops: Arc<Notify>,
    /// How many VMs were asked for from a snapshot that is gone. Each fails 10 s after the one before.
    missed: u32,
    /// Whether the next VM made from a snapshot is deleted as it comes up.
    trips: bool,
    /// Whether there is one seat.
    pub solo: bool,
    /// Whether its games write no feed.
    pub mute: bool,
    /// Whether no game may wait for one that does not play. One may for a while, whose forks or point are being made.
    pub strict: bool,
    /// Whether games are never forked.
    pub lone: bool,
    /// Whether the seats keep one hero until it has come some way.
    pub together: bool,
    /// Whether nobody tells it: the image, whose server knows of none, or the first two VMs alone, which are too slow.
    pub blind: Option<bool>,
    /// Whether a second engine starts. Before anybody knows of the race, or once that ends, it sweeps VMs that are still read.
    pub beside: bool,
    /// Whether every VM goes to the same host, whatever it is to be kept off.
    pub crowds: bool,
    /// Whether every seat but the sixth is won by a fork's first turn, and that one's game dies then, and wins the next time. Which
    /// have won, and whether it has died.
    pub sixth: Option<(BTreeSet<u16>, bool)>,
    /// How many VMs were made that are no fork's.
    pub created: usize,
    /// How many of each seat's games play now.
    pub playing: BTreeMap<u16, usize>,
    /// How long a game that is over takes to stop.
    pub stopping: Duration,
    /// The VM of the first game, and the number from which on it answers nothing that is asked of that game.
    first: Option<Id>,
    pub stops_at: Option<u64>,
    /// Until when the log is away.
    pub away: Option<Instant>,
    /// How long it takes to write rows, which it does though whoever sent them has left.
    pub lag: Duration,
    /// How long it takes to say which runs have no end, and how often it was asked.
    pub slow: Duration,
    pub asked: usize,
    /// How long the VM lived that lived longest.
    pub oldest: Duration,
}

/// What comes of storing a point.
#[derive(Clone, Copy, PartialEq)]
pub enum Store {
    Keeps,
    Fails,
    /// It fails at once.
    Refuses,
    /// It says it did, and the snapshot is gone.
    Loses,
    /// It keeps the point, and the first VM made from it is deleted as it comes up.
    Trips,
    /// It takes 45 s.
    Drags,
    /// It takes 1000 s.
    Crawls,
    /// It fails as the run is told to stop.
    Stops,
}

#[derive(Clone)]
pub struct Fake(pub Arc<Mutex<State>>);

impl Fake {
    pub fn new(seed: u64, trouble: u32) -> Self {
        // VMs of others on the same account, which outlive every race here: another program's, and another engine's.
        let foreign = |id: &str, labels: &[(&'static str, &str)]| {
            let labels = labels.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
            let vm = Machine::new(labels, HOSTS, SystemTime::now() + Duration::from_secs(1 << 30));
            (id.to_owned(), vm)
        };
        let vms = BTreeMap::from([
            foreign(FOREIGN[0], &[("namespace", "test")]),
            foreign(FOREIGN[1], &[("namespace", "other"), ("engine", "rust")]),
        ]);
        Self(Arc::new(Mutex::new(State {
            dice: Dice(SmallRng::seed_from_u64(seed)),
            trouble,
            vms,
            ..State::default()
        })))
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// How many VMs there are of the engine's. Others' are never its to delete.
    pub fn vms(&self) -> usize {
        let state = self.state();
        assert!(
            FOREIGN.iter().all(|id| state.vms.contains_key(*id)),
            "another's VM was deleted"
        );
        state.vms.len() - FOREIGN.len()
    }

    /// How many of them nobody has asked to delete, though nothing in them hangs.
    pub fn kept(&self) -> usize {
        self.state().vms.values().filter(|vm| !vm.dying && !vm.hangs).count() - FOREIGN.len()
    }

    /// What the next turn is to do instead of what it is asked.
    pub fn scripted(&self) -> Option<&'static str> {
        self.state().script.pop_front()
    }

    /// Has the next race's first turns and stores go so.
    pub fn plan(&self, script: &[&'static str], stores: &[Store]) {
        let mut state = self.state();
        (state.script, state.stores) = (script.iter().copied().collect(), stores.iter().copied().collect());
    }

    /// The process is gone, and nobody sees in time to what it left.
    pub fn gone(&self) {
        let state = &mut *self.state();
        for vm in state.vms.values_mut() {
            vm.lost = false;
            vm.game.iter_mut().for_each(|game| game.over.clear());
        }
    }

    pub fn wrong(&self, what: String) {
        self.state().wrong.push(what);
    }

    fn chance(&self, percent: u32) -> bool {
        self.state().dice.0.random_ratio(percent.min(100), 100)
    }

    /// A while, mostly short and now and then long.
    async fn late(&self) {
        let ms = match self.chance(5) {
            true => self.state().dice.0.random_range(100..3000),
            false => self.state().dice.0.random_range(1..60),
        };
        sleep(Duration::from_millis(ms)).await;
    }

    fn write(&self, rows: &[Row]) {
        let mut state = self.state();
        for row in rows {
            if let Body::Event { kind: "unit", row, .. } = &row.body
                && row.contains(r#""state":"ending""#)
                && let unit = serde_json::from_str::<Value>(row).unwrap()
                && let Some(vm) = unit["vms"]["game"].as_str()
                && let Some(known) = state.vms.get(vm).and_then(|vm| vm.known)
                && known.elapsed() > SOON
            {
                let long = known.elapsed().as_secs();
                state
                    .wrong
                    .push(format!("the game in {vm} went on for {long} s after it had failed"));
            }
            let key = match &row.body {
                Body::Event { seq, row: text, .. } => {
                    state.won |= text.contains("won: ");
                    (row.owner.clone(), "event", String::new(), *seq)
                }
                Body::Feed { n, .. } => (row.owner.clone(), "feed", row.unit.clone(), *n),
            };
            if let Some(old) = state.rows.insert(key.clone(), row.clone())
                && old.body != row.body
            {
                state
                    .wrong
                    .push(format!("row {key:?} was rewritten: {:?} to {:?}", old.body, row.body));
            }
        }
    }

    /// A rule's bug, which panics now and then.
    pub fn slip(&self) {
        if self.trouble() {
            panic!("a rule slipped");
        }
    }

    fn trouble(&self) -> bool {
        let trouble = self.state().trouble;
        self.chance(trouble)
    }

    /// Whether to refuse a request before it does anything, and whether to lose its answer after.
    async fn before(&self) -> Result<(), VmError> {
        self.late().await;
        match self.trouble() {
            true if self.chance(50) => Err(VmError::Short("no host has room".into())),
            true => Err(VmError::Unknown("lost on the way".into())),
            false => Ok(()),
        }
    }

    async fn after(&self) -> Result<(), VmError> {
        self.late().await;
        if self.trouble() {
            Err(VmError::Unknown("the answer was lost".into()))
        } else {
            Ok(())
        }
    }

    /// Some work in a VM never ends.
    async fn hang(&self, vm: &str) {
        if self.stopped(vm) || self.trouble() && self.chance(10) {
            if let Some(machine) = self.state().vms.get_mut(vm) {
                machine.hangs = true;
            }
            sleep(Duration::from_secs(100_000)).await;
        }
    }

    /// Whether it is the first game's VM, and answers nothing more.
    fn stopped(&self, vm: &str) -> bool {
        let state = self.state();
        let stands = state.vms.get(vm).and_then(|vm| vm.game.as_ref()).map(|game| game.moves);
        state.first.as_deref() == Some(vm) && state.stops_at.is_some_and(|at| stands >= Some(at))
    }

    /// Whether a request that makes VMs answers only after everybody has stopped waiting for it.
    async fn dawdle(&self) {
        if self.chance(10) {
            sleep(Duration::from_secs(3)).await;
        }
    }

    fn id(&self, what: &str) -> Id {
        let mut state = self.state();
        state.made += 1;
        // As long as every other, so that none is the start of another.
        format!("{what}{:06}", state.made)
    }

    /// Waits for a VM to run, and works in its game.
    async fn within<T>(&self, vm: &str, work: impl FnOnce(&mut Game) -> T) -> Result<T, VmError> {
        loop {
            let changed = {
                let mut state = self.state();
                let machine = state.vms.get_mut(vm).ok_or(VmError::Gone(format!("{vm} is deleted")))?;
                if machine.until < Instant::now() {
                    state.wrong.push(format!("the lease of {vm} ran out under it"));
                    return Err(VmError::Gone(format!("{vm} is deleted")));
                }
                if machine.dead {
                    machine.known.get_or_insert_with(Instant::now);
                    return Err(VmError::Dead(format!("{vm} failed")));
                }
                if machine.failed {
                    return Err(VmError::Short(format!("{vm} was never made")));
                }
                if let Some(game) = &mut machine.game {
                    return Ok(work(game));
                }
                machine.changed.clone().notified_owned()
            };
            changed.await;
        }
    }

    /// The VMs that games run in.
    pub fn games(&self) -> Vec<Id> {
        let state = self.state();
        let games = state
            .vms
            .iter()
            .filter(|(_, vm)| vm.labels.contains_key("request") && !vm.dying);
        games.map(|(id, _)| id.clone()).collect()
    }

    /// Has the VMs of all games fail for good.
    pub fn fail_games(&self) -> Vec<Id> {
        let games = self.games();
        games.iter().for_each(|vm| self.kill(vm));
        games
    }

    /// Has a VM fail for good.
    fn kill(&self, vm: &str) {
        if let Some(machine) = self.state().vms.get_mut(vm) {
            machine.dead = true;
        }
    }

    /// Has a VM run after a while, with what `game` gives at that moment.
    fn start(&self, id: Id, game: impl FnOnce(&State) -> Option<Game> + Send + 'static) {
        let fake = self.clone();
        tokio::spawn(async move {
            fake.late().await;
            let failed = fake.trouble();
            let mut state = fake.state();
            let game = game(&state);
            if let Some(machine) = state.vms.get_mut(&id) {
                machine.failed = failed || game.is_none();
                machine.game = game;
                machine.changed.notify_waiters();
            }
        });
    }
}

#[async_trait]
impl Vms for Fake {
    async fn create(&self, vm: NewVm) -> Result<(Id, String), VmError> {
        self.before().await?;
        // One that was deleted keeps it off no host, until the service has forgotten it.
        if let Some(gone) = vm.avoid.iter().find(|id| !self.state().vms.contains_key(*id))
            && self.trouble()
        {
            return Err(VmError::Refused(format!("there is no VM {gone}")));
        }
        let id = self.id("vm");
        // Any but those of the VMs that it is told to keep off, for it promises no more.
        let host = {
            let state = &mut *self.state();
            let on = |vms: &mut dyn Iterator<Item = &Machine>, host| vms.filter(|vm| vm.host == host).count();
            let off = |host| on(&mut vm.avoid.iter().filter_map(|id| state.vms.get(id)), host) > 0;
            let hosts: Vec<_> = (0..HOSTS).filter(|host| !off(*host)).collect();
            match state.trouble {
                _ if state.crowds => 0,
                // The one with the most room, and so the same one again when asked again.
                0 => *hosts
                    .iter()
                    .min_by_key(|host| on(&mut state.vms.values(), **host))
                    .unwrap(),
                _ => hosts[state.dice.0.random_range(0..hosts.len())],
            }
        };
        let place = format!("host{host}");
        let mut made = Machine::new(vm.labels, host, vm.expires);
        made.root.clone_from(&id);
        self.state().vms.insert(id.clone(), made);
        let fails = {
            let state = &mut *self.state();
            state.created += 1;
            state.first.get_or_insert_with(|| id.clone());
            vm.snapshot != "image" && (!state.snapshots.contains_key(&vm.snapshot) || std::mem::take(&mut state.trips))
        };
        if fails {
            // It is accepted, and is gone later.
            let missed = {
                let mut state = self.state();
                state.missed += 1;
                state.missed
            };
            let (fake, vm) = (self.clone(), id.clone());
            tokio::spawn(async move {
                sleep(Duration::from_secs(10) * missed).await;
                if let Some(machine) = fake.state().vms.remove(&vm) {
                    machine.changed.notify_waiters();
                }
            });
            return Ok((id, place));
        }
        self.start(id.clone(), move |state| match &*vm.snapshot {
            "image" => Some(Game {
                feed: vec![Arc::default()],
                ..Game::default()
            }),
            snapshot => state.snapshots.get(snapshot).cloned(),
        });
        self.dawdle().await;
        self.after().await?;
        Ok((id, place))
    }

    /// Accepts, and copies the source only later, as it stands then.
    async fn fork(&self, fork: NewFork) -> Result<Forked, VmError> {
        self.state().made_of += 1;
        self.before().await?;
        let ids: Vec<Id> = (0..fork.count).map(|_| self.id("vm")).collect();
        // Some of a round's never come up, and never say so.
        let may = fork.labels.contains_key("parent") && self.state().trouble > 0;
        let lost: BTreeSet<Id> = ids.iter().filter(|_| may && self.chance(15)).cloned().collect();
        {
            let mut state = self.state();
            let Some((host, root)) = state.vms.get(&fork.vm).map(|vm| (vm.host, vm.root.clone())) else {
                return Err(VmError::Gone(format!("{} is deleted", fork.vm)));
            };
            // Copies of two seats' games that shared a host took four times as long.
            let copied = state.copied.entry(host).or_default();
            if copied.last() != Some(&root) {
                let again = copied.contains(&root);
                copied.push(root.clone());
                // At full speed a game that is over may still ask for some, beside the VM its seat goes on in.
                if again && state.together && state.pace.is_some() {
                    state
                        .wrong
                        .push(format!("copies are made of {} beside another's", fork.vm));
                }
            }
            for id in &ids {
                let mut vm = Machine::new(fork.labels.clone(), host, fork.expires);
                (vm.lost, vm.root) = (lost.contains(id), root.clone());
                state.vms.insert(id.clone(), vm);
            }
        }
        // The service sometimes forks without running the command.
        let runs = !fork.after.is_empty() && !self.trouble();
        // The rules of a copy know as much as its game's did, and those of a round's fork nothing.
        let copy = fork.labels.contains_key("copy");
        let (fake, children) = (self.clone(), ids.clone());
        tokio::spawn(async move {
            fake.late().await;
            // One capture, from which each child then comes up by itself.
            let captured = fake.state().vms.get(&fork.vm).and_then(|vm| vm.game.clone());
            for id in children.into_iter().filter(|id| !lost.contains(id)) {
                let mut game = captured.clone();
                if let Some(game) = &mut game {
                    if runs {
                        game.tended = id.clone();
                    }
                    if copy && game.told == fork.vm {
                        game.told = id.clone();
                    }
                }
                fake.start(id, move |_| game);
            }
        });
        self.dawdle().await;
        self.after().await?;
        Ok(Forked {
            ids,
            operation: String::new(),
        })
    }

    async fn landed(&self, fork: &Forked) -> Result<(), VmError> {
        self.before().await?;
        let up = join_all(fork.ids.iter().map(|id| self.within(id, |_| ()))).await;
        up.into_iter().reduce(Result::or).unwrap_or(Ok(()))
    }

    async fn extend(&self, vm: &str, _: &str, until: SystemTime) -> Result<(), VmError> {
        self.before().await?;
        if let Some(machine) = self.state().vms.get_mut(vm) {
            machine.until = Machine::new(Labels::new(), 0, until).until;
        }
        Ok(())
    }

    async fn delete(&self, vm: &str) -> Result<(), VmError> {
        {
            let state = &mut *self.state();
            if let Some(machine) = state.vms.get_mut(vm) {
                machine.dying = true;
                state.oldest = state.oldest.max(machine.born.elapsed());
                let whole = |game: &Game| game.over != vm || game.read == game.moves;
                let read = machine.dead || machine.hangs || state.beside;
                if !read && !machine.game.as_ref().is_none_or(whole) {
                    state
                        .wrong
                        .push(format!("the last rows of the game in {vm} were not read"));
                }
                if std::mem::take(&mut machine.lost) && machine.born.elapsed() > SOON {
                    let long = machine.born.elapsed().as_secs();
                    state
                        .wrong
                        .push(format!("{vm}, which never came up, was held for {long} s"));
                }
            }
        }
        self.before().await?;
        if let Some(machine) = self.state().vms.remove(vm) {
            machine.changed.notify_waiters();
        }
        self.after().await
    }

    async fn list(&self, labels: &Labels) -> Result<Vec<(Id, String)>, VmError> {
        self.before().await?;
        // Whoever made a VM lets go of it. The last look for what a run left is for what no answer told of.
        if labels.contains_key("owner")
            && !labels.contains_key("request")
            && !labels.contains_key("fork")
            && self.state().trouble == 0
        {
            let left = self.vms();
            if left > 0 {
                self.wrong(format!("{left} VMs were let go of by nobody"));
            }
        }
        let state = self.state();
        let ours = |m: &Machine| labels.iter().all(|(k, v)| m.labels.get(k) == Some(v));
        Ok(state
            .vms
            .iter()
            .filter(|(_, m)| ours(m))
            .map(|(id, m)| (id.clone(), m.labels.get("owner").cloned().unwrap_or_default()))
            .collect())
    }

    async fn exec(&self, vm: &str, _: &str, argv: &[String]) -> Result<Output, VmError> {
        self.before().await?;
        self.hang(vm).await;
        if argv[0] == "stop" {
            let stopping = self.state().stopping;
            sleep(stopping).await;
        }
        let vm_id = vm.to_owned();
        let stdout = self.within(vm, |game| {
            match &*argv[0] {
                "start" => {
                    game.tended = vm_id;
                    if game.moves == 0 {
                        game.moves = 1;
                        Arc::make_mut(&mut game.feed[0]).push(1);
                    }
                }
                "after-fork" => game.tended = vm_id,
                // It writes its last rows.
                "stop" if game.over.is_empty() => {
                    game.over = vm_id;
                    game.plays();
                }
                // Where its feed ends.
                "/bin/sh" => {
                    let bytes: usize = game.feed.last().unwrap().iter().map(|n| row(*n).len() + 1).sum();
                    return format!("{:010}.ndjson\n{bytes}\n", game.feed.len());
                }
                "rm" => {
                    for path in &argv[2..] {
                        game.feed[segment(path)] = Arc::default();
                    }
                }
                _ => {}
            }
            game.moves.to_string()
        });
        let stdout = stdout.await?.into_bytes();
        self.after().await?;
        Ok(Output {
            code: 0,
            stdout,
            stderr: Vec::new(),
        })
    }

    /// The game's server: plays each step's moves.
    async fn ask(&self, vm: &str, _: u16, request: &[u8]) -> Result<(Vec<u8>, Heard), VmError> {
        self.before().await?;
        let request: Value = serde_json::from_slice(request).unwrap();
        if self.stopped(vm) {
            sleep(Duration::from_secs(10)).await;
            return Err(VmError::Unknown("it says nothing".into()));
        }
        let vm_id = vm.to_owned();
        let blind = self.state().blind;
        let early = self.state().created <= 2;
        let play = |game: &mut Game| {
            if let Some(answer) = game.asked.get(request["id"].as_str().unwrap()) {
                return answer.clone();
            }
            if request["copy"] == false && game.tended != vm_id {
                return b"{\"declined\":\"its after-fork step never ran\"}\n".to_vec();
            }
            if game.told != vm_id && request["view"] != "whole" {
                return b"{\"declined\":\"it was told nothing yet\"}\n".to_vec();
            }
            // Until this answer has come.
            game.told = Id::new();
            let (mut head, mut out) = (Vec::new(), String::new());
            for step in request["steps"].as_array().unwrap() {
                // One that is no number plays nothing.
                for _ in 0..step["request"].as_str().unwrap().parse::<u64>().unwrap_or(0) {
                    game.plays();
                }
                let reply = game.moves.to_string();
                head.push(json!({"code": 0, "stdout": reply.len(), "stderr": 0, "rows": 0, "us": 1500}));
                out += &reply;
                if blind == Some(false) && early {
                    head.last_mut().unwrap()["view"] = 0.into();
                } else if blind != Some(true) {
                    head.last_mut().unwrap()["view"] = VIEW.len().into();
                    out += VIEW;
                }
                if step["expect"]["turn"].as_u64().is_some_and(|turn| turn != game.moves) {
                    break;
                }
            }
            let answer = format!("{}\n{out}", json!({"steps": head})).into_bytes();
            game.asked
                .insert(request["id"].as_str().unwrap().into(), answer.clone());
            answer
        };
        let mut answer = self.within(vm, play).await?;
        if answer.starts_with(b"{\"declined\":\"it was told") {
            self.wrong(format!("the rules of {vm} were never told all of the view"));
        }
        // The memory of some fails under the game.
        if self.trouble() && self.chance(20) {
            self.kill(vm);
        }
        self.after().await?;
        if self.trouble() {
            answer.pop();
        } else {
            self.within(vm, |game| game.told = vm.into()).await?;
        }
        Ok((answer, Heard::default()))
    }

    async fn read(&self, vm: &str, path: &str, offset: u64) -> Result<Option<Vec<u8>>, VmError> {
        self.before().await?;
        if self.state().mute {
            return Ok(None);
        }
        if self.stopped(vm) {
            self.hang(vm).await;
        }
        self.within(vm, |game| {
            let rows = game.feed.get(segment(path))?;
            game.read = game.read.max(rows.last().copied().unwrap_or(0));
            let text: String = rows.iter().map(|n| format!("{}\n", row(*n))).collect();
            Some(text.as_bytes().get(offset as usize..).unwrap_or_default().to_vec())
        })
        .await
    }

    async fn snapshot(&self, new: NewSnapshot) -> Result<Snapshot, VmError> {
        self.state().made_of += 1;
        self.before().await?;
        self.hang(&new.vm).await;
        let game = self.within(&new.vm, |game| game.clone()).await?;
        let id = self.id("snapshot");
        {
            let mut state = self.state();
            if !game.over.is_empty() {
                state
                    .wrong
                    .push(format!("a point is kept of a game that was stopped, in {}", new.vm));
            }
            state.snapshots.insert(id.clone(), game);
            if state.trouble == 0 && state.storing.values().any(|vm| *vm == new.vm) {
                state
                    .wrong
                    .push(format!("two snapshots of {} are stored at once", new.vm));
            }
            state.storing.insert(id.clone(), new.vm);
        }
        self.after().await?;
        Ok(Snapshot {
            id: id.clone(),
            operation: id,
        })
    }

    async fn stored(&self, snapshot: &Snapshot) -> Result<(), VmError> {
        let (store, stops) = {
            let mut state = self.state();
            (state.stores.pop_front(), state.stops.clone())
        };
        if let Some(store) = store {
            match store {
                Store::Stops => stops.notified().await,
                Store::Refuses => {}
                Store::Crawls => sleep(Duration::from_secs(1000)).await,
                Store::Drags => sleep(Duration::from_secs(45)).await,
                _ => sleep(Duration::from_secs(30)).await,
            }
            match store {
                Store::Keeps | Store::Drags | Store::Crawls => {}
                Store::Trips => self.state().trips = true,
                Store::Fails | Store::Refuses | Store::Stops => {
                    self.state().storing.remove(&snapshot.id);
                    return Err(VmError::Refused("the store lost it".into()));
                }
                Store::Loses => drop(self.state().snapshots.remove(&snapshot.id)),
            }
        }
        // This holds no VM.
        self.hang("").await;
        self.state().storing.remove(&snapshot.id);
        self.before().await
    }

    async fn drop_snapshot(&self, id: &str) -> Result<(), VmError> {
        self.state().snapshots.remove(id);
        Ok(())
    }
}

fn segment(path: &str) -> usize {
    path.trim_start_matches("/feed/")
        .trim_end_matches(".ndjson")
        .parse::<usize>()
        .unwrap()
        - 1
}

#[async_trait]
impl Sink for Fake {
    async fn ship(&self, rows: &[Row]) -> Result<(), String> {
        self.late().await;
        let away = self.state().away.is_some_and(|until| Instant::now() < until);
        if away || self.trouble() {
            return Err("the log is away".into());
        }
        let (fake, rows, lag) = (self.clone(), rows.to_vec(), self.state().lag);
        let write = tokio::spawn(async move {
            sleep(lag).await;
            fake.write(&rows);
        });
        write.await.unwrap();
        if self.trouble() {
            Err("the answer was lost".into())
        } else {
            Ok(())
        }
    }

    async fn knows(&self, run: &str) -> Result<bool, String> {
        Ok(self.state().rows.values().any(|row| row.owner == run))
    }

    async fn unfinished(&self, _: &str) -> Result<Vec<Unfinished>, String> {
        let slow = {
            let mut state = self.state();
            state.asked += 1;
            state.slow
        };
        sleep(slow).await;
        let state = self.state();
        let mut runs: BTreeMap<&String, Unfinished> = BTreeMap::new();
        for row in state.rows.values() {
            let Body::Event {
                seq,
                kind,
                seat,
                row: text,
            } = &row.body
            else {
                continue;
            };
            let run = runs.entry(&row.owner).or_insert_with(|| Unfinished {
                owner: row.owner.clone(),
                ..Unfinished::default()
            });
            run.seq = run.seq.max(*seq);
            match *kind {
                "owner" => run.owner_row = text.clone(),
                "run" => run.run_row = Some(text.clone()),
                "unit" => {
                    let (unit, seat, row) = (row.unit.clone(), *seat, text.clone());
                    run.games.retain(|game| game.unit != unit);
                    run.games.push(LastGame { unit, seat, row });
                }
                _ => {}
            }
        }
        Ok(runs
            .into_values()
            .filter(|run| !run.owner_row.contains(r#""state":"stopped""#))
            .collect())
    }
}
