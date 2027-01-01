//! Copies of a game, which show what it would come to. No dice are rolled anew in one: copies part only by the turns each
//! waits first, and what one shows the game will show too, if it is played the same.

use std::pin::Pin;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};
use std::time::Duration;

use futures::channel::{mpsc, oneshot};
use futures::future::{AbortHandle, BoxFuture, FutureExt, abortable};
use futures::stream::{FuturesUnordered, Stream, StreamExt};

use crate::data::{Class, Kind};
use crate::geom::Spot;
use crate::kit::Phase;
use crate::legs::RELICS;
use crate::machine::{Clock, Lost, Machine, Step};
use crate::map::route::drowns;
use crate::play::{Game, Halt};
use crate::proto::reply::Death;
use crate::state::{Item, Relics, State};
use crate::text::Conditions;

type Fork = BoxFuture<'static, Result<Arc<dyn Machine>, Lost>>;
/// A copy as it is to begin.
type Begun = BoxFuture<'static, Result<Game, Lost>>;

/// What a copy came to.
pub struct Tried<T> {
    /// Which of the set it was.
    pub index: usize,
    /// What its leg answered.
    pub out: Result<T, Halt>,
    pub state: State,
    pub log: Vec<Step>,
    /// The copy itself, there for the game to go on as for as long as this is held. The best of a set was let go of with the rest once
    /// some hundred more had come, and its keys led elsewhere: 72 of 274 heroes lost the copy that had come past Orcus so.
    _copy: Arc<dyn Machine>,
}

/// A set of copies, each playing the same leg from its own dice: a stream of what they come to, in the order they land.
/// Dropping it stops and deletes those still playing, so whoever has seen enough just leaves. It ends after a while without
/// the ones that have not landed: one copy that never answers would hold the game still until its seat is taken from it.
pub struct Copies<T> {
    playing: FuturesUnordered<BoxFuture<'static, Option<Tried<T>>>>,
    /// What ends the wait for a copy that has not come.
    coming: Vec<AbortHandle>,
    clock: Arc<dyn Clock>,
    began: Duration,
    /// How many were forked, but for those that never came, and how many landed.
    forked: usize,
    came: usize,
    /// How long it took till enough had for the rest to be hurried.
    took: Option<Duration>,
    hurried: bool,
    longest: Duration,
    end: BoxFuture<'static, ()>,
    /// What makes the copies as they are wanted ([`Game::slipping`]).
    makes: Option<BoxFuture<'static, ()>>,
    /// Told to the game once the set is over.
    _fate: Fate,
}

/// Counts the copies of a set that came back alive and those that died.
struct Fate {
    forked: usize,
    clock: Arc<dyn Clock>,
    began: Duration,
    /// Those that lived, and those that died.
    seen: Arc<Mutex<(usize, usize)>>,
    sets: Arc<Mutex<Vec<Fared>>>,
}

/// How a set of copies ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fared {
    /// Whether one came back alive, or too few came back to tell.
    pub lived: bool,
    pub took: Duration,
}

impl Drop for Fate {
    fn drop(&mut self) {
        /// A few copies that try a trifle tell nothing.
        const FEW: usize = 16;
        let (lived, died) = *self.seen.lock().unwrap_or_else(PoisonError::into_inner);
        if self.forked < FEW || lived + died == 0 {
            return;
        }
        let fared = Fared {
            lived: lived > 0 || 4 * died < 3 * self.forked,
            took: self.clock.now().saturating_sub(self.began),
        };
        self.sets.lock().unwrap_or_else(PoisonError::into_inner).push(fared);
    }
}

/// How long the copies of a set play at most. A seat that shows no turn for 60 s goes on from a point.
const LONGEST: Duration = Duration::from_secs(45);
/// Once three in four have landed, and one worth playing with them, the rest get so many times as long as those took, and a while
/// at the least. Of 428 sets on the way to the Bell and up from it no choice would have been another. The one that is worth it
/// must be waited for: half the copies of a set for the Sanctum died in 0.3 s, and the first that came through took 5.
const TIMES: u32 = 4;
const LEAST: Duration = Duration::from_secs(2);

impl Game {
    /// Forks `n` copies for `why`, fewer when there is no room, and plays `leg` in each.
    pub fn copies<T, F>(&self, n: usize, why: &'static str, leg: F) -> Copies<T>
    where
        T: Send + 'static,
        F: for<'g> Fn(usize, &'g mut Game) -> BoxFuture<'g, Result<T, Halt>> + Send + Sync + 'static,
    {
        self.copies_from(0, n, why, leg)
    }

    /// The same for the part of a set that begins with its copy `from`.
    pub fn copies_from<T, F>(&self, from: usize, n: usize, why: &'static str, leg: F) -> Copies<T>
    where
        T: Send + 'static,
        F: for<'g> Fn(usize, &'g mut Game) -> BoxFuture<'g, Result<T, Halt>> + Send + Sync + 'static,
    {
        let stands = Arc::new(self.state.clone());
        let begins = |fork: Fork| -> Begun {
            let (stands, clock) = (stands.clone(), self.clock.clone());
            fork.map(move |made| made.map(|machine| Game::new(machine, clock, (*stands).clone())))
                .boxed()
        };
        let forks = self.machine().fork(n.min(self.machine().room(why)), why);
        self.set(from, forks.into_iter().map(begins).collect(), leg)
    }

    /// The same for copies whose leg begins with as many slips of the hand as `slips` says ([`crate::call::slip`]), no fewer for each than for the one
    /// before. One copy types them all and leaves another behind after each: 64 that each typed their own took a fifth of all the time in the fights
    /// before the ritual. Each has typed the same keys as it would have by itself, and so has the same dice.
    pub fn slipping<T, F>(&self, n: usize, why: &'static str, slips: impl Fn(usize) -> u16, leg: F) -> Copies<T>
    where
        T: Send + 'static,
        F: for<'g> Fn(usize, &'g mut Game) -> BoxFuture<'g, Result<T, Halt>> + Send + Sync + 'static,
    {
        /// How many copies there are ahead of those that have played.
        const AHEAD: usize = 12;
        let room = self.machine().room(why);
        let able = room > AHEAD && self.state.view.prompt.is_none();
        let n = n.min(room);
        let on = self.state.slips_on().filter(|_| able && n > 0);
        let Some((on, lead)) = on.and_then(|on| Some((on, self.machine().leads(n, why)?))) else {
            return self.copies(n, why, leg);
        };
        let slips: Vec<u16> = (0..n).map(slips).collect();
        let (send, forks): (Vec<_>, Vec<_>) = (0..n).map(|_| oneshot::channel()).unzip();
        let (played, mut done) = mpsc::unbounded::<()>();
        let (game, clock, state) = (self.machine().clone(), self.clock.clone(), self.state.clone());
        let makes = self.machine().apart(Box::pin(async move {
            let mut send = send.into_iter().enumerate();
            let whole = async {
                let mut lead = Game::new(lead.await.ok()?, clock.clone(), state.clone());
                (lead.thrown, lead.copy) = (true, true);
                let (mut typed, mut ahead) = (0, 0);
                while let Some(often) = slips.get(n - send.len()) {
                    if ahead >= AHEAD {
                        done.next().await;
                        ahead -= 1;
                    }
                    while typed < *often {
                        if !matches!(crate::call::slip_on(&mut lead, on, typed).await, Ok(true)) {
                            return None;
                        }
                        typed += 1;
                    }
                    let (i, to) = send.next()?;
                    // Nobody waits for it any more.
                    if to.is_canceled() {
                        continue;
                    }
                    let made = lead.machine().leaves(i).await;
                    ahead += usize::from(made.is_ok());
                    let _ = to.send(made.map(|machine| lead.twin(machine, (typed, on.0))));
                }
                Some(())
            };
            // The rest type their own, if the game doesn't ask for a name.
            if whole.await.is_none() {
                let forks = game.fork(send.len(), why);
                for ((_, to), fork) in send.zip(forks) {
                    let _ = to.send(
                        fork.await
                            .map(|machine| Game::new(machine, clock.clone(), state.clone())),
                    );
                }
            }
        }));
        let begins = |made: oneshot::Receiver<Result<Game, Lost>>| -> Begun {
            async move { made.await.unwrap_or(Err(Lost::Short)) }.boxed()
        };
        let set = self.set(0, forks.into_iter().map(begins).collect(), move |i, c| {
            let (play, played) = (leg(i, c), played.clone());
            async move {
                let out = play.await;
                let _ = played.unbounded_send(());
                out
            }
            .boxed()
        });
        Copies {
            makes: Some(makes),
            ..set
        }
    }

    fn set<T, F>(&self, from: usize, forks: Vec<Begun>, leg: F) -> Copies<T>
    where
        T: Send + 'static,
        F: for<'g> Fn(usize, &'g mut Game) -> BoxFuture<'g, Result<T, Halt>> + Send + Sync + 'static,
    {
        let leg = Arc::new(leg);
        let mut coming = Vec::with_capacity(forks.len());
        let seen: Arc<Mutex<(usize, usize)>> = Arc::default();
        let play = |(index, fork): (usize, Begun)| {
            let (fork, stop) = abortable(fork);
            coming.push(stop);
            let (leg, heard) = (leg.clone(), self.heard.clone());
            let seen = seen.clone();
            let (done, came) = oneshot::channel();
            let work = self.machine().apart(Box::pin(async move {
                // One that never came is one try fewer.
                let Ok(Ok(mut game)) = fork.await else { return };
                game.thrown = true;
                let out = leg(index, &mut game).await;
                {
                    let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                    seen.0 += usize::from(!game.died);
                    seen.1 += usize::from(game.died);
                }
                let copy = game.machine().clone();
                copy.lands();
                let (state, log) = game.into_log();
                heard
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(state.dungeon.clone());
                let _ = done.send(Tried {
                    index,
                    out,
                    state,
                    log,
                    _copy: copy,
                });
            }));
            Box::pin(async move {
                work.await;
                came.await.ok()
            }) as BoxFuture<'static, _>
        };
        let playing: FuturesUnordered<_> = (from..).zip(forks).map(play).collect();
        self.tries.fetch_add(playing.len() as u64, Ordering::Relaxed);
        let forked = playing.len();
        Copies {
            forked,
            came: 0,
            playing,
            coming,
            clock: self.clock.clone(),
            began: self.clock.now(),
            took: None,
            hurried: false,
            longest: LONGEST,
            end: self.clock.sleep(LONGEST),
            makes: None,
            _fate: Fate {
                forked,
                clock: self.clock.clone(),
                began: self.clock.now(),
                seen,
                sets: self.sets.clone(),
            },
        }
    }
}

impl<T> Stream for Copies<T> {
    type Item = Tried<T>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Tried<T>>> {
        if self.makes.as_mut().is_some_and(|makes| makes.poll_unpin(cx).is_ready()) {
            self.makes = None;
        }
        loop {
            match self.playing.poll_next_unpin(cx) {
                Poll::Ready(Some(tried)) => {
                    self.landed(tried.is_some());
                    if tried.is_some() {
                        return Poll::Ready(tried);
                    }
                }
                Poll::Ready(None) => return Poll::Ready(None),
                Poll::Pending if self.end.poll_unpin(cx).is_ready() => {
                    self.playing.clear();
                    return Poll::Ready(None);
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

/// What a judge makes of a copy as it lands.
pub enum Verdict {
    /// Not to be played.
    Never,
    /// To be played unless one of a higher score lands.
    Worth(i64),
    /// Good enough: the rest are stopped, and this one is played.
    Take,
}

impl<T> Copies<T> {
    /// Counts one that landed, or that never came: a set most of whose forks were refused at once waits for the rest.
    fn landed(&mut self, came: bool) {
        self.came += usize::from(came);
        self.forked -= usize::from(!came);
        // Of three or five one that never answers is less than a quarter.
        let enough = 4 * self.came >= 3 * self.forked || self.forked >= 3 && self.came + 1 >= self.forked;
        if self.came > 0 && enough && self.took.is_none() {
            self.took = Some(self.clock.now().saturating_sub(self.began));
            self.pace();
        }
    }

    /// Lets the copies still playing no longer hold up the game: one that landed is worth playing.
    pub fn hurry(&mut self) {
        if !self.hurried {
            self.hurried = true;
            self.pace();
        }
    }

    fn pace(&mut self) {
        if let Some(took) = self.took.filter(|_| self.hurried) {
            let now = self.clock.now().saturating_sub(self.began);
            let end = (took * TIMES).max(now + LEAST).min(self.longest.max(now));
            self.end = self.clock.sleep(end - now);
        }
    }

    /// Ends the set after `longest` at the most, for copies that have less to do.
    pub fn within(self, longest: Duration) -> Self {
        let end = self.clock.sleep(longest);
        Copies { longest, end, ..self }
    }

    /// As [`Copies::hurry`] from the start, for a set whose copies are each as likely to be worth nothing.
    pub fn hurried(self) -> Self {
        Copies { hurried: true, ..self }
    }

    /// What has no more copies made for the set, once one of it will be played: those that have come play on.
    pub fn cut(&mut self) -> impl Fn() + Send + Sync + use<T> {
        let coming = std::mem::take(&mut self.coming);
        move || coming.iter().for_each(AbortHandle::abort)
    }

    /// How many there are still to land.
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.playing.len()
    }

    /// The copy to play. It is known as soon as one is good enough, not when the slowest lands. On a tie the lowest index
    /// stands, so the order they land in changes nothing.
    pub async fn best(self, judge: impl FnMut(&Tried<T>) -> Verdict) -> Option<Tried<T>> {
        let mut best = None;
        self.better(&mut best, judge).await;
        best.map(|(_, t)| t)
    }

    /// Puts it in `best`, where a part of the set before this one may have left one. Says whether it is good enough.
    pub async fn better(
        mut self,
        best: &mut Option<(i64, Tried<T>)>,
        mut judge: impl FnMut(&Tried<T>) -> Verdict,
    ) -> bool {
        let n = self.len();
        while let Some(t) = self.next().await {
            // One that never answers held a Tourist over a scroll for 45 s, none of the others being worth playing.
            if 8 * self.len() <= n || n >= 3 && self.len() <= 1 {
                self.hurry();
            }
            match judge(&t) {
                Verdict::Take => {
                    *best = Some((i64::MAX, t));
                    return true;
                }
                Verdict::Never => {}
                Verdict::Worth(score) => {
                    let beats = |(s, b): &(i64, Tried<T>)| score > *s || score == *s && t.index < b.index;
                    if best.as_ref().is_none_or(beats) {
                        *best = Some((score, t));
                    }
                    self.hurry();
                }
            }
        }
        false
    }
}

/// What a copy cost its hero, beside the state it was made from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Harm {
    Died,
    /// It ended whole, but only an amulet of life saving brought it back.
    LifeSaved,
    /// A condition that kills if left.
    Deadly(Conditions),
    Blind,
    Lycanthropy,
    Luck(i8),
    Levels(u8),
    /// So much of the enchantment of the armor it wears, which a disenchanter takes with each blow and nothing brings back.
    Drained(i16),
    /// The curse on an item that had none.
    Cursed(Kind),
    /// Something worn or kept that is gone, or an artifact or relic.
    Lost(Kind),
    /// Armor that a succubus took off.
    Undressed(Kind),
    /// The potions of its climb ([`State::restocks`]): water got into the bag, or a blow threw it off the potions it had put down.
    Stranded,
}

impl<T> Tried<T> {
    /// What it cost, worst first. Whoever judges says which of them a leg may bear.
    pub fn harms(&self, before: &State) -> Vec<Harm> {
        let died = matches!(self.out, Err(Halt::Over(ref d)) if *d != Death::Ascended);
        let mut harms: Vec<Harm> = died.then_some(Harm::Died).into_iter().collect();
        harms.extend(harms_between(before, &self.state));
        harms
    }

    pub fn died(&self) -> bool {
        matches!(self.out, Err(Halt::Over(ref d)) if *d != Death::Ascended)
    }
}

/// What the hero of `after` has lost since `before`.
pub fn harms_between(before: &State, after: &State) -> Vec<Harm> {
    let mut harms = Vec::new();
    let (b, a) = (&before.hero, &after.hero);
    let saves = |s: &State| {
        s.pack
            .items
            .iter()
            .filter(|i| i.kind == Kind::AMULET_OF_LIFE_SAVING)
            .map(|i| i.count)
            .sum::<u32>()
    };
    // The game takes the amulet as it saves its wearer. One taken off, dropped or stolen leaves no such message.
    let saved = after.saved_life > before.saved_life;
    if saves(after) < saves(before) && saved {
        harms.push(Harm::LifeSaved);
    }
    let new = a.conditions.beyond(b.conditions);
    if new.has(Conditions::DEADLY) {
        harms.push(Harm::Deadly(new));
    }
    if new.has(Conditions::BLIND) {
        harms.push(Harm::Blind);
    }
    if a.lycanthrope && !b.lycanthrope {
        harms.push(Harm::Lycanthropy);
    }
    if a.favor.luck < b.favor.luck {
        harms.push(Harm::Luck(b.favor.luck - a.favor.luck));
    }
    if a.xl < b.xl {
        harms.push(Harm::Levels(b.xl - a.xl));
    }
    let now = |id: u32| after.pack.all().find(|i| i.id == id);
    let dear = |i: &Item| {
        i.on()
            || i.artifact.is_some()
            || matches!(i.kind.class(), Class::Amulet | Class::Ring | Class::Wand | Class::Tool)
    };
    for i in before.pack.all() {
        match now(i.id) {
            Some(n) if n.cursed() && !i.cursed() => harms.push(Harm::Cursed(i.kind)),
            Some(n) if i.on() && !n.on() && i.kind.class() == Class::Armor && before.phase() != Phase::Stock => {
                harms.push(Harm::Undressed(i.kind));
            }
            None if dear(i) && !(saved && i.kind == Kind::AMULET_OF_LIFE_SAVING) => harms.push(Harm::Lost(i.kind)),
            _ => {}
        }
    }
    if after.restocks() && !before.restocks() {
        harms.push(Harm::Stranded);
    }
    let armor = before
        .pack
        .items
        .iter()
        .filter(|i| i.on() && i.kind.class() == Class::Armor);
    let drained = armor.filter_map(|i| Some((i.spe - now(i.id)?.spe).max(0))).sum();
    if drained > 0 {
        harms.push(Harm::Drained(drained));
    }
    // Killed over lava, the Wizard let the Book fall where nothing brings it up from.
    let hunted = |relic: Kind| after.legs.hunt.is_some_and(|h| h.relic == relic) && !after.pack.holds(relic);
    let fallen = |s: &State, relic: Kind| s.dropped_by(relic).map(|k| k.at);
    let sunk = |at: Spot| after.on_level(at.place) && after.level().is_some_and(|l| drowns(l.terrain(at.at)));
    for relic in RELICS.into_iter().filter(|r| hunted(*r)) {
        if fallen(before, relic).is_none() && fallen(after, relic).is_some_and(sunk) {
            harms.push(Harm::Lost(relic));
        }
    }
    harms
}

impl Harm {
    /// Whether no gain is worth it.
    pub fn grave(&self, held: Relics) -> bool {
        match self {
            Harm::Died | Harm::Lycanthropy | Harm::LifeSaved | Harm::Deadly(_) => true,
            Harm::Luck(_) | Harm::Lost(_) | Harm::Undressed(_) | Harm::Stranded => true,
            Harm::Cursed(k) => matches!(
                *k,
                Kind::BELL_OF_OPENING | Kind::CANDELABRUM_OF_INVOCATION | Kind::SPE_BOOK_OF_THE_DEAD
            ),
            // The Amulet's climb goes on blind and a level short.
            Harm::Blind | Harm::Levels(_) => !held.amulet,
            Harm::Drained(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;
    use futures::future::{pending, ready};
    use serde_json::{Value, json};

    use super::*;
    use crate::machine::Reply;
    use crate::state::{Bless, Worn};

    struct Still;

    impl Clock for Still {
        fn now(&self) -> Duration {
            Duration::ZERO
        }

        fn sleep(&self, _: Duration) -> BoxFuture<'static, ()> {
            pending().boxed()
        }
    }

    /// A game that asks for a name for whatever is typed, unless it is `mute`, and may leave copies behind as it is typed at, if it `leads`.
    #[derive(Clone)]
    struct Names {
        typed: Arc<Mutex<String>>,
        mute: bool,
        leads: bool,
    }

    impl Names {
        fn copy(&self) -> Fork {
            let typed = self.typed.lock().expect("the keys").clone();
            let copy = Names {
                typed: Arc::new(Mutex::new(typed)),
                ..self.clone()
            };
            ready(Ok(Arc::new(copy) as Arc<dyn Machine>)).boxed()
        }
    }

    impl Machine for Names {
        fn run(&self, steps: Vec<Step>) -> BoxFuture<'_, Result<Vec<Reply>, Lost>> {
            let asks = if self.mute {
                ""
            } else {
                "What do you want to name this dagger?"
            };
            let reply = |step: &Step| {
                let asked: Value = serde_json::from_str(&step.request).expect("a request");
                self.typed
                    .lock()
                    .expect("the keys")
                    .push_str(asked["keys"].as_str().unwrap_or_default());
                Reply {
                    stdout: json!({"code": 0, "text": asks, "facts": {}}).to_string().into_bytes(),
                    // Once it bears a name, the sword passes for nothing to slip on.
                    rows: br#"{"k":"view","t":1,"less":[1]}"#.to_vec(),
                    ..Reply::default()
                }
            };
            ready(Ok(steps.iter().map(reply).collect())).boxed()
        }

        fn fork(&self, n: usize, _: &'static str) -> Vec<Fork> {
            (0..n).map(|_| self.copy()).collect()
        }

        fn leads(&self, _: usize, _: &'static str) -> Option<Fork> {
            self.leads.then(|| self.copy())
        }

        fn leaves(&self, _: usize) -> Fork {
            self.copy()
        }

        fn room(&self, _: &'static str) -> usize {
            64
        }
    }

    /// Whoever types the slips, each copy has typed the same keys: on those hang its dice.
    #[test]
    fn a_copy_left_behind_has_typed_what_it_would_have() {
        let typed = |leads: bool, mute: bool| {
            let machine = Names {
                typed: Arc::default(),
                mute,
                leads,
            };
            let mut state = State::default();
            state.pack.items.push(Item {
                id: 1,
                letter: Some('a'),
                kind: Kind::LONG_SWORD,
                count: 1,
                bless: Bless::Uncursed,
                spe: 0,
                eroded: 0,
                greased: false,
                lit: false,
                look: String::new(),
                artifact: None,
                of: None,
                worn: Worn(0),
                name: String::new(),
                contents: Vec::new(),
            });
            let g = Game::new(Arc::new(machine), Arc::new(Still), state);
            let often = |i: usize| (i / 4 * 7) as u16;
            let set = g.slipping(40, "a fight", often, move |i, c| {
                Box::pin(async move {
                    if often(i) > 0 {
                        crate::call::slip(c, often(i)).await?;
                    }
                    c.keys("Fh").await
                })
            });
            let keys = |t: Tried<()>| {
                let asked = |s: &Step| serde_json::from_str::<Value>(&s.request).expect("a request");
                let keys = t.log.iter().map(asked);
                let keys: String = keys.filter_map(|r| Some(r["keys"].as_str()?.to_owned())).collect();
                (t.index, keys)
            };
            let mut all: Vec<_> = block_on(set.map(keys).collect());
            all.sort();
            all
        };
        for mute in [false, true] {
            let own = typed(false, mute);
            assert_eq!(own.len(), 40);
            assert!(
                own.iter()
                    .all(|(i, keys)| mute || keys.matches("VorpalBlade").count() == i / 4 * 7)
            );
            assert_eq!(typed(true, mute), own);
        }
    }
}
