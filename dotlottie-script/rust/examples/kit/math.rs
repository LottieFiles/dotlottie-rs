//! Points, colors and random numbers.

use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Range, Sub, SubAssign};

use dotlottie_script::{Point, Rgba, Size};

/// A point or a direction, in pixels with y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const ZERO: Self = Self::new(0.0, 0.0);
    pub const ONE: Self = Self::new(1.0, 1.0);

    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// The same number both ways: a scale of it.
    pub const fn splat(both: f32) -> Self {
        Self::new(both, both)
    }

    /// One long, `radians` with the clock from pointing right.
    pub fn from_angle(radians: f32) -> Self {
        Self::new(radians.cos(), radians.sin())
    }

    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }

    pub fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn distance(self, to: Self) -> f32 {
        (to - self).length()
    }

    /// The same way and one long, or [`Vec2::ZERO`] for no way at all.
    pub fn normalized(self) -> Self {
        let length = self.length();

        if length > 0.0 {
            self / length
        } else {
            Self::ZERO
        }
    }

    /// From here at 0 to `to` at 1.
    pub fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
    }

    pub fn rotated(self, radians: f32) -> Self {
        let (sin, cos) = radians.sin_cos();

        Self::new(self.x * cos - self.y * sin, self.x * sin + self.y * cos)
    }

    pub fn clamp(self, min: Self, max: Self) -> Self {
        Self::new(self.x.clamp(min.x, max.x), self.y.clamp(min.y, max.y))
    }
}

impl From<Point> for Vec2 {
    fn from(Point { x, y }: Point) -> Self {
        Self::new(x, y)
    }
}

impl From<(f32, f32)> for Vec2 {
    fn from((x, y): (f32, f32)) -> Self {
        Self::new(x, y)
    }
}

macro_rules! operators {
    ($($op:ident $method:ident $op_assign:ident $method_assign:ident $sign:tt),*) => {
        $(
            impl $op for Vec2 {
                type Output = Self;

                fn $method(self, by: Self) -> Self {
                    Self::new(self.x $sign by.x, self.y $sign by.y)
                }
            }

            impl $op_assign for Vec2 {
                fn $method_assign(&mut self, by: Self) {
                    *self = *self $sign by;
                }
            }
        )*
    };
}

operators!(
    Add add AddAssign add_assign +,
    Sub sub SubAssign sub_assign -,
    Mul mul MulAssign mul_assign *
);

impl Mul<f32> for Vec2 {
    type Output = Self;

    fn mul(self, by: f32) -> Self {
        Self::new(self.x * by, self.y * by)
    }
}

impl Mul<Vec2> for f32 {
    type Output = Vec2;

    fn mul(self, by: Vec2) -> Vec2 {
        by * self
    }
}

impl MulAssign<f32> for Vec2 {
    fn mul_assign(&mut self, by: f32) {
        *self = *self * by;
    }
}

impl Div<f32> for Vec2 {
    type Output = Self;

    fn div(self, by: f32) -> Self {
        Self::new(self.x / by, self.y / by)
    }
}

impl DivAssign<f32> for Vec2 {
    fn div_assign(&mut self, by: f32) {
        *self = *self / by;
    }
}

impl Neg for Vec2 {
    type Output = Self;

    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

/// A color, each part from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color {
    pub red: f32,
    pub green: f32,
    pub blue: f32,
    pub alpha: f32,
}

impl Color {
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);
    pub const TRANSPARENT: Self = Self::BLACK.with_alpha(0.0);

    pub const fn rgb(red: f32, green: f32, blue: f32) -> Self {
        Self {
            red,
            green,
            blue,
            alpha: 1.0,
        }
    }

    /// As CSS writes it: `0xff8800` for `#ff8800`.
    pub const fn hex(rgb: u32) -> Self {
        Self::rgb(
            (rgb >> 16 & 0xff) as f32 / 255.0,
            (rgb >> 8 & 0xff) as f32 / 255.0,
            (rgb & 0xff) as f32 / 255.0,
        )
    }

    pub const fn with_alpha(self, alpha: f32) -> Self {
        Self { alpha, ..self }
    }

    /// As the player takes it.
    pub fn rgba(self) -> Rgba {
        let byte = |part: f32| (part.clamp(0.0, 1.0) * 255.0).round() as u8;

        u32::from_be_bytes([self.red, self.green, self.blue, self.alpha].map(byte))
    }

    /// From this color at 0 to `to` at 1.
    pub fn lerp(self, to: Self, t: f32) -> Self {
        let part = |from: f32, to: f32| from + (to - from) * t;

        Self {
            red: part(self.red, to.red),
            green: part(self.green, to.green),
            blue: part(self.blue, to.blue),
            alpha: part(self.alpha, to.alpha),
        }
    }
}

/// The middle of something that large.
pub const fn middle(Size { width, height }: Size) -> Vec2 {
    Vec2::new(width / 2.0, height / 2.0)
}

/// Numbers that look random and are the same every time from the same seed.
/// They are others than those of [`dotlottie_script::Random`].
#[derive(Clone, Debug)]
pub struct Random(u64);

impl Random {
    pub const fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Any number of 32 bits. The steps are `SplitMix64`.
    pub fn bits(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ self.0 >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ mixed >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);

        ((mixed ^ mixed >> 31) >> 32) as u32
    }

    /// From 0 up to 1, which it never is.
    pub fn unit(&mut self) -> f32 {
        (self.bits() >> 8) as f32 / (1 << 24) as f32
    }

    pub fn range(&mut self, range: Range<f32>) -> f32 {
        range.start + (range.end - range.start) * self.unit()
    }

    /// True this often: never at 0, always at 1.
    pub fn chance(&mut self, probability: f32) -> bool {
        self.unit() < probability
    }

    /// One of some, when there are any.
    pub fn pick<'a, T>(&mut self, some: &'a [T]) -> Option<&'a T> {
        let index = (u64::from(self.bits()) * some.len() as u64) >> 32;

        some.get(index as usize)
    }
}
