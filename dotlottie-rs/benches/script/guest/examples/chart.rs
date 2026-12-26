//! A chart of what the app gives it. It goes from the old values to the new ones, and tells
//! the app which one the pointer is at.
//!
//! The manifest has these for it, which is also all that an editor needs to know to offer
//! them:
//!
//! ```json
//! "inputs": [
//!   { "id": "values", "type": "numbers", "value": [3, 5, 4, 8, 6, 9] },
//!   { "id": "title", "type": "text", "value": "Sales" },
//!   { "id": "color", "type": "color", "value": "#5FA8D3" },
//!   { "id": "seconds", "type": "number", "value": 0.4, "min": 0, "max": 2 },
//!   { "id": "replay", "type": "trigger" },
//!   { "id": "picked", "type": "number", "value": -1, "readonly": true },
//!   { "id": "clicked", "type": "trigger", "readonly": true }
//! ]
//! ```

use dotlottie_script::*;

struct Inputs {
    values: NumbersInput,
    title: TextInput,
    color: ColorInput,
    seconds: NumberInput,
    replay: TriggerInput,
    picked: NumberInput,
    clicked: TriggerInput,
}

impl Inputs {
    fn find() -> Option<Self> {
        Some(Self {
            values: NumbersInput::find("values")?,
            title: TextInput::find("title")?,
            color: ColorInput::find("color")?,
            seconds: NumberInput::find("seconds")?,
            replay: TriggerInput::find("replay")?,
            picked: NumberInput::find("picked")?,
            clicked: TriggerInput::find("clicked")?,
        })
    }
}

struct Chart {
    stage: Size,
    inputs: Inputs,
    title: Text,
    line: Shape,
    dot: Shape,
    path: Path,
    /// What it goes to, what it comes from, and how far it is.
    values: Vec<f32>,
    from: Vec<f32>,
    done: f32,
    /// The largest of the values.
    top: f32,
}

impl Chart {
    /// Where a value is, of what is drawn right now.
    fn place(&self, nth: usize) -> [f32; 2] {
        let old = self.from.get(nth).copied().unwrap_or(0.0);
        let part = self.done * self.done * (3.0 - 2.0 * self.done);
        let value = old + (self.values[nth] - old) * part;
        let last = (self.values.len() - 1).max(1) as f32;
        let Size { width, height } = self.stage;

        [
            width * (0.08 + 0.84 * nth as f32 / last),
            height * (0.9 - 0.65 * value / self.top),
        ]
    }

    fn take_values(&mut self) {
        self.from = std::mem::replace(&mut self.values, self.inputs.values.get());
        self.top = self.values.iter().copied().fold(f32::EPSILON, f32::max);
        self.done = 0.0;
    }

    fn draw(&mut self) {
        self.path.clear();
        for nth in 0..self.values.len() {
            let [x, y] = self.place(nth);
            if nth == 0 {
                self.path.move_to(x, y);
            } else {
                self.path.line_to(x, y);
            }
        }
        self.path.give_to(&self.line);
    }

    fn restyle(&self) {
        let color = self.inputs.color.get();
        self.line.stroke(self.stage.height * 0.015, color);
        self.dot.clear();
        let radius = self.stage.height * 0.025;
        self.dot.ellipse(0.0, 0.0, radius, radius).fill(color);
    }

    fn pick(&self) {
        let pointer = pointer();
        let count = self.values.len();
        let part = (pointer.position.x / self.stage.width - 0.08) / 0.84;
        let is_over = (0.0..=1.0).contains(&part) && count > 0;
        let nth = (part * (count.max(1) - 1) as f32).round() as usize;
        self.dot.set_visible(is_over);
        if is_over {
            let [x, y] = self.place(nth);
            self.dot.set_position(x, y);
        }
        // The app hears of it only when it is another.
        self.inputs
            .picked
            .set(if is_over { nth as f32 } else { -1.0 });
        if is_over && pointer.pressed {
            self.inputs.clicked.fire();
        }
    }
}

impl Script for Chart {
    fn init(stage: Size) -> Self {
        let inputs = Inputs::find().expect("the manifest lists the inputs");
        let title = Text::new();
        title.set_font("", stage.height * 0.08).fill(0x8A8A_8AFF);
        title.set_text(&inputs.title.get());
        title.set_position(stage.width * 0.08, stage.height * 0.06);
        let mut chart = Self {
            stage,
            title,
            line: Shape::new(),
            dot: Shape::new(),
            path: Path::new(),
            values: Vec::new(),
            from: Vec::new(),
            done: 0.0,
            top: 1.0,
            inputs,
        };
        chart.line.set_stroke_style(Cap::Round, Join::Round, 4.0);
        chart.restyle();
        chart.take_values();
        root().add(&chart.title).add(&chart.line).add(&chart.dot);
        chart
    }

    fn update(&mut self, delta: f32) {
        let Inputs {
            values,
            title,
            color,
            seconds,
            replay,
            ..
        } = self.inputs;
        if title.changed() {
            self.title.set_text(&title.get());
        }
        if color.changed() {
            self.restyle();
        }
        if values.changed() {
            self.take_values();
        }
        if replay.fired() > 0 {
            self.from.clear();
            self.done = 0.0;
        }
        if self.done < 1.0 {
            self.done = (self.done + delta / seconds.get().max(0.001)).min(1.0);
            self.draw();
        }
        self.pick();
    }
}

export!(Chart);
