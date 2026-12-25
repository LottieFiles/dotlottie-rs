//! Ink: a fluid (`fluid`) that carries color. Every drop plays a note
//! (`bells`), and so does what you draw. It plays by itself until you do.
//!
//! The pointer draws, and space is a burst. 1, 2 and 3 are how fine the color is, which it
//! then keeps to. Otherwise it is as fine as the canvas shows it, and coarser where it does
//! not get done in time.

mod bells;
mod fluid;
#[path = "../kit/mod.rs"]
mod kit;

use std::ops::RangeInclusive;

use dotlottie_script::*;

use self::{
    bells::Bells,
    fluid::{between, Fluid, ACROSS},
    kit::{math::middle, seen_width, Color, F32x4, Random, Vec2},
};

const WIDTHS: [usize; 3] = [480, 960, 1280];
/// As fine as the canvas shows it, of these: with fewer pixels the color runs out of its lines
/// as it is carried, which is seen on a small canvas too.
const SEEN: RangeInclusive<usize> = WIDTHS[1]..=WIDTHS[2];
const COLORS: [u32; 6] = [0xff2e63, 0xff9a1f, 0x18d6b0, 0x2d7dff, 0xa63dff, 0xffd43d];
/// Seconds between the drops that come by themselves.
const BEAT: f32 = 60.0 / 92.0 / 2.0;

/// The color that the fluid carries, finer than the fluid itself.
struct Dye {
    width: usize,
    height: usize,
    now: Vec<F32x4>,
    next: Vec<F32x4>,
    pixels: Vec<[u8; 4]>,
}

fn light(color: u32, strength: f32) -> F32x4 {
    let Color {
        red, green, blue, ..
    } = Color::hex(color);
    // As light adds up, not as it is written.
    let [red, green, blue] = [red, green, blue].map(|part| part * part * strength);

    F32x4::new(red, green, blue, 0.0)
}

impl Dye {
    fn new(width: usize) -> Self {
        let height = width * 9 / 16;
        let empty = vec![F32x4::splat(0.0); width * height];

        Self {
            width,
            height,
            now: empty.clone(),
            next: empty,
            pixels: vec![[0; 4]; width * height],
        }
    }

    /// The same color, with so many pixels across.
    fn at_width(&self, width: usize) -> Self {
        let mut dye = Self::new(width);
        let place = |at: usize| at * self.width / width;
        for (nth, color) in dye.now.iter_mut().enumerate() {
            *color = self.now[place(nth / width) * self.width + place(nth % width)];
        }

        dye
    }

    /// Adds a drop; the point and the reach are parts of the width.
    fn add(&mut self, at: Vec2, reach: f32, color: F32x4) {
        let size = self.width as f32;
        let (at, reach) = (at * size, reach * size);
        let side = |along: f32, most: usize| {
            let from = (along - reach * 3.5).max(0.0) as usize;

            from.min(most)..((along + reach * 3.5).max(0.0) as usize).min(most)
        };
        for row in side(at.y, self.height) {
            for column in side(at.x, self.width) {
                let off = Vec2::new(column as f32, row as f32) - at;
                let near = (-off.dot(off) / (reach * reach)).exp();
                self.now[row * self.width + column] += color * near;
            }
        }
    }

    fn carry(&mut self, fluid: &Fluid, delta: f32) {
        let Self {
            width, height, now, ..
        } = self;
        let (width, height, now) = (*width, *height, &*now);
        let scale = width as f32 / ACROSS as f32;
        let fade = 1.0 - 0.19 * delta;
        let mut bands: Vec<&mut [F32x4]> = self.next.chunks_mut(width * 8).collect();
        jobs::run(&mut bands, |band, rows| {
            for (nth, row) in rows.chunks_exact_mut(width).enumerate() {
                let y = (band * 8 + nth) as f32;
                let down = y / scale;
                for (column, cell) in row.iter_mut().enumerate() {
                    let x = column as f32;
                    let speed_x = between(&fluid.across, x / scale, down);
                    let speed_y = between(&fluid.down, x / scale, down);
                    let from_x = (x - speed_x * delta * scale).clamp(0.0, width as f32 - 1.01);
                    let from_y = (y - speed_y * delta * scale).clamp(0.0, height as f32 - 1.01);
                    let (left, top) = (from_x as usize, from_y as usize);
                    let (right, low) = (from_x - left as f32, from_y - top as f32);
                    let at = top * width + left;
                    let above = now[at] + (now[at + 1] - now[at]) * right;
                    let below = now[at + width] + (now[at + width + 1] - now[at + width]) * right;
                    *cell = (above + (below - above) * low) * fade;
                }
            }
        });
        std::mem::swap(&mut self.now, &mut self.next);
    }

    /// The picture of it: where there is more color it stands higher, and a
    /// lamp at the top left shines on that.
    fn finish(&mut self, picture: &Picture) {
        let (width, height, now) = (self.width, self.height, &self.now);
        let steep = width as f32 / 640.0;
        let mut bands: Vec<&mut [[u8; 4]]> = self.pixels.chunks_mut(width * 8).collect();
        jobs::run(&mut bands, |band, rows| {
            let most = F32x4::splat(255.0);
            let one = F32x4::splat(1.0);
            for (nth, row) in rows.chunks_exact_mut(width).enumerate() {
                let y = band * 8 + nth;
                let (up, down) = (y.saturating_sub(1) * width, (y + 1).min(height - 1) * width);
                let here = y * width;
                for (x, pixel) in row.iter_mut().enumerate() {
                    let (left, right) = (x.saturating_sub(1), (x + 1).min(width - 1));
                    let color = now[here + x];
                    let tall = |at: usize| {
                        let sum = now[at].sum();

                        sum / (1.0 + sum * 0.5)
                    };
                    let slope_x = (tall(here + left) - tall(here + right)) * steep * 2.6;
                    let slope_y = (tall(up + x) - tall(down + x)) * steep * 2.6;
                    let long = 1.0 / (slope_x * slope_x + slope_y * slope_y + 1.0).sqrt();
                    // The lamp, and what of it shines back to the eye.
                    let lit = ((0.5 - slope_x * -0.55 - slope_y * -0.62) * long).clamp(0.0, 1.4);
                    let half = ((1.0 + slope_x * 0.42 + slope_y * 0.46) * long * 0.845).min(1.0);
                    let shine = half.powi(26) * (color.sum() * 1.6).min(1.0) * 0.5;

                    // What is too bright goes soft, not flat.
                    let soft = color * (0.62 + lit * 0.85);
                    let soft = (soft / (soft + one * 0.55) * 1.32).sqrt();
                    let all =
                        (soft + F32x4::splat(shine)) * 255.0 + F32x4::new(7.0, 7.0, 15.0, 255.0);
                    let [red, green, blue, _] = all.min(most).to_array();
                    *pixel = [red as u8, green as u8, blue as u8, 255];
                }
            }
        });
        picture.set_pixels(width as u32, height as u32, self.pixels.as_flattened());
    }
}

struct Ink {
    fluid: Fluid,
    dye: Dye,
    random: Random,
    time: f32,
    idle: f32,
    late: f32,
    /// How many pixels wide the canvas has it.
    seen: usize,
    next: f32,
    beat: u32,
    color: usize,
    last: Vec2,
    drawn: f32,
    bells: Bells,
    stage: Size,
    picture: Picture,
}

impl Ink {
    fn drop(&mut self, at: Vec2, way: Vec2, size: f32, color: usize) {
        let Size { width, .. } = self.stage;
        let on = at / width;
        self.dye
            .add(on, 0.013 * size, light(COLORS[color % COLORS.len()], 2.4));
        self.fluid.push(on * ACROSS as f32, way, 4.5 * size);
    }

    /// A drop on the beat, with a push around the middle.
    fn play(&mut self) {
        let Size { width, height } = self.stage;
        self.beat += 1;
        let tune = [0, 3, 5, 7, 4, 2, 6, 3, 8, 5, 7, 9, 6, 4, 2, 5];
        let nth = tune[self.beat as usize % tune.len()];
        if self.beat % 8 == 6 || (self.beat % 16 == 11) {
            return;
        }
        let angle = self.beat as f32 * 2.399 + self.time * 0.2;
        let far = 0.16 + 0.26 * self.random.unit();
        let at = Vec2::new(
            width * (0.5 + far * angle.cos() * 1.5),
            height * (0.5 + far * angle.sin() * 1.5),
        );
        let way = Vec2::from_angle(angle + 1.9) * self.random.range(130.0..330.0);
        let size = self.random.range(1.0..1.9);
        self.drop(at, way, size, self.beat as usize / 2);
        self.bells.note(nth, 0.8);
    }
}

impl Script for Ink {
    fn init(stage: Size) -> Self {
        let picture = Picture::new();
        picture.set_size(stage.width, stage.height);
        root().add(&picture);
        let seen = seen_width(stage, SEEN);

        Self {
            fluid: Fluid::new(),
            dye: Dye::new(seen),
            random: Random::new(21),
            time: 0.0,
            idle: 99.0,
            late: 0.0,
            seen,
            next: 0.0,
            beat: 0,
            color: 0,
            last: Vec2::ZERO,
            drawn: 0.0,
            bells: Bells::new(),
            stage,
            picture,
        }
    }

    fn update(&mut self, passed: f32) {
        let delta = passed.min(1.0 / 30.0);
        self.bells.update();
        self.time += delta;
        self.idle += delta;

        for (key, width) in [Key::Digit1, Key::Digit2, Key::Digit3]
            .into_iter()
            .zip(WIDTHS)
        {
            if key_pressed(key) && self.dye.width != width {
                self.dye = self.dye.at_width(width);
                self.late = f32::NEG_INFINITY;
            }
        }
        // The canvas has another size.
        let seen = seen_width(self.stage, SEEN);
        if seen != self.seen {
            self.seen = seen;
            if self.late.is_finite() {
                self.dye = self.dye.at_width(seen);
                self.late = 0.0;
            }
        }
        // Coarser where it does not come in time.
        let is_late = passed > 1.0 / 48.0;
        self.late =
            (self.late + if is_late { delta } else { -delta }).max(if self.late.is_finite() {
                -0.5
            } else {
                f32::NEG_INFINITY
            });
        if self.late > 0.8 && self.dye.width > WIDTHS[0] {
            self.dye = self.dye.at_width(WIDTHS[0]);
            self.fluid.rounds = 14;
        }

        let press = pointer();
        let pointer = Vec2::from(press.position);
        if press.pressed {
            self.color += 1;
            self.last = pointer;
            self.drawn = 99.0;
        }
        if press.down {
            self.idle = 0.0;
            let moved = pointer - self.last;
            let parts = (moved.length() / 12.0).ceil().clamp(1.0, 24.0);
            for part in 0..parts as usize {
                let at = self.last.lerp(pointer, part as f32 / parts);
                let way = moved * (9.0 / parts);
                self.drop(at, way, 0.8, self.color);
            }
            self.drawn += moved.length();
            if self.drawn > 90.0 {
                self.drawn = 0.0;
                let up = (1.0 - pointer.y / self.stage.height).clamp(0.0, 1.0);
                self.bells.note((up * 11.0) as usize, 1.0);
            }
            self.last = pointer;
        }
        if key_pressed(Key::Space) {
            let middle = middle(self.stage);
            for nth in 0..12 {
                let way = Vec2::from_angle(nth as f32 / 12.0 * std::f32::consts::TAU);
                self.drop(middle + way * 60.0, way * 520.0, 1.5, self.color + nth / 2);
            }
            self.color += 1;
            self.bells.burst();
        }
        self.next -= delta;
        while self.next <= 0.0 {
            self.next += BEAT;
            if self.idle > 2.0 {
                self.play();
            }
        }

        self.fluid.step(delta);
        self.dye.carry(&self.fluid, delta);
        self.dye.finish(&self.picture);
    }
}

export!(Ink);
