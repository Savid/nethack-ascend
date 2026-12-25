//! What is said to a game and what it says back: the reader's requests and replies, and the rows of the player's view.

pub mod reply;
pub mod request;
pub mod seen;

pub use reply::{Answer, Outcome, Unread, View};
pub use request::{Ground, PRICE, Request};
pub use seen::Row;
