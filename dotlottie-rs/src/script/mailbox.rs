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
/// Ids of nodes yet to be made, taken from the end.
pub(crate) const IDS: u32 = 0x2000;
pub(crate) const MAX_IDS: u32 = 2048;
/// The calls the script made, in order: the function's index in the contract,
/// then what it was passed, four bytes each. What is below [`IDS`] and not
/// named here is kept for input.
pub(crate) const TAPE: u32 = IDS + 4 * MAX_IDS;
pub(crate) const TAPE_LEN: u32 = SIZE - TAPE;
