//! Scripts for dotLottie, in Rust.
//!
//! A script is a type that is made once and then updated each frame:
//!
//! ```
//! use dotlottie_script::*;
//!
//! struct Badge {
//!     star: Shape,
//! }
//!
//! impl Script for Badge {
//!     fn init(stage: Size) -> Self {
//!         let star = Shape::new();
//!         star.star(5, 80.0, 40.0).fill(0xFFC828FF);
//!         star.set_position(stage.width / 2.0, stage.height / 2.0);
//!         root().add(&star);
//!         Badge { star }
//!     }
//!
//!     fn update(&mut self, delta: f32) {
//!         self.star.rotate_by(delta);
//!     }
//! }
//!
//! export!(Badge);
//! ```
//!
//! What each call does is in `script.wit`, which this has the names and the order of.
//! None of it costs more than that does: what is not one of its calls is made of them.

use std::cell::Cell;
use std::ops::Deref;

pub mod device;
mod inputs;
pub mod jobs;
mod message;
mod path;
mod random;
mod sound;
mod workers;

pub use device::{
    canvas_size, key_down, key_pressed, key_released, pointer, pointers, viewport, Event, Key,
    Modifiers, Pointer, BLUR, KEY_DOWN, KEY_UP, POINTER_CANCEL, POINTER_DOWN, POINTER_LEAVE,
    POINTER_MOVE, POINTER_UP, TEXT, WHEEL,
};
pub use inputs::{
    BooleanInput, ChoiceInput, ColorInput, NumberInput, NumbersInput, TextInput, TriggerInput,
};
pub use message::Message;
pub use path::Path;
pub use random::Random;
pub use sound::{Playback, Sound};
#[doc(hidden)]
pub use workers::message as answer_message;
pub use workers::{Work, Worker};

/// What `script.wit` has, as it is.
#[doc(hidden)]
pub mod raw {
    wit_bindgen::generate!({
        inline: "
            package dotlottie:all;
            world all {
                include dotlottie:script/script@0.1.0;
                include dotlottie:script/with-jobs@0.1.0;
                include dotlottie:script/with-workers@0.1.0;
            }
        ",
        path: "../../dotlottie-rs/wit",
        generate_all,
        pub_export_macro: true,
        export_macro_name: "export_raw",
    });
}

use raw::dotlottie::script::{animation, effects, picture, scene, shape, slots, text};

pub use animation::{Frames, Info};
pub use picture::Filter;
pub use raw::dotlottie::script::gpu;
pub use raw::dotlottie::script::paint::{Gradient, GradientStop, Spread};
pub use raw::dotlottie::script::system::{has, log, now, seed, Time};
pub use raw::dotlottie::script::types::{Affine, Point, Rect, Rgba, Size};
pub use scene::{Blend, Kind, Mask};
pub use shape::{Cap, FillRule, Join};
pub use slots::{Kind as SlotKind, SlotId};
pub use text::{LineMetrics, Wrap};

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl GradientStop {
    pub const fn new(offset: f32, color: Rgba) -> Self {
        Self { offset, color }
    }
}

/// What a script is. [`export!`] has the player run it.
pub trait Script: Sized + 'static {
    /// Composes what is there from the start, on a stage of that size.
    fn init(stage: Size) -> Self;

    /// Goes on by `delta` seconds.
    fn update(&mut self, delta: f32);
}

/// Makes a [`Script`] the one of this module.
#[macro_export]
macro_rules! export {
    ($script:ty) => {
        const _: () = {
            struct Exported;

            ::std::thread_local! {
                static SCRIPT: ::std::cell::RefCell<Option<$script>> =
                    const { ::std::cell::RefCell::new(None) };
            }

            impl $crate::raw::exports::dotlottie::script::lifecycle::Guest for Exported {
                fn init(stage: $crate::Size) {
                    let script = <$script as $crate::Script>::init(stage);
                    SCRIPT.set(Some(script));
                }

                fn update(delta: f32) {
                    $crate::device::step();
                    SCRIPT.with_borrow_mut(|script| {
                        if let Some(script) = script {
                            $crate::Script::update(script, delta);
                        }
                    });
                }
            }

            impl $crate::raw::exports::dotlottie::script::work::Guest for Exported {
                fn job(index: u32) {
                    $crate::jobs::job(index);
                }
            }

            impl $crate::raw::exports::dotlottie::script::inbox::Guest for Exported {
                fn message(message: ::std::vec::Vec<u8>) {
                    $crate::answer_message(message);
                }
            }

    $crate::raw::export_raw!(Exported with_types_in $crate::raw);
        };
    };
}

/// What all things on the stage have in common. One that is dropped stays where it is,
/// and out of reach, for as long as what it is in does.
pub struct Node {
    raw: scene::Node,
    /// As far as it was turned here, for [`Node::rotate_by`].
    rotation: Cell<f32>,
}

impl Node {
    fn new(kind: Kind) -> Self {
        Self::of(scene::Node::new(kind))
    }

    const fn of(raw: scene::Node) -> Self {
        Self {
            raw,
            rotation: Cell::new(0.0),
        }
    }

    fn copy(&self) -> Self {
        Self {
            raw: self.raw.duplicate(),
            rotation: self.rotation.clone(),
        }
    }

    /// What [`pick`] answers for it.
    pub fn id(&self) -> u32 {
        self.raw.id()
    }

    /// Takes it from where it is.
    pub fn detach(&self) {
        self.raw.detach();
    }

    pub fn set_position(&self, x: f32, y: f32) -> &Self {
        self.raw.set_position(Point { x, y });
        self
    }

    pub fn set_rotation(&self, radians: f32) -> &Self {
        self.rotation.set(radians);
        self.raw.set_rotation(radians);
        self
    }

    /// Turns it on by that much.
    pub fn rotate_by(&self, radians: f32) -> &Self {
        const TURN: f32 = std::f32::consts::TAU;

        let mut to = self.rotation.get() + radians;
        if to.abs() >= TURN {
            // Of a large number there are few bits left for what is added to it.
            to %= TURN;
        }
        self.set_rotation(to)
    }

    pub fn set_scale(&self, x: f32, y: f32) -> &Self {
        self.raw.set_scale(x, y);
        self
    }

    /// What it rotates and scales about.
    pub fn set_pivot(&self, x: f32, y: f32) -> &Self {
        self.raw.set_pivot(Point { x, y });
        self
    }

    /// Replaces the four above.
    pub fn set_transform(&self, matrix: Affine) -> &Self {
        self.rotation.set(0.0);
        self.raw.set_transform(matrix);
        self
    }

    pub fn set_opacity(&self, opacity: f32) -> &Self {
        self.raw.set_opacity(opacity);
        self
    }

    pub fn set_visible(&self, visible: bool) -> &Self {
        self.raw.set_visible(visible);
        self
    }

    pub fn set_blend(&self, blend: Blend) -> &Self {
        self.raw.set_blend(blend);
        self
    }

    /// Where the shape is, it is seen.
    pub fn set_clip(&self, shape: Option<&Shape>) -> &Self {
        self.raw.set_clip(shape.map(|shape| &shape.raw));
        self
    }

    pub fn set_mask(&self, source: Option<&Node>, mask: Mask) -> &Self {
        self.raw.set_mask(source.map(|source| &source.raw), mask);
        self
    }

    /// Where it is on the stage. `None` if nothing is in it.
    pub fn bounds(&self) -> Option<Rect> {
        self.raw.bounds()
    }

    /// Whether some of it is there, on the stage.
    pub fn contains(&self, at: Point) -> bool {
        self.raw.contains(at)
    }
}

/// Sets each node where the pair beside it says.
pub fn set_positions<N: Deref<Target = Node>>(nodes: &[N], places: &[[f32; 2]]) {
    for (node, [x, y]) in nodes.iter().zip(places) {
        node.set_position(*x, *y);
    }
}

/// The group that all is in.
pub fn root() -> Group {
    Group(Node::of(scene::root()))
}

/// The topmost of what is seen there, by its [`Node::id`].
pub fn pick(at: Point) -> Option<u32> {
    scene::pick(at)
}

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident)*) => {$(
        $(#[$doc])*
        pub struct $name(Node);

        impl $name {
            pub fn new() -> Self {
                Self(Node::new(Kind::$name))
            }

            /// A copy, with all that is in it, that is nowhere yet.
            pub fn duplicate(&self) -> Self {
                Self(self.0.copy())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }

        impl Deref for $name {
            type Target = Node;

            fn deref(&self) -> &Node {
                &self.0
            }
        }
    )*};
}

kinds! {
    /// Things that are drawn, moved and seen together.
    Group
    /// A path, with what it is filled and drawn with.
    Shape
    /// Some words, in a font of the .lottie or the one that is built in.
    Text
    /// An image of the .lottie, or one the script makes.
    Picture
    /// An animation of the .lottie.
    Animation
}

impl Group {
    /// Puts it over all that is in this.
    pub fn add(&self, child: &Node) -> &Self {
        self.0.raw.add(&child.raw);
        self
    }

    /// Puts it right under another that is in this.
    pub fn insert_before(&self, child: &Node, sibling: &Node) -> &Self {
        self.0.raw.insert_before(&child.raw, &sibling.raw);
        self
    }

    pub fn clear_effects(&self) -> &Self {
        effects::clear(&self.0.raw);
        self
    }

    pub fn blur(&self, sigma: f32) -> &Self {
        effects::blur(&self.0.raw, sigma);
        self
    }

    pub fn motion_blur(&self, distance: f32, radians: f32) -> &Self {
        effects::motion_blur(&self.0.raw, distance, radians);
        self
    }

    pub fn drop_shadow(&self, color: Rgba, radians: f32, distance: f32, sigma: f32) -> &Self {
        effects::drop_shadow(&self.0.raw, color, radians, distance, sigma);
        self
    }

    /// Has all of it in one colour.
    pub fn fill(&self, color: Rgba) -> &Self {
        effects::fill(&self.0.raw, color);
        self
    }

    pub fn tint(&self, black: Rgba, white: Rgba, intensity: f32) -> &Self {
        effects::tint(&self.0.raw, black, white, intensity);
        self
    }

    pub fn tritone(&self, shadow: Rgba, midtone: Rgba, highlight: Rgba, blend: f32) -> &Self {
        effects::tritone(&self.0.raw, shadow, midtone, highlight, blend);
        self
    }
}

impl Shape {
    /// Takes the path from it. The fill and the stroke stay.
    pub fn clear(&self) -> &Self {
        shape::clear(&self.0.raw);
        self
    }

    pub fn move_to(&self, x: f32, y: f32) -> &Self {
        shape::move_to(&self.0.raw, Point { x, y });
        self
    }

    pub fn line_to(&self, x: f32, y: f32) -> &Self {
        shape::line_to(&self.0.raw, Point { x, y });
        self
    }

    pub fn cubic_to(&self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) -> &Self {
        let [control1, control2] = [(x1, y1), (x2, y2)].map(|(x, y)| Point { x, y });
        shape::cubic_to(&self.0.raw, control1, control2, Point { x, y });
        self
    }

    pub fn close(&self) -> &Self {
        shape::close(&self.0.raw);
        self
    }

    pub fn rect(&self, x: f32, y: f32, width: f32, height: f32, radius: f32) -> &Self {
        let rect = Rect {
            x,
            y,
            width,
            height,
        };
        shape::rect(&self.0.raw, rect, radius);
        self
    }

    pub fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32) -> &Self {
        shape::ellipse(&self.0.raw, Point { x: cx, y: cy }, rx, ry);
        self
    }

    /// Adds a star about the origin, a tip of it upwards.
    pub fn star(&self, tips: u32, outer: f32, inner: f32) -> &Self {
        let turn = std::f32::consts::PI / tips as f32;
        for nth in 0..2 * tips {
            let radius = if nth % 2 == 0 { outer } else { inner };
            let (x, y) = (nth as f32 * turn).sin_cos();
            if nth == 0 {
                self.move_to(radius * x, -radius * y);
            } else {
                self.line_to(radius * x, -radius * y);
            }
        }
        if tips > 0 {
            self.close();
        }
        self
    }

    /// The whole path at once, which is the fastest way to give a long one. See
    /// [`Path`] to put one together.
    pub fn set_path(&self, verbs: &[u8], points: &[f32]) -> &Self {
        shape::set_path(&self.0.raw, verbs, points);
        self
    }

    pub fn fill(&self, color: Rgba) -> &Self {
        shape::fill(&self.0.raw, color);
        self
    }

    pub fn fill_gradient(&self, gradient: &Gradient) -> &Self {
        shape::fill_gradient(&self.0.raw, gradient);
        self
    }

    pub fn set_fill_rule(&self, rule: FillRule) -> &Self {
        shape::set_fill_rule(&self.0.raw, rule);
        self
    }

    pub fn stroke(&self, width: f32, color: Rgba) -> &Self {
        shape::stroke(&self.0.raw, width, color);
        self
    }

    pub fn stroke_gradient(&self, width: f32, gradient: &Gradient) -> &Self {
        shape::stroke_gradient(&self.0.raw, width, gradient);
        self
    }

    pub fn set_stroke_style(&self, cap: Cap, join: Join, miter_limit: f32) -> &Self {
        shape::set_stroke_style(&self.0.raw, cap, join, miter_limit);
        self
    }

    pub fn set_stroke_first(&self, first: bool) -> &Self {
        shape::set_stroke_first(&self.0.raw, first);
        self
    }

    pub fn set_dash(&self, pattern: &[f32], offset: f32) -> &Self {
        shape::set_dash(&self.0.raw, pattern, offset);
        self
    }

    pub fn set_trim(&self, begin: f32, end: f32, together: bool) -> &Self {
        shape::set_trim(&self.0.raw, begin, end, together);
        self
    }
}

impl Text {
    pub fn set_text(&self, text: &str) -> &Self {
        text::set_text(&self.0.raw, text);
        self
    }

    pub fn set_font(&self, name: &str, size: f32) -> &Self {
        text::set_font(&self.0.raw, name, size);
        self
    }

    pub fn fill(&self, color: Rgba) -> &Self {
        text::fill(&self.0.raw, color);
        self
    }

    pub fn fill_gradient(&self, gradient: &Gradient) -> &Self {
        text::fill_gradient(&self.0.raw, gradient);
        self
    }

    pub fn set_outline(&self, width: f32, color: Rgba) -> &Self {
        text::set_outline(&self.0.raw, width, color);
        self
    }

    pub fn set_italic(&self, shear: f32) -> &Self {
        text::set_italic(&self.0.raw, shear);
        self
    }

    pub fn set_spacing(&self, letter: f32, line: f32) -> &Self {
        text::set_spacing(&self.0.raw, letter, line);
        self
    }

    pub fn set_align(&self, x: f32, y: f32) -> &Self {
        text::set_align(&self.0.raw, x, y);
        self
    }

    pub fn set_box(&self, width: f32, height: f32, wrap: Wrap) -> &Self {
        text::set_box(&self.0.raw, Size { width, height }, wrap);
        self
    }

    pub fn line_count(&self) -> u32 {
        text::line_count(&self.0.raw)
    }

    pub fn measure(&self) -> Size {
        text::measure(&self.0.raw)
    }

    pub fn metrics(&self) -> LineMetrics {
        text::metrics(&self.0.raw)
    }
}

impl Picture {
    /// Whether there is such a one.
    pub fn load(&self, asset: &str) -> bool {
        picture::load(&self.0.raw, asset)
    }

    pub fn set_pixels(&self, width: u32, height: u32, rgba: &[u8]) -> &Self {
        picture::set_pixels(&self.0.raw, width, height, rgba);
        self
    }

    pub fn set_size(&self, width: f32, height: f32) -> &Self {
        picture::set_size(&self.0.raw, Size { width, height });
        self
    }

    /// Shows what is drawn on `surface`, now and later.
    pub fn show(&self, surface: &gpu::Surface) -> &Self {
        surface.show(&self.0.raw);
        self
    }

    /// None if it has no image yet.
    pub fn natural_size(&self) -> Option<Size> {
        picture::natural_size(&self.0.raw)
    }

    pub fn set_filter(&self, filter: Filter) -> &Self {
        picture::set_filter(&self.0.raw, filter);
        self
    }
}

impl Animation {
    /// What it is, if there is one of that id.
    pub fn load(&self, id: &str) -> Option<Info> {
        animation::load(&self.0.raw, id)
    }

    pub fn play(&self) -> &Self {
        animation::play(&self.0.raw);
        self
    }

    pub fn pause(&self) -> &Self {
        animation::pause(&self.0.raw);
        self
    }

    pub fn frame(&self) -> f32 {
        animation::frame(&self.0.raw)
    }

    pub fn set_frame(&self, frame: f32) -> &Self {
        animation::set_frame(&self.0.raw, frame);
        self
    }

    pub fn set_speed(&self, speed: f32) -> &Self {
        animation::set_speed(&self.0.raw, speed);
        self
    }

    pub fn set_looping(&self, looping: bool) -> &Self {
        animation::set_looping(&self.0.raw, looping);
        self
    }

    pub fn set_segment(&self, begin: f32, end: f32) -> &Self {
        animation::set_segment(&self.0.raw, begin, end);
        self
    }

    pub fn is_complete(&self) -> bool {
        animation::is_complete(&self.0.raw)
    }

    pub fn marker(&self, name: &str) -> Option<Frames> {
        animation::marker(&self.0.raw, name)
    }

    /// What the designer left open under that id, if it is of that kind.
    pub fn slot(&self, id: &str, kind: SlotKind) -> Option<SlotId> {
        slots::find(&self.0.raw, id, kind)
    }

    pub fn set_slot_color(&self, slot: SlotId, color: Rgba) -> &Self {
        slots::set_color(&self.0.raw, slot, color);
        self
    }

    pub fn set_slot_text(&self, slot: SlotId, text: &str) -> &Self {
        slots::set_text(&self.0.raw, slot, text);
        self
    }

    /// Whether there is such an image.
    pub fn set_slot_image(&self, slot: SlotId, asset: &str) -> bool {
        slots::set_image(&self.0.raw, slot, asset)
    }

    pub fn set_slot_number(&self, slot: SlotId, number: f32) -> &Self {
        slots::set_number(&self.0.raw, slot, number);
        self
    }

    pub fn set_slot_point(&self, slot: SlotId, x: f32, y: f32) -> &Self {
        slots::set_point(&self.0.raw, slot, Point { x, y });
        self
    }

    pub fn reset_slot(&self, slot: SlotId) -> &Self {
        slots::reset(&self.0.raw, slot);
        self
    }
}
