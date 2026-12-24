//! What is heard.

use dotlottie_script::{Playback, Random, Sound};

/// Seconds until the music begins anew, over what rings on of the last time.
const ROUND: f32 = 16.0 * 4.0 * 60.0 / 104.0;

struct Kind {
    sounds: Vec<Sound>,
    /// How long until it may be heard again.
    waits: f32,
}

pub struct Sounds {
    kinds: Vec<Kind>,
    music: Option<Sound>,
    wind: Option<Playback>,
    dark: Option<Playback>,
    until: f32,
    dice: Random,
}

#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Heard {
    Step,
    Knock,
    Chime,
    Jump,
    Flip,
    Land,
    Roll,
    Crash,
    Glass,
    Flap,
    Wings,
    /// The lamp goes out.
    Out,
    /// The beacon catches.
    Beacon,
    /// All of a string is lit.
    Whole,
    Tick,
}

const NAMES: [(&str, usize); 15] = [
    ("step", 4),
    ("knock", 3),
    ("chime", 8),
    ("jump", 1),
    ("flip", 1),
    ("land", 1),
    ("roll", 1),
    ("crash", 1),
    ("glass", 1),
    ("flap", 1),
    ("wings", 1),
    ("out", 1),
    ("beacon", 1),
    ("whole", 1),
    ("tick", 1),
];

impl Sounds {
    pub fn new() -> Self {
        let load = |(name, count): (&str, usize)| {
            let of = |nth| if count == 1 { format!("{name}.wav") } else { format!("{name}-{nth}.wav") };

            Kind { sounds: (0..count).filter_map(|nth| Sound::load(&of(nth))).collect(), waits: 0.0 }
        };

        Self { kinds: NAMES.map(load).into(), music: Sound::load("music.mp3"), wind: None, dark: None, until: 0.0, dice: Random::new(5) }
    }

    /// The music, the wind that is stronger the faster it goes, and the dark by how near it is.
    pub fn step(&mut self, delta: f32, speed: f32, pace: f32, dark: f32) {
        self.kinds.iter_mut().for_each(|kind| kind.waits -= delta);
        self.until -= delta;
        if self.until <= 0.0 {
            self.until += ROUND;
            if let Some(music) = &self.music {
                music.play().set_volume(0.55, 0.0);
            }
        }
        for (playing, name) in [(&mut self.wind, "wind.wav"), (&mut self.dark, "dark.wav")] {
            if playing.is_none() {
                *playing = Sound::load(name).map(|sound| sound.play());
                if let Some(playing) = playing {
                    playing.set_looping(true).set_volume(0.0, 0.0);
                }
            }
        }
        if let Some(own) = &self.dark {
            own.set_volume(0.85 * dark, 0.12);
        }
        if let Some(wind) = &self.wind {
            wind.set_volume((0.14 + 0.05 * speed).min(0.75), 0.2).set_speed(if pace < 0.8 { 0.7 } else { 1.0 }, 0.15);
        }
    }

    /// `nth` is which of them, if it matters.
    pub fn play(&mut self, heard: Heard, volume: f32, nth: Option<usize>) {
        let kind = &mut self.kinds[heard as usize];
        if kind.sounds.is_empty() || kind.waits > 0.0 || volume < 0.02 {
            return;
        }
        kind.waits = if matches!(heard, Heard::Knock) { 0.05 } else { 0.03 };
        let any = (self.dice.unit() * kind.sounds.len() as f32) as usize;
        let sound = &kind.sounds[nth.unwrap_or(any) % kind.sounds.len()];
        let speed = if nth.is_some() { 1.0 } else { self.dice.between(0.92, 1.09) };
        sound.play().set_volume(volume.min(1.0), 0.0).set_speed(speed, 0.0);
    }
}
