use std::rc::Rc;

use web_sys::{GpuDevice, GpuTextureFormat};

use super::device::{image, Device, Image, SLOTS};
use super::rules::{pixel_bytes, COLOR};
use super::web::{Canvas, Look, Material, Shader};
use crate::renderer::tvg;
use crate::script::scene::Refused;

const BYTES_A_PIXEL: u64 = 10;
const NORMAL: u32 = 1;
const TEXTURE: i32 = 1;
const CODE: &str = "@group(0) @binding(1) var drawn: texture_2d<f32>;
@fragment fn fragment(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return textureLoad(drawn, vec2i(at.xy), 0); }";
static INSTANCE: u8 = 0;

pub(super) struct Easel {
    raw: tvg::Tvg_Canvas,
    image: Box<Image>,
    size: [u32; 2],
    material: Option<Material>,
    _device: Box<GpuDevice>,
}

impl Easel {
    pub(super) fn bytes(size: [u32; 2]) -> u64 {
        BYTES_A_PIXEL * pixel_bytes(size, COLOR)
    }

    pub(super) fn new(device: &GpuDevice, size: [u32; 2]) -> Result<Self, Refused> {
        let device = Box::new(device.clone());
        let image = Box::new(image(&device, size, GpuTextureFormat::Bgra8unorm)?);
        let raw = unsafe {
            let raw = tvg::tvg_wgcanvas_create(tvg::Tvg_Engine_Option_TVG_ENGINE_OPTION_DEFAULT);
            tvg::tvg_wgcanvas_set_target(
                raw,
                (&raw const *device).cast_mut().cast(),
                (&raw const INSTANCE).cast_mut().cast(),
                (&raw const image.texture).cast_mut().cast(),
                size[0],
                size[1],
                tvg::Tvg_Colorspace_TVG_COLORSPACE_ABGR8888S,
                TEXTURE,
            );
            raw
        };

        Ok(Self {
            raw,
            image,
            size,
            material: None,
            _device: device,
        })
    }

    pub(super) fn size(&self) -> [u32; 2] {
        self.size
    }

    pub(super) fn draw(&mut self, paint: tvg::Tvg_Paint) -> Result<(), Refused> {
        let drawn = unsafe {
            let added = tvg::tvg_canvas_add(self.raw, paint);
            tvg::tvg_canvas_update(self.raw);
            let drawn = tvg::tvg_canvas_draw(self.raw, true);
            let synced = tvg::tvg_canvas_sync(self.raw);
            tvg::tvg_canvas_remove(self.raw, paint);
            [added, drawn, synced]
        };
        let is_done = |result: &tvg::Tvg_Result| *result == tvg::Tvg_Result_TVG_RESULT_SUCCESS;

        if drawn.iter().all(is_done) {
            Ok(())
        } else {
            Err("a node could not be drawn on a surface")
        }
    }

    pub(super) fn put(
        &mut self,
        device: &mut Device,
        at: usize,
        canvas: &mut Canvas,
        format: u32,
    ) -> Result<(), Refused> {
        let material = self
            .material
            .get_or_insert_with(|| Material::new(Rc::new(Shader::new(device, "a node", CODE))));
        let look = Look {
            format,
            blend: NORMAL,
            has_depth: false,
            is_fill: true,
        };
        let shader = material.shader.clone();
        let Some(pipeline) = device.pipeline(&shader, look, &[])? else {
            return Ok(());
        };
        let mut images = [const { None }; SLOTS];
        images[0] = Some((*self.image).clone());

        device.draw((at, canvas), (material, &images), None, &pipeline, false)
    }
}

impl Drop for Easel {
    fn drop(&mut self) {
        unsafe { tvg::tvg_canvas_destroy(self.raw) };
        self.image.texture.destroy();
    }
}
