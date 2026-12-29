use std::cell::RefCell;
use std::num::NonZeroU64;
use std::rc::Rc;
use std::sync::atomic::{AtomicU32, Ordering};

use wgpu::*;

use super::Raw;
use crate::gpu::rules::{HALF, MAX_VALUES};
use crate::gpu::some::{Canvas, Look, Material, Mesh, Shader};
use crate::gpu::verdict::{Mistakes, Verdict};
use crate::scene::Refused;

pub(in crate::gpu) const SLOTS: usize = 8;
pub(in crate::gpu) const VALUES_ROOM: usize = 1 << 20;
pub(in crate::gpu) const VALUES_STEP: usize = 256;
pub(in crate::gpu) const DEPTH: TextureFormat = TextureFormat::Depth24Plus;
const _: () = assert!(4 * MAX_VALUES <= VALUES_ROOM);
const GROUPS: usize = 8;
const MAX_PASSES: usize = 100;
const MAX_WAITING: usize = 32 << 20;

const FILL: &str = "@vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(select(-1.0, 3.0, i == 2u), select(-1.0, 3.0, i == 1u), 0.0, 1.0); }";

pub(in crate::gpu) const fn color_format(format: u32) -> TextureFormat {
    if format == HALF {
        TextureFormat::Rgba16Float
    } else {
        TextureFormat::Rgba8Unorm
    }
}

pub(in crate::gpu) struct Pipeline {
    look: Look,
    layout: Vec<u8>,
    raw: RenderPipeline,
    bound: usize,
    made: Rc<Verdict>,
    drawn: Option<Rc<Verdict>>,
}

pub(in crate::gpu) type Pipelines = RefCell<Vec<Pipeline>>;

impl Pipeline {
    fn is_bad(&self) -> bool {
        self.made.is_bad() || self.drawn.as_ref().is_some_and(|it| it.is_bad())
    }
}

pub(in crate::gpu) struct Group {
    raw: BindGroup,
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
    layout: BindGroupLayout,
    pipelines: PipelineLayout,
}

#[derive(Clone)]
pub(in crate::gpu) struct Image {
    pub(in crate::gpu) texture: Texture,
    view: TextureView,
    nth: u32,
}

struct Pass {
    raw: RenderPass<'static>,
    surface: usize,
    has_depth: bool,
}

pub(in crate::gpu) struct Chosen {
    nth: usize,
    raw: RenderPipeline,
    bound: usize,
    pub(in crate::gpu) is_open: bool,
}

pub(in crate::gpu) struct Device {
    bounds: Vec<Bound>,
    sampler: Sampler,
    blank: Image,
    fill: ShaderModule,
    values: Buffer,
    written: Vec<u8>,
    encoder: Option<CommandEncoder>,
    pass: Option<Pass>,
    passes: usize,
    waiting: usize,
    pub(in crate::gpu) mistakes: Mistakes,
    pub(in crate::gpu) raw: Raw,
}

fn extent([width, height]: [u32; 2]) -> Extent3d {
    Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    }
}

pub(in crate::gpu) fn image(
    device: &Raw,
    size: [u32; 2],
    format: TextureFormat,
) -> Result<Image, Refused> {
    static MADE: AtomicU32 = AtomicU32::new(1);

    let copied = if format == DEPTH {
        TextureUsages::empty()
    } else {
        TextureUsages::COPY_SRC | TextureUsages::COPY_DST
    };
    let texture = device.raw.create_texture(&TextureDescriptor {
        label: None,
        size: extent(size),
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | copied,
        view_formats: &[],
    });

    Ok(Image {
        view: texture.create_view(&Default::default()),
        texture,
        nth: MADE.fetch_add(1, Ordering::Relaxed),
    })
}

fn module(device: &Raw, name: &str, code: &str) -> ShaderModule {
    device.raw.create_shader_module(ShaderModuleDescriptor {
        label: Some(name),
        source: ShaderSource::Wgsl(code.into()),
    })
}

fn blend(over: BlendFactor) -> BlendState {
    let part = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: over,
        operation: BlendOperation::Add,
    };

    BlendState {
        color: part,
        alpha: part,
    }
}

fn corners(layout: &[u8]) -> (u64, Vec<VertexAttribute>) {
    let mut stride = 0;
    let attributes = (0..)
        .zip(layout)
        .map(|(shader_location, count)| {
            let format = match count {
                1 => VertexFormat::Float32,
                2 => VertexFormat::Float32x2,
                3 => VertexFormat::Float32x3,
                _ => VertexFormat::Float32x4,
            };
            let offset = stride;
            stride += format.size();
            VertexAttribute {
                format,
                offset,
                shader_location,
            }
        })
        .collect();

    (stride, attributes)
}

impl Device {
    pub(in crate::gpu) fn new(raw: Raw, mistakes: Mistakes) -> Result<Self, Refused> {
        Ok(Self {
            bounds: Vec::new(),
            sampler: raw.raw.create_sampler(&SamplerDescriptor {
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..Default::default()
            }),
            blank: image(&raw, [1, 1], color_format(0))?,
            fill: module(&raw, "fill", FILL),
            values: raw.raw.create_buffer(&BufferDescriptor {
                label: None,
                size: VALUES_ROOM as u64,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            written: Vec::new(),
            encoder: None,
            pass: None,
            passes: 0,
            waiting: 0,
            mistakes,
            raw,
        })
    }

    pub(in crate::gpu) fn screen(&self) -> TextureFormat {
        self.raw.screen
    }

    pub(in crate::gpu) fn image(
        &self,
        size: [u32; 2],
        format: TextureFormat,
    ) -> Result<(Image, Rc<Verdict>), Refused> {
        let make = || image(&self.raw, size, format);
        let (image, verdict) = self.mistakes.check(&self.raw.raw, "a surface", make);

        Ok((image?, verdict))
    }

    pub(in crate::gpu) fn module(&self, name: &str, code: &str) -> (ShaderModule, Rc<Verdict>) {
        let make = || module(&self.raw, name, code);

        self.mistakes.check(&self.raw.raw, name, make)
    }

    pub(in crate::gpu) fn buffers(
        &mut self,
        corners: &[u8],
        indices: &[u8],
    ) -> Result<([Buffer; 2], Rc<Verdict>), Refused> {
        let make = |bytes: &[u8], usage| {
            let buffer = self.raw.raw.create_buffer(&BufferDescriptor {
                label: None,
                size: bytes.len() as u64,
                usage: usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.raw.queue.write_buffer(&buffer, 0, bytes);
            buffer
        };
        let (buffers, verdict) = self.mistakes.check(&self.raw.raw, "a mesh", || {
            [
                make(corners, BufferUsages::VERTEX),
                make(indices, BufferUsages::INDEX),
            ]
        });
        self.has_written(corners.len() + indices.len());

        Ok((buffers, verdict))
    }

    pub(in crate::gpu) fn write(
        &mut self,
        image: &Image,
        size: [u32; 2],
        pixels: &[u8],
    ) -> Result<(), Refused> {
        self.submit()?;
        let layout = TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(pixels.len() as u32 / size[1]),
            rows_per_image: None,
        };
        let to = image.texture.as_image_copy();
        self.raw
            .queue
            .write_texture(to, pixels, layout, extent(size));
        self.has_written(pixels.len());

        Ok(())
    }

    fn has_written(&mut self, bytes: usize) {
        self.waiting += bytes;
        if self.waiting > MAX_WAITING && !self.raw.is_lost() {
            self.raw.queue.submit([]);
            self.waiting = 0;
        }
    }

    fn bound(&mut self, bindings: u32, is_fill: bool) -> usize {
        let mut known = self.bounds.iter();
        if let Some(at) = known.position(|it| (it.bindings, it.is_fill) == (bindings, is_fill)) {
            return at;
        }
        let visibility = if is_fill {
            ShaderStages::FRAGMENT
        } else {
            ShaderStages::VERTEX_FRAGMENT
        };
        let entries: Vec<_> = each_bit(bindings)
            .map(|binding| BindGroupLayoutEntry {
                binding,
                visibility,
                ty: if binding == 0 {
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: None,
                    }
                } else if binding % 2 == 1 {
                    BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    }
                } else {
                    BindingType::Sampler(SamplerBindingType::Filtering)
                },
                count: None,
            })
            .collect();
        let device = &self.raw.raw;
        let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: None,
            entries: &entries,
        });
        let pipelines = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        self.bounds.push(Bound {
            bindings,
            is_fill,
            layout,
            pipelines,
        });

        self.bounds.len() - 1
    }

    fn group(
        &self,
        material: &mut Material,
        bound: usize,
        images: &[Option<Image>; SLOTS],
    ) -> BindGroup {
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
            .map(|binding| BindGroupEntry {
                binding,
                resource: if binding == 0 {
                    BindingResource::Buffer(BufferBinding {
                        buffer: &self.values,
                        offset: 0,
                        size: NonZeroU64::new(material.shader.values as u64),
                    })
                } else if binding % 2 == 1 {
                    let image = images[binding as usize / 2].as_ref();
                    BindingResource::TextureView(&image.unwrap_or(&self.blank).view)
                } else {
                    BindingResource::Sampler(&self.sampler)
                },
            })
            .collect();
        let raw = self.raw.raw.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout,
            entries: &entries,
        });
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
                known.push(self.new_pipeline(shader, look, layout));
                known.len() - 1
            }
        };
        let pipeline = &known[nth];

        Ok((!pipeline.is_bad()).then(|| Chosen {
            nth,
            raw: pipeline.raw.clone(),
            bound: pipeline.bound,
            is_open: pipeline.drawn.is_none(),
        }))
    }

    fn new_pipeline(&mut self, shader: &Shader, look: Look, layout: &[u8]) -> Pipeline {
        let bound = self.bound(shader.bindings, look.is_fill);
        let (array_stride, attributes) = corners(layout);
        let buffers = [VertexBufferLayout {
            array_stride,
            step_mode: VertexStepMode::Vertex,
            attributes: &attributes,
        }];
        let of = RenderPipelineDescriptor {
            label: Some(&shader.name),
            layout: Some(&self.bounds[bound].pipelines),
            vertex: VertexState {
                module: if look.is_fill {
                    &self.fill
                } else {
                    &shader.raw
                },
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: if look.is_fill { &[] } else { &buffers },
            },
            primitive: Default::default(),
            depth_stencil: look.has_depth.then(|| DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(FragmentState {
                module: &shader.raw,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(ColorTargetState {
                    format: color_format(look.format),
                    blend: match look.blend {
                        0 => None,
                        1 => Some(blend(BlendFactor::OneMinusSrcAlpha)),
                        _ => Some(blend(BlendFactor::One)),
                    },
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        };
        let make = || self.raw.raw.create_render_pipeline(&of);
        let (raw, made) = self.mistakes.check(&self.raw.raw, &shader.name, make);

        Pipeline {
            look,
            layout: layout.to_vec(),
            raw,
            bound,
            made,
            drawn: None,
        }
    }

    fn encoder(&mut self) -> &mut CommandEncoder {
        self.encoder
            .get_or_insert_with(|| self.raw.raw.create_command_encoder(&Default::default()))
    }

    pub(in crate::gpu) fn end_pass(&mut self) {
        self.pass = None;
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
            self.raw.queue.write_buffer(&self.values, 0, &self.written);
            self.written.clear();
        }
        let commands = encoder.finish();
        if !self.raw.is_lost() {
            self.raw.queue.submit([commands]);
        }
        (self.waiting, self.passes) = (0, 0);

        Ok(())
    }

    fn submit_first(&mut self, shader: &Shader, nth: usize) -> Result<(), Refused> {
        let (raw, mistakes) = (self.raw.clone(), self.mistakes.clone());
        let (submitted, verdict) = mistakes.check(&raw.raw, &shader.name, || self.submit());
        shader.pipelines.borrow_mut()[nth].drawn = Some(verdict);

        submitted
    }

    fn pass(
        &mut self,
        at: usize,
        canvas: &mut Canvas,
        has_depth: bool,
        load: LoadOp<Color>,
        is_new: bool,
    ) -> &mut RenderPass<'static> {
        let is_on = |pass: &Pass| (pass.surface, pass.has_depth) == (at, has_depth);
        if is_new || !self.pass.as_ref().is_some_and(is_on) {
            self.begin_pass(at, canvas, has_depth, load);
        }

        &mut self.pass.as_mut().expect("it was begun").raw
    }

    fn begin_pass(&mut self, at: usize, canvas: &mut Canvas, has_depth: bool, load: LoadOp<Color>) {
        self.end_pass();
        self.passes += 1;
        canvas.is_changed = true;
        let depth = canvas.depth.as_ref().filter(|_| has_depth);
        let depth = depth.map(|depth| RenderPassDepthStencilAttachment {
            view: &depth.view,
            depth_ops: Some(Operations {
                load: if std::mem::take(&mut canvas.is_depth_new) {
                    LoadOp::Clear(1.0)
                } else {
                    LoadOp::Load
                },
                store: StoreOp::Store,
            }),
            stencil_ops: None,
        });
        let color = RenderPassColorAttachment {
            view: &canvas.now.view,
            depth_slice: None,
            resolve_target: None,
            ops: Operations {
                load,
                store: StoreOp::Store,
            },
        };
        let raw = self.encoder().begin_render_pass(&RenderPassDescriptor {
            color_attachments: &[Some(color)],
            depth_stencil_attachment: depth,
            ..Default::default()
        });
        self.pass = Some(Pass {
            raw: raw.forget_lifetime(),
            surface: at,
            has_depth,
        });
    }

    pub(in crate::gpu) fn clear(
        &mut self,
        at: usize,
        canvas: &mut Canvas,
        [r, g, b, a]: [f64; 4],
    ) -> Result<(), Refused> {
        canvas.is_depth_new = true;
        self.pass(at, canvas, false, LoadOp::Clear(Color { r, g, b, a }), true);

        Ok(())
    }

    pub(in crate::gpu) fn copy(
        &mut self,
        from: &Image,
        to: &Image,
        size: [u32; 2],
    ) -> Result<(), Refused> {
        self.end_pass();
        let [from, to] = [from, to].map(|of| of.texture.as_image_copy());
        self.encoder()
            .copy_texture_to_texture(from, to, extent(size));

        Ok(())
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
            LoadOp::Clear(Color::TRANSPARENT)
        } else {
            LoadOp::Load
        };
        let group = self.group(material, pipeline.bound, images);
        let pass = self.pass(at, canvas, has_depth, load, false);
        pass.set_pipeline(&pipeline.raw);
        pass.set_bind_group(0, &group, &[offset as u32]);
        match mesh {
            Some((mesh, copies)) => {
                let Some([corners, indices]) = &mesh.buffers else {
                    return Ok(());
                };
                pass.set_vertex_buffer(0, corners.slice(..));
                pass.set_index_buffer(indices.slice(..), IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.count, 0, 0..copies);
            }
            None => pass.draw(0..3, 0..1),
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
