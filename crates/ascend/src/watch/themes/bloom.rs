//! Bloom: a dot for each copy that was ever made. The newest open in the middle and push all others outward.

use crate::watch::canvas::{Area, Canvas, Rgb, Shades};
use crate::watch::ink::{DEAD, FAINT, GAME, GROUND, INKS, LIVE};
use crate::watch::light::{Light, Ray, ray};
use crate::watch::story::{COLS, Fate, Story};
use crate::watch::words::place;
use crate::watch::{art, hud, moments};

pub const SAYS: &str = "a dot for every copy, the newest in the middle: a flower of thousands";

/// The turn from one seed of a sunflower to the next.
const GOLDEN: f32 = 2.399_963_2;

#[derive(Default)]
pub struct Look {
    /// How many dots there are, as it grows, and how far apart they lie.
    n: f32,
    gap: f32,
    last: f64,
    /// The last picture. It turns slowly, and half as many are enough.
    shown: Option<(f64, Canvas)>,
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
        if let Some((at, shown)) = &self.shown
            && now - at < 0.07
            && (shown.w, shown.h) == (c.w, c.h)
        {
            *c = shown.clone();
            return;
        }
        let dt = if self.last > 0.0 {
            (now - self.last).clamp(0.0, 0.2) as f32
        } else {
            9.0
        };
        self.last = now;
        let since = story.won.map(|at| (now - at) as f32);
        let beside = c.w >= 60;
        let wide = if beside { (c.h * 2 + 2).min(c.w * 62 / 100) } else { c.w };
        let mut light = Light::new(c.w, c.h);
        let h = light.h as f32;
        let all = story.lives.len() as f32;
        let part = 1.0 - (-dt * 9.0).exp();
        self.n += (all - self.n) * part;
        let most = (h.min(wide as f32) / 2.0) - 1.0;
        let gap = (most / self.n.max(1.0).sqrt()).min(1.9);
        self.gap += (gap - self.gap) * part;
        let mid = (c.w as f32 - wide as f32 / 2.0, h / 2.0);
        let turn = now as f32 * 0.10;
        let hole = most * 0.74 * since.map_or(0.0, |s| (s * 3.0).min(1.0));
        let (gold, teal, red) = (ray(GAME), ray(LIVE), ray(DEAD));
        for (i, life) in story.lives.iter().enumerate() {
            let back = self.n - i as f32 - 0.5;
            if back < 0.0 {
                continue;
            }
            // After a win they make room in the middle.
            let far = self.gap * back.sqrt();
            let far = (hole * hole + far * far * (1.0 - hole * hole / (most * most))).sqrt();
            let angle = i as f32 * GOLDEN + turn;
            let (x, y) = (mid.0 + far * angle.cos(), mid.1 + far * angle.sin());
            let ago = (now - life.end) as f32;
            let fresh = (1.0 - ago * 1.6).max(0.0);
            // As many share a dot as there are, and each gives its part.
            let share = (self.gap * self.gap * std::f32::consts::PI * 0.95).min(1.0);
            match life.fate {
                Fate::Waiting => light.spark(x, y, teal, 0.35),
                Fate::Playing => light.spark(x, y, [0.55, 1.0, 0.95], share.max(0.5)),
                Fate::Kept => {
                    light.bead(x, y, gold, 1.0);
                    light.glow(x, y, 1.0 + 2.0 * fresh, gold, 0.10 + 0.6 * fresh);
                }
                Fate::Died => {
                    light.bead(x, y, red, 1.0);
                    light.glow(x, y, 1.0 + 1.5 * fresh, red, 0.12 + 0.7 * fresh);
                }
                Fate::Back | Fate::Dropped => {
                    let own = of_depth(life.to());
                    let ink = [0, 1, 2].map(|k| own[k] * (1.0 - fresh) + teal[k] * fresh);
                    light.spark(x, y, ink, share * (0.75 + 0.5 * fresh));
                }
            }
        }
        light.show(c, GROUND, shades);
        let climbs = story.reached.iter().any(|(goal, t)| goal == "amulet" && now - t > 0.4);
        if beside && since.is_none() && !climbs && c.h >= 24 {
            let w = (c.w - wide).min(60) - 4;
            let high = if c.h >= 34 { 13 } else { 7 };
            let y = if c.h >= 34 { 7 } else { 3 };
            near(c, Area::new(2, y, w, high), story);
        }
        hud::draw(c, story, shades, false);
        let large = c.w >= 120 && c.h >= 34;
        moments::show(
            c,
            story,
            &moments::Places {
                heart: (mid.0 as usize, c.h / 2),
                title: if large { (10, 25) } else { (1, 13) },
                across: 1,
                amulet: if large { &art::AMULET_30 } else { &art::AMULET_20 },
                dive: if large { &art::DIVE_30 } else { &art::DIVE_20 },
                moment: if large { (12, 22) } else { (5, 12) },
                worlds: large.then_some(((6, 7), 2)),
                altar: if large {
                    ((6, 7), &art::ALTAR_40)
                } else {
                    ((3, 13), &art::ALTAR_20)
                },
                instead: true,
            },
        );
        if let Some(since) = since {
            // The one that made it stands in the middle of all that did not.
            let (wide, high) = if large { (46, 32) } else { (24, 17) };
            moments::win(
                c,
                story,
                f64::from(since),
                &moments::Win {
                    hero: ((mid.0 as usize).saturating_sub(wide / 2), (c.h + 2 - high) / 2),
                    heroes: if large { &art::HEROES_46 } else { &art::HEROES_24 },
                    ring: Some((mid.0, mid.1, hole)),
                    words: if large { (6, c.h / 2 - 12) } else { (3, c.h / 2 - 9) },
                    across: if large { 2 } else { 1 },
                    beside: false,
                },
            );
        }
        self.shown = Some((now, c.clone()));
    }
}

/// The real screen round the hero, fading out at its edges.
fn near(c: &mut Canvas, area: Area, story: &Story) {
    let (Some(screen), Some((x, y))) = (&story.screen, story.game.at) else {
        return;
    };
    let Area { x: left, y: top, w, h } = area;
    let from_x = usize::from(x).saturating_sub(w / 2).min(COLS - w.min(COLS));
    let from_y = usize::from(y).saturating_sub(h / 2).clamp(1, 22 - h.min(21));
    for row in 0..h {
        for col in 0..w {
            let g = screen[from_y + row][from_x + col];
            if g.ch != ' ' {
                c.put(
                    left + col,
                    top + row,
                    g.ch,
                    INKS[usize::from(g.ink.min(16))].toward(GROUND, 0.25),
                );
            }
        }
    }
    let (hx, hy) = (left + usize::from(x) - from_x, top + usize::from(y) - from_y);
    c.bold(hx, hy, "@", GAME);
    c.at(hx, hy).into_iter().for_each(|k| k.filled = true);
    let name = format!(" {} ", place(story.game.depth));
    c.text(left, top + h, &format!("{:─<w$}", ""), FAINT.toward(GROUND, 0.6));
    c.text(left + w - name.len() - 1, top + h, &name, GAME);
}
