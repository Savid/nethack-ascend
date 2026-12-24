//! A picture of light: four dots to a cell, each as bright as all that shines on it.

use std::sync::LazyLock;

use super::canvas::{Canvas, Colours, QUARTERS, Rgb, Shades};

pub type Ray = [f32; 3];

pub fn ray(Rgb(r, g, b): Rgb) -> Ray {
    [r, g, b].map(|v| f32::from(v) / 255.0)
}

/// Four dots to a cell, two across and two down. A dot is half as wide as it is high: places are told in heights of a dot.
pub struct Light {
    pub cols: usize,
    pub w: usize,
    pub h: usize,
    pub dots: Vec<Ray>,
}

impl Light {
    pub fn new(cols: usize, rows: usize) -> Light {
        Light {
            cols,
            w: cols * 2,
            h: rows * 2,
            dots: vec![[0.0; 3]; cols * rows * 4],
        }
    }

    fn at(&mut self, x: i32, y: i32) -> Option<&mut Ray> {
        (x >= 0 && y >= 0 && (x as usize) < self.w && (y as usize) < self.h)
            .then(|| &mut self.dots[y as usize * self.w + x as usize])
    }

    pub fn add(&mut self, x: i32, y: i32, ink: Ray, much: f32) {
        if let Some(dot) = self.at(x, y) {
            (0..3).for_each(|i| dot[i] += ink[i] * much);
        }
    }

    /// Shines no brighter however often it is drawn over.
    pub fn most(&mut self, x: i32, y: i32, ink: Ray, much: f32) {
        if let Some(dot) = self.at(x, y) {
            (0..3).for_each(|i| dot[i] = dot[i] * (1.0 - much.min(1.0)) + ink[i] * much.min(1.0));
        }
    }

    /// A spark, a cell's half in size, between dots: those that it touches share its light.
    pub fn spark(&mut self, x: f32, y: f32, ink: Ray, much: f32) {
        let (x, y) = (x * 2.0 - 1.0, y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (a, b) = (x - left, y - top);
        for (dy, down) in [(0, 1.0 - b), (1, b)] {
            for (dx, across) in [(0, 1.0 - a), (1, 1.0), (2, a)] {
                self.add(left as i32 + dx, top as i32 + dy, ink, much * down * across);
            }
        }
    }

    /// The same, but it covers what is there and leaves it no brighter than itself.
    pub fn bead(&mut self, x: f32, y: f32, ink: Ray, much: f32) {
        let (x, y) = (x * 2.0 - 1.0, y - 0.5);
        let (left, top) = (x.floor(), y.floor());
        let (a, b) = (x - left, y - top);
        for (dy, down) in [(0, 1.0 - b), (1, b)] {
            for (dx, across) in [(0, 1.0 - a), (1, 1.0), (2, a)] {
                self.most(left as i32 + dx, top as i32 + dy, ink, much * down * across);
            }
        }
    }

    /// Light that falls off all round.
    pub fn glow(&mut self, x: f32, y: f32, wide: f32, ink: Ray, much: f32) {
        let far = (wide * 2.2).ceil() as i32;
        for dy in -far..=far {
            for dx in -far * 2..=far * 2 {
                let (px, py) = ((x * 2.0).floor() as i32 + dx, y.floor() as i32 + dy);
                let (ox, oy) = ((px as f32 + 0.5) / 2.0 - x, py as f32 + 0.5 - y);
                let part = (-(ox * ox + oy * oy) / (wide * wide)).exp() - 0.008;
                self.add(px, py, ink, much * part.max(0.0));
            }
        }
    }

    pub fn line(&mut self, (x, y): (f32, f32), (to_x, to_y): (f32, f32), ink: Ray, much: f32) {
        // What is far off the picture takes no time.
        let far = 4.0 * (self.w + self.h) as f32;
        if [x, y, to_x, to_y].iter().any(|v| !v.is_finite() || v.abs() > far) || much < 0.015 {
            return;
        }
        let (x, to_x) = (x * 2.0, to_x * 2.0);
        let steps = (to_x - x).abs().max((to_y - y).abs()).ceil().max(1.0);
        for i in 0..steps as usize {
            let part = (i as f32 + 0.5) / steps;
            let (x, y) = (x + (to_x - x) * part, y + (to_y - y) * part);
            self.most(x.floor() as i32, y.floor() as i32, ink, much);
        }
    }

    /// Puts it on the screen, over a ground. Light past the brightest turns whiter, as it does to an eye.
    pub fn show(&self, c: &mut Canvas, ground: Rgb, shades: Shades) {
        let plain = shades.colours == Colours::None;
        let base = ray(ground);
        let tone = |dot: Ray| {
            let over: f32 = dot.iter().map(|v| (v - 1.0).max(0.0)).sum::<f32>() * 0.35;
            [0, 1, 2].map(|i| (base[i] + (dot[i] + over) * (1.0 - base[i])).clamp(0.0, 1.0))
        };
        // Steps no eye sees would only be bytes for the terminal.
        let step = |dot: Ray| {
            let [r, g, b] = [0, 1, 2].map(|i| {
                if (dot[i] - base[i]).abs() < 0.012 {
                    [ground.0, ground.1, ground.2][i]
                } else {
                    ((dot[i] * 255.0 / 9.0).round() * 9.0).min(255.0) as u8
                }
            });
            Rgb(r, g, b)
        };
        let apart = |a: Ray, b: Ray| (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum::<f32>();
        let clear = |d: Ray| (0..3).all(|i| (d[i] - base[i]).abs() < 0.012);
        for row in 0..self.h / 2 {
            for col in 0..self.cols {
                let at = row * 2 * self.w + col * 2;
                let four = [at, at + 1, at + self.w, at + self.w + 1].map(|i| self.dots[i]);
                if four == [[0.0; 3]; 4] {
                    continue;
                }
                let four = four.map(tone);
                if four.iter().all(|d| clear(*d)) {
                    continue;
                }
                if !shades.unicode {
                    let bright = four.map(|d| {
                        d.iter().fold(0.0f32, |a, b| a.max(*b)) * 0.75 + (d[0] * 0.3 + d[1] * 0.5 + d[2] * 0.2) * 0.45
                    });
                    let most = bright.iter().fold(0.0f32, |a, b| a.max(*b));
                    let ch = shaped(bright.map(|v| (v * 3.6 - 0.42).round().clamp(0.0, 3.0) as usize));
                    let mean = [0, 1, 2].map(|i| four.iter().map(|d| d[i]).sum::<f32>() / 4.0);
                    let peak = mean.iter().fold(0.01f32, |a, b| a.max(*b));
                    // The shape tells how bright it is, and the ink what colour.
                    let ink = step(mean.map(|v| v / peak * (0.6 + most * 0.6).min(1.0)));
                    c.put(col, row, ch, if plain { Rgb(255, 255, 255) } else { ink });
                    let ground = step([0, 1, 2].map(|i| base[i] + (mean[i] - base[i]).max(0.0) * 0.55));
                    c.at(col, row).into_iter().for_each(|cell| cell.ground = ground);
                    continue;
                }
                if plain {
                    const LEAST: [[f32; 4]; 4] = [
                        [0.10, 0.52, 0.20, 0.62],
                        [0.72, 0.30, 0.82, 0.40],
                        [0.24, 0.66, 0.14, 0.56],
                        [0.86, 0.44, 0.76, 0.34],
                    ];
                    let lit = |k: usize| {
                        four[k][0] * 0.45 + four[k][1] * 0.45 + four[k][2] * 0.1
                            > LEAST[(row * 2 + k / 2) % 4][(col * 2 + k % 2) % 4]
                    };
                    let bits = (0..4).filter(|k| lit(*k)).fold(0, |bits, k| bits | 1 << k);
                    if bits > 0 {
                        c.put(col, row, QUARTERS[bits], Rgb(255, 255, 255));
                    }
                    continue;
                }
                // A cell has two inks. They are those of the two dots that differ most, and each other dot takes the nearer.
                let (mut most, mut two) = (0.0008, None);
                for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
                    let far = apart(four[i], four[j]);
                    if far > most {
                        (most, two) = (far, Some((i, j)));
                    }
                }
                let sum = |d: Ray| d[0] + d[1] + d[2];
                let mut bits = 15;
                if let Some((i, j)) = two {
                    let (ink, under) = if sum(four[i]) >= sum(four[j]) { (i, j) } else { (j, i) };
                    bits = (0..4)
                        .filter(|k| apart(four[*k], four[ink]) <= apart(four[*k], four[under]))
                        .fold(0, |bits, k| bits | 1 << k);
                }
                let mean = |bits: usize| {
                    let these = || (0..4).filter(move |k| bits >> k & 1 == 1);
                    let n = these().count().max(1) as f32;
                    step([0, 1, 2].map(|i| these().map(|k| four[k][i]).sum::<f32>() / n))
                };
                let front = mean(bits);
                let back = if bits == 15 { front } else { mean(15 & !bits) };
                c.put(col, row, QUARTERS[bits], front);
                c.at(col, row).into_iter().for_each(|cell| cell.ground = back);
            }
        }
    }
}

/// The character for four dots of light, each of four strengths: the one whose shape is most like them.
fn shaped(strengths: [usize; 4]) -> char {
    static SIGNS: LazyLock<Vec<char>> =
        LazyLock::new(|| include_str!("light.txt").trim_end_matches('\n').chars().collect());
    let at = strengths.into_iter().fold(0, |at, strength| at * 4 + strength.min(3));
    SIGNS.get(at).copied().unwrap_or(' ')
}

/// Large letters, five dots by seven.
pub fn letters(text: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut at = 0;
    text.chars().flat_map(move |ch| {
        let (wide, rows) = shape(ch);
        let from = at;
        at += wide + 1;
        rows.into_iter().enumerate().flat_map(move |(y, bits)| {
            (0..wide)
                .filter(move |x| bits >> (wide - 1 - x) & 1 == 1)
                .map(move |x| (from + x, y))
        })
    })
}

pub fn width(text: &str) -> usize {
    text.chars().map(|ch| shape(ch).0 + 1).sum::<usize>().saturating_sub(1)
}

fn shape(ch: char) -> (usize, [u8; 7]) {
    match ch {
        '0' => (5, [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
        '1' => (3, [0b010, 0b110, 0b010, 0b010, 0b010, 0b010, 0b111]),
        '2' => (5, [0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111]),
        '3' => (5, [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110]),
        '4' => (5, [0b10010, 0b10010, 0b10010, 0b11111, 0b00010, 0b00010, 0b00010]),
        '5' => (5, [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
        '6' => (5, [0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110]),
        '7' => (5, [0b11111, 0b00001, 0b00010, 0b00100, 0b00100, 0b01000, 0b01000]),
        '8' => (5, [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
        '9' => (5, [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00001, 0b01110]),
        '.' => (1, [0, 0, 0, 0, 0, 0, 1]),
        ',' => (1, [0, 0, 0, 0, 0, 1, 1]),
        'A' => (5, [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
        'S' => (5, [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110]),
        'C' => (5, [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
        'E' => (5, [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
        'D' => (5, [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110]),
        's' => (4, [0, 0, 0b0111, 0b1000, 0b0110, 0b0001, 0b1110]),
        'W' => (5, [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001]),
        'O' => (5, [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
        'N' => (5, [0b10001, 0b11001, 0b11001, 0b10101, 0b10011, 0b10011, 0b10001]),
        _ => (3, [0; 7]),
    }
}
