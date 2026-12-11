//! The state machine the application runs on the same player, if any.
//! What a script asks takes effect at the machine's next tick.

use crate::sys;

/// Sets a numeric input.
pub fn set_number(input: &str, value: f32) {
    unsafe { sys::machine_set_number(input.as_ptr(), input.len(), value) };
}

/// Sets a boolean input.
pub fn set_boolean(input: &str, value: bool) {
    unsafe { sys::machine_set_boolean(input.as_ptr(), input.len(), value as u32) };
}

/// Sets a string input.
pub fn set_text(input: &str, value: &str) {
    unsafe { sys::machine_set_text(input.as_ptr(), input.len(), value.as_ptr(), value.len()) };
}

/// Fires an event input.
pub fn fire(event: &str) {
    unsafe { sys::machine_fire(event.as_ptr(), event.len()) };
}

/// What the state machine tells the script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineEvent<'a> {
    /// A custom event the machine fired.
    Message(&'a str),
    /// The machine entered the state of this name.
    State(&'a str),
}
