//! The colors of a gradient.

use dotlottie_script::{Gradient, GradientStop};

/// The only place that gradients are given theirs.
pub fn stops(gradient: &Gradient, stops: &[(f32, u32)]) {
    let stops: Vec<_> = stops.iter().map(|&(offset, color)| GradientStop::new(offset, color)).collect();
    gradient.set_stops(&stops);
}
