#[cfg(feature = "audio")]
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::ffi::{CStr, CString};
#[cfg(feature = "audio")]
use std::rc::Rc;

use super::playback::Playback;
use super::{check, AudioLookup, Error, Result};
#[cfg(feature = "audio")]
use crate::audio::AudioManager;
use crate::renderer::slots::{self, SlotType};
use crate::renderer::thorvg::{tvg, TvgAnimation};
use crate::renderer::{Animation, AssetResolver, ImageSlot, Marker};

const MAX_SLOTS: usize = 256;

/// One animation with its own clock, audio, theme and slot overrides.
pub(super) struct Instance {
    animation: TvgAnimation,
    playback: Playback,
    #[cfg(feature = "audio")]
    audio: Rc<RefCell<AudioManager>>,
    #[cfg(feature = "audio")]
    volume: f32,
    #[cfg(all(feature = "dotlottie", feature = "theming"))]
    source: Option<String>,
    image_sizes: BTreeMap<String, (u32, u32)>,
    theme: BTreeMap<String, SlotType>,
    overrides: BTreeMap<String, SlotType>,
    slot_code: Option<u32>,
    slots_dirty: bool,
}

/// What the audio follows of the clock.
#[cfg(feature = "audio")]
#[derive(Clone, Copy)]
struct Moment {
    frame: f32,
    playing: bool,
    forward: bool,
    speed: f32,
}

#[cfg(feature = "audio")]
impl Moment {
    fn of(playback: &Playback) -> Self {
        Self {
            frame: playback.frame(),
            playing: playback.is_playing(),
            forward: playback.is_forward(),
            speed: playback.speed(),
        }
    }
}

fn image_sizes(json: &str) -> BTreeMap<String, (u32, u32)> {
    if !json.contains("\"sid\"") && !json.contains("\"slots\"") {
        return BTreeMap::new();
    }
    slots::extract_slots_from_animation(json)
        .into_iter()
        .filter_map(|(id, slot)| match slot {
            SlotType::Image(ImageSlot {
                width: Some(width),
                height: Some(height),
                ..
            }) => Some((id, (width, height))),
            _ => None,
        })
        .collect()
}

fn validate(slot: &SlotType) -> Result<()> {
    match slot {
        SlotType::BezierPath(path) if !path.is_valid() => Err(Error::InvalidArgument),
        _ => Ok(()),
    }
}

impl Instance {
    /// The animation `data` at its first frame and natural size, not playing.
    /// Without `audio`, only audio embedded in `data` plays.
    pub(super) fn load(
        data: &CStr,
        resolver: Option<AssetResolver>,
        audio: Option<AudioLookup>,
    ) -> Result<Self> {
        let mut animation = TvgAnimation::default();
        if animation.raw_animation.is_null() || animation.raw_paint.is_null() {
            return Err(Error::Renderer);
        }
        animation
            .install_asset_resolver(resolver.unwrap_or_else(|| Box::new(|_: &str| None)))
            .map_err(|_| Error::Renderer)?;
        animation
            .load_data(data, c"lottie+json")
            .map_err(|_| Error::InvalidData)?;
        let (width, height) = animation.get_size().map_err(|_| Error::Renderer)?;
        animation
            .set_size(width, height)
            .map_err(|_| Error::Renderer)?;

        #[cfg(feature = "audio")]
        let audio = {
            let lookup = audio.unwrap_or_else(|| Box::new(|_: &str| None));
            let audio = Rc::new(RefCell::new(AudioManager::new(lookup)));
            let sink = Rc::clone(&audio);
            animation
                .set_audio_resolver(Some(Box::new(move |event| {
                    if let Ok(mut audio) = sink.try_borrow_mut() {
                        audio.on_audio(event);
                    }
                })))
                .map_err(|_| Error::Renderer)?;
            audio
        };
        #[cfg(not(feature = "audio"))]
        let _ = audio;

        Ok(Self {
            playback: Playback::new(animation.total_frames, animation.duration),
            animation,
            #[cfg(feature = "audio")]
            audio,
            #[cfg(feature = "audio")]
            volume: 1.0,
            #[cfg(all(feature = "dotlottie", feature = "theming"))]
            source: None,
            image_sizes: data.to_str().map(image_sizes).unwrap_or_default(),
            theme: BTreeMap::new(),
            overrides: BTreeMap::new(),
            slot_code: None,
            slots_dirty: false,
        })
    }

    pub(super) fn paint(&self) -> tvg::Tvg_Paint {
        self.animation.raw_paint
    }

    pub(super) fn total_frames(&self) -> f32 {
        self.animation.total_frames
    }

    pub(super) fn duration(&self) -> f32 {
        self.animation.duration
    }

    pub(super) fn size(&self) -> Result<(f32, f32)> {
        self.animation.get_size().map_err(|_| Error::Renderer)
    }

    pub(super) fn markers(&self) -> &[Marker] {
        self.animation.markers()
    }

    #[cfg(all(feature = "dotlottie", feature = "theming"))]
    pub(super) fn source(&self) -> Option<&str> {
        self.source.as_deref()
    }

    #[cfg(all(feature = "dotlottie", feature = "theming"))]
    pub(super) fn set_source(&mut self, source: &str) {
        self.source = Some(source.to_string());
    }

    pub(super) fn playback(&self) -> &Playback {
        &self.playback
    }

    /// Runs `change` on the clock, then shows the frame it lands on. Returns
    /// whether the picture changed.
    pub(super) fn drive(&mut self, change: impl FnOnce(&mut Playback)) -> Result<bool> {
        #[cfg(feature = "audio")]
        let before = Moment::of(&self.playback);
        change(&mut self.playback);
        #[cfg(feature = "audio")]
        self.sync_audio(before, false);
        self.show_frame()
    }

    /// Moves the clock by `dt` milliseconds. Returns whether the picture changed.
    pub(super) fn advance(&mut self, dt: f32) -> bool {
        if !self.playback.is_playing() {
            return false;
        }
        #[cfg(feature = "audio")]
        let before = Moment::of(&self.playback);
        let moved = self.playback.advance(dt);
        #[cfg(feature = "audio")]
        self.sync_audio(before, true);
        moved && self.show_frame().unwrap_or(false)
    }

    // Runs before the frame is shown, so layers that start on it anchor to its time.
    #[cfg(feature = "audio")]
    fn sync_audio(&mut self, before: Moment, ticking: bool) {
        let now = Moment::of(&self.playback);
        // A tick only jumps when a loop restarts; any other frame change is a seek.
        let jumped = if ticking {
            now.forward && now.frame < before.frame
        } else {
            now.frame != before.frame || (now.playing && !before.playing)
        };

        let mut audio = self.audio.borrow_mut();
        audio.set_playhead(self.playback.seconds());
        if now.speed != before.speed {
            audio.set_rate(now.speed);
        }
        if !now.playing {
            audio.set_playing(false);
        }
        if now.forward != before.forward {
            audio.set_direction(now.forward);
        } else if jumped {
            audio.sync();
        }
        if now.playing {
            audio.set_playing(true);
        }
    }

    /// `volume` is this animation's own, under the scene's `master` volume.
    #[cfg(feature = "audio")]
    pub(super) fn set_volume(&mut self, volume: Option<f32>, master: f32) {
        if let Some(volume) = volume {
            self.volume = volume.clamp(0.0, 1.0);
        }
        self.audio.borrow_mut().set_volume(self.volume * master);
    }

    #[cfg(all(test, feature = "audio"))]
    pub(super) fn audio(&self) -> std::cell::Ref<'_, AudioManager> {
        self.audio.borrow()
    }

    /// Shows the clock's frame. Returns whether the picture changed.
    fn show_frame(&mut self) -> Result<bool> {
        let result = unsafe {
            tvg::tvg_animation_set_frame(self.animation.raw_animation, self.playback.frame())
        };
        // ThorVG reports an unchanged frame as an insufficient condition.
        if result == tvg::Tvg_Result_TVG_RESULT_INSUFFICIENT_CONDITION {
            return Ok(false);
        }
        check(result)?;
        Ok(true)
    }

    // A replacement image fills the box of the asset it replaces.
    fn sized(&self, slot_id: &str, slot: SlotType) -> SlotType {
        match (slot, self.image_sizes.get(slot_id)) {
            (SlotType::Image(image), Some(&(width, height))) if !image.has_dimensions() => {
                SlotType::Image(image.with_dimensions(width, height))
            }
            (slot, _) => slot,
        }
    }

    pub(super) fn set_slot(&mut self, slot_id: &str, slot: SlotType) -> Result<()> {
        validate(&slot)?;
        if !self.overrides.contains_key(slot_id) && self.overrides.len() >= MAX_SLOTS {
            return Err(Error::LimitReached);
        }
        let slot = self.sized(slot_id, slot);
        self.overrides.insert(slot_id.to_string(), slot);
        self.slots_dirty = true;
        Ok(())
    }

    pub(super) fn reset_slot(&mut self, slot_id: &str) {
        self.slots_dirty |= self.overrides.remove(slot_id).is_some();
    }

    pub(super) fn reset_slots(&mut self) {
        self.slots_dirty |= !self.overrides.is_empty();
        self.overrides.clear();
    }

    pub(super) fn set_theme(&mut self, theme: BTreeMap<String, SlotType>) -> Result<()> {
        if theme.len() > MAX_SLOTS {
            return Err(Error::LimitReached);
        }
        theme.values().try_for_each(validate)?;
        self.slots_dirty |= !(theme.is_empty() && self.theme.is_empty());
        self.theme = theme
            .into_iter()
            .map(|(id, slot)| {
                let slot = self.sized(&id, slot);
                (id, slot)
            })
            .collect();
        Ok(())
    }

    /// Sends pending theme and slot changes to ThorVG. Returns whether any were pending.
    pub(super) fn flush_slots(&mut self) -> Result<bool> {
        if !std::mem::take(&mut self.slots_dirty) {
            return Ok(false);
        }

        // Deleting a batch restores the authored values it replaced.
        if let Some(code) = self.slot_code.take() {
            let _ = self.animation.del_slot(code);
        }
        if self.theme.is_empty() && self.overrides.is_empty() {
            return Ok(true);
        }

        let json = slots::layered_slots_to_json_string(&self.theme, &self.overrides);
        let json = CString::new(json).map_err(|_| Error::InvalidArgument)?;
        // Generation fails when the animation has none of these slots.
        if let Ok(code) = self.animation.gen_slot(&json) {
            self.animation
                .apply_slot(code)
                .map_err(|_| Error::Renderer)?;
            self.slot_code = Some(code);
        }
        Ok(true)
    }
}
