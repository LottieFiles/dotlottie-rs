//! What all that is drawn is made with. The colors of the game are written as 0xRRGGBB.

use std::ops::Deref;

use dotlottie_script::*;

pub const WHITE: Rgba = 0xFFFF_FFFF;

/// A color as the player takes it.
pub const fn hex(rgb: u32) -> Rgba {
    rgb << 8 | 0xFF
}

/// One that is seen through, from 0 to 1.
pub fn faded(rgb: u32, alpha: f32) -> Rgba {
    rgb << 8 | (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u32
}

fn each(rgb: u32, change: impl Fn(f32, u32) -> f32) -> u32 {
    [16, 8, 0]
        .map(|shift| {
            let part = change((rgb >> shift & 255) as f32, shift);

            ((part + 0.5).clamp(0.0, 255.0) as u32) << shift
        })
        .into_iter()
        .sum()
}

/// From the first color at 0 to the other at 1.
pub fn mix(from: u32, to: u32, t: f32) -> u32 {
    each(from, |part, shift| {
        part + ((to >> shift & 255) as f32 - part) * t.clamp(0.0, 1.0)
    })
}

/// A color in so much light, where 1 leaves it as it is.
pub fn lit(rgb: u32, light: f32) -> u32 {
    each(rgb, |part, _| part * light)
}

/// Puts a node in a group, over all that is there.
pub fn put<N: Deref<Target = Node>>(on: &Group, node: N) -> N {
    on.add(&node);
    node
}

pub fn filled(on: &Group, color: Rgba) -> Shape {
    let shape = put(on, Shape::new());
    shape.fill(color);
    shape
}

/// Gives a gradient its colors, each with where it is, from 0 to 1.
pub fn ramp(gradient: Gradient, stops: &[(f32, Rgba)]) -> Gradient {
    let stops = stops.iter().copied();
    let stops = stops.map(|(offset, color)| GradientStop::new(offset, color));
    gradient.set_stops(&stops.collect::<Vec<_>>());
    gradient
}

/// One that goes from the first height to the other.
pub fn downwards(top: f32, bottom: f32, stops: &[(f32, Rgba)]) -> Gradient {
    ramp(
        Gradient::linear(Point::new(0.0, top), Point::new(0.0, bottom)),
        stops,
    )
}

/// The circle of radius 1, of a color that fades out towards its edge. It is put where it is by
/// its transform alone, so nothing of it is made anew.
pub fn glow(on: &Group, rgb: u32, alpha: f32) -> Shape {
    let shape = put(on, Shape::new());
    let middle = Point::new(0.0, 0.0);
    // As light falls off, not evenly.
    let stops = [
        (0.0, 1.0),
        (0.25, 0.8),
        (0.5, 0.42),
        (0.75, 0.13),
        (1.0, 0.0),
    ]
    .map(|(at, part)| (at, faded(rgb, alpha * part)));
    shape
        .ellipse(0.0, 0.0, 1.0, 1.0)
        .fill_gradient(&ramp(Gradient::radial(middle, 1.0, middle, 0.0), &stops));
    shape
}

/// The fonts of the game: what is read is in the one, and what is shouted in the other.
const PLAIN: &str = "kanit-semibold";
const LOUD: &str = "kanit-black-italic";

/// Words whose middle is where they are put.
pub fn words(on: &Group, words: &str, size: f32, color: Rgba) -> Text {
    let text = put(on, Text::new());
    text.set_text(words)
        .set_font(PLAIN, size)
        .fill(color)
        .set_align(0.5, 0.5);
    text
}

/// The same for titles and numbers.
pub fn loud(on: &Group, says: &str, size: f32, color: Rgba) -> Text {
    let text = words(on, says, size, color);
    text.set_font(LOUD, size);
    text
}

/// One of the animations of the file.
pub struct Art {
    node: Animation,
    pub info: Info,
}

impl Art {
    pub fn load(on: &Group, id: &str) -> Option<Self> {
        let node = Animation::new();
        let info = node.load(id)?;

        Some(Self {
            node: put(on, node),
            info,
        })
    }

    /// Fills a slot that its designer left open.
    pub fn paint(&self, slot: &str, rgb: u32) {
        if let Some(slot) = self.node.slot(slot, SlotKind::Color) {
            self.node.set_slot_color(slot, hex(rgb));
        }
    }

    /// Plays it over and over.
    pub fn run(&self) {
        self.node.set_looping(true).play();
    }
}

impl Deref for Art {
    type Target = Animation;

    fn deref(&self) -> &Animation {
        &self.node
    }
}

pub fn center(rect: &Rect) -> (f32, f32) {
    (rect.x + rect.width / 2.0, rect.y + rect.height / 2.0)
}

pub fn holds(rect: &Rect, x: f32, y: f32) -> bool {
    (rect.x..rect.x + rect.width).contains(&x) && (rect.y..rect.y + rect.height).contains(&y)
}

/// Adds a closed outline to a path.
pub fn polygon(path: &mut Path, points: &[(f32, f32)]) {
    for (nth, &(x, y)) in points.iter().enumerate() {
        if nth == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    if !points.is_empty() {
        path.close();
    }
}

/// Adds an outline with round corners.
pub fn rounded(path: &mut Path, corners: &[(f32, f32)], radius: f32) {
    let count = corners.len();
    for (nth, &(x, y)) in corners.iter().enumerate() {
        // Where the curve starts or ends, and what bends it there.
        let toward = |(to_x, to_y): (f32, f32)| {
            let (dx, dy) = (to_x - x, to_y - y);
            let by = (radius / dx.hypot(dy).max(0.001)).min(0.5);
            let at = |by: f32| (x + dx * by, y + dy * by);

            (at(by), at(by * 0.45))
        };
        let (start, first) = toward(corners[(nth + count - 1) % count]);
        let (end, second) = toward(corners[(nth + 1) % count]);
        if nth == 0 {
            path.move_to(start.0, start.1);
        } else {
            path.line_to(start.0, start.1);
        }
        path.cubic_to(first.0, first.1, second.0, second.1, end.0, end.1);
    }
    path.close();
}

/// How far to the right what leans goes for each unit up.
const LEAN: f32 = 0.2;

/// The corners of a box that leans about that height.
pub fn leaning(rect: &Rect, about: f32) -> [(f32, f32); 4] {
    let at = |x: f32, y: f32| (x + (about - y) * LEAN, y);
    let (right, bottom) = (rect.x + rect.width, rect.y + rect.height);

    [
        at(rect.x, rect.y),
        at(right, rect.y),
        at(right, bottom),
        at(rect.x, bottom),
    ]
}

/// A shape with that outline and round corners.
pub fn plate(on: &Group, corners: &[(f32, f32)], radius: f32) -> Shape {
    let shape = put(on, Shape::new());
    let mut path = Path::new();
    rounded(&mut path, corners, radius);
    path.give_to(&shape);
    shape
}

/// A color as it is on what is a little round: lighter at the top.
pub fn sheen(rgb: u32, top: f32, bottom: f32) -> Gradient {
    downwards(
        top,
        bottom,
        &[
            (0.0, hex(mix(rgb, 0xFFFFFF, 0.2))),
            (0.5, hex(rgb)),
            (1.0, hex(mix(rgb, 0x0B1220, 0.26))),
        ],
    )
}
