//! Places on the screen side of things, in metres: x is ahead and y is down.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct P {
    pub x: f32,
    pub y: f32,
}

pub const fn p(x: f32, y: f32) -> P {
    P { x, y }
}

impl P {
    pub const ZERO: Self = p(0.0, 0.0);

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn unit(self) -> Self {
        let length = self.length();
        if length < 1e-6 {
            return p(1.0, 0.0);
        }

        self * (1.0 / length)
    }

    /// A quarter turn on, clockwise as it is seen.
    pub fn side(self) -> Self {
        p(-self.y, self.x)
    }

    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }

    pub fn lerp(self, other: Self, t: f32) -> Self {
        self + (other - self) * t
    }

    pub fn turned(self, radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();

        p(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }

    /// What the player stops a script for, where a sum went wrong.
    pub fn is_sound(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.x.abs() < 9e4 && self.y.abs() < 9e4
    }
}

impl Add for P {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        p(self.x + other.x, self.y + other.y)
    }
}

impl AddAssign for P {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl Sub for P {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        p(self.x - other.x, self.y - other.y)
    }
}

impl SubAssign for P {
    fn sub_assign(&mut self, other: Self) {
        *self = *self - other;
    }
}

impl Mul<f32> for P {
    type Output = Self;
    fn mul(self, by: f32) -> Self {
        p(self.x * by, self.y * by)
    }
}

impl Neg for P {
    type Output = Self;
    fn neg(self) -> Self {
        self * -1.0
    }
}

pub fn mix(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

/// From 0 to 1 between two edges, and even at both.
pub fn smooth(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}

/// Nears what it is to be, by as much however long the frames are.
pub fn ease(at: &mut f32, to: f32, rate: f32, delta: f32) {
    *at += (to - *at) * (1.0 - (-rate * delta).exp());
}

pub fn angle_between(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};

    (to - from + PI).rem_euclid(TAU) - PI
}
