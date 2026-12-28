use std::ops::Deref;

pub mod device;
mod inputs;
mod sound;

pub use device::*;
pub use inputs::{
    BooleanInput, ChoiceInput, ColorInput, NumberInput, NumbersInput, TextInput, TriggerInput,
};
pub use sound::{Playback, Sound};

#[doc(hidden)]
pub mod raw {
    wit_bindgen::generate!({
        path: "../../../wit",
        world: "script",
        pub_export_macro: true,
        export_macro_name: "export_raw",
    });
}

use raw::dotlottie::script::{
    animation, picture, scene, shape, slots, text,
    types::{Point, Rect, Rgba},
};

pub use raw::dotlottie::script::system::{log, now, seed};
pub use raw::dotlottie::script::types::Size;
pub use slots::Kind as SlotKind;

pub trait Script: Sized + 'static {
    fn init(stage: Size) -> Self;

    fn update(&mut self, delta: f32);
}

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
                    SCRIPT.with_borrow_mut(|script| {
                        if let Some(script) = script {
                            $crate::Script::update(script, delta);
                        }
                    });
                }
            }

    $crate::raw::export_raw!(Exported with_types_in $crate::raw);
        };
    };
}

pub struct Node(scene::Node);

impl Node {
    pub fn set_position(&self, x: f32, y: f32) -> &Self {
        self.0.set_position(Point { x, y });
        self
    }
}

pub fn root() -> Group {
    Group(Node(scene::root()))
}

macro_rules! kinds {
    ($($name:ident)*) => {$(
        pub struct $name(Node);

        impl $name {
            #[allow(clippy::new_without_default)]
            pub fn new() -> Self {
                Self(Node(scene::Node::new(scene::Kind::$name)))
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

kinds!(Group Shape Text Picture Animation);

impl Group {
    pub fn add(&self, child: &Node) -> &Self {
        self.0 .0.add(&child.0);
        self
    }
}

impl Shape {
    pub fn rect(&self, x: f32, y: f32, width: f32, height: f32, radius: f32) -> &Self {
        let rect = Rect {
            x,
            y,
            width,
            height,
        };
        shape::rect(&self.0 .0, rect, radius);
        self
    }

    pub fn fill(&self, color: Rgba) -> &Self {
        shape::fill(&self.0 .0, color);
        self
    }
}

impl Text {
    pub fn set_text(&self, text: &str) -> &Self {
        text::set_text(&self.0 .0, text);
        self
    }

    pub fn measure(&self) -> Size {
        text::measure(&self.0 .0)
    }
}

impl Picture {
    pub fn load(&self, asset: &str) -> bool {
        picture::load(&self.0 .0, asset)
    }
}

impl Animation {
    pub fn marker(&self, name: &str) -> Option<animation::Frames> {
        animation::marker(&self.0 .0, name)
    }

    pub fn slot(&self, id: &str, kind: SlotKind) -> Option<slots::SlotId> {
        slots::find(&self.0 .0, id, kind)
    }
}
