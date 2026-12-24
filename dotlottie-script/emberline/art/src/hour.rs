//! The hours that the city is seen in. The sun and the moon stand in the same place, low ahead of
//! the runner and behind the city, so that shadows fall the same way in all of them.

use emberline_core::math::Vec3;

const fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

#[derive(Clone, Copy)]
pub struct Hour {
    pub sun: Vec3,
    pub sun_light: Vec3,
    /// What the sky sends down: from straight up, halfway, low, and from the ground.
    down: [Vec3; 4],
    /// Around the sun, and close to it.
    halo: [Vec3; 2],
    /// How bright windows and lamps are.
    pub lamps: f32,
    /// The air low over the city, that all is lost in, and what is deep in the streets.
    pub haze: Vec3,
    pub deep: Vec3,
    /// What a shadow on a roof is of.
    pub shade: Vec3,
    /// The sky as it is seen: from straight up, halfway, low, and low near the sun.
    pub air: [Vec3; 4],
    pub disc: Vec3,
    /// Clouds that the sun shines on, thin and thick, and what they have of the sky, above and below.
    pub clouds: [Vec3; 4],
    /// Which clouds there are.
    pub drift: Vec3,
    pub is_starry: bool,
}

const DUSK: Hour = Hour {
    sun: Hour::SUN,
    sun_light: v(9.2, 3.75, 1.10),
    down: [v(0.070, 0.095, 0.275), v(0.250, 0.185, 0.390), v(0.72, 0.31, 0.27), v(0.16, 0.10, 0.13)],
    halo: [v(1.43, 0.58, 0.187), v(3.6, 1.8, 0.72)],
    lamps: 1.0,
    haze: v(0.62, 0.245, 0.235),
    deep: v(0.115, 0.070, 0.170),
    shade: v(0.055, 0.032, 0.085),
    air: [v(0.026, 0.046, 0.165), v(0.150, 0.110, 0.300), v(0.56, 0.205, 0.235), v(1.30, 0.50, 0.155)],
    disc: v(3.2, 2.0, 1.0),
    clouds: [v(3.1, 1.12, 0.40), v(2.0, 0.52, 0.34), v(0.105, 0.085, 0.215), v(0.36, 0.145, 0.185)],
    drift: v(3.1, 0.0, 8.4),
    is_starry: false,
};

const NIGHT: Hour = Hour {
    sun_light: v(1.25, 2.15, 4.10),
    down: [v(0.020, 0.036, 0.105), v(0.040, 0.075, 0.190), v(0.070, 0.135, 0.260), v(0.025, 0.035, 0.070)],
    halo: [v(0.10, 0.19, 0.36), v(0.5, 0.8, 1.2)],
    lamps: 1.9,
    haze: v(0.060, 0.125, 0.235),
    deep: v(0.012, 0.018, 0.050),
    shade: v(0.006, 0.010, 0.030),
    air: [v(0.004, 0.008, 0.034), v(0.014, 0.032, 0.100), v(0.030, 0.074, 0.150), v(0.062, 0.140, 0.225)],
    disc: v(0.0, 0.0, 0.0),
    clouds: [v(0.52, 0.80, 1.16), v(0.17, 0.30, 0.56), v(0.012, 0.022, 0.065), v(0.028, 0.060, 0.120)],
    drift: v(17.9, 0.0, 22.5),
    is_starry: true,
    ..DUSK
};

const DAWN: Hour = Hour {
    sun_light: v(8.2, 5.6, 3.3),
    down: [v(0.130, 0.270, 0.480), v(0.330, 0.420, 0.560), v(0.80, 0.56, 0.47), v(0.16, 0.16, 0.18)],
    halo: [v(1.10, 0.66, 0.34), v(3.2, 2.2, 1.3)],
    lamps: 0.28,
    haze: v(0.66, 0.480, 0.420),
    deep: v(0.105, 0.165, 0.250),
    shade: v(0.040, 0.055, 0.105),
    air: [v(0.060, 0.190, 0.410), v(0.230, 0.370, 0.530), v(0.78, 0.420, 0.370), v(1.50, 0.78, 0.36)],
    disc: v(3.6, 2.9, 1.9),
    clouds: [v(3.0, 1.95, 1.15), v(1.9, 1.00, 0.78), v(0.270, 0.340, 0.470), v(0.62, 0.40, 0.39)],
    drift: v(33.0, 0.0, 6.6),
    ..DUSK
};

impl Hour {
    /// Where the sun or the moon stands, whatever the hour.
    pub const SUN: Vec3 = v(0.80, 0.27, -0.46);

    /// That a name begins with, and what is left of the name.
    pub fn of(name: &str) -> (Self, &str) {
        let (hour, name) = match name.split_once('-') {
            Some(("night", name)) => (NIGHT, name),
            Some(("dawn", name)) => (DAWN, name),
            _ => (DUSK, name),
        };

        (Self { sun: hour.sun.unit(), ..hour }, name)
    }

    /// What the sky sends from there.
    pub fn sky(&self, way: Vec3) -> Vec3 {
        let up = way.y.clamp(-1.0, 1.0);
        let [zenith, middle, low, ground] = self.down;
        if up < 0.0 {
            return low.lerp(ground, (-up * 5.0).min(1.0)) * 0.6;
        }
        let near = way.dot(self.sun).max(0.0);
        let base = low.lerp(middle, (up * 3.4).min(1.0)).lerp(zenith, ((up - 0.2) * 1.5).clamp(0.0, 1.0));

        base + self.halo[0] * near.powi(8) + self.halo[1] * near.powi(60)
    }
}
