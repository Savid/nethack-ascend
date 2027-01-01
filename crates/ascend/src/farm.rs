//! Where the engine's games run: here each is a process of this machine. A fork is of its source as it stands when it is asked for,
//! and a snapshot is a fork that nobody plays, so no game is ever saved.

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use engine::vms::{Fork, Id, VmError, Vms};
use nethack::machine::{Reply, Step};
use screen::types::ExitCode;
use tokio::time::Instant;

use crate::attach::{Attached, Theirs};
use crate::note::Note;
use crate::queue::{Queue, Rank};
use crate::session::{Answer, Session};
use crate::system;
use crate::watch::{Teller, Who};

/// A place's game; none once another place has taken it.
type Slot = Arc<Mutex<Option<Session>>>;

struct Vm {
    game: Slot,
    past: Arc<Mutex<Past>>,
    /// Its turn on this machine's cores: the first line before the forks made of it, and a game before its copies.
    rank: Rank,
    /// Which copy it is, for who watches.
    who: Option<Who>,
    /// The set that it leaves the copies of behind.
    leads: Option<u64>,
    /// How many copies were made of it since it moved.
    forked: u32,
    /// Copies of the game as it stands that nobody plays any more. The game may yet be asked for what one of them played.
    spare: Vec<Vm>,
}

/// How many of the first levels a copy came to, and of the last, it leaves a spare of itself on. A game goes on from where a copy
/// landed or, of one that did not come through, from its best moment, which is near its end. A climb passes fifty levels, each with a
/// file in the game's directory: with a spare on all of them 32 copies filled gigabytes.
const FIRSTS: usize = 2;
const LASTS: usize = 4;
/// How many spares of a game are kept, the last ones made: more than are tried of one moment before the game goes on as one of them.
/// One that stood still while its rules made 112 sets of copies held 3,584 of them in 3 GB, and Linux ended the race.
const SPARES: usize = 256;

/// What a game was asked since it was forked, which makes a copy that played what its source is asked for the source itself.
#[derive(Default)]
struct Past {
    /// How often it was asked for anything that moves it.
    asked: u64,
    /// The game it is a copy of, and how often that had been asked then.
    of: Option<(Id, u64)>,
    /// What it played, of a copy alone.
    played: Vec<(String, Answer)>,
    /// Whether somebody plays it now.
    playing: bool,
    /// Itself as it came to each level, and how much it had played then. NetHack rolls fresh dice there, so a game that is to play
    /// only a part of what the copy did cannot come there by the same keys.
    came: Vec<(usize, Session)>,
}

impl Past {
    /// How many of `steps` a copy played that played the first `len` of what this one did, and nothing else, and saw what they expect. A step
    /// that was refused played nothing, and a replay leaves it out. Of two copies that took the same stairs each came out elsewhere, and the
    /// game went on as the one that was not chosen.
    fn plays(&self, len: usize, steps: &[Step]) -> Option<usize> {
        let played = self.played[..len].iter().filter(|(_, answer)| !answer.refused());
        let same = played.clone().count();
        let fits = |(step, (request, answer)): (&Step, &(String, Answer))| {
            step.request == *request && step.expect.is_none_or(|expect| answer.seen == expect)
        };
        (same > 0 && same <= steps.len() && steps[..same].iter().zip(played).all(fits)).then_some(same)
    }

    /// The most of `steps` that it played, itself or as it came to a level: how many, and which of those it was. None while it is
    /// at a step: a set of copies ends without waiting for all, and such a one plays on by a step that nobody asks for.
    fn best(&self, steps: &[Step]) -> Option<(usize, Option<usize>)> {
        if self.playing {
            return None;
        }
        let whole = self.plays(self.played.len(), steps).map(|same| (same, None));
        let came = self.came.iter().enumerate();
        let came = came.filter_map(|(i, (len, _))| Some((self.plays(*len, steps)?, Some(i))));
        whole.into_iter().chain(came).max_by_key(|(same, _)| *same)
    }
}

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn refused(e: impl std::fmt::Display) -> VmError {
    VmError::Refused(e.to_string())
}

/// Why a game was not copied.
fn unmade(e: std::io::Error) -> VmError {
    match e.kind() {
        ErrorKind::BrokenPipe => {
            VmError::Gone("something ended the copy it is made of, as Linux does where memory runs out".into())
        }
        _ => refused(e),
    }
}

fn gone(what: &str) -> VmError {
    VmError::Gone(format!("{what} is deleted"))
}

#[derive(Clone)]
pub struct Farm(Arc<Shared>);

struct Shared {
    vms: Mutex<BTreeMap<Id, Vm>>,
    snapshots: Mutex<BTreeMap<Id, Slot>>,
    made: AtomicU64,
    cores: Arc<Queue>,
    /// The game somebody started that is to be won.
    theirs: Arc<Theirs>,
    shown: Shown,
    note: Arc<Note>,
    /// Whether each moment that is kept is saved for the record.
    saves: bool,
    /// The game that won, as it stood before its last keys, and those keys.
    won: Mutex<Option<(Session, Vec<u8>)>>,
    /// When the last picture was taken.
    drawn: Mutex<Instant>,
}

/// Who is shown the first line's game.
pub enum Shown {
    /// The game's own terminal, which takes its picture when it has come on.
    Plain(Arc<Attached>),
    Watch(Teller),
}
/// How long a picture stands at least.
const STANDS: Duration = Duration::from_millis(50);

/// Plays one step, and says whether the run goes on: it ended as its copy saw it end or, where none did, whole.
fn step(session: &mut Session, step: &Step) -> (Answer, bool) {
    let answer = session.call(&step.request);
    let on = match step.expect {
        Some(expect) => answer.goes_on() && answer.seen == expect,
        None => answer.code == 0,
    };
    (answer, on)
}

impl Farm {
    /// Copies of `theirs`, `places` of which play at once.
    pub fn new(theirs: Arc<Theirs>, places: usize, shown: Shown, note: Arc<Note>, saves: bool) -> Farm {
        Farm(Arc::new(Shared {
            vms: Mutex::default(),
            snapshots: Mutex::default(),
            made: AtomicU64::new(0),
            cores: Queue::new(places),
            theirs,
            shown,
            note,
            saves,
            won: Mutex::default(),
            drawn: Mutex::new(Instant::now()),
        }))
    }

    /// The game that won, as it stood before its last keys, and those keys.
    pub fn won(&self) -> Option<(Session, Vec<u8>)> {
        held(&self.0.won).take()
    }

    /// Whether a game is the one shown: that of the line which came furthest where that is known, and else of the first.
    fn is_shown(&self, vm: &str) -> bool {
        if let Some(leads) = self.teller().and_then(|teller| teller.leads(vm)) {
            return leads;
        }
        let vms = held(&self.0.vms);
        let lines = vms.iter().filter(|(_, vm)| vm.rank.len() == 1);
        lines.min_by_key(|(_, vm)| &vm.rank).is_some_and(|(id, _)| id == vm)
    }

    /// Shows the game of a line, if that is the one.
    fn shows(&self, vm: &str, session: &mut Session) {
        if !self.is_shown(vm) {
            self.teller().into_iter().for_each(|teller| teller.beside(vm, session));
            return;
        }
        match &self.0.shown {
            Shown::Watch(teller) => teller.stands(vm, session),
            Shown::Plain(terminal) => {
                let mut drawn = held(&self.0.drawn);
                if drawn.elapsed() >= STANDS {
                    *drawn = Instant::now();
                    if let Ok(Some(picture)) = session.game().picture() {
                        terminal.draw(&picture);
                    }
                }
            }
        }
    }

    fn teller(&self) -> Option<&Teller> {
        match &self.0.shown {
            Shown::Watch(teller) => Some(teller),
            Shown::Plain(_) => None,
        }
    }

    fn id(&self, what: &str) -> Id {
        format!("{what}{}", self.0.made.fetch_add(1, Relaxed))
    }

    fn slot(&self, vm: &str) -> Result<Slot, VmError> {
        let vms = held(&self.0.vms);
        Ok(vms.get(vm).ok_or_else(|| gone(vm))?.game.clone())
    }

    fn kept(&self, snapshot: &str) -> Result<Slot, VmError> {
        let kept = held(&self.0.snapshots).get(snapshot).cloned();
        kept.ok_or_else(|| gone(snapshot))
    }

    fn add(&self, game: Session, past: Past, rank: Rank, who: Option<Who>) -> Id {
        let id = self.id("vm");
        let vm = Vm {
            game: Arc::new(Mutex::new(Some(game))),
            past: Arc::new(Mutex::new(past)),
            rank,
            who,
            leads: None,
            forked: 0,
            spare: Vec::new(),
        };
        held(&self.0.vms).insert(id.clone(), vm);
        id
    }

    /// Notes that a game is asked for something that moves it, and lets the copies made of it before go.
    fn moves(&self, vm: &str) -> Vec<Vm> {
        let mut vms = held(&self.0.vms);
        let Some(vm) = vms.get_mut(vm) else { return Vec::new() };
        held(&vm.past).asked += 1;
        vm.forked = 0;
        std::mem::take(&mut vm.spare)
    }

    /// The copy of a game as it stands that has played the first of `steps`, and how many of them.
    fn stand_in(&self, id: &str, steps: &[Step]) -> Option<(Session, Vec<Answer>, Option<Who>)> {
        let vms = held(&self.0.vms);
        let vm = vms.get(id)?;
        let now = (id.to_owned(), held(&vm.past).asked);
        let copies = vms.values().chain(&vm.spare);
        let best = copies
            .filter_map(|copy| {
                let past = held(&copy.past);
                let best = (past.of.as_ref() == Some(&now)).then(|| past.best(steps))?;
                best.map(|(same, _)| (same, copy))
            })
            .max_by_key(|(same, _)| *same);
        let (same, copy) = best?;
        let (game, past, who) = (copy.game.clone(), copy.past.clone(), copy.who);
        // Whoever plays it may look into the others.
        drop(vms);
        let (mut game, mut past) = (held(&game), held(&past));
        // It may have played on just before it was held.
        let (_, came) = past.best(steps).filter(|(now, _)| *now == same)?;
        let session = match came {
            Some(i) => past.came.swap_remove(i).1,
            None => game.take()?,
        };
        let played = past.played.iter().map(|(_, a)| a).filter(|a| !a.refused());
        Some((session, played.take(same).cloned().collect(), who))
    }

    /// Works on a thread that may wait.
    async fn work<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Farm) -> Result<T, VmError> + Send + 'static,
    ) -> Result<T, VmError> {
        let farm = self.clone();
        let done = tokio::task::spawn_blocking(move || work(&farm)).await;
        done.unwrap_or_else(|e| Err(refused(e)))
    }

    /// Works in a game once one of the cores is free for it. It does so on the thread of whoever asks: to wake another for each request and
    /// to be woken by it takes as long as many a request, and the game would have to follow from core to core.
    async fn within<T>(&self, vm: &str, work: impl FnOnce(&mut Session) -> Result<T, VmError>) -> Result<T, VmError> {
        let slot = self.slot(vm)?;
        let rank = held(&self.0.vms).get(vm).map(|vm| vm.rank.clone()).unwrap_or_default();
        let _place = self.0.cores.place(rank).await;
        work(held(&slot).as_mut().ok_or_else(|| refused("another took its game"))?)
    }

    fn copies(&self, source: &mut Option<Session>, count: usize) -> Result<Vec<Session>, VmError> {
        let source = source.as_mut().ok_or_else(|| refused("another took its game"))?;
        let made = source.fork(count);
        self.0.note.copies(&made);
        made.map_err(unmade)
    }

    fn copy(&self, slot: &Slot) -> Result<Session, VmError> {
        let copy = self.copies(&mut held(slot), 1)?.pop();
        copy.ok_or_else(|| refused("no copy was made"))
    }

    /// Plays `steps` in the game `id`, or takes the copy of it that has played them. Copies keep what they played.
    fn play(&self, id: &str, past: &Mutex<Past>, session: &mut Session, mut steps: Vec<Step>) -> Vec<Answer> {
        let mut played = Vec::new();
        let teller = self.teller();
        let who = teller.and_then(|_| held(&self.0.vms).get(id)?.who);
        // Of the lines beside the first only what becomes of their copies is told.
        let shown = teller.filter(|_| who.is_some() || self.is_shown(id));
        if let Some(teller) = shown.filter(|_| who.is_none()) {
            steps.iter().for_each(|step| teller.asked(&step.request));
        }
        if let Some((copy, answers, kept)) = self.stand_in(id, &steps) {
            teller
                .zip(kept)
                .into_iter()
                .for_each(|(teller, kept)| teller.kept(kept));
            tracing::debug!(
                vm = id,
                steps = answers.len(),
                of = steps.len(),
                "a copy became the game"
            );
            let same = steps.drain(..answers.len()).map(|s| s.request);
            let mut past = held(past);
            if past.of.is_some() {
                past.played.extend(same.zip(answers.iter().cloned()));
            }
            drop(past);
            played = answers;
            let before = std::mem::replace(session, copy);
            tokio::task::spawn_blocking(move || drop(before));
        }
        let gone = self.moves(id);
        if !gone.is_empty() {
            tokio::task::spawn_blocking(move || drop(gone));
        }
        let is_copy = held(past).of.is_some();
        session.is_copy(is_copy);
        if let Some(last) = played.last_mut().filter(|last| !is_copy && !last.goes_on()) {
            session.ends(last);
            return played;
        }
        for one in &steps {
            let place = session.place();
            let (answer, on) = step(session, one);
            if let Some(teller) = shown {
                teller.played(id, who, session, &one.request, &answer);
            }
            if is_copy && answer.code == ExitCode::Over as i32 {
                self.0.note.died(answer.end.as_deref().unwrap_or_default());
            }
            if is_copy {
                // Not held while it plays: whoever looks for a copy to go on as asks every one of them.
                held(past).played.push((one.request.clone(), answer.clone()));
            }
            played.push(answer);
            if is_copy
                && session.place() != place
                && let Some(stands) = session.fork(1).ok().and_then(|mut one| one.pop())
            {
                let mut past = held(past);
                let len = past.played.len();
                past.came.push((len, stands));
                if past.came.len() > FIRSTS + LASTS {
                    past.came.remove(FIRSTS);
                }
            }
            if !on {
                break;
            }
        }
        played
    }
}

impl From<Answer> for Reply {
    fn from(answer: Answer) -> Reply {
        Reply {
            code: answer.code,
            stdout: answer.out,
            stderr: Vec::new(),
            rows: answer.rows,
        }
    }
}

#[async_trait]
impl Vms for Farm {
    async fn begin(&self) -> Result<(Id, Vec<u8>), VmError> {
        let game = self.work(|farm| farm.0.theirs.copy().map_err(unmade)).await?;
        let id = self.add(game, Past::default(), vec![0], None);
        // A request that is refused, and plays nothing: its answer brings the view alone.
        let (farm, vm) = (self.clone(), id.clone());
        let view = move |session: &mut Session| {
            let view = session.call("{}").rows;
            farm.shows(&vm, session);
            Ok(view)
        };
        let view = self.within(&id, view).await?;
        Ok((id, view))
    }

    async fn restore(&self, snapshot: &str) -> Result<Id, VmError> {
        let kept = self.kept(snapshot)?;
        let mut game = self.work(move |farm| farm.copy(&kept)).await?;
        game.tell_all();
        Ok(self.add(game, Past::default(), vec![0], None))
    }

    async fn fork(&self, vm: &str, count: usize, what: Fork) -> Result<Vec<Id>, VmError> {
        let slot = self.slot(vm)?;
        let (source, rank, before, leads) = {
            let mut vms = held(&self.0.vms);
            let vm = vms.get_mut(vm).ok_or_else(|| gone(vm))?;
            let before = vm.forked;
            vm.forked += count as u32;
            (vm.past.clone(), vm.rank.clone(), before, vm.leads)
        };
        let games = self.work(move |farm| {
            // Whoever plays the game holds it: as long as this does, nothing more is asked of it.
            let mut game = held(&slot);
            let mut games = farm.copies(&mut game, count)?;
            if matches!(what, Fork::Games) {
                games.iter_mut().for_each(Session::tell_all);
            }
            let past = held(&source);
            let played = match what {
                Fork::Leaves(_) => past.played.clone(),
                _ => Vec::new(),
            };
            Ok((games, past.asked, past.of.clone(), played))
        });
        let (games, asked, its, played) = games.await?;
        let first = match what {
            Fork::Copies(Some(share)) | Fork::Leads(share) => self.teller().map(|teller| teller.made(vm, &share)),
            Fork::Leaves(i) => leads.map(|set| (set, i)),
            _ => None,
        };
        let add = |(i, game)| {
            let nth = before + i as u32 + 1;
            // A fork that plays on beside its line does so behind it.
            let (rank, of) = match what {
                Fork::Games => (vec![rank[0] + nth], None),
                Fork::Copies(_) | Fork::Leads(_) => ([&rank[..], &[nth]].concat(), Some((vm.to_owned(), asked))),
                // In their order, as where all are made at once: the first that comes out well may end the set.
                Fork::Leaves(of_set) => ([&rank[..], &[of_set as u32 + 1]].concat(), its.clone()),
            };
            let past = Past {
                of,
                played: played.clone(),
                ..Past::default()
            };
            if matches!(what, Fork::Leads(_)) {
                let id = self.add(game, past, rank, None);
                if let Some(vm) = held(&self.0.vms).get_mut(&id) {
                    vm.leads = first.map(|(set, _)| set);
                }
                return id;
            }
            self.add(game, past, rank, first.map(|(set, from)| (set, from + i)))
        };
        Ok(games.into_iter().enumerate().map(add).collect())
    }

    async fn delete(&self, vm: &str) {
        let mut slot = None;
        let gone = {
            let mut vms = held(&self.0.vms);
            let gone = vms.remove(vm);
            if let (Some(teller), Some(copy)) = (self.teller(), &gone)
                && let Some(who) = copy.who
            {
                // One still at it is held by who plays it.
                let done = copy.game.try_lock().is_ok() && !held(&copy.past).played.is_empty();
                teller.gone(who, done);
            }
            // A copy whose source still stands where it was made may be asked for again.
            let of = gone.as_ref().and_then(|copy| held(&copy.past).of.clone());
            match of.and_then(|(of, asked)| vms.get_mut(&of).filter(|source| held(&source.past).asked == asked)) {
                Some(source) => {
                    slot = gone.as_ref().map(|copy| copy.game.clone());
                    source.spare.extend(gone);
                    let over = source.spare.len().saturating_sub(SPARES);
                    source.spare.drain(..over).collect()
                }
                None => Vec::from_iter(gone),
            }
        };
        let rest = move || {
            // Their processes end with them.
            drop(gone);
            if let Some(slot) = slot
                && let Some(spare) = held(&slot).as_mut()
            {
                spare.rests();
            }
        };
        let _ = tokio::task::spawn_blocking(rest).await;
    }

    async fn run(&self, vm: &str, steps: Vec<Step>) -> Result<Vec<Reply>, VmError> {
        let past = {
            let vms = held(&self.0.vms);
            vms.get(vm).ok_or_else(|| gone(vm))?.past.clone()
        };
        let (farm, id) = (self.clone(), vm.to_owned());
        let played = self.within(vm, move |session| {
            held(&past).playing = true;
            let played = farm.play(&id, &past, session, steps);
            held(&past).playing = false;
            if held(&past).of.is_none() {
                match played.last() {
                    Some(last) if last.code == ExitCode::Over as i32 => {
                        if let Some(mut eve) = session.eve() {
                            if let Some(teller) = farm.teller() {
                                teller.stands(&id, &mut eve.0);
                                let copy = eve.0.fork(1).ok().and_then(|mut copies| copies.pop());
                                teller.won(copy.and_then(|mut copy| copy.conducts()).unwrap_or_default());
                            }
                            held(&farm.0.won).get_or_insert(eve);
                        }
                    }
                    _ => farm.shows(&id, session),
                }
            }
            Ok(played)
        });
        Ok(played.await?.into_iter().map(Reply::from).collect())
    }

    async fn snapshot(&self, vm: &str) -> Result<Id, VmError> {
        let slot = self.slot(vm)?;
        let copy = move |farm: &Farm| {
            // Between the moments that stay the sets of copies come and go, and what they had is not let go of by itself: a game of two hours
            // held a gigabyte so.
            system::gives_back();
            farm.copy(&slot)
        };
        let game = self.work(copy).await?;
        let id = self.id("snapshot");
        held(&self.0.snapshots).insert(id.clone(), Arc::new(Mutex::new(Some(game))));
        Ok(id)
    }

    async fn save(&self, snapshot: &str) -> Result<Reply, VmError> {
        if !self.0.saves {
            return Ok(Reply::default());
        }
        let kept = self.kept(snapshot)?;
        let save = move |_: &Farm| match held(&kept).as_mut() {
            Some(game) => game.save().map_err(refused),
            None => Err(gone("its game")),
        };
        Ok(Reply {
            stdout: self.work(save).await?.into_bytes(),
            ..Reply::default()
        })
    }

    async fn forget(&self, snapshot: &str) {
        let gone = held(&self.0.snapshots).remove(snapshot);
        let _ = tokio::task::spawn_blocking(|| drop(gone)).await;
    }
}

#[cfg(test)]
mod tests {
    use nethack::machine::Seen;

    use super::*;

    fn at(x: i16) -> Seen {
        Seen {
            turn: 1,
            hp: 9,
            x,
            y: 2,
        }
    }

    /// A copy stands in for its source only as far as it played what that is asked for. A step that was refused does not count.
    #[test]
    fn a_copy_stands_in_for_what_it_played() {
        let answer = |code| Answer {
            code,
            out: Vec::new(),
            rows: Vec::new(),
            end: None,
            seen: at(5),
        };
        let mut past = Past {
            played: vec![
                ("a".to_owned(), answer(0)),
                ("no".to_owned(), answer(ExitCode::Usage as i32)),
                ("b".to_owned(), answer(2)),
            ],
            ..Past::default()
        };
        let asked = |past: &Past, steps: &[&str]| {
            let step = |s: &&str| Step {
                request: (*s).to_owned(),
                expect: None,
            };
            past.best(&steps.iter().map(step).collect::<Vec<_>>())
        };
        assert_eq!(asked(&past, &["a", "b", "c"]), Some((2, None)));
        assert_eq!(asked(&past, &["a", "c"]), None);
        assert_eq!(asked(&past, &["a"]), None);
        // Nor does one that is played at the time.
        past.playing = true;
        assert_eq!(asked(&past, &["a", "b", "c"]), None);
    }

    /// Of two copies that played the same, each of which came out elsewhere, the game goes on as the one that was chosen.
    #[test]
    fn the_chosen_one_of_two_stands_in() {
        let came = |x| Past {
            played: vec![(
                "<".to_owned(),
                Answer {
                    code: 0,
                    out: Vec::new(),
                    rows: Vec::new(),
                    end: None,
                    seen: at(x),
                },
            )],
            ..Past::default()
        };
        let chosen = [Step {
            request: "<".to_owned(),
            expect: Some(at(5)),
        }];
        let fit = [6, 5, 6].map(|x| came(x).best(&chosen));
        assert_eq!(fit, [None, Some((1, None)), None]);
    }
}
