use std::sync::atomic::AtomicUsize;

use crate::assets::Assets;
use crate::scene::{Refused, Rows};

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
#[cfg_attr(test, allow(dead_code))]
mod device;
mod file;
#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
mod mixer;
/// cbindgen:ignore
#[cfg(target_arch = "wasm32")]
mod page;
#[cfg(not(target_arch = "wasm32"))]
#[cfg(any(test, not(feature = "audio")))]
mod silent;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests;

#[cfg(all(feature = "audio", not(any(test, target_arch = "wasm32"))))]
pub(crate) use device::Output;
#[cfg(target_arch = "wasm32")]
pub(crate) use page::Output;
#[cfg(target_arch = "wasm32")]
pub use page::ScriptAudio;
#[cfg(not(target_arch = "wasm32"))]
#[cfg(any(test, not(feature = "audio")))]
pub(crate) use silent::Output;

const MAX_PLAYING: usize = 32;
const SLOT_BITS: u32 = MAX_PLAYING.ilog2();
const MAX_SOUNDS: usize = 1 << SOUND_BITS;
const SOUND_BITS: u32 = 10;
const MAX_SAMPLES: usize = 1 << 24;
const MAX_FILE_SECONDS: f64 = 12.0 * 60.0;
static SOUNDS: AtomicUsize = AtomicUsize::new(0);
const MANY_SOUNDS: Refused = "more sounds than a script may have";
const MAX_STEP: f32 = 0.25;
const LOOK_WORK: usize = 1 << 12;

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct Glide {
    pub(crate) now: f32,
    pub(crate) to: f32,
    pub(crate) left: f32,
}

impl Glide {
    const ONE: Self = Self {
        now: 1.0,
        to: 1.0,
        left: 0.0,
    };

    fn set(&mut self, to: f32, seconds: f32) {
        (self.to, self.left) = (to, seconds.max(0.0));
        if self.left == 0.0 {
            self.now = to;
        }
    }

    fn go_on(&mut self, delta: f32) -> f32 {
        let before = self.now;
        let within = delta.min(self.left);
        if within < self.left {
            self.now += (self.to - self.now) * (within / self.left);
            self.left -= within;
        } else {
            (self.now, self.left) = (self.to, 0.0);
        }

        (before + self.now) / 2.0 * within + self.to * (delta - within)
    }
}

const LOOPING: u32 = 1 << 8;
const PAUSED: u32 = 1 << 9;
const STOPPING: u32 = 1 << 10;
const STARTED: u32 = 1 << 11;
const LOUDER: u32 = 1 << 12;
const FASTER: u32 = 1 << 13;
const NEWS: u32 = STARTED | LOUDER | FASTER;

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct Record {
    pub(crate) bits: u32,
    pub(crate) sound: u32,
    pub(crate) tag: u32,
    pub(crate) delay: f32,
    pub(crate) position: f32,
    pub(crate) volume: Glide,
    pub(crate) speed: Glide,
}

impl Record {
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) const WORDS: usize = size_of::<Self>() / 4;

    #[cfg(any(test, all(feature = "audio", not(target_arch = "wasm32"))))]
    pub(crate) const fn slot(&self) -> usize {
        self.bits as usize % MAX_PLAYING
    }

    #[cfg(any(test, all(feature = "audio", not(target_arch = "wasm32"))))]
    pub(crate) const fn is(&self, what: u32) -> bool {
        self.bits & what != 0
    }
}

#[derive(Clone, Copy)]
#[repr(align(64))]
struct Voice {
    position: f64,
    length: f64,
    delay: f32,
    volume: Glide,
    speed: Glide,
    sound: u16,
    bits: u32,
    tag: u32,
}

const _: () = assert!(size_of::<Voice>() == 64);

impl Voice {
    const NONE: Self = Self {
        position: 0.0,
        length: 0.0,
        delay: 0.0,
        volume: Glide::ONE,
        speed: Glide::ONE,
        sound: 0,
        bits: 0,
        tag: 0,
    };

    fn go_on(&mut self, delta: f32) -> bool {
        if self.bits & PAUSED != 0 {
            return false;
        }
        let waits = delta.min(self.delay);
        self.delay -= waits;
        let delta = delta - waits;
        self.volume.go_on(delta);
        self.position += f64::from(self.speed.go_on(delta));
        if self.bits & STOPPING != 0 && self.volume.left == 0.0 {
            return true;
        }
        if self.position < self.length {
            return false;
        }
        if self.bits & LOOPING != 0 && self.length > 0.0 {
            self.position %= self.length;
            return false;
        }

        true
    }
}

struct Sound {
    number: u32,
    seconds: f64,
    samples: usize,
    holders: u32,
}

pub(crate) struct Sounds {
    voices: [Voice; MAX_PLAYING],
    playing: u32,
    changed: u32,
    started: u32,
    sounds: Rows<Sound>,
    made: u32,
    samples: usize,
    file_seconds: f64,
    files: Vec<(Box<str>, Option<u16>)>,
    told: Vec<Record>,
    gone: Vec<(u32, usize)>,
    assets: Assets,
    output: Output,
}

impl Sounds {
    pub(crate) fn new(assets: Assets, output: Output) -> Self {
        Self {
            voices: [Voice::NONE; MAX_PLAYING],
            playing: 0,
            changed: 0,
            started: 0,
            sounds: Rows::new(&SOUNDS),
            made: 0,
            samples: 0,
            file_seconds: 0.0,
            files: Vec::new(),
            told: Vec::with_capacity(MAX_PLAYING),
            gone: Vec::new(),
            assets,
            output,
        }
    }

    #[inline]
    pub(crate) fn is_used(&self) -> bool {
        self.made != 0
    }

    #[cfg(feature = "audio")]
    pub(crate) fn output(&mut self) -> &mut Output {
        &mut self.output
    }

    fn tell_all(&mut self) {
        self.changed |= self.playing;
        for (slot, voice) in self.voices.iter_mut().enumerate() {
            if self.playing & (1 << slot) != 0 {
                voice.bits |= STARTED;
            }
        }
    }

    fn put(&mut self, seconds: f64, samples: usize, holders: u32) -> Result<u16, Refused> {
        let sound = Sound {
            number: 0,
            seconds,
            samples,
            holders,
        };
        let index = self.sounds.put(sound, MANY_SOUNDS)?;
        if usize::from(index) >= MAX_SOUNDS {
            return Err(MANY_SOUNDS);
        }
        self.sounds[index].number = self.made << SOUND_BITS | u32::from(index);
        self.made = self.made.wrapping_add(1);

        Ok(index)
    }

    pub(crate) fn load(
        &mut self,
        name: &str,
        mut spend: impl FnMut(usize) -> Result<(), Refused>,
    ) -> Result<Option<u16>, Refused> {
        if let Some((_, sound)) = self.files.iter().find(|(known, _)| &**known == name) {
            if let Some(index) = *sound {
                self.sounds[index].holders += 1;
            }
            return Ok(*sound);
        }
        if self.files.len() == MAX_SOUNDS {
            return Err(MANY_SOUNDS);
        }
        spend(LOOK_WORK)?;
        let data = self.assets.get(name).unwrap_or_default();
        spend(data.len())?;
        let mut index = None;
        if let Some(info) = file::Info::of(&data) {
            self.file_seconds += info.most;
            if self.file_seconds > MAX_FILE_SECONDS {
                return Err("longer sound files than a script may have");
            }
            let sound = self.put(info.seconds(), 0, 2)?;
            self.output.add_file(self.sounds[sound].number, data, info);
            index = Some(sound);
        }
        self.files.push((name.into(), index));

        Ok(index)
    }

    pub(crate) fn make(
        &mut self,
        rate: u32,
        is_stereo: bool,
        samples: &[f32],
    ) -> Result<u16, Refused> {
        if !(8_000..=96_000).contains(&rate) {
            return Err("a sound of less than 8,000 samples in a second, or more than 96,000");
        }
        if !samples.iter().fold(true, |are, of| are & of.is_finite()) {
            return Err("a sample that is not finite");
        }
        let channels = 1 + usize::from(is_stereo);
        let samples = &samples[..samples.len() / channels * channels];
        if self.samples + samples.len() > MAX_SAMPLES {
            return Err("more samples of sound than a script may hold");
        }
        let seconds = (samples.len() / channels) as f64 / f64::from(rate);
        let index = self.put(seconds, samples.len(), 1)?;
        self.samples += samples.len();
        let number = self.sounds[index].number;
        self.output.add_samples(number, samples, rate, is_stereo);

        Ok(index)
    }

    pub(crate) fn seconds(&self, sound: u16) -> f32 {
        self.sounds[sound].seconds as f32
    }

    pub(crate) fn release(&mut self, index: u16) {
        let sound = &mut self.sounds[index];
        sound.holders -= 1;
        if sound.holders == 0 {
            self.gone.push((sound.number, sound.samples));
            self.sounds.end(index);
        }
    }

    pub(crate) fn play(&mut self, sound: u16, delay: f32) -> u32 {
        let free = (!self.playing).trailing_zeros() as usize;
        let slot = if free < MAX_PLAYING {
            free
        } else {
            let oldest = self.voices.iter().fold(u32::MAX, |oldest, voice| {
                let is_looping = voice.bits & LOOPING != 0;
                oldest.min(if is_looping { u32::MAX } else { voice.tag })
            });
            if oldest == u32::MAX {
                return self.tag(0);
            }
            let slot = oldest as usize % MAX_PLAYING;
            self.end(slot);
            slot
        };
        let tag = self.tag(slot);
        let of = &mut self.sounds[sound];
        of.holders += 1;
        self.voices[slot] = Voice {
            length: of.seconds,
            delay: delay.max(0.0),
            sound,
            bits: slot as u32 | STARTED,
            tag,
            ..Voice::NONE
        };
        self.playing |= 1 << slot;
        self.changed |= 1 << slot;

        tag
    }

    fn tag(&mut self, slot: usize) -> u32 {
        self.started = self.started.wrapping_add(1);
        self.started << SLOT_BITS | slot as u32
    }

    fn change(&mut self, tag: u32, news: u32) -> Option<&mut Voice> {
        let slot = tag as usize % MAX_PLAYING;
        let voice = &mut self.voices[slot];
        if self.playing & (1 << slot) == 0 || voice.tag != tag {
            return None;
        }
        self.changed |= 1 << slot;
        voice.bits |= news;

        Some(voice)
    }

    fn end(&mut self, slot: usize) {
        self.playing &= !(1 << slot);
        self.release(self.voices[slot].sound);
    }

    pub(crate) fn set_looping(&mut self, tag: u32, is_looping: bool) {
        if let Some(voice) = self.change(tag, 0) {
            voice.bits = voice.bits & !LOOPING | if is_looping { LOOPING } else { 0 };
        }
    }

    pub(crate) fn set_paused(&mut self, tag: u32, is_paused: bool) {
        if let Some(voice) = self.change(tag, 0) {
            voice.bits = voice.bits & !PAUSED | if is_paused { PAUSED } else { 0 };
        }
    }

    pub(crate) fn set_volume(&mut self, tag: u32, volume: f32, seconds: f32) {
        if let Some(voice) = self.change(tag, LOUDER) {
            if voice.bits & STOPPING == 0 {
                voice.volume.set(volume.clamp(0.0, 1.0), seconds);
            }
        }
    }

    pub(crate) fn set_speed(&mut self, tag: u32, speed: f32, seconds: f32) {
        if let Some(voice) = self.change(tag, FASTER) {
            voice.speed.set(speed.clamp(0.25, 4.0), seconds);
        }
    }

    pub(crate) fn stop(&mut self, tag: u32, seconds: f32) {
        let Some(voice) = self.change(tag, LOUDER | STOPPING) else {
            return;
        };
        voice.volume.set(0.0, seconds);
        if voice.volume.left == 0.0 || voice.bits & PAUSED != 0 || voice.delay > 0.0 {
            voice.volume.set(0.0, 0.0);
            self.end(tag as usize % MAX_PLAYING);
        }
    }

    pub(crate) fn position(&self, tag: u32) -> Option<f32> {
        let slot = tag as usize % MAX_PLAYING;
        let voice = &self.voices[slot];
        let is_there = self.playing & (1 << slot) != 0 && voice.tag == tag;

        is_there.then_some(voice.position as f32)
    }

    pub(crate) fn go_on(&mut self, delta: f32) {
        let mut left = self.playing;
        if left == 0 || delta.is_nan() || delta <= 0.0 {
            return;
        }
        let delta = delta.min(MAX_STEP);
        while left != 0 {
            let slot = left.trailing_zeros() as usize;
            left &= left - 1;
            if self.voices[slot].go_on(delta) {
                self.end(slot);
            }
        }
    }

    pub(crate) fn flush(&mut self) {
        if !self.output.has_room() {
            return;
        }
        self.told.clear();
        let mut left = std::mem::take(&mut self.changed);
        while left != 0 {
            let slot = left.trailing_zeros() as usize;
            left &= left - 1;
            let voice = &mut self.voices[slot];
            let is_over = self.playing & (1 << slot) == 0;
            if is_over && voice.bits & (STOPPING | STARTED) != STOPPING {
                continue;
            }
            self.told.push(Record {
                bits: voice.bits,
                sound: self.sounds[voice.sound].number,
                tag: voice.tag,
                delay: voice.delay,
                position: voice.position as f32,
                volume: voice.volume,
                speed: voice.speed,
            });
            voice.bits &= !NEWS;
        }
        if (!self.told.is_empty() || self.playing != 0) && self.output.play(&self.told) {
            self.tell_all();
        }
        for (number, samples) in self.gone.drain(..) {
            self.output.remove(number, samples);
        }
        self.samples -= self.output.freed();
    }
}
