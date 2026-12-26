//! `webgpu.h`, which ThorVG and the shaders of scripts draw with. Its functions are those of
//! `native.rs` and `window.rs`, over the `wgpu` crate, and in a browser those of
//! `wasm/webgpu_stubs.rs`.

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod native;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod window;

#[allow(
    clippy::all,
    dead_code,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]
pub(crate) mod h {
    include!(concat!(env!("OUT_DIR"), "/webgpu.rs"));
}
