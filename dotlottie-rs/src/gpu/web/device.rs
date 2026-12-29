use std::cell::{Cell, RefCell};
use std::rc::Rc;

use js_sys::{JsNullable, Number};
use web_sys::*;

use crate::gpu::rules::{HALF, MAX_VALUES};
use crate::gpu::some::{Canvas, Look, Material, Mesh, Shader};
use crate::gpu::verdict::{Mistakes, Verdict};
use crate::scene::Refused;

pub(in crate::gpu) const SLOTS: usize = 8;
pub(in crate::gpu) const VALUES_ROOM: usize = 1 << 20;
pub(in crate::gpu) const VALUES_STEP: usize = 256;
pub(in crate::gpu) const DEPTH: GpuTextureFormat = GpuTextureFormat::Depth24plus;
const _: () = assert!(4 * MAX_VALUES <= VALUES_ROOM);
const GROUPS: usize = 8;
const MAX_PASSES: usize = 100;
const MAX_WAITING: usize = 32 << 20;

mod stage {
    pub(in crate::gpu) const VERTEX: u32 = 1;
    pub(in crate::gpu) const FRAGMENT: u32 = 2;
}

mod texture {
    pub(in crate::gpu) const COPY_FROM: u32 = 1;
    pub(in crate::gpu) const COPY_TO: u32 = 2;
    pub(in crate::gpu) const BOUND: u32 = 4;
    pub(in crate::gpu) const DRAWN_ON: u32 = 16;
}

mod buffer {
    pub(in crate::gpu) const COPY_TO: u32 = 8;
    pub(in crate::gpu) const INDICES: u32 = 16;
    pub(in crate::gpu) const CORNERS: u32 = 32;
    pub(in crate::gpu) const UNIFORM: u32 = 64;
}

const FILL: &str = "@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1.0, 3.0, i == 2u), select(-1.0, 3.0, i == 1u), 0.0, 1.0); }";

pub(in crate::gpu) fn made<T, E>(made: Result<T, E>) -> Result<T, Refused> {
    made.map_err(|_| "what the browser cannot do")
}

pub(in crate::gpu) const fn color_format(format: u32) -> GpuTextureFormat {
    if format == HALF {
        GpuTextureFormat::Rgba16float
    } else {
        GpuTextureFormat::Rgba8unorm
    }
}

pub(in crate::gpu) struct Pipeline {
    look: Look,
    layout: Vec<u8>,
    raw: GpuRenderPipeline,
    bound: usize,
    made: Rc<Verdict>,
    drawn: Option<Rc<Verdict>>,
}

pub(in crate::gpu) type Pipelines = RefCell<Vec<Pipeline>>;

impl Pipeline {
    fn is_bad(&self) -> bool {
        self.made.is_bad() || self.drawn.as_ref().is_some_and(|it| it.is_bad())
    }

    fn is_open(&self) -> bool {
        self.made.is_open() || self.drawn.as_ref().is_none_or(|it| it.is_open())
    }
}

pub(in crate::gpu) struct Group {
    raw: GpuBindGroup,
    bound: usize,
    images: [u32; SLOTS],
}

impl Group {
    pub(in crate::gpu) fn has(&self, image: &Image) -> bool {
        self.images.contains(&image.nth)
    }
}

struct Bound {
    bindings: u32,
    is_fill: bool,
    layout: GpuBindGroupLayout,
    pipelines: GpuPipelineLayout,
}

#[derive(Clone)]
pub(in crate::gpu) struct Image {
    pub(in crate::gpu) texture: GpuTexture,
    view: GpuTextureView,
    nth: u32,
}

struct Pass {
    raw: GpuRenderPassEncoder,
    surface: usize,
    has_depth: bool,
}

pub(in crate::gpu) struct Chosen {
    nth: usize,
    raw: GpuRenderPipeline,
    bound: usize,
    pub(in crate::gpu) is_open: bool,
}

pub(in crate::gpu) struct Device {
    pub(in crate::gpu) raw: GpuDevice,
    queue: GpuQueue,
    bounds: Vec<Bound>,
    sampler: GpuSampler,
    blank: Image,
    fill: GpuShaderModule,
    values: GpuBuffer,
    written: Vec<u8>,
    encoder: Option<GpuCommandEncoder>,
    pass: Option<Pass>,
    passes: usize,
    waiting: usize,
    pub(in crate::gpu) mistakes: Mistakes,
}

fn extent([w, h]: [u32; 2]) -> GpuExtent3dDict {
    let extent = GpuExtent3dDict::new(w);
    extent.set_height(h);

    extent
}

pub(in crate::gpu) fn image(
    device: &GpuDevice,
    size: [u32; 2],
    format: GpuTextureFormat,
) -> Result<Image, Refused> {
    thread_local!(static MADE: Cell<u32> = const { Cell::new(0) });

    let copied = if format == DEPTH {
        0
    } else {
        texture::COPY_FROM | texture::COPY_TO
    };
    let usage = texture::DRAWN_ON | texture::BOUND | copied;
    let of = GpuTextureDescriptor::new_with_gpu_extent_3d_dict(format, &extent(size), usage);
    let texture = made(device.create_texture(&of))?;
    MADE.set(MADE.get() + 1);

    Ok(Image {
        view: made(texture.create_view())?,
        texture,
        nth: MADE.get(),
    })
}

fn module(device: &GpuDevice, name: &str, code: &str) -> GpuShaderModule {
    let of = GpuShaderModuleDescriptor::new(code);
    of.set_label(name);

    device.create_shader_module(&of)
}

fn blend(over: GpuBlendFactor) -> GpuBlendState {
    let part = GpuBlendComponent::new();
    part.set_src_factor(GpuBlendFactor::One);
    part.set_dst_factor(over);

    GpuBlendState::new(&part, &part)
}

fn corners(layout: &[u8]) -> GpuVertexBufferLayout {
    let mut stride = 0;
    let attributes: Vec<_> = (0..)
        .zip(layout)
        .map(|(nth, count)| {
            let format = match count {
                1 => GpuVertexFormat::Float32,
                2 => GpuVertexFormat::Float32x2,
                3 => GpuVertexFormat::Float32x3,
                _ => GpuVertexFormat::Float32x4,
            };
            let attribute = GpuVertexAttribute::new(format, stride, nth);
            stride += 4 * u32::from(*count);
            attribute
        })
        .collect();

    GpuVertexBufferLayout::new(stride, &attributes)
}

impl Device {
    pub(in crate::gpu) fn new(raw: GpuDevice, mistakes: Mistakes) -> Result<Self, Refused> {
        let sampled = GpuSamplerDescriptor::new();
        sampled.set_mag_filter(GpuFilterMode::Linear);
        sampled.set_min_filter(GpuFilterMode::Linear);
        let values =
            GpuBufferDescriptor::new(VALUES_ROOM as u32, buffer::UNIFORM | buffer::COPY_TO);

        Ok(Self {
            queue: raw.queue(),
            bounds: Vec::new(),
            sampler: raw.create_sampler_with_descriptor(&sampled),
            blank: image(&raw, [1, 1], color_format(0))?,
            fill: module(&raw, "fill", FILL),
            values: made(raw.create_buffer(&values))?,
            written: Vec::new(),
            encoder: None,
            pass: None,
            passes: 0,
            waiting: 0,
            mistakes,
            raw,
        })
    }

    pub(in crate::gpu) fn image(
        &self,
        size: [u32; 2],
        format: GpuTextureFormat,
    ) -> Result<(Image, Rc<Verdict>), Refused> {
        let make = || image(&self.raw, size, format);
        let (image, verdict) = self.mistakes.check(&self.raw, "a surface", make);

        Ok((image?, verdict))
    }

    pub(in crate::gpu) fn module(&self, name: &str, code: &str) -> (GpuShaderModule, Rc<Verdict>) {
        let make = || module(&self.raw, name, code);

        self.mistakes.check(&self.raw, name, make)
    }

    pub(in crate::gpu) fn buffers(
        &mut self,
        corners: &[u8],
        indices: &[u8],
    ) -> Result<([GpuBuffer; 2], Rc<Verdict>), Refused> {
        let make = |bytes: &[u8], usage| {
            let of = GpuBufferDescriptor::new(bytes.len() as u32, usage | buffer::COPY_TO);
            let buffer = made(self.raw.create_buffer(&of))?;
            let write = GpuQueue::write_buffer_with_u32_and_u8_slice;
            made(write(&self.queue, &buffer, 0, bytes)).map(|()| buffer)
        };
        let (buffers, verdict) = self.mistakes.check(&self.raw, "a mesh", || {
            Ok([
                make(corners, buffer::CORNERS)?,
                make(indices, buffer::INDICES)?,
            ])
        });
        self.has_written(corners.len() + indices.len());

        Ok((buffers?, verdict))
    }

    pub(in crate::gpu) fn write(
        &mut self,
        image: &Image,
        size: [u32; 2],
        pixels: &[u8],
    ) -> Result<(), Refused> {
        self.submit()?;
        let to = GpuTexelCopyTextureInfo::new(&image.texture);
        let layout = GpuTexelCopyBufferLayout::new();
        layout.set_bytes_per_row(pixels.len() as u32 / size[1]);
        let write = GpuQueue::write_texture_with_u8_slice_and_gpu_extent_3d_dict;
        made(write(&self.queue, &to, pixels, &layout, &extent(size)))?;
        self.has_written(pixels.len());

        Ok(())
    }

    pub(in crate::gpu) fn screen(&self) -> GpuTextureFormat {
        GpuTextureFormat::Bgra8unorm
    }

    fn has_written(&mut self, bytes: usize) {
        self.waiting += bytes;
        if self.waiting > MAX_WAITING {
            self.queue.submit(&[]);
            self.waiting = 0;
        }
    }

    fn bound(&mut self, bindings: u32, is_fill: bool) -> Result<usize, Refused> {
        let mut known = self.bounds.iter();
        if let Some(at) = known.position(|it| (it.bindings, it.is_fill) == (bindings, is_fill)) {
            return Ok(at);
        }
        let seen_by = if is_fill {
            stage::FRAGMENT
        } else {
            stage::FRAGMENT | stage::VERTEX
        };
        let entries: Vec<_> = each_bit(bindings)
            .map(|binding| {
                let entry = GpuBindGroupLayoutEntry::new(binding, seen_by);
                if binding == 0 {
                    let values = GpuBufferBindingLayout::new();
                    values.set_has_dynamic_offset(true);
                    entry.set_buffer(&values);
                } else if binding % 2 == 1 {
                    entry.set_texture(&GpuTextureBindingLayout::new());
                } else {
                    entry.set_sampler(&GpuSamplerBindingLayout::new());
                }
                entry
            })
            .collect();
        let of = GpuBindGroupLayoutDescriptor::new(&entries);
        let layout = made(self.raw.create_bind_group_layout(&of))?;
        let of = GpuPipelineLayoutDescriptor::new(&[JsNullable::wrap(layout.clone())]);
        self.bounds.push(Bound {
            bindings,
            is_fill,
            layout,
            pipelines: self.raw.create_pipeline_layout(&of),
        });

        Ok(self.bounds.len() - 1)
    }

    fn group(
        &self,
        material: &mut Material,
        bound: usize,
        images: &[Option<Image>; SLOTS],
    ) -> GpuBindGroup {
        let numbers = images
            .each_ref()
            .map(|image| image.as_ref().map_or(0, |image| image.nth));
        let groups = &mut material.groups;
        let mut known = groups.iter();
        if let Some(group) = known.find(|it| (it.bound, it.images) == (bound, numbers)) {
            return group.raw.clone();
        }
        let Bound {
            layout, bindings, ..
        } = &self.bounds[bound];
        let entries: Vec<_> = each_bit(*bindings)
            .map(|binding| {
                if binding == 0 {
                    let values = GpuBufferBinding::new(&self.values);
                    values.set_size(material.shader.values as u32);
                    GpuBindGroupEntry::new_with_gpu_buffer_binding(0, &values)
                } else if binding % 2 == 1 {
                    let image = images[binding as usize / 2].as_ref();
                    let view = &image.unwrap_or(&self.blank).view;
                    GpuBindGroupEntry::new_with_gpu_texture_view(binding, view)
                } else {
                    GpuBindGroupEntry::new(binding, &self.sampler)
                }
            })
            .collect();
        let of = GpuBindGroupDescriptor::new(&entries, layout);
        let raw = self.raw.create_bind_group(&of);
        if groups.len() == GROUPS {
            groups.remove(0);
        }
        groups.push(Group {
            raw: raw.clone(),
            bound,
            images: numbers,
        });

        raw
    }

    pub(in crate::gpu) fn pipeline(
        &mut self,
        shader: &Shader,
        look: Look,
        layout: &[u8],
    ) -> Result<Option<Chosen>, Refused> {
        let mut known = shader.pipelines.borrow_mut();
        let mut all = known.iter();
        let nth = match all.position(|it| it.look == look && it.layout == layout) {
            Some(nth) => nth,
            None => {
                known.push(self.new_pipeline(shader, look, layout)?);
                known.len() - 1
            }
        };
        let pipeline = &known[nth];

        Ok((!pipeline.is_bad()).then(|| Chosen {
            nth,
            raw: pipeline.raw.clone(),
            bound: pipeline.bound,
            is_open: pipeline.is_open(),
        }))
    }

    fn new_pipeline(
        &mut self,
        shader: &Shader,
        look: Look,
        layout: &[u8],
    ) -> Result<Pipeline, Refused> {
        let target = GpuColorTargetState::new(color_format(look.format));
        match look.blend {
            0 => {}
            1 => target.set_blend(&blend(GpuBlendFactor::OneMinusSrcAlpha)),
            _ => target.set_blend(&blend(GpuBlendFactor::One)),
        }
        let fragment = GpuFragmentState::new(&shader.raw, &[JsNullable::wrap(target)]);
        fragment.set_entry_point("fragment");
        let vertex = GpuVertexState::new(if look.is_fill {
            &self.fill
        } else {
            &shader.raw
        });
        vertex.set_entry_point("vertex");
        if !look.is_fill {
            vertex.set_buffers(&[JsNullable::wrap(corners(layout))]);
        }
        let bound = self.bound(shader.bindings, look.is_fill)?;
        let of = GpuRenderPipelineDescriptor::new(&self.bounds[bound].pipelines, &vertex);
        of.set_label(&shader.name);
        of.set_fragment(&fragment);
        if look.has_depth {
            let depth = GpuDepthStencilState::new(DEPTH);
            depth.set_depth_write_enabled(true);
            depth.set_depth_compare(GpuCompareFunction::Less);
            of.set_depth_stencil(&depth);
        }
        let make = || self.raw.create_render_pipeline(&of);
        let (raw, verdict) = self.mistakes.check(&self.raw, &shader.name, make);

        Ok(Pipeline {
            look,
            layout: layout.to_vec(),
            raw: made(raw)?,
            bound,
            made: verdict,
            drawn: None,
        })
    }

    fn encoder(&mut self) -> &GpuCommandEncoder {
        self.encoder
            .get_or_insert_with(|| self.raw.create_command_encoder())
    }

    pub(in crate::gpu) fn end_pass(&mut self) {
        if let Some(pass) = self.pass.take() {
            pass.raw.end();
        }
    }

    pub(in crate::gpu) fn has_room(&self, values: usize) -> bool {
        self.written.len() + values <= VALUES_ROOM
    }

    pub(in crate::gpu) fn submit(&mut self) -> Result<(), Refused> {
        self.end_pass();
        let Some(encoder) = self.encoder.take() else {
            return Ok(());
        };
        if !self.written.is_empty() {
            let write = GpuQueue::write_buffer_with_u32_and_u8_slice;
            made(write(&self.queue, &self.values, 0, &self.written))?;
            self.written.clear();
        }
        self.queue.submit(&[encoder.finish()]);
        (self.waiting, self.passes) = (0, 0);

        Ok(())
    }

    fn submit_first(&mut self, shader: &Shader, nth: usize) -> Result<(), Refused> {
        let (raw, mistakes) = (self.raw.clone(), self.mistakes.clone());
        let (submitted, verdict) = mistakes.check(&raw, &shader.name, || self.submit());
        shader.pipelines.borrow_mut()[nth].drawn = Some(verdict);

        submitted
    }

    fn pass(
        &mut self,
        at: usize,
        canvas: &mut Canvas,
        has_depth: bool,
        load: GpuLoadOp,
        color: Option<[f64; 4]>,
    ) -> Result<GpuRenderPassEncoder, Refused> {
        if let Some(pass) = &self.pass {
            if color.is_none() && (pass.surface, pass.has_depth) == (at, has_depth) {
                return Ok(pass.raw.clone());
            }
        }
        self.end_pass();
        self.passes += 1;
        canvas.is_changed = true;
        let store = GpuStoreOp::Store;
        let view = &canvas.now.view;
        let onto = GpuRenderPassColorAttachment::new_with_gpu_texture_view(load, store, view);
        if let Some(color) = color {
            onto.set_clear_value(&color.map(Number::from));
            canvas.is_depth_new = true;
        }
        let of = GpuRenderPassDescriptor::new(&[JsNullable::wrap(onto)]);
        if let Some(depth) = canvas.depth.as_ref().filter(|_| has_depth) {
            let depth = GpuRenderPassDepthStencilAttachment::new_with_gpu_texture_view(&depth.view);
            depth.set_depth_store_op(GpuStoreOp::Store);
            depth.set_depth_clear_value(1.0);
            depth.set_depth_load_op(if std::mem::take(&mut canvas.is_depth_new) {
                GpuLoadOp::Clear
            } else {
                GpuLoadOp::Load
            });
            of.set_depth_stencil_attachment(&depth);
        }
        let raw = made(self.encoder().begin_render_pass(&of))?;
        self.pass = Some(Pass {
            raw: raw.clone(),
            surface: at,
            has_depth,
        });

        Ok(raw)
    }

    pub(in crate::gpu) fn clear(
        &mut self,
        at: usize,
        canvas: &mut Canvas,
        color: [f64; 4],
    ) -> Result<(), Refused> {
        self.pass(at, canvas, false, GpuLoadOp::Clear, Some(color))
            .map(drop)
    }

    pub(in crate::gpu) fn copy(
        &mut self,
        from: &Image,
        to: &Image,
        size: [u32; 2],
    ) -> Result<(), Refused> {
        self.end_pass();
        let [from, to] = [from, to].map(|of| GpuTexelCopyTextureInfo::new(&of.texture));
        let copy = GpuCommandEncoder::copy_texture_to_texture_with_gpu_extent_3d_dict;

        made(copy(self.encoder(), &from, &to, &extent(size)))
    }

    pub(in crate::gpu) fn draw(
        &mut self,
        (at, canvas): (usize, &mut Canvas),
        (material, images): (&mut Material, &[Option<Image>; SLOTS]),
        mesh: Option<(&Mesh, u32)>,
        pipeline: &Chosen,
        is_all: bool,
    ) -> Result<(), Refused> {
        let shader = material.shader.clone();
        let offset = self.written.len();
        let given = material.values.len().min(shader.values);
        self.written.extend_from_slice(&material.values[..given]);
        self.written.resize(offset + shader.values, 0);

        let has_depth = material.has_depth && mesh.is_some();
        let load = if is_all {
            GpuLoadOp::Clear
        } else {
            GpuLoadOp::Load
        };
        let pass = self.pass(at, canvas, has_depth, load, None)?;
        let group = self.group(material, pipeline.bound, images);
        pass.set_pipeline(&pipeline.raw);
        made(
            pass.set_bind_group_with_u32_slice_and_u32_and_dynamic_offsets_data_length(
                0,
                Some(&group),
                &[offset as u32],
                0,
                1,
            ),
        )?;
        match mesh {
            Some((mesh, copies)) => {
                let Some([corners, indices]) = &mesh.buffers else {
                    return Ok(());
                };
                pass.set_vertex_buffer(0, Some(corners));
                pass.set_index_buffer(indices, GpuIndexFormat::Uint32);
                pass.draw_indexed_with_instance_count(mesh.count, copies);
            }
            None => pass.draw(3),
        }
        if pipeline.is_open {
            self.submit_first(&shader, pipeline.nth)?;
        } else if self.passes >= MAX_PASSES {
            self.submit()?;
        }

        Ok(())
    }
}

fn each_bit(of: u32) -> impl Iterator<Item = u32> {
    (0..32).filter(move |bit| (of >> bit) & 1 == 1)
}
