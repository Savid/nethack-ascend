//! Drop: the dungeon as it is, floor under floor, and all copies in it as sparks.

use std::rc::Rc;

use crate::watch::canvas::{Canvas, Shades};
use crate::watch::ink::{DEAD, GAME, GROUND, INKS, LIVE};
use crate::watch::light::{Light, Ray, ray};
use crate::watch::story::{COLS, Fate, Glyph, MAP, Story};
use crate::watch::{art, hud, moments};

pub const SAYS: &str = "you fall through the dungeon itself, and climb back out of it";

/// The middle of a map, in steps of its columns: a row is as high as two columns are wide.
const MID: (f32, f32) = (40.0, 22.0);
const WHITE: Ray = [1.0, 1.0, 1.0];

/// What a square is made of: its colour, how much of what is under it that hides, and how high it stands.
#[derive(Clone, Copy, Default)]
struct Stuff {
    ink: Ray,
    hides: f32,
    high: u8,
}

fn stuff(g: Glyph) -> Stuff {
    let of = |ink: Ray, hides: f32, high: u8| Stuff { ink, hides, high };
    let own = INKS[usize::from(g.ink.min(16))];
    match (g.ch, g.ink) {
        (' ', _) => Stuff::default(),
        ('|' | '-', 4) | ('+', 4) => of([0.80, 0.48, 0.18], 0.9, 2),
        ('|' | '-', _) => of([0.30, 0.38, 0.68], 0.95, 3),
        ('.', _) => of([0.075, 0.10, 0.19], 0.72, 0),
        ('#', 2 | 10) => of([0.12, 0.40, 0.18], 0.8, 1),
        ('#', _) => of([0.15, 0.18, 0.28], 0.7, 0),
        ('}', 2 | 10) => of([0.72, 0.17, 0.05], 0.9, 0),
        ('}', _) => of([0.06, 0.20, 0.55], 0.85, 0),
        ('{', _) => of([0.25, 0.60, 1.0], 0.9, 1),
        ('<' | '>', _) => of([0.75, 0.75, 0.82], 0.9, 0),
        ('_', _) => of([0.85, 0.85, 0.95], 0.95, 1),
        ('^', _) => of([0.45, 0.16, 0.45], 0.8, 0),
        _ => {
            let r = ray(own);
            of([r[0] * 0.42, r[1] * 0.42, r[2] * 0.42], 0.8, 1)
        }
    }
}

#[derive(Default)]
pub struct Look {
    /// The depth that is looked at, how many levels are seen round it, and the turn of the view.
    eye: f32,
    span: f32,
    last: f64,
    lean: [f32; 2],
    /// How far the dungeon makes room at one side for what else is shown.
    aside: f32,
}

struct Eye {
    pos: Ray,
    ahead: Ray,
    right: Ray,
    up: Ray,
    /// How far a dot on the picture is from the eye.
    lens: f32,
    mid: (f32, f32),
}

fn dot(a: Ray, b: Ray) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl Eye {
    fn sees(&self, p: Ray) -> Option<(f32, f32)> {
        let v = [p[0] - self.pos[0], p[1] - self.pos[1], p[2] - self.pos[2]];
        let far = dot(v, self.ahead);
        (far > 4.0).then(|| {
            let k = self.lens / far;
            (self.mid.0 + dot(v, self.right) * k, self.mid.1 - dot(v, self.up) * k)
        })
    }
}

fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

impl super::Theme for Look {
    fn stands(&self) -> f64 {
        4.0
    }

    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let now = story.now;
        let dt = if self.last > 0.0 {
            (now - self.last).clamp(0.0, 0.2) as f32
        } else {
            1.0
        };
        self.last = now;
        let won = story.won.map(|at| now - at);
        let depths = story.track.iter().map(|t| t.1);
        let (top, bottom) = (depths.clone().min().unwrap_or(1), depths.max().unwrap_or(1));
        // What there is to see: the game, or all of its copies while it waits for them.
        let here = f32::from(story.game.depth);
        let (mut from, mut to) = (here, here);
        if story.waits()
            || story
                .focus()
                .is_some_and(|s| s.copies.iter().any(|k| (k.stand.depth - story.game.depth).abs() > 2))
        {
            for copy in story
                .focus()
                .into_iter()
                .flat_map(|s| &s.copies)
                .filter(|k| k.fate == Fate::Playing)
            {
                (from, to) = (
                    from.min(f32::from(copy.stand.depth)),
                    to.max(f32::from(copy.stand.depth)),
                );
            }
        }
        let (mut eye, mut span) = ((from + to) / 2.0, to - from);
        // Up it goes: all of the way is in sight, till the end.
        let whole = won.is_some() || story.when("amulet").is_some_and(|t| now - t > 0.25);
        if whole {
            let top = top.min(-4);
            (eye, span) = (f32::from(top + bottom) / 2.0, f32::from(bottom - top));
        }
        let pace = if won.is_some() { 6.0 } else { 8.0 };
        let part = 1.0 - (-dt * pace).exp();
        self.eye += (eye - self.eye) * part;
        self.span += (span - self.span) * part;

        let mut light = Light::new(c.w, c.h);
        let (w, h) = (light.cols as f32, light.h as f32);
        // Far off, the floors lie closer.
        let far = ease(self.span / 14.0);
        let gap = 17.0 + (2.35 - 17.0) * far;
        let pitch = 0.92 + (0.40 - 0.92) * far;
        let slow = now as f32;
        let turn =
            0.16 * (slow * 0.35).sin() * (1.0 - far) + far * (0.30 + 0.34 * (won.unwrap_or(0.0) as f32 * 0.7).sin());
        let (s, k) = (turn.sin(), turn.cos());
        let (q, p) = (pitch.sin(), pitch.cos());
        let tall = self.span * gap * p + 44.0 * q + 12.0 + 26.0 * far;
        let wide = 84.0;
        let scale = (w / wide).min(h * 0.94 / tall);
        let away = 190.0 + 2.0 * tall * far;
        let ahead = [s * p, -k * p, -q];
        // It leans to where the hero is.
        let lean = story
            .game
            .at
            .map_or([0.0; 2], |(x, y)| [f32::from(x) - MID.0, f32::from(y) * 2.0 - MID.1]);
        self.lean = [0, 1].map(|i| self.lean[i] + (lean[i] * 0.3 * (1.0 - far) - self.lean[i]) * part);
        let aim = [MID.0 + self.lean[0], MID.1 + self.lean[1], 0.0];
        // It makes room for what else is shown.
        let titled = now < 1.9 && won.is_none();
        let moment = moments::moment(story).map(|(_, t, _)| t);
        // The picture of a moment stands where the hero was not as it began.
        let begun = story.track.partition_point(|(t, ..)| *t <= moment.unwrap_or(0.2));
        let (_, _, x, y) = story.track.get(begun.saturating_sub(1)).copied().unwrap_or_default();
        let (left, above) = (usize::from(x) > COLS / 2, usize::from(y) > MAP / 2);
        let moment = moment.is_some();
        let aside = match () {
            () if won.is_some() => {
                if c.w >= 120 {
                    0.33
                } else {
                    0.32
                }
            }
            () if whole && moment => 0.17,
            () if whole => {
                if c.w >= 120 {
                    0.02
                } else {
                    0.10
                }
            }
            () if moment || titled => {
                if left {
                    0.16
                } else {
                    -0.16
                }
            }
            () => 0.0,
        };
        self.aside += (aside - self.aside) * (1.0 - (-dt * if won.is_some() { 9.0 } else { 6.0 }).exp());
        let shift = w * self.aside;
        let eye = Eye {
            pos: [
                aim[0] - ahead[0] * away,
                aim[1] - ahead[1] * away,
                aim[2] - ahead[2] * away,
            ],
            ahead,
            right: [k, s, 0.0],
            up: [s * q, -k * q, p],
            lens: scale * away,
            mid: (w / 2.0 + shift, h * 0.47),
        };
        self.floors(&mut light, &eye, story, gap, far, won.is_some());
        self.sparks(&mut light, &eye, story, gap, far, won);
        light.show(c, GROUND, shades);
        hud::draw(c, story, shades, won.is_none());
        let heart = story.game.at.and_then(|(x, y)| {
            eye.sees([
                f32::from(x) + 0.5,
                f32::from(y) * 2.0 - 1.0,
                (self.eye - f32::from(story.game.depth)) * gap,
            ])
        });
        let heart = heart.map_or((c.w / 2, c.h / 2), |(x, y)| {
            (x.max(0.0) as usize, (y.max(0.0) / 2.0) as usize)
        });
        let large = c.w >= 120 && c.h >= 38;
        let wide = if large { 30 } else { 20 };
        let across = if large { 2 } else { 1 };
        let title = 35 * across + 1;
        moments::show(
            c,
            story,
            &moments::Places {
                heart,
                title: (
                    if left {
                        4
                    } else {
                        c.w - title - if large { 12 } else { 6 }
                    },
                    if above {
                        if large { 8 } else { 2 }
                    } else {
                        c.h - if large { 13 } else { 9 }
                    },
                ),
                across,
                amulet: if large { &art::AMULET_30 } else { &art::AMULET_20 },
                dive: if large { &art::DIVE_30 } else { &art::DIVE_20 },
                moment: (
                    if left || whole { 4 } else { c.w - wide - 14 },
                    if large { 11 } else { 5 },
                ),
                worlds: large.then_some(((3, 7), 1)),
                altar: if large {
                    ((c.w - 42, 14), &art::ALTAR_30)
                } else {
                    ((4, 5), &art::ALTAR_20)
                },
                instead: !large,
            },
        );
        if let Some(since) = won {
            moments::win(
                c,
                story,
                since,
                &moments::Win {
                    hero: if large {
                        (1, c.h.saturating_sub(33) / 2)
                    } else {
                        (1, c.h.saturating_sub(17) / 2)
                    },
                    heroes: if large { &art::HEROES_46 } else { &art::HEROES_24 },
                    ring: None,
                    words: if large {
                        (50, c.h / 2 - 12)
                    } else {
                        (27, c.h.saturating_sub(18) / 2)
                    },
                    across: if large { 2 } else { 1 },
                    beside: false,
                },
            );
        }
    }
}

impl Look {
    fn floors(&self, light: &mut Light, eye: &Eye, story: &Story, gap: f32, far: f32, won: bool) {
        // From the top down, as the eye meets them.
        struct Sheet {
            z: f32,
            much: f32,
            cells: Rc<[Stuff]>,
            level: u8,
        }
        let mut sheets = Vec::new();
        for (depth, floor) in &story.floors {
            let above = self.eye - f32::from(*depth);
            // One over the eye is looked through, one far below lies in the dark.
            let near = if above > 0.0 {
                1.0 - ease(above * 1.5)
            } else {
                1.0 / (1.0 + 0.9 * above * above)
            };
            let wide = if won {
                0.85
            } else if floor.own {
                0.55
            } else {
                0.20
            };
            let much = near * (1.0 - far) + wide * far;
            if much < 0.03 {
                continue;
            }
            let cells: Rc<[Stuff]> = floor.cells.iter().map(|g| stuff(*g)).collect();
            let z = above * gap;
            let steps = if far > 0.4 || above.abs() > 0.8 { 0 } else { 3 };
            for level in (0..=steps).rev() {
                sheets.push(Sheet {
                    z: z + f32::from(level) * 0.9,
                    much,
                    cells: cells.clone(),
                    level,
                });
            }
        }
        for y in 0..light.h {
            let py = eye.mid.1 - (y as f32 + 0.5);
            for x in 0..light.w {
                let px = (x as f32 + 0.5) / 2.0 - eye.mid.0;
                let to = [0, 1, 2].map(|i| eye.ahead[i] * eye.lens + eye.right[i] * px + eye.up[i] * py);
                if to[2] >= -1e-3 {
                    continue;
                }
                let (mut through, mut out) = (1.0f32, [0.0f32; 3]);
                for sheet in &sheets {
                    let t = (sheet.z - eye.pos[2]) / to[2];
                    if t <= 0.0 {
                        continue;
                    }
                    let (mx, my) = (eye.pos[0] + to[0] * t, (eye.pos[1] + to[1] * t) / 2.0);
                    if mx < 0.0 || my < 0.0 || mx >= COLS as f32 || my >= MAP as f32 {
                        continue;
                    }
                    let thing = sheet.cells[my as usize * COLS + mx as usize];
                    if thing.hides == 0.0 || thing.high < sheet.level {
                        continue;
                    }
                    let lit = if thing.high == 0 {
                        1.0
                    } else {
                        0.45 + 0.55 * f32::from(sheet.level) / f32::from(thing.high.max(1))
                    };
                    let hides = thing.hides * sheet.much * (1.0 - 0.45 * far);
                    (0..3).for_each(|i| out[i] += through * hides * thing.ink[i] * lit * sheet.much.sqrt());
                    through *= 1.0 - hides;
                    if through < 0.05 {
                        break;
                    }
                }
                let i = y * light.w + x;
                light.dots[i] = out;
            }
        }
        if far > 0.5 {
            let depths = || {
                story
                    .floors
                    .iter()
                    .filter(|(_, f)| f.own || won)
                    .map(|(d, _)| f32::from(*d))
            };
            let (high, low) = (depths().fold(99.0, f32::min), depths().fold(-9.0, f32::max));
            for (x, y) in [(0.0, 0.0), (80.0, 0.0), (80.0, 42.0), (0.0, 42.0)] {
                let ends = [high, low].map(|d| eye.sees([x, y, (self.eye - d) * gap]));
                if let [Some(a), Some(b)] = ends {
                    light.line(a, b, [0.35, 0.45, 0.85], 0.30 * (far * 2.0 - 1.0));
                }
            }
        }
        // The rims of the floors, those too that the game fell past.
        let depths = || story.floors.iter().filter(|(_, f)| f.own || won).map(|(d, _)| *d);
        let (Some(top), Some(bottom)) = (depths().min(), depths().max()) else {
            return;
        };
        for depth in top..=bottom {
            let above = self.eye - f32::from(depth);
            let near = if above > 0.3 {
                0.5 * (1.0 - ease((above - 0.3) / 2.5))
            } else {
                1.0 / (1.0 + 0.6 * above * above)
            };
            // From afar every tenth is enough, and the edges of the whole.
            let whole = if (depth - 1) % 10 == 0 || depth == top || depth == bottom {
                0.30
            } else {
                0.0
            };
            let much = 0.16 * near * (1.0 - far) + whole * far;
            let corners =
                [(0.0, 0.0), (80.0, 0.0), (80.0, 42.0), (0.0, 42.0)].map(|(x, y)| eye.sees([x, y, above * gap]));
            for i in 0..4 {
                if let (Some(a), Some(b)) = (corners[i], corners[(i + 1) % 4]) {
                    light.line(a, b, [0.35, 0.45, 0.85], much);
                }
            }
        }
    }

    fn sparks(&self, light: &mut Light, eye: &Eye, story: &Story, gap: f32, far: f32, won: Option<f64>) {
        let (gold, teal, red) = (ray(GAME), ray(LIVE), ray(DEAD));
        let now = story.now;
        let place = |d: i16, x: f32, y: f32, z: f32| [x + 0.5, y * 2.0 - 1.0, (self.eye - f32::from(d)) * gap + z];
        // The way the game went: after a win from where it came to each level to where it left it.
        let short: Vec<_>;
        let way = if won.is_some() {
            let turns = |i: &usize| {
                let d = |i: usize| story.track.get(i).map(|t| t.1);
                *i == 0 || *i + 1 == story.track.len() || d(*i - 1) != d(*i) || d(*i + 1) != d(*i)
            };
            short = (0..story.track.len()).filter(turns).map(|i| story.track[i]).collect();
            &short
        } else {
            &story.track
        };
        // When it was deepest: from there on it goes up.
        let turned = way.iter().rev().max_by_key(|t| t.1).map_or(0.0, |t| t.0);
        for two in way.windows(2) {
            let [a, b] = [two[0], two[1]];
            let old = ((now - b.0) / 1.5).clamp(0.0, 1.0) as f32;
            let near = if won.is_some() {
                1.0
            } else {
                {
                    let above = self.eye - f32::from(b.1);
                    let near = if above > 0.0 {
                        1.0 - ease(above * 1.2)
                    } else {
                        1.0 + above / 3.0
                    };
                    near.max(0.12 * far)
                }
            };
            let much = if won.is_some() {
                if b.0 > turned { 1.0f32 } else { 0.5 }
            } else {
                (0.8 - 0.65 * old) * near
            };
            // Who is elsewhere on the same level at once did not walk there.
            let leaps = a.1 == b.1 && (a.2.abs_diff(b.2) > 3 || a.3.abs_diff(b.3) > 3);
            let much = if a.1 != b.1 { much } else { much * (1.0 - 0.5 * far) };
            if much < 0.02 || leaps && won.is_none() {
                continue;
            }
            let ends = [a, b].map(|(_, d, x, y)| eye.sees(place(d, f32::from(x), f32::from(y), 1.0)));
            let ink = if won.is_some() && b.0 > turned {
                [1.0, 0.88, 0.55]
            } else {
                gold
            };
            if let [Some(a), Some(b)] = ends {
                light.line(a, b, ink, much);
            }
        }
        let hero = story.game.at.map(|(x, y)| (story.game.depth, x, y));
        for set in story.sets.iter().filter(|s| !s.aside) {
            let over = set.ended.map_or(0.0, |t| now - t);
            let stays = if set.copies.iter().any(|k| !k.stayed) {
                1.6
            } else {
                0.55
            };
            if over > stays && won.is_none() {
                continue;
            }
            let left = if won.is_some() {
                0.0
            } else {
                (1.0 - over / stays) as f32
            };
            let n = set.copies.len() as f32;
            for (i, copy) in set.copies.iter().enumerate() {
                let Some((_, d, x, y)) = copy.track.last().copied() else {
                    continue;
                };
                let age = (now - copy.trail[0].0) as f32;
                let since = (now - copy.since) as f32;
                let (ink, much) = match copy.fate {
                    Fate::Waiting => (teal, 0.25 * left),
                    Fate::Playing => (teal, 1.0),
                    Fate::Back => (teal, 0.7 * left),
                    Fate::Died => (red, 1.2 * left.max(1.0 - since)),
                    Fate::Dropped => (teal, 0.35 * left),
                    Fate::Kept => (gold, 1.5 * left),
                };
                // The way it went, if it left.
                if !copy.stayed {
                    // From afar the last that it did glows, and the rest of its way is hardly there.
                    let base = if won.is_some() {
                        0.05
                    } else {
                        match copy.fate {
                            Fate::Playing => 0.55,
                            Fate::Kept => 0.8 * left,
                            _ => 0.30 * left,
                        }
                    };
                    for two in copy.track.windows(2).filter(|t| t[0].1 != t[1].1) {
                        let old = ((now - two[1].0) * 1.6) as f32;
                        let much = if won.is_some() {
                            base
                        } else {
                            base * (1.0 - old).max(0.10)
                        };
                        let ends =
                            [two[0], two[1]].map(|(_, d, x, y)| eye.sees(place(d, f32::from(x), f32::from(y), 1.0)));
                        if let [Some(a), Some(b)] = ends {
                            light.line(a, b, ink, much);
                        }
                    }
                }
                if won.is_some() || much < 0.02 {
                    continue;
                }
                // Those on the hero's own square stand round it, each at a place of its own.
                let mut at = place(d, f32::from(x), f32::from(y), 1.5);
                if hero == Some((d, x, y)) || copy.fate == Fate::Waiting {
                    let round = std::f32::consts::TAU * (i as f32 + 0.5 * (set.id % 2) as f32) / n;
                    let mut wide = (5.0 + n * 0.16) * (1.0 - (-age * 7.0).exp()) + age * 4.0;
                    if copy.fate == Fate::Kept {
                        wide *= (1.0 - since * 5.0).max(0.0);
                    }
                    at[0] += round.cos() * wide;
                    at[1] += round.sin() * wide;
                    at[2] += 1.5;
                }
                if let Some((x, y)) = eye.sees(at) {
                    light.bead(x, y, ink, much);
                    if copy.fate == Fate::Kept || copy.fate == Fate::Died || far > 0.5 && copy.fate == Fate::Playing {
                        light.glow(x, y, 1.6, ink, 0.5 * much);
                    }
                }
            }
        }
        // The hero, with a light of its own.
        if let Some((d, x, y)) = hero {
            let foot = place(d, f32::from(x), f32::from(y), 0.0);
            if let (Some(a), Some(b)) = (eye.sees(foot), eye.sees([foot[0], foot[1], foot[2] + 6.0 + 4.0 * far])) {
                light.glow(a.0, a.1, 5.0, gold, 0.26);
                light.line(a, b, gold, 1.0);
                light.glow(a.0, a.1, 1.0, WHITE, 0.6);
            }
        }
    }
}
