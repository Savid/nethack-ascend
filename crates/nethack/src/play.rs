//! A game being played, or a copy of one: what a leg acts through. The same leg plays both.

use std::fmt;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::copies::Fared;
use crate::geom::{Branch, Place, Square};
use crate::guard::{self, Refusal};
use crate::legs::stock::asked;
use crate::legs::{climb, planes};
use crate::machine::{Clock, Lost, Machine, Step};
use crate::map::Dungeon;
use crate::no_wishscum::{flee, jump};
use crate::proto::reply::Death;
use crate::proto::seen::rows;
use crate::proto::{Answer, Outcome, PRICE, Request, Unread};
use crate::state::{Form, State, Worn};
use crate::text::Conditions;

pub struct Game {
    machine: Arc<dyn Machine>,
    pub clock: Arc<dyn Clock>,
    pub state: State,
    /// Whether it is a copy that only fights, and makes none of its own ([`Game::rehearse`]).
    pub copy: bool,
    /// How many times [`crate::moves::steady`] is within itself.
    pub(crate) nested: u8,
    /// Whether it is on its way to what a thief dropped.
    pub(crate) fetching: bool,
    /// Whether it is thrown away once it has shown what it came to, as every copy is.
    pub(crate) thrown: bool,
    /// What the levels showed the copies that have come back.
    pub(crate) heard: Arc<Mutex<Vec<Arc<Dungeon>>>>,
    /// How the sets of copies ended that it made since the call began.
    pub(crate) sets: Arc<Mutex<Vec<Fared>>>,
    /// Whether its hero is dead.
    pub(crate) died: bool,
    /// What was played since the call began, or since the copy was made, each step with what it came to.
    log: Vec<Step>,
    /// The step that took a copy to a level nobody had made yet. It was taken back, and the game itself plays it.
    pub(crate) brink: Option<Step>,
    /// Whether that step lifts the Amulet.
    pub(crate) lifts: bool,
    /// Whether a step of a copy was taken back: its game stands elsewhere than its state says, and plays no more.
    pub(crate) strayed: bool,
    /// The turn of its last steps, and how many times it played some on that.
    idle: (i64, u32),
    /// What it stood as before its last steps, and how many times in a row it has asked since with nothing changed.
    still: (Stands, u32),
    /// How many foes stood within five squares before its last step that answered no question.
    crowd: usize,
    /// How many copies it has made since the call began.
    pub(crate) tries: AtomicU64,
    /// The last turn on which it made copies, and how many on that one ([`Course::spun`]).
    ///
    /// [`Course::spun`]: crate::race::watch::Course::spun
    pub(crate) spun: Mutex<(i64, u32)>,
}

/// Why a leg cannot play on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Halt {
    Over(Death),
    /// The rules never send it.
    Refused(Refusal),
    /// The machine gave no answer, even to a second look.
    Lost(String),
    /// Something else must be seen to first.
    Stopped(Stop),
}

/// Why a leg stopped short of its end. What a game does next is decided by these, never by their words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// A question of the game's is open.
    Asked(String),
    /// HP fell too low to go on.
    Hurt,
    /// No copy lived through what the hero has to fight.
    Fight,
    /// No copy came to try it in, and the game does not try it blind.
    Alone,
    NoWay(String),
    /// It keeps coming to nothing.
    Stuck(String),
    /// Something it needs is not held.
    Lacks(String),
    /// Something cursed keeps the ring of a jump off, and no scroll is at hand to lift it.
    Held,
}

impl From<Stop> for Halt {
    fn from(s: Stop) -> Halt {
        Halt::Stopped(s)
    }
}

impl fmt::Display for Stop {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Stop::Asked(q) => write!(f, "the game asks: {q}"),
            Stop::Hurt => f.write_str("HP is low"),
            Stop::Fight => f.write_str("every copy of the fight died"),
            Stop::Alone => f.write_str("there is no room for a copy"),
            Stop::NoWay(to) => write!(f, "there is no way to {to}"),
            Stop::Stuck(what) => write!(f, "{what} came to nothing"),
            Stop::Lacks(what) => write!(f, "you hold no {what}"),
            Stop::Held => f.write_str("something cursed on your hands keeps your ring of teleport control off"),
        }
    }
}

impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Halt::Over(Death::Ascended) => f.write_str("you ascended"),
            Halt::Over(Death::Died(how)) => f.write_str(how.as_deref().unwrap_or("the game ended")),
            Halt::Over(Death::Closed) => f.write_str("the game's terminal closed"),
            Halt::Refused(r) => r.fmt(f),
            Halt::Lost(why) => write!(f, "the game gave no answer: {why}"),
            Halt::Stopped(s) => s.fmt(f),
        }
    }
}

/// The requests in a row that may change nothing in a copy: it looks about, opens lists and answers questions. In a way through rock one that was played to
/// its end made 34, each step that came to nothing with a look at the bare map.
const STILL: u32 = 60;
/// How one ends that made more.
pub(crate) const VAIN: &str = "nothing that the copy asks for changes anything";

/// What changes in a game by nearly all that anybody asks of it: the turn, where the hero is, and what it holds and wears. Each move of a fast one changes
/// one of these, and so does each thing that goes into a bag within a turn.
#[derive(Default, PartialEq, Eq)]
struct Stands {
    turn: i64,
    at: Option<(Place, Square)>,
    form: Option<Form>,
    pack: Vec<(u32, u32, Worn)>,
}

impl Stands {
    fn of(s: &State) -> Stands {
        Stands {
            turn: s.hero.turn,
            at: Some((s.hero.place, s.hero.at)),
            form: s.hero.form,
            pack: s.pack.all().map(|i| (i.id, i.count, i.worn)).collect(),
        }
    }
}

impl Game {
    pub fn new(machine: Arc<dyn Machine>, clock: Arc<dyn Clock>, state: State) -> Game {
        let spun = Mutex::new((state.course.spun_on, state.course.spun));
        Game {
            machine,
            clock,
            nested: 0,
            fetching: false,
            state,
            copy: false,
            thrown: false,
            heard: Arc::default(),
            sets: Arc::default(),
            died: false,
            log: Vec::new(),
            brink: None,
            lifts: false,
            strayed: false,
            crowd: 0,
            idle: (0, 0),
            still: (Stands::default(), 0),
            tries: AtomicU64::new(0),
            spun,
        }
    }

    /// Sends one request, unless the rules refuse it, and takes in what it answers.
    pub async fn play(&mut self, mut r: Request) -> Result<(), Halt> {
        // The game asks for a name for a scroll read or a potion whose vapors were breathed, and takes any keys for it: a line
        // for the dust became the name of a scroll.
        let names = self
            .state
            .view
            .prompt
            .as_deref()
            .is_some_and(|p| p.starts_with("Call "));
        if names {
            let close = Request::keys(r"\e").json();
            self.step(vec![Step {
                request: close,
                expect: None,
            }])
            .await?;
        }
        // Asmodeus and Baalzebub ask for a part of the gold that a hero carries, and are gone for good once they have it. An Escape is a
        // refusal: a Valkyrie with the Amulet and 3030 gold pieces refused, and died of Asmodeus in 41 lines of 100.
        if let Some(price) = self.state.demanded() {
            let request = Request::answer(PRICE, format!(r"{price}\r")).json();
            self.step(vec![Step { request, expect: None }]).await?;
        }
        // To whoever has the Amulet the game shows the level every 30 turns or so, and waits with a cursor for what it likes to look at (`detect.c`
        // `do_vicinity_map`). Steps moved that cursor to the stairs, a Rogue took it for himself 44 times, and no save was made meanwhile.
        if self.state.browses() && !r.answers() {
            let request = Request::keys(r"\e").json();
            self.step(vec![Step { request, expect: None }]).await?;
        }
        if let Some(answer) = self.state.becomes().filter(|a| !r.answers_as(a)) {
            let request = answer.json();
            self.step(vec![Step { request, expect: None }]).await?;
        }
        // The rest of the keys would answer it, and an Escape takes whatever comes: heroes who wrote in the dust became an ant, a horse or a golem, and
        // a quarter of what fell off them fell so. The next request answers it instead.
        if let Some(asks) = self.state.may_ask() {
            r.stops_before(asks);
        }
        if let Request::Fight { direction, count, .. } = &mut r {
            *count = (*count).min(self.state.blows(*direction));
        }
        // Whatever she dug with is in her hand, and no blow may be made with it.
        let splits = matches!(r, Request::Fight { direction, .. } if self.state.bares_hand(direction));
        let lays = matches!(r, Request::Fight { .. }) && self.state.lays_down().is_some_and(|i| !i.cursed());
        if splits || lays {
            let request = Request::keys("w-").json();
            self.step(vec![Step { request, expect: None }]).await?;
        }
        // A copy of a hero that finds its gear may ask a god that may not hear: the game prays only as one that was heard.
        let begs = self.copy && self.state.ruleset.finds_gear;
        let borne = |why: &Refusal| {
            self.copy && why.borne_by_copies() || begs && matches!(why, Refusal::PrayerUnheard | Refusal::RelicEarly(_))
        };
        if let Some(why) = guard::refuse(&self.state, &r).filter(|why| !borne(why)) {
            return Err(Halt::Refused(why));
        }
        self.step(vec![Step {
            request: self.json(&r),
            expect: None,
        }])
        .await
        .map(|_| ())
    }

    /// A game taken up again has read no view of all that stands there. A hero struck a peaceful roshi with its first command, and the
    /// whole Quest turned on it. A hallucinating hero is told any name.
    fn json(&self, r: &Request) -> String {
        let told = self.state.around.told && !self.state.hero.is(Conditions::HALLUCINATING);
        if told { r.json() } else { r.looking() }
    }

    /// Types keys that only answer a question whose text holds `prompt`, and says whether they did.
    pub async fn answer(&mut self, prompt: &str, keys: impl Into<String>) -> Result<bool, Halt> {
        // With none open the rules read the keys as commands: "master" was a throw of an item the hero did not have, and every copy that
        // became a mind flayer without the ring was refused.
        let view = &self.state.view;
        if self.state.ruleset.finds_gear && view.prompt.is_none() && view.status.is_some() {
            return Ok(false);
        }
        self.play(Request::answer(prompt, keys)).await?;
        Ok(self.state.view.answered(prompt))
    }

    pub async fn keys(&mut self, keys: impl Into<String>) -> Result<(), Halt> {
        self.play(Request::keys(keys)).await
    }

    /// Plays what a copy of the game played, in one run, which stops at the first step that comes out otherwise. Answers
    /// whether all of it came out the same.
    pub async fn replay(&mut self, mut log: Vec<Step>) -> Result<bool, Halt> {
        // A run also ends at a step whose messages outran the reader, though the game stands where the copy did.
        while !log.is_empty() {
            let (played, same) = self.step(log.clone()).await?;
            if same < played || played == 0 {
                return Ok(false);
            }
            log.drain(..played);
        }
        Ok(true)
    }

    /// Runs steps as [`Game::run`] does, all that a game or a copy plays. A copy that may not fish plays them one by one, and what
    /// it saw of a level it was the first on is forgotten.
    async fn step(&mut self, mut steps: Vec<Step>) -> Result<(usize, usize), Halt> {
        if !self.thrown || self.state.ruleset.wish_fishing {
            return self.run(steps).await;
        }
        // Copies that fell and played on took what they saw below for the level above, and heroes looked for the Quest's portal there.
        if self.strayed {
            return Err(Halt::Lost("the copy's last step was taken back".to_owned()));
        }
        steps.truncate(1);
        let request = steps.first().map_or_else(String::new, |s| s.request.clone());
        let (before, played) = (self.state.clone(), self.log.len());
        let fished = || Err(Halt::Refused(Refusal::Fishes));
        if guard::fishes(&before, &request, before.hero.place) {
            return fished();
        }
        let came = self.run(steps).await;
        // One that dies as it lands counts as any other that went: the hero cannot know what waits there.
        // Up from the Dungeon's first level lies the Plane of Earth.
        let top = before.pack.relics().amulet && before.hero.place == Place::new(Branch::Doom, 1);
        let to = if top { Branch::Planes } else { before.hero.place.branch };
        let fell = matches!(came, Err(Halt::Over(_)))
            && !guard::leads(&before, to)
            && guard::left_first(&before, &request, &self.state);
        // A wand it did not know may be the one that grants: the game itself is asked then, or nobody.
        if fell || asked(&self.state) || guard::fishes(&before, &request, self.state.hero.place) {
            let strays = self.state.view.messages.iter().any(|m| m.contains(jump::STRAYS));
            // No game goes on as a copy whose wand turned out to be one of wishing, wherever it zapped that.
            let stray = self.state.asked_by_stray();
            // Whoever lifts the Amulet first is granted a wish for certain, and the game itself goes on to lift it.
            let lifts = before.invoked() && !before.pack.relics().amulet && asked(&self.state) && !stray;
            // So does who wrests the last one from the Castle's wand.
            let wrests = before.found.bridge.dry
                && !stray
                && self.state.view.messages.iter().any(|m| m.contains("You wrest"))
                && asked(&self.state);
            let new = !strays && (fell || self.state.hero.place != before.hero.place) || lifts || wrests;
            self.state = before;
            self.strayed = true;
            self.log.truncate(played);
            self.brink = new.then_some(Step { request, expect: None });
            self.lifts = lifts;
            return fished();
        }
        came
    }

    /// Runs steps and takes in their answers. Says how many were played and how many came out as they expect.
    async fn run(&mut self, steps: Vec<Step>) -> Result<(usize, usize), Halt> {
        // Whatever is refused and asked again on the same turn ends here, for no turn does. A Valkyrie's lives stood so for a minute each.
        const IDLE: u32 = 500;
        let turn = self.state.hero.turn;
        self.idle = (turn, if self.idle.0 == turn { self.idle.1 + 1 } else { 0 });
        if self.idle.1 > IDLE {
            self.idle.1 = 0;
            return Err(Stop::Stuck("the same turn".to_owned()).into());
        }
        // A copy that asks for what the game refuses does so till its set is over, as its leg takes one refusal for a way that is shut and asks for the
        // next: those of a Priest in a vortex made 12,000 such requests on one turn. It has no more to show, and its leg isn't asked.
        let stands = Stands::of(&self.state);
        let again = if self.still.0 == stands { self.still.1 + 1 } else { 0 };
        self.still = (stands, again);
        if self.thrown && again > STILL {
            return Err(Halt::Lost(VAIN.to_owned()));
        }
        self.hear();
        let replies = match self.machine.run(steps.clone()).await {
            Ok(r) => r,
            Err(Lost::Refused(why)) => return Err(Halt::Lost(why)),
            Err(Lost::Short) => return Err(Halt::Lost("no room for a copy".to_owned())),
            // It may have been played: what the game shows now says. But not what was wished for: potions asked for cursed were
            // taken for sound, and drunk.
            Err(Lost::Unknown(_)) => {
                steps.iter().for_each(|s| self.state.may_have_done(&s.request));
                return self.look_again().await.map(|()| (0, 0));
            }
        };
        let (mut played, mut same) = (0, 0);
        for (step, reply) in steps.into_iter().zip(replies) {
            let answer = match Answer::read(&reply) {
                Ok(a) => a,
                // Asked again it would be refused again.
                Err(Unread::Malformed(why)) => {
                    let request: String = step.request.chars().take(80).collect();
                    return Err(Stop::Stuck(format!("a request ({why}: {request})")).into());
                }
                Err(Unread::Silent(_)) => {
                    self.state.may_have_done(&step.request);
                    // They come but once, and what was wished for is known by the words noted above.
                    rows(&reply.rows).for_each(|row| self.state.take(row));
                    return self.look_again().await.map(|()| (0, 0));
                }
            };
            let outcome = answer.outcome.clone();
            // One the reader refused has no report: it played nothing.
            let refused = outcome == Outcome::Failed && answer.view.report.is_none();
            let blinking = jump::blinking(&self.state, &step.request).then_some(self.state.hero.at);
            let stood = jump::strays(&self.state).then_some(self.state.hero.place);
            // What a copy played before it is expected to come out the same.
            let follows = !self.thrown && step.expect.is_some();
            let (from, known) = (self.state.hero.place, self.state.dungeon.clone());
            let off = self.state.hero.at;
            let stray = !refused && self.state.asked_by_stray();
            if !refused {
                self.state.does(&step.request);
            }
            let light = if self.state.ruleset.finds_gear {
                self.state.light()
            } else {
                Vec::new()
            };
            let stands = (self.state.hero.place, self.state.hero.at);
            // Asked what to become it changes before anybody else moves.
            let asked = self.state.view.prompt.is_some();
            if self.state.view.prompt.is_none() {
                self.crowd = self.state.foes_in(5).count();
            }
            self.state.read(answer);
            let told = flee::calmed(&self.state).filter(|_| !self.copy && climb::in_town(&self.state));
            if let Some(by) = told {
                let s = &self.state;
                tracing::info!(by, near = self.crowd, left = s.foes_in(5).count(), foes = %s.about(), hp = s.hero.hp, text = %s.progress().summary, "the crowd of Orcus' town calmed");
            }
            // What it felt on its way off a plane says nothing of the next.
            if self.state.hero.place == from {
                planes::warms(&mut self.state, off);
            }
            let fell = self.state.sheds(&light, stands, asked);
            if fell && !self.copy {
                tracing::info!(request = %step.request, form = ?self.state.hero.form, said = ?self.state.view.messages, "its light armor fell off it");
            }
            // `teleport.c` `teleds`. A blow may push the hero a square while the game asks where to.
            let elsewhere = self.state.view.messages.iter().any(|m| m.contains("materialize in "));
            let blinked = elsewhere && blinking.is_some_and(|at| self.state.hero.at != at);
            let count = match () {
                () if self.state.at_special("astral") => &mut self.state.found.blinks,
                () if jump::bars(&self.state) => &mut self.state.found.vaulted,
                () => &mut self.state.found.crossed,
            };
            *count += u32::from(blinked);
            self.state.found.molts += u32::from(self.state.molted());
            self.state.found.windfalls += u32::from(stray && !crate::legs::stock::asked(&self.state));
            let strayed = !blinked && elsewhere && stood == Some(self.state.hero.place);
            self.state.found.strayed += u32::from(strayed);
            let to = self.state.hero.place;
            let led = follows && to != from && known.level(to).is_none() && guard::leads(&self.state, to.branch);
            self.state.found.led += u32::from(led);
            let came = self.state.shows();
            played += 1;
            same += usize::from(step.expect.is_none() || step.expect == came);
            if !refused {
                self.brink = None;
                self.log.push(Step {
                    request: step.request,
                    expect: came,
                });
            }
            if let Outcome::Over(death) = outcome {
                self.died = death != Death::Ascended;
                return Err(Halt::Over(death));
            }
        }
        Ok((played, same))
    }

    /// Takes in what the copies saw that have come back since.
    pub fn hear(&mut self) {
        let heard = std::mem::take(&mut *self.heard.lock().unwrap_or_else(PoisonError::into_inner));
        for told in &heard {
            if !Arc::ptr_eq(told, &self.state.dungeon) {
                Arc::make_mut(&mut self.state.dungeon).hear(told);
            }
        }
    }

    async fn look_again(&mut self) -> Result<(), Halt> {
        let look = Step {
            request: self.json(&Request::Look),
            expect: None,
        };
        let lost = |why: String| Halt::Lost(why);
        let r = self.machine.run(vec![look]).await.map_err(|e| lost(format!("{e:?}")))?;
        let a = Answer::read(r.first().ok_or_else(|| lost("no reply".to_owned()))?).map_err(|e| lost(e.to_string()))?;
        let over = a.outcome.clone();
        self.state.read(a);
        match over {
            Outcome::Over(d) => {
                self.died = d != Death::Ascended;
                Err(Halt::Over(d))
            }
            _ => Ok(()),
        }
    }

    pub fn log(&self) -> &[Step] {
        &self.log
    }

    pub fn into_log(self) -> (State, Vec<Step>) {
        (self.state, self.log)
    }

    pub(crate) fn machine(&self) -> &Arc<dyn Machine> {
        &self.machine
    }

    /// Whether `limit` has passed since `began`: a second bound on a search, after its count of commands.
    pub fn past(&self, began: Duration, limit: Duration) -> bool {
        self.clock.now().saturating_sub(began) > limit
    }
}
