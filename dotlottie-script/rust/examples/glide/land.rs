//! An endless land: a map of heights and colors that goes around at its
//! edges, made once from noise and lit by a low sun.

use std::f32::consts::FRAC_1_SQRT_2;

use dotlottie_script::jobs;

use crate::kit::Vec2;

pub const SIDE: usize = 1024;
const MASK: usize = SIDE - 1;
pub const SEA: f32 = 46.0;
/// How far the sun's light comes down as it goes one point west.
const SUN_FALL: f32 = 0.36;
/// The noise the shore is at: more of it is sea, the higher.
const SHORE: f32 = 0.335;
/// How tall the plains come for all of the noise over the shore.
const PLAIN: f32 = 150.0;
/// How tall a mountain is over its plain.
const PEAK: f32 = 170.0;

/// A point of the map: its red, green and blue to 255, then its height.
pub type Point = [f32; 4];

/// How many points the grain is wide before it comes again.
const GRAIN: usize = 64;

pub struct Land {
    /// The map, then the same half as fine, and half as fine again.
    points: [Vec<Point>; 3],
    /// Smooth noise from 0 to 1, for clouds and water.
    pub soft: Vec<f32>,
    /// Fine noise around 0, small enough to always be at hand.
    grain: Vec<f32>,
}

fn hash(x: usize, y: usize, seed: u32) -> f32 {
    let mut bits = (x as u32)
        .wrapping_mul(0x8da6_b343)
        .wrapping_add((y as u32).wrapping_mul(0xd816_3841))
        .wrapping_add(seed.wrapping_mul(0xcb1a_b31f));
    bits ^= bits >> 13;
    bits = bits.wrapping_mul(0x5bd1_e995);
    bits ^= bits >> 15;

    (bits & 0xffff) as f32 / 65535.0
}

/// Noise from 0 to 1 at a place given in cells, which goes around after
/// `cells` of them, a power of two. With it, how fast it changes across and
/// down.
fn noise(x: f32, y: f32, cells: usize, seed: u32) -> [f32; 3] {
    let (column, row) = (x.floor(), y.floor());
    let (across, down) = (x - column, y - row);
    let (column, row) = (column as i32 as usize, row as i32 as usize);
    let at = |dx: usize, dy: usize| {
        let wrap = |place: usize, by: usize| place.wrapping_add(by) & (cells - 1);

        hash(wrap(column, dx), wrap(row, dy), seed)
    };
    let (here, right, below, both) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    let ease = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let rate = |t: f32| 30.0 * t * t * (t * (t - 2.0) + 1.0);
    let (u, v) = (ease(across), ease(down));
    let bend = here - right - below + both;

    [
        here + (right - here) * u + (below - here) * v + bend * u * v,
        rate(across) * (right - here + bend * v),
        rate(down) * (below - here + bend * u),
    ]
}

/// Octaves of noise at a point of the map, each twice as fine and half as
/// tall as the one before.
fn many(x: f32, y: f32, from: usize, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut weight, mut all) = (0.0, 1.0, 0.0);
    for octave in 0..octaves {
        let cells = from << octave;
        let scale = cells as f32 / SIDE as f32;
        sum += noise(x * scale, y * scale, cells, seed + octave)[0] * weight;
        all += weight;
        weight *= 0.5;
    }

    sum / all
}

/// Octaves of noise as water would have left them: one adds less where
/// those before it made the land steep, so slopes are smooth and what is
/// flat keeps its detail. Each is turned an eighth from the one before, so
/// that no line of the map shows, and grown by as much as keeps it going
/// around.
fn worn(x: f32, y: f32, from: usize, octaves: u32, seed: u32) -> f32 {
    let scale = from as f32 / SIDE as f32;
    let mut at = [x * scale, y * scale];
    // Where the octave's own two ways point on the map.
    let mut ways = [[1.0_f32, 0.0_f32], [0.0, 1.0]];
    let mut lean = [0.0_f32; 2];
    let (mut sum, mut weight, mut all) = (0.0, 1.0, 0.0);
    for octave in 0..octaves {
        let cells = from << (octave / 2);
        let [value, across, down] = noise(at[0], at[1], cells, seed + octave);
        lean[0] += across * ways[0][0] + down * ways[1][0];
        lean[1] += across * ways[0][1] + down * ways[1][1];
        sum += weight * value / (1.0 + lean[0] * lean[0] + lean[1] * lean[1]);
        all += weight;
        weight *= FRAC_1_SQRT_2;
        at = [at[0] + at[1], at[1] - at[0]];
        ways = [
            [0, 1].map(|nth| (ways[0][nth] + ways[1][nth]) * FRAC_1_SQRT_2),
            [0, 1].map(|nth| (ways[1][nth] - ways[0][nth]) * FRAC_1_SQRT_2),
        ];
    }

    sum / all
}

fn step(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}

fn mix(from: [f32; 3], to: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|nth: usize| from[nth] + (to[nth] - from[nth]) * t)
}

/// Ridges from 0 to 1: sharp at their crests, smooth in the valleys between,
/// and with smaller ridges only where a larger one is. Turned from octave to
/// octave as `worn` is.
fn ridged(x: f32, y: f32, from: usize, octaves: u32, seed: u32) -> f32 {
    let scale = from as f32 / SIDE as f32;
    let mut at = [x * scale, y * scale];
    let (mut sum, mut weight, mut all, mut sharp) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..octaves {
        let value = noise(at[0], at[1], from << (octave / 2), seed + octave)[0];
        let ridge = 1.0 - (value * 2.0 - 1.0).abs();
        let ridge = ridge * ridge * sharp;
        sum += ridge * weight;
        all += weight;
        sharp = (ridge * 1.8).clamp(0.0, 1.0);
        weight *= 0.6;
        at = [at[0] + at[1], at[1] - at[0]];
    }

    sum / all
}

/// The height of the bare ground at a point of the map.
fn ground(x: f32, y: f32) -> f32 {
    let inland = worn(x, y, 4, 11, 1) * 0.7 + many(x, y, 2, 2, 3) * 0.3 - SHORE;
    if inland < 0.0 {
        return SEA - 1.5 + inland * 260.0;
    }
    // The shore is flat, and what is far from it is not.
    let plain = inland * (0.3 + 0.7 * step(0.0, 0.06, inland)) * PLAIN;
    // Ranges of mountains stand inland, where the map says so, and bend.
    let bend = [many(x, y, 4, 2, 41) - 0.5, many(x, y, 4, 2, 43) - 0.5];
    let peaks = ridged(x + bend[0] * 110.0, y + bend[1] * 110.0, 2, 10, 21);
    let range = step(0.015, 0.11, inland) * step(0.3, 0.52, many(x, y, 2, 3, 31));

    SEA - 1.5 + plain + range * peaks * PEAK
}

/// How much of a point is wood: `ground` is its height and `steep` its slope.
fn wood(x: f32, y: f32, ground: f32, steep: f32) -> f32 {
    let patch = step(0.44, 0.6, many(x, y, 16, 3, 81));
    let low = step(SEA + 4.0, SEA + 10.0, ground);
    let high = 1.0 - step(100.0, 126.0, ground + many(x, y, 32, 2, 83) * 20.0);

    patch * low * high * (1.0 - step(0.55, 1.0, steep))
}

/// The tops of trees: from 0 between them to 1 at a top.
fn crowns(x: f32, y: f32) -> f32 {
    let crown =
        noise(x * 0.5, y * 0.5, 512, 9)[0] * 0.8 + noise(x * 0.125, y * 0.125, 128, 10)[0] * 0.2;

    (crown * crown * crown * 2.6).min(1.0)
}

/// Between the points of a map that is `side` wide, which is a power of two.
#[inline]
fn between(points: &[Point], side: usize, x: f32, y: f32) -> Point {
    // A point is in the middle of its square.
    let (x, y) = (x - 0.5, y - 0.5);
    let (left, top) = (x.floor(), y.floor());
    let (across, down) = (x - left, y - top);
    let (left, top) = (left as i32 as usize, top as i32 as usize);
    let at = |dx: usize, dy: usize| {
        points[(top.wrapping_add(dy) & (side - 1)) * side + (left.wrapping_add(dx) & (side - 1))]
    };
    let (here, right, below, both) = (at(0, 0), at(1, 0), at(0, 1), at(1, 1));
    let mut point = [0.0; 4];
    for nth in 0..4 {
        let first = here[nth] + (right[nth] - here[nth]) * across;
        let second = below[nth] + (both[nth] - below[nth]) * across;
        point[nth] = first + (second - first) * down;
    }

    point
}

/// How many rows of a map are made at a time: about as many as fit a frame.
const ROWS: usize = 32;

/// A land that is being made, some rows of it in each frame. Each of its maps is made of
/// those before it.
#[derive(Default)]
pub struct Making {
    bare: Vec<f32>,
    soft: Vec<f32>,
    woods: Vec<f32>,
    grown: Vec<f32>,
    points: Vec<Point>,
    /// The same, half and a quarter as wide.
    half: Vec<Point>,
    quarter: Vec<Point>,
}

/// Has the next rows of a map that is `side` wide made, on every core.
fn lay<T: Copy + Default + Send>(
    map: &mut Vec<T>,
    side: usize,
    each: impl Fn(usize, &mut [T]) + Sync,
) {
    let first = map.len() / side;
    map.resize(map.len() + ROWS * side, T::default());
    let mut rows: Vec<&mut [T]> = map[first * side..].chunks_mut(side).collect();
    jobs::run(&mut rows, |nth, row| each(first + nth, row));
}

fn at(of: &[f32], x: usize, y: usize) -> f32 {
    of[(y & MASK) * SIDE + (x & MASK)]
}

fn slope(of: &[f32], x: usize, y: usize) -> [f32; 2] {
    [
        (at(of, x + 1, y) - at(of, x + SIDE - 1, y)) / 2.0,
        (at(of, x, y + 1) - at(of, x, y + SIDE - 1)) / 2.0,
    ]
}

impl Making {
    /// How much there is, from 0 to 1.
    pub fn part(&self) -> f32 {
        let Self {
            bare,
            soft,
            woods,
            grown,
            points,
            ..
        } = self;
        let done = [bare, soft, woods, grown]
            .map(Vec::len)
            .iter()
            .sum::<usize>()
            + points.len();

        done as f32 / (5 * SIDE * SIDE) as f32
    }

    /// Makes some more of it, and answers it once it is whole.
    pub fn go_on(&mut self) -> Option<Land> {
        let Self {
            bare,
            soft,
            woods,
            grown,
            points,
            half,
            quarter,
        } = self;
        const WHOLE: usize = SIDE * SIDE;
        if bare.len() < WHOLE {
            lay(bare, SIDE, |y, row| {
                for (x, height) in row.iter_mut().enumerate() {
                    *height = ground(x as f32, y as f32);
                }
            });
        } else if soft.len() < WHOLE {
            lay(soft, SIDE, |y, row| {
                for (x, soft) in row.iter_mut().enumerate() {
                    *soft = many(x as f32, y as f32, 8, 6, 61);
                }
            });
        } else if woods.len() < WHOLE {
            // They stand on the ground.
            lay(woods, SIDE, |y, row| {
                for (x, woods) in row.iter_mut().enumerate() {
                    let [across, down] = slope(bare, x, y);
                    let steep = across.hypot(down);
                    *woods = wood(x as f32, y as f32, at(bare, x, y), steep);
                }
            });
        } else if grown.len() < WHOLE {
            lay(grown, SIDE, |y, row| {
                for (x, grown) in row.iter_mut().enumerate() {
                    let crown = crowns(x as f32, y as f32);
                    *grown = at(bare, x, y) + at(woods, x, y) * (1.0 + 3.6 * crown);
                }
            });
        } else if points.len() < WHOLE {
            lay(points, SIDE, |y, row| paint(bare, woods, grown, y, row));
        } else if half.len() < WHOLE / 4 {
            lay(half, SIDE / 2, |y, row| halve(points, SIDE, y, row));
        } else if quarter.len() < WHOLE / 16 {
            lay(quarter, SIDE / 4, |y, row| halve(half, SIDE / 2, y, row));
        } else {
            return Some(std::mem::take(self).finish());
        }

        None
    }

    fn finish(self) -> Land {
        let grain = (0..GRAIN * GRAIN)
            .map(|at| {
                let (x, y) = ((at % GRAIN) as f32, (at / GRAIN) as f32);

                noise(x / 2.0, y / 2.0, GRAIN / 2, 91)[0] * 0.6
                    + hash(at % GRAIN, at / GRAIN, 93) * 0.4
                    - 0.5
            })
            .collect();

        Land {
            points: [self.points, self.half, self.quarter],
            soft: self.soft,
            grain,
        }
    }
}

/// A row of a map half as wide: each point is the middle of four of `points`.
fn halve(points: &[Point], side: usize, y: usize, row: &mut [Point]) {
    for (x, point) in row.iter_mut().enumerate() {
        let four = [(0, 0), (1, 0), (0, 1), (1, 1)]
            .map(|(dx, dy)| points[(2 * y + dy) * side + 2 * x + dx]);
        *point =
            [0, 1, 2, 3].map(|nth: usize| four.iter().map(|four| four[nth]).sum::<f32>() / 4.0);
    }
}

/// The colors of a row, with the light and the shade on them.
fn paint(ground: &[f32], woods: &[f32], grown: &[f32], y: usize, row: &mut [Point]) {
    // The sun is low in the east: what is high shades what is west.
    let mut shade = 0.0_f32;
    for x in (0..SIDE * 2).rev() {
        let here = at(grown, x, y);
        shade = (shade - SUN_FALL).max(here);
        if x >= SIDE {
            continue;
        }
        let (fx, fy) = (x as f32, y as f32);
        let bare = at(ground, x, y);
        let wooded = at(woods, x, y);
        let [across, down] = slope(ground, x, y);
        let steep = across.hypot(down);
        let rough = many(fx, fy, 64, 3, 5);

        // What it is made of.
        let patch = many(fx, fy, 32, 3, 71);
        let meadow = mix([0.27, 0.42, 0.13], [0.5, 0.54, 0.2], patch);
        let alp = mix([0.46, 0.45, 0.22], [0.56, 0.5, 0.3], patch);
        let grass = mix(meadow, alp, step(84.0, 124.0, bare + rough * 14.0));
        let sand = mix([0.8, 0.7, 0.5], [0.7, 0.62, 0.46], rough);
        let mut color = mix(sand, grass, step(SEA + 1.5, SEA + 6.0, bare + rough * 3.0));
        // Rock in layers, which lie flat.
        let layer =
            (bare * 0.8 + rough * 6.0).sin() * 0.5 + (bare * 0.27 + patch * 7.0).sin() * 0.5;
        let rock = mix([0.58, 0.48, 0.4], [0.34, 0.31, 0.33], layer * 0.5 + 0.5);
        let bared =
            step(0.75, 1.25, steep + rough * 0.3).max(step(118.0, 150.0, bare + rough * 18.0));
        color = mix(color, rock, bared);
        let snow = step(142.0, 158.0, bare + rough * 22.0) * (1.0 - step(1.3, 2.1, steep));
        color = mix(color, [0.94, 0.95, 1.0], snow);
        let crown = crowns(fx, fy);
        let leaves = mix([0.03, 0.11, 0.06], [0.13, 0.25, 0.09], crown.min(1.0));
        color = mix(color, leaves, wooded.min(1.0) * (1.0 - snow));

        // How it is lit: by the sun, the sky, and the land beside it.
        let [across, down] = slope(grown, x, y);
        let long = (across * across + down * down + 1.0).sqrt();
        let facing =
            ((SUN_FALL - across) / (long * (1.0 + SUN_FALL * SUN_FALL).sqrt())).clamp(0.0, 1.0);
        let lit = 1.0 - step(0.3, 4.5, shade - here);
        let up = 1.0 / long;
        let mut around = 0.0;
        for (dx, dy) in [
            (5, 0),
            (4, 4),
            (0, 5),
            (-4, 4),
            (-5, 0),
            (-4, -4),
            (0, -5),
            (4, -4),
        ] {
            for far in [1, 3] {
                let (dx, dy) = (dx * far + SIDE as i32, dy * far + SIDE as i32);
                around += at(grown, x + dx as usize, y + dy as usize);
            }
        }
        let sunk = (around / 16.0 - here) / 9.0;
        let open = (1.0 - sunk.clamp(-0.35, 1.0) * 0.6).min(1.15);
        let sun = facing * lit;
        let sky = (0.5 + 0.5 * up) * open;
        // The sky is bright where the sun is, also for what is in shade.
        let east = (0.5 - 0.5 * across / long) * open;
        let light = [
            0.36 * sky + 2.15 * sun + 0.42 * east,
            0.41 * sky + 1.6 * sun + 0.26 * east,
            0.6 * sky + 1.02 * sun + 0.18 * east,
        ];
        let [red, green, blue] = [0, 1, 2].map(|nth: usize| {
            // Bright things come near white and do not go past it.
            (1.0 - (-color[nth] * light[nth] * 1.35).exp()) * 255.0
        });
        row[x] = [red, green, blue, here];
    }
}

impl Land {
    #[inline]
    pub fn index(x: f32, y: f32) -> usize {
        let (x, y) = (x.floor() as i32 as usize, y.floor() as i32 as usize);

        (y & MASK) * SIDE + (x & MASK)
    }

    /// Between the points of the map, for where one is wider than a pixel.
    #[inline]
    pub fn smooth(&self, x: f32, y: f32) -> Point {
        between(&self.points[0], SIDE, x, y)
    }

    /// Between the points of a map that is `halvings` times half as fine.
    #[inline]
    pub fn coarse(&self, halvings: usize, x: f32, y: f32) -> Point {
        let wide = (1 << halvings) as f32;

        between(&self.points[halvings], SIDE >> halvings, x / wide, y / wide)
    }

    /// The smooth noise between its points.
    pub fn soft_at(&self, x: f32, y: f32) -> f32 {
        let (across, down) = (x - x.floor(), y - y.floor());
        let [here, right, below, both] = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)]
            .map(|(dx, dy)| self.soft[Self::index(x + dx, y + dy)]);
        let top = here + (right - here) * across;
        let bottom = below + (both - below) * across;

        top + (bottom - top) * down
    }

    /// The grain between its points, which are much finer than the map's.
    #[inline]
    pub fn grain(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (x * 2.6, y * 2.6);
        let (left, top) = (x.floor(), y.floor());
        let (across, down) = (x - left, y - top);
        let (left, top) = (left as i32 as usize, top as i32 as usize);
        let at = |dx: usize, dy: usize| {
            self.grain[(top.wrapping_add(dy) % GRAIN) * GRAIN + left.wrapping_add(dx) % GRAIN]
        };
        let first = at(0, 0) + (at(1, 0) - at(0, 0)) * across;
        let second = at(0, 1) + (at(1, 1) - at(0, 1)) * across;

        first + (second - first) * down
    }

    /// The height of the land or the sea.
    pub fn floor(&self, at: Vec2) -> f32 {
        self.smooth(at.x, at.y)[3].max(SEA)
    }
}
