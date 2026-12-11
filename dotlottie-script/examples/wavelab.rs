//! A lesson: drag the handles to change a wave and read what changed.

use dotlottie_script::prelude::*;

const SPEED: f32 = 120.0;
const SAMPLES: usize = 96;

#[derive(Clone, Copy, PartialEq)]
enum Handle {
    Amplitude,
    Wavelength,
}

struct Lab {
    size: (f32, f32),
    axis_y: f32,
    left: f32,
    wave: Shape,
    path: Path,
    rider: Shape,
    amplitude_handle: Shape,
    wavelength_handle: Shape,
    amplitude_rule: Shape,
    wavelength_rule: Shape,
    readout: Text,
    amplitude: f32,
    wavelength: f32,
    dragging: Option<Handle>,
    time: f32,
}

impl Lab {
    fn height(&self, x: f32) -> f32 {
        let phase = (x - self.left - SPEED * self.time) / self.wavelength * core::f32::consts::TAU;
        self.axis_y - self.amplitude * phase.sin()
    }

    fn describe(&self) {
        self.readout.set(&format!(
            "amplitude {:.0}   wavelength {:.0}\nfrequency = speed / wavelength = {:.2} Hz",
            self.amplitude,
            self.wavelength,
            SPEED / self.wavelength
        ));
    }
}

fn handle(color: Color) -> Shape {
    Shape::new()
        .circle(0.0, 0.0, 13.0)
        .fill(color)
        .stroke(3.0, Color::WHITE)
        .add_to(stage::root())
}

impl Script for Lab {
    fn init() -> Self {
        let size = stage::size();
        let root = stage::root();
        let (left, axis_y) = (60.0, size.1 * 0.55);
        Shape::new()
            .rect(0.0, 0.0, size.0, size.1, 0.0)
            .fill(Color::hex(0xF8F9FA))
            .add_to(root);
        let mut axes = Path::new();
        axes.move_to(left, axis_y)
            .line_to(size.0 - 30.0, axis_y)
            .move_to(left, axis_y - 190.0)
            .line_to(left, axis_y + 190.0);
        Shape::new()
            .path(&axes)
            .stroke(2.0, Color::hex(0xADB5BD))
            .add_to(root);

        let rule = |color| {
            Shape::new()
                .stroke(2.0, color)
                .dash(&[6.0, 6.0], 0.0)
                .add_to(root)
        };
        let (teal, coral) = (Color::hex(0x2A9D8F), Color::hex(0xE76F51));
        let amplitude_rule = rule(coral);
        let wavelength_rule = rule(teal);
        let wave = Shape::new()
            .stroke(5.0, Color::hex(0x264653))
            .cap(Cap::Round)
            .join(Join::Round)
            .add_to(root);
        let rider = Shape::new()
            .circle(0.0, 0.0, 9.0)
            .fill(Color::hex(0xE9C46A))
            .stroke(2.0, Color::hex(0x264653))
            .add_to(root);
        let readout = Text::new("")
            .size(22.0)
            .color(Color::hex(0x264653))
            .at(left, 24.0)
            .add_to(root);

        let lab = Self {
            size,
            axis_y,
            left,
            wave,
            path: Path::new(),
            rider,
            amplitude_handle: handle(coral),
            wavelength_handle: handle(teal),
            amplitude_rule,
            wavelength_rule,
            readout,
            amplitude: 90.0,
            wavelength: 260.0,
            dragging: None,
            time: 0.0,
        };
        lab.describe();
        lab
    }

    fn update(&mut self, dt: f32) {
        self.time += dt;
        let right = self.size.0 - 30.0;
        let step = (right - self.left) / SAMPLES as f32;
        self.path.clear();
        for sample in 0..=SAMPLES {
            let x = self.left + sample as f32 * step;
            if sample == 0 {
                self.path.move_to(x, self.height(x));
            } else {
                self.path.line_to(x, self.height(x));
            }
        }
        self.wave.path(&self.path);

        // The rider stays at one x: it only ever moves up and down.
        let rider_x = self.left + (right - self.left) * 0.75;
        self.rider.at(rider_x, self.height(rider_x));

        let crest = self.left + 24.0;
        self.amplitude_handle
            .at(crest, self.axis_y - self.amplitude);
        self.wavelength_handle
            .at(self.left + self.wavelength, self.axis_y + 150.0);
        let mut rule = Path::new();
        rule.move_to(crest, self.axis_y)
            .line_to(crest, self.axis_y - self.amplitude);
        self.amplitude_rule.path(&rule);
        rule.clear()
            .move_to(self.left, self.axis_y + 150.0)
            .line_to(self.left + self.wavelength, self.axis_y + 150.0);
        self.wavelength_rule.path(&rule);
    }

    fn pointer(&mut self, pointer: Pointer) {
        match pointer.kind {
            PointerKind::Down => {
                self.dragging = if self.amplitude_handle.contains(pointer.x, pointer.y) {
                    Some(Handle::Amplitude)
                } else if self.wavelength_handle.contains(pointer.x, pointer.y) {
                    Some(Handle::Wavelength)
                } else {
                    None
                };
            }
            PointerKind::Move => match self.dragging {
                Some(Handle::Amplitude) => {
                    self.amplitude = (self.axis_y - pointer.y).clamp(10.0, 180.0);
                    self.describe();
                }
                Some(Handle::Wavelength) => {
                    self.wavelength = (pointer.x - self.left).clamp(80.0, self.size.0 - 120.0);
                    self.describe();
                }
                None => {}
            },
            _ => self.dragging = None,
        }
    }
}

script!(Lab);
