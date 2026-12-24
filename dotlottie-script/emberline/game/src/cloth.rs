//! What hangs, flies and swings, as points that keep their distance.

use dotlottie_script::Path;

use crate::{
    geo::{mix, p, P},
    PX,
};

#[derive(Clone, Copy)]
struct Knot {
    was: P,
    at: P,
}

/// The end of a scarf.
pub struct Tail {
    knots: Vec<Knot>,
    /// As they are seen between two steps.
    seen: Vec<P>,
    every: f32,
    wide: [f32; 2],
    /// So that no two wave alike.
    phase: f32,
}

impl Tail {
    pub fn new(at: P, count: usize, long: f32, wide: [f32; 2], phase: f32) -> Self {
        let every = long / (count - 1) as f32;
        let knots: Vec<_> = (0..count).map(|nth| at - p(nth as f32 * every, 0.0)).map(|at| Knot { was: at, at }).collect();

        Self { seen: knots.iter().map(|knot| knot.at).collect(), knots, every, wide, phase }
    }

    /// `out` is the way it leaves the neck, and `air` how the air moves there.
    pub fn step(&mut self, at: P, out: P, air: P, time: f32, step: f32) {
        let count = self.knots.len();
        if (self.knots[0].at - at).length() > 3.0 {
            for (nth, knot) in self.knots.iter_mut().enumerate() {
                let to = at + out * (nth as f32 * self.every);
                *knot = Knot { was: to, at: to };
            }
        }
        for nth in 1..count {
            let t = nth as f32 / count as f32;
            let before = self.knots[nth - 1].at;
            let Knot { was, at } = self.knots[nth];
            let speed = (at - was) * (1.0 / step);
            let along = (at - before).unit();
            let across = along.side();
            // Cloth is pushed where it faces the air, and slips through it along its length.
            let wind = air - speed;
            let flutter = (time * 17.0 + self.phase - t * 9.0).sin() * 0.55 + (time * 9.3 - t * 5.0 + self.phase * 2.0).sin() * 0.45;
            let push = across * (wind.dot(across) * 7.5) + along * (wind.dot(along) * 1.8) + across * (flutter * wind.length() * 2.4 * t);
            let push = push + p(0.0, 7.0);
            let to = at + (at - was) * 0.985 + push * (step * step);
            self.knots[nth] = Knot { was: at, at: to };
        }
        self.knots[0] = Knot { was: self.knots[0].at, at };
        self.knots[1].at = self.knots[1].at.lerp(at + out * self.every, 0.5);
        for _ in 0..10 {
            for nth in 1..count {
                let (one, other) = (self.knots[nth - 1].at, self.knots[nth].at);
                let way = other - one;
                let off = way * ((way.length() - self.every) / way.length().max(1e-4));
                if nth == 1 {
                    self.knots[nth].at -= off;
                } else {
                    self.knots[nth - 1].at += off * 0.5;
                    self.knots[nth].at -= off * 0.5;
                }
            }
        }
    }

    pub fn see(&mut self, t: f32) {
        for (seen, knot) in self.seen.iter_mut().zip(&self.knots) {
            let at = knot.was.lerp(knot.at, t);
            if at.is_sound() {
                *seen = at;
            }
        }
    }

    /// `part` of it, from one of its edges on.
    pub fn outline(&self, path: &mut Path, part: f32) {
        let count = self.seen.len();
        let side = |nth: usize, sign: f32| {
            let way = (self.seen[(nth + 1).min(count - 1)] - self.seen[nth.saturating_sub(1)]).unit();
            let t = nth as f32 / (count - 1) as f32;
            // It turns in the wind, so that it is seen now flat and now from its edge.
            let turned = 0.68 + 0.32 * (t * 7.0 + self.phase + self.seen[nth].y * 3.0).cos();
            let half = mix(self.wide[0], self.wide[1], t) * 0.5 * turned;
            let edge = if sign > 0.0 { half } else { half - 2.0 * half * part };

            self.seen[nth] + way.side() * edge
        };
        smooth_line(path, (0..count).map(|nth| side(nth, 1.0)), true);
        smooth_line(path, (0..count).rev().map(|nth| side(nth, -1.0)), false);
        path.close();
    }
}

/// Through all of them, without corners.
pub fn smooth_line(path: &mut Path, points: impl Iterator<Item = P>, is_new: bool) {
    let points: Vec<_> = points.map(|at| at * PX).collect();
    let Some(first) = points.first() else { return };
    if is_new {
        path.move_to(first.x, first.y);
    } else {
        path.line_to(first.x, first.y);
    }
    for nth in 1..points.len() {
        let [a, b, c, d] = [nth.saturating_sub(2), nth - 1, nth, (nth + 1).min(points.len() - 1)].map(|nth| points[nth]);
        let (one, other) = (b + (c - a) * (1.0 / 6.0), c - (d - b) * (1.0 / 6.0));
        path.cubic_to(one.x, one.y, other.x, other.y, c.x, c.y);
    }
}

/// A weight on a short string.
pub struct Swing {
    was: P,
    pub at: P,
    long: f32,
}

impl Swing {
    pub fn new(from: P, long: f32) -> Self {
        let at = from + p(0.0, long);

        Self { was: at, at, long }
    }

    pub fn step(&mut self, from: P, air: P, step: f32) {
        if (self.at - from).length() > 2.0 {
            *self = Self::new(from, self.long);
        }
        let speed = (self.at - self.was) * (1.0 / step);
        let to = self.at + (self.at - self.was) * 0.992 + (p(0.0, 14.0) + (air - speed) * 0.7) * (step * step);
        self.was = self.at;
        self.at = from + (to - from).unit() * self.long;
    }

    pub fn see(&self, t: f32) -> P {
        self.was.lerp(self.at, t)
    }
}
