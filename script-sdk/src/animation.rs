use crate::node::NONE;
use crate::node::{node, Group, Node, Shape};
use crate::{sys, Blend, Color, MaskMode, Rect, Transform};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Mode {
    Forward = 0,
    Reverse,
    Bounce,
    ReverseBounce,
}

/// A Lottie animation of the file, playing on its own clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Animation(pub(crate) Node);

node!(Animation);

impl Animation {
    /// The animation the file opens with. It is always there and starts as
    /// the lowest node of the stage.
    pub fn main() -> Self {
        Self(Node(unsafe { sys::main() }))
    }

    /// Another copy of the file's animation `id`, at its first frame and not playing.
    pub fn load(id: &str) -> Option<Self> {
        let node = unsafe { sys::animation(id.as_ptr(), id.len()) };
        (node != NONE).then_some(Self(Node(node)))
    }

    #[doc(hidden)]
    pub const fn from_id(id: u32) -> Self {
        Self(Node(id))
    }

    pub fn play(self) -> Self {
        unsafe { sys::play(self.0 .0) };
        self
    }

    pub fn pause(self) -> Self {
        unsafe { sys::pause(self.0 .0) };
        self
    }

    /// Pauses and returns to the start.
    pub fn stop(self) -> Self {
        unsafe { sys::stop(self.0 .0) };
        self
    }

    pub fn set_frame(self, frame: f32) -> Self {
        unsafe { sys::set_frame(self.0 .0, frame) };
        self
    }

    pub fn frame(self) -> f32 {
        unsafe { sys::frame(self.0 .0) }
    }

    pub fn total_frames(self) -> f32 {
        unsafe { sys::total_frames(self.0 .0) }
    }

    /// In seconds.
    pub fn duration(self) -> f32 {
        unsafe { sys::duration(self.0 .0) }
    }

    /// Shows the frame `progress` of the way through, from 0 to 1.
    pub fn set_progress(self, progress: f32) -> Self {
        let last = (self.total_frames() - 1.0).max(0.0);
        self.set_frame(progress.clamp(0.0, 1.0) * last)
    }

    /// The animation's own width and height.
    pub fn size(self) -> (f32, f32) {
        let mut out = [0.0f32; 2];
        unsafe { sys::animation_size(self.0 .0, out.as_mut_ptr()) };
        (out[0], out[1])
    }

    pub fn mode(self, mode: Mode) -> Self {
        unsafe { sys::set_mode(self.0 .0, mode as u32) };
        self
    }

    pub fn looping(self, looping: bool) -> Self {
        unsafe { sys::set_loop(self.0 .0, looping as u32) };
        self
    }

    /// How many times to play before stopping; 0 never stops.
    pub fn loop_count(self, count: u32) -> Self {
        unsafe { sys::set_loop_count(self.0 .0, count) };
        self
    }

    pub fn speed(self, speed: f32) -> Self {
        unsafe { sys::set_speed(self.0 .0, speed) };
        self
    }

    /// Plays only the frames from `start` to `end`.
    pub fn segment(self, start: f32, end: f32) -> Self {
        unsafe { sys::set_segment(self.0 .0, start, end) };
        self
    }

    pub fn clear_segment(self) -> Self {
        unsafe { sys::clear_segment(self.0 .0) };
        self
    }

    /// Plays only the marker `name`; an empty name plays everything.
    pub fn marker(self, name: &str) -> Self {
        unsafe { sys::set_marker(self.0 .0, name.as_ptr(), name.len()) };
        self
    }

    pub fn is_playing(self) -> bool {
        unsafe { sys::is_playing(self.0 .0) != 0 }
    }

    pub fn is_complete(self) -> bool {
        unsafe { sys::is_complete(self.0 .0) != 0 }
    }

    /// Loops finished since playback started.
    pub fn loops(self) -> u32 {
        unsafe { sys::loops(self.0 .0) }
    }

    /// The loudness of the animation's own audio, from 0 to 1.
    pub fn volume(self, volume: f32) -> Self {
        unsafe { sys::set_volume(self.0 .0, volume) };
        self
    }

    /// Applies the file's theme `id`; an empty id removes the theme.
    pub fn theme(self, id: &str) -> Self {
        unsafe { sys::set_theme(self.0 .0, id.as_ptr(), id.len()) };
        self
    }

    pub fn slot_color(self, slot: &str, color: Color) -> Self {
        unsafe { sys::set_slot_color(self.0 .0, slot.as_ptr(), slot.len(), color.0) };
        self
    }

    pub fn slot_scalar(self, slot: &str, value: f32) -> Self {
        unsafe { sys::set_slot_scalar(self.0 .0, slot.as_ptr(), slot.len(), value) };
        self
    }

    pub fn slot_vector(self, slot: &str, x: f32, y: f32) -> Self {
        unsafe { sys::set_slot_vector(self.0 .0, slot.as_ptr(), slot.len(), x, y) };
        self
    }

    /// Returns one slot to the theme's value, or to the authored one.
    pub fn reset_slot(self, slot: &str) -> Self {
        unsafe { sys::reset_slot(self.0 .0, slot.as_ptr(), slot.len()) };
        self
    }

    pub fn reset_slots(self) -> Self {
        unsafe { sys::reset_slots(self.0 .0) };
        self
    }
}
