//! What the menus are made of: panels, words, buttons and rows that step
//! through choices. A screen is built whole and thrown away whole.

use dotlottie_script::prelude::*;

pub const INK: u32 = 0x0B1220;
pub const PLATE: u32 = 0x18222F;
pub const ACCENT: u32 = 0xFF7A1A;
pub const BLUE: u32 = 0x2B6CF6;
pub const SOFT: u32 = 0xA9B6C6;

/// Words with a dark copy just behind them, to read over anything.
#[derive(Clone, Copy)]
pub struct Words {
    shade: Text,
    face: Text,
    drop: f32,
}

impl Words {
    pub fn new(parent: Group, words: &str, size: f32, slant: f32) -> Self {
        let make = |color: Color| {
            Text::new(words)
                .size(size)
                .color(color)
                .italic(slant)
                .centered()
                .add_to(parent)
        };
        Self {
            shade: make(Color::hex(INK).alpha(0.85)),
            face: make(Color::WHITE),
            drop: (size * 0.06).clamp(1.5, 6.0),
        }
    }

    pub fn align(self, x: f32, y: f32) -> Self {
        self.shade.align(x, y);
        self.face.align(x, y);
        self
    }

    pub fn set(self, words: &str) -> Self {
        self.shade.set(words);
        self.face.set(words);
        self
    }

    pub fn color(self, color: Color) -> Self {
        self.face.color(color);
        self
    }

    pub fn at(self, x: f32, y: f32) -> Self {
        self.pose(x, y, 1.0)
    }

    pub fn pose(self, x: f32, y: f32, scale: f32) -> Self {
        let drop = self.drop * scale;
        self.shade.pose(x + drop * 0.7, y + drop, 0.0, scale);
        self.face.pose(x, y, 0.0, scale);
        self
    }

    pub fn opacity(self, opacity: f32) -> Self {
        self.shade.opacity(opacity);
        self.face.opacity(opacity);
        self
    }

    pub fn visible(self, visible: bool) -> Self {
        self.shade.visible(visible);
        self.face.visible(visible);
        self
    }
}

struct Slot<A> {
    rect: Rect,
    enter: Option<A>,
    left: Option<A>,
    right: Option<A>,
}

pub struct Ui<A: Copy> {
    layer: Group,
    root: Group,
    hits: Vec<(Rect, A)>,
    slots: Vec<Slot<A>>,
    pub focus: usize,
    /// The ring round the focused row shows once a key has been used.
    keys: bool,
    ring: Option<Shape>,
}

impl<A: Copy> Ui<A> {
    pub fn new(layer: Group) -> Self {
        Self {
            layer,
            root: Group::new().add_to(layer),
            hits: Vec::new(),
            slots: Vec::new(),
            focus: 0,
            keys: false,
            ring: None,
        }
    }

    /// Throws the screen away, ready for another to be built.
    pub fn reset(&mut self) {
        self.root.destroy_all();
        self.root = Group::new().add_to(self.layer);
        self.hits.clear();
        self.slots.clear();
        self.ring = None;
    }

    pub fn dim(&mut self, port: Rect, color: u32, alpha: f32) {
        Shape::new()
            .rect(port.x, port.y, port.width, port.height, 0.0)
            .fill(Color::hex(color).alpha(alpha))
            .add_to(self.root);
    }

    pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Color) -> Shape {
        Shape::new()
            .rect(x, y, w, h, radius)
            .fill(color)
            .add_to(self.root)
    }

    /// Words with their left end, middle or right end (`ax` 0, 0.5, 1) at `x`.
    pub fn text(&mut self, words: &str, x: f32, y: f32, size: f32, color: Color, ax: f32) -> Text {
        Text::new(words)
            .size(size)
            .color(color)
            .align(ax, 0.5)
            .add_to(self.root)
            .at(x, y)
    }

    pub fn title(&mut self, words: &str, x: f32, y: f32, size: f32) -> Words {
        Words::new(self.root, words, size, 0.18).at(x, y)
    }

    /// A button with its middle at `x`, `y`.
    pub fn button(&mut self, label: &str, x: f32, y: f32, w: f32, h: f32, act: A, color: u32) {
        let rect = Rect {
            x: x - w * 0.5,
            y: y - h * 0.5,
            width: w,
            height: h,
        };
        Shape::new()
            .rect(rect.x + 3.0, rect.y + 5.0, w, h, h * 0.28)
            .fill(Color::hex(INK).alpha(0.55))
            .add_to(self.root);
        Shape::new()
            .rect(rect.x, rect.y, w, h, h * 0.28)
            .fill(Color::hex(color))
            .add_to(self.root);
        let dark = color == 0xE8ECF1 || color == 0xF5C400;
        let ink = if dark { Color::hex(INK) } else { Color::WHITE };
        self.text(label, x, y, (h * 0.42).min(30.0), ink, 0.5);
        self.hits.push((rect, act));
        self.slots.push(Slot {
            rect,
            enter: Some(act),
            left: None,
            right: None,
        });
    }

    /// A row naming a choice, with an arrow each side to step through it.
    #[allow(clippy::too_many_arguments)]
    pub fn stepper(&mut self, label: &str, value: &str, x: f32, y: f32, w: f32, h: f32, prev: A, next: A) {
        let rect = Rect {
            x: x - w * 0.5,
            y: y - h * 0.5,
            width: w,
            height: h,
        };
        Shape::new()
            .rect(rect.x, rect.y, w, h, h * 0.24)
            .fill(Color::hex(PLATE).alpha(0.92))
            .add_to(self.root);
        self.text(label, rect.x + 22.0, y, h * 0.3, Color::hex(SOFT), 0.0);
        let room = w * 0.58;
        let middle = rect.x + w - room * 0.5 - 8.0;
        self.text(value, middle, y, h * 0.4, Color::WHITE, 0.5);
        for (way, act) in [(-1.0f32, prev), (1.0, next)] {
            let cx = middle + way * (room * 0.5 - h * 0.45);
            let r = h * 0.2;
            let mut arrow = Path::new();
            arrow.polygon(&[
                (cx - way * r * 0.6, y - r),
                (cx + way * r * 0.9, y),
                (cx - way * r * 0.6, y + r),
            ]);
            Shape::new()
                .path(&arrow)
                .fill(Color::hex(ACCENT))
                .add_to(self.root);
            self.hits.push((
                Rect {
                    x: cx - h * 0.62,
                    y: rect.y,
                    width: h * 1.24,
                    height: h,
                },
                act,
            ));
        }
        self.slots.push(Slot {
            rect,
            enter: Some(next),
            left: Some(prev),
            right: Some(next),
        });
    }

    /// A drawing by its name, `width` wide with its top left at `x`, `y`.
    pub fn art(&mut self, id: &str, x: f32, y: f32, width: f32) -> Option<Animation> {
        let node = Animation::load(id)?;
        let scale = width / node.size().0.max(1.0);
        Some(node.add_to(self.root).transform(Transform {
            a: scale,
            b: 0.0,
            c: 0.0,
            d: scale,
            tx: x,
            ty: y,
        }))
    }

    /// Anywhere on the stage, for screens that a tap anywhere moves on.
    pub fn anywhere(&mut self, port: Rect, act: A) {
        self.hits.insert(0, (port, act));
    }

    pub fn tap(&self, x: f32, y: f32) -> Option<A> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|&(_, act)| act)
    }

    /// Call once the screen is built, to mark the row the keys are on.
    pub fn done(&mut self) {
        self.focus = self.focus.min(self.slots.len().saturating_sub(1));
        self.mark();
    }

    fn mark(&mut self) {
        if let Some(ring) = self.ring.take() {
            ring.destroy();
        }
        if !self.keys {
            return;
        }
        if let Some(slot) = self.slots.get(self.focus) {
            let r = slot.rect;
            self.ring = Some(
                Shape::new()
                    .rect(r.x - 4.0, r.y - 4.0, r.width + 8.0, r.height + 8.0, r.height * 0.3)
                    .stroke(3.0, Color::WHITE)
                    .add_to(self.root),
            );
        }
    }

    pub fn key(&mut self, name: &str) -> Option<A> {
        if self.slots.is_empty() {
            return None;
        }
        let count = self.slots.len();
        let was_shown = self.keys;
        self.keys = true;
        let slot = &self.slots[self.focus.min(count - 1)];
        let act = match name {
            "ArrowUp" | "w" => {
                if was_shown {
                    self.focus = (self.focus + count - 1) % count;
                }
                None
            }
            "ArrowDown" | "s" => {
                if was_shown {
                    self.focus = (self.focus + 1) % count;
                }
                None
            }
            "ArrowLeft" | "a" => slot.left,
            "ArrowRight" | "d" => slot.right,
            "Enter" | " " => slot.enter,
            _ => None,
        };
        self.mark();
        act
    }
}
