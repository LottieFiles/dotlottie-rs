//! Pictures: files that came with the script, or pixels it made.
//!
//! The node of one is a scene with the picture alone in it. ThorVG's cannot be given
//! another file once it was drawn, and one without any is not to be composed. So it is
//! the picture that is another, and the node stays.

use std::ffi::CStr;
use std::ptr;
use std::rc::Rc;

use super::probe::{Extent, NOWHERE};
use super::{done, matrix, set_transform, sizes, tvg};
use super::{Kind, Refused, Scene, MAX_SIZE, NO_SUCH};

/// What a pixel takes to be decoded, as steps.
const PIXEL_WORK: usize = 4;
/// What a name is looked for with.
const LOOK_WORK: usize = 1 << 12;
/// How many files a script may ask for that are there, or not.
const MAX_FILES: usize = 1 << 12;
const NOT_SET: Refused = "a picture not set";
const NO_MEMORY: Refused = "no memory for a picture";

/// A picture that came with the script. It is decoded once, and stays so.
pub(super) struct File {
    name: Box<str>,
    /// ThorVG's of it, that every node that shows it has a copy of. Null if there is no
    /// such file, or none that can be read.
    paint: tvg::Tvg_Paint,
    size: [f32; 2],
    /// ThorVG reads it here, and knows by where it is that it has it already.
    _bytes: Vec<u8>,
}

impl File {
    /// # Safety
    /// ThorVG is initialized, and this is not used again.
    pub(super) unsafe fn end(&self) {
        if !self.paint.is_null() {
            // SAFETY: the reference is that of `Scene::file`.
            unsafe { tvg::tvg_paint_unref(self.paint, true) };
        }
    }
}

/// What a file is, by how it starts, as ThorVG names it. An animation is no picture.
fn type_of(bytes: &[u8]) -> Option<&'static CStr> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(c"png"),
        [0xFF, 0xD8, 0xFF, ..] => Some(c"jpg"),
        [b'G', b'I', b'F', b'8', ..] => Some(c"gif"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(c"webp"),
        _ => None,
    }
}

/// Whether what came with the script is of a size to draw.
pub(super) fn is_size(size: [f32; 2]) -> bool {
    size.iter().all(|side| (0.01..=MAX_SIZE).contains(side))
}

/// The picture of a node.
pub(super) struct Picture {
    /// ThorVG's, which is in the scene of the node. Null for none.
    pub(super) paint: tvg::Tvg_Paint,
    /// Which of [`Scene::files`] it is of, if it is of one.
    file: Option<usize>,
    natural: [f32; 2],
    /// What it is stretched to.
    size: Option<[f32; 2]>,
    filter: u32,
    /// What it shows of the GPU, if that is a texture.
    texture: *mut std::ffi::c_void,
    /// Those of a picture the script made, where ThorVG reads them. It writes there
    /// too, to have them as it draws them.
    pixels: Option<Rc<Vec<u32>>>,
}

impl Picture {
    pub(super) const START: Self = Self {
        paint: ptr::null_mut(),
        file: None,
        natural: [0.0; 2],
        size: None,
        filter: 0,
        texture: ptr::null_mut(),
        pixels: None,
    };

    /// What it is in.
    pub(super) fn extent(&self) -> Extent {
        if self.paint.is_null() {
            return NOWHERE;
        }
        let [wide, high] = self.size.unwrap_or(self.natural);
        [0.0, 0.0, wide, high]
    }

    /// Sets how large it is drawn. ThorVG's own setter leaves some of the room free.
    ///
    /// # Safety
    /// `paint` is null or alive.
    unsafe fn stretch(&self) {
        if !self.paint.is_null() {
            let [wide, high] = self.size.unwrap_or(self.natural);
            let by = [wide / self.natural[0], high / self.natural[1]];
            // SAFETY: the caller's.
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
        // SAFETY: it takes nothing.
        let node = self.settle(id, unsafe { tvg::tvg_scene_new() })?;
        node.kind = Kind::Picture(index);
        node.flags = super::HELD;

        Ok(())
    }

    /// Has the scene of a node show `paint` alone, in place of `before`, as the node is
    /// to be seen. Either may be null.
    ///
    /// # Safety
    /// Both are alive if they are not null. `before` is in the scene, `paint` is in none.
    pub(super) unsafe fn show(
        &mut self,
        slot: usize,
        before: tvg::Tvg_Paint,
        paint: tvg::Tvg_Paint,
    ) -> Result<(), Refused> {
        let node = &self.nodes[slot];
        // SAFETY: the caller's.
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

    /// Has a picture be another of ThorVG's, in place of what it was.
    ///
    /// # Safety
    /// `paint` is alive, and in no scene.
    unsafe fn set_picture(
        &mut self,
        slot: usize,
        index: u16,
        paint: tvg::Tvg_Paint,
        natural: [f32; 2],
    ) -> Result<(), Refused> {
        let picture = &mut self.pictures[index];
        let before = std::mem::replace(&mut picture.paint, paint);
        (picture.natural, picture.texture) = (natural, ptr::null_mut());
        // SAFETY: the caller's, and the one before is the scene's.
        unsafe {
            done(
                tvg::tvg_picture_set_filter(paint, picture.filter as _),
                NOT_SET,
            )?;
            picture.stretch();
            self.show(slot, before, paint)
        }
    }

    /// Where the file of a name is among [`Scene::files`], read or not.
    fn file(&mut self, name: &str) -> Result<usize, Refused> {
        if let Some(index) = self.files.iter().position(|file| &*file.name == name) {
            return Ok(index);
        }
        if self.files.len() == MAX_FILES {
            return Err("more files than a script may have");
        }
        self.spend(LOOK_WORK)?;
        let mut file = File {
            name: name.into(),
            paint: ptr::null_mut(),
            size: [0.0; 2],
            _bytes: self.assets.get(name).unwrap_or_default(),
        };
        if let Some(of_type) = type_of(&file._bytes) {
            self.spend(file._bytes.len())?;
            let len = file._bytes.len() as u32;
            let [mut w, mut h] = [0.0; 2];
            // SAFETY: the picture is new, and the bytes stay where they are for as long
            // as it does, as many as is said.
            unsafe {
                let paint = tvg::tvg_picture_new();
                if paint.is_null() {
                    return Err(NO_MEMORY);
                }
                tvg::tvg_paint_ref(paint);
                let bytes = file._bytes.as_ptr().cast();
                let of_type = of_type.as_ptr();
                let read =
                    tvg::tvg_picture_load_data(paint, bytes, len, of_type, ptr::null(), false);
                tvg::tvg_picture_get_size(paint, &mut w, &mut h);
                if done(read, NOT_SET).is_ok() && is_size([w, h]) {
                    (file.paint, file.size) = (paint, [w, h]);
                } else {
                    tvg::tvg_paint_unref(paint, true);
                }
            }
        }
        // It is among them whatever it takes, so as to be ended with them.
        self.files.push(file);
        let [w, h] = self.files[self.files.len() - 1].size;
        self.spend(PIXEL_WORK.saturating_mul((w * h) as usize))?;

        Ok(self.files.len() - 1)
    }

    /// The text of a shader that came with the script.
    pub(crate) fn shader(&self, name: &str) -> Option<Vec<u8>> {
        self.assets.get(&format!("x/{name}"))
    }

    /// What it takes to read an image once more, as steps, if there is one of that name.
    pub(super) fn image_work(&mut self, name: &str) -> Result<Option<usize>, Refused> {
        let index = self.file(name)?;
        let File {
            paint,
            size: [w, h],
            ..
        } = self.files[index];

        Ok((!paint.is_null()).then(|| PIXEL_WORK.saturating_mul((w * h) as usize)))
    }

    /// Has a picture be that of a file. If there is none it stays as it is, and the
    /// answer is so.
    pub(crate) fn load_picture(&mut self, id: u32, name: &[u8]) -> Result<bool, Refused> {
        let (slot, index) = self.picture(id)?;
        let name = std::str::from_utf8(name).map_err(|_| "a name that is not UTF-8")?;
        let file = self.file(name)?;
        let (from, size) = (self.files[file].paint, self.files[file].size);
        if from.is_null() {
            return Ok(false);
        }
        if self.pictures[index].file == Some(file) {
            return Ok(true);
        }
        // SAFETY: it is a picture, and alive.
        let paint = unsafe { tvg::tvg_paint_duplicate(from) };
        if paint.is_null() {
            return Err(NO_MEMORY);
        }
        // SAFETY: it was just made.
        unsafe { self.set_picture(slot, index, paint, size)? };
        let picture = &mut self.pictures[index];
        (picture.file, picture.pixels) = (Some(file), None);

        Ok(true)
    }

    /// Has a picture be of pixels, each four bytes: red, green, blue, and how opaque,
    /// by which the others are not multiplied.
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
        words: impl Iterator<Item = u32>,
        colors: tvg::Tvg_Colorspace,
    ) -> Result<(), Refused> {
        let (slot, index) = self.picture(id)?;
        let picture = &mut self.pictures[index];
        let before = std::mem::replace(&mut picture.paint, ptr::null_mut());
        picture.file = None;
        // ThorVG knows pixels by where they are. It lets go of those that were there
        // with the picture that had them, and only then may they be others. If a copy of
        // the node has them too they stay, and there is room made for these.
        // SAFETY: it is in the scene of the node, or null.
        unsafe { self.show(slot, before, ptr::null_mut())? };
        let picture = &mut self.pictures[index];
        let mut shared = picture.pixels.take().unwrap_or_default();
        if Rc::get_mut(&mut shared).is_none() {
            shared = Rc::default();
        }
        let pixels = Rc::get_mut(&mut shared).ok_or(NO_MEMORY)?;
        pixels.clear();
        pixels.extend(words);
        let start = pixels.as_ptr();
        picture.pixels = Some(shared);
        // SAFETY: the picture is new. The pixels are as many as is said, and stay where
        // they are until it is gone.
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

    /// Has a picture show a texture that is on the GPU, and what is drawn on it later.
    ///
    /// # Safety
    /// It is a texture of the device that ThorVG draws with, and ends after the scene.
    #[cfg(feature = "script-gpu")]
    pub(crate) unsafe fn show_texture(
        &mut self,
        id: u32,
        texture: *mut std::ffi::c_void,
        [w, h]: [u32; 2],
    ) -> Result<(), Refused> {
        let (slot, index) = self.picture(id)?;
        let picture = &mut self.pictures[index];
        (picture.file, picture.pixels) = (None, None);
        // SAFETY: the picture is new, and the rest is the caller's.
        unsafe {
            let paint = tvg::tvg_picture_new();
            if paint.is_null() {
                return Err(NO_MEMORY);
            }
            if let Err(why) = done(tvg::tvg_picture_load_texture(paint, texture, w, h), NOT_SET) {
                tvg::tvg_paint_unref(paint, true);
                return Err(why);
            }
            self.set_picture(slot, index, paint, [w as f32, h as f32])?;
        }
        self.pictures[index].texture = texture;

        Ok(())
    }

    /// Whether any picture shows that texture.
    #[cfg(feature = "script-gpu")]
    pub(crate) fn shows(&self, texture: *mut std::ffi::c_void) -> bool {
        self.pictures.iter().any(|it| it.texture == texture)
    }

    pub(crate) fn check_picture(&self, id: u32) -> Result<(), Refused> {
        self.picture(id).map(drop)
    }

    pub(crate) fn set_size(&mut self, id: u32, size: [f32; 2]) -> Result<(), Refused> {
        let size = sizes(size)?.map(|side| side.max(0.0));
        let (_, index) = self.picture(id)?;
        let picture = &mut self.pictures[index];
        if picture.size != Some(size) {
            picture.size = Some(size);
            // SAFETY: it is alive.
            unsafe { picture.stretch() };
            self.is_changed = true;
        }

        Ok(())
    }

    /// How large the picture is of itself, if there is one.
    pub(crate) fn natural_size(&self, id: u32) -> Result<Option<[f32; 2]>, Refused> {
        let (_, index) = self.picture(id)?;
        let picture = &self.pictures[index];
        Ok((!picture.paint.is_null()).then_some(picture.natural))
    }

    pub(crate) fn set_filter(&mut self, id: u32, filter: u32) -> Result<(), Refused> {
        const {
            assert!(tvg::Tvg_Filter_Method_TVG_FILTER_METHOD_BILINEAR == 0);
            assert!(tvg::Tvg_Filter_Method_TVG_FILTER_METHOD_NEAREST == 1);
        }

        if filter > 1 {
            return Err(NO_SUCH);
        }
        let (_, index) = self.picture(id)?;
        let picture = &mut self.pictures[index];
        if picture.filter != filter {
            picture.filter = filter;
            self.is_changed = true;
            if !picture.paint.is_null() {
                // SAFETY: it is a picture, and alive.
                let set = unsafe { tvg::tvg_picture_set_filter(picture.paint, filter as _) };
                return done(set, NOT_SET);
            }
        }

        Ok(())
    }

    /// The picture of a copy of a node: the same one, until either is given another.
    pub(super) fn copy_picture(&mut self, slot: usize, index: u16) -> Result<u16, Refused> {
        let from = &self.pictures[index];
        let picture = Picture {
            paint: ptr::null_mut(),
            pixels: from.pixels.clone(),
            ..*from
        };
        let (paint, natural, texture) = (from.paint, from.natural, from.texture);
        let copy = self
            .pictures
            .put(picture, "more pictures than a script may have")?;
        if !paint.is_null() {
            // SAFETY: it is a picture, and alive.
            let paint = unsafe { tvg::tvg_paint_duplicate(paint) };
            if paint.is_null() {
                return Err(NO_MEMORY);
            }
            // SAFETY: it was just made.
            unsafe { self.set_picture(slot, copy, paint, natural)? };
            self.pictures[copy].texture = texture;
        }

        Ok(copy)
    }
}
