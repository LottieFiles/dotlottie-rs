//! What runs a linked script: one engine per target, chosen as it is built.
//!
//! - In a browser, its own.
//! - On macOS JavaScriptCore, which is a part of it.
//! - On iOS and the like, which run no code an app makes, WAMR's interpreter,
//!   which `build.rs` builds from `deps/wamr/`.
//! - On Android WAMR too, as it is small, or wasmtime, which is faster and 8 MB:
//!   build with `RUSTFLAGS="--cfg script_wasmtime"`.
//! - Elsewhere wasmtime.
//!
//! To test or measure the last two on macOS, build with that or with
//! `RUSTFLAGS="--cfg script_wamr"`.

#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod engine;

#[cfg(all(target_os = "macos", not(any(script_wamr, script_wasmtime))))]
#[path = "jsc.rs"]
mod engine;

#[cfg(any(
    script_wamr,
    all(target_vendor = "apple", not(target_os = "macos")),
    all(target_os = "android", not(script_wasmtime))
))]
#[path = "wamr.rs"]
mod engine;

#[cfg(all(
    not(any(target_arch = "wasm32", script_wamr)),
    any(
        not(any(target_vendor = "apple", target_os = "android")),
        all(any(target_os = "macos", target_os = "android"), script_wasmtime)
    )
))]
#[path = "wasmtime.rs"]
mod engine;

#[cfg(all(script_wamr, feature = "script-bench"))]
pub(crate) use engine::counts;
pub(crate) use engine::{sharing, Vm, CHECKS_ACCESS};

#[cfg(all(feature = "script-bench", not(target_arch = "wasm32")))]
pub(crate) fn set_lanes(_count: u32) {
    #[cfg(any(script_wamr, script_wasmtime))]
    engine::lanes::LANES.store(_count, std::sync::atomic::Ordering::Relaxed);
}
