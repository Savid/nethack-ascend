//! One call of the rules: what a game does next, and the playing of it.

use std::sync::PoisonError;
use std::time::Duration;

use serde_json::json;

use crate::conduct::body;
use crate::data::{Class, Kind};
use crate::fight::fight;
use crate::geom::{Branch, Dir, Place, Square};
use crate::guard;
use crate::kit::{Goal, Phase, Wish};
use crate::legs;
use crate::legs::stock::{Buy, Source};
use crate::machine::Step;
use crate::map::Terrain;
use crate::moves::{heal, sit_out, steady};
use crate::no_wishscum;
use crate::one_life;
use crate::play::{Game, Halt, Stop};
use crate::proto::Request;
use crate::proto::reply::Death;
use crate::race::watch::{self, Course};
use crate::rules::{self, Ask, End, Next, Turn};
use crate::state::{Item, State};
use crate::stuck;
use crate::text::Hunger;

/// What a game does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    /// See to the hero first: close a question, heal, eat, fight what stands beside it.
    Steady,
    /// Wear, read, drink and stash what it was granted.
    Fit,
    /// Gamble for a wish where the hero stands.
    Gamble(Source, Wish),
    /// Go where the next wish may be had.
    Seek(Buy),
    /// To the Quest's first level.
    Quest,
    /// Back out of it.
    Leave,
    /// From there to the Bell.
    Bell,
    /// With the Bell to the Valley.
    Valley,
    /// To Vlad and his Candelabrum.
    Vlad,
    /// After the thief of a relic.
    Regain(Kind),
    /// To the Wizard and the Book.
    Book,
    /// To the vibrating square and the ritual on it.
    Invoke,
    /// Into the Sanctum and to the Amulet.
    Sanctum,
    /// Up and out with it, to beside the first plane's way in.
    Climb,
    /// Over the Planes to the Astral one's altar.
    Planes,
    /// Until bad Luck times out, a point in 600 turns: a rest of 200 takes no longer than a gamble.
    Wait,
    /// Off this level, where the rules are stuck.
    Away,
    /// The same by scroll, from a fight no copy won.
    Flee,
    Heal,
    /// Over what is left to see of this level, and then down.
    Delve,
    /// The next stretch of a hero that finds its gear.
    Forage,
}

/// Why the rules have no good move.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The last move stopped on this.
    Stopped(Halt),
    /// The same move came to nothing before.
    NoProgress,
    /// No wish is to be had any more, for want of this.
    Dry(Wish),
    /// No leg here knows the way on.
    Open(Goal),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Play(Move),
    Stuck(Why),
}

/// What the game does next by the rules of any%, given how its last move ended. Nothing else decides it.
pub fn next(s: &State, last: Option<&Result<(), Halt>>) -> Decision {
    match last {
        // The same again, once there is room for copies.
        Some(Err(Halt::Stopped(Stop::Alone))) => {}
        // What a leg lacks is wished for, where there is a wish to be had.
        Some(Err(Halt::Stopped(Stop::Lacks(_)))) if s.phase() == Phase::Stock && s.buy().is_some() => {}
        Some(Err(halt)) => return Decision::Stuck(Why::Stopped(halt.clone())),
        _ => {}
    }
    if s.pinned() {
        return Decision::Play(Move::Steady);
    }
    // With all three relics a leg sees to the hero itself, in the copies it is played in first. A line that beat what stood
    // beside it before each move beat barbed devils for 280 turns, and died at them.
    if let Some(m) = last_legs(s) {
        return Decision::Play(m);
    }
    if unsteady(s) {
        return Decision::Play(Move::Steady);
    }
    // Its portal is not seen till the hero steps on it. A Barbarian did on his way to the next throne, and went on from there with no
    // drum and no potions to rise by.
    if s.in_branch(Branch::Quest) && !s.reached.contains(&Goal::Gear) {
        return Decision::Play(Move::Leave);
    }
    if let (Some(wish), Some(Buy::Here(from))) = (s.unready(), s.buy()) {
        return Decision::Play(Move::Gamble(from, wish));
    }
    if s.phase() != Phase::Stock && s.chore().is_some() {
        return Decision::Play(Move::Fit);
    }
    if s.restocks() && s.in_branch(Branch::Gehennom) {
        return Decision::Play(Move::Seek(Buy::Up(Place::new(Branch::Doom, 10))));
    }
    if s.phase() == Phase::Stock || s.restocks() && s.in_branch(Branch::Doom) {
        if s.chore().is_some() {
            return Decision::Play(Move::Fit);
        }
        // Every wish comes cursed then, and the stack bought with its last potion was good for no more: a line made four wishes
        // in 870 turns where bad Luck was gone in 340.
        if s.phase() == Phase::Stock && s.unlucky() && s.hero.hunger < Hunger::Weak {
            return Decision::Play(Move::Wait);
        }
        if let Some(wish) = s.next_wish() {
            return match s.buy() {
                Some(Buy::Here(from)) => Decision::Play(Move::Gamble(from, wish)),
                Some(buy) => Decision::Play(Move::Seek(buy)),
                None => Decision::Stuck(Why::Dry(wish)),
            };
        }
        if s.unlucky() && s.short().next().is_some() {
            return Decision::Play(Move::Wait);
        }
    }
    if let Some(thief) = s.robbed() {
        return Decision::Play(Move::Regain(thief.relic));
    }
    // Past the first levels the hero goes on with what gear it has.
    let ahead = |g: &Goal| !s.reached.contains(g) && (*g > Goal::Gear || s.phase() == Phase::Stock);
    match Goal::ALL.into_iter().find(ahead).unwrap_or(Goal::Ascension) {
        Goal::Bell if !s.in_branch(Branch::Quest) => Decision::Play(Move::Quest),
        Goal::Bell => Decision::Play(Move::Bell),
        Goal::Castle | Goal::Valley => Decision::Play(Move::Valley),
        Goal::Candelabrum => Decision::Play(Move::Vlad),
        Goal::Book => Decision::Play(Move::Book),
        Goal::Square | Goal::Invocation => Decision::Play(Move::Invoke),
        goal => Decision::Stuck(Why::Open(goal)),
    }
}

fn last_legs(s: &State) -> Option<Move> {
    if s.pack.relics().amulet {
        return Some(if s.in_branch(Branch::Planes) || s.depth() == 1 {
            Move::Planes
        } else {
            Move::Climb
        });
    }
    if s.invoked() {
        return Some(Move::Sanctum);
    }
    let ready = s.pack.relics().invoke() && s.in_gehennom() && !s.restocks() && s.unready().is_none();
    ready.then_some(Move::Invoke)
}

/// Whether the hero must be seen to before any leg.
pub fn unsteady(s: &State) -> bool {
    // A menu or a question may hide the game, and an Escape brings it back.
    let hidden = s.view.status.is_none() && !s.view.text.is_empty();
    hidden
        || s.view.prompt.is_some()
        || s.eats()
        || s.hurt() && s.pressed(3) && !s.spent()
        || s.weary()
        || s.foes_in(1).any(|m| !s.spare(m))
}

impl Move {
    /// The ask that plays it: what the hero needs is seen anew before it is played.
    pub fn ask(self) -> Ask {
        let tool = match self {
            Move::Steady | Move::Fit | Move::Wait | Move::Gamble(..) | Move::Seek(_) => "play",
            Move::Leave | Move::Valley | Move::Vlad | Move::Regain(_) | Move::Book | Move::Invoke => "play",
            Move::Sanctum | Move::Climb | Move::Planes | Move::Delve | Move::Forage => "play",
            Move::Quest | Move::Bell => "quest",
            Move::Away => "away",
            Move::Flee => "flee",
            Move::Heal => "heal",
        };
        Ask {
            tool: tool.to_owned(),
            input: json!({}),
        }
    }

    pub async fn play(self, g: &mut Game) -> Result<(), Halt> {
        // The one, then the other.
        for _ in 0..2 {
            Box::pin(body::ready(g)).await?;
        }
        match self {
            Move::Steady if no_wishscum::hides(&g.state) => Box::pin(no_wishscum::shows(g)).await,
            Move::Steady if g.state.spent() => Box::pin(fight(g)).await,
            Move::Steady => Box::pin(steady(g)).await,
            Move::Fit => Box::pin(legs::fit::fit(g)).await,
            Move::Seek(buy) => Box::pin(legs::stock::seek(g, buy)).await,
            Move::Gamble(from, wish) => {
                Box::pin(legs::stock::gamble(g, from, wish, |s, w| s.next_wish() == Some(w))).await
            }
            Move::Quest => Box::pin(legs::quest::arrive(g)).await,
            Move::Leave => Box::pin(legs::quest::leave(g)).await,
            Move::Bell => Box::pin(legs::quest::bell(g)).await,
            Move::Valley => Box::pin(legs::vlad::valley(g)).await,
            Move::Vlad => Box::pin(legs::vlad::candelabrum(g)).await,
            Move::Regain(relic) => Box::pin(legs::chase(g, relic)).await,
            Move::Book => Box::pin(legs::book::book(g)).await,
            Move::Invoke => Box::pin(legs::invoke::invoke(g)).await,
            Move::Sanctum => Box::pin(legs::sanctum::take(g)).await,
            Move::Climb => Box::pin(legs::climb::rise(g)).await,
            Move::Planes => Box::pin(legs::planes::cross(g)).await,
            Move::Away => Box::pin(stuck::away(g)).await,
            Move::Flee => Box::pin(stuck::flee(g)).await,
            Move::Heal => Box::pin(heal(g)).await,
            Move::Delve => Box::pin(one_life::delve(g)).await,
            Move::Forage => Box::pin(no_wishscum::play(g)).await,
            // Luck comes back as the turn passes a multiple of 600.
            Move::Wait => sit_out(g, 601 - g.state.hero.turn % 600).await,
        }
    }
}

/// Plays one ask of a game, `new` or not, and says what to play after it. The call's text comes last, from what happened.
pub async fn play(game: rules::Game<State>, ask: Ask, new: bool) -> Turn<State> {
    let mut g = Game::new(game.machine, game.clock, game.state);
    // A game new, restored or made from a record has shown nothing yet.
    if g.state.view.text.is_empty() {
        let mut looked = g.play(Request::Look).await;
        if let Err(Halt::Lost(_)) = looked {
            looked = again(&mut g).await;
        }
        if let Err(halt) = looked {
            if let Some(end) = end(&halt, &g.state) {
                let text = format!("{}: {halt}", ask.tool);
                return Turn {
                    end: Some(end),
                    ..idle(g.state, text)
                };
            }
            return stand(g.state, format!("{}: {halt}", ask.tool), &Why::Stopped(halt));
        }
        if new {
            return first(g.state, ask);
        }
    }
    let before = g.state.clone();
    let varied = vary(&mut g).await;
    // Those keys begin the course anew.
    g.state.course.armed = before.has_sword();
    let mut came = match read(&g.state, &ask) {
        _ if varied.is_err() => varied,
        Asked::Raw(r) => g.play(r).await,
        // What the hero needs first still comes first.
        Asked::Leg => match ((g.state.ruleset.next)(&g.state, None), ask.tool.as_str()) {
            (_, "flee") => Move::Flee.play(&mut g).await,
            (_, "heal") => Move::Heal.play(&mut g).await,
            (Decision::Play(Move::Steady), _) => Move::Steady.play(&mut g).await,
            (_, "away") => Move::Away.play(&mut g).await,
            (_, "quest") if !g.state.in_branch(Branch::Quest) => Move::Quest.play(&mut g).await,
            (Decision::Play(m), _) => m.play(&mut g).await,
            (Decision::Stuck(why), _) => return stand(g.state, format!("{}: {}", ask.tool, why.text()), &why),
        },
        Asked::Bad(why) => return stand(g.state, format!("{}: {why}", ask.tool), &Why::NoProgress),
    };
    let silent = matches!(came, Err(Halt::Lost(_)));
    if silent {
        came = again(&mut g).await;
    }
    let sets = std::mem::take(&mut *g.sets.lock().unwrap_or_else(PoisonError::into_inner));
    let (shared, tries) = (g.machine().hosts() > 1, g.tries.into_inner());
    let mut after = g.state;
    after.course.tries += tries;
    after.course.shared = shared;
    match &came {
        Err(Halt::Stopped(Stop::Fight)) => after.course.beaten = after.course.beaten.saturating_add(1),
        _ if !after.hero.below(50) => after.course.beaten = 0,
        _ => {}
    }
    if after.hero.place != before.hero.place || after.pack.relics() != before.pack.relics() {
        after.course.doomed = 0;
    } else {
        sets.into_iter().for_each(|set| after.course.fares(set));
    }
    let keep = watch::note(&before, &mut after, g.clock.now());
    let passed = after.hero.turn - before.hero.turn;
    let mut decided = (after.ruleset.next)(&after, Some(&came));
    // A move that passed no time and shows nothing new would do the same again.
    let waited = silent || came == Err(Stop::Alone.into());
    if !waited && passed == 0 && after.view.same(&before.view) && matches!(decided, Decision::Play(_)) {
        decided = Decision::Stuck(Why::NoProgress);
    }
    let end = match &came {
        Err(halt) if end(halt, &after).is_some() => end(halt, &after),
        // There is no save to go back to.
        _ if !after.ruleset.copies => None,
        _ => watch::ends(&before, &after, game.seated, g.clock.now()).map(End::Restore),
    };
    let said = match &came {
        Ok(()) => format!("{}: {passed} turns", ask.tool),
        Err(halt) => format!("{}: {passed} turns; {halt}", ask.tool),
    };
    let made = after.hero.wishes.saturating_sub(before.hero.wishes);
    let wished = match made {
        0 => String::new(),
        n => format!("; {n} granted at Luck {}", before.luck()),
    };
    let mut turn = Turn {
        text: format!("{said}{wished}\n{}", after.view.text),
        progress: Some(after.progress()),
        picks: Vec::new(),
        keep,
        fork: Vec::new(),
        next: None,
        end,
        state: after,
    };
    if turn.end.is_some() {
        return Turn {
            progress: None,
            keep: None,
            ..turn
        };
    }
    // A move that did its part leaves no trouble behind it. What the rules try for want of one does not count.
    let went = came.is_ok() && passed > 0 && matches!(ask.tool.as_str(), "play" | "quest");
    if went && matches!(decided, Decision::Play(_)) {
        turn.state.course.trouble = None;
    }
    match decided {
        Decision::Play(m) => Turn {
            next: Some(Next::Play(m.ask())),
            ..turn
        },
        Decision::Stuck(why) => stuck(turn, &why),
    }
}

/// How long a game that gives no answer is asked again. After a minute its seat goes on without it.
const SILENT: Duration = Duration::from_secs(50);

/// Looks until the game answers. Its machine was away: no idea of the rules failed.
async fn again(g: &mut Game) -> Result<(), Halt> {
    let began = g.clock.now();
    loop {
        g.clock.sleep(Duration::from_secs(1)).await;
        match g.play(Request::Look).await {
            Err(Halt::Lost(_)) if !g.past(began, SILENT) => {}
            done => return done,
        }
    }
}

/// How a game ended that stopped on `halt`, if it did.
fn end(halt: &Halt, s: &State) -> Option<End> {
    Some(match halt {
        Halt::Over(Death::Ascended) => {
            let told = [
                (s.found.blinks, "as an arch-lich that teleported on the Astral Plane"),
                (s.found.crossed, "as an arch-lich that teleported on the Amulet's level"),
                (
                    s.found.strayed,
                    "as an arch-lich that teleported by chance where the level bars it",
                ),
                (s.found.molts, "in bodies by a ring of polymorph that copies wore"),
                (s.found.granted, "with a djinni's wish out of a potion"),
            ];
            let told = told.iter().filter(|(n, _)| *n > 0);
            let told: String = told.map(|(n, how)| format!(", {how}, times: {n}")).collect();
            let led = match s.found.led {
                0 => String::new(),
                n => format!(", from the best of copies that came first to a level, times: {n}"),
            };
            let lady = match s.found.lady {
                None => String::new(),
                Some(turn) => format!(", with Excalibur from the best of copies that dipped a sword, on turn {turn}"),
            };
            End::Won(format!("ascended{told}{led}{lady}"))
        }
        Halt::Over(Death::Died(_)) => End::Died(halt.to_string()),
        Halt::Over(Death::Closed) => End::Exited("its terminal closed".to_owned()),
        Halt::Lost(_) => End::Exited(halt.to_string()),
        Halt::Refused(_) | Halt::Stopped(_) => return None,
    })
}

/// A turn after which the rules have no good move: the next thing to try, or the end of the game when all were.
fn stuck(mut turn: Turn<State>, why: &Why) -> Turn<State> {
    let beset = matches!(why, Why::Stopped(Halt::Stopped(Stop::Fight)));
    // No idea lifts a curse.
    let held = matches!(why, Why::Stopped(Halt::Stopped(Stop::Held))) && turn.state.phase() != Phase::Stock;
    let mut idea = (!held).then(|| turn.state.unstick(&why.text(), beset)).flatten();
    // With no save to go back to, all of it is tried again.
    if idea.is_none() && !turn.state.ruleset.copies {
        turn.state.course.trouble = None;
        idea = turn.state.unstick(&why.text(), beset);
    }
    match idea {
        Some(ask) => {
            let (goal, place) = (turn.state.goal().name().to_owned(), turn.state.hero.place);
            let stuck = rules::Stuck {
                why: why.text(),
                goal,
                place: format!("{:?} {}", place.branch, place.level),
            };
            turn.next = Some(Next::Stuck(ask, stuck));
        }
        None => {
            turn.end = Some(End::Restore(format!("out of ideas: {}", why.text())));
            (turn.progress, turn.keep) = (None, None);
        }
    }
    turn
}

/// Gives a restored or forked game dice of its own, before it plays. It slips as often as it owes, at no game time, where it has
/// something to slip on. Else it writes as many letters in the dust, kicks at the empty floor beside it, or searches, past the
/// guard. By the games that were won that parts fewer: of 420 pairs of copies slips parted 418 and letters 200, and a hero that waited a
/// turn more had the dice it would have had in 42 of 44 moments. In one race 16 of 158 pairs of games from one
/// moment had the same dice, five games on the Planes to their end.
async fn vary(g: &mut Game) -> Result<(), Halt> {
    let owed = g.state.course.vary;
    if owed == 0 || g.state.view.prompt.is_some() {
        return Ok(());
    }
    // A fork has the time of its own that a restored game has.
    g.state.course = Course::begun(&g.state, g.clock.now(), 0);
    g.state.course.nth = owed.div_ceil(4);
    let handless = g.state.hero.form.is_some_and(|f| !f.hands());
    // After the ritual there is no turn to lose: on the stairs below Orcus one kicked at the air four times more in each life, and 400 of those
    // were over before its first move.
    let deep =
        g.state.ruleset.finds_gear && g.state.invoked() && (g.state.in_gehennom() || g.state.pack.relics().amulet);
    let hurried = handless || g.state.pressed(3) || deep;
    if g.state.ruleset.finds_gear && hurried && g.state.slips_on().is_none() {
        g.state.course.dice = owed.div_ceil(4);
        // Those come of that number for its copies, and it has no turn left for its own: a Priest with 3 HP among giant ants died of that move at the
        // beginning of each life, before a copy was made.
        // Nor with that few HP in Gehennom where nobody is near yet: a blast from afar ended 686 lives of a stunned Caveman so.
        let own = g.state.hero.form.map_or(0, |_| g.state.hero.own_hp().0);
        if g.state.near_death() || deep && g.state.hero.hp + own < 20 {
            return Ok(());
        }
        // Beside foes it is one step or blow at the most, and none in every other life: a Priest with 66 HP beside the Wizard made more of them in
        // each, and after the 52nd none came to its copies.
        let steps = u16::try_from(g.state.steps().len()).unwrap_or(1);
        if g.state.pressed(3) && steps > 0 {
            let nth = owed.div_ceil(4);
            if nth.is_multiple_of(2) {
                return Ok(());
            }
            // Three of them to a step (`dice.rs` `fidget`).
            let one = 3 * (1 + nth / 2 % (steps - 1).max(1));
            return crate::dice::fidget(g, one.into()).await;
        }
        // Not every fight gives its copies those: a worm died the same death 21 times, and an Archeologist with the Bell 17 times, in the
        // very same turns. A move or two has others for the game itself.
        let moves = if handless { owed } else { owed.div_ceil(4) };
        // Where it can but search, and all that it does next is to rest, it plays the same turns again however long it searched: a worm on the
        // ladder to Vlad's throne slept there till the same Archon came, 32 times. By that ladder others come.
        let way = |s: &State| {
            s.level()?
                .stairs
                .iter()
                .find(|w| w.at == s.hero.at && w.to.is_some())
                .map(|w| w.up)
        };
        if handless
            && g.state.steps().is_empty()
            && let Some(up) = way(&g.state)
        {
            g.keys(if up { "<" } else { ">" }).await?;
        }
        return crate::dice::fidget(g, moves.into()).await;
    }
    let slips = if g.state.ruleset.finds_gear { spread(owed) } else { owed };
    let came = match slip(g, slips).await {
        Ok(false) => {
            if g.state.ruleset.finds_gear {
                g.state.course.dice = owed.div_ceil(4);
            }
            g.replay(vec![typed(opening(&g.state, owed))]).await
        }
        came => came,
    };
    // Not known to have played, it still owes them: on the old dice it would play the same end again.
    if !matches!(came, Ok(true)) {
        g.state.course.vary = owed;
    }
    came?;
    // A burdened hero kicks nothing, and the key is taken for a step.
    if g.state.view.prompt.is_some() {
        g.keys(r"\e\e").await?;
    }
    Ok(())
}

/// The names at which the hand of a restored game slips, so many that none of its copies uses up as much of the dice first as a copy of the lives before
/// it did. Those slip up to 128 times themselves. With four names more in each life 60 copies in 64 did over again what one had done in the life
/// before, and the same one was the best of them: a Priest beside the stairs that the ritual opened had 24 sets for a new wand end alike to the last
/// copy, in one life after another. The names take no time of the game.
pub fn spread(owed: u16) -> u16 {
    const APART: u16 = 131;
    /// The lives after which it begins again, four names further on.
    const ROUND: u16 = 16;
    owed + APART * (owed / 4 % ROUND)
}

fn typed(keys: String) -> Step {
    Step {
        request: Request::keys(keys).json(),
        expect: None,
    }
}

/// Names a thing after the artifact of its kind so often. The game has the hand slip, and scuffs the name by its dice. Says
/// whether it did. The name is typed only once the game asks for one: at any other prompt, or none, it is commands.
pub(crate) async fn slip(g: &mut Game, times: u16) -> Result<bool, Halt> {
    let Some((letter, name)) = g.state.slips_on() else {
        return Ok(false);
    };
    let (open, named) = (format!("Ci{letter}"), format!(r"{name}\r\e\e"));
    // The slips to a send, of which the reader takes 256 keys at the most. Three of a slip's are written with two characters.
    let send = u16::try_from(256 / (open.len() + named.len() - 3))
        .unwrap_or(1)
        .clamp(1, 10);
    g.replay(vec![typed(open.clone())]).await?;
    // In the whole reply: a question that fills the terminal's line is told of as a message, and not as the prompt.
    let view = &g.state.view;
    let said = [
        view.text.replace('\n', ""),
        view.messages.concat(),
        view.prompt.clone().unwrap_or_default(),
    ];
    let asked = said.iter().any(|s| s.contains("want to name this"));
    if !asked {
        g.replay(vec![typed(r"\e\e".to_owned())]).await?;
        return Ok(false);
    }
    let first = named.clone() + &format!("{open}{named}").repeat(usize::from(times.min(send) - 1));
    let mut sends = vec![typed(first)];
    for at in (send..times).step_by(send.into()) {
        let n = (times - at).min(send);
        sends.push(typed(format!("{open}{named}").repeat(n.into())));
    }
    // A blank takes the name off again, so that the next game's question is short.
    sends.push(typed(format!(r"{open} \r\e\e")));
    g.replay(sends).await
}

impl State {
    /// What it can slip on: the letter of a thing, and the artifact its hand slips at naming it after. An amulet known for what
    /// it is would take the name.
    pub fn slips_on(&self) -> Option<(char, &'static str)> {
        let on = |fits: fn(&Item) -> bool, name| {
            let item = self.pack.items.iter().find(|i| fits(i) && i.letter.is_some())?;
            Some((item.letter?, name))
        };
        // Named after itself the Eye resists, and uses up no dice.
        let unknown = |i: &Item| {
            i.kind.class() == Class::Amulet && i.artifact.is_none() && !i.name.to_lowercase().contains("amulet of")
        };
        let key = |i: &Item| i.kind == Kind::SKELETON_KEY && i.artifact.is_none();
        on(unknown, "EyeoftheAethiopica")
            .or_else(|| on(|i| i.kind == Kind::KATANA && i.artifact.is_none(), "Snickersnee"))
            .or_else(|| on(|i| i.kind == Kind::LONG_SWORD && i.artifact.is_none(), "VorpalBlade"))
            .or_else(|| {
                // What a hero that finds its gear begins with or comes by soon.
                const FOUND: [(Kind, &str); 7] = [
                    (Kind::MACE, "SceptreofMight"),
                    (Kind::BOW, "LongbowofDiana"),
                    (Kind::CREDIT_CARD, "PlatinumYendorianExpressCard"),
                    (Kind::MIRROR, "MagicMirrorofMerlin"),
                    (Kind::ORCISH_DAGGER, "Grimtooth"),
                    (Kind::MORNING_STAR, "Trollsbane"),
                    (Kind::WAR_HAMMER, "Mjollnir"),
                ];
                let found = FOUND.iter().filter(|_| self.ruleset.finds_gear);
                found.clone().find_map(|(kind, name)| {
                    let plain = |i: &&Item| i.kind == *kind && i.artifact.is_none() && i.letter.is_some();
                    Some((self.pack.items.iter().find(plain)?.letter?, *name))
                })
            })
            .or_else(|| on(|i| i.kind == Kind::BATTLE_AXE && i.artifact.is_none(), "Cleaver"))
            .or_else(|| {
                on(
                    |i| i.kind == Kind::QUARTERSTAFF && i.artifact.is_none(),
                    "StaffofAesculapius",
                )
            })
            .or_else(|| on(key, "MasterKeyofThievery"))
    }
}

/// What a hero with nothing to slip on opens with.
fn opening(s: &State, owed: u16) -> String {
    let floor = |at: Square| s.level().is_some_and(|l| l.terrain(at) == Terrain::Floor);
    let bare = |at: Square| floor(at) && s.level().is_some_and(|l| l.trap(at).is_none());
    let beside = |fits: &dyn Fn(Square) -> bool| {
        let mut around = s.hero.at.around().filter(|(d, _)| !d.diagonal());
        around
            .find(|(_, at)| fits(*at) && s.monster_at(*at).is_none())
            .map(|(d, _)| d.key())
    };
    let writes = !s.hero.floats() && !s.view.engulfed;
    // A line takes no more of them, and from the 20th game of a moment on all would write the same.
    const LINE: u16 = 77;
    let letters = ":".repeat(if owed > LINE { owed % LINE } else { owed }.into());
    // Each kick and search is a turn beside whatever stands there.
    let turns = if s.pressed(3) { (owed - 1) % 3 + 1 } else { owed.min(50) };
    if writes && bare(s.hero.at) && !s.here("burned into") {
        // The blank passes a screen that waits. A colon typed too many only looks at the floor.
        format!(r"E- {letters}\r")
    } else if let Some(off) = beside(&bare).filter(|_| writes) {
        format!(r"{off}\eE- {letters}\r")
    } else if let Some(at) = beside(&floor).filter(|_| !s.in_branch(Branch::Planes)) {
        format!(r"\x04{at}").repeat(turns.into())
    } else {
        format!("{turns}s")
    }
}

/// The first view of a new game, which every seat of the run may start from: it is kept before anything is played.
fn first(state: State, ask: Ask) -> Turn<State> {
    let mut offer = watch::moment(&state, "start");
    offer.start = true;
    Turn {
        progress: Some(state.progress()),
        keep: Some(offer),
        next: Some(Next::Play(ask.clone())),
        ..idle(state.clone(), state.view.text.clone())
    }
}

/// A call that played nothing.
fn idle(state: State, text: String) -> Turn<State> {
    Turn {
        next: None,
        state,
        text,
        progress: None,
        picks: Vec::new(),
        end: None,
        keep: None,
        fork: Vec::new(),
    }
}

/// A call that played nothing, for want of a good move.
fn stand(state: State, text: String, why: &Why) -> Turn<State> {
    stuck(idle(state, text), why)
}

/// What an ask comes to.
enum Asked {
    /// One request, of those the rules try when they are stuck.
    Raw(Request),
    Leg,
    Bad(String),
}

fn read(s: &State, ask: &Ask) -> Asked {
    let count = |most: u64| ask.input["count"].as_u64().unwrap_or(most).clamp(1, most) as u8;
    let near = ask.input["near"].as_u64().map(|n| n.clamp(1, 80) as u8);
    let request = match ask.tool.as_str() {
        "rest" => Request::Rest {
            count: count(200),
            near,
        },
        "explore" => Request::Explore { count: count(30), near },
        "fight" => {
            let direction = ask.input["direction"].as_str().unwrap_or_default();
            let Some(direction) = direction.chars().next().and_then(Dir::of_key) else {
                return Asked::Bad("it needs a direction, one of hjklyubn".to_owned());
            };
            Request::Fight {
                direction,
                count: count(20),
                hp: ask.input["hp"].as_i64().unwrap_or(i64::from(s.low())) as i32,
            }
        }
        _ => return Asked::Leg,
    };
    match guard::refuse(s, &request).or_else(|| guard::idles(s, &request)) {
        Some(why) => Asked::Bad(why.to_string()),
        None => Asked::Raw(request),
    }
}

impl Why {
    pub fn text(&self) -> String {
        match self {
            Why::Stopped(h) => format!("it stopped: {h}"),
            Why::NoProgress => "it changed nothing, and would again: try another way".to_owned(),
            Why::Dry(wish) => format!("no wish is to be had here for {wish}"),
            Why::Open(goal) => format!("the way to {} is yours to choose", goal.name()),
        }
    }
}
