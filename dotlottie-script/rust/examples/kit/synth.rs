//! A small synthesizer, whose sounds are made once and then played. A script has no thread of
//! sound to make them on, so a worker makes them, while frames go on.

use std::f32::consts::TAU;

use dotlottie_script::*;

/// Samples a second.
pub const RATE: u32 = 44_100;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wave {
    Sine,
    Saw,
    Square,
    Triangle,
    Noise,
}

impl Message for Wave {
    fn write(&self, to: &mut Vec<u8>) {
        (*self as u8).write(to);
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        let all = [
            Self::Sine,
            Self::Saw,
            Self::Square,
            Self::Triangle,
            Self::Noise,
        ];

        all.get(usize::from(u8::read(from)?)).copied()
    }
}

message! {
    /// A sound that rings out.
    #[derive(Clone, Copy)]
    pub struct Tone {
        pub wave: Wave,
        /// In hertz, where it starts and where it goes.
        pub pitch: [f32; 2],
        pub loudness: f32,
        /// Seconds until it is as loud as it gets, and until it is nearly gone.
        pub attack: f32,
        pub length: f32,
        /// How much of what is high gets through, from 0 to 1.
        pub open: f32,
        /// From -1 at the left to 1 at the right.
        pub side: f32,
        /// Seconds until it starts.
        pub after: f32,
    }
}

impl Tone {
    pub const fn new(wave: Wave, pitch: f32, loudness: f32, length: f32) -> Self {
        Self {
            wave,
            pitch: [pitch; 2],
            loudness,
            attack: 0.003,
            length,
            open: 1.0,
            side: 0.0,
            after: 0.0,
        }
    }

    pub const fn gliding(self, to: f32) -> Self {
        Self {
            pitch: [self.pitch[0], to],
            ..self
        }
    }

    pub const fn swelling(self, attack: f32) -> Self {
        Self { attack, ..self }
    }

    pub const fn muffled(self, open: f32) -> Self {
        Self { open, ..self }
    }

    pub const fn at(self, side: f32) -> Self {
        Self { side, ..self }
    }

    pub const fn after(self, after: f32) -> Self {
        Self { after, ..self }
    }
}

impl Tone {
    /// Adds it to a sound of two sides. What is past the end is heard at its start, as in
    /// one that is played over and over.
    fn add(self, frames: &mut [[f32; 2]]) {
        let step = 1.0 / RATE as f32;
        let Self {
            wave,
            pitch: [from, to],
            loudness,
            attack,
            length,
            open,
            side,
            after,
        } = self;
        let [left, right] = [1.0 - side, 1.0 + side].map(|side| (side * 0.5).sqrt());
        let (mut low, mut phase, mut noise) = (0.0_f32, 0.0_f32, 1_u32);
        let first = (after * RATE as f32) as usize;
        for nth in 0..(length * RATE as f32) as usize {
            let time = nth as f32 * step;
            let along = time / length;
            // Most of the way to the second pitch in a third of the time.
            let pitch = to + (from - to) * (1.0 - along).powi(6);
            phase = (phase + pitch * step).fract();
            let raw = match wave {
                Wave::Sine => (phase * TAU).sin(),
                Wave::Triangle => 1.0 - 4.0 * (phase - 0.5).abs(),
                Wave::Saw => 2.0 * phase - 1.0 - smooth(phase, pitch * step),
                Wave::Square => {
                    let half = if phase < 0.5 { 1.0 } else { -1.0 };

                    half + smooth(phase, pitch * step) - smooth((phase + 0.5).fract(), pitch * step)
                }
                Wave::Noise => {
                    noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);

                    noise as i32 as f32 / i32::MAX as f32
                }
            };
            low += (raw - low) * open;
            let fade = (1.0 - along) * (1.0 - along);
            let sample = low * loudness * fade * (time / attack).min(1.0);
            let count = frames.len();
            let frame = &mut frames[(first + nth) % count];
            frame[0] += sample * left;
            frame[1] += sample * right;
        }
    }
}

/// What rounds off the jump of a saw at its start, so that it does not hiss.
fn smooth(phase: f32, step: f32) -> f32 {
    if phase < step {
        let t = phase / step;

        t + t - t * t - 1.0
    } else if phase > 1.0 - step {
        let t = (phase - 1.0) / step;

        t * t + t + t + 1.0
    } else {
        0.0
    }
}

/// An echo of many short ones.
pub struct Room {
    echoes: [Vec<f32>; 8],
    at: [usize; 8],
    soft: [f32; 8],
    /// How much of it is heard, and how long it goes on.
    wet: f32,
    stay: f32,
}

impl Room {
    pub fn new(wet: f32, stay: f32) -> Self {
        Self {
            echoes: [1557, 1617, 1491, 1422, 1277, 1356, 1188, 1116].map(|len| vec![0.0; len * 2]),
            at: [0; 8],
            soft: [0.0; 8],
            wet,
            stay,
        }
    }

    /// Puts the frames in the room.
    pub fn fill(&mut self, frames: &mut [[f32; 2]]) {
        for frame in frames {
            let given = (frame[0] + frame[1]) * 0.12;
            for (nth, echo) in self.echoes.iter_mut().enumerate() {
                let heard = echo[self.at[nth]];
                self.soft[nth] += (heard - self.soft[nth]) * 0.35;
                echo[self.at[nth]] = given + self.soft[nth] * self.stay;
                self.at[nth] = (self.at[nth] + 1) % echo.len();
                let sign = if nth & 2 == 0 { 1.0 } else { -1.0 };
                frame[nth & 1] += heard * self.wet * sign;
            }
        }
    }
}

/// The pitch of a note, by how many half tones it is above the A of 440.
pub fn note(half_tones: f32) -> f32 {
    440.0 * (half_tones / 12.0).exp2()
}

message! {
    /// A sound that is to be made: some tones, in a room.
    pub struct Take {
        pub tones: Vec<Tone>,
        pub seconds: f32,
        /// What [`Room::new`] is given.
        pub room: [f32; 2],
        /// Whether it is played over and over, with no gap to be heard.
        pub is_loop: bool,
    }
}

impl Take {
    /// One that rings out in a room of its own.
    pub fn once(room: [f32; 2], tones: Vec<Tone>) -> Self {
        const ECHO: f32 = 1.2;
        let end = tones.iter().map(|tone| tone.after + tone.length);

        Self {
            seconds: end.fold(0.0, f32::max) + ECHO,
            tones,
            room,
            is_loop: false,
        }
    }

    pub fn looping(seconds: f32, room: [f32; 2], tones: Vec<Tone>) -> Self {
        Self {
            tones,
            seconds,
            room,
            is_loop: true,
        }
    }

    pub fn make(&self) -> Vec<[f32; 2]> {
        let mut frames = vec![[0.0; 2]; (self.seconds * RATE as f32) as usize];
        for tone in &self.tones {
            tone.add(&mut frames);
        }
        let mut room = Room::new(self.room[0], self.room[1]);
        if self.is_loop {
            // What echoes at its start is of its end.
            let echo = frames.len().min(2 * RATE as usize);
            room.fill(&mut frames[frames.len() - echo..].to_vec());
        }
        room.fill(&mut frames);

        frames
    }
}

/// Makes the sounds in the worker.
#[derive(Default)]
pub struct Maker;

impl Work for Maker {
    type Message = Take;
    type Answer = Vec<f32>;

    fn message(&mut self, take: Take) -> Vec<f32> {
        take.make().into_flattened()
    }
}

/// The sounds of a script, by the order they were asked for in. One that is not made yet is
/// not heard. `W` makes them: samples of two sides, [`RATE`] of each in a second.
pub struct Sounds<W = Maker> {
    maker: Option<Worker<W>>,
    made: Vec<Sound>,
}

impl<W: Work<Answer = Vec<f32>>> Sounds<W> {
    pub fn make(takes: &[W::Message]) -> Self {
        let maker = Worker::new();
        for take in takes {
            maker.post(take);
        }

        Self {
            maker: Some(maker),
            made: Vec::new(),
        }
    }

    /// Takes what was made since. To be called in each `update`.
    pub fn update(&mut self) {
        let Some(maker) = &self.maker else {
            return;
        };
        // One in a frame, as each is some megabytes to copy.
        if let Some(samples) = maker.poll() {
            self.made.push(Sound::from_samples(RATE, true, &samples));
        }
        if !maker.is_busy() {
            self.maker = None;
        }
    }

    /// Plays one, as loud as that, if it is there.
    pub fn play(&self, nth: usize, volume: f32, delay: f32) -> Option<Playback> {
        let playback = self.made.get(nth)?.play_in(delay);
        playback.set_volume(volume, 0.0);

        Some(playback)
    }
}
