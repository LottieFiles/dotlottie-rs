use super::rules::{
    check_mesh, check_pixels, check_surface, pixel_bytes, pixel_count, pixel_work, put, Kept, GONE,
    HALF, NOT_SHOWN,
};
use crate::renderer::tvg::Tvg_Paint;
use crate::script::scene::{Refused, Scene};

#[derive(Clone, Default)]
pub(crate) struct Source(());

struct Surface {
    size: [u32; 2],
    format: u32,
}

#[derive(Default)]
pub(crate) struct Gpu {
    surfaces: Vec<Option<Surface>>,
    meshes: Vec<Option<u64>>,
    kept: Kept,
}

impl Gpu {
    pub(crate) fn new(_: Source) -> Self {
        Self::default()
    }

    pub(crate) fn said(&self) -> Vec<String> {
        Vec::new()
    }

    pub(crate) fn pixels(&self, at: u32) -> usize {
        let surface = self.surfaces[at as usize].as_ref();

        surface.map_or(0, |surface| pixel_count(surface.size) as usize)
    }

    pub(crate) fn work(&self, at: u32, _: Option<u32>, _: Option<(u32, u32)>) -> usize {
        let surface = self.surfaces[at as usize].as_ref();

        pixel_work(surface.map_or([0; 2], |surface| surface.size), 1) as usize
    }

    pub(crate) fn load_shader(&mut self, _: &str, _: &[u8]) -> Result<Option<u32>, Refused> {
        Ok(None)
    }

    pub(crate) fn new_material(&mut self, _: u32) -> Result<u32, Refused> {
        Err(GONE)
    }

    pub(crate) fn set_values(&mut self, _: u32, _: &[u8]) -> Result<(), Refused> {
        Err(GONE)
    }

    pub(crate) fn set_surface(&mut self, _: u32, _: u32, _: u32) -> Result<(), Refused> {
        Err(GONE)
    }

    pub(crate) fn set_blend(&mut self, _: u32, _: u32) -> Result<(), Refused> {
        Err(GONE)
    }

    pub(crate) fn set_depth(&mut self, _: u32, _: bool) -> Result<(), Refused> {
        Err(GONE)
    }

    pub(crate) fn draw(
        &mut self,
        _: u32,
        _: u32,
        _: Option<(u32, u32)>,
        _: &Scene,
    ) -> Result<(), Refused> {
        Err(GONE)
    }

    pub(crate) fn draw_node(&mut self, _: u32, _: Tvg_Paint, _: &Scene) -> Result<(), Refused> {
        Ok(())
    }

    pub(crate) fn new_mesh(
        &mut self,
        layout: &[u8],
        corners: &[u8],
        indices: &[u8],
        _: &Scene,
    ) -> Result<u32, Refused> {
        check_mesh(layout, corners, indices)?;
        let bytes = (corners.len() + indices.len()) as u64;
        self.kept.add(bytes)?;

        Ok(put(&mut self.meshes, bytes))
    }

    pub(crate) fn new_surface(
        &mut self,
        size: [u32; 2],
        format: u32,
        _: &Scene,
    ) -> Result<u32, Refused> {
        check_surface(size, format)?;
        self.kept.add(pixel_bytes(size, format))?;

        Ok(put(&mut self.surfaces, Surface { size, format }))
    }

    fn surface(&self, at: u32) -> Result<&Surface, Refused> {
        self.surfaces[at as usize].as_ref().ok_or(GONE)
    }

    pub(crate) fn set_pixels(&mut self, at: u32, pixels: &[u8]) -> Result<(), Refused> {
        let surface = self.surface(at)?;

        check_pixels(pixels, surface.size, surface.format)
    }

    pub(crate) fn clear(&mut self, at: u32, _: u32) -> Result<(), Refused> {
        self.surface(at).map(drop)
    }

    pub(crate) fn show(&mut self, at: u32, _: u32, _: &mut Scene) -> Result<(), Refused> {
        if self.surface(at)?.format == HALF {
            return Err(NOT_SHOWN);
        }

        Ok(())
    }

    pub(crate) fn flush(&mut self, _: &Scene) -> Result<bool, Refused> {
        Ok(false)
    }

    pub(crate) fn drop_shader(&mut self, _: u32) {}

    pub(crate) fn drop_material(&mut self, _: u32) {}

    pub(crate) fn drop_mesh(&mut self, at: u32) {
        if let Some(bytes) = self.meshes[at as usize].take() {
            self.kept.end(bytes);
        }
    }

    pub(crate) fn drop_surface(&mut self, at: u32) {
        if let Some(Surface { size, format }) = self.surfaces[at as usize].take() {
            self.kept.end(pixel_bytes(size, format));
        }
    }
}
