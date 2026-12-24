//! The light of the lamp. The dark is as far behind as there is light left.

use crate::{physics::STEP, runner::Told};

pub struct Light {
    /// From 0, where it goes out, to 1.
    pub left: f32,
    drain: f32,
}

impl Light {
    /// The dark is close as it begins, and seen.
    pub const fn new(drain: f32) -> Self {
        Self { left: 0.5, drain }
    }

    pub fn is_out(&self) -> bool {
        self.left <= 0.0
    }

    pub fn step(&mut self) {
        self.add(-self.drain * STEP);
    }

    pub fn add(&mut self, much: f32) {
        self.left = (self.left + much).clamp(0.0, 1.0);
    }

    /// Lit a lantern, which may have been the last of its string.
    pub fn catch(&mut self, is_whole: bool) {
        self.add(if is_whole { 0.065 } else { 0.028 });
    }

    pub fn hear(&mut self, told: &Told) {
        self.add(match told {
            Told::Flips => 0.06,
            Told::Clean(_) => 0.05,
            Told::Stumbles(_) => -0.14,
            Told::Grabs(_) => -0.05,
            _ => 0.0,
        });
    }

    /// How far behind the dark is, in metres.
    pub fn far(&self) -> f32 {
        0.7 + 7.6 * self.left.powf(0.9)
    }
}
