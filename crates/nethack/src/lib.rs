//! What a player knows of NetHack, and what to do next. There is no I/O, clock or dice of its own here: it reaches the world only
//! through the traits of [`machine`], and whoever runs a game implements those.
//!
//! # How a move is chosen and played
//!
//! 1. An engine holds a [`rules::Rules`], which is [`race::Race`] here, and asks it to play one [`rules::Ask`] of a game.
//! 2. [`call::play`] looks at the game if it has shown nothing yet, and asks the [`ruleset`] for a [`call::Move`].
//!    [`call::next`] is the whole order of play of any%, and the best place to begin reading. [`one_life`] is the shortest.
//! 3. The move runs as one of the [`legs`] or [`moves`], which send requests by [`play::Game`]. [`guard`] refuses those that
//!    would kill the hero or lose what the line cannot get back.
//! 4. What may go wrong is played in copies of the game first ([`copies`], [`fight`], [`scout`]). No copy has dice of its own, so
//!    the game that types what the best copy typed comes to the same end.
//! 5. Each answer goes into the [`state::State`], and the turn ends with the ask to play next. When a move came to nothing,
//!    [`stuck`] has another idea, or the game goes on from a save.
//!
//! # The modules
//!
//! - The seam: [`rules`] for the engine above, [`machine`] for the game below, [`proto`] for what is typed and read.
//! - What is known of a game: [`state`], its hero, pack and foes; [`map`], its levels and the ways over them; [`standing`], how far
//!   on it is; [`kit`], what to hold and to wish for.
//! - What is known of NetHack: [`data`], its tables, [`text`], its words, and `map::published`, its fixed levels.
//! - What to do: [`ruleset`], what a hero does without by [`conduct`], [`call`], [`legs`] from the first wish to the last altar, [`moves`], [`push`] through a crowd, and
//!   [`look`] for what nobody has seen.
//! - How to try it: [`copies`], [`scout`], [`fight`], and [`dice`], by which copies differ.
//! - Many games at once: [`race`], which says what to save, and which save a lost game goes on from.
//!
//! A comment that tells of a hero's death tells of a game that was played: it is why the rule is there.

pub mod call;
pub mod conduct;
pub mod copies;
pub mod data;
pub mod dice;
pub mod fight;
pub mod geom;
pub mod guard;
pub mod image;
pub mod kit;
pub mod legs;
pub mod look;
pub mod machine;
pub mod map;
pub mod moves;
pub mod no_wishscum;
pub mod one_life;
pub mod play;
pub mod proto;
pub mod push;
pub mod race;
pub mod rules;
pub mod ruleset;
pub mod scout;
pub mod standing;
pub mod state;
pub mod stuck;
pub mod text;
