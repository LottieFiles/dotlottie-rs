//! The effects of `dotlottie-script/rust/examples`, without a script: the same source
//! with names that go straight to ThorVG, as someone would who wrote them in the app.
//!
//! What includes this is to have `extern crate self as dotlottie_script` and
//! `pub use native::*` at its root, as that is where an effect looks for the SDK.

#![allow(dead_code, clippy::new_without_default)]

use std::{cell::Cell, cell::RefCell, ops::Deref, ptr, rc::Rc};

use dotlottie_rs::script_bench::tvg::*;

#[path = "../../../dotlottie-script/rust/src/path.rs"]
mod path;
#[path = "../../../dotlottie-script/rust/src/random.rs"]
mod random;
pub use path::Path;
pub use random::Random;

macro_rules! export {
    ($effect:ident) => {
        /// The effect on a canvas of that size. ThorVG must be initialized, as it is
        /// while there is a `Player`.
        pub fn native(width: u32, height: u32) -> Box<dyn super::Drawn> {
            Box::new(super::Native::<$effect>::new(width, height))
        }
    };
}

#[path = "../../../dotlottie-script/rust/examples/explosion.rs"]
pub mod explosion;
#[path = "../../../dotlottie-script/rust/examples/fire.rs"]
pub mod fire;
#[path = "../../../dotlottie-script/rust/examples/light.rs"]
pub mod light;

pub type Rgba = u32;

#[derive(Clone, Copy)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

pub trait Script: Sized + 'static {
    fn init(stage: Size) -> Self;
    fn update(&mut self, delta: f32);
}

macro_rules! numbered {
    ($($name:ident: $of:ty { $($each:ident = $number:ident,)* })*) => {$(
        #[derive(Clone, Copy)]
        pub enum $name { $($each,)* }

        impl $name {
            const fn of(self) -> $of {
                match self { $(Self::$each => $number,)* }
            }
        }
    )*};
}

numbered! {
    Blend: Tvg_Blend_Method {
        Add = Tvg_Blend_Method_TVG_BLEND_METHOD_ADD,
        Screen = Tvg_Blend_Method_TVG_BLEND_METHOD_SCREEN,
    }
    Mask: Tvg_Mask_Method {
        Alpha = Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA,
    }
    Cap: Tvg_Stroke_Cap {
        Round = Tvg_Stroke_Cap_TVG_STROKE_CAP_ROUND,
    }
    Join: Tvg_Stroke_Join {
        Round = Tvg_Stroke_Join_TVG_STROKE_JOIN_ROUND,
    }
    FillRule: Tvg_Fill_Rule {
        EvenOdd = Tvg_Fill_Rule_TVG_FILL_RULE_EVEN_ODD,
    }
}

thread_local! {
    static ROOT: Cell<Tvg_Paint> = const { Cell::new(ptr::null_mut()) };
    /// Those ThorVG is to be given another matrix of, once a frame each.
    static MOVED: RefCell<Vec<Rc<Place>>> = const { RefCell::new(Vec::new()) };
}

struct Place {
    paint: Tvg_Paint,
    position: Cell<[f32; 2]>,
    scale: Cell<[f32; 2]>,
    rotation: Cell<f32>,
    is_moved: Cell<bool>,
    /// The numbers of the matrix ThorVG has. It draws anew what is given one, also if it
    /// is the same.
    given: Cell<[f32; 6]>,
}

impl Place {
    fn give(&self) {
        let ([x, y], [across, down]) = (self.position.get(), self.scale.get());
        let (sin, cos) = self.rotation.get().sin_cos();
        let (e11, e12, e21, e22) = (cos * across, -sin * down, sin * across, cos * down);
        if self.given.replace([e11, e12, x, e21, e22, y]) == [e11, e12, x, e21, e22, y] {
            return;
        }
        let matrix = Tvg_Matrix {
            e11,
            e12,
            e13: x,
            e21,
            e22,
            e23: y,
            e31: 0.0,
            e32: 0.0,
            e33: 1.0,
        };
        unsafe { tvg_paint_set_transform(self.paint, &matrix) };
    }
}

/// The paint is its scene's, and lives as long as the canvas.
pub struct Node(Rc<Place>);

impl Node {
    fn of(paint: Tvg_Paint) -> Self {
        Self(Rc::new(Place {
            paint,
            position: Cell::new([0.0; 2]),
            scale: Cell::new([1.0; 2]),
            rotation: Cell::new(0.0),
            is_moved: Cell::new(false),
            given: Cell::new([1.0, 0.0, 0.0, 0.0, 1.0, 0.0]),
        }))
    }

    fn moved(&self) -> &Self {
        if !self.0.is_moved.replace(true) {
            MOVED.with_borrow_mut(|moved| moved.push(self.0.clone()));
        }
        self
    }

    pub fn set_position(&self, x: f32, y: f32) -> &Self {
        self.0.position.set([x, y]);
        self.moved()
    }

    pub fn set_rotation(&self, radians: f32) -> &Self {
        self.0.rotation.set(radians);
        self.moved()
    }

    pub fn rotate_by(&self, radians: f32) -> &Self {
        self.set_rotation(self.0.rotation.get() + radians)
    }

    pub fn set_scale(&self, x: f32, y: f32) -> &Self {
        self.0.scale.set([x, y]);
        self.moved()
    }

    // SAFETY, of all here: a paint is alive, see `Node`, and ThorVG copies what it is
    // given but for the paints and gradients, which it takes.

    pub fn set_opacity(&self, opacity: f32) -> &Self {
        let opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        unsafe { tvg_paint_set_opacity(self.0.paint, opacity) };
        self
    }

    pub fn set_visible(&self, visible: bool) -> &Self {
        unsafe { tvg_paint_set_visible(self.0.paint, visible) };
        self
    }

    pub fn set_blend(&self, blend: Blend) -> &Self {
        unsafe { tvg_paint_set_blend_method(self.0.paint, blend.of()) };
        self
    }

    pub fn set_clip(&self, shape: Option<&Shape>) -> &Self {
        let clip = shape.map_or(ptr::null_mut(), |shape| shape.0 .0.paint);
        unsafe { tvg_paint_set_clip(self.0.paint, clip) };
        self
    }

    pub fn set_mask(&self, source: Option<&Node>, mask: Mask) -> &Self {
        let source = source.expect("an effect takes no mask away");
        unsafe { tvg_paint_set_mask_method(self.0.paint, source.0.paint, mask.of()) };
        self
    }
}

macro_rules! kinds {
    ($($name:ident = $new:ident,)*) => {$(
        pub struct $name(Node);

        impl $name {
            pub fn new() -> Self {
                Self(Node::of(unsafe { $new() }))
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
    Group = tvg_scene_new,
    Shape = tvg_shape_new,
}

pub fn root() -> Group {
    Group(Node::of(ROOT.get()))
}

impl Group {
    pub fn add(&self, child: &Node) -> &Self {
        unsafe { tvg_scene_add(self.0 .0.paint, child.0.paint) };
        self
    }

    pub fn blur(&self, sigma: f32) -> &Self {
        let (paint, sigma) = (self.0 .0.paint, f64::from(sigma));
        unsafe { tvg_scene_add_effect_gaussian_blur(paint, sigma, 0, 0, 50) };
        self
    }
}

impl Shape {
    fn paint(&self) -> Tvg_Paint {
        self.0 .0.paint
    }

    pub fn clear(&self) -> &Self {
        unsafe { tvg_shape_reset(self.paint()) };
        self
    }

    pub fn move_to(&self, x: f32, y: f32) -> &Self {
        unsafe { tvg_shape_move_to(self.paint(), x, y) };
        self
    }

    pub fn line_to(&self, x: f32, y: f32) -> &Self {
        unsafe { tvg_shape_line_to(self.paint(), x, y) };
        self
    }

    pub fn cubic_to(&self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) -> &Self {
        unsafe { tvg_shape_cubic_to(self.paint(), x1, y1, x2, y2, x, y) };
        self
    }

    pub fn close(&self) -> &Self {
        unsafe { tvg_shape_close(self.paint()) };
        self
    }

    pub fn rect(&self, x: f32, y: f32, width: f32, height: f32, radius: f32) -> &Self {
        unsafe { tvg_shape_append_rect(self.paint(), x, y, width, height, radius, radius, true) };
        self
    }

    pub fn ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32) -> &Self {
        unsafe { tvg_shape_append_circle(self.paint(), cx, cy, rx, ry, true) };
        self
    }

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
        self.close()
    }

    pub fn set_path(&self, verbs: &[u8], points: &[f32]) -> &Self {
        self.clear();
        if !verbs.is_empty() {
            let (count, points) = (points.len() as u32 / 2, points.as_ptr().cast());
            let (paint, verbs, of) = (self.paint(), verbs.as_ptr(), verbs.len() as u32);
            unsafe { tvg_shape_append_path(paint, verbs, of, points, count) };
        }
        self
    }

    pub fn fill(&self, color: Rgba) -> &Self {
        let [r, g, b, a] = color.to_be_bytes();
        unsafe { tvg_shape_set_fill_color(self.paint(), r, g, b, a) };
        self
    }

    pub fn fill_gradient(&self, gradient: &Gradient) -> &Self {
        unsafe { tvg_shape_set_gradient(self.paint(), tvg_gradient_duplicate(gradient.0)) };
        self
    }

    pub fn set_fill_rule(&self, rule: FillRule) -> &Self {
        unsafe { tvg_shape_set_fill_rule(self.paint(), rule.of()) };
        self
    }

    pub fn stroke(&self, width: f32, color: Rgba) -> &Self {
        let [r, g, b, a] = color.to_be_bytes();
        unsafe {
            tvg_shape_set_stroke_width(self.paint(), width);
            tvg_shape_set_stroke_color(self.paint(), r, g, b, a);
        }
        self
    }

    pub fn set_stroke_style(&self, cap: Cap, join: Join, miter_limit: f32) -> &Self {
        unsafe {
            tvg_shape_set_stroke_cap(self.paint(), cap.of());
            tvg_shape_set_stroke_join(self.paint(), join.of());
            tvg_shape_set_stroke_miterlimit(self.paint(), miter_limit);
        }
        self
    }

    pub fn set_trim(&self, begin: f32, end: f32, together: bool) -> &Self {
        unsafe { tvg_shape_set_trimpath(self.paint(), begin, end, together) };
        self
    }
}

pub struct Gradient(Tvg_Gradient);

impl Gradient {
    pub fn linear(x1: f32, y1: f32, x2: f32, y2: f32) -> Self {
        let gradient = unsafe { tvg_linear_gradient_new() };
        unsafe { tvg_linear_gradient_set(gradient, x1, y1, x2, y2) };
        Self(gradient)
    }

    pub fn radial(cx: f32, cy: f32, r: f32, fx: f32, fy: f32, fr: f32) -> Self {
        let gradient = unsafe { tvg_radial_gradient_new() };
        unsafe { tvg_radial_gradient_set(gradient, cx, cy, r, fx, fy, fr) };
        Self(gradient)
    }

    pub fn set_stops(&self, offsets: &[f32], colors: &[Rgba]) {
        let stops: Vec<_> = offsets
            .iter()
            .zip(colors)
            .map(|(&offset, color)| {
                let [r, g, b, a] = color.to_be_bytes();
                Tvg_Color_Stop { offset, r, g, b, a }
            })
            .collect();
        unsafe { tvg_gradient_set_color_stops(self.0, stops.as_ptr(), stops.len() as u32) };
    }
}

impl Drop for Gradient {
    fn drop(&mut self) {
        unsafe { tvg_gradient_del(self.0) };
    }
}

/// An effect that runs and is drawn with no script and no player.
pub trait Drawn {
    /// What is drawn after `delta` more seconds.
    fn frame(&mut self, delta: f32) -> &[u32];
}

struct Native<S> {
    effect: S,
    canvas: Tvg_Canvas,
    pixels: Vec<u32>,
}

impl<S: Script> Native<S> {
    fn new(width: u32, height: u32) -> Self {
        let mut pixels = vec![0_u32; (width * height) as usize];
        let canvas = unsafe {
            let canvas = tvg_swcanvas_create(Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT);
            let space = Tvg_Colorspace_TVG_COLORSPACE_ABGR8888;
            tvg_swcanvas_set_target(canvas, pixels.as_mut_ptr(), width, width, height, space);
            let root = tvg_scene_new();
            tvg_canvas_add(canvas, root);
            ROOT.set(root);
            canvas
        };
        let stage = Size {
            width: width as f32,
            height: height as f32,
        };
        Self {
            effect: S::init(stage),
            canvas,
            pixels,
        }
    }
}

impl<S: Script> Drawn for Native<S> {
    fn frame(&mut self, delta: f32) -> &[u32] {
        self.effect.update(delta);
        MOVED.with_borrow_mut(|moved| {
            for place in moved.drain(..) {
                place.is_moved.set(false);
                place.give();
            }
        });
        unsafe {
            tvg_canvas_update(self.canvas);
            tvg_canvas_draw(self.canvas, true);
            tvg_canvas_sync(self.canvas);
        }
        &self.pixels
    }
}

impl<S> Drop for Native<S> {
    fn drop(&mut self) {
        MOVED.with_borrow_mut(Vec::clear);
        unsafe { tvg_canvas_destroy(self.canvas) };
    }
}
