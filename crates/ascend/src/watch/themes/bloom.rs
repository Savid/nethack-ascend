//! Bloom: a dot for each copy that was ever made. The newest open in the middle and push all others outward.

use crate::watch::canvas::{Area, Canvas, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GROUND, INKS, LIVE};
use crate::watch::light::{Light, Ray, ray};
use crate::watch::motion::{Clock, Spring, glide};
use crate::watch::story::{COLS, Fate, Story};
use crate::watch::{art, hud, moments};

pub const SAYS: &str = "a dot for every copy, the newest in the middle: a flower of thousands";

/// The turn from one seed of a sunflower to the next.
const GOLDEN: f32 = 2.399_963_2;

#[derive(Default)]
pub struct Look {
    clock: Clock,
    /// How many dots there are, as it grows.
    n: Spring,
    /// The level whose map is shown, and the column and row it begins at.
    depth: i16,
    from: [Spring; 2],
}

/// The colour of a depth: the first levels sea, the deep violet, the sky pale.
fn of_depth(d: i16) -> Ray {
    let mix = |a: Rgb, b: Rgb, part: f64| ray(a.toward(b, part));
    match d {
        ..=0 => [0.75, 0.80, 1.0],
        1..=12 => mix(Rgb(24, 130, 140), Rgb(40, 100, 190), f64::from(d) / 12.0),
        13..=27 => mix(Rgb(50, 80, 210), Rgb(90, 60, 200), f64::from(d - 12) / 15.0),
        _ => mix(Rgb(130, 50, 190), Rgb(205, 60, 190), f64::from(d - 27) / 20.0),
    }
}

impl super::Theme for Look {
    fn stands(&self) -> f64 {
        4.0
    }

    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let now = story.now;
        let dt = self.clock.next(now);
        let since = story.won.map(|at| (now - at) as f32);
        let beside = c.w >= 60;
        let wide = if beside { (c.h * 2 + 2).min(c.w * 62 / 100) } else { c.w };
        let mut light = Light::new(c.w, c.h);
        let h = light.h as f32;
        // A hero that plays without copies has a dot for each step it took.
        let alone = !story.hero.rules.copies;
        let seeds = if alone { story.track.len() } else { story.lives.len() };
        let seed = |i: usize| {
            if alone {
                story.track.get(i).map(|(at, depth, ..)| (Fate::Back, *depth, *at))
            } else {
                story.lives.get(i).map(|life| (life.fate, life.to(), life.end))
            }
        };
        let n = self.n.go(seeds as f32, 9.0, dt);
        let most = (h.min(wide as f32) / 2.0) - 1.0;
        // How far apart they lie: as far as there is room for.
        let gap = (most / n.max(1.0).sqrt()).min(if alone { 3.0 } else { 1.9 });
        let mid = (c.w as f32 - wide as f32 / 2.0, h / 2.0);
        // After a win they make room for who did it, and begin to turn.
        let hole = most * 0.74 * glide(f64::from(since.unwrap_or(0.0)) / 0.9) as f32;
        let turn = since.map_or(0.0, |s| 0.14 * s * s / (s + 0.8));
        let squeezed = 1.0 - hole * hole / (most * most);
        let (gold, teal, red) = (ray(GAME), ray(LIVE), ray(DEAD));
        // Where many lie as close as the dots of the screen, each of those shows the one that is there.
        let dense = ((0.95 - gap) * 5.0).clamp(0.0, 1.0);
        // The nearer they are pressed together, the brighter they are.
        let bright = 0.8 + 0.7 * hole / most;
        if dense > 0.0 {
            for y in 0..light.h {
                for x in 0..light.w {
                    let (dx, dy) = ((x as f32 + 0.5) / 2.0 - mid.0, y as f32 + 0.5 - mid.1);
                    let far = dx * dx + dy * dy - hole * hole;
                    let back = far / squeezed / (gap * gap);
                    if back < 0.0 || back >= n {
                        continue;
                    }
                    let Some((fate, depth, end)) = seed((n - back) as usize) else {
                        continue;
                    };
                    let fresh = (1.0 - (now - end) as f32 * 1.6).clamp(0.0, 1.0);
                    let own = match fate {
                        Fate::Waiting | Fate::Playing => teal,
                        _ => of_depth(depth),
                    };
                    light.dots[y * light.w + x] =
                        [0, 1, 2].map(|k| (own[k] * (1.0 - fresh) + teal[k] * fresh) * bright * dense);
                }
            }
        }
        for (i, (fate, depth, end)) in (0..seeds).filter_map(|i| Some((i, seed(i)?))) {
            let back = n - i as f32 - 0.5;
            let marked = matches!(fate, Fate::Kept | Fate::Died | Fate::Playing);
            if back < 0.0 || dense >= 1.0 && !marked {
                continue;
            }
            let far = (hole * hole + gap * gap * back * squeezed).sqrt();
            let angle = i as f32 * GOLDEN + turn;
            let (x, y) = (mid.0 + far * angle.cos(), mid.1 + far * angle.sin());
            let fresh = (1.0 - (now - end) as f32 * 1.6).max(0.0);
            match fate {
                Fate::Waiting => light.spark(x, y, teal, 0.35 * (1.0 - dense)),
                Fate::Playing => light.spark(x, y, [0.55, 1.0, 0.95], 1.0 - 0.5 * dense),
                Fate::Kept => {
                    light.bead(x, y, gold, 1.0);
                    light.glow(x, y, 1.0 + 2.0 * fresh, gold, 0.10 + 0.6 * fresh);
                }
                Fate::Died => {
                    light.bead(x, y, red, 1.0);
                    light.glow(x, y, 1.0 + 1.5 * fresh, red, 0.12 + 0.7 * fresh);
                }
                Fate::Back | Fate::Dropped => {
                    let own = of_depth(depth);
                    let ink = [0, 1, 2].map(|k| own[k] * (1.0 - fresh) + teal[k] * fresh);
                    light.spark(x, y, ink, (0.75 + 0.5 * fresh) * (1.0 - dense));
                }
            }
        }
        if alone && since.is_none() {
            // It stands in the middle of all that it did.
            light.glow(mid.0, mid.1, 3.0, gold, 0.7);
        }
        light.show(c, GROUND, shades);
        // The game's own map makes room for the four worlds, and for the win.
        let ends = story.when("amulet").map(|t| t + 0.3).or(story.won);
        let stays = ends.map_or(1.0, |t| 1.0 - (now - t) * 4.0);
        if beside && stays > 0.0 {
            let w = (c.w - wide).min(60) - 4;
            let (y, high) = if c.h >= 34 { (7, 13) } else { (3, 7) };
            self.near(c, Area::new(2, y, w, high), story, dt, stays);
        }
        hud::draw(
            c,
            story,
            shades,
            None,
            "Each dot a copy: gold went on, red died, violet is deep",
        );
        let large = c.w >= 120 && c.h >= 34;
        let (amulet, dive) = if large && c.h >= 40 {
            (&art::AMULET_12, &art::DIVE_12)
        } else {
            (&art::AMULET_8, &art::DIVE_8)
        };
        moments::show(
            c,
            story,
            &moments::Places {
                heart: (mid.0 as usize, c.h / 2),
                title: if large { (10, (c.h - 12).min(25)) } else { (1, 13) },
                across: 1,
                amulet,
                dive,
                moment: if large {
                    (12, (c.h - amulet.h - 5).min(22))
                } else {
                    (5, 12)
                },
                worlds: large.then_some(((6, 7), 2)),
                altar: if large {
                    ((6, 7), &art::ALTAR_17)
                } else {
                    ((3, 13), &art::ALTAR_8)
                },
                instead: true,
            },
        );
        if let Some(since) = since {
            // The one that made it stands in the middle of all that did not.
            let room = c.w - wide;
            let across = if large && room >= 46 { 2 } else { 1 };
            let left = room.saturating_sub(23 * across) / 2;
            let heroes = if large {
                (&art::HEROES_32, 32)
            } else {
                (&art::HEROES_17, 17)
            };
            let wide = art::hero(story, heroes.0).map_or(0, |hero| hero.w);
            moments::win(
                c,
                story,
                f64::from(since),
                &moments::Win {
                    hero: ((mid.0 as usize).saturating_sub(wide / 2), (c.h + 2 - heroes.1) / 2),
                    heroes: heroes.0,
                    ring: Some((mid.0, mid.1, hole)),
                    words: (left, if large { c.h / 2 - 12 } else { c.h / 2 - 9 }),
                    across,
                    beside: false,
                },
            );
        }
    }
}

impl Look {
    /// The real screen round the hero, which it follows. Another level comes out of the dark.
    fn near(&mut self, c: &mut Canvas, area: Area, story: &Story, dt: Option<f32>, stays: f64) {
        let (Some(screen), Some((x, y))) = (&story.screen, story.game.at) else {
            return;
        };
        let Area { x: left, y: top, w, h } = area;
        let depth = story.game.depth;
        let stands = story.trail.iter().rev().take_while(|(_, d)| *d == depth);
        let since = stands.last().map_or(0.0, |(t, _)| *t);
        let shown = glide((story.now - since) * 3.5 + 0.2) * stays;
        let dt = dt.filter(|_| self.depth == depth);
        self.depth = depth;
        let goal = [
            usize::from(x).saturating_sub(w / 2).min(COLS - w.min(COLS)),
            usize::from(y).saturating_sub(h / 2).clamp(1, 22 - h.min(21)),
        ];
        let [from_x, from_y] = [0, 1].map(|i| self.from[i].go(goal[i] as f32, 8.0, dt).round().max(0.0) as usize);
        for (row, col) in (0..h).flat_map(|row| (0..w).map(move |col| (row, col))) {
            let Some(g) = screen.get(from_y + row).and_then(|line| line.get(from_x + col)) else {
                continue;
            };
            if g.ch != ' ' {
                let ink = INKS[usize::from(g.ink.min(16))];
                c.put(left + col, top + row, g.ch, GROUND.toward(ink, 0.75 * shown));
            }
        }
        // While the map moves it may be past the edge.
        let (col, row) = (usize::from(x).wrapping_sub(from_x), usize::from(y).wrapping_sub(from_y));
        if col < w && row < h && shown > 0.5 {
            c.bold(left + col, top + row, "@", GAME);
            c.at(left + col, top + row).into_iter().for_each(|k| k.filled = true);
        }
        let name = format!(" {} ", story.place(depth, story.game.level).full);
        let line = GROUND.toward(FAINT, 0.4 * stays);
        c.text(left, top + h, &format!("{:─<w$}", ""), line);
        c.text(
            left + w - name.chars().count() - 1,
            top + h,
            &name,
            GROUND.toward(GAME, shown),
        );
    }
}
