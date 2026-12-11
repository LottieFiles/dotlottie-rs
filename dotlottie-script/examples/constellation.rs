//! Heavy work off the frame: stars pulling on each other, simulated by a
//! worker on another thread while the script keeps drawing smoothly.

use dotlottie_script::bytes;
use dotlottie_script::prelude::*;

const STARS: usize = 160;
const STEP: f32 = 1.0 / 20.0;
const SIDE: f32 = 600.0;

/// The whole simulation; the script and its worker build the same one.
struct Sky {
    position: Vec<[f32; 2]>,
    velocity: Vec<[f32; 2]>,
    mass: Vec<f32>,
}

impl Sky {
    fn new() -> Self {
        let mut random = Random::new(42);
        let mut sky = Self {
            position: Vec::new(),
            velocity: Vec::new(),
            mass: Vec::new(),
        };
        for _ in 0..STARS {
            let (angle, reach) = (
                random.range(0.0, core::f32::consts::TAU),
                random.range(40.0, 260.0),
            );
            let (sin, cos) = (angle.sin(), angle.cos());
            sky.position
                .push([SIDE / 2.0 + cos * reach, SIDE / 2.0 + sin * reach]);
            // Set off sideways so the stars orbit instead of falling in.
            let swirl = 14.0 + reach * 0.12;
            sky.velocity.push([-sin * swirl, cos * swirl]);
            sky.mass.push(random.range(0.5, 3.0));
        }
        sky
    }

    /// Every star pulls on every other: the cost grows with the square of
    /// their number, far too much to do between two frames.
    fn step(&mut self, dt: f32) {
        for star in 0..STARS {
            let [x, y] = self.position[star];
            let (mut ax, mut ay) = (0.0, 0.0);
            for other in 0..STARS {
                let (dx, dy) = (self.position[other][0] - x, self.position[other][1] - y);
                let distance = dx * dx + dy * dy + 400.0;
                let pull = self.mass[other] * 900.0 / (distance * distance.sqrt());
                ax += dx * pull;
                ay += dy * pull;
            }
            // A gentle pull home keeps the sky on the stage.
            ax += (SIDE / 2.0 - x) * 0.02;
            ay += (SIDE / 2.0 - y) * 0.02;
            self.velocity[star][0] += ax * dt;
            self.velocity[star][1] += ay * dt;
        }
        for (position, velocity) in self.position.iter_mut().zip(&self.velocity) {
            position[0] += velocity[0] * dt;
            position[1] += velocity[1] * dt;
        }
    }
}

impl Work for Sky {
    fn init() -> Self {
        Self::new()
    }

    /// A job is how many seconds to advance; the answer is where the stars are.
    fn work(&mut self, job: &[u8], reply: &mut Vec<u8>) {
        if let Some(&dt) = bytes::to::<f32>(job).first() {
            self.step(dt);
        }
        reply.extend_from_slice(bytes::of(&self.position));
    }
}

struct Constellation {
    worker: Option<Worker>,
    // Without a worker the script has to simulate between frames itself.
    local: Sky,
    nodes: Vec<Node>,
    transforms: Vec<Transform>,
    from: Vec<[f32; 2]>,
    to: Vec<[f32; 2]>,
    since: f32,
}

impl Constellation {
    fn request(&self) {
        if let Some(worker) = self.worker {
            worker.post(bytes::of(&[STEP]));
        }
    }
}

impl Script for Constellation {
    fn init() -> Self {
        let root = stage::root();
        Shape::new()
            .rect(0.0, 0.0, SIDE, SIDE, 0.0)
            .fill(Color::hex(0x03071E))
            .add_to(root);
        let local = Sky::new();
        let glow = Group::new().blend(Blend::Add).add_to(root);
        let nodes = local
            .mass
            .iter()
            .map(|&mass| {
                let radius = 1.5 + mass * 1.5;
                let light = Gradient::radial((0.0, 0.0), radius * 3.0)
                    .stop(0.0, Color::hex(0xFFF3B0))
                    .stop(0.3, Color::hex(0xFFBA08).alpha(0.8))
                    .stop(1.0, Color::hex(0xE85D04).alpha(0.0));
                Shape::new()
                    .circle(0.0, 0.0, radius * 3.0)
                    .fill_gradient(&light)
                    .add_to(glow)
                    .node()
            })
            .collect();

        let worker = Worker::spawn();
        if worker.is_none() {
            log("no worker threads here: simulating between frames");
        }
        let constellation = Self {
            worker,
            from: local.position.clone(),
            to: local.position.clone(),
            local,
            nodes,
            transforms: vec![Transform::IDENTITY; STARS],
            since: 0.0,
        };
        constellation.request();
        constellation
    }

    fn update(&mut self, dt: f32) {
        self.since += dt;
        if self.worker.is_none() && self.since >= STEP {
            self.local.step(STEP);
            self.from = core::mem::replace(&mut self.to, self.local.position.clone());
            self.since = 0.0;
        }
        // Draw between the last two answers, however long the next one takes.
        let t = (self.since / STEP).min(1.0);
        for (index, transform) in self.transforms.iter_mut().enumerate() {
            let (from, to) = (self.from[index], self.to[index]);
            *transform = Transform::translate(
                from[0] + (to[0] - from[0]) * t,
                from[1] + (to[1] - from[1]) * t,
            );
        }
        stage::set_transforms(&self.nodes, &self.transforms);
    }

    fn worker_reply(&mut self, _worker: Worker, reply: &[u8]) {
        let positions = bytes::to::<[f32; 2]>(reply);
        if positions.len() == STARS {
            self.from = core::mem::replace(&mut self.to, positions);
            self.since = 0.0;
        }
        self.request();
    }
}

script!(Constellation, worker = Sky);
