mod rules;
#[cfg(any(test, target_arch = "wasm32", feature = "tvg-wg"))]
mod wgsl;

#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
mod easel;
#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
pub(crate) mod lent;
#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
mod some;
#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
mod verdict;
#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
pub(crate) use some::{Gpu, Source};

#[cfg(target_arch = "wasm32")]
#[path = "web/mod.rs"]
mod sys;
#[cfg(all(not(target_arch = "wasm32"), feature = "tvg-wg"))]
#[path = "native/mod.rs"]
mod sys;

#[cfg(not(any(target_arch = "wasm32", feature = "tvg-wg")))]
mod none;
#[cfg(not(any(target_arch = "wasm32", feature = "tvg-wg")))]
pub(crate) use none::{Gpu, Source};

#[cfg(all(test, target_os = "macos", feature = "tvg-wg"))]
mod tests;
