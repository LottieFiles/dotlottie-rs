use crate::sys;

const NONE: u32 = u32::MAX;

/// An audio file of the .lottie, fired as a sound effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Sound(u32);

impl Sound {
    /// Loads the audio file `name`, such as `pop.mp3`.
    pub fn load(name: &str) -> Option<Self> {
        let sound = unsafe { sys::sound(name.as_ptr(), name.len()) };
        (sound != NONE).then_some(Self(sound))
    }

    /// Fires the sound. Firing again overlaps the one still playing.
    pub fn play(self) {
        self.play_with(1.0, 1.0);
    }

    /// `volume` from 0 to 1; `rate` 1 is the recorded speed and pitch.
    pub fn play_with(self, volume: f32, rate: f32) {
        unsafe { sys::play_sound(self.0, volume, rate) };
    }

    /// Silences every playing copy of the sound.
    pub fn stop(self) {
        unsafe { sys::stop_sound(self.0) };
    }

    pub fn destroy(self) {
        unsafe { sys::destroy_sound(self.0) };
    }
}
