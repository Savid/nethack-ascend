//! River: time from left to right, the game a line of gold, and every copy a thread that leaves it and ends, or is what it goes on as.

use crate::watch::canvas::{Canvas, Dots, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GRASS, GROUND, LIVE};
use crate::watch::light::{Light, ray};
use crate::watch::moments::Moment;
use crate::watch::motion::{Clock, LATE, Spring, along, glide};
use crate::watch::story::{Fate, Life, Story};
use crate::watch::{art, hud, moments};

pub const SAYS: &str = "the run as one line of gold, and every copy a thread that leaves it";

/// What a thread cools down to.
const COLD: Rgb = Rgb(70, 96, 220);

#[derive(Default)]
pub struct Look {
    clock: Clock,
    /// The depths at the top and at the bottom.
    high: Spring,
    low: Spring,
    /// The picture of a win, once it stands still.
    rest: Option<Canvas>,
}

/// How many seconds lie between the left edge and the head of the line.
const SHOWS: f64 = 5.0;

impl super::Theme for Look {
    fn stands(&self) -> f64 {
        4.0
    }

    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let dt = self.clock.next(story.now);
        // It is shown a moment late, for the line to be seen on its way.
        let now = story.won.unwrap_or(f64::INFINITY).min(story.now - LATE).max(0.0);
        let mut light = Light::new(c.w, c.h);
        let (w, h) = (light.cols as f32, light.h as f32);
        let since = story.won.map(|at| story.now - at);
        if let Some(rest) = self
            .rest
            .as_ref()
            .filter(|r| since.is_some_and(|s| s > 3.1) && (r.w, r.h) == (c.w, c.h))
        {
            *c = rest.clone();
            return;
        }
        // What is seen grows with what there is.
        // What only looks round for a moment moves nothing.
        let stays = |life: &&Life| life.end.min(now) - life.born > 0.4 && now - life.end < 2.0;
        let (mut high, mut low) = (0, 4);
        for depth in story.trail.iter().map(|(_, depth)| *depth) {
            (high, low) = (high.min(depth), low.max(depth));
        }
        for life in story.lives.iter().rev().take(400).filter(stays) {
            (high, low) = (high.min(life.to()), low.max(life.to()));
        }
        let [high, low] = [high, low].map(f32::from);
        let pace = if since.is_some() { 4.5 } else { 7.0 };
        let high = self.high.go(high - 1.0, pace, dt);
        let low = self.low.go(low + 2.0, pace, dt);
        // After a win it draws back till all of the run is in sight, with room for the names of the depths at the left.
        let back = glide(since.unwrap_or(0.0) / 1.3) as f32;
        let wide = (SHOWS as f32) * (now.max(SHOWS) as f32 / SHOWS as f32).powf(back);
        let (left, right) = (11.0 * back, w * (0.86 + 0.11 * back));
        // While it runs it moves by whole columns: what is drawn once stays as it is, does not shimmer, and is not written again.
        let rate = (right - left) / wide;
        let whole = |x: f32| if since.is_none() { x.round() } else { x };
        let x = |t: f64| right + whole(-(now as f32) * rate) + t as f32 * rate;
        let (top, foot) = if c.h >= 34 { (10.0, 10.0) } else { (4.0, 6.0) };
        let y = |d: f32| top + (d - high) / (low - high) * (h - top - foot);
        // The ground, and what lies over it.
        let line = y(0.5);
        for col in 0..light.w {
            if col % 4 < 2 {
                light.most(col as i32, line as i32, ray(GRASS), 0.28);
            }
        }
        let (gold, red) = (ray(GAME), ray(DEAD));
        // How far apart threads lie.
        let open = (h * 0.30).min(26.0) * (1.0 - 0.55 * back);
        let mut dots = Dots::new(c.w, c.h);
        let at = |(x, y): (f32, f32)| (f64::from(x * 2.0), f64::from(y * 2.0));
        // Of more than there are dots, most lie under others.
        let every = (story.lives.len() / 12_000).max(1);
        for (i, life) in story.lives.iter().enumerate() {
            // Nobody says what became of one that was only put aside.
            let still = matches!(life.fate, Fate::Playing | Fate::Waiting);
            let over = !still || since.is_some() || story.now - life.end > 2.0;
            let end = (if over { life.end } else { now }).max(life.born + 0.10).min(now);
            let hidden = i % every > 0 && life.trail.is_empty() && matches!(life.fate, Fate::Back | Fate::Dropped);
            if x(end) < 0.0 || !life.played || life.born >= now || hidden && since.is_some() {
                continue;
            }
            let ago = (now - end).max(0.0) as f32;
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
                    ((0.17 + 0.40 * fresh) * turn) as f32,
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
                let part = (gone / (end - life.born).max(0.01) as f32).min(1.0);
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
        let known = story.trail.partition_point(|(t, _)| *t <= now);
        let here = along(&story.track, now).map_or(1.0, |[depth, ..]| depth);
        let mut way: Vec<(f64, f32)> = story.trail[..known].iter().map(|(t, d)| (*t, f32::from(*d))).collect();
        way.push((now, way.last().map_or(here, |(_, depth)| *depth)));
        way.push((now, here));
        for two in way.windows(2) {
            let ((t0, d0), (t1, d1)) = (two[0], two[1]);
            let (a, b, z) = ((x(t0), y(d0)), (x(t1), y(d0)), y(d1));
            if b.0 < -2.0 {
                continue;
            }
            for off in [-0.5, 0.5] {
                light.line((a.0, a.1 + off), (b.0, b.1 + off), gold, 0.95);
                light.line((b.0 + off / 2.0, b.1), (b.0 + off / 2.0, z), gold, 0.95);
            }
        }
        let head = (x(now), y(here));
        light.glow(head.0, head.1, 5.0, gold, 0.35);
        light.glow(head.0, head.1, 1.1, [1.0; 3], 0.6);
        light.show(c, GROUND, shades);
        dots.over(c);
        // The depths, at the left edge where nothing goes on any more.
        let shown = since.map_or(1.0, |s| if s < 0.4 { 1.0 - s * 2.5 } else { (s - 1.0) * 3.0 });
        for d in [-4i16, 1, 10, 20, 30, 40, 50] {
            let row = y(f32::from(d)) as usize / 2;
            // On a small screen the words of a win stand there.
            let after = since.is_some_and(|s| s > 0.4);
            if after && c.w < 120 && d > 10 {
                break;
            }
            if (!after || d < 10) && f32::from(d) < low - 1.0 && f32::from(d) > high && row + 3 < c.h && shown > 0.0 {
                let name = match d {
                    -4 => "the gods".to_owned(),
                    1 => "surface".to_owned(),
                    _ => story.place_at(d).within(12).to_owned(),
                };
                let x = if after { 1 } else { c.w - 1 - name.len() };
                hud::over(c, x, row, &name, GROUND.toward(FAINT, shown), false);
            }
        }
        hud::draw(
            c,
            story,
            shades,
            None,
            "Gold is the game, each thread a copy that left it",
        );
        let large = c.w >= 120 && c.h >= 34;
        // Pictures stand where the line is not: over it, or under it while it was high not long ago.
        let taken = story.when("amulet").unwrap_or(now);
        let under = story.depth(taken - 0.7 * SHOWS) * 2 < story.trail.iter().map(|(_, d)| *d).max().unwrap_or(1);
        let tall = if large { 13 } else { 8 };
        let top = if under { c.h - 21 } else { 3 };
        moments::show(
            c,
            story,
            &moments::Places {
                heart: (head.0 as usize, (head.1 / 2.0) as usize),
                title: if large { (4, c.h - 13) } else { (3, c.h - 11) },
                across: if large { 2 } else { 1 },
                amulet: if large { &art::AMULET_30 } else { &art::AMULET_20 },
                dive: if large { &art::DIVE_30 } else { &art::DIVE_20 },
                moment: match (moments::moment(story), large) {
                    // The dive is under where it came from.
                    (Some((Moment::Dive, t, _)), _) => {
                        let from = y(f32::from(story.depth(t - 0.05))) as usize / 2;
                        (if large { 30 } else { 4 }, (from + 4).min(c.h - tall - 5))
                    }
                    (_, true) => (30, if under { c.h - tall - 5 } else { 5 }),
                    (_, false) => (4, if under { c.h - tall - 3 } else { 2 }),
                },
                worlds: large.then_some(((6, top), 2)),
                altar: if large {
                    ((6, top), &art::ALTAR_40)
                } else {
                    ((4, if under { c.h - 11 } else { 2 }), &art::ALTAR_20)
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
                    hero: if large { (3, c.h - 24) } else { (1, c.h - 12) },
                    heroes: if large { &art::HEROES_34 } else { &art::HEROES_16 },
                    ring: None,
                    words: if large {
                        (40, (c.h - 23).max(15))
                    } else {
                        (18, c.h - 11)
                    },
                    across: if large { 2 } else { 1 },
                    beside: !large,
                },
            );
        }
        if since.is_some_and(|s| s > 3.0) {
            self.rest = Some(c.clone());
        }
    }
}
