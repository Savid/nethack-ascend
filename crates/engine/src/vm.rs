//! A game's VM, and the throwaway copies made of it. Letting go of the last handle on one deletes it.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures::future::{BoxFuture, FutureExt, join_all};
use nethack::machine::{Lost, Machine, Reply, Step};
use serde::Serialize;
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::doing::{Doing, Lead, Set};
use crate::vms::{Fork, Id, Share, VmError, Vms};

/// The most copies one fork makes, and how many forks of sets are under way at once.
const FORK: usize = 16;
const AT_ONCE: usize = 4;

/// What every VM of a run shares.
pub struct Fleet {
    pub vms: Arc<dyn Vms>,
    /// How many copies there may be at once.
    all: usize,
    copies: Mutex<Copies>,
    /// Places for the forks of sets, and two more for the sets that the win waits for: in 17 races such a set of the game furthest on
    /// waited 0.2 s behind those of the others.
    forks: Arc<Semaphore>,
    first: Arc<Semaphore>,
    lead: Lead,
    doomed: mpsc::UnboundedSender<Id>,
}

struct Copies {
    free: usize,
    /// How many the forks of the line's game hold.
    forked: usize,
}

impl Fleet {
    /// The future deletes what the run lets go of. It ends once the run is over and all it made is deleted.
    pub fn new(
        vms: Arc<dyn Vms>,
        copies: usize,
        over: CancellationToken,
    ) -> (Arc<Self>, impl Future<Output = ()> + Send) {
        let (doomed, dead) = mpsc::unbounded_channel();
        let bury = bury(vms.clone(), dead, over);
        let fleet = Self {
            vms,
            all: copies,
            copies: Mutex::new(Copies {
                free: copies,
                forked: 0,
            }),
            forks: Arc::new(Semaphore::new(AT_ONCE)),
            first: Arc::new(Semaphore::new(2)),
            lead: Lead::default(),
            doomed,
        };
        (Arc::new(fleet), bury)
    }

    fn copies(&self) -> MutexGuard<'_, Copies> {
        self.copies.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Sees a request that makes VMs through, whoever still waits for it: VMs that nobody takes are let go of, and so deleted.
pub async fn own<T: Send + 'static>(
    work: impl Future<Output = Result<T, VmError>> + Send + 'static,
) -> Result<T, VmError> {
    let done = tokio::spawn(work).await;
    done.unwrap_or_else(|e| Err(VmError::Refused(e.to_string())))
}

/// How long the requests of a run that is over may take to end.
const LAST: Duration = Duration::from_secs(30);

/// Deletes the dead, each on its own.
async fn bury(vms: Arc<dyn Vms>, mut dead: mpsc::UnboundedReceiver<Id>, over: CancellationToken) {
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
        let Some(id) = doomed else { break };
        let vms = vms.clone();
        graves.spawn(async move { vms.delete(&id).await });
        while graves.try_join_next().is_some() {}
    }
    graves.join_all().await;
}

/// A copy's place among the run's, until it is let go of.
struct Slot {
    fleet: Arc<Fleet>,
    /// Whether a fork of the line's game took it.
    fork: bool,
}

impl Slot {
    /// Up to `n` of them.
    fn take(fleet: &Arc<Fleet>, n: usize, fork: bool) -> Vec<Self> {
        let mut copies = fleet.copies();
        let n = n.min(copies.free);
        copies.free -= n;
        if fork {
            copies.forked += n;
        }
        let slot = |_| Self {
            fleet: fleet.clone(),
            fork,
        };
        (0..n).map(slot).collect()
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut copies = self.fleet.copies();
        copies.free += 1;
        if self.fork {
            copies.forked -= 1;
        }
    }
}

/// One set of copies a game's call made: the row of its `copies` event.
#[derive(Debug, Serialize)]
pub struct Copied {
    purpose: &'static str,
    n: usize,
    made: usize,
}

pub struct Vm {
    pub id: Id,
    pub fleet: Arc<Fleet>,
    /// Held by a copy that plays.
    slot: Mutex<Option<Slot>>,
    /// How many runs it was asked for.
    asked: AtomicU64,
    /// What the player is shown of a new game, which its first reply brings.
    opening: Mutex<Vec<u8>>,
    /// Told once its process turns out to have ended by nothing that was played.
    pub gone: CancellationToken,
}

impl Drop for Vm {
    fn drop(&mut self) {
        let _ = self.fleet.doomed.send(std::mem::take(&mut self.id));
    }
}

impl Vm {
    /// A game that is no copy.
    pub fn new(fleet: Arc<Fleet>, id: Id, opening: Vec<u8>) -> Arc<Self> {
        Arc::new(Self {
            id,
            fleet,
            slot: Mutex::default(),
            asked: AtomicU64::new(0),
            opening: Mutex::new(opening),
            gone: CancellationToken::new(),
        })
    }

    /// Plays steps in order, and answers those played.
    async fn run(&self, steps: Vec<Step>) -> Result<Vec<Reply>, VmError> {
        self.asked.fetch_add(1, Ordering::Relaxed);
        let mut replies = self.fleet.vms.run(&self.id, steps).await?;
        if let Some(first) = replies.first_mut() {
            let mut opening = self.opening.lock().unwrap_or_else(PoisonError::into_inner);
            first.rows.splice(0..0, opening.drain(..));
        }
        Ok(replies)
    }

    /// `n` games that stand as this one does, and play on beside it.
    pub async fn fork(self: &Arc<Self>, n: usize) -> Result<Vec<Arc<Self>>, VmError> {
        let source = self.clone();
        let forks = own(async move {
            let ids = source.fleet.vms.fork(&source.id, n, Fork::Games).await?;
            let new = |id| Self::new(source.fleet.clone(), id, Vec::new());
            Ok(ids.into_iter().map(new).collect())
        });
        forks.await
    }

    /// Makes copies of it, one for each slot.
    async fn copies(self: &Arc<Self>, slots: Vec<Slot>, what: Fork) -> Result<Vec<Arc<Self>>, VmError> {
        let source = self.clone();
        let copies = own(async move {
            let ids = source.fleet.vms.fork(&source.id, slots.len(), what).await?;
            let new = |(id, slot)| {
                Arc::new(Self {
                    id,
                    fleet: source.fleet.clone(),
                    slot: Mutex::new(Some(slot)),
                    asked: AtomicU64::new(0),
                    opening: Mutex::default(),
                    gone: CancellationToken::new(),
                })
            };
            Ok(ids.into_iter().zip(slots).map(new).collect())
        });
        copies.await
    }
}

/// A game as the rules play it.
#[derive(Clone)]
pub struct Handle {
    pub vm: Arc<Vm>,
    /// Whether it is the line's own game, which a fork becomes when it is adopted.
    pub seated: Arc<AtomicBool>,
    pub part: Part,
}

/// Whose game it is.
#[derive(Clone)]
pub enum Part {
    /// A unit's own, by its number. It is told of each set of copies made.
    Own {
        game: u32,
        tell: Arc<dyn Fn(Copied) + Send + Sync>,
        doing: Arc<Doing>,
    },
    /// A copy's, one of a set.
    Copy(Arc<Set>),
}

type Copy = oneshot::Sender<Result<Arc<dyn Machine>, Lost>>;

impl Handle {
    fn seated(&self) -> bool {
        self.seated.load(Ordering::Relaxed)
    }

    /// Makes one fork of a set once there is a place for it, and says how many copies it made. A fork nobody waits for any more is never
    /// made, nor one of a game that has played on since the set was asked for: that is after its `stood`th run.
    async fn land(
        self,
        stood: u64,
        set: Arc<Set>,
        mut copies: Vec<Copy>,
        slots: Vec<Slot>,
        what: Fork,
        first: bool,
    ) -> Option<usize> {
        let (fleet, n) = (&self.vm.fleet, copies.len());
        let place = async {
            let kept = first.then(|| fleet.first.clone().try_acquire_owned().ok());
            match kept.flatten() {
                Some(place) => Some(place),
                None => fleet.forks.clone().acquire_owned().await.ok(),
            }
        };
        let _place = tokio::select! {
            biased;
            _ = join_all(copies.iter_mut().map(|copy| copy.closed())) => return None,
            place = place => place,
        };
        let made = match self.vm.asked.load(Ordering::Relaxed) == stood {
            true => self.vm.copies(slots, what).await,
            false => Err(VmError::Refused("its game has played on".into())),
        };
        let made = match made {
            Ok(made) => made,
            Err(e) => {
                tracing::warn!(vm = self.vm.id, copies = n, error = %e, "copies were not made");
                // One that has played on since may have ended by that, and its reply says how.
                if matches!(e, VmError::Gone(_)) && self.vm.asked.load(Ordering::Relaxed) == stood {
                    self.vm.gone.cancel();
                }
                for copy in copies {
                    let _ = copy.send(Err(e.clone().into()));
                }
                return Some(0);
            }
        };
        let landed = made.len();
        for (copy, vm) in copies.into_iter().zip(made) {
            let _ = copy.send(Ok(Arc::new(Self {
                vm,
                seated: self.seated.clone(),
                part: Part::Copy(set.clone()),
            })));
        }
        Some(landed)
    }
}

impl Machine for Handle {
    fn run(&self, steps: Vec<Step>) -> BoxFuture<'_, Result<Vec<Reply>, Lost>> {
        async move {
            if let Part::Own { doing, .. } = &self.part {
                doing.plays(true);
            }
            let replies = self.vm.run(steps).await;
            match &self.part {
                Part::Own { doing, .. } => doing.plays(false),
                Part::Copy(set) => set.answered(),
            }
            Ok(replies?)
        }
        .boxed()
    }

    fn lands(&self) {
        drop(self.vm.slot.lock().unwrap_or_else(PoisonError::into_inner).take());
    }

    fn fork(&self, n: usize, why: &'static str) -> Vec<BoxFuture<'static, Result<Arc<dyn Machine>, Lost>>> {
        if n == 0 {
            return Vec::new();
        }
        let fleet = &self.vm.fleet;
        let (mut senders, receivers): (Vec<_>, Vec<_>) = (0..n).map(|_| oneshot::channel()).unzip();
        let mut parts = Vec::new();
        while !senders.is_empty() {
            let slots = Slot::take(fleet, senders.len().min(FORK), !self.seated());
            if slots.is_empty() {
                break;
            }
            let from = n - senders.len();
            parts.push((senders.drain(..slots.len()).collect(), slots, from));
        }
        let short = senders.len();
        for sender in senders {
            let _ = sender.send(Err(Lost::Short));
        }
        // Those a copy asks for are none of the game's.
        let (set, game) = match &self.part {
            Part::Own { doing, game, .. } => (doing.forks(n, why), Some(*game)),
            Part::Copy(set) => (set.clone(), None),
        };
        let first = matches!(&self.part, Part::Own { doing, .. } if fleet.lead.first(doing, why));
        let stood = self.vm.asked.load(Ordering::Relaxed);
        let land = |(copies, slots, from)| {
            let share = game.map(|game| Share {
                game,
                set: set.nth,
                why,
                of: n,
                from,
            });
            self.clone()
                .land(stood, set.clone(), copies, slots, Fork::Copies(share), first)
        };
        let forks: Vec<_> = parts.into_iter().map(land).collect();
        // On its own, holding its source: a VM is deleted only once the forks made of it have answered, and copies nobody
        // waits for any more are let go as they land.
        let part = self.part.clone();
        tokio::spawn(async move {
            let landed = join_all(forks).await;
            if let Part::Own { tell, .. } = part
                && (short > 0 || landed.iter().any(Option::is_some))
            {
                tell(Copied {
                    purpose: why,
                    n,
                    made: landed.into_iter().flatten().sum(),
                });
            }
        });
        let lost = || Lost::Unknown("the fork was dropped".into());
        receivers
            .into_iter()
            .map(|copy| async move { copy.await.unwrap_or_else(|_| Err(lost())) }.boxed())
            .collect()
    }

    fn leads(&self, n: usize, why: &'static str) -> Option<BoxFuture<'static, Result<Arc<dyn Machine>, Lost>>> {
        let Part::Own { doing, game, tell } = &self.part else {
            return None;
        };
        let fleet = &self.vm.fleet;
        let slots = Slot::take(fleet, 1, !self.seated());
        if slots.is_empty() {
            return None;
        }
        let set = doing.forks(n, why);
        let share = Share {
            game: *game,
            set: set.nth,
            why,
            of: n,
            from: 0,
        };
        let (first, stood) = (fleet.lead.first(doing, why), self.vm.asked.load(Ordering::Relaxed));
        let (sender, lead) = oneshot::channel();
        let land = self
            .clone()
            .land(stood, set, vec![sender], slots, Fork::Leads(share), first);
        let tell = tell.clone();
        tokio::spawn(async move {
            if let Some(made) = land.await {
                let made = made * n;
                tell(Copied { purpose: why, n, made });
            }
        });
        let lost = || Lost::Unknown("the fork was dropped".into());
        Some(async move { lead.await.unwrap_or_else(|_| Err(lost())) }.boxed())
    }

    fn leaves(&self, i: usize) -> BoxFuture<'static, Result<Arc<dyn Machine>, Lost>> {
        let (this, slots) = (self.clone(), Slot::take(&self.vm.fleet, 1, !self.seated()));
        async move {
            if slots.is_empty() {
                return Err(Lost::Short);
            }
            let mut made = this.vm.copies(slots, Fork::Leaves(i)).await?;
            let vm = made.pop().ok_or(Lost::Short)?;
            Ok(Arc::new(Self { vm, ..this }) as Arc<dyn Machine>)
        }
        .boxed()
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
        let fleet = &self.vm.fleet;
        let room = {
            let copies = fleet.copies();
            match self.seated() {
                true => copies.free,
                // The line's own game comes first: its forks hold half the slots at most.
                false => copies.free.min((fleet.all / 2).saturating_sub(copies.forked)),
            }
        };
        let Part::Own { doing, .. } = &self.part else {
            return room;
        };
        let room = if fleet.lead.holds(doing, why) { 0 } else { room };
        if room == 0 {
            doing.short();
        }
        room
    }
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use tokio::time::timeout;

    use super::*;
    use crate::doing::{IDLE, LINGERS, LONGEST};

    /// Makes forks at once, or so many that never land first.
    struct Slow(AtomicU64);

    #[async_trait::async_trait]
    impl Vms for Slow {
        async fn fork(&self, vm: &str, count: usize, _: Fork) -> Result<Vec<Id>, VmError> {
            if self
                .0
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1))
                .is_ok()
            {
                return pending().await;
            }
            Ok((0..count).map(|i| format!("{vm}-{i}")).collect())
        }
        async fn delete(&self, _: &str) {}
        async fn begin(&self) -> Result<(Id, Vec<u8>), VmError> {
            pending().await
        }
        async fn restore(&self, _: &str) -> Result<Id, VmError> {
            pending().await
        }
        async fn run(&self, _: &str, _: Vec<Step>) -> Result<Vec<Reply>, VmError> {
            pending().await
        }
        async fn snapshot(&self, _: &str) -> Result<Id, VmError> {
            pending().await
        }
        async fn save(&self, _: &str) -> Result<Reply, VmError> {
            pending().await
        }
        async fn forget(&self, _: &str) {}
    }

    /// The line's own game and a fork of it, with so many copies between them. The first `stuck` forks of sets never land.
    fn games(copies: usize, stuck: u64) -> (Handle, Handle) {
        let slow = Slow(AtomicU64::new(stuck));
        let (fleet, _) = Fleet::new(Arc::new(slow), copies, CancellationToken::new());
        let game = |seated| Handle {
            vm: Vm::new(fleet.clone(), "vm".into(), Vec::new()),
            seated: Arc::new(AtomicBool::new(seated)),
            part: Part::Own {
                game: 1,
                tell: Arc::new(|_| ()),
                doing: Arc::default(),
            },
        };
        (game(true), game(false))
    }

    /// With every place taken by forks that never land.
    #[tokio::test(start_paused = true)]
    async fn the_set_of_the_game_furthest_on_waits_for_no_other() {
        let (own, other) = games(100, 4);
        let under_way = other.fork(64, "fish");
        sleep(Duration::from_secs(1)).await;
        assert!(own.room("sanctum") > 0);
        let first = timeout(Duration::from_secs(1), join_all(own.fork(8, "sanctum"))).await;
        assert!(first.is_ok_and(|all| all.iter().all(Result::is_ok)));
        assert!(timeout(Duration::from_secs(1), join_all(under_way)).await.is_err());
    }

    /// A fork that won stood for 45 s on the Plane of Water, where it was offered 8 copies.
    #[tokio::test(start_paused = true)]
    async fn forks_have_half_the_copies_whatever_the_lines_own_game_holds() {
        let (own, fork) = games(32, 0);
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

    /// A game that waits for too long plays on without copies, which loses it, and one that nobody lets go on is given up.
    #[tokio::test(start_paused = true)]
    async fn the_game_furthest_on_goes_first_for_as_long_as_it_goes_on() {
        let (one, two) = games(32, 0);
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
    async fn a_game_that_lingers_on_the_planes_goes_first_no_longer() {
        let (one, two) = games(32, 0);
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
        let (one, two) = games(32, 0);
        let ahead: Vec<Arc<Doing>> = (0..3).map(|_| Arc::default()).collect();
        let Part::Own { doing, .. } = &two.part else { return };
        let lead = &one.vm.fleet.lead;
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
}
