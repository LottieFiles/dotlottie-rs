//! What the app and the script share, as the manifest of the `.lottie` lists it: both read it
//! and both set it.
//!
//! Each is looked up once, in `init`, and is `None` if the manifest has none of that id and
//! kind.

use crate::raw::dotlottie::script::inputs::{self, InputId, Kind};
use crate::Rgba;

macro_rules! input {
    ($(#[$doc:meta])* $name:ident, $kind:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $name(InputId);

        impl $name {
            pub fn find(id: &str) -> Option<Self> {
                inputs::find(id, Kind::$kind).map(Self)
            }
        }
    };
    ($(#[$doc:meta])* $name:ident, $kind:ident, $get:ident -> $value:ty, $set:ident($given:ty)) => {
        input!($(#[$doc])* $name, $kind);

        impl $name {
            pub fn get(self) -> $value {
                inputs::$get(self.0)
            }

            /// Has the app hear of it, if it was not that already.
            pub fn set(self, value: $given) {
                inputs::$set(self.0, value);
            }

            /// Whether the app set it since the last `update`. Not for what is there in
            /// `init`.
            pub fn changed(self) -> bool {
                inputs::changed(self.0)
            }
        }
    };
}

input!(NumberInput, Number, number -> f32, set_number(f32));
input!(BooleanInput, Boolean, boolean -> bool, set_boolean(bool));
input!(ColorInput, Color, color -> Rgba, set_color(Rgba));
input!(
    /// One of some options, by the `value` that the manifest has for it.
    ChoiceInput, Choice, choice -> u32, set_choice(u32)
);
input!(
    /// What it gives is a copy, so ask for it when it has `changed`.
    TextInput, Text, text -> String, set_text(&str)
);
input!(
    /// A list of them. What it gives is a copy, so ask for it when it has `changed`.
    NumbersInput, Numbers, numbers -> Vec<f32>, set_numbers(&[f32])
);
input!(
    /// Something that happens, and has no value.
    TriggerInput, Trigger
);

impl TriggerInput {
    /// How often the app fired it since the last `update`.
    pub fn fired(self) -> u32 {
        inputs::fired(self.0)
    }

    /// Has the app hear of it, after what was set.
    pub fn fire(self) {
        inputs::fire(self.0);
    }
}
