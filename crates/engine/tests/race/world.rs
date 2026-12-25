//! VMs in memory, which answer late and refuse some of what they are asked. The game they hold is a number: each move adds one to it, so
//! a game's state and its VM are of one moment just when they are the same number.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use engine::log::Row;
use engine::vms::{Fork, Id, VmError, Vms};
use nethack::machine::{Reply, Step};
use rand::rngs::SmallRng;
use rand::{RngExt, SeedableRng};
use tokio::time::sleep;

/// What a new game shows.
pub const VIEW: &[u8] = b"a new game";

pub struct State {
    pub dice: SmallRng,
    /// How many requests in a hundred are refused, and rules slip.
    pub trouble: u32,
    made: u64,
    /// The number each game stands at.
    pub vms: BTreeMap<Id, u64>,
    /// Those whose process has ended.
    failed: BTreeSet<Id>,
    snapshots: BTreeMap<Id, u64>,
    pub rows: Vec<Row>,
    pub wrong: Vec<String>,
    /// How long a turn takes in a race that nobody is to win.
    pub pace: Option<Duration>,
    /// What the first turns are to do, whatever they are asked.
    script: VecDeque<&'static str>,
    /// What comes of keeping the first points.
    keeps: VecDeque<Keeps>,
    /// Whether the rules may use no copies and no points.
    pub alone: bool,
    /// Whether no game may wait for one that does not play.
    pub strict: bool,
    /// How many games were begun, and how many forks and snapshots were asked for.
    pub begun: usize,
    /// How many may be begun, before what they are made of is gone.
    pub begins: usize,
    pub made_of: usize,
    /// How many games play now.
    pub playing: usize,
}

/// What comes of keeping a point.
#[derive(Clone, Copy, PartialEq)]
pub enum Keeps {
    Well,
    Refused,
    /// It says it did, and the snapshot is gone.
    Lost,
}

#[derive(Clone)]
pub struct Fake(Arc<Mutex<State>>);

impl Fake {
    pub fn new(seed: u64, trouble: u32) -> Self {
        Self(Arc::new(Mutex::new(State {
            dice: SmallRng::seed_from_u64(seed),
            trouble,
            made: 0,
            vms: BTreeMap::new(),
            failed: BTreeSet::new(),
            snapshots: BTreeMap::new(),
            rows: Vec::new(),
            wrong: Vec::new(),
            pace: None,
            script: VecDeque::new(),
            keeps: VecDeque::new(),
            alone: false,
            strict: false,
            begun: 0,
            begins: usize::MAX,
            made_of: 0,
            playing: 0,
        })))
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    /// What the next turn is to do instead of what it is asked.
    pub fn scripted(&self) -> Option<&'static str> {
        self.state().script.pop_front()
    }

    /// Has the first turns and points go so.
    pub fn plan(&self, script: &[&'static str], keeps: &[Keeps]) {
        let mut state = self.state();
        (state.script, state.keeps) = (script.iter().copied().collect(), keeps.iter().copied().collect());
    }

    pub fn wrong(&self, what: String) {
        self.state().wrong.push(what);
    }

    fn trouble(&self) -> bool {
        let state = &mut *self.state();
        state.dice.random_ratio(state.trouble, 100)
    }

    /// A rule's bug, which panics now and then.
    pub fn slip(&self) {
        if self.trouble() {
            panic!("a rule slipped");
        }
    }

    /// Takes a while, mostly short and now and then long, and may refuse.
    async fn late(&self) -> Result<(), VmError> {
        let ms = {
            let dice = &mut self.state().dice;
            match dice.random_ratio(5, 100) {
                true => dice.random_range(100..3000),
                false => dice.random_range(1..60),
            }
        };
        sleep(Duration::from_millis(ms)).await;
        match self.trouble() {
            true => Err(VmError::Refused("there is no memory".into())),
            false => Ok(()),
        }
    }

    fn id(&self, what: &str) -> Id {
        let mut state = self.state();
        state.made += 1;
        format!("{what}{}", state.made)
    }

    fn add(&self, at: u64) -> Id {
        let id = self.id("vm");
        self.state().vms.insert(id.clone(), at);
        id
    }

    /// Ends the processes of all games there are.
    pub fn fails(&self) {
        let state = &mut *self.state();
        state.failed.extend(state.vms.keys().cloned());
    }

    fn at(&self, vm: &str) -> Result<u64, VmError> {
        let state = self.state();
        let at = state.vms.get(vm).filter(|_| !state.failed.contains(vm)).copied();
        at.ok_or_else(|| VmError::Gone(format!("{vm} is deleted")))
    }
}

#[async_trait]
impl Vms for Fake {
    async fn begin(&self) -> Result<(Id, Vec<u8>), VmError> {
        self.late().await?;
        {
            let mut state = self.state();
            if state.begun == state.begins {
                return Err(VmError::Gone("it has ended".into()));
            }
            state.begun += 1;
        }
        Ok((self.add(1), VIEW.to_vec()))
    }

    async fn restore(&self, snapshot: &str) -> Result<Id, VmError> {
        self.late().await?;
        let at = self.state().snapshots.get(snapshot).copied();
        let at = at.ok_or_else(|| VmError::Gone(format!("{snapshot} is deleted")))?;
        Ok(self.add(at))
    }

    /// Of the source as it stands only later.
    async fn fork(&self, vm: &str, count: usize, _: Fork) -> Result<Vec<Id>, VmError> {
        self.state().made_of += 1;
        self.late().await?;
        let at = self.at(vm)?;
        let ids = (0..count).map(|_| self.add(at)).collect();
        sleep(Duration::from_millis(5)).await;
        Ok(ids)
    }

    async fn delete(&self, vm: &str) {
        let _ = self.late().await;
        if self.state().vms.remove(vm).is_none() {
            self.wrong(format!("{vm} was deleted twice"));
        }
    }

    /// Plays each step's moves.
    async fn run(&self, vm: &str, steps: Vec<Step>) -> Result<Vec<Reply>, VmError> {
        self.late().await?;
        let mut replies = Vec::new();
        for step in steps {
            let at = self.at(vm)? + step.request.parse::<u64>().unwrap();
            self.state().vms.insert(vm.to_owned(), at);
            replies.push(Reply {
                stdout: at.to_string().into_bytes(),
                ..Reply::default()
            });
            if step.expect.is_some_and(|expect| expect.turn != at as i64) {
                break;
            }
        }
        Ok(replies)
    }

    async fn snapshot(&self, vm: &str) -> Result<Id, VmError> {
        self.state().made_of += 1;
        self.late().await?;
        let keeps = self.state().keeps.pop_front().unwrap_or(Keeps::Well);
        if keeps == Keeps::Refused {
            return Err(VmError::Refused("there is no memory".into()));
        }
        let (at, id) = (self.at(vm)?, self.id("snapshot"));
        if keeps == Keeps::Well {
            self.state().snapshots.insert(id.clone(), at);
        }
        Ok(id)
    }

    async fn save(&self, snapshot: &str) -> Result<Reply, VmError> {
        self.late().await?;
        let at = self.state().snapshots.get(snapshot).copied();
        Ok(Reply {
            stdout: at.unwrap_or(0).to_string().into_bytes(),
            ..Reply::default()
        })
    }

    async fn forget(&self, snapshot: &str) {
        self.state().snapshots.remove(snapshot);
    }
}
