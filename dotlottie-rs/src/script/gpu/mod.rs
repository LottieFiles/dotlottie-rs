mod rules;
#[cfg(any(test, target_arch = "wasm32"))]
mod wgsl;

#[cfg(target_arch = "wasm32")]
mod device;
#[cfg(target_arch = "wasm32")]
mod easel;
#[cfg(target_arch = "wasm32")]
pub(crate) mod lent;
#[cfg(target_arch = "wasm32")]
mod verdict;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::{Gpu, Source};

#[cfg(not(target_arch = "wasm32"))]
mod none;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use none::{Gpu, Source};
