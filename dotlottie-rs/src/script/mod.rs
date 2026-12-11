//! Scripts: WebAssembly modules that drive the scene graph of a player.
//!
//! A script imports the functions of the `dotlottie` module and may export
//! `dl_init()`, `dl_update(seconds: f32)`,
//! `dl_pointer(kind: u32, x: f32, y: f32, id: u32)`, `dl_resize(width: f32, height: f32)`,
//! `dl_key(down: u32, length: u32)`, `dl_message(length: u32)`,
//! `dl_animation(node: u32, kind: u32, loops: u32)` for an animation that
//! looped or completed, and `dl_machine(kind: u32, length: u32)` for what the
//! state machine reports. Where a length is given, the text is read with `message`.
//!
//! A script can start workers: further instances of the same module, each on
//! its own thread and with its own memory. A worker has no scene. It is given
//! jobs through `dl_work(length: u32)` and answers with `worker_reply`; the
//! script that started it receives each answer through
//! `dl_worker_message(worker: u32, length: u32)`.
//!
//! Natively the script is interpreted by wasmi, under the budgets of
//! [`Limits`]. On the web the browser's own engine compiles and runs it, and
//! workers are Web Workers. The browser offers no instruction budget, so the
//! script is rewritten as it loads to count its own instructions: the same
//! budgets hold there, by a count that is close to the interpreter's but not
//! equal to it.

mod host;
#[cfg(not(target_arch = "wasm32"))]
mod interpreter;
#[cfg(any(target_arch = "wasm32", test))]
mod meter;
#[cfg(not(target_arch = "wasm32"))]
mod threads;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
mod web_workers;

#[cfg(not(target_arch = "wasm32"))]
use interpreter as engine;
#[cfg(target_arch = "wasm32")]
use web as engine;

#[cfg(not(target_arch = "wasm32"))]
use threads::Workers;
#[cfg(target_arch = "wasm32")]
use web_workers::Workers;

use engine::Mem;
pub(crate) use engine::Script;

/// What a worker sent back.
enum Reply {
    Message(Vec<u8>),
    /// It stopped for good, and why.
    Stopped(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("not a valid script module")]
    InvalidModule,
    #[error("the script needs a function this runtime does not provide")]
    UnknownImport,
    #[error("the script used up its instruction budget")]
    OutOfFuel,
    #[error("the script crashed")]
    Trap,
    #[error("script not found")]
    NotFound,
    #[error("no script is loaded")]
    NotLoaded,
}

/// What a script asked of the state machine that runs beside it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum MachineCommand {
    Number(String, f32),
    Boolean(String, bool),
    Text(String, String),
    Fire(String),
}

/// What the state machine tells the script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
#[cfg_attr(not(feature = "state-machines"), allow(dead_code))]
pub(crate) enum MachineEvent {
    Message = 0,
    StateEntered = 1,
}

/// What a script may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Instructions the script may run while it loads and initializes.
    pub init_fuel: u64,
    /// Instructions the script may run in each later call.
    pub call_fuel: u64,
    /// Bytes of memory the script, and each of its workers, may grow to.
    pub memory: usize,
    /// Instructions a worker may run for each job.
    pub worker_fuel: u64,
    /// Workers the script may have at once.
    pub workers: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            init_fuel: 1_000_000_000,
            call_fuel: 50_000_000,
            memory: 64 << 20,
            worker_fuel: 2_000_000_000,
            workers: 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum PointerKind {
    Down = 0,
    Up = 1,
    Move = 2,
    Enter = 3,
    Exit = 4,
}

/// What a script reports to the application, drained with
/// [`crate::Player::script_poll_event`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScriptEvent {
    /// Sent by the script for the application to act on.
    Message(String),
    /// Written by the script for its author.
    Log(String),
    /// The script stopped for good.
    Stopped(Error),
}
