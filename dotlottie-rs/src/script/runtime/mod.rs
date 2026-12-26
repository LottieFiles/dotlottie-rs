//! What runs a linked script: one engine per target, chosen as it is built.
//!
//! - In a browser, its own.
//! - On iOS and the like, which run no code an app makes, and on Android, WAMR's interpreter,
//!   which `build.rs` builds from `deps/wamr` and `src/script/runtime/wamr`.
//! - On macOS, Linux and Windows wasmtime. An app on macOS that has the hardened runtime, as
//!   it must to be notarized, needs the entitlement
//!   `com.apple.security.cs.allow-unsigned-executable-memory`, or macOS ends it.
//!
//! These can have WAMR with `RUSTFLAGS="--cfg script_wamr"`, to test and measure on a computer
//! what phones have. `build.rs` says so where there is none.

use std::sync::atomic::AtomicU32;

#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod engine;

#[cfg(all(
    not(target_arch = "wasm32"),
    any(
        script_wamr,
        target_os = "android",
        all(target_vendor = "apple", not(target_os = "macos"))
    )
))]
#[path = "wamr.rs"]
mod engine;

#[cfg(all(
    not(script_wamr),
    any(target_os = "macos", target_os = "linux", target_os = "windows")
))]
#[path = "wasmtime.rs"]
mod engine;

#[cfg(all(script_wamr, feature = "script-bench"))]
pub(crate) use engine::counts;
#[cfg(all(target_arch = "wasm32", feature = "wasm-bindgen-api"))]
pub(crate) use engine::set_threads_url;
pub(crate) use engine::{sharing, workers, Program, Vm};

/// How many threads run jobs at most, with the one that asks.
pub(crate) static THREADS: AtomicU32 = AtomicU32::new(super::link::MAX_LANES);
