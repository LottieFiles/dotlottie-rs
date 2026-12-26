//! Animations that came with the script, each played by itself.
//!
//! A frame of the player moves all of them on that play, in one go over what is here,
//! and then has the script run. ThorVG is told of the frame each is at once after that,
//! as it makes all of an animation anew for one. The node is a scene, as that of a
//! picture is.

use std::ptr;

use super::picture::is_size;
use super::probe::{Extent, NOWHERE};
use super::slots::{name_of, Filled, Open};
use super::{done, finite, tvg};
use super::{Kind, Refused, Scene, HIDDEN, NONE};
use crate::renderer::AssetHook;

/// What a byte of an animation takes to be read, as steps.
const BYTE_WORK: usize = 16;
const LOOK_WORK: usize = 1 << 12;
/// How many animations a script may ask for that are there, or not.
const MAX_LOTTIES: usize = 1 << 12;
const NOT_READ: Refused = "an animation that could not be read again";
const TOO_MANY_SPRITES: Refused = "more animations than a script may have";

/// An animation that came with the script, for each node that shows it to read.
pub(super) struct Lottie {
    id: Box<str>,
    /// Empty if there is none.
    pub(super) data: Vec<u8>,
    /// What it has open, if that was asked for.
    pub(super) open: Option<Open>,
}

/// The animation of a node.
#[derive(Clone)]
pub(super) struct Sprite {
    /// Null for none.
    animation: tvg::Tvg_Animation,
    /// Its picture, which is in the scene of the node.
    pub(super) paint: tvg::Tvg_Paint,
    slot: u32,
    /// Which of [`Scene::lotties`].
    pub(super) lottie: u16,
    /// What the script filled of its slots.
    pub(super) filled: Option<Box<Filled>>,
    is_playing: bool,
    is_looping: bool,
    is_complete: bool,
    frame: f32,
    /// The one ThorVG has.
    shown: f32,
    /// How many there are in a second.
    rate: f32,
    speed: f32,
    /// The first and the last it plays.
    begin: f32,
    end: f32,
    pub(super) info: Info,
}

/// What an animation is.
#[derive(Clone, Copy, Default)]
pub(crate) struct Info {
    pub(crate) frames: f32,
    pub(crate) seconds: f32,
    pub(crate) size: [f32; 2],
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

    /// Whether it shows none.
    pub(super) fn is_empty(&self) -> bool {
        self.animation.is_null()
    }

    pub(super) fn extent(&self) -> Extent {
        if self.paint.is_null() {
            return NOWHERE;
        }
        [0.0, 0.0, self.info.size[0], self.info.size[1]]
    }

    /// Goes on by `delta` seconds. One that is past its end starts again as far past its
    /// start, or stops there.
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
            // Of no length, that is no number.
            let past = (to - self.begin).rem_euclid(len);
            self.frame = self.begin + if past.is_finite() { past } else { 0.0 };
        } else {
            self.frame = to.clamp(self.begin, self.end);
            (self.is_playing, self.is_complete) = (false, true);
        }
    }

    /// # Safety
    /// ThorVG is initialized, and what is of this is not used again.
    pub(super) unsafe fn end(&mut self) {
        if !self.animation.is_null() {
            // SAFETY: the caller's.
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
        // SAFETY: it takes nothing.
        let node = self.settle(id, unsafe { tvg::tvg_scene_new() })?;
        node.kind = Kind::Animation(index);
        node.flags = super::HELD;

        Ok(())
    }

    /// Where the animation of an id is among [`Scene::lotties`], there or not.
    fn lottie(&mut self, id: &str) -> Result<u16, Refused> {
        if let Some(index) = self.lotties.iter().position(|lottie| &*lottie.id == id) {
            return Ok(index as u16);
        }
        if self.lotties.len() == MAX_LOTTIES {
            return Err("more animations than a script may ask for");
        }
        self.spend(LOOK_WORK)?;
        self.lotties.push(Lottie {
            id: id.into(),
            data: self.assets.animation(id).unwrap_or_default(),
            open: None,
        });

        Ok((self.lotties.len() - 1) as u16)
    }

    /// Has ThorVG read an animation. `None` if it cannot.
    fn read(&mut self, lottie: u16) -> Result<Option<(tvg::Tvg_Animation, Info)>, Refused> {
        self.spend(BYTE_WORK * self.lotties[usize::from(lottie)].data.len())?;
        let data = &self.lotties[usize::from(lottie)].data;
        if data.is_empty() {
            return Ok(None);
        }
        if self.hook.is_none() {
            let resolver = self.assets.clone().resolver();
            self.hook = resolver.map(|mut resolver| {
                AssetHook::new(Box::new(move |asked: &str| resolver(name_of(asked))))
            });
        }
        // SAFETY: it takes nothing.
        let animation = unsafe { tvg::tvg_animation_new() };
        if animation.is_null() {
            return Err("no memory for an animation");
        }
        let mut info = Info::default();
        // SAFETY: the picture is of the animation, which was just made. ThorVG copies the
        // data, which is as long as is said, and the hook is there for longer.
        let read = unsafe {
            let picture = tvg::tvg_animation_get_picture(animation);
            if let Some(hook) = &self.hook {
                // Of one that is new it is taken.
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
            // SAFETY: it is no one's.
            unsafe { tvg::tvg_animation_del(animation) };
            return Ok(None);
        }

        Ok(Some((animation, info)))
    }

    /// Has a node show an animation, at its start and still. If there is none the node
    /// stays as it is, and the answer is so.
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
            // SAFETY: it was just made.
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
        // SAFETY: the one before is in the scene, and the other is in none. Once taken
        // out, the one before is not used again.
        unsafe {
            self.show(before.slot as usize, before.paint, paint)?;
            before.end();
        }

        Ok(Some(info))
    }

    /// Has a sprite go on, or from its start if it was at its end.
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

    /// Whether one that does not loop played to its end.
    pub(crate) fn is_complete(&mut self, id: u32) -> Result<bool, Refused> {
        Ok(self.sprite(id)?.is_complete)
    }

    /// Has a sprite be at a frame, or at the nearest that it plays.
    pub(crate) fn set_frame(&mut self, id: u32, frame: f32) -> Result<(), Refused> {
        let [frame] = finite([frame])?;
        let sprite = self.sprite(id)?;
        sprite.frame = frame.clamp(sprite.begin, sprite.end);
        sprite.is_complete = false;

        Ok(())
    }

    /// How many seconds of it a second has. Less than none is backwards.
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

    /// The frames a sprite plays. Of those it does not have it plays the nearest.
    pub(crate) fn set_segment(&mut self, id: u32, ends: [f32; 2]) -> Result<(), Refused> {
        let [begin, end] = finite(ends)?;
        let sprite = self.sprite(id)?;
        let [begin, end] =
            [begin.min(end), begin.max(end)].map(|frame| frame.clamp(0.0, sprite.info.frames));
        (sprite.begin, sprite.end) = (begin, end);
        sprite.frame = sprite.frame.clamp(begin, end);

        Ok(())
    }

    /// Has the sprites that play go on by `delta` seconds.
    pub(crate) fn go_on(&mut self, delta: f32) {
        if delta.is_finite() {
            for sprite in self.sprites.iter_mut().filter(|sprite| sprite.is_playing) {
                sprite.go_on(delta);
            }
        }
    }

    /// Tells ThorVG which frame each sprite is at, and what its slots are filled with. Those
    /// not to be seen are left, as each takes as long as to make all that is in it.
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
            // SAFETY: it is alive, and the slots are of it. ThorVG refuses a frame that is
            // hardly another, and it draws no other for it.
            unsafe {
                if let Some(filled) = stale {
                    filled.flush(sprite.animation);
                }
                tvg::tvg_animation_set_frame(sprite.animation, sprite.frame);
            }
            self.is_changed = true;
        }
    }

    /// The animation of a copy: read again, as each has what it is at in itself.
    pub(super) fn copy_sprite(&mut self, slot: usize, index: u16) -> Result<u16, Refused> {
        let from = &self.sprites[index];
        let (lottie, is_empty) = (from.lottie, from.is_empty());
        let work = from.filled.as_ref().map_or(0, |filled| filled.work());
        self.spend(work)?;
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
            // SAFETY: it was just made, and its picture is in no scene.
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
