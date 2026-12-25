//! Glide: a paper plane over an endless land, through rings. The land is 3D
//! and drawn by the script itself, every pixel of every frame (`view`). It
//! flies itself until the pointer or the arrows steer it.
//!
//! Hold the pointer or space to go faster. 1, 2 and 3 are how many pixels there are, which it
//! then keeps to. Otherwise there are as many as the canvas shows, and fewer where they do not
//! get done in time.

mod air;
#[path = "../kit/mod.rs"]
mod kit;
mod land;
mod show;
mod view;

use std::{
    f32::consts::{PI, TAU},
    ops::RangeInclusive,
};

use dotlottie_script::*;

use self::{
    air::Air,
    kit::{seen_width, Color, Label, Random, Vec2},
    land::{Land, Making},
    show::Show,
    view::{Camera, View},
};

/// How many pixels wide the picture is.
const WIDTHS: [usize; 3] = [640, 960, 1280];
/// As many as the canvas shows, of these.
const SEEN: RangeInclusive<usize> = WIDTHS[0]..=WIDTHS[2];
/// Where there are too many to draw in time, one after the other.
const LESS: [usize; 2] = [640, 480];
const RINGS: usize = 7;
const RING: f32 = 15.0;
const TRAIL: usize = 46;
/// The plane is this far before the camera.
const BEFORE: f32 = 30.0;

#[derive(Clone, Copy)]
struct Ring {
    at: Vec2,
    high: f32,
    heading: f32,
    /// Seconds since the plane went through it or by it.
    gone: Option<f32>,
    is_won: bool,
}

struct Glide {
    land: Land,
    view: View,
    camera: Camera,
    random: Random,
    time: f32,
    idle: f32,
    /// Seconds of frames that came late, less those that did not.
    late: f32,
    /// How many pixels wide the canvas has it.
    seen: usize,

    at: Vec2,
    high: f32,
    heading: f32,
    climb: f32,
    roll: f32,
    speed: f32,
    boost: f32,
    rings: Vec<Ring>,
    won: u32,
    run: u32,
    /// Where the tips of the wings were, with their heights.
    trail: Vec<[(Vec2, f32); 2]>,

    air: Air,
    stage: Size,
    picture: Picture,
    show: Show,
}

/// Any angle as the short way around.
fn short(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

impl Glide {
    fn add_ring(&mut self) {
        let last = self.rings.last().copied().unwrap_or(Ring {
            at: self.at,
            high: self.high,
            heading: self.heading,
            gone: None,
            is_won: false,
        });
        let heading = last.heading + self.random.range(-0.62..0.62);
        let at = last.at + Vec2::from_angle((last.heading + heading) / 2.0) * 235.0;
        let mut floor = 0.0_f32;
        for step in 0..14 {
            let on = last.at.lerp(at, step as f32 / 12.0);
            floor = floor.max(self.land.floor(on));
        }
        let wanted = floor + self.random.range(20.0..38.0);
        self.rings.push(Ring {
            at,
            high: wanted.max(last.high - 45.0),
            heading,
            gone: None,
            is_won: false,
        });
    }

    fn steer(&self) -> Vec2 {
        let keys = [
            (Key::Right, Key::D, Vec2::new(1.0, 0.0)),
            (Key::Left, Key::A, Vec2::new(-1.0, 0.0)),
            (Key::Up, Key::W, Vec2::new(0.0, 1.0)),
            (Key::Down, Key::S, Vec2::new(0.0, -1.0)),
        ];
        let way = keys.into_iter().fold(Vec2::ZERO, |sum, (key, other, way)| {
            let is_down = key_down(key) || key_down(other);

            if is_down {
                sum + way
            } else {
                sum
            }
        });
        if way != Vec2::ZERO {
            return way;
        }
        if self.idle < 4.0 {
            let Size { width, height } = self.stage;
            let off = Vec2::from(pointer().position) - Vec2::new(width, height) / 2.0;

            return Vec2::new(off.x / (width * 0.4), off.y / (height * -0.4));
        }
        let Some(ring) = self.rings.iter().find(|ring| ring.gone.is_none()) else {
            return Vec2::ZERO;
        };
        let to = ring.at - self.at;
        let turn = short(to.angle() - self.heading);
        let rise = (ring.high - self.high) / to.length().max(20.0);

        Vec2::new(turn * 2.6, (rise * 3.4 - self.climb * 0.2).clamp(-1.0, 1.0))
    }

    fn fly(&mut self, delta: f32) {
        let way = self
            .steer()
            .clamp(Vec2::new(-1.0, -1.0), Vec2::new(1.0, 1.0));
        let is_fast = key_down(Key::Space) || pointer().down;
        self.boost = (self.boost - delta).max(if is_fast { 0.4 } else { 0.0 });
        let wanted = 88.0 + 62.0 * self.boost.min(1.0) - self.climb * 24.0;
        self.speed += (wanted - self.speed) * (delta * 1.8).min(1.0);
        self.roll += (way.x * 0.85 - self.roll) * (delta * 3.6).min(1.0);
        self.climb += (way.y * 0.72 - self.climb) * (delta * 3.2).min(1.0);
        self.heading += self.roll * 1.15 * delta;
        self.at += Vec2::from_angle(self.heading) * self.speed * delta;
        self.high += self.climb * self.speed * 0.62 * delta;

        // It slides up over what it would hit.
        let floor = self
            .land
            .floor(self.at + Vec2::from_angle(self.heading) * 14.0);
        let least = floor.max(self.land.floor(self.at)) + 7.0;
        if self.high < least {
            self.high += (least - self.high) * (delta * 9.0).min(1.0);
            self.climb = self.climb.max(0.15);
        }
        self.high = self.high.min(330.0);
    }

    fn follow(&mut self, delta: f32) {
        let back = Vec2::from_angle(self.heading) * -BEFORE;
        let to = self.at + back;
        let high = (self.high + 7.5 - self.climb * 9.0).max(self.land.floor(to) + 5.0);
        let camera = &mut self.camera;
        camera.at = to;
        camera.high += (high - camera.high) * (delta * 5.5).min(1.0);
        camera.high = camera.high.max(high - 14.0);
        camera.heading = self.heading - self.roll * 0.1;
        camera.roll = -self.roll * 0.34;
        camera.horizon = 0.4 + self.climb * 0.2;
    }

    fn pass(&mut self, delta: f32) {
        for index in 0..self.rings.len() {
            let ring = self.rings[index];
            if let Some(gone) = ring.gone {
                self.rings[index].gone = Some(gone + delta);
                continue;
            }
            let off = (ring.at - self.at).rotated(-ring.heading);
            if off.x > 0.0 {
                break;
            }
            let aside = Vec2::new(off.y, ring.high - self.high).length();
            let is_won = aside < RING + 3.0;
            self.rings[index].gone = Some(0.0);
            self.rings[index].is_won = is_won;
            if is_won {
                self.won += 1;
                self.run += 1;
                self.boost = 1.4;
                self.air.ring(self.run);
            } else {
                self.run = 0;
                self.air.miss();
            }
        }
        while self.rings.first().is_some_and(|ring| ring.gone > Some(1.0)) {
            self.rings.remove(0);
        }
        while self.rings.len() < RINGS {
            self.add_ring();
        }
    }
}

impl Glide {
    fn new(land: Land, stage: Size) -> Self {
        let at = Vec2::new(300.0, 420.0);
        let high = land.floor(at) + 50.0;
        let picture = Picture::new();
        picture.set_size(stage.width, stage.height);
        root().add(&picture);
        let seen = seen_width(stage, SEEN);

        Self {
            land,
            view: View::new(seen),
            camera: Camera {
                at,
                high: high + 8.0,
                heading: 0.2,
                horizon: 0.4,
                roll: 0.0,
            },
            random: Random::new(5),
            time: 0.0,
            idle: 99.0,
            late: 0.0,
            seen,
            at,
            high,
            heading: 0.2,
            climb: 0.0,
            roll: 0.0,
            speed: 90.0,
            boost: 0.0,
            rings: Vec::new(),
            won: 0,
            run: 0,
            trail: Vec::new(),
            air: Air::new(),
            stage,
            picture,
            show: Show::new(stage),
        }
    }

    fn update(&mut self, passed: f32) {
        let delta = passed.min(1.0 / 30.0);
        self.time += delta;
        self.idle += delta;
        let is_steered = [
            Key::Right,
            Key::Left,
            Key::Up,
            Key::Down,
            Key::A,
            Key::D,
            Key::W,
            Key::S,
        ]
        .into_iter()
        .any(key_down);
        if pointer().down || is_steered {
            self.idle = 0.0;
        }
        for (key, width) in [Key::Digit1, Key::Digit2, Key::Digit3]
            .into_iter()
            .zip(WIDTHS)
        {
            if key_pressed(key) && self.view.width() != width {
                self.view = View::new(width);
                self.late = -1e9;
            }
        }
        // The canvas has another size.
        let seen = seen_width(self.stage, SEEN);
        if seen != self.seen {
            self.seen = seen;
            if self.late > -1e8 {
                self.view = View::new(seen);
                self.late = 0.0;
            }
        }
        // Fewer pixels where there are too many to draw in time.
        let is_late = passed > 1.0 / 48.0;
        self.late = (self.late + if is_late { delta } else { -delta }).max(-1e9);
        let less = LESS.into_iter().find(|&width| width < self.view.width());
        if let Some(less) = less.filter(|_| self.late > 0.6) {
            self.view = View::new(less);
            self.late = 0.0;
        }
        if self.late.abs() < 1e8 {
            self.late = self.late.max(-0.5);
        }

        self.pass(delta);
        self.fly(delta);
        self.follow(delta);

        let aside = Vec2::from_angle(self.heading + PI / 2.0) * (4.5 * self.roll.cos());
        let lift = 4.5 * self.roll.sin();
        self.trail.push([
            (self.at - aside, self.high + lift + 0.6),
            (self.at + aside, self.high - lift + 0.6),
        ]);
        if self.trail.len() > TRAIL {
            self.trail.remove(0);
        }

        self.view
            .paint(&self.land, self.camera, self.time, &self.picture);
        let low = 1.0 - ((self.high - self.land.floor(self.at)) / 70.0).clamp(0.0, 1.0);
        self.air.update((self.speed - 60.0) / 100.0, low, self.roll);
        self.draw();
    }
}

/// The game, once there is a land for it.
enum Stage {
    Making(Making, Label),
    Flying(Box<Glide>),
}

struct Game {
    size: Size,
    stage: Stage,
}

impl Script for Game {
    fn init(size: Size) -> Self {
        let label = Label::new(24.0, Color::WHITE, 0.0).centered();
        label.put(size.width / 2.0, size.height / 2.0);
        root().add(&label);

        Self {
            size,
            stage: Stage::Making(Making::default(), label),
        }
    }

    fn update(&mut self, delta: f32) {
        match &mut self.stage {
            Stage::Making(making, label) => {
                label.say(&format!("Making the land: {:.0}%", making.part() * 100.0));
                if let Some(land) = making.go_on() {
                    label.detach();
                    self.stage = Stage::Flying(Box::new(Glide::new(land, self.size)));
                }
            }
            Stage::Flying(glide) => glide.update(delta),
        }
    }
}

export!(Game);
