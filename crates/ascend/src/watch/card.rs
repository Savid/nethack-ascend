//! What is left on the terminal when all is over: who won and how, in 80 columns, and fit to be pasted as text.

use nethack::ruleset::Leg;

use super::canvas::{Area, Canvas};
use super::ink::{DEAD, FAINT, GAME, GROUND, SOFT, TEXT};
use super::parts::{count, route};
use super::story::Story;
use super::words::{how, plain};

const W: usize = 80;
/// Where what each line tells begins.
const TELLS: usize = 16;

/// The card of a win, in no more than so many rows.
pub fn won(story: &Story, h: usize) -> Canvas {
    let took = story.time();
    let names = |name: &'static str, lines: Vec<String>| {
        let line = move |(i, line)| (if i == 0 { name } else { "" }, line);
        lines.into_iter().enumerate().map(line)
    };
    let mut lines: Vec<(&str, String)> = names("the time", packed(legs(story))).collect();
    let turns = format!("{} turns of NetHack", count(story.game.turn as usize));
    if story.hero.rules.copies {
        lines.push((
            "the play",
            format!("{turns}, and {} in the copies", count(story.turns as usize)),
        ));
        let [made, died, kept] = [story.made, story.died, story.kept].map(count);
        lines.push((
            "the copies",
            format!("{made} made, {died} died, {kept} kept as the game"),
        ));
        lines.push(("killed them", killers(story)));
    } else {
        lines.push(("the play", turns));
    }
    let close = story.lowest.map_or(String::new(), |(hp, most, depth, level)| {
        format!("{hp} of {most} health left, at {}", story.place(depth, level).full)
    });
    lines.push(("closest call", close));
    let worn = story.worn.iter().map(|(thing, _)| plain(&thing.name));
    lines.extend(names("wearing", packed(worn)));
    lines.truncate(h.saturating_sub(11));
    let mut c = Canvas::new(W, 11 + lines.len(), TEXT, GROUND);
    let (x, w) = (2, W - 4);
    c.frame(0, 0, W, c.h, GAME.toward(GROUND, 0.45));
    let at = c.bold(x, 0, " ★ WON ", GAME);
    c.bold(at, 0, &format!("in {took:.1} seconds "), TEXT);
    // How long it took stands above.
    c.bold(
        x,
        1,
        &format!("A {} carried the Amulet to the gods.", story.hero.is),
        TEXT,
    );
    route(&mut c, Area::new(x, 2, w, 8), story);

    for (y, (name, text)) in (10..).zip(lines) {
        c.text(x, y, name, FAINT);
        c.text(TELLS, y, &text.chars().take(W - TELLS - 2).collect::<String>(), TEXT);
    }
    c
}

/// The card of a run that did not win.
pub fn lost(story: &Story) -> Canvas {
    let legs = story.legs();
    let done = (0..legs.len()).filter(|i| story.ended(*i).is_some()).count();
    let next = legs.get(story.leg()).map_or("the end", |leg| leg.name);
    let turns = count(story.game.turn as usize);
    let mut lines = vec![
        format!("{}, {turns} turns, down to {}", story.hero.is, story.deepest().full),
        format!("{done} of {} steps finished. The next was {next}", legs.len()),
    ];
    if let Some(how) = &story.fell {
        lines.insert(1, how.clone());
    }
    if story.hero.rules.copies {
        lines.push(format!("{} copies made, {} died", count(story.made), count(story.died)));
    } else {
        lines.push(how(story));
    }
    let cause = story.causes.iter().max_by_key(|(_, n)| *n);
    if let Some((cause, n)) = cause.filter(|(_, n)| 2 * *n > story.died) {
        let what = if story.died == 1 { "it was" } else { "most of them were" };
        lines.push(format!("{what} killed by {cause} ({n})"));
    }
    let mut c = Canvas::new(W, lines.len() + 2, TEXT, GROUND);
    c.frame(0, 0, W, lines.len() + 2, DEAD.toward(GROUND, 0.45));
    let what = if story.fell.is_some() { " DIED " } else { " NOT WON " };
    let at = c.bold(2, 0, what, DEAD);
    c.text(at, 0, &format!("in {:.1} seconds ", story.time()), SOFT);
    for (y, line) in (1..).zip(lines) {
        c.text(2, y, &line.chars().take(W - 4).collect::<String>(), TEXT);
    }
    c
}

/// How long each leg took.
fn legs(story: &Story) -> impl Iterator<Item = String> {
    let took = |(i, leg): (usize, &Leg)| Some(format!("{} {:.1} s", leg.name.to_lowercase(), story.took(i)?));
    story.legs().iter().enumerate().filter_map(took)
}

/// What killed the most copies, and how many of them died of other things.
fn killers(story: &Story) -> String {
    let mut causes = story.causes.clone();
    causes.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let (mut line, mut told) = (String::new(), 0);
    for (what, n) in causes {
        let next = format!("{}{what} ({n})", if told > 0 { ", " } else { "" });
        if line.chars().count() + next.chars().count() + ", and 9,999 others".len() > W - TELLS - 2 {
            break;
        }
        line += &next;
        told += n;
    }
    match story.died.saturating_sub(told) {
        0 if told == 0 => "nothing".to_owned(),
        0 => line,
        left if told == 0 => format!("many things ({})", count(left)),
        1 => format!("{line}, and 1 other"),
        left => format!("{line}, and {} others", count(left)),
    }
}

/// All of them in lines that fit beside a name.
fn packed(all: impl Iterator<Item = String>) -> Vec<String> {
    let mut lines = vec![String::new()];
    for one in all {
        let Some(line) = lines.last_mut() else { break };
        if line.is_empty() {
            line.push_str(&one);
        } else if line.chars().count() + one.chars().count() + 2 > W - TELLS - 3 {
            line.push(',');
            lines.push(one);
        } else {
            line.push_str(", ");
            line.push_str(&one);
        }
    }
    lines
}
