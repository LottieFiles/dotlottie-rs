//! A fire. Blobs of heat rise and shrink, and each flame is what is hotter than some
//! heat: a contour of all of them together, traced anew each frame.

use std::f32::consts::TAU;

use dotlottie_script::*;

/// What the fire is composed in, and fitted to the stage.
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;
const GROUND: f32 = 520.0;

/// Where the heat is sampled: a grid with its left and top there.
const COLUMNS: usize = 90;
const ROWS: usize = 92;
const CELL: f32 = 6.0;
const LEFT: f32 = (WIDTH - COLUMNS as f32 * CELL) / 2.0;
const TOP: f32 = GROUND + 24.0 - ROWS as f32 * CELL;

const BLOBS: usize = 56;
const EMBERS: usize = 48;
/// No edge comes after this one.
const NONE: u32 = u32::MAX;

struct Blob {
    age: f32,
    life: f32,
    x: f32,
    size: f32,
    sway: f32,
}

impl Blob {
    fn new(random: &mut Random) -> Self {
        let side = random.between(-1.0, 1.0);
        Self {
            age: 0.0,
            life: random.between(0.7, 1.5) * (1.15 - 0.5 * side.abs()),
            x: side * 105.0,
            size: random.between(50.0, 92.0) * (1.1 - 0.45 * side.abs()),
            sway: random.between(0.0, TAU),
        }
    }
}

struct Ember {
    shape: Shape,
    age: f32,
    life: f32,
    from: [f32; 2],
    speed: [f32; 2],
    size: f32,
}

/// What is hotter than `level`, in one shape or a few.
struct Flame {
    level: f32,
    shapes: Vec<Shape>,
}

struct Fire {
    random: Random,
    time: f32,
    blobs: Vec<Blob>,
    embers: Vec<Ember>,
    flames: [Flame; 3],
    glow: Shape,
    /// Kept from frame to frame, so that none of them allocates.
    heat: Vec<f32>,
    next: Vec<u32>,
    starts: Vec<u32>,
    path: Path,
}

/// Where a gradient is at each of its colours, evenly.
fn evenly(gradient: Gradient, colors: &[Rgba]) -> Gradient {
    let last = (colors.len() - 1) as f32;
    let stops = colors.iter().enumerate();
    let stops = stops.map(|(nth, &color)| GradientStop::new(nth as f32 / last, color));
    gradient.set_stops(&stops.collect::<Vec<_>>());
    gradient
}

impl Script for Fire {
    fn init(stage: Size) -> Self {
        let night = Gradient::linear(Point::new(0.0, 0.0), Point::new(0.0, stage.height));
        let back = Shape::new();
        back.rect(0.0, 0.0, stage.width, stage.height, 0.0)
            .fill_gradient(&evenly(night, &[0x0D0B_14FF, 0x2A12_18FF]));
        root().add(&back);

        let world = Group::new();
        let scale = (stage.width / WIDTH).min(stage.height / HEIGHT);
        world.set_scale(scale, scale).set_position(
            (stage.width - WIDTH * scale) / 2.0,
            (stage.height - HEIGHT * scale) / 2.0,
        );
        root().add(&world);

        // Light on the ground and in the air. Both flicker.
        let glow = Shape::new();
        let light = Gradient::radial(Point::new(0.0, 0.0), 1.0, Point::new(0.0, 0.0), 0.0);
        glow.ellipse(0.0, 0.0, 1.0, 1.0)
            .fill_gradient(&evenly(light, &[0xFF6A_1C8C, 0xE03C_0C38, 0xC020_0000]));
        glow.set_position(WIDTH / 2.0, GROUND - 110.0);
        world.add(&glow);

        let haze = Group::new();
        haze.blur(16.0);
        world.add(&haze);

        // The outer flame is drawn twice: once out of focus, as its own light.
        let down = |colors: &[Rgba]| {
            evenly(
                Gradient::linear(Point::new(0.0, 90.0), Point::new(0.0, GROUND)),
                colors,
            )
        };
        let flames = [
            (0.42, &[0xB128_06FF, 0xE84A_0AFF, 0xFF6F_12FF][..], true),
            (1.3, &[0xF07A_10FF, 0xFFA4_20FF, 0xFFC2_38FF][..], false),
            (3.1, &[0xFFD9_60FF, 0xFFF0_A0FF, 0xFFFB_E0FF][..], false),
        ]
        .map(|(level, colors, is_hazy)| {
            let mut shapes = Vec::new();
            if is_hazy {
                let shape = Shape::new();
                shape.fill(0xFF52_0AB0);
                haze.add(&shape);
                shapes.push(shape);
            }
            let shape = Shape::new();
            shape.fill_gradient(&down(colors));
            world.add(&shape);
            shapes.push(shape);
            Flame { level, shapes }
        });

        let sparks = Group::new();
        sparks.set_blend(Blend::Add);
        world.add(&sparks);
        let mut random = Random::new(7);
        let embers = (0..EMBERS)
            .map(|nth| {
                let shape = Shape::new();
                shape.ellipse(0.0, 0.0, 1.0, 1.6).fill(0xFFB0_40FF);
                sparks.add(&shape);
                let life = random.between(0.9, 2.2);
                Ember {
                    shape,
                    // Each starts in its own time.
                    age: life - 2.2 * nth as f32 / EMBERS as f32,
                    life,
                    from: [0.0; 2],
                    speed: [0.0; 2],
                    size: 0.0,
                }
            })
            .collect();

        // As it is after it burnt for a while.
        let blobs = (0..BLOBS)
            .map(|_| {
                let mut blob = Blob::new(&mut random);
                blob.age = blob.life * random.unit();
                blob
            })
            .collect();

        let mut fire = Self {
            random,
            time: 0.0,
            blobs,
            embers,
            flames,
            glow,
            heat: vec![0.0; COLUMNS * ROWS],
            next: vec![NONE; 2 * COLUMNS * ROWS],
            starts: Vec::new(),
            path: Path::new(),
        };
        fire.update(0.0);
        fire
    }

    fn update(&mut self, delta: f32) {
        // After a pause it goes on, and does not catch up.
        let delta = delta.min(0.1);
        self.time += delta;

        for blob in &mut self.blobs {
            blob.age += delta;
            if blob.age >= blob.life {
                *blob = Blob::new(&mut self.random);
            }
        }
        self.warm();
        for nth in 0..self.flames.len() {
            self.trace(self.flames[nth].level);
            for shape in &self.flames[nth].shapes {
                self.path.give_to(shape);
            }
        }

        let flicker = 0.5 + 0.25 * (self.time * 11.0).sin() + 0.25 * (self.time * 7.3).sin();
        self.glow
            .set_scale(330.0 + 30.0 * flicker, 300.0 + 24.0 * flicker)
            .set_opacity(0.8 + 0.2 * flicker);
        self.fly(delta);
    }
}

impl Fire {
    /// Adds up how warm each blob makes each point.
    fn warm(&mut self) {
        self.heat.fill(0.0);
        for blob in &self.blobs {
            let up = blob.age / blob.life;
            // Drawn in to the middle as it rises, and swaying the more the higher it is.
            let sway = (blob.sway + self.time * 3.1 - up * 4.0).sin() * 34.0 * up;
            let x = WIDTH / 2.0 + blob.x * (1.0 - 0.75 * up) + sway;
            let y = GROUND - 26.0 - 400.0 * up * (0.62 + 0.38 * up);
            let radius = blob.size * (1.0 - up * up * 0.85);

            // In cells from here on, and none at the edge, so that each contour is closed.
            let [x, y, radius] = [(x - LEFT) / CELL, (y - TOP) / CELL, radius / CELL];
            let inner = |of: f32, most: usize| (of.max(1.0) as usize).min(most - 1);
            let columns = inner(x - radius, COLUMNS)..inner(x + radius + 1.0, COLUMNS);
            let over = 1.0 / (radius * radius);
            for row in inner(y - radius, ROWS)..inner(y + radius + 1.0, ROWS) {
                let down = row as f32 - y;
                let left = 1.0 - down * down * over;
                let heat = &mut self.heat[row * COLUMNS..][..COLUMNS][columns.clone()];
                for (nth, heat) in heat.iter_mut().enumerate() {
                    let across = (columns.start + nth) as f32 - x;
                    let near = (left - across * across * over).max(0.0);
                    *heat += near * near;
                }
            }
        }
    }

    /// Makes the path round all that is hotter than `level` (marching squares). An edge
    /// between two points is twice the first of them, and one more if it goes down.
    fn trace(&mut self, level: f32) {
        self.starts.clear();
        for row in 0..ROWS - 1 {
            for column in 0..COLUMNS - 1 {
                let at = row * COLUMNS + column;
                // Clockwise, from the top left.
                let corners = [at, at + 1, at + COLUMNS + 1, at + COLUMNS];
                let heats = corners.map(|corner| self.heat[corner]);
                let hot = heats.map(|heat| heat > level);
                if hot == [hot[0]; 4] {
                    continue;
                }
                let edges = [2 * at, 2 * at + 3, 2 * (at + COLUMNS), 2 * at + 1];
                let is_joined = heats.iter().sum::<f32>() > 4.0 * level;
                for nth in 0..4 {
                    // From where it gets cold, going round, to where it gets hot again: at
                    // the next such edge if what is hot is one, and else at the one before.
                    if hot[nth] && !hot[(nth + 1) % 4] {
                        let turns = if is_joined { [1, 2, 3] } else { [3, 2, 1] };
                        let is_end = |edge: usize| !hot[edge] && hot[(edge + 1) % 4];
                        let ends = turns.map(|turn| (nth + turn) % 4);
                        if let Some(end) = ends.into_iter().find(|&edge| is_end(edge)) {
                            self.next[edges[nth]] = edges[end] as u32;
                            self.starts.push(edges[nth] as u32);
                        }
                    }
                }
            }
        }

        self.path.clear();
        for &start in &self.starts {
            let mut edge = std::mem::replace(&mut self.next[start as usize], NONE);
            if edge == NONE {
                continue;
            }
            let [x, y] = crossing(&self.heat, start, level);
            self.path.move_to(x, y);
            while edge != start && edge != NONE {
                let [x, y] = crossing(&self.heat, edge, level);
                self.path.line_to(x, y);
                edge = std::mem::replace(&mut self.next[edge as usize], NONE);
            }
            self.path.close();
        }
    }

    fn fly(&mut self, delta: f32) {
        for ember in &mut self.embers {
            ember.age += delta;
            if ember.age >= ember.life {
                ember.age = 0.0;
                ember.life = self.random.between(0.9, 2.2);
                ember.from = [
                    WIDTH / 2.0 + self.random.between(-70.0, 70.0),
                    GROUND - self.random.between(60.0, 230.0),
                ];
                ember.speed = [
                    self.random.between(-60.0, 60.0),
                    self.random.between(-250.0, -120.0),
                ];
                ember.size = self.random.between(1.2, 3.6);
            }
            let age = ember.age.max(0.0);
            let left = 1.0 - age / ember.life;
            let drift = 14.0 * (age * 5.0 + ember.life * 40.0).sin();
            ember
                .shape
                .set_position(
                    ember.from[0] + ember.speed[0] * age + drift,
                    ember.from[1] + ember.speed[1] * age,
                )
                .set_scale(ember.size * left, ember.size * left)
                .set_opacity(if ember.size > 0.0 { left } else { 0.0 });
        }
    }
}

/// Where along an edge the heat is `level`.
fn crossing(heat: &[f32], edge: u32, level: f32) -> [f32; 2] {
    let (at, is_down) = (edge as usize / 2, edge % 2 == 1);
    let end = if is_down { at + COLUMNS } else { at + 1 };
    let along = (level - heat[at]) / (heat[end] - heat[at]);
    let (x, y) = ((at % COLUMNS) as f32, (at / COLUMNS) as f32);
    let [x, y] = if is_down {
        [x, y + along]
    } else {
        [x + along, y]
    };
    [LEFT + x * CELL, TOP + y * CELL]
}

export!(Fire);
