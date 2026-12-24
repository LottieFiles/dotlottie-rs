//! Four numbers at once.

#[cfg(target_feature = "simd128")]
use std::arch::wasm32::*;
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

#[cfg(all(not(target_feature = "simd128"), target_arch = "aarch64"))]
use neon::*;
#[cfg(not(any(target_feature = "simd128", target_arch = "aarch64")))]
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

/// The same with those of an ARM, for a build that is no script: `benches/demos.rs` of the
/// player measures what being one costs.
#[cfg(all(not(target_feature = "simd128"), target_arch = "aarch64"))]
#[allow(non_camel_case_types)]
mod neon {
    use std::arch::aarch64::*;

    pub type v128 = float32x4_t;

    macro_rules! each {
        ($($name:ident($($of:ident),*) $does:expr;)*) => {$(
            #[inline(always)]
            pub fn $name($($of: v128),*) -> v128 {
                // SAFETY: every such ARM has them.
                unsafe { $does }
            }
        )*};
    }

    each! {
        f32x4_add(a, b) vaddq_f32(a, b);
        f32x4_sub(a, b) vsubq_f32(a, b);
        f32x4_mul(a, b) vmulq_f32(a, b);
        f32x4_div(a, b) vdivq_f32(a, b);
        f32x4_pmin(a, b) vbslq_f32(vcltq_f32(b, a), b, a);
        f32x4_pmax(a, b) vbslq_f32(vcltq_f32(a, b), b, a);
        f32x4_abs(a) vabsq_f32(a);
        f32x4_sqrt(a) vsqrtq_f32(a);
        f32x4_floor(a) vrndmq_f32(a);
        f32x4_neg(a) vnegq_f32(a);
        f32x4_lt(a, b) vreinterpretq_f32_u32(vcltq_f32(a, b));
        f32x4_gt(a, b) vreinterpretq_f32_u32(vcgtq_f32(a, b));
        v128_bitselect(yes, no, mask) vbslq_f32(vreinterpretq_u32_f32(mask), yes, no);
    }

    #[inline(always)]
    pub fn f32x4(a: f32, b: f32, c: f32, d: f32) -> v128 {
        let all = [a, b, c, d];
        // SAFETY: there are four.
        unsafe { vld1q_f32(all.as_ptr()) }
    }

    #[inline(always)]
    pub fn f32x4_splat(all: f32) -> v128 {
        // SAFETY: as above.
        unsafe { vdupq_n_f32(all) }
    }

    #[inline(always)]
    pub fn f32x4_extract_lane<const NTH: usize>(all: v128) -> f32 {
        let mut each = [0.0; 4];
        // SAFETY: a vector is four numbers.
        unsafe { vst1q_f32(each.as_mut_ptr(), all) };

        each[NTH]
    }

    #[inline(always)]
    pub fn v128_any_true(mask: v128) -> bool {
        // SAFETY: as above.
        unsafe { vmaxvq_u32(vreinterpretq_u32_f32(mask)) != 0 }
    }
}

/// What stands in for the instructions in a build that has none. It comes to the same.
#[cfg(not(any(target_feature = "simd128", target_arch = "aarch64")))]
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
