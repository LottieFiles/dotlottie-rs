//! The game's sounds.

use dotlottie_script::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cue {
    Kick,
    Bounce,
    Thud,
    Boost,
    Jump,
    Dodge,
    Land,
    Horn,
    Crowd,
    Whistle,
    Beep,
    Go,
    Pickup,
    Charge,
    Wreck,
    Tick,
    Select,
    Feat,
    Win,
    Lose,
}

const FILES: [&str; 20] = [
    "kick.wav",
    "bounce.wav",
    "thud.wav",
    "boost.wav",
    "jump.wav",
    "dodge.wav",
    "land.wav",
    "horn.wav",
    "crowd.wav",
    "whistle.wav",
    "beep.wav",
    "go.wav",
    "pickup.wav",
    "charge.wav",
    "wreck.wav",
    "tick.wav",
    "select.wav",
    "feat.wav",
    "win.wav",
    "lose.wav",
];

pub struct Audio {
    sounds: Vec<Option<Sound>>,
    pub on: bool,
}

impl Audio {
    pub fn new() -> Self {
        Self {
            sounds: FILES.iter().map(|name| Sound::load(name)).collect(),
            on: true,
        }
    }

    pub fn play(&self, cue: Cue, volume: f32, rate: f32) {
        if !self.on || volume <= 0.01 {
            return;
        }
        if let Some(sound) = self.sounds[cue as usize] {
            sound.play_with(volume.min(1.0), rate);
        }
    }

    /// How loud something at `distance` from the listener is.
    pub fn near(distance: f32) -> f32 {
        (1.0 - distance / 1900.0).clamp(0.12, 1.0)
    }
}
