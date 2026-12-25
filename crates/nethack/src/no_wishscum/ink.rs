//! What a hero writes with a magic marker, on the scrolls that the moats and Medusa's sea washed blank: most that come to the Castle's wand
//! hold four or more. Its ink does for some five scrolls of charging, where a wish for those gives three.

use super::live::shifted;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Species};
use crate::play::{Game, Halt};
use crate::state::{Form, Item, State};
use crate::text::Conditions;

/// What a scroll that it writes takes at the most (`write.c` `cost`).
pub fn costs(kind: Kind) -> u8 {
    match kind {
        Kind::SCR_MAGIC_MAPPING | Kind::SCR_GOLD_DETECTION | Kind::SCR_FIRE => 8,
        Kind::SCR_CONFUSE_MONSTER => 12,
        Kind::SCR_CHARGING | Kind::SCR_REMOVE_CURSE => 16,
        Kind::SCR_TELEPORTATION | Kind::SCR_TAMING => 20,
        _ => 30,
    }
}

impl State {
    /// The scrolls it holds that are blank, and it can get at.
    pub fn blanks(&self) -> u32 {
        self.pack.items.iter().filter(|i| i.blank()).map(|i| i.count).sum()
    }

    /// The marker and the scroll it can write one of a kind with.
    fn pen(&self, kind: Kind) -> Option<(char, char)> {
        let s = self;
        let hands = s.hero.form.is_none_or(Form::hands) && !s.view.engulfed && s.view.prompt.is_none();
        let sees = !s.hero.is(Conditions(Conditions::ASTRAY.0 | Conditions::BLIND.0));
        let inked = s.found.dry.is_none_or(|dry| costs(kind) < dry) && !s.found.unwritten.contains(&kind);
        let pen = s.pack.find(|i| i.kind == Kind::MAGIC_MARKER)?.letter?;
        let paper = s.pack.items.iter().filter(|i| i.blank()).min_by_key(|i| i.cursed())?;
        (hands && sees && inked).then_some((pen, paper.letter?))
    }

    pub fn writes(&self, kind: Kind) -> bool {
        self.pen(kind).is_some()
    }
}

impl Item {
    fn blank(&self) -> bool {
        self.kind == Kind::SCR_BLANK_PAPER && !self.name.contains("unpaid")
    }
}

/// Writes a scroll of a kind. One that nobody has read is written 1 time in 15 (`write.c`), so copies try first. Says whether it did.
pub async fn write(g: &mut Game, kind: Kind) -> Result<bool, Halt> {
    const COPIES: usize = 64;
    const SETS: usize = 2;
    if !g.state.writes(kind) {
        return Ok(false);
    }
    if g.copy {
        return Ok(scribe(g, kind).await?.is_some());
    }
    let mut said = Vec::new();
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let set = g.copies_from(n, COPIES, "a scroll", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                scribe(c, kind).await
            })
        });
        let judge = |t: &Tried<Option<char>>| match t.out {
            Ok(Some(_)) if !t.died() => Verdict::Take,
            _ => {
                said.clone_from(&t.state.view.messages);
                Verdict::Never
            }
        };
        best = set.best(judge).await;
        if best.is_some() {
            break;
        }
    }
    let Some(best) = best else {
        // With bad Luck one that nobody has read is written 1 time in 570, whatever the ink.
        if said.iter().any(|m| m.contains("dry") || m.contains("dries out")) {
            g.state.found.dry = Some(costs(kind));
        } else if said.iter().any(|m| m.contains("know how to write")) {
            g.state.found.unwritten.push(kind);
        }
        tracing::info!(%kind, ?said, "no copy wrote the scroll");
        return Ok(false);
    };
    let letter = best.out.ok().flatten();
    g.replay(best.log).await?;
    learn(g, letter, kind);
    tracing::info!(%kind, copy = best.index, blanks = g.state.blanks(), said = ?g.state.view.messages, "wrote a scroll");
    Ok(true)
}

/// Reads the minotaurs out of the world, by a scroll of genocide that it holds or writes: they ended one line in three between the Castle
/// and Vlad. A blessed one takes the giants with them. Says whether it read.
pub async fn purge(g: &mut Game) -> Result<bool, Halt> {
    let scroll = |s: &State| {
        s.pack
            .find(|i| i.kind == Kind::SCR_GENOCIDE && !i.cursed())
            .and_then(|i| i.letter)
    };
    // With the Candelabrum it leaps past the mazes, and that takes the ink.
    let leaps = g.state.pack.relics().candelabrum;
    if leaps || g.copy || g.state.hero.genocided.contains(&Species::MINOTAUR) || g.state.view.prompt.is_some() {
        return Ok(false);
    }
    if scroll(&g.state).is_none() {
        write(g, Kind::SCR_GENOCIDE).await?;
    }
    let Some(l) = scroll(&g.state).filter(|_| !g.state.hero.is(Conditions(Conditions::ASTRAY.0 | Conditions::BLIND.0)))
    else {
        return Ok(false);
    };
    g.keys(format!("r{l}")).await?;
    if !g.answer("class of monsters", r"H\r").await? {
        g.answer("type of monster", r"minotaur\r").await?;
    }
    if g.state.view.prompt.is_some() {
        g.keys(r"\e").await?;
    }
    tracing::info!(said = ?g.state.view.messages, gone = ?g.state.hero.genocided, "read a scroll of genocide");
    Ok(true)
}

/// Its letter, once it is written.
async fn scribe(c: &mut Game, kind: Kind) -> Result<Option<char>, Halt> {
    let Some((pen, paper)) = c.state.pen(kind) else {
        return Ok(None);
    };
    let had: Vec<(u32, u32)> = c.state.pack.items.iter().map(|i| (i.id, i.count)).collect();
    let word = kind.to_string();
    let word = word.trim_start_matches("scroll of ");
    // All in one, the guard takes the paper's letter for a command.
    c.keys(format!("a{pen}")).await?;
    c.answer("want to write on", paper).await?;
    c.answer("do you want to write", format!(r"{word}\r")).await?;
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    let came = |i: &&Item| i.kind != Kind::SCR_BLANK_PAPER && !had.contains(&(i.id, i.count));
    let new = |i: &&Item| i.kind.class() == kind.class() && came(i);
    let letter = c.state.pack.items.iter().find(new).and_then(|i| i.letter);
    learn(c, letter, kind);
    Ok(letter)
}

/// It knows what it wrote, whatever the look of it.
fn learn(g: &mut Game, letter: Option<char>, kind: Kind) {
    g.state.pack.learn(|i| {
        if letter.is_some() && i.letter == letter {
            i.kind = kind;
        }
    });
}
