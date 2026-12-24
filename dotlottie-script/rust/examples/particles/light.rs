//! The picture: how many particles are on every pixel, as light.

use dotlottie_script::{jobs, Picture};

use super::{
    kit::Color,
    motion::{Block, LANE},
};

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
/// How many counts are kept at once: one for every core that counts.
const TALLIES: usize = 8;
/// The glow is worked out for every four by four pixels, in bands of four
/// rows.
const COARSE: usize = 4;
const LOW: usize = WIDTH / COARSE;
const BANDS: usize = HEIGHT / COARSE;
const SHADES: usize = 4096;

/// The colors the light goes through as there is more of it.
const THEMES: [[u32; 6]; 4] = [
    [0x04050f, 0x2a1a7a, 0xb0248f, 0xff6a3d, 0xffd166, 0xffffff],
    [0x02080f, 0x063b6b, 0x0a9bb5, 0x4ff0c2, 0xd9ffb0, 0xffffff],
    [0x0a0410, 0x4a1a8c, 0x7a4bff, 0x55b4ff, 0xc9f4ff, 0xffffff],
    [0x030a08, 0x00553f, 0x00b36b, 0xa4e84a, 0xfff07a, 0xffffff],
];

type Tally = [u16; WIDTH * HEIGHT];
type Row = [u16; WIDTH];

pub struct Light {
    tallies: Vec<Tally>,
    counts: Vec<[Row; COARSE]>,
    /// The counts of every sixteen pixels, then spread out to its sides, and
    /// up and down.
    low: Vec<[f32; LOW]>,
    wide: Vec<[f32; LOW]>,
    glow: Vec<[f32; LOW]>,
    pixels: Vec<[[[u8; 4]; WIDTH]; COARSE]>,
    shades: Vec<[f32; 3]>,
    shown: Vec<[u8; 4]>,
    theme: usize,
}

/// Where a shade is on its way through a theme's colors.
fn shade(theme: usize, index: usize) -> [f32; 3] {
    let along = (1.0 + index as f32 * 0.05).ln() / (1.0 + SHADES as f32 * 0.05).ln();
    let at = along * (THEMES[theme].len() - 1) as f32;
    let from = (at as usize).min(THEMES[theme].len() - 2);
    let Color {
        red, green, blue, ..
    } = Color::hex(THEMES[theme][from]).lerp(Color::hex(THEMES[theme][from + 1]), at - from as f32);

    [red, green, blue].map(|part| part * 255.0)
}

/// Spreads a line out: each is told of `reach` on either side.
fn blur<const N: usize>(from: impl Fn(usize) -> f32, to: &mut [f32; N], reach: usize) {
    let at = |index: usize| from(index.min(N - 1));
    let mut sum: f32 = (0..reach).map(at).sum::<f32>() + at(0) * reach as f32;
    for (index, to) in to.iter_mut().enumerate() {
        sum += at(index + reach);
        *to = sum / (2 * reach + 1) as f32;
        sum -= at(index.saturating_sub(reach));
    }
}

impl Light {
    pub fn new() -> Self {
        Self {
            tallies: vec![[0; WIDTH * HEIGHT]; TALLIES],
            counts: vec![[[0; WIDTH]; COARSE]; BANDS],
            low: vec![[0.0; LOW]; BANDS],
            wide: vec![[0.0; LOW]; BANDS],
            glow: vec![[0.0; LOW]; BANDS],
            pixels: vec![[[[0, 0, 0, 255]; WIDTH]; COARSE]; BANDS],
            shades: (0..SHADES).map(|index| shade(0, index)).collect(),
            shown: vec![[0; 4]; SHADES],
            theme: 0,
        }
    }

    pub fn next_colors(&mut self) {
        self.theme = (self.theme + 1) % THEMES.len();
    }

    pub fn shine(&mut self, blocks: &[Block], delta: f32, picture: &Picture) {
        let part = |nth: usize| nth * blocks.len() / TALLIES;
        jobs::run(&mut self.tallies, |nth, tally| {
            tally.fill(0);
            for block in &blocks[part(nth)..part(nth + 1)] {
                for lane in 0..LANE {
                    let at = block.y[lane] as usize * WIDTH + block.x[lane] as usize;
                    // `motion` keeps them within the picture.
                    if let Some(count) = tally.get_mut(at) {
                        *count += 1;
                    }
                }
            }
        });

        let tallies = &self.tallies;
        jobs::run(&mut self.counts, |band, rows| {
            for (nth, row) in rows.iter_mut().enumerate() {
                let from = (band * COARSE + nth) * WIDTH;
                row.copy_from_slice(&tallies[0][from..from + WIDTH]);
                for tally in &tallies[1..] {
                    for (sum, count) in row.iter_mut().zip(&tally[from..from + WIDTH]) {
                        *sum += count;
                    }
                }
            }
        });

        let counts = &self.counts;
        jobs::run(&mut self.low, |band, low| {
            for (index, low) in low.iter_mut().enumerate() {
                let rows = counts[band].iter();
                let sum: u32 = rows
                    .flat_map(|row| &row[index * COARSE..(index + 1) * COARSE])
                    .map(|&count| u32::from(count))
                    .sum();
                *low = sum as f32 / (COARSE * COARSE) as f32;
            }
        });
        // Twice, for it to fade out and not end.
        for _ in 0..2 {
            let low = &self.low;
            jobs::run(&mut self.wide, |band, wide| {
                blur(|at| low[band][at], wide, 5)
            });
            let wide = &self.wide;
            jobs::run(&mut self.glow, |band, glow| {
                let bands = band.saturating_sub(5)..=(band + 5).min(BANDS - 1);
                let share = 1.0 / bands.clone().count() as f32;
                glow.fill(0.0);
                for near in bands {
                    for (glow, wide) in glow.iter_mut().zip(&wide[near]) {
                        *glow += wide * share;
                    }
                }
            });
            std::mem::swap(&mut self.low, &mut self.glow);
        }
        // The glow is in `low` now.

        for (index, (color, shown)) in self.shades.iter_mut().zip(&mut self.shown).enumerate() {
            let to = shade(self.theme, index);
            for part in 0..3 {
                color[part] += (to[part] - color[part]) * (delta * 2.5).min(1.0);
            }
            *shown = [color[0] as u8, color[1] as u8, color[2] as u8, 255];
        }
        // As bright however many there are.
        let average = (blocks.len() * LANE) as f32 / (WIDTH * HEIGHT) as f32;
        let (bright, glowing) = (34.0 / average, 26.0 / average);
        let (low, shown) = (&self.low, &self.shown);
        jobs::run(&mut self.pixels, |band, rows| {
            let below = &low[(band + 1).min(BANDS - 1)];
            for (nth, row) in rows.iter_mut().enumerate() {
                let down = nth as f32 / COARSE as f32;
                let counts = &counts[band][nth];
                let glow = |at: usize| low[band][at] + (below[at] - low[band][at]) * down;
                let mut here = glow(0);
                for cell in 0..LOW {
                    let next = glow((cell + 1).min(LOW - 1));
                    let step = (next - here) / COARSE as f32;
                    for across in 0..COARSE {
                        let at = cell * COARSE + across;
                        let lit = f32::from(counts[at]) * bright
                            + (here + step * across as f32) * glowing;
                        row[at] = shown[(lit as usize).min(SHADES - 1)];
                    }
                    here = next;
                }
            }
        });
        let pixels = self.pixels.as_flattened().as_flattened();
        picture.set_pixels(WIDTH as u32, HEIGHT as u32, pixels.as_flattened());
    }
}
