use std::ptr;
use std::rc::Rc;

use super::image::{header_of, Header};
use super::probe::{Extent, NOWHERE};
use super::{done, matrix, set_transform, sizes, tvg};
use super::{Kind, Refused, Scene, MAX_SIZE};

const PIXEL_WORK: usize = 4;
const LOOK_WORK: usize = 1 << 12;
const MAX_FILES: usize = 1 << 12;
const NOT_SET: Refused = "a picture not set";
const NO_MEMORY: Refused = "no memory for a picture";

pub(super) struct File {
    name: Box<str>,
    header: Option<Header>,
    paint: tvg::Tvg_Paint,
    contents: Vec<u8>,
}

impl File {
    pub(super) unsafe fn end(&mut self) {
        let paint = std::mem::replace(&mut self.paint, ptr::null_mut());
        if !paint.is_null() {
            unsafe { tvg::tvg_paint_unref(paint, true) };
        }
    }

    pub(super) fn bytes(&self) -> usize {
        let header = self.header.filter(|_| !self.paint.is_null());
        let decoded = header.map_or(0, |header| header.bytes());

        decoded.saturating_add(self.contents.len())
    }
}

pub(super) fn is_size(size: [f32; 2]) -> bool {
    size.iter().all(|side| (0.01..=MAX_SIZE).contains(side))
}

pub(super) struct Picture {
    pub(super) paint: tvg::Tvg_Paint,
    pub(super) file: Option<usize>,
    natural: [f32; 2],
    size: Option<[f32; 2]>,
    pixels: Option<Rc<Vec<u32>>>,
    #[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
    token: *const u32,
}

impl Picture {
    pub(super) const START: Self = Self {
        paint: ptr::null_mut(),
        file: None,
        natural: [0.0; 2],
        size: None,
        pixels: None,
        #[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
        token: ptr::null(),
    };

    pub(super) fn bytes(&self) -> usize {
        let pixels = self.pixels.as_ref();
        pixels.map_or(0, |of| 4 * of.len() / Rc::strong_count(of))
    }

    pub(super) fn extent(&self) -> Extent {
        if self.paint.is_null() {
            return NOWHERE;
        }
        let [wide, high] = self.size.unwrap_or(self.natural);
        [0.0, 0.0, wide, high]
    }

    fn forget(&mut self) {
        (self.file, self.pixels) = (None, None);
        #[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
        {
            self.token = ptr::null();
        }
    }

    unsafe fn stretch(&self) {
        if !self.paint.is_null() {
            let [wide, high] = self.size.unwrap_or(self.natural);
            let by = [wide / self.natural[0], high / self.natural[1]];
            unsafe { set_transform(self.paint, matrix([by[0], 0.0, 0.0, by[1]], [0.0; 2])) };
        }
    }
}

impl Scene {
    fn picture(&self, id: u32) -> Result<(usize, u16), Refused> {
        let slot = self.slot(id)?;
        match self.nodes[slot].kind {
            Kind::Picture(index) => Ok((slot, index)),
            _ => Err("a node that is not a picture"),
        }
    }

    pub(crate) fn create_picture(&mut self, id: u32) -> Result<(), Refused> {
        self.vacant(id)?;
        let many = "more pictures than a script may have";
        let index = self.pictures.put(Picture::START, many)?;
        let node = self.settle(id, unsafe { tvg::tvg_scene_new() })?;
        node.kind = Kind::Picture(index);
        node.flags = super::HELD;

        Ok(())
    }

    pub(super) unsafe fn show(
        &mut self,
        slot: usize,
        before: tvg::Tvg_Paint,
        paint: tvg::Tvg_Paint,
    ) -> Result<(), Refused> {
        let node = &self.nodes[slot];
        unsafe {
            if !before.is_null() {
                done(tvg::tvg_scene_remove(node.paint, before), NOT_SET)?;
            }
            if !paint.is_null() {
                tvg::tvg_paint_set_opacity(paint, node.opacity);
                tvg::tvg_paint_set_blend_method(paint, node.blend as _);
                done(tvg::tvg_scene_add(node.paint, paint), NOT_SET)?;
            }
        }
        self.move_anew(slot);

        Ok(())
    }

    unsafe fn set_picture(
        &mut self,
        slot: usize,
        index: u16,
        paint: tvg::Tvg_Paint,
        natural: [f32; 2],
    ) -> Result<(), Refused> {
        let picture = &mut self.pictures[index];
        let before = std::mem::replace(&mut picture.paint, paint);
        picture.natural = natural;
        unsafe {
            picture.stretch();
            self.show(slot, before, paint)
        }
    }

    fn file(&mut self, name: &str) -> Result<usize, Refused> {
        if let Some(index) = self.files.iter().position(|file| &*file.name == name) {
            return Ok(index);
        }
        if self.files.len() == MAX_FILES {
            return Err("more files than a script may have");
        }
        self.spend(LOOK_WORK)?;
        let mut contents = self.assets.get(name).unwrap_or_default();
        let header = header_of(&contents);
        let header = header.filter(|header| is_size(header.natural()));
        if header.is_none() {
            contents = Vec::new();
        }
        self.spend(contents.len())?;
        self.hold(contents.len())?;
        self.files.push(File {
            name: name.into(),
            header,
            paint: ptr::null_mut(),
            contents,
        });

        Ok(self.files.len() - 1)
    }

    fn decode(&mut self, index: usize) -> Result<Option<(tvg::Tvg_Paint, [f32; 2])>, Refused> {
        let file = &self.files[index];
        let Some(header) = file.header else {
            return Ok(None);
        };
        if !file.paint.is_null() {
            return Ok(Some((file.paint, header.natural())));
        }
        self.hold(header.bytes())?;
        self.spend(PIXEL_WORK.saturating_mul(header.bytes() / 4))?;
        let file = &mut self.files[index];
        let (bytes, len) = (file.contents.as_ptr().cast(), file.contents.len() as u32);
        let of_type = header.of_type.as_ptr();
        let [mut w, mut h] = [0.0; 2];
        let is_read = unsafe {
            file.paint = tvg::tvg_picture_new();
            if file.paint.is_null() {
                return Err(NO_MEMORY);
            }
            tvg::tvg_paint_ref(file.paint);
            let read =
                tvg::tvg_picture_load_data(file.paint, bytes, len, of_type, ptr::null(), false);
            tvg::tvg_picture_get_size(file.paint, &mut w, &mut h);
            done(read, NOT_SET).is_ok()
        };
        if !is_read || [w, h] != header.natural() {
            unsafe { file.end() };
            (file.header, file.contents) = (None, Vec::new());
            return Ok(None);
        }

        Ok(Some((file.paint, [w, h])))
    }

    pub(super) fn image_costs(&mut self, name: &str) -> Result<Option<[usize; 2]>, Refused> {
        let index = self.file(name)?;
        let file = &self.files[index];

        Ok(file.header.map(|header| {
            let work = PIXEL_WORK.saturating_mul(header.bytes() / 4);
            [work, header.bytes().saturating_add(file.contents.len())]
        }))
    }

    pub(crate) fn load_picture(&mut self, id: u32, name: &[u8]) -> Result<bool, Refused> {
        let (slot, index) = self.picture(id)?;
        let name = std::str::from_utf8(name).map_err(|_| "a name that is not UTF-8")?;
        let file = self.file(name)?;
        if self.pictures[index].file == Some(file) {
            return Ok(true);
        }
        let Some((from, size)) = self.decode(file)? else {
            return Ok(false);
        };
        let paint = unsafe { tvg::tvg_paint_duplicate(from) };
        if paint.is_null() {
            return Err(NO_MEMORY);
        }
        unsafe { self.set_picture(slot, index, paint, size)? };
        self.pictures[index].forget();
        self.pictures[index].file = Some(file);

        Ok(true)
    }

    pub(crate) fn set_pixels(
        &mut self,
        id: u32,
        [w, h]: [u32; 2],
        bytes: &[u8],
    ) -> Result<(), Refused> {
        self.picture(id)?;
        let count = u64::from(w) * u64::from(h);
        if count == 0 || count * 4 != bytes.len() as u64 {
            return Err("more or fewer pixels than a picture of that size has");
        }
        self.spend(count as usize)?;
        let words = bytes.as_chunks().0.iter();
        self.set_words(
            id,
            [w, h],
            words.map(|pixel| u32::from_le_bytes(*pixel)),
            tvg::Tvg_Colorspace_TVG_COLORSPACE_ABGR8888S,
        )
    }

    fn set_words(
        &mut self,
        id: u32,
        [w, h]: [u32; 2],
        words: impl ExactSizeIterator<Item = u32>,
        colors: tvg::Tvg_Colorspace,
    ) -> Result<(), Refused> {
        let (slot, index) = self.picture(id)?;
        let picture = &mut self.pictures[index];
        let before = std::mem::replace(&mut picture.paint, ptr::null_mut());
        let mut shared = picture.pixels.take().unwrap_or_default();
        picture.forget();
        unsafe { self.show(slot, before, ptr::null_mut())? };
        let is_as_large = shared.capacity() == words.len();
        if Rc::get_mut(&mut shared).is_none() || !is_as_large {
            drop(shared);
            self.hold(4 * words.len())?;
            shared = Rc::new(Vec::with_capacity(words.len()));
        }
        let pixels = Rc::get_mut(&mut shared).ok_or(NO_MEMORY)?;
        pixels.clear();
        pixels.extend(words);
        let start = pixels.as_ptr();
        self.pictures[index].pixels = Some(shared);

        unsafe { self.set_borrowed(slot, index, start, [w, h], colors) }
    }

    unsafe fn set_borrowed(
        &mut self,
        slot: usize,
        index: u16,
        start: *const u32,
        [w, h]: [u32; 2],
        colors: tvg::Tvg_Colorspace,
    ) -> Result<(), Refused> {
        unsafe {
            let paint = tvg::tvg_picture_new();
            if paint.is_null() {
                return Err(NO_MEMORY);
            }
            let set = tvg::tvg_picture_load_pixels(paint, start, w, w, h, colors, true);
            if let Err(why) = done(set, NOT_SET) {
                tvg::tvg_paint_unref(paint, true);
                return Err(why);
            }
            self.set_picture(slot, index, paint, [w as f32, h as f32])
        }
    }

    pub(crate) fn shader(&self, name: &str) -> Option<Vec<u8>> {
        self.assets.get(&format!("x/{name}"))
    }

    pub(crate) fn check_picture(&self, id: u32) -> Result<(), Refused> {
        self.picture(id).map(drop)
    }

    #[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
    pub(crate) unsafe fn show_token(
        &mut self,
        id: u32,
        token: *const u32,
        size: [u32; 2],
    ) -> Result<(), Refused> {
        let (slot, index) = self.picture(id)?;
        if self.pictures[index].token == token {
            return Ok(());
        }
        let colors = tvg::Tvg_Colorspace_TVG_COLORSPACE_ABGR8888;
        unsafe { self.set_borrowed(slot, index, token, size, colors)? };
        self.pictures[index].forget();
        self.pictures[index].token = token;

        Ok(())
    }

    #[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
    pub(crate) fn shows(&self, token: *const u32) -> bool {
        self.pictures.iter().any(|picture| picture.token == token)
    }

    pub(crate) fn set_size(&mut self, id: u32, size: [f32; 2]) -> Result<(), Refused> {
        let size = sizes(size)?.map(|side| side.max(0.0));
        let (_, index) = self.picture(id)?;
        let picture = &mut self.pictures[index];
        if picture.size != Some(size) {
            picture.size = Some(size);
            unsafe { picture.stretch() };
            self.is_changed = true;
        }

        Ok(())
    }

    pub(crate) fn natural_size(&self, id: u32) -> Result<Option<[f32; 2]>, Refused> {
        let (_, index) = self.picture(id)?;
        let picture = &self.pictures[index];
        Ok((!picture.paint.is_null()).then_some(picture.natural))
    }

    pub(super) fn copy_picture(&mut self, slot: usize, index: u16) -> Result<u16, Refused> {
        let from = &self.pictures[index];
        let picture = Picture {
            paint: ptr::null_mut(),
            pixels: from.pixels.clone(),
            ..*from
        };
        let (paint, natural) = (from.paint, from.natural);
        let copy = self
            .pictures
            .put(picture, "more pictures than a script may have")?;
        if !paint.is_null() {
            let paint = unsafe { tvg::tvg_paint_duplicate(paint) };
            if paint.is_null() {
                return Err(NO_MEMORY);
            }
            unsafe { self.set_picture(slot, copy, paint, natural)? };
        }

        Ok(copy)
    }
}
