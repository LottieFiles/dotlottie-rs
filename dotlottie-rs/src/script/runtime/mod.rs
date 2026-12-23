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
//! macOS can have WAMR with `RUSTFLAGS="--cfg script_wamr"`, to test and measure it, and
//! JavaScriptCore, which is a part of it, with `--cfg script_jsc`. That one is not tested
//! for now.

#[cfg(target_arch = "wasm32")]
#[path = "web.rs"]
mod engine;

#[cfg(all(target_os = "macos", script_jsc, not(script_wamr)))]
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
        all(target_os = "macos", not(script_jsc)),
        all(target_os = "android", script_wasmtime)
    )
))]
#[path = "wasmtime.rs"]
mod engine;

#[cfg(all(script_wamr, feature = "script-bench"))]
pub(crate) use engine::counts;
pub(crate) use engine::{sharing, Vm, CHECKS_ACCESS};

#[cfg(all(feature = "script-bench", not(target_arch = "wasm32")))]
pub(crate) fn set_lanes(_count: u32) {
    #[cfg(not(script_jsc))]
    engine::lanes::LANES.store(_count, std::sync::atomic::Ordering::Relaxed);
}
