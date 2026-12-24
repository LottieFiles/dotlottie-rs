//! The sounds, which a worker makes as the title is there.

use std::f32::consts::TAU;

use dotlottie_script::*;

use super::kit::synth::Sounds;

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

const CUES: u8 = Cue::Lose as u8 + 1;

pub struct Audio {
    sounds: Sounds<Foley>,
    pub on: bool,
}

impl Audio {
    pub fn new() -> Self {
        Self {
            sounds: Sounds::make(&Vec::from_iter(0..CUES)),
            on: true,
        }
    }

    /// Takes the sounds that were made since.
    pub fn update(&mut self) {
        self.sounds.update();
    }

    pub fn play(&self, cue: Cue, volume: f32, speed: f32) {
        if !self.on || volume <= 0.01 {
            return;
        }
        if let Some(playback) = self.sounds.play(cue as usize, volume, 0.0) {
            playback.set_speed(speed, 0.0);
        }
    }

    /// How loud something at `distance` from the listener is.
    pub fn near(distance: f32) -> f32 {
        (1.0 - distance / 1900.0).clamp(0.12, 1.0)
    }
}

/// Makes them, each by its number.
#[derive(Default)]
struct Foley;

impl Work for Foley {
    type Message = u8;
    type Answer = Vec<f32>;

    fn message(&mut self, cue: u8) -> Vec<f32> {
        let Take(samples) = take(cue);
        // Twice as many as there are, for each of two sides.
        let next = samples.iter().skip(1).chain([&0.0]);
        let pairs = samples.iter().zip(next);

        pairs
            .flat_map(|(&one, &next)| {
                let middle = (one + next) * 0.5;

                [one, one, middle, middle]
            })
            .collect()
    }
}

/// Samples a second, which is half as many as the synthesizer has.
const RATE: f32 = 22_050.0;

/// Some samples, on the way to a sound.
struct Take(Vec<f32>);

fn count(seconds: f32) -> usize {
    (seconds * RATE) as usize
}

const SINE: fn(f32) -> f32 = |phase| (phase * TAU).sin();
const SAW: fn(f32) -> f32 = |phase| 2.0 * phase - 1.0;
const SQUARE: fn(f32) -> f32 = |phase| if phase < 0.5 { 1.0 } else { -1.0 };

/// A tone that slides from one pitch to another and dies away.
fn sweep(seconds: f32, pitch: [f32; 2], decay: f32, wave: fn(f32) -> f32) -> Take {
    let [from, to] = pitch;
    let all = count(seconds);
    let mut phase = 0.0_f32;
    let sample = |nth: usize| {
        phase = (phase + (from + (to - from) * nth as f32 / all as f32) / RATE).fract();

        wave(phase) * (-decay * nth as f32 / RATE).exp()
    };

    Take((0..all).map(sample).collect())
}

/// A hiss, which is duller the less it keeps of what is high.
fn noise(seconds: f32, keep: f32, decay: f32, seed: u32) -> Take {
    let mut random = Random::new(seed * 7_919);
    let sample = |nth: usize| random.between(-1.0, 1.0) * (-decay * nth as f32 / RATE).exp();

    Take((0..count(seconds)).map(sample).collect()).dulled(keep)
}

impl Take {
    fn with(mut self, Self(other): Self) -> Self {
        self.0.resize(self.0.len().max(other.len()), 0.0);
        for (sample, more) in self.0.iter_mut().zip(other) {
            *sample += more;
        }
        self
    }

    fn times(mut self, change: impl Fn(f32) -> f32) -> Self {
        for (nth, sample) in self.0.iter_mut().enumerate() {
            *sample *= change(nth as f32 / RATE);
        }
        self
    }

    fn after(mut self, seconds: f32) -> Self {
        self.0.splice(0..0, vec![0.0; count(seconds)]);
        self
    }

    /// Fades in and out, in so many seconds.
    fn shaped(self, rise: f32, fall: f32) -> Self {
        let end = self.0.len() as f32 / RATE;

        self.times(|time| (time / rise).min((end - time) / fall).min(1.0))
    }

    fn dulled(mut self, keep: f32) -> Self {
        let mut last = 0.0;
        for sample in &mut self.0 {
            last += (*sample - last) * keep;
            *sample = last;
        }
        self
    }

    /// Has its highest be that high.
    fn peaking(self, level: f32) -> Self {
        let peak = self.0.iter().fold(1e-6, |peak: f32, it| peak.max(it.abs()));

        self.times(|_| level / peak)
    }
}

fn trill(seconds: f32) -> Take {
    // The pitch of a pea that rattles in a whistle.
    let phase = |time: f32| 2150.0 * time - 120.0 / (TAU * 34.0) * (TAU * 34.0 * time).cos();
    let samples = (0..count(seconds)).map(|nth| SINE(phase(nth as f32 / RATE).rem_euclid(1.0)));

    Take(samples.collect()).shaped(0.01, 0.04)
}

fn tune(notes: &[[f32; 3]], wave: fn(f32) -> f32) -> Take {
    let mut all = Take(Vec::new());
    for &[start, pitch, seconds] in notes {
        let low = sweep(seconds, [pitch; 2], 3.0, wave).shaped(0.01, 0.08);
        let high = sweep(seconds, [pitch * 2.0; 2], 6.0, SINE).times(|_| 0.3);
        all = all.with(low.with(high).after(start));
    }

    all.dulled(0.5)
}

const ALL: [Cue; CUES as usize] = {
    use Cue::*;

    [
        Kick, Bounce, Thud, Boost, Jump, Dodge, Land, Horn, Crowd, Whistle, Beep, Go, Pickup,
        Charge, Wreck, Tick, Select, Feat, Win, Lose,
    ]
};

fn take(cue: u8) -> Take {
    let (take, level) = match ALL[usize::from(cue) % ALL.len()] {
        Cue::Kick => {
            let click = noise(0.03, 0.8, 90.0, 1).times(|_| 0.5);

            (sweep(0.16, [190.0, 55.0], 22.0, SINE).with(click), 0.85)
        }
        Cue::Bounce => (sweep(0.12, [150.0, 80.0], 30.0, SINE), 0.6),
        Cue::Thud => {
            let crunch = noise(0.12, 0.25, 30.0, 2).times(|_| 0.9);

            (sweep(0.2, [95.0, 45.0], 18.0, SINE).with(crunch), 0.85)
        }
        Cue::Boost => {
            let air = noise(0.34, 0.5, 0.0, 3).dulled(0.35);

            (air.shaped(0.06, 0.2), 0.5)
        }
        Cue::Jump => (sweep(0.13, [300.0, 640.0], 14.0, SINE), 0.5),
        Cue::Dodge => {
            let tone = sweep(0.18, [520.0, 240.0], 12.0, SINE).times(|_| 0.5);

            (noise(0.2, 0.4, 6.0, 4).shaped(0.02, 0.12).with(tone), 0.6)
        }
        Cue::Land => (noise(0.1, 0.18, 40.0, 5), 0.6),
        Cue::Horn => {
            let pipes = [196.0, 247.0, 294.0, 392.0].map(|pitch| [pitch, pitch * 1.004]);
            let horn = pipes.into_iter().fold(Take(Vec::new()), |horn, pitch| {
                horn.with(sweep(1.5, pitch, 0.0, SAW))
            });

            (horn.dulled(0.22).shaped(0.04, 0.35), 0.8)
        }
        Cue::Crowd => {
            let ripple = |time: f32| 0.75 + 0.25 * SINE(7.0 * time) * SINE(1.3 * time);
            let roar = noise(2.8, 0.16, 0.0, 6).shaped(0.35, 1.4).times(ripple);
            let hiss = noise(2.8, 0.6, 0.0, 7).shaped(0.4, 1.6);

            (roar.with(hiss.times(|_| 0.12)), 0.8)
        }
        Cue::Whistle => (trill(0.22).with(trill(0.6).after(0.3)), 0.5),
        Cue::Beep => {
            let tone = sweep(0.13, [660.0; 2], 0.0, SQUARE);

            (tone.shaped(0.005, 0.03), 0.35)
        }
        Cue::Go => (sweep(0.4, [990.0; 2], 4.0, SQUARE).shaped(0.005, 0.1), 0.4),
        Cue::Pickup => (sweep(0.1, [880.0, 1320.0], 16.0, SINE), 0.45),
        Cue::Charge => {
            let second = sweep(0.12, [880.0; 2], 14.0, SINE).after(0.08);
            let third = sweep(0.22, [1320.0; 2], 9.0, SINE).after(0.16);
            let first = sweep(0.12, [660.0; 2], 14.0, SINE);

            (first.with(second).with(third), 0.5)
        }
        Cue::Wreck => {
            let crash = noise(0.8, 0.5, 6.0, 8).dulled(0.3);
            let boom = sweep(0.6, [80.0, 32.0], 5.0, SINE);
            let crack = noise(0.05, 1.0, 60.0, 9).times(|_| 0.6);

            (crash.with(boom).with(crack), 0.9)
        }
        Cue::Tick => (sweep(0.035, [1200.0; 2], 60.0, SINE), 0.35),
        Cue::Select => (sweep(0.09, [700.0, 1050.0], 18.0, SINE), 0.45),
        Cue::Feat => {
            let second = sweep(0.26, [1320.0; 2], 8.0, SINE).after(0.09);

            (sweep(0.14, [990.0; 2], 12.0, SINE).with(second), 0.5)
        }
        Cue::Win => {
            let notes = [
                [0.0, 523.0, 0.16],
                [0.15, 659.0, 0.16],
                [0.3, 784.0, 0.16],
                [0.45, 1047.0, 0.7],
                [0.45, 659.0, 0.7],
            ];

            (tune(&notes, SQUARE), 0.5)
        }
        Cue::Lose => {
            let notes = [[0.0, 392.0, 0.3], [0.28, 330.0, 0.3], [0.56, 262.0, 0.8]];

            (tune(&notes, SAW), 0.5)
        }
    };

    take.peaking(level)
}
