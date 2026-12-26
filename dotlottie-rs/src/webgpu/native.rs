//! The functions of `webgpu.h` that ThorVG and `gpu.rs` call, over the `wgpu` crate.
//!
//! A handle is a box with what the crate has in its place. The crate counts by itself who still
//! uses that, so a box has one owner. Only a device is counted here, as its address is what tells
//! ThorVG whether it is still the same.
//!
//! What has a mistake is told to the error scope that is open, as `webgpu.h` has it. Where the
//! crate would panic instead, as for an empty part of a buffer, the call does nothing, and the
//! draw that needed it has the mistake.

#![allow(non_upper_case_globals, non_snake_case)]

use std::borrow::Cow;
use std::cell::RefCell;
use std::ffi::{c_void, CStr};
use std::future::Future;
use std::mem::ManuallyDrop;
use std::num::{NonZeroU32, NonZeroU64};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use super::h::*;
use super::window::Surface;

// Its flags have the bits of `webgpu.h`.
const _: () = {
    assert!(wgpu::BufferUsages::COPY_DST.bits() as u64 == WGPUBufferUsage_CopyDst);
    assert!(wgpu::BufferUsages::INDEX.bits() as u64 == WGPUBufferUsage_Index);
    assert!(wgpu::BufferUsages::VERTEX.bits() as u64 == WGPUBufferUsage_Vertex);
    assert!(wgpu::BufferUsages::UNIFORM.bits() as u64 == WGPUBufferUsage_Uniform);
    assert!(wgpu::TextureUsages::COPY_SRC.bits() as u64 == WGPUTextureUsage_CopySrc);
    assert!(wgpu::TextureUsages::COPY_DST.bits() as u64 == WGPUTextureUsage_CopyDst);
    assert!(wgpu::TextureUsages::TEXTURE_BINDING.bits() as u64 == WGPUTextureUsage_TextureBinding);
    assert!(wgpu::TextureUsages::STORAGE_BINDING.bits() as u64 == WGPUTextureUsage_StorageBinding);
    assert!(
        wgpu::TextureUsages::RENDER_ATTACHMENT.bits() as u64 == WGPUTextureUsage_RenderAttachment
    );
    assert!(wgpu::ShaderStages::VERTEX.bits() as u64 == WGPUShaderStage_Vertex);
    assert!(wgpu::ShaderStages::FRAGMENT.bits() as u64 == WGPUShaderStage_Fragment);
    assert!(wgpu::ShaderStages::COMPUTE.bits() as u64 == WGPUShaderStage_Compute);
    assert!(wgpu::ColorWrites::ALL.bits() as u64 == WGPUColorWriteMask_All);
};

pub(crate) struct Device {
    pub(super) instance: wgpu::Instance,
    pub(super) adapter: wgpu::Adapter,
    pub(super) raw: ManuallyDrop<wgpu::Device>,
    queue: ManuallyDrop<wgpu::Queue>,
    /// What windows have a color as, which on some phones is not what ThorVG takes it to be.
    pub(super) screen: wgpu::TextureFormat,
    is_lost: Arc<AtomicBool>,
}

/// A handle of `webgpu.h`, and what is in its box.
pub(super) trait Handle {
    type Of;

    fn new(of: Self::Of) -> Self;

    /// # Safety
    /// The handle is alive, and nothing else changes what is in it meanwhile.
    unsafe fn get<'a>(self) -> &'a mut Self::Of;
}

macro_rules! handles {
    ($($handle:ident, $release:ident => $of:ty;)*) => {$(
        impl Handle for $handle {
            type Of = $of;

            fn new(of: $of) -> Self {
                Box::into_raw(Box::new(of)).cast()
            }

            unsafe fn get<'a>(self) -> &'a mut $of {
                // SAFETY: the caller's.
                unsafe { &mut *self.cast() }
            }
        }

        #[no_mangle]
        pub unsafe extern "C" fn $release(it: $handle) {
            // SAFETY: it is a box of `new`, and is not used again.
            drop(unsafe { Box::from_raw(it.cast::<$of>()) });
        }
    )*};
}

handles! {
    WGPUBindGroup, wgpuBindGroupRelease => wgpu::BindGroup;
    WGPUBindGroupLayout, wgpuBindGroupLayoutRelease => wgpu::BindGroupLayout;
    WGPUBuffer, wgpuBufferRelease => wgpu::Buffer;
    // These end where they are given on, before they are released.
    WGPUCommandBuffer, wgpuCommandBufferRelease => Option<wgpu::CommandBuffer>;
    WGPUCommandEncoder, wgpuCommandEncoderRelease => Option<wgpu::CommandEncoder>;
    WGPUComputePassEncoder, wgpuComputePassEncoderRelease => Option<wgpu::ComputePass<'static>>;
    WGPURenderPassEncoder, wgpuRenderPassEncoderRelease => Option<wgpu::RenderPass<'static>>;
    WGPUComputePipeline, wgpuComputePipelineRelease => wgpu::ComputePipeline;
    WGPUPipelineLayout, wgpuPipelineLayoutRelease => wgpu::PipelineLayout;
    WGPUQueue, wgpuQueueRelease => wgpu::Queue;
    WGPURenderPipeline, wgpuRenderPipelineRelease => wgpu::RenderPipeline;
    WGPUSampler, wgpuSamplerRelease => wgpu::Sampler;
    WGPUShaderModule, wgpuShaderModuleRelease => wgpu::ShaderModule;
    WGPUSurface, wgpuSurfaceRelease => Surface;
    WGPUTexture, wgpuTextureRelease => wgpu::Texture;
    WGPUTextureView, wgpuTextureViewRelease => wgpu::TextureView;
}

/// What the crate answers at once, though it does so with a future.
pub(super) fn now<T>(of: impl Future<Output = T>) -> Option<T> {
    match pin!(of).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(it) => Some(it),
        Poll::Pending => None,
    }
}

/// # Safety
/// There are as many.
unsafe fn list<'a, T>(from: *const T, count: usize) -> &'a [T] {
    if count == 0 || from.is_null() {
        return &[];
    }
    // SAFETY: the caller's.
    unsafe { std::slice::from_raw_parts(from, count) }
}

/// # Safety
/// It is as long as it says, or ends with a zero.
unsafe fn text<'a>(of: WGPUStringView) -> Option<Cow<'a, str>> {
    if of.data.is_null() {
        return None;
    }
    // SAFETY: the caller's.
    let bytes = unsafe {
        match of.length {
            usize::MAX => CStr::from_ptr(of.data).to_bytes(),
            length => list(of.data.cast(), length),
        }
    };

    Some(String::from_utf8_lossy(bytes))
}

/// What the player is not made to ask for. It is found by the first test that draws.
#[cold]
fn unknown(what: &str, value: impl std::fmt::Display) -> ! {
    unimplemented!("the {what} {value} of webgpu.h")
}

fn format(of: WGPUTextureFormat) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat::*;
    Some(match of {
        WGPUTextureFormat_Undefined => return None,
        WGPUTextureFormat_R8Unorm => R8Unorm,
        WGPUTextureFormat_RGBA8Unorm => Rgba8Unorm,
        WGPUTextureFormat_BGRA8Unorm => Bgra8Unorm,
        WGPUTextureFormat_RGBA16Float => Rgba16Float,
        WGPUTextureFormat_Depth24Plus => Depth24Plus,
        WGPUTextureFormat_Depth24PlusStencil8 => Depth24PlusStencil8,
        _ => unknown("texture format", of),
    })
}

fn some_format(of: WGPUTextureFormat) -> wgpu::TextureFormat {
    format(of).unwrap_or_else(|| unknown("texture format", of))
}

fn format_of(it: wgpu::TextureFormat) -> WGPUTextureFormat {
    use wgpu::TextureFormat::*;
    match it {
        R8Unorm => WGPUTextureFormat_R8Unorm,
        Rgba8Unorm => WGPUTextureFormat_RGBA8Unorm,
        Bgra8Unorm => WGPUTextureFormat_BGRA8Unorm,
        Rgba16Float => WGPUTextureFormat_RGBA16Float,
        Depth24Plus => WGPUTextureFormat_Depth24Plus,
        Depth24PlusStencil8 => WGPUTextureFormat_Depth24PlusStencil8,
        _ => WGPUTextureFormat_Undefined,
    }
}

fn view_dimension(of: WGPUTextureViewDimension) -> Option<wgpu::TextureViewDimension> {
    match of {
        WGPUTextureViewDimension_Undefined => None,
        WGPUTextureViewDimension_2D => Some(wgpu::TextureViewDimension::D2),
        _ => unknown("view dimension", of),
    }
}

fn aspect(of: WGPUTextureAspect) -> wgpu::TextureAspect {
    match of {
        WGPUTextureAspect_StencilOnly => wgpu::TextureAspect::StencilOnly,
        WGPUTextureAspect_DepthOnly => wgpu::TextureAspect::DepthOnly,
        _ => wgpu::TextureAspect::All,
    }
}

fn compare(of: WGPUCompareFunction) -> Option<wgpu::CompareFunction> {
    use wgpu::CompareFunction::*;
    Some(match of {
        WGPUCompareFunction_Undefined => return None,
        WGPUCompareFunction_Never => Never,
        WGPUCompareFunction_Less => Less,
        WGPUCompareFunction_Equal => Equal,
        WGPUCompareFunction_LessEqual => LessEqual,
        WGPUCompareFunction_Greater => Greater,
        WGPUCompareFunction_NotEqual => NotEqual,
        WGPUCompareFunction_GreaterEqual => GreaterEqual,
        _ => Always,
    })
}

fn stencil(of: WGPUStencilFaceState) -> wgpu::StencilFaceState {
    let operation = |of| {
        use wgpu::StencilOperation::*;
        match of {
            WGPUStencilOperation_Zero => Zero,
            WGPUStencilOperation_Replace => Replace,
            WGPUStencilOperation_Invert => Invert,
            WGPUStencilOperation_IncrementClamp => IncrementClamp,
            WGPUStencilOperation_DecrementClamp => DecrementClamp,
            WGPUStencilOperation_IncrementWrap => IncrementWrap,
            WGPUStencilOperation_DecrementWrap => DecrementWrap,
            _ => Keep,
        }
    };

    wgpu::StencilFaceState {
        compare: compare(of.compare).unwrap_or(wgpu::CompareFunction::Always),
        fail_op: operation(of.failOp),
        depth_fail_op: operation(of.depthFailOp),
        pass_op: operation(of.passOp),
    }
}

fn blend(of: WGPUBlendComponent) -> wgpu::BlendComponent {
    // `none` is what `webgpu.h` has if none was given.
    let factor = |of, none| {
        use wgpu::BlendFactor::*;
        match of {
            WGPUBlendFactor_Undefined => none,
            WGPUBlendFactor_Zero => Zero,
            WGPUBlendFactor_One => One,
            WGPUBlendFactor_Src => Src,
            WGPUBlendFactor_OneMinusSrc => OneMinusSrc,
            WGPUBlendFactor_SrcAlpha => SrcAlpha,
            WGPUBlendFactor_OneMinusSrcAlpha => OneMinusSrcAlpha,
            WGPUBlendFactor_Dst => Dst,
            WGPUBlendFactor_OneMinusDst => OneMinusDst,
            WGPUBlendFactor_DstAlpha => DstAlpha,
            WGPUBlendFactor_OneMinusDstAlpha => OneMinusDstAlpha,
            _ => unknown("blend factor", of),
        }
    };
    use wgpu::BlendOperation::*;

    wgpu::BlendComponent {
        src_factor: factor(of.srcFactor, wgpu::BlendFactor::One),
        dst_factor: factor(of.dstFactor, wgpu::BlendFactor::Zero),
        operation: match of.operation {
            WGPUBlendOperation_Subtract => Subtract,
            WGPUBlendOperation_ReverseSubtract => ReverseSubtract,
            WGPUBlendOperation_Min => Min,
            WGPUBlendOperation_Max => Max,
            _ => Add,
        },
    }
}

fn vertex_format(of: WGPUVertexFormat) -> wgpu::VertexFormat {
    use wgpu::VertexFormat::*;
    match of {
        WGPUVertexFormat_Unorm8x4 => Unorm8x4,
        WGPUVertexFormat_Float32 => Float32,
        WGPUVertexFormat_Float32x2 => Float32x2,
        WGPUVertexFormat_Float32x3 => Float32x3,
        WGPUVertexFormat_Float32x4 => Float32x4,
        _ => unknown("vertex format", of),
    }
}

fn index_format(of: WGPUIndexFormat) -> Option<wgpu::IndexFormat> {
    match of {
        WGPUIndexFormat_Uint16 => Some(wgpu::IndexFormat::Uint16),
        WGPUIndexFormat_Uint32 => Some(wgpu::IndexFormat::Uint32),
        _ => None,
    }
}

fn extent(of: WGPUExtent3D) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: of.width,
        height: of.height,
        depth_or_array_layers: of.depthOrArrayLayers,
    }
}

fn buffer_layout(of: WGPUTexelCopyBufferLayout) -> wgpu::TexelCopyBufferLayout {
    let given = |stride| (stride != u32::MAX).then_some(stride);

    wgpu::TexelCopyBufferLayout {
        offset: of.offset,
        bytes_per_row: given(of.bytesPerRow),
        rows_per_image: given(of.rowsPerImage),
    }
}

/// # Safety
/// The texture is alive.
unsafe fn texture_copy<'a>(of: *const WGPUTexelCopyTextureInfo) -> wgpu::TexelCopyTextureInfo<'a> {
    // SAFETY: the caller's.
    let (of, texture) = unsafe { (&*of, (*of).texture.get()) };

    wgpu::TexelCopyTextureInfo {
        texture,
        mip_level: of.mipLevel,
        origin: wgpu::Origin3d {
            x: of.origin.x,
            y: of.origin.y,
            z: of.origin.z,
        },
        aspect: aspect(of.aspect),
    }
}

/// None if it is empty or not inside of the buffer, where the crate would panic.
///
/// # Safety
/// The buffer is alive.
unsafe fn part<'a>(of: WGPUBuffer, from: u64, len: u64) -> Option<wgpu::BufferSlice<'a>> {
    // SAFETY: the caller's.
    let of = unsafe { of.get() };
    let end = match len {
        u64::MAX => of.size(),
        len => from.checked_add(len)?,
    };

    (from < end && end <= of.size()).then(|| of.slice(from..end))
}

impl Device {
    pub(super) fn instance() -> wgpu::Instance {
        let mut of = wgpu::InstanceDescriptor::new_without_display_handle();
        // Not OpenGL: there a shader could reach past the end of an array.
        of.backends = wgpu::Backends::METAL | wgpu::Backends::VULKAN | wgpu::Backends::DX12;
        // Those would have it check what the player never does, such as draws the GPU counts.
        of.flags = wgpu::InstanceFlags::empty();

        wgpu::Instance::new(of)
    }

    /// The GPU that the system has for this, and to show `window` if there is one. None if there
    /// is no such.
    pub(super) fn new(instance: wgpu::Instance, window: Option<&wgpu::Surface>) -> Option<Self> {
        let options = wgpu::RequestAdapterOptions {
            compatible_surface: window,
            ..Default::default()
        };
        let adapter = now(instance.request_adapter(&options))?.ok()?;
        let can = window.map(|window| window.get_capabilities(&adapter).formats);
        let screens = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8Unorm,
        ];
        let screen = screens
            .into_iter()
            .find(|it| can.as_ref().is_none_or(|can| can.contains(it)))?;
        let asked = adapter.request_device(&wgpu::DeviceDescriptor {
            // Some phones have less, and what needs more there is a mistake when it is made.
            required_limits: wgpu::Limits::default().or_worse_values_from(&adapter.limits()),
            ..Default::default()
        });
        let (raw, queue) = now(asked)?.ok()?;
        let is_lost = Arc::new(AtomicBool::new(false));
        let told = is_lost.clone();
        raw.set_device_lost_callback(move |_, _| told.store(true, Ordering::Relaxed));
        // Without one it panics. What is in no scope is ThorVG's, and no mistake of a script.
        raw.on_uncaptured_error(Arc::new(|_| ()));

        Some(Self {
            instance,
            adapter,
            raw: ManuallyDrop::new(raw),
            queue: ManuallyDrop::new(queue),
            screen,
            is_lost,
        })
    }

    pub(super) fn can_show(&self, window: &wgpu::Surface) -> bool {
        let can = window.get_capabilities(&self.adapter);

        can.formats.contains(&self.screen)
    }

    /// Whether the GPU is gone, and this draws nothing more.
    pub(super) fn is_lost(&self) -> bool {
        self.is_lost.load(Ordering::Relaxed)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        // The crate waits for the GPU here, and panics if that takes too long. One that is lost
        // stays, as then it may have nothing to wait for.
        if self.is_lost() {
            return;
        }
        // SAFETY: neither is used again.
        let end = || unsafe {
            ManuallyDrop::drop(&mut self.queue);
            ManuallyDrop::drop(&mut self.raw);
        };
        let _ = catch_unwind(AssertUnwindSafe(end));
    }
}

/// # Safety
/// It is alive.
unsafe fn device<'a>(of: WGPUDevice) -> &'a Device {
    // SAFETY: the caller's.
    unsafe { &*of.cast() }
}

/// Whether the GPU is gone, and the device draws nothing more.
///
/// # Safety
/// The device is alive.
#[cfg(feature = "script-gpu")]
pub(crate) unsafe fn is_lost(of: WGPUDevice) -> bool {
    // SAFETY: the caller's.
    unsafe { device(of) }.is_lost()
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceAddRef(it: WGPUDevice) {
    // SAFETY: it is alive.
    unsafe { Arc::increment_strong_count(it.cast::<Device>()) };
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceRelease(it: WGPUDevice) {
    // SAFETY: whoever calls this has one of the counts.
    unsafe { Arc::decrement_strong_count(it.cast::<Device>()) };
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceGetQueue(it: WGPUDevice) -> WGPUQueue {
    // SAFETY: it is alive.
    WGPUQueue::new(wgpu::Queue::clone(&unsafe { device(it) }.queue))
}

thread_local! {
    /// The scopes that are open, each with the address of its device. The crate has them for a
    /// thread too.
    static SCOPES: RefCell<Vec<(usize, wgpu::ErrorScopeGuard)>> = const { RefCell::new(Vec::new()) };
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDevicePushErrorScope(it: WGPUDevice, filter: WGPUErrorFilter) {
    let filter = match filter {
        WGPUErrorFilter_OutOfMemory => wgpu::ErrorFilter::OutOfMemory,
        WGPUErrorFilter_Internal => wgpu::ErrorFilter::Internal,
        _ => wgpu::ErrorFilter::Validation,
    };
    // SAFETY: it is alive.
    let scope = unsafe { device(it) }.raw.push_error_scope(filter);
    SCOPES.with_borrow_mut(|open| open.push((it.addr(), scope)));
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDevicePopErrorScope(
    it: WGPUDevice,
    call: WGPUPopErrorScopeCallbackInfo,
) -> WGPUFuture {
    let scope = SCOPES.with_borrow_mut(|open| {
        let at = open.iter().rposition(|(of, _)| *of == it.addr())?;
        Some(open.remove(at).1)
    });
    let (status, error) = match scope {
        Some(scope) => (WGPUPopErrorScopeStatus_Success, now(scope.pop()).flatten()),
        None => (WGPUPopErrorScopeStatus_Error, None),
    };
    let kind = match error {
        None => WGPUErrorType_NoError,
        Some(wgpu::Error::OutOfMemory { .. }) => WGPUErrorType_OutOfMemory,
        Some(wgpu::Error::Validation { .. }) => WGPUErrorType_Validation,
        Some(wgpu::Error::Internal { .. }) => WGPUErrorType_Internal,
    };
    let why = error.map(|error| error.to_string()).unwrap_or_default();
    let said = WGPUStringView {
        data: why.as_ptr().cast(),
        length: why.len(),
    };
    if let Some(callback) = call.callback {
        // SAFETY: the text lives until this returns.
        unsafe { callback(status, kind, said, call.userdata1, call.userdata2) };
    }

    WGPUFuture { id: 0 }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateBuffer(
    it: WGPUDevice,
    of: *const WGPUBufferDescriptor,
) -> WGPUBuffer {
    // SAFETY: both are alive.
    let (device, of) = unsafe { (device(it), &*of) };

    WGPUBuffer::new(device.raw.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: of.size,
        usage: wgpu::BufferUsages::from_bits_truncate(of.usage as u32),
        mapped_at_creation: false,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferGetSize(it: WGPUBuffer) -> u64 {
    // SAFETY: it is alive.
    unsafe { it.get() }.size()
}

#[no_mangle]
pub unsafe extern "C" fn wgpuBufferDestroy(it: WGPUBuffer) {
    // SAFETY: it is alive.
    unsafe { it.get() }.destroy();
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateTexture(
    it: WGPUDevice,
    of: *const WGPUTextureDescriptor,
) -> WGPUTexture {
    // SAFETY: both are alive.
    let (device, of) = unsafe { (device(it), &*of) };

    WGPUTexture::new(device.raw.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent(of.size),
        mip_level_count: of.mipLevelCount,
        sample_count: of.sampleCount,
        dimension: wgpu::TextureDimension::D2,
        format: some_format(of.format),
        usage: wgpu::TextureUsages::from_bits_truncate(of.usage as u32),
        view_formats: &[],
    }))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuTextureGetWidth(it: WGPUTexture) -> u32 {
    // SAFETY: it is alive.
    unsafe { it.get() }.width()
}

#[no_mangle]
pub unsafe extern "C" fn wgpuTextureGetHeight(it: WGPUTexture) -> u32 {
    // SAFETY: it is alive.
    unsafe { it.get() }.height()
}

#[no_mangle]
pub unsafe extern "C" fn wgpuTextureGetFormat(it: WGPUTexture) -> WGPUTextureFormat {
    // SAFETY: it is alive.
    format_of(unsafe { it.get() }.format())
}

#[no_mangle]
pub unsafe extern "C" fn wgpuTextureDestroy(it: WGPUTexture) {
    // SAFETY: it is alive.
    unsafe { it.get() }.destroy();
}

#[no_mangle]
pub unsafe extern "C" fn wgpuTextureCreateView(
    it: WGPUTexture,
    of: *const WGPUTextureViewDescriptor,
) -> WGPUTextureView {
    let given = |count| (count != u32::MAX).then_some(count);
    // SAFETY: it is alive, and so is the description, if there is one.
    let (texture, of) = unsafe { (it.get(), of.as_ref()) };
    let of = of.map(|of| wgpu::TextureViewDescriptor {
        label: None,
        format: format(of.format),
        dimension: view_dimension(of.dimension),
        usage: (of.usage != 0).then(|| wgpu::TextureUsages::from_bits_truncate(of.usage as u32)),
        aspect: aspect(of.aspect),
        base_mip_level: of.baseMipLevel,
        mip_level_count: given(of.mipLevelCount),
        base_array_layer: of.baseArrayLayer,
        array_layer_count: given(of.arrayLayerCount),
    });

    WGPUTextureView::new(texture.create_view(&of.unwrap_or_default()))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateSampler(
    it: WGPUDevice,
    of: *const WGPUSamplerDescriptor,
) -> WGPUSampler {
    // SAFETY: both are alive.
    let (device, of) = unsafe { (device(it), &*of) };
    let address = |of| match of {
        WGPUAddressMode_Repeat => wgpu::AddressMode::Repeat,
        WGPUAddressMode_MirrorRepeat => wgpu::AddressMode::MirrorRepeat,
        _ => wgpu::AddressMode::ClampToEdge,
    };
    let filter = |of| match of {
        WGPUFilterMode_Linear => wgpu::FilterMode::Linear,
        _ => wgpu::FilterMode::Nearest,
    };

    WGPUSampler::new(device.raw.create_sampler(&wgpu::SamplerDescriptor {
        label: None,
        address_mode_u: address(of.addressModeU),
        address_mode_v: address(of.addressModeV),
        address_mode_w: address(of.addressModeW),
        mag_filter: filter(of.magFilter),
        min_filter: filter(of.minFilter),
        mipmap_filter: match of.mipmapFilter {
            WGPUMipmapFilterMode_Linear => wgpu::MipmapFilterMode::Linear,
            _ => wgpu::MipmapFilterMode::Nearest,
        },
        lod_min_clamp: of.lodMinClamp,
        lod_max_clamp: of.lodMaxClamp,
        compare: compare(of.compare),
        anisotropy_clamp: of.maxAnisotropy.max(1),
        border_color: None,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateShaderModule(
    it: WGPUDevice,
    of: *const WGPUShaderModuleDescriptor,
) -> WGPUShaderModule {
    // SAFETY: both are alive, and what follows is of the kind it says.
    let (device, label, code) = unsafe {
        let next = (*of).nextInChain;
        let code = if !next.is_null() && (*next).sType == WGPUSType_ShaderSourceWGSL {
            text((*next.cast::<WGPUShaderSourceWGSL>()).code)
        } else {
            None
        };
        (device(it), text((*of).label), code.unwrap_or_default())
    };
    let of = wgpu::ShaderModuleDescriptor {
        label: label.as_deref(),
        source: wgpu::ShaderSource::Wgsl(code),
    };

    WGPUShaderModule::new(device.raw.create_shader_module(of))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateBindGroupLayout(
    it: WGPUDevice,
    of: *const WGPUBindGroupLayoutDescriptor,
) -> WGPUBindGroupLayout {
    // SAFETY: all of it is alive.
    let (device, entries) = unsafe { (device(it), list((*of).entries, (*of).entryCount)) };
    let kind = |of: &WGPUBindGroupLayoutEntry| {
        let dimension = |of| view_dimension(of).unwrap_or(wgpu::TextureViewDimension::D2);
        if of.buffer.type_ != WGPUBufferBindingType_BindingNotUsed {
            let ty = match of.buffer.type_ {
                WGPUBufferBindingType_Undefined | WGPUBufferBindingType_Uniform => {
                    wgpu::BufferBindingType::Uniform
                }
                other => unknown("buffer binding", other),
            };
            wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: of.buffer.hasDynamicOffset != 0,
                min_binding_size: NonZeroU64::new(of.buffer.minBindingSize),
            }
        } else if of.sampler.type_ != WGPUSamplerBindingType_BindingNotUsed {
            wgpu::BindingType::Sampler(match of.sampler.type_ {
                WGPUSamplerBindingType_NonFiltering => wgpu::SamplerBindingType::NonFiltering,
                WGPUSamplerBindingType_Comparison => wgpu::SamplerBindingType::Comparison,
                _ => wgpu::SamplerBindingType::Filtering,
            })
        } else if of.texture.sampleType != WGPUTextureSampleType_BindingNotUsed {
            let filterable = of.texture.sampleType != WGPUTextureSampleType_UnfilterableFloat;
            wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable },
                view_dimension: dimension(of.texture.viewDimension),
                multisampled: of.texture.multisampled != 0,
            }
        } else {
            wgpu::BindingType::StorageTexture {
                access: match of.storageTexture.access {
                    WGPUStorageTextureAccess_ReadOnly => wgpu::StorageTextureAccess::ReadOnly,
                    WGPUStorageTextureAccess_ReadWrite => wgpu::StorageTextureAccess::ReadWrite,
                    _ => wgpu::StorageTextureAccess::WriteOnly,
                },
                format: some_format(of.storageTexture.format),
                view_dimension: dimension(of.storageTexture.viewDimension),
            }
        }
    };
    let entries: Vec<_> = entries
        .iter()
        .map(|of| wgpu::BindGroupLayoutEntry {
            binding: of.binding,
            visibility: wgpu::ShaderStages::from_bits_truncate(of.visibility as u32),
            ty: kind(of),
            count: NonZeroU32::new(of.bindingArraySize),
        })
        .collect();
    let of = wgpu::BindGroupLayoutDescriptor {
        label: None,
        entries: &entries,
    };

    WGPUBindGroupLayout::new(device.raw.create_bind_group_layout(&of))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateBindGroup(
    it: WGPUDevice,
    of: *const WGPUBindGroupDescriptor,
) -> WGPUBindGroup {
    // SAFETY: all of it is alive.
    let (device, layout, entries) = unsafe {
        let entries = list((*of).entries, (*of).entryCount);
        (device(it), (*of).layout.get(), entries)
    };
    let entries: Vec<_> = entries
        .iter()
        .map(|of| {
            // SAFETY: as above.
            let resource = unsafe {
                if !of.buffer.is_null() {
                    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: of.buffer.get(),
                        offset: of.offset,
                        size: NonZeroU64::new(of.size).filter(|size| *size != NonZeroU64::MAX),
                    })
                } else if !of.sampler.is_null() {
                    wgpu::BindingResource::Sampler(of.sampler.get())
                } else {
                    wgpu::BindingResource::TextureView(of.textureView.get())
                }
            };
            wgpu::BindGroupEntry {
                binding: of.binding,
                resource,
            }
        })
        .collect();

    WGPUBindGroup::new(device.raw.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &entries,
    }))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreatePipelineLayout(
    it: WGPUDevice,
    of: *const WGPUPipelineLayoutDescriptor,
) -> WGPUPipelineLayout {
    // SAFETY: all of it is alive.
    let (device, layouts): (_, Vec<_>) = unsafe {
        let layouts = list((*of).bindGroupLayouts, (*of).bindGroupLayoutCount).iter();
        let layouts = layouts.map(|of| (!of.is_null()).then(|| &*of.get()));
        (device(it), layouts.collect())
    };
    let of = wgpu::PipelineLayoutDescriptor {
        label: None,
        bind_group_layouts: &layouts,
        immediate_size: 0,
    };

    WGPUPipelineLayout::new(device.raw.create_pipeline_layout(&of))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateRenderPipeline(
    it: WGPUDevice,
    of: *const WGPURenderPipelineDescriptor,
) -> WGPURenderPipeline {
    // SAFETY: all of it is alive, here and below.
    let (device, of) = unsafe { (device(it), &*of) };
    let buffers = unsafe { list(of.vertex.buffers, of.vertex.bufferCount) };
    let attributes: Vec<Vec<_>> = buffers
        .iter()
        .map(|of| {
            let attributes = unsafe { list(of.attributes, of.attributeCount) }.iter();
            let attributes = attributes.map(|of| wgpu::VertexAttribute {
                format: vertex_format(of.format),
                offset: of.offset,
                shader_location: of.shaderLocation,
            });
            attributes.collect()
        })
        .collect();
    let buffers: Vec<_> = buffers
        .iter()
        .zip(&attributes)
        .map(|(of, attributes)| wgpu::VertexBufferLayout {
            array_stride: of.arrayStride,
            step_mode: match of.stepMode {
                WGPUVertexStepMode_Instance => wgpu::VertexStepMode::Instance,
                _ => wgpu::VertexStepMode::Vertex,
            },
            attributes,
        })
        .collect();
    let fragment = unsafe { of.fragment.as_ref() };
    let targets = fragment.map_or(&[][..], |of| unsafe { list(of.targets, of.targetCount) });
    let targets: Vec<_> = targets
        .iter()
        .map(|of| {
            Some(wgpu::ColorTargetState {
                // It is so that ThorVG draws on a window, and on nothing else.
                format: match format(of.format)? {
                    wgpu::TextureFormat::Bgra8Unorm => device.screen,
                    other => other,
                },
                blend: unsafe { of.blend.as_ref() }.map(|of| wgpu::BlendState {
                    color: blend(of.color),
                    alpha: blend(of.alpha),
                }),
                write_mask: wgpu::ColorWrites::from_bits_truncate(of.writeMask as u32),
            })
        })
        .collect();
    let (label, vertex_entry) = unsafe { (text(of.label), text(of.vertex.entryPoint)) };
    let fragment_entry = fragment.and_then(|of| unsafe { text(of.entryPoint) });
    let depth_stencil = unsafe { of.depthStencil.as_ref() }.map(|of| wgpu::DepthStencilState {
        format: some_format(of.format),
        depth_write_enabled: match of.depthWriteEnabled {
            WGPUOptionalBool_False => Some(false),
            WGPUOptionalBool_True => Some(true),
            _ => None,
        },
        depth_compare: compare(of.depthCompare),
        stencil: wgpu::StencilState {
            front: stencil(of.stencilFront),
            back: stencil(of.stencilBack),
            read_mask: of.stencilReadMask,
            write_mask: of.stencilWriteMask,
        },
        bias: wgpu::DepthBiasState {
            constant: of.depthBias,
            slope_scale: of.depthBiasSlopeScale,
            clamp: of.depthBiasClamp,
        },
    });
    let topology = match of.primitive.topology {
        WGPUPrimitiveTopology_Undefined | WGPUPrimitiveTopology_TriangleList => {
            wgpu::PrimitiveTopology::TriangleList
        }
        other => unknown("topology", other),
    };
    let made = wgpu::RenderPipelineDescriptor {
        label: label.as_deref(),
        layout: (!of.layout.is_null()).then(|| unsafe { &*of.layout.get() }),
        vertex: wgpu::VertexState {
            module: unsafe { of.vertex.module.get() },
            entry_point: vertex_entry.as_deref(),
            compilation_options: Default::default(),
            buffers: &buffers,
        },
        primitive: wgpu::PrimitiveState {
            topology,
            strip_index_format: index_format(of.primitive.stripIndexFormat),
            front_face: match of.primitive.frontFace {
                WGPUFrontFace_CW => wgpu::FrontFace::Cw,
                _ => wgpu::FrontFace::Ccw,
            },
            cull_mode: match of.primitive.cullMode {
                WGPUCullMode_Front => Some(wgpu::Face::Front),
                WGPUCullMode_Back => Some(wgpu::Face::Back),
                _ => None,
            },
            ..Default::default()
        },
        depth_stencil,
        multisample: wgpu::MultisampleState {
            count: of.multisample.count.max(1),
            mask: of.multisample.mask.into(),
            alpha_to_coverage_enabled: of.multisample.alphaToCoverageEnabled != 0,
        },
        fragment: fragment.map(|of| wgpu::FragmentState {
            module: unsafe { of.module.get() },
            entry_point: fragment_entry.as_deref(),
            compilation_options: Default::default(),
            targets: &targets,
        }),
        multiview_mask: None,
        cache: None,
    };

    WGPURenderPipeline::new(device.raw.create_render_pipeline(&made))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateComputePipeline(
    it: WGPUDevice,
    of: *const WGPUComputePipelineDescriptor,
) -> WGPUComputePipeline {
    // SAFETY: all of it is alive.
    let (device, of, entry) = unsafe { (device(it), &*of, text((*of).compute.entryPoint)) };
    let made = wgpu::ComputePipelineDescriptor {
        label: None,
        // SAFETY: as above.
        layout: (!of.layout.is_null()).then(|| unsafe { &*of.layout.get() }),
        module: unsafe { of.compute.module.get() },
        entry_point: entry.as_deref(),
        compilation_options: Default::default(),
        cache: None,
    };

    WGPUComputePipeline::new(device.raw.create_compute_pipeline(&made))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuDeviceCreateCommandEncoder(
    it: WGPUDevice,
    _: *const WGPUCommandEncoderDescriptor,
) -> WGPUCommandEncoder {
    // SAFETY: it is alive.
    let device = unsafe { device(it) };
    let encoder = device.raw.create_command_encoder(&Default::default());

    WGPUCommandEncoder::new(Some(encoder))
}

/// The encoder until it is finished. Nothing is called on it after.
///
/// # Safety
/// It is alive.
unsafe fn encoder<'a>(it: WGPUCommandEncoder) -> &'a mut wgpu::CommandEncoder {
    // SAFETY: the caller's.
    unsafe { it.get() }.as_mut().expect("it is not finished")
}

#[no_mangle]
pub unsafe extern "C" fn wgpuCommandEncoderFinish(
    it: WGPUCommandEncoder,
    _: *const WGPUCommandBufferDescriptor,
) -> WGPUCommandBuffer {
    // SAFETY: it is alive.
    let encoder = unsafe { it.get() }.take();

    WGPUCommandBuffer::new(encoder.map(wgpu::CommandEncoder::finish))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuCommandEncoderCopyTextureToTexture(
    it: WGPUCommandEncoder,
    from: *const WGPUTexelCopyTextureInfo,
    to: *const WGPUTexelCopyTextureInfo,
    size: *const WGPUExtent3D,
) {
    // SAFETY: all of it is alive.
    unsafe {
        encoder(it).copy_texture_to_texture(texture_copy(from), texture_copy(to), extent(*size));
    }
}

fn operations<T>(load: WGPULoadOp, store: WGPUStoreOp, clear: T) -> Option<wgpu::Operations<T>> {
    Some(wgpu::Operations {
        load: match load {
            WGPULoadOp_Undefined => return None,
            WGPULoadOp_Clear => wgpu::LoadOp::Clear(clear),
            _ => wgpu::LoadOp::Load,
        },
        store: match store {
            WGPUStoreOp_Discard => wgpu::StoreOp::Discard,
            _ => wgpu::StoreOp::Store,
        },
    })
}

#[no_mangle]
pub unsafe extern "C" fn wgpuCommandEncoderBeginRenderPass(
    it: WGPUCommandEncoder,
    of: *const WGPURenderPassDescriptor,
) -> WGPURenderPassEncoder {
    // SAFETY: all of it is alive, here and below.
    let of = unsafe { &*of };
    let colors = unsafe { list(of.colorAttachments, of.colorAttachmentCount) }.iter();
    let colors = colors.map(|of| {
        let WGPUColor { r, g, b, a } = of.clearValue;
        Some(wgpu::RenderPassColorAttachment {
            view: (!of.view.is_null()).then(|| unsafe { &*of.view.get() })?,
            depth_slice: (of.depthSlice != u32::MAX).then_some(of.depthSlice),
            resolve_target: (!of.resolveTarget.is_null())
                .then(|| unsafe { &*of.resolveTarget.get() }),
            ops: operations(of.loadOp, of.storeOp, wgpu::Color { r, g, b, a })?,
        })
    });
    let colors: Vec<_> = colors.collect();
    let depth = unsafe { of.depthStencilAttachment.as_ref() };
    let depth = depth.map(|of| wgpu::RenderPassDepthStencilAttachment {
        view: unsafe { of.view.get() },
        depth_ops: operations(of.depthLoadOp, of.depthStoreOp, of.depthClearValue)
            .filter(|_| of.depthReadOnly == 0),
        stencil_ops: operations(of.stencilLoadOp, of.stencilStoreOp, of.stencilClearValue)
            .filter(|_| of.stencilReadOnly == 0),
    });
    let made = wgpu::RenderPassDescriptor {
        color_attachments: &colors,
        depth_stencil_attachment: depth,
        ..Default::default()
    };
    let pass = unsafe { encoder(it) }.begin_render_pass(&made);

    WGPURenderPassEncoder::new(Some(pass.forget_lifetime()))
}

/// Does nothing on a pass that has ended.
macro_rules! on_pass {
    ($($name:ident($handle:ident $(, $arg:ident: $type:ty)*) |$pass:ident| $do:expr;)*) => {$(
        #[no_mangle]
        pub unsafe extern "C" fn $name(it: $handle $(, $arg: $type)*) {
            // SAFETY: it is alive, and so is what is given with it.
            unsafe {
                if let Some($pass) = it.get() {
                    $do;
                }
            }
        }
    )*};
}

on_pass! {
    wgpuRenderPassEncoderSetPipeline(WGPURenderPassEncoder, pipeline: WGPURenderPipeline)
        |pass| pass.set_pipeline(pipeline.get());
    wgpuRenderPassEncoderSetBindGroup(
        WGPURenderPassEncoder, at: u32, group: WGPUBindGroup, count: usize, offsets: *const u32
    ) |pass| pass.set_bind_group(at, &*group.get(), list(offsets, count));
    wgpuRenderPassEncoderSetVertexBuffer(
        WGPURenderPassEncoder, slot: u32, buffer: WGPUBuffer, offset: u64, size: u64
    ) |pass| if let Some(part) = part(buffer, offset, size) {
        pass.set_vertex_buffer(slot, part);
    };
    wgpuRenderPassEncoderSetIndexBuffer(
        WGPURenderPassEncoder, buffer: WGPUBuffer, format: WGPUIndexFormat, offset: u64, size: u64
    ) |pass| if let (Some(part), Some(format)) = (part(buffer, offset, size), index_format(format)) {
        pass.set_index_buffer(part, format);
    };
    wgpuRenderPassEncoderSetScissorRect(WGPURenderPassEncoder, x: u32, y: u32, w: u32, h: u32)
        |pass| pass.set_scissor_rect(x, y, w, h);
    wgpuRenderPassEncoderSetStencilReference(WGPURenderPassEncoder, reference: u32)
        |pass| pass.set_stencil_reference(reference);
    wgpuRenderPassEncoderDraw(
        WGPURenderPassEncoder, corners: u32, copies: u32, first: u32, first_copy: u32
    ) |pass| pass.draw(
        first..first.saturating_add(corners),
        first_copy..first_copy.saturating_add(copies),
    );
    wgpuRenderPassEncoderDrawIndexed(
        WGPURenderPassEncoder, indices: u32, copies: u32, first: u32, base: i32, first_copy: u32
    ) |pass| pass.draw_indexed(
        first..first.saturating_add(indices),
        base,
        first_copy..first_copy.saturating_add(copies),
    );
    wgpuComputePassEncoderSetPipeline(WGPUComputePassEncoder, pipeline: WGPUComputePipeline)
        |pass| pass.set_pipeline(pipeline.get());
    wgpuComputePassEncoderSetBindGroup(
        WGPUComputePassEncoder, at: u32, group: WGPUBindGroup, count: usize, offsets: *const u32
    ) |pass| pass.set_bind_group(at, &*group.get(), list(offsets, count));
    wgpuComputePassEncoderDispatchWorkgroups(WGPUComputePassEncoder, x: u32, y: u32, z: u32)
        |pass| pass.dispatch_workgroups(x, y, z);
}

#[no_mangle]
pub unsafe extern "C" fn wgpuRenderPassEncoderEnd(it: WGPURenderPassEncoder) {
    // SAFETY: it is alive. A pass ends where the crate drops it.
    drop(unsafe { it.get() }.take());
}

#[no_mangle]
pub unsafe extern "C" fn wgpuCommandEncoderBeginComputePass(
    it: WGPUCommandEncoder,
    _: *const WGPUComputePassDescriptor,
) -> WGPUComputePassEncoder {
    // SAFETY: it is alive.
    let pass = unsafe { encoder(it) }.begin_compute_pass(&Default::default());

    WGPUComputePassEncoder::new(Some(pass.forget_lifetime()))
}

#[no_mangle]
pub unsafe extern "C" fn wgpuComputePassEncoderEnd(it: WGPUComputePassEncoder) {
    // SAFETY: as for a render pass.
    drop(unsafe { it.get() }.take());
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueSubmit(
    it: WGPUQueue,
    count: usize,
    commands: *const WGPUCommandBuffer,
) {
    // SAFETY: all of it is alive.
    unsafe {
        let commands = list(commands, count).iter();
        it.get().submit(commands.filter_map(|of| of.get().take()));
    }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueWriteBuffer(
    it: WGPUQueue,
    buffer: WGPUBuffer,
    offset: u64,
    data: *const c_void,
    size: usize,
) {
    // SAFETY: all of it is alive, and there is as much.
    unsafe {
        let data = list(data.cast::<u8>(), size);
        it.get().write_buffer(buffer.get(), offset, data);
    }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuQueueWriteTexture(
    it: WGPUQueue,
    to: *const WGPUTexelCopyTextureInfo,
    data: *const c_void,
    data_size: usize,
    layout: *const WGPUTexelCopyBufferLayout,
    size: *const WGPUExtent3D,
) {
    // SAFETY: all of it is alive, and there is as much.
    unsafe {
        let data = list(data.cast::<u8>(), data_size);
        it.get().write_texture(
            texture_copy(to),
            data,
            buffer_layout(*layout),
            extent(*size),
        );
    }
}

/// For tests and benches, which draw on a texture in place of a window.
#[cfg(any(test, feature = "script-bench"))]
pub(crate) mod bench {
    use super::*;

    #[cfg(feature = "script-gpu")]
    pub(crate) fn new_device() -> Option<WGPUDevice> {
        let device = Device::new(Device::instance(), None)?;

        Some(Arc::into_raw(Arc::new(device)).cast_mut().cast())
    }

    /// Until the GPU has done all it was given.
    ///
    /// # Safety
    /// The device is alive.
    pub(crate) unsafe fn wait(of: WGPUDevice) {
        // SAFETY: the caller's.
        let device = unsafe { device(of) };
        if !device.is_lost() {
            let wait = || device.raw.poll(wgpu::PollType::wait_indefinitely());
            // It panics if it finds the GPU gone.
            let _ = catch_unwind(AssertUnwindSafe(wait));
        }
    }

    /// Has the GPU be gone.
    ///
    /// # Safety
    /// The device is alive.
    #[cfg(test)]
    pub(crate) unsafe fn lose(of: WGPUDevice) {
        // SAFETY: the caller's.
        unsafe {
            device(of).raw.destroy();
            // Of one that ends this way, and not by itself, it is told where it is waited for.
            wait(of);
        }
    }

    /// The pixels of a texture that has four bytes for each.
    ///
    /// # Safety
    /// Both are alive.
    pub(crate) unsafe fn read(of: WGPUDevice, from: WGPUTexture) -> Vec<u32> {
        // SAFETY: the caller's.
        let (device, texture) = unsafe { (device(of), from.get()) };
        let size = texture.size();
        let row = (4 * size.width).next_multiple_of(256);
        let buffer = device.raw.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(row) * u64::from(size.height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.raw.create_command_encoder(&Default::default());
        let into = wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
        };
        encoder.copy_texture_to_buffer(texture.as_image_copy(), into, size);
        device.queue.submit([encoder.finish()]);
        let all = buffer.slice(..);
        all.map_async(wgpu::MapMode::Read, |it| it.expect("it can be read"));
        // SAFETY: the caller's.
        unsafe { wait(of) };
        let bytes = all.get_mapped_range();
        let rows = bytes.chunks_exact(row as usize);
        let rows = rows.flat_map(|row| &row.as_chunks::<4>().0[..size.width as usize]);

        rows.map(|pixel| u32::from_le_bytes(*pixel)).collect()
    }
}
