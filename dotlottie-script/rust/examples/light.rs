//! A lamp that wanders through a hall. All that stands there throws a shadow away from
//! it, which is an outline of its own, drawn anew each frame.

use std::f32::consts::TAU;

use dotlottie_script::*;

/// What the hall is composed in, and fitted to the stage.
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;
/// How far the lamp shines, and how far a shadow goes at least.
const REACH: f32 = 430.0;
const FAR: f32 = 1_400.0;
const TILE: f32 = 50.0;
const WALL: f32 = 26.0;
/// How many corners a round pillar has, for its shadow.
const ROUND: usize = 20;
const MOTHS: usize = 26;

/// A pillar or a crate: its corners, clockwise, and what it is drawn as.
struct Block {
    corners: Vec<[f32; 2]>,
    middle: [f32; 2],
    shape: Shape,
    edge: Shape,
    color: Rgba,
}

struct Moth {
    shape: Shape,
    turn: f32,
    pace: f32,
    far: f32,
    lag: [f32; 2],
}

struct Light {
    time: f32,
    lamp: Group,
    glow: Shape,
    pool: Shape,
    shadows: Shape,
    blocks: Vec<Block>,
    moths: Vec<Moth>,
    path: Path,
}

fn mix(from: Rgba, to: Rgba, share: f32) -> Rgba {
    let [from, to] = [from, to].map(u32::to_be_bytes);
    let mut mixed = [0; 4];
    for nth in 0..4 {
        let [from, to] = [from[nth], to[nth]].map(f32::from);
        mixed[nth] = (from + (to - from) * share.clamp(0.0, 1.0)) as u8;
    }
    Rgba::from_be_bytes(mixed)
}

/// Where the lamp is: it goes round and never quite the same way.
fn lamp_at(time: f32) -> [f32; 2] {
    [
        WIDTH / 2.0 + 300.0 * (time * 0.53).sin() + 25.0 * (time * 1.9).cos(),
        HEIGHT / 2.0 + 205.0 * (time * 0.79 + 0.9).sin() + 18.0 * (time * 2.3).sin(),
    ]
}

impl Script for Light {
    fn init(stage: Size) -> Self {
        let mut random = Random::new(5);
        let back = Shape::new();
        back.rect(0.0, 0.0, stage.width, stage.height, 0.0)
            .fill(0x0709_10FF);
        root().add(&back);

        let world = Group::new();
        let scale = (stage.width / WIDTH).min(stage.height / HEIGHT);
        world.set_scale(scale, scale).set_position(
            (stage.width - WIDTH * scale) / 2.0,
            (stage.height - HEIGHT * scale) / 2.0,
        );
        root().add(&world);
        let hall = Shape::new();
        hall.rect(0.0, 0.0, WIDTH, HEIGHT, 0.0).fill(0xFFFF_FFFF);
        world.set_clip(Some(&hall));

        // The floor as it is with no light, and over it the same lit, as far as the
        // lamp shines: what is lit is masked by a pool of light.
        let dark = Shape::new();
        dark.rect(0.0, 0.0, WIDTH, HEIGHT, 0.0).fill(0x1217_24FF);
        world.add(&dark);
        let lit = Group::new();
        for row in 0..(HEIGHT / TILE) as usize {
            for column in 0..(WIDTH / TILE) as usize {
                let tile = Shape::new();
                let color = mix(0xB98F_62FF, 0xD9B0_7CFF, random.unit());
                tile.rect(0.0, 0.0, TILE - 2.0, TILE - 2.0, 3.0).fill(color);
                tile.set_position(column as f32 * TILE + 1.0, row as f32 * TILE + 1.0);
                lit.add(&tile);
            }
        }
        let pool = Shape::new();
        let shine = Gradient::radial(Point::new(0.0, 0.0), REACH, Point::new(0.0, 0.0), 0.0);
        shine.set_stops(&[
            GradientStop::new(0.0, 0xFFFF_FFFF),
            GradientStop::new(0.2, 0xFFFF_FFD0),
            GradientStop::new(0.5, 0xFFFF_FF60),
            GradientStop::new(0.8, 0xFFFF_FF18),
            GradientStop::new(1.0, 0xFFFF_FF00),
        ]);
        pool.ellipse(0.0, 0.0, REACH, REACH).fill_gradient(&shine);
        lit.set_mask(Some(&pool), Mask::Alpha);
        world.add(&lit);

        // All shadows are one path: where two of them overlap it is no darker.
        let soft = Group::new();
        soft.blur(2.5);
        let shadows = Shape::new();
        shadows.fill(0x0C10_1AEB);
        soft.add(&shadows);
        world.add(&soft);

        let mut blocks = Vec::new();
        let mut block = |corners: Vec<[f32; 2]>, color| {
            let count = corners.len() as f32;
            let [x, y] = corners
                .iter()
                .fold([0.0; 2], |[x, y], corner| [x + corner[0], y + corner[1]]);
            let (shape, edge) = (Shape::new(), Shape::new());
            for (of, inset) in [(&edge, 0.0), (&shape, 0.12)] {
                let middle = [x / count, y / count];
                let at = |corner: &[f32; 2]| {
                    [0, 1].map(|nth| corner[nth] + (middle[nth] - corner[nth]) * inset)
                };
                for (nth, corner) in corners.iter().enumerate() {
                    let [x, y] = at(corner);
                    if nth == 0 {
                        of.move_to(x, y);
                    } else {
                        of.line_to(x, y);
                    }
                }
                of.close();
                world.add(of);
            }
            blocks.push(Block {
                corners,
                middle: [x / count, y / count],
                shape,
                edge,
                color,
            });
        };
        for (x, y) in [
            (170.0, 150.0),
            (400.0, 130.0),
            (630.0, 150.0),
            (170.0, 450.0),
            (400.0, 470.0),
            (630.0, 450.0),
        ] {
            let corner = |nth: usize| {
                let (sin, cos) = (nth as f32 * TAU / ROUND as f32).sin_cos();
                [x + 27.0 * cos, y + 27.0 * sin]
            };
            block((0..ROUND).map(corner).collect(), 0x8792_AAFF);
        }
        for (x, y, side, turn) in [
            (290.0f32, 300.0f32, 24.0f32, 0.3f32),
            (515.0, 315.0, 28.0, 0.9),
            (90.0, 300.0, 20.0, 0.1),
            (715.0, 290.0, 22.0, 0.6),
            (285.0, 560.0, 17.0, 0.4),
            (510.0, 55.0, 18.0, 0.2),
        ] {
            let corner = |nth: usize| {
                let (sin, cos) = (turn + nth as f32 * TAU / 4.0).sin_cos();
                [x + side * 1.4 * cos, y + side * 1.4 * sin]
            };
            block((0..4).map(corner).collect(), 0xA86F_3FFF);
        }

        let walls = Shape::new();
        walls
            .set_fill_rule(FillRule::EvenOdd)
            .rect(0.0, 0.0, WIDTH, HEIGHT, 0.0)
            .rect(WALL, WALL, WIDTH - 2.0 * WALL, HEIGHT - 2.0 * WALL, 6.0)
            .fill(0x2A32_46FF)
            .stroke(2.0, 0x4553_70FF);
        world.add(&walls);

        // The lamp, its glow over all, and what flies about it.
        let lamp = Group::new();
        let glow = Shape::new();
        let warmth = Gradient::radial(Point::new(0.0, 0.0), 1.0, Point::new(0.0, 0.0), 0.0);
        warmth.set_stops(&[
            GradientStop::new(0.0, 0xFFD0_7090),
            GradientStop::new(0.25, 0xFF9A_3C38),
            GradientStop::new(1.0, 0xFF70_2000),
        ]);
        glow.ellipse(0.0, 0.0, 1.0, 1.0).fill_gradient(&warmth);
        let flame = Shape::new();
        flame.ellipse(0.0, 0.0, 9.0, 9.0).fill(0xFFF6_D8FF);
        lamp.add(&glow).add(&flame);
        lamp.set_blend(Blend::Screen);
        world.add(&lamp);
        let moths = (0..MOTHS)
            .map(|_| {
                let shape = Shape::new();
                shape
                    .move_to(0.0, 0.0)
                    .line_to(5.0, -3.5)
                    .line_to(3.0, 0.0)
                    .line_to(5.0, 3.5)
                    .close()
                    .fill(0xFFEB_C0FF);
                world.add(&shape);
                Moth {
                    shape,
                    turn: random.between(0.0, TAU),
                    pace: random.between(1.2, 3.4) * if random.unit() < 0.5 { -1.0 } else { 1.0 },
                    far: random.between(22.0, 95.0),
                    lag: lamp_at(0.0),
                }
            })
            .collect();

        let mut light = Self {
            time: 0.0,
            lamp,
            glow,
            pool,
            shadows,
            blocks,
            moths,
            path: Path::new(),
        };
        light.update(0.0);
        light
    }

    fn update(&mut self, delta: f32) {
        let delta = delta.min(0.1);
        self.time += delta;
        let at = lamp_at(self.time);
        let flicker = 0.5 + 0.3 * (self.time * 13.0).sin() + 0.2 * (self.time * 8.1).sin();

        self.lamp.set_position(at[0], at[1]);
        let size = 105.0 + 14.0 * flicker;
        self.glow.set_scale(size, size);
        let much = 0.97 + 0.05 * flicker;
        self.pool.set_position(at[0], at[1]).set_scale(much, much);

        self.path.clear();
        for block in &self.blocks {
            throw(&mut self.path, &block.corners, at);
            // Lit by how near the lamp is.
            let far = (block.middle[0] - at[0]).hypot(block.middle[1] - at[1]);
            let near = (1.0 - far / REACH).max(0.0);
            let lit = near * near * (0.9 + 0.1 * flicker);
            block.shape.fill(mix(0x1C22_30FF, block.color, lit));
            block.edge.fill(mix(0x2A33_46FF, 0xFFDC_A8FF, lit * 1.15));
        }
        self.path.give_to(&self.shadows);

        for moth in &mut self.moths {
            moth.turn += moth.pace * delta;
            for (lag, at) in moth.lag.iter_mut().zip(at) {
                *lag += (at - *lag) * (1.0 - (-delta * 3.0).exp());
            }
            let far = moth.far * (1.0 + 0.3 * (moth.turn * 2.7).sin());
            let (sin, cos) = moth.turn.sin_cos();
            let beat = 0.45 + 0.55 * (self.time * 40.0 + moth.far).sin().abs();
            moth.shape
                .set_position(moth.lag[0] + cos * far, moth.lag[1] + sin * far)
                .set_rotation(moth.turn)
                .set_scale(1.0, beat);
        }
    }
}

/// Adds the shadow of a block that is lit from `lamp`: from the two corners where the
/// light goes just past it, away from there, and round the side of it that is lit.
fn throw(path: &mut Path, corners: &[[f32; 2]], lamp: [f32; 2]) {
    let count = corners.len();
    let is_lit = |nth: usize| {
        let ([ax, ay], [bx, by]) = (corners[nth % count], corners[(nth + 1) % count]);
        (bx - ax) * (lamp[1] - ay) - (by - ay) * (lamp[0] - ax) < 0.0
    };
    // The first side that is lit after one that is not. There is none if the lamp is
    // over the block.
    let Some(first) = (0..count).find(|&nth| is_lit(nth) && !is_lit(nth + count - 1)) else {
        return;
    };
    let lit = (0..count).take_while(|&nth| is_lit(first + nth)).count();
    let away = |[x, y]: [f32; 2]| {
        let [x_away, y_away] = [x - lamp[0], y - lamp[1]];
        let far = FAR / x_away.hypot(y_away).max(1.0);
        [x + x_away * far, y + y_away * far]
    };

    let (from, to) = (corners[first], corners[(first + lit) % count]);
    let ([x, y], [end_x, end_y]) = (away(from), away(to));
    path.move_to(x, y);
    for nth in 0..=lit {
        let [x, y] = corners[(first + nth) % count];
        path.line_to(x, y);
    }
    path.line_to(end_x, end_y).close();
}

export!(Light);
