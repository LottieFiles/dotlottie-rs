//! Soft lights, and soft shades.

use dotlottie_script::{Blend, Gradient, Point, Shape};

use crate::stops;

/// So much of a color, on black.
fn dimmed(color: u32, by: f32) -> u32 {
    let part = |shift: u32| (((color >> shift & 0xFF) as f32 * by) as u32) << shift;

    part(24) | part(16) | part(8) | 0xFF
}

/// Has a shape be a light, that is added to what is behind it. `steps` is how much of the color
/// there is on the way out. It ends in black, which adds nothing: not all renderers add a color
/// that ends in nothing as it should be.
///
/// It is not to be in a group that is half seen: that is drawn by itself first, where the black is
/// before nothing, and so is seen. It fades by its own opacity.
pub fn shine(shape: &Shape, radius: f32, color: u32, steps: &[(f32, f32)]) {
    let middle = Point::new(0.0, 0.0);
    let gradient = Gradient::radial(middle, radius, middle, 0.0);
    let colors: Vec<_> = steps.iter().map(|&(at, by)| (at, dimmed(color, by))).collect();
    stops(&gradient, &colors);
    shape.clear().ellipse(0.0, 0.0, radius, radius).fill_gradient(&gradient);
    shape.set_blend(Blend::Add);
}

/// A light that is brightest in the middle, by `alpha`.
pub fn light(radius: f32, color: u32, alpha: u32) -> Shape {
    let shape = Shape::new();
    paint(&shape, radius, color, alpha);

    shape
}

/// The same, on a shape that is there.
pub fn paint(shape: &Shape, radius: f32, color: u32, alpha: u32) {
    let by = alpha as f32 / 255.0;
    shine(shape, radius, color, &[(0.0, by), (0.22, by * 0.72), (0.45, by * 0.42), (0.7, by * 0.14), (1.0, 0.0)]);
}

/// Something soft that is before what is behind it, of one color.
pub fn soft(shape: &Shape, radius: f32, color: u32, steps: &[(f32, u32)]) {
    let middle = Point::new(0.0, 0.0);
    let gradient = Gradient::radial(middle, radius, middle, 0.0);
    let clear = color & 0xFFFF_FF00;
    let colors: Vec<_> = steps.iter().map(|&(at, alpha)| (at, clear | alpha)).collect();
    stops(&gradient, &colors);
    shape.clear().ellipse(0.0, 0.0, radius, radius).fill_gradient(&gradient);
}
