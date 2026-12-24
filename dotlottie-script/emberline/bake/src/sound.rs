//! All that is heard, made from noise and plucked strings.

use std::f32::consts::TAU;

const RATE: usize = 32_000;

struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;

        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    fn unit(&mut self) -> f32 {
        self.next() * 0.5 + 0.5
    }
}

/// Lets through what is about a pitch.
#[derive(Default)]
struct Band {
    low: f32,
    band: f32,
}

impl Band {
    fn pass(&mut self, input: f32, pitch: f32, sharp: f32) -> [f32; 3] {
        let f = 2.0 * (std::f32::consts::PI * (pitch / RATE as f32).min(0.16)).sin();
        self.low += f * self.band;
        let high = input - self.low - self.band / sharp;
        self.band += f * high;

        [self.low, self.band, high]
    }
}

fn make(seconds: f32, mut at: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..(seconds * RATE as f32) as usize).map(|nth| at(nth as f32 / RATE as f32)).collect()
}

fn mix(into: &mut [f32], sound: &[f32], at: f32, by: f32) {
    let start = (at * RATE as f32) as usize;
    for (to, from) in into.iter_mut().skip(start).zip(sound) {
        *to += from * by;
    }
}

/// A string that is plucked: noise that goes round and gets softer.
fn pluck(pitch: f32, seconds: f32, bright: f32, seed: u32) -> Vec<f32> {
    let mut noise = Noise(seed);
    let long = RATE as f32 / pitch;
    let whole = long.floor() as usize;
    let part = long - whole as f32;
    let mut soft = 0.0;
    let mut ring: Vec<f32> = (0..whole + 1)
        .map(|_| {
            soft += (noise.next() - soft) * bright;
            soft
        })
        .collect();
    let keep = 0.5_f32.powf(1.0 / (pitch * seconds * 0.42));
    let (mut nth, mut last) = (0, 0.0);
    let count = ring.len();

    make(seconds, |t| {
        let now = ring[nth];
        let next = ring[(nth + 1) % count];
        let out = now + (next - now) * part * 0.5;
        ring[nth] = (out * 0.5 + last * 0.5) * keep;
        last = out;
        nth = (nth + 1) % count;

        out * (1.0 - (-t * 900.0).exp()) * (1.0 - t / seconds).max(0.0).sqrt()
    })
}

/// A room, or a wide place: echoes that run into each other.
fn wide(sound: &[f32], seconds: f32, wet: f32) -> Vec<f32> {
    let tail = (seconds * RATE as f32) as usize;
    let dry: Vec<f32> = sound.iter().copied().chain(std::iter::repeat_n(0.0, tail)).collect();
    let mut out = vec![0.0; dry.len()];
    for (nth, long) in [1423, 1601, 1867, 2053, 2251, 2399].into_iter().enumerate() {
        let keep = 0.001_f32.powf(long as f32 / (seconds * RATE as f32));
        let mut ring = vec![0.0; long];
        let mut soft = 0.0;
        for (at, (to, from)) in out.iter_mut().zip(&dry).enumerate() {
            let back: f32 = ring[at % long];
            soft += (back - soft) * 0.42;
            ring[at % long] = from + soft * keep;
            *to += back * if nth % 2 == 0 { 0.17 } else { -0.17 };
        }
    }
    for long in [347, 113] {
        let mut ring = vec![0.0; long];
        for (at, to) in out.iter_mut().enumerate() {
            let back: f32 = ring[at % long];
            let input = *to + back * 0.6;
            ring[at % long] = input;
            *to = back - input * 0.6;
        }
    }

    out.iter().zip(&dry).map(|(wet_, dry)| dry + wet_ * wet).collect()
}

fn hit(t: f32, fast: f32) -> f32 {
    (1.0 - (-t * 1400.0).exp()) * (-t * fast).exp()
}

fn step(seed: u32) -> Vec<f32> {
    let mut noise = Noise(seed * 7919 + 13);
    let (mut body, mut grit) = (Band::default(), Band::default());
    let pitch = 78.0 + 9.0 * noise.unit();
    let gravel = 1700.0 + 900.0 * noise.unit();

    make(0.20, |t| {
        let from = noise.next();
        let thud = (TAU * (pitch * t + 1.6 * (1.0 - (-t * 60.0).exp()))).sin() * hit(t, 42.0);
        let sole = body.pass(from, 420.0, 1.2)[0] * hit(t, 60.0);
        let scrape = grit.pass(from, gravel, 1.4)[1] * (hit(t, 75.0) + 0.45 * hit((t - 0.045).max(0.0), 48.0));

        thud * 0.62 + sole * 0.5 + scrape * 0.30
    })
}

fn swish(seconds: f32, from: f32, to: f32, seed: u32) -> Vec<f32> {
    let mut noise = Noise(seed);
    let mut band = Band::default();

    make(seconds, |t| {
        let part = t / seconds;
        let swell = (part * std::f32::consts::PI).sin().powi(2);
        let pitch = from + (to - from) * (part * std::f32::consts::PI).sin();

        band.pass(noise.next(), pitch, 1.8)[1] * swell * 0.7
    })
}

fn land() -> Vec<f32> {
    let mut noise = Noise(99);
    let (mut low, mut grit) = (Band::default(), Band::default());

    make(0.42, |t| {
        let from = noise.next();
        let thud = (TAU * (54.0 * t + 1.9 * (1.0 - (-t * 38.0).exp()))).sin() * hit(t, 17.0);

        thud * 0.95 + low.pass(from, 300.0, 1.0)[0] * hit(t, 34.0) * 0.8 + grit.pass(from, 2100.0, 1.2)[1] * hit(t, 21.0) * 0.20
    })
}

fn roll() -> Vec<f32> {
    let mut out = vec![0.0; (0.75 * RATE as f32) as usize];
    for (at, by, seed) in [(0.0, 0.9, 3), (0.13, 0.6, 5), (0.27, 0.75, 7), (0.42, 0.5, 9)] {
        mix(&mut out, &step(seed), at, by);
    }
    mix(&mut out, &swish(0.6, 500.0, 1300.0, 77), 0.02, 0.8);

    out
}

fn crash() -> Vec<f32> {
    let mut out = vec![0.0; (0.8 * RATE as f32) as usize];
    mix(&mut out, &land(), 0.0, 1.1);
    mix(&mut out, &land(), 0.16, 0.5);
    for (at, by, seed) in [(0.05, 0.8, 21), (0.23, 0.6, 22), (0.35, 0.5, 23)] {
        mix(&mut out, &step(seed), at, by);
    }

    out
}

fn knock(seed: u32) -> Vec<f32> {
    let mut noise = Noise(seed * 31 + 5);
    let base = 170.0 + 70.0 * noise.unit();
    let parts: Vec<_> = [1.0, 2.31, 3.87, 5.4].iter().map(|by| (base * by * (0.97 + 0.06 * noise.unit()), 24.0 + 16.0 * by)).collect();
    let mut soft = Band::default();

    make(0.24, |t| {
        let ring: f32 = parts.iter().enumerate().map(|(nth, (pitch, fast))| (TAU * pitch * t).sin() * hit(t, *fast) / (1.0 + nth as f32)).sum();

        ring * 0.55 + soft.pass(noise.next(), 900.0, 1.0)[0] * hit(t, 90.0) * 0.5
    })
}

fn glass() -> Vec<f32> {
    let mut noise = Noise(4242);
    let mut out = vec![0.0; (1.5 * RATE as f32) as usize];
    let mut high = Band::default();
    let burst = make(0.35, |t| high.pass(noise.next(), 4300.0, 1.0)[2] * hit(t, 19.0) * 0.6);
    mix(&mut out, &burst, 0.0, 0.8);
    let mut noise = Noise(777);
    for _ in 0..46 {
        let at = noise.unit().powi(2) * 1.05;
        let pitch = 2100.0 + 6200.0 * noise.unit();
        let (fast, by) = (16.0 + 46.0 * noise.unit(), (0.05 + 0.16 * noise.unit()) * (1.2 - at));
        let other = pitch * (1.42 + 0.2 * noise.unit());
        let ting = make(0.3, |t| ((TAU * pitch * t).sin() + 0.5 * (TAU * other * t).sin()) * hit(t, fast));
        mix(&mut out, &ting, at, by);
    }

    out
}

fn flap(seed: u32) -> Vec<f32> {
    let mut noise = Noise(seed);
    let mut band = Band::default();

    make(0.5, |t| {
        let beat = (0.5 + 0.5 * (TAU * 13.0 * t * (1.0 - 0.4 * t)).sin()).powi(3);

        band.pass(noise.next(), 520.0 + 500.0 * beat, 1.1)[1] * beat * (1.0 - t / 0.5) * 0.9
    })
}

fn wings() -> Vec<f32> {
    let mut noise = Noise(31337);
    let mut out = vec![0.0; (1.6 * RATE as f32) as usize];
    for bird in 0..8 {
        let mut band = Band::default();
        let (rate, off, tone) = (11.0 + 4.0 * noise.unit(), noise.unit(), 900.0 + 900.0 * noise.unit());
        let one = make(1.2, |t| {
            let beat = (0.5 + 0.5 * (TAU * (rate * t + off)).sin()).powi(6);

            band.pass(noise.next(), tone, 1.5)[1] * beat * (1.0 - t / 1.2).powi(2)
        });
        mix(&mut out, &one, bird as f32 * 0.045, 0.34);
    }

    out
}

/// A lantern that catches: a soft breath of fire, and a small bell.
fn chime(nth: usize) -> Vec<f32> {
    // Up a scale that has no wrong notes.
    const SCALE: [f32; 8] = [0.0, 3.0, 5.0, 7.0, 10.0, 12.0, 15.0, 17.0];

    let pitch = 587.33 * 2.0_f32.powf(SCALE[nth] / 12.0);
    let mut noise = Noise(500 + nth as u32);
    let mut fire = Band::default();
    let bell = make(0.9, |t| {
        let wobble = 0.8 * (TAU * pitch * 2.76 * t).sin() * hit(t, 13.0);
        let tone = (TAU * pitch * t + wobble).sin() * hit(t, 5.2) + 0.35 * (TAU * pitch * 2.0 * t).sin() * hit(t, 8.0);
        let breath = fire.pass(noise.next(), 380.0 + 600.0 * (-t * 9.0).exp(), 0.9)[0] * hit(t, 9.0);

        tone * 0.34 + breath * 0.42
    });

    wide(&bell, 1.1, 0.5)
}

fn wind(seconds: f32) -> Vec<f32> {
    let mut noise = Noise(8080);
    let (mut low, mut high) = (Band::default(), Band::default());
    let own = make(seconds + 2.0, |t| {
        let gust = 0.5 + 0.28 * (t * TAU / seconds * 2.0).sin() + 0.22 * (t * TAU / seconds * 5.0 + 1.0).sin();
        let from = noise.next();

        low.pass(from, 260.0 + 220.0 * gust, 1.3)[0] * 0.10 + high.pass(from, 900.0 + 700.0 * gust, 2.2)[1] * 0.022 * gust
    });
    // Its end goes over into its start.
    let count = (seconds * RATE as f32) as usize;
    let over = own.len() - count;

    (0..count)
        .map(|nth| {
            let t = (nth as f32 / over as f32).min(1.0);
            let end = own.get(count + nth).copied().unwrap_or(0.0);

            own[nth] * t.sqrt() + end * (1.0 - t).sqrt()
        })
        .collect()
}

/// A low breath that comes and goes, and a heart below it. Its end goes over into its start, as
/// all in it goes round in whole numbers.
fn dark(seconds: f32) -> Vec<f32> {
    let mut noise = Noise(666);
    let (mut low, mut mid) = (Band::default(), Band::default());
    let own = make(seconds + 1.0, |t| {
        let breath = 0.5 - 0.5 * (t * TAU / seconds * 4.0).cos();
        let from = noise.next();
        let beat = (t * 8.0 / seconds * 1.0).fract() * seconds / 8.0;
        let heart = [0.0, 0.26].map(|at| if beat < at { 0.0 } else { (TAU * (46.0 * (beat - at) + 0.9 * (1.0 - (-(beat - at) * 40.0).exp()))).sin() * hit(beat - at, 15.0) });

        low.pass(from, 95.0 + 50.0 * breath, 2.4)[0] * (0.25 + 0.75 * breath) * 0.30 + mid.pass(from, 330.0 + 240.0 * breath, 3.0)[1] * breath * 0.035 + (heart[0] + 0.7 * heart[1]) * 0.42
    });
    let count = (seconds * RATE as f32) as usize;
    let over = own.len() - count;

    (0..count)
        .map(|nth| {
            let t = (nth as f32 / over as f32).min(1.0);

            own[nth] * t.sqrt() + own.get(count + nth).copied().unwrap_or(0.0) * (1.0 - t).sqrt()
        })
        .collect()
}

/// A flame that is blown out: a breath, and a tone that sinks.
fn out() -> Vec<f32> {
    let mut noise = Noise(31);
    let mut band = Band::default();
    let own = make(1.3, |t| {
        let breath = band.pass(noise.next(), 1500.0 * (-t * 3.4).exp() + 180.0, 1.3)[1] * hit(t, 5.0);
        let sinks = (TAU * (150.0 * t - 42.0 * t * t)).sin() * hit(t, 3.2);

        breath * 0.55 + sinks * 0.45
    });

    wide(&own, 1.6, 0.45)
}

/// The fire takes the whole bowl, and a chord rises from it.
fn beacon() -> Vec<f32> {
    let mut noise = Noise(4242);
    let (mut low, mut high) = (Band::default(), Band::default());
    let mut own = make(3.6, |t| {
        let from = noise.next();
        let rush = (1.0 - (-t * 9.0).exp()) * (-t * 1.5).exp();
        let crackle = if from > 0.9985 { 1.0 } else { 0.0 };
        let boom = (TAU * (58.0 * t + 2.4 * (1.0 - (-t * 20.0).exp()))).sin() * hit(t, 4.0);

        low.pass(from, 260.0 + 900.0 * rush, 1.1)[0] * rush * 0.55 + high.pass(crackle, 2600.0, 2.0)[1] * 0.5 * (-t * 0.7).exp() + boom * 0.6
    });
    for (nth, half) in [0.0, 7.0, 12.0, 16.0, 19.0, 24.0].into_iter().enumerate() {
        let pitch = 146.83 * 2.0_f32.powf(half / 12.0);
        mix(&mut own, &pluck(pitch, 3.0, 0.62, 900 + nth as u32), 0.10 + 0.085 * nth as f32, 0.5);
    }

    wide(&own, 1.8, 0.4)
}

/// Three bells at once, up.
fn whole() -> Vec<f32> {
    let mut own = vec![0.0; (1.5 * RATE as f32) as usize];
    for (nth, which) in [2, 5, 7].into_iter().enumerate() {
        mix(&mut own, &chime(which), 0.07 * nth as f32, 0.7);
    }

    own
}

fn tick() -> Vec<f32> {
    make(0.12, |t| (TAU * 880.0 * t).sin() * hit(t, 60.0) * 0.6 + (TAU * 1320.0 * t).sin() * hit(t, 90.0) * 0.3)
}

/// Strings over a warm ground, and a hand on a drum. As long as `BARS`, and then what rings on.
fn music() -> [Vec<f32>; 2] {
    const BEAT: f32 = 60.0 / 104.0;
    const BARS: usize = 16;

    let note = |half: f32| 146.83 * 2.0_f32.powf(half / 12.0);
    // D minor, B flat, F, C; then G minor, D minor, B flat, A.
    let chords: [[f32; 4]; 8] = [
        [0.0, 7.0, 12.0, 15.0],
        [-4.0, 3.0, 12.0, 15.0],
        [-9.0, 3.0, 10.0, 15.0],
        [-2.0, 5.0, 10.0, 14.0],
        [-7.0, 5.0, 8.0, 15.0],
        [0.0, 7.0, 10.0, 15.0],
        [-4.0, 3.0, 8.0, 14.0],
        [-5.0, 7.0, 11.0, 14.0],
    ];
    // In the second half there is a tune: beat, note, how loud.
    let tune: [(f32, f32, f32); 26] = [
        (0.0, 24.0, 0.9), (1.5, 22.0, 0.7), (2.0, 19.0, 0.8), (3.5, 15.0, 0.6),
        (4.0, 19.0, 0.9), (6.0, 20.0, 0.7), (6.5, 19.0, 0.6), (7.0, 15.0, 0.7),
        (8.0, 17.0, 0.9), (9.5, 15.0, 0.7), (10.0, 12.0, 0.8), (12.0, 14.0, 0.8), (13.5, 17.0, 0.7), (14.0, 22.0, 0.8),
        (16.0, 20.0, 0.9), (17.5, 19.0, 0.7), (18.0, 17.0, 0.8), (19.5, 15.0, 0.6),
        (20.0, 24.0, 0.9), (21.5, 22.0, 0.7), (22.0, 19.0, 0.8),
        (24.0, 20.0, 0.9), (25.5, 19.0, 0.7), (26.0, 15.0, 0.8),
        (28.0, 19.0, 0.9), (30.0, 23.0, 0.8),
    ];
    let whole = BARS as f32 * 4.0 * BEAT;
    let mut sides = [0.0, 1.0].map(|_| vec![0.0; ((whole + 1.0) * RATE as f32) as usize]);
    let mut noise = Noise(2024);
    for bar in 0..BARS {
        let chord = chords[bar % 8];
        let start = bar as f32 * 4.0 * BEAT;
        // The ground: three voices, each a little out of tune with itself.
        for (nth, half) in chord.into_iter().enumerate().take(3) {
            let pitch = note(half) * if nth == 0 { 0.5 } else { 1.0 };
            let long = 4.0 * BEAT + 1.1;
            for (side, out) in sides.iter_mut().enumerate() {
                let off = 1.0 + if side == 0 { 0.0021 } else { -0.0019 } * (1.0 + nth as f32 * 0.4);
                let voice = make(long, |t| {
                    let swell = (t / 0.9).min(1.0) * ((long - t) / 1.1).min(1.0);
                    let phase = TAU * pitch * t;
                    let tone = phase.sin() + 0.42 * (phase * off).sin() + 0.24 * (2.0 * phase * off).sin() + 0.09 * (3.0 * phase).sin();

                    tone * swell * swell * (0.85 + 0.15 * (t * 3.1 + side as f32).sin())
                });
                mix(out, &voice, start, if nth == 0 { 0.046 } else { 0.036 });
            }
        }
        // Strings that run up and down.
        const ORDER: [usize; 16] = [0, 2, 1, 3, 2, 1, 3, 2, 0, 2, 3, 1, 2, 3, 1, 2];
        for (sixteenth, &voice) in ORDER.iter().enumerate() {
            let strong = [1.0, 0.45, 0.66, 0.5][sixteenth % 4];
            let half = chord[voice] + if sixteenth % 8 == 6 { 12.0 } else { 0.0 };
            let string = pluck(note(half), 1.5, 0.42, 1000 + (bar * 16 + sixteenth) as u32);
            let at = start + sixteenth as f32 * BEAT * 0.25 + 0.006 * noise.unit();
            let left = 0.5 + 0.32 * (sixteenth as f32 * 1.9).sin();
            mix(&mut sides[0], &string, at, 0.42 * strong * (1.0 - left).sqrt());
            mix(&mut sides[1], &string, at, 0.42 * strong * left.sqrt());
        }
        // The drum.
        for (at, kind, by) in [(0.0, 0, 1.0), (0.75, 1, 0.5), (1.5, 1, 0.75), (2.0, 0, 0.8), (2.5, 0, 0.5), (3.0, 1, 0.85), (3.5, 1, 0.4), (3.75, 1, 0.5)] {
            if bar < 4 && kind == 1 {
                continue;
            }
            let mut skin = Band::default();
            let sound = make(0.5, |t| {
                let from = noise.next();
                if kind == 0 {
                    (TAU * (62.0 * t + 1.3 * (1.0 - (-t * 45.0).exp()))).sin() * hit(t, 11.0) + skin.pass(from, 500.0, 1.0)[0] * hit(t, 70.0) * 0.3
                } else {
                    skin.pass(from, 1900.0, 3.0)[1] * hit(t, 42.0) * 0.55 + (TAU * 310.0 * t).sin() * hit(t, 48.0) * 0.35
                }
            });
            for out in &mut sides {
                mix(out, &sound, start + at * BEAT, by * if kind == 0 { 0.27 } else { 0.18 });
            }
        }
    }
    for &(beat, half, by) in &tune {
        let string = pluck(note(half), 2.4, 0.75, 9000 + (beat * 8.0) as u32);
        // Two strings that are a breath apart.
        let other = pluck(note(half) * 1.003, 2.2, 0.6, 9500 + (beat * 8.0) as u32);
        let at = (8.0 * 4.0 + beat) * BEAT;
        mix(&mut sides[0], &string, at, 0.52 * by);
        mix(&mut sides[1], &other, at + 0.012, 0.52 * by);
    }

    sides.map(|side| wide(&side, 2.2, 0.55))
}

/// 16 bits, as loud as is asked at its loudest.
fn save(path: &str, sides: &[&[f32]], loud: f32) {
    let most = sides.iter().flat_map(|side| side.iter()).fold(1e-6_f32, |most, part| most.max(part.abs()));
    let count = sides[0].len();
    let bytes = count * sides.len() * 2;
    let mut out = Vec::with_capacity(44 + bytes);
    out.extend(b"RIFF");
    out.extend((36 + bytes as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend((sides.len() as u16).to_le_bytes());
    out.extend((RATE as u32).to_le_bytes());
    out.extend(((RATE * sides.len() * 2) as u32).to_le_bytes());
    out.extend((sides.len() as u16 * 2).to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend((bytes as u32).to_le_bytes());
    for nth in 0..count {
        for side in sides {
            // What is loud is bent and not cut.
            let part = (side[nth] / most * 1.25).tanh() / 1.25_f32.tanh() * loud;
            out.extend(((part * 32767.0) as i16).to_le_bytes());
        }
    }
    std::fs::write(path, out).expect("it is written");
}

pub fn all(folder: &str) {
    let put = |name: &str, sound: Vec<f32>, loud: f32| save(&format!("{folder}/{name}.wav"), &[&sound], loud);
    (0..4).for_each(|nth| put(&format!("step-{nth}"), step(nth + 1), 0.7));
    (0..3).for_each(|nth| put(&format!("knock-{nth}"), knock(nth + 1), 0.8));
    (0..8).for_each(|nth| put(&format!("chime-{nth}"), chime(nth), 0.7));
    put("jump", swish(0.34, 420.0, 1500.0, 11), 0.6);
    put("flip", swish(0.85, 260.0, 1150.0, 12), 0.7);
    put("land", land(), 0.9);
    put("roll", roll(), 0.8);
    put("crash", crash(), 0.95);
    put("glass", glass(), 0.9);
    put("flap", flap(17), 0.7);
    put("wings", wings(), 0.7);
    put("wind", wind(12.0), 0.5);
    put("dark", dark(8.0), 0.85);
    put("out", out(), 0.8);
    put("beacon", beacon(), 0.95);
    put("whole", whole(), 0.7);
    put("tick", tick(), 0.5);
    let [left, right] = music();
    save(&format!("{folder}/music.wav"), &[&left, &right], 0.8);
}
