use crate::raw::dotlottie::script::audio;

pub struct Sound(audio::Sound);

impl Sound {
    pub fn load(asset: &str) -> Option<Self> {
        audio::Sound::load(asset).map(Self)
    }

    pub fn from_samples(rate: u32, stereo: bool, samples: &[f32]) -> Self {
        Self(audio::Sound::from_samples(rate, stereo, samples))
    }

    pub fn play(&self) -> Playback {
        Playback(self.0.play(0.0))
    }
}

pub struct Playback(audio::Playback);

impl Playback {
    pub fn set_looping(&self, looping: bool) -> &Self {
        self.0.set_looping(looping);
        self
    }

    pub fn set_volume(&self, volume: f32, seconds: f32) -> &Self {
        self.0.set_volume(volume, seconds);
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

    pub fn stop(&self, seconds: f32) {
        self.0.stop(seconds);
    }

    pub fn position(&self) -> Option<f32> {
        self.0.position()
    }
}
