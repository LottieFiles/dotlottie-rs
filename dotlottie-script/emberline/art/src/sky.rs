//! The sky, with clouds that the sun or the moon shines through.

use emberline_core::math::Vec3;

use crate::{
    draw::{Area, Image},
    hour::Hour,
    noise::{hash, noise, rough, step},
};

/// Where the sun is in the picture, from its left and its top.
pub const SUN: [f32; 2] = [0.70, 0.60];

const LOW: f32 = 1.0;
const HIGH: f32 = 1.9;

struct View {
    sun: Vec3,
    hour: Hour,
}

impl View {
    /// Colors from the sun to far from it, and from the horizon up.
    fn air(&self, way: Vec3) -> Vec3 {
        let up = way.y.max(0.0);
        let near = way.dot(self.sun).clamp(0.0, 1.0);
        let [zenith, middle, rose, gold] = self.hour.air;
        let low = rose.lerp(gold, near.powi(5));
        let base = low.lerp(middle, step(0.02, 0.30, up)).lerp(zenith, step(0.20, 0.72, up));

        base + gold * (near.powi(24) * 0.42) + self.hour.disc * (near.powi(260) * 0.55)
    }

    /// The stars, and the moon: it is large, as it is low.
    fn lights(&self, way: Vec3) -> Vec3 {
        const MOON: f32 = 0.052;

        if !self.hour.is_starry {
            return Vec3::ZERO;
        }
        // It is higher than where the sun is, over the roofs.
        let to = Vec3::new(0.14, 0.285, -1.0).unit();
        let side = Vec3::new(-to.z, 0.0, to.x).unit();
        let up = Vec3::new(side.y * to.z - side.z * to.y, side.z * to.x - side.x * to.z, side.x * to.y - side.y * to.x);
        let (x, y) = (way.dot(side) / MOON, way.dot(up) / MOON);
        let far = (x * x + y * y).sqrt();
        let glow = Vec3::new(0.16, 0.28, 0.46) * ((-far * 0.52).exp() * 0.9 + (-far * 0.14).exp() * 0.22);
        if far < 1.0 && way.dot(to) > 0.0 {
            let ball = Vec3::new(x, y, (1.0 - far * far).sqrt());
            let seas = step(0.44, 0.62, rough(ball * 1.5 + Vec3::new(4.0, 1.0, 2.0), 4));
            let edge = step(1.0, 0.94, far);

            return glow.lerp(Vec3::new(1.55, 1.72, 1.80) * (1.0 - 0.36 * seas) * (0.72 + 0.28 * ball.z), edge);
        }
        // One in each of some of the squares.
        let at = Vec3::new(way.x / -way.z, way.y / -way.z, 0.0) * 74.0;
        let (cx, cy) = (at.x.floor(), at.y.floor());
        let dice = |nth: i32| hash(cx as i32, cy as i32, nth);
        let (dx, dy) = (at.x - cx - 0.2 - 0.6 * dice(1), at.y - cy - 0.2 - 0.6 * dice(2));
        let bright = if dice(3) > 0.70 { dice(4).powi(5) * 2.6 + 0.10 } else { 0.0 };
        let star = (-(dx * dx + dy * dy) * 190.0).exp() * bright * step(0.10, 0.45, way.y);

        glow + Vec3::new(0.85, 0.95, 1.15) * star
    }

    /// `fine` is how many sizes of billows are looked at.
    fn cloud(&self, at: Vec3, fine: u32) -> f32 {
        let high = (at.y - LOW) / (HIGH - LOW);
        if !(0.0..1.0).contains(&high) {
            return 0.0;
        }
        // Rows of them, longer than they are deep.
        let flat = Vec3::new(at.x * 0.62, 0.0, at.z * 0.40);
        let cover = rough(flat * 0.9 + self.hour.drift, 3);
        let shape = step(0.0, 0.16, high) * (1.0 - step(0.35, 1.0, high));
        let base = (cover - 0.47) * 3.4 * shape;
        if base <= 0.0 {
            return 0.0;
        }
        let billow = rough(Vec3::new(at.x * 3.4, at.y * 5.2, at.z * 2.6), fine);

        ((base - (1.0 - billow) * 0.80) * 7.0).clamp(0.0, 1.0)
    }

    fn color(&self, way: Vec3) -> Vec3 {
        const STEPS: usize = 56;

        let air = self.air(way) + self.lights(way);
        if way.y < 0.012 {
            return air;
        }
        let (from, to) = (LOW / way.y, HIGH / way.y);
        let long = (to - from).min(9.0);
        let near = way.dot(self.sun).clamp(-1.0, 1.0);
        // What goes on nearly straight is most of it: an edge before the sun burns.
        let lobe = |g: f32| (1.0 - g * g) / (1.0 + g * g - 2.0 * g * near).powf(1.5);
        let phase = 0.62 * lobe(0.60) + 0.30 * lobe(-0.15) + 0.10 * lobe(0.86);
        let (mut left, mut light) = (1.0_f32, Vec3::ZERO);
        let dither = noise(way * 911.0);
        for nth in 0..STEPS {
            let far = from + long * (nth as f32 + dither) / STEPS as f32;
            let at = way * far;
            let dense = self.cloud(at, 5);
            if dense <= 0.0 {
                continue;
            }
            let mut before = 0.0;
            for near in 1..=5 {
                before += self.cloud(at + self.sun * (near as f32 * near as f32 * 0.035), 3) * (near as f32 * 0.07);
            }
            let high = (at.y - LOW) / (HIGH - LOW);
            // Light that was turned often gets further into it.
            let sun = (-before * 6.5).exp() * 0.75 + (-before * 1.7).exp() * 0.25;
            let [thin, thick, above, below] = self.hour.clouds;
            let gold = thin.lerp(thick, step(0.0, 1.8, before));
            let sky = above.lerp(below, 1.0 - high);
            let own = gold * (sun * phase * 0.58) + sky * (0.55 + 0.45 * high);
            let through = (-dense * long / STEPS as f32 * 9.0).exp();
            light += own * (left * (1.0 - through));
            left *= through;
            if left < 0.01 {
                break;
            }
        }
        // Far ones are lost in the air.
        let far = step(2.6, 14.0, from);
        let clouds = light + air * left;

        clouds.lerp(air, far * 0.88)
    }
}

/// How large the picture is, in pixels.
pub const SIZE: [usize; 2] = [1600, 900];

/// A part of it, with pixels that are `by` times as large each way. Every other pixel of every other row is looked at, and of those between them the
/// ones where that is not enough.
pub fn draw(hour: Hour, area: Area, by: usize) -> Image {
    let [wide, high] = SIZE.map(|side| (side / by) as f32);
    let view = View { sun: Vec3::new(0.0, 0.085, -1.0).unit(), hour };
    let pixel = |x: i32, y: i32| {
        let (x, y) = (x as f32 / wide, y as f32 / high);

        view.color(Vec3::new((x - SUN[0]) * 1.75, 0.085 + (SUN[1] - y) * 1.75 * high / wide, -1.0).unit())
    };
    let (left, top) = (area.left.div_euclid(2), area.top.div_euclid(2));
    let columns = (area.left + area.wide as i32).div_euclid(2) - left + 2;
    let rows = (area.top + area.high as i32).div_euclid(2) - top + 2;
    let some: Vec<Vec3> = (0..rows * columns).map(|nth| pixel(2 * (left + nth % columns), 2 * (top + nth / columns))).collect();
    let of = |(x, y): (i32, i32)| {
        let nth = ((y.div_euclid(2) - top) * columns + x.div_euclid(2) - left) as usize;
        let (dx, dy) = ((x & 1) as usize, (y & 1) as usize * columns as usize);
        let near = [some[nth], some[nth + dx], some[nth + dy], some[nth + dx + dy]];
        let color = if dx + dy == 0 {
            near[0]
        } else {
            let mean = (near[0] + near[1] + near[2] + near[3]) * 0.25;
            let bright = |color: Vec3| color.dot(Vec3::ONE);
            let is_even = near.iter().all(|&one| (bright(one) - bright(mean)).abs() < 0.025 * bright(mean) + 0.0015);

            if is_even && !(hour.is_starry && y * (by as i32) < 520) { mean } else { pixel(x, y) }
        };

        [color.x, color.y, color.z, 1.0]
    };

    Image { area, pixels: area.places().map(of).collect() }
}
