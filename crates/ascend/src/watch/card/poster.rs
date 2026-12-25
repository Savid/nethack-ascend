//! The poster: one flat colour, the time as large as it goes, and the hero in front of it.

use super::super::art::{self, Dot, Piece};
use super::super::canvas::{Canvas, Rgb};
use super::super::ink::GAME;
use super::super::story::Story;
use super::super::words::never;
use super::{W, deepest, several, wrapped};

/// Its rows. One more is for each line past the third.
const H: usize = 18;
/// Where its words begin, and how wide they are: as wide as the word over them.
const LEFT: usize = 42;
const WIDE: usize = 35;

const PAPER: Rgb = GAME;
const RED: Rgb = Rgb(222, 58, 60);
const BLACK: Rgb = Rgb(16, 17, 26);

/// The poster of a run that is over. A thousand seconds are too long for it.
pub fn page(story: &Story) -> Option<Canvas> {
    let (won, rules) = (story.won.is_some(), story.hero.rules);
    let took = match story.time() {
        ..99.95 => format!("{:.1}", story.time()),
        ..999.5 => format!("{:.0}", story.time()),
        _ => return None,
    };
    let said = if won {
        "to win NetHack. Few players ever do".to_owned()
    } else if let Some(how) = &story.fell {
        let how = if how.is_empty() { "died" } else { how };
        format!("in NetHack, then {how}")
    } else {
        "in NetHack, and it was not won".to_owned()
    };
    let mut lines: Vec<(String, bool)> = wrapped(&said, WIDE)
        .into_iter()
        .take(3)
        .map(|line| (line, true))
        .collect();
    let way = match usize::try_from(story.game.depth) {
        _ if won => format!("{} down, and back up", several(deepest(story), "dungeon level")),
        _ if rules.copies || story.fell.is_none() => {
            format!("The hero got {} down", several(deepest(story), "level"))
        }
        Ok(depth @ 1..) => format!("One life, lost {} down", several(depth, "level")),
        _ => "One life, lost close to the gods".to_owned(),
    };
    // What a hero swore off is more to tell than the way. Two lines of it are enough here.
    match never(story, 2 * WIDE - 4).filter(|_| !story.hero.sworn.is_empty()) {
        Some(never) => lines.extend(wrapped(&never, WIDE).into_iter().map(|line| (line, false))),
        None => lines.push((way, false)),
    }
    // What the rules mean stands there where it has room.
    let named = format!("Rules: {}", rules.name);
    let means = format!("{named} ({})", rules.means);
    lines.push((if means.chars().count() <= WIDE { means } else { named }, false));

    let paper = if won { PAPER } else { RED };
    let mut dots = Dots::new(W, H + lines.len().saturating_sub(3));
    let digits = if took.len() < 4 && took.contains('.') {
        &art::DIGITS_WIDE_9
    } else {
        &art::DIGITS_9
    };
    let digits: Vec<_> = took.chars().map(|ch| digit(digits, ch)).collect();
    let across = digits.iter().map(|digit| digit.w + 2).sum::<usize>() - 2;
    let from = (LEFT + WIDE).saturating_sub(across);
    let mut x = from;
    for digit in digits {
        dots.stamp(&digit, x as i32, 2);
        x += digit.w + 2;
    }
    let word = Shape::of(&art::SECONDS_3, 0..art::SECONDS_3.w, |dot| dot.ink);
    dots.stamp(&word, LEFT as i32, 22);
    if let Some(hero) = art::hero(story, &art::HEROES_24) {
        let hero = Shape::of(hero, 0..hero.w, |dot| if won { dot.ink } else { stone(dot.ink) });
        // It stands before the first digit, and never so far that this cannot be read.
        dots.stamp(&hero.cut_out(), if from > 31 { -6 } else { -9 }, 0);
    }
    let mut c = dots.on(paper);
    let quiet = paper.toward(BLACK, 0.8);
    for (y, (line, loud)) in (H - 4..).zip(lines) {
        if loud {
            c.bold(LEFT, y, &line, BLACK);
        } else {
            c.text(LEFT, y, &line, quiet);
        }
    }
    Some(c)
}

/// A hero that has fallen has no colour left.
fn stone(Rgb(r, g, b): Rgb) -> Rgb {
    let light = u32::from(r) * 3 + u32::from(g) * 5 + u32::from(b) * 2;
    let of = |most: u32| (most * light / 2550) as u8;
    Rgb(of(200), of(200), of(212))
}

/// Dots of a picture, two rows of them to a row of the screen.
struct Shape {
    w: usize,
    dots: Vec<Option<Rgb>>,
}

impl Shape {
    fn of(piece: &Piece, cols: std::ops::Range<usize>, ink: impl Fn(Dot) -> Rgb) -> Shape {
        let all = (0..2 * piece.h).flat_map(|y| cols.clone().map(move |x| (x, y)));
        Shape {
            w: cols.len(),
            dots: all.map(|(x, y)| piece.dot(x, y).map(&ink)).collect(),
        }
    }

    /// The same with its gaps closed and a line round it, for it to stand out before anything. That is two dots wider on each side, and
    /// two higher.
    fn cut_out(&self) -> Shape {
        let (w, h) = (self.w + 4, self.dots.len() / self.w + 2);
        let own = |x: usize, y: usize| {
            let (x, y) = (x.checked_sub(2)?, y.checked_sub(2)?);
            (x < self.w).then(|| self.dots[y * self.w + x])?
        };
        let near = |x: usize, y: usize| {
            let beside = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];
            let all = beside.map(|(i, j)| (x.checked_add_signed(i), y.checked_add_signed(j)));
            let all = all.into_iter().filter_map(|(x, y)| x.zip(y));
            all.filter(move |(x, y)| *x < w && *y < h)
        };
        // Whatever is reached from its edges, but for its foot, is outside.
        let mut outside = vec![false; w * h];
        let mut look: Vec<(usize, usize)> = (0..h).flat_map(|y| [(0, y), (w - 1, y)]).collect();
        look.extend((0..w).map(|x| (x, 0)));
        while let Some((x, y)) = look.pop() {
            if !outside[y * w + x] && !near(x, y).any(|(x, y)| own(x, y).is_some()) {
                outside[y * w + x] = true;
                look.extend(near(x, y));
            }
        }
        let all = (0..h).flat_map(|y| (0..w).map(move |x| (x, y)));
        let dot = |(x, y): (usize, usize)| own(x, y).or((!outside[y * w + x]).then_some(BLACK));
        Shape {
            w,
            dots: all.map(dot).collect(),
        }
    }
}

/// One digit, or the point, out of the row of all. A one is narrower than the others.
fn digit(all: &Piece, ch: char) -> Shape {
    let each = all.w / 11;
    let at = each * ch.to_digit(10).map_or(10, |digit| digit as usize);
    let empty = |x: &usize| (0..2 * all.h).all(|y| all.dot(at + x, y).is_none());
    let w = (0..each).rfind(|x| !empty(x)).map_or(0, |last| last + 1);
    Shape::of(all, at..at + w, |dot| dot.ink)
}

/// The dots of the poster, on which one shape may stand before another.
struct Dots {
    w: usize,
    h: usize,
    dots: Vec<Option<Rgb>>,
}

impl Dots {
    fn new(w: usize, h: usize) -> Dots {
        Dots {
            w,
            h,
            dots: vec![None; w * h * 2],
        }
    }

    /// Puts a shape there. What is off the poster is cut off.
    fn stamp(&mut self, shape: &Shape, x: i32, y: usize) {
        for (i, dot) in shape.dots.iter().enumerate().filter(|(_, dot)| dot.is_some()) {
            let (x, y) = (x + (i % shape.w) as i32, y + i / shape.w);
            if (0..self.w as i32).contains(&x) && y < 2 * self.h {
                self.dots[y * self.w + x as usize] = *dot;
            }
        }
    }

    fn on(&self, paper: Rgb) -> Canvas {
        let mut c = Canvas::new(self.w, self.h, BLACK, paper);
        for (x, y) in (0..self.h).flat_map(|y| (0..self.w).map(move |x| (x, y))) {
            match [2 * y, 2 * y + 1].map(|y| self.dots[y * self.w + x]) {
                // Two halves of one colour would show a seam.
                [Some(upper), Some(lower)] if upper == lower => c.put(x, y, '█', upper),
                [upper, lower] => c.halves(x, y, upper, lower),
            }
        }
        c
    }
}
