//! A screen of cells, and the bytes that take a terminal from one screen to the next.

use std::fmt::Write;

use super::ink::{GROUND, LIVE};

/// How far a thing has come that sets off fast and arrives slowly, `part` of the time it takes gone by.
pub fn ease(part: f64) -> f64 {
    1.0 - (1.0 - part.clamp(0.0, 1.0)).powi(3)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    /// This colour with `part` of the way gone to `other`, from 0 to 1.
    pub fn toward(self, other: Rgb, part: f64) -> Rgb {
        let part = part.clamp(0.0, 1.0);
        let mix = |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * part) as u8;
        Rgb(mix(self.0, other.0), mix(self.1, other.1), mix(self.2, other.2))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub ink: Rgb,
    pub ground: Rgb,
    pub bold: bool,
    /// Its ink and its ground change places, as for the hero.
    pub filled: bool,
}

/// A part of the screen: where it begins, and how large it is.
#[derive(Clone, Copy, Debug)]
pub struct Area {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Area {
    pub fn new(x: usize, y: usize, w: usize, h: usize) -> Area {
        Area { x, y, w, h }
    }

    /// What is left of it under its first `rows`.
    pub fn below(self, rows: usize) -> Area {
        Area {
            y: self.y + rows,
            h: self.h.saturating_sub(rows),
            ..self
        }
    }
}

/// What the terminal can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shades {
    pub colours: Colours,
    pub unicode: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colours {
    None,
    Sixteen,
    Many,
    All,
}

impl Shades {
    /// As the environment tells it: `NO_COLOR`, `COLORTERM`, `TERM` and the locale.
    pub fn of(var: impl Fn(&str) -> Option<String>) -> Shades {
        let set = |name| var(name).filter(|v| !v.is_empty());
        let term = set("TERM").unwrap_or_default();
        let colours = match set("COLORTERM").as_deref() {
            _ if set("NO_COLOR").is_some() || term == "dumb" => Colours::None,
            // GNU screen hands on what the terminal round it says, and knows 256 colours itself.
            Some("truecolor" | "24bit") if !term.starts_with("screen") => Colours::All,
            _ if term.contains("256") => Colours::Many,
            _ => Colours::Sixteen,
        };
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .into_iter()
            .find_map(set)
            .unwrap_or_default()
            .to_lowercase();
        let unicode = (locale.contains("utf-8") || locale.contains("utf8")) && term != "linux";
        Shades { colours, unicode }
    }
}

/// A cell of four dots, by which of them are lit: the first is the left one above, and the last the right one below.
pub const QUARTERS: [char; 16] = [
    ' ', '▘', '▝', '▀', '▖', '▌', '▞', '▛', '▗', '▚', '▐', '▜', '▄', '▙', '▟', '█',
];

#[derive(Clone, PartialEq)]
pub struct Canvas {
    pub w: usize,
    pub h: usize,
    cells: Vec<Cell>,
    ground: Rgb,
}

impl Canvas {
    pub fn new(w: usize, h: usize, ink: Rgb, ground: Rgb) -> Canvas {
        let blank = Cell {
            ch: ' ',
            ink,
            ground,
            bold: false,
            filled: false,
        };
        Canvas {
            w,
            h,
            cells: vec![blank; w * h],
            ground,
        }
    }

    /// The cell at a place, none off the screen: what is drawn there is cut off.
    pub fn at(&mut self, x: usize, y: usize) -> Option<&mut Cell> {
        (x < self.w && y < self.h).then(|| &mut self.cells[y * self.w + x])
    }

    pub fn put(&mut self, x: usize, y: usize, ch: char, ink: Rgb) {
        if x < self.w && y < self.h {
            let cell = &mut self.cells[y * self.w + x];
            *cell = Cell {
                ch,
                ink,
                ground: self.ground,
                bold: false,
                filled: false,
            };
        }
    }

    /// Writes `text`, and says where it ended.
    pub fn text(&mut self, x: usize, y: usize, text: &str, ink: Rgb) -> usize {
        text.chars().zip(x..).for_each(|(ch, x)| self.put(x, y, ch, ink));
        x + text.chars().count()
    }

    pub fn bold(&mut self, x: usize, y: usize, text: &str, ink: Rgb) -> usize {
        let end = self.text(x, y, text, ink);
        (x..end).for_each(|x| self.at(x, y).into_iter().for_each(|c| c.bold = true));
        end
    }

    /// Writes `text` in lines of `w`, no more than `h` of them.
    pub fn wrap(&mut self, x: usize, y: usize, w: usize, h: usize, text: &str, ink: Rgb) {
        let (mut line, mut at) = (0, 0);
        for word in text.split(' ') {
            let len = word.chars().count();
            if at > 0 && at + 1 + len > w {
                (line, at) = (line + 1, 0);
            }
            if line == h {
                return;
            }
            at += usize::from(at > 0);
            at = self.text(x + at, y + line, word, ink) - x;
        }
    }

    /// An empty box, over whatever was there.
    pub fn frame(&mut self, x: usize, y: usize, w: usize, h: usize, ink: Rgb) {
        for row in 0..h {
            let [left, mid, right] = match row {
                0 => ['╭', '─', '╮'],
                _ if row + 1 == h => ['╰', '─', '╯'],
                _ => ['│', ' ', '│'],
            };
            for col in 0..w {
                let ch = if col == 0 {
                    left
                } else if col + 1 == w {
                    right
                } else {
                    mid
                };
                self.put(x + col, y + row, ch, ink);
            }
        }
    }

    /// Two dots of `ink`s in one cell, one over the other. One that is `None` shows the ground.
    pub fn halves(&mut self, x: usize, y: usize, upper: Option<Rgb>, lower: Option<Rgb>) {
        match (upper, lower) {
            (None, None) => {}
            (None, Some(ink)) => self.put(x, y, '▄', ink),
            (Some(ink), _) => {
                self.put(x, y, '▀', ink);
                self.at(x, y)
                    .into_iter()
                    .for_each(|c| c.ground = lower.unwrap_or(c.ground));
            }
        }
    }

    /// Copies a part of another screen to a place on this.
    pub fn lay(&mut self, x: usize, y: usize, from: &Canvas, part: Area) {
        for (row, col) in (0..part.h).flat_map(|row| (0..part.w).map(move |col| (row, col))) {
            let (from_x, from_y) = (part.x + col, part.y + row);
            if from_x < from.w
                && from_y < from.h
                && let Some(cell) = self.at(x + col, y + row)
            {
                *cell = from.cells[from_y * from.w + from_x];
            }
        }
    }

    /// As it is `part` of the way from another screen of its size to this: from left to right one cell after another goes over, though not in
    /// a line, and glows as it does.
    pub fn after(&mut self, from: &Canvas, part: f64) {
        const RAGGED: f64 = 0.45;
        const GLOWS: f64 = 0.12;
        if (from.w, from.h) != (self.w, self.h) {
            return;
        }
        let part = ease(part) * (1.0 + GLOWS);
        for (i, (cell, old)) in self.cells.iter_mut().zip(&from.cells).enumerate() {
            // It looks like chance, and is the same each time.
            let mixed = (i as u32).wrapping_mul(2_654_435_761);
            let ragged = f64::from((mixed ^ mixed >> 15).wrapping_mul(0x2C1B_3C6D) >> 16) / 65536.0;
            let turn = (i % self.w) as f64 / self.w as f64 * (1.0 - RAGGED) + ragged * RAGGED;
            if part <= turn {
                *cell = *old;
            } else {
                let glow = 0.6 * (1.0 - (part - turn) / GLOWS).max(0.0);
                (cell.ink, cell.ground) = (cell.ink.toward(LIVE, glow), cell.ground.toward(LIVE, glow * 0.6));
            }
        }
    }

    /// Moves the rows of what is `shown` to the left where most of this is the same but for that, and says what makes a terminal do so. That
    /// is a few bytes for a row that would otherwise be written anew.
    fn slide(&self, shown: &mut Canvas) -> String {
        const SAVES: usize = 12;
        let mut out = String::new();
        if (shown.w, shown.h) != (self.w, self.h) || self.w < SAVES {
            return out;
        }
        for (y, (new, old)) in self
            .cells
            .chunks(self.w)
            .zip(shown.cells.chunks_mut(self.w))
            .enumerate()
            // The last one ends in a corner that is never written.
            .take(self.h.saturating_sub(1))
        {
            let differ = |by: usize| new.iter().zip(&old[by..]).filter(|(a, b)| a != b).count() + by;
            let still = differ(0);
            let Some(by) = [1, 2]
                .into_iter()
                .min_by_key(|by| differ(*by))
                .filter(|by| differ(*by) + SAVES < still)
            else {
                continue;
            };
            let _ = write!(out, "\x1b[{};1H\x1b[{by}P", y + 1);
            old.rotate_left(by);
            // Whatever comes in at the right is no character of ours.
            old[self.w - by..].iter_mut().for_each(|cell| cell.ch = '\0');
        }
        out
    }

    /// Leaves each cell as it is `shown` where no eye would tell the two apart. In a picture that moves slowly that is most of them, and
    /// none of those has to be written. Once a cell rests an eye finds the least speck, and it is no longer left.
    fn settle(&mut self, shown: &Canvas, before: Option<&Canvas>) {
        const SEEN: u8 = 11;
        if (shown.w, shown.h) != (self.w, self.h) {
            return;
        }
        let near = |Rgb(r, g, b): Rgb, Rgb(x, y, z): Rgb| r.abs_diff(x).max(g.abs_diff(y)).max(b.abs_diff(z)) < SEEN;
        // The colour of a dot of a cell that is made of four, whichever of its two inks that is.
        let dots = |cell: &Cell| {
            let bits = QUARTERS.iter().position(|sign| *sign == cell.ch && *sign != ' ')?;
            Some([0, 1, 2, 3].map(|dot| if bits >> dot & 1 == 1 { cell.ink } else { cell.ground }))
        };
        for (i, (cell, old)) in self.cells.iter_mut().zip(&shown.cells).enumerate() {
            if before.is_some_and(|before| before.cells.get(i) == Some(cell)) {
                continue;
            }
            let alike = match (dots(cell), dots(old)) {
                (Some(new), Some(old)) => new.into_iter().zip(old).all(|(a, b)| near(a, b)),
                _ => {
                    (cell.ch, cell.bold, cell.filled) == (old.ch, old.bold, old.filled)
                        && near(cell.ink, old.ink)
                        && near(cell.ground, old.ground)
                }
            };
            if alike {
                *cell = *old;
            }
        }
    }

    /// How much of it is another than in a screen of its size.
    #[cfg(test)]
    pub fn apart(&self, other: &Canvas) -> f64 {
        let other = self.cells.iter().zip(&other.cells).filter(|(a, b)| a != b).count();
        other as f64 / self.cells.len() as f64
    }

    /// It without what is under its first `rows`.
    pub fn cut(mut self, rows: usize) -> Canvas {
        self.h = self.h.min(rows);
        self.cells.truncate(self.w * self.h);
        self
    }

    /// It as lines, for a terminal that scrolls.
    pub fn lines(&self, shades: Shades) -> String {
        let mut out = String::new();
        for row in self.cells.chunks(self.w.max(1)) {
            // A ground of its own is no ragged one.
            let end = if matches!(shades.colours, Colours::All | Colours::Many) {
                self.w
            } else {
                row.iter().rposition(|c| c.ch != ' ').map_or(0, |i| i + 1)
            };
            let mut pen = None;
            for cell in &row[..end] {
                let cell = &self.on(cell, shades);
                let look = Cell { ch: ' ', ..*cell };
                if shades.colours != Colours::None && pen != Some(look) {
                    pick(look, pen, shades.colours, &mut out);
                    pen = Some(look);
                }
                out.push(cell.ch);
            }
            out.push_str(if pen.is_some() { "\x1b[0m\n" } else { "\n" });
        }
        out
    }

    /// What a cell is on such a terminal.
    fn on(&self, cell: &Cell, shades: Shades) -> Cell {
        let Shades { colours, unicode } = shades;
        let many = matches!(colours, Colours::All | Colours::Many);
        let light = |Rgb(r, g, b): Rgb| r.max(g).max(b);
        let shows = |ink: Rgb| light(ink) > 70;
        let two = cell.ch == '▀' && cell.ground != self.ground && shows(cell.ink) && shows(cell.ground);
        let mut on = *cell;
        // Sixteen colours are for ink. The ground stays the player's own, but where a cell is half one and half the other.
        if colours == Colours::Sixteen && !(two && of_sixteen(cell.ink) != of_sixteen(cell.ground)) {
            on.ground = self.ground;
        }
        match cell.ch {
            // With letters only a blank is still a block, in the colour that both of its halves make.
            '▀' if many && !unicode && cell.ground != self.ground => {
                (on.ch, on.ground) = (' ', cell.ink.toward(cell.ground, 0.5));
            }
            _ if many => {}
            // With no colours a surface is as dense as it is light, for what is on it to be seen.
            '▀' if two && colours == Colours::None => {
                let Rgb(r, g, b) = cell.ink.toward(cell.ground, 0.5);
                on.ch = match (u32::from(r) * 3 + u32::from(g) * 5 + u32::from(b) * 2) / 10 {
                    ..=75 => '░',
                    76..=125 => '▒',
                    126..=175 => '▓',
                    _ => '█',
                };
            }
            '▀' if two => on.ch = if on.ground == self.ground { '█' } else { '▀' },
            // What would hardly show is left out.
            '▀' if !shows(cell.ink) => {
                let lower = cell.ground != self.ground && shows(cell.ground);
                (on.ch, on.ink) = (if lower { '▄' } else { ' ' }, cell.ground);
            }
            '▄' if !shows(cell.ink) => on.ch = ' ',
            ch if !matches!(ch, ' ' | '▀' | '▄') && QUARTERS.contains(&ch) => {
                on.ch = match (shows(cell.ink), shows(cell.ground)) {
                    (true, true) => '█',
                    (true, false) => ch,
                    _ => ' ',
                };
            }
            _ => {}
        }
        on.ch = match on.ch {
            ch if ch.is_control() => ' ',
            ch if unicode => ch,
            ch => ascii(ch),
        };
        on
    }

    /// The bytes that make a terminal that has `shown` something show this, as few as will do. What nobody would see the difference of is
    /// left on both as it was, till it rests: what is the same as in the picture `before` is shown exactly.
    pub fn change(&mut self, shown: Option<&mut Canvas>, before: Option<&Canvas>, shades: Shades) -> String {
        let Some(shown) = shown else {
            return self.draw(None, shades);
        };
        let slid = self.slide(shown);
        self.settle(shown, before);
        slid + &self.draw(Some(shown), shades)
    }

    /// The bytes that make a terminal that shows `from`, or who knows what, show this.
    pub fn draw(&self, from: Option<&Canvas>, shades: Shades) -> String {
        let from = from.filter(|f| f.w == self.w && f.h == self.h);
        let mut out = from.map_or("\x1b[0m\x1b[2J", |_| "").to_owned();
        let (mut at, mut pen) = (usize::MAX, None);
        // Something in the last corner would scroll some terminals.
        for (i, cell) in self.cells.iter().enumerate().take((self.w * self.h).saturating_sub(1)) {
            if from.is_some_and(|f| f.cells[i] == *cell) {
                continue;
            }
            if i > at && at % self.w > 0 && i / self.w == at / self.w {
                let _ = write!(out, "\x1b[{}C", i - at);
            } else if at != i || i % self.w == 0 {
                let _ = write!(out, "\x1b[{};{}H", i / self.w + 1, i % self.w + 1);
            }
            let cell = &self.on(cell, shades);
            // A blank looks the same in any ink.
            let look = Cell { ch: ' ', ..*cell };
            let same = |p: Cell| cell.ch == ' ' && !cell.filled && !p.filled && p.ground == cell.ground;
            if pen != Some(look) && !pen.is_some_and(same) {
                pick(look, pen, shades.colours, &mut out);
                pen = Some(look);
            }
            out.push(cell.ch);
            at = i + 1;
        }
        out
    }
}

/// Changes from one look to another. Only what differs is said: over a slow line that is most of what a moving picture takes.
fn pick(look: Cell, was: Option<Cell>, colours: Colours, out: &mut String) {
    let same = was.filter(|was| (was.bold, was.filled) == (look.bold, look.filled));
    let sides = |look: Cell| {
        if look.filled {
            (look.ground, look.ink)
        } else {
            (look.ink, look.ground)
        }
    };
    let (ink, ground) = sides(look);
    let mut said = 0;
    let mut say = |part: std::fmt::Arguments| {
        let _ = write!(out, "{}{part}", if said > 0 { ";" } else { "\x1b[" });
        said += 1;
    };
    if same.is_none() {
        say(format_args!("{}", if look.bold { "0;1" } else { "0" }));
    }
    let same = same.map(sides);
    match colours {
        Colours::All | Colours::Many => {
            for (code, now, was) in [(38, ink, same.map(|s| s.0)), (48, ground, same.map(|s| s.1))] {
                let Rgb(r, g, b) = now;
                match colours {
                    _ if was == Some(now) => {}
                    Colours::All => say(format_args!("{code};2;{r};{g};{b}")),
                    _ => say(format_args!("{code};5;{}", of_many(now))),
                }
            }
        }
        Colours::Sixteen if look.filled => say(format_args!("{};7", of_sixteen(look.ink))),
        Colours::Sixteen => {
            say(format_args!("{}", of_sixteen(look.ink)));
            // Without another it is the player's own.
            if same.map_or(ground != GROUND, |(_, was)| was != ground) {
                let ground = match of_sixteen(ground) {
                    _ if ground == GROUND => 49,
                    39 => 47,
                    ink => ink + 10,
                };
                say(format_args!("{ground}"));
            }
        }
        Colours::None if look.filled => say(format_args!("7")),
        Colours::None => {}
    }
    // Nothing said would undo all.
    if said > 0 {
        out.push('m');
    }
}

/// The nearest of 256 colours: one of a cube of 6 by 6 by 6, or a grey.
fn of_many(Rgb(r, g, b): Rgb) -> u8 {
    const STEPS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    let near = |v: u8| (0..6).min_by_key(|i| STEPS[*i].abs_diff(v)).unwrap_or(0);
    let off = |x: u8, y: u8, z: u8| {
        [(x, r), (y, g), (z, b)]
            .map(|(p, q)| u32::from(p.abs_diff(q)).pow(2))
            .iter()
            .sum::<u32>()
    };
    let (x, y, z) = (near(r), near(g), near(b));
    let grey = ((u16::from(r) + u16::from(g) + u16::from(b)) / 3)
        .saturating_sub(3)
        .div_euclid(10)
        .min(23) as u8;
    let level = 8 + 10 * grey;
    if off(level, level, level) < off(STEPS[x], STEPS[y], STEPS[z]) {
        232 + grey
    } else {
        (16 + 36 * x + 6 * y + z) as u8
    }
}

/// One of the sixteen that players choose for their terminal. What is white here is in the terminal's own ink, whose ground may be white.
fn of_sixteen(Rgb(r, g, b): Rgb) -> u8 {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let bright = if most > 190 { 90 } else { 30 };
    if most < 120 {
        90
    } else if most - least < 50 {
        39
    } else {
        let on = |v: u8| u8::from(v >= least / 2 + most / 2);
        match on(r) | on(g) << 1 | on(b) << 2 {
            // Bright yellow and bright cyan are nothing to see on white.
            ink @ (3 | 6) => 30 + ink,
            ink => bright + ink,
        }
    }
}

fn ascii(ch: char) -> char {
    match ch {
        ' '..='~' => ch,
        '─' | '╌' | '▔' => '-',
        '│' => '|',
        '╭' | '╮' | '╰' | '╯' => '+',
        '●' | '•' => 'o',
        '┼' => '+',
        '▘' | '▝' => '\'',
        '▖' | '▗' => '.',
        '▌' | '▐' | '▞' | '▚' => ':',
        '▛' | '▜' | '▙' | '▟' => '#',
        '○' | '·' | '…' => '.',
        '✕' => 'x',
        '★' | '◆' => '*',
        '▒' => '=',
        '░' => ':',
        '✓' => '+',
        '▶' => '>',
        '▀' => '"',
        '▄' => '_',
        '■' | '█' | '▇' | '▆' | '▅' | '▓' => '#',
        '□' | '▃' | '▂' | '▁' | '━' => '-',
        '\u{2800}'..='\u{28ff}' => ':',
        _ => '?',
    }
}

/// Dots finer than cells: two across and four down in each.
pub struct Dots {
    w: usize,
    h: usize,
    bits: Vec<u8>,
    /// The ink of each cell, and how much it matters.
    inks: Vec<(u8, Rgb)>,
}

impl Dots {
    pub fn new(w: usize, h: usize) -> Dots {
        Dots {
            w,
            h,
            bits: vec![0; w * h],
            inks: vec![(0, Rgb(0, 0, 0)); w * h],
        }
    }

    fn dot(&mut self, x: usize, y: usize, ink: Rgb, weight: u8) {
        const BITS: [[u8; 2]; 4] = [[1, 8], [2, 16], [4, 32], [64, 128]];
        if x < 2 * self.w && y < 4 * self.h {
            let i = y / 4 * self.w + x / 2;
            self.bits[i] |= BITS[y % 4][x % 2];
            if weight >= self.inks[i].0 {
                self.inks[i] = (weight, ink);
            }
        }
    }

    pub fn line(&mut self, (x, y): (f64, f64), (to_x, to_y): (f64, f64), ink: Rgb, weight: u8) {
        // What is far off the picture takes no time.
        let far = (8 * (self.w + self.h)) as f64;
        if [x, y, to_x, to_y].iter().any(|v| !v.is_finite() || v.abs() > far) {
            return;
        }
        let steps = (to_x - x).abs().max((to_y - y).abs()).ceil().max(1.0);
        for i in 0..=steps as usize {
            let part = i as f64 / steps;
            let (x, y) = (x + (to_x - x) * part, y + (to_y - y) * part);
            self.dot(x.round() as usize, y.round() as usize, ink, weight);
        }
    }

    /// Puts them over a picture of the same size, but not where that is bright.
    pub fn over(&self, canvas: &mut Canvas) {
        for (i, bits) in self.bits.iter().enumerate().filter(|(_, bits)| **bits != 0) {
            let ch = char::from_u32(0x2800 + u32::from(*bits)).unwrap_or(' ');
            let Some(cell) = canvas.at(i % self.w, i / self.w) else {
                continue;
            };
            let light = |Rgb(r, g, b): Rgb| u32::from(r) + u32::from(g) + u32::from(b);
            if cell.ch == ' ' || light(cell.ink) < 260 {
                let under = if cell.ch == ' ' {
                    cell.ground
                } else {
                    cell.ink.toward(cell.ground, 0.5)
                };
                (cell.ch, cell.ink, cell.ground) = (ch, self.inks[i].1, under);
            }
        }
    }

    pub fn show(&self, canvas: &mut Canvas, x: usize, y: usize) {
        for (i, bits) in self.bits.iter().enumerate().filter(|(_, bits)| **bits != 0) {
            let ch = char::from_u32(0x2800 + u32::from(*bits)).unwrap_or(' ');
            canvas.put(x + i % self.w, y + i / self.w, ch, self.inks[i].1);
        }
    }
}
