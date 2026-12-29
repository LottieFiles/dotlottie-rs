use std::sync::atomic::AtomicU32;

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu")))]
compile_error!("`experimental-scripting` is for the web with `webgpu`");

#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod engine;

#[cfg(all(
    not(target_arch = "wasm32"),
    any(
        script_wamr,
        target_os = "android",
        target_os = "ios",
        all(target_os = "macos", not(script_wasmtime))
    )
))]
#[path = "wamr.rs"]
mod engine;

#[cfg(all(
    not(script_wamr),
    any(
        target_os = "linux",
        target_os = "windows",
        all(target_os = "macos", script_wasmtime)
    )
))]
#[path = "wasmtime.rs"]
mod engine;

#[cfg(all(script_wamr, test))]
pub(crate) use engine::counts;
#[cfg(target_arch = "wasm32")]
pub(crate) use engine::set_threads_url;
pub(crate) use engine::{sharing, workers, Program, Vm};

pub(crate) static THREADS: AtomicU32 = AtomicU32::new(super::link::MAX_LANES);
