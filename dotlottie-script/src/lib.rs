//! Write scripts for dotLottie animations.
//!
//! A script is a WebAssembly module kept inside a `.lottie` file. It builds
//! and moves a tree of nodes drawn on the same canvas as the file's
//! animation: generated shapes, groups, and the file's other animations.
//!
//! ```ignore
//! use dotlottie_script::prelude::*;
//!
//! struct Pulse {
//!     dot: Shape,
//!     time: f32,
//! }
//!
//! impl Script for Pulse {
//!     fn init() -> Self {
//!         let (width, height) = stage::size();
//!         let dot = Shape::new()
//!             .circle(0.0, 0.0, 20.0)
//!             .fill(Color::hex(0xFF5A28))
//!             .at(width / 2.0, height / 2.0)
//!             .add_to(stage::root());
//!         Self { dot, time: 0.0 }
//!     }
//!
//!     fn update(&mut self, dt: f32) {
//!         self.time += dt;
//!         self.dot.opacity(0.6 + 0.4 * (self.time * 4.0).sin());
//!     }
//! }
//!
//! script!(Pulse);
//! ```

#![no_std]

extern crate alloc;

mod animation;
pub mod bytes;
mod color;
mod geometry;
mod image;
pub mod machine;
pub mod math;
mod node;
mod paint;
mod path;
mod sound;
pub mod stage;
pub mod sys;
mod text;
mod worker;

pub use animation::{Animation, Mode};
pub use color::Color;
pub use geometry::{Rect, Transform};
pub use image::Image;
pub use machine::MachineEvent;
pub use node::{Blend, Group, MaskMode, Node, Shape};
pub use paint::{Cap, Gradient, Join, Spread, Stop};
pub use path::Path;
pub use sound::Sound;
pub use text::{Text, Wrap};
pub use worker::{Work, Worker};

pub mod prelude {
    pub use crate::{
        emit, log, machine, math::Float as _, math::Random, script, stage, Animation,
        AnimationEvent, Blend, Cap, Color, Gradient, Group, Image, Join, Key, MachineEvent,
        MaskMode, Mode, Node, Path, Pointer, PointerKind, Rect, Script, Shape, Sound, Spread, Text,
        Transform, Work, Worker, Wrap,
    };
}

/// What a script is: state made once, then told about time and input.
pub trait Script: Sized + 'static {
    /// Builds the scene. Runs once, when the script is loaded.
    fn init() -> Self;

    /// Runs before each frame is drawn; `dt` is the seconds since the last one.
    fn update(&mut self, dt: f32) {
        let _ = dt;
    }

    /// A pointer went down, moved or lifted, in stage units.
    fn pointer(&mut self, pointer: Pointer) {
        let _ = pointer;
    }

    /// The canvas, in pixels, or the way the stage sits in it changed.
    fn resize(&mut self, width: f32, height: f32) {
        let _ = (width, height);
    }

    /// A key went down or up.
    fn key(&mut self, key: Key) {
        let _ = key;
    }

    /// An animation started another pass or reached its end.
    fn animation(&mut self, animation: Animation, event: AnimationEvent) {
        let _ = (animation, event);
    }

    /// The state machine fired a custom event or entered a state.
    fn machine(&mut self, event: MachineEvent) {
        let _ = event;
    }

    /// The application sent a message.
    fn message(&mut self, message: &str) {
        let _ = message;
    }

    /// A worker answered a job. Answers arrive before `update`, in the order
    /// that worker's jobs were posted.
    fn worker_reply(&mut self, worker: Worker, reply: &[u8]) {
        let _ = (worker, reply);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Down,
    Up,
    Move,
    Enter,
    Exit,
}

/// A key of the keyboard, named as the web's `KeyboardEvent.key` names it:
/// `"a"`, `" "`, `"Enter"`, `"ArrowLeft"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key<'a> {
    pub name: &'a str,
    /// Whether it went down; otherwise it came up.
    pub down: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimationEvent {
    /// Another pass began; holds how many are finished.
    Loop(u32),
    Complete,
}

#[doc(hidden)]
pub fn machine_event(kind: u32, text: &str) -> MachineEvent<'_> {
    match kind {
        0 => MachineEvent::Message(text),
        _ => MachineEvent::State(text),
    }
}

#[doc(hidden)]
pub fn animation_event(node: u32, kind: u32, loops: u32) -> (Animation, AnimationEvent) {
    let event = match kind {
        0 => AnimationEvent::Loop(loops),
        _ => AnimationEvent::Complete,
    };
    (Animation::from_id(node), event)
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pointer {
    pub kind: PointerKind,
    pub x: f32,
    pub y: f32,
    /// Tells apart the fingers of a multi-touch gesture.
    pub id: u32,
}

impl Pointer {
    #[doc(hidden)]
    pub fn from_raw(kind: u32, x: f32, y: f32, id: u32) -> Option<Self> {
        let kind = match kind {
            0 => PointerKind::Down,
            1 => PointerKind::Up,
            2 => PointerKind::Move,
            3 => PointerKind::Enter,
            4 => PointerKind::Exit,
            _ => return None,
        };
        Some(Self { kind, x, y, id })
    }
}

/// Writes a line for the script's author to read.
pub fn log(text: &str) {
    unsafe { sys::log(text.as_ptr(), text.len()) }
}

/// Sends a message to the application showing the animation.
pub fn emit(text: &str) {
    unsafe { sys::emit(text.as_ptr(), text.len()) };
}

#[doc(hidden)]
pub fn read_bytes(len: u32) -> alloc::vec::Vec<u8> {
    let mut bytes = alloc::vec![0u8; len as usize];
    let written = unsafe { sys::message(bytes.as_mut_ptr(), bytes.len()) };
    bytes.truncate(written);
    bytes
}

#[doc(hidden)]
pub fn read_message(len: u32) -> alloc::string::String {
    alloc::string::String::from_utf8(read_bytes(len)).unwrap_or_default()
}

#[doc(hidden)]
pub fn run_work<W: Work>(state: &mut Option<W>, len: u32) {
    let job = read_bytes(len);
    let mut reply = alloc::vec::Vec::new();
    state.get_or_insert_with(W::init).work(&job, &mut reply);
    unsafe { sys::worker_reply(reply.as_ptr(), reply.len()) };
}

/// Makes `$script` the script of this module. `script!(Game, worker = Solver)`
/// also makes `Solver` what its workers run.
#[macro_export]
macro_rules! script {
    ($script:ty, worker = $worker:ty) => {
        $crate::script!($script);

        static mut __DOTLOTTIE_WORKER: Option<$worker> = None;

        #[no_mangle]
        pub extern "C" fn dl_work(len: u32) {
            // A worker runs on one thread and is never re-entered.
            #[allow(static_mut_refs)]
            $crate::run_work(unsafe { &mut __DOTLOTTIE_WORKER }, len);
        }
    };
    ($script:ty) => {
        static mut __DOTLOTTIE_SCRIPT: Option<$script> = None;

        #[allow(static_mut_refs)]
        fn __dotlottie_script() -> Option<&'static mut $script> {
            // A script runs on one thread and is never re-entered.
            unsafe { __DOTLOTTIE_SCRIPT.as_mut() }
        }

        #[no_mangle]
        pub extern "C" fn dl_init() {
            let script = <$script as $crate::Script>::init();
            unsafe { __DOTLOTTIE_SCRIPT = Some(script) };
        }

        #[no_mangle]
        pub extern "C" fn dl_update(dt: f32) {
            if let Some(script) = __dotlottie_script() {
                $crate::Script::update(script, dt);
            }
        }

        #[no_mangle]
        pub extern "C" fn dl_pointer(kind: u32, x: f32, y: f32, id: u32) {
            if let (Some(script), Some(pointer)) = (
                __dotlottie_script(),
                $crate::Pointer::from_raw(kind, x, y, id),
            ) {
                $crate::Script::pointer(script, pointer);
            }
        }

        #[no_mangle]
        pub extern "C" fn dl_resize(width: f32, height: f32) {
            if let Some(script) = __dotlottie_script() {
                $crate::Script::resize(script, width, height);
            }
        }

        #[no_mangle]
        pub extern "C" fn dl_message(len: u32) {
            if let Some(script) = __dotlottie_script() {
                $crate::Script::message(script, &$crate::read_message(len));
            }
        }

        #[no_mangle]
        pub extern "C" fn dl_key(down: u32, len: u32) {
            if let Some(script) = __dotlottie_script() {
                let name = $crate::read_message(len);
                $crate::Script::key(
                    script,
                    $crate::Key {
                        name: &name,
                        down: down != 0,
                    },
                );
            }
        }

        #[no_mangle]
        pub extern "C" fn dl_animation(node: u32, kind: u32, loops: u32) {
            if let Some(script) = __dotlottie_script() {
                let (animation, event) = $crate::animation_event(node, kind, loops);
                $crate::Script::animation(script, animation, event);
            }
        }

        #[no_mangle]
        pub extern "C" fn dl_machine(kind: u32, len: u32) {
            if let Some(script) = __dotlottie_script() {
                let text = $crate::read_message(len);
                $crate::Script::machine(script, $crate::machine_event(kind, &text));
            }
        }

        #[no_mangle]
        pub extern "C" fn dl_worker_message(worker: u32, len: u32) {
            if let Some(script) = __dotlottie_script() {
                let reply = $crate::read_bytes(len);
                $crate::Script::worker_reply(script, $crate::Worker::from_id(worker), &reply);
            }
        }
    };
}
