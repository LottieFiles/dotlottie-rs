use std::ops::{Add, AddAssign, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0, 1.0);
    pub const X: Self = Self::new(1.0, 0.0, 0.0);
    pub const Y: Self = Self::new(0.0, 1.0, 0.0);
    pub const Z: Self = Self::new(0.0, 0.0, 1.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    pub fn cross(self, other: Self) -> Self {
        Self::new(
            self.y * other.z - self.z * other.y,
            self.z * other.x - self.x * other.z,
            self.x * other.y - self.y * other.x,
        )
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn unit(self) -> Self {
        self * (1.0 / self.length().max(1e-12))
    }

    /// Each part with that of the other.
    pub fn times(self, other: Self) -> Self {
        Self::new(self.x * other.x, self.y * other.y, self.z * other.z)
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }
}

impl AddAssign for Vec3 {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y, self.z - other.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by, self.z * by)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        self * -1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub w: f32,
    pub v: Vec3,
}

impl Quat {
    pub const ONE: Self = Self { w: 1.0, v: Vec3::ZERO };

    pub fn about(axis: Vec3, radians: f32) -> Self {
        let (sin, cos) = (0.5 * radians).sin_cos();

        Self { w: cos, v: axis * sin }
    }

    pub fn rotate(self, vector: Vec3) -> Vec3 {
        let twice = self.v.cross(vector) * 2.0;

        vector + twice * self.w + self.v.cross(twice)
    }
}

impl Mul for Quat {
    type Output = Self;
    fn mul(self, other: Self) -> Self {
        Self {
            w: self.w * other.w - self.v.dot(other.v),
            v: other.v * self.w + self.v * other.w + self.v.cross(other.v),
        }
    }
}

impl Quat {
    pub fn inverse(self) -> Self {
        Self { w: self.w, v: -self.v }
    }

    pub fn unit(self) -> Self {
        let by = 1.0 / (self.w * self.w + self.v.dot(self.v)).sqrt().max(1e-12);

        Self { w: self.w * by, v: self.v * by }
    }

    /// The same turn, by the shorter way round.
    pub fn short(self) -> Self {
        if self.w < 0.0 {
            Self { w: -self.w, v: -self.v }
        } else {
            self
        }
    }

    /// As an axis, as long as the angle about it.
    pub fn log(self) -> Vec3 {
        let turn = self.short();
        let sin = turn.v.length();
        if sin < 1e-6 {
            return turn.v * 2.0;
        }

        turn.v * (2.0 * sin.atan2(turn.w) / sin)
    }

    pub fn exp(axis: Vec3) -> Self {
        let angle = axis.length();
        if angle < 1e-6 {
            return Self { w: 1.0, v: axis * 0.5 }.unit();
        }

        Self::about(axis * (1.0 / angle), angle)
    }

    /// From this to the other, the short way.
    pub fn lerp(self, other: Self, t: f32) -> Self {
        let dot = self.w * other.w + self.v.dot(other.v);
        let by = if dot < 0.0 { -t } else { t };

        Self { w: self.w * (1.0 - t) + other.w * by, v: self.v * (1.0 - t) + other.v * by }.unit()
    }

    /// The turn that takes one way to another.
    pub fn between(from: Vec3, to: Vec3) -> Self {
        let (from, to) = (from.unit(), to.unit());

        Self { w: 1.0 + from.dot(to), v: from.cross(to) }.unit()
    }
}
