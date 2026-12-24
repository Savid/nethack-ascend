//! The options the screen must be drawn with. A game that is already running takes them all (`mO`), and none takes game time.

use screen::link::Wire;
use screen::screen::byte_at;

use super::pack::entry;
use super::peek::Peek;

/// Those that are on or off.
const SWITCHES: [(&str, bool); 11] = [
    // Without the turn on the status line nothing can be followed.
    ("time", true),
    ("color", true),
    ("hilite_pet", true),
    ("fixinv", true),
    ("autodescribe", false),
    ("autopickup", false),
    ("tips", false),
    ("mention_walls", false),
    // The game sleeps while a missile flies, and shimmers where something shields the hero.
    ("timed_delay", false),
    // Without that it leaves its pauses to the terminal's padding, which ncurses sleeps through too: 50 ms each.
    ("null", false),
    ("sparkle", false),
];
/// The conditions the status line leaves out unless it is asked for them.
const CONDITIONS: [&str; 4] = ["cond_held", "cond_paralyzed", "cond_trap", "cond_woundedlegs"];
const FIELDS: &str = "status condition fields";
/// More pages than either menu has.
const PAGES: usize = 12;

/// Sets what is not as it must be.
pub fn set<W: Wire>(peek: &mut Peek<W>) {
    pages(peek, b"mO", |name| {
        let (name, value) = name.split_once('[').unwrap_or((name, ""));
        let (name, value) = (name.trim(), value.trim_end_matches(']'));
        name == FIELDS
            || SWITCHES
                .iter()
                .any(|&(n, on)| n == name && value != if on { "true" } else { "false" })
    });
    // Closing that menu opens the one of the conditions, once the game has said what it changed.
    dismiss(peek);
    pages(peek, b"", |name| CONDITIONS.contains(&name.trim()));
    dismiss(peek);
}

fn dismiss<W: Wire>(peek: &mut Peek<W>) {
    for _ in 0..PAGES {
        if !peek.view().more {
            return;
        }
        peek.type_in(b"\r");
    }
}

/// Goes through the menu that `keys` open and picks what `wants` it to.
fn pages<W: Wire>(peek: &mut Peek<W>, keys: &[u8], wants: impl Fn(&str) -> bool) {
    peek.type_in(keys);
    for _ in 0..PAGES {
        let view = peek.view();
        if !view.menu {
            return;
        }
        let (left, rows) = view.menu_window();
        let lines = view.rows[..rows].iter().map(|row| row[byte_at(row, left)..].trim());
        let picked = lines
            .filter_map(entry)
            .filter(|(_, name)| wants(name))
            .map(|(key, _)| key as u8);
        let mut keys: Vec<u8> = picked.collect();
        let more = view.menu_page().is_some_and(|(page, pages)| page < pages);
        keys.push(if more { b'>' } else { b'\r' });
        peek.type_in(&keys);
        if !more {
            return;
        }
    }
}
