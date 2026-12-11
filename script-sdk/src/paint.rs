use alloc::vec::Vec;

use crate::Color;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Cap {
    Butt = 0,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Join {
    Miter = 0,
    Round,
    Bevel,
}

/// What a gradient shows outside its first and last stop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Spread {
    Pad = 0,
    Reflect,
    Repeat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[repr(C)]
pub struct Stop {
    /// From 0 to 1.
    pub offset: f32,
    pub color: Color,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Gradient {
    pub(crate) kind: u32,
    pub(crate) geometry: [f32; 4],
    pub(crate) stops: Vec<Stop>,
    pub(crate) spread: Spread,
}

impl Gradient {
    /// Colors change along the line from `start` to `end`.
    pub fn linear(start: (f32, f32), end: (f32, f32)) -> Self {
        Self {
            kind: 0,
            geometry: [start.0, start.1, end.0, end.1],
            stops: Vec::new(),
            spread: Spread::Pad,
        }
    }

    /// Colors change from `center` outwards to `radius`.
    pub fn radial(center: (f32, f32), radius: f32) -> Self {
        Self {
            kind: 1,
            geometry: [center.0, center.1, radius, 0.0],
            stops: Vec::new(),
            spread: Spread::Pad,
        }
    }

    pub fn stop(mut self, offset: f32, color: Color) -> Self {
        self.stops.push(Stop { offset, color });
        self
    }

    pub fn spread(mut self, spread: Spread) -> Self {
        self.spread = spread;
        self
    }
}
