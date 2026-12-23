//! Sounds and music.

use crate::raw::dotlottie::script::audio;

/// What can be played, any number of times. One that is dropped plays on.
pub struct Sound(audio::Sound);

impl Sound {
    /// An MP3 or a WAV of the `.lottie`, by its name.
    pub fn load(asset: &str) -> Option<Self> {
        audio::Sound::load(asset).map(Self)
    }

    /// One of samples from -1 to 1: left, right, left if stereo. There are `rate` of them
    /// in a second, or twice as many.
    pub fn from_samples(rate: u32, stereo: bool, samples: &[f32]) -> Self {
        Self(audio::Sound::from_samples(rate, stereo, samples))
    }

    /// How long it is.
    pub fn seconds(&self) -> f32 {
        self.0.seconds()
    }

    pub fn play(&self) -> Playback {
        self.play_in(0.0)
    }

    /// Plays it in so many seconds. All that is played in one `update` counts from the same
    /// moment.
    pub fn play_in(&self, seconds: f32) -> Playback {
        Playback(self.0.play(seconds))
    }
}

/// One time that a [`Sound`] is played. It need not be kept, but to change it or to ask how
/// far it is.
pub struct Playback(audio::Playback);

impl Playback {
    pub fn set_looping(&self, looping: bool) -> &Self {
        self.0.set_looping(looping);
        self
    }

    /// From 0 to 1, and there evenly in so many seconds.
    pub fn set_volume(&self, volume: f32, seconds: f32) -> &Self {
        self.0.set_volume(volume, seconds);
        self
    }

    /// From 0.25 to 4, and there evenly in so many seconds. 2 is an octave higher.
    pub fn set_speed(&self, speed: f32, seconds: f32) -> &Self {
        self.0.set_speed(speed, seconds);
        self
    }

    pub fn pause(&self) -> &Self {
        self.0.pause();
        self
    }

    pub fn resume(&self) -> &Self {
        self.0.resume();
        self
    }

    /// Fades out for so many seconds, and is over.
    pub fn stop(&self, seconds: f32) {
        self.0.stop(seconds);
    }

    /// Where in the sound it is, in seconds. `None` once it is over.
    pub fn position(&self) -> Option<f32> {
        self.0.position()
    }
}
