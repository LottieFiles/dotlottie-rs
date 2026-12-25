//! How fine a picture that a script makes has to be.

use std::ops::RangeInclusive;

use dotlottie_script::{canvas_size, viewport, Size};

/// How many pixels wide a picture of the whole stage is, of 16 to 9 as the stage is: as many as
/// the canvas shows it with, as more are worked out in vain, but one of `widths`. Those start
/// and end with a multiple of 16, as this is, for the height to be a whole number too.
pub fn seen_width(stage: Size, widths: RangeInclusive<usize>) -> usize {
    const STEP: f32 = 16.0;

    let [least, most] = [*widths.start(), *widths.end()].map(|width| width as f32 / STEP);
    let seen = stage.width * canvas_size().width / viewport().width / STEP;
    // What is no number, of a canvas that shows nothing, is the most. A little over a step is
    // what rounding left there.
    let steps = (seen.min(most) - 0.01).ceil().max(least);

    (steps * STEP) as usize
}
