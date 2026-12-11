//! Floating point math for scripts built without the standard library.

pub use core::f32::consts::{PI, TAU};

pub fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

pub fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

pub fn sqrt(x: f32) -> f32 {
    libm::sqrtf(x)
}

pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

/// `a` when `t` is 0, `b` when it is 1.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// The methods `f32` has only with the standard library.
pub trait Float: Sized {
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn tan(self) -> Self;
    fn sin_cos(self) -> (Self, Self);
    fn atan2(self, x: Self) -> Self;
    fn sqrt(self) -> Self;
    fn powf(self, exponent: Self) -> Self;
    fn exp(self) -> Self;
    fn ln(self) -> Self;
    fn floor(self) -> Self;
    fn ceil(self) -> Self;
    fn round(self) -> Self;
    fn fract(self) -> Self;
    fn abs(self) -> Self;
    fn hypot(self, other: Self) -> Self;
    fn rem_euclid(self, modulus: Self) -> Self;
    fn to_radians(self) -> Self;
    fn to_degrees(self) -> Self;
}

impl Float for f32 {
    fn sin(self) -> f32 {
        libm::sinf(self)
    }

    fn cos(self) -> f32 {
        libm::cosf(self)
    }

    fn tan(self) -> f32 {
        libm::tanf(self)
    }

    fn sin_cos(self) -> (f32, f32) {
        (libm::sinf(self), libm::cosf(self))
    }

    fn atan2(self, x: f32) -> f32 {
        libm::atan2f(self, x)
    }

    fn sqrt(self) -> f32 {
        libm::sqrtf(self)
    }

    fn powf(self, exponent: f32) -> f32 {
        libm::powf(self, exponent)
    }

    fn exp(self) -> f32 {
        libm::expf(self)
    }

    fn ln(self) -> f32 {
        libm::logf(self)
    }

    fn floor(self) -> f32 {
        libm::floorf(self)
    }

    fn ceil(self) -> f32 {
        libm::ceilf(self)
    }

    fn round(self) -> f32 {
        libm::roundf(self)
    }

    fn fract(self) -> f32 {
        self - libm::truncf(self)
    }

    fn abs(self) -> f32 {
        libm::fabsf(self)
    }

    fn hypot(self, other: f32) -> f32 {
        libm::hypotf(self, other)
    }

    fn rem_euclid(self, modulus: f32) -> f32 {
        let remainder = libm::fmodf(self, modulus);
        if remainder < 0.0 {
            remainder + libm::fabsf(modulus)
        } else {
            remainder
        }
    }

    fn to_radians(self) -> f32 {
        self * (PI / 180.0)
    }

    fn to_degrees(self) -> f32 {
        self * (180.0 / PI)
    }
}

/// A small, fast random number generator with a state you can seed and save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Random(u32);

impl Random {
    pub const fn new(seed: u32) -> Self {
        Self(if seed == 0 { 0x9E37_79B9 } else { seed })
    }

    pub fn next_u32(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// From 0 up to, not including, 1.
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 / (1u32 << 24) as f32
    }

    /// From `low` up to, not including, `high`.
    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}
