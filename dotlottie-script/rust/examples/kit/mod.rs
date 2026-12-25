//! What the larger examples share. A script needs none of it.
#![allow(dead_code, unused_imports)]

pub mod fine;
pub mod label;
pub mod math;
pub mod simd;
pub mod synth;

pub use fine::seen_width;
pub use label::Label;
pub use math::{Color, Random, Vec2};
pub use simd::F32x4;
