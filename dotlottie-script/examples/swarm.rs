//! Many nodes at once: a swarm that chases the pointer.
//!
//! The simulation runs four sparks at a time with WebAssembly SIMD, and every
//! transform reaches the runtime in a single call.

use core::arch::wasm32::*;
use dotlottie_script::prelude::*;

const SPARKS: usize = 1024;

struct Swarm {
    nodes: Vec<Node>,
    transforms: Vec<Transform>,
    x: Vec<f32>,
    y: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
    pull: Vec<f32>,
    // Where each spark flies in the formation, relative to the target.
    seat_x: Vec<f32>,
    seat_y: Vec<f32>,
    target: (f32, f32),
    center: (f32, f32),
    idle: f32,
    time: f32,
}

impl Script for Swarm {
    fn init() -> Self {
        let (width, height) = stage::size();
        let root = stage::root();
        Shape::new()
            .rect(0.0, 0.0, width, height, 0.0)
            .fill(Color::hex(0x0D1B2A))
            .add_to(root);
        let crowd = Group::new().blend(Blend::Add).add_to(root);

        let mut random = Random::new(5);
        let mut swarm = Self {
            nodes: Vec::with_capacity(SPARKS),
            transforms: vec![Transform::IDENTITY; SPARKS],
            x: Vec::with_capacity(SPARKS),
            y: Vec::with_capacity(SPARKS),
            vx: vec![0.0; SPARKS],
            vy: vec![0.0; SPARKS],
            pull: Vec::with_capacity(SPARKS),
            seat_x: Vec::with_capacity(SPARKS),
            seat_y: Vec::with_capacity(SPARKS),
            target: (width / 2.0, height / 2.0),
            center: (width / 2.0, height / 2.0),
            idle: 10.0,
            time: 0.0,
        };
        for index in 0..SPARKS {
            let hue = 170.0 + 80.0 * index as f32 / SPARKS as f32;
            let spark = Shape::new()
                .rect(-3.0, -3.0, 6.0, 6.0, 0.0)
                .fill(Color::hsl(hue, 0.9, 0.6))
                .add_to(crowd);
            swarm.nodes.push(spark.node());
            swarm.x.push(random.range(0.0, width));
            swarm.y.push(random.range(0.0, height));
            swarm.pull.push(random.range(6.0, 30.0));
            // Two spiral arms.
            let along = index as f32 / SPARKS as f32;
            let angle = along * 9.0
                + (index % 2) as f32 * core::f32::consts::PI
                + random.range(-0.25, 0.25);
            let reach = 12.0 + along * width * 0.3;
            swarm.seat_x.push(angle.cos() * reach);
            swarm.seat_y.push(angle.sin() * reach);
        }
        swarm
    }

    fn update(&mut self, dt: f32) {
        let dt = dt.min(0.05);
        self.time += dt;
        self.idle += dt;
        if self.idle > 2.0 {
            // Nobody is steering: trace a figure of eight.
            self.target = (
                self.center.0 + self.center.0 * 0.6 * (self.time * 0.7).sin(),
                self.center.1 + self.center.1 * 0.6 * (self.time * 1.4).sin(),
            );
        }

        let (tx, ty) = (f32x4_splat(self.target.0), f32x4_splat(self.target.1));
        let step = f32x4_splat(dt);
        let drag = f32x4_splat(1.0 - 3.0 * dt);
        // The formation turns a little every frame.
        let turn = 0.5 * dt;
        let (sin, cos) = (f32x4_splat(turn.sin()), f32x4_splat(turn.cos()));
        for lane in (0..SPARKS).step_by(4) {
            unsafe {
                let load = |values: &[f32]| v128_load(values.as_ptr().add(lane).cast());
                let store = |values: &mut [f32], lanes| {
                    v128_store(values.as_mut_ptr().add(lane).cast(), lanes)
                };
                let (seat_x, seat_y) = (load(&self.seat_x), load(&self.seat_y));
                let turned_x = f32x4_sub(f32x4_mul(seat_x, cos), f32x4_mul(seat_y, sin));
                let turned_y = f32x4_add(f32x4_mul(seat_x, sin), f32x4_mul(seat_y, cos));
                store(&mut self.seat_x, turned_x);
                store(&mut self.seat_y, turned_y);

                // A spring pulls each spark to its seat; drag keeps it from overshooting for long.
                let (x, y, pull) = (load(&self.x), load(&self.y), load(&self.pull));
                let ax = f32x4_mul(f32x4_sub(f32x4_add(tx, turned_x), x), pull);
                let ay = f32x4_mul(f32x4_sub(f32x4_add(ty, turned_y), y), pull);
                let vx = f32x4_mul(f32x4_add(load(&self.vx), f32x4_mul(ax, step)), drag);
                let vy = f32x4_mul(f32x4_add(load(&self.vy), f32x4_mul(ay, step)), drag);
                store(&mut self.vx, vx);
                store(&mut self.vy, vy);
                store(&mut self.x, f32x4_add(x, f32x4_mul(vx, step)));
                store(&mut self.y, f32x4_add(y, f32x4_mul(vy, step)));
            }
        }

        for (index, transform) in self.transforms.iter_mut().enumerate() {
            *transform = Transform::translate(self.x[index], self.y[index]);
        }
        stage::set_transforms(&self.nodes, &self.transforms);
    }

    fn pointer(&mut self, pointer: Pointer) {
        self.target = (pointer.x, pointer.y);
        self.idle = 0.0;
    }
}

script!(Swarm);
