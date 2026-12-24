//! The fire at the end of a level.

use dotlottie_script::{Blend, Group, Path, Shape};

use crate::{
    geo::{ease, p, smooth, P},
    glow::{light, shine},
    PX,
};

/// Where the bowl is, from the foot of the beacon: it stands behind where it is run.
const BOWL: P = p(0.40, -3.36);

pub struct Beacon {
    /// Behind the runner.
    pub fire: Group,
    /// Before all of the world.
    pub blaze: Group,
    flames: [Shape; 3],
    halo: Shape,
    wave: Shape,
    /// Over all that is seen.
    pub flash: Shape,
    at: P,
    /// Seconds since it was lit.
    since: Option<f32>,
    burns: f32,
}

impl Beacon {
    pub fn new() -> Self {
        let (fire, blaze) = (Group::new(), Group::new());
        let halo = light(5.2 * PX, 0xFF8A_30FF, 0xA0);
        fire.add(&halo);
        let flames = [0xE048_1CE0u32, 0xFF92_2CF0, 0xFFE6_9CFF].map(|color| {
            let flame = Shape::new();
            flame.fill(color);
            fire.add(&flame);
            flame
        });
        let wave = Shape::new();
        shine(&wave, PX, 0xFFB0_60FF, &[(0.0, 0.0), (0.66, 0.02), (0.90, 0.42), (0.95, 0.30), (1.0, 0.0)]);
        blaze.add(&wave);
        let flash = Shape::new();
        flash.rect(-4000.0, -4000.0, 9400.0, 8800.0, 0.0).fill(0xFF9C_48FF).set_blend(Blend::Add).set_visible(false);
        fire.set_visible(false);
        blaze.set_visible(false);

        Self { fire, blaze, flames, halo, wave, flash, at: P::ZERO, since: None, burns: 0.0 }
    }

    /// It is not lit yet.
    pub fn clear(&mut self) {
        (self.since, self.burns) = (None, 0.0);
        self.fire.set_visible(false);
        self.blaze.set_visible(false);
        self.flash.set_visible(false);
    }

    /// Catches fire. Where the bowl is.
    pub fn catch(&mut self, foot: P) -> P {
        self.at = foot + BOWL;
        self.since = Some(0.0);
        self.fire.set_visible(true);
        self.blaze.set_visible(true);

        self.at
    }

    /// Where sparks go up from, while it burns.
    pub fn sparks(&self) -> Option<P> {
        self.since.map(|_| self.at)
    }

    pub fn draw(&mut self, path: &mut Path, delta: f32, time: f32) {
        let Some(since) = &mut self.since else { return };
        *since += delta;
        let since = *since;
        // It flares up, and then burns.
        ease(&mut self.burns, 1.0 + 1.1 * smooth(1.3, 0.2, since), 7.0, delta);
        let burns = self.burns;
        let flicker = 1.0 + 0.07 * (time * 11.0).sin() + 0.05 * (time * 17.3).sin();
        self.halo.set_position(self.at.x * PX, (self.at.y - 0.5) * PX).set_scale(burns * flicker, burns * flicker);
        for (nth, (flame, size)) in self.flames.iter().zip([1.0, 0.72, 0.42]).enumerate() {
            path.clear();
            for tongue in 0..5 {
                let x = (tongue as f32 - 2.0) / 2.0;
                let seed = tongue as f32 * 1.9 + nth as f32 * 0.8;
                let wild = 0.62 + 0.24 * (time * 7.3 + seed * 2.1).sin() + 0.14 * (time * 12.7 + seed * 3.7).sin();
                let high = (1.9 - 1.15 * x.abs()) * wild * size * burns;
                let sway = 0.13 * (time * 4.6 + seed).sin() - 0.07 * high - 0.22 * x;
                tongue_at(path, self.at + p(x * 0.46 * (0.30 + 0.70 * size), 0.06), 0.40 * (0.40 + 0.60 * size), high, sway);
            }
            path.give_to(flame);
        }
        // A ring of light goes out over the city.
        let out = 1.0 - (-since * 1.5).exp();
        let left = smooth(2.4, 0.4, since);
        self.wave.set_visible(left > 0.0).set_position(self.at.x * PX, self.at.y * PX).set_scale(1.0 + 26.0 * out, 1.0 + 26.0 * out).set_opacity(left);
        let bright = 0.42 * smooth(0.0, 0.08, since) * (-since * 2.6).exp();
        self.flash.set_visible(bright > 0.004).set_opacity(bright);
    }
}

fn tongue_at(path: &mut Path, foot: P, wide: f32, high: f32, sway: f32) {
    let put = |x: f32, y: f32| (foot + p(x, -y)) * PX;
    let curve = |path: &mut Path, one: P, other: P, to: P| {
        path.cubic_to(one.x, one.y, other.x, other.y, to.x, to.y);
    };
    let start = put(-wide, 0.0);
    path.move_to(start.x, start.y);
    curve(path, put(-wide * 1.10, high * 0.34), put(-wide * 0.10 + sway * 0.2, high * 0.52), put(sway, high));
    curve(path, put(wide * 0.42 + sway * 0.7, high * 0.66), put(wide * 1.15, high * 0.42), put(wide, 0.0));
    curve(path, put(wide * 0.7, -wide * 0.55), put(-wide * 0.7, -wide * 0.55), put(-wide, 0.0));
    path.close();
}
