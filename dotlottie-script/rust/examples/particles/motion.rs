//! How the particles move: four at once, in blocks that are a job's each.

use dotlottie_script::jobs;

use super::{
    kit::{F32x4, Random, Vec2},
    light::{HEIGHT, WIDTH},
};

/// How many particles a block has.
pub const LANE: usize = 256;

/// How much of a pull each of a block feels, so that no two move alike.
static WEIGHTS: [f32; LANE] = {
    let mut weights = [0.0; LANE];
    let mut lane = 0;
    while lane < LANE {
        weights[lane] = 0.35 + (lane as u32).wrapping_mul(0x9e37_79b9) as f32 / u32::MAX as f32;
        lane += 1;
    }

    weights
};

/// Particles, each of their numbers side by side.
#[repr(align(16))]
pub struct Block {
    pub x: [f32; LANE],
    pub y: [f32; LANE],
    speed_x: [f32; LANE],
    speed_y: [f32; LANE],
}

/// What pulls the particles to it and around it.
#[derive(Clone, Copy)]
pub struct Well {
    pub at: Vec2,
    pub pull: f32,
    pub spin: f32,
}

impl Block {
    pub fn new(random: &mut Random) -> Self {
        let mut some = |to: usize| std::array::from_fn(|_| random.range(0.0..to as f32));
        let (x, y) = (some(WIDTH), some(HEIGHT));

        Self {
            x,
            y,
            speed_x: [0.0; LANE],
            speed_y: [0.0; LANE],
        }
    }

    fn step(&mut self, wells: &[Well], homes: Option<&[[f32; 2]; LANE]>, delta: f32) {
        // One less, for every place to be on a pixel of the picture.
        let right = F32x4::splat(WIDTH as f32 - 1.0);
        let bottom = F32x4::splat(HEIGHT as f32 - 1.0);
        let (zero, one) = (F32x4::splat(0.0), F32x4::splat(1.0));
        let damp = if homes.is_some() { 0.9 } else { 0.984 };
        for here in (0..LANE).step_by(4) {
            let load =
                |of: &[f32; LANE]| F32x4::new(of[here], of[here + 1], of[here + 2], of[here + 3]);
            let (mut x, mut y) = (load(&self.x), load(&self.y));
            let (mut speed_x, mut speed_y) = (load(&self.speed_x), load(&self.speed_y));
            let weight = load(&WEIGHTS);

            let (mut push_x, mut push_y) = (zero, zero);
            if let Some(homes) = homes {
                let [a, b, c, d] = [
                    homes[here],
                    homes[here + 1],
                    homes[here + 2],
                    homes[here + 3],
                ];
                let pull = weight * 24.0 + F32x4::splat(8.0);
                push_x = (F32x4::new(a[0], b[0], c[0], d[0]) - x) * pull;
                push_y = (F32x4::new(a[1], b[1], c[1], d[1]) - y) * pull;
            }
            for well in wells {
                let (to_x, to_y) = (F32x4::splat(well.at.x) - x, F32x4::splat(well.at.y) - y);
                let near = one / (to_x * to_x + to_y * to_y + 1800.0).sqrt();
                let (to_x, to_y) = (to_x * near, to_y * near);
                // Weaker from afar, and never without end up close.
                let felt = weight * (near * 160.0).min(one);
                push_x += (to_x * well.pull - to_y * well.spin) * felt;
                push_y += (to_y * well.pull + to_x * well.spin) * felt;
            }
            speed_x = (speed_x + push_x * delta) * damp;
            speed_y = (speed_y + push_y * delta) * damp;
            x += speed_x * delta;
            y += speed_y * delta;

            // Back in from the edges.
            let out_x = x.lt(zero).select(one, zero) + x.gt(right).select(one, zero);
            let out_y = y.lt(zero).select(one, zero) + y.gt(bottom).select(one, zero);
            speed_x *= one - out_x * 1.6;
            speed_y *= one - out_y * 1.6;
            x = x.max(zero).min(right);
            y = y.max(zero).min(bottom);

            for (to, from) in [
                (&mut self.x, x),
                (&mut self.y, y),
                (&mut self.speed_x, speed_x),
                (&mut self.speed_y, speed_y),
            ] {
                to[here..here + 4].copy_from_slice(&from.to_array());
            }
        }
    }
}

/// Moves them all on and answers how fast some of them go, from 0 to 1.
pub fn move_all(blocks: &mut [Block], wells: &[Well], homes: &[[u16; 2]], delta: f32) -> f32 {
    jobs::run(blocks, |index, block| {
        if homes.is_empty() {
            return block.step(wells, None, delta);
        }
        // A shape has places for some, and the rest share them, a little off.
        let mine = std::array::from_fn(|lane| {
            let nth = index * LANE + lane;
            let off = (nth / homes.len()) as f32 * 0.31;
            let at = homes[nth % homes.len()].map(|at| f32::from(at) / 32.0);

            [at[0] + off, at[1] - off]
        });
        block.step(&[], Some(&mine), delta);
    });
    let speeds = blocks
        .iter()
        .map(|block| block.speed_x[0].abs() + block.speed_y[0].abs());

    (speeds.sum::<f32>() / blocks.len() as f32 / 500.0).min(1.0)
}
