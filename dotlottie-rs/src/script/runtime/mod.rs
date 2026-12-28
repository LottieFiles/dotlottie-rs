use std::sync::atomic::AtomicU32;

#[cfg(not(any(
    all(target_arch = "wasm32", feature = "webgpu"),
    target_os = "macos",
    target_os = "linux",
    target_os = "windows"
)))]
compile_error!("`experimental-scripting` is for the web with `webgpu`, macOS, Linux and Windows");

#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod engine;

#[cfg(not(target_arch = "wasm32"))]
#[path = "wasmtime.rs"]
mod engine;

#[cfg(target_arch = "wasm32")]
pub(crate) use engine::set_threads_url;
pub(crate) use engine::{can_share, workers, Program, Vm};

pub(crate) static THREADS: AtomicU32 = AtomicU32::new(super::link::MAX_LANES);
