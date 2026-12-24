//! What is left on the terminal when all is over: who won and how, in 80 columns, and fit to be pasted as text.

use super::canvas::{Area, Canvas};
use super::ink::{DEAD, FAINT, GAME, GROUND, SOFT, TEXT};
use super::parts::{count, route};
use super::story::Story;
use super::words::{ROUTE, level, plain};

const W: usize = 80;
/// Where what each line tells begins.
const TELLS: usize = 16;

/// The card of a win, in no more than so many rows.
pub fn won(story: &Story, h: usize) -> Canvas {
    let took = story.won.unwrap_or(story.now);
    let mut gear = gear(story);
    gear.truncate(h.saturating_sub(16).max(1));
    let mut c = Canvas::new(W, 16 + gear.len(), TEXT, GROUND);
    let (x, w) = (2, W - 4);
    c.frame(0, 0, W, c.h, GAME.toward(GROUND, 0.45));
    let at = c.bold(x, 0, " ★ WON ", GAME);
    c.bold(at, 0, &format!("in {took:.1} seconds "), TEXT);
    let god = story
        .hero
        .god
        .as_ref()
        .map(|god| format!(", for {god}"))
        .unwrap_or_default();
    c.bold(x, 1, &format!("{}{god}", story.hero.is), TEXT);
    route(&mut c, Area::new(x, 2, w, 8), story);

    let mut lines: Vec<(&str, String)> = vec![("the time", legs(story, took))];
    lines.push((
        "the play",
        format!(
            "{} turns of NetHack, and {} in the copies",
            count(story.game.turn as usize),
            count(story.turns as usize)
        ),
    ));
    lines.push((
        "the copies",
        format!(
            "{} made, {} died, {} kept as the game",
            count(story.made),
            count(story.died),
            count(story.kept)
        ),
    ));
    lines.push(("killed them", killers(story)));
    let close = story.lowest.map_or(String::new(), |(hp, most, depth)| {
        format!(
            "{hp} of {most} health left, {} {}",
            if (-3..1).contains(&depth) { "in" } else { "on" },
            level(depth)
        )
    });
    lines.push(("closest call", close));
    lines.extend(
        gear.into_iter()
            .enumerate()
            .map(|(i, line)| (if i == 0 { "wearing" } else { "" }, line)),
    );
    for (y, (name, text)) in (10..).zip(lines) {
        c.text(x, y, name, FAINT);
        c.text(TELLS, y, &text.chars().take(W - TELLS - 2).collect::<String>(), TEXT);
    }
    c
}

/// The card of a run that did not win.
pub fn lost(story: &Story) -> Canvas {
    let mut c = Canvas::new(W, 6, TEXT, GROUND);
    c.frame(0, 0, W, 6, DEAD.toward(GROUND, 0.45));
    let at = c.bold(2, 0, " NOT WON ", DEAD);
    c.text(at, 0, &format!("in {:.1} seconds ", story.now), SOFT);
    let next = story
        .next()
        .and_then(|next| ROUTE.iter().find(|(goal, _)| *goal == next));
    let next = next.map_or("the end", |(_, name)| name);
    let deepest = story.trail.iter().map(|(_, d)| *d).max().unwrap_or(1);
    let (reached, all) = (story.reached.len(), ROUTE.len());
    c.text(
        2,
        1,
        &format!("{reached} of {all} stages done, down to level {deepest}. Next on the list: {next}"),
        TEXT,
    );
    c.text(
        2,
        2,
        &format!("{} copies made, {} died", count(story.made), count(story.died)),
        TEXT,
    );
    if let Some((cause, n)) = story.causes.iter().max_by_key(|(_, n)| *n) {
        let what = if story.died == 1 { "it was" } else { "most of them were" };
        c.text(2, 3, &format!("{what} killed by {cause} ({n})"), TEXT);
    }
    c.text(2, 4, "No two runs go the same way: call it again for another.", SOFT);
    c
}

/// How long each leg took.
fn legs(story: &Story, took: f64) -> String {
    let ends = [
        ("gear", story.when("gear")),
        ("three keys", story.when("book")),
        ("Amulet", story.when("amulet")),
        ("way up", Some(took)),
    ];
    let (mut last, mut told) = (0.0, Vec::new());
    for (name, end) in ends {
        let Some(end) = end else { continue };
        told.push(format!("{name} {:.1} s", (end - last).max(0.0)));
        last = end;
    }
    told.join(", ")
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

/// What was worn at the end, in lines that fit beside their name.
fn gear(story: &Story) -> Vec<String> {
    let mut lines = vec![String::new()];
    for (thing, _) in &story.worn {
        let name = plain(&thing.name);
        let Some(line) = lines.last_mut() else { break };
        if line.is_empty() {
            line.push_str(&name);
        } else if line.chars().count() + name.chars().count() + 2 > W - TELLS - 3 {
            line.push(',');
            lines.push(name);
        } else {
            line.push_str(", ");
            line.push_str(&name);
        }
    }
    lines
}
