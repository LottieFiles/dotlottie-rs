//! A lava lamp. Every pixel of it is computed anew each frame, on all cores there are.

use std::f32::consts::TAU;

use dotlottie_script::*;

const SIDE: usize = 512;
const BLOBS: usize = 14;
/// How many pixels are computed at once.
const WIDE: usize = 4;

type Row = [[u8; 4]; SIDE];

struct Blob {
    at: [f32; 2],
    size: f32,
    phase: f32,
    speed: f32,
}

struct Lava {
    blobs: [Blob; BLOBS],
    picture: Picture,
    rows: Vec<Row>,
    time: f32,
}

/// The colour of where the heat is `heat`, and falls by `slope` to the right and bottom.
fn color(heat: f32, slope: f32, y: f32) -> [u8; 4] {
    // Dark glass, with a glow around what is hot.
    let glow = (heat * 0.55).min(1.0);
    let back = [
        0.16 + 0.5 * glow * glow,
        0.04 + 0.10 * glow,
        0.20 + 0.06 * y,
    ];
    let inside = ((heat - 1.0) * 9.0).clamp(0.0, 1.0);
    let deep = ((heat - 1.0) * 0.7).clamp(0.0, 1.0);
    // Lit from the left and top. However steep it is, no side is all dark.
    let light = 0.86 + 0.34 * slope / (1.0 + slope.abs());
    let lava = [1.0, 0.30 + 0.45 * deep, 0.10 + 0.12 * deep];
    let mixed = [0, 1, 2].map(|of| back[of] + (lava[of] * light - back[of]) * inside);
    let [r, g, b] = mixed.map(|of| (of.clamp(0.0, 1.0) * 255.0) as u8);

    [r, g, b, 255]
}

fn draw(row: &mut Row, y: f32, blobs: &[Blob; BLOBS]) {
    for (nth, pixels) in row.as_chunks_mut::<WIDE>().0.iter_mut().enumerate() {
        let xs: [f32; WIDE] =
            std::array::from_fn(|at| (nth * WIDE + at) as f32 * (1.0 / SIDE as f32));
        let (mut heat, mut slope) = ([0.0; WIDE], [0.0; WIDE]);
        for blob in blobs {
            for at in 0..WIDE {
                let (dx, dy) = (xs[at] - blob.at[0], y - blob.at[1]);
                let near = blob.size / (dx * dx + dy * dy + 0.0004);
                heat[at] += near;
                slope[at] += near * near * (dx + dy) / blob.size;
            }
        }
        for at in 0..WIDE {
            // By the square of the heat, it changes evenly from one side to the other.
            let slope = slope[at] / (heat[at] * heat[at]);
            pixels[at] = color(heat[at], slope * -0.05, y);
        }
    }
}

impl Script for Lava {
    fn init(stage: Size) -> Self {
        let mut random = Random::new(7);
        let picture = Picture::new();
        picture.set_size(stage.width, stage.height);
        root().add(&picture);

        Self {
            blobs: std::array::from_fn(|_| Blob {
                at: [random.between(0.2, 0.8), 0.0],
                size: random.between(0.0015, 0.0065),
                phase: random.between(0.0, TAU),
                speed: random.between(0.12, 0.4),
            }),
            picture,
            rows: vec![[[0; 4]; SIDE]; SIDE],
            time: 0.0,
        }
    }

    fn update(&mut self, delta: f32) {
        self.time += delta;
        for blob in &mut self.blobs {
            let turn = self.time * blob.speed + blob.phase;
            blob.at[0] += (turn * 1.7).sin() * delta * 0.03;
            blob.at[1] = 0.5 + 0.44 * turn.sin();
        }
        let blobs = &self.blobs;
        jobs::run(&mut self.rows, |nth, row| {
            draw(row, nth as f32 * (1.0 / SIDE as f32), blobs);
        });
        let pixels = self.rows.as_flattened().as_flattened();
        self.picture.set_pixels(SIDE as u32, SIDE as u32, pixels);
    }
}

export!(Lava);
