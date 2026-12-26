//! What a script draws on the GPU, over `webgpu.h` as `webgpu/mod.rs` has it.
//!
//! It is with the device that ThorVG draws with, so that a picture node has the texture of a surface
//! itself. Where ThorVG draws on the CPU or with OpenGL there are no shaders.

#![allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code
)]

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::gpu_rules::{
    check_mesh, check_pixels, check_surface, pixel_bytes, pixel_count, pixel_work, put, Kept, GONE,
    MAX_VALUES, NOT_SHOWN,
};
use crate::scene::{Refused, Scene};

use crate::webgpu::h::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::webgpu::native::is_lost;

mod wgsl;

const SLOTS: usize = 8;
/// How many bytes the numbers of all draws have before a submit, and what those of each start at
/// a multiple of.
const VALUES_ROOM: usize = 1 << 20;
const VALUES_STEP: usize = 256;
/// How many bind groups a material keeps, for one that reads other surfaces in turn.
const GROUPS: usize = 8;
/// How many bytes wait for the next submit at most, as the GPU has a copy of them until then.
const MAX_WAITING: usize = 32 << 20;
/// How many different mistakes are told. One that comes in each frame is told once.
const MAX_SAID: usize = 32;
const COLOR: WGPUTextureFormat = WGPUTextureFormat_RGBA8Unorm;
const HALF: WGPUTextureFormat = WGPUTextureFormat_RGBA16Float;
const DEPTH: WGPUTextureFormat = WGPUTextureFormat_Depth24Plus;
const TRUE: WGPUOptionalBool = WGPUOptionalBool_True;
const FALSE: WGPUOptionalBool = WGPUOptionalBool_False;
/// How many frames that drew something go by before a texture ends that ThorVG showed: it lets go
/// of it with the next one.
const REST: u8 = 3;
/// Covers the surface with one triangle.
const FILL: &str = "@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1.0, 3.0, i == 2u), select(-1.0, 3.0, i == 1u), 0.0, 1.0); }";

/// The mistakes that the GPU found, for the log.
#[derive(Default)]
struct Said {
    new: Vec<String>,
    /// All there were, so as to tell each once.
    all: Vec<String>,
}

impl Said {
    fn add(&mut self, why: &[u8]) {
        let why = String::from_utf8_lossy(why);
        // A browser says this of all that has to do with what it already told of.
        if why.contains("is invalid due to a previous error") {
            return;
        }
        let why = why.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.all.len() < MAX_SAID && !self.all.contains(&why) {
            self.all.push(why.clone());
            self.new.push(why);
        }
    }
}

/// What the GPU has against something, which a browser tells some frames later.
#[derive(Default)]
struct Verdict {
    is_bad: Cell<bool>,
    /// The answers to come.
    open: Cell<u32>,
}

impl Verdict {
    fn is_bad(&self) -> bool {
        self.is_bad.get()
    }

    fn is_open(&self) -> bool {
        self.open.get() > 0
    }
}

fn text(of: &str) -> WGPUStringView {
    WGPUStringView {
        data: of.as_ptr().cast(),
        length: of.len(),
    }
}

/// All zeros, which in `webgpu.h` is a struct with nothing set.
fn zeroed<T>() -> T {
    // SAFETY: only used for structs of numbers and pointers of `webgpu.h`.
    unsafe { std::mem::zeroed() }
}

#[derive(Clone, Copy, PartialEq)]
struct Look {
    format: WGPUTextureFormat,
    blend: u32,
    has_depth: bool,
    is_fill: bool,
}

struct Pipeline {
    look: Look,
    layout: Vec<u8>,
    raw: WGPURenderPipeline,
    /// Which of the device's layouts it has.
    bound: usize,
    made: Rc<Verdict>,
    /// Some mistakes show only in a draw.
    drawn: Option<Rc<Verdict>>,
}

impl Pipeline {
    fn is_bad(&self) -> bool {
        self.made.is_bad() || self.drawn.as_ref().is_some_and(|it| it.is_bad())
    }

    /// Whether a draw with it may still turn out to be a mistake.
    fn is_open(&self) -> bool {
        self.made.is_open() || self.drawn.as_ref().is_none_or(|it| it.is_open())
    }
}

struct Shader {
    /// The file it is of, for who reads the log.
    name: String,
    raw: WGPUShaderModule,
    /// A bit for each binding it uses, and the first always.
    bindings: u32,
    /// How many bytes of numbers a draw with it has.
    values: usize,
    skips_pixels: bool,
    verdict: Rc<Verdict>,
    pipelines: RefCell<Vec<Pipeline>>,
}

impl Drop for Shader {
    fn drop(&mut self) {
        // SAFETY: none of it is used again.
        unsafe {
            for pipeline in self.pipelines.get_mut() {
                wgpuRenderPipelineRelease(pipeline.raw);
            }
            wgpuShaderModuleRelease(self.raw);
        }
    }
}

impl Shader {
    fn has_slot(&self, slot: usize) -> bool {
        (self.bindings >> (1 + 2 * slot)) & 1 == 1
    }
}

struct Material {
    /// It goes on when the script has dropped its own.
    shader: Rc<Shader>,
    values: Vec<u8>,
    slots: [Option<usize>; SLOTS],
    blend: u32,
    has_depth: bool,
    groups: Vec<Group>,
}

impl Material {
    /// Whether its shader reads this surface.
    fn reads(&self, surface: usize) -> bool {
        let mut slots = self.slots.iter().enumerate();
        slots.any(|(slot, of)| *of == Some(surface) && self.shader.has_slot(slot))
    }
}

/// What a draw reads, as the GPU has it.
struct Group {
    raw: WGPUBindGroup,
    bound: usize,
    /// The images it has, by `nth`, and 0 for a slot that its shader does not use.
    images: [u32; SLOTS],
}

impl Drop for Group {
    fn drop(&mut self) {
        // SAFETY: it is not used again.
        unsafe { wgpuBindGroupRelease(self.raw) };
    }
}

/// The bindings that a pipeline has, which are the same for all shaders that use the same.
struct Bound {
    bindings: u32,
    is_fill: bool,
    layout: WGPUBindGroupLayout,
    pipelines: WGPUPipelineLayout,
}

struct Mesh {
    layout: Vec<u8>,
    /// Null without a GPU.
    corners: [WGPUBuffer; 2],
    corners_len: u64,
    count: u32,
    verdict: Rc<Verdict>,
}

impl Mesh {
    fn bytes(&self) -> u64 {
        self.corners_len + 4 * u64::from(self.count)
    }
}

#[derive(Clone, Copy)]
struct Image {
    texture: WGPUTexture,
    view: WGPUTextureView,
    /// Tells it from all others. Where it is may be another later.
    nth: u32,
}

struct Surface {
    size: [u32; 2],
    format: WGPUTextureFormat,
    /// Null without a GPU.
    now: Image,
    verdict: Rc<Verdict>,
    /// What it was, for a shader that reads what it draws on.
    before: Option<Image>,
    depth: Option<Image>,
    is_depth_new: bool,
    is_changed: bool,
    /// ThorVG has the texture itself, to show it.
    is_lent: bool,
    /// The script has let go of it.
    is_dropped: bool,
    /// The frames to go until it may end.
    rest: u8,
}

struct Pass {
    raw: WGPURenderPassEncoder,
    surface: usize,
    has_depth: bool,
}

struct Device {
    raw: WGPUDevice,
    queue: WGPUQueue,
    bounds: RefCell<Vec<Bound>>,
    sampler: WGPUSampler,
    blank: Image,
    fill: WGPUShaderModule,
    values: WGPUBuffer,
    /// What goes there with the next submit.
    written: Vec<u8>,
    /// But in a browser there are error scopes for as long as there is one, see [`watch`].
    encoder: WGPUCommandEncoder,
    pass: Option<Pass>,
    /// Bytes that wait for the next submit.
    waiting: usize,
    said: Rc<RefCell<Said>>,
}

#[derive(Default)]
pub(crate) struct Gpu {
    /// The one that ThorVG draws with, until a `Device` is made of it.
    held: Option<WGPUDevice>,
    device: Option<Device>,
    shaders: Vec<Option<Rc<Shader>>>,
    materials: Vec<Option<Material>>,
    meshes: Vec<Option<Mesh>>,
    surfaces: Vec<Option<Surface>>,
    /// How many of them the script has let go of.
    dropped: usize,
    kept: Kept,
    said: Rc<RefCell<Said>>,
}

/// Has whatever goes wrong with a device from here on kept for [`verdict`], and not told to who
/// made the device.
fn watch(device: WGPUDevice) {
    // SAFETY: the device is alive.
    unsafe {
        wgpuDevicePushErrorScope(device, WGPUErrorFilter_Validation);
        wgpuDevicePushErrorScope(device, WGPUErrorFilter_OutOfMemory);
    }
}

/// What went wrong since [`watch`], which is also told in the log. A browser answers later, and
/// wgpu before this returns.
fn verdict(device: WGPUDevice, said: &Rc<RefCell<Said>>) -> Rc<Verdict> {
    struct Asked {
        said: Rc<RefCell<Said>>,
        verdict: Rc<Verdict>,
    }
    unsafe extern "C" fn told(
        _: WGPUPopErrorScopeStatus,
        kind: WGPUErrorType,
        why: WGPUStringView,
        asked: *mut c_void,
        _: *mut c_void,
    ) {
        // SAFETY: it is the box below, and this is called once.
        let Asked { said, verdict } = *unsafe { Box::from_raw(asked.cast::<Asked>()) };
        verdict.open.set(verdict.open.get() - 1);
        if kind != WGPUErrorType_NoError {
            verdict.is_bad.set(true);
            // SAFETY: it is as long as is said.
            let why = unsafe { std::slice::from_raw_parts(why.data.cast::<u8>(), why.length) };
            said.borrow_mut().add(why);
        }
    }
    // One for each scope.
    let verdict = Rc::new(Verdict {
        open: Cell::new(2),
        ..Verdict::default()
    });
    for _ in 0..2 {
        let asked = Box::new(Asked {
            said: said.clone(),
            verdict: verdict.clone(),
        });
        let mut call: WGPUPopErrorScopeCallbackInfo = zeroed();
        call.mode = WGPUCallbackMode_AllowSpontaneous;
        call.callback = Some(told);
        call.userdata1 = Box::into_raw(asked).cast();
        // SAFETY: the device is alive, and `watch` began the scope.
        unsafe { wgpuDevicePopErrorScope(device, call) };
    }

    verdict
}

/// What `make` answers, and what the GPU has against it.
fn checked<T>(
    device: WGPUDevice,
    said: &Rc<RefCell<Said>>,
    make: impl FnOnce() -> T,
) -> (T, Rc<Verdict>) {
    watch(device);
    let made = make();

    (made, verdict(device, said))
}

/// Has a device that is only lent stay for as long as it is used here.
#[cfg(not(target_arch = "wasm32"))]
fn hold(device: WGPUDevice) -> WGPUDevice {
    // SAFETY: it is alive.
    unsafe { wgpuDeviceAddRef(device) };
    device
}

#[cfg(target_arch = "wasm32")]
fn hold(device: WGPUDevice) -> WGPUDevice {
    // SAFETY: it is alive.
    unsafe { crate::wasm::webgpu_stubs::hold_device(device.cast()).cast() }
}

fn each_bit(of: u32) -> impl Iterator<Item = u32> {
    (0..32).filter(move |bit| (of >> bit) & 1 == 1)
}

fn module(device: WGPUDevice, name: &str, code: &str) -> WGPUShaderModule {
    let mut source: WGPUShaderSourceWGSL = zeroed();
    source.chain.sType = WGPUSType_ShaderSourceWGSL;
    source.code = text(code);
    let mut of: WGPUShaderModuleDescriptor = zeroed();
    of.label = text(name);
    of.nextInChain = (&raw mut source).cast();
    // SAFETY: all of it lives until this returns.
    unsafe { wgpuDeviceCreateShaderModule(device, &of) }
}

fn buffer(device: WGPUDevice, size: u64, usage: WGPUBufferUsage) -> WGPUBuffer {
    let mut of: WGPUBufferDescriptor = zeroed();
    (of.size, of.usage) = (size, usage);
    // SAFETY: the device is alive.
    unsafe { wgpuDeviceCreateBuffer(device, &of) }
}

/// What a script pays for an image. One of [`DEPTH`] takes as much as one of colors.
fn image_bytes(size: [u32; 2], format: WGPUTextureFormat) -> u64 {
    pixel_bytes(size, u32::from(format == HALF))
}

fn image(device: WGPUDevice, [w, h]: [u32; 2], format: WGPUTextureFormat) -> Image {
    let mut of: WGPUTextureDescriptor = zeroed();
    of.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding;
    if format != DEPTH {
        of.usage |= WGPUTextureUsage_CopySrc | WGPUTextureUsage_CopyDst;
    }
    of.dimension = WGPUTextureDimension_2D;
    of.size = WGPUExtent3D {
        width: w,
        height: h,
        depthOrArrayLayers: 1,
    };
    (of.format, of.mipLevelCount, of.sampleCount) = (format, 1, 1);
    let mut look: WGPUTextureViewDescriptor = zeroed();
    look.format = format;
    look.dimension = WGPUTextureViewDimension_2D;
    (look.mipLevelCount, look.arrayLayerCount) = (1, 1);
    look.aspect = WGPUTextureAspect_All;
    look.usage = of.usage;
    static NTH: AtomicU32 = AtomicU32::new(1);
    let nth = NTH.fetch_add(1, Ordering::Relaxed);
    // SAFETY: the device is alive.
    unsafe {
        let texture = wgpuDeviceCreateTexture(device, &of);
        let view = wgpuTextureCreateView(texture, &look);
        Image { texture, view, nth }
    }
}

impl Image {
    /// Only lets go of it: ThorVG may still show it.
    fn end(self) {
        // SAFETY: it is not used again.
        unsafe {
            wgpuTextureViewRelease(self.view);
            wgpuTextureRelease(self.texture);
        }
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.end_pass();
        // SAFETY: none of it is used again, and what the GPU still does keeps what it needs.
        unsafe {
            if !self.encoder.is_null() {
                wgpuCommandEncoderRelease(self.encoder);
                #[cfg(not(target_arch = "wasm32"))]
                verdict(self.raw, &self.said);
            }
            self.blank.end();
            wgpuBufferRelease(self.values);
            wgpuShaderModuleRelease(self.fill);
            wgpuSamplerRelease(self.sampler);
            for bound in self.bounds.get_mut() {
                wgpuPipelineLayoutRelease(bound.pipelines);
                wgpuBindGroupLayoutRelease(bound.layout);
            }
            wgpuQueueRelease(self.queue);
            wgpuDeviceRelease(self.raw);
        }
    }
}

impl Device {
    /// Takes over a device that is held.
    fn new(raw: WGPUDevice, said: Rc<RefCell<Said>>) -> Self {
        let mut sampled: WGPUSamplerDescriptor = zeroed();
        let clamp = WGPUAddressMode_ClampToEdge;
        (
            sampled.addressModeU,
            sampled.addressModeV,
            sampled.addressModeW,
        ) = (clamp, clamp, clamp);
        sampled.magFilter = WGPUFilterMode_Linear;
        sampled.minFilter = WGPUFilterMode_Linear;
        sampled.mipmapFilter = WGPUMipmapFilterMode_Nearest;
        (sampled.lodMaxClamp, sampled.maxAnisotropy) = (32.0, 1);
        // SAFETY: the device is alive, and what is pointed to lives until each returns.
        unsafe {
            Self {
                raw,
                queue: wgpuDeviceGetQueue(raw),
                bounds: RefCell::default(),
                sampler: wgpuDeviceCreateSampler(raw, &sampled),
                blank: image(raw, [1, 1], COLOR),
                fill: module(raw, "", FILL),
                values: buffer(
                    raw,
                    VALUES_ROOM as u64,
                    WGPUBufferUsage_Uniform | WGPUBufferUsage_CopyDst,
                ),
                written: Vec::new(),
                encoder: null_mut(),
                pass: None,
                waiting: 0,
                said,
            }
        }
    }

    /// Which of the layouts has these bindings, and makes it if none has.
    fn bound(&self, bindings: u32, is_fill: bool) -> usize {
        let mut known = self.bounds.borrow_mut();
        let mut all = known.iter();
        if let Some(at) = all.position(|it| (it.bindings, it.is_fill) == (bindings, is_fill)) {
            return at;
        }
        // The shader that covers a surface is the player's own, and reads nothing.
        let mut seen_by = WGPUShaderStage_Fragment;
        if !is_fill {
            seen_by |= WGPUShaderStage_Vertex;
        }
        let mut entries: Vec<WGPUBindGroupLayoutEntry> = Vec::new();
        for binding in each_bit(bindings) {
            let mut entry: WGPUBindGroupLayoutEntry = zeroed();
            (entry.binding, entry.visibility) = (binding, seen_by);
            if binding == 0 {
                entry.buffer.type_ = WGPUBufferBindingType_Uniform;
                entry.buffer.hasDynamicOffset = 1;
            } else if binding % 2 == 1 {
                entry.texture.sampleType = WGPUTextureSampleType_Float;
                entry.texture.viewDimension = WGPUTextureViewDimension_2D;
            } else {
                entry.sampler.type_ = WGPUSamplerBindingType_Filtering;
            }
            entries.push(entry);
        }
        let mut of: WGPUBindGroupLayoutDescriptor = zeroed();
        (of.entryCount, of.entries) = (entries.len(), entries.as_ptr());
        // SAFETY: the device is alive, and what is pointed to lives until each returns.
        let ((layout, pipelines), _) = checked(self.raw, &self.said, || unsafe {
            let layout = wgpuDeviceCreateBindGroupLayout(self.raw, &of);
            let mut of: WGPUPipelineLayoutDescriptor = zeroed();
            (of.bindGroupLayoutCount, of.bindGroupLayouts) = (1, &layout);
            (layout, wgpuDeviceCreatePipelineLayout(self.raw, &of))
        });
        known.push(Bound {
            bindings,
            is_fill,
            layout,
            pipelines,
        });

        known.len() - 1
    }

    /// What a draw reads, for as long as it reads the same.
    fn group(
        &self,
        material: &mut Material,
        bound: usize,
        images: [Option<Image>; SLOTS],
    ) -> WGPUBindGroup {
        let of = images.map(|image| image.map_or(0, |image| image.nth));
        let groups = &mut material.groups;
        if let Some(at) = groups
            .iter()
            .position(|it| (it.bound, it.images) == (bound, of))
        {
            return groups[at].raw;
        }
        let bound_to = &self.bounds.borrow()[bound];
        let mut entries: Vec<WGPUBindGroupEntry> = Vec::with_capacity(1 + 2 * SLOTS);
        for binding in each_bit(bound_to.bindings) {
            let mut entry: WGPUBindGroupEntry = zeroed();
            entry.binding = binding;
            if binding == 0 {
                (entry.buffer, entry.size) = (self.values, material.shader.values as u64);
            } else if binding % 2 == 1 {
                let image = images[binding as usize / 2].unwrap_or(self.blank);
                entry.textureView = image.view;
            } else {
                entry.sampler = self.sampler;
            }
            entries.push(entry);
        }
        let mut descriptor: WGPUBindGroupDescriptor = zeroed();
        descriptor.layout = bound_to.layout;
        (descriptor.entryCount, descriptor.entries) = (entries.len(), entries.as_ptr());
        // SAFETY: all of it is alive.
        let raw = unsafe { wgpuDeviceCreateBindGroup(self.raw, &descriptor) };
        if groups.len() == GROUPS {
            groups.remove(0);
        }
        groups.push(Group {
            raw,
            bound,
            images: of,
        });
        raw
    }

    /// Whether the GPU is gone. In a browser who lent the device knows, and what is asked of it
    /// does no harm.
    fn is_lost(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        // SAFETY: the device is alive.
        unsafe {
            is_lost(self.raw)
        }
        #[cfg(target_arch = "wasm32")]
        false
    }

    fn encoder(&mut self) -> WGPUCommandEncoder {
        if self.encoder.is_null() {
            #[cfg(not(target_arch = "wasm32"))]
            watch(self.raw);
            // SAFETY: the device is alive.
            self.encoder = unsafe { wgpuDeviceCreateCommandEncoder(self.raw, &zeroed()) };
        }
        self.encoder
    }

    fn end_pass(&mut self) {
        if let Some(pass) = self.pass.take() {
            // SAFETY: it was begun, and is not used again.
            unsafe {
                wgpuRenderPassEncoderEnd(pass.raw);
                wgpuRenderPassEncoderRelease(pass.raw);
            }
        }
    }

    /// Hands the GPU all there is so far.
    fn submit(&mut self) {
        self.submit_as(false);
    }

    /// The same, and what the GPU has against it if `is_asked`. wgpu answers at once, so there it
    /// is always asked for, and nothing is handed over that has a mistake.
    fn submit_as(&mut self, is_asked: bool) -> Option<Rc<Verdict>> {
        self.end_pass();
        let encoder = std::mem::replace(&mut self.encoder, null_mut());
        if encoder.is_null() {
            return None;
        }
        // SAFETY: neither is used again, and there is as much room as was written.
        unsafe {
            if !self.written.is_empty() {
                let (from, len) = (self.written.as_ptr().cast(), self.written.len());
                wgpuQueueWriteBuffer(self.queue, self.values, 0, from, len);
                self.written.clear();
            }
            #[cfg(target_arch = "wasm32")]
            if is_asked {
                watch(self.raw);
            }
            let commands = wgpuCommandEncoderFinish(encoder, &zeroed());
            #[cfg(not(target_arch = "wasm32"))]
            let known = Some(verdict(self.raw, &self.said));
            #[cfg(target_arch = "wasm32")]
            let known: Option<Rc<Verdict>> = None;
            if !known.as_ref().is_some_and(|it| it.is_bad()) && !self.is_lost() {
                wgpuQueueSubmit(self.queue, 1, &commands);
                self.waiting = 0;
            }
            wgpuCommandBufferRelease(commands);
            wgpuCommandEncoderRelease(encoder);

            known.or_else(|| is_asked.then(|| verdict(self.raw, &self.said)))
        }
    }

    /// Counts what was written, and has the GPU take it once it is a lot.
    fn has_written(&mut self, bytes: usize) {
        self.waiting += bytes;
        if self.waiting > MAX_WAITING && !self.is_lost() {
            // SAFETY: the queue is alive.
            unsafe { wgpuQueueSubmit(self.queue, 0, null()) };
            self.waiting = 0;
        }
    }

    /// Goes on with the pass on a surface, or begins one, which has what is there first unless
    /// `is_all` of it is drawn on.
    fn pass(
        &mut self,
        at: usize,
        surface: &mut Surface,
        has_depth: bool,
        is_all: bool,
        clear: Option<[f64; 4]>,
    ) -> WGPURenderPassEncoder {
        if let Some(pass) = &self.pass {
            if clear.is_none() && (pass.surface, pass.has_depth) == (at, has_depth) {
                return pass.raw;
            }
        }
        self.end_pass();
        surface.is_changed = true;
        let mut color: WGPURenderPassColorAttachment = zeroed();
        (color.view, color.depthSlice) = (surface.now.view, u32::MAX);
        color.storeOp = WGPUStoreOp_Store;
        // To load costs time on phones, where the GPU draws a tile after the other.
        color.loadOp = if is_all {
            WGPULoadOp_Clear
        } else {
            WGPULoadOp_Load
        };
        if let Some([r, g, b, a]) = clear {
            color.loadOp = WGPULoadOp_Clear;
            color.clearValue = WGPUColor { r, g, b, a };
            surface.is_depth_new = true;
        }
        let mut depth: WGPURenderPassDepthStencilAttachment = zeroed();
        let mut of: WGPURenderPassDescriptor = zeroed();
        (of.colorAttachmentCount, of.colorAttachments) = (1, &color);
        if has_depth {
            let (raw, size) = (self.raw, surface.size);
            let made = surface.depth.get_or_insert_with(|| {
                let (made, verdict) = checked(raw, &self.said, || image(raw, size, DEPTH));
                surface.verdict = verdict;
                made
            });
            depth.view = made.view;
            depth.depthStoreOp = WGPUStoreOp_Store;
            depth.depthClearValue = 1.0;
            depth.depthLoadOp = if std::mem::take(&mut surface.is_depth_new) {
                WGPULoadOp_Clear
            } else {
                WGPULoadOp_Load
            };
            of.depthStencilAttachment = &depth;
        }
        // SAFETY: what is pointed to lives until this returns.
        let raw = unsafe { wgpuCommandEncoderBeginRenderPass(self.encoder(), &of) };
        self.pass = Some(Pass {
            raw,
            surface: at,
            has_depth,
        });
        raw
    }

    fn copy(&mut self, from: Image, to: Image, [w, h]: [u32; 2]) {
        self.end_pass();
        let whole = |of: Image| {
            let mut copy: WGPUTexelCopyTextureInfo = zeroed();
            copy.texture = of.texture;
            copy.aspect = WGPUTextureAspect_All;
            copy
        };
        let size = WGPUExtent3D {
            width: w,
            height: h,
            depthOrArrayLayers: 1,
        };
        // SAFETY: both are alive.
        unsafe {
            let encoder = self.encoder();
            wgpuCommandEncoderCopyTextureToTexture(encoder, &whole(from), &whole(to), &size);
        }
    }

    /// Which of a shader's pipelines it is, and makes it if it is not there.
    fn pipeline(&self, shader: &Shader, look: Look, layout: &[u8]) -> usize {
        let mut known = shader.pipelines.borrow_mut();
        let mut all = known.iter();
        if let Some(at) = all.position(|it| it.look == look && it.layout == layout) {
            return at;
        }
        let float = |count: u8| match count {
            1 => WGPUVertexFormat_Float32,
            2 => WGPUVertexFormat_Float32x2,
            3 => WGPUVertexFormat_Float32x3,
            _ => WGPUVertexFormat_Float32x4,
        };
        let mut stride = 0;
        let mut attributes: Vec<WGPUVertexAttribute> = Vec::new();
        for (nth, count) in layout.iter().enumerate() {
            let mut of: WGPUVertexAttribute = zeroed();
            (of.format, of.offset, of.shaderLocation) = (float(*count), stride, nth as u32);
            attributes.push(of);
            stride += 4 * u64::from(*count);
        }
        let mut corners: WGPUVertexBufferLayout = zeroed();
        corners.stepMode = WGPUVertexStepMode_Vertex;
        corners.arrayStride = stride;
        (corners.attributeCount, corners.attributes) = (attributes.len(), attributes.as_ptr());
        let over = |to| WGPUBlendComponent {
            operation: WGPUBlendOperation_Add,
            srcFactor: WGPUBlendFactor_One,
            dstFactor: to,
        };
        let part = over(match look.blend {
            0 => WGPUBlendFactor_Zero,
            1 => WGPUBlendFactor_OneMinusSrcAlpha,
            _ => WGPUBlendFactor_One,
        });
        let blend = WGPUBlendState {
            color: part,
            alpha: part,
        };
        let mut target: WGPUColorTargetState = zeroed();
        (target.format, target.writeMask) = (look.format, WGPUColorWriteMask_All);
        if look.blend != 0 {
            target.blend = &blend;
        }
        let mut fragment: WGPUFragmentState = zeroed();
        (fragment.module, fragment.entryPoint) = (shader.raw, text("fragment"));
        (fragment.targetCount, fragment.targets) = (1, &target);
        let mut depth: WGPUDepthStencilState = zeroed();
        depth.format = DEPTH;
        let (writes, compare) = if look.is_fill {
            (FALSE, WGPUCompareFunction_Always)
        } else {
            (TRUE, WGPUCompareFunction_Less)
        };
        (depth.depthWriteEnabled, depth.depthCompare) = (writes, compare);
        let keep = WGPUStencilOperation_Keep;
        let face = WGPUStencilFaceState {
            compare: WGPUCompareFunction_Always,
            failOp: keep,
            depthFailOp: keep,
            passOp: keep,
        };
        (depth.stencilFront, depth.stencilBack) = (face, face);
        let bound = self.bound(shader.bindings, look.is_fill);
        let mut of: WGPURenderPipelineDescriptor = zeroed();
        of.label = text(&shader.name);
        of.layout = self.bounds.borrow()[bound].pipelines;
        of.vertex.module = if look.is_fill { self.fill } else { shader.raw };
        of.vertex.entryPoint = text("vertex");
        if !look.is_fill {
            (of.vertex.bufferCount, of.vertex.buffers) = (1, &corners);
        }
        of.primitive.topology = WGPUPrimitiveTopology_TriangleList;
        of.primitive.frontFace = WGPUFrontFace_CCW;
        of.primitive.cullMode = WGPUCullMode_None;
        (of.multisample.count, of.multisample.mask) = (1, u32::MAX);
        if look.has_depth {
            of.depthStencil = &depth;
        }
        of.fragment = &fragment;
        // SAFETY: what is pointed to lives until this returns.
        let make = || unsafe { wgpuDeviceCreateRenderPipeline(self.raw, &of) };
        let (raw, made) = checked(self.raw, &self.said, make);
        known.push(Pipeline {
            look,
            layout: layout.to_vec(),
            raw,
            bound,
            made,
            drawn: None,
        });

        known.len() - 1
    }
}

impl Gpu {
    /// With the `WGPUDevice` that ThorVG draws with, or null if it draws with something else.
    ///
    /// # Safety
    /// It is alive.
    pub(crate) unsafe fn new(device: *mut c_void) -> Self {
        let mut gpu = Self::default();
        // From now on, as whoever made it may end it before a shader is loaded.
        gpu.held = (!device.is_null()).then(|| hold(device.cast()));

        gpu
    }

    /// The mistakes there were since this was last asked.
    pub(crate) fn said(&self) -> Vec<String> {
        std::mem::take(&mut self.said.borrow_mut().new)
    }

    /// Whether there is a GPU.
    fn find(&mut self) -> bool {
        if let Some(device) = self.held.take() {
            self.device = Some(Device::new(device, self.said.clone()));
        }
        self.device.is_some()
    }

    /// The steps it takes to hand over all pixels of a surface.
    pub(crate) fn pixels(&self, at: u32) -> usize {
        let surface = self.surfaces[at as usize].as_ref();

        surface.map_or(0, |surface| pixel_count(surface.size) as usize)
    }

    /// The steps that a draw takes, with neither for what only touches every pixel.
    ///
    /// They are its price and no guard: how long a shader takes for a pixel, and how often a mesh
    /// covers one, nobody knows before. What takes the GPU too long the system ends, and then the
    /// device is lost.
    pub(crate) fn work(&self, at: u32, material: Option<u32>, mesh: Option<(u32, u32)>) -> usize {
        let surface = self.surfaces[at as usize].as_ref();
        let size = surface.map_or([0; 2], |surface| surface.size);
        let material = material.and_then(|of| self.materials[of as usize].as_ref());
        // To read what it draws on can take a copy.
        let times = 1 + u64::from(material.is_some_and(|it| it.reads(at as usize)));
        let corners = mesh.map_or(0, |(mesh, copies)| {
            let mesh = self.meshes[mesh as usize].as_ref();
            mesh.map_or(0, |mesh| u64::from(mesh.count)) * u64::from(copies)
        });
        let work = corners.saturating_add(pixel_work(size, times));

        usize::try_from(work).unwrap_or(usize::MAX)
    }

    pub(crate) fn load_shader(&mut self, name: &str, code: &[u8]) -> Option<u32> {
        let code = std::str::from_utf8(code).ok()?;
        if !self.find() {
            return None;
        }
        let device = self.device.as_ref()?.raw;
        let (raw, verdict) = checked(device, &self.said, || module(device, name, code));
        let uses = wgsl::Uses::of(code);
        let values = uses.values.map_or(4 * MAX_VALUES, |bytes| bytes as usize);
        let shader = Shader {
            name: name.to_owned(),
            raw,
            bindings: uses.bindings | 1,
            // What is too long is told as a mistake when it is drawn with.
            values: values
                .clamp(1, 4 * MAX_VALUES)
                .next_multiple_of(VALUES_STEP),
            skips_pixels: uses.skips_pixels,
            verdict,
            pipelines: RefCell::default(),
        };

        Some(put(&mut self.shaders, Rc::new(shader)))
    }

    pub(crate) fn new_material(&mut self, shader: u32) -> Result<u32, Refused> {
        let shader = self.shaders[shader as usize].clone().ok_or(GONE)?;
        let material = Material {
            shader,
            values: Vec::new(),
            slots: [None; SLOTS],
            blend: 0,
            has_depth: false,
            groups: Vec::new(),
        };
        Ok(put(&mut self.materials, material))
    }

    fn material(&mut self, at: u32) -> Result<&mut Material, Refused> {
        self.materials[at as usize].as_mut().ok_or(GONE)
    }

    pub(crate) fn set_values(&mut self, at: u32, values: &[u8]) -> Result<(), Refused> {
        if values.len() > 4 * MAX_VALUES {
            return Err("more than 4,096 numbers for a shader");
        }
        let into = &mut self.material(at)?.values;
        into.clear();
        into.extend_from_slice(values);
        Ok(())
    }

    pub(crate) fn set_surface(&mut self, at: u32, slot: u32, from: u32) -> Result<(), Refused> {
        let slots = &mut self.material(at)?.slots;
        let slot = slots.get_mut(slot as usize).ok_or("a slot past the last")?;
        *slot = Some(from as usize);
        Ok(())
    }

    pub(crate) fn set_blend(&mut self, at: u32, blend: u32) -> Result<(), Refused> {
        if blend > 2 {
            return Err("a choice there is not");
        }
        self.material(at)?.blend = blend;
        Ok(())
    }

    pub(crate) fn set_depth(&mut self, at: u32, is_on: bool) -> Result<(), Refused> {
        self.material(at)?.has_depth = is_on;
        Ok(())
    }

    pub(crate) fn new_mesh(
        &mut self,
        layout: &[u8],
        corners: &[u8],
        indices: &[u8],
    ) -> Result<u32, Refused> {
        check_mesh(layout, corners, indices)?;
        let mut mesh = Mesh {
            layout: layout.to_vec(),
            corners: [null_mut(); 2],
            corners_len: corners.len() as u64,
            count: (indices.len() / 4) as u32,
            verdict: Rc::default(),
        };
        self.kept.add(mesh.bytes())?;
        self.find();
        if let Some(device) = &mut self.device {
            let make = |bytes: &[u8], usage| {
                let usage = usage | WGPUBufferUsage_CopyDst;
                let raw = buffer(device.raw, bytes.len() as u64, usage);
                // SAFETY: the buffer is as long as the bytes.
                unsafe {
                    let from = bytes.as_ptr().cast();
                    wgpuQueueWriteBuffer(device.queue, raw, 0, from, bytes.len());
                }
                raw
            };
            (mesh.corners, mesh.verdict) = checked(device.raw, &device.said, || {
                [
                    make(corners, WGPUBufferUsage_Vertex),
                    make(indices, WGPUBufferUsage_Index),
                ]
            });
            device.has_written(corners.len() + indices.len());
        }

        Ok(put(&mut self.meshes, mesh))
    }

    pub(crate) fn new_surface(&mut self, size: [u32; 2], format: u32) -> Result<u32, Refused> {
        check_surface(size, format)?;
        self.kept.add(pixel_bytes(size, format))?;
        let format = if format == 0 { COLOR } else { HALF };
        self.find();
        let none = Image {
            texture: null_mut(),
            view: null_mut(),
            nth: 0,
        };
        let (now, verdict) = match &self.device {
            Some(device) => checked(device.raw, &self.said, || image(device.raw, size, format)),
            None => (none, Rc::default()),
        };
        let surface = Surface {
            size,
            format,
            now,
            verdict,
            before: None,
            depth: None,
            is_depth_new: true,
            is_changed: true,
            is_lent: false,
            is_dropped: false,
            rest: 0,
        };

        Ok(put(&mut self.surfaces, surface))
    }

    /// Has a surface be what the script worked out, after all that was drawn before.
    pub(crate) fn set_pixels(&mut self, at: u32, pixels: &[u8]) -> Result<(), Refused> {
        let surface = self.surfaces[at as usize].as_mut().ok_or(GONE)?;
        let [w, h] = surface.size;
        check_pixels(pixels, surface.size, u32::from(surface.format == HALF))?;
        let Some(device) = self.device.as_mut().filter(|_| !surface.verdict.is_bad()) else {
            return Ok(());
        };
        device.submit();
        surface.is_changed = true;
        let mut to: WGPUTexelCopyTextureInfo = zeroed();
        to.texture = surface.now.texture;
        to.aspect = WGPUTextureAspect_All;
        let mut layout: WGPUTexelCopyBufferLayout = zeroed();
        (layout.bytesPerRow, layout.rowsPerImage) = (pixels.len() as u32 / h, h);
        let size = WGPUExtent3D {
            width: w,
            height: h,
            depthOrArrayLayers: 1,
        };
        // SAFETY: there are as many bytes as is said.
        checked(device.raw, &device.said, || unsafe {
            let from = pixels.as_ptr().cast();
            wgpuQueueWriteTexture(device.queue, &to, from, pixels.len(), &layout, &size);
        });
        device.has_written(pixels.len());
        Ok(())
    }

    /// The script lets go of a surface. It ends once no material reads it and nothing shows it.
    pub(crate) fn drop_surface(&mut self, at: u32) {
        if self.device.is_none() {
            // Nothing reads or shows it, and no frame ends for `end_dropped`.
            if let Some(surface) = self.surfaces[at as usize].take() {
                self.kept.end(surface.bytes());
            }
        } else if let Some(surface) = &mut self.surfaces[at as usize] {
            surface.is_dropped = true;
            self.dropped += 1;
        }
    }

    fn end_dropped(&mut self, scene: &Scene, is_drawn: bool) {
        if self.dropped == 0 {
            return;
        }
        for at in 0..self.surfaces.len() {
            let Some(surface) = self.surfaces[at].as_mut().filter(|it| it.is_dropped) else {
                continue;
            };
            if scene.shows(surface.now.texture.cast()) {
                surface.rest = REST;
                continue;
            }
            surface.rest = surface.rest.saturating_sub(is_drawn.into());
            let mut slots = self.materials.iter().flatten().flat_map(|it| &it.slots);
            if surface.rest > 0 || slots.any(|slot| *slot == Some(at)) {
                continue;
            }
            self.dropped -= 1;
            if let Some(surface) = self.surfaces[at].take() {
                self.kept.end(surface.bytes());
                for material in self.materials.iter_mut().flatten() {
                    material.groups.retain(|group| !surface.is_in(group));
                }
                surface.end(true);
            }
        }
    }

    pub(crate) fn show(&mut self, at: u32, node: u32, scene: &mut Scene) -> Result<(), Refused> {
        let surface = self.surfaces[at as usize].as_mut().ok_or(GONE)?;
        if surface.format != COLOR {
            return Err(NOT_SHOWN);
        }
        if self.device.is_none() || surface.verdict.is_bad() {
            return Ok(());
        }
        (surface.rest, surface.is_lent) = (REST, true);
        // SAFETY: the texture is of the device ThorVG draws with, and ends after the scene or once
        // nothing shows it.
        unsafe { scene.show_texture(node, surface.now.texture.cast(), surface.size) }
    }

    pub(crate) fn clear(&mut self, at: u32, rgba: u32) -> Result<(), Refused> {
        let surface = self.surfaces[at as usize].as_mut().ok_or(GONE)?;
        if let Some(device) = self.device.as_mut().filter(|_| !surface.verdict.is_bad()) {
            let [r, g, b, a] = rgba.to_be_bytes().map(|part| f64::from(part) / 255.0);
            let color = [r * a, g * a, b * a, a];
            device.pass(at as usize, surface, false, true, Some(color));
        }
        Ok(())
    }

    /// Runs a shader for every pixel, or for those that `mesh` covers.
    pub(crate) fn draw(
        &mut self,
        at: u32,
        material: u32,
        mesh: Option<(u32, u32)>,
    ) -> Result<(), Refused> {
        let to = at as usize;
        let material = self.materials[material as usize].as_mut().ok_or(GONE)?;
        let mesh = match mesh {
            Some((mesh, copies)) => {
                let mesh = self.meshes[mesh as usize].as_ref().ok_or(GONE)?;
                Some((mesh, copies))
            }
            None => None,
        };
        let (Some(device), shader) = (&mut self.device, material.shader.clone()) else {
            return Ok(());
        };
        let surface = self.surfaces[to].as_mut().ok_or(GONE)?;
        let is_bad = mesh.is_some_and(|(mesh, _)| mesh.verdict.is_bad());
        if is_bad || shader.verdict.is_bad() || surface.verdict.is_bad() {
            return Ok(());
        }
        let look = Look {
            format: surface.format,
            blend: material.blend,
            has_depth: material.has_depth && mesh.is_some(),
            is_fill: mesh.is_none(),
        };
        let layout = mesh.map_or(&[][..], |(mesh, _)| &mesh.layout);
        let nth = device.pipeline(&shader, look, layout);
        let (pipeline, bound, is_open) = {
            let pipeline = &shader.pipelines.borrow()[nth];
            if pipeline.is_bad() {
                return Ok(());
            }
            (pipeline.raw, pipeline.bound, pipeline.is_open())
        };
        // Until it is known to be right it is by itself, as a mistake takes all else that is
        // handed over with it.
        if is_open || device.written.len() + shader.values > VALUES_ROOM {
            device.submit();
        }
        let is_all = look.is_fill && look.blend == 0 && !shader.skips_pixels;
        // What it first needs now, the script pays for as for the surface.
        let is_read = material.reads(to);
        let mut more = 0;
        for (is_new, format) in [
            (is_read && surface.before.is_none(), surface.format),
            (look.has_depth && surface.depth.is_none(), DEPTH),
        ] {
            more += u64::from(is_new) * image_bytes(surface.size, format);
        }
        self.kept.add(more)?;
        if is_read {
            let (raw, size, format) = (device.raw, surface.size, surface.format);
            let make = || image(raw, size, format);
            let before = surface.before.get_or_insert_with(|| {
                let (before, verdict) = checked(raw, &device.said, make);
                surface.verdict = verdict;
                before
            });
            if surface.verdict.is_bad() {
                return Ok(());
            }
            // What is drawn over as a whole trades places with what it was, and nothing is copied.
            // Not before the shader is known to draw, nor if ThorVG has the one of the two.
            if is_all && !is_open && !surface.is_lent {
                device.end_pass();
                std::mem::swap(&mut surface.now, before);
            } else {
                device.copy(surface.now, *before, size);
            }
        }

        // Its own numbers, as those written before a submit are there for all of it. What it
        // does not give is 0.
        let offset = device.written.len();
        let given = material.values.len().min(shader.values);
        device.written.extend_from_slice(&material.values[..given]);
        device.written.resize(offset + shader.values, 0);
        let mut images = [None; SLOTS];
        for (slot, image) in images.iter_mut().enumerate() {
            if !shader.has_slot(slot) {
                continue;
            }
            let from = material.slots[slot].and_then(|at| self.surfaces.get(at)?.as_ref());
            *image = match from {
                Some(from) if material.slots[slot] == Some(to) => from.before,
                Some(from) => Some(from.now),
                None => None,
            };
        }
        let surface = self.surfaces[to].as_mut().ok_or(GONE)?;
        let pass = device.pass(to, surface, look.has_depth, is_all, None);
        if surface.verdict.is_bad() {
            return Ok(());
        }
        let group = device.group(material, bound, images);
        // SAFETY: all of it is alive. What the pass uses, it keeps.
        unsafe {
            wgpuRenderPassEncoderSetPipeline(pass, pipeline);
            wgpuRenderPassEncoderSetBindGroup(pass, 0, group, 1, &(offset as u32));
            if let Some((mesh, copies)) = mesh {
                let [corners, indices] = mesh.corners;
                let wide = WGPUIndexFormat_Uint32;
                let len = 4 * u64::from(mesh.count);
                wgpuRenderPassEncoderSetVertexBuffer(pass, 0, corners, 0, mesh.corners_len);
                wgpuRenderPassEncoderSetIndexBuffer(pass, indices, wide, 0, len);
                wgpuRenderPassEncoderDrawIndexed(pass, mesh.count, copies, 0, 0, 0);
            } else {
                wgpuRenderPassEncoderDraw(pass, 3, 1, 0, 0);
            }
        }
        if is_open {
            let drawn = device.submit_as(true);
            shader.pipelines.borrow_mut()[nth].drawn = drawn;
        }

        Ok(())
    }

    /// Hands the GPU what is left at the end of a frame, and tells whether anything was drawn in it.
    pub(crate) fn flush(&mut self, scene: &Scene) -> bool {
        let Some(device) = self.device.as_mut().filter(|device| !device.is_lost()) else {
            return false;
        };
        let mut is_changed = false;
        for surface in self.surfaces.iter_mut().flatten() {
            is_changed |= std::mem::take(&mut surface.is_changed);
        }
        device.submit();
        self.end_dropped(scene, is_changed);

        is_changed
    }

    pub(crate) fn drop_shader(&mut self, at: u32) {
        self.shaders[at as usize] = None;
    }

    pub(crate) fn drop_material(&mut self, at: u32) {
        self.materials[at as usize] = None;
    }

    pub(crate) fn drop_mesh(&mut self, at: u32) {
        if let Some(mesh) = self.meshes[at as usize].take() {
            self.kept.end(mesh.bytes());
            for raw in mesh.corners.into_iter().filter(|raw| !raw.is_null()) {
                // SAFETY: it is not used again.
                unsafe { wgpuBufferRelease(raw) };
            }
        }
    }
}

impl Surface {
    /// Lets go of all it has. `at_once` has the memory free without waiting for whoever collects
    /// the garbage, and is for when nothing shows it.
    fn end(self, at_once: bool) {
        let images = [Some(self.now), self.before, self.depth];
        for image in images.into_iter().flatten().filter(|it| !it.view.is_null()) {
            if at_once {
                // SAFETY: what was drawn with it was submitted.
                unsafe { wgpuTextureDestroy(image.texture) };
            }
            image.end();
        }
    }

    fn is_in(&self, group: &Group) -> bool {
        let mut images = [Some(self.now), self.before].into_iter().flatten();
        images.any(|image| group.images.contains(&image.nth))
    }

    fn bytes(&self) -> u64 {
        let of = |image: Option<Image>, format| {
            u64::from(image.is_some()) * image_bytes(self.size, format)
        };

        of(Some(self.now), self.format) + of(self.before, self.format) + of(self.depth, DEPTH)
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        if let Some(device) = self.held.take() {
            // SAFETY: it was held for this, and nothing was made of it.
            unsafe { wgpuDeviceRelease(device) };
        }
        for at in 0..self.meshes.len() as u32 {
            self.drop_mesh(at);
        }
        for surface in self.surfaces.iter_mut().filter_map(Option::take) {
            surface.end(false);
        }
    }
}

/// For tests and benches.
#[cfg(all(any(test, feature = "script-bench"), not(target_arch = "wasm32")))]
pub mod bench {
    use super::*;
    use crate::webgpu::native::bench::{new_device, read, wait};

    /// A device, and a texture of it that a player draws on in place of a window.
    pub struct Screen {
        device: WGPUDevice,
        image: Image,
        size: [u32; 2],
    }

    impl Screen {
        /// None if there is no GPU.
        pub fn new(size: [u32; 2]) -> Option<Self> {
            let device = new_device()?;
            Some(Self {
                device,
                image: image(device, size, WGPUTextureFormat_BGRA8Unorm),
                size,
            })
        }

        /// Has a player draw on it.
        ///
        /// # Safety
        /// The player ends first.
        pub unsafe fn show(&self, player: &mut crate::Player) -> Result<(), crate::player::Error> {
            let (device, texture) = (self.device.cast(), self.image.texture.cast());
            // SAFETY: the caller's.
            unsafe { player.set_wg_texture(device, texture, self.size) }
        }

        /// Until the GPU has done all it was given.
        pub fn wait(&self) {
            // SAFETY: the device is alive.
            unsafe { wait(self.device) };
        }

        /// What is on it: blue first.
        pub fn pixels(&self) -> Vec<u32> {
            // SAFETY: both are alive.
            unsafe { read(self.device, self.image.texture) }
        }
    }

    impl Drop for Screen {
        fn drop(&mut self) {
            self.image.end();
            // SAFETY: it is not used again.
            unsafe { wgpuDeviceRelease(self.device) };
        }
    }
}

/// These need a GPU.
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::gpu_rules::{DRAW_WORK, MAX_SIDE, TOO_LARGE};
    use crate::webgpu::native::bench::{lose, new_device, read};

    const SIDE: u32 = 16;
    const RED: &str =
        "@fragment fn fragment() -> @location(0) vec4f { return vec4f(1.0, 0.0, 0.0, 1.0); }";

    fn gpu() -> Gpu {
        let device = new_device().expect("there is a GPU");
        // SAFETY: it is alive, and what this holds on to stays.
        unsafe {
            let mut gpu = Gpu::new(device.cast());
            wgpuDeviceRelease(device);
            assert!(gpu.find());
            gpu
        }
    }

    fn no_gpu() -> Gpu {
        // SAFETY: null is none.
        unsafe { Gpu::new(null_mut()) }
    }

    fn material(gpu: &mut Gpu, code: &str) -> u32 {
        let shader = gpu.load_shader("a.wgsl", code.as_bytes()).unwrap();
        let material = gpu.new_material(shader).unwrap();
        // The material goes on without it.
        gpu.drop_shader(shader);
        material
    }

    /// The pixel in the middle: red, green, blue and alpha.
    fn middle(gpu: &mut Gpu, at: u32) -> [u8; 4] {
        let device = gpu.device.as_mut().unwrap();
        let surface = gpu.surfaces[at as usize].as_ref().unwrap();
        device.submit();
        // SAFETY: both are alive.
        let pixels = unsafe { read(device.raw, surface.now.texture) };
        pixels[(SIDE * SIDE / 2 + SIDE / 2) as usize].to_le_bytes()
    }

    #[test]
    fn a_shader_fills_a_surface() {
        let mut gpu = gpu();
        let red = material(&mut gpu, RED);
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.clear(surface, 0x0000_FFFF).unwrap();
        assert_eq!(middle(&mut gpu, surface), [0, 0, 255, 255]);
        gpu.draw(surface, red, None).unwrap();
        assert_eq!(middle(&mut gpu, surface), [255, 0, 0, 255]);
        assert_eq!(gpu.said(), [""; 0]);
    }

    #[test]
    fn a_device_may_end_before_a_shader_is_loaded() {
        let device = new_device().unwrap();
        // SAFETY: only what the two hold on to is left.
        let (mut gpu, unused) = unsafe {
            let two = (Gpu::new(device.cast()), Gpu::new(device.cast()));
            wgpuDeviceRelease(device);
            two
        };
        drop(unused);
        let red = material(&mut gpu, RED);
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.draw(surface, red, None).unwrap();
        assert_eq!(middle(&mut gpu, surface), [255, 0, 0, 255]);
    }

    /// Each draw has the numbers there were when it was asked for, also many in a frame, and
    /// what reads itself finds what was there before.
    #[test]
    fn a_draw_keeps_its_numbers_and_can_read_what_it_draws_on() {
        let mut gpu = gpu();
        let more = material(
            &mut gpu,
            "@group(0) @binding(0) var<uniform> u: vec4f;
            @group(0) @binding(1) var t: texture_2d<f32>;
            @fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
                return textureLoad(t, vec2i(at.xy), 0) + u;
            }",
        );
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.clear(surface, 0x0000_00FF).unwrap();
        gpu.set_surface(more, 0, surface).unwrap();
        for nth in 0..1100 {
            let red = if nth < 100 { 1.0 / 255.0 } else { 0.0 };
            let values = [red, 0.0, 0.0, 0.0].map(f32::to_le_bytes);
            gpu.set_values(more, values.as_flattened()).unwrap();
            gpu.draw(surface, more, None).unwrap();
        }
        assert_eq!(middle(&mut gpu, surface), [100, 0, 0, 255]);
        assert_eq!(gpu.said(), [""; 0]);
    }

    /// wgpu panics for a mistake that nobody listens for.
    #[test]
    fn what_has_a_mistake_is_told_and_draws_nothing() {
        let mut gpu = gpu();
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.clear(surface, 0x00FF_00FF).unwrap();
        let mesh = |gpu: &mut Gpu| {
            let corners = [0.0f32; 9].map(f32::to_le_bytes);
            let indices = [0u32, 1, 2].map(u32::to_le_bytes);
            let layout = [3];
            gpu.new_mesh(&layout, corners.as_flattened(), indices.as_flattened())
                .unwrap()
        };
        let mesh = mesh(&mut gpu);
        let no_wgsl = material(&mut gpu, "what?");
        let no_entry = material(&mut gpu, "@fragment fn other() {}");
        // It asks for a corner of four numbers at a place where there are none.
        let no_fit = material(
            &mut gpu,
            &format!("{RED} @vertex fn vertex(@location(1) at: vec4f) -> @builtin(position) vec4f {{ return at; }}"),
        );
        for (material, mesh) in [(no_wgsl, None), (no_entry, None), (no_fit, Some((mesh, 1)))] {
            for _ in 0..3 {
                gpu.draw(surface, material, mesh).unwrap();
            }
        }
        assert_eq!(middle(&mut gpu, surface), [0, 255, 0, 255]);
        // Once each, and not in every frame. An agent is to know which file it is.
        let said = gpu.said();
        assert_eq!(said.len(), 3, "{said:#?}");
        assert!(said.iter().all(|why| why.contains("a.wgsl")), "{said:#?}");
        assert_eq!(gpu.said(), [""; 0]);

        // And all goes on.
        let red = material(&mut gpu, RED);
        gpu.draw(surface, red, None).unwrap();
        assert_eq!(middle(&mut gpu, surface), [255, 0, 0, 255]);

        // Three corners, and an index of a fourth.
        let corners = [0.0f32; 9].map(f32::to_le_bytes);
        let indices = [0u32, 1, 3].map(u32::to_le_bytes);
        let made = gpu.new_mesh(&[3], corners.as_flattened(), indices.as_flattened());
        assert!(made.is_err());
    }

    /// What `script.wit` says of a mesh, and which can never change.
    #[test]
    fn a_mesh_has_a_front_and_what_is_nearer_covers_the_rest() {
        let mut gpu = gpu();
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        // All of the surface, from the lower left on, counterclockwise.
        let corners = [-1.0f32, -1.0, 3.0, -1.0, -1.0, 3.0].map(f32::to_le_bytes);
        let mut mesh = |indices: [u32; 3]| {
            let indices = indices.map(u32::to_le_bytes);
            gpu.new_mesh(&[2], corners.as_flattened(), indices.as_flattened())
                .unwrap()
        };
        let (front, back) = (mesh([0, 1, 2]), mesh([0, 2, 1]));
        // Green from the front and red from the back, as near as the copy is not the first.
        let sides = material(
            &mut gpu,
            "struct Out { @builtin(position) at: vec4f, @location(0) blue: f32 }
            @group(0) @binding(0) var<uniform> far: vec4f;
            @vertex fn vertex(@location(0) at: vec2f, @builtin(instance_index) nth: u32) -> Out {
                return Out(vec4f(at, far.x, 1.0), f32(nth));
            }
            @fragment fn fragment(in: Out, @builtin(front_facing) is_front: bool)
                -> @location(0) vec4f {
                return vec4f(f32(!is_front), f32(is_front), in.blue, 1.0);
            }",
        );
        gpu.draw(surface, sides, Some((front, 1))).unwrap();
        assert_eq!(middle(&mut gpu, surface), [0, 255, 0, 255]);
        gpu.draw(surface, sides, Some((back, 2))).unwrap();
        assert_eq!(middle(&mut gpu, surface), [255, 0, 255, 255]);

        gpu.set_depth(sides, true).unwrap();
        let draw = |gpu: &mut Gpu, mesh: u32, far: f32| {
            let values = [far, 0.0, 0.0, 0.0].map(f32::to_le_bytes);
            gpu.set_values(sides, values.as_flattened()).unwrap();
            gpu.draw(surface, sides, Some((mesh, 1))).unwrap();
            middle(gpu, surface)[..2] == [0, 255]
        };
        assert!(draw(&mut gpu, front, 0.5));
        assert!(draw(&mut gpu, back, 0.75), "it is behind");
        assert!(!draw(&mut gpu, back, 0.25), "it is before");
        assert!(!draw(&mut gpu, front, 0.5), "that is kept");
        gpu.clear(surface, 0).unwrap();
        assert!(draw(&mut gpu, front, 0.75), "until all is cleared");
        assert_eq!(gpu.said(), Vec::<String>::new());
    }

    /// They are for what comes later, so no script may have them today.
    #[test]
    fn other_groups_are_refused() {
        let mut gpu = gpu();
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.clear(surface, 0x00FF_00FF).unwrap();
        for more in [
            "@group(1) @binding(0) var<uniform> u: vec4f;",
            "@group(0) @binding(17) var<uniform> u: vec4f;",
            "@group(0) @binding(0) var<storage> u: vec4f;",
        ] {
            let code =
                format!("{more} @fragment fn fragment() -> @location(0) vec4f {{ return u; }}");
            let material = material(&mut gpu, &code);
            gpu.draw(surface, material, None).unwrap();
            assert_eq!(gpu.said().len(), 1, "{more}");
            assert_eq!(middle(&mut gpu, surface), [0, 255, 0, 255]);
        }
    }

    /// It is known only in the draw that the numbers there are room for are too few.
    #[test]
    fn a_mistake_that_shows_late_draws_nothing_and_ends_nothing() {
        let mut gpu = gpu();
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.clear(surface, 0x00FF_00FF).unwrap();
        assert_eq!(middle(&mut gpu, surface), [0, 255, 0, 255]);
        let too_long = material(
            &mut gpu,
            "@group(0) @binding(0) var<uniform> u: array<vec4f, 1025>;
            @fragment fn fragment() -> @location(0) vec4f { return u[1024]; }",
        );
        for _ in 0..3 {
            // What is right in the same frame is drawn all the same.
            gpu.clear(surface, 0x0000_FFFF).unwrap();
            gpu.draw(surface, too_long, None).unwrap();
            assert_eq!(middle(&mut gpu, surface), [0, 0, 255, 255]);
        }
        assert_eq!(gpu.said().len(), 1);
    }

    #[test]
    fn what_a_script_keeps_on_the_gpu_is_limited() {
        let mut gpu = gpu();
        let scene = Scene::new(Default::default()).unwrap();
        let reads = "@group(0) @binding(1) var t: texture_2d<f32>;
            @fragment fn fragment() -> @location(0) vec4f { return textureLoad(t, vec2u(), 0); }";
        let red = material(&mut gpu, reads);
        // 128 MiB, twice.
        let [first, second] = [(); 2].map(|()| gpu.new_surface([MAX_SIDE; 2], 1).unwrap());
        assert_eq!(gpu.new_surface([1; 2], 0), Err(TOO_LARGE));
        let (corners, indices) = ([0; 36], [0u32, 1, 2].map(u32::to_le_bytes));
        let mesh = |gpu: &mut Gpu| gpu.new_mesh(&[3], &corners, indices.as_flattened());
        assert_eq!(mesh(&mut gpu), Err(TOO_LARGE));

        // What it was before takes as much again, and so does its depth in part.
        gpu.set_surface(red, 0, first).unwrap();
        assert_eq!(gpu.draw(first, red, None), Err(TOO_LARGE));
        assert!(gpu.surfaces[first as usize]
            .as_ref()
            .unwrap()
            .before
            .is_none());
        gpu.drop_surface(second);
        assert_eq!(gpu.new_surface([1; 2], 0), Err(TOO_LARGE));
        gpu.flush(&scene);
        gpu.draw(first, red, None).unwrap();
        assert_eq!(mesh(&mut gpu), Err(TOO_LARGE));

        gpu.drop_material(red);
        gpu.drop_surface(first);
        gpu.flush(&scene);
        assert_eq!(gpu.kept.bytes(), 0);
        let mesh = mesh(&mut gpu).unwrap();
        let red = material(&mut gpu, RED);
        gpu.set_depth(red, true).unwrap();
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.draw(surface, red, Some((mesh, 1))).unwrap();
        // Its shader has no `vertex`, so nothing was made for it.
        assert_eq!(gpu.kept.bytes(), 48 + 4 * u64::from(SIDE * SIDE));
        gpu.drop_mesh(mesh);
        gpu.drop_surface(surface);
        gpu.flush(&scene);
        assert_eq!(gpu.kept.bytes(), 0);
        assert_eq!(gpu.said().len(), 1);
    }

    /// Where there is no GPU no frame ends for them, so they go at once.
    #[test]
    fn what_is_dropped_without_a_gpu_makes_room() {
        let mut gpu = no_gpu();
        for _ in 0..3 {
            let surface = gpu.new_surface([MAX_SIDE; 2], 1).unwrap();
            let mesh = gpu.new_mesh(&[1], &[0; 4], &[0; 12]).unwrap();
            gpu.drop_surface(surface);
            gpu.drop_mesh(mesh);
        }
        assert_eq!(gpu.kept.bytes(), 0);
        assert_eq!(gpu.surfaces.len(), 1);
    }

    #[test]
    fn a_draw_takes_steps_by_what_it_draws() {
        let mut gpu = no_gpu();
        let surface = gpu.new_surface([64, 32], 0).unwrap();
        let indices = [0u32; 6].map(u32::to_le_bytes);
        let mesh = gpu.new_mesh(&[1], &[0; 4], indices.as_flattened()).unwrap();
        let price = |material, mesh| gpu.work(surface, material, mesh) as u64 - DRAW_WORK;
        assert_eq!(price(None, None), 128);
        assert_eq!(price(None, Some((mesh, 10))), 128 + 60);
        assert!(price(None, Some((mesh, u32::MAX))) > 1 << 32);
    }

    /// wgpu panics if nobody listens, and where it is asked for something then.
    #[test]
    fn a_gpu_that_is_gone_ends_nothing() {
        let _player = crate::Player::new();
        let mut scene = Scene::new(Default::default()).unwrap();
        let picture = scene.reserve().unwrap();
        scene.create_picture(picture).unwrap();
        let mut gpu = gpu();
        let red = material(&mut gpu, RED);
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        gpu.show(surface, picture, &mut scene).unwrap();
        gpu.draw(surface, red, None).unwrap();
        gpu.flush(&scene);
        assert!(!gpu.device.as_ref().unwrap().is_lost());

        // In the middle of a frame.
        gpu.draw(surface, red, None).unwrap();
        // SAFETY: the device is alive.
        unsafe { lose(gpu.device.as_ref().unwrap().raw) };
        for _ in 0..3 {
            let red = material(&mut gpu, RED);
            let other = gpu.new_surface([SIDE; 2], 1).unwrap();
            gpu.set_pixels(other, &[0; 8 * (SIDE * SIDE) as usize])
                .unwrap();
            gpu.set_surface(red, 0, other).unwrap();
            gpu.clear(surface, 0).unwrap();
            gpu.draw(surface, red, None).unwrap();
            gpu.drop_surface(other);
            assert!(!gpu.flush(&scene));
        }
    }

    /// What a script leaves out is 0, what it gives too much is not read, and each fill sees those
    /// before it.
    #[test]
    fn what_is_left_out_is_nothing() {
        let mut gpu = gpu();
        let unset = material(
            &mut gpu,
            "@group(0) @binding(7) var t: texture_2d<f32>;
            @fragment fn fragment() -> @location(0) vec4f {
                return vec4f(0.2) + textureLoad(t, vec2i(0), 0);
            }",
        );
        let some = material(
            &mut gpu,
            "@group(0) @binding(0) var<uniform> u: vec4f;
            @group(0) @binding(1) var t: texture_2d<f32>;
            @fragment fn fragment() -> @location(0) vec4f { return u + textureLoad(t, vec2i(0), 0); }",
        );
        let (first, second) = (
            gpu.new_surface([SIDE; 2], 0).unwrap(),
            gpu.new_surface([SIDE; 2], 1).unwrap(),
        );
        assert_eq!(middle(&mut gpu, first), [0; 4]);
        gpu.draw(first, unset, None).unwrap();
        assert_eq!(middle(&mut gpu, first), [51; 4]);

        gpu.clear(second, 0x3300_00FF).unwrap();
        gpu.set_surface(some, 0, second).unwrap();
        gpu.set_values(some, 0.2f32.to_le_bytes().as_slice())
            .unwrap();
        gpu.draw(first, some, None).unwrap();
        // One that reads itself, and then what reads that in turn.
        gpu.draw(second, some, None).unwrap();
        gpu.set_values(some, &[0; 64]).unwrap();
        gpu.draw(second, some, None).unwrap();
        assert_eq!(middle(&mut gpu, first), [102, 0, 0, 255]);
        gpu.draw(first, some, None).unwrap();
        assert_eq!(middle(&mut gpu, first), [102, 0, 0, 255]);
        assert_eq!(gpu.said(), [""; 0]);
    }

    #[test]
    fn a_surface_can_be_what_the_script_worked_out() {
        let mut gpu = gpu();
        let show = material(
            &mut gpu,
            "@group(0) @binding(1) var t: texture_2d<f32>;
            @fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
                return textureLoad(t, vec2i(at.xy), 0) / 4.0;
            }",
        );
        let surface = gpu.new_surface([SIDE; 2], 0).unwrap();
        // 1, 2, 3 and 4 in numbers of 16 bits.
        let half = [0x3C00u16, 0x4000, 0x4200, 0x4400].map(u16::to_le_bytes);
        let color = [0u8, 128, 255, 255];
        for (format, pixel, want) in [
            (1, half.as_flattened(), [64, 128, 191, 255]),
            (0, &color[..], [0, 32, 64, 64]),
        ] {
            let from = gpu.new_surface([SIDE; 2], format).unwrap();
            gpu.clear(from, 0xFFFF_FFFF).unwrap();
            let pixels = pixel.repeat((SIDE * SIDE) as usize);
            assert!(gpu.set_pixels(from, &pixels[4..]).is_err());
            gpu.set_pixels(from, &pixels).unwrap();
            gpu.set_surface(show, 0, from).unwrap();
            gpu.draw(surface, show, None).unwrap();
            assert_eq!(middle(&mut gpu, surface), want);
        }
        assert_eq!(gpu.said(), [""; 0]);
    }

    #[test]
    fn a_surface_that_was_dropped_ends_once_nothing_uses_it() {
        let _player = crate::Player::new();
        let mut scene = Scene::new(Default::default()).unwrap();
        let picture = scene.reserve().unwrap();
        scene.create_picture(picture).unwrap();
        let mut gpu = gpu();
        let red = material(&mut gpu, RED);
        let [shown, read, free, next] = [(); 4].map(|()| gpu.new_surface([SIDE; 2], 0).unwrap());
        gpu.show(shown, picture, &mut scene).unwrap();
        gpu.set_surface(red, 0, read).unwrap();
        for surface in [shown, read, free] {
            gpu.drop_surface(surface);
        }
        let frame = |gpu: &mut Gpu, scene: &mut Scene| {
            gpu.draw(next, red, None).unwrap();
            gpu.flush(scene);
            [shown, read, free, next].map(|at| gpu.surfaces[at as usize].is_some())
        };
        for _ in 0..5 {
            assert_eq!(frame(&mut gpu, &mut scene), [true, true, false, true]);
        }
        // The picture shows another, which has the room of the one that ended.
        gpu.show(next, picture, &mut scene).unwrap();
        let frames = [(); 4].map(|()| frame(&mut gpu, &mut scene)[0]);
        assert_eq!(frames, [true, true, false, false]);
        gpu.drop_material(red);
        gpu.clear(next, 0xFFFF_FFFF).unwrap();
        gpu.flush(&scene);
        assert!(gpu.surfaces[read as usize].is_none());
        assert_eq!((gpu.dropped, gpu.said().len()), (0, 0));
    }
}
