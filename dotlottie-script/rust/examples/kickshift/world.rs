//! The arena and what moves in it: cars, the ball and the boost pads.
//!
//! Cars drive on the floor and leave it only to jump; the ball flies. The
//! walls stand straight up from the outline of the pitch, which is a box
//! with round corners and a goal let into each end.

use std::f32::consts::PI;

use super::v3::{approach, heading, v3, V3};

pub const HALF_LEN: f32 = 1000.0;
pub const HALF_WID: f32 = 620.0;
pub const CORNER: f32 = 200.0;
pub const GOAL_HALF: f32 = 190.0;
pub const GOAL_DEPTH: f32 = 150.0;
pub const GOAL_HEIGHT: f32 = 125.0;
pub const WALL_HEIGHT: f32 = 150.0;
pub const CEILING: f32 = 620.0;

pub const BALL_R: f32 = 38.0;
pub const CAR_HALF_LEN: f32 = 56.0;
pub const CAR_HALF_WID: f32 = 29.0;
pub const CAR_HEIGHT: f32 = 42.0;
/// How far from a wall the middle of a car stays.
const CAR_REACH: f32 = 34.0;

pub const GRAVITY: f32 = 980.0;
pub const MAX_DRIVE: f32 = 640.0;
pub const MAX_BOOST: f32 = 1040.0;
const MAX_REVERSE: f32 = 380.0;
const ACCEL: f32 = 880.0;
const BOOST_ACCEL: f32 = 1350.0;
const BRAKE: f32 = 1900.0;
const COAST: f32 = 260.0;
const JUMP_SPEED: f32 = 400.0;
const DODGE_SPEED: f32 = 330.0;
pub const FLIP_TIME: f32 = 0.6;
const BOOST_BURN: f32 = 30.0;
pub const MAX_BALL_SPEED: f32 = 1750.0;
/// Seconds a wrecked car is gone.
pub const WRECK_TIME: f32 = 2.6;

/// What the driver of a car asks of it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    /// From -1, reverse, to 1.
    pub throttle: f32,
    /// From -1, left, to 1.
    pub steer: f32,
    pub boost: bool,
    pub jump: bool,
    pub drift: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub goals: u32,
    pub assists: u32,
    pub saves: u32,
    pub shots: u32,
    pub wrecks: u32,
    pub touches: u32,
    pub points: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Car {
    /// 0 defends the goal at `-x`, 1 the goal at `+x`.
    pub team: u8,
    pub pos: V3,
    pub vel: V3,
    pub heading: f32,
    /// Where the front wheels point, from -1 to 1.
    pub steer: f32,
    /// From 0 to 100.
    pub boost: f32,
    pub boosting: bool,
    pub on_ground: bool,
    jumps: u8,
    air_time: f32,
    /// From 1 as a flip starts down to 0.
    pub flip: f32,
    /// The way of the flip, as ahead and to the right.
    pub flip_way: (f32, f32),
    /// How far the body leans in a turn and under power, for show.
    pub lean: (f32, f32),
    /// Seconds until a wrecked car returns; 0 for one that drives.
    pub wrecked: f32,
    pub fast: bool,
    /// How hard the tyres slide sideways, from 0 to 1.
    pub slide: f32,
    was_jumping: bool,
    pub controls: Controls,
    pub stats: Stats,
    last_shot: f32,
}

impl Car {
    pub fn new(team: u8) -> Self {
        Self {
            team,
            pos: V3::ZERO,
            vel: V3::ZERO,
            heading: 0.0,
            steer: 0.0,
            boost: 34.0,
            boosting: false,
            on_ground: true,
            jumps: 0,
            air_time: 0.0,
            flip: 0.0,
            flip_way: (1.0, 0.0),
            lean: (0.0, 0.0),
            wrecked: 0.0,
            fast: false,
            slide: 0.0,
            was_jumping: false,
            controls: Controls::default(),
            stats: Stats::default(),
            last_shot: -10.0,
        }
    }

    pub fn alive(&self) -> bool {
        self.wrecked <= 0.0
    }

    pub fn forward(&self) -> V3 {
        heading(self.heading)
    }

    /// The goal line it attacks, as `x`.
    pub fn attacks(&self) -> f32 {
        if self.team == 0 {
            HALF_LEN
        } else {
            -HALF_LEN
        }
    }

    pub fn place(&mut self, pos: V3, facing: f32) {
        self.pos = pos;
        self.vel = V3::ZERO;
        self.heading = facing;
        self.steer = 0.0;
        self.on_ground = true;
        self.jumps = 0;
        self.flip = 0.0;
        self.lean = (0.0, 0.0);
        self.wrecked = 0.0;
        self.boosting = false;
        self.slide = 0.0;
    }

    fn step(&mut self, dt: f32, grip_scale: f32, events: &mut Vec<Event>, index: usize) {
        let c = self.controls;
        let pressed = c.jump && !self.was_jumping;
        self.was_jumping = c.jump;
        let fwd = heading(self.heading);
        let right = v3(-fwd.y, fwd.x, 0.0);
        let mut along = self.vel.dot(fwd);
        let mut across = self.vel.dot(right);
        self.steer = approach(self.steer, c.steer.clamp(-1.0, 1.0), 7.0 * dt);
        self.boosting = c.boost && self.boost > 0.0;
        if self.boosting {
            self.boost = (self.boost - BOOST_BURN * dt).max(0.0);
        }

        if self.on_ground {
            let pace = (along.abs() / MAX_BOOST).min(1.0);
            let mut rate = (3.5 - 1.7 * pace) * (along.abs() / 150.0).min(1.0);
            if c.drift {
                rate *= 1.45;
            }
            self.heading += self.steer * rate * along.signum() * dt;

            if self.boosting {
                along += BOOST_ACCEL * dt;
            } else if c.throttle > 0.05 {
                if along < 0.0 {
                    along += BRAKE * dt;
                } else if along < MAX_DRIVE {
                    along = (along + ACCEL * c.throttle * dt).min(MAX_DRIVE);
                }
            } else if c.throttle < -0.05 {
                if along > 0.0 {
                    along -= BRAKE * dt;
                } else {
                    along = (along + ACCEL * c.throttle * dt).max(-MAX_REVERSE);
                }
            } else {
                along = approach(along, 0.0, COAST * dt);
            }
            if along > MAX_DRIVE && !self.boosting {
                along = approach(along, MAX_DRIVE, 420.0 * dt);
            }
            along = along.clamp(-MAX_REVERSE, MAX_BOOST);

            let grip = if c.drift { 1.6 } else { 9.0 } * grip_scale;
            self.slide = (across.abs() / 260.0).min(1.0);
            across *= (-grip * dt).exp();
            // The heading turned: the speed is laid along the new one.
            let fwd = heading(self.heading);
            let right = v3(-fwd.y, fwd.x, 0.0);
            self.vel = fwd * along + right * across;

            if pressed {
                self.vel.z = JUMP_SPEED;
                self.on_ground = false;
                self.jumps = 1;
                self.air_time = 0.0;
                events.push(Event::Jump(index));
            }
        } else {
            self.air_time += dt;
            self.slide = 0.0;
            self.vel.z -= GRAVITY * dt;
            self.heading += self.steer * 2.4 * dt;
            if self.boosting {
                let speed = self.vel.flat();
                let pushed = speed + heading(self.heading) * (BOOST_ACCEL * 0.7 * dt);
                self.vel.x = pushed.x;
                self.vel.y = pushed.y;
                let flat = self.vel.len2();
                if flat > MAX_BOOST {
                    self.vel.x *= MAX_BOOST / flat;
                    self.vel.y *= MAX_BOOST / flat;
                }
            }
            if pressed && self.jumps == 1 && self.air_time < 1.3 {
                self.jumps = 2;
                let mut way = (if c.throttle < -0.3 { -1.0 } else { 1.0 }, c.steer);
                if c.steer.abs() > 0.6 && c.throttle.abs() < 0.3 {
                    way.0 = 0.0;
                }
                let len = (way.0 * way.0 + way.1 * way.1).sqrt().max(1e-3);
                way = (way.0 / len, way.1 / len);
                let fwd = heading(self.heading);
                let right = v3(-fwd.y, fwd.x, 0.0);
                self.vel += (fwd * way.0 + right * way.1) * DODGE_SPEED;
                self.vel.z = self.vel.z.max(60.0);
                self.flip = 1.0;
                self.flip_way = way;
                events.push(Event::Dodge(index));
            }
        }

        if self.flip > 0.0 {
            self.flip = (self.flip - dt / FLIP_TIME).max(0.0);
        }
        self.pos += self.vel * dt;
        if !self.on_ground && self.pos.z <= 0.0 {
            self.pos.z = 0.0;
            self.vel.z = 0.0;
            self.on_ground = true;
            self.jumps = 0;
            self.flip = 0.0;
            events.push(Event::Land(index));
        }

        if let Some(normal) = confine(&mut self.pos, CAR_REACH, true) {
            let into = self.vel.dot(normal);
            if into < 0.0 {
                self.vel -= normal * (into * 1.25);
                if into < -260.0 {
                    events.push(Event::Thud(self.pos, (-into / 900.0).min(1.0)));
                }
            }
        }

        let speed = self.vel.len2();
        self.fast = speed > MAX_BOOST * 0.9;
        // The body leans out of a turn and back under power.
        let turning = if self.on_ground {
            self.steer * (speed / MAX_BOOST).min(1.0)
        } else {
            0.0
        };
        let squat = if self.boosting { 1.0 } else { 0.0 };
        self.lean.0 = approach(self.lean.0, -turning * 0.11, 0.9 * dt);
        self.lean.1 = approach(self.lean.1, squat * 0.05, 0.5 * dt);
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Ball {
    pub pos: V3,
    pub vel: V3,
    /// How far it has rolled, and which way, for drawing it.
    pub rolled: f32,
    pub roll_way: f32,
}

impl Ball {
    pub fn new() -> Self {
        Self {
            pos: v3(0.0, 0.0, BALL_R),
            vel: V3::ZERO,
            rolled: 0.0,
            roll_way: 0.0,
        }
    }

    /// Where it will be after `time` seconds if nothing touches it but the
    /// floor: good enough to drive at.
    pub fn ahead(&self, time: f32) -> V3 {
        let mut pos = self.pos;
        let mut vel = self.vel;
        let step = 1.0 / 30.0;
        let mut left = time;
        while left > 0.0 {
            let dt = left.min(step);
            vel.z -= GRAVITY * dt;
            pos += vel * dt;
            if pos.z < BALL_R {
                pos.z = BALL_R;
                vel.z = if vel.z < -80.0 { -vel.z * 0.62 } else { 0.0 };
            }
            if pos.x.abs() > HALF_LEN - BALL_R && pos.y.abs() > GOAL_HALF {
                pos.x = (HALF_LEN - BALL_R) * pos.x.signum();
                vel.x = -vel.x * 0.7;
            }
            if pos.y.abs() > HALF_WID - BALL_R {
                pos.y = (HALF_WID - BALL_R) * pos.y.signum();
                vel.y = -vel.y * 0.7;
            }
            left -= dt;
        }
        pos
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Pad {
    pub pos: V3,
    pub big: bool,
    /// Seconds until it is full again; 0 when it is.
    pub empty: f32,
}

/// How many of them are big.
pub const BIG_PADS: usize = 6;

impl Pad {
    pub fn is_full(&self) -> bool {
        self.empty <= 0.0
    }
}

/// What happened in a step, for the game to show and sound.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// A car hit the ball: the car, where, how hard from 0 to 1.
    Touch(usize, V3, f32),
    /// The ball hit the floor or a wall.
    Bounce(V3, f32),
    /// A car hit a wall or another car.
    Thud(V3, f32),
    /// The team that scored, where the ball went in, who scored and who
    /// passed to them.
    Goal(u8, V3, Option<usize>, Option<usize>),
    Pickup(usize, bool, V3),
    /// The victim and the car that hit it.
    Wreck(usize, usize, V3),
    Jump(usize),
    Dodge(usize),
    Land(usize),
    /// A car earned points for something worth naming.
    Feat(usize, Feat),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feat {
    Goal,
    Assist,
    Save,
    Shot,
    Wreck,
    Clear,
}

impl Feat {
    pub fn points(self) -> u32 {
        match self {
            Feat::Goal => 100,
            Feat::Assist => 50,
            Feat::Save => 60,
            Feat::Shot => 20,
            Feat::Wreck => 30,
            Feat::Clear => 20,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Feat::Goal => "GOAL",
            Feat::Assist => "ASSIST",
            Feat::Save => "SAVE",
            Feat::Shot => "SHOT ON GOAL",
            Feat::Wreck => "WRECK",
            Feat::Clear => "CLEARANCE",
        }
    }
}

/// Pushes a ball of radius `r` on the floor plan back inside the arena and
/// returns the way the wall it met faces. `goals` is whether it is low
/// enough to pass into a goal.
pub fn confine(p: &mut V3, r: f32, goals: bool) -> Option<V3> {
    let (sx, sy) = (p.x.signum(), p.y.signum());
    let (ax, ay) = (p.x.abs(), p.y.abs());
    let mut normal = None;

    if goals && ax > HALF_LEN && ay < GOAL_HALF {
        // Inside a goal.
        if ax > HALF_LEN + GOAL_DEPTH - r {
            p.x = sx * (HALF_LEN + GOAL_DEPTH - r);
            normal = Some(v3(-sx, 0.0, 0.0));
        }
        if ay > GOAL_HALF - r {
            p.y = sy * (GOAL_HALF - r);
            normal = Some(v3(0.0, -sy, 0.0));
        }
        return normal;
    }
    if goals && ay <= GOAL_HALF - r {
        // In front of a goal, clear of the posts.
        return None;
    }
    if goals && ay < GOAL_HALF && ax > HALF_LEN - r {
        // Against a post.
        let post = v3(sx * HALF_LEN, sy * GOAL_HALF, 0.0);
        let away = v3(p.x - post.x, p.y - post.y, 0.0);
        let far = away.len2();
        if far < r {
            let out = if far > 1e-3 {
                away * (1.0 / far)
            } else {
                v3(-sx, 0.0, 0.0)
            };
            p.x = post.x + out.x * r;
            p.y = post.y + out.y * r;
            return Some(out);
        }
        return None;
    }

    if ax > HALF_LEN - r {
        p.x = sx * (HALF_LEN - r);
        normal = Some(v3(-sx, 0.0, 0.0));
    }
    if ay > HALF_WID - r {
        p.y = sy * (HALF_WID - r);
        normal = Some(v3(0.0, -sy, 0.0));
    }
    let (cx, cy) = (HALF_LEN - CORNER, HALF_WID - CORNER);
    if ax > cx && ay > cy {
        let (dx, dy) = (ax - cx, ay - cy);
        let far = (dx * dx + dy * dy).sqrt();
        if far > CORNER - r {
            let k = (CORNER - r) / far;
            p.x = sx * (cx + dx * k);
            p.y = sy * (cy + dy * k);
            normal = Some(v3(-sx * dx / far, -sy * dy / far, 0.0));
        }
    }
    normal
}

/// Half the width of the pitch at `x`, narrower in the round corners.
pub fn half_width_at(x: f32) -> f32 {
    let into = x.abs() - (HALF_LEN - CORNER);
    if into <= 0.0 {
        HALF_WID
    } else {
        let into = into.min(CORNER);
        HALF_WID - CORNER + (CORNER * CORNER - into * into).sqrt()
    }
}

/// Where a car of a team of `size` waits for the kickoff, and how it faces.
pub fn kickoff_spot(team: u8, place: usize, size: usize) -> (V3, f32) {
    const SPOTS: [[(f32, f32); 3]; 3] = [
        [(-520.0, 0.0), (0.0, 0.0), (0.0, 0.0)],
        [(-540.0, -170.0), (-700.0, 150.0), (0.0, 0.0)],
        [(-540.0, -200.0), (-540.0, 200.0), (-860.0, 0.0)],
    ];
    let (x, y) = SPOTS[size.clamp(1, 3) - 1][place.min(2)];
    if team == 0 {
        let at = v3(x, y, 0.0);
        (at, (-y).atan2(-x))
    } else {
        let at = v3(-x, -y, 0.0);
        (at, y.atan2(x))
    }
}

pub struct World {
    pub cars: Vec<Car>,
    pub ball: Ball,
    pub pads: Vec<Pad>,
    /// How well tyres hold, 1 on grass.
    pub grip: f32,
    /// How lively the ball is off floor and walls.
    pub bounce: f32,
    pub events: Vec<Event>,
    pub time: f32,
    /// Whether a ball in a goal counts; off while a goal is being shown.
    pub live: bool,
    /// The last cars to touch the ball, latest first, and when.
    touches: [(usize, f32); 2],
    touch_count: usize,
    /// When each car last touched the ball, to space the sounds.
    last_touch: Vec<f32>,
}

impl World {
    pub fn new(size: usize, grip: f32, bounce: f32) -> Self {
        let mut cars = Vec::new();
        for team in 0..2u8 {
            for _ in 0..size {
                cars.push(Car::new(team));
            }
        }
        let mut pads = Vec::new();
        let mut pad = |x: f32, y: f32, big: bool| {
            pads.push(Pad {
                pos: v3(x, y, 0.0),
                big,
                empty: 0.0,
            })
        };
        for (x, y) in [(850.0, 480.0), (0.0, 545.0)] {
            pad(x, y, true);
            pad(-x, -y, true);
            if x != 0.0 {
                pad(-x, y, true);
                pad(x, -y, true);
            }
        }
        for (x, y) in [
            (250.0, 0.0),
            (620.0, 0.0),
            (0.0, 270.0),
            (330.0, 300.0),
            (690.0, 260.0),
            (430.0, 540.0),
            (880.0, 250.0),
        ] {
            pad(x, y, false);
            pad(-x, -y, false);
            if x != 0.0 && y != 0.0 {
                pad(-x, y, false);
                pad(x, -y, false);
            }
        }
        let count = cars.len();
        let mut world = Self {
            cars,
            ball: Ball::new(),
            pads,
            grip,
            bounce,
            events: Vec::new(),
            time: 0.0,
            live: true,
            touches: [(usize::MAX, -100.0); 2],
            touch_count: 0,
            last_touch: vec![-10.0; count],
        };
        world.kickoff();
        world
    }

    pub fn team_size(&self) -> usize {
        self.cars.len() / 2
    }

    /// Puts everything where a kickoff starts.
    pub fn kickoff(&mut self) {
        let size = self.team_size();
        let mut places = [0usize; 2];
        for car in &mut self.cars {
            let team = car.team as usize;
            let (at, facing) = kickoff_spot(car.team, places[team], size);
            places[team] += 1;
            car.place(at, facing);
            car.boost = 34.0;
            car.controls = Controls::default();
        }
        self.ball = Ball::new();
        for pad in &mut self.pads {
            pad.empty = 0.0;
        }
        self.touches = [(usize::MAX, -100.0); 2];
        self.touch_count = 0;
        self.live = true;
    }

    /// Whether nobody has touched the ball since the kickoff.
    pub fn untouched(&self) -> bool {
        self.touch_count == 0
    }

    pub fn last_toucher(&self) -> Option<usize> {
        (self.touch_count > 0).then_some(self.touches[0].0)
    }

    /// Whether the ball, left alone, crosses the goal line that `team`
    /// defends, and when.
    pub fn threatens(&self, team: u8) -> Option<f32> {
        threat(&self.ball, team)
    }

    pub fn step(&mut self, dt: f32) {
        // Two short steps for every one asked: the ball is fast.
        for _ in 0..2 {
            self.substep(dt * 0.5);
        }
    }

    fn substep(&mut self, dt: f32) {
        self.time += dt;
        let grip = self.grip;
        for index in 0..self.cars.len() {
            let car = &mut self.cars[index];
            if car.wrecked > 0.0 {
                car.wrecked -= dt;
                if car.wrecked <= 0.0 {
                    let side = if car.team == 0 { -1.0 } else { 1.0 };
                    let y = if index % 2 == 0 { -330.0 } else { 330.0 };
                    let facing = if car.team == 0 { 0.0 } else { PI };
                    car.place(v3(side * 860.0, y, 0.0), facing);
                    car.boost = 34.0;
                    self.events.push(Event::Land(index));
                }
                continue;
            }
            car.step(dt, grip, &mut self.events, index);
        }
        self.bump_cars();
        self.move_ball(dt);
        for index in 0..self.cars.len() {
            self.hit_ball(index);
        }
        self.fill_pads(dt);
        if self.live {
            self.watch_goals();
        }
    }

    fn bump_cars(&mut self) {
        let count = self.cars.len();
        for a in 0..count {
            for b in a + 1..count {
                let (one, other) = (self.cars[a], self.cars[b]);
                if !one.alive() || !other.alive() {
                    continue;
                }
                if (one.pos.z - other.pos.z).abs() > CAR_HEIGHT {
                    continue;
                }
                if (one.pos - other.pos).len2() > 2.0 * CAR_HALF_LEN + 10.0 {
                    continue;
                }
                // Each car is two discs, nose and tail.
                let mut deepest = (0.0f32, V3::ZERO, V3::ZERO);
                for i in [-1.0f32, 1.0] {
                    for j in [-1.0f32, 1.0] {
                        let p = one.pos + one.forward() * (i * 27.0);
                        let q = other.pos + other.forward() * (j * 27.0);
                        let gap = (q - p).flat();
                        let depth = 2.0 * CAR_HALF_WID - gap.len2();
                        if depth > deepest.0 {
                            deepest = (depth, gap.norm(), (p + q) * 0.5);
                        }
                    }
                }
                let (depth, normal, at) = deepest;
                if depth <= 0.0 {
                    continue;
                }
                let closing = (one.vel - other.vel).dot(normal);
                let foes = one.team != other.team;
                if foes && closing > 620.0 && (one.fast || other.fast) {
                    // The faster one into the hit wrecks the other.
                    let (victim, by) = if one.vel.dot(normal) > -other.vel.dot(normal) {
                        (b, a)
                    } else {
                        (a, b)
                    };
                    if self.cars[by].fast {
                        self.cars[victim].wrecked = WRECK_TIME;
                        let at = self.cars[victim].pos;
                        self.events.push(Event::Wreck(victim, by, at));
                        self.credit(by, Feat::Wreck);
                        continue;
                    }
                }
                self.cars[a].pos -= normal * (depth * 0.5);
                self.cars[b].pos += normal * (depth * 0.5);
                if closing > 0.0 {
                    let push = normal * (closing * 0.65);
                    self.cars[a].vel -= push;
                    self.cars[b].vel += push;
                    if closing > 240.0 {
                        self.events
                            .push(Event::Thud(at, (closing / 1200.0).min(1.0)));
                    }
                }
            }
        }
    }

    fn move_ball(&mut self, dt: f32) {
        let bounce = self.bounce;
        let ball = &mut self.ball;
        ball.vel.z -= GRAVITY * dt;
        let drag = 1.0 - 0.1 * dt;
        ball.vel = ball.vel * drag;
        let speed = ball.vel.len();
        if speed > MAX_BALL_SPEED {
            ball.vel = ball.vel * (MAX_BALL_SPEED / speed);
        }
        ball.pos += ball.vel * dt;

        if ball.pos.z < BALL_R {
            ball.pos.z = BALL_R;
            if ball.vel.z < -90.0 {
                let power = (-ball.vel.z / 900.0).min(1.0);
                ball.vel.z = -ball.vel.z * 0.6 * bounce;
                self.events.push(Event::Bounce(ball.pos, power));
            } else {
                ball.vel.z = 0.0;
            }
        }
        if ball.pos.z <= BALL_R + 0.5 {
            // Rolling on the floor slows it.
            let flat = ball.vel.len2();
            if flat > 0.0 {
                let slowed = (flat - (55.0 + flat * 0.22) * dt).max(0.0);
                ball.vel.x *= slowed / flat;
                ball.vel.y *= slowed / flat;
            }
        }
        if ball.pos.z > CEILING - BALL_R {
            ball.pos.z = CEILING - BALL_R;
            ball.vel.z = -ball.vel.z.abs() * 0.6;
        }

        let (sx, ax, ay) = (ball.pos.x.signum(), ball.pos.x.abs(), ball.pos.y.abs());
        let in_goal = ax > HALF_LEN && ay < GOAL_HALF;
        if in_goal {
            // Under the net.
            if ball.pos.z > GOAL_HEIGHT - BALL_R {
                ball.pos.z = GOAL_HEIGHT - BALL_R;
                ball.vel.z = -ball.vel.z.abs() * 0.4;
            }
        } else if ay < GOAL_HALF && (ax - HALF_LEN).abs() < BALL_R {
            // The crossbar, seen from the side.
            let (dx, dz) = (ax - HALF_LEN, ball.pos.z - GOAL_HEIGHT);
            let far = (dx * dx + dz * dz).sqrt();
            if far < BALL_R && far > 1e-3 {
                let (nx, nz) = (dx / far, dz / far);
                ball.pos.x = sx * (HALF_LEN + nx * BALL_R);
                ball.pos.z = GOAL_HEIGHT + nz * BALL_R;
                let into = ball.vel.x * sx * nx + ball.vel.z * nz;
                if into < 0.0 {
                    ball.vel.x -= sx * nx * into * 1.7;
                    ball.vel.z -= nz * into * 1.7;
                    self.events
                        .push(Event::Bounce(ball.pos, (-into / 900.0).min(1.0)));
                }
            }
        }
        let low = in_goal || ball.pos.z < GOAL_HEIGHT;
        if let Some(normal) = confine(&mut ball.pos, BALL_R, low) {
            let into = ball.vel.dot(normal);
            if into < 0.0 {
                ball.vel -= normal * (into * (1.0 + 0.74 * bounce));
                if into < -120.0 {
                    self.events
                        .push(Event::Bounce(ball.pos, (-into / 1000.0).min(1.0)));
                }
            }
        }

        let flat = ball.vel.len2();
        if flat > 8.0 {
            ball.rolled += flat * dt;
            ball.roll_way = ball.vel.y.atan2(ball.vel.x);
        }
    }

    fn hit_ball(&mut self, index: usize) {
        let car = self.cars[index];
        if !car.alive() {
            return;
        }
        let rel = self.ball.pos - car.pos;
        if rel.len2() > CAR_HALF_LEN + CAR_HALF_WID + BALL_R {
            return;
        }
        let (sin, cos) = car.heading.sin_cos();
        let local = rel.turned(-sin, cos);
        let closest = v3(
            local.x.clamp(-CAR_HALF_LEN, CAR_HALF_LEN),
            local.y.clamp(-CAR_HALF_WID, CAR_HALF_WID),
            local.z.clamp(0.0, CAR_HEIGHT),
        );
        let gap = local - closest;
        let far = gap.len();
        if far >= BALL_R {
            return;
        }
        let out = if far > 1e-3 {
            gap * (1.0 / far)
        } else {
            v3(1.0, 0.0, 0.0)
        };
        let normal = out.turned(sin, cos);
        let was_threat = threat(&self.ball, car.team);
        let ball = &mut self.ball;
        ball.pos += normal * (BALL_R - far);
        let closing = (ball.vel - car.vel).dot(normal);
        if closing >= 0.0 {
            return;
        }
        let kick = -1.55 * closing;
        ball.vel += normal * (kick * 0.94);
        let drive = car.vel.dot(normal).max(0.0);
        ball.vel += normal * (drive * 0.22);
        // A hit along the floor lifts the ball a little; a flip drives it.
        ball.vel.z += 0.16 * kick + if car.on_ground { 30.0 } else { 0.0 };
        if car.flip > 0.25 {
            let fwd = car.forward();
            let right = v3(-fwd.y, fwd.x, 0.0);
            let way = fwd * car.flip_way.0 + right * car.flip_way.1;
            ball.vel += way * 340.0;
            ball.vel.z += 120.0;
        }
        let slowed = normal.flat() * (kick * 0.07);
        self.cars[index].vel -= slowed;
        let power = (kick / 1500.0).min(1.0);
        let at = self.ball.pos - normal * BALL_R;

        if self.time - self.last_touch[index] > 0.12 {
            self.events.push(Event::Touch(index, at, power));
            self.cars[index].stats.touches += 1;
            self.cars[index].stats.points += 2;
        }
        self.last_touch[index] = self.time;
        if self.touch_count == 0 || self.touches[0].0 != index {
            self.touches[1] = self.touches[0];
            self.touch_count = (self.touch_count + 1).min(2);
        }
        self.touches[0] = (index, self.time);

        if !self.live {
            return;
        }
        // What the touch was worth.
        let foe = 1 - car.team;
        if was_threat.is_some_and(|when| when < 2.2) && threat(&self.ball, car.team).is_none() {
            let near_goal = (car.pos.x - (-car.attacks())).abs() < 420.0;
            self.credit(index, if near_goal { Feat::Save } else { Feat::Clear });
        } else if threat(&self.ball, foe).is_some_and(|when| when < 2.5)
            && self.time - self.cars[index].last_shot > 1.5
        {
            self.cars[index].last_shot = self.time;
            self.credit(index, Feat::Shot);
        }
    }

    fn credit(&mut self, index: usize, feat: Feat) {
        let stats = &mut self.cars[index].stats;
        stats.points += feat.points();
        match feat {
            Feat::Goal => stats.goals += 1,
            Feat::Assist => stats.assists += 1,
            Feat::Save => stats.saves += 1,
            Feat::Shot => stats.shots += 1,
            Feat::Wreck => stats.wrecks += 1,
            Feat::Clear => {}
        }
        self.events.push(Event::Feat(index, feat));
    }

    fn fill_pads(&mut self, dt: f32) {
        for pad in &mut self.pads {
            if pad.empty > 0.0 {
                pad.empty = (pad.empty - dt).max(0.0);
                continue;
            }
            let reach = if pad.big { 78.0 } else { 58.0 };
            for (index, car) in self.cars.iter_mut().enumerate() {
                if !car.alive() || car.pos.z > 40.0 || car.boost >= 100.0 {
                    continue;
                }
                if (car.pos - pad.pos).len2() < reach {
                    car.boost = if pad.big {
                        100.0
                    } else {
                        (car.boost + 14.0).min(100.0)
                    };
                    pad.empty = if pad.big { 9.0 } else { 4.0 };
                    self.events.push(Event::Pickup(index, pad.big, pad.pos));
                    break;
                }
            }
        }
    }

    fn watch_goals(&mut self) {
        let ball = self.ball;
        if ball.pos.x.abs() < HALF_LEN + BALL_R * 0.7 || ball.pos.y.abs() > GOAL_HALF {
            return;
        }
        let scored: u8 = if ball.pos.x > 0.0 { 0 } else { 1 };
        self.live = false;
        // The scorer is the last of the scoring team to touch it; a pass
        // from a team mate just before is an assist.
        let recent = &self.touches[..self.touch_count];
        let of_team = |&&(car, _): &&(usize, f32)| self.cars[car].team == scored;
        let scorer = recent.iter().find(of_team).map(|&(car, _)| car);
        let helper = match (scorer, recent) {
            (Some(scorer), [(first, when), (second, earlier)])
                if *first == scorer
                    && self.cars[*second].team == scored
                    && when - earlier < 7.0 =>
            {
                Some(*second)
            }
            _ => None,
        };
        if let Some(scorer) = scorer {
            self.credit(scorer, Feat::Goal);
        }
        if let Some(helper) = helper {
            self.credit(helper, Feat::Assist);
        }
        self.events
            .push(Event::Goal(scored, ball.pos, scorer, helper));
    }
}

/// When the ball, left alone, crosses the goal line `team` defends.
fn threat(ball: &Ball, team: u8) -> Option<f32> {
    let line = if team == 0 { -HALF_LEN } else { HALF_LEN };
    let toward = ball.vel.x * line.signum();
    if toward < 220.0 {
        return None;
    }
    let when = (line - ball.pos.x) / ball.vel.x;
    if !(0.0..3.5).contains(&when) {
        return None;
    }
    let at = ball.ahead(when);
    (at.y.abs() < GOAL_HALF - 8.0 && at.z < GOAL_HEIGHT).then_some(when)
}
