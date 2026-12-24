//! Marbles that meet, each with the note of its size and what it is made of.

use crate::{
    kit::synth::{note, Sounds, Take, Tone, Wave},
    trace::{Ball, Stuff, BALLS},
};

/// Seconds that a low chord is there for.
const CHORD: f32 = 4.0;
const CHORDS: [[f32; 3]; 3] = [
    [-21.0, -9.0, -2.0],
    [-25.0, -13.0, -5.0],
    [-18.0, -6.0, 1.0],
];
const ROOM: [f32; 2] = [0.38, 0.82];

/// The chords, and then for each ball what it is as it meets another, and the floor.
pub struct Clinks {
    sounds: Sounds,
    is_humming: bool,
}

/// What a ball sounds like at its loudest.
fn clink(ball: &Ball, is_floor: bool) -> Take {
    // Small ones ring higher, all on notes that go together.
    const NOTES: [f32; 8] = [36.0, 31.0, 28.0, 26.0, 24.0, 19.0, 16.0, 12.0];
    let nth = ((ball.radius - 0.38) / 0.09) as usize;
    let rings = match ball.stuff {
        Stuff::Glass => 0.7,
        Stuff::Metal => 1.2,
        Stuff::Enamel => 0.16,
    };
    let pitch = note(NOTES[nth.min(NOTES.len() - 1)]);
    let (pitch, rings) = if is_floor {
        (pitch / 2.0, 0.12)
    } else {
        (pitch, rings)
    };
    let mut tones = vec![Tone::new(Wave::Noise, 1.0, 0.15, 0.012)];
    for (above, part, length) in [(1.0, 1.0, 1.0), (2.76, 0.45, 0.55), (5.4, 0.22, 0.3)] {
        let loud = part * 0.3;
        tones.push(Tone::new(Wave::Sine, pitch * above, loud, rings * length));
    }

    Take::once(ROOM, tones)
}

impl Clinks {
    pub fn new(balls: &[Ball; BALLS]) -> Self {
        let mut hums = Vec::new();
        for (nth, chord) in CHORDS.into_iter().enumerate() {
            for (side, up) in chord.into_iter().enumerate() {
                let hum = Tone::new(Wave::Triangle, note(up), 0.07, 5.0).swelling(1.4);
                let hum = hum.muffled(0.15).at(side as f32 * 0.6 - 0.6);
                hums.push(hum.after(nth as f32 * CHORD));
            }
        }
        let mut takes = vec![Take::looping(CHORDS.len() as f32 * CHORD, ROOM, hums)];
        for ball in balls {
            takes.extend([false, true].map(|is_floor| clink(ball, is_floor)));
        }

        Self {
            sounds: Sounds::make(&takes),
            is_humming: false,
        }
    }

    pub fn update(&mut self) {
        self.sounds.update();
        if !self.is_humming {
            if let Some(hum) = self.sounds.play(0, 1.0, 0.0) {
                hum.set_looping(true);
                self.is_humming = true;
            }
        }
    }

    pub fn play(&self, ball: usize, force: f32, is_floor: bool) {
        let nth = 1 + 2 * ball + usize::from(is_floor);
        self.sounds.play(nth, (force / 7.0).min(1.0), 0.0);
    }
}
