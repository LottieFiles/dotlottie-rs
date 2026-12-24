//! From light to a picture that is kept.

use emberline_core::math::Vec3;
use tiny_skia::{IntSize, Pixmap};

use crate::trace::Image;

/// Bright light loses its color and nothing is cut off, as on film.
fn film(light: Vec3) -> [f32; 3] {
    let curve = |x: f32| {
        let x = x.max(0.0) * 0.82;

        (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)
    };
    let bright = light.dot(Vec3::new(0.25, 0.65, 0.10));
    let light = light.lerp(Vec3::ONE * bright, (bright * 0.05).min(0.35));

    [light.x, light.y, light.z].map(|part| curve(part).clamp(0.0, 1.0).powf(1.0 / 2.2))
}

impl Image {
    /// Takes the grain out and leaves edges, as strokes of a brush would: each pixel is as the
    /// calmest of the four corners around it.
    pub fn brush(&self, reach: i32) -> Self {
        let (wide, high) = (self.wide as i32, self.high as i32);
        let at = |x: i32, y: i32| self.pixels[(y.clamp(0, high - 1) * wide + x.clamp(0, wide - 1)) as usize];
        let mut pixels = self.pixels.clone();
        let threads = 6;
        let rows = (high as usize).div_ceil(threads);
        std::thread::scope(|scope| {
            for (part, out) in pixels.chunks_mut(rows * wide as usize).enumerate() {
                scope.spawn(move || {
                    for (nth, pixel) in out.iter_mut().enumerate() {
                        let (x, y) = (nth as i32 % wide, (part * rows) as i32 + nth as i32 / wide);
                        if pixel[3] <= 0.0 {
                            continue;
                        }
                        let mut best = (f32::MAX, *pixel);
                        for [sx, sy] in [[-1, -1], [1, -1], [-1, 1], [1, 1]] {
                            let (mut sum, mut squares, mut count) = ([0.0; 3], 0.0, 0.0);
                            for dy in 0..=reach {
                                for dx in 0..=reach {
                                    let near = at(x + dx * sx, y + dy * sy);
                                    let by = near[3];
                                    // As the eye sees it, so that a bright speck does not rule.
                                    let bright = (near[0] + near[1] + near[2]).max(0.0).sqrt();
                                    (0..3).for_each(|part| sum[part] += near[part] * by);
                                    squares += bright * bright * by;
                                    count += by;
                                    best.1[3] = pixel[3];
                                    let _ = bright;
                                }
                            }
                            if count < 0.5 {
                                continue;
                            }
                            let mut spread = 0.0;
                            let middle = ((sum[0] + sum[1] + sum[2]) / count).max(0.0).sqrt();
                            for dy in 0..=reach {
                                for dx in 0..=reach {
                                    let near = at(x + dx * sx, y + dy * sy);
                                    let off = (near[0] + near[1] + near[2]).max(0.0).sqrt() - middle;
                                    spread += off * off * near[3];
                                }
                            }
                            let _ = squares;
                            if spread / count < best.0 {
                                best = (spread / count, [sum[0] / count, sum[1] / count, sum[2] / count, pixel[3]]);
                            }
                        }
                        // Some of what was there stays, so that it is no blur.
                        for part in 0..3 {
                            pixel[part] = pixel[part] * 0.25 + best.1[part] * 0.75;
                        }
                    }
                });
            }
        });

        Self { wide: self.wide, high: self.high, pixels }
    }

    /// Blurs it by so many pixels.
    pub fn soften(&self, by: f32) -> Self {
        let reach = (by * 2.5).ceil() as i32;
        let weights: Vec<f32> = (-reach..=reach).map(|off| (-(off * off) as f32 / (2.0 * by * by)).exp()).collect();
        let (wide, high) = (self.wide as i32, self.high as i32);
        let pass = |from: &[[f32; 4]], [dx, dy]: [i32; 2]| -> Vec<[f32; 4]> {
            (0..wide * high)
                .map(|nth| {
                    let (x, y) = (nth % wide, nth / wide);
                    let (mut sum, mut all) = ([0.0; 4], 0.0);
                    for (off, weight) in (-reach..=reach).zip(&weights) {
                        // Around from one side to the other, as rows are put side by side.
                        let (x, y) = ((x + off * dx).rem_euclid(wide), (y + off * dy).clamp(0, high - 1));
                        let near = from[(y * wide + x) as usize];
                        (0..3).for_each(|part| sum[part] += near[part] * near[3] * weight);
                        sum[3] += near[3] * weight;
                        all += weight;
                    }
                    let alpha = sum[3].max(1e-6);

                    [sum[0] / alpha, sum[1] / alpha, sum[2] / alpha, sum[3] / all]
                })
                .collect()
        };
        let pixels = pass(&pass(&self.pixels, [1, 0]), [0, 1]);

        Self { wide: self.wide, high: self.high, pixels }
    }

    /// Puts the air between: `of` says how much there is by how far down a row is, in metres of
    /// the picture, and of what color.
    pub fn veil(&mut self, of: impl Fn(usize, usize) -> (f32, Vec3)) {
        for (nth, pixel) in self.pixels.iter_mut().enumerate() {
            let (by, color) = of(nth % self.wide, nth / self.wide);
            for (part, to) in pixel.iter_mut().zip([color.x, color.y, color.z]) {
                *part += (to - *part) * by;
            }
        }
    }

    pub fn save(&self, path: &str) {
        let mut bytes = Vec::with_capacity(self.pixels.len() * 4);
        for (nth, &[r, g, b, alpha]) in self.pixels.iter().enumerate() {
            // Less than a step of noise, so that a sky has no bands.
            let grain = (crate::noise::hash(nth as i32, 7, 3) - 0.5) / 255.0;
            let color = film(Vec3::new(r, g, b)).map(|part| ((part + grain) * alpha * 255.0 + 0.5).clamp(0.0, 255.0));
            let alpha = (alpha * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            bytes.extend(color.map(|part| (part as u8).min(alpha)));
            bytes.push(alpha);
        }
        let size = IntSize::from_wh(self.wide as u32, self.high as u32).expect("it has a size");
        Pixmap::from_vec(bytes, size).expect("as many bytes").save_png(path).expect("it is written");
    }
}
