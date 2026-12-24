//! Numbers by place, for dirt, bricks and clouds.

use emberline_core::math::Vec3;

pub fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8DA6_B343) ^ (y as u32).wrapping_mul(0xD816_3841) ^ (z as u32).wrapping_mul(0xCB1A_B31F);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);

    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

/// Smooth, from 0 to 1.
pub fn noise(at: Vec3) -> f32 {
    let floor = [at.x, at.y, at.z].map(f32::floor);
    let [x, y, z] = floor.map(|part| part as i32);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let [u, v, w] = [ease(at.x - floor[0]), ease(at.y - floor[1]), ease(at.z - floor[2])];
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let row = |y: i32, z: i32| mix(hash(x, y, z), hash(x + 1, y, z), u);
    let sheet = |z: i32| mix(row(y, z), row(y + 1, z), v);

    mix(sheet(z), sheet(z + 1), w)
}

/// Some of it, each finer by half and fainter.
pub fn rough(at: Vec3, count: u32) -> f32 {
    let (mut sum, mut whole, mut size, mut by) = (0.0, 0.0, 1.0, 1.0);
    for nth in 0..count {
        let off = nth as f32 * 17.3;
        sum += noise(at * size + Vec3::new(off, off * 1.7, off * 0.6)) * by;
        whole += by;
        size *= 2.03;
        by *= 0.5;
    }

    sum / whole
}

pub fn step(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}
