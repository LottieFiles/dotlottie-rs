use std::rc::Rc;

use super::easel::Easel;
use super::lent::Lent;
use super::rules::{
    check_mesh, check_pixels, check_surface, check_values, pixel_bytes, pixel_count, pixel_work,
    put, Kept, COLOR, GONE, MAX_VALUES, NOT_SHOWN,
};
use super::sys::{
    color_format, Buffer, Device, Group, Image, Module, Pipelines, Raw, DEPTH, SLOTS, VALUES_STEP,
};
use super::verdict::{Mistakes, Verdict};
use super::wgsl::Uses;
use crate::renderer::tvg::Tvg_Paint;
use crate::scene::{Refused, Scene};

pub(crate) type Source = Option<Raw>;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Look {
    pub(super) format: u32,
    pub(super) blend: u32,
    pub(super) has_depth: bool,
    pub(super) is_fill: bool,
}

pub(super) struct Shader {
    pub(super) name: String,
    pub(super) raw: Module,
    pub(super) bindings: u32,
    pub(super) values: usize,
    pub(super) pipelines: Pipelines,
    skips_pixels: bool,
    verdict: Rc<Verdict>,
}

impl Shader {
    pub(super) fn new(device: &Device, name: &str, code: &str) -> Self {
        let uses = Uses::of(code);
        let (raw, mut verdict) = device.module(name, code);
        if let Some(word) = uses.extension {
            let why = format!("`{word}` is not for shaders of a script");
            device.mistakes.add(name, &why);
            verdict = Rc::new(Verdict::bad());
        }
        let values = uses.values.map_or(4 * MAX_VALUES, |bytes| bytes as usize);

        Self {
            name: name.to_owned(),
            raw,
            bindings: uses.bindings | 1,
            values: values
                .clamp(1, 4 * MAX_VALUES)
                .next_multiple_of(VALUES_STEP),
            pipelines: Pipelines::default(),
            skips_pixels: uses.skips_pixels,
            verdict,
        }
    }

    fn has_slot(&self, slot: usize) -> bool {
        (self.bindings >> (1 + 2 * slot)) & 1 == 1
    }
}

pub(super) struct Material {
    pub(super) shader: Rc<Shader>,
    pub(super) values: Vec<u8>,
    pub(super) has_depth: bool,
    pub(super) groups: Vec<Group>,
    slots: [Option<usize>; SLOTS],
    blend: u32,
}

impl Material {
    pub(super) fn new(shader: Rc<Shader>) -> Self {
        Self {
            shader,
            values: Vec::new(),
            has_depth: false,
            groups: Vec::new(),
            slots: [None; SLOTS],
            blend: 0,
        }
    }

    fn reads(&self, surface: usize) -> bool {
        let mut slots = self.slots.iter().enumerate();
        slots.any(|(slot, of)| *of == Some(surface) && self.shader.has_slot(slot))
    }
}

pub(super) struct Mesh {
    pub(super) buffers: Option<[Buffer; 2]>,
    pub(super) count: u32,
    layout: Vec<u8>,
    bytes: u64,
    verdict: Rc<Verdict>,
}

pub(super) struct Canvas {
    pub(super) now: Image,
    pub(super) depth: Option<Image>,
    pub(super) is_depth_new: bool,
    pub(super) is_changed: bool,
    before: Option<Image>,
    lent: Option<Lent>,
    verdict: Rc<Verdict>,
}

impl Canvas {
    fn new(now: Image, verdict: Rc<Verdict>) -> Self {
        Self {
            now,
            depth: None,
            is_depth_new: true,
            is_changed: true,
            before: None,
            lent: None,
            verdict,
        }
    }

    fn images(&self) -> impl Iterator<Item = &Image> {
        [Some(&self.now), self.before.as_ref(), self.depth.as_ref()]
            .into_iter()
            .flatten()
    }
}

struct Surface {
    size: [u32; 2],
    format: u32,
    is_dropped: bool,
    canvas: Option<Canvas>,
}

impl Surface {
    fn bytes(&self) -> u64 {
        let more = |image: fn(&Canvas) -> &Option<Image>, format| {
            let is_there = self.canvas.as_ref().is_some_and(|it| image(it).is_some());
            u64::from(is_there) * pixel_bytes(self.size, format)
        };

        pixel_bytes(self.size, self.format)
            + more(|canvas| &canvas.before, self.format)
            + more(|canvas| &canvas.depth, COLOR)
    }

    fn canvas(&mut self) -> Option<&mut Canvas> {
        self.canvas.as_mut().filter(|it| !it.verdict.is_bad())
    }
}

#[derive(Default)]
pub(crate) struct Gpu {
    source: Source,
    device: Option<Device>,
    shaders: Vec<Option<Rc<Shader>>>,
    materials: Vec<Option<Material>>,
    meshes: Vec<Option<Mesh>>,
    surfaces: Vec<Option<Surface>>,
    drawn_last: Option<u32>,
    easel: Option<Easel>,
    kept: Kept,
    mistakes: Mistakes,
}

impl Gpu {
    pub(crate) fn new(source: Source) -> Self {
        Self {
            source,
            ..Self::default()
        }
    }

    pub(crate) fn said(&self) -> Vec<String> {
        self.mistakes.take()
    }

    fn device(&mut self) -> Result<Option<&mut Device>, Refused> {
        if let Some(source) = self.source.take() {
            self.device = Some(Device::new(source, self.mistakes.clone())?);
        }

        Ok(self.device.as_mut())
    }

    pub(crate) fn pixels(&self, at: u32) -> usize {
        let surface = self.surfaces[at as usize].as_ref();

        surface.map_or(0, |surface| pixel_count(surface.size) as usize)
    }

    pub(crate) fn work(
        &mut self,
        at: u32,
        material: Option<u32>,
        mesh: Option<(u32, u32)>,
    ) -> usize {
        let is_on = self.drawn_last.replace(at) == Some(at);
        let surface = self.surfaces[at as usize].as_ref();
        let size = surface.map_or([0; 2], |surface| surface.size);
        let material = material.and_then(|of| self.materials[of as usize].as_ref());
        let is_read = material.is_some_and(|it| it.reads(at as usize));
        let is_filled = mesh.is_none() || !is_on || is_read;
        let corners = mesh.map_or(0, |(mesh, copies)| {
            let mesh = self.meshes[mesh as usize].as_ref();
            mesh.map_or(0, |mesh| u64::from(mesh.count)) * u64::from(copies)
        });
        let times = u64::from(is_filled) + u64::from(is_read);
        let work = corners.saturating_add(pixel_work(size, times));

        usize::try_from(work).unwrap_or(usize::MAX)
    }

    pub(crate) fn load_shader(&mut self, name: &str, code: &[u8]) -> Result<Option<u32>, Refused> {
        let (Ok(code), Some(device)) = (std::str::from_utf8(code), self.device()?) else {
            return Ok(None);
        };
        let shader = Shader::new(device, name, code);

        Ok(Some(put(&mut self.shaders, Rc::new(shader))))
    }

    pub(crate) fn new_material(&mut self, shader: u32) -> Result<u32, Refused> {
        let shader = self.shaders[shader as usize].clone().ok_or(GONE)?;

        Ok(put(&mut self.materials, Material::new(shader)))
    }

    fn material(&mut self, at: u32) -> Result<&mut Material, Refused> {
        self.materials[at as usize].as_mut().ok_or(GONE)
    }

    pub(crate) fn set_values(&mut self, at: u32, values: &[u8]) -> Result<(), Refused> {
        check_values(values)?;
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

    fn keep(&mut self, bytes: u64, scene: &Scene) -> Result<(), Refused> {
        if self.kept.add(bytes).is_ok() {
            return Ok(());
        }
        self.end_dropped(scene)?;

        self.kept.add(bytes)
    }

    pub(crate) fn new_mesh(
        &mut self,
        layout: &[u8],
        corners: &[u8],
        indices: &[u8],
        scene: &Scene,
    ) -> Result<u32, Refused> {
        check_mesh(layout, corners, indices)?;
        let bytes = (corners.len() + indices.len()) as u64;
        self.keep(bytes, scene)?;
        let (buffers, verdict) = match self.device()? {
            Some(device) => {
                let (buffers, verdict) = device.buffers(corners, indices)?;
                (Some(buffers), verdict)
            }
            None => Default::default(),
        };
        let mesh = Mesh {
            buffers,
            count: (indices.len() / 4) as u32,
            layout: layout.to_vec(),
            bytes,
            verdict,
        };

        Ok(put(&mut self.meshes, mesh))
    }

    pub(crate) fn new_surface(
        &mut self,
        size: [u32; 2],
        format: u32,
        scene: &Scene,
    ) -> Result<u32, Refused> {
        check_surface(size, format)?;
        self.keep(pixel_bytes(size, format), scene)?;
        let made = match self.device()? {
            Some(device) => Some(device.image(size, color_format(format))?),
            None => None,
        };
        let surface = Surface {
            size,
            format,
            is_dropped: false,
            canvas: made.map(|(now, verdict)| Canvas::new(now, verdict)),
        };

        Ok(put(&mut self.surfaces, surface))
    }

    pub(crate) fn set_pixels(&mut self, at: u32, pixels: &[u8]) -> Result<(), Refused> {
        let surface = self.surfaces[at as usize].as_mut().ok_or(GONE)?;
        let size = surface.size;
        check_pixels(pixels, size, surface.format)?;
        let (Some(device), Some(canvas)) = (&mut self.device, surface.canvas()) else {
            return Ok(());
        };
        canvas.is_changed = true;

        device.write(&canvas.now, size, pixels)
    }

    pub(crate) fn show(&mut self, at: u32, node: u32, scene: &mut Scene) -> Result<(), Refused> {
        let surface = self.surfaces[at as usize].as_mut().ok_or(GONE)?;
        if surface.format != COLOR {
            return Err(NOT_SHOWN);
        }
        let size = surface.size;
        let Some(canvas) = surface.canvas() else {
            return Ok(());
        };
        let lent = canvas
            .lent
            .get_or_insert_with(|| Lent::new(&canvas.now.texture));

        unsafe { scene.show_token(node, lent.token(), size) }
    }

    pub(crate) fn clear(&mut self, at: u32, rgba: u32) -> Result<(), Refused> {
        let surface = self.surfaces[at as usize].as_mut().ok_or(GONE)?;
        let (Some(device), Some(canvas)) = (&mut self.device, surface.canvas()) else {
            return Ok(());
        };
        let [r, g, b, a] = rgba.to_be_bytes().map(|part| f64::from(part) / 255.0);

        device.clear(at as usize, canvas, [r * a, g * a, b * a, a])
    }

    pub(crate) fn draw(
        &mut self,
        at: u32,
        material: u32,
        mesh: Option<(u32, u32)>,
        scene: &Scene,
    ) -> Result<(), Refused> {
        let to = at as usize;
        let of = self.materials[material as usize].as_ref().ok_or(GONE)?;
        let is_read = of.reads(to);
        let has_depth = of.has_depth && mesh.is_some();
        let surface = self.surfaces[to].as_ref().ok_or(GONE)?;
        let (size, format) = (surface.size, surface.format);
        if let Some(canvas) = &surface.canvas {
            let before = u64::from(is_read && canvas.before.is_none());
            let depth = u64::from(has_depth && canvas.depth.is_none());
            let more = before * pixel_bytes(size, format) + depth * pixel_bytes(size, COLOR);
            self.keep(more, scene)?;
        }

        let mesh = match mesh {
            Some((mesh, copies)) => {
                let mesh = self.meshes[mesh as usize].as_ref().ok_or(GONE)?;
                Some((mesh, copies))
            }
            None => None,
        };
        let material = self.materials[material as usize].as_mut().ok_or(GONE)?;
        let surface = self.surfaces[to].as_mut().ok_or(GONE)?;
        let (Some(device), Some(canvas)) = (&mut self.device, surface.canvas()) else {
            return Ok(());
        };
        let shader = material.shader.clone();
        if is_read && canvas.before.is_none() {
            let (image, verdict) = device.image(size, color_format(format))?;
            (canvas.before, canvas.verdict) = (Some(image), verdict);
        }
        if has_depth && canvas.depth.is_none() {
            let (image, verdict) = device.image(size, DEPTH)?;
            (canvas.depth, canvas.verdict) = (Some(image), verdict);
        }
        if shader.verdict.is_bad() || mesh.is_some_and(|(mesh, _)| mesh.verdict.is_bad()) {
            return Ok(());
        }
        let look = Look {
            format,
            blend: material.blend,
            has_depth,
            is_fill: mesh.is_none(),
        };
        let layout = mesh.map_or(&[][..], |(mesh, _)| &mesh.layout);
        let Some(pipeline) = device.pipeline(&shader, look, layout)? else {
            return Ok(());
        };
        if pipeline.is_open || !device.has_room(shader.values) {
            device.submit()?;
        }
        let is_all = look.is_fill && look.blend == 0 && !shader.skips_pixels;
        if let Some(before) = canvas.before.as_mut().filter(|_| is_read) {
            if is_all && !pipeline.is_open && canvas.lent.is_none() {
                device.end_pass();
                std::mem::swap(&mut canvas.now, before);
            } else {
                device.copy(&canvas.now, before, size)?;
            }
        }

        let images = std::array::from_fn(|slot| {
            let from = material.slots[slot].filter(|_| shader.has_slot(slot))?;
            let canvas = self.surfaces[from].as_ref()?.canvas.as_ref()?;
            if from == to {
                canvas.before.clone()
            } else {
                Some(canvas.now.clone())
            }
        });
        let surface = self.surfaces[to].as_mut().and_then(Surface::canvas);
        let Some(canvas) = surface else {
            return Ok(());
        };

        device.draw((to, canvas), (material, &images), mesh, &pipeline, is_all)
    }

    pub(crate) fn draw_node(
        &mut self,
        at: u32,
        paint: Tvg_Paint,
        scene: &Scene,
    ) -> Result<(), Refused> {
        let to = at as usize;
        let surface = self.surfaces[to].as_ref().ok_or(GONE)?;
        let (size, format) = (surface.size, surface.format);
        if self.easel.as_ref().is_none_or(|easel| easel.size() != size) {
            if let Some(easel) = self.easel.take() {
                self.kept.end(Easel::bytes(easel.size()));
            }
            self.keep(Easel::bytes(size), scene)?;
        }
        let surface = self.surfaces[to].as_mut().and_then(Surface::canvas);
        let (Some(device), Some(canvas)) = (&mut self.device, surface) else {
            self.kept.end(Easel::bytes(size));
            return Ok(());
        };
        device.submit()?;
        let easel = match &mut self.easel {
            Some(easel) => easel,
            none => none.insert(Easel::new(device, size)?),
        };
        easel.draw(paint)?;

        easel.put(device, to, canvas, format)
    }

    pub(crate) fn flush(&mut self, scene: &Scene) -> Result<bool, Refused> {
        let Some(device) = &mut self.device else {
            return Ok(false);
        };
        device.submit()?;
        self.drawn_last = None;
        let mut is_changed = false;
        for surface in self.surfaces.iter_mut().flatten() {
            if let Some(canvas) = &mut surface.canvas {
                is_changed |= std::mem::take(&mut canvas.is_changed);
                canvas.is_depth_new = true;
            }
        }
        self.end_dropped(scene)?;

        Ok(is_changed)
    }

    fn end_dropped(&mut self, scene: &Scene) -> Result<(), Refused> {
        for at in 0..self.surfaces.len() {
            let is_over = self.surfaces[at].as_ref().is_some_and(|surface| {
                let canvas = surface.canvas.as_ref();
                let lent = canvas.and_then(|canvas| canvas.lent.as_ref());
                surface.is_dropped && !lent.is_some_and(|lent| scene.shows(lent.token()))
            });
            let mut slots = self.materials.iter().flatten().flat_map(|it| &it.slots);
            if !is_over || slots.any(|slot| *slot == Some(at)) {
                continue;
            }
            let Some(surface) = self.surfaces[at].take() else {
                continue;
            };
            self.kept.end(surface.bytes());
            let (Some(device), Some(canvas)) = (&mut self.device, surface.canvas) else {
                continue;
            };
            device.submit()?;
            for image in canvas.images() {
                for material in self.materials.iter_mut().flatten() {
                    material.groups.retain(|group| !group.has(image));
                }
                image.texture.destroy();
            }
        }

        Ok(())
    }

    #[cfg(all(test, target_os = "macos"))]
    pub(super) fn texture(&self, at: u32) -> &super::sys::Texture {
        let surface = self.surfaces[at as usize].as_ref();
        let canvas = surface.and_then(|surface| surface.canvas.as_ref());

        &canvas.expect("it is there").now.texture
    }

    pub(crate) fn drop_shader(&mut self, at: u32) {
        self.shaders[at as usize] = None;
    }

    pub(crate) fn drop_material(&mut self, at: u32) {
        self.materials[at as usize] = None;
    }

    pub(crate) fn drop_mesh(&mut self, at: u32) {
        if let Some(mesh) = self.meshes[at as usize].take() {
            self.kept.end(mesh.bytes);
        }
    }

    pub(crate) fn drop_surface(&mut self, at: u32) {
        if let Some(surface) = &mut self.surfaces[at as usize] {
            surface.is_dropped = true;
        }
    }
}
