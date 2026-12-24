//! A path tracer for boxes and barrels in the light of an hour, seen from far away.
//!
//! It looks along -z, a little from above and from the right, without perspective: what is one
//! metre further back is seen `LEAN` further to the right and up. So pictures of any width fit
//! next to each other, and a roof shows its top.

use emberline_core::math::Vec3;

use crate::hour::Hour;

/// How far to the right and up a metre of depth is seen.
pub const LEAN: [f32; 2] = [0.16, 0.15];

#[derive(Clone, Copy)]
pub struct Surface {
    pub color: Vec3,
    pub light: Vec3,
    /// How much of a mirror it is.
    pub shine: f32,
    pub rough: f32,
}

impl Surface {
    pub const fn matte(color: Vec3) -> Self {
        Self { color, light: Vec3::ZERO, shine: 0.0, rough: 1.0 }
    }
}

/// What something looks like at a place of it, by how it faces.
pub type Paint = Box<dyn Fn(Vec3, Vec3) -> Surface + Sync>;

#[derive(Clone, Copy)]
pub enum Form {
    /// Between two corners.
    Box(Vec3, Vec3),
    /// Along an axis, 0 to 2, from the middle of one end: how thick and how long.
    Barrel(Vec3, usize, f32, f32),
    Ball(Vec3, f32),
    /// A box of which there is only what is below a plane: which way that faces, and how far
    /// along that it is.
    Cut(Vec3, Vec3, Vec3, f32),
}

pub struct Thing {
    pub form: Form,
    pub paint: usize,
}

#[derive(Default)]
pub struct Scene {
    pub things: Vec<Thing>,
    pub paints: Vec<Paint>,
    tree: Vec<Branch>,
    order: Vec<usize>,
}

struct Branch {
    low: Vec3,
    high: Vec3,
    /// The first of its things and how many, or where its second half is.
    first: usize,
    count: usize,
    second: usize,
}

pub struct Hit {
    pub at: Vec3,
    pub normal: Vec3,
    pub thing: usize,
}

fn part(vector: Vec3, axis: usize) -> f32 {
    [vector.x, vector.y, vector.z][axis]
}

fn with(axis: usize, value: f32) -> Vec3 {
    let mut parts = [0.0; 3];
    parts[axis] = value;

    Vec3::new(parts[0], parts[1], parts[2])
}

fn each(one: Vec3, other: Vec3, of: fn(f32, f32) -> f32) -> Vec3 {
    Vec3::new(of(one.x, other.x), of(one.y, other.y), of(one.z, other.z))
}

impl Form {
    fn bounds(&self) -> (Vec3, Vec3) {
        match *self {
            Self::Box(low, high) | Self::Cut(low, high, ..) => (low, high),
            Self::Barrel(from, axis, radius, long) => {
                let wide = Vec3::ONE * radius - with(axis, radius);

                (from - wide, from + wide + with(axis, long))
            }
            Self::Ball(at, radius) => (at - Vec3::ONE * radius, at + Vec3::ONE * radius),
        }
    }

    fn hit(&self, from: Vec3, way: Vec3, most: f32) -> Option<(f32, Vec3)> {
        const LEAST: f32 = 1e-4;

        match *self {
            Self::Box(low, high) => {
                let (mut near, mut far, mut side) = (f32::MIN, f32::MAX, (0, 0.0));
                let mut exit = (0, 0.0);
                for axis in 0..3 {
                    let (at, by) = (part(from, axis), 1.0 / part(way, axis));
                    let (one, other) = ((part(low, axis) - at) * by, (part(high, axis) - at) * by);
                    let sign = -by.signum();
                    if one.min(other) > near {
                        (near, side) = (one.min(other), (axis, sign));
                    }
                    if one.max(other) < far {
                        (far, exit) = (one.max(other), (axis, -sign));
                    }
                }
                if near > far || far < LEAST {
                    return None;
                }
                let (far, (axis, sign)) = if near > LEAST { (near, side) } else { (far, exit) };

                (far < most).then(|| (far, with(axis, sign)))
            }
            Self::Cut(low, high, up, along) => {
                let (mut near, mut far, mut side, mut exit) = (f32::MIN, f32::MAX, Vec3::ZERO, Vec3::ZERO);
                for axis in 0..3 {
                    let (at, by) = (part(from, axis), 1.0 / part(way, axis));
                    let (one, other) = ((part(low, axis) - at) * by, (part(high, axis) - at) * by);
                    let sign = -by.signum();
                    if one.min(other) > near {
                        (near, side) = (one.min(other), with(axis, sign));
                    }
                    if one.max(other) < far {
                        (far, exit) = (one.max(other), with(axis, -sign));
                    }
                }
                let (over, down) = (up.dot(from) - along, up.dot(way));
                let meets = -over / down;
                if down < 0.0 && meets > near {
                    (near, side) = (meets, up);
                } else if down > 0.0 && meets < far {
                    (far, exit) = (meets, up);
                } else if down == 0.0 && over > 0.0 {
                    return None;
                }
                if near > far || far < LEAST {
                    return None;
                }
                let (far, normal) = if near > LEAST { (near, side) } else { (far, exit) };

                (far < most).then_some((far, normal))
            }
            Self::Barrel(start, axis, radius, long) => {
                let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
                let rel = from - start;
                let (px, py, dx, dy) = (part(rel, u), part(rel, w), part(way, u), part(way, w));
                let (pz, dz) = (part(rel, axis), part(way, axis));
                let mut best: Option<(f32, Vec3)> = None;
                let mut see = |far: f32, normal: Vec3| {
                    if far > LEAST && far < most && best.map_or(true, |(best, _)| far < best) {
                        best = Some((far, normal));
                    }
                };
                let a = dx * dx + dy * dy;
                let b = px * dx + py * dy;
                let c = px * px + py * py - radius * radius;
                let root = b * b - a * c;
                if a > 1e-9 && root > 0.0 {
                    for far in [(-b - root.sqrt()) / a, (-b + root.sqrt()) / a] {
                        if (0.0..long).contains(&(pz + dz * far)) {
                            let normal = with(u, (px + dx * far) / radius) + with(w, (py + dy * far) / radius);
                            see(far, normal);
                        }
                    }
                }
                for (end, sign) in [(0.0, -1.0), (long, 1.0)] {
                    let far = (end - pz) / dz;
                    let (x, y) = (px + dx * far, py + dy * far);
                    if x * x + y * y < radius * radius {
                        see(far, with(axis, sign));
                    }
                }

                best
            }
            Self::Ball(at, radius) => {
                let rel = from - at;
                let b = rel.dot(way);
                let root = b * b - rel.dot(rel) + radius * radius;
                if root < 0.0 {
                    return None;
                }
                let far = [-b - root.sqrt(), -b + root.sqrt()].into_iter().find(|far| *far > LEAST)?;

                (far < most).then(|| (far, (rel + way * far) * (1.0 / radius)))
            }
        }
    }
}

impl Scene {
    pub fn paint(&mut self, paint: impl Fn(Vec3, Vec3) -> Surface + Sync + 'static) -> usize {
        self.paints.push(Box::new(paint));

        self.paints.len() - 1
    }

    pub fn add(&mut self, form: Form, paint: usize) {
        self.things.push(Thing { form, paint });
    }

    /// A box by its corner that is left, low and in front, and its size.
    pub fn block(&mut self, [x, y, z]: [f32; 3], [wide, high, deep]: [f32; 3], paint: usize) {
        self.add(Form::Box(Vec3::new(x, y, z - deep), Vec3::new(x + wide, y + high, z)), paint);
    }

    pub fn build(&mut self) {
        self.order = (0..self.things.len()).collect();
        self.tree.clear();
        let bounds: Vec<_> = self.things.iter().map(|thing| thing.form.bounds()).collect();
        let mut order = std::mem::take(&mut self.order);
        let count = order.len();
        if count > 0 {
            self.split(&bounds, &mut order, 0, count);
        }
        self.order = order;
    }

    fn split(&mut self, bounds: &[(Vec3, Vec3)], order: &mut [usize], first: usize, end: usize) -> usize {
        let within = &mut order[first..end];
        let low = within.iter().map(|&nth| bounds[nth].0).reduce(|a, b| each(a, b, f32::min)).expect("some");
        let high = within.iter().map(|&nth| bounds[nth].1).reduce(|a, b| each(a, b, f32::max)).expect("some");
        let nth = self.tree.len();
        self.tree.push(Branch { low, high, first, count: end - first, second: 0 });
        if end - first > 3 {
            let size = high - low;
            let axis = (0..3).max_by(|&a, &b| part(size, a).total_cmp(&part(size, b))).unwrap_or(0);
            let middle = |nth: usize| part(bounds[nth].0, axis) + part(bounds[nth].1, axis);
            within.sort_by(|&a, &b| middle(a).total_cmp(&middle(b)));
            let half = (first + end) / 2;
            self.split(bounds, order, first, half);
            let second = self.split(bounds, order, half, end);
            (self.tree[nth].count, self.tree[nth].second) = (0, second);
        }

        nth
    }

    pub fn hit(&self, from: Vec3, way: Vec3, most: f32) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        let mut most = most;
        let by = Vec3::new(1.0 / way.x, 1.0 / way.y, 1.0 / way.z);
        let mut stack = [0_usize; 48];
        let mut left = usize::from(!self.tree.is_empty());
        while left > 0 {
            left -= 1;
            let nth = stack[left];
            let branch = &self.tree[nth];
            let (one, other) = ((branch.low - from).times(by), (branch.high - from).times(by));
            let (near, far) = (each(one, other, f32::min), each(one, other, f32::max));
            let near = near.x.max(near.y).max(near.z).max(0.0);
            if near > far.x.min(far.y).min(far.z) || near > most {
                continue;
            }
            if branch.count == 0 {
                stack[left] = nth + 1;
                stack[left + 1] = branch.second;
                left += 2;
                continue;
            }
            for &thing in &self.order[branch.first..branch.first + branch.count] {
                if let Some((far, normal)) = self.things[thing].form.hit(from, way, most) {
                    most = far;
                    best = Some(Hit { at: from + way * far, normal, thing });
                }
            }
        }

        best
    }
}

/// Numbers that look random.
#[derive(Clone, Copy)]
pub struct Dice(pub u64);

impl Dice {
    pub fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let mixed = ((self.0 >> 18) ^ self.0) >> 27;
        let turned = (mixed as u32).rotate_right((self.0 >> 59) as u32);

        (turned >> 8) as f32 / 16_777_216.0
    }

    pub fn between(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.roll()
    }

    fn around(&mut self, normal: Vec3) -> Vec3 {
        let (turn, up) = (self.roll() * std::f32::consts::TAU, 1.0 - 2.0 * self.roll());
        let flat = (1.0 - up * up).max(0.0).sqrt();

        (normal + Vec3::new(flat * turn.cos(), up, flat * turn.sin()) * 0.999).unit()
    }
}

/// A picture as light, with how much of it is there.
#[derive(Clone)]
pub struct Image {
    pub wide: usize,
    pub high: usize,
    pub pixels: Vec<[f32; 4]>,
}

/// What is seen of a scene: from the left and the top of it, in metres, at so many pixels each.
#[derive(Clone, Copy)]
pub struct Shot {
    pub left: f32,
    pub top: f32,
    pub scale: f32,
    pub wide: usize,
    pub high: usize,
    pub rays: usize,
    /// Leaves the ground at y = 0 out, but for the shadows on it. It is so deep.
    pub shadows: Option<[f32; 2]>,
    pub lean: [f32; 2],
}

pub struct Tracer<'a> {
    pub scene: &'a Scene,
    pub hour: Hour,
}

impl Tracer<'_> {
    fn light(&self, mut from: Vec3, mut way: Vec3, dice: &mut Dice) -> (Vec3, f32) {
        let mut light = Vec3::ZERO;
        let mut left = Vec3::ONE;
        for bounce in 0..4 {
            let Some(hit) = self.scene.hit(from, way, 1e4) else {
                if bounce == 0 {
                    return (Vec3::ZERO, 0.0);
                }
                light += left.times(self.hour.sky(way));
                break;
            };
            let surface = self.scene.paints[self.scene.things[hit.thing].paint](hit.at, hit.normal);
            light += left.times(surface.light) * self.hour.lamps;
            let normal = if hit.normal.dot(way) > 0.0 { -hit.normal } else { hit.normal };
            from = hit.at + normal * 2e-3;
            // A pane shines more, the flatter it is looked at.
            let flat = (1.0 + way.dot(normal)).clamp(0.0, 1.0).powi(5);
            let shine = if surface.shine > 0.0 { surface.shine + (1.0 - surface.shine) * flat } else { 0.0 };
            if dice.roll() < shine {
                let mirrored = way - normal * (2.0 * way.dot(normal));
                way = mirrored.lerp(dice.around(normal), surface.rough * surface.rough).unit();
                // The sun itself in it.
                let glint = way.dot(self.hour.sun).max(0.0).powi(180);
                if glint > 0.01 && self.scene.hit(from, self.hour.sun, 1e4).is_none() {
                    light += left.times(self.hour.sun_light) * (glint * 0.7);
                }
                continue;
            }
            left = left.times(surface.color);
            // The sun is no point, so its shadows are soft.
            let jitter = Vec3::new(dice.roll() - 0.5, dice.roll() - 0.5, dice.roll() - 0.5) * 0.035;
            let sun = (self.hour.sun + jitter).unit();
            let faces = normal.dot(sun);
            if faces > 0.0 && self.scene.hit(from, sun, 1e4).is_none() {
                light += left.times(self.hour.sun_light) * (faces * 0.32);
            }
            way = dice.around(normal);
        }

        (Vec3::new(light.x.min(9.0), light.y.min(9.0), light.z.min(9.0)), 1.0)
    }

    /// How much of the light of the ground is taken there.
    fn shade(&self, at: Vec3, dice: &mut Dice) -> f32 {
        let from = at + Vec3::Y * 2e-3;
        let jitter = Vec3::new(dice.roll() - 0.5, dice.roll() - 0.5, dice.roll() - 0.5) * 0.035;
        let is_sunny = self.scene.hit(from, (self.hour.sun + jitter).unit(), 1e4).is_none();
        let is_open = self.scene.hit(from, dice.around(Vec3::Y), 6.0).is_none();

        1.0 - if is_sunny { 0.62 } else { 0.0 } - if is_open { 0.38 } else { 0.0 }
    }

    pub fn draw(&self, shot: Shot) -> Image {
        let threads = std::thread::available_parallelism().map_or(4, |count| count.get().saturating_sub(2).max(2));
        let mut pixels = vec![[0.0; 4]; shot.wide * shot.high];
        let next = std::sync::atomic::AtomicUsize::new(0);
        let rows: Vec<_> = pixels.chunks_mut(shot.wide).map(std::sync::Mutex::new).collect();
        std::thread::scope(|scope| {
            for _ in 0..threads {
                scope.spawn(|| loop {
                    let y = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(row) = rows.get(y) else { break };
                    let mut row = row.lock().expect("one at a time");
                    for (x, pixel) in row.iter_mut().enumerate() {
                        *pixel = self.pixel(&shot, x, y);
                    }
                });
            }
        });

        Image { wide: shot.wide, high: shot.high, pixels }
    }

    fn pixel(&self, shot: &Shot, x: usize, y: usize) -> [f32; 4] {
        let mut dice = Dice((y as u64) << 32 ^ (x as u64) << 8 ^ 0x9E37_79B9);
        dice.roll();
        let way = Vec3::new(-shot.lean[0], -shot.lean[1], -1.0);
        let unit = way.unit();
        let (mut sum, mut there, mut shade) = (Vec3::ZERO, 0.0, 0.0);
        let side = (shot.rays as f32).sqrt().ceil() as usize;
        for nth in 0..side * side {
            let (u, v) = ((nth % side) as f32, (nth / side) as f32);
            let px = (x as f32 + (u + dice.roll()) / side as f32) / shot.scale + shot.left;
            let py = shot.top - (y as f32 + (v + dice.roll()) / side as f32) / shot.scale;
            let from = Vec3::new(px, py, 0.0) - way * 60.0;
            let (light, alpha) = self.light(from, unit, &mut dice);
            if alpha > 0.0 {
                sum += light;
                there += 1.0;
            } else if let Some([near, far]) = shot.shadows {
                // Where the ray meets the ground.
                let at = Vec3::new(px, py, 0.0) + way * (py / shot.lean[1].max(1e-6));
                if (far..near).contains(&at.z) {
                    shade += self.shade(Vec3::new(at.x, 0.0, at.z), &mut dice);
                }
            }
        }
        let count = (side * side) as f32;
        let (there, shade) = (there / count, shade / count * 0.72);
        let alpha = there + shade;
        if alpha <= 0.0 {
            return [0.0; 4];
        }
        // A shadow is of the violet of the sky.
        let color = (sum * (1.0 / count) + self.hour.shade * shade) * (1.0 / alpha);

        [color.x, color.y, color.z, alpha.min(1.0)]
    }
}
