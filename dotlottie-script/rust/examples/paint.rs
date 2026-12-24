//! Paint with the mouse or any number of fingers. The wheel or up and down change how
//! thick the brush is, 1 to 6 its colour, and C clears it all.
//!
//! What is drawn is made of each event, so that a fast stroke is as smooth as the pointer
//! was. The rest is asked for once a frame.

use dotlottie_script::*;

const COLORS: [(Key, Rgba); 6] = [
    (Key::Digit1, 0xF4F1DEFF),
    (Key::Digit2, 0xE07A5FFF),
    (Key::Digit3, 0xF2CC8FFF),
    (Key::Digit4, 0x81B29AFF),
    (Key::Digit5, 0x5FA8D3FF),
    (Key::Digit6, 0xC77DFFFF),
];
/// Steps of a stroke in one shape. All of a shape is drawn again for one more step, so a
/// long stroke is made of many.
const STEPS: u32 = 64;
/// The mouse and 16 fingers.
const POINTERS: usize = 17;

/// What a pointer that is down draws.
struct Stroke {
    shape: Shape,
    at: [f32; 2],
    steps: u32,
}

struct Paint {
    strokes: [Option<Stroke>; POINTERS],
    drawing: Group,
    brush: Shape,
    color: Rgba,
    width: f32,
}

impl Paint {
    fn shape(&self, [x, y]: [f32; 2]) -> Shape {
        let shape = Shape::new();
        shape
            .move_to(x, y)
            .stroke(self.width, self.color)
            .set_stroke_style(Cap::Round, Join::Round, 4.0);
        self.drawing.add(&shape);
        shape
    }

    fn start(&mut self, event: &Event) {
        let at = [event.position.x, event.position.y];
        let shape = self.shape(at);
        // A dot, if it does not move.
        shape.line_to(event.position.x + 0.01, event.position.y);
        self.strokes[usize::from(event.pointer)] = Some(Stroke {
            shape,
            at,
            steps: 0,
        });
    }

    fn go_on(&mut self, event: &Event) {
        let nth = usize::from(event.pointer);
        let Some(mut stroke) = self.strokes[nth].take() else {
            return;
        };
        if stroke.steps == STEPS {
            (stroke.shape, stroke.steps) = (self.shape(stroke.at), 0);
        }
        stroke.shape.line_to(event.position.x, event.position.y);
        stroke.at = [event.position.x, event.position.y];
        stroke.steps += 1;
        self.strokes[nth] = Some(stroke);
    }

    fn thicken(&mut self, by: f32) {
        self.width = (self.width * by.exp()).clamp(1.0, 120.0);
    }

    fn clear(&mut self) {
        self.strokes = [const { None }; POINTERS];
        self.drawing.detach();
        self.drawing = Group::new();
        root().insert_before(&self.drawing, &self.brush);
    }
}

impl Script for Paint {
    fn init(_: Size) -> Self {
        let (drawing, brush) = (Group::new(), Shape::new());
        root().add(&drawing);
        root().add(&brush);
        brush.set_visible(false);

        Paint {
            strokes: [const { None }; POINTERS],
            drawing,
            brush,
            color: COLORS[0].1,
            width: 12.0,
        }
    }

    fn update(&mut self, delta: f32) {
        for event in device::events() {
            match event.kind {
                POINTER_DOWN if event.code == 0 => self.start(&event),
                POINTER_MOVE => self.go_on(&event),
                POINTER_UP | POINTER_CANCEL => {
                    self.strokes[usize::from(event.pointer)] = None;
                }
                BLUR => self.strokes = [const { None }; POINTERS],
                WHEEL => self.thicken(event.movement.y * -0.002),
                _ => {}
            }
        }

        let up = f32::from(u8::from(key_down(Key::Up)));
        let down = f32::from(u8::from(key_down(Key::Down)));
        self.thicken((up - down) * 2.0 * delta);
        for (key, color) in COLORS {
            if key_pressed(key) {
                self.color = color;
            }
        }
        if key_pressed(Key::C) {
            self.clear();
        }

        // Where the mouse would paint. A finger shows that itself.
        let mouse = pointer();
        self.brush.set_visible(mouse.over && mouse.id == 0);
        self.brush.clear();
        self.brush
            .ellipse(0.0, 0.0, self.width / 2.0, self.width / 2.0)
            .stroke(1.5, self.color)
            .set_position(mouse.position.x, mouse.position.y);
    }
}

export!(Paint);
