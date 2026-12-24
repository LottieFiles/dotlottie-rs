//! Boxes, barrels and balls, and which of them a ray meets.
//!
//! It looks along -z, a little from above and from the right, without perspective: what is one
//! metre further back is seen `LEAN` further to the right and up. So pictures of any width fit
//! next to each other, and a roof shows its top.

use emberline_core::math::Vec3;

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
    order: Vec<u32>,
}

/// Two halves of what is in a scene.
#[derive(Clone, Copy)]
struct Branch {
    low: [Vec3; 2],
    high: [Vec3; 2],
    /// Which branch each is, or where its things begin and `LEAF` with how many they are.
    next: [u32; 2],
}

/// So many of the things of a half are looked at one by one.
const LEAF: u32 = 1 << 31;
const COUNT: u32 = 28;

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

/// Where something is looked for, and which way.
#[derive(Clone, Copy)]
pub struct Ray {
    pub from: Vec3,
    pub way: Vec3,
    /// One by each part of the way.
    by: Vec3,
}

impl Ray {
    pub fn new(from: Vec3, way: Vec3) -> Self {
        Self { from, way, by: Vec3::new(1.0 / way.x, 1.0 / way.y, 1.0 / way.z) }
    }
}

/// What is nearer than that is what the ray comes from.
const LEAST: f32 = 1e-4;

/// Those of the standard library look for what is no number, which takes long.
fn least(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

fn most(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Where a ray gets into a box and out of it.
#[inline(always)]
fn through(low: Vec3, high: Vec3, ray: &Ray) -> (f32, f32) {
    let one = [(low.x - ray.from.x) * ray.by.x, (low.y - ray.from.y) * ray.by.y, (low.z - ray.from.z) * ray.by.z];
    let other = [(high.x - ray.from.x) * ray.by.x, (high.y - ray.from.y) * ray.by.y, (high.z - ray.from.z) * ray.by.z];
    let near = most(most(least(one[0], other[0]), least(one[1], other[1])), least(one[2], other[2]));
    let far = least(least(most(one[0], other[0]), most(one[1], other[1])), most(one[2], other[2]));

    (near, far)
}

/// The nearer of two that is before the eye.
fn first(near: f32, far: f32) -> Option<f32> {
    if near > LEAST {
        Some(near)
    } else if far > LEAST {
        Some(far)
    } else {
        None
    }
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

    /// How far away it is.
    fn far(&self, ray: &Ray) -> Option<f32> {
        match *self {
            Self::Box(low, high) => {
                let (near, far) = through(low, high, ray);

                if near > far { None } else { first(near, far) }
            }
            Self::Cut(low, high, up, along) => {
                let (mut near, mut far) = through(low, high, ray);
                let (over, down) = (up.dot(ray.from) - along, up.dot(ray.way));
                let meets = -over / down;
                if down < 0.0 {
                    near = most(near, meets);
                } else if down > 0.0 {
                    far = least(far, meets);
                } else if over > 0.0 {
                    return None;
                }

                if near > far { None } else { first(near, far) }
            }
            Self::Barrel(start, axis, radius, long) => {
                let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
                let rel = ray.from - start;
                let (px, py, dx, dy) = (part(rel, u), part(rel, w), part(ray.way, u), part(ray.way, w));
                let (one, other) = (-part(rel, axis) * part(ray.by, axis), (long - part(rel, axis)) * part(ray.by, axis));
                let (near, far) = (least(one, other), most(one, other));
                let (a, b, c) = (dx * dx + dy * dy, px * dx + py * dy, px * px + py * py - radius * radius);
                let root = b * b - a * c;
                if root <= 0.0 || a < 1e-9 {
                    return if a < 1e-9 && c < 0.0 { first(near, far) } else { None };
                }
                let (root, by) = (root.sqrt(), 1.0 / a);
                let (near, far) = (most(near, (-b - root) * by), least(far, (-b + root) * by));

                if near > far { None } else { first(near, far) }
            }
            Self::Ball(at, radius) => {
                let rel = ray.from - at;
                let b = rel.dot(ray.way);
                // By how close the ray gets to the middle: `b` squared would be too large to tell a
                // leaf from what is a hand's breadth away, from as far as the eye is.
                let near = rel - ray.way * b;
                let root = radius * radius - near.dot(near);
                if root < 0.0 {
                    return None;
                }

                first(-b - root.sqrt(), -b + root.sqrt())
            }
        }
    }

    /// The part of its outside that a place on it is of: the number of that, some places on it to
    /// look from, and which way it faces. Large sides are of many parts.
    pub fn patch(&self, at: Vec3, out: Vec3) -> (u64, [Vec3; 5], Vec3) {
        /// How large a part is, in metres.
        const LARGE: f32 = 0.8;
        /// Where to look from, in it.
        const PLACES: [[f32; 2]; 5] = [[0.5, 0.5], [0.2, 0.3], [0.8, 0.7], [0.25, 0.8], [0.75, 0.2]];

        let (low, high) = self.bounds();
        let sizes = [out.x.abs(), out.y.abs(), out.z.abs()];
        let axis = if sizes[0] > most(sizes[1], sizes[2]) { 0 } else if sizes[1] > sizes[2] { 1 } else { 2 };
        let is_up = part(out, axis) > 0.0;
        let flat = with(axis, if is_up { 1.0 } else { -1.0 });
        let (u, w) = ((axis + 1) % 3, (axis + 2) % 3);
        let edge = part(if is_up { high } else { low }, axis);
        // Those of what is round have it in the middle.
        let is_split = |side: usize| match *self {
            Self::Box(..) | Self::Cut(..) => true,
            Self::Barrel(_, along, ..) => side == along,
            Self::Ball(..) => false,
        };
        let [one, other] = [u, w].map(|side| {
            let (low, high) = (part(low, side), part(high, side));
            if !is_split(side) {
                return (0, low, high);
            }
            let nth = (part(at, side) / LARGE).floor();

            (nth as i64, most(low, nth * LARGE), least(high, (nth + 1.0) * LARGE))
        });
        let (slope, normal) = match *self {
            Self::Cut(_, _, up, along) if out.dot(up) > 0.99 => (Some((up, along)), up),
            _ => (None, flat),
        };
        let places = PLACES.map(|[x, y]| {
            let place = with(u, one.1 + (one.2 - one.1) * x) + with(w, other.1 + (other.2 - other.1) * y);
            let edge = slope.map_or(edge, |(up, along)| (along - up.dot(place)) / part(up, axis));

            place + with(axis, edge)
        });
        // A ball may be all within others but for where it is seen.
        let (places, normal) = if matches!(self, Self::Ball(..)) { ([at; 5], out) } else { (places, normal) };
        let nth = |nth: i64| (nth & 0xFFFF) as u64;

        ((nth(one.0) << 20 | nth(other.0) << 4) | (axis as u64) << 1 | u64::from(is_up) | u64::from(slope.is_some()) << 3, places, normal)
    }

    /// Which way it faces at a place on it.
    fn normal(&self, at: Vec3) -> Vec3 {
        // The side that the place is closest to.
        let side = |low: Vec3, high: Vec3| {
            let mut best = (f32::MAX, Vec3::Y);
            for axis in 0..3 {
                for (edge, sign) in [(low, -1.0), (high, 1.0)] {
                    let off = (part(at, axis) - part(edge, axis)).abs();
                    if off < best.0 {
                        best = (off, with(axis, sign));
                    }
                }
            }

            best
        };
        match *self {
            Self::Box(low, high) => side(low, high).1,
            Self::Cut(low, high, up, along) => {
                let (off, normal) = side(low, high);

                if (up.dot(at) - along).abs() < off { up } else { normal }
            }
            Self::Barrel(start, axis, radius, long) => {
                let rel = at - start;
                let up = part(rel, axis);
                let out = (rel - with(axis, up)) * (1.0 / radius);
                let off = (1.0 - out.length()).abs() * radius;
                let (foot, head) = (up.abs(), (long - up).abs());
                if foot.min(head) < off {
                    with(axis, if foot < head { -1.0 } else { 1.0 })
                } else {
                    out
                }
            }
            Self::Ball(middle, radius) => (at - middle) * (1.0 / radius),
        }
    }
}

/// Rays that all go the same way. What each can meet is known by where it goes through a grid
/// that lies across them.
pub struct Beam {
    ray: Ray,
    across: [Vec3; 2],
    low: [f32; 2],
    /// Squares in a metre, and how many there are.
    by: f32,
    size: [usize; 2],
    /// Where the things of each square begin. Those that a ray gets out of last come first if it
    /// is to be known whether there is any, or else those that it gets into first.
    starts: Vec<u32>,
    things: Vec<(u16, f32)>,
    is_any: bool,
}

impl Beam {
    /// `square` is how large those of the grid are.
    pub fn new(scene: &Scene, way: Vec3, square: f32, is_any: bool) -> Self {
        let side = way.cross(Vec3::Y).unit();
        let across = [side, side.cross(way)];
        // Where each thing is in the grid, and where along the way.
        let spans: Vec<[[f32; 2]; 3]> = scene
            .things
            .iter()
            .map(|thing| {
                let (low, high) = thing.form.bounds();
                let (middle, half) = ((low + high) * 0.5, (high - low) * 0.5);

                [across[0], across[1], way].map(|axis| {
                    let reach = match thing.form {
                        Form::Ball(_, radius) => radius,
                        _ => (axis.x * half.x).abs() + (axis.y * half.y).abs() + (axis.z * half.z).abs(),
                    };

                    [middle.dot(axis) - reach, middle.dot(axis) + reach]
                })
            })
            .collect();
        let edge = |axis: usize, side: usize, of: fn(f32, f32) -> f32| spans.iter().map(|span| span[axis][side]).reduce(of).unwrap_or(0.0);
        let low = [edge(0, 0, f32::min), edge(1, 0, f32::min)];
        let size = [0, 1].map(|axis| ((edge(axis, 1, f32::max) - low[axis]) / square) as usize + 1);
        let mut order: Vec<u16> = (0..spans.len() as u16).collect();
        let key = |nth: u16| if is_any { -spans[nth as usize][2][1] } else { spans[nth as usize][2][0] };
        order.sort_by(|&a, &b| key(a).total_cmp(&key(b)));
        let squares = |nth: u16| {
            let span = &spans[nth as usize];
            let [x, y] = [0, 1].map(|axis| {
                let at = |edge: f32| ((edge - low[axis]) / square) as usize;

                at(span[axis][0])..=at(span[axis][1]).min(size[axis] - 1)
            });

            y.flat_map(move |y| x.clone().map(move |x| y * size[0] + x))
        };
        let mut starts = vec![0; size[0] * size[1] + 1];
        order.iter().flat_map(|&nth| squares(nth)).for_each(|square| starts[square + 1] += 1);
        for square in 1..starts.len() {
            starts[square] += starts[square - 1];
        }
        let mut next = starts.clone();
        let mut things = vec![(0, 0.0); starts[starts.len() - 1] as usize];
        for &nth in &order {
            for square in squares(nth) {
                things[next[square] as usize] = (nth, key(nth));
                next[square] += 1;
            }
        }

        Self { ray: Ray::new(Vec3::ZERO, way), across, low, by: 1.0 / square, size, starts, things, is_any }
    }

    pub fn way(&self) -> Vec3 {
        self.ray.way
    }

    fn near(&self, from: Vec3) -> &[(u16, f32)] {
        let [x, y] = [0, 1].map(|axis| (from.dot(self.across[axis]) - self.low[axis]) * self.by);
        if x < 0.0 || y < 0.0 || x as usize >= self.size[0] || y as usize >= self.size[1] {
            return &[];
        }
        let square = y as usize * self.size[0] + x as usize;

        &self.things[self.starts[square] as usize..self.starts[square + 1] as usize]
    }

    /// Whether a ray from there meets nothing.
    pub fn is_clear(&self, scene: &Scene, from: Vec3) -> bool {
        debug_assert!(self.is_any);
        let ray = Ray { from, ..self.ray };
        let start = -from.dot(ray.way);
        for &(nth, last) in self.near(from) {
            // All that are left are behind it.
            if last > start {
                return true;
            }
            if scene.things[nth as usize].form.far(&ray).is_some() {
                return false;
            }
        }

        true
    }

    /// What a ray from there meets first.
    pub fn hit(&self, scene: &Scene, from: Vec3) -> Option<Hit> {
        debug_assert!(!self.is_any);
        let ray = Ray { from, ..self.ray };
        let start = from.dot(ray.way);
        let mut best = (f32::MAX, 0);
        for &(nth, begins) in self.near(from) {
            if begins - start > best.0 {
                break;
            }
            if let Some(far) = scene.things[nth as usize].form.far(&ray).filter(|far| *far < best.0) {
                best = (far, nth as usize);
            }
        }

        (best.0 < f32::MAX).then(|| scene.hit_at(&ray, best.0, best.1))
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
        let bounds: Vec<_> = self.things.iter().map(|thing| thing.form.bounds()).collect();
        let mut order: Vec<u32> = (0..bounds.len() as u32).collect();
        self.tree.clear();
        self.split(&bounds, &mut order, 0);
        self.order = order;
    }

    /// Puts what is close to each other in one half. `first` is how many are before these.
    fn split(&mut self, bounds: &[(Vec3, Vec3)], order: &mut [u32], first: u32) -> u32 {
        let around = |order: &[u32]| {
            let all = order.iter().map(|&nth| bounds[nth as usize]);

            all.reduce(|a, b| (each(a.0, b.0, f32::min), each(a.1, b.1, f32::max))).unwrap_or((Vec3::ONE, Vec3::ZERO))
        };
        let cost = |order: &[u32]| {
            let (low, high) = around(order);
            let size = high - low;

            (size.x * size.y + size.y * size.z + size.z * size.x) * order.len() as f32
        };
        // Of some ways to split them, the one with the least to look at.
        let mut best = (f32::MAX, 0, order.len() / 2);
        for axis in 0..3 {
            let middle = |nth: u32| part(bounds[nth as usize].0, axis) + part(bounds[nth as usize].1, axis);
            order.sort_by(|&a, &b| middle(a).total_cmp(&middle(b)));
            for nth in 1..12 {
                let half = order.len() * nth / 12;
                if half == 0 {
                    continue;
                }
                let cost = cost(&order[..half]) + cost(&order[half..]);
                if cost < best.0 {
                    best = (cost, axis, half);
                }
            }
        }
        let (_, axis, half) = best;
        let middle = |nth: u32| part(bounds[nth as usize].0, axis) + part(bounds[nth as usize].1, axis);
        order.sort_by(|&a, &b| middle(a).total_cmp(&middle(b)));
        let (one, other) = order.split_at_mut(half);
        let ((low, high), (other_low, other_high)) = (around(one), around(other));
        let own = self.tree.len();
        self.tree.push(Branch { low: [low, other_low], high: [high, other_high], next: [0; 2] });
        for (nth, (part, first)) in [(one, first), (other, first + half as u32)].into_iter().enumerate() {
            let next = if part.len() > 2 { self.split(bounds, part, first) } else { LEAF | (part.len() as u32) << COUNT | first };
            self.tree[own].next[nth] = next;
        }

        own as u32
    }

    /// Whether a place is within something.
    pub fn is_within(&self, at: Vec3) -> bool {
        self.hit(at, Vec3::Y, 1e4).is_some_and(|hit| hit.normal.y > 0.0)
    }

    fn hit_at(&self, ray: &Ray, far: f32, thing: usize) -> Hit {
        let at = ray.from + ray.way * far;

        Hit { at, normal: self.things[thing].form.normal(at), thing }
    }

    /// What is met first, if it is not further away than `within`.
    pub fn hit(&self, from: Vec3, way: Vec3, within: f32) -> Option<Hit> {
        let ray = Ray::new(from, way);
        let mut best = (within, usize::MAX);
        let mut stack = [(0_u32, 0.0_f32); 48];
        let mut left = 1;
        while left > 0 {
            left -= 1;
            let (nth, near) = stack[left];
            if near > best.0 {
                continue;
            }
            if nth & LEAF != 0 {
                let (first, count) = ((nth & ((1 << COUNT) - 1)) as usize, (nth >> COUNT & 7) as usize);
                for &thing in &self.order[first..first + count] {
                    if let Some(far) = self.things[thing as usize].form.far(&ray).filter(|far| *far < best.0) {
                        best = (far, thing as usize);
                    }
                }
                continue;
            }
            // The nearer half is looked at first, as it may hide the other.
            let branch = &self.tree[nth as usize];
            let [one, other] = [0, 1].map(|half| {
                let (near, far) = through(branch.low[half], branch.high[half], &ray);

                (branch.next[half], if near > far || far < 0.0 { f32::MAX } else { near })
            });
            let (one, other) = if one.1 < other.1 { (other, one) } else { (one, other) };
            for half in [one, other] {
                if half.1 < best.0 {
                    stack[left] = half;
                    left += 1;
                }
            }
        }

        (best.1 != usize::MAX).then(|| self.hit_at(&ray, best.0, best.1))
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

    pub fn around(&mut self, normal: Vec3) -> Vec3 {
        let (turn, up) = (self.roll() * std::f32::consts::TAU, 1.0 - 2.0 * self.roll());
        let flat = (1.0 - up * up).max(0.0).sqrt();

        (normal + Vec3::new(flat * turn.cos(), up, flat * turn.sin()) * 0.999).unit()
    }
}

