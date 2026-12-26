//! How many pixels the land is drawn with: as many as the canvas shows, and fewer where those do
//! not get done in time.

use dotlottie_script::{canvas_size, key_pressed, viewport, Key, Size};

use super::view::View;

/// How many pixels wide it is by the keys 1, 2 and 3.
const KEYS: [(Key, usize); 3] = [(Key::Digit1, 960), (Key::Digit2, 1280), (Key::Digit3, 1920)];
/// What it is where there are too many to draw in time, one after the other.
const FEWER: [usize; 3] = [1280, 960, 640];

pub struct Fine {
    /// How many pixels wide the canvas has it.
    seen: usize,
    /// Someone said how many there are.
    is_chosen: bool,
    /// Seconds of frames that came late, less those that did not.
    late: f32,
    /// Seconds from one frame to the next, of late.
    usual: f32,
    /// How many pixels wide it was before there were fewer, and how long a frame took then.
    slow: Option<(usize, f32)>,
    /// Frames come no sooner with fewer pixels, as where a browser saves power.
    is_in_vain: bool,
}

/// How many pixels wide the canvas shows the stage with. A multiple of 16, as the picture is of 16
/// to 9 and its height is to be a whole number too.
pub fn seen(stage: Size) -> usize {
    const STEP: f32 = 16.0;

    let seen = stage.width * canvas_size().width / viewport().width / STEP;
    // What is no number, of a canvas that shows nothing, is the most. A little over a step is
    // what rounding left there.
    let steps = (seen.min(1920.0 / STEP) - 0.01).ceil().max(640.0 / STEP);

    (steps * STEP) as usize
}

impl Fine {
    pub fn new(stage: Size) -> Self {
        Self {
            seen: seen(stage),
            is_chosen: false,
            late: 0.0,
            usual: 0.0,
            slow: None,
            is_in_vain: false,
        }
    }

    /// `passed` is how long the last frame took, and `is_uneven` whether some take longer than
    /// others.
    pub fn update(&mut self, view: &mut View, passed: f32, delta: f32, is_uneven: bool) {
        for (key, width) in KEYS {
            if key_pressed(key) {
                self.is_chosen = true;
                if view.width() != width {
                    view.set_width(width);
                }
            }
        }
        // The canvas has another size.
        let seen = seen(view.stage());
        if seen != self.seen {
            self.seen = seen;
            if !self.is_chosen {
                view.set_width(seen);
                (self.late, self.slow) = (0.0, None);
            }
        }
        let is_late = passed > 1.0 / 48.0;
        self.late = (self.late + if is_late { delta } else { -delta }).max(-0.5);
        self.usual += (passed - self.usual) * (delta * 5.0).min(1.0);
        if (self.late > 0.6 || is_uneven) && !self.is_chosen && !self.is_in_vain {
            self.draw_fewer(view);
        }
    }

    /// Fewer pixels, or as many as before if those were not what took so long.
    fn draw_fewer(&mut self, view: &mut View) {
        self.late = 0.0;
        let now = view.width();
        if let Some(less) = FEWER.into_iter().find(|&width| width < now) {
            self.slow.get_or_insert((now, self.usual));
            view.set_width(less);
        } else if let Some((wide, usual)) = self.slow.take() {
            if self.usual > usual * 0.85 {
                view.set_width(wide);
                self.is_in_vain = true;
            }
        }
    }
}
