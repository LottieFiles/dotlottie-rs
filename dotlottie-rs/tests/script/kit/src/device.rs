use crate::raw::dotlottie::script::device;

pub use device::{Event, Modifiers};

pub const POINTER_MOVE: u8 = 1;
pub const POINTER_DOWN: u8 = 2;
pub const POINTER_UP: u8 = 3;
pub const POINTER_CANCEL: u8 = 5;
pub const WHEEL: u8 = 6;
pub const KEY_DOWN: u8 = 7;
pub const KEY_UP: u8 = 8;
pub const BLUR: u8 = 10;

pub fn events() -> impl Iterator<Item = Event> {
    (0..).map_while(device::event_at)
}
