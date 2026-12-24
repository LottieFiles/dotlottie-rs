//! Numbers by place, for dirt, bricks and clouds.

use emberline_core::math::Vec3;

const X: u32 = 0x8DA6_B343;
const Y: u32 = 0xD816_3841;
const Z: u32 = 0xCB1A_B31F;

pub fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(X) ^ (y as u32).wrapping_mul(Y) ^ (z as u32).wrapping_mul(Z);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);

    ((h ^ (h >> 15)) >> 8) as f32 / 16_777_216.0
}

/// Smooth, from 0 to 1.
pub fn noise(at: Vec3) -> f32 {
    let floor = [at.x, at.y, at.z].map(f32::floor);
    let [x, y, z] = floor.map(|part| part as i32 as u32);
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let [u, v, w] = [ease(at.x - floor[0]), ease(at.y - floor[1]), ease(at.z - floor[2])];
    // The same as `hash` for each of the eight corners, but side by side, which is quicker.
    let (xs, ys) = ([x, x.wrapping_add(1)].map(|x| x.wrapping_mul(X)), [y, y.wrapping_add(1)].map(|y| y.wrapping_mul(Y)));
    let zs = [z, z.wrapping_add(1)].map(|z| z.wrapping_mul(Z));
    let mut h: [u32; 8] = std::array::from_fn(|nth| xs[nth & 1] ^ ys[nth >> 1 & 1] ^ zs[nth >> 2]);
    for h in &mut h {
        *h = (*h ^ (*h >> 15)).wrapping_mul(0x2C1B_3C6D);
        *h = (*h ^ (*h >> 12)).wrapping_mul(0x297A_2D39);
        *h = (*h ^ (*h >> 15)) >> 8;
    }
    let h = h.map(|h| h as f32 * (1.0 / 16_777_216.0));
    let near: [f32; 4] = std::array::from_fn(|nth| h[nth] + (h[nth + 4] - h[nth]) * w);
    let (low, high) = (near[0] + (near[2] - near[0]) * v, near[1] + (near[3] - near[1]) * v);

    low + (high - low) * u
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
