//! What the host keeps for itself at the bottom of a script's memory. The
//! linker moves the script above it, so only code the linker wrote reaches it.

/// Bytes of it: a whole number of WebAssembly pages.
pub(crate) const SIZE: u32 = PAGES << 16;
pub(crate) const PAGES: u32 = 4;

/// How many bytes of the tape are written: one `u32`.
pub(crate) const TAPE_END: u32 = 0;
/// How many of the ids at [`IDS`] are left to take: one `u32`.
pub(crate) const IDS_LEN: u32 = 4;
/// What the host answers a call that has more than one number for an answer: that
/// many `u32`.
pub(crate) const ANSWER: u32 = 8;
pub(crate) const MAX_ANSWER: usize = 5;
/// Whether any worker had answered as the frame started: one `u32`.
pub(crate) const ANSWERED: u32 = 28;
/// What the script is told of the device: how many events there are, one `u32`, and from
/// [`EVENTS`] on, the events.
pub(crate) const DEVICE: u32 = 32;
/// The part of the stage that the canvas shows: four `f32`.
pub(crate) const VIEWPORT: u32 = DEVICE + 4;
/// The size of the canvas in pixels: two `f32`.
pub(crate) const CANVAS_SIZE: u32 = VIEWPORT + 16;
pub(crate) const EVENTS: u32 = DEVICE + EVENT_LEN;
/// Bytes of an event, as the Component Model lays the record out.
pub(crate) const EVENT_LEN: u32 = 1 << EVENT_SHIFT;
pub(crate) const EVENT_SHIFT: u32 = 5;
pub(crate) const MAX_EVENTS: u32 = (IDS - EVENTS) / EVENT_LEN;
/// Ids of nodes yet to be made, taken from the end.
pub(crate) const IDS: u32 = 0x2000;
pub(crate) const MAX_IDS: u32 = 2048;
/// The script's inputs: of each two `u32`, see `Cell` in `inputs.rs`.
pub(crate) const TABLE: u32 = IDS + 4 * MAX_IDS;
pub(crate) const MAX_INPUTS: u32 = 256;
pub(crate) const INPUT_LEN: u32 = 8;
/// The calls the script made, in order: the function's index in the contract,
/// then what it was passed, four bytes each.
pub(crate) const TAPE: u32 = TABLE + INPUT_LEN * MAX_INPUTS;
pub(crate) const TAPE_LEN: u32 = SIZE - TAPE;
