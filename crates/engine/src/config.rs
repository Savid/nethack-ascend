//! Within what bounds a run is played.

use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Config {
    pub deadline: Duration,
    /// The most games at once: the line, its forks, and forks on their way.
    pub games: usize,
    /// The most throwaway copies at once.
    pub copies: usize,
    pub forks: Forks,
}

/// How a fork of the whole game plays on beside its line.
#[derive(Clone, Copy, Debug)]
pub struct Forks {
    /// How many forks a game keeps playing.
    pub beam: usize,
    /// How many game turns a fork plays past its line's, how many calls it makes, and how long that may take.
    pub turns: i64,
    pub calls: u64,
    pub play: Duration,
}
