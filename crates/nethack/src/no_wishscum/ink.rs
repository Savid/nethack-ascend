//! What a hero writes with a magic marker, on the scrolls that the moats and Medusa's sea washed blank: most that come to the Castle's wand
//! hold four or more. Its ink does for some five scrolls of charging, where a wish for those gives three.

use super::live::shifted;
use super::scribe::frees;
use crate::copies::{Tried, Verdict};
use crate::data::{Kind, Species};
use crate::moves::pick_up;
use crate::play::{Game, Halt};
use crate::state::{Bless, Form, Item, State};
use crate::text::Conditions;

/// What a scroll that it writes takes at the most (`write.c` `cost`).
pub fn costs(kind: Kind) -> u8 {
    match kind {
        Kind::SCR_MAGIC_MAPPING | Kind::SCR_GOLD_DETECTION | Kind::SCR_FIRE => 8,
        Kind::SCR_CONFUSE_MONSTER => 12,
        Kind::SCR_CHARGING | Kind::SCR_REMOVE_CURSE | Kind::SCR_ENCHANT_ARMOR => 16,
        Kind::SCR_TELEPORTATION | Kind::SCR_TAMING => 20,
        _ => 30,
    }
}

/// Whether a scroll does its work with a curse on it, as all have that a cursed marker writes.
fn serves(kind: Kind) -> bool {
    !matches!(
        kind,
        Kind::SCR_GENOCIDE
            | Kind::SCR_CHARGING
            | Kind::SCR_TAMING
            | Kind::SCR_REMOVE_CURSE
            | Kind::SCR_CONFUSE_MONSTER
            | Kind::SCR_ENCHANT_ARMOR
    )
}

impl State {
    /// The scrolls it holds that are blank, and it can get at.
    pub fn blanks(&self) -> u32 {
        self.pack.items.iter().filter(|i| i.blank()).map(|i| i.count).sum()
    }

    /// Whether its marker may do for a scroll of a kind, had it one to write on.
    pub fn inks(&self, kind: Kind) -> bool {
        let inked = self.found.dry.is_none_or(|dry| costs(kind) < dry) && !self.found.unwritten.contains(&kind);
        let pen = self.pack.find(|i| i.kind == Kind::MAGIC_MARKER);
        inked && pen.is_some_and(|pen| !pen.cursed() || serves(kind))
    }

    /// The marker and the scroll it can write one of a kind with, the `nth` of those that are not known to be cursed.
    fn pen(&self, kind: Kind, nth: usize) -> Option<(char, char)> {
        let s = self;
        let hands = s.hero.form.is_none_or(Form::hands) && !s.view.engulfed && s.view.prompt.is_none();
        let sees = !s.hero.is(Conditions::BLIND);
        let pen = s.pack.find(|i| i.kind == Kind::MAGIC_MARKER)?.letter?;
        let blanks = s.pack.items.iter().filter(|i| i.blank());
        let (cursed, sound): (Vec<&Item>, Vec<&Item>) = blanks.partition(|i| i.cursed());
        // One of remove curse on cursed paper alone would free nothing, and one of enchant armor takes points away.
        let papers = if sound.is_empty() && ![Kind::SCR_REMOVE_CURSE, Kind::SCR_ENCHANT_ARMOR].contains(&kind) {
            cursed
        } else {
            sound
        };
        let paper = papers.get(nth % papers.len().max(1))?;
        (hands && sees && s.inks(kind)).then_some((pen, paper.letter?))
    }

    pub fn writes(&self, kind: Kind) -> bool {
        self.pen(kind, 0).is_some()
    }
}

impl Item {
    pub fn blank(&self) -> bool {
        self.kind == Kind::SCR_BLANK_PAPER && !self.name.contains("unpaid")
    }
}

/// How many copies write a scroll, and how many times over. One that nobody has read is written 1 time in 15 (`write.c`).
const COPIES: usize = 64;
const SETS: usize = 2;

/// Writes a scroll of a kind, in copies first. Says whether it did.
pub async fn write(g: &mut Game, kind: Kind) -> Result<bool, Halt> {
    if !g.state.writes(kind) {
        return Ok(false);
    }
    if g.copy {
        return Ok(scribe(g, kind, 0).await?.is_some());
    }
    // On cursed paper it frees nothing, and nothing tells which paper that is: each copy reads what it wrote, each on another one. A Samurai
    // freed his Bell with four cursed ones, took it for sound and rang it on the square until it was empty.
    let reads = [Kind::SCR_REMOVE_CURSE, Kind::SCR_ENCHANT_ARMOR].contains(&kind);
    let (mut said, mut cursed) = (Vec::new(), Vec::new());
    let mut best = None;
    for n in (0..SETS).map(|n| n * COPIES) {
        let set = g.copies_from(n, COPIES, "a scroll", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                let written = scribe(c, kind, if reads { i } else { 0 }).await?;
                let steps = c.log().len();
                let bad = match written.filter(|_| reads) {
                    Some(l) if kind == Kind::SCR_ENCHANT_ARMOR => {
                        c.keys(format!("r{l}")).await?;
                        c.state.view.messages.iter().any(|m| m.contains(" black for a "))
                    }
                    Some(l) => frees(c, l).await? == Some(false),
                    None => false,
                };
                Ok((written, steps, bad))
            })
        });
        let judge = |t: &Tried<(Option<char>, usize, bool)>| match t.out {
            Ok((Some(_), _, true)) => {
                cursed.push(t.index);
                Verdict::Never
            }
            Ok((Some(_), ..)) if !t.died() => Verdict::Take,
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
    let Some(Tried {
        out: Ok((letter, steps, _)),
        log,
        index,
        ..
    }) = best
    else {
        if !stained(g, kind, None, &cursed) {
            unwritten(g, kind, &said);
        }
        return Ok(false);
    };
    g.replay(log[..steps].to_vec()).await?;
    learn(g, letter, kind);
    tracing::info!(%kind, copy = index, blanks = g.state.blanks(), said = ?g.state.view.messages, "wrote a scroll");
    Ok(true)
}

/// Notes why no copy wrote a scroll of a kind.
fn unwritten(g: &mut Game, kind: Kind, said: &[String]) {
    // With bad Luck one that nobody has read is written 1 time in 570, whatever the ink.
    if said.iter().any(|m| m.contains("dry") || m.contains("dries out")) {
        g.state.found.dry = Some(costs(kind));
    } else if said.iter().any(|m| m.contains("know how to write")) {
        g.state.found.unwritten.push(kind);
    }
    tracing::info!(%kind, ?said, "no copy wrote the scroll");
}

/// Reads the minotaurs out of the world, by a scroll of genocide that it holds or writes: they ended one line in three between the Castle
/// and Vlad. A blessed one takes the giants with them. A cursed one sends some in, and so does what is written on cursed paper: a Knight read
/// 567 such and died of them 767 times. So copies read first, each what it wrote on another paper. A scroll that it holds once the minotaurs are
/// gone ends others ([`Hero::dooms`](crate::state::Hero::dooms)): one hero in five carried such a one unread. Says whether it read.
pub async fn purge(g: &mut Game) -> Result<bool, Halt> {
    const KIND: Kind = Kind::SCR_GENOCIDE;
    let had = g.state.hero.genocided.len();
    let gone = |s: &State| s.hero.genocided.len() > had;
    let astray = g.state.hero.is(Conditions(Conditions::ASTRAY.0 | Conditions::BLIND.0));
    if g.copy || g.state.hero.dooms().is_none() || g.state.view.prompt.is_some() || astray {
        return Ok(false);
    }
    let held = g
        .state
        .pack
        .find(|i| i.kind == KIND && !i.cursed())
        .and_then(|i| i.letter);
    // With the Candelabrum it leaps past the mazes, and that takes the ink. On cursed paper alone it would send in more.
    let raging = !g.state.hero.genocided.contains(&Species::MINOTAUR);
    let writes = raging && !g.state.pack.relics().candelabrum && g.state.writes(KIND);
    if held.is_none() && !(writes && g.state.pack.items.iter().any(|i| i.blank() && !i.cursed())) {
        return Ok(false);
    }
    let (mut said, mut cursed) = (Vec::new(), Vec::new());
    let mut best = None;
    let (sets, count) = if held.is_some() { (1, 4) } else { (SETS, COPIES) };
    for n in (0..sets).map(|n| n * count) {
        let set = g.copies_from(n, count, "a scroll", move |i, c| {
            Box::pin(async move {
                c.copy = true;
                shifted(c, i).await?;
                let written = if held.is_none() {
                    scribe(c, KIND, i).await?
                } else {
                    held
                };
                if let Some(l) = written {
                    wipe(c, l).await?;
                }
                Ok(written.is_some())
            })
        });
        let judge = |t: &Tried<bool>| match t.out {
            Ok(true) if !t.died() && gone(&t.state) => Verdict::Take,
            Ok(true) if t.state.view.messages.iter().any(|m| m.contains("Sent in")) => {
                cursed.push(t.index);
                Verdict::Never
            }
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
    if let Some(best) = best {
        g.replay(best.log).await?;
        tracing::info!(said = ?g.state.view.messages, gone = ?g.state.hero.genocided, "read a scroll of genocide");
        return Ok(true);
    }
    if !stained(g, KIND, held, &cursed) && held.is_none() {
        unwritten(g, KIND, &said);
    }
    Ok(false)
}

/// Notes what is cursed where the scrolls that copies wrote were: the paper, or the marker. `held` is one that it had already. Says whether any is.
fn stained(g: &mut Game, kind: Kind, held: Option<char>, copies: &[usize]) -> bool {
    let paper = |i: &usize| held.or_else(|| g.state.pen(kind, *i).map(|(_, paper)| paper));
    let mut bad: Vec<char> = copies.iter().filter_map(paper).collect();
    bad.sort_unstable();
    bad.dedup();
    // It is not each of several papers that is cursed, but what wrote on them.
    let pen = bad.len() > 1;
    tracing::info!(%kind, ?bad, pen, "no copy had a scroll without a curse");
    g.state.pack.learn(|i| {
        let is = if pen {
            i.kind == Kind::MAGIC_MARKER
        } else {
            i.letter.is_some_and(|l| bad.contains(&l))
        };
        if is {
            i.bless = Bless::Cursed;
        }
    });
    !bad.is_empty()
}

/// Reads a scroll of genocide.
pub async fn wipe(c: &mut Game, scroll: char) -> Result<(), Halt> {
    let Some((class, kind)) = c.state.hero.dooms() else {
        return Ok(());
    };
    c.keys(format!("r{scroll}")).await?;
    if !c.answer("class of monsters", format!(r"{class}\r")).await? {
        c.answer("type of monster", format!(r"{kind}\r")).await?;
    }
    if c.state.view.prompt.is_some() {
        c.keys(r"\e").await?;
    }
    Ok(())
}

/// The letter of a scroll, once it is written on the `nth` paper.
pub async fn scribe(c: &mut Game, kind: Kind, nth: usize) -> Result<Option<char>, Halt> {
    let Some((pen, paper)) = c.state.pen(kind, nth) else {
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
    // Hands that fumble let it fall where the hero stands (`invent.c` `hold_another_object`): a Wizard's copies wrote him 60 maps a set, and read none.
    if let Some(name) = c.state.view.messages.iter().find_map(|m| slipped(m).map(str::to_owned))
        && c.state.view.prompt.is_none()
    {
        pick_up(c, &[&name]).await?;
    }
    let letter = c.state.pack.items.iter().find(new).and_then(|i| i.letter);
    learn(c, letter, kind);
    Ok(letter)
}

/// What slipped from its hand as it came into it, as the game tells it.
pub fn slipped(said: &str) -> Option<&str> {
    let (_, rest) = said.split_once("Oops!  The ")?;
    Some(rest.split_once(" slips out of your grasp")?.0)
}

/// It knows what it wrote, whatever the look of it.
fn learn(g: &mut Game, letter: Option<char>, kind: Kind) {
    let cursed = g
        .state
        .pack
        .find(|i| i.kind == Kind::MAGIC_MARKER)
        .is_some_and(Item::cursed);
    g.state.pack.learn(|i| {
        if letter.is_some() && i.letter == letter {
            i.kind = kind;
            if cursed {
                i.bless = Bless::Cursed;
            }
        }
    });
}
