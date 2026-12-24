//! From light to pixels.

use emberline_core::math::Vec3;

use crate::{
    draw::{Area, Image},
    noise::hash,
};

/// How bright the brightest light is that is told from others.
const MOST: f32 = 9.0;
const STEPS: usize = 2048;

/// Bright light loses its color and nothing is cut off, as on film.
pub struct Film(Vec<f32>);

impl Default for Film {
    fn default() -> Self {
        let curve = |nth: usize| {
            // Dark ones are closer to each other.
            let x = (nth as f32 / STEPS as f32).powi(2) * MOST * 0.82;

            ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0
        };

        Self((0..=STEPS + 1).map(curve).collect())
    }
}

impl Film {
    fn curve(&self, x: f32) -> f32 {
        let at = (x.clamp(0.0, MOST) * (1.0 / MOST)).sqrt() * STEPS as f32;
        let nth = at as usize;
        let (one, next) = (self.0[nth], self.0[nth + 1]);

        one + (next - one) * (at - nth as f32)
    }

    /// The part of an image that is within `area`: red, green, blue and how opaque, a byte each.
    pub fn bytes(&self, image: &Image, area: Area) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(area.wide * area.high * 4);
        for y in area.top..area.top + area.high as i32 {
            for x in area.left..area.left + area.wide as i32 {
                let [r, g, b, alpha] = image.at(x, y);
                let light = Vec3::new(r, g, b);
                let bright = light.dot(Vec3::new(0.25, 0.65, 0.10));
                let light = light.lerp(Vec3::ONE * bright, (bright * 0.05).min(0.35));
                // Less than a step of noise, so that a sky has no bands.
                let grain = hash(x, y, 3);
                bytes.extend([light.x, light.y, light.z].map(|part| (self.curve(part) + grain) as u8));
                bytes.push((alpha * 255.0 + 0.5) as u8);
            }
        }

        bytes
    }
}

impl Image {
    pub fn each_row(&mut self, mut with: impl FnMut(usize, &mut [[f32; 4]])) {
        let wide = self.area.wide;
        self.pixels.chunks_mut(wide).enumerate().for_each(|(y, row)| with(y, row));
    }

    /// Takes the grain out and leaves edges, as strokes of a brush would: each pixel is as the
    /// calmest of the four corners around it. They reach so far.
    pub fn brush(mut self, reach: usize) -> Self {
        let Area { wide, high, .. } = self.area;
        // For each pixel, the sum of all in the corner that begins there: the three colors, how
        // much is there, and how bright it is to the eye, so that a bright speck does not rule.
        let (mut rows, mut sums) = (vec![[0.0_f32; 5]; wide * high], vec![[0.0_f32; 5]; wide * high]);
        for (row, from) in rows.chunks_mut(wide).zip(self.pixels.chunks(wide)) {
            let mut own = vec![[0.0_f32; 5]; wide];
            for (own, &[r, g, b, by]) in own.iter_mut().zip(from) {
                *own = [r * by, g * by, b * by, by, (r + g + b).max(0.0).sqrt() * by];
            }
            for (x, to) in row.iter_mut().enumerate() {
                for near in &own[x..(x + reach + 1).min(wide)] {
                    (0..5).for_each(|part| to[part] += near[part]);
                }
            }
        }
        for (y, row) in sums.chunks_mut(wide).enumerate() {
            for near in y..(y + reach + 1).min(high) {
                for (to, from) in row.iter_mut().zip(&rows[near * wide..]) {
                    (0..5).for_each(|part| to[part] += from[part]);
                }
            }
        }
        // How uneven each corner is, by its color.
        for sum in &mut sums {
            let [r, g, b, count, bright] = *sum;
            if count < 0.5 {
                *sum = [0.0, 0.0, 0.0, f32::MAX, 0.0];
                continue;
            }
            let by = 1.0 / count;
            let mean = (r + g + b) * by;
            *sum = [r * by, g * by, b * by, 2.0 * mean - 2.0 * mean.max(0.0).sqrt() * bright * by, 0.0];
        }
        for y in 0..high {
            for x in 0..wide {
                let pixel = &mut self.pixels[y * wide + x];
                if pixel[3] <= 0.0 {
                    continue;
                }
                let (left, over) = (x.saturating_sub(reach), y.saturating_sub(reach));
                let corners = [over * wide + left, over * wide + x, y * wide + left, y * wide + x].map(|nth| &sums[nth]);
                let Some(best) = corners.into_iter().reduce(|best, one| if one[3] < best[3] { one } else { best }) else { continue };
                if best[3] == f32::MAX {
                    continue;
                }
                // Some of what was there stays, so that it is no blur.
                for part in 0..3 {
                    pixel[part] = pixel[part] * 0.25 + best[part] * 0.75;
                }
            }
        }

        self
    }

    /// Blurs it by so many pixels.
    pub fn soften(mut self, by: f32) -> Self {
        let Area { wide, high, .. } = self.area;
        let reach = (by * 2.5).ceil() as usize;
        let weights: Vec<f32> = (0..=2 * reach).map(|off| (-(off as f32 - reach as f32).powi(2) / (2.0 * by * by)).exp()).collect();
        let all = 1.0 / weights.iter().sum::<f32>();
        let mut rows = vec![[0.0_f32; 4]; wide * high];
        for (row, from) in rows.chunks_mut(wide).zip(self.pixels.chunks(wide)) {
            for (x, to) in row.iter_mut().enumerate() {
                for (off, weight) in weights.iter().enumerate() {
                    let [r, g, b, alpha] = from[(x + off).saturating_sub(reach).min(wide - 1)];
                    let by = weight * alpha * all;
                    (to[0], to[1], to[2], to[3]) = (to[0] + r * by, to[1] + g * by, to[2] + b * by, to[3] + by);
                }
            }
        }
        for (y, row) in self.pixels.chunks_mut(wide).enumerate() {
            row.fill([0.0; 4]);
            for (off, weight) in weights.iter().enumerate() {
                let near = (y + off).saturating_sub(reach).min(high - 1);
                for (to, from) in row.iter_mut().zip(&rows[near * wide..]) {
                    (0..4).for_each(|part| to[part] += from[part] * weight * all);
                }
            }
            for [r, g, b, alpha] in row {
                let by = 1.0 / alpha.max(1e-6);
                (*r, *g, *b) = (*r * by, *g * by, *b * by);
            }
        }

        self
    }
}
