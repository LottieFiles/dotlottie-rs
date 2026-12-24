//! A fluid that does not compress, after Stam's "Stable Fluids": it is moved
//! along itself, and then what would pile up somewhere is spread out. Four
//! cells at a time, and rows over every core.

// Rows are gone through by their numbers, as what is around each is needed too.
#![allow(clippy::needless_range_loop)]

use dotlottie_script::jobs;

use crate::kit::{F32x4, Vec2};

/// Cells, with one all around that is the wall.
pub const ACROSS: usize = 256;
pub const DOWN: usize = 144;
/// Rows that one job takes.
const BAND: usize = 12;

type Field = Vec<f32>;

pub struct Fluid {
    /// How fast it goes, across and down, in cells a second.
    pub across: Field,
    pub down: Field,
    spare: [Field; 2],
    pressure: Field,
    other: Field,
    piled: Field,
    curl: Field,
    /// How many times pressure is spread out every step.
    pub rounds: usize,
}

fn field() -> Field {
    vec![0.0; ACROSS * DOWN]
}

/// Runs over all rows but the walls, some of them a job.
fn rows(of: &mut [f32], each: impl Fn(usize, &mut [f32]) + Sync) {
    let inner = &mut of[ACROSS..ACROSS * (DOWN - 1)];
    let mut bands: Vec<&mut [f32]> = inner.chunks_mut(ACROSS * BAND).collect();
    jobs::run(&mut bands, |band, rows| {
        for (nth, row) in rows.chunks_mut(ACROSS).enumerate() {
            each(1 + band * BAND + nth, row);
        }
    });
}

#[inline]
fn four(of: &[f32], at: usize) -> F32x4 {
    let of = &of[at..at + 4];

    F32x4::new(of[0], of[1], of[2], of[3])
}

/// What a field is between its cells.
#[inline]
pub fn between(of: &[f32], x: f32, y: f32) -> f32 {
    let x = x.clamp(0.5, ACROSS as f32 - 1.5);
    let y = y.clamp(0.5, DOWN as f32 - 1.5);
    let (column, row) = (x as usize, y as usize);
    let (right, low) = (x - column as f32, y - row as f32);
    let at = row * ACROSS + column;
    let top = of[at] + (of[at + 1] - of[at]) * right;
    let bottom = of[at + ACROSS] + (of[at + ACROSS + 1] - of[at + ACROSS]) * right;

    top + (bottom - top) * low
}

impl Fluid {
    pub fn new() -> Self {
        Self {
            across: field(),
            down: field(),
            spare: [field(), field()],
            pressure: field(),
            other: field(),
            piled: field(),
            curl: field(),
            rounds: 24,
        }
    }

    /// Pushes what is around a point, given in cells.
    pub fn push(&mut self, at: Vec2, by: Vec2, reach: f32) {
        let side = |along: f32, most: usize| {
            let from = (along - reach * 2.5).max(1.0) as usize;

            from..((along + reach * 2.5).max(1.0) as usize).min(most - 1)
        };
        for row in side(at.y, DOWN) {
            for column in side(at.x, ACROSS) {
                let off = Vec2::new(column as f32, row as f32) - at;
                let near = (-off.dot(off) / (reach * reach)).exp();
                self.across[row * ACROSS + column] += by.x * near;
                self.down[row * ACROSS + column] += by.y * near;
            }
        }
    }

    pub fn step(&mut self, delta: f32) {
        self.swirl(delta);
        self.spread();

        // It carries itself along.
        let (across, down) = (&self.across, &self.down);
        let fade = 1.0 - 0.12 * delta;
        let [one, two] = &mut self.spare;
        for (from, to) in [(across, one), (down, two)] {
            rows(to, |row, cells| {
                for (column, cell) in cells.iter_mut().enumerate().skip(1).take(ACROSS - 2) {
                    let at = row * ACROSS + column;
                    let x = column as f32 - across[at] * delta;
                    let y = row as f32 - down[at] * delta;
                    *cell = between(from, x, y) * fade;
                }
            });
        }
        std::mem::swap(&mut self.across, &mut self.spare[0]);
        std::mem::swap(&mut self.down, &mut self.spare[1]);
    }

    /// Gives small whirls back what the steps smooth away.
    fn swirl(&mut self, delta: f32) {
        let (across, down) = (&self.across, &self.down);
        rows(&mut self.curl, |row, cells| {
            for column in 1..ACROSS - 1 {
                let at = row * ACROSS + column;
                cells[column] =
                    (down[at + 1] - down[at - 1] - across[at + ACROSS] + across[at - ACROSS]) * 0.5;
            }
        });
        let curl = &self.curl;
        let force = 9.0 * delta;
        for (nth, speeds) in [&mut self.across, &mut self.down].into_iter().enumerate() {
            rows(speeds, |row, cells| {
                if !(2..=DOWN - 3).contains(&row) {
                    return;
                }
                for column in 2..ACROSS - 2 {
                    let at = row * ACROSS + column;
                    let x = curl[at + 1].abs() - curl[at - 1].abs();
                    let y = curl[at + ACROSS].abs() - curl[at - ACROSS].abs();
                    let long = (x * x + y * y).sqrt() + 1e-3;
                    let push = if nth == 0 { y } else { -x };
                    cells[column] += push / long * curl[at] * force;
                }
            });
        }
    }

    /// Finds the pressure that keeps as much going out of every cell as
    /// comes in, and lets it push.
    fn spread(&mut self) {
        let (across, down) = (&self.across, &self.down);
        rows(&mut self.piled, |row, cells| {
            for column in 1..ACROSS - 1 {
                let at = row * ACROSS + column;
                cells[column] =
                    (across[at + 1] - across[at - 1] + down[at + ACROSS] - down[at - ACROSS]) * 0.5;
            }
        });
        let piled = &self.piled;
        for _ in 0..self.rounds {
            let pressure = &self.pressure;
            rows(&mut self.other, |row, cells| {
                let start = row * ACROSS;
                let quarter = F32x4::splat(0.25);
                for column in (0..ACROSS).step_by(4) {
                    let at = start + column;
                    let sum = four(pressure, at - 1)
                        + four(pressure, at + 1)
                        + four(pressure, at - ACROSS)
                        + four(pressure, at + ACROSS)
                        - four(piled, at);
                    cells[column..column + 4].copy_from_slice(&(sum * quarter).to_array());
                }
                // The walls push back as much.
                cells[0] = cells[1];
                cells[ACROSS - 1] = cells[ACROSS - 2];
            });
            let last = ACROSS * (DOWN - 1);
            self.other.copy_within(ACROSS..2 * ACROSS, 0);
            self.other.copy_within(last - ACROSS..last, last);
            std::mem::swap(&mut self.pressure, &mut self.other);
        }
        let pressure = &self.pressure;
        rows(&mut self.across, |row, cells| {
            for column in 1..ACROSS - 1 {
                let at = row * ACROSS + column;
                cells[column] -= (pressure[at + 1] - pressure[at - 1]) * 0.5;
            }
            (cells[0], cells[ACROSS - 1]) = (0.0, 0.0);
        });
        rows(&mut self.down, |row, cells| {
            for column in 1..ACROSS - 1 {
                let at = row * ACROSS + column;
                cells[column] -= (pressure[at + ACROSS] - pressure[at - ACROSS]) * 0.5;
            }
        });
    }
}
