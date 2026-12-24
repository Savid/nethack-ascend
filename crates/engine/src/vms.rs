//! What the engine asks of whatever runs its VMs: this machine, a service with many hosts, or a test's.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use nethack::machine::{Lost, Reply};

/// A VM's or a snapshot's id.
pub type Id = String;
pub type Labels = BTreeMap<&'static str, String>;

/// How long an answer took to begin once it was asked for, and then to be read to its end.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    pub first: Duration,
    pub read: Duration,
}

/// Every request with an id does nothing new when it is sent again, and an id is spent once its request fails.
#[async_trait]
pub trait Vms: Send + Sync + 'static {
    /// Answers once the VM is accepted: its first command waits for it to run, and says so when it never will.
    /// Answers the host it went to as well, if that is known.
    async fn create(&self, vm: NewVm) -> Result<(Id, String), VmError>;
    /// Answers once the fork is accepted, before its source is copied: a child has run a command only after that.
    async fn fork(&self, fork: NewFork) -> Result<Forked, VmError>;
    /// Answers once every child of a fork runs or never will, and fails when none does.
    async fn landed(&self, fork: &Forked) -> Result<(), VmError>;
    async fn delete(&self, vm: &str) -> Result<(), VmError>;
    /// Moves the time a VM is deleted at by itself, to a later one.
    async fn extend(&self, vm: &str, request: &str, until: SystemTime) -> Result<(), VmError>;
    /// The VMs with these labels, each with the run it says it is of.
    async fn list(&self, labels: &Labels) -> Result<Vec<(Id, String)>, VmError>;

    async fn exec(&self, vm: &str, request: &str, argv: &[String]) -> Result<Output, VmError>;
    /// Whether [`ask`](Self::ask) keeps its connection for a VM's next request, which is then to say `keep`.
    fn keeps(&self) -> bool {
        false
    }
    /// Sends the server of the game in the VM, at `port`, one request, and reads its answer to the end. A request asked again plays
    /// nothing twice, and the VM's own caller asks one at a time.
    async fn ask(&self, vm: &str, port: u16, request: &[u8]) -> Result<(Vec<u8>, Heard), VmError>;
    /// A file from `offset` to its end; none when there is no such file.
    async fn read(&self, vm: &str, path: &str, offset: u64) -> Result<Option<Vec<u8>>, VmError>;

    /// Answers once the VM runs on, with the snapshot still to be stored.
    async fn snapshot(&self, snapshot: NewSnapshot) -> Result<Snapshot, VmError>;
    /// Answers once a VM can be created from the snapshot.
    async fn stored(&self, snapshot: &Snapshot) -> Result<(), VmError>;
    async fn drop_snapshot(&self, id: &str) -> Result<(), VmError>;
}

#[derive(Clone, Debug)]
pub struct NewVm {
    pub request: String,
    pub snapshot: String,
    pub labels: Labels,
    pub expires: SystemTime,
    /// VMs whose hosts it must not share.
    pub avoid: Vec<Id>,
}

#[derive(Clone, Debug)]
pub struct NewFork {
    pub request: String,
    pub vm: Id,
    pub count: usize,
    pub labels: Labels,
    pub expires: SystemTime,
    /// Run in each child before it takes any command.
    pub after: Vec<String>,
    /// The most each child may write, as a percentage of its source's memory; none takes the service's own bound.
    pub writes: Option<u32>,
    /// Which copies of which set these are, where somebody watches.
    pub share: Option<Share>,
}

/// A share of a set of copies: the number of its game and its own among that one's, what it is for and how many it has, and which of them the first of these is.
#[derive(Clone, Copy, Debug)]
pub struct Share {
    pub game: u32,
    pub set: u64,
    pub why: &'static str,
    pub of: usize,
    pub from: usize,
}

#[derive(Clone, Debug)]
pub struct Forked {
    pub ids: Vec<Id>,
    /// The operation that makes them.
    pub operation: String,
}

#[derive(Clone, Debug)]
pub struct NewSnapshot {
    pub request: String,
    pub vm: Id,
    pub name: String,
    pub expires: SystemTime,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub id: Id,
    /// The operation that stores it.
    pub operation: String,
}

#[derive(Clone, Debug, Default)]
pub struct Output {
    pub code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl From<Output> for Reply {
    fn from(out: Output) -> Self {
        Self {
            code: out.code,
            stdout: out.stdout,
            stderr: out.stderr,
            rows: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub enum VmError {
    /// What it names is deleted.
    Gone(String),
    /// The VM it names failed for good, and is still to be deleted.
    Dead(String),
    /// No host has room for it.
    Short(String),
    /// Nothing was done.
    Refused(String),
    /// Its image does not answer as its rules must be told.
    Declined(String),
    /// No answer: it may have been done.
    Unknown(String),
}

impl fmt::Display for VmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone(why) => write!(f, "gone: {why}"),
            Self::Dead(why) => write!(f, "dead: {why}"),
            Self::Short(why) => write!(f, "no room: {why}"),
            Self::Refused(why) => write!(f, "refused: {why}"),
            Self::Declined(why) => write!(f, "declined: {why}"),
            Self::Unknown(why) => write!(f, "no answer: {why}"),
        }
    }
}

impl From<VmError> for Lost {
    fn from(e: VmError) -> Self {
        match e {
            VmError::Short(_) => Self::Short,
            VmError::Unknown(why) => Self::Unknown(why),
            VmError::Gone(why) | VmError::Dead(why) | VmError::Refused(why) | VmError::Declined(why) => {
                Self::Refused(why)
            }
        }
    }
}
