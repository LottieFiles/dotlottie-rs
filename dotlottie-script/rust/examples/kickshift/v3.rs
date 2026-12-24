//! Points in the arena and the camera that looks at them.
//!
//! `x` runs along the pitch from the home goal to the away goal, `y` across
//! it, `z` up. A heading of 0 faces `+x` and grows towards `+y`, so that on
//! a map drawn with `y` down a car turning right turns clockwise.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

use dotlottie_script::{Affine, Path, Shape};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);

    pub fn dot(self, other: V3) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: V3) -> V3 {
        v3(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }

    /// The length on the ground, ignoring height.
    pub fn len2(self) -> f32 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn norm(self) -> V3 {
        let len = self.len();
        if len > 1e-6 {
            self * (1.0 / len)
        } else {
            V3::ZERO
        }
    }

    pub fn flat(self) -> V3 {
        v3(self.x, self.y, 0.0)
    }

    pub fn lerp(self, other: V3, t: f32) -> V3 {
        self + (other - self) * t
    }

    /// Turned about the vertical by an angle given as its sine and cosine.
    pub fn turned(self, sin: f32, cos: f32) -> V3 {
        v3(
            self.x * cos - self.y * sin,
            self.x * sin + self.y * cos,
            self.z,
        )
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for V3 {
    type Output = V3;
    fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for V3 {
    type Output = V3;
    fn mul(self, s: f32) -> V3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
}

impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}

impl AddAssign for V3 {
    fn add_assign(&mut self, o: V3) {
        *self = *self + o;
    }
}

impl SubAssign for V3 {
    fn sub_assign(&mut self, o: V3) {
        *self = *self - o;
    }
}

/// The unit vector on the ground a heading faces.
pub fn heading(angle: f32) -> V3 {
    let (sin, cos) = angle.sin_cos();
    v3(cos, sin, 0.0)
}

/// The shortest turn from one heading to another, from -PI to PI.
pub fn turn_to(from: f32, to: f32) -> f32 {
    let mut turn = (to - from) % std::f32::consts::TAU;
    if turn > std::f32::consts::PI {
        turn -= std::f32::consts::TAU;
    } else if turn < -std::f32::consts::PI {
        turn += std::f32::consts::TAU;
    }
    turn
}

pub fn approach(value: f32, target: f32, step: f32) -> f32 {
    if value < target {
        (value + step).min(target)
    } else {
        (value - step).max(target)
    }
}

/// Nothing nearer the camera than this is drawn.
pub const NEAR: f32 = 24.0;

/// A point as the camera has it: across, up and away.
pub type Seen = V3;

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub pos: V3,
    pub yaw: f32,
    /// How far below level it looks.
    pub pitch: f32,
    pub focal: f32,
    /// Where on the stage the middle of the view is.
    pub center: (f32, f32),
    right: V3,
    up: V3,
    fwd: V3,
    /// Whether it is outside of the arena, looking in through what is not drawn then: the walls
    /// and stands that have their backs to it. Of those that face it none hides another.
    pub is_outside: bool,
    /// How far the view reaches left, right, down and up, for each unit away.
    reach: [f32; 4],
}

impl Camera {
    pub fn new() -> Self {
        let mut camera = Self {
            pos: v3(0.0, 0.0, 200.0),
            yaw: 0.0,
            pitch: 0.2,
            focal: 700.0,
            center: (640.0, 360.0),
            right: V3::ZERO,
            up: V3::ZERO,
            fwd: V3::ZERO,
            is_outside: false,
            reach: [1.0; 4],
        };
        camera.aim();
        camera
    }

    /// Works out the axes after the place or the angles changed.
    pub fn aim(&mut self) {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.fwd = v3(cy * cp, sy * cp, -sp);
        self.right = v3(-sy, cy, 0.0);
        self.up = v3(cy * sp, sy * sp, cp);
    }

    pub fn see(&self, point: V3) -> Seen {
        let d = point - self.pos;
        v3(d.dot(self.right), d.dot(self.up), d.dot(self.fwd))
    }

    /// Where on the stage what the camera has at `seen` is drawn.
    pub fn place(&self, seen: Seen) -> (f32, f32) {
        let k = self.focal / seen.z;
        (self.center.0 + seen.x * k, self.center.1 - seen.y * k)
    }

    /// Where a point is drawn and how far away it is, when in front.
    pub fn project(&self, point: V3) -> Option<(f32, f32, f32)> {
        let seen = self.see(point);
        (seen.z > NEAR).then(|| {
            let (x, y) = self.place(seen);
            (x, y, seen.z)
        })
    }

    /// Stage units a unit of the arena covers at that distance.
    pub fn scale_at(&self, depth: f32) -> f32 {
        self.focal / depth
    }

    /// Where the level horizon is on the stage.
    pub fn horizon(&self) -> f32 {
        self.center.1 - self.focal * self.pitch.tan()
    }

    /// Sets how far to each side the view reaches, from the part of the
    /// stage the canvas shows.
    pub fn frame(&mut self, x: f32, y: f32, width: f32, height: f32) {
        let margin = 6.0;
        let (cx, cy) = self.center;
        self.reach = [
            (cx - x + margin) / self.focal,
            (x + width - cx + margin) / self.focal,
            (y + height - cy + margin) / self.focal,
            (cy - y + margin) / self.focal,
        ];
    }

    /// How far inside each side of the view a point is; negative is outside.
    fn inside(&self, seen: Seen, side: usize) -> f32 {
        match side {
            0 => seen.z - NEAR,
            1 => seen.x + seen.z * self.reach[0],
            2 => seen.z * self.reach[1] - seen.x,
            3 => seen.y + seen.z * self.reach[2],
            _ => seen.z * self.reach[3] - seen.y,
        }
    }

    /// A bit for each side of the view the point is outside of.
    fn outside(&self, seen: Seen) -> u8 {
        let reach = &self.reach;
        (seen.z < NEAR) as u8
            | ((seen.x < -seen.z * reach[0]) as u8) << 1
            | ((seen.x > seen.z * reach[1]) as u8) << 2
            | ((seen.y < -seen.z * reach[2]) as u8) << 3
            | ((seen.y > seen.z * reach[3]) as u8) << 4
    }

    /// Whether any of a ball of that radius may be in the view.
    pub fn shows(&self, middle: Seen, radius: f32) -> bool {
        (0..5).all(|side| self.inside(middle, side) > -2.0 * radius)
    }

    /// Where the flat disc is drawn that has `u` and `v` from its middle to its edge.
    ///
    /// A circle in perspective is an ellipse, and this is that very one, however near it is.
    /// Only a gradient in it is a little off, as the middle of the ellipse is not where the
    /// middle of the circle is seen.
    pub fn disc(&self, middle: V3, u: V3, v: V3) -> Disc {
        let turned = |way: V3| v3(way.dot(self.right), way.dot(self.up), way.dot(self.fwd));
        let (middle, u, v) = (self.see(middle), turned(u), turned(v));
        // The same circle from where only the first of the two leads away from here.
        let away = u.z.hypot(v.z);
        if middle.z + away < NEAR {
            return Disc::Gone;
        }
        if middle.z - away < NEAR {
            return Disc::Near;
        }
        let (u, v) = if away > 1e-6 {
            let (cos, sin) = (u.z / away, v.z / away);
            (u * cos + v * sin, v * cos - u * sin)
        } else {
            (u, v)
        };
        let slant = away / middle.z;
        let left = 1.0 - slant * slant;
        let by = 1.0 / (middle.z * left);
        let p = (u - middle * slant) * by;
        let q = v * (by * left.sqrt());
        let at = (middle - u * slant) * by;

        let (wide, high) = (p.x.hypot(q.x), p.y.hypot(q.y));
        let [left, right, down, up] = self.reach;
        if at.x + wide < -left || at.x - wide > right || at.y + high < -down || at.y - high > up {
            return Disc::Gone;
        }
        let f = self.focal;
        Disc::Whole(Affine {
            a: p.x * f,
            b: -p.y * f,
            c: q.x * f,
            d: -q.y * f,
            tx: self.center.0 + at.x * f,
            ty: self.center.1 - at.y * f,
        })
    }

    /// Adds a strip that need not be flat: `points` run along one of its
    /// edges and back along the other. Cut by the near side of the view, a
    /// strip that bends would be closed across the gap wrongly, so there it
    /// is added a flat piece at a time.
    pub fn ribbon(&self, points: &[V3], clip: &mut Clip, path: &mut Path) {
        let near = points
            .iter()
            .any(|&point| (point - self.pos).dot(self.fwd) < NEAR);
        if !near && !self.is_outside {
            self.polygon(points, clip, path);
            return;
        }
        let count = points.len();
        for index in 0..(count / 2).saturating_sub(1) {
            let piece = [
                points[index],
                points[index + 1],
                points[count - 2 - index],
                points[count - 1 - index],
            ];
            if !self.is_outside || self.faces(&piece) {
                self.polygon(&piece, clip, path);
            }
        }
    }

    /// Whether the side of it is seen that it has to the inside of the arena, for what goes
    /// round it: along its low edge the way the outline does, and back along its high edge.
    pub fn faces(&self, quad: &[V3; 4]) -> bool {
        let out = (quad[1] - quad[0]).cross(quad[3] - quad[0]);

        out.dot(self.pos - quad[0]) < 0.0
    }

    /// Adds the outline of a flat polygon to `path`, cut to the view.
    /// Returns whether any of it is left.
    ///
    /// Cutting matters beyond what is behind the camera: a floor that runs
    /// under the camera projects to points far off the canvas, and filling
    /// costs by the length of an outline, on the canvas or not.
    pub fn polygon(&self, points: &[V3], clip: &mut Clip, path: &mut Path) -> bool {
        clip.a.clear();
        let (mut any, mut all) = (0u8, 0xFFu8);
        for &point in points {
            let seen = self.see(point);
            let bits = self.outside(seen);
            any |= bits;
            all &= bits;
            clip.a.push(seen);
        }
        if all != 0 {
            return false;
        }
        for side in 0..5 {
            if any & (1 << side) == 0 {
                continue;
            }
            clip.b.clear();
            let count = clip.a.len();
            if count < 3 {
                return false;
            }
            let mut last = clip.a[count - 1];
            let mut last_in = self.inside(last, side);
            for &seen in &clip.a {
                let now_in = self.inside(seen, side);
                if (now_in >= 0.0) != (last_in >= 0.0) {
                    clip.b.push(last.lerp(seen, last_in / (last_in - now_in)));
                }
                if now_in >= 0.0 {
                    clip.b.push(seen);
                }
                (last, last_in) = (seen, now_in);
            }
            std::mem::swap(&mut clip.a, &mut clip.b);
        }
        if clip.a.len() < 3 {
            return false;
        }
        for (index, &seen) in clip.a.iter().enumerate() {
            let (x, y) = self.place(seen);
            if index == 0 {
                path.move_to(x, y);
            } else {
                path.line_to(x, y);
            }
        }
        path.close();
        true
    }

    /// Adds a line between two points to `path`, cut the same way.
    pub fn line(&self, a: V3, b: V3, path: &mut Path) -> bool {
        let (mut a, mut b) = (self.see(a), self.see(b));
        for side in 0..5 {
            let (a_in, b_in) = (self.inside(a, side), self.inside(b, side));
            if a_in < 0.0 && b_in < 0.0 {
                return false;
            }
            if a_in < 0.0 {
                a = a.lerp(b, a_in / (a_in - b_in));
            } else if b_in < 0.0 {
                b = b.lerp(a, b_in / (b_in - a_in));
            }
        }
        let (ax, ay) = self.place(a);
        let (bx, by) = self.place(b);
        path.move_to(ax, ay).line_to(bx, by);
        true
    }
}

/// Room to cut polygons in, kept from one to the next.
#[derive(Default)]
pub struct Clip {
    a: Vec<Seen>,
    b: Vec<Seen>,
}

/// How a flat disc is seen.
#[derive(Clone, Copy, Debug)]
pub enum Disc {
    /// Not in the view.
    Gone,
    /// Some of it is so near that it may be behind.
    Near,
    /// What takes the circle of radius 1 to it.
    Whole(Affine),
}

/// Adds what the matrix makes of the circle of radius 1, either way round.
fn oval(path: &mut Path, m: &Affine, back: bool) {
    // What makes a curve of a quarter of a circle.
    const HANDLE: f32 = 0.552_284_8;

    let s = if back { -1.0 } else { 1.0 };
    let at = |x: f32, y: f32| {
        let y = y * s;
        (m.a * x + m.c * y + m.tx, m.b * x + m.d * y + m.ty)
    };
    let (x, y) = at(1.0, 0.0);
    path.move_to(x, y);
    for (cos, sin) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
        let (x1, y1) = at(cos - sin * HANDLE, sin + cos * HANDLE);
        let (x2, y2) = at(-sin + cos * HANDLE, cos + sin * HANDLE);
        let (x, y) = at(-sin, cos);
        path.cubic_to(x1, y1, x2, y2, x, y);
    }
    path.close();
}

/// What puts what is in the arena on the stage, one shape after the other.
#[derive(Default)]
pub struct Pen {
    clip: Clip,
    pub path: Path,
}

impl Pen {
    /// Adds the outline of what is flat.
    pub fn add(&mut self, camera: &Camera, points: &[V3]) {
        camera.polygon(points, &mut self.clip, &mut self.path);
    }

    /// Adds a strip that may bend.
    pub fn ribbon(&mut self, camera: &Camera, points: &[V3]) {
        camera.ribbon(points, &mut self.clip, &mut self.path);
    }

    /// Adds a disc that lies flat.
    pub fn disc(&mut self, camera: &Camera, middle: V3, radius: f32) {
        match camera.disc(middle, v3(radius, 0.0, 0.0), v3(0.0, radius, 0.0)) {
            Disc::Gone => {}
            Disc::Near => self.add(camera, &round(middle, radius)),
            Disc::Whole(matrix) => oval(&mut self.path, &matrix, false),
        }
    }

    /// Adds what is between two circles that lie flat.
    pub fn ring(&mut self, camera: &Camera, middle: V3, inner: f32, outer: f32) {
        let of = |radius: f32| camera.disc(middle, v3(radius, 0.0, 0.0), v3(0.0, radius, 0.0));
        match (of(outer), of(inner)) {
            (Disc::Gone, _) => {}
            (Disc::Whole(outer), Disc::Whole(inner)) => {
                oval(&mut self.path, &outer, false);
                // The other way round, which leaves it open.
                oval(&mut self.path, &inner, true);
            }
            (Disc::Whole(outer), _) => oval(&mut self.path, &outer, false),
            (Disc::Near, _) => {
                let (outer, inner) = (round(middle, outer), round(middle, inner));
                for nth in 0..outer.len() {
                    let next = (nth + 1) % outer.len();
                    self.add(camera, &[outer[nth], outer[next], inner[next], inner[nth]]);
                }
            }
        }
    }

    /// Adds a circle that always faces the camera.
    pub fn ball(&mut self, camera: &Camera, middle: V3, radius: f32) {
        let seen = camera.see(middle);
        if seen.z < NEAR + radius || !camera.shows(seen, radius) {
            return;
        }
        let (tx, ty) = camera.place(seen);
        let radius = radius * camera.scale_at(seen.z);
        let matrix = Affine {
            a: radius,
            b: 0.0,
            c: 0.0,
            d: radius,
            tx,
            ty,
        };
        oval(&mut self.path, &matrix, false);
    }

    /// Adds what stands upright at that place and always faces the camera, as an outline of how
    /// far to the right and up.
    pub fn figure(&mut self, camera: &Camera, seen: Seen, size: f32, outline: &[(f32, f32)]) {
        let (x, y) = camera.place(seen);
        let size = size * camera.scale_at(seen.z);
        for (nth, (right, up)) in outline.iter().enumerate() {
            let (x, y) = (x + right * size, y - up * size);
            if nth == 0 {
                self.path.move_to(x, y);
            } else {
                self.path.line_to(x, y);
            }
        }
        self.path.close();
    }

    /// Has the shape be all that was added since the last.
    pub fn give_to(&mut self, shape: &Shape) {
        self.path.give_to(shape);
        self.path.clear();
    }
}

/// Points around a circle that lies flat, for what is too near to be an ellipse.
fn round(middle: V3, radius: f32) -> [V3; 40] {
    std::array::from_fn(|nth| middle + heading(nth as f32 / 40.0 * std::f32::consts::TAU) * radius)
}
