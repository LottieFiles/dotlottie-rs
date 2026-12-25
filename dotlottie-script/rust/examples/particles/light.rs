//! The picture: how many particles are on every pixel, as light.

use dotlottie_script::{jobs, Picture};

use super::{
    kit::Color,
    motion::{Block, LANE},
};

/// What the particles move on: the stage.
pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
/// How many counts are kept at once at most: one for every core that counts.
const TALLIES: usize = 8;
/// How many blocks are worth a count of their own, which has to be cleared and added up.
const BLOCKS: usize = 512;
/// The glow is worked out for every four by four pixels, in bands of four
/// rows.
const COARSE: usize = 4;
const SHADES: usize = 4096;

/// The colors the light goes through as there is more of it.
const THEMES: [[u32; 6]; 4] = [
    [0x04050f, 0x2a1a7a, 0xb0248f, 0xff6a3d, 0xffd166, 0xffffff],
    [0x02080f, 0x063b6b, 0x0a9bb5, 0x4ff0c2, 0xd9ffb0, 0xffffff],
    [0x0a0410, 0x4a1a8c, 0x7a4bff, 0x55b4ff, 0xc9f4ff, 0xffffff],
    [0x030a08, 0x00553f, 0x00b36b, 0xa4e84a, 0xfff07a, 0xffffff],
];

pub struct Light {
    /// Pixels of the picture. What is kept of it has whole bands, so there may be rows below it.
    wide: usize,
    high: usize,
    tallies: Vec<Vec<u16>>,
    counts: Vec<u16>,
    /// The counts of every sixteen pixels, then spread out to its sides, and
    /// up and down.
    low: Vec<f32>,
    aside: Vec<f32>,
    glow: Vec<f32>,
    pixels: Vec<[u8; 4]>,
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
fn blur(from: &[f32], to: &mut [f32], reach: usize) {
    let at = |index: usize| from[index.min(from.len() - 1)];
    let mut sum: f32 = (0..reach).map(at).sum::<f32>() + at(0) * reach as f32;
    for (index, to) in to.iter_mut().enumerate() {
        sum += at(index + reach);
        *to = sum / (2 * reach + 1) as f32;
        sum -= at(index.saturating_sub(reach));
    }
}

impl Light {
    pub fn new(wide: usize) -> Self {
        let mut light = Self {
            wide: 0,
            high: 0,
            tallies: Vec::new(),
            counts: Vec::new(),
            low: Vec::new(),
            aside: Vec::new(),
            glow: Vec::new(),
            pixels: Vec::new(),
            shades: (0..SHADES).map(|index| shade(0, index)).collect(),
            shown: vec![[0; 4]; SHADES],
            theme: 0,
        };
        light.fit(wide);

        light
    }

    /// Has the picture be so many pixels wide, a multiple of [`COARSE`].
    pub fn fit(&mut self, wide: usize) {
        if self.wide == wide {
            return;
        }
        let high = wide * HEIGHT / WIDTH;
        let bands = high.div_ceil(COARSE);
        let all = wide * bands * COARSE;
        let low = vec![0.0; wide / COARSE * bands];
        (self.wide, self.high) = (wide, high);
        self.tallies = vec![vec![0; all]; TALLIES];
        self.counts = vec![0; all];
        (self.low, self.aside, self.glow) = (low.clone(), low.clone(), low);
        self.pixels = vec![[0, 0, 0, 255]; all];
    }

    pub fn next_colors(&mut self) {
        self.theme = (self.theme + 1) % THEMES.len();
    }

    pub fn shine(&mut self, blocks: &[Block], delta: f32, picture: &Picture) {
        let wide = self.wide;
        let across = wide / COARSE;
        // Pixels to a unit of the stage.
        let scale = wide as f32 / WIDTH as f32;
        let used = (blocks.len() / BLOCKS).clamp(1, TALLIES);
        let part = |nth: usize| nth * blocks.len() / used;
        jobs::run(&mut self.tallies[..used], |nth, tally| {
            tally.fill(0);
            for block in &blocks[part(nth)..part(nth + 1)] {
                // Apart from the counting, for this to be done for four at once.
                let places: [u32; LANE] = std::array::from_fn(|lane| {
                    let [x, y] = [block.x[lane], block.y[lane]].map(|at| (at * scale) as u32);

                    y * wide as u32 + x
                });
                for at in places {
                    // `motion` keeps them within the picture.
                    if let Some(count) = tally.get_mut(at as usize) {
                        *count += 1;
                    }
                }
            }
        });

        let tallies = &self.tallies[..used];
        let counts = self.counts.chunks_mut(wide * COARSE);
        let mut bands: Vec<_> = counts.zip(self.low.chunks_mut(across)).collect();
        jobs::run(&mut bands, |band, (counts, low)| {
            let from = band * COARSE * wide;
            counts.copy_from_slice(&tallies[0][from..from + counts.len()]);
            for tally in &tallies[1..] {
                for (sum, count) in counts.iter_mut().zip(&tally[from..]) {
                    *sum += count;
                }
            }
            low.fill(0.0);
            for row in counts.chunks_exact(wide) {
                for (low, some) in low.iter_mut().zip(row.as_chunks::<COARSE>().0) {
                    let sum: u32 = some.iter().map(|&count| u32::from(count)).sum();
                    *low += sum as f32 / (COARSE * COARSE) as f32;
                }
            }
        });
        // As far on the stage, however many pixels that is.
        let reach = ((5.0 * scale).round() as usize).max(1);
        // Twice, for it to fade out and not end.
        for _ in 0..2 {
            let low = &self.low;
            let mut rows: Vec<_> = self.aside.chunks_mut(across).collect();
            jobs::run(&mut rows, |band, aside| {
                blur(&low[band * across..][..across], aside, reach);
            });
            let aside = &self.aside;
            let mut rows: Vec<_> = self.glow.chunks_mut(across).collect();
            let last = rows.len() - 1;
            jobs::run(&mut rows, |band, glow| {
                let bands = band.saturating_sub(reach)..=(band + reach).min(last);
                let share = 1.0 / bands.clone().count() as f32;
                glow.fill(0.0);
                for near in bands {
                    for (glow, aside) in glow.iter_mut().zip(&aside[near * across..][..across]) {
                        *glow += aside * share;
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
        let average = (blocks.len() * LANE) as f32 / (wide * self.high) as f32;
        let (bright, glowing) = (34.0 / average, 26.0 / average);
        let (low, shown, counts) = (&self.low, &self.shown, &self.counts);
        let mut bands: Vec<_> = self.pixels.chunks_mut(wide * COARSE).collect();
        let last = bands.len() - 1;
        jobs::run(&mut bands, |band, pixels| {
            let above = &low[band * across..][..across];
            let below = &low[(band + 1).min(last) * across..][..across];
            let counts = &counts[band * COARSE * wide..][..pixels.len()];
            let rows = pixels.chunks_exact_mut(wide);
            for (nth, (row, counts)) in rows.zip(counts.chunks_exact(wide)).enumerate() {
                let down = nth as f32 / COARSE as f32;
                let glow = |at: usize| above[at] + (below[at] - above[at]) * down;
                let mut here = glow(0);
                let cells = row.as_chunks_mut::<COARSE>().0.iter_mut();
                for (cell, (row, counts)) in cells.zip(counts.as_chunks::<COARSE>().0).enumerate() {
                    let next = glow((cell + 1).min(across - 1));
                    let step = (next - here) / COARSE as f32;
                    for at in 0..COARSE {
                        let lit =
                            f32::from(counts[at]) * bright + (here + step * at as f32) * glowing;
                        row[at] = shown[(lit as usize).min(SHADES - 1)];
                    }
                    here = next;
                }
            }
        });
        let pixels = &self.pixels[..wide * self.high];
        picture.set_pixels(wide as u32, self.high as u32, pixels.as_flattened());
    }
}
