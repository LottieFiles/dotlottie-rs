//! Four numbers at once.

#[cfg(target_feature = "simd128")]
use std::arch::wasm32::*;
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

#[cfg(not(target_feature = "simd128"))]
use one_by_one::*;

/// Four numbers that are added, multiplied and compared at once. Keep what
/// you step through as arrays of one kind (`xs`, `ys`), go through them four
/// by four with `as_chunks_mut::<4>()`, and take what is left one by one.
#[derive(Clone, Copy, Debug)]
pub struct F32x4(v128);

/// Which of four comparisons held.
#[derive(Clone, Copy, Debug)]
pub struct Mask4(v128);

impl F32x4 {
    pub fn new(a: f32, b: f32, c: f32, d: f32) -> Self {
        Self(f32x4(a, b, c, d))
    }

    /// The same number four times.
    pub fn splat(all: f32) -> Self {
        Self(f32x4_splat(all))
    }

    pub fn to_array(self) -> [f32; 4] {
        let Self(all) = self;

        [
            f32x4_extract_lane::<0>(all),
            f32x4_extract_lane::<1>(all),
            f32x4_extract_lane::<2>(all),
            f32x4_extract_lane::<3>(all),
        ]
    }

    /// All four together.
    pub fn sum(self) -> f32 {
        let [a, b, c, d] = self.to_array();

        a + b + c + d
    }

    pub fn min(self, other: Self) -> Self {
        Self(f32x4_pmin(self.0, other.0))
    }

    pub fn max(self, other: Self) -> Self {
        Self(f32x4_pmax(self.0, other.0))
    }

    pub fn abs(self) -> Self {
        Self(f32x4_abs(self.0))
    }

    pub fn sqrt(self) -> Self {
        Self(f32x4_sqrt(self.0))
    }

    pub fn floor(self) -> Self {
        Self(f32x4_floor(self.0))
    }

    /// Which of them are below those of `other`.
    pub fn lt(self, other: Self) -> Mask4 {
        Mask4(f32x4_lt(self.0, other.0))
    }

    /// Which of them are above those of `other`.
    pub fn gt(self, other: Self) -> Mask4 {
        Mask4(f32x4_gt(self.0, other.0))
    }
}

impl Mask4 {
    /// From `yes` where it held, from `no` where it did not.
    pub fn select(self, yes: F32x4, no: F32x4) -> F32x4 {
        F32x4(v128_bitselect(yes.0, no.0, self.0))
    }

    pub fn any(self) -> bool {
        v128_any_true(self.0)
    }
}

impl From<[f32; 4]> for F32x4 {
    fn from([a, b, c, d]: [f32; 4]) -> Self {
        Self::new(a, b, c, d)
    }
}

impl From<F32x4> for [f32; 4] {
    fn from(all: F32x4) -> Self {
        all.to_array()
    }
}

macro_rules! operators {
    ($($op:ident $method:ident $op_assign:ident $method_assign:ident $instruction:ident),*) => {
        $(
            impl $op for F32x4 {
                type Output = Self;

                fn $method(self, by: Self) -> Self {
                    Self($instruction(self.0, by.0))
                }
            }

            impl $op<f32> for F32x4 {
                type Output = Self;

                fn $method(self, by: f32) -> Self {
                    self.$method(Self::splat(by))
                }
            }

            impl $op_assign for F32x4 {
                fn $method_assign(&mut self, by: Self) {
                    *self = self.$method(by);
                }
            }
        )*
    };
}

operators!(
    Add add AddAssign add_assign f32x4_add,
    Sub sub SubAssign sub_assign f32x4_sub,
    Mul mul MulAssign mul_assign f32x4_mul,
    Div div DivAssign div_assign f32x4_div
);

impl Neg for F32x4 {
    type Output = Self;

    fn neg(self) -> Self {
        Self(f32x4_neg(self.0))
    }
}

/// What stands in for the instructions in a build that has none. It comes to the same.
#[cfg(not(target_feature = "simd128"))]
#[allow(non_camel_case_types)]
mod one_by_one {
    pub type v128 = [f32; 4];

    macro_rules! each {
        ($($name:ident($a:ident $(, $b:ident)?) $does:expr;)*) => {$(
            pub fn $name($a: v128 $(, $b: v128)?) -> v128 {
                std::array::from_fn(|nth| {
                    let $a = $a[nth];
                    $(let $b = $b[nth];)?
                    $does
                })
            }
        )*};
    }

    each! {
        f32x4_add(a, b) a + b;
        f32x4_sub(a, b) a - b;
        f32x4_mul(a, b) a * b;
        f32x4_div(a, b) a / b;
        f32x4_pmin(a, b) if b < a { b } else { a };
        f32x4_pmax(a, b) if a < b { b } else { a };
        f32x4_abs(a) a.abs();
        f32x4_sqrt(a) a.sqrt();
        f32x4_floor(a) a.floor();
        f32x4_neg(a) -a;
        f32x4_lt(a, b) mask(a < b);
        f32x4_gt(a, b) mask(a > b);
    }

    fn mask(is: bool) -> f32 {
        f32::from_bits(if is { u32::MAX } else { 0 })
    }

    pub fn f32x4(a: f32, b: f32, c: f32, d: f32) -> v128 {
        [a, b, c, d]
    }

    pub fn f32x4_splat(all: f32) -> v128 {
        [all; 4]
    }

    pub fn f32x4_extract_lane<const NTH: usize>(all: v128) -> f32 {
        all[NTH]
    }

    pub fn v128_bitselect(yes: v128, no: v128, mask: v128) -> v128 {
        std::array::from_fn(|nth| {
            if mask[nth].to_bits() == 0 {
                no[nth]
            } else {
                yes[nth]
            }
        })
    }

    pub fn v128_any_true(mask: v128) -> bool {
        mask.iter().any(|lane| lane.to_bits() != 0)
    }
}
