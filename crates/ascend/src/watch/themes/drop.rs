//! Drop: the dungeon as it is, floor under floor, and all copies in it as sparks.

use std::rc::Rc;

use crate::watch::canvas::{Canvas, Shades};
use crate::watch::ink::{DEAD, GAME, GROUND, INKS, LIVE};
use crate::watch::light::{Light, Ray, ray};
use crate::watch::motion::{self, Clock, LATE, Spring, along};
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
    clock: Clock,
    /// The depth that is looked at, and how many levels are seen round it.
    eye: Spring,
    span: Spring,
    /// How far it leans to where the hero is, and how far the dungeon makes room at one side for what else is shown.
    lean: [Spring; 2],
    aside: Spring,
    /// The depth that the mark at the edge stands at.
    mark: Spring,
    /// The floors as they were drawn last, from where, and when: most of the time none of that moves.
    drawn: Option<(Eye, f64, Vec<Ray>)>,
}

#[derive(Clone, Copy, PartialEq)]
struct Eye {
    pos: Ray,
    ahead: Ray,
    right: Ray,
    up: Ray,
    /// How far a dot on the picture is from the eye.
    lens: f32,
    mid: (f32, f32),
    /// The depth it looks at, how far apart the floors are there, and from how far, from 0 to 1.
    depth: f32,
    gap: f32,
    far: f32,
    /// How much is seen of a floor while it falls: the faster, the less.
    calm: f32,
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

fn glide(x: f32) -> f32 {
    motion::glide(f64::from(x)) as f32
}

impl super::Theme for Look {
    fn stands(&self) -> f64 {
        4.0
    }

    fn draw(&mut self, story: &Story, shades: Shades, c: &mut Canvas) {
        let now = story.now;
        let dt = self.clock.next(now);
        let won = story.won.map(|at| now - at);
        let depths = story.track.iter().map(|t| t.1);
        let (top, bottom) = (depths.clone().min().unwrap_or(1), depths.max().unwrap_or(1));
        // What there is to see: the game, or all of its copies while it waits for them.
        let hero = along(&story.track, now - LATE);
        let here = hero.map_or(f32::from(story.game.depth), |[depth, ..]| depth);
        let (mut from, mut to) = (here, here);
        if let Some(set) = story.away().filter(|_| now - story.moved > 0.25) {
            for copy in set.copies.iter().filter(|k| k.fate == Fate::Playing) {
                let depth = f32::from(copy.stand.depth);
                (from, to) = (from.min(depth), to.max(depth));
            }
        }
        let (mut eye, mut span) = ((from + to) / 2.0, to - from);
        // Up it goes: all of the way is in sight, till the end.
        let whole = won.is_some() || story.when("amulet").is_some_and(|t| now - t > 0.25);
        if whole {
            let top = top.min(-4);
            (eye, span) = (f32::from(top + bottom) / 2.0, f32::from(bottom - top));
        }
        // A long way takes longer, and the way up to where all is seen the longest.
        let pace = if whole { 7.5 } else { 10.0 };
        let eye = self.eye.go(eye, pace, dt);
        let span = self.span.go(span, if whole { 7.5 } else { 8.5 }, dt);
        let mark = self.mark.go(here, 10.0, dt);

        let mut light = Light::new(c.w, c.h);
        let (w, h) = (light.cols as f32, light.h as f32);
        // Far off, the floors lie closer.
        let far = glide(span / 14.0);
        let gap = 17.0 + (2.35 - 17.0) * far;
        let pitch = 0.92 + (0.40 - 0.92) * far;
        // It leans to where the hero is, and turns to it. After a win it goes slowly round the whole.
        let lean = hero.map_or([0.0; 2], |[_, x, y]| [x - MID.0, y * 2.0 - MID.1]);
        let [x, y] = [0, 1].map(|i| self.lean[i].go(lean[i] * (1.0 - far), 9.0, dt));
        let round = (won.unwrap_or(0.0) - 0.4).max(0.0) as f32;
        let turn = 0.006 * x + far * (0.30 + 0.34 * (round * 0.7).sin());
        let (s, k) = (turn.sin(), turn.cos());
        let (q, p) = (pitch.sin(), pitch.cos());
        let tall = span * gap * p + 44.0 * q + 12.0 + 26.0 * far;
        // Once it is won it stands beside the words, and leaves them room in a narrow window too.
        let wide = 84.0 + 150.0 * glide(won.unwrap_or(0.0) as f32);
        let scale = (w / wide).min(h * 0.94 / tall);
        let away = 190.0 + 2.0 * tall * far;
        let ahead = [s * p, -k * p, -q];
        let aim = [MID.0 + 0.3 * x, MID.1 + 0.3 * y, 0.0];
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
        let shift = w * self.aside.go(aside, 8.5, dt);
        let view = Eye {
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
            depth: eye,
            gap,
            far,
            calm: 1.0 / (1.0 + 0.10 * (self.eye.speed.abs() - 3.0).max(0.0) * (1.0 - far)),
        };
        let new = story.floors.values().any(|floor| now - floor.since < 0.3);
        match &self.drawn {
            Some((from, at, dots)) if *from == view && !new && now - at < 0.15 && dots.len() == light.dots.len() => {
                light.dots.clone_from(dots);
            }
            _ => {
                self.floors(&mut light, &view, story, won.is_some());
                self.drawn = Some((view, now, light.dots.clone()));
            }
        }
        self.sparks(&mut light, &view, story, won);
        light.show(c, GROUND, shades);
        hud::draw(
            c,
            story,
            shades,
            Some(mark),
            "Gold is the game, each green light a copy of it",
        );
        let heart = story.game.at.and_then(|(x, y)| {
            view.sees([
                f32::from(x) + 0.5,
                f32::from(y) * 2.0 - 1.0,
                (eye - f32::from(story.game.depth)) * gap,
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
                        // Under the large digits of the time, where there are any.
                        if c.h >= 34 { 8 } else { 2 }
                    } else {
                        c.h - if large { 13 } else { 11 }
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
            // The hero is as large as leaves room for the words beside it.
            let (heroes, tall, x) = match large {
                true if c.w >= 142 => (&art::HEROES_46, 33, 50),
                true => (&art::HEROES_34, 24, 37),
                false => (&art::HEROES_24, 17, 27),
            };
            moments::win(
                c,
                story,
                since,
                &moments::Win {
                    hero: (1, c.h.saturating_sub(tall) / 2),
                    heroes,
                    ring: None,
                    words: (
                        x,
                        if large {
                            c.h / 2 - 12
                        } else {
                            c.h.saturating_sub(18) / 2
                        },
                    ),
                    across: if large { 2 } else { 1 },
                    beside: false,
                },
            );
        }
    }
}

impl Look {
    fn floors(&self, light: &mut Light, view: &Eye, story: &Story, won: bool) {
        let (eye, gap, far) = (view.depth, view.gap, view.far);
        // From the top down, as the eye meets them.
        struct Sheet {
            z: f32,
            much: f32,
            cells: Rc<[Stuff]>,
            level: u8,
        }
        let mut sheets = Vec::new();
        for (depth, floor) in &story.floors {
            let above = eye - f32::from(*depth);
            // One over the eye is looked through, one far below lies in the dark.
            let near = if above > 0.0 {
                1.0 - glide(above * 1.5)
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
            // A new one comes out of the dark.
            let new = glide((story.now - floor.since) as f32 * 4.0);
            let much = (near * (1.0 - far) + wide * far) * new * view.calm;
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
            let py = view.mid.1 - (y as f32 + 0.5);
            // How far it is to a floor is the same all along a row, as the view is never tilted to a side.
            let down = view.ahead[2] * view.lens + view.up[2] * py;
            if down >= -1e-3 {
                continue;
            }
            let reach = |t: f32, across: f32| {
                let to = [0, 1].map(|i| view.ahead[i] * view.lens + view.up[i] * py + view.right[i] * across);
                [view.pos[0] + to[0] * t, (view.pos[1] + to[1] * t) / 2.0]
            };
            let ends = [0.0, light.cols as f32].map(|x| x - view.mid.0);
            let hit = |sheet: &&Sheet| {
                let t = (sheet.z - view.pos[2]) / down;
                let [a, b] = ends.map(|across| reach(t, across));
                let over = |i: usize, most: f32| a[i].max(b[i]) >= 0.0 && a[i].min(b[i]) < most;
                t > 0.0 && over(0, COLS as f32) && over(1, MAP as f32)
            };
            let near: Vec<(f32, &Sheet)> = sheets
                .iter()
                .filter(hit)
                .map(|s| ((s.z - view.pos[2]) / down, s))
                .collect();
            if near.is_empty() {
                continue;
            }
            for x in 0..light.w {
                let px = (x as f32 + 0.5) / 2.0 - view.mid.0;
                let (mut through, mut out) = (1.0f32, [0.0f32; 3]);
                for (t, sheet) in &near {
                    let [mx, my] = reach(*t, px);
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
                let ends = [high, low].map(|d| view.sees([x, y, (eye - d) * gap]));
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
            let above = eye - f32::from(depth);
            let near = if above > 0.3 {
                0.5 * (1.0 - glide((above - 0.3) / 2.5))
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
                [(0.0, 0.0), (80.0, 0.0), (80.0, 42.0), (0.0, 42.0)].map(|(x, y)| view.sees([x, y, above * gap]));
            for i in 0..4 {
                if let (Some(a), Some(b)) = (corners[i], corners[(i + 1) % 4]) {
                    light.line(a, b, [0.35, 0.45, 0.85], much);
                }
            }
        }
    }

    fn sparks(&self, light: &mut Light, view: &Eye, story: &Story, won: Option<f64>) {
        let (eye, gap, far) = (view.depth, view.gap, view.far);
        let (gold, teal, red) = (ray(GAME), ray(LIVE), ray(DEAD));
        let now = story.now;
        let spot = |[depth, x, y]: [f32; 3], z: f32| [x + 0.5, y * 2.0 - 1.0, (eye - depth) * gap + z];
        let place = |d: i16, x: f32, y: f32, z: f32| spot([f32::from(d), x, y], z);
        // What was at play goes when all is won.
        let gone = won.map_or(1.0, |won| 1.0 - won as f32 * 2.0).max(0.0);
        // The way the game went lately.
        for two in story.track.windows(2).rev().take_while(|_| gone > 0.0) {
            let [a, b] = [two[0], two[1]];
            let above = eye - f32::from(b.1);
            let near = if above > 0.0 {
                1.0 - glide(above * 1.2)
            } else {
                1.0 + above / 3.0
            };
            let old = ((now - b.0) / 1.5).clamp(0.0, 1.0) as f32;
            // It is drawn as the hero goes it.
            let new = glide((now - LATE - b.0) as f32 * 12.0);
            let much = (0.8 - 0.65 * old) * near.max(0.12 * far) * new * gone;
            // Who is elsewhere on the same level at once did not walk there.
            let leaps = a.1 == b.1 && (a.2.abs_diff(b.2) > 3 || a.3.abs_diff(b.3) > 3);
            let much = if a.1 != b.1 { much } else { much * (1.0 - 0.5 * far) };
            if much < 0.02 || leaps {
                continue;
            }
            let ends = [a, b].map(|(_, d, x, y)| view.sees(place(d, f32::from(x), f32::from(y), 1.0)));
            if let [Some(a), Some(b)] = ends {
                light.line(a, b, gold, much);
            }
        }
        if let Some(won) = won {
            self.way(light, view, story, won);
        }
        let hero = story.game.at.map(|(x, y)| (story.game.depth, x, y));
        for set in story.sets.iter().filter(|s| !s.aside) {
            let over = set.ended.map_or(0.0, |t| now - t);
            let stays = if set.copies.iter().any(|k| !k.stayed) {
                1.6
            } else {
                0.55
            };
            if over > stays || gone <= 0.0 {
                continue;
            }
            let left = (1.0 - over / stays) as f32;
            let n = set.copies.len() as f32;
            for (i, copy) in set.copies.iter().enumerate() {
                let (Some(at), Some(&(_, d, x, y))) = (along(&copy.track, now - LATE), copy.track.last()) else {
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
                let much = much * gone;
                // The way it went, if it left.
                if !copy.stayed {
                    // From afar the last that it did glows, and the rest of its way is hardly there.
                    let base = gone
                        * match copy.fate {
                            Fate::Playing => 0.55,
                            Fate::Kept => 0.8 * left,
                            _ => 0.30 * left,
                        };
                    for two in copy.track.windows(2).filter(|t| t[0].1 != t[1].1) {
                        let old = ((now - two[1].0) * 1.6) as f32;
                        let new = glide((now - LATE - two[1].0) as f32 * 12.0);
                        let much = base * (1.0 - old).max(0.10) * new;
                        let ends =
                            [two[0], two[1]].map(|(_, d, x, y)| view.sees(place(d, f32::from(x), f32::from(y), 1.0)));
                        if let [Some(a), Some(b)] = ends {
                            light.line(a, b, ink, much);
                        }
                    }
                }
                if much < 0.02 {
                    continue;
                }
                // Those on the hero's own square stand round it, each at a place of its own.
                let mut at = spot(at, 1.5);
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
                if let Some((x, y)) = view.sees(at) {
                    light.bead(x, y, ink, much);
                    if copy.fate == Fate::Kept || copy.fate == Fate::Died || far > 0.5 && copy.fate == Fate::Playing {
                        light.glow(x, y, 1.6, ink, 0.5 * much);
                    }
                }
            }
        }
        // The hero, with a light of its own.
        if let Some(at) = along(&story.track, now - LATE) {
            let foot = spot(at, 0.0);
            if let (Some(a), Some(b)) = (
                view.sees(foot),
                view.sees([foot[0], foot[1], foot[2] + 6.0 + 4.0 * far]),
            ) {
                light.glow(a.0, a.1, 5.0, gold, 0.26);
                light.line(a, b, gold, 1.0);
                light.glow(a.0, a.1, 1.0, WHITE, 0.6);
            }
        }
    }
    /// After a win, the whole way as a light that runs it: down, and up to the gods. Of each level where it came and where it left.
    fn way(&self, light: &mut Light, view: &Eye, story: &Story, won: f64) {
        let track = &story.track;
        let depth = |i: usize| track.get(i).map(|t| t.1);
        let turns = |i: &usize| *i == 0 || depth(*i - 1) != depth(*i) || depth(*i + 1) != depth(*i);
        let way: Vec<[f32; 3]> = (0..track.len())
            .filter(turns)
            .map(|i| [f32::from(track[i].1), f32::from(track[i].2), f32::from(track[i].3)])
            .collect();
        // As long as it looks: a level down is some steps wide.
        let long = |two: &[[f32; 3]]| (two[1][0] - two[0][0]).abs() * 6.0 + (two[1][1] - two[0][1]).abs() * 0.5 + 1.0;
        let all: f32 = way.windows(2).map(long).sum();
        let mut left = all * glide((won as f32 - 0.7) / 1.5);
        // When it was deepest: from there on it goes up.
        let turned = (0..way.len())
            .rev()
            .max_by(|a, b| way[*a][0].total_cmp(&way[*b][0]))
            .unwrap_or(0);
        let sees = |[depth, x, y]: [f32; 3]| view.sees([x + 0.5, y * 2.0 - 1.0, (view.depth - depth) * view.gap + 1.0]);
        for (i, two) in way.windows(2).enumerate() {
            let part = (left / long(two)).min(1.0);
            if part <= 0.0 {
                break;
            }
            left -= long(two);
            let (ink, much) = if i >= turned {
                ([1.0, 0.88, 0.55], 1.0)
            } else {
                (ray(GAME), 0.5)
            };
            let end = [0, 1, 2].map(|k| two[0][k] + (two[1][k] - two[0][k]) * part);
            if let (Some(a), Some(b)) = (sees(two[0]), sees(end)) {
                light.line(a, b, ink, much);
                if left <= 0.0 && part < 1.0 {
                    light.glow(b.0, b.1, 2.4, WHITE, 0.9);
                }
            }
        }
        // It arrives.
        let bright = 1.0 - (won as f32 - 2.2).abs() * 2.5;
        if let Some(end) = way.last().and_then(|end| sees(*end)).filter(|_| bright > 0.0) {
            light.glow(end.0, end.1, 9.0, ray(GAME), 0.7 * bright);
        }
    }
}
