//! The dark that comes after the runner: smoke with arms, and with eyes in it.

use dotlottie_script::{Gradient, Group, Path, Point, Shape};

use crate::{
    cloth::smooth_line,
    geo::{ease, mix, p, smooth, P},
    glow::soft,
    hue::Hue,
    stops, PX,
};

const CLOUDS: usize = 18;
const ARMS: usize = 7;
const EYES: usize = 11;

/// The same number for the same place, from 0 to 1.
fn hash(nth: usize) -> f32 {
    ((nth as f32 * 12.9898 + 4.1).sin() * 43758.547).rem_euclid(1.0)
}

pub struct Dark {
    pub group: Group,
    veil: Shape,
    clouds: Vec<Shape>,
    arms: Shape,
    eyes: Shape,
    /// How far it is behind the runner, in metres.
    pub far: f32,
}

impl Dark {
    pub fn new() -> Self {
        let group = Group::new();
        let [veil, arms, eyes] = std::array::from_fn(|_| Shape::new());
        group.add(&veil);
        let clouds = (0..CLOUDS).map(|_| {
            let cloud = Shape::new();
            group.add(&cloud);
            cloud
        });
        let clouds = clouds.collect();
        group.add(&arms).add(&eyes);
        eyes.fill(0xFFF0_C8FF);

        Self { group, veil, clouds, arms, eyes, far: 12.0 }
    }

    pub fn paint(&self, hue: &Hue) {
        let [ink, smoke] = hue.dark;
        let clear = |color: u32, alpha: u32| color & 0xFFFF_FF00 | alpha;
        let fades = Gradient::linear(Point::new(-1.6 * PX, 0.0), Point::new(2.6 * PX, 0.0));
        stops(&fades, &[(0.0, ink), (0.34, clear(ink, 0xE0)), (0.62, clear(smoke, 0x78)), (1.0, clear(smoke, 0))]);
        self.veil.clear().rect(-60.0 * PX, -30.0 * PX, 62.6 * PX, 60.0 * PX, 0.0).fill_gradient(&fades);
        for (nth, cloud) in self.clouds.iter().enumerate() {
            // Those in front are lighter at their edge, so that one is seen before another.
            let color = if nth % 3 == 2 { smoke } else { ink };
            let dense = if nth % 3 == 2 { 0x70 } else { 0xF0 };
            soft(cloud, 1.5 * PX, color, &[(0.0, dense), (0.52, dense * 7 / 8), (0.80, dense * 3 / 8), (1.0, 0)]);
        }
        self.arms.fill(clear(ink, 0xEC));
    }

    /// Comes as near as it is to be.
    pub fn come(&mut self, far: f32, rate: f32, delta: f32) {
        ease(&mut self.far, far, rate, delta);
    }

    /// `half` is half of what is seen, in metres, and `prey` is where it reaches for.
    pub fn draw(&self, path: &mut Path, camera: P, half: P, time: f32, prey: P) {
        let edge = prey.x - self.far;
        let is_seen = edge > camera.x - half.x - 3.2;
        self.group.set_visible(is_seen);
        if !is_seen {
            return;
        }
        self.veil.set_position(edge * PX, camera.y * PX);
        let tall = 2.0 * half.y + 4.0;
        for (nth, cloud) in self.clouds.iter().enumerate() {
            let (a, b) = (hash(nth), hash(nth + 40));
            let up = (nth as f32 / CLOUDS as f32 * tall + time * (0.35 + 0.5 * a)).rem_euclid(tall);
            let x = edge - 0.75 + 0.55 * (time * (0.7 + 0.5 * b) + 6.0 * a).sin() + 0.5 * b;
            let size = (0.62 + 0.5 * b) * (1.0 + 0.14 * (time * 1.3 + 9.0 * a).sin());
            cloud.set_position(x * PX, (camera.y + half.y + 2.0 - up) * PX).set_scale(size, size * 0.92);
        }

        path.clear();
        let near = smooth(6.0, 1.5, self.far);
        for nth in 0..ARMS {
            const JOINTS: usize = 8;

            let (a, b) = (hash(nth + 7), hash(nth + 71));
            let from = p(edge - 2.3, camera.y + half.y * mix(-1.05, 1.05, (nth as f32 + 0.5 * a) / ARMS as f32));
            let reach = 0.55 + 0.45 * (time * (0.9 + 0.7 * a) + 6.3 * b).sin();
            let long = 2.3 + (1.3 + 2.0 * near) * reach;
            let way = p(1.0, 0.0).lerp((prey - from).unit(), 0.25 + 0.6 * near).unit();
            let joint = |nth: usize| {
                let t = nth as f32 / (JOINTS - 1) as f32;
                let curl = (t * 4.4 - time * (2.2 + a) + 6.0 * b).sin() * 0.34 * t;

                (from + way * (long * t) + way.side() * curl, 0.42 * (1.0 - t).powf(1.5) + 0.010)
            };
            smooth_line(path, (0..JOINTS).map(|nth| joint(nth)).map(|(at, wide)| at + way.side() * wide), true);
            smooth_line(path, (0..JOINTS).rev().map(|nth| joint(nth)).map(|(at, wide)| at - way.side() * wide), false);
            path.close();
        }
        path.give_to(&self.arms);

        // The more of it is seen, the more look out of it.
        let deep = (edge - (camera.x - half.x)).clamp(1.4, 2.0 * half.x);
        let count = (2.0 + deep * 0.75) as usize;
        path.clear();
        for nth in 0..EYES.min(count) {
            // Each pair looks for a while, blinks, and is somewhere else the next time.
            let round = 2.6 + 1.7 * hash(nth + 3);
            let (turn, t) = (((time / round) + hash(nth + 9)).floor(), ((time / round) + hash(nth + 9)).fract());
            let seed = turn as usize * 13 + nth * 5;
            let blink = 1.0 - smooth(0.05, 0.0, (t - 0.55).abs());
            let open = smooth(0.06, 0.16, t) * smooth(0.96, 0.86, t) * blink;
            if open < 0.03 {
                continue;
            }
            let size = mix(0.07, 0.13, hash(seed + 1));
            let middle = p(edge - 0.35 - (deep - 0.6) * hash(seed + 2), camera.y + half.y * mix(-0.75, 0.6, hash(seed + 3)));
            for side in [-1.0, 1.0] {
                let at = middle + p(side * size * 1.55, 0.0);
                let corner = |x: f32, y: f32| (at + p(x * size, (y + side * x * 0.28) * size)) * PX;
                let (left, right) = (corner(-1.0, 0.0), corner(1.0, 0.0));
                let [a, b, c, d] = [corner(-0.45, -0.75 * open), corner(0.45, -0.75 * open), corner(0.45, 0.6 * open), corner(-0.45, 0.6 * open)];
                path.move_to(left.x, left.y).cubic_to(a.x, a.y, b.x, b.y, right.x, right.y);
                path.cubic_to(c.x, c.y, d.x, d.y, left.x, left.y).close();
            }
        }
        path.give_to(&self.eyes);
    }
}
