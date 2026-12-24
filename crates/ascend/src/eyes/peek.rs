//! Looks that take no game time, typed past the reader: its memory never sees their screens, only the map after them.

use screen::exec::cursor_keys;
use screen::link::{Term, Terminal, Wire};
use screen::screen::{View, byte_at, strip_more};
use screen::types::Pos;

const ESCAPE: u8 = 0x1b;
/// Pages read of one window at most.
const PAGES: usize = 12;

/// What the looks of a game cost.
#[derive(Clone, Copy, Debug, Default)]
pub struct Cost {
    pub keys: u64,
    /// Writes to the terminal, each with its wait for the game.
    pub writes: u64,
}

/// Types looks at the map's prompt. The last one's window stays open until the next look or [`Peek::done`] closes it.
pub struct Peek<'a, W: Wire> {
    term: &'a mut Term<W>,
    /// Where the hero stands, which a window may hide.
    pub hero: Pos,
    open: bool,
    /// Whether the terminal failed, after which nothing more is typed.
    lost: bool,
    cost: &'a mut Cost,
}

impl<'a, W: Wire> Peek<'a, W> {
    pub fn new(term: &'a mut Term<W>, cost: &'a mut Cost) -> Self {
        let view = term.view();
        Peek {
            hero: view.hero.unwrap_or(view.cursor),
            term,
            open: false,
            lost: false,
            cost,
        }
    }

    pub fn view(&self) -> &View {
        self.term.view()
    }

    fn send(&mut self, keys: &[u8]) {
        if !self.lost {
            self.lost = self.term.send(keys).is_err();
            self.cost.keys += keys.len() as u64;
            self.cost.writes += 1;
        }
    }

    /// Types `keys` and shows the screen they lead to, `None` once the terminal is lost.
    pub fn ask(&mut self, keys: &[u8]) -> Option<&View> {
        let mut all = Vec::with_capacity(keys.len() + 1);
        if std::mem::replace(&mut self.open, true) {
            all.push(ESCAPE);
        }
        all.extend_from_slice(keys);
        self.send(&all);
        (!self.lost).then(|| self.term.view())
    }

    /// Types `keys` into whatever is open.
    pub fn type_in(&mut self, keys: &[u8]) {
        if !keys.is_empty() {
            self.open = true;
            self.send(keys);
        }
    }

    /// What the game calls a square of the map (`;`).
    pub fn farlook(&mut self, at: Pos) -> Option<String> {
        let mut keys = vec![b';'];
        cursor_keys(self.hero, at, &mut keys);
        self.ask(&keys).map(|view| described(&view.msg).to_owned())
    }

    /// Types `keys` and reads the window they open, a menu or a text, all its pages through.
    pub fn read(&mut self, keys: &[u8]) -> Vec<String> {
        let mut lines = Vec::new();
        let mut text = false;
        if self.ask(keys).is_none() {
            return lines;
        }
        for _ in 0..PAGES {
            let view = self.term.view();
            let next = if view.menu && text {
                // What the text was opened from.
                return lines;
            } else if view.menu {
                lines.extend(page(view));
                match view.menu_page() {
                    Some((page, pages)) if page < pages => b'>',
                    _ => return lines,
                }
            } else if view.more {
                if !view.more_window(&mut lines) {
                    lines.push(view.msg.clone());
                }
                text = true;
                b'\r'
            } else {
                // The last page is gone by itself, or a line was all it said.
                if lines.is_empty() {
                    lines.push(view.msg.clone());
                } else {
                    self.open = false;
                }
                return lines;
            };
            self.send(&[next]);
            if self.lost {
                return lines;
            }
        }
        lines
    }

    /// Reads the menu that is open, all its pages through, and leaves it on the page it showed.
    pub fn listed(&mut self) -> Vec<String> {
        let mut lines = page(self.view());
        let Some((shown, pages)) = self.view().menu_page().filter(|p| p.1 > 1) else {
            return lines;
        };
        if shown != 1 {
            self.send(b"^");
            lines = page(self.view());
        }
        for _ in 1..pages {
            self.send(b">");
            lines.extend(page(self.view()));
        }
        self.send(b"^");
        for _ in 1..shown {
            self.send(b">");
        }
        lines
    }

    /// Closes what is still open, and shows the map.
    pub fn close(&mut self) {
        // A window behind a window wants more than one.
        for _ in 0..3 {
            if !self.open || self.lost {
                return;
            }
            self.send(&[ESCAPE]);
            let view = self.term.view();
            self.open = view.prompt || !view.msg.is_empty();
        }
    }
}

/// The lines of the menu on the screen.
pub fn page(view: &View) -> Vec<String> {
    let (left, rows) = view.menu_window();
    let page = view.rows[..rows].iter().map(|row| &row[byte_at(row, left)..]);
    page.map(|line| line.trim_end().to_owned()).collect()
}

/// What a look says of a square: "d       dog or other canine (tame little dog called Hachi)".
fn described(message: &str) -> &str {
    let message = strip_more(message).trim();
    let Some(close) = message.rfind(')') else {
        return message.get(8..).unwrap_or(message).trim();
    };
    let (mut depth, mut quoted) = (0, false);
    for (i, c) in message[..=close].char_indices().rev() {
        match c {
            '"' => quoted = !quoted,
            _ if quoted => {}
            ')' => depth += 1,
            '(' => {
                depth -= 1;
                if depth == 0 {
                    return &message[i + 1..close];
                }
            }
            _ => {}
        }
    }
    message
}
