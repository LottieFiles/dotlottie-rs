//! Bars that ring where they are touched, over a beat. It makes its sounds itself.

use dotlottie_script::*;

const RATE: u32 = 22_050;
/// Steps of a scale without a wrong note, as speeds of one sound.
const SCALE: [f32; 8] = [1.0, 1.125, 1.25, 1.5, 1.667, 2.0, 2.25, 2.5];
const COLORS: [Rgba; 4] = [0xFF5E_5BFF, 0xFFBE_0BFF, 0x06D6_A0FF, 0x118A_B2FF];

struct Bar {
    shape: Shape,
    glow: f32,
}

struct Chimes {
    stage: Size,
    chime: Sound,
    bars: Vec<Bar>,
    last: Option<usize>,
    beat: Playback,
    dot: Shape,
}

/// Notes of a sine and what is above it, each softer than the last.
fn bell(hertz: f32, seconds: f32) -> Sound {
    let count = (seconds * RATE as f32) as usize;
    let samples: Vec<f32> = (0..count)
        .map(|nth| {
            let time = nth as f32 / RATE as f32;
            let at = time * hertz * std::f32::consts::TAU;
            let tone = at.sin() + 0.4 * (2.76 * at).sin() + 0.2 * (5.4 * at).sin();
            0.3 * tone * (-5.0 * time / seconds).exp()
        })
        .collect();
    Sound::from_samples(RATE, false, &samples)
}

/// Two seconds: a drum on each half, and a tick between.
fn beat() -> Sound {
    let mut random = Random::new(7);
    let mut samples = vec![0.0; 2 * RATE as usize];
    for (nth, sample) in samples.iter_mut().enumerate() {
        let time = nth as f32 / RATE as f32;
        let (drum, tick) = (time % 1.0, (time + 0.5) % 1.0);
        *sample = 0.6 * (400.0 * (1.0 - (-drum * 12.0).exp()) / 12.0).sin() * (-9.0 * drum).exp()
            + 0.15 * random.between(-1.0, 1.0) * (-60.0 * tick).exp();
    }
    Sound::from_samples(RATE, false, &samples)
}

impl Script for Chimes {
    fn init(stage: Size) -> Self {
        let width = stage.width / SCALE.len() as f32;
        let bars = (0..SCALE.len()).map(|nth| {
            let height = stage.height * (0.85 - 0.06 * nth as f32);
            let shape = Shape::new();
            shape
                .rect(
                    width * -0.4,
                    height / -2.0,
                    width * 0.8,
                    height,
                    width * 0.1,
                )
                .fill(COLORS[nth % COLORS.len()]);
            shape.set_position(width * (nth as f32 + 0.5), stage.height / 2.0);
            root().add(&shape);
            Bar { shape, glow: 0.0 }
        });
        let bars = bars.collect();
        let beat = beat().play();
        beat.set_looping(true)
            .set_volume(0.0, 0.0)
            .set_volume(0.5, 2.0);
        let dot = Shape::new();
        dot.ellipse(0.0, 0.0, 6.0, 6.0).fill(0xFFFF_FFFF);
        dot.set_position(12.0, 12.0);
        root().add(&dot);

        Self {
            stage,
            chime: bell(440.0, 1.5),
            bars,
            last: None,
            beat,
            dot,
        }
    }

    fn update(&mut self, delta: f32) {
        let pointer = pointer();
        let at = pointer.position.x / self.stage.width * SCALE.len() as f32;
        let over = (pointer.down && at >= 0.0).then_some(at as usize);
        if let Some(nth) = over.filter(|nth| self.last != over && *nth < SCALE.len()) {
            self.chime.play().set_speed(SCALE[nth], 0.0);
            self.bars[nth].glow = 1.0;
        }
        self.last = over;
        let time = self.beat.position().unwrap_or(0.0) % 1.0;
        self.dot
            .set_scale(1.0 + (-6.0 * time).exp(), 1.0 + (-6.0 * time).exp());
        for bar in &mut self.bars {
            bar.glow *= (-3.0 * delta).exp();
            bar.shape
                .set_scale(1.0 + 0.1 * bar.glow, 1.0 + 0.05 * bar.glow);
            bar.shape.set_opacity(0.7 + 0.3 * bar.glow);
        }
    }
}

export!(Chimes);
