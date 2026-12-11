//! A dot that breathes at the center of the stage and follows the pointer.

use dotlottie_script::prelude::*;

struct Pulse {
    dot: Shape,
    time: f32,
    target: (f32, f32),
    position: (f32, f32),
}

impl Script for Pulse {
    fn init() -> Self {
        let (width, height) = stage::size();
        let center = (width / 2.0, height / 2.0);
        let dot = Shape::new()
            .circle(0.0, 0.0, 20.0)
            .fill(Color::hex(0xFF5A28))
            .at(center.0, center.1)
            .add_to(stage::root());
        Self {
            dot,
            time: 0.0,
            target: center,
            position: center,
        }
    }

    fn update(&mut self, dt: f32) {
        self.time += dt;
        let ease = 1.0 - (-8.0 * dt).exp();
        self.position.0 += (self.target.0 - self.position.0) * ease;
        self.position.1 += (self.target.1 - self.position.1) * ease;
        let scale = 1.0 + 0.2 * (self.time * 4.0).sin();
        self.dot.pose(self.position.0, self.position.1, 0.0, scale);
    }

    fn pointer(&mut self, pointer: Pointer) {
        self.target = (pointer.x, pointer.y);
    }
}

script!(Pulse);
