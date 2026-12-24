//! Up to two million particles, every one worked out every frame. Hold the
//! pointer to pull them, 1 to 3 change how many there are, space has them take
//! the next shape. Left alone, there are more and more of them until the
//! machine cannot do 60 frames a second.
//!
//! Every frame, as jobs on every core: the particles move, four at once
//! (`motion`), are counted on every pixel, and the counts are made light
//! (`light`). Where each goes in a shape is worked out by a worker (`shapes`), and
//! so is the sound (`pad`).

#[path = "../kit/mod.rs"]
mod kit;
mod letters;
mod light;
mod motion;
mod pad;
mod shapes;

use dotlottie_script::*;

use crate::{
    kit::{math::middle, Color, Label, Random, Vec2},
    light::Light,
    motion::{move_all, Block, Well, LANE},
    pad::Pad,
    shapes::{Finder, Shape},
};

/// How many particles 1, 2 and 3 are, in blocks.
const SIZES: [usize; 3] = [1 << 10, 1 << 12, 1 << 13];
/// How long they are free and how long they hold a shape, in seconds.
const FREE: f32 = 7.0;
const HELD: f32 = 5.5;

struct Particles {
    blocks: Vec<Block>,
    light: Light,
    /// Where the particles of a shape go, once that is worked out.
    homes: Vec<[u16; 2]>,
    finder: Worker<Finder>,
    /// How many shapes were asked for, and whether the last is still to be taken.
    asked: u32,
    is_making: bool,
    next: Shape,
    /// Seconds left of what they are doing.
    left: f32,
    time: f32,
    /// Seconds a frame takes, about.
    pace: f32,
    /// Seconds until there may be more of them, until someone chose.
    growing: Option<f32>,
    pad: Pad,
    stage: Size,
    picture: Picture,
    count: Label,
}

impl Particles {
    fn fill(&mut self, blocks: usize) {
        let mut random = Random::new(11 + self.blocks.len() as u64);
        self.blocks.truncate(blocks);
        while self.blocks.len() < blocks {
            self.blocks.push(Block::new(&mut random));
        }
        self.count.say(&grouped(blocks * LANE));
    }

    /// More of them while frames come in time, and fewer once they do not.
    fn find_most(&mut self, delta: f32) {
        self.pace += (delta - self.pace) * 0.06;
        let Some(left) = &mut self.growing else {
            return;
        };
        *left -= delta;
        if *left > 0.0 {
            return;
        }
        let blocks = self.blocks.len();
        if self.pace < 1.0 / 56.0 && blocks < SIZES[2] {
            *left = 0.9;
            self.fill((blocks * 5 / 4).min(SIZES[2]));
        } else if self.pace > 1.0 / 50.0 && blocks > SIZES[0] / 8 {
            // That was too many. It stays at what it goes back to.
            *left = 2.5;
            self.fill(blocks * 3 / 4);
        }
    }

    fn take_shape(&mut self) {
        let shape = self.next;
        self.next = shape.next();
        self.left = HELD;
        self.asked += 1;
        self.finder.post(&(self.asked, shape));
        self.is_making = true;
    }

    fn let_go(&mut self) {
        self.homes.clear();
        self.is_making = false;
        self.left = FREE;
    }

    /// What pulls: two wells on their way round, and the pointer while held.
    fn wells(&self, pointer: &Pointer) -> [Well; 3] {
        let (center, time) = (middle(self.stage), self.time);
        let round = |speed: f32, phase: f32, spin: f32| Well {
            at: center
                + Vec2::new(
                    (time * speed + phase).cos() * center.x * 0.55,
                    (time * speed * 1.3 + phase).sin() * center.y * 0.55,
                ),
            pull: 620.0,
            spin,
        };
        let is_held = pointer.down;

        [
            round(0.5, 0.0, 520.0),
            round(-0.37, 2.4, -460.0),
            Well {
                at: pointer.position.into(),
                pull: if is_held { 2600.0 } else { 0.0 },
                spin: if is_held { 1100.0 } else { 0.0 },
            },
        ]
    }
}

/// A number with its thousands apart.
fn grouped(number: usize) -> String {
    let (millions, rest) = (number / 1_000_000, number % 1_000_000);
    let (thousands, ones) = (rest / 1000, rest % 1000);

    if millions > 0 {
        format!("{millions},{thousands:03},{ones:03}")
    } else {
        format!("{thousands},{ones:03}")
    }
}

impl Script for Particles {
    fn init(stage: Size) -> Self {
        let picture = Picture::new();
        picture.set_size(stage.width, stage.height);
        root().add(&picture);
        let count = Label::new(34.0, Color::WHITE, 1.0);
        count.put(36.0, 660.0);
        root().add(&count);
        let mut hint = Label::new(17.0, Color::hex(0x9aa0c8), 0.0);
        hint.say("particles, each worked out every frame");
        hint.put(37.0, 686.0);
        root().add(&hint);

        let mut particles = Self {
            blocks: Vec::with_capacity(SIZES[2]),
            light: Light::new(),
            homes: Vec::new(),
            finder: Worker::new(),
            asked: 0,
            is_making: false,
            next: Shape::Name,
            left: 2.5,
            time: 0.0,
            pace: 1.0 / 60.0,
            growing: Some(1.5),
            pad: Pad::new(),
            stage,
            picture,
            count,
        };
        particles.fill(SIZES[0]);

        particles
    }

    fn update(&mut self, passed: f32) {
        self.find_most(passed);
        // A page that was away comes back where it was.
        let delta = passed.min(1.0 / 30.0);
        self.time += delta;
        self.left -= delta;
        for (key, blocks) in [Key::Digit1, Key::Digit2, Key::Digit3]
            .into_iter()
            .zip(SIZES)
        {
            if key_pressed(key) {
                self.growing = None;
                self.fill(blocks);
            }
        }
        let is_free = self.homes.is_empty() && !self.is_making;
        let pointer = pointer();
        if pointer.pressed {
            self.pad.pluck(pointer.position.x / self.stage.width);
            self.let_go();
        } else if key_pressed(Key::Space) || (is_free && self.left < 0.0) {
            self.take_shape();
        } else if !is_free && self.left < 0.0 {
            self.let_go();
        }
        // One that was let go of since is not taken.
        let found = self.finder.poll().filter(|(nth, _)| *nth == self.asked);
        if let Some((_, homes)) = found.filter(|_| self.is_making) {
            self.homes = homes;
            self.is_making = false;
            self.left = HELD;
            self.light.next_colors();
            self.pad.next_chord();
        }

        let wells = self.wells(&pointer);
        let speed = move_all(&mut self.blocks, &wells, &self.homes, delta);
        self.pad.update(speed);
        self.light.shine(&self.blocks, delta, &self.picture);
    }
}

export!(Particles);
