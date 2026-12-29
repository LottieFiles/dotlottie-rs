mod device;
mod verdict;

pub(super) use device::*;
pub(super) use web_sys::{
    GpuBuffer as Buffer, GpuDevice as Raw, GpuShaderModule as Module, GpuTexture as Texture,
};

pub(super) type Held = Box<Raw>;

pub(super) fn held(device: &Device) -> Held {
    Box::new(device.raw.clone())
}

thread_local! {
    static LENT: std::cell::RefCell<Vec<(usize, Texture)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn with_lent<T>(run: impl FnOnce(&mut Vec<(usize, Texture)>) -> T) -> T {
    LENT.with_borrow_mut(run)
}
