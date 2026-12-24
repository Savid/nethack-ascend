//! Which fork may take its line's seat. Each rule here was paid for by a race.

use nethack::rules::{Beside, End, Line, Progress, Stage};

/// How a fork whose play is over stands beside its line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Above it: it takes the seat.
    Above,
    /// Level with it, and only the line's hero is in danger.
    Rescue,
    No(String),
}

pub fn won<S>(line: &Line<S>) -> bool {
    matches!(line.end, Some(End::Won(_)))
}

/// Why the fork's place in the game counts against it: the turns its line played since would be thrown away. A goal its line
/// has not reached buys them back.
///
/// One race adopted eleven forks in thirteen minutes, six of them behind their line, 785 turns in all.
fn behind(line: &Progress, fork: &Progress, gained: bool) -> Option<String> {
    let ahead = !gained && fork.rank.first() <= line.rank.first() && line.turn > 0;
    match line.turn - fork.turn {
        _ if !ahead => None,
        _ if fork.turn == 0 => Some(format!(
            "no call has read its turn, so it may stand behind its line (T{})",
            line.turn
        )),
        turns if turns > 0 => Some(format!("it stands {turns} turns behind its line (T{})", line.turn)),
        _ => None,
    }
}

fn in_danger(line: &Progress, fork: &Progress) -> bool {
    !line.safe && fork.safe
}

/// Whether the fork's hero keeps it from the seat: it is in danger, and its line's is the safer.
fn held_back(line: &Progress, fork: &Progress, gained: bool) -> bool {
    let share = |p: &Progress| f64::from(p.hp) / f64::from(p.hp_max.max(1));
    !fork.safe && !gained && fork.rank.first() <= line.rank.first() && (line.safe || share(line) > share(fork))
}

pub fn judge(line: &Progress, fork: &Progress, beside: &Beside) -> Verdict {
    let danger = in_danger(line, fork);
    let behind = behind(line, fork, beside.gained);
    let why = if let Some(lost) = &beside.trades {
        lost.clone()
    } else if fork.rank == line.rank && danger && behind.is_none() {
        return Verdict::Rescue;
    } else if fork.rank <= line.rank {
        "it stood no higher than its player's game".into()
    } else if held_back(line, fork, beside.gained) {
        format!(
            "its hero was not safe to take over (HP {} of {}; its line's {} of {})",
            fork.hp, fork.hp_max, line.hp, line.hp_max
        )
    } else if let Some(turns) = behind {
        turns
    } else {
        return Verdict::Above;
    };
    Verdict::No(format!("not adopted: {why}"))
}

/// Whether the line's best fork waits for one still playing: one that stands as high, or for a rescue higher.
pub fn waits(best: &Progress, rescue: bool, playing: Option<&Progress>) -> bool {
    playing.is_some_and(|p| {
        if rescue {
            p.rank > best.rank
        } else {
            p.rank.is_empty() || p.rank >= best.rank
        }
    })
}

/// Whether the fork may inherit the seat of a line that ended.
pub fn inherits<S>(line: &Line<S>, fork: &Line<S>, beside: &Beside) -> bool {
    let died = matches!(line.end, Some(End::Died(_)));
    fork.stage != Stage::Ended
        && fork.progress.safe
        && beside.trades.is_none()
        // A dead line's play is gone either way.
        && (died || behind(&line.progress, &fork.progress, beside.gained).is_none())
}
