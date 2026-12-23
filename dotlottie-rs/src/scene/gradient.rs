//! Gradients. One is only numbers, in a row with the others: a shape has a copy
//! of what it was when set, in the gradient of ThorVG's it has already if that
//! is of the same kind. So one that changes every frame asks for no memory.

use super::{are_within, channels, done, finite, shape::affine, tvg};
use super::{Kind, Refused, Scene, HELD, NOT_FINITE, NO_NODE, NO_SUCH, SLOT_MASK};

/// The most colours of a gradient: as many as ThorVG has the GPU draw.
const MAX_STOPS: usize = 16;

/// Along what the colours change.
#[derive(Clone, Copy)]
pub(crate) enum Along {
    /// From one point to another.
    Line([f32; 4]),
    /// `cx cy r fx fy fr`: from the circle of `f` to the other.
    Radius([f32; 6]),
    /// `cx cy radians`: around a point, clockwise.
    Turn([f32; 3]),
}

#[derive(Clone, Copy)]
pub(super) struct Gradient {
    along: Along,
    transform: [f32; 6],
    spread: tvg::Tvg_Stroke_Fill,
    /// No other gradient has the same, nor this one after it was changed.
    pub(super) stamp: u32,
    count: usize,
    stops: [tvg::Tvg_Color_Stop; MAX_STOPS],
}

impl Gradient {
    const fn new(along: Along) -> Self {
        Self {
            along,
            transform: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            spread: tvg::Tvg_Stroke_Fill_TVG_STROKE_FILL_PAD,
            stamp: 0,
            count: 0,
            stops: [tvg::Tvg_Color_Stop {
                offset: 0.0,
                r: 0,
                g: 0,
                b: 0,
                a: 0,
            }; MAX_STOPS],
        }
    }

    /// One that is of a single colour.
    pub(super) fn flat(color: u32) -> Self {
        let mut gradient = Self::new(Along::Line([0.0, 0.0, 1.0, 0.0]));
        let [r, g, b, a] = channels(color);
        for (stop, offset) in gradient.stops.iter_mut().zip([0.0, 1.0]) {
            *stop = tvg::Tvg_Color_Stop { offset, r, g, b, a };
        }
        gradient.count = 2;

        gradient
    }

    pub(super) fn has_colors(&self) -> Result<(), Refused> {
        if self.count == 0 {
            Err("a gradient without colours")
        } else {
            Ok(())
        }
    }

    /// The same for what is `by` further down. How it is moved is in its points then,
    /// and not in its transform: of a text, ThorVG scales the one and not the other.
    pub(super) fn lifted(mut self, by: f32) -> Self {
        let [a, b, c, d, x, y] = self.transform;
        let (area, y) = (a * d - b * c, y - by);
        self.transform = [a, b, c, d, 0.0, 0.0];
        // All of it is on a line or a point otherwise.
        if area != 0.0 && area.is_finite() {
            let [x, y] = [(d * x - c * y) / area, (a * y - b * x) / area];
            match &mut self.along {
                Along::Line([x1, y1, x2, y2]) => {
                    (*x1, *y1, *x2, *y2) = (*x1 + x, *y1 + y, *x2 + x, *y2 + y);
                }
                Along::Radius([cx, cy, _, fx, fy, _]) => {
                    (*cx, *cy, *fx, *fy) = (*cx + x, *cy + y, *fx + x, *fy + y);
                }
                Along::Turn([cx, cy, _]) => (*cx, *cy) = (*cx + x, *cy + y),
            }
        }

        self
    }

    /// Sets it on `now`, a gradient of ThorVG's or null, or if that is of
    /// another kind on a new one, which it answers.
    ///
    /// # Safety
    /// `now` is alive, if it is not null.
    pub(super) unsafe fn set_on(
        &self,
        now: tvg::Tvg_Gradient,
    ) -> Result<tvg::Tvg_Gradient, Refused> {
        const WHY: Refused = "a gradient not set";

        self.has_colors()?;
        let kind = match self.along {
            Along::Line(_) => tvg::Tvg_Type_TVG_TYPE_LINEAR_GRAD,
            Along::Radius(_) => tvg::Tvg_Type_TVG_TYPE_RADIAL_GRAD,
            Along::Turn(_) => tvg::Tvg_Type_TVG_TYPE_CONIC_GRAD,
        };
        // SAFETY: the caller's, and what is new is alive. ThorVG copies the
        // stops, which are as many as is said, and the matrix.
        unsafe {
            let mut is = tvg::Tvg_Type_TVG_TYPE_UNDEF;
            if !now.is_null() {
                tvg::tvg_gradient_get_type(now, &mut is);
            }
            let on = match self.along {
                _ if is == kind => now,
                Along::Line(_) => tvg::tvg_linear_gradient_new(),
                Along::Radius(_) => tvg::tvg_radial_gradient_new(),
                Along::Turn(_) => tvg::tvg_conic_gradient_new(),
            };
            if on.is_null() {
                return Err("no memory for a gradient");
            }
            let along = match self.along {
                Along::Line([x1, y1, x2, y2]) => tvg::tvg_linear_gradient_set(on, x1, y1, x2, y2),
                Along::Radius([cx, cy, r, fx, fy, fr]) => {
                    tvg::tvg_radial_gradient_set(on, cx, cy, r, fx, fy, fr)
                }
                Along::Turn([cx, cy, radians]) => {
                    tvg::tvg_conic_gradient_set(on, cx, cy, radians.to_degrees())
                }
            };
            let set = [
                along,
                tvg::tvg_gradient_set_color_stops(on, self.stops.as_ptr(), self.count as u32),
                tvg::tvg_gradient_set_spread(on, self.spread),
                tvg::tvg_gradient_set_transform(on, &affine(self.transform)),
            ];
            for set in set {
                if let Err(why) = done(set, WHY) {
                    if on != now {
                        tvg::tvg_gradient_del(on);
                    }
                    return Err(why);
                }
            }

            Ok(on)
        }
    }
}

impl Scene {
    /// Where the gradient of an id is.
    pub(super) fn gradient(&self, id: u32) -> Result<u16, Refused> {
        match self.nodes.get((id & SLOT_MASK) as usize) {
            Some(node) if node.id == id => match node.kind {
                Kind::Gradient(index) => Ok(index),
                _ => Err("a node where a gradient is asked for"),
            },
            _ => Err(NO_NODE),
        }
    }

    fn stamp(&mut self) -> u32 {
        self.stamp = self.stamp.wrapping_add(1);
        self.stamp
    }

    /// Makes the gradient of an id that was reserved.
    pub(crate) fn create_gradient(&mut self, id: u32, along: Along) -> Result<(), Refused> {
        let along = match along {
            Along::Line(line) => Along::Line(finite(line)?),
            Along::Radius(radius) => {
                let [cx, cy, r, fx, fy, fr] = finite(radius)?;
                Along::Radius([cx, cy, r.max(0.0), fx, fy, fr.max(0.0)])
            }
            Along::Turn(turn) => Along::Turn(finite(turn)?),
        };
        self.vacant(id)?;
        let gradient = Gradient {
            stamp: self.stamp(),
            ..Gradient::new(along)
        };
        let many = "more gradients than a script may have";
        let index = self.gradients.put(gradient, many)?;
        let node = self.vacant(id)?;
        node.kind = Kind::Gradient(index);
        node.flags = HELD;

        Ok(())
    }

    /// The script lets go of a gradient. The shapes it was set on have theirs.
    pub(crate) fn release_gradient(&mut self, id: u32) -> Result<(), Refused> {
        let index = self.gradient(id)?;
        self.gradients.end(index);
        self.vacate(id & SLOT_MASK);

        Ok(())
    }

    /// Sets the colours. An offset is from 0 to 1, and not less than the one
    /// before it: one that is, is taken for the nearest that is not.
    pub(crate) fn set_stops(
        &mut self,
        id: u32,
        offsets: &[f32],
        colors: impl ExactSizeIterator<Item = u32>,
    ) -> Result<(), Refused> {
        let index = self.gradient(id)?;
        if offsets.len() != colors.len() {
            return Err("more or fewer colours than offsets");
        }
        if offsets.len() > MAX_STOPS {
            return Err("more colours than a gradient may have");
        }
        if !are_within(offsets, f32::MAX) {
            return Err(NOT_FINITE);
        }
        let stamp = self.stamp();
        let gradient = &mut self.gradients[index];
        let mut is_same = gradient.count == offsets.len();
        let mut last = 0.0_f32;
        for ((stop, &offset), color) in gradient.stops.iter_mut().zip(offsets).zip(colors) {
            last = offset.clamp(last, 1.0);
            let [r, g, b, a] = channels(color);
            is_same &= stop.offset == last && [stop.r, stop.g, stop.b, stop.a] == [r, g, b, a];
            *stop = tvg::Tvg_Color_Stop {
                offset: last,
                r,
                g,
                b,
                a,
            };
        }
        gradient.count = offsets.len();
        if !is_same {
            gradient.stamp = stamp;
        }

        Ok(())
    }

    /// Sets what is past the first colour and the last.
    pub(crate) fn set_spread(&mut self, id: u32, spread: u32) -> Result<(), Refused> {
        const {
            assert!(tvg::Tvg_Stroke_Fill_TVG_STROKE_FILL_PAD == 0);
            assert!(tvg::Tvg_Stroke_Fill_TVG_STROKE_FILL_REFLECT == 1);
            assert!(tvg::Tvg_Stroke_Fill_TVG_STROKE_FILL_REPEAT == 2);
        }

        let index = self.gradient(id)?;
        if spread > 2 {
            return Err(NO_SUCH);
        }
        let spread = spread as tvg::Tvg_Stroke_Fill;
        if self.gradients[index].spread != spread {
            self.gradients[index].spread = spread;
            self.gradients[index].stamp = self.stamp();
        }

        Ok(())
    }

    pub(crate) fn set_gradient_transform(&mut self, id: u32, to: [f32; 6]) -> Result<(), Refused> {
        let index = self.gradient(id)?;
        let to = finite(to)?;
        if self.gradients[index].transform != to {
            self.gradients[index].transform = to;
            self.gradients[index].stamp = self.stamp();
        }

        Ok(())
    }
}
