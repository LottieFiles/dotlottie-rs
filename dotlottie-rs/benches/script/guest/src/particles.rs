//! Particles pulled to the middle, slowed by drag and turned back at the
//! edges: four at a time with SIMD, one at a time without.

const SIDE: f32 = 800.0;
const PULL: f32 = 60.0;
const DRAG: f32 = 0.4;

pub struct Particles {
    x: Vec<f32>,
    y: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
}

impl Particles {
    pub fn new(count: usize) -> Self {
        // A whole number of vectors.
        let count = count.next_multiple_of(4);
        let mut seed = 0x9E37_79B9_u32;
        let mut random = |scale: f32| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32 * scale
        };
        let mut some = |scale: f32, from: f32| (0..count).map(|_| random(scale) + from).collect();

        Self {
            x: some(SIDE, 0.0),
            y: some(SIDE, 0.0),
            vx: some(200.0, -100.0),
            vy: some(200.0, -100.0),
        }
    }

    pub fn at(&self, nth: usize) -> [f32; 2] {
        [self.x[nth], self.y[nth]]
    }

    pub fn is_live(&self) -> bool {
        self.x.first().is_some_and(|x| x.is_finite())
    }

    #[cfg(not(target_feature = "simd128"))]
    pub fn step(&mut self, delta: f32) {
        let (slow, pull) = (1.0 - DRAG * delta, PULL * delta);
        let axes = [(&mut self.x, &mut self.vx), (&mut self.y, &mut self.vy)];
        for (at, speed) in axes {
            for (at, speed) in at.iter_mut().zip(speed) {
                let from_middle = (*at - SIDE / 2.0) * (1.0 / SIDE);
                let mut v = (*speed - from_middle * pull) * slow;
                let p = *at + v * delta;
                if p < 0.0 || p > SIDE {
                    v = -v;
                }
                *at = p.clamp(0.0, SIDE);
                *speed = v;
            }
        }
    }

    #[cfg(target_feature = "simd128")]
    pub fn step(&mut self, delta: f32) {
        use core::arch::wasm32::*;

        let slow = f32x4_splat(1.0 - DRAG * delta);
        let pull = f32x4_splat(PULL * delta);
        let (delta, zero, side) = (f32x4_splat(delta), f32x4_splat(0.0), f32x4_splat(SIDE));
        let (middle, scale) = (f32x4_splat(SIDE / 2.0), f32x4_splat(1.0 / SIDE));
        let axes = [(&mut self.x, &mut self.vx), (&mut self.y, &mut self.vy)];
        for (at, speed) in axes {
            for (at, speed) in at.chunks_exact_mut(4).zip(speed.chunks_exact_mut(4)) {
                // SAFETY: each is four `f32`.
                unsafe {
                    let (at, speed) = (at.as_mut_ptr().cast(), speed.as_mut_ptr().cast());
                    let p = v128_load(at);
                    let from_middle = f32x4_mul(f32x4_sub(p, middle), scale);
                    let v = f32x4_mul(
                        f32x4_sub(v128_load(speed), f32x4_mul(from_middle, pull)),
                        slow,
                    );
                    let p = f32x4_add(p, f32x4_mul(v, delta));
                    let is_out = v128_or(f32x4_lt(p, zero), f32x4_gt(p, side));
                    v128_store(at, f32x4_pmin(side, f32x4_pmax(zero, p)));
                    v128_store(speed, v128_bitselect(f32x4_neg(v), v, is_out));
                }
            }
        }
    }
}
