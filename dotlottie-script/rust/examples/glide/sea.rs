//! What it flies over in a player that has no GPU to make a land with: the open sea, of shapes.

use dotlottie_script::{root, Gradient, GradientStop, Point, Shape, Size};

use super::{camera::Camera, short};

pub struct Sea {
    stage: Size,
    sky: Shape,
    sun: Shape,
    water: Shape,
}

/// Goes from the first color to the last, from one height to another.
fn down(from: f32, to: f32, colors: [u32; 3]) -> Gradient {
    let gradient = Gradient::linear(Point::new(0.0, from), Point::new(0.0, to));
    let [first, middle, last] = colors;
    gradient.set_stops(&[
        GradientStop::new(0.0, first),
        GradientStop::new(0.7, middle),
        GradientStop::new(1.0, last),
    ]);

    gradient
}

impl Sea {
    pub fn new(stage: Size) -> Self {
        let [sky, sun, water] = [(); 3].map(|()| {
            let shape = Shape::new();
            root().add(&shape);
            shape
        });
        // Each is around the middle of the horizon, and wide enough to lean.
        let Size { width, height } = stage;
        sky.rect(-width, -height * 1.5, width * 2.0, height * 3.0, 0.0);
        sky.fill_gradient(&down(
            -height * 0.6,
            0.0,
            [0x2E3A_80FF, 0xC47A_96FF, 0xFFB0_84FF],
        ));
        sun.ellipse(0.0, 0.0, height * 0.045, height * 0.045);
        sun.fill(0xFFF0_C8FF);
        water.rect(-width, 0.0, width * 2.0, height * 1.5, 0.0);
        water.fill_gradient(&down(
            height * 0.7,
            0.0,
            [0x1A36_68FF, 0x5A70_9CFF, 0xF0AC_90FF],
        ));

        Self {
            stage,
            sky,
            sun,
            water,
        }
    }

    pub fn paint(&self, camera: Camera) {
        let Size { width, height } = self.stage;
        let (x, y) = (width / 2.0, height * camera.horizon);
        for shape in [&self.sky, &self.water] {
            shape.set_position(x, y);
            shape.set_rotation(camera.roll);
        }
        // It stands in the east.
        let around = short(-camera.heading);
        self.sun.set_visible(around.abs() < 1.2);
        let (aside, up) = (around.tan() * width * 0.62, height * 0.17);
        let (sin, cos) = camera.roll.sin_cos();
        self.sun
            .set_position(x + aside * cos + up * sin, y + aside * sin - up * cos);
    }
}
