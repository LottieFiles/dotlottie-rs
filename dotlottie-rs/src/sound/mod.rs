//! The sounds a script plays: which there are, and how far each playback is.
//!
//! All of that is known here, and [`Output`] is only told of it. So a script has its
//! answers at once, and the same ones everywhere: on a page that may not make a sound yet,
//! in a worker, which cannot, and where there is no device.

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
#[cfg(all(
    feature = "audio",
    feature = "script-bench",
    not(target_arch = "wasm32")
))]
pub use mixer::Mixing;
#[cfg(target_arch = "wasm32")]
pub(crate) use page::Output;
#[cfg(target_arch = "wasm32")]
pub use page::ScriptAudio;
// A test looks at what it was told, and is not heard.
#[cfg(not(target_arch = "wasm32"))]
#[cfg(any(test, not(feature = "audio")))]
pub(crate) use silent::Output;

/// How many playbacks there are at once.
const MAX_PLAYING: usize = 32;
const SLOT_BITS: u32 = MAX_PLAYING.ilog2();
/// How many sounds a script may have.
const MAX_SOUNDS: usize = 1 << SOUND_BITS;
const SOUND_BITS: u32 = 10;
/// How many samples of its own it may hold: three minutes of 44,100 in stereo.
const MAX_SAMPLES: usize = 1 << 24;
/// How long all of its files may be together. On the web they are decoded whole: a minute
/// takes 23 MB.
const MAX_FILE_SECONDS: f64 = 12.0 * 60.0;
const MANY_SOUNDS: Refused = "more sounds than a script may have";
/// The longest a frame may take for sound to go on. After that it is still until the next,
/// as when an app no longer draws.
const MAX_STEP: f32 = 0.25;
/// What it takes to look for a file, and to read a byte of it, as steps.
const LOOK_WORK: usize = 1 << 12;

/// A number that gets somewhere evenly.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct Glide {
    pub(crate) now: f32,
    pub(crate) to: f32,
    /// Seconds until it is there.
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

    /// Goes on by `delta` seconds, and answers how much it was times how long.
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
/// It fades out by its volume, and is over then.
const STOPPING: u32 = 1 << 10;
/// What is new of it: that it started, and what was set. The rest was told before.
const STARTED: u32 = 1 << 11;
const LOUDER: u32 = 1 << 12;
const FASTER: u32 = 1 << 13;
const NEWS: u32 = STARTED | LOUDER | FASTER;

/// A playback, as [`Output`] is told of it.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub(crate) struct Record {
    /// Which of the [`MAX_PLAYING`] it is, and what of it is so or is new. What plays there
    /// already ends if this started.
    pub(crate) bits: u32,
    /// The sound: another after one is gone has another number.
    pub(crate) sound: u32,
    /// Which playback it is: that of no other.
    pub(crate) tag: u32,
    /// Seconds until it starts, from which on the numbers below go on.
    pub(crate) delay: f32,
    /// Where in the sound it is, in seconds.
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

/// One of the playbacks there are at once. In a line of the cache each.
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Voice {
    /// Seconds. An `f32` is off by milliseconds after some minutes of frames.
    position: f64,
    length: f64,
    delay: f32,
    volume: Glide,
    speed: Glide,
    /// Of its sound among [`Sounds::sounds`].
    sound: u16,
    /// As those of a [`Record`].
    bits: u32,
    /// Which slot this is, and above that how many were started before.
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

    /// Goes on by `delta` seconds. Whether it is over.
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

/// What can be played.
struct Sound {
    /// What the output knows it by: its place, and above that how many were made before.
    number: u32,
    seconds: f64,
    /// Of one that the script made. There are none of a file.
    samples: usize,
    /// How many ids and playbacks it has. A file has one more, for its name.
    holders: u32,
}

pub(crate) struct Sounds {
    voices: [Voice; MAX_PLAYING],
    /// The voices that play, and those there is something to tell of: a bit each.
    playing: u32,
    changed: u32,
    /// How many were started.
    started: u32,
    sounds: Rows<Sound>,
    /// How many of them were made.
    made: u32,
    /// The samples that the script holds, and those that the output still has of it.
    samples: usize,
    /// How long its files may be together.
    file_seconds: f64,
    /// The files it asked for, and the sound of each that is one.
    files: Vec<(Box<str>, Option<u16>)>,
    /// What is told of a frame.
    told: Vec<Record>,
    /// The sounds that ended in it, and how many samples of the script each has.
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
            sounds: Rows::new(),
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

    /// Whether there ever was a sound. Most scripts have none, and nothing to do for any.
    #[inline]
    pub(crate) fn is_used(&self) -> bool {
        self.made != 0
    }

    #[cfg(feature = "audio")]
    pub(crate) fn output(&mut self) -> &mut Output {
        &mut self.output
    }

    /// Has all that plays be told of again, as if it started where it is.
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

    /// A file of the `.lottie`, by its name, for one more id to have. `None` if there is
    /// none, or none that can be played. `spend` has the script pay.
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

    /// One of the script's own samples, for one id to have.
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

    /// Something no longer has a sound, which goes with the last that does.
    pub(crate) fn release(&mut self, index: u16) {
        let sound = &mut self.sounds[index];
        sound.holders -= 1;
        if sound.holders == 0 {
            self.gone.push((sound.number, sound.samples));
            self.sounds.end(index);
        }
    }

    /// Plays a sound in `delay` seconds, and answers the tag of that.
    pub(crate) fn play(&mut self, sound: u16, delay: f32) -> u32 {
        let free = (!self.playing).trailing_zeros() as usize;
        let slot = if free < MAX_PLAYING {
            free
        } else {
            // Tags grow, and end with the slot. Without a branch, as none can be foretold.
            let oldest = self.voices.iter().fold(u32::MAX, |oldest, voice| {
                let is_looping = voice.bits & LOOPING != 0;
                oldest.min(if is_looping { u32::MAX } else { voice.tag })
            });
            // All of them loop. The tag is no one's: that of a playback which is over.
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

    /// The playback of a tag, if it is not over, to change that of it.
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

    /// One that is stopped fades out whatever is set after that.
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
        // No one hears it fade.
        if voice.volume.left == 0.0 || voice.bits & PAUSED != 0 || voice.delay > 0.0 {
            voice.volume.set(0.0, 0.0);
            self.end(tag as usize % MAX_PLAYING);
        }
    }

    /// Where it is in seconds, or `None` once it is over.
    pub(crate) fn position(&self, tag: u32) -> Option<f32> {
        let slot = tag as usize % MAX_PLAYING;
        let voice = &self.voices[slot];
        let is_there = self.playing & (1 << slot) != 0 && voice.tag == tag;

        is_there.then_some(voice.position as f32)
    }

    /// Has all that plays go on by `delta` seconds.
    pub(crate) fn go_on(&mut self, delta: f32) {
        let mut left = self.playing;
        if left == 0 || delta.is_nan() || delta <= 0.0 {
            return;
        }
        let delta = delta.min(MAX_STEP);
        while left != 0 {
            let slot = left.trailing_zeros() as usize;
            left &= left - 1;
            // What plays it finds the end by itself.
            if self.voices[slot].go_on(delta) {
                self.end(slot);
            }
        }
    }

    /// Tells the output of what is new, and that sound goes on. If it has yet to take what
    /// it was told before, what is new stays so until it has.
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
            // One that is over is told of if it was stopped, and one that never started is
            // not: neither is one that ended in the frame it was started in.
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
