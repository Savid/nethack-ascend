//! A game's VM, and the throwaway copies made of it. Letting go of the last handle on one deletes it.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures::future::{BoxFuture, FutureExt, select_ok};
use nethack::machine::{Lost, Machine, Reply, Seen, Step};
use nethack::rules::Image;
use serde::{Deserialize, Serialize};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::config::Sets;
use crate::crew::{Crew, Mate, SECTION};
use crate::doing::{Asked, Doing, Lead, Set};
use crate::vms::{Forked, Id, Labels, NewFork, Output, Share, VmError, Vms};
use crate::watch::{Fate, Tried};

/// How long a copy may live when nobody deletes it.
const COPY_LIFE: Duration = Duration::from_secs(1800);
/// How long a game's VM lives when nobody renews it, as the run does every quarter of that.
const LEASE: Duration = Duration::from_secs(7200);
pub const RENEW: Duration = Duration::from_secs(1800);
/// The most a copy may write, as a percentage of its source's memory: what it reserves on its host.
const COPY_WRITES: u32 = 5;
/// How long a game's forks and the copy its point is kept of may take to run.
const COPIED: Duration = Duration::from_secs(30);
/// How long a fork may keep its place among those its seat has under way, and the slots of its copies that are let go of.
const LANDS: Duration = Duration::from_secs(10);
/// How long a seat asks for fewer copies after its host ran out of room for them: twice as long each time it still has none, up
/// to the longest.
const SHORT: Duration = Duration::from_secs(5);
const LONGEST: Duration = Duration::from_secs(40);
/// The fewest copies one of several hosts is asked for: a fork of one takes as long.
const LEAST: usize = 8;
/// How long a set's fork waits for a seat's game to come level with the hero's.
const BEHIND: Duration = Duration::from_secs(2);
/// How many copies a game may always ask for, where any are free.
const FEW: usize = 16;

/// What every VM of a run shares.
pub struct Fleet {
    pub vms: Arc<dyn Vms>,
    pub image: Image,
    /// The labels every VM of the run carries.
    pub labels: Labels,
    pub copies: Slots,
    pub sets: Sets,
    doomed: mpsc::UnboundedSender<Doomed>,
    requests: AtomicU64,
}

/// What is to be deleted: a VM, or whatever a request with no answer may have made.
enum Doomed {
    Vm(Id),
    Labelled(Labels),
}

impl Fleet {
    /// The future deletes what the run lets go of. It ends once the run is over and everything it made is deleted.
    pub fn new(
        vms: Arc<dyn Vms>,
        image: Image,
        labels: Labels,
        copies: usize,
        sets: Sets,
        over: CancellationToken,
    ) -> (Arc<Self>, impl Future<Output = ()> + Send) {
        let (doomed, dead) = mpsc::unbounded_channel();
        let bury = bury(vms.clone(), dead, labels.clone(), over);
        let requests = AtomicU64::new(0);
        (
            Arc::new(Self {
                vms,
                image,
                labels,
                copies: Slots::new(copies),
                sets,
                doomed,
                requests,
            }),
            bury,
        )
    }

    /// A request id of this run's own. One is never used twice: the service spends an id once its request fails.
    pub fn request(&self, what: &str) -> String {
        format!(
            "{}-{what}-{}",
            self.labels["owner"],
            self.requests.fetch_add(1, Ordering::Relaxed)
        )
    }

    pub fn labels(&self, more: impl IntoIterator<Item = (&'static str, String)>) -> Labels {
        self.labels.clone().into_iter().chain(more).collect()
    }

    /// When a game's VM is deleted if it is never renewed.
    pub fn lease(&self) -> SystemTime {
        SystemTime::now() + LEASE
    }

    /// Has a game's VM live on.
    pub async fn renew(&self, vm: &str) {
        let until = self.lease();
        if let Err(e) = self.vms.extend(vm, &self.request("extend"), until).await {
            tracing::warn!(vm, error = %e, "a VM's lease was not renewed");
        }
    }

    /// Deletes what a request with no answer may have made.
    pub fn doubt(&self, e: &VmError, labels: Labels) {
        if matches!(e, VmError::Unknown(_)) {
            let _ = self.doomed.send(Doomed::Labelled(labels));
        }
    }
}

/// Sees a request that makes VMs through, whoever still waits for it: VMs that nobody takes are let go of, and so deleted.
pub async fn own<T: Send + 'static>(
    work: impl Future<Output = Result<T, VmError>> + Send + 'static,
) -> Result<T, VmError> {
    let done = tokio::spawn(work).await;
    done.unwrap_or_else(|e| Err(VmError::Unknown(e.to_string())))
}

/// How long the requests of a run that is over may take to end.
const LAST: Duration = Duration::from_secs(30);

/// Deletes the dead, a VM at a time each on its own, and last whatever still carries the run's labels.
async fn bury(vms: Arc<dyn Vms>, mut dead: mpsc::UnboundedReceiver<Doomed>, run: Labels, over: CancellationToken) {
    let late = async {
        over.cancelled().await;
        sleep(LAST).await;
    };
    tokio::pin!(late);
    let mut graves = tokio::task::JoinSet::new();
    loop {
        let doomed = tokio::select! {
            doomed = dead.recv() => doomed,
            () = &mut late => {
                tracing::warn!("something of a run still held its VMs {} s after its end", LAST.as_secs());
                None
            }
        };
        let Some(doomed) = doomed else { break };
        let vms = vms.clone();
        graves.spawn(async move {
            match doomed {
                Doomed::Vm(id) => delete(&*vms, &id).await,
                Doomed::Labelled(labels) => report(clear(&*vms, &labels, true).await),
            }
        });
        while graves.try_join_next().is_some() {}
    }
    graves.join_all().await;
    report(clear(&*vms, &run, false).await);
}

fn report(cleared: Result<(), String>) {
    if let Err(left) = cleared {
        tracing::error!(left, "VMs are left to expire");
    }
}

/// Deletes every VM that carries these labels. More may yet be made where a request is still `under way`.
pub async fn clear(vms: &dyn Vms, labels: &Labels, under_way: bool) -> Result<(), String> {
    let mut left = None;
    // 36 s in all. A delete that waits for a snapshot of the VM to be stored shows nowhere, so the VM is listed as before: one of a
    // few seconds more than a look allowed for once held up the end of a run by 30 s.
    for wait in 0..=8 {
        sleep(Duration::from_secs(wait)).await;
        match vms.list(labels).await {
            Ok(ids) if ids.is_empty() && !under_way => return Ok(()),
            Ok(ids) => {
                if wait > 0 && !ids.is_empty() {
                    let ids: Vec<_> = ids.iter().map(|(id, _)| id).collect();
                    tracing::info!(?ids, "VMs that were to be deleted are still there");
                }
                futures::future::join_all(ids.iter().map(|(id, _)| delete(vms, id))).await;
                left = (!ids.is_empty()).then(|| format!("{} VMs are left", ids.len()));
            }
            Err(e) => {
                left = Some(format!("they were not listed: {e}"));
                tracing::warn!(error = %e, "VMs to delete were not listed");
            }
        }
    }
    left.map_or(Ok(()), Err)
}

async fn delete(vms: &dyn Vms, id: &str) {
    for wait in [0, 1, 5, 30] {
        sleep(Duration::from_secs(wait)).await;
        match vms.delete(id).await {
            Ok(()) => return,
            Err(e) => tracing::warn!(vm = id, error = %e, "a VM was not deleted"),
        }
    }
    tracing::error!(vm = id, "a VM is left to expire");
}

/// Copies that may exist at once.
pub struct Slots {
    all: usize,
    free: Mutex<usize>,
}

impl Slots {
    pub fn new(all: usize) -> Self {
        Self {
            all,
            free: Mutex::new(all),
        }
    }

    fn free(&self) -> std::sync::MutexGuard<'_, usize> {
        self.free.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// What a seat's VMs share.
pub struct Berth {
    copies: Slots,
    /// How many of them the forks of its game hold.
    forked: AtomicUsize,
    /// Places for the forks of its sets, and two more for the sets that the seat's win waits for: in 17 races such a set of the game
    /// furthest on waited 0.2 s behind those of its seat's other games.
    forks: Arc<Semaphore>,
    first: Arc<Semaphore>,
    /// When its host last had no room for a copy: of any of its games, and of the one that holds the seat.
    any: Mutex<Refused>,
    own: Mutex<Refused>,
    lead: Lead,
}

/// A host's refusals of a seat's copies.
#[derive(Default)]
struct Refused {
    /// When the last stretch of them began, and how long it is taken to last.
    at: Option<Instant>,
    wait: Duration,
}

impl Refused {
    fn again(&mut self) {
        let since = self.at.map(|at| at.elapsed());
        self.wait = match since {
            // One of the same moment.
            Some(since) if since < self.wait => return,
            Some(since) if since < self.wait * 2 => (self.wait * 2).min(LONGEST),
            _ => SHORT,
        };
        self.at = Some(Instant::now());
    }

    /// A fork landed. Once the wait is over, the next refusal begins a stretch of its own.
    fn landed(&mut self) {
        if self.now() == 0 {
            self.at = None;
        }
    }

    /// How often the wait has doubled, and one more; 0 once it is over.
    fn now(&self) -> u32 {
        match self.at {
            Some(at) if at.elapsed() < self.wait => (self.wait.as_secs() / SHORT.as_secs()).ilog2() + 1,
            _ => 0,
        }
    }
}

impl Berth {
    pub fn new(copies: usize, forks: usize) -> Arc<Self> {
        Arc::new(Self {
            copies: Slots::new(copies),
            forked: AtomicUsize::new(0),
            forks: Arc::new(Semaphore::new(forks)),
            first: Arc::new(Semaphore::new(2)),
            any: Mutex::default(),
            own: Mutex::default(),
            lead: Lead::default(),
        })
    }

    fn any(&self) -> std::sync::MutexGuard<'_, Refused> {
        self.any.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn own(&self) -> std::sync::MutexGuard<'_, Refused> {
        self.own.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Notes that a fork landed, of the seat's own game or not.
    fn landed(&self, seated: bool) {
        self.any().landed();
        if seated {
            self.own().landed();
        }
    }

    /// Notes that its host had no room for a fork: it was refused, or not one of its copies ran. A copy that fails by itself says
    /// nothing of the host.
    fn refused(&self, seated: bool, e: &VmError) {
        if matches!(e, VmError::Short(_)) {
            self.any().again();
            if seated {
                self.own().again();
            }
        }
    }
}

/// A copy's place in its seat's and its run's slots, until it is let go of and its fork has landed.
struct Slot {
    fleet: Arc<Fleet>,
    berth: Arc<Berth>,
    /// Whether a fork of the seat's game took it.
    fork: bool,
}

impl Slot {
    /// Up to `n` of them.
    fn take(fleet: &Arc<Fleet>, berth: &Arc<Berth>, n: usize, fork: bool) -> Vec<Self> {
        let (mut run, mut seat) = (fleet.copies.free(), berth.copies.free());
        let n = n.min(*run).min(*seat);
        *run -= n;
        *seat -= n;
        if fork {
            berth.forked.fetch_add(n, Ordering::Relaxed);
        }
        (0..n)
            .map(|_| Self {
                fleet: fleet.clone(),
                berth: berth.clone(),
                fork,
            })
            .collect()
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        *self.fleet.copies.free() += 1;
        *self.berth.copies.free() += 1;
        if self.fork {
            self.berth.forked.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// One set of copies a game's call made: the row of its `copies` event.
#[derive(Debug, Serialize)]
pub struct Copied {
    purpose: &'static str,
    n: usize,
    made: usize,
    failed: bool,
    #[serde(rename = "forkMs")]
    fork_ms: u64,
    /// How long the game had no room for a copy, since its last set.
    #[serde(rename = "waitedMs", skip_serializing_if = "is_zero")]
    waited_ms: u64,
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

pub struct Vm {
    pub id: Id,
    pub fleet: Arc<Fleet>,
    pub berth: Arc<Berth>,
    copy: Option<Arc<Slot>>,
    asked: AtomicU64,
    /// Cancelled once a request finds it deleted or failed.
    pub gone: CancellationToken,
    /// Whether its game is being stopped, and nothing may be made of it any more. Set by whoever holds its feed.
    pub over: AtomicBool,
    /// Held while a snapshot of it is stored. A service may read one at a time, and a VM's forks wait until its newest is read:
    /// four of one race waited 70 s.
    pub storing: Arc<Semaphore>,
    /// Whether its rules know all that a player was shown up to now. Those of a game know nothing before its first answer, nor what
    /// an answer said that was lost, and those of a copy what its game's did when it was made.
    told: AtomicBool,
    /// A new game's feed up to now, which its first reply brings.
    pub opening: Mutex<Vec<u8>>,
}

impl Drop for Vm {
    fn drop(&mut self) {
        let _ = self.fleet.doomed.send(Doomed::Vm(std::mem::take(&mut self.id)));
    }
}

/// What the server of the game in a VM is asked, a JSON line: to play steps in order, as [`Machine::run`] does. It
/// keeps each answer by its id, so a request sent again plays nothing.
#[derive(Serialize)]
struct Request<'a> {
    id: &'a str,
    copy: bool,
    steps: Vec<Ask<'a>>,
    /// What is wanted of the player's view.
    view: &'a str,
    /// Whether the next one may come on the same connection.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    keep: bool,
}

#[derive(Serialize)]
struct Ask<'a> {
    request: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    expect: Option<Seen>,
}

/// The line before an answer's bytes, which are each played step's in turn.
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    steps: Vec<Played>,
    /// Why nothing was played.
    #[serde(default)]
    declined: String,
    #[serde(default)]
    kept: bool,
}

#[derive(Deserialize)]
struct Played {
    code: i32,
    stdout: usize,
    stderr: usize,
    rows: usize,
    /// None from an image that has no view.
    view: Option<usize>,
    /// How many rows of the view were lost.
    #[serde(default)]
    lost: u64,
    /// How long it took in the VM, in microseconds. Older images do not say.
    us: Option<u64>,
}

/// What a step answered, and how long it took in the VM.
pub type Timed = (Reply, Option<u64>);

/// Each step played and whether rows of the view were lost, or why none was played.
type Answered = Result<(Vec<Timed>, bool), VmError>;

/// A request that is refused, and plays nothing: its answer brings the view alone.
const NOTHING: &str = "{}";

/// How the answer to a run came.
#[derive(Clone, Copy)]
pub struct Came {
    pub bytes: usize,
    /// Until it began, but for a copy's first, which waits for the copy to start as well.
    pub first: Option<Duration>,
    pub read: Duration,
}

impl Vm {
    pub fn new(fleet: Arc<Fleet>, berth: Arc<Berth>, id: Id) -> Arc<Self> {
        Arc::new(Self {
            id,
            fleet,
            berth,
            copy: None,
            asked: AtomicU64::new(0),
            gone: CancellationToken::new(),
            over: AtomicBool::new(false),
            storing: Arc::new(Semaphore::new(1)),
            told: AtomicBool::new(false),
            opening: Mutex::default(),
        })
    }

    fn note<T>(&self, answer: Result<T, VmError>) -> Result<T, VmError> {
        if let Err(VmError::Gone(_) | VmError::Dead(_)) = &answer {
            self.gone.cancel();
        }
        answer
    }

    /// Waits for an answer no longer than for the VM: one that hangs is given up while it is asked.
    async fn heard<T>(&self, answer: impl Future<Output = Result<T, VmError>>) -> Result<T, VmError> {
        let answer = self.gone.run_until_cancelled(answer).await;
        self.note(answer.unwrap_or_else(|| Err(VmError::Gone(format!("{} was given up", self.id)))))
    }

    pub async fn exec(&self, argv: &[String]) -> Result<Output, VmError> {
        let request = self.fleet.request("exec");
        self.heard(self.fleet.vms.exec(&self.id, &request, argv)).await
    }

    pub async fn read(&self, path: &str, offset: u64) -> Result<Option<Vec<u8>>, VmError> {
        self.heard(self.fleet.vms.read(&self.id, path, offset)).await
    }

    /// Plays steps in order, and answers those played.
    pub async fn run(&self, steps: &[Step]) -> Result<(Vec<Timed>, Came), VmError> {
        let (mut replies, lost, came) = self.play(steps).await?;
        // The game's server tells all of it to the next that asks.
        if lost
            && let Some((last, _)) = replies.last_mut()
            && let Ok(view) = self.view().await
        {
            last.rows.extend(view);
        }
        Ok((replies, came))
    }

    /// The player's view, all of it unless its rules know what it was. An error from an image that has none.
    pub async fn view(&self) -> Result<Vec<u8>, VmError> {
        self.first(NOTHING).await.map(|reply| reply.rows)
    }

    /// The answer to one request, with rows of the view that were lost left out.
    pub async fn first(&self, request: &str) -> Result<Reply, VmError> {
        let step = Step {
            request: request.to_owned(),
            expect: None,
        };
        let (replies, ..) = self.play(&[step]).await?;
        let reply = replies.into_iter().next().map(|(reply, _)| reply);
        reply.ok_or_else(|| VmError::Refused("it answered no step".into()))
    }

    /// Answers the steps played, and whether rows of the view were lost.
    async fn play(&self, steps: &[Step]) -> Result<(Vec<Timed>, bool, Came), VmError> {
        let mut tended = false;
        loop {
            // A fork's server remembers what its source was asked, so an id names the VM too.
            let nth = self.asked.fetch_add(1, Ordering::Relaxed);
            let id = format!("{}-{nth}", self.id);
            let copy = self.copy.is_some();
            let steps = steps
                .iter()
                .map(|step| Ask {
                    request: &step.request,
                    expect: step.expect,
                })
                .collect();
            let line = serde_json::to_vec(&Request {
                id: &id,
                copy,
                steps,
                view: if self.told.swap(false, Ordering::Relaxed) {
                    "changes"
                } else {
                    "whole"
                },
                keep: self.fleet.vms.keeps(),
            });
            let mut line = line.map_err(|e| VmError::Refused(e.to_string()))?;
            line.push(b'\n');
            let (answer, mut came) = self.note(self.answer(&line).await)?;
            let declined = match answer {
                Ok((mut replies, lost)) => {
                    if let Some((first, _)) = replies.first_mut() {
                        let mut opening = self.opening.lock().unwrap_or_else(|e| e.into_inner());
                        first.rows.splice(0..0, opening.drain(..));
                    }
                    came.first = came.first.filter(|_| !copy || nth > 0);
                    self.told.store(true, Ordering::Relaxed);
                    return Ok((replies, lost, came));
                }
                Err(why) => why,
            };
            tracing::warn!(vm = self.id, copy, why = %declined, "a game's answer was refused");
            // A service may make forks without running their command, and the game's server plays in none of those.
            if copy || tended {
                return Err(declined);
            }
            tended = true;
            self.exec(&self.fleet.image.after_fork).await?;
        }
    }

    /// The answer of the game's server.
    async fn answer(&self, line: &[u8]) -> Result<(Answered, Came), VmError> {
        let mut unknown = None;
        // A host or a network that is away for some seconds is waited for.
        for wait in [0, 500, 1500, 3000, 5000] {
            sleep(Duration::from_millis(wait)).await;
            let why = match self.fleet.vms.ask(&self.id, self.fleet.image.port, line).await {
                Ok((bytes, heard)) => match parse(&bytes) {
                    Some(answer) => {
                        let came = Came {
                            bytes: bytes.len(),
                            first: Some(heard.first),
                            read: heard.read,
                        };
                        return Ok((answer, came));
                    }
                    None => format!("an answer cut at {} bytes", bytes.len()),
                },
                Err(VmError::Unknown(why)) => why,
                // Refused now, it may still have played when it was asked before.
                Err(e @ (VmError::Short(_) | VmError::Refused(_))) if unknown.is_some() => e.to_string(),
                Err(e) => return Err(e),
            };
            unknown = Some(why);
        }
        Err(VmError::Unknown(unknown.unwrap_or_default()))
    }

    /// Forks `count` children, whose games start as this one stands. It answers before that game is copied: see [`copied`].
    pub async fn fork(
        &self,
        count: usize,
        labels: Labels,
        expires: SystemTime,
        after: Vec<String>,
        writes: Option<u32>,
        share: Option<Share>,
    ) -> Result<Forked, VmError> {
        let request = self.fleet.request("fork");
        // The request's own label finds what it made when its answer is lost.
        let labels: Labels = labels.into_iter().chain([("fork", request.clone())]).collect();
        let fork = NewFork {
            request,
            vm: self.id.clone(),
            count,
            labels: labels.clone(),
            expires,
            after,
            writes,
            share,
        };
        let made = self.note(self.fleet.vms.fork(fork).await);
        made.inspect_err(|e| self.fleet.doubt(e, labels))
    }

    /// One copy that has taken the game as it stands, so that the game may play on while the copy is worked in, and its fork,
    /// which the service may not be through with.
    pub async fn twin(self: &Arc<Self>) -> Option<(Arc<Self>, Forked)> {
        let slot = Slot::take(&self.fleet, &self.berth, 1, false).pop()?;
        let labels = self.fleet.labels([("copy", self.id.clone())]);
        let source = self.clone();
        let made = own(async move {
            let expires = SystemTime::now() + COPY_LIFE;
            let told = source.told();
            let forked = source.fork(1, labels, expires, Vec::new(), None, None).await?;
            let id = forked.ids.first().cloned();
            Ok(id.map(|id| (source.copy(Arc::new(slot), id, told), forked)))
        });
        let twin = made.await.ok()??;
        copied(std::slice::from_ref(&twin.0)).await.ok()?;
        Some(twin)
    }

    fn told(&self) -> bool {
        self.told.load(Ordering::Relaxed)
    }

    /// A copy of it, which was asked for when its rules were `told` all or not.
    fn copy(&self, slot: Arc<Slot>, id: Id, told: bool) -> Arc<Self> {
        let (fleet, berth) = (self.fleet.clone(), self.berth.clone());
        Arc::new(Self {
            id,
            fleet,
            berth,
            copy: Some(slot),
            asked: AtomicU64::new(0),
            gone: CancellationToken::new(),
            over: AtomicBool::new(false),
            storing: Arc::new(Semaphore::new(1)),
            told: AtomicBool::new(told),
            opening: Mutex::default(),
        })
    }
}

/// Waits until a child runs, by when its source has been copied and may play on.
pub async fn copied(children: &[Arc<Vm>]) -> Result<(), VmError> {
    let argv = ["true".to_owned()];
    let runs = children.iter().map(|vm| vm.fleet.vms.exec(&vm.id, "", &argv).boxed());
    match timeout(COPIED, select_ok(runs)).await {
        Ok(ran) => ran.map(drop),
        Err(_) => Err(VmError::Unknown("no copy ran in time".into())),
    }
}

/// How long an answer to [`Vms::ask`] is, and whether its connection takes another request, once that much of it is there.
pub fn length(bytes: &[u8]) -> Option<(usize, bool)> {
    let line = bytes.iter().position(|&b| b == b'\n')?;
    let head: Head = serde_json::from_slice(&bytes[..line]).ok()?;
    let parts = head
        .steps
        .iter()
        .map(|p| p.stdout + p.stderr + p.rows + p.view.unwrap_or(0));
    Some((line + 1 + parts.sum::<usize>(), head.kept))
}

fn parse(bytes: &[u8]) -> Option<Answered> {
    let line = bytes.iter().position(|&b| b == b'\n')?;
    let head: Head = serde_json::from_slice(&bytes[..line]).ok()?;
    if !head.declined.is_empty() {
        return Some(Err(VmError::Refused(head.declined)));
    }
    let declined = |why: &str| Some(Err(VmError::Declined(why.into())));
    if head.steps.iter().any(|p| p.view.is_none()) {
        return declined("its image tells no player's view");
    }
    // The feed tells the truth, which the rules may never hear.
    if head.steps.iter().any(|p| p.rows > 0) {
        return declined("its image tells of the feed beside the player's view");
    }
    let mut left = &bytes[line + 1..];
    let mut next = |n: usize| {
        let (this, rest) = left.split_at_checked(n)?;
        left = rest;
        Some(this.to_vec())
    };
    let reply = |p: &Played| {
        let reply = Reply {
            code: p.code,
            stdout: next(p.stdout)?,
            stderr: next(p.stderr)?,
            rows: next(p.view.unwrap_or(0))?,
        };
        Some((reply, p.us))
    };
    let replies = head.steps.iter().map(reply).collect::<Option<Vec<Timed>>>()?;
    if replies.iter().any(|(r, _)| r.stdout.contains(&SECTION)) {
        return declined("its image tells of the feed behind the reply");
    }
    let of_the_view = |line: &[u8]| line.is_empty() || line.starts_with(br#"{"k":"view""#);
    if !replies
        .iter()
        .all(|(r, _)| r.rows.split(|&b| b == b'\n').all(of_the_view))
    {
        return declined("its image tells of the feed within the player's view");
    }
    Some(Ok((replies, head.steps.iter().any(|p| p.lost > 0))))
}

/// A game as the rules play it.
#[derive(Clone)]
pub struct Handle {
    pub vm: Arc<Vm>,
    /// Whether it is its seat's own game, which a fork becomes when it is adopted.
    pub seated: Arc<AtomicBool>,
    pub part: Part,
    /// Of a copy, what it does for who watches.
    pub tried: Option<Arc<Tried>>,
}

/// Whose game it is.
#[derive(Clone)]
pub enum Part {
    /// A unit's own. It is told of each set of copies made.
    Own {
        tell: Arc<dyn Fn(Copied) + Send + Sync>,
        doing: Arc<Doing>,
        crew: Arc<Crew>,
    },
    /// A copy's, one of a set.
    Copy(Arc<Set>),
}

type Copy = oneshot::Sender<Result<Arc<dyn Machine>, Lost>>;

/// A game that copies are made of as it stands: a seat's own after it was asked `stood` runs, or one of the crew that keeps it with
/// that seat.
#[derive(Clone)]
struct Source {
    vm: Arc<Vm>,
    stood: u64,
    mate: Option<(Arc<Mate>, Arc<Crew>)>,
}

impl Source {
    /// Sorts first where copies are likely to come from soonest: not a game that is behind the hero's or was given up, then not a
    /// host that refused some lately, then the one that has the fewest under way.
    fn order(&self) -> (bool, u32, Reverse<usize>) {
        let late = self
            .mate
            .as_ref()
            .is_some_and(|(mate, crew)| crew.is_late(mate, self.stood));
        let berth = &self.vm.berth;
        (
            late || self.vm.gone.is_cancelled(),
            berth.any().now(),
            Reverse(*berth.copies.free()),
        )
    }

    /// Whether it stands there still, once it has caught up.
    async fn stands(&self) -> bool {
        match &self.mate {
            Some((mate, crew)) => {
                let stands = timeout(BEHIND, mate.stands(self.stood)).await;
                stands.unwrap_or(false) && crew.runs() == Some(self.stood)
            }
            None => self.vm.asked.load(Ordering::Relaxed) == self.stood,
        }
    }
}

impl Handle {
    fn seated(&self) -> bool {
        self.seated.load(Ordering::Relaxed)
    }

    /// The crew that keeps its game with it.
    fn crew(&self) -> Option<&Arc<Crew>> {
        match &self.part {
            Part::Own { crew, .. } => Some(crew),
            Part::Copy(_) => None,
        }
    }

    /// The games its copies can be made of, each on a host of its own.
    fn sources(&self) -> Vec<Source> {
        let own = Source {
            vm: self.vm.clone(),
            stood: self.vm.asked.load(Ordering::Relaxed),
            mate: None,
        };
        let crew = self.crew().and_then(|crew| Some((crew, crew.runs()?)));
        let mates = crew.into_iter().flat_map(|(crew, stood)| {
            crew.mates().into_iter().map(move |mate| Source {
                vm: mate.vm.clone(),
                stood,
                mate: Some((mate, crew.clone())),
            })
        });
        std::iter::once(own).chain(mates).collect()
    }

    /// Makes one fork of a set once its seat has a place for it, and says how many copies it asked for and got. A fork nobody
    /// waits for any more is never made, nor one of a game that has played on since the set was asked for.
    async fn land(
        self,
        source: Source,
        set: Arc<Set>,
        mut copies: Vec<Copy>,
        slots: Vec<Slot>,
        share: Option<Share>,
        first: bool,
    ) -> (usize, usize) {
        let (vm, n) = (&source.vm, copies.len());
        let ready = async {
            let kept = first.then(|| vm.berth.first.clone().try_acquire_owned().ok());
            let place = match kept.flatten() {
                Some(place) => Some(place),
                None => vm.berth.forks.clone().acquire_owned().await.ok(),
            };
            (place, source.stands().await)
        };
        let (place, stands) = tokio::select! {
            biased;
            _ = futures::future::join_all(copies.iter_mut().map(|copy| copy.closed())) => {
                if let Some((tries, nth)) = set.tries() {
                    tries.lost(nth, n, Fate::Dropped);
                }
                return (0, 0);
            }
            ready = ready => ready,
        };
        let labels = vm.fleet.labels([("copy", vm.id.clone())]);
        let expires = SystemTime::now() + COPY_LIFE;
        let told = vm.told();
        let made = match stands {
            true => vm.fork(n, labels, expires, Vec::new(), Some(COPY_WRITES), share).await,
            false => Err(VmError::Refused("its game has played on".into())),
        };
        let forked = match made {
            Ok(forked) => forked,
            Err(e) => {
                tracing::warn!(vm = vm.id, copies = n, error = %e, "copies were not made");
                vm.berth.refused(self.seated(), &e);
                if let Some((tries, nth)) = set.tries() {
                    tries.lost(nth, n, Fate::Refused);
                }
                for copy in copies {
                    let _ = copy.send(Err(e.clone().into()));
                }
                return (n, 0);
            }
        };
        let (made, fleet, berth, seated) = (forked.ids.len(), vm.fleet.clone(), vm.berth.clone(), self.seated());
        if let Some((tries, nth)) = set.tries() {
            tries.landed(nth, made);
            tries.lost(nth, n.saturating_sub(made), Fate::Refused);
        }
        let slots: Vec<Arc<Slot>> = slots.into_iter().map(Arc::new).collect();
        let landing = slots.clone();
        let each = forked.ids.iter().cloned().map(Some).chain(std::iter::repeat(None));
        for ((copy, slot), id) in copies.into_iter().zip(slots).zip(each) {
            let handle = |id| {
                Arc::new(Self {
                    vm: vm.copy(slot, id, told),
                    seated: self.seated.clone(),
                    part: Part::Copy(set.clone()),
                    tried: set.tries().map(|(tries, nth)| tries.copy(nth, self.tried.as_deref())),
                }) as Arc<dyn Machine>
            };
            let _ = copy.send(id.map(handle).ok_or(Lost::Short));
        }
        // The next fork takes its place, and the next set the slots of copies let go of, only once the service is through with
        // this one: each more under way slows them all, and half of one race's copies were let go of before they had landed.
        tokio::spawn(async move {
            match timeout(LANDS, fleet.vms.landed(&forked)).await {
                Ok(Ok(())) => berth.landed(seated),
                Ok(Err(e)) => berth.refused(seated, &e),
                Err(_) => {}
            }
            drop((place, landing));
        });
        (n, made)
    }
}

impl Machine for Handle {
    fn run(&self, steps: Vec<Step>) -> BoxFuture<'_, Result<Vec<Reply>, Lost>> {
        async move {
            let asked = match &self.part {
                Part::Own { doing, .. } => {
                    doing.plays(true);
                    if let Some(tries) = doing.tries() {
                        tries.plays(&steps);
                    }
                    Asked::new(doing.clone(), None, steps.len())
                }
                Part::Copy(set) => set.asked(&self.vm.id, steps.len()),
            };
            let others = self.crew().and_then(|crew| crew.plays(&steps));
            let hangs = async {
                match &others {
                    Some(others) => others.hangs().await,
                    None => std::future::pending().await,
                }
            };
            let replies = tokio::select! {
                biased;
                replies = self.vm.run(&steps) => replies,
                () = hangs => self.vm.note(Err(VmError::Gone("it hangs in a run that another seat's has answered".into()))),
            };
            if let Ok((replies, came)) = &replies {
                let requests = steps.iter().map(|step| &*step.request);
                asked.answered(requests.zip(replies.iter().map(|(_, us)| *us)), *came);
                if let Some(others) = others {
                    others.left(replies);
                }
            }
            if let Some(tried) = &self.tried {
                match &replies {
                    Ok((replies, _)) => {
                        tried.played(steps.iter().zip(replies).map(|(step, _)| step.request.clone()));
                        // From 3 up its game is over.
                        if replies.last().is_some_and(|(reply, _)| reply.code >= 3) {
                            tried.lost(Fate::Died);
                        }
                    }
                    Err(VmError::Unknown(_)) => {}
                    Err(_) => tried.lost(Fate::Refused),
                }
            }
            match &self.part {
                // With no answer it may play on.
                Part::Own { doing, .. } => doing.plays(matches!(replies, Err(VmError::Unknown(_)))),
                Part::Copy(set) => set.answered(),
            }
            Ok(replies?.0.into_iter().map(|(reply, _)| reply).collect())
        }
        .boxed()
    }

    fn fork(&self, n: usize, why: &'static str) -> Vec<BoxFuture<'static, Result<Arc<dyn Machine>, Lost>>> {
        if n == 0 {
            return Vec::new();
        }
        let fleet = &self.vm.fleet;
        let mut sources = self.sources();
        // A host keeps some copies ready, and makes more only slowly: in one race the hero's own made twice what others did, and
        // one in seven of them started cold.
        let (turn, hosts) = (self.crew().map_or(0, |crew| crew.turn()), sources.len());
        sources.rotate_left(turn % hosts);
        sources.sort_by_key(Source::order);
        // Several hosts share a set evenly.
        let size = match sources.len() {
            1 => fleet.sets.fork,
            hosts => n.div_ceil(hosts).clamp(LEAST.min(fleet.sets.fork), fleet.sets.fork),
        };
        let (mut senders, receivers): (Vec<_>, Vec<_>) = (0..n).map(|_| oneshot::channel()).unzip();
        let (mut parts, mut full) = (Vec::new(), 0);
        for source in sources.iter().cycle() {
            let slots = Slot::take(fleet, &source.vm.berth, senders.len().min(size), !self.seated());
            full = if slots.is_empty() { full + 1 } else { 0 };
            if full == sources.len() {
                break;
            }
            if !slots.is_empty() {
                let from = n - senders.len();
                parts.push((source.clone(), senders.drain(..slots.len()).collect(), slots, from));
            }
        }
        let short = senders.len();
        for sender in senders {
            let _ = sender.send(Err(Lost::Short));
        }
        let set = match &self.part {
            Part::Own { doing, .. } => doing.forks(n, why),
            Part::Copy(set) => set.clone(),
        };
        if let Some((tries, nth)) = set.tries() {
            tries.asked(nth, n, why);
            tries.lost(nth, short, Fate::Refused);
        }
        let began = Instant::now();
        // Those a copy asks for are none of the game's.
        let own = matches!(self.part, Part::Own { .. });
        let nth = set.tries().filter(|_| own).map(|(tries, nth)| (tries.game, nth));
        let first = matches!(&self.part, Part::Own { doing, .. } if self.vm.berth.lead.first(doing, why));
        let land = |(source, copies, slots, from)| {
            let share = nth.map(|(game, set)| Share {
                game,
                set,
                why,
                of: n,
                from,
            });
            self.clone().land(source, set.clone(), copies, slots, share, first)
        };
        let batches: Vec<_> = parts.into_iter().map(land).collect();
        // On its own, holding its source: a VM is deleted only once the forks made of it have answered, and copies nobody
        // waits for any more are let go as they land.
        let (part, waited) = (self.part.clone(), set.waited);
        tokio::spawn(async move {
            let landed = futures::future::join_all(batches).await;
            // What was never asked for has not failed.
            let (asked, made) = landed
                .iter()
                .fold((short, 0), |(n, m), (asked, made)| (n + asked, m + made));
            if let Part::Own { tell, .. } = part
                && asked > 0
            {
                tell(Copied {
                    purpose: why,
                    n: asked,
                    made,
                    failed: made < asked,
                    fork_ms: began.elapsed().as_millis() as u64,
                    waited_ms: waited.as_millis() as u64,
                });
            }
        });
        let lost = || Lost::Unknown("the fork was dropped".into());
        receivers
            .into_iter()
            .map(|copy| async move { copy.await.unwrap_or_else(|_| Err(lost())) }.boxed())
            .collect()
    }

    fn hosts(&self) -> usize {
        1 + self.crew().map_or(0, |crew| crew.seats().len())
    }

    fn apart(&self, play: BoxFuture<'static, ()>) -> BoxFuture<'static, ()> {
        let playing = AbortOnDropHandle::new(tokio::spawn(play));
        async move {
            if let Err(e) = playing.await {
                tracing::error!(error = %e, "a copy's play failed");
            }
        }
        .boxed()
    }

    fn room(&self, why: &'static str) -> usize {
        let run = *self.vm.fleet.copies.free();
        let free = run.min(*self.vm.berth.copies.free());
        let (any, own) = (self.vm.berth.any().now(), self.vm.berth.own().now());
        let room = match self.seated() {
            true => free,
            // The seat's own game comes first: its forks hold half the slots at most, and none more while its host has no room
            // for its copies.
            false if own > 0 => 0,
            false => {
                let berth = &self.vm.berth;
                free.min((berth.copies.all / 2).saturating_sub(berth.forked.load(Ordering::Relaxed)))
            }
        };
        let room = (room >> any).max(room.min(FEW));
        let mates = self.crew().map(|crew| crew.mates()).unwrap_or_default();
        let more = mates
            .iter()
            .map(|mate| *mate.vm.berth.copies.free() >> mate.vm.berth.any().now());
        let room = run.min(room + more.sum::<usize>());
        let Part::Own { doing, .. } = &self.part else {
            return room;
        };
        let room = match self.vm.berth.lead.holds(doing, why) {
            true => 0,
            false => room,
        };
        if room == 0 {
            doing.short();
        }
        room
    }
}

impl Berth {
    /// How many copies the seat holds.
    pub fn held(&self) -> usize {
        self.copies.all - *self.copies.free()
    }
}

/// The VM of each seat's game and its host, which a new seat's VM keeps off: seats that shared one paid six times as much for a copy.
/// Without a VM it is where the seat's last game was, which holds nobody off: a fork that inherits the seat is there too.
#[derive(Default)]
pub struct Homes(Mutex<BTreeMap<u16, (Id, String)>>);

impl Homes {
    fn seats(&self) -> std::sync::MutexGuard<'_, BTreeMap<u16, (Id, String)>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Notes where a new VM of a seat's went. Not one that went where another seat's is, unless it may be `anywhere`.
    pub fn moves(&self, seat: u16, vm: &Id, host: String, anywhere: bool) -> bool {
        let mut seats = self.seats();
        let shares = |(other, home): (&u16, &(Id, String))| {
            *other != seat && !home.0.is_empty() && !host.is_empty() && home.1 == host
        };
        let moves = anywhere || !seats.iter().any(shares);
        if moves {
            seats.insert(seat, (vm.clone(), host));
        }
        moves
    }

    /// Notes the VM of the game that takes a seat: a fork's is where its source's was.
    pub fn takes(&self, seat: u16, vm: &Id) {
        self.seats().entry(seat).or_default().0.clone_from(vm);
    }

    /// Notes that a seat's game is over.
    pub fn ends(&self, seat: u16) {
        if let Some((vm, _)) = self.seats().get_mut(&seat) {
            vm.clear();
        }
    }

    /// Notes that a VM is no seat's home any more.
    pub fn leave(&self, vm: &Id) {
        let mut seats = self.seats();
        seats
            .values_mut()
            .filter(|home| home.0 == *vm)
            .for_each(|home| home.0.clear());
    }

    pub fn others(&self, seat: u16) -> Vec<Id> {
        let seats = self.seats();
        let others = seats
            .iter()
            .filter(|(other, home)| **other != seat && !home.0.is_empty());
        others.map(|(_, home)| home.0.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use futures::future::join_all;
    use serde_json::json;

    use super::*;
    use crate::doing::{IDLE, LINGERS, LONGEST};
    use crate::vms::{Heard, NewSnapshot, NewVm, Snapshot};

    /// Makes forks at once, which land when it is told, or never.
    struct Slow(Option<Semaphore>);

    #[async_trait::async_trait]
    impl Vms for Slow {
        async fn fork(&self, fork: NewFork) -> Result<Forked, VmError> {
            Ok(Forked {
                ids: (0..fork.count).map(|i| format!("{}-{i}", fork.request)).collect(),
                operation: fork.request,
            })
        }
        async fn landed(&self, _: &Forked) -> Result<(), VmError> {
            match &self.0 {
                Some(landings) => landings.acquire().await.map(|landing| landing.forget()),
                None => pending().await,
            }
            .map_err(|e| VmError::Unknown(e.to_string()))
        }
        async fn delete(&self, _: &str) -> Result<(), VmError> {
            Ok(())
        }
        async fn create(&self, _: NewVm) -> Result<(Id, String), VmError> {
            pending().await
        }
        async fn extend(&self, _: &str, _: &str, _: SystemTime) -> Result<(), VmError> {
            pending().await
        }
        async fn list(&self, _: &Labels) -> Result<Vec<(Id, String)>, VmError> {
            pending().await
        }
        async fn exec(&self, _: &str, _: &str, _: &[String]) -> Result<Output, VmError> {
            pending().await
        }
        async fn ask(&self, vm: &str, _: u16, _: &[u8]) -> Result<(Vec<u8>, Heard), VmError> {
            match vm {
                "silent" => return pending().await,
                "vm2" => sleep(Duration::from_millis(50)).await,
                _ => {}
            }
            let shows = if vm == "astray" { "elsewhere" } else { "here" };
            let head = format!(
                r#"{{"steps": [{{"code": 0, "stdout": {}, "stderr": 0, "rows": 0, "view": 0}}]}}"#,
                shows.len()
            );
            Ok((format!("{head}\n{shows}").into_bytes(), Heard::default()))
        }
        async fn read(&self, _: &str, _: &str, _: u64) -> Result<Option<Vec<u8>>, VmError> {
            pending().await
        }
        async fn snapshot(&self, _: NewSnapshot) -> Result<Snapshot, VmError> {
            pending().await
        }
        async fn stored(&self, _: &Snapshot) -> Result<(), VmError> {
            pending().await
        }
        async fn drop_snapshot(&self, _: &str) -> Result<(), VmError> {
            pending().await
        }
    }

    /// A seat of 32 copies, in forks of 4 and 2 at once: its own game, and a fork of it.
    fn seat(vms: Arc<Slow>) -> (Arc<Berth>, Handle, Handle) {
        let image = Image {
            snapshot: String::new(),
            start: Vec::new(),
            app: Vec::new(),
            after_fork: Vec::new(),
            save: Vec::new(),
            stop: Vec::new(),
            feed: String::new(),
            port: 0,
        };
        let labels = Labels::from([("owner", "run".to_owned())]);
        let sets = Sets { fork: 4, at_once: 2 };
        let (fleet, _) = Fleet::new(vms, image, labels, 32, sets, CancellationToken::new());
        let berth = Berth::new(32, 2);
        let game = |seated| Handle {
            vm: Vm::new(fleet.clone(), berth.clone(), "vm".into()),
            seated: Arc::new(AtomicBool::new(seated)),
            part: Part::Own {
                tell: Arc::new(|_| ()),
                doing: Arc::default(),
                crew: Crew::new(false),
            },
            tried: None,
        };
        (berth.clone(), game(true), game(false))
    }

    /// The rules may never hear the feed, which tells the truth.
    #[test]
    fn an_answer_that_tells_of_the_feed_is_refused() {
        const VIEW: &str = "{\"k\":\"view\"}\n";
        let says = |rows: usize, out: &str, view: &str| {
            let step =
                json!({"code": 0, "stdout": out.len() - rows, "stderr": 0, "rows": rows, "view": view.len(), "us": 1});
            parse(format!("{}\n{out}{view}", json!({"steps": [step]})).as_bytes()).expect("a whole answer")
        };
        assert!(says(0, "{}", &VIEW.repeat(2)).is_ok());
        assert!(says(4, "{}feed", VIEW).is_err(), "beside it");
        assert!(says(0, "{}\u{1e}1\n{}", VIEW).is_err(), "behind the reply");
        assert!(
            says(0, "{}", &format!("{VIEW}{{\"k\":\"kf\"}}\n{VIEW}")).is_err(),
            "within it"
        );
    }

    /// A seat that was to hold 200 VMs once held 337: a set that is dropped gives back what it
    /// never sent at once, and the rest once the service has finished it, or 10 s later when it never does.
    #[tokio::test(start_paused = true)]
    async fn a_dropped_set_holds_its_slots_until_it_has_landed() {
        for lands in [true, false] {
            let vms = Arc::new(Slow(lands.then(|| Semaphore::new(0))));
            let (berth, own, _) = seat(vms.clone());
            let set = own.fork(16, "fish");
            sleep(Duration::from_secs(1)).await;
            assert_eq!(berth.held(), 16);
            drop(set);
            sleep(Duration::from_secs(1)).await;
            assert_eq!(berth.held(), 8, "two forks of four were sent");
            if let Some(landings) = &vms.0 {
                landings.add_permits(1);
                sleep(Duration::from_secs(1)).await;
                assert_eq!(berth.held(), 4, "one of them has landed");
                landings.add_permits(1);
            }
            sleep(Duration::from_secs(if lands { 1 } else { 7 })).await;
            assert_eq!(berth.held(), if lands { 0 } else { 8 });
            sleep(Duration::from_secs(2)).await;
            assert_eq!(berth.held(), 0);
        }
    }

    /// With every place taken by forks that never land.
    #[tokio::test(start_paused = true)]
    async fn the_set_of_the_game_furthest_on_waits_for_no_other() {
        let (_, own, other) = seat(Arc::new(Slow(Some(Semaphore::new(0)))));
        let under_way = join_all(other.fork(8, "fish"));
        assert_eq!(under_way.await.iter().filter(|copy| copy.is_ok()).count(), 8);
        let waits = other.fork(4, "fish");
        assert!(own.room("sanctum") > 0);
        let first = timeout(Duration::from_secs(1), join_all(own.fork(8, "sanctum"))).await;
        assert!(first.is_ok_and(|all| all.iter().all(Result::is_ok)));
        assert!(timeout(Duration::from_secs(1), join_all(waits)).await.is_err());
    }

    /// A fork that won stood for 45 s on the Plane of Water, where it was offered 8 copies.
    #[tokio::test(start_paused = true)]
    async fn forks_have_half_a_seats_copies_whatever_its_own_game_holds() {
        let (_, own, fork) = seat(Arc::new(Slow(Some(Semaphore::new(100)))));
        let mine = join_all(own.fork(12, "fish")).await;
        assert_eq!((own.room("fish"), fork.room("fish")), (20, 16));
        let theirs = join_all(fork.fork(10, "fish")).await;
        assert_eq!((own.room("fish"), fork.room("fish")), (10, 6));
        drop(theirs);
        sleep(Duration::from_secs(1)).await;
        assert_eq!((own.room("fish"), fork.room("fish")), (20, 16));
        drop(mine);
        sleep(Duration::from_secs(1)).await;
        assert_eq!((own.room("fish"), fork.room("fish")), (32, 16));
    }

    /// A game that waits for too long plays on without copies, which loses it, and one that nobody lets go on loses its seat.
    #[tokio::test(start_paused = true)]
    async fn a_host_is_kept_for_the_game_that_is_furthest_on_for_as_long_as_that_goes_on() {
        let (_, one, two) = seat(Arc::new(Slow(Some(Semaphore::new(100)))));
        let does = |game: &Handle| match &game.part {
            Part::Own { doing, .. } => doing.clone(),
            Part::Copy { .. } => unreachable!(),
        };
        let (first, other) = (does(&one), does(&two));
        let second = Duration::from_secs(1);
        assert_eq!(two.room("sanctum"), 16, "nobody climbs yet");
        assert_eq!((one.room("climb"), two.room("sanctum"), two.room("fish")), (32, 0, 16));
        assert_eq!((one.room("rise"), two.room("climb")), (32, 0));
        for _ in 1..LONGEST.as_secs() {
            sleep(second).await;
            first.plays(false);
        }
        assert_eq!(two.room("climb"), 0);
        sleep(second).await;
        assert_eq!(two.room("climb"), 16, "it has waited long enough");
        other.plays(false);
        assert_eq!(two.room("climb"), 16, "it waits no more for the same game");
        sleep(IDLE - second).await;
        assert_eq!(
            (two.room("climb"), one.room("climb")),
            (16, 0),
            "the first stands still"
        );
        // A set that plays for long, of which its game hears nothing.
        let set = other.forks(1, "climb");
        sleep(IDLE - second).await;
        set.answered();
        sleep(second * 2).await;
        assert_eq!(one.room("climb"), 0, "copies of the other answer");
        other.over();
        other.plays(false);
        assert_eq!(one.room("climb"), 32, "the other is over, whatever it still answers");
    }

    /// One race lost seconds of its last win to a game that lingered.
    #[tokio::test(start_paused = true)]
    async fn a_game_that_lingers_on_the_planes_keeps_no_host() {
        let (_, one, two) = seat(Arc::new(Slow(Some(Semaphore::new(100)))));
        let Part::Own { doing, .. } = &one.part else { return };
        assert_eq!((two.room("climb"), one.room("climb")), (16, 0));
        assert_eq!((one.room("planes"), two.room("climb")), (32, 0), "it is further on");
        for second in 1..=LINGERS.as_secs() {
            sleep(Duration::from_secs(1)).await;
            doing.plays(false);
            let lingers = second == LINGERS.as_secs();
            assert_eq!(two.room("climb"), if lingers { 16 } else { 0 });
        }
        assert_eq!(one.room("astral"), 32, "nor does it wait");
    }

    /// The rules play on without copies once they had none for 30 s, whoever goes first meanwhile.
    #[tokio::test(start_paused = true)]
    async fn a_game_waits_for_no_longer_when_others_take_turns_ahead_of_it() {
        let (_, one, two) = seat(Arc::new(Slow(Some(Semaphore::new(100)))));
        let ahead: Vec<Arc<Doing>> = (0..3).map(|_| Arc::default()).collect();
        let Part::Own { doing, .. } = &two.part else { return };
        let lead = &one.vm.berth.lead;
        let (mut most, mut all, mut since) = (0, 0, 0);
        for second in 0..200 {
            // Another leads every 6 s, and again after the last: the one before it is over, or stands still.
            let first = &ahead[second / 6 % 3];
            ahead.iter().for_each(|game| {
                if !Arc::ptr_eq(game, first) {
                    game.rests()
                }
            });
            first.plays(false);
            lead.holds(first, "climb");
            if two.room("climb") > 0 {
                doing.plays(false);
                since = second + 1;
            } else {
                all += 1;
            }
            most = most.max(second + 1 - since);
            sleep(Duration::from_secs(1)).await;
        }
        let longest = LONGEST.as_secs() as usize;
        assert_eq!(
            (most, all),
            (longest, 3 * longest),
            "at a stretch, and in all for three"
        );
    }

    /// Copies of two seats' games on one host took four times as long.
    #[test]
    fn a_seat_that_a_fork_inherits_keeps_its_host() {
        let (homes, host) = (Homes::default(), || "host".to_owned());
        assert!(homes.moves(1, &"line".into(), host(), false));
        homes.ends(1);
        homes.takes(1, &"fork".into());
        assert!(!homes.moves(2, &"other".into(), host(), false));
    }

    /// Copies of a game that is no longer the hero's would find wishes that the hero then does not get.
    #[tokio::test(start_paused = true)]
    async fn a_seat_whose_game_differs_keeps_the_hero_no_longer() {
        let (berth, mut own, _) = seat(Arc::new(Slow(Some(Semaphore::new(100)))));
        let crew = Crew::new(true);
        if let Part::Own { crew: its, .. } = &mut own.part {
            *its = crew.clone();
        }
        let mates = Berth::new(32, 2);
        let mut vms = Vec::new();
        for (seat, id) in [(2, "vm2"), (3, "astray")] {
            let vm = Vm::new(own.vm.fleet.clone(), mates.clone(), id.into());
            vms.push(vm.clone());
            let crew = crew.clone();
            tokio::spawn(async move { crew.join(seat, vm, 0).await });
        }
        sleep(Duration::from_secs(1)).await;
        assert_eq!(own.hosts(), 3);
        let step = || Step {
            request: "s".into(),
            expect: None,
        };
        assert!(own.run(vec![step()]).await.is_ok());
        sleep(Duration::from_secs(1)).await;
        assert_eq!(crew.seats(), [2].into());
        let set = join_all(own.fork(16, "fish")).await;
        assert_eq!((berth.held(), mates.held()), (8, 8), "the hosts share a set");
        for _ in 0..2 {
            std::mem::forget(join_all(own.fork(4, "fish")).await);
        }
        assert_eq!(
            (berth.held(), mates.held()),
            (12, 12),
            "small sets go to one after the other"
        );
        let turn = join_all(own.fork(4, "fish")).await;
        assert_eq!((berth.held(), mates.held()), (12, 16), "neither comes first each time");
        drop(turn);
        sleep(Duration::from_secs(1)).await;
        // A host that makes none has the fewest under way.
        std::mem::forget(join_all(own.fork(4, "fish")).await);
        mates.any().again();
        std::mem::forget(join_all(own.fork(4, "fish")).await);
        assert_eq!(
            (berth.held(), mates.held()),
            (20, 12),
            "a host that refused some comes last"
        );
        drop(set);
        *mates.any() = Refused::default();
        assert!(own.run(vec![step()]).await.is_ok());
        std::mem::forget(join_all(own.fork(4, "fish")).await);
        assert_eq!(
            (berth.held(), mates.held()),
            (12, 8),
            "one that answers a moment later does not"
        );
        vms[0].gone.cancel();
        std::mem::forget(join_all(own.fork(4, "fish")).await);
        assert_eq!((berth.held(), mates.held()), (16, 8), "a VM that was given up does");
    }

    /// A run that every game stops early in tells as much of a hero's VM that hangs as one they play to its end. A seat alone may
    /// have stopped because its game differs.
    #[tokio::test(start_paused = true)]
    async fn two_seats_that_stop_at_the_same_tell_that_the_hero_hangs() {
        for (seats, hangs) in [(["vm2", "vm3"], true), (["vm2", "astray"], false)] {
            let (berth, mut own, _) = seat(Arc::new(Slow(None)));
            own.vm = Vm::new(own.vm.fleet.clone(), berth, "silent".into());
            let crew = Crew::new(true);
            if let Part::Own { crew: its, .. } = &mut own.part {
                *its = crew.clone();
            }
            for (seat, id) in (2..).zip(seats) {
                let vm = Vm::new(own.vm.fleet.clone(), Berth::new(32, 2), id.into());
                let crew = crew.clone();
                tokio::spawn(async move { crew.join(seat, vm, 0).await });
            }
            // Every answer is of one step.
            let step = || Step {
                request: "s".into(),
                expect: None,
            };
            let ran = timeout(Duration::from_secs(20), own.run(vec![step(), step()])).await;
            assert_eq!(ran.is_ok(), hangs, "{seats:?}");
        }
    }
}
