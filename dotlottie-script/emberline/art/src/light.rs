//! How light gets around in a scene.

use emberline_core::math::Vec3;

use crate::{
    hour::Hour,
    scene::{Beam, Dice, Hit, Scene, Surface},
};

/// The sun is no point, so shadows have soft edges: it is in each of these places.
pub const SUNS: usize = 32;

pub struct Tracer<'a> {
    pub scene: &'a Scene,
    pub suns: &'a [Beam; SUNS],
    pub hour: Hour,
}

/// Where the parts of the sun are.
pub fn suns(scene: &Scene, sun: Vec3, square: f32) -> [Beam; SUNS] {
    std::array::from_fn(|nth| {
        // Found by trying many: seen from any side they are even, also each fourth of them. Or else
        // the shadow of something with bars has bars where it is to be smooth.
        let [x, y, z] = [(0.7198, 0.7909), (0.5205, 0.6411), (0.9254, 0.9344)].map(|(first, by): (f32, f32)| (first + by * nth as f32).fract() - 0.5);

        Beam::new(scene, (sun + Vec3::new(x, y, z) * 0.035).unit(), square, true)
    })
}

/// How bright the sun is on what faces it.
const SUN: f32 = 0.32;

impl Tracer<'_> {
    /// What of the sun there is on something that faces so.
    pub fn sun_on(&self, normal: Vec3) -> Vec3 {
        self.hour.sun_light * (normal.dot(self.hour.sun).max(0.0) * SUN)
    }

    /// How much of a mirror something is, that is looked at from so flat.
    pub fn shine(surface: &Surface, way: Vec3, normal: Vec3) -> f32 {
        let flat = (1.0 + way.dot(normal)).clamp(0.0, 1.0).powi(5);

        if surface.shine > 0.0 { surface.shine + (1.0 - surface.shine) * flat } else { 0.0 }
    }

    /// What is seen in a mirror there: where to, and the sun itself.
    pub fn mirror(&self, from: Vec3, way: Vec3, normal: Vec3, rough: f32, dice: &mut Dice) -> (Vec3, Vec3) {
        let way = Self::mirrored(way, normal, rough, dice);

        (way, self.glint(from, self.glow(way)))
    }

    /// The way that it goes on.
    pub fn mirrored(way: Vec3, normal: Vec3, rough: f32, dice: &mut Dice) -> Vec3 {
        let mirrored = way - normal * (2.0 * way.dot(normal));

        mirrored.lerp(dice.around(normal), rough * rough).unit()
    }

    /// How much of the sun is seen that way.
    pub fn glow(&self, way: Vec3) -> f32 {
        way.dot(self.hour.sun).max(0.0).powi(180)
    }

    /// The light of that, if nothing is before it.
    pub fn glint(&self, from: Vec3, glow: f32) -> Vec3 {
        if glow > 0.01 && self.suns[0].is_clear(self.scene, from) { self.hour.sun_light * (glow * 0.7) } else { Vec3::ZERO }
    }

    pub fn look(&self, hit: &Hit) -> Surface {
        self.scene.paints[self.scene.things[hit.thing].paint](hit.at, hit.normal)
    }

    /// The light that comes from there, after so many turns at most. None where nothing is seen
    /// of the scene right away, and `is_first`.
    pub fn light(&self, mut from: Vec3, mut way: Vec3, turns: usize, is_first: bool, dice: &mut Dice) -> Option<Vec3> {
        let mut light = Vec3::ZERO;
        let mut left = Vec3::ONE;
        for turn in 0..turns {
            let Some(hit) = self.scene.hit(from, way, 1e4) else {
                if turn == 0 && is_first {
                    return None;
                }
                light += left.times(self.hour.sky(way));
                break;
            };
            let surface = self.look(&hit);
            light += left.times(surface.light) * self.hour.lamps;
            let normal = if hit.normal.dot(way) > 0.0 { -hit.normal } else { hit.normal };
            from = hit.at + normal * 2e-3;
            if dice.roll() < Self::shine(&surface, way, normal) {
                let (to, sun) = self.mirror(from, way, normal, surface.rough, dice);
                light += left.times(sun);
                way = to;
                continue;
            }
            left = left.times(surface.color);
            let sun = &self.suns[(dice.roll() * SUNS as f32) as usize];
            if normal.dot(sun.way()) > 0.0 && sun.is_clear(self.scene, from) {
                light += left.times(self.sun_on(normal));
            }
            way = dice.around(normal);
        }

        Some(Vec3::new(light.x.min(9.0), light.y.min(9.0), light.z.min(9.0)))
    }

    /// How much of the light of the ground is taken there.
    pub fn shade(&self, at: Vec3, dice: &mut Dice) -> f32 {
        let from = at + Vec3::Y * 2e-3;
        let is_sunny = self.suns[(dice.roll() * SUNS as f32) as usize].is_clear(self.scene, from);
        let is_open = self.scene.hit(from, dice.around(Vec3::Y), OPEN).is_none();

        1.0 - if is_sunny { SUNNY } else { 0.0 } - if is_open { 1.0 - SUNNY } else { 0.0 }
    }
}

/// What of the light on the ground is of the sun, and how far away something may be that takes
/// of the rest.
pub const SUNNY: f32 = 0.62;
pub const OPEN: f32 = 6.0;
