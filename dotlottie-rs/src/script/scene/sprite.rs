use std::ptr;

use super::image::{from_data_url, header_of, Header};
use super::picture::is_size;
use super::probe::{Extent, NOWHERE};
use super::slots::{name_of, Filled, Open};
use super::{done, finite, tvg};
use super::{Kind, Refused, Scene, HIDDEN, NONE};
use crate::assets::Assets;
use crate::json::Value;
use crate::renderer::AssetHook;

const BYTE_WORK: usize = 16;
const LOOK_WORK: usize = 1 << 12;
const MAX_LOTTIES: usize = 1 << 12;
const NOT_READ: Refused = "an animation that could not be read again";
const TOO_MANY_SPRITES: Refused = "more animations than a script may have";

pub(super) struct Lottie {
    id: Box<str>,
    pub(super) data: Vec<u8>,
    pub(super) images: usize,
    pub(super) open: Option<Open>,
}

#[derive(Clone)]
pub(super) struct Sprite {
    animation: tvg::Tvg_Animation,
    pub(super) paint: tvg::Tvg_Paint,
    slot: u32,
    pub(super) lottie: u16,
    pub(super) filled: Option<Box<Filled>>,
    is_playing: bool,
    is_looping: bool,
    is_complete: bool,
    frame: f32,
    shown: f32,
    rate: f32,
    speed: f32,
    begin: f32,
    end: f32,
    pub(super) info: Info,
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Info {
    pub(crate) frames: f32,
    pub(crate) seconds: f32,
    pub(crate) size: [f32; 2],
}

fn may_have_images(data: &[u8]) -> bool {
    let mut parts = data.windows(3).enumerate();
    parts.any(|(at, part)| {
        let mut rest = data[at..][part.len()..].iter();
        part == b"\"p\""
            && rest.find(|byte| !byte.is_ascii_whitespace()) == Some(&b':')
            && rest.find(|byte| !byte.is_ascii_whitespace()) == Some(&b'"')
    })
}

fn bytes_of_images(data: &[u8], assets: &Assets) -> usize {
    let json = std::str::from_utf8(data).ok();
    let json = json.and_then(|json| Value::parse(json).ok());
    let listed = json.as_ref().and_then(|json| json.get("assets"));
    let listed = listed.and_then(Value::as_array).unwrap_or_default();
    let images = listed.iter().filter_map(|asset| {
        let name = asset.str_field("p")?;
        let is_sized = ["w", "h"].map(|side| asset.f32_field(side).unwrap_or_default());
        let bytes = if name.starts_with("data:image/") {
            from_data_url(name)?
        } else if is_sized == [0.0; 2] {
            return None;
        } else if name.starts_with("http://") || name.starts_with("https://") {
            assets.get(name)?
        } else {
            let folder = asset.str_field("u").unwrap_or_default();
            assets.get(&format!("./{folder}{name}"))?
        };
        let decoded = header_of(&bytes).as_ref().map_or(0, Header::bytes);

        Some(decoded.saturating_add(bytes.len()))
    });

    images.fold(0, usize::saturating_add)
}

impl Sprite {
    const fn new(slot: u32) -> Self {
        Self {
            animation: ptr::null_mut(),
            paint: ptr::null_mut(),
            slot,
            lottie: 0,
            filled: None,
            is_playing: false,
            is_looping: false,
            is_complete: false,
            frame: 0.0,
            shown: 0.0,
            rate: 0.0,
            speed: 1.0,
            begin: 0.0,
            end: 0.0,
            info: Info {
                frames: 0.0,
                seconds: 0.0,
                size: [0.0; 2],
            },
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.animation.is_null()
    }

    pub(super) fn extent(&self) -> Extent {
        if self.paint.is_null() {
            return NOWHERE;
        }
        [0.0, 0.0, self.info.size[0], self.info.size[1]]
    }

    fn go_on(&mut self, delta: f32) {
        let to = self.frame + self.rate * self.speed * delta;
        if to.is_nan() {
            return;
        }
        let len = self.end - self.begin;
        let is_over = if self.speed < 0.0 {
            to <= self.begin
        } else {
            to >= self.end
        };
        if !is_over {
            self.frame = to;
        } else if self.is_looping {
            let past = (to - self.begin).rem_euclid(len);
            self.frame = self.begin + if past.is_finite() { past } else { 0.0 };
        } else {
            self.frame = to.clamp(self.begin, self.end);
            (self.is_playing, self.is_complete) = (false, true);
        }
    }

    pub(super) unsafe fn end(&mut self) {
        if !self.animation.is_null() {
            unsafe { tvg::tvg_animation_del(self.animation) };
            (self.animation, self.paint) = (ptr::null_mut(), ptr::null_mut());
        }
        self.is_playing = false;
    }
}

impl Scene {
    pub(super) fn sprite(&mut self, id: u32) -> Result<&mut Sprite, Refused> {
        let slot = self.slot(id)?;
        match self.nodes[slot].kind {
            Kind::Animation(index) => Ok(&mut self.sprites[index]),
            _ => Err("a node that is not an animation"),
        }
    }

    pub(crate) fn create_animation(&mut self, id: u32) -> Result<(), Refused> {
        self.vacant(id)?;
        let sprite = Sprite::new(id & super::SLOT_MASK);
        let index = self.sprites.put(sprite, TOO_MANY_SPRITES)?;
        let node = self.settle(id, unsafe { tvg::tvg_scene_new() })?;
        node.kind = Kind::Animation(index);
        node.flags = super::HELD;

        Ok(())
    }

    fn lottie(&mut self, id: &str) -> Result<u16, Refused> {
        if let Some(index) = self.lotties.iter().position(|lottie| &*lottie.id == id) {
            return Ok(index as u16);
        }
        if self.lotties.len() == MAX_LOTTIES {
            return Err("more animations than a script may ask for");
        }
        self.spend(LOOK_WORK)?;
        let data = self.assets.animation(id).unwrap_or_default();
        self.hold(data.len())?;
        let images = if may_have_images(&data) {
            self.spend(BYTE_WORK * data.len())?;
            bytes_of_images(&data, &self.assets)
        } else {
            0
        };
        self.lotties.push(Lottie {
            id: id.into(),
            data,
            images,
            open: None,
        });

        Ok((self.lotties.len() - 1) as u16)
    }

    fn read(&mut self, lottie: u16) -> Result<Option<(tvg::Tvg_Animation, Info)>, Refused> {
        let of = &self.lotties[usize::from(lottie)];
        let (work, bytes) = (BYTE_WORK * of.data.len(), of.bytes());
        if of.data.is_empty() {
            return Ok(None);
        }
        self.spend(work)?;
        self.hold(bytes)?;
        let data = &self.lotties[usize::from(lottie)].data;
        if self.hook.is_none() {
            let resolver = self.assets.clone().resolver();
            self.hook = resolver.map(|mut resolver| {
                AssetHook::new(Box::new(move |asked: &str| resolver(name_of(asked))))
            });
        }
        let animation = unsafe { tvg::tvg_animation_new() };
        if animation.is_null() {
            return Err("no memory for an animation");
        }
        let mut info = Info::default();
        let read = unsafe {
            let picture = tvg::tvg_animation_get_picture(animation);
            if let Some(hook) = &self.hook {
                let _ = hook.set_on(picture);
            }
            let (bytes, len) = (data.as_ptr().cast(), data.len() as u32);
            let of_type = c"lottie+json".as_ptr();
            let read = tvg::tvg_picture_load_data(picture, bytes, len, of_type, ptr::null(), true);
            tvg::tvg_animation_get_total_frame(animation, &mut info.frames);
            tvg::tvg_animation_get_duration(animation, &mut info.seconds);
            tvg::tvg_picture_get_size(picture, &mut info.size[0], &mut info.size[1]);
            done(read, NOT_READ).is_ok()
        };
        let lasts = [info.frames, info.seconds].map(|of| of.is_finite() && of > 0.0);
        if !read || lasts != [true; 2] || !is_size(info.size) {
            unsafe { tvg::tvg_animation_del(animation) };
            return Ok(None);
        }

        Ok(Some((animation, info)))
    }

    pub(crate) fn load_animation(&mut self, id: u32, name: &[u8]) -> Result<Option<Info>, Refused> {
        self.sprite(id)?;
        let name = std::str::from_utf8(name).map_err(|_| "a name that is not UTF-8")?;
        let lottie = self.lottie(name)?;
        let Some((animation, info)) = self.read(lottie)? else {
            return Ok(None);
        };
        let sprite = self.sprite(id)?;
        let sprite_of = Sprite {
            animation,
            paint: unsafe { tvg::tvg_animation_get_picture(animation) },
            lottie,
            rate: info.frames / info.seconds,
            end: info.frames,
            info,
            is_looping: sprite.is_looping,
            speed: sprite.speed,
            ..Sprite::new(sprite.slot)
        };
        let paint = sprite_of.paint;
        let mut before = std::mem::replace(sprite, sprite_of);
        unsafe {
            self.show(before.slot as usize, before.paint, paint)?;
            before.end();
        }

        Ok(Some(info))
    }

    pub(crate) fn play(&mut self, id: u32) -> Result<(), Refused> {
        let sprite = self.sprite(id)?;
        if sprite.animation.is_null() {
            return Ok(());
        }
        let (is_at_end, start) = if sprite.speed < 0.0 {
            (sprite.frame <= sprite.begin, sprite.end)
        } else {
            (sprite.frame >= sprite.end, sprite.begin)
        };
        if is_at_end && !sprite.is_playing {
            sprite.frame = start;
        }
        (sprite.is_playing, sprite.is_complete) = (true, false);

        Ok(())
    }

    pub(crate) fn pause(&mut self, id: u32) -> Result<(), Refused> {
        self.sprite(id)?.is_playing = false;
        Ok(())
    }

    pub(crate) fn frame(&mut self, id: u32) -> Result<f32, Refused> {
        Ok(self.sprite(id)?.frame)
    }

    pub(crate) fn is_complete(&mut self, id: u32) -> Result<bool, Refused> {
        Ok(self.sprite(id)?.is_complete)
    }

    pub(crate) fn set_frame(&mut self, id: u32, frame: f32) -> Result<(), Refused> {
        let [frame] = finite([frame])?;
        let sprite = self.sprite(id)?;
        sprite.frame = frame.clamp(sprite.begin, sprite.end);
        sprite.is_complete = false;

        Ok(())
    }

    pub(crate) fn set_speed(&mut self, id: u32, speed: f32) -> Result<(), Refused> {
        let [speed] = finite([speed])?;
        self.sprite(id)?.speed = speed;

        Ok(())
    }

    pub(crate) fn set_looping(&mut self, id: u32, is_looping: bool) -> Result<(), Refused> {
        let sprite = self.sprite(id)?;
        sprite.is_looping = is_looping;
        sprite.is_complete &= !is_looping;

        Ok(())
    }

    pub(crate) fn set_segment(&mut self, id: u32, ends: [f32; 2]) -> Result<(), Refused> {
        let ends @ [begin, end] = finite(ends)?;
        if begin > end {
            return Err("a segment that ends before it begins");
        }
        let sprite = self.sprite(id)?;
        let [begin, end] = ends.map(|frame| frame.clamp(0.0, sprite.info.frames));
        (sprite.begin, sprite.end) = (begin, end);
        sprite.frame = sprite.frame.clamp(begin, end);

        Ok(())
    }

    pub(crate) fn go_on(&mut self, delta: f32) {
        if delta.is_finite() {
            for sprite in self.sprites.iter_mut().filter(|sprite| sprite.is_playing) {
                sprite.go_on(delta);
            }
        }
    }

    pub(super) fn set_frames(&mut self) {
        for sprite in self.sprites.iter_mut() {
            let filled = sprite.filled.as_deref_mut();
            let stale = filled.filter(|filled| filled.is_stale);
            if sprite.animation.is_null() || sprite.frame == sprite.shown && stale.is_none() {
                continue;
            }
            let slot = sprite.slot as usize;
            if self.nodes[slot].flags & HIDDEN != 0 || self.links[slot].parent == NONE {
                continue;
            }
            sprite.shown = sprite.frame;
            unsafe {
                if let Some(filled) = stale {
                    filled.flush(sprite.animation);
                }
                tvg::tvg_animation_set_frame(sprite.animation, sprite.frame);
            }
            self.is_changed = true;
        }
    }

    pub(super) fn copy_sprite(&mut self, slot: usize, index: u16) -> Result<u16, Refused> {
        let from = &self.sprites[index];
        let (lottie, is_empty) = (from.lottie, from.is_empty());
        let costs = |filled: &Filled| (filled.work(), filled.bytes());
        let (work, bytes) = from.filled.as_deref().map_or((0, 0), costs);
        self.spend(work)?;
        self.hold(bytes)?;
        let from = &self.sprites[index];
        let filled = from.filled.as_ref().map(|filled| Box::new(filled.anew()));
        let sprite = Sprite {
            animation: ptr::null_mut(),
            paint: ptr::null_mut(),
            slot: slot as u32,
            shown: 0.0,
            filled,
            ..from.clone()
        };
        let copy = self.sprites.put(sprite, TOO_MANY_SPRITES)?;
        if !is_empty {
            let (animation, _) = self.read(lottie)?.ok_or(NOT_READ)?;
            unsafe {
                let paint = tvg::tvg_animation_get_picture(animation);
                let sprite = &mut self.sprites[copy];
                (sprite.animation, sprite.paint) = (animation, paint);
                self.show(slot, ptr::null_mut(), paint)?;
            }
        }

        Ok(copy)
    }
}
