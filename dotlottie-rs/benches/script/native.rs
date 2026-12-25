//! The effects of `dotlottie-script/rust/examples`, without a script: the same source
//! with names that go straight to ThorVG, as someone would who wrote them in the app.
//!
//! What includes this is to have `extern crate self as dotlottie_script` and
//! `pub use native::*` at its root, as that is where an effect looks for the SDK.

#![allow(dead_code, clippy::duplicate_mod, clippy::new_without_default)]

use std::{
    cell::{Cell, RefCell},
    ffi::CString,
    marker::PhantomData,
    ops::Deref,
    ptr,
    rc::Rc,
    sync::mpsc,
    thread,
};

use dotlottie_rs::script_bench::tvg::*;

#[path = "../../../dotlottie-script/rust/src/device.rs"]
#[allow(unused_imports)]
mod device;
#[path = "../../../dotlottie-script/rust/src/message.rs"]
mod message;
#[path = "../../../dotlottie-script/rust/src/path.rs"]
mod path;
#[path = "../../../dotlottie-script/rust/src/random.rs"]
mod random;
pub use device::{canvas_size, key_down, key_pressed, pointer, viewport, Key, Pointer};
pub use message::Message;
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
#[path = "../../../dotlottie-script/rust/examples/glide/lib.rs"]
pub mod glide;
#[path = "../../../dotlottie-script/rust/examples/ink/lib.rs"]
pub mod ink;
#[path = "../../../dotlottie-script/rust/examples/light.rs"]
pub mod light;
#[path = "../../../dotlottie-script/rust/examples/marbles/lib.rs"]
pub mod marbles;
#[path = "../../../dotlottie-script/rust/examples/particles/lib.rs"]
pub mod particles;

pub type Rgba = u32;

#[derive(Clone, Copy)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy)]
pub struct GradientStop {
    pub offset: f32,
    pub color: Rgba,
}

impl GradientStop {
    pub const fn new(offset: f32, color: Rgba) -> Self {
        Self { offset, color }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub width: f32,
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
        Butt = Tvg_Stroke_Cap_TVG_STROKE_CAP_BUTT,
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
    pivot: Cell<[f32; 2]>,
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
        let [px, py] = self.pivot.get();
        let (x, y) = (x + px - e11 * px - e12 * py, y + py - e21 * px - e22 * py);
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
            pivot: Cell::new([0.0; 2]),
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

    pub fn set_pivot(&self, x: f32, y: f32) -> &Self {
        self.0.pivot.set([x, y]);
        self.moved()
    }

    /// It is not drawn any more.
    pub fn detach(&self) {
        self.set_visible(false);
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
    Text = tvg_text_new,
}

/// Of the script's calls, those that the examples make, each the calls of ThorVG that the
/// player makes for it.
impl Text {
    pub fn set_font(&self, _: &str, size: f32) -> &Self {
        // In points, and by the name that the player has for its own.
        unsafe {
            tvg_text_set_font(self.0 .0.paint, c"default".as_ptr());
            tvg_text_set_size(self.0 .0.paint, size * 0.75);
        }
        self
    }

    pub fn fill(&self, color: Rgba) -> &Self {
        let [r, g, b, _] = color.to_be_bytes();
        unsafe { tvg_text_set_color(self.0 .0.paint, r, g, b) };
        self
    }

    pub fn set_outline(&self, width: f32, color: Rgba) -> &Self {
        let [r, g, b, _] = color.to_be_bytes();
        unsafe { tvg_text_set_outline(self.0 .0.paint, width, r, g, b) };
        self
    }

    pub fn set_align(&self, x: f32, y: f32) -> &Self {
        unsafe { tvg_text_align(self.0 .0.paint, x, y) };
        self
    }

    pub fn set_text(&self, text: &str) -> &Self {
        let text = CString::new(text).expect("no text has a 0 in it");
        unsafe { tvg_text_set_text(self.0 .0.paint, text.as_ptr()) };
        self
    }
}

/// Its paint is a scene, of the picture that has the pixels of the last frame.
pub struct Picture {
    node: Node,
    of: Cell<Tvg_Paint>,
    size: Cell<[f32; 2]>,
}

impl Picture {
    pub fn new() -> Self {
        Self {
            node: Node::of(unsafe { tvg_scene_new() }),
            of: Cell::new(ptr::null_mut()),
            size: Cell::new([0.0; 2]),
        }
    }

    pub fn set_size(&self, width: f32, height: f32) -> &Self {
        self.size.set([width, height]);
        self
    }

    /// ThorVG draws them from where they are, so they are not copied: an effect has them
    /// until the next frame, when it gives them again.
    pub fn set_pixels(&self, width: u32, height: u32, rgba: &[u8]) -> &Self {
        assert_eq!(rgba.len() as u32, 4 * width * height);
        let [wide, high] = self.size.get();
        let matrix = Tvg_Matrix {
            e11: wide / width as f32,
            e12: 0.0,
            e13: 0.0,
            e21: 0.0,
            e22: high / height as f32,
            e23: 0.0,
            e31: 0.0,
            e32: 0.0,
            e33: 1.0,
        };
        unsafe {
            // It knows pixels by where they are, so what had them is let go of first.
            let before = self.of.replace(ptr::null_mut());
            if !before.is_null() {
                tvg_scene_remove(self.node.0.paint, before);
            }
            let paint = tvg_picture_new();
            let space = Tvg_Colorspace_TVG_COLORSPACE_ABGR8888S;
            let pixels = rgba.as_ptr().cast();
            tvg_picture_load_pixels(paint, pixels, width, width, height, space, true);
            tvg_paint_set_transform(paint, &matrix);
            tvg_scene_add(self.node.0.paint, paint);
            self.of.set(paint);
        }
        self
    }
}

impl Deref for Picture {
    type Target = Node;

    fn deref(&self) -> &Node {
        &self.node
    }
}

/// What the player tells a script of keys and pointers, where `device.rs` looks for it.
pub mod raw {
    pub mod dotlottie {
        pub mod script {
            pub mod device {
                use std::cell::RefCell;

                /// None are held.
                #[derive(Clone, Copy)]
                pub struct Modifiers;

                impl Modifiers {
                    pub const fn empty() -> Self {
                        Self
                    }
                }

                #[derive(Clone, Copy)]
                pub struct Event {
                    pub kind: u8,
                    pub modifiers: Modifiers,
                    pub pointer: u16,
                    pub code: u32,
                    pub position: crate::Point,
                    pub movement: crate::Point,
                    pub pressure: f32,
                    pub age: f32,
                }

                thread_local! {
                    pub static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
                }

                pub fn event_at(nth: u32) -> Option<Event> {
                    EVENTS.with_borrow(|events| events.get(nth as usize).copied())
                }

                // The stage of every demo, and a pixel for each of its units.
                pub fn viewport() -> crate::Rect {
                    crate::Rect { width: 1280.0 }
                }

                pub fn canvas_size() -> crate::Size {
                    crate::Size {
                        width: 1280.0,
                        height: 720.0,
                    }
                }
            }
        }
    }
}

/// As an app has work done on every core: some threads that wait for it.
pub mod jobs {
    use std::{
        mem::transmute,
        sync::{
            atomic::{AtomicU32, AtomicUsize, Ordering},
            Condvar, Mutex, OnceLock,
        },
        thread,
    };

    /// How many threads there are, with the one that asks.
    pub static THREADS: AtomicU32 = AtomicU32::new(8);
    /// As many as `jobs::run` of a script splits its items in.
    const PARTS: usize = 32;

    #[derive(Clone, Copy)]
    struct Round {
        part: &'static (dyn Fn(usize) + Sync),
        parts: usize,
    }

    #[derive(Default)]
    struct Pool {
        /// The number of the round, what it is, and how many threads are to be in it still,
        /// or are.
        round: Mutex<(u64, Option<Round>, u32, u32)>,
        wake: Condvar,
        done: Condvar,
        next: AtomicUsize,
    }

    static POOL: OnceLock<Pool> = OnceLock::new();

    impl Pool {
        fn work(&self, round: Round) {
            loop {
                let nth = self.next.fetch_add(1, Ordering::Relaxed);
                if nth >= round.parts {
                    return;
                }
                (round.part)(nth);
            }
        }

        fn wait(&self) {
            let mut seen = 0;
            let mut state = self.round.lock().unwrap();
            loop {
                match *state {
                    (number, Some(round), open @ 1.., _) if number != seen => {
                        seen = number;
                        (state.2, state.3) = (open - 1, state.3 + 1);
                        drop(state);
                        self.work(round);
                        state = self.round.lock().unwrap();
                        state.3 -= 1;
                        if state.3 == 0 {
                            self.done.notify_one();
                        }
                    }
                    _ => state = self.wake.wait(state).unwrap(),
                }
            }
        }
    }

    struct Items<T>(*mut T);

    unsafe impl<T: Send> Sync for Items<T> {}

    impl<T> Items<T> {
        /// # Safety
        /// It is one of them, and no other has it.
        #[allow(clippy::mut_from_ref)]
        unsafe fn at(&self, nth: usize) -> &mut T {
            unsafe { &mut *self.0.add(nth) }
        }
    }

    pub fn run<T: Send>(items: &mut [T], each: impl Fn(usize, &mut T) + Sync) {
        let len = items.len();
        let parts = len.min(PARTS);
        let items = Items(items.as_mut_ptr());
        let part = |part: usize| {
            for nth in part * len / parts..(part + 1) * len / parts {
                // SAFETY: the parts are next to each other.
                each(nth, unsafe { items.at(nth) });
            }
        };
        let others = THREADS.load(Ordering::Relaxed).max(1) - 1;
        if others == 0 {
            return (0..parts).for_each(part);
        }
        let pool = POOL.get_or_init(|| {
            for _ in 0..others {
                thread::spawn(|| POOL.wait().wait());
            }

            Pool::default()
        });
        let part: &(dyn Fn(usize) + Sync) = &part;
        // SAFETY: it is waited for below that none has it any more.
        let part = unsafe { transmute::<&(dyn Fn(usize) + Sync), &'static _>(part) };
        let round = Round { part, parts };
        let mut state = pool.round.lock().unwrap();
        pool.next.store(0, Ordering::Relaxed);
        *state = (state.0 + 1, Some(round), others, 0);
        drop(state);
        pool.wake.notify_all();
        pool.work(round);
        let mut state = pool.round.lock().unwrap();
        // Who comes only now has nothing left to do.
        state.2 = 0;
        while state.3 > 0 {
            state = pool.done.wait(state).unwrap();
        }
        state.1 = None;
    }
}

pub trait Work: Default + 'static {
    type Message: Message;
    type Answer: Message;

    fn message(&mut self, message: Self::Message) -> Self::Answer;
}

/// A thread that is sent messages, as bytes: so an effect can hand it what it keeps.
pub struct Worker<W> {
    to: mpsc::Sender<Vec<u8>>,
    from: mpsc::Receiver<Vec<u8>>,
    waits: Cell<u32>,
    work: PhantomData<fn() -> W>,
}

impl<W: Work> Worker<W> {
    pub fn new() -> Self {
        let (to, messages) = mpsc::channel::<Vec<u8>>();
        let (answers, from) = mpsc::channel();
        thread::spawn(move || {
            let mut work = W::default();
            for message in messages {
                let message = W::Message::read(&mut &message[..]).expect("it was written");
                let mut answer = Vec::new();
                work.message(message).write(&mut answer);
                if answers.send(answer).is_err() {
                    break;
                }
            }
        });

        Self {
            to,
            from,
            waits: Cell::new(0),
            work: PhantomData,
        }
    }

    pub fn post(&self, message: &W::Message) {
        let mut bytes = Vec::new();
        message.write(&mut bytes);
        self.to.send(bytes).expect("the thread is there");
        self.waits.set(self.waits.get() + 1);
    }

    pub fn poll(&self) -> Option<W::Answer> {
        let answer = self.from.try_recv().ok()?;
        self.waits.set(self.waits.get() - 1);

        W::Answer::read(&mut &answer[..])
    }

    pub fn is_busy(&self) -> bool {
        self.waits.get() > 0
    }
}

/// They are made, but not heard: what plays them is not measured here.
pub struct Sound;
pub struct Playback;

impl Sound {
    pub fn from_samples(_: u32, _: bool, _: &[f32]) -> Self {
        Self
    }

    pub fn play_in(&self, _: f32) -> Playback {
        Playback
    }
}

impl Playback {
    pub fn set_looping(&self, _: bool) -> &Self {
        self
    }

    pub fn set_volume(&self, _: f32, _: f32) -> &Self {
        self
    }

    pub fn set_speed(&self, _: f32, _: f32) -> &Self {
        self
    }

    pub fn stop(&self, _: f32) {}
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
    pub fn linear(start: Point, end: Point) -> Self {
        let gradient = unsafe { tvg_linear_gradient_new() };
        unsafe { tvg_linear_gradient_set(gradient, start.x, start.y, end.x, end.y) };
        Self(gradient)
    }

    pub fn radial(center: Point, r: f32, focal: Point, fr: f32) -> Self {
        let gradient = unsafe { tvg_radial_gradient_new() };
        unsafe { tvg_radial_gradient_set(gradient, center.x, center.y, r, focal.x, focal.y, fr) };
        Self(gradient)
    }

    pub fn set_stops(&self, stops: &[GradientStop]) {
        let stops: Vec<_> = stops
            .iter()
            .map(|&GradientStop { offset, color }| {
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
    fn frame(&mut self, delta: f32) -> &[u32] {
        self.update(delta);
        self.draw()
    }

    /// Only computes it, and tells ThorVG what is to be drawn.
    fn update(&mut self, delta: f32);

    fn draw(&mut self) -> &[u32];

    /// A key goes down, for the next frame.
    fn press(&mut self, code: u32) {
        raw::dotlottie::script::device::EVENTS.with_borrow_mut(|events| {
            let event = |kind| device::Event {
                kind,
                modifiers: device::Modifiers::empty(),
                pointer: 0,
                code,
                position: Point { x: 0.0, y: 0.0 },
                movement: Point { x: 0.0, y: 0.0 },
                pressure: 0.0,
                age: 0.0,
            };
            // Let go of at once, as the next effect has the same keyboard.
            events.extend([device::KEY_DOWN, device::KEY_UP].map(event));
        });
    }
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
    fn update(&mut self, delta: f32) {
        device::step();
        raw::dotlottie::script::device::EVENTS.with_borrow_mut(Vec::clear);
        self.effect.update(delta);
        MOVED.with_borrow_mut(|moved| {
            for place in moved.drain(..) {
                place.is_moved.set(false);
                place.give();
            }
        });
    }

    fn draw(&mut self) -> &[u32] {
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
