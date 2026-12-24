//! What the menus are made of: panels, words, buttons and rows that step
//! through choices. A screen is built whole and thrown away whole.

use dotlottie_script::*;

use super::parts::{
    downwards, faded, filled, hex, holds, leaning, loud, plate, polygon, put, rounded, sheen,
    words, Art, WHITE,
};

pub const INK: u32 = 0x0B1220;
pub const PLATE: u32 = 0x18222F;
pub const ACCENT: u32 = 0xFF7A1A;
pub const BLUE: u32 = 0x2B6CF6;
pub const SOFT: u32 = 0xA9B6C6;
/// What is light enough to have dark words on it.
pub const LIGHT: [u32; 2] = [0xE8ECF1, 0xF5C400];

/// Words with a dark copy just behind them, to read over anything.
pub struct Words {
    shade: Text,
    face: Text,
    drop: f32,
}

impl Words {
    pub fn new(on: &Group, says: &str, size: f32) -> Self {
        let [shade, face] = [faded(INK, 0.85), WHITE].map(|color| loud(on, says, size, color));

        Self {
            shade,
            face,
            drop: (size * 0.06).clamp(1.5, 6.0),
        }
    }

    fn both(&self, change: impl Fn(&Text)) -> &Self {
        change(&self.shade);
        change(&self.face);
        self
    }

    pub fn width(&self) -> f32 {
        self.face.measure().width
    }

    pub fn set_align(&self, x: f32, y: f32) -> &Self {
        self.both(|text| {
            text.set_align(x, y);
        })
    }

    pub fn set_text(&self, says: &str) -> &Self {
        self.both(|text| {
            text.set_text(says);
        })
    }

    pub fn fill(&self, color: Rgba) -> &Self {
        self.face.fill(color);
        self
    }

    pub fn set_position(&self, x: f32, y: f32) -> &Self {
        self.place(x, y, 1.0)
    }

    pub fn place(&self, x: f32, y: f32, scale: f32) -> &Self {
        let drop = self.drop * scale;
        self.shade.set_position(x + drop * 0.7, y + drop);
        self.face.set_position(x, y);
        self.both(|text| {
            text.set_scale(scale, scale);
        })
    }

    pub fn set_opacity(&self, opacity: f32) -> &Self {
        self.both(|text| {
            text.set_opacity(opacity);
        })
    }

    pub fn set_visible(&self, visible: bool) -> &Self {
        self.both(|text| {
            text.set_visible(visible);
        })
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
    ring: Shape,
}

impl<A: Copy> Ui<A> {
    pub fn new(layer: Group) -> Self {
        Self {
            root: put(&layer, Group::new()),
            layer,
            hits: Vec::new(),
            slots: Vec::new(),
            focus: 0,
            keys: false,
            ring: Shape::new(),
        }
    }

    /// Throws the screen away, ready for another to be built.
    pub fn reset(&mut self) {
        self.root.detach();
        self.root = put(&self.layer, Group::new());
        self.ring = Shape::new();
        self.hits.clear();
        self.slots.clear();
    }

    /// Darkens what is behind the screen, the most where the words are.
    pub fn dim(&mut self, port: Rect, color: u32, alpha: f32) {
        let part = |by: f32| faded(color, (alpha * by).min(1.0));
        let stops = [(0.0, part(1.5)), (0.45, part(0.85)), (1.0, part(1.6))];
        put(&self.root, Shape::new())
            .rect(port.x, port.y, port.width, port.height, 0.0)
            .fill_gradient(&downwards(port.y, port.y + port.height, &stops));
    }

    /// What words and numbers lie on.
    pub fn card(&mut self, x: f32, y: f32, w: f32, h: f32) {
        let card = put(&self.root, Shape::new());
        let stops = [(0.0, faded(0x2A3B50, 0.95)), (1.0, faded(0x111924, 0.95))];
        card.rect(x, y, w, h, 16.0)
            .fill_gradient(&downwards(y, y + h, &stops))
            .stroke(1.5, faded(0xFFFFFF, 0.14));
    }

    /// What can be pressed: it leans, and is lit from above.
    fn slab(&mut self, rect: &Rect, color: u32) {
        let Rect {
            x,
            y,
            width,
            height,
        } = *rect;
        let middle = y + height * 0.5;
        let radius = height * 0.16;
        let below = Rect {
            y: y + height * 0.1,
            ..*rect
        };
        let shade = plate(&self.root, &leaning(&below, middle), radius);
        shade.fill(faded(INK, 0.55));
        let face = plate(&self.root, &leaning(rect, middle), radius);
        face.fill_gradient(&sheen(color, y, y + height));
        let shine = Rect {
            x: x + 4.0,
            y: y + 3.0,
            width: width - 8.0,
            height: height * 0.4,
        };
        plate(&self.root, &leaning(&shine, middle), radius * 0.7).fill(faded(0xFFFFFF, 0.13));
    }

    pub fn panel(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) -> Shape {
        let panel = filled(&self.root, color);
        panel.rect(x, y, w, h, radius);
        panel
    }

    /// Words with their left end, middle or right end (`ax` 0, 0.5, 1) at `x`.
    pub fn text(&mut self, says: &str, x: f32, y: f32, size: f32, color: Rgba, ax: f32) -> Text {
        let text = words(&self.root, says, size, color);
        text.set_align(ax, 0.5).set_position(x, y);
        text
    }

    /// Words that can be read over anything.
    pub fn shout(&mut self, says: &str, x: f32, y: f32, size: f32) -> Words {
        let words = Words::new(&self.root, says, size);
        words.set_position(x, y);
        words
    }

    /// A color to choose.
    pub fn swatch(&mut self, rect: Rect, color: u32, is_chosen: bool, act: A) {
        let middle = rect.y + rect.height * 0.5;
        let chip = plate(&self.root, &leaning(&rect, middle), 5.0);
        chip.fill_gradient(&sheen(color, rect.y, rect.y + rect.height));
        if is_chosen {
            chip.stroke(3.0, WHITE);
        }
        self.hits.push((rect, act));
    }

    /// Words over all else on the screen, with a line under them.
    pub fn title(&mut self, says: &str, x: f32, y: f32, size: f32) -> Words {
        let title = self.shout(says, x, y, size);
        let wide = title.width();
        let top = y + size * 0.56;
        for (left, width) in [(-0.5, 0.42), (-0.05, 0.05), (0.03, 0.02)] {
            let line = Rect {
                x: x + wide * left,
                y: top,
                width: wide * width,
                height: size * 0.09,
            };
            plate(&self.root, &leaning(&line, top), 1.0).fill(hex(ACCENT));
        }
        title
    }

    /// A button with its middle at `x`, `y`.
    #[allow(clippy::too_many_arguments)]
    pub fn button(&mut self, label: &str, x: f32, y: f32, w: f32, h: f32, act: A, color: u32) {
        let rect = Rect {
            x: x - w * 0.5,
            y: y - h * 0.5,
            width: w,
            height: h,
        };
        self.slab(&rect, color);
        let ink = if LIGHT.contains(&color) {
            hex(INK)
        } else {
            WHITE
        };
        loud(&self.root, label, (h * 0.47).min(34.0), ink).set_position(x, y);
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
    pub fn stepper(
        &mut self,
        label: &str,
        value: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        prev: A,
        next: A,
    ) {
        let rect = Rect {
            x: x - w * 0.5,
            y: y - h * 0.5,
            width: w,
            height: h,
        };
        let stops = [(0.0, faded(0x2F4259, 0.96)), (1.0, faded(PLATE, 0.96))];
        plate(&self.root, &leaning(&rect, y), h * 0.16)
            .fill_gradient(&downwards(rect.y, rect.y + h, &stops))
            .stroke(1.5, faded(0xFFFFFF, 0.12));
        let edge = Rect {
            x: rect.x + 8.0,
            y: rect.y + h * 0.22,
            width: 5.0,
            height: h * 0.56,
        };
        plate(&self.root, &leaning(&edge, y), 1.5).fill(hex(ACCENT));
        self.text(label, rect.x + 30.0, y, h * 0.29, hex(SOFT), 0.0);
        let room = w * 0.58;
        let middle = rect.x + w - room * 0.5 - 8.0;
        loud(&self.root, value, h * 0.42, WHITE).set_position(middle, y);
        for (way, act) in [(-1.0f32, prev), (1.0, next)] {
            let cx = middle + way * (room * 0.5 - h * 0.45);
            let r = h * 0.2;
            let mut arrow = Path::new();
            polygon(
                &mut arrow,
                &[
                    (cx - way * r * 0.6, y - r),
                    (cx + way * r * 0.9, y),
                    (cx - way * r * 0.6, y + r),
                ],
            );
            arrow.give_to(&filled(&self.root, hex(ACCENT)));
            let hit = Rect {
                x: cx - h * 0.62,
                y: rect.y,
                width: h * 1.24,
                height: h,
            };
            self.hits.push((hit, act));
        }
        self.slots.push(Slot {
            rect,
            enter: Some(next),
            left: Some(prev),
            right: Some(next),
        });
    }

    /// A drawing by its name, `width` wide with its top left at `x`, `y`.
    pub fn art(&mut self, id: &str, x: f32, y: f32, width: f32) -> Option<Art> {
        let art = Art::load(&self.root, id)?;
        let scale = width / art.info.width.max(1.0);
        art.set_position(x, y).set_scale(scale, scale);
        Some(art)
    }

    /// Anywhere on the stage, for screens that a tap anywhere moves on.
    pub fn anywhere(&mut self, port: Rect, act: A) {
        self.hits.insert(0, (port, act));
    }

    pub fn tap(&self, x: f32, y: f32) -> Option<A> {
        let mut hits = self.hits.iter().rev();

        hits.find(|(rect, _)| holds(rect, x, y))
            .map(|&(_, act)| act)
    }

    /// Call once the screen is built, to mark the row the keys are on.
    pub fn done(&mut self) {
        self.focus = self.focus.min(self.slots.len().saturating_sub(1));
        self.ring.stroke(3.0, WHITE);
        self.root.add(&self.ring);
        self.mark();
    }

    fn mark(&self) {
        self.ring.clear();
        if let Some(slot) = self.slots.get(self.focus).filter(|_| self.keys) {
            let r = slot.rect;
            let around = Rect {
                x: r.x - 5.0,
                y: r.y - 5.0,
                width: r.width + 10.0,
                height: r.height + 10.0,
            };
            let mut path = Path::new();
            rounded(
                &mut path,
                &leaning(&around, r.y + r.height * 0.5),
                r.height * 0.2,
            );
            path.give_to(&self.ring);
        }
    }

    /// What the keys that went down since the last frame do.
    pub fn keys(&mut self) -> Option<A> {
        let is = |keys: &[Key]| keys.iter().any(|&key| key_pressed(key));
        let step = i32::from(is(&[Key::Down, Key::S])) - i32::from(is(&[Key::Up, Key::W]));
        let count = self.slots.len();
        let slot = self.slots.get(self.focus)?;
        let act = if is(&[Key::Left, Key::A]) {
            slot.left
        } else if is(&[Key::Right, Key::D]) {
            slot.right
        } else if is(&[Key::Enter, Key::Space]) {
            slot.enter
        } else {
            None
        };
        if step != 0 || act.is_some() {
            // The first one only shows where it is.
            if self.keys {
                self.focus = (self.focus as i32 + step).rem_euclid(count as i32) as usize;
            }
            self.keys = true;
            self.mark();
        }

        act
    }
}
