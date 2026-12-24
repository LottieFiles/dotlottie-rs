//! Falls into the Mandelbrot set. A picture of it takes many frames to compute, so workers
//! do, each a part. Meanwhile the last one is what is seen, a little larger each frame.

use dotlottie_script::*;

const SIDE: usize = 512;
const WORKERS: usize = 6;
/// The rows of the picture that a worker computes at a time.
const ROWS: usize = SIDE / (2 * WORKERS) + 1;
const STEPS: u32 = 600;
/// Where it falls to, and how far on each side of that is seen.
const TO: [f64; 2] = [-0.743_643_887_037, 0.131_825_904_205];
const WIDEST: f64 = 1.6;
const NEAREST: f64 = 0.000_02;
/// The seconds until a picture is twice as near.
const TWICE: f32 = 1.5;

message! {
    /// Some rows of a picture that is `wide` on each side of its middle.
    struct Part { row: usize, wide: f64 }
}

#[derive(Default)]
struct Painter;

impl Work for Painter {
    type Message = Part;
    type Answer = Vec<[u8; 4]>;

    fn message(&mut self, part: Part) -> Vec<[u8; 4]> {
        let place = |at: usize| (at as f64 / SIDE as f64 * 2.0 - 1.0) * part.wide;
        let rows = part.row..(part.row + ROWS).min(SIDE);

        rows.flat_map(|row| {
            (0..SIDE).map(move |column| color([TO[0] + place(column), TO[1] + place(row)]))
        })
        .collect()
    }
}

/// How soon a point leaves, as a colour. One that stays is black.
fn color([x, y]: [f64; 2]) -> [u8; 4] {
    let [mut a, mut b] = [0.0, 0.0];
    for step in 0..STEPS {
        let [aa, bb] = [a * a, b * b];
        if aa + bb > 64.0 {
            // Even from one step to the next.
            let near = ((aa + bb) as f32).ln().log2() - 64_f32.ln().log2();
            let turn = (step as f32 - near).max(0.0).sqrt() * 0.55;
            let part = |by: f32| ((0.5 - 0.5 * (turn + by).cos()) * 255.0) as u8;
            return [part(0.1), part(0.5), part(1.1), 255];
        }
        [a, b] = [aa - bb + x, 2.0 * a * b + y];
    }

    [0, 0, 0, 255]
}

struct Fractal {
    workers: [Worker<Painter>; WORKERS],
    /// The picture that is seen, and how wide it is.
    picture: Picture,
    seen: f64,
    stage: Size,
    /// The one that is computed, how wide it is, and which part of it is the next to ask for.
    pixels: Vec<[u8; 4]>,
    wide: f64,
    next: usize,
    /// Which part each worker is at, and how many parts have come.
    parts: [usize; WORKERS],
    done: usize,
    time: f32,
}

impl Script for Fractal {
    fn init(stage: Size) -> Self {
        let picture = Picture::new();
        picture.set_size(stage.width, stage.height);
        root().add(&picture);

        Self {
            workers: Default::default(),
            picture,
            seen: WIDEST,
            stage,
            pixels: vec![[0, 0, 0, 255]; SIDE * SIDE],
            wide: WIDEST,
            next: 0,
            parts: [0; WORKERS],
            done: 0,
            time: 0.0,
        }
    }

    fn update(&mut self, delta: f32) {
        // There and back, for ever.
        self.time += delta;
        let turns = (WIDEST / NEAREST).log2() as f32;
        let at = (self.time / TWICE) % (2.0 * turns);
        let wide = WIDEST * 0.5_f64.powf(f64::from(at.min(2.0 * turns - at)));

        for (worker, part) in self.workers.iter().zip(&mut self.parts) {
            if let Some(rows) = worker.poll() {
                self.pixels[*part * ROWS * SIDE..][..rows.len()].copy_from_slice(&rows);
                self.done += 1;
            }
            if !worker.is_busy() && self.next * ROWS < SIDE {
                *part = self.next;
                let row = self.next * ROWS;
                worker.post(&Part {
                    row,
                    wide: self.wide,
                });
                self.next += 1;
            }
        }
        if self.done * ROWS >= SIDE {
            let pixels = self.pixels.as_flattened();
            self.picture.set_pixels(SIDE as u32, SIDE as u32, pixels);
            self.seen = self.wide;
            // On the way there one is asked for that has an edge left to fall into.
            (self.wide, self.next, self.done) = (wide * 1.1, 0, 0);
        }

        let scale = (self.seen / wide) as f32;
        let Size { width, height } = self.stage;
        self.picture.set_transform(Affine {
            a: scale,
            b: 0.0,
            c: 0.0,
            d: scale,
            tx: width * 0.5 * (1.0 - scale),
            ty: height * 0.5 * (1.0 - scale),
        });
    }
}

export!(Fractal);
