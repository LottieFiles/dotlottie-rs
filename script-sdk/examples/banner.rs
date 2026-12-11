//! An ad that lays itself out for any canvas shape and reports its clicks.
//!
//! The application receives `cta` when the button is pressed, and can change
//! the headline by sending the script a message.

use dotlottie_script::prelude::*;

const INK: Color = Color::hex(0x14213D);
const ACCENT: Color = Color::hex(0xFCA311);

struct Banner {
    backdrop: Shape,
    bubbles: Vec<(Shape, f32, f32)>,
    art: Group,
    headline: Text,
    tagline: Text,
    button: Group,
    plate: Shape,
    button_at: (f32, f32),
    press: f32,
    hover: bool,
    held: bool,
    time: f32,
}

impl Banner {
    fn layout(&mut self) {
        let view = stage::viewport();
        self.backdrop
            .clear()
            .rect(view.x, view.y, view.width, view.height, 0.0);

        let wide = view.width > view.height * 1.25;
        let unit = view.width.min(view.height);
        let (art, copy, width) = if wide {
            (
                (view.x + view.width * 0.27, view.y + view.height * 0.5),
                (view.x + view.width * 0.68, view.y + view.height * 0.5),
                view.width * 0.5,
            )
        } else {
            (
                (view.x + view.width * 0.5, view.y + view.height * 0.3),
                (view.x + view.width * 0.5, view.y + view.height * 0.68),
                view.width * 0.86,
            )
        };
        self.art.pose(art.0, art.1, 0.0, unit / 420.0);

        let size = unit * 0.1;
        self.headline
            .size(size)
            .layout(width, 0.0, Wrap::Word)
            .align(0.5, 1.0)
            .at(copy.0 - width / 2.0, copy.1 - size * 0.4);
        self.tagline
            .size(size * 0.42)
            .layout(width, 0.0, Wrap::Word)
            .align(0.5, 0.0)
            .at(copy.0 - width / 2.0, copy.1 - size * 0.1);
        self.button_at = (copy.0, copy.1 + size * 1.5);
    }
}

impl Script for Banner {
    fn init() -> Self {
        let root = stage::root();
        let backdrop = Shape::new().fill(INK).add_to(root);

        let art = Group::new().add_to(root);
        let mut random = Random::new(11);
        let bubbles = (0..7)
            .map(|index| {
                let radius = random.range(30.0, 90.0);
                let glow = Gradient::radial((-radius * 0.3, -radius * 0.3), radius * 1.4)
                    .stop(0.0, Color::hsl(38.0 + index as f32 * 9.0, 0.95, 0.66))
                    .stop(1.0, Color::hsl(18.0 + index as f32 * 9.0, 0.9, 0.48));
                let bubble = Shape::new()
                    .circle(0.0, 0.0, radius)
                    .fill_gradient(&glow)
                    .opacity(0.92)
                    .add_to(art);
                (
                    bubble,
                    random.range(0.0, core::f32::consts::TAU),
                    random.range(50.0, 130.0),
                )
            })
            .collect();

        let headline = Text::new("Make it move.").color(Color::WHITE).add_to(root);
        let tagline = Text::new("Scripted motion that fits every screen.")
            .color(Color::hex(0xE5E5E5))
            .add_to(root);

        let plate = Shape::new()
            .rect(-110.0, -30.0, 220.0, 60.0, 30.0)
            .fill(ACCENT);
        let label = Text::new("Try it free").size(24.0).color(INK).centered();
        let button = Group::new().add(plate).add(label).add_to(root);

        let mut banner = Self {
            backdrop,
            bubbles,
            art,
            headline,
            tagline,
            button,
            plate,
            button_at: (0.0, 0.0),
            press: 0.0,
            hover: false,
            held: false,
            time: 0.0,
        };
        banner.layout();
        banner
    }

    fn update(&mut self, dt: f32) {
        self.time += dt;
        for (index, (bubble, phase, reach)) in self.bubbles.iter().enumerate() {
            let turn = self.time * (0.4 + index as f32 * 0.07) + phase;
            let breathe = 1.0 + 0.08 * (self.time * 1.7 + phase).sin();
            bubble.pose(turn.cos() * reach, (turn * 1.3).sin() * reach, 0.0, breathe);
        }

        let target = if self.held {
            -0.06
        } else if self.hover {
            0.06
        } else {
            0.0
        };
        self.press += (target - self.press) * (1.0 - (-18.0 * dt).exp());
        let idle = 0.015 * (self.time * 3.0).sin();
        let unit = stage::viewport();
        let scale = unit.width.min(unit.height) / 520.0;
        self.button.pose(
            self.button_at.0,
            self.button_at.1,
            0.0,
            scale * (1.0 + self.press + idle),
        );
    }

    fn pointer(&mut self, pointer: Pointer) {
        let over = self.plate.contains(pointer.x, pointer.y);
        match pointer.kind {
            PointerKind::Down => self.held = over,
            PointerKind::Up => {
                if self.held && over {
                    emit("cta");
                }
                self.held = false;
            }
            PointerKind::Exit => self.held = false,
            _ => {}
        }
        self.hover = over && pointer.kind != PointerKind::Exit;
    }

    fn resize(&mut self, _width: f32, _height: f32) {
        self.layout();
    }

    fn message(&mut self, message: &str) {
        self.headline.set(message);
    }
}

script!(Banner);
