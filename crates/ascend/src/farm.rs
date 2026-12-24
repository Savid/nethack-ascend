//! Where the engine's games run: here each is a process of this machine. A fork is of its source as it stands when it is asked for,
//! and a snapshot is a fork that nobody plays, so no game is ever saved.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use async_trait::async_trait;
use engine::vms::{Forked, Heard, Id, Labels, NewFork, NewSnapshot, NewVm, Output, Snapshot, VmError, Vms};
use nethack::machine::{Seen, Step};
use nethack::rules::Image;
use screen::types::ExitCode;
use serde::Deserialize;
use serde_json::json;
use tokio::time::Instant;

use crate::attach::{Attached, Theirs};
use crate::note::Note;
use crate::queue::{Queue, Rank};
use crate::session::{Answer, Session};
use crate::watch::{Teller, Who};

/// A place's game; none before it is started.
type Slot = Arc<Mutex<Option<Session>>>;

struct Vm {
    labels: Labels,
    game: Slot,
    /// The last thing it was asked, and what it answered, which it says again when it is asked again.
    last: Arc<Mutex<(String, Vec<u8>)>>,
    past: Arc<Mutex<Past>>,
    /// Its turn on this machine's cores: the first line before the forks made of it, and a game before its copies.
    rank: Rank,
    /// Which copy it is, for who watches.
    who: Option<Who>,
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

/// What a game was asked since it was forked, which makes a copy that played what its source is asked for the source itself.
#[derive(Default)]
struct Past {
    /// How often it was asked for anything that moves it.
    asked: u64,
    /// The game it is a copy of, and how often that had been asked then.
    of: Option<(Id, u64)>,
    /// What it played, of a copy alone.
    played: Vec<(String, Answer)>,
    /// Itself as it came to each level, and how much it had played then. NetHack rolls fresh dice there, so a game that is to play
    /// only a part of what the copy did cannot come there by the same keys.
    came: Vec<(usize, Session)>,
}

impl Past {
    /// How many of `steps` a copy played that played the first `len` of what this one did, and nothing else. A step that was refused
    /// played nothing, and a replay leaves it out.
    fn plays(&self, len: usize, steps: &[Step]) -> Option<usize> {
        let played = self.played[..len].iter().filter(|(_, answer)| !answer.refused());
        let requests = played.map(|(request, _)| request);
        let same = requests.clone().count();
        (same > 0 && same <= steps.len() && requests.eq(steps[..same].iter().map(|s| &s.request))).then_some(same)
    }

    /// The most of `steps` that it played, itself or as it came to a level: how many, and which of those it was.
    fn best(&self, steps: &[Step]) -> Option<(usize, Option<usize>)> {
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

/// What the engine runs in a game's place. Here they are only words that [`Farm::exec`] knows.
pub fn image() -> Image {
    let word = |w: &str| vec![w.to_owned()];
    Image {
        snapshot: "new".to_owned(),
        app: word("app"),
        start: word("start"),
        after_fork: word("tell-all"),
        save: word("save"),
        stop: word("stop"),
        feed: "feed".to_owned(),
        port: 0,
    }
}

#[derive(Clone)]
pub struct Farm(Arc<Shared>);

struct Shared {
    image: Image,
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

/// What a game's place is asked to play.
#[derive(Deserialize)]
struct Asked {
    id: String,
    copy: bool,
    steps: Vec<Requested>,
}

#[derive(Deserialize)]
struct Requested {
    request: String,
    expect: Option<Seen>,
}

/// Plays one step, and says whether the run goes on: it ended as its copy saw it end or, where none did, whole.
fn step(session: &mut Session, step: &Step) -> (Answer, bool) {
    let answer = session.call(&step.request);
    let on = match step.expect {
        Some(expect) => answer.goes_on() && session.seen() == expect,
        None => answer.code == 0,
    };
    (answer, on)
}

impl Farm {
    /// Copies of `theirs`, `places` of which play at once.
    pub fn new(theirs: Arc<Theirs>, places: usize, shown: Shown, note: Arc<Note>, saves: bool) -> Farm {
        Farm(Arc::new(Shared {
            image: image(),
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
                        let _ = terminal.draw(&picture);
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
        let vm = vms.get(vm).ok_or_else(|| VmError::Gone(format!("{vm} is deleted")))?;
        Ok(vm.game.clone())
    }

    fn add(&self, labels: Labels, game: Option<Session>, past: Past, rank: Rank, who: Option<Who>) -> Id {
        let id = self.id("vm");
        let vm = Vm {
            labels,
            game: Arc::new(Mutex::new(game)),
            last: Arc::default(),
            past: Arc::new(Mutex::new(past)),
            rank,
            who,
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
                let (same, came) = (past.of.as_ref() == Some(&now)).then(|| past.best(steps))??;
                Some((same, came, copy))
            })
            .max_by_key(|(same, ..)| *same);
        let (same, came, copy) = best?;
        // One that is still played is somebody else's.
        let mut game = copy.game.try_lock().ok()?;
        let mut past = held(&copy.past);
        let session = match came {
            Some(i) => past.came.swap_remove(i).1,
            None => game.take()?,
        };
        let played = past.played.iter().map(|(_, a)| a).filter(|a| !a.refused());
        Some((session, played.take(same).cloned().collect(), copy.who))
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

    /// Works in a game once one of the cores is free for it.
    async fn within<T: Send + 'static>(
        &self,
        vm: &str,
        work: impl FnOnce(&mut Session) -> Result<T, VmError> + Send + 'static,
    ) -> Result<T, VmError> {
        let slot = self.slot(vm)?;
        let rank = held(&self.0.vms).get(vm).map(|vm| vm.rank.clone()).unwrap_or_default();
        let place = self.0.cores.place(rank).await;
        self.work(move |_| {
            let _place = place;
            work(held(&slot).as_mut().ok_or_else(|| refused("no game is started"))?)
        })
        .await
    }

    fn copies(&self, slot: &Slot, count: usize) -> Result<Vec<Session>, VmError> {
        let mut source = held(slot);
        let source = source.as_mut().ok_or_else(|| refused("no game is started"))?;
        source.fork(count).map_err(refused)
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
            std::thread::spawn(move || drop(before));
        }
        let gone = self.moves(id);
        if !gone.is_empty() {
            std::thread::spawn(move || drop(gone));
        }
        let is_copy = held(past).of.is_some();
        if !is_copy && !played.last().is_none_or(Answer::goes_on) {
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

/// The answers to a run in one: a line that tells how long each is, then their bytes.
fn together(played: &[Answer]) -> Vec<u8> {
    let head = played
        .iter()
        .map(|a| json!({"code": a.code, "stdout": a.out.len(), "stderr": 0, "rows": 0, "view": a.rows.len()}));
    let mut all = json!({"steps": head.collect::<Vec<_>>()}).to_string().into_bytes();
    all.push(b'\n');
    for a in played {
        all.extend_from_slice(&a.out);
        all.extend_from_slice(&a.rows);
    }
    all
}

#[async_trait]
impl Vms for Farm {
    async fn create(&self, vm: NewVm) -> Result<(Id, String), VmError> {
        let game = if vm.snapshot == self.0.image.snapshot {
            None
        } else {
            let kept = held(&self.0.snapshots).get(&vm.snapshot).cloned();
            let kept = kept.ok_or_else(|| VmError::Gone(format!("{} is deleted", vm.snapshot)))?;
            self.work(move |farm| farm.copies(&kept, 1)).await?.pop()
        };
        let id = self.add(vm.labels, game, Past::default(), vec![0], None);
        Ok((id, "here".to_owned()))
    }

    async fn fork(&self, fork: NewFork) -> Result<Forked, VmError> {
        let slot = self.slot(&fork.vm)?;
        // One that is told all plays on as a line of its own. The others are copies.
        let after = !fork.after.is_empty();
        let (source, rank, before) = {
            let mut vms = held(&self.0.vms);
            let vm = vms.get_mut(&fork.vm);
            let vm = vm.ok_or_else(|| VmError::Gone(format!("{} is deleted", fork.vm)))?;
            let before = vm.forked;
            vm.forked += fork.count as u32;
            (vm.past.clone(), vm.rank.clone(), before)
        };
        let games = self.work(move |farm| {
            let mut games = farm.copies(&slot, fork.count)?;
            if after {
                games.iter_mut().for_each(Session::tell_all);
            }
            Ok((games, held(&source).asked))
        });
        let (games, asked) = games.await?;
        let part = self.teller().zip(fork.share.as_ref());
        let first = part.map(|(teller, share)| teller.made(&fork.vm, share));
        let add = |(i, game)| {
            let nth = before + i as u32 + 1;
            // A fork that plays on beside its line does so behind it.
            let rank = if after {
                vec![rank[0] + nth]
            } else {
                [&rank[..], &[nth]].concat()
            };
            let past = Past {
                of: (!after).then(|| (fork.vm.clone(), asked)),
                ..Past::default()
            };
            let who = first.map(|(set, from)| (set, from + i));
            self.add(fork.labels.clone(), Some(game), past, rank, who)
        };
        Ok(Forked {
            ids: games.into_iter().enumerate().map(add).collect(),
            operation: String::new(),
        })
    }

    async fn landed(&self, _: &Forked) -> Result<(), VmError> {
        Ok(())
    }

    async fn delete(&self, vm: &str) -> Result<(), VmError> {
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
                    source.spare.extend(gone);
                    None
                }
                None => gone,
            }
        };
        // The game's process ends with it.
        self.work(move |_| {
            drop(gone);
            Ok(())
        })
        .await
    }

    async fn extend(&self, _: &str, _: &str, _: SystemTime) -> Result<(), VmError> {
        Ok(())
    }

    async fn list(&self, labels: &Labels) -> Result<Vec<(Id, String)>, VmError> {
        let vms = held(&self.0.vms);
        let ours = |has: &Labels| labels.iter().all(|(k, v)| has.get(k) == Some(v));
        Ok(vms
            .iter()
            .filter(|(_, vm)| ours(&vm.labels))
            .map(|(id, vm)| (id.clone(), vm.labels.get("owner").cloned().unwrap_or_default()))
            .collect())
    }

    async fn exec(&self, vm: &str, _: &str, argv: &[String]) -> Result<Output, VmError> {
        let image = &self.0.image;
        let said = |stdout: String| Output {
            stdout: stdout.into_bytes(),
            ..Output::default()
        };
        if *argv == image.app {
            return Ok(said(self.0.theirs.app()));
        }
        let slot = self.slot(vm)?;
        if *argv == image.start {
            let start = move |farm: &Farm| {
                *held(&slot) = Some(farm.0.theirs.copy().map_err(refused)?);
                Ok(Output::default())
            };
            return self.work(start).await;
        }
        if *argv == image.after_fork || *argv == image.stop {
            let gone = self.moves(vm);
            tokio::task::spawn_blocking(|| drop(gone));
        }
        if *argv == image.after_fork {
            let tell = |session: &mut Session| {
                session.tell_all();
                Ok(Output::default())
            };
            return self.within(vm, tell).await;
        }
        if *argv == image.save && self.0.saves {
            let save = move |session: &mut Session| session.save().map(said).map_err(refused);
            return self.within(vm, save).await;
        }
        if argv.last() == Some(&image.feed) {
            // Nothing here writes one.
            return Ok(said("0000000001.ndjson\n0\n".to_owned()));
        }
        // What is left waits for the game's place, or tidies up in it.
        Ok(Output::default())
    }

    async fn ask(&self, vm: &str, _: u16, request: &[u8]) -> Result<(Vec<u8>, Heard), VmError> {
        let asked: Asked = serde_json::from_slice(request).map_err(refused)?;
        let began = Instant::now();
        let (last, past) = {
            let vms = held(&self.0.vms);
            let vm = vms.get(vm).ok_or_else(|| VmError::Gone(format!("{vm} is deleted")))?;
            (vm.last.clone(), vm.past.clone())
        };
        let (farm, id) = (self.clone(), vm.to_owned());
        let answer = self.within(vm, move |session| {
            let mut last = held(&last);
            if last.0 == asked.id {
                return Ok(last.1.clone());
            }
            let steps = asked.steps.into_iter().map(|r| Step {
                request: r.request,
                expect: r.expect,
            });
            let played = farm.play(&id, &past, session, steps.collect());
            if !asked.copy {
                match played.last() {
                    Some(last) if last.code == ExitCode::Over as i32 => {
                        if let Some(mut eve) = session.eve() {
                            if let Some(teller) = farm.teller() {
                                teller.stands(&id, &mut eve.0);
                                teller.won();
                            }
                            held(&farm.0.won).get_or_insert(eve);
                        }
                    }
                    _ => farm.shows(&id, session),
                }
            }
            let answer = together(&played);
            *last = (asked.id, answer.clone());
            Ok(answer)
        });
        let answer = answer.await?;
        let heard = Heard {
            first: began.elapsed(),
            ..Heard::default()
        };
        Ok((answer, heard))
    }

    async fn read(&self, _: &str, _: &str, _: u64) -> Result<Option<Vec<u8>>, VmError> {
        Ok(None)
    }

    async fn snapshot(&self, new: NewSnapshot) -> Result<Snapshot, VmError> {
        let slot = self.slot(&new.vm)?;
        let game = self.work(move |farm| farm.copies(&slot, 1)).await?.pop();
        let id = self.id("snapshot");
        held(&self.0.snapshots).insert(id.clone(), Arc::new(Mutex::new(game)));
        Ok(Snapshot {
            operation: id.clone(),
            id,
        })
    }

    async fn stored(&self, _: &Snapshot) -> Result<(), VmError> {
        Ok(())
    }

    async fn drop_snapshot(&self, id: &str) -> Result<(), VmError> {
        let gone = held(&self.0.snapshots).remove(id);
        self.work(move |_| {
            drop(gone);
            Ok(())
        })
        .await
    }
}
