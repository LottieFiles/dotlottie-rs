//! Somebody who plays for the first time: sees only what is on the screen, takes a moment to
//! react, is never quite in time, and now and then hits the wrong key.

use crate::{
    course::Course,
    physics::STEP,
    runner::{Runner, State, Told, Wish},
};

/// How far ahead the screen shows, in metres.
const SEES: f32 = 8.4;
const REACTS: f32 = 0.25;
/// How far off a press is, in seconds: two of three are nearer.
const OFF: f32 = 0.11;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum What {
    Gap,
    Low,
    Duct,
}

struct Seen {
    what: What,
    from: f32,
    to: f32,
    since: f32,
    /// Seconds before it that the key is hit.
    lead: f32,
    is_wrong: bool,
    is_pressed: bool,
    is_bad: bool,
}

pub struct Human {
    dice: u32,
    /// How often it hits the wrong key.
    errs: f32,
    seen: Vec<Seen>,
    /// The next flip, in seconds, and how long the key is held down yet.
    flip: Option<f32>,
    ducks: f32,
    /// By what it is: how many there were, and how many went well.
    pub went: [(u32, u32); 3],
    /// Seconds without control, and how often something went wrong.
    pub idle: f32,
    pub upsets: u32,
}

impl Human {
    /// By a later level one knows the keys.
    pub fn new(seed: u32, level: usize) -> Self {
        Self { errs: 0.04 / (1.0 + 0.5 * level as f32), dice: seed.wrapping_mul(2_654_435_761) | 1, seen: Vec::new(), flip: None, ducks: 0.0, went: [(0, 0); 3], idle: 0.0, upsets: 0 }
    }

    fn unit(&mut self) -> f32 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;

        self.dice as f32 / u32::MAX as f32
    }

    /// Around 0, two of three within 1.
    fn bell(&mut self) -> f32 {
        (0..12).map(|_| self.unit()).sum::<f32>() - 6.0
    }

    pub fn play(&mut self, runner: &Runner, course: &Course) -> Wish {
        let x = runner.feet.x;
        let mut ahead: Vec<_> = course.roofs.iter().flat_map(|roof| roof.solids()).map(|([left, right, _, foot], stood)| {
            (if foot < stood.at.y - 0.5 { What::Duct } else { What::Low }, left, right)
        }).collect();
        let roofs = course.roofs.iter().zip(course.roofs.iter().skip(1));
        ahead.extend(roofs.filter(|(_, next)| next.bridge.is_none()).map(|(roof, next)| (What::Gap, roof.right(), next.at.x)));
        for (what, from, to) in ahead {
            if from > x && from < x + SEES && !self.seen.iter().any(|seen| (seen.from - from).abs() < 0.1) {
                let lead = match what {
                    What::Gap => 0.18,
                    What::Low => 0.32,
                    What::Duct => 0.30,
                } + OFF * self.bell();
                let is_wrong = self.unit() < self.errs;
                self.seen.push(Seen { what, from, to, since: 0.0, lead, is_wrong, is_pressed: false, is_bad: false });
            }
        }

        let mut wish = Wish::default();
        let speed = runner.speed.x.max(3.0);
        let mut flips = false;
        for seen in &mut self.seen {
            seen.since += STEP;
            if !seen.is_pressed && seen.since > REACTS && x > seen.from - seen.lead * speed && !runner.is_down() {
                seen.is_pressed = true;
                if (seen.what == What::Duct) != seen.is_wrong {
                    wish.roll = true;
                } else {
                    wish.jump = true;
                    flips = seen.what == What::Gap;
                }
            }
        }
        if wish.roll {
            self.ducks = 0.2 + 0.3 * self.unit();
        }
        if flips && self.unit() < 0.35 {
            self.flip = Some(0.28 + 0.08 * self.bell());
        }
        if let Some(left) = &mut self.flip {
            *left -= STEP;
            if *left < 0.0 {
                self.flip = None;
                wish.jump = true;
            }
        }
        self.ducks -= STEP;
        wish.duck = self.ducks > 0.0;
        if runner.is_down() || matches!(runner.state, State::Clip(_)) {
            self.idle += STEP;
        }

        wish
    }

    pub fn hear(&mut self, told: &[Told], is_upset: impl Fn(&Told) -> bool, x: f32, on_ground: bool) {
        if told.iter().any(is_upset) {
            self.upsets += 1;
            // It is about what is nearest.
            let near = self.seen.iter_mut().filter(|seen| seen.from < x + 1.5).max_by(|one, other| one.from.total_cmp(&other.from));
            if let Some(seen) = near {
                seen.is_bad = true;
            }
        }
        let went = &mut self.went;
        self.seen.retain(|seen| {
            let is_past = x > seen.to + 0.6 && (on_ground || x > seen.to + 3.0);
            if is_past {
                let (all, well) = &mut went[seen.what as usize];
                *all += 1;
                *well += u32::from(!seen.is_bad);
            }

            !is_past
        });
    }
}
