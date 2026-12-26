//! What is done with all that a group draws, before it is seen.
//!
//! A script that has effects change sets all of a group anew each frame, most of
//! them as they were. So they are listed here, and ThorVG is given the list once a
//! frame, if it is another: it makes each effect an allocation, and works out what
//! it takes.

use std::f32::consts::FRAC_PI_2;

use super::{channels, done, finite, sizes, tvg};
use super::{Kind, Refused, Scene, NOT_FINITE};

/// The most effects of a group. Each goes over all that the group draws.
const MAX_EFFECTS: usize = 8;
/// The most a blur spreads, in units of the group. ThorVG has the square of it, as
/// large as it is on the canvas, as an integer.
const MAX_SIGMA: f32 = 1000.0;
/// How exact blurs are, up to 100. What ThorVG has for those of a Lottie.
const QUALITY: i32 = 50;
const TOO_MANY_FILTERED: Refused = "more groups with effects than a script may have";

/// An effect, its numbers as in the `.wit`.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Effect {
    Blur {
        sigma: f32,
    },
    MotionBlur {
        distance: f32,
        radians: f32,
    },
    DropShadow {
        color: u32,
        radians: f32,
        distance: f32,
        sigma: f32,
    },
    Fill {
        color: u32,
    },
    Tint {
        black: u32,
        white: u32,
        intensity: f32,
    },
    Tritone {
        shadow: u32,
        midtone: u32,
        highlight: u32,
        intensity: f32,
    },
}

impl Effect {
    /// The same with its numbers where they are to be.
    fn checked(self) -> Result<Self, Refused> {
        let spread = |sigma: f32| {
            let [sigma] = finite([sigma])?;
            Ok::<f32, Refused>(sigma.clamp(0.0, MAX_SIGMA))
        };
        let share = |of: f32| finite([of]).map(|[of]| of.clamp(0.0, 1.0));

        Ok(match self {
            Self::Blur { sigma } => Self::Blur {
                sigma: spread(sigma)?,
            },
            Self::MotionBlur { distance, radians } => Self::MotionBlur {
                distance: sizes([distance])?[0],
                radians: finite([radians])?[0],
            },
            Self::DropShadow {
                color,
                radians,
                distance,
                sigma,
            } => Self::DropShadow {
                color,
                radians: finite([radians])?[0],
                distance: sizes([distance])?[0],
                sigma: spread(sigma)?,
            },
            Self::Fill { .. } => self,
            Self::Tint {
                black,
                white,
                intensity,
            } => Self::Tint {
                black,
                white,
                intensity: share(intensity)?,
            },
            Self::Tritone {
                shadow,
                midtone,
                highlight,
                intensity,
            } => Self::Tritone {
                shadow,
                midtone,
                highlight,
                intensity: share(intensity)?,
            },
        })
    }

    /// Adds it to a scene of ThorVG's.
    ///
    /// # Safety
    /// `scene` is one, and alive.
    unsafe fn add_to(&self, scene: tvg::Tvg_Paint) -> tvg::Tvg_Result {
        let whole = |color: u32| channels(color).map(i32::from);
        let degrees = |radians: f32| f64::from(radians.to_degrees());

        // SAFETY: the caller's.
        unsafe {
            match *self {
                Self::Blur { sigma } => {
                    tvg::tvg_scene_add_effect_gaussian_blur(scene, sigma.into(), 0, 0, QUALITY)
                }
                Self::MotionBlur { distance, radians } => tvg::tvg_scene_add_effect_motion_blur(
                    scene,
                    distance.abs().into(),
                    degrees(radians),
                    QUALITY,
                ),
                Self::DropShadow {
                    color,
                    radians,
                    distance,
                    sigma,
                } => {
                    let [r, g, b, a] = whole(color);
                    // ThorVG goes from up, not from the right.
                    let angle = degrees(radians + FRAC_PI_2);
                    let (distance, sigma) = (distance.into(), sigma.into());
                    tvg::tvg_scene_add_effect_drop_shadow(
                        scene, r, g, b, a, angle, distance, sigma, QUALITY,
                    )
                }
                Self::Fill { color } => {
                    let [r, g, b, a] = whole(color);
                    tvg::tvg_scene_add_effect_fill(scene, r, g, b, a)
                }
                Self::Tint {
                    black,
                    white,
                    intensity,
                } => {
                    let ([r, g, b, _], [to_r, to_g, to_b, _]) = (whole(black), whole(white));
                    let intensity = f64::from(intensity) * 100.0;
                    tvg::tvg_scene_add_effect_tint(scene, r, g, b, to_r, to_g, to_b, intensity)
                }
                Self::Tritone {
                    shadow,
                    midtone,
                    highlight,
                    intensity,
                } => {
                    let [low, mid, high] = [shadow, midtone, highlight].map(whole);
                    // ThorVG is told how much is left of what was there.
                    let left = ((1.0 - intensity) * 255.0 + 0.5) as i32;
                    tvg::tvg_scene_add_effect_tritone(
                        scene, low[0], low[1], low[2], mid[0], mid[1], mid[2], high[0], high[1],
                        high[2], left,
                    )
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
struct List {
    effects: [Effect; MAX_EFFECTS],
    count: usize,
}

impl List {
    const NONE: Self = Self {
        effects: [Effect::Blur { sigma: 0.0 }; MAX_EFFECTS],
        count: 0,
    };

    fn all(&self) -> &[Effect] {
        &self.effects[..self.count]
    }
}

/// The effects of a group.
pub(super) struct Effects {
    /// As the script has them.
    asked: List,
    /// As ThorVG does.
    set: List,
    /// It is in [`Scene::refiltered`].
    is_listed: bool,
}

impl Effects {
    const NONE: Self = Self {
        asked: List::NONE,
        set: List::NONE,
        is_listed: false,
    };
}

impl Scene {
    /// Where the effects of a group are. `None` if it never had any.
    fn effects(&self, id: u32) -> Result<(usize, Option<u16>), Refused> {
        let slot = self.slot(id)?;
        match self.nodes[slot].kind {
            Kind::Group => Ok((slot, None)),
            Kind::Filtered(index) => Ok((slot, Some(index))),
            _ => Err("an effect on a node that is not a group"),
        }
    }

    fn filter_later(&mut self, slot: usize, index: u16) {
        let effects = &mut self.effects[index];
        if !effects.is_listed {
            effects.is_listed = true;
            self.refiltered.push(slot as u32);
        }
    }

    pub(crate) fn clear_effects(&mut self, id: u32) -> Result<(), Refused> {
        if let (slot, Some(index)) = self.effects(id)? {
            self.effects[index].asked.count = 0;
            self.filter_later(slot, index);
        }

        Ok(())
    }

    /// Adds an effect to those of a group, after the others.
    pub(crate) fn add_effect(&mut self, id: u32, effect: Effect) -> Result<(), Refused> {
        let effect = effect.checked()?;
        let (slot, index) = self.effects(id)?;
        let index = match index {
            Some(index) => index,
            None => {
                let index = self.effects.put(Effects::NONE, TOO_MANY_FILTERED)?;
                self.nodes[slot].kind = Kind::Filtered(index);
                index
            }
        };
        let asked = &mut self.effects[index].asked;
        *asked
            .effects
            .get_mut(asked.count)
            .ok_or("more effects than a group may have")? = effect;
        asked.count += 1;
        self.filter_later(slot, index);

        Ok(())
    }

    /// The effects of a copy of a group.
    pub(super) fn copy_effects(&mut self, slot: usize, index: u16) -> Result<u16, Refused> {
        let effects = Effects {
            asked: self.effects[index].asked,
            ..Effects::NONE
        };
        let copy = self.effects.put(effects, TOO_MANY_FILTERED)?;
        self.filter_later(slot, copy);

        Ok(copy)
    }

    /// Gives ThorVG the effects of each group whose are no longer what it has.
    pub(super) fn set_effects(&mut self) -> Result<(), Refused> {
        let mut refiltered = std::mem::take(&mut self.refiltered);
        for slot in refiltered.drain(..) {
            // One that ended since is a group no more, or another's.
            let Kind::Filtered(index) = self.nodes[slot as usize].kind else {
                continue;
            };
            let effects = &mut self.effects[index];
            if !std::mem::take(&mut effects.is_listed) || effects.asked.all() == effects.set.all() {
                continue;
            }
            effects.set = effects.asked;
            let paint = self.nodes[slot as usize].paint;
            // SAFETY: it is a scene, and alive.
            unsafe {
                done(tvg::tvg_scene_clear_effects(paint), "effects not taken")?;
                for effect in effects.set.all() {
                    done(effect.add_to(paint), NOT_FINITE)?;
                }
            }
            // Of itself ThorVG does not see that they are others.
            self.move_anew(slot as usize);
        }
        self.refiltered = refiltered;

        Ok(())
    }
}
