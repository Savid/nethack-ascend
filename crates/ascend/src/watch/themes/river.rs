//! River: time from left to right, the game a line of gold, and every copy a thread that leaves it and ends, or is what it goes on as.

use crate::watch::canvas::{Canvas, Dots, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GRASS, GROUND, LIVE};
use crate::watch::light::{Light, ray};
use crate::watch::story::{Fate, Story};
use crate::watch::{art, hud, moments};

pub const SAYS: &str = "the run as one line of gold, and every copy a thread that leaves it";

/// What a thread cools down to.
const COLD: Rgb = Rgb(70, 96, 220);

#[derive(Default)]
pub struct Look {
    /// The depths at the top and at the bottom, and the seconds from left to right.
    high: f32,
    low: f32,
    wide: f32,
    last: f64,
    /// The picture of a win, once it stands still.
    rest: Option<Canvas>,
}

impl super::Theme for Look {
    fn stands(&self) -> f64 {
        4.0
    }

    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let now = story.won.unwrap_or(story.now);
        let dt = if self.last > 0.0 {
            (story.now - self.last).clamp(0.0, 0.2) as f32
        } else {
            9.0
        };
        self.last = story.now;
        let mut light = Light::new(c.w, c.h);
        let (w, h) = (light.cols as f32, light.h as f32);
        let since = story.won.map(|at| story.now - at);
        if let Some(rest) = self
            .rest
            .as_ref()
            .filter(|r| since.is_some_and(|s| s > 2.6) && (r.w, r.h) == (c.w, c.h))
        {
            *c = rest.clone();
            return;
        }
        // What is seen grows with what there is.
        let shown = story.lives.iter().rev().take(400);
        let (mut high, mut low) = (0.0f32, 4.0f32);
        for (_, d) in &story.trail {
            (high, low) = (high.min(f32::from(*d)), low.max(f32::from(*d)));
        }
        for life in shown {
            (high, low) = (high.min(f32::from(life.to())), low.max(f32::from(life.to())));
        }
        let part = 1.0 - (-dt * 5.0).exp();
        self.high += (high - 1.0 - self.high) * part;
        self.low += (low + 2.0 - self.low) * part;
        let wide = if since.is_some() { now as f32 } else { 3.6 };
        self.wide += (wide - self.wide) * if since.is_some() { 1.0 - (-dt * 2.5).exp() } else { part };
        let right = w * 0.86;
        let right = if since.is_some() {
            right + (w * 0.97 - right) * (since.unwrap_or(0.0) as f32).min(1.0)
        } else {
            right
        };
        // After a win there is room for the names of the depths at the left.
        let left = 11.0 * since.map_or(0.0, |s| (s as f32).min(1.0));
        let x = |t: f64| right - (now - t) as f32 / self.wide * (right - left);
        let (top, foot) = if c.h >= 34 { (10.0, 10.0) } else { (4.0, 6.0) };
        let y = |d: f32| top + (d - self.high) / (self.low - self.high) * (h - top - foot);
        // The ground, and what lies over it.
        let line = y(0.5);
        for col in 0..light.w {
            if col % 4 < 2 {
                light.most(col as i32, line as i32, ray(GRASS), 0.28);
            }
        }
        let (gold, red) = (ray(GAME), ray(DEAD));
        // How far apart threads lie.
        let open = (h * 0.30).min(26.0) * if since.is_some() { 0.45 } else { 1.0 };
        let mut dots = Dots::new(c.w, c.h);
        let at = |(x, y): (f32, f32)| (f64::from(x * 2.0), f64::from(y * 2.0));
        // Of more than there are dots, most lie under others.
        let every = (story.lives.len() / 12_000).max(1);
        for (i, life) in story.lives.iter().enumerate() {
            // Nobody says what became of one that was only put aside.
            let still = matches!(life.fate, Fate::Playing | Fate::Waiting);
            let over = !still || since.is_some() || story.now - life.end > 2.0;
            let end = (if over { life.end } else { now }).max(life.born + 0.10);
            let hidden = i % every > 0 && life.trail.is_empty() && matches!(life.fate, Fate::Back | Fate::Dropped);
            if x(end) < 0.0 || !life.played || hidden && since.is_some() {
                continue;
            }
            let ago = (story.now - end).max(0.0) as f32;
            let side = (life.i as f32 + 0.5) / life.of as f32 * 2.0 - 1.0;
            let fresh = f64::from((1.0 - ago * 2.5).max(0.0));
            let (ink, weight) = match life.fate {
                Fate::Kept => (GAME, 5),
                Fate::Died => (DEAD, 4),
                _ if !over => (LIVE, 3),
                _ => (LIVE.toward(GROUND, 0.66 - 0.4 * fresh), 1),
            };
            // Threads of one set take turns to be bright, for an eye to tell them apart.
            let turn = 0.72 + 0.28 * (life.i % 3 % 2) as f64;
            let (thread, much) = match life.fate {
                Fate::Kept => (ray(GAME), 0.35 + 0.5 * fresh as f32),
                Fate::Died => (ray(DEAD), 0.9),
                _ => (
                    ray(LIVE.toward(COLD, 0.75 * (1.0 - fresh))),
                    ((0.24 + 0.36 * fresh) * turn) as f32,
                ),
            };
            let spread = side * open * (0.35 + 0.65 * (life.of as f32 / 60.0).min(1.0));
            // Those that went to other levels are drawn finer, over the rest.
            let far = life.trail.iter().any(|(_, d)| (d - life.from).abs() > 3);
            let stayed = vec![(life.born, life.from)];
            let trail = if life.trail.is_empty() { &stayed } else { &life.trail };
            let mut points = Vec::new();
            for (k, (t, d)) in trail.iter().enumerate() {
                let next = trail.get(k + 1).map_or(end, |n| n.0);
                let steps = if k == 0 { 7 } else { 2 };
                points.extend((0..=steps).map(|i| (t + (next - t).max(0.0) * f64::from(i) / f64::from(steps), *d)));
            }
            let mut before = None;
            for (t, d) in points {
                let gone = (t - life.born).max(0.0) as f32;
                // It leaves the line steeply, and then runs beside it. The one it goes on as comes back.
                let away = 1.0 - (-gone * 9.0).exp();
                let part = (gone / (end - life.born) as f32).min(1.0);
                let back = if life.fate == Fate::Kept {
                    1.0 - part.powi(3)
                } else {
                    1.0
                };
                let point = (x(t), y(f32::from(d)) + spread * away * back);
                if let Some(before) = before {
                    if far {
                        dots.line(at(before), at(point), ink, weight);
                    } else {
                        light.line(before, point, thread, much);
                    }
                }
                before = Some(point);
            }
            if let Some((px, py)) = before {
                match life.fate {
                    _ if !over => light.spark(px, py, [0.75, 1.0, 0.95], 0.55),
                    Fate::Died => light.glow(px, py, 1.0, red, 0.9),
                    _ => {}
                }
            }
        }
        // The game itself, over all of them.
        let mut trail: Vec<(f64, i16)> = story.trail.clone();
        trail.extend(story.trail.last().map(|(_, d)| (now, *d)));
        for two in trail.windows(2) {
            let ((t0, d0), (t1, d1)) = (two[0], two[1]);
            let (a, b, z) = ((x(t0), y(f32::from(d0))), (x(t1), y(f32::from(d0))), y(f32::from(d1)));
            if b.0 < -2.0 {
                continue;
            }
            for off in [-0.5, 0.5] {
                light.line((a.0, a.1 + off), (b.0, b.1 + off), gold, 0.95);
                light.line((b.0 + off / 2.0, b.1), (b.0 + off / 2.0, z), gold, 0.95);
            }
        }
        let head = (x(now), y(f32::from(story.game.depth)));
        light.glow(head.0, head.1, 5.0, gold, 0.35);
        light.glow(head.0, head.1, 1.1, [1.0; 3], 0.6);
        light.show(c, GROUND, shades);
        dots.over(c);
        // The depths, at the left edge where nothing goes on any more.
        for d in [-4i16, 1, 10, 20, 30, 40, 50] {
            let row = y(f32::from(d)) as usize / 2;
            // On a small screen the words of a win stand there.
            if since.is_some() && c.w < 120 && d > 10 {
                break;
            }
            if (since.is_none() || d < 10)
                && f32::from(d) < self.low - 1.0
                && f32::from(d) > self.high
                && row + 3 < c.h
                && since.is_none_or(|s| s > 0.6)
            {
                let name = match d {
                    -4 => "the gods".to_owned(),
                    1 => "surface".to_owned(),
                    _ => format!("level {d}"),
                };
                let x = if since.is_some() { 1 } else { c.w - 1 - name.len() };
                hud::over(c, x, row, &name, FAINT, false);
            }
        }
        hud::draw(c, story, shades, false);
        let large = c.w >= 120 && c.h >= 34;
        let low = head.1 / 2.0 > c.h as f32 / 2.0;
        moments::show(
            c,
            story,
            &moments::Places {
                heart: (head.0 as usize, (head.1 / 2.0) as usize),
                title: if large { (4, c.h - 13) } else { (3, c.h - 11) },
                across: if large { 2 } else { 1 },
                amulet: if large { &art::AMULET_30 } else { &art::AMULET_20 },
                dive: if large { &art::DIVE_30 } else { &art::DIVE_20 },
                // Over the line where it lies low, else under it.
                moment: (
                    if large { 30 } else { 4 },
                    if low && !moments::moment(story).is_some_and(|m| m.0 == moments::Moment::Dive) {
                        if large { 5 } else { 2 }
                    } else {
                        let i = story.trail.len().saturating_sub(1);
                        let old = story.trail[..i]
                            .iter()
                            .rev()
                            .find(|(t, _)| now - t > 0.9)
                            .map_or(1.0, |(_, d)| f32::from(*d));
                        (y(old) as usize / 2 + 4).min(c.h - if large { 18 } else { 11 })
                    },
                ),
                worlds: large.then_some(((24, 3), 2)),
                altar: if large {
                    ((24, 3), &art::ALTAR_40)
                } else {
                    ((4, 2), &art::ALTAR_20)
                },
                instead: true,
            },
        );
        if let Some(since) = since {
            moments::win(
                c,
                story,
                since,
                &moments::Win {
                    hero: if large { (3, c.h - 25) } else { (1, c.h - 12) },
                    heroes: if large { &art::HEROES_34 } else { &art::HEROES_16 },
                    ring: None,
                    words: if large { (40, c.h - 23) } else { (18, c.h - 11) },
                    across: if large { 2 } else { 1 },
                    beside: !large,
                },
            );
        }
        if since.is_some_and(|s| s > 2.5) {
            self.rest = Some(c.clone());
        }
    }
}
