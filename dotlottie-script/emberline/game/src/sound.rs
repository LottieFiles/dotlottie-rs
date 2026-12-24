//! What is heard.

use dotlottie_script::{Playback, Random, Sound};
use emberline_art::sound::{DARK, MUSIC, RATE, WIND};

use crate::studio::Heard as Came;

/// Seconds until the music begins anew, over what rings on of the last time.
const ROUND: f32 = 16.0 * 4.0 * 60.0 / 104.0;

struct Kind {
    sounds: Vec<Option<Sound>>,
    /// How long until it may be heard again.
    waits: f32,
}

pub struct Sounds {
    /// By `Heard`, and after that those that go on all the time.
    kinds: Vec<Kind>,
    wind: Option<Playback>,
    dark: Option<Playback>,
    until: f32,
    dice: Random,
}

/// In the order of `ALL`.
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

impl Sounds {
    pub fn new() -> Self {
        let kinds = (0..=MUSIC).map(|_| Kind { sounds: Vec::new(), waits: 0.0 }).collect();

        Self { kinds, wind: None, dark: None, until: 0.0, dice: Random::new(5) }
    }

    /// Has one be heard from now on.
    pub fn keep(&mut self, came: Came) {
        let sounds = &mut self.kinds[came.what].sounds;
        // Those of a kind come in any order.
        while sounds.len() <= came.nth {
            sounds.push(None);
        }
        sounds[came.nth] = Some(Sound::from_samples(RATE as u32, came.what == MUSIC, &came.samples));
    }

    /// The music, the wind that is stronger the faster it goes, and the dark by how near it is.
    pub fn step(&mut self, delta: f32, speed: f32, pace: f32, dark: f32) {
        self.kinds.iter_mut().for_each(|kind| kind.waits -= delta);
        self.until -= delta;
        let of = |what: usize| self.kinds[what].sounds.first().and_then(Option::as_ref);
        if let Some(music) = of(MUSIC).filter(|_| self.until <= 0.0) {
            self.until = ROUND + self.until.max(-0.1);
            music.play().set_volume(0.55, 0.0);
        }
        for (playing, what) in [(&mut self.wind, WIND), (&mut self.dark, DARK)] {
            if playing.is_none() {
                *playing = of(what).map(Sound::play);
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
        let Some(sound) = &kind.sounds[nth.unwrap_or(any) % kind.sounds.len()] else { return };
        let speed = if nth.is_some() { 1.0 } else { self.dice.between(0.92, 1.09) };
        sound.play().set_volume(volume.min(1.0), 0.0).set_speed(speed, 0.0);
    }
}
