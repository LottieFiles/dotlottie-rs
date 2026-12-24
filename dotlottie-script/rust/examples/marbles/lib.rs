//! Marbles of glass, gold and enamel that roll, meet and mirror each other.
//! It follows the light itself, for every pixel of every frame (`trace`): what a glass ball
//! bends is what is behind it.
//!
//! The pointer pushes the marbles, a press makes them jump, and space scatters them. 1, 2 and
//! 3 are how many pixels there are, which it then keeps to. Otherwise there are fewer where
//! they do not get done in time.

mod clinks;
#[path = "../kit/mod.rs"]
mod kit;
mod space;
mod trace;

use std::f32::consts::{PI, TAU};

use dotlottie_script::*;

use crate::{
    clinks::Clinks,
    kit::{math::middle, Color, Label, Random, Vec2},
    space::{vec3, Vec3},
    trace::{Ball, Camera, Scene, Stuff, View, BALLS},
};

/// How many pixels wide the picture is.
const WIDTHS: [usize; 5] = [320, 480, 640, 960, 1280];
const EDGE: f32 = 4.7;

const LOOKS: [(Stuff, u32, f32); BALLS] = [
    (Stuff::Glass, 0xffffff, 1.05),
    (Stuff::Metal, 0xffc65c, 0.95),
    (Stuff::Enamel, 0xe8193c, 0.8),
    (Stuff::Metal, 0xf2f4f8, 0.85),
    (Stuff::Glass, 0x4fd0ff, 0.75),
    (Stuff::Enamel, 0x1746e0, 0.7),
    (Stuff::Glass, 0xff6aa0, 0.65),
    (Stuff::Enamel, 0xff8a00, 0.6),
    (Stuff::Metal, 0xff8f6b, 0.6),
    (Stuff::Enamel, 0x0aa86b, 0.62),
    (Stuff::Glass, 0x8dff9a, 0.5),
    (Stuff::Metal, 0x8fb4ff, 0.48),
    (Stuff::Enamel, 0x8a2be2, 0.5),
    (Stuff::Metal, 0xffd98a, 0.4),
    (Stuff::Glass, 0xffd27a, 0.42),
    (Stuff::Enamel, 0x16181f, 0.45),
];

struct Marbles {
    balls: [Ball; BALLS],
    speeds: [Vec3; BALLS],
    camera: Camera,
    view: View,
    random: Random,
    time: f32,
    pointer: Vec2,
    /// Seconds since a person did something.
    idle: f32,
    /// Seconds until it gives the marbles a push itself.
    next: f32,
    late: f32,
    clinks: Clinks,
    stage: Size,
    picture: Picture,
}

/// A color as light.
fn light(color: u32) -> Vec3 {
    let [_, r, g, b] = color
        .to_be_bytes()
        .map(|part| (f32::from(part) / 255.0).powf(2.2));

    vec3(r, g, b)
}

impl Marbles {
    fn push(&mut self, at: Vec3, reach: f32, force: f32) {
        for (ball, speed) in self.balls.iter().zip(&mut self.speeds) {
            let off = vec3(ball.at.x - at.x, 0.0, ball.at.z - at.z);
            let near = 1.0 - off.length() / reach;
            if near > 0.0 {
                let way = off.normalized() + vec3(0.0, 0.75, 0.0);
                *speed += way * (force * near / ball.radius.sqrt());
            }
        }
    }

    fn roll(&mut self, delta: f32) {
        for (nth, (ball, speed)) in self.balls.iter_mut().zip(&mut self.speeds).enumerate() {
            speed.y -= 16.0 * delta;
            let far = vec3(ball.at.x, 0.0, ball.at.z);
            // The floor is a very flat bowl.
            *speed += far * (-0.75 * delta);
            let is_down = ball.at.y < ball.radius + 0.02;
            let drag = 1.0 - if is_down { 0.42 } else { 0.05 } * delta;
            *speed = vec3(speed.x * drag, speed.y, speed.z * drag);
            ball.at += *speed * delta;
            if ball.at.y < ball.radius {
                ball.at.y = ball.radius;
                if speed.y < -1.6 {
                    self.clinks.play(nth, -speed.y * 0.5, true);
                    speed.y *= -0.38;
                } else {
                    speed.y = 0.0;
                }
            }
            let out = far.length() - (EDGE - ball.radius);
            if out > 0.0 {
                let back = far.normalized();
                ball.at += back * -out;
                let hit = speed.dot(back);
                if hit > 0.0 {
                    *speed += back * (-1.6 * hit);
                }
            }
            // What rolls turns, about what lies across its way.
            let turn = vec3(speed.z, 0.0, -speed.x) * (delta / ball.radius);
            ball.pole = (ball.pole + turn.cross(ball.pole)).normalized();
        }

        for one in 0..BALLS {
            for two in one + 1..BALLS {
                let off = self.balls[two].at - self.balls[one].at;
                let reach = self.balls[one].radius + self.balls[two].radius;
                let square = off.dot(off);
                if square >= reach * reach {
                    continue;
                }
                let far = square.sqrt();
                let way = off.normalized();
                let [heavy, other] = [one, two].map(|nth| self.balls[nth].radius.powi(3));
                let share = other / (heavy + other);
                self.balls[one].at += way * ((far - reach) * share);
                self.balls[two].at += way * ((reach - far) * (1.0 - share));
                let meets = (self.speeds[one] - self.speeds[two]).dot(way);
                if meets > 0.0 {
                    let kick = 1.86 * meets;
                    self.speeds[one] += way * (-kick * share);
                    self.speeds[two] += way * (kick * (1.0 - share));
                    if meets > 0.35 {
                        let small = if heavy < other { one } else { two };
                        self.clinks.play(small, meets, false);
                    }
                }
            }
        }
    }

    /// Where the pointer is on the floor.
    fn on_floor(&self) -> Option<Vec3> {
        let half = self.stage.width / 2.0;
        let off = self.pointer - middle(self.stage);
        let way = self.camera.way(off.x / half, off.y / half);

        (way.y < -0.05).then(|| self.camera.at + way * (-self.camera.at.y / way.y))
    }

    fn scatter(&mut self) {
        for speed in &mut self.speeds {
            let way = self.random.range(0.0..TAU);
            let force = self.random.range(2.0..7.0);
            *speed += vec3(
                way.cos() * force,
                self.random.range(3.0..8.5),
                way.sin() * force,
            );
        }
    }

    /// Fewer pixels where there are too many to draw in time.
    fn keep_up(&mut self, delta: f32) {
        let keys = [Key::Digit1, Key::Digit2, Key::Digit3];
        for (key, &width) in keys.into_iter().zip(&WIDTHS[2..]) {
            if key_pressed(key) {
                self.view = View::new(width);
                self.late = f32::NEG_INFINITY;
            }
        }
        let is_late = delta > 1.0 / 48.0;
        self.late += if is_late { delta } else { -delta };
        if self.late.is_finite() {
            self.late = self.late.max(-0.4);
        }
        let less = WIDTHS
            .iter()
            .rev()
            .find(|&&width| width < self.view.width());
        if let Some(&less) = less.filter(|_| self.late > 0.5) {
            self.view = View::new(less);
            self.late = -0.4;
        }
    }
}

impl Script for Marbles {
    fn init(stage: Size) -> Self {
        let mut random = Random::new(23);
        let balls = std::array::from_fn(|nth| {
            let (stuff, color, radius) = LOOKS[nth];
            let around = nth as f32 * 2.399_963;
            let far = 0.98 * (nth as f32).sqrt();

            Ball {
                at: vec3(
                    around.cos() * far,
                    1.6 + nth as f32 * 0.55,
                    around.sin() * far,
                ),
                radius,
                color: light(color),
                stuff,
                pole: vec3(random.range(-1.0..1.0), random.range(-1.0..1.0), 0.6).normalized(),
            }
        });
        let picture = Picture::new();
        picture.set_size(stage.width, stage.height);
        root().add(&picture);
        let say = |text, y, label: Label| {
            let mut label = label;
            label.say(text);
            label.put(44.0, y);
            root().add(&label);
        };
        say("Marbles", 640.0, Label::new(44.0, Color::WHITE, 1.6));
        let note = Label::new(19.0, Color::WHITE.with_alpha(0.75), 0.3);
        say(
            "Ray traced by the script, on every frame. Push them.",
            670.0,
            note,
        );

        Self {
            balls,
            speeds: [Vec3::ZERO; BALLS],
            camera: Camera::looking(vec3(0.0, 4.0, -9.0), Vec3::ZERO, 0.62),
            view: View::new(WIDTHS[2]),
            random,
            time: 0.0,
            pointer: Vec2::ZERO,
            idle: 99.0,
            next: 5.0,
            late: -1.0,
            clinks: Clinks::new(&balls),
            stage,
            picture,
        }
    }

    fn update(&mut self, delta: f32) {
        self.keep_up(delta);
        let delta = delta.min(1.0 / 30.0);
        self.clinks.update();
        self.time += delta;
        self.idle += delta;
        self.next -= delta;

        let press = pointer();
        let pointer = Vec2::from(press.position);
        let moved = pointer - self.pointer;
        self.pointer = pointer;
        if moved.length() > 0.5 && self.time > 0.2 {
            self.idle = 0.0;
            if let Some(at) = self.on_floor() {
                self.push(at, 1.5, (moved.length() * 0.09).min(2.2));
            }
        }
        if press.pressed {
            self.idle = 0.0;
            if let Some(at) = self.on_floor() {
                self.push(at, 3.4, 10.0);
            }
        }
        if key_pressed(Key::Space) {
            self.scatter();
        }
        if self.next < 0.0 && self.idle > 3.0 {
            self.next = self.random.range(3.2..5.0);
            if self.random.chance(0.4) {
                self.scatter();
            } else {
                let way = self.random.range(0.0..TAU);
                let at = vec3(way.cos() * 2.0, 0.0, way.sin() * 2.0);
                self.push(at, 4.2, 8.5);
            }
        }
        for _ in 0..3 {
            self.roll(delta / 3.0);
        }

        let turn = self.time * 0.13 - PI / 2.0;
        let far = 9.4 + (self.time * 0.21).sin() * 1.3;
        let high = 3.5 + (self.time * 0.17).sin() * 1.5;
        let from = vec3(turn.cos() * far, high, turn.sin() * far);
        self.camera = Camera::looking(from, vec3(0.0, 0.55, 0.0), 0.6);
        self.view
            .paint(&Scene::new(self.balls), &self.camera, &self.picture);
    }
}

export!(Marbles);
