use super::{channels, done, finite, tvg};
use super::{Kind, Refused, Scene, HELD, NOT_FINITE, NO_NODE, SLOT_MASK};

const MAX_STOPS: usize = 16;

#[derive(Clone, Copy)]
pub(crate) enum Along {
    Line([f32; 4]),
    Radius([f32; 6]),
}

#[derive(Clone, Copy)]
pub(super) struct Gradient {
    along: Along,
    pub(super) stamp: u32,
    count: usize,
    stops: [tvg::Tvg_Color_Stop; MAX_STOPS],
}

impl Gradient {
    const fn new(along: Along) -> Self {
        Self {
            along,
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

    pub(super) unsafe fn set_on(
        &self,
        now: tvg::Tvg_Gradient,
    ) -> Result<tvg::Tvg_Gradient, Refused> {
        const WHY: Refused = "a gradient not set";

        self.has_colors()?;
        let kind = match self.along {
            Along::Line(_) => tvg::Tvg_Type_TVG_TYPE_LINEAR_GRAD,
            Along::Radius(_) => tvg::Tvg_Type_TVG_TYPE_RADIAL_GRAD,
        };
        unsafe {
            let mut is = tvg::Tvg_Type_TVG_TYPE_UNDEF;
            if !now.is_null() {
                tvg::tvg_gradient_get_type(now, &mut is);
            }
            let on = match self.along {
                _ if is == kind => now,
                Along::Line(_) => tvg::tvg_linear_gradient_new(),
                Along::Radius(_) => tvg::tvg_radial_gradient_new(),
            };
            if on.is_null() {
                return Err("no memory for a gradient");
            }
            let along = match self.along {
                Along::Line([x1, y1, x2, y2]) => tvg::tvg_linear_gradient_set(on, x1, y1, x2, y2),
                Along::Radius([cx, cy, r, fx, fy, fr]) => {
                    tvg::tvg_radial_gradient_set(on, cx, cy, r, fx, fy, fr)
                }
            };
            let set = [
                along,
                tvg::tvg_gradient_set_color_stops(on, self.stops.as_ptr(), self.count as u32),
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

    pub(crate) fn create_gradient(&mut self, id: u32, along: Along) -> Result<(), Refused> {
        let along = match along {
            Along::Line(line) => Along::Line(finite(line)?),
            Along::Radius(radius) => {
                let [cx, cy, r, fx, fy, fr] = finite(radius)?;
                Along::Radius([cx, cy, r.max(0.0), fx, fy, fr.max(0.0)])
            }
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

    pub(crate) fn release_gradient(&mut self, id: u32) -> Result<(), Refused> {
        let index = self.gradient(id)?;
        self.gradients.end(index);
        self.vacate(id & SLOT_MASK);

        Ok(())
    }

    pub(crate) fn set_stops(
        &mut self,
        id: u32,
        stops: impl ExactSizeIterator<Item = (f32, u32)> + Clone,
    ) -> Result<(), Refused> {
        let index = self.gradient(id)?;
        let count = stops.len();
        if count > MAX_STOPS {
            return Err("more colours than a gradient may have");
        }
        if !stops.clone().all(|(offset, _)| offset.is_finite()) {
            return Err(NOT_FINITE);
        }
        let stamp = self.stamp();
        let gradient = &mut self.gradients[index];
        let mut is_same = gradient.count == count;
        let mut last = 0.0_f32;
        for (stop, (offset, color)) in gradient.stops.iter_mut().zip(stops) {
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
        gradient.count = count;
        if !is_same {
            gradient.stamp = stamp;
        }

        Ok(())
    }
}
