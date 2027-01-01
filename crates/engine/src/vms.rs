//! What the engine asks of wherever its games run: the processes of this machine, or a test's memory.

use std::fmt;

use async_trait::async_trait;
use nethack::machine::{Lost, Reply, Step};

/// A VM's or a snapshot's id.
pub type Id = String;

/// What is asked of one VM is asked in turn, but for forks and snapshots of it: those are of the game as it stands when they are asked for,
/// and it plays on only once they are made.
#[async_trait]
pub trait Vms: Send + Sync + 'static {
    /// A VM with a new game, and what the player is shown of it.
    async fn begin(&self) -> Result<(Id, Vec<u8>), VmError>;
    /// A VM whose game stands as it did when a snapshot was taken.
    async fn restore(&self, snapshot: &str) -> Result<Id, VmError>;
    async fn fork(&self, vm: &str, count: usize, what: Fork) -> Result<Vec<Id>, VmError>;
    async fn delete(&self, vm: &str);

    /// Plays steps in order, as [`Machine::run`](nethack::machine::Machine::run) does.
    async fn run(&self, vm: &str, steps: Vec<Step>) -> Result<Vec<Reply>, VmError>;

    async fn snapshot(&self, vm: &str) -> Result<Id, VmError>;
    /// The game's own save of a snapshot, for [`Rules::save`](nethack::rules::Rules::save).
    async fn save(&self, snapshot: &str) -> Result<Reply, VmError>;
    async fn forget(&self, snapshot: &str);
}

/// What a fork of a game is for.
#[derive(Clone, Copy, Debug)]
pub enum Fork {
    /// Games that play on beside it, whose rules are to be told all of the game anew.
    Games,
    /// Throwaway copies. Those that a copy asks for are no set of the game's.
    Copies(Option<Share>),
    /// The one that a whole set is made of.
    Leads(Share),
    /// Of that one: a copy of the game it is a copy of, which has played what it has, and the number of that in the set.
    Leaves(usize),
}

/// A share of a set of copies: the number of its game and its own among that one's, what it is for and how many it has, and which of them
/// the first of these is.
#[derive(Clone, Copy, Debug)]
pub struct Share {
    pub game: u32,
    pub set: u64,
    pub why: &'static str,
    pub of: usize,
    pub from: usize,
}

#[derive(Clone, Debug)]
pub enum VmError {
    /// What it names is deleted.
    Gone(String),
    /// Nothing was done.
    Refused(String),
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Gone(why) | Self::Refused(why)) = self;
        f.write_str(why)
    }
}

impl From<VmError> for Lost {
    fn from(e: VmError) -> Self {
        Self::Refused(e.to_string())
    }
}
