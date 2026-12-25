//! What is left on the terminal when all is over, won or not. It is the same in all themes, and depends on what shows it.

mod poster;
mod splits;

use super::canvas::{Canvas, Colours, Shades};
use super::ink::{GROUND, TEXT};
use super::parts::count;
use super::story::Story;
use super::words::never;

/// How wide both pictures are.
const W: usize = 80;
/// The rows that are for what follows: NetHack's own log and the shell.
const FOLLOW: usize = 3;

/// The last page of a run that is over, for a terminal of so many columns and rows, or for none.
pub fn page(story: &Story, shades: Shades, terminal: Option<(usize, usize)>) -> Canvas {
    let Some((w, h)) = terminal else {
        return words(story, W);
    };
    let fits = |page: &Canvas| w >= W && page.h + FOLLOW <= h;
    // It is nothing without its colours and its blocks.
    let poster = shades.unicode && matches!(shades.colours, Colours::Many | Colours::All);
    let poster = poster.then(|| poster::page(story)).flatten().filter(fits);
    poster
        .or_else(|| Some(splits::page(story, shades)).filter(fits))
        .unwrap_or_else(|| words(story, w.clamp(1, W)))
}

/// The same in no more than words, as wide as there is room.
fn words(story: &Story, w: usize) -> Canvas {
    let (won, rules) = (story.won.is_some(), story.hero.rules);
    let how = match (won, &story.fell) {
        (true, _) => "won",
        (_, Some(_)) => "lost",
        _ => "not won",
    };
    let who = who(story);
    let who = format!("{} {who}", if who.starts_with(['e', 'o']) { "An" } else { "A" });
    let way = format!("{} down", several(deepest(story), "level"));
    let what = match &story.fell {
        _ if won => format!("{who} went {way} and back up. Few players ever win."),
        Some(how) if !how.is_empty() => format!("{who} got {way}: {how}."),
        _ => format!("{who} got {way}."),
    };
    let texts = [
        Some(format!("NetHack, {how} in {:.1} seconds", story.time())),
        Some(what),
        never(story, usize::MAX).map(|never| never + "."),
        Some(format!("Rules: {} ({})", rules.name, rules.means)),
    ];
    let lines: Vec<String> = texts.iter().flatten().flat_map(|text| wrapped(text, w)).collect();
    let mut c = Canvas::new(w, lines.len(), TEXT, GROUND);
    for (y, line) in lines.iter().enumerate() {
        c.text(0, y, line, TEXT);
    }
    c
}

/// Of who the hero is, the race and the role: the rest says nothing to somebody who never played.
fn who(story: &Story) -> String {
    let is: Vec<&str> = story.hero.is.split(' ').collect();
    is[is.len().saturating_sub(2)..].join(" ")
}

/// How many levels down the hero came.
fn deepest(story: &Story) -> usize {
    let depths = story
        .trail
        .iter()
        .map(|(_, depth)| usize::try_from(*depth).unwrap_or(0));
    depths.max().unwrap_or(1)
}

fn several(n: usize, what: &str) -> String {
    format!("{} {what}{}", count(n), if n == 1 { "" } else { "s" })
}

/// A text in lines of no more than `w`.
fn wrapped(text: &str, w: usize) -> Vec<String> {
    let mut lines = vec![String::new()];
    for word in text.split(' ') {
        let Some(line) = lines.last_mut() else { break };
        if line.is_empty() {
            line.push_str(word);
        } else if line.chars().count() + 1 + word.chars().count() <= w {
            line.push(' ');
            line.push_str(word);
        } else {
            lines.push(word.to_owned());
        }
    }
    lines
}
