//! What runs a linked script: one engine per target, chosen as it is built.
//!
//! - In a browser, its own.
//! - On iOS and the like, which run no code an app makes, WAMR's interpreter,
//!   which `build.rs` builds from `deps/wamr/`.
//! - On Android WAMR too, as it is small, or wasmtime, which is faster and 8 MB:
//!   build with `RUSTFLAGS="--cfg script_wasmtime"`.
//! - Elsewhere, and on macOS, wasmtime. An app there that has the hardened runtime, as it
//!   must to be notarized, needs the entitlement
//!   `com.apple.security.cs.allow-unsigned-executable-memory`, or macOS ends it.
//!
//! Android can have Walrus too, with `--cfg script_walrus`, and so can Linux and macOS, to
//! test it. It compiles, and is a quarter of wasmtime's size. It is an experiment.
//!
//! macOS can have WAMR with `RUSTFLAGS="--cfg script_wamr"`, to test and measure it, and
//! JavaScriptCore, which is a part of it, with `--cfg script_jsc`. That one is not tested
//! for now.

use std::sync::atomic::AtomicU32;

#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod engine;

#[cfg(all(target_os = "macos", script_jsc, not(any(script_wamr, script_walrus))))]
#[path = "jsc.rs"]
mod engine;

#[cfg(all(script_walrus, not(target_arch = "wasm32")))]
#[path = "walrus.rs"]
mod engine;

#[cfg(all(
    not(script_walrus),
    any(
        script_wamr,
        all(target_vendor = "apple", not(target_os = "macos")),
        all(target_os = "android", not(script_wasmtime))
    )
))]
#[path = "wamr.rs"]
mod engine;

#[cfg(all(
    not(any(target_arch = "wasm32", script_wamr, script_walrus)),
    any(
        not(any(target_vendor = "apple", target_os = "android")),
        all(target_os = "macos", not(script_jsc)),
        all(target_os = "android", script_wasmtime)
    )
))]
#[path = "wasmtime.rs"]
mod engine;

#[cfg(all(script_wamr, feature = "script-bench"))]
pub(crate) use engine::counts;
#[cfg(all(target_arch = "wasm32", feature = "wasm-bindgen-api"))]
pub(crate) use engine::set_threads_url;
pub(crate) use engine::{sharing, workers, Program, Vm, CHECKS_ACCESS};

/// How many threads run jobs at most, with the one that asks.
#[cfg_attr(script_jsc, allow(dead_code))]
pub(crate) static THREADS: AtomicU32 = AtomicU32::new(super::link::MAX_LANES);
