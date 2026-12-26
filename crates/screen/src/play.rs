//! The commands a caller plays with: `look`, `send`, `go`, `rest`, `explore` and `fight`, each answered with a
//! view.

use crate::exec::{self, Changed, Executor, Kind, Outcome, Stop};
use crate::glyphs::{BLIND, is_engraving_text};
use crate::level::{Ground, door_sides};
use crate::link::{LinkError, Term, Terminal, Wire};
use crate::observe::{Entity, EntityKind, Memory};
use crate::screen::{Phase, strip_more};
use crate::types::{Answered, COLS, ExitCode, MAP_BOTTOM, MAP_TOP, Pos, Reply, Report, SquareSet};
use crate::view::{Names, Renderer, Scene};

/// Most keys one `send` takes.
pub const KEYS_MAX: usize = 256;
/// Most keys a `send`'s repeat takes, and most times it types them: with `keys`, at most the 4096 bytes one write
/// to the terminal takes, so a text prompt's batch of them stays one write.
pub const REPEAT_KEYS_MAX: usize = 8;
pub const REPEAT_MAX: u32 = 480;
/// Most searches one `rest` takes.
pub const REST_MAX: u32 = 200;
/// Most steps one `go` takes.
pub const STEPS_MAX: u32 = 64;
/// Most legs one `explore` walks.
pub const LEGS_MAX: u32 = 30;
/// Most attacks one `fight` makes.
pub const SWINGS_MAX: u32 = 20;
/// The refusal while a prompt is open.
pub const PROMPT_OPEN: &str = "a prompt is open: answer or cancel it with send first";

/// One game played through a terminal: memory, the executor, names and the renderer, reused across commands.
pub struct Play<T: Terminal> {
    term: T,
    memory: Memory,
    exec: Executor,
    names: Names,
    /// Whether a command names no monster.
    nameless: bool,
    renderer: Renderer,
    fresh: Vec<String>,
    reported: u64,
    last_square: Option<(u16, Pos)>,
    answered: Vec<Answered>,
    /// The last caller action, for its report.
    last: Option<exec::Action>,
    /// Entities on screen, for `fight`'s target.
    nearby: Vec<Entity>,
}

impl<T: Terminal> Play<T> {
    /// Play over `term`.
    pub fn new(term: T) -> Play<T> {
        Play {
            term,
            memory: Memory::default(),
            exec: Executor::default(),
            names: Names::default(),
            nameless: false,
            renderer: Renderer::default(),
            fresh: Vec::new(),
            reported: 0,
            last_square: None,
            answered: Vec::new(),
            last: None,
            nearby: Vec::new(),
        }
    }

    /// Says whether the commands from here on name the monsters in view by farlook.
    pub fn naming(&mut self, on: bool) {
        self.nameless = !on;
    }

    pub fn term_mut(&mut self) -> &mut T {
        &mut self.term
    }

    /// Reads the screen and renders it. While the map waits for a command, it first names monsters by farlook (only new or moved ones, at most `FARLOOKS`)
    /// and re-reads a known engraving or object square underfoot with `:` when the turn has advanced since its last
    /// reading; all take no game time.
    pub fn look(&mut self) -> Reply {
        if let Some(reply) = self.read() {
            return reply;
        }
        self.inquire();
        self.reply(self.over().unwrap_or(ExitCode::Done), None)
    }

    /// Renders the current screen as it stands, sending nothing: no farlooks and no look underfoot.
    pub fn show(&mut self) -> Reply {
        self.memory.ingest(self.term.view());
        self.keep_visible_names();
        self.reply(self.over().unwrap_or(ExitCode::Done), None)
    }

    /// Sends the caller's keys, 1 to `KEYS_MAX` as the request check allows, and renders the result, with every
    /// prompt they passed and its answer. A prompt whose text holds one of `guard` stops the keys before it; the
    /// rest are not sent and the prompt stays open. With `at`, the keys are typed only where the game waits at
    /// one of its texts; anywhere else none is sent. With `repeat`, its keys are typed its number of times before
    /// `keys`, each time as one write while the game waits at play with nothing open, and key by key otherwise.
    pub fn send(
        &mut self,
        keys: &[u8],
        repeat: Option<(&[u8], u32)>,
        guard: &[String],
        at: &[String],
    ) -> Reply {
        if let Some(reply) = self.prepare() {
            return reply;
        }
        self.execute(exec::guarded_keys(keys, repeat, guard, at))
    }

    /// Walks toward `target` along the known route over
    /// `ground`: a `Wet` route may step into remembered water, a `Lava` one into remembered water and lava, an
    /// `Inland` one steps beside none. With `near`, only
    /// a monster arriving within that many squares of the hero stops the walk.
    pub fn go(
        &mut self,
        target: Pos,
        ground: Ground,
        near: Option<u8>,
        avoid: &SquareSet,
    ) -> Reply {
        if let Some(reply) = self.prepare() {
            return reply;
        }
        let view = self.term.view();
        if view.phase() != Phase::Play {
            return Reply::message(ExitCode::Failed, PROMPT_OPEN);
        }
        if view.engulfed {
            return Reply::message(ExitCode::Failed, "go is unavailable while engulfed");
        }
        match self.walk_to(Some(target), ground, near, avoid) {
            Ok(action) => self.execute(action),
            Err(message) => Reply::message(ExitCode::Failed, message),
        }
    }

    /// Walks the caller's own steps, 1 to `STEPS_MAX` direction keys as the request check allows, and stops as a
    /// `go` walk does. The route is the caller's to judge: no square of it need have been seen, and none is routed
    /// around.
    pub fn steps(&mut self, keys: &str, near: Option<u8>) -> Reply {
        if let Some(reply) = self.prepare() {
            return reply;
        }
        let view = self.term.view();
        if view.phase() != Phase::Play {
            return Reply::message(ExitCode::Failed, PROMPT_OPEN);
        }
        if view.engulfed {
            return Reply::message(ExitCode::Failed, "steps is unavailable while engulfed");
        }
        let Some(mut at) = view.hero else {
            return Reply::message(ExitCode::Failed, "the hero's square is not shown");
        };
        let mut route = Vec::with_capacity(keys.len());
        for key in keys.bytes() {
            let Some((_, to)) = at.neighbours().find(|&(k, _)| k == key) else {
                return Reply::message(
                    ExitCode::Failed,
                    format!("step {} of {keys} leaves the map", route.len() + 1),
                );
            };
            route.push(to);
            at = to;
        }
        let mut action = exec::steps(route);
        action.near = near;
        self.execute(action)
    }

    /// The walk toward `target`, or with none the nearest frontier, over `ground` along the known route, or why there
    /// is none. A walk to a frontier square at a corridor's end follows the corridor beyond it.
    fn walk_to(
        &mut self,
        target: Option<Pos>,
        ground: Ground,
        near: Option<u8>,
        avoid: &SquareSet,
    ) -> Result<exec::Action, String> {
        self.renderer
            .routes
            .from_hero(&self.memory, self.term.view(), ground);
        let Some(level) = self.memory.current() else {
            return Err(PROMPT_OPEN.to_owned());
        };
        let mut goals = Vec::new();
        match target {
            Some(p) if level.terrain(p) == Some('+') => goals.extend(door_sides(p).as_slice()),
            Some(p) => goals.push(p),
            None => {
                let mut edges = Vec::new();
                level.frontier_targets(&self.renderer.routes.paths, &mut edges);
                goals.extend(edges.iter().map(|&(p, _)| p));
            }
        }
        let goal = self.choose(&goals, avoid)?;
        let explore = target.is_none()
            && self
                .memory
                .current()
                .is_some_and(|level| level.corridor(goal) && level.corridor_links(goal).len() <= 1);
        let kind = if explore { Kind::Explore } else { Kind::Travel };
        let wet = matches!(ground, Ground::Wet | Ground::Lava);
        // Told squares to keep out of, the route is searched again around them as well as around the monsters:
        // the caller knows what this level holds that the reader cannot see in it, a Rider's reach, a row of
        // trap doors, the crowd on the stairs. The goal is the nearest one a route around them reaches (see choose).
        let routes = &mut self.renderer.routes;
        let paths = match routes.avoiding(&self.memory, goal, avoid) {
            Some(paths) => paths,
            None => &routes.paths,
        };
        let mut action = exec::walk(kind, paths, goal, STEPS_MAX, wet);
        action.lava = ground == Ground::Lava;
        action.near = near;
        Ok(action)
    }

    /// Walks up to `legs` legs of `go frontier`, 1 to `LEGS_MAX` as the request check allows, each to the nearest
    /// frontier by known route. A leg that ends the way a walk ends on its own (done, new terrain came into view,
    /// the corridor ends or branches, the step limit) is followed by the next. Any other stop ends the exploration
    /// with that leg's report, as do down stairs coming into view where the level showed none before, a leg that
    /// takes no step, and no frontier left. With `near`, only a monster arriving within that many squares of the
    /// hero stops a leg.
    pub fn explore(&mut self, legs: u32, near: Option<u8>) -> Reply {
        if let Some(reply) = self.prepare() {
            return reply;
        }
        let view = self.term.view();
        if view.phase() != Phase::Play {
            return Reply::message(ExitCode::Failed, PROMPT_OPEN);
        }
        if view.engulfed {
            return Reply::message(ExitCode::Failed, "explore is unavailable while engulfed");
        }
        let stairs = self.stairs_down_shown();
        let mut outcome = Outcome::default();
        let mut walked = 0;
        // Whether it walked every leg, each to its end.
        let mut all = false;
        while walked < legs {
            let action = match self.walk_to(None, Ground::Dry, near, &SquareSet::new()) {
                Ok(action) => action,
                Err(why) if walked == 0 => return Reply::message(ExitCode::Failed, why),
                Err(_) => {
                    all = false;
                    break;
                }
            };
            let leg = self.exec.run(&mut self.term, &mut self.memory, &action);
            walked += 1;
            let onward = leg.steps > 0 && walks_on(&leg);
            self.last = Some(action);
            outcome.absorb(leg);
            let found = onward && !stairs && self.stairs_down_shown();
            all = onward && !found && walked == legs;
            if !onward || found {
                break;
            }
        }
        self.finish(outcome, Some(all))
    }

    /// Whether the current level shows down stairs.
    fn stairs_down_shown(&self) -> bool {
        let Some(level) = self.memory.current() else {
            return false;
        };
        (MAP_TOP..=MAP_BOTTOM).any(|y| {
            (0..COLS as u8).any(|x| {
                let p = Pos::new(y, x);
                level.terrain(p) == Some('>')
            })
        })
    }

    /// Attacks toward `direction`, one of `hjklyubn`, with `F` up to `swings` times, 1 to `SWINGS_MAX` as the
    /// request check allows, while the monster shown there at the start is still shown there. It stops once HP is
    /// at or below `hp`, a prompt opens, a condition changes, or the hero is engulfed or released; while engulfed it
    /// attacks the engulfer whatever the direction, until released. It makes no attack with HP already at or below
    /// `hp`, or with no monster shown there.
    pub fn fight(&mut self, direction: u8, swings: u32, hp: i32) -> Reply {
        if let Some(reply) = self.prepare() {
            return reply;
        }
        let view = self.term.view();
        if view.phase() != Phase::Play {
            return Reply::message(ExitCode::Failed, PROMPT_OPEN);
        }
        if let Some(low) = low_hp(view, hp) {
            return Reply::message(
                ExitCode::Failed,
                format!("{low}, at or below {hp}; no attack was made"),
            );
        }
        let (engulfed, conditions) = (view.engulfed, view.cond);
        let square = view.hero.and_then(|hero| beside(hero, direction));
        let target = match (engulfed, square) {
            (true, _) => None,
            (false, Some(square)) => match self.shown_at(square) {
                Some(entity) => Some(entity),
                None => {
                    return Reply::message(
                        ExitCode::Failed,
                        format!(
                            "no monster is shown at {square}; send F{} to attack it anyway",
                            char::from(direction)
                        ),
                    );
                }
            },
            (false, None) => return Reply::message(ExitCode::Failed, "the hero is not shown"),
        };
        let mut outcome = Outcome::default();
        let mut ended = false;
        for _ in 0..swings {
            let action = exec::swing(direction);
            let swing = self.exec.run(&mut self.term, &mut self.memory, &action);
            let completed = swing.stop == Stop::Completed;
            self.last = Some(action);
            outcome.absorb(swing);
            if !completed {
                break;
            }
            let view = self.term.view();
            ended = low_hp(view, hp).is_some()
                || view.engulfed != engulfed
                || view.cond != conditions
                || target.zip(square).is_some_and(|(target, square)| {
                    // The pet stepping into the square draws as the monster it replaced but highlighted.
                    self.shown_at(square).is_none_or(|now| {
                        now.pet && !target.pet
                            || (now.glyph, now.shade) != (target.glyph, target.shade)
                    })
                });
            if ended {
                break;
            }
        }
        self.finish(outcome, ended.then_some(false))
    }

    /// The monster, or the `I` or warning digit, shown at `square`.
    fn shown_at(&mut self, square: Pos) -> Option<Entity> {
        self.memory.entities(self.term.view(), &mut self.nearby);
        self.nearby
            .iter()
            .copied()
            .find(|e| e.pos == square && matches!(e.kind, EntityKind::Monster | EntityKind::Unseen))
    }

    /// Searches in place up to `count` times, 1 to `REST_MAX` as the request check allows. With `near`, only a
    /// monster arriving within that many squares of the hero stops the rest.
    pub fn rest(&mut self, count: u32, near: Option<u8>) -> Reply {
        if let Some(reply) = self.prepare() {
            return reply;
        }
        if self.term.view().phase() != Phase::Play {
            return Reply::message(ExitCode::Failed, PROMPT_OPEN);
        }
        let mut action = exec::search(count);
        action.near = near;
        self.execute(action)
    }

    pub fn report(&self, outcome: &Outcome) -> Report {
        let last = self.last.as_ref();
        let kind = last.map_or(Kind::Keys, |last| last.kind);
        let there = last.is_none_or(|last| {
            !matches!(kind, Kind::Travel | Kind::Explore)
                || last.target.is_none()
                || self.term.view().hero == last.target
        });
        let done = match &outcome.stop {
            _ if refused_search(kind, outcome) => false,
            Stop::Link(_) | Stop::Failed(_) | Stop::Guarded | Stop::Elsewhere => false,
            // The caller's own keys are done once sent, unless the game ended.
            stop if kind == Kind::Keys => *stop != Stop::GameOver,
            Stop::Completed => there,
            _ => false,
        };
        Report {
            done,
            refused: outcome.stop == Stop::Refused,
            steps: outcome.steps,
            turns: outcome.turns,
        }
    }

    /// Whether the game verifiably waits for a command: no prompt, the cursor on `@`, the status lines shown.
    pub fn plain(&self) -> bool {
        let view = self.term.view();
        view.phase() == Phase::Play
            && !view.engulfed
            && view.hero == Some(view.cursor)
            && view.ch(view.cursor) == '@'
            && !self.term.prompts().position
            && view.status.hp.is_some()
            && view.status.turn.is_some()
            && view.status.location.is_some()
    }

    /// Reads the screen into memory, paging through the end of a game that has just ended. A link failure is
    /// answered here; once the game has ended, with the last screen and the end text. A game that has ended exits
    /// after its last screen, so its terminal closing then leaves nothing to report.
    fn read(&mut self) -> Option<Reply> {
        if let Err(error) = self.term.poll() {
            return match self.over() {
                Some(_) if matches!(error, LinkError::Closed(_)) => None,
                Some(code) => Some(self.reply(code, Some(Report::default()))),
                None => Some(Reply::message(error.code(), error.to_string())),
            };
        }
        self.memory.ingest(self.term.view());
        if self.term.view().ended {
            self.finish_game();
        }
        None
    }

    /// Reads the screen before a command; a link failure or a finished game is answered here, sending nothing.
    fn prepare(&mut self) -> Option<Reply> {
        if let Some(reply) = self.read() {
            return Some(reply);
        }
        let code = self.over()?;
        Some(self.reply(code, Some(Report::default())))
    }

    /// Runs a caller's action and answers with its report and the view after it.
    fn execute(&mut self, action: exec::Action) -> Reply {
        let outcome = self.exec.run(&mut self.term, &mut self.memory, &action);
        self.last = Some(action);
        self.finish(outcome, None)
    }

    /// Answers the last caller action, which did `outcome`, with its report and the view after it. `done` says whether
    /// it came to its end where the outcome alone does not.
    fn finish(&mut self, mut outcome: Outcome, done: Option<bool>) -> Reply {
        let kind = self.last.as_ref().map_or(Kind::Keys, |last| last.kind);
        let refused = refused_search(kind, &outcome);
        self.fresh.clear();
        self.fresh.append(&mut outcome.messages);
        self.answered.clear();
        self.answered.append(&mut outcome.answered);
        self.reported = self.memory.message_total();
        let mut report = self.report(&outcome);
        report.done = done.unwrap_or(report.done);
        let code = match &outcome.stop {
            Stop::Link(error) => error.code(),
            Stop::Failed(_) => ExitCode::Failed,
            Stop::GameOver => ExitCode::Over,
            _ if refused => ExitCode::Failed,
            _ if report.done => ExitCode::Done,
            _ => ExitCode::Short,
        };
        // After a link failure the game may still be busy or gone, so nothing more is sent to it.
        if code != ExitCode::Over && self.over().is_none() && !matches!(outcome.stop, Stop::Link(_))
        {
            self.inquire();
        }
        self.reply(self.over().unwrap_or(code), Some(report))
    }

    /// Pages through the end of the game. What it shows is reported as the end text rather than as messages; the
    /// questions it declined are reported as answered.
    fn finish_game(&mut self) {
        let mut outcome = self.exec.finish_game(&mut self.term, &mut self.memory);
        self.answered.append(&mut outcome.answered);
        self.reported = self.memory.message_total();
    }

    /// `Over` once the game has ended.
    fn over(&self) -> Option<ExitCode> {
        (self.memory.end().is_some() || self.term.view().ended).then_some(ExitCode::Over)
    }

    /// Renders the view with `report` under `code`; a refused view is answered with its reason instead.
    fn reply(&mut self, code: ExitCode, report: Option<Report>) -> Reply {
        for message in self.memory.messages_since(self.reported) {
            let text = strip_more(&message.text).trim();
            if !text.is_empty() {
                self.fresh.push(text.to_owned());
            }
        }
        self.reported = self.memory.message_total();
        let scene = Scene {
            view: self.term.view(),
            memory: &self.memory,
            names: &self.names,
            fresh: &self.fresh,
            report,
            answered: &self.answered,
        };
        let rendered = self.renderer.render(scene);
        self.fresh.clear();
        self.answered.clear();
        match rendered {
            Ok((text, facts)) => Reply { code, text, facts },
            Err(message) if code == ExitCode::Done => Reply::message(ExitCode::Failed, message),
            Err(message) => Reply::message(code, message),
        }
    }

    /// The square to walk to: the nearest of `goals` a route reaches, preferring one the hero is not on. A
    /// route keeps out of `avoid` except on a goal that is one of its squares.
    fn choose(&mut self, goals: &[Pos], avoid: &SquareSet) -> Result<Pos, String> {
        let routes = &mut self.renderer.routes;
        let around = routes.around(&self.memory, avoid).is_some();
        let distance = |goal: Pos| {
            if around && !avoid.contains(goal) {
                routes.avoided().distance(goal)
            } else {
                routes.paths.distance(goal)
            }
        };
        match goals
            .iter()
            .filter_map(|&goal| Some((distance(goal)?, goal)))
            .min_by_key(|&(n, goal)| (n == 0, n, goal))
        {
            Some((0, goal)) => Err(format!("already at {goal}")),
            Some((_, goal)) => Ok(goal),
            None => Err("no known route".to_owned()),
        }
    }

    /// Names monsters by farlook and looks underfoot, while the game waits for a command.
    fn inquire(&mut self) {
        if !self.plain() {
            self.keep_visible_names();
            return;
        }
        self.name_monsters();
        if self.plain() {
            self.look_underfoot();
        }
        self.memory.ingest(self.term.view());
    }

    /// Drops names whose monster left its square or changed its look.
    fn keep_visible_names(&mut self) {
        let view = self.term.view();
        let (true, Some(level)) = (view.normal, self.memory.current()) else {
            return;
        };
        let entities = &mut self.renderer.routes.entities;
        self.memory.entities(view, entities);
        self.names.retain_visible(level.id, entities);
    }

    /// Names each monster in view by farlook. A name is kept while the monster stays on its square looking the
    /// same; any that moved or arrived is looked at again, nearest first, at most `FARLOOKS` per look.
    fn name_monsters(&mut self) {
        self.keep_visible_names();
        if self.nameless {
            return;
        }
        let view = self.term.view();
        let (Some(level), Some(hero)) = (self.memory.current().map(|level| level.id), view.hero)
        else {
            return;
        };
        let turn = view.status.turn;
        let entities = &self.renderer.routes.entities;
        for entity in &self.names.unnamed(level, hero, entities) {
            if !self.plain() {
                break;
            }
            let name = self.farlook(entity);
            if self.term.view().status.turn != turn {
                break;
            }
            if let Some(name) = name {
                self.names.insert(level, entity, name);
            }
        }
    }

    /// The game's own farlook description of `entity`, or `None`. The executor keeps the look's messages out of
    /// the remembered ones and closes the targeting prompt.
    fn farlook(&mut self, entity: &Entity) -> Option<String> {
        let p = entity.pos;
        if let Some(level) = self.memory.current_mut() {
            level.inspections.remove(&p);
        }
        let action = exec::farlook(self.term.view(), p);
        let outcome = self.exec.run(&mut self.term, &mut self.memory, &action);
        if outcome.stop != Stop::Completed || outcome.turns.unwrap_or(0) != 0 {
            return None;
        }
        let seen = self.memory.current()?.inspections.get(&p)?;
        (seen.glyph == entity.glyph && seen.shade == entity.shade).then(|| seen.description.clone())
    }

    /// Asks the game what is underfoot (`:`, no game time): on arriving at a square never seen under the hero
    /// or listed under `items:`, on a known engraving square whenever the turn has advanced since its last
    /// reading, and once the game reports an object reaching or leaving the square. Memory makes the reading
    /// what is noted there, so a scuffed or wiped engraving is not kept, nor an object no longer there. A blind
    /// hero feels what is there instead, which takes a move, so it waits for sight.
    fn look_underfoot(&mut self) {
        let view = self.term.view();
        if view.cond.contains(BLIND) {
            return;
        }
        let (Some(level), Some(hero)) = (self.memory.current(), view.hero) else {
            return;
        };
        let arrived = self.last_square != Some((level.id, hero));
        self.last_square = Some((level.id, hero));
        let known = level.underfoot.get(&hero);
        let stale = known.is_some_and(|known| known.stale);
        if !stale && known.is_some_and(|known| known.turn == view.status.turn) {
            return;
        }
        let object =
            level.inferred_floor.contains(hero) || self.renderer.listed_item(level.id, hero);
        let engraving = level.engravings.contains(hero)
            || known.is_some_and(|known| known.notes.iter().any(|note| is_engraving_text(note)));
        if arrived && object || engraving || stale {
            let action = exec::look_here();
            self.exec.run(&mut self.term, &mut self.memory, &action);
        }
    }
}

impl<W: Wire> Play<Term<W>> {
    /// Whether this is a copy, whose hero's death is all that is asked of its end. The game goes on from there with its tombstone and
    /// its scores, and leaves bones, which it has another program pack: that took a third of a fight's time.
    pub fn is_copy(&mut self, is: bool) {
        self.exec.brief = is;
    }

    /// This session as it stands, over the wire of a copy of its game.
    pub fn fork(&self, link: W) -> Self {
        Play {
            term: self.term.fork(link),
            memory: self.memory.clone(),
            exec: self.exec.clone(),
            names: self.names.clone(),
            nameless: self.nameless,
            renderer: self.renderer.clone(),
            fresh: self.fresh.clone(),
            reported: self.reported,
            last_square: self.last_square,
            answered: self.answered.clone(),
            last: self.last.clone(),
            nearby: self.nearby.clone(),
        }
    }

    /// Brings a screen that was never completely drawn in step with the game (`Term::sync`) and dismisses the
    /// `--More--` pages it opens with, such as the game's welcome, keeping their messages for the next view.
    pub fn sync(&mut self) -> Result<(), LinkError> {
        if self.term.complete() {
            return Ok(());
        }
        self.term.sync()?;
        self.exec.dismiss(&mut self.term, &mut self.memory)
    }
}

/// Whether a walk leg ended the way a walk ends on its own, so an exploration walks on.
fn walks_on(leg: &Outcome) -> bool {
    match leg.stop {
        Stop::Completed
        | Stop::StepLimit
        | Stop::FeatureDiscovered
        | Stop::BranchDiscovered
        | Stop::CorridorEnds => true,
        Stop::Changed => leg.changed == Changed::TERRAIN,
        _ => false,
    }
}

/// `HP h of m` once the status line shows HP at or below `floor`.
fn low_hp(view: &crate::screen::View, floor: i32) -> Option<String> {
    let (hp, most) = (view.status.hp?, view.status.hpmax?);
    (hp <= floor).then(|| format!("HP {hp} of {most}"))
}

/// The square beside `hero` toward `direction`, one of `hjklyubn`, while on the map.
fn beside(hero: Pos, direction: u8) -> Option<Pos> {
    let (dx, dy): (i16, i16) = match direction {
        b'h' => (-1, 0),
        b'j' => (0, 1),
        b'k' => (0, -1),
        b'l' => (1, 0),
        b'y' => (-1, -1),
        b'u' => (1, -1),
        b'b' => (-1, 1),
        b'n' => (1, 1),
        _ => return None,
    };
    let x = u8::try_from(i16::from(hero.x) + dx).ok()?;
    let y = u8::try_from(i16::from(hero.y) + dy).ok()?;
    let p = Pos::new(y, x);
    p.on_map().then_some(p)
}

/// Whether a rest's searches passed no game time and changed nothing but, at most, the message: the game refused
/// them. A fast hero's single search, or one that monsters acted during, can also leave the turn counter where it
/// was, so a lone search that completed, or one that changed the status or brought a monster, is not refused.
fn refused_search(kind: Kind, outcome: &Outcome) -> bool {
    kind == Kind::Search
        && outcome.turns == Some(0)
        && match outcome.stop {
            Stop::Completed => outcome.steps > 1,
            Stop::NoEffect => outcome.steps > 0,
            Stop::Changed => outcome.changed == Changed::MESSAGE,
            _ => false,
        }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::screen::View;
    use crate::testkit::{STATUS1, ScriptedTerm, map, screen, view};
    use crate::types::{COLS, Cell, Colour, Grid, ROWS};

    /// A screen that is edited before it is parsed.
    #[derive(Clone)]
    struct Data {
        rows: Vec<String>,
        fg: Vec<Vec<Colour>>,
        bold: Vec<Vec<bool>>,
        rev: Vec<Vec<bool>>,
        cursor: [u8; 2],
    }

    impl Data {
        /// The map rows `rows` from terminal row `top` down over the status row `status`, each glyph in the colour
        /// `colour` gives it.
        fn new(top: usize, rows: &[&str], status: &str, colour: impl Fn(char) -> Colour) -> Data {
            let mut data = Data {
                rows: vec![" ".repeat(COLS); ROWS],
                fg: vec![vec![Colour::Default; COLS]; ROWS],
                bold: vec![vec![false; COLS]; ROWS],
                rev: vec![vec![false; COLS]; ROWS],
                cursor: [0, 0],
            };
            for (y, row) in rows.iter().enumerate() {
                data.rows[top + y] = format!("{row:<80}");
                for (x, ch) in row.chars().enumerate() {
                    data.fg[top + y][x] = colour(ch);
                    if ch == '@' {
                        data.cursor = [(top + y) as u8, x as u8];
                    }
                }
            }
            data.rows[ROWS - 2] = format!("{STATUS1:<80}");
            data.rows[ROWS - 1] = format!("{status:<80}");
            data
        }

        fn message(mut self, text: &str) -> Data {
            self.rows[0] = format!("{text:<80}");
            self
        }

        fn cursor(mut self, y: u8, x: u8) -> Data {
            self.cursor = [y, x];
            self
        }

        fn turn(mut self, from: u32, to: u32) -> Data {
            self.rows[23] = self.rows[23].replace(&format!("T:{from} "), &format!("T:{to} "));
            self
        }

        fn set(&mut self, y: usize, x: usize, ch: char) {
            let mut row: Vec<char> = self.rows[y].chars().collect();
            row[x] = ch;
            self.rows[y] = row.into_iter().collect();
        }

        /// A copy with the hero moved to `x,y`, leaving `under` where it stood.
        fn walked(&self, x: usize, y: usize, turn: Option<u32>, under: char) -> Data {
            let mut data = self.clone();
            let [r, c] = data.cursor;
            data.set(r as usize, c as usize, under);
            data.set(y, x, '@');
            if let Some(turn) = turn {
                let row = &data.rows[23];
                let at = row.find("T:").unwrap();
                let end = row[at + 2..]
                    .find(|c: char| !c.is_ascii_digit())
                    .map_or(row.len(), |e| at + 2 + e);
                data.rows[23] = format!("{}T:{turn}{}", &row[..at], &row[end..]);
            }
            data.cursor = [y as u8, x as u8];
            data
        }

        fn view(&self) -> View {
            let mut grid = Grid::new();
            for r in 0..ROWS {
                for (c, ch) in self.rows[r].chars().take(COLS).enumerate() {
                    grid.cells[r][c] = Cell {
                        ch,
                        fg: self.fg[r][c],
                        bold: self.bold[r][c],
                        rev: self.rev[r][c],
                    };
                }
            }
            View::parse(&grid, Pos::new(self.cursor[0], self.cursor[1]))
        }
    }

    /// A room with the hero at 32,6, its pet at 32,5, a `d` at 36,6, a wand, two doors and a way on to the east.
    fn start() -> Data {
        let pad = " ".repeat(30);
        let rows = [
            "-----------",
            "|../.......",
            "+.d.......|",
            "|.@...d...|",
            "--+--------",
        ]
        .map(|row| format!("{pad}{row}"));
        let status = "Dlvl:1 $:0 HP:14(14) Pw:5(5) AC:4 Xp:1 T:1";
        let colour = |ch| {
            if matches!(ch, '+' | 'd') {
                Colour::Brown
            } else {
                Colour::Default
            }
        };
        let mut data = Data::new(3, &rows.each_ref().map(String::as_str), status, colour);
        data.rev[5][32] = true;
        data
    }

    fn farlook(name: &str) -> [View; 2] {
        [
            start()
                .message("Pick a monster, object or location.")
                .view(),
            start()
                .message(&format!("d        a dog or other canine ({name})"))
                .view(),
        ]
    }

    fn stairs() -> View {
        start()
            .message("There is a staircase up out of the dungeon here.")
            .view()
    }

    /// A text screen at turn `turn`.
    fn at_turn(top: &str, rows: &[&str], y: u8, x: u8, turn: u32) -> View {
        let status = format!("Dlvl:3 $:0 HP:12(16) Pw:2(2) AC:6 Xp:2 T:{turn}");
        view(&screen(top, rows, STATUS1, &status), y, x)
    }

    /// One of the elemental planes: blanks are open air, which the game draws in cyan.
    fn plane(name: &str, rows: &[&str]) -> Data {
        let status = format!("{name} $:0 HP:15(15) Pw:2(2) AC:4 Xp:1 T:1");
        Data::new(13, rows, &status, |ch| match ch {
            ' ' => Colour::Cyan,
            '}' => Colour::Blue,
            _ => Colour::Default,
        })
    }

    /// The Plane of Air as NetHack 5.0 draws it: open air in sight is a cyan blank, and everything
    /// out of sight a gray `#` cloud. A walk crosses the air, and a move the game spent on turbulence, which leaves
    /// the hero in place, is tried again rather than stopping the walk.
    #[test]
    fn a_walk_on_the_plane_of_air_crosses_open_air_and_its_tumbles() {
        let rows = [
            "#####      ###",
            "#  ###     ###",
            "###        ###",
            "#          ###",
            "###      @  ##",
            "#######    ###",
        ];
        let air = plane("Air", &rows);
        let views = [
            air.clone(),
            air.clone().message("You tumble in place.").turn(1, 2),
            air.walked(8, 16, Some(3), ' '),
            air.walked(8, 16, Some(4), ' ')
                .message("It's hard to walk in thin air."),
            air.walked(7, 15, Some(5), ' '),
        ];
        let mut play = play(views.iter().map(Data::view).collect());
        play.show();
        let reply = play.go(Pos::new(15, 7), Ground::Dry, None, &SquareSet::new());
        assert_eq!(sent(&play)[..4], ["my", "my", "my", "my"], "{}", reply.text);
        // A tumble the game reports with anything else, a monster's bite here, stops the walk after its one try.
        let bitten = [
            air.clone(),
            air.clone()
                .message("You tumble in place.  The soldier ant bites!")
                .turn(1, 2),
        ];
        let mut bit = self::play(bitten.iter().map(Data::view).collect());
        bit.show();
        let reply = bit.go(Pos::new(15, 7), Ground::Dry, None, &SquareSet::new());
        assert_eq!(
            sent(&bit).iter().filter(|keys| *keys == "my").count(),
            1,
            "{}",
            reply.text
        );
        // A cloud is passable but lightning strikes from it, so a route crosses air where it can: west from 7,14
        // to 1,14 the clouds at 3,14 to 5,14 lie on the straight line, and the air below them is as short.
        let level = play.memory.current().unwrap();
        let cloud = Pos::new(14, 4);
        assert_eq!(level.terrain(cloud), Some('#'));
        assert!(level.passable(Pos::new(14, 1)) && level.passable(cloud));
        let mut paths = crate::level::Paths::default();
        level.paths(Pos::new(14, 7), &SquareSet::new(), Ground::Dry, &mut paths);
        let mut route = Vec::new();
        assert!(paths.route(Pos::new(14, 1), &mut route));
        assert!(
            route.iter().all(|&p| level.terrain(p) == Some('.')),
            "{route:?}"
        );
        // Air the screen draws as a gray `#` again, a cloud over it or out of sight, is a cloud.
        let mut drift = air.walked(7, 15, Some(6), ' ');
        drift.set(14, 1, '#');
        drift.fg[14][1] = Colour::Default;
        play.memory.ingest(&drift.view());
        assert_eq!(
            play.memory.current().unwrap().terrain(Pos::new(14, 1)),
            Some('#')
        );
    }

    /// The Plane of Water as NetHack 5.0 draws it: the bubble's air is a cyan blank inside water.
    /// It is known ground, not a frontier for exploring to chase.
    #[test]
    fn a_bubble_on_the_plane_of_water_is_known_air() {
        let rows = [
            "}}}}}}}}}}",
            "}}}    }}}",
            "}}  @   }}",
            "}}}    }}}",
            "}}}}}}}}}}",
        ];
        let mut play = play(vec![plane("Water", &rows).view()]);
        play.show();
        let level = play.memory.current().unwrap();
        assert!(level.passable(Pos::new(14, 5)));
        assert_eq!(level.terrain(Pos::new(14, 5)), Some('.'));
    }

    fn play(views: Vec<View>) -> Play<ScriptedTerm> {
        Play::new(ScriptedTerm::new(views))
    }

    fn sent(play: &Play<ScriptedTerm>) -> Vec<String> {
        play.term
            .sent
            .iter()
            .map(|keys| String::from_utf8_lossy(keys).into_owned())
            .collect()
    }

    #[test]
    fn a_farlook_answer_that_runs_to_more_is_recorded_in_full() {
        let room = [" -----", " |@d.+", " |Z..|", " -----"];
        let shown = |top: &str| map(top, &room, 2, 2);
        let ask = "Pick a monster, object or location.";
        let first = "d        a dog or other canine (tame little dog) [seen: normal vision,";
        let more = ["infravision]--More--", room[1], room[2], room[3]];
        let views = vec![
            shown(""),
            shown(ask),
            map(first, &more, 1, 20),
            shown(""),
            shown(ask),
            shown("Z        a zombie (kobold zombie)"),
            shown(""),
        ];
        let mut play = play(views);
        play.look();
        assert_eq!(sent(&play)[..5], [";", "@l.", " ", ";", "@j."]);
    }

    #[test]
    fn naming_waits_until_the_game_is_verifiably_waiting_for_a_command() {
        let cursor = start().message("floor of a room").cursor(6, 34).view();
        assert_eq!(cursor.hero, Some(Pos::new(6, 34)));
        for unsure in [cursor, start().cursor(5, 32).view()] {
            let mut play = play(vec![unsure]);
            play.look();
            assert!(play.term.sent.is_empty());
        }
    }

    #[test]
    fn show_sends_nothing_and_marks_the_pet() {
        let mut play = play(vec![start().view()]);
        let reply = play.show();
        assert!(play.term.sent.is_empty());
        assert!(reply.facts.monsters[0].pet);
    }

    #[test]
    fn a_look_after_a_command_does_not_repeat_its_messages() {
        let room = [" ------ ", " |.@..| ", " ------ "];
        let quiet = map("", &room, 2, 3);
        let heard = map("You hear a door open.", &room, 2, 3);
        let mut play = play(vec![quiet, heard]);
        play.show();
        let reply = play.send(b"s", None, &[], &[]);
        assert_eq!(reply.code, ExitCode::Done);
        assert!(
            reply
                .facts
                .msgs
                .iter()
                .any(|m| m == "You hear a door open.")
        );
    }

    #[test]
    fn steps_walks_the_callers_own_way_and_stops_as_a_go_does() {
        // A dark room: nothing past the hero's square is drawn, so no go could name these squares.
        let at = |x: usize, y: usize, turn: u32, message: &str, jackal: Option<(usize, usize)>| {
            let mut rows = vec![vec![' '; 14]; 5];
            rows[y - 1][x] = '@';
            if let Some((x, y)) = jackal {
                rows[y - 1][x] = 'd';
            }
            let rows: Vec<String> = rows.into_iter().map(String::from_iter).collect();
            let rows: Vec<&str> = rows.iter().map(String::as_str).collect();
            at_turn(message, &rows, y as u8, x as u8, turn)
        };
        let walked = |play: &Play<ScriptedTerm>| -> Vec<String> {
            sent(play)
                .into_iter()
                .filter(|keys| "hjklyubnm".contains(&keys[..1]))
                .collect()
        };
        let mut all = play(vec![
            at(2, 2, 400, "", None),
            at(3, 2, 401, "", None),
            at(4, 3, 402, "", None),
            at(4, 4, 403, "", None),
        ]);
        all.steps("lnj", None);
        assert_eq!(walked(&all), ["l", "n", "j"]);
        // A message stops it, as does a monster arriving within near, but not one farther off.
        let mut told = play(vec![
            at(2, 2, 400, "", None),
            at(3, 2, 401, "You hear a door open.", None),
        ]);
        told.steps("lll", None);
        assert_eq!(walked(&told), ["l"]);
        let mut met = play(vec![
            at(2, 2, 400, "", None),
            at(3, 2, 401, "", Some((8, 2))),
            at(4, 2, 402, "", Some((6, 2))),
        ]);
        met.steps("llll", Some(2));
        assert_eq!(walked(&met), ["l", "l"]);
        // A step onto a monster drawn there keeps the prefix that attacks nothing.
        let mut onto = play(vec![at(2, 2, 400, "", Some((3, 2)))]);
        onto.steps("l", None);
        assert_eq!(walked(&onto), ["ml"]);
        // A step the game did not take ends it there, and a way off the map is not begun.
        let mut walled = play(vec![at(2, 2, 400, "", None)]);
        let reply = walled.steps("ll", None);
        assert_eq!((walked(&walled).len(), reply.code), (1, ExitCode::Short));
        let mut edge = play(vec![at(2, 2, 400, "", None)]);
        let reply = edge.steps("hhh", None);
        assert_eq!((walked(&edge).len(), reply.code), (0, ExitCode::Failed));
    }

    #[test]
    fn go_to_a_closed_door_square_walks_beside_it() {
        let mut play = play(vec![start().view()]);
        play.go(Pos::new(5, 30), Ground::Dry, None, &SquareSet::new());
        assert_eq!(
            play.last.as_ref().and_then(|last| last.target),
            Some(Pos::new(5, 31))
        );
        let reply = play.go(Pos::new(7, 32), Ground::Dry, None, &SquareSet::new());
        assert_eq!(reply.code, ExitCode::Failed);
    }

    /// `avoid` keeps the route out of squares only the caller knows about: a monster's reach, a row of trap
    /// doors, a crowded stair. The reader cannot see why they are dangerous, so it is told.
    #[test]
    fn go_routes_around_the_squares_it_is_told_to_avoid() {
        // A three-row room, the hero at 3,3 and the target two steps west at
        // 1,3: one way straight along row 3, others around by rows 2 and 4.
        let room = || map("", &["", " .......", " ..@....", " ......."], 3, 3);
        let squares = |list: &[(u8, u8)]| {
            let mut out = SquareSet::new();
            for &(x, y) in list {
                out.insert(Pos::new(y, x));
            }
            out
        };
        // The route the walk planned, which is what `avoid` decides; the
        // scripted terminal never moves the hero, so the walk itself stops at
        // its first step either way.
        let route = |p: &Play<ScriptedTerm>| {
            p.last
                .as_ref()
                .map(|last| last.route.clone())
                .unwrap_or_default()
        };
        // Told nothing, the route goes straight along the hero's own row.
        let mut p = play(vec![room()]);
        p.go(Pos::new(3, 1), Ground::Dry, None, &SquareSet::new());
        assert_eq!(route(&p), [Pos::new(3, 2), Pos::new(3, 1)]);
        // Told to keep off the square between, it goes round by another row.
        let mut p = play(vec![room()]);
        p.go(Pos::new(3, 1), Ground::Dry, None, &squares(&[(2, 3)]));
        let around = route(&p);
        assert!(
            !around.is_empty()
                && !around.contains(&Pos::new(3, 2))
                && around.last() == Some(&Pos::new(3, 1)),
            "routed {around:?}; want a way to 1,3 that never enters 2,3"
        );
        // Walled in by what it was told to avoid, the walk is refused and says
        // so rather than taking a route through them.
        let mut p = play(vec![room()]);
        let reply = p.go(
            Pos::new(3, 1),
            Ground::Dry,
            None,
            &squares(&[(2, 2), (2, 3), (2, 4)]),
        );
        assert_eq!(reply.code, ExitCode::Failed, "{}", reply.text);
        assert!(p.term.sent.is_empty(), "sent {:?}", p.term.sent);
        // The target itself is never avoided: a caller that names the square it
        // walks to still gets there, straight.
        let mut p = play(vec![room()]);
        p.go(Pos::new(3, 1), Ground::Dry, None, &squares(&[(1, 3)]));
        assert_eq!(route(&p), [Pos::new(3, 2), Pos::new(3, 1)]);
    }

    #[test]
    fn game_over_prompt_is_shown_with_its_choices_and_ends_commands() {
        let mut play = play(vec![map(
            "Do you want your possessions identified? [ynq] (n)",
            &[],
            0,
            51,
        )]);
        let reply = play.show();
        assert_eq!(reply.code, ExitCode::Over);
        assert!(reply.text.contains("screen (game over):"));
        let reply = play.rest(3, None);
        assert_eq!(reply.code, ExitCode::Over);
    }

    #[test]
    fn non_ascii_map_symbols_are_refused() {
        let dec = map("", &[" ----", " |\u{b7}@\u{b7}|"], 2, 3);
        let reply = play(vec![dec]).show();
        assert_eq!(reply.code, ExitCode::Failed);
    }

    #[test]
    fn an_object_picked_up_underfoot_is_looked_at_again() {
        let room = |turn: u32, message: &str| {
            let status = format!("Dlvl:3 $:0 HP:12(16) Pw:2(2) AC:6 Xp:2 T:{turn}");
            let rows = screen(
                message,
                &[" ------ ", " |..@.| ", " ------ "],
                STATUS1,
                &status,
            );
            View::parse(&crate::testkit::grid(&rows), Pos::new(2, 4))
        };
        let mut play = play(vec![room(400, "")]);
        play.memory.ingest(&room(400, "You see here a dagger."));
        let reply = play.look();
        assert!(sent(&play).is_empty());
        assert!(reply.facts.here.unwrap().contains("dagger"));
        // Picking it up takes no turn for a fast hero, so the turn alone would not prompt a new look.
        play.term.views = vec![
            room(400, "a - a dagger."),
            room(400, "You see no objects here."),
        ];
        let reply = play.look();
        assert_eq!(sent(&play), [":"]);
        let here = reply.facts.here.unwrap();
        assert!(!here.contains("dagger"), "{here}");
    }

    /// A room with a jackal beside the hero at 4,2, with `top` as the message and the given HP and turn.
    fn jackal(top: &str, hp: u32, turn: u32) -> View {
        let status = format!("Dlvl:3 $:0 HP:{hp}(16) Pw:2(2) AC:6 Xp:2 T:{turn}");
        let rows = [" ------- ", " |..@d.| ", " |.....| ", " ------- "];
        view(&screen(top, &rows, STATUS1, &status), 2, 4)
    }

    #[test]
    fn a_rest_interrupted_while_the_turn_stands_still_stops_short() {
        // A fast hero's search can end before the turn counter moves while monsters still act.
        let mut play = play(vec![
            jackal("", 12, 400),
            jackal("The jackal bites!", 9, 400),
        ]);
        let reply = play.rest(5, None);
        assert_eq!(reply.code, ExitCode::Short, "{}", reply.text);
        let calm = [" ------- ", " |..@..| ", " |.....| ", " ------- "];
        let arrived = [" ------- ", " |..@..| ", " |....d| ", " ------- "];
        let mut arrival = Play::new(ScriptedTerm::new(vec![
            map("", &calm, 2, 4),
            map("", &arrived, 2, 4),
        ]));
        assert_eq!(arrival.rest(5, None).code, ExitCode::Short);
    }

    #[test]
    fn a_rest_reports_a_hit_on_its_last_search() {
        let mut play = play(vec![
            jackal("", 12, 400),
            jackal("", 12, 401),
            jackal("The jackal bites!", 9, 402),
        ]);
        let reply = play.rest(2, None);
        assert_eq!(reply.code, ExitCode::Short, "{}", reply.text);
    }

    #[test]
    fn a_monster_drawn_blank_on_remembered_ground_is_listed_and_named() {
        let floor = [" ------- ", " |..@..| ", " |.....| ", " ------- "];
        let ghost = [" ------- ", " |..@ .| ", " |.....| ", " ------- "];
        let mut play = play(vec![
            map("", &ghost, 2, 4),
            map("Pick a monster, object or location.", &ghost, 2, 4),
            map("         ghost (Jay's ghost)", &ghost, 2, 4),
        ]);
        play.memory.ingest(&map("", &floor, 2, 4));
        let monsters = play.look().facts.monsters;
        assert_eq!(sent(&play), [";", "@l.", ":"]);
        let named: Vec<_> = monsters
            .iter()
            .map(|m| (m.name.as_deref(), m.x, m.y))
            .collect();
        assert_eq!(named, [(Some("Jay's ghost"), 5, 2)]);
        // A screen that blanks more remembered squares than monsters could, as after the map was forgotten,
        // shows none.
        let gone = [" ------- ", " |  @  | ", " |     | ", " ------- "];
        let mut forgot = Play::new(ScriptedTerm::new(vec![map("", &gone, 2, 4)]));
        forgot.memory.ingest(&map("", &floor, 2, 4));
        assert_eq!(forgot.show().facts.monsters, []);
    }

    #[test]
    fn a_blank_the_game_names_as_stone_is_no_monster_and_blocks_no_route() {
        // A farlook of a blank square can answer "can be many things (stone)". Carried as a monster, it would block
        // every route over the square.
        let floor = [" ------- ", " |..@..| ", " ------- "];
        let stone = [" ------- ", " |..@ .| ", " ------- "];
        let mut play = play(vec![
            map("", &stone, 2, 4),
            map("Pick a monster, object or location.", &stone, 2, 4),
            map("          can be many things (stone)", &stone, 2, 4),
        ]);
        play.memory.ingest(&map("", &floor, 2, 4));
        assert_eq!(play.look().facts.monsters, []);
        play.term.views.push(map("", &stone, 2, 4));
        play.go(Pos::new(2, 6), Ground::Dry, None, &SquareSet::new());
        let last = play.last.as_ref().unwrap();
        assert_eq!(last.route, [Pos::new(2, 5), Pos::new(2, 6)]);
    }

    #[test]
    fn a_count_echo_is_not_a_text_prompt() {
        let room = [" ------- ", " |..@..| ", " ------- "];
        let mut play = play(vec![
            at_turn("", &room, 2, 4, 400),
            at_turn("", &room, 2, 4, 400),
            at_turn("Count: 20", &room, 0, 9, 400),
            at_turn("", &room, 2, 4, 420),
        ]);
        let reply = play.send(b"20s", None, &[], &[]);
        assert_eq!(sent(&play)[..3], ["2", "0", "s"]);
        assert!(
            reply.facts.answered.is_empty(),
            "{:?}",
            reply.facts.answered
        );
    }

    /// The corridor east of a hero at 3,2: walked up to `hero`, with a branch north-east of 5,2 once the hero
    /// has reached it, and `extra` drawn on row 1.
    fn corridor(hero: u8, extra: &str) -> View {
        let mut row: Vec<char> = "   ".chars().collect();
        row.extend(std::iter::repeat_n('#', usize::from(hero) - 3));
        row.extend("@##".chars());
        let row: String = row.into_iter().collect();
        let mut above: Vec<char> = format!("{extra:<12}").chars().collect();
        if hero >= 5 {
            above[6] = '#';
        }
        let above: String = above.into_iter().collect();
        map("", &[above.trim_end(), &row], 2, hero)
    }

    #[test]
    fn explore_stops_for_down_stairs_it_had_not_seen_and_at_the_end_of_the_frontier() {
        let mut play = self::play(vec![
            corridor(3, ""),
            corridor(4, ""),
            corridor(5, "         >"),
        ]);
        play.show();
        let reply = play.explore(5, None);
        assert_eq!(reply.code, ExitCode::Short);

        let room = [" -----", " |...|", " |.@.+", " |...|", " -----"];
        let mut play = self::play(vec![map("", &room, 3, 3)]);
        play.show();
        let reply = play.explore(5, None);
        assert_eq!(reply.code, ExitCode::Failed);
        assert_eq!(reply.text, "no known route");
        assert!(play.term.sent.is_empty());
    }

    /// The hero at 3,2 in a lit room with `east` drawn beside it at 4,2, `hp` hit points of 16, and `top` as the
    /// message line; the cursor waits after `top` when it asks something, else on the hero.
    fn fighting(top: &str, east: char, hp: u32) -> View {
        let row = format!(" |.@{east}.|");
        let status = format!("Dlvl:3 $:0 HP:{hp}(16) Pw:2(2) AC:6 Xp:2 T:400");
        let rows = screen(
            top,
            &[" ------", &row, " |....|", " ------"],
            STATUS1,
            &status,
        );
        if top.ends_with('?') || top.ends_with(')') {
            view(&rows, 0, top.len() as u8 + 1)
        } else {
            view(&rows, 2, 3)
        }
    }

    /// How many attacks `play` sent.
    fn attacks(play: &Play<ScriptedTerm>) -> usize {
        play.term
            .sent
            .iter()
            .filter(|keys| keys.as_slice() == b"Fl")
            .count()
    }

    #[test]
    fn fight_attacks_while_its_monster_is_shown_and_stops_at_the_hp_floor() {
        let mut play = self::play(vec![
            fighting("", 'd', 12),
            fighting("You hit the jackal.", 'd', 12),
            fighting("You kill the jackal!", '.', 11),
        ]);
        play.show();
        let reply = play.fight(b'l', 5, 4);
        assert_eq!(attacks(&play), 2);
        assert_eq!(reply.code, ExitCode::Short);
        assert!(reply.facts.msgs.iter().any(|m| m == "You hit the jackal."));
        assert!(reply.facts.msgs.iter().any(|m| m == "You kill the jackal!"));

        let mut play = self::play(vec![
            fighting("", 'd', 12),
            fighting("The jackal bites!", 'd', 6),
        ]);
        play.show();
        play.fight(b'l', 5, 6);
        assert_eq!(attacks(&play), 1);

        let mut play = self::play(vec![
            fighting("", 'd', 12),
            fighting("You miss the jackal.", 'd', 12),
        ]);
        play.show();
        let reply = play.fight(b'l', 3, 0);
        assert_eq!((reply.code, attacks(&play)), (ExitCode::Done, 3));
    }

    #[test]
    fn fight_stops_at_a_prompt_or_another_monster_and_refuses_to_start_without_a_target() {
        let mut play = self::play(vec![
            fighting("", 'd', 12),
            fighting("Really attack the jackal? [yn] (n)", 'd', 12),
        ]);
        play.show();
        let reply = play.fight(b'l', 5, 4);
        assert_eq!(
            (reply.code, sent(&play)),
            (ExitCode::Short, vec!["Fl".to_owned()])
        );
        assert_eq!(
            reply.facts.prompt.as_deref(),
            Some("Really attack the jackal? [yn] (n)")
        );

        let mut play = self::play(vec![
            fighting("", 'd', 12),
            fighting("You hit the jackal.", 'j', 12),
        ]);
        play.show();
        play.fight(b'l', 5, 4);
        assert_eq!(attacks(&play), 1);

        // The pet stepping in where the jackal stood draws the same `d`, highlighted.
        let mut pet = fighting("You kill the jackal!", 'd', 12);
        pet.grid.cells[2][4].rev = true;
        let mut play = self::play(vec![fighting("", 'd', 12), pet]);
        play.show();
        play.fight(b'l', 5, 4);
        assert_eq!(attacks(&play), 1);

        let mut play = self::play(vec![fighting("", '.', 12)]);
        play.show();
        let reply = play.fight(b'l', 5, 4);
        assert_eq!(reply.code, ExitCode::Failed);
        let reply = play.fight(b'h', 5, 4);
        assert_eq!(reply.code, ExitCode::Failed);

        let mut play = self::play(vec![fighting("", 'd', 4)]);
        play.show();
        let reply = play.fight(b'l', 5, 4);
        assert_eq!(reply.code, ExitCode::Failed);
        assert_eq!(reply.text, "HP 4 of 16, at or below 4; no attack was made");
        assert!(play.term.sent.is_empty());
    }

    #[test]
    fn n_and_escape_decline_an_open_guarded_prompt() {
        let views = || {
            vec![
                fighting(
                    "Beware, there will be no return!  Still climb? [yn] (n)",
                    'd',
                    12,
                ),
                fighting("", 'd', 12),
            ]
        };
        let guard = ["there will be no return".to_owned()];
        for keys in [&b"n"[..], &b"\x1b"[..]] {
            let mut play = self::play(views());
            play.show();
            let reply = play.send(keys, None, &guard, &[]);
            assert_eq!(
                play.term.sent.first().map(Vec::as_slice),
                Some(keys),
                "a decline of the open guarded prompt was not sent"
            );
            assert_eq!(reply.code, ExitCode::Done, "{}", reply.text);
        }
        // Yes is still held back.
        let mut play = self::play(views());
        play.show();
        let reply = play.send(b"y", None, &guard, &[]);
        assert!(play.term.sent.is_empty());
        assert_eq!(reply.code, ExitCode::Short);
    }

    #[test]
    fn explore_walks_leg_after_leg_until_a_stop_of_its_own() {
        // The first leg ends past the branch, the way a walk ends on its own; the second goes on until a jackal
        // comes into view.
        let mut play = self::play(vec![
            corridor(3, ""),
            corridor(4, ""),
            corridor(5, ""),
            corridor(6, ""),
            corridor(7, "           d"),
        ]);
        play.show();
        let reply = play.explore(5, None);
        assert_eq!(sent(&play).iter().filter(|keys| *keys == "ml").count(), 4);
        assert_eq!(reply.code, ExitCode::Short);
        assert_eq!(reply.facts.report.unwrap().steps, 4);

        // Out of legs after one that stopped where a walk stops on its own, it is done.
        let views = (3..=7).map(|hero| corridor(hero, "")).collect();
        let mut play = self::play(views);
        play.show();
        let reply = play.explore(1, None);
        assert_eq!(reply.code, ExitCode::Done);
    }

    #[test]
    fn searches_that_pass_no_time_are_refused() {
        let room = [" ------- ", " |..@..| ", " ------- "];
        let mut play = play(vec![map("", &room, 2, 4)]);
        let reply = play.rest(5, None);
        assert_eq!(reply.code, ExitCode::Failed, "{}", reply.text);
        assert_eq!(reply.facts.report.unwrap().steps, 3);
    }

    #[test]
    fn an_engraving_underfoot_is_read_again_once_the_turn_advances() {
        // A room with a bright blue engraving at 4,2, the hero beside it or on it.
        let room = |hero: usize, turn: u32, message: &str| {
            let mut row: Vec<char> = " |....| ".chars().collect();
            row[hero] = '@';
            let row: String = row.into_iter().collect();
            let status = format!("Dlvl:3 $:0 HP:12(16) Pw:2(2) AC:6 Xp:2 T:{turn}");
            let rows = screen(message, &[" ------ ", &row, " ------ "], STATUS1, &status);
            let mut grid = crate::testkit::grid(&rows);
            if hero != 4 {
                grid.cells[2][4] = Cell {
                    ch: '`',
                    fg: Colour::Blue,
                    bold: true,
                    rev: false,
                };
            }
            View::parse(&grid, Pos::new(2, hero as u8))
        };
        let first = "Something is written here in the dust.  You read: \"Elbereth\".";
        let second = "Something is written here in the dust.  You read: \"Elbe?eth\".";
        let mut unseen = room(4, 401, "");
        unseen.cond = crate::glyphs::conditions("Blind");
        let mut play = play(vec![unseen]);
        play.memory.ingest(&room(3, 400, ""));
        play.look();
        assert!(
            sent(&play).is_empty(),
            "feeling the floor takes a blind hero's move"
        );
        play.term.views = vec![room(4, 401, ""), room(4, 401, first)];
        let reply = play.look();
        assert_eq!(sent(&play), [":"]);
        assert!(
            reply
                .facts
                .here
                .as_deref()
                .unwrap()
                .ends_with("Something is written here in the dust.; You read: \"Elbereth\"."),
            "{}",
            reply.text
        );
        play.look();
        assert_eq!(sent(&play), [":"]);
        play.term.views = vec![room(4, 402, ""), room(4, 402, second)];
        let reply = play.look();
        assert_eq!(sent(&play), [":", ":"]);
        let here = reply.facts.here.unwrap();
        assert!(
            here.ends_with("You read: \"Elbe?eth\".") && !here.contains("Elbereth"),
            "{here}"
        );
    }

    /// Told squares to keep out of, a walk goes round them, and where it cannot it is refused.
    #[test]
    fn a_walk_keeps_out_of_the_squares_it_is_told_of() {
        let room = || map("", &["", " .......", " ..@....", " ......."], 3, 3);
        let mut told = SquareSet::new();
        told.insert(Pos::new(3, 2));
        let mut p = play(vec![room()]);
        p.go(Pos::new(3, 1), Ground::Dry, None, &told);
        let last = p.last.as_ref().expect("a walk was planned");
        assert!(!last.route.contains(&Pos::new(3, 2)), "{:?}", last.route);
        told.insert(Pos::new(2, 2));
        told.insert(Pos::new(4, 2));
        let mut p = play(vec![room()]);
        let reply = p.go(Pos::new(3, 1), Ground::Dry, None, &told);
        assert_eq!(reply.code, ExitCode::Failed);
        assert!(p.term.sent.is_empty());
    }

    #[test]
    fn go_reports_a_refused_step_and_routes_around_it() {
        let at = |hero: (usize, usize), turn: u32, message: &str| {
            let mut rows: Vec<Vec<char>> = [" |....| ", " |..>.| "]
                .iter()
                .map(|row| row.chars().collect())
                .collect();
            rows[hero.0 - 2][hero.1] = '@';
            let rows: Vec<String> = rows
                .into_iter()
                .map(|row| row.into_iter().collect())
                .collect();
            at_turn(
                message,
                &[" ------ ", &rows[0], &rows[1], " ------ "],
                hero.0 as u8,
                hero.1 as u8,
                turn,
            )
        };
        let refused = || at((2, 3), 400, "You cannot get through.");
        // The look underfoot after the first walk, on a square never seen under the hero, answers with the
        // same screen.
        let mut play = play(vec![
            at((2, 3), 400, ""),
            refused(),
            refused(),
            at((3, 3), 401, ""),
            at((3, 4), 402, ""),
        ]);
        play.show();
        let reply = play.go(Pos::new(3, 4), Ground::Dry, None, &SquareSet::new());
        assert!(reply.facts.report.is_some_and(|report| report.refused));
        assert_eq!(reply.code, ExitCode::Short);
        let reply = play.go(Pos::new(3, 4), Ground::Dry, None, &SquareSet::new());
        assert_eq!(sent(&play), ["mn", ":", "mj", "ml"]);
        assert_eq!(reply.code, ExitCode::Done);
    }

    #[test]
    fn a_walk_stops_on_a_message() {
        let at = |col: usize, turn: u32, message: &str| {
            let mut row: Vec<char> = " |....>| ".chars().collect();
            row[col] = '@';
            let row: String = row.into_iter().collect();
            at_turn(
                message,
                &[" ------- ", &row, " ------- "],
                2,
                col as u8,
                turn,
            )
        };
        let mut play = play(vec![
            at(2, 400, ""),
            at(3, 401, ""),
            at(4, 402, "You hear a door open."),
        ]);
        play.show();
        let reply = play.go(Pos::new(2, 6), Ground::Dry, None, &SquareSet::new());
        assert_eq!(sent(&play), ["ml", "ml"]);
        assert_eq!(reply.code, ExitCode::Short);
        assert_eq!(
            play.last.as_ref().and_then(|last| last.target),
            Some(Pos::new(2, 6))
        );
        assert_eq!(reply.facts.msgs, ["You hear a door open."]);
        let report = reply.facts.report.unwrap();
        assert_eq!((report.done, report.steps), (false, 2));
        for target in [Pos::new(2, 4), Pos::new(9, 9)] {
            let reply = play.go(target, Ground::Dry, None, &SquareSet::new());
            assert_eq!(reply.code, ExitCode::Failed, "{target}");
        }
        assert_eq!(play.term.sent.len(), 2);
    }

    #[test]
    fn look_names_monsters_and_underfoot_once() {
        let mut views = vec![start().view()];
        views.extend(farlook("tame little dog"));
        views.extend(farlook("jackal"));
        views.push(stairs());
        let mut play = play(views);
        let reply = play.look();
        assert_eq!(reply.code, ExitCode::Done);
        assert_eq!(sent(&play), [";", "@k.", ";", "@llll.", ":"]);
        assert_eq!(
            reply.facts.monsters[0].name.as_deref(),
            Some("tame little dog")
        );
        play.look();
        assert_eq!(play.term.sent.len(), 5);
    }
}
