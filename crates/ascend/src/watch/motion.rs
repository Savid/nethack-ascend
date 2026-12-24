//! How things move: nothing starts or stops at once, and a theme that comes in late finds all of it where it belongs.

use super::story::Track;

/// Something that goes to where it should be as fast as it can without going past it, and speeds up and slows down on its way.
#[derive(Clone, Copy, Default)]
pub struct Spring {
    at: f32,
    pub speed: f32,
}

impl Spring {
    /// Goes on for `dt` seconds. The larger the `pace`, the sooner it is there: about 5 of them in a second take one. Without a time
    /// it is there.
    pub fn go(&mut self, goal: f32, pace: f32, dt: Option<f32>) -> f32 {
        let Some(dt) = dt else {
            *self = Spring { at: goal, speed: 0.0 };
            return goal;
        };
        let off = self.at - goal;
        let pull = (self.speed + pace * off) * dt;
        let left = (-pace * dt).exp();
        self.at = goal + (off + pull) * left;
        self.speed = (self.speed - pace * pull) * left;
        // Closer than anybody sees it stands still.
        if (self.at - goal).abs() < 0.002 && self.speed.abs() < 0.02 {
            *self = Spring { at: goal, speed: 0.0 };
        }
        self.at
    }
}

/// The time between two pictures.
#[derive(Default)]
pub struct Clock(Option<f64>);

impl Clock {
    /// How long ago the last picture was, or nothing for the first.
    pub fn next(&mut self, now: f64) -> Option<f32> {
        let last = self.0.replace(now);
        last.map(|last| (now - last).max(0.0) as f32)
    }
}

/// How far something is that begins slowly, ends slowly, and takes from 0 to 1.
pub fn glide(part: f64) -> f64 {
    let part = part.clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// How long after it happened something is shown, for the way from one place to the next to be seen and not only its end.
pub const LATE: f64 = 0.12;

/// Where a track was at a time, as its depth, column and row. What moves leaves its place at most this long before it is seen at
/// the next.
pub fn along(track: &Track, at: f64) -> Option<[f32; 3]> {
    const TAKES: f64 = 0.24;
    let place = |(_, depth, x, y): (f64, i16, u8, u8)| [f32::from(depth), f32::from(x), f32::from(y)];
    let next = track.partition_point(|(t, ..)| *t <= at);
    let Some(from) = next.checked_sub(1).map(|i| track[i]) else {
        return track.first().map(|first| place(*first));
    };
    let Some(to) = track.get(next) else {
        return Some(place(from));
    };
    let part = glide(1.0 - (to.0 - at) / (to.0 - from.0).min(TAKES)) as f32;
    let (from, to) = (place(from), place(*to));
    Some([0, 1, 2].map(|i| from[i] + (to[i] - from[i]) * part))
}
