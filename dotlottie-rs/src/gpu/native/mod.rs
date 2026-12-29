mod device;
mod verdict;

use std::sync::{Arc, Mutex, PoisonError};

pub(super) use device::*;
pub(super) use wgpu::{Buffer, ShaderModule as Module, Texture};

pub(super) type Raw = Arc<crate::webgpu::native::Device>;
pub(super) type Held = Raw;

pub(super) fn held(device: &Device) -> Held {
    device.raw.clone()
}

static LENT: Mutex<Vec<(usize, Texture)>> = Mutex::new(Vec::new());

pub(super) fn with_lent<T>(run: impl FnOnce(&mut Vec<(usize, Texture)>) -> T) -> T {
    run(&mut LENT.lock().unwrap_or_else(PoisonError::into_inner))
}
