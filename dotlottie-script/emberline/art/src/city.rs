//! What stands in the city: the houses that are run over, what is on them, and those behind.
//!
//! In metres: y is up from the roof that is run on, and z to who looks. The runner is at z = 0.

use emberline_core::{
    level::{House, ROWS},
    math::Vec3,
};

use crate::{
    noise::{hash, noise, rough, step},
    scene::{Dice, Form, Scene, Surface},
};

/// Where the front of a house is, and its back.
pub const FRONT: f32 = 1.7;
pub const BACK: f32 = -6.4;

/// How far a house is seen to the left of its edge, above its roof, to the right and below.
pub const HOUSES_SHOT: [f32; 4] = [0.5, 4.4, 1.3, 8.0];

const fn rgb(r: f32, g: f32, b: f32) -> Vec3 {
    Vec3::new(r, g, b)
}

/// Dirt that runs down, and is more in some places.
fn dirt(at: Vec3, seed: f32) -> f32 {
    let runs = rough(Vec3::new(at.x * 2.6 + seed, at.y * 0.22, at.z * 2.6), 3);
    let spots = rough(at * 0.7 + Vec3::ONE * seed, 4);

    0.72 + 0.42 * runs * spots * 2.0
}

fn brick(color: Vec3, seed: f32) -> impl Fn(Vec3, Vec3) -> Surface + Sync {
    move |at, normal| {
        if normal.y > 0.5 {
            return Surface::matte(color * 0.8);
        }
        let along = if normal.x.abs() > 0.5 { at.z } else { at.x };
        let row = (at.y / 0.085).floor();
        let shift = along / 0.27 + if row as i32 % 2 == 0 { 0.5 } else { 0.0 };
        let (in_row, in_brick) = ((at.y / 0.085).rem_euclid(1.0), shift.rem_euclid(1.0));
        let is_mortar = in_row < 0.13 || in_brick < 0.045;
        let one = hash(shift.floor() as i32, row as i32, seed as i32);
        let base = if is_mortar { color.lerp(Vec3::ONE * 0.42, 0.55) } else { color * (0.72 + 0.5 * one) };

        Surface::matte(base * dirt(at, seed))
    }
}

fn plaster(color: Vec3, seed: f32) -> impl Fn(Vec3, Vec3) -> Surface + Sync {
    move |at, _| {
        // Where it came off there is brick.
        let off = rough(Vec3::new(at.x * 0.45 + seed, at.y * 0.45, at.z * 0.45), 5);
        let is_off = off > 0.655;
        let base = if is_off { rgb(0.34, 0.17, 0.13) } else { color * (0.93 + 0.14 * noise(at * 9.0)) };
        let edge = if (0.642..0.655).contains(&off) { 0.7 } else { 1.0 };

        Surface::matte(base * dirt(at, seed) * edge)
    }
}

fn ashlar(color: Vec3, seed: f32) -> impl Fn(Vec3, Vec3) -> Surface + Sync {
    move |at, normal| {
        let along = if normal.x.abs() > 0.5 { at.z } else { at.x };
        let joint = (along / 1.3 + seed).rem_euclid(1.0) < 0.012;
        let worn = 0.80 + 0.36 * rough(at * 1.9 + Vec3::ONE * seed, 5);

        Surface::matte(color * worn * dirt(at, seed) * if joint { 0.45 } else { 1.0 })
    }
}

/// The top of a house: old tar with seams, and here and there a puddle.
fn roofing(color: Vec3, seed: f32) -> impl Fn(Vec3, Vec3) -> Surface + Sync {
    move |at, _| {
        let wear = rough(Vec3::new(at.x * 0.6 + seed, 0.0, at.z * 0.9), 5);
        let seam = (at.x / 2.1 + seed).rem_euclid(1.0) < 0.018 || (at.z / 2.7).rem_euclid(1.0) < 0.014;
        let grit = 0.86 + 0.28 * noise(at * 23.0);
        let base = color * (0.62 + 0.7 * wear) * grit * if seam { 0.55 } else { 1.0 };
        let wet = step(0.635, 0.665, rough(Vec3::new(at.x * 0.42 + seed * 3.0, 4.0, at.z * 0.8), 4));

        Surface { color: base * (1.0 - 0.45 * wet), light: Vec3::ZERO, shine: 0.42 * wet, rough: 0.05 }
    }
}

fn metal(color: Vec3, seed: f32) -> impl Fn(Vec3, Vec3) -> Surface + Sync {
    move |at, _| {
        let rust = step(0.56, 0.72, rough(at * 1.7 + Vec3::ONE * seed, 5));
        let base = color.lerp(rgb(0.36, 0.16, 0.08), rust * 0.8) * dirt(at, seed);

        Surface { color: base, light: Vec3::ZERO, shine: 0.22 * (1.0 - rust), rough: 0.5 }
    }
}

fn wood(color: Vec3, seed: f32) -> impl Fn(Vec3, Vec3) -> Surface + Sync {
    move |at, normal| {
        let (along, across) = if normal.z.abs() > 0.5 { (at.x, at.y) } else { (at.z, at.y) };
        let board = (across / 0.13).floor();
        let grain = noise(Vec3::new(along * 3.0, across * 42.0, board * 9.0 + seed));
        let gap = (across / 0.13).rem_euclid(1.0) < 0.07;
        let base = color * (0.66 + 0.5 * grain) * (0.8 + 0.4 * hash(board as i32, seed as i32, 5));

        Surface::matte(if gap { base * 0.25 } else { base })
    }
}

/// A window by its lower left corner: dark with the sky in it, or somebody is at home.
struct Window {
    low: Vec3,
    wide: f32,
    high: f32,
    warmth: f32,
    seed: i32,
}

impl Window {
    fn look(&self, along: f32, up: f32) -> Surface {
        let (u, v) = ((along / self.wide).clamp(0.0, 1.0), (up / self.high).clamp(0.0, 1.0));
        let bar = (u - 0.5).abs() < 0.03 || (v - 0.68).abs() < 0.018;
        if bar {
            return Surface::matte(rgb(0.30, 0.26, 0.27));
        }
        if self.warmth <= 0.0 {
            return Surface { color: rgb(0.035, 0.04, 0.07), light: Vec3::ZERO, shine: 0.34, rough: 0.05 };
        }
        // A lamp somewhere in the room, curtains, and what stands before it.
        let lamp = 0.3 + 0.4 * hash(self.seed, 1, 0);
        let near = 1.0 - ((u - lamp).powi(2) * 2.4 + (v - 0.72).powi(2) * 1.5).min(0.85);
        let open = 0.16 + 0.24 * hash(self.seed, 2, 0);
        let is_curtain = u < open || u > 1.0 - open * hash(self.seed, 3, 0) * 1.6;
        let folds = 0.62 + 0.25 * (u * 58.0).sin();
        let shelf = v < 0.16 + 0.2 * hash(self.seed, (u * 7.0) as i32, 4);
        let by = near * if is_curtain { folds * 0.72 } else if shelf { 0.24 } else { 1.0 };
        let color = rgb(1.55, 0.62, 0.15).lerp(rgb(1.45, 0.80, 0.32), hash(self.seed, 5, 0));

        Surface { color: rgb(0.1, 0.07, 0.05), light: color * (by * self.warmth), shine: 0.1, rough: 0.05 }
    }
}

struct Wall<'a> {
    scene: &'a mut Scene,
    dice: Dice,
    seed: i32,
}

impl Wall<'_> {
    /// A window in the front, or in the side that the sun is on.
    fn window(&mut self, at: [f32; 3], wide: f32, high: f32, is_side: bool, lit: f32, frame: usize) {
        self.seed += 1;
        let warmth = if self.dice.roll() < lit { self.dice.between(0.55, 1.15) } else { 0.0 };
        let [x, y, z] = at;
        let window = Window { low: Vec3::new(x, y, z), wide, high, warmth, seed: self.seed };
        let glass = self.scene.paint(move |at, _| {
            let along = if is_side { window.low.z - at.z } else { at.x - window.low.x };

            window.look(along, at.y - window.low.y)
        });
        const EDGE: f32 = 0.09;
        if is_side {
            self.scene.block([x - 0.05, y, z], [0.06, high, wide], glass);
            self.scene.block([x, y - 0.14, z + 0.1], [0.14, 0.12, wide + 0.2], frame);
            self.scene.block([x, y + high, z + 0.06], [0.09, 0.12, wide + 0.12], frame);
        } else {
            self.scene.block([x, y, z + 0.01], [wide, high, 0.06], glass);
            self.scene.block([x - EDGE, y - 0.14, z + 0.17], [wide + 2.0 * EDGE, 0.12, 0.17], frame);
            self.scene.block([x - EDGE, y + high, z + 0.09], [wide + 2.0 * EDGE, 0.13, 0.09], frame);
            self.scene.block([x - EDGE, y, z + 0.05], [EDGE, high, 0.05], frame);
            self.scene.block([x + wide, y, z + 0.05], [EDGE, high, 0.05], frame);
        }
    }

    /// Rows of them, down from below the roof.
    fn windows(&mut self, wide: f32, every: f32, size: [f32; 2], lit: f32, frame: usize) {
        let count = ((wide - 1.2) / every).floor();
        let start = (wide - (count - 1.0) * every - size[0]) * 0.5;
        for row in 0..4 {
            let y = -0.95 - size[1] - row as f32 * 3.1;
            for column in 0..count as usize {
                if self.dice.roll() < 0.06 {
                    continue;
                }
                self.window([start + column as f32 * every, y, FRONT], size[0], size[1], false, lit, frame);
            }
            for column in 0..3 {
                self.window([wide, y, FRONT - 0.9 - column as f32 * 2.6], size[0], size[1], true, lit * 0.6, frame);
            }
        }
    }

    fn balcony(&mut self, x: f32, y: f32, wide: f32, slab: usize, iron: usize) {
        self.scene.block([x, y - 0.14, FRONT + 0.85], [wide, 0.14, 0.85], slab);
        self.scene.block([x, y + 0.92, FRONT + 0.84], [wide, 0.045, 0.045], iron);
        let bars = (wide / 0.14) as usize;
        for bar in 0..=bars {
            self.scene.block([x + bar as f32 * (wide - 0.025) / bars as f32, y, FRONT + 0.83], [0.022, 0.94, 0.022], iron);
        }
    }

    fn pipe(&mut self, x: f32, from: f32, to: f32, paint: usize) {
        self.scene.add(Form::Barrel(Vec3::new(x, from, FRONT + 0.1), 1, 0.06, to - from), paint);
        for nth in 0..4 {
            self.scene.block([x - 0.09, from + 0.8 + nth as f32 * 2.0, FRONT + 0.18], [0.18, 0.06, 0.18], paint);
        }
    }

    fn tank(&mut self, x: f32, z: f32, size: f32, side: usize, iron: usize) {
        let (radius, high) = (0.95 * size, 1.7 * size);
        for (dx, dz) in [(-0.6, -0.6), (0.6, -0.6), (-0.6, 0.6), (0.6, 0.6)] {
            self.scene.block([x + dx * radius - 0.04, 0.0, z + dz * radius + 0.04], [0.08, 0.95 * size, 0.08], iron);
        }
        let from = Vec3::new(x, 0.95 * size, z);
        self.scene.add(Form::Barrel(from, 1, radius, high), side);
        for ring in 0..4 {
            let up = Vec3::new(0.0, (0.1 + ring as f32 * 0.29) * high, 0.0);
            self.scene.add(Form::Barrel(from + up, 1, radius + 0.025, 0.05), iron);
        }
        for ring in 0..40 {
            let t = ring as f32 / 40.0;
            self.scene.add(Form::Barrel(from + Vec3::new(0.0, high + t * 0.55 * size, 0.0), 1, (radius + 0.09) * (1.0 - t), 0.016 * size), iron);
        }
    }

    /// A box that hums, with slats and two fans.
    fn cooler(&mut self, x: f32, z: f32, size: f32, zinc: usize, iron: usize) {
        let grille = self.scene.paint(move |at: Vec3, normal: Vec3| {
            let shade = if normal.y > 0.5 { 0.9 } else if (at.y / (0.062 * size)).rem_euclid(1.0) < 0.45 { 0.16 } else { 0.8 };
            let rust = step(0.6, 0.75, rough(at * 2.3, 4));

            Surface { color: rgb(0.50, 0.53, 0.56).lerp(rgb(0.36, 0.17, 0.09), rust * 0.7) * shade, light: Vec3::ZERO, shine: 0.14, rough: 0.5 }
        });
        let mut block = |from: [f32; 3], by: [f32; 3], paint| {
            self.scene.block([x + from[0] * size, from[1] * size, z + from[2] * size], by.map(|by| by * size), paint);
        };
        block([-0.72, 0.1, 0.55], [1.44, 0.78, 1.1], zinc);
        block([-0.66, 0.18, 0.57], [0.62, 0.62, 0.05], grille);
        block([0.06, 0.18, 0.57], [0.60, 0.62, 0.05], grille);
        block([0.71, 0.18, 0.48], [0.03, 0.62, 0.96], grille);
        block([-0.75, 0.87, 0.58], [1.5, 0.05, 1.16], zinc);
        for foot in [-0.66, 0.54] {
            block([foot, 0.0, 0.5], [0.12, 0.12, 1.0], iron);
        }
        for fan in [-0.36, 0.36] {
            let at = |up: f32| Vec3::new(x + fan * size, up * size, z);
            self.scene.add(Form::Barrel(at(0.91), 1, 0.29 * size, 0.05 * size), iron);
            self.scene.add(Form::Barrel(at(0.95), 1, 0.08 * size, 0.02 * size), zinc);
        }
    }

    /// A box of earth, and what grows in it.
    fn planter(&mut self, x: f32, z: f32, wide: f32, tall: f32, stone: usize) {
        let deep = |at: Vec3| 0.09 + 0.90 * noise(at * 9.0).powi(2);
        let green = self.scene.paint(move |at: Vec3, _: Vec3| {
            let leaf = noise(at * 17.0);

            // Some of them are nearly black, as those deep in a bush are.
            Surface::matte(rgb(0.12, 0.20, 0.10).lerp(rgb(0.34, 0.36, 0.13), leaf) * ((0.45 + 0.9 * noise(at * 31.0)) * deep(at)))
        });
        let bloom = self.scene.paint(move |at: Vec3, _: Vec3| Surface::matte(rgb(0.78, 0.16, 0.22).lerp(rgb(0.86, 0.42, 0.20), noise(at * 5.0)) * deep(at)));
        self.scene.block([x, 0.0, z + 0.3], [wide, 0.42, 0.6], stone);
        self.scene.block([x - 0.04, 0.38, z + 0.34], [wide + 0.08, 0.07, 0.68], stone);
        for _ in 0..(wide * 150.0) as usize {
            let (along, up) = (self.dice.roll(), self.dice.roll());
            // Bushes side by side, each round.
            let bush = (along * wide / 0.62).fract() * 2.0 - 1.0;
            let high = tall * (0.62 + 0.38 * hash((along * wide / 0.62) as i32, self.seed, 1)) * (1.0 - bush * bush * 0.7);
            let deep = self.dice.between(-0.34, 0.34) * (1.0 - 0.4 * up);
            let at = Vec3::new(x + along * wide, 0.42 + up * high, z + deep);
            let is_bloom = self.dice.roll() < 0.05;
            self.scene.add(Form::Ball(at, if is_bloom { 0.05 } else { self.dice.between(0.045, 0.10) }), if is_bloom { bloom } else { green });
        }
    }

    /// Where the stairs come up.
    fn hut(&mut self, x: f32, z: f32, wall: usize, stone: usize, door: Vec3) {
        self.scene.block([x, 0.0, z], [2.9, 2.35, 2.2], wall);
        self.scene.block([x - 0.15, 2.35, z + 0.15], [3.2, 0.15, 2.5], stone);
        let wood = self.scene.paint(wood(door, 12.0));
        self.scene.block([x + 0.45, 0.0, z + 0.03], [0.95, 1.9, 0.05], wood);
        self.scene.block([x + 0.38, 1.9, z + 0.08], [1.09, 0.1, 0.1], stone);
        self.window([x + 1.85, 0.95, z], 0.65, 0.75, false, 1.0, stone);
    }

    fn mast(&mut self, x: f32, z: f32, high: f32, iron: usize) {
        self.scene.block([x, 0.0, z], [0.05, high, 0.05], iron);
        for (nth, wide) in [0.9, 0.7, 1.1, 0.5].into_iter().enumerate() {
            let y = high - 0.18 - nth as f32 * 0.26;
            self.scene.block([x - wide * 0.5, y, z], [wide, 0.025, 0.025], iron);
        }
    }

    fn dome(&mut self, x: f32, y: f32, z: f32, radius: f32, skin: usize, tip: usize) {
        self.scene.add(Form::Barrel(Vec3::new(x, y, z), 1, radius * 1.04, radius * 0.4), skin);
        self.scene.add(Form::Ball(Vec3::new(x, y + radius * 0.4, z), radius), skin);
        self.scene.add(Form::Barrel(Vec3::new(x, y + radius * 1.38, z), 1, radius * 0.05, radius * 0.55), tip);
        self.scene.add(Form::Ball(Vec3::new(x, y + radius * 1.65, z), radius * 0.1), tip);
    }
}

pub fn house(house: House) -> Scene {
    let mut scene = Scene::default();
    let wide = house.width();
    let seed = house as i32 * 100;
    let of = |scene: &mut Scene| match house {
        House::Loft => scene.paint(brick(rgb(0.42, 0.17, 0.12), 3.0)),
        House::Brick => scene.paint(brick(rgb(0.50, 0.30, 0.21), 8.0)),
        House::Terrace => scene.paint(plaster(rgb(0.62, 0.45, 0.33), 21.0)),
        House::Tower => scene.paint(plaster(rgb(0.36, 0.42, 0.50), 34.0)),
        House::Works => scene.paint(brick(rgb(0.34, 0.20, 0.19), 45.0)),
    };
    let wall = of(&mut scene);
    let stone = scene.paint(ashlar(rgb(0.56, 0.47, 0.42), 5.0));
    let tar = scene.paint(roofing(rgb(0.27, 0.23, 0.26), seed as f32 * 0.37));
    let iron = scene.paint(metal(rgb(0.16, 0.15, 0.18), 2.0));
    let zinc = scene.paint(metal(rgb(0.42, 0.44, 0.48), 9.0));
    let boards = scene.paint(wood(rgb(0.42, 0.25, 0.15), 4.0));
    let deep = FRONT - BACK;
    scene.block([0.0, -16.0, FRONT], [wide, 15.97, deep], wall);
    scene.block([0.0, -0.03, FRONT], [wide, 0.03, deep], tar);
    // An edge all around that is just seen, and a ledge below it.
    scene.block([-0.12, -0.42, FRONT + 0.16], [wide + 0.24, 0.30, deep + 0.28], stone);
    scene.block([-0.05, -0.56, FRONT + 0.08], [wide + 0.10, 0.14, deep + 0.14], stone);
    scene.block([0.0, -0.13, FRONT + 0.10], [wide, 0.16, 0.24], stone);
    scene.block([wide - 0.2, -0.13, FRONT + 0.10], [0.26, 0.15, deep], stone);
    scene.block([0.0, 0.0, BACK + 0.25], [wide, 0.42, 0.25], stone);

    let mut wall = Wall { scene: &mut scene, dice: Dice(seed as u64 * 7919 + 77), seed };
    match house {
        House::Loft => {
            wall.windows(wide, 2.55, [1.75, 1.75], 0.42, iron);
            wall.pipe(0.5, -14.0, -0.5, zinc);
            wall.tank(3.4, -4.6, 1.0, boards, iron);
            wall.mast(15.6, -5.0, 3.1, iron);
            let bricks = wall.scene.paint(brick(rgb(0.40, 0.22, 0.17), 29.0));
            wall.hut(8.6, -3.9, bricks, stone, rgb(0.17, 0.27, 0.29));
            wall.planter(5.5, -5.4, 2.3, 0.75, stone);
            wall.scene.add(Form::Barrel(Vec3::new(12.9, 0.0, -4.8), 1, 0.2, 1.7), zinc);
            wall.scene.add(Form::Barrel(Vec3::new(12.9, 1.7, -4.8), 1, 0.32, 0.22), zinc);
        }
        House::Brick => {
            wall.windows(wide, 2.2, [1.05, 1.6], 0.5, stone);
            wall.pipe(wide - 0.6, -14.0, -0.5, zinc);
            let hut = wall.scene.paint(brick(rgb(0.42, 0.25, 0.18), 61.0));
            wall.scene.block([8.6, 0.0, -3.6], [3.6, 2.5, 2.5], hut);
            wall.scene.block([8.4, 2.5, -3.4], [4.0, 0.16, 2.8], stone);
            let door = wall.scene.paint(wood(rgb(0.20, 0.30, 0.31), 12.0));
            wall.scene.block([9.4, 0.0, -3.57], [0.95, 1.95, 0.05], door);
            wall.window([11.0, 1.0, -3.6], 0.75, 0.75, false, 1.0, stone);
            wall.mast(1.7, -4.4, 2.7, iron);
        }
        House::Terrace => {
            wall.windows(wide, 2.45, [1.15, 1.75], 0.55, stone);
            for (x, y) in [(3.0, -2.72), (10.4, -2.72), (6.7, -5.82), (15.2, -5.82)] {
                wall.balcony(x, y, 2.1, stone, iron);
            }
            wall.dome(16.2, 0.0, -4.4, 1.5, stone, zinc);
            wall.planter(1.0, -4.6, 3.4, 0.85, stone);
            wall.planter(6.0, -5.6, 6.2, 0.7, stone);
            for post in 0..4 {
                wall.scene.block([5.6 + post as f32 * 2.3, 0.0, -4.3], [0.1, 2.35, 0.1], boards);
                wall.scene.block([5.6 + post as f32 * 2.3, 0.0, -6.0], [0.1, 2.35, 0.1], boards);
            }
            for beam in 0..16 {
                wall.scene.block([5.45 + beam as f32 * 0.475, 2.42, -4.0], [0.06, 0.1, 2.35], boards);
            }
            wall.scene.block([5.4, 2.33, -4.26], [7.4, 0.1, 0.1], boards);
        }
        House::Tower => {
            wall.windows(wide, 1.85, [1.2, 2.1], 0.48, zinc);
            wall.tank(8.2, -4.7, 0.85, zinc, iron);
            wall.mast(2.0, -4.9, 3.3, iron);
            wall.cooler(4.0, -4.6, 1.45, zinc, iron);
            wall.planter(6.0, -5.8, 1.2, 0.6, stone);
        }
        House::Works => {
            wall.windows(wide, 3.05, [2.2, 1.45], 0.46, iron);
            wall.pipe(9.4, -14.0, -0.5, zinc);
            for shed in 0..3 {
                // Glass that is tilted to the north, as on old works.
                let x = 2.0 + shed as f32 * 4.2;
                let panes = wall.scene.paint(move |at: Vec3, normal: Vec3| {
                    if normal.z > 0.5 || normal.x > 0.5 {
                        return Surface::matte(rgb(0.40, 0.22, 0.17) * (0.7 + 0.5 * noise(at * 6.0)));
                    }
                    if ((at.x - x) / 0.55).rem_euclid(1.0) < 0.08 || (at.z / 0.8).rem_euclid(1.0) < 0.06 {
                        return Surface::matte(rgb(0.14, 0.13, 0.15));
                    }

                    Surface { color: rgb(0.08, 0.07, 0.07), light: rgb(0.55, 0.24, 0.07) * (0.4 + 0.8 * noise(at * 1.1)), shine: 0.30, rough: 0.05 }
                });
                let up = Vec3::new(-1.45, 3.3, 0.0).unit();
                let low = Vec3::new(x, 0.0, -6.2);
                wall.scene.add(Form::Cut(low, Vec3::new(x + 3.3, 1.9, -3.7), up, up.dot(Vec3::new(x, 0.45, 0.0))), panes);
            }
            let chimney = wall.scene.paint(brick(rgb(0.45, 0.20, 0.14), 71.0));
            wall.scene.add(Form::Barrel(Vec3::new(16.4, 0.0, -5.2), 1, 0.62, 3.3), chimney);
            wall.scene.add(Form::Barrel(Vec3::new(16.4, 2.9, -5.2), 1, 0.71, 0.18), stone);
        }
    }
    scene.build();

    scene
}

/// What stands in the way, about x = 0. How far it is seen to the left, right, up and down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Prop {
    Cooler,
    Chimney,
    Skylight,
    Pipe,
    Hut,
    Tank,
    Mast,
    Beacon,
}

impl Prop {
    /// How far it is seen to the left, up, to the right and down, with its shadow.
    pub const fn shot(self) -> [f32; 4] {
        match self {
            Self::Cooler => [2.6, 1.5, 1.4, 0.5],
            Self::Chimney => [2.6, 1.9, 1.1, 0.5],
            Self::Skylight => [2.6, 1.2, 1.9, 0.5],
            Self::Pipe => [4.2, 3.7, 2.2, 0.5],
            Self::Hut => [4.0, 3.9, 2.9, 0.5],
            Self::Tank => [4.0, 5.2, 2.6, 0.5],
            Self::Mast => [2.6, 4.9, 1.8, 0.5],
            Self::Beacon => [4.4, 4.4, 2.6, 0.5],
        }
    }
}

pub const PROPS: [Prop; 8] = [Prop::Cooler, Prop::Chimney, Prop::Skylight, Prop::Pipe, Prop::Hut, Prop::Tank, Prop::Mast, Prop::Beacon];

pub fn prop(prop: Prop) -> Scene {
    let mut scene = Scene::default();
    let iron = scene.paint(metal(rgb(0.17, 0.16, 0.19), 2.0));
    let zinc = scene.paint(metal(rgb(0.50, 0.52, 0.56), 9.0));
    let stone = scene.paint(ashlar(rgb(0.54, 0.46, 0.42), 5.0));
    let mut wall = Wall { scene: &mut scene, dice: Dice(991), seed: 700 };
    match prop {
        Prop::Cooler => wall.cooler(0.0, 0.0, 1.0, zinc, iron),
        Prop::Chimney => {
            let bricks = wall.scene.paint(brick(rgb(0.47, 0.20, 0.13), 17.0));
            let clay = wall.scene.paint(plaster(rgb(0.52, 0.24, 0.15), 13.0));
            wall.scene.block([-0.36, 0.0, 0.42], [0.72, 1.0, 0.84], bricks);
            wall.scene.block([-0.43, 0.92, 0.49], [0.86, 0.13, 0.98], stone);
            for z in [-0.22, 0.2] {
                wall.scene.add(Form::Barrel(Vec3::new(0.0, 1.05, z), 1, 0.14, 0.2), clay);
                wall.scene.add(Form::Barrel(Vec3::new(0.0, 1.17, z), 1, 0.17, 0.05), clay);
            }
        }
        Prop::Skylight => {
            const STAIRS: usize = 120;
            let glass = wall.scene.paint(|at: Vec3, _: Vec3| {
                let bar = (at.x / 0.42 + 0.5).rem_euclid(1.0) < 0.09 || (at.y - 0.36).abs() < 0.012;
                if bar {
                    return Surface::matte(rgb(0.10, 0.10, 0.12));
                }
                // Somebody's lamp is below, and the sky is above.
                let near = (-(at.x + 0.3).powi(2) * 1.4).exp();
                let glow = 0.14 + 0.72 * near * (1.15 - at.y);

                Surface { color: rgb(0.06, 0.06, 0.07), light: rgb(1.5, 0.62, 0.16) * glow, shine: 0.38, rough: 0.04 }
            });
            wall.scene.block([-1.2, 0.0, 0.75], [2.4, 0.18, 1.5], stone);
            for stair in 0..STAIRS {
                let t = stair as f32 / STAIRS as f32;
                let (half, deep) = (1.12 - 0.42 * t, 0.68 - 0.36 * t);
                wall.scene.block([-half, 0.18 + 0.38 * t, deep], [2.0 * half, 0.38 / STAIRS as f32 + 0.002, 2.0 * deep], glass);
            }
            wall.scene.block([-0.74, 0.56, 0.35], [1.48, 0.06, 0.70], iron);
        }
        Prop::Pipe => {
            let duct = wall.scene.paint(|at: Vec3, normal: Vec3| {
                let seam = (at.z / 0.9).rem_euclid(1.0) < 0.05;
                let rust = step(0.55, 0.7, rough(at * 1.4 + Vec3::ONE * 3.0, 5));
                let cross = if normal.z > 0.5 { 0.8 } else { 1.0 };

                Surface { color: rgb(0.50, 0.51, 0.55).lerp(rgb(0.38, 0.17, 0.09), rust * 0.75) * if seam { 0.5 } else { cross }, light: Vec3::ZERO, shine: 0.2, rough: 0.45 }
            });
            wall.scene.block([-0.82, 1.3, 1.25], [1.64, 1.2, 6.6], duct);
            wall.scene.block([-0.87, 1.25, 1.33], [1.74, 1.3, 0.1], zinc);
            for bar in 0..7 {
                wall.scene.block([-0.68, 1.42 + bar as f32 * 0.145, 1.37], [1.36, 0.07, 0.06], iron);
            }
            for (x, z) in [(-0.8, 1.1), (0.72, 1.1), (-0.8, -4.9), (0.72, -4.9)] {
                wall.scene.block([x, 0.0, z], [0.08, 1.3, 0.08], iron);
            }
            wall.scene.block([-0.8, 1.2, 1.1], [1.6, 0.07, 0.08], iron);
        }
        Prop::Hut => {
            let boards = wall.scene.paint(plaster(rgb(0.50, 0.40, 0.36), 51.0));
            let door = wall.scene.paint(wood(rgb(0.36, 0.16, 0.12), 31.0));
            wall.scene.block([-1.5, 0.0, -1.7], [3.0, 2.6, 2.3], boards);
            wall.scene.block([-1.66, 2.6, -1.5], [3.32, 0.17, 2.7], stone);
            wall.scene.block([-0.95, 0.0, -1.67], [0.95, 2.0, 0.05], door);
            wall.window([0.45, 1.05, -1.7], 0.7, 0.8, false, 1.0, stone);
            wall.scene.block([-1.1, 2.12, -1.35], [1.25, 0.06, 0.4], zinc);
        }
        Prop::Tank => {
            let boards = wall.scene.paint(wood(rgb(0.40, 0.22, 0.13), 14.0));
            wall.tank(0.0, -2.9, 1.18, boards, iron);
        }
        Prop::Mast => {
            wall.mast(0.0, -1.6, 4.2, iron);
            let dish = wall.scene.paint(plaster(rgb(0.62, 0.60, 0.62), 6.0));
            wall.scene.add(Form::Barrel(Vec3::new(0.0, 1.5, -1.52), 2, 0.46, 0.06), dish);
        }
        Prop::Beacon => {
            // A bowl for a fire, on a pillar, on steps. It stands behind where it is run.
            const BACK: f32 = -2.6;

            let coal = wall.scene.paint(|at: Vec3, _: Vec3| Surface::matte(rgb(0.07, 0.06, 0.06) * (0.5 + noise(at * 14.0))));
            for (nth, half) in [1.55_f32, 1.20, 0.86].into_iter().enumerate() {
                wall.scene.block([-half, nth as f32 * 0.24, BACK + half], [2.0 * half, 0.24, 2.0 * half], stone);
            }
            wall.scene.add(Form::Barrel(Vec3::new(0.0, 0.72, BACK), 1, 0.46, 0.16), stone);
            wall.scene.add(Form::Barrel(Vec3::new(0.0, 0.88, BACK), 1, 0.33, 1.34), stone);
            wall.scene.add(Form::Barrel(Vec3::new(0.0, 2.18, BACK), 1, 0.45, 0.14), stone);
            for ring in 0..34 {
                let t = ring as f32 / 33.0;
                wall.scene.add(Form::Barrel(Vec3::new(0.0, 2.32 + 0.62 * t, BACK), 1, 0.34 + 0.72 * t.sqrt(), 0.022), iron);
            }
            wall.scene.add(Form::Barrel(Vec3::new(0.0, 2.94, BACK), 1, 1.12, 0.09), iron);
            wall.scene.add(Form::Barrel(Vec3::new(0.0, 3.03, BACK), 1, 1.0, 0.02), coal);
            for nth in 0..9 {
                let turn = nth as f32 * 2.4;
                wall.scene.add(Form::Ball(Vec3::new(0.62 * turn.cos(), 3.05, BACK + 0.62 * turn.sin()), 0.2), coal);
            }
        }
    }
    scene.build();

    scene
}

/// What goes by right before the eye, and is seen as a shape only.
pub fn bush() -> Scene {
    let mut scene = Scene::default();
    let stone = scene.paint(ashlar(rgb(0.30, 0.24, 0.25), 5.0));
    let mut wall = Wall { scene: &mut scene, dice: Dice(4711), seed: 900 };
    wall.planter(-2.0, 0.0, 4.2, 1.25, stone);
    scene.build();

    scene
}

/// How far back a row of houses is, and how it is made.
pub struct Row {
    pub name: &'static str,
    /// How wide it is until it begins anew, in metres.
    pub wide: f32,
    pub low: f32,
    pub high: f32,
    pub seed: u64,
}

pub fn rows() -> [Row; 3] {
    let mut seed = 5;

    ROWS.map(|(name, wide, [low, high])| {
        seed += 18;

        Row { name, wide, low, high, seed }
    })
}

impl Row {
    /// Houses side by side up to their full width. Its foot is at y = 0.
    pub fn scene(&self) -> Scene {
        let mut scene = Scene::default();
        let walls = [
            scene.paint(self.facade(rgb(0.58, 0.42, 0.33), 1)),
            scene.paint(self.facade(rgb(0.44, 0.24, 0.19), 2)),
            scene.paint(self.facade(rgb(0.52, 0.47, 0.46), 3)),
            scene.paint(self.facade(rgb(0.33, 0.33, 0.42), 4)),
        ];
        let stone = scene.paint(|at: Vec3, _: Vec3| Surface::matte(rgb(0.56, 0.47, 0.43) * (0.8 + 0.3 * noise(at * 0.8))));
        let copper = scene.paint(|at: Vec3, _: Vec3| Surface { color: rgb(0.24, 0.42, 0.40) * (0.75 + 0.4 * noise(at * 1.3)), light: Vec3::ZERO, shine: 0.1, rough: 0.5 });
        let iron = scene.paint(|_: Vec3, _: Vec3| Surface::matte(rgb(0.15, 0.13, 0.16)));
        let unit = self.wide / 64.0;
        for lane in 0..3 {
            let mut dice = Dice(self.seed * 31 + lane * 977);
            let z = -(lane as f32) * 11.0 * unit;
            let mut x = 0.0;
            while x < self.wide - 2.0 * unit {
                let wide = (dice.between(5.0, 11.5) * unit).min(self.wide - x);
                let grand = dice.roll();
                let high = self.low + (self.high - self.low) * grand.powf(2.2) * (0.62 + 0.24 * lane as f32) + lane as f32 * 1.4 * unit;
                let paint = walls[(dice.roll() * 4.0) as usize % 4];
                let kind = dice.roll();
                let deep = 8.0 * unit;
                let gap = if dice.roll() < 0.3 { 0.8 * unit } else { 0.0 };
                let own = wide - gap;
                let extra = [dice.roll(), dice.roll(), dice.roll()];
                for round in [-1.0, 0.0, 1.0] {
                    let at = x + round * self.wide;
                    let mut wall = Wall { scene: &mut scene, dice: Dice(1), seed: 0 };
                    wall.scene.block([at, -8.0, z], [own, high + 8.0, deep], paint);
                    wall.scene.block([at - 0.12 * unit, high, z + 0.15 * unit], [own + 0.24 * unit, 0.3 * unit, deep + 0.3 * unit], stone);
                    let middle = at + own * 0.5;
                    if kind < 0.24 {
                        let radius = own * 0.30;
                        wall.dome(middle, high + 0.3 * unit, z - deep * 0.5, radius, if extra[0] < 0.6 { copper } else { stone }, iron);
                    } else if kind < 0.40 {
                        // A slender tower with a gallery.
                        let radius = 0.95 * unit;
                        let tall = high + (3.6 + 3.8 * extra[0]) * unit;
                        let foot = Vec3::new(middle, high, z - deep * 0.4);
                        wall.scene.add(Form::Barrel(foot, 1, radius, tall - high), stone);
                        let top = foot + Vec3::new(0.0, tall - high, 0.0);
                        wall.scene.add(Form::Barrel(top, 1, radius * 1.45, 0.35 * unit), stone);
                        wall.scene.add(Form::Barrel(top, 1, radius * 0.72, 2.0 * unit), stone);
                        for ring in 0..36 {
                            let t = ring as f32 / 36.0;
                            wall.scene.add(Form::Barrel(top + Vec3::new(0.0, (2.0 + 1.9 * t) * unit, 0.0), 1, radius * 0.95 * (1.0 - t), 0.06 * unit), copper);
                        }
                    } else if kind < 0.62 {
                        for nth in 0..(1 + (extra[1] * 2.0) as usize) {
                            wall.scene.add(Form::Barrel(Vec3::new(at, high + 0.1, z - (0.25 + 0.4 * nth as f32) * deep), 0, own * 0.16, own), stone);
                        }
                    } else {
                        let step = own * (0.35 + 0.3 * extra[0]);
                        wall.scene.block([at + (own - step) * extra[1], high, z - deep * 0.3], [step, (1.2 + 2.6 * extra[2]) * unit, deep * 0.5], paint);
                        wall.scene.block([at + own * extra[2], high, z - deep * 0.2], [0.07 * unit, 3.6 * unit, 0.07 * unit], iron);
                        wall.scene.add(Form::Barrel(Vec3::new(at + own * 0.2, high, z - deep * 0.6), 1, 0.65 * unit, 1.9 * unit), iron);
                    }
                }
                x += wide;
            }
        }
        scene.build();

        scene
    }

    /// Windows that are painted on, as they are too small to be built.
    fn facade(&self, color: Vec3, kind: i32) -> impl Fn(Vec3, Vec3) -> Surface + Sync {
        let unit = self.wide / 64.0;
        // Far houses have more of them than they would, but not so many as they should.
        let (across, down) = (1.55 * unit.powf(0.72), 2.5 * unit.powf(0.72));
        let wide = self.wide;

        move |at, normal| {
            let base = color * (0.78 + 0.34 * rough(at * (0.5 / unit) + Vec3::ONE * kind as f32, 4));
            if normal.y.abs() > 0.5 {
                return Surface::matte(base * 0.7);
            }
            let along = if normal.x.abs() > 0.5 { at.z } else { at.x.rem_euclid(wide) };
            let (column, row) = ((along / across).floor(), (at.y / down).floor());
            let (u, v) = ((along / across).rem_euclid(1.0), (at.y / down).rem_euclid(1.0));
            let is_window = (0.27..0.73).contains(&u) && (0.24..0.80).contains(&v);
            if !is_window {
                let sill = (0.22..0.78).contains(&u) && (0.17..0.24).contains(&v);

                return Surface::matte(if sill { base * 1.35 } else { base });
            }
            let seed = hash(column as i32 + kind * 57, row as i32, (at.z / (8.0 * unit)).floor() as i32);
            if seed < 0.30 {
                let warm = rgb(1.70, 0.68, 0.17).lerp(rgb(1.50, 0.86, 0.36), hash(column as i32, row as i32, 9));
                let by = 0.55 + 0.8 * hash(row as i32, column as i32, kind);

                return Surface { color: Vec3::ZERO, light: warm * by, shine: 0.0, rough: 1.0 };
            }

            Surface { color: rgb(0.05, 0.055, 0.09), light: Vec3::ZERO, shine: 0.32, rough: 0.12 }
        }
    }
}

/// One of the crates, by itself.
pub fn crate_front(kind: i32) -> Scene {
    let mut scene = Scene::default();
    let colors = [rgb(0.55, 0.34, 0.19), rgb(0.46, 0.26, 0.15), rgb(0.60, 0.41, 0.25)];
    let boards = scene.paint(wood(colors[kind as usize % 3], 3.0 + kind as f32 * 11.0));
    let frame = scene.paint(wood(colors[kind as usize % 3] * 0.82, 40.0 + kind as f32 * 5.0));
    scene.block([-0.26, -0.26, 0.0], [0.52, 0.52, 0.5], boards);
    for (at, size) in [([-0.26, -0.26], [0.07, 0.52]), ([0.19, -0.26], [0.07, 0.52]), ([-0.26, -0.26], [0.52, 0.07]), ([-0.26, 0.19], [0.52, 0.07])] {
        scene.block([at[0], at[1], 0.025], [size[0], size[1], 0.05], frame);
    }
    if kind != 1 {
        for nth in 0..14 {
            let t = nth as f32 / 13.0 * 0.38 - 0.19;
            let y = if kind == 0 { t } else { -t };
            scene.block([t - 0.035, y - 0.035, 0.018], [0.07, 0.07, 0.04], frame);
        }
    }
    scene.build();

    scene
}
