//! A match: the world, the bots in it, the camera on it, and the run of
//! play from the first kickoff to the final whistle.

use std::collections::VecDeque;
use std::f32::consts::PI;

use dotlottie_script::*;

use super::{
    ai::{self, Bot},
    data::{clear_of, ARENAS, MATES, RIVALS},
    draw::{CarLook, FxKind, Scene, Snapshot},
    parts::center,
    sfx::{Audio, Cue},
    v3::{approach, heading, turn_to, v3, V3},
    world::{Controls, Event, Feat, World, BALL_R, HALF_LEN, HALF_WID},
};

/// The world moves in steps of this many seconds, whatever the frame rate.
pub const STEP: f32 = 1.0 / 60.0;
/// Pictures a second the replay keeps, and how many.
const TAPE_RATE: f32 = 30.0;
const TAPE_LEN: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Bots playing for nobody, behind the menus.
    Attract,
    /// A car parked for the garage to look at.
    Showcase,
    Quick,
    /// A round of the cup.
    Cup(usize),
    /// A car, a ball and no clock.
    Free,
}

#[derive(Clone, Copy, Debug)]
pub struct Setup {
    pub kind: Kind,
    pub arena: usize,
    /// Cars a side.
    pub size: usize,
    /// Seconds.
    pub length: f32,
    pub skill: f32,
    pub rival: usize,
    pub model: usize,
    pub paint: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Intro,
    Countdown,
    Play,
    Goal,
    Replay,
    Final,
    Done,
}

/// Something for the screen to say.
pub enum Note {
    /// Large words, small words under them, and a colour.
    Banner(String, String, u32),
    /// 3, 2, 1, and 0 for go.
    Count(u8),
    Feat(Feat),
    Info(String),
}

pub struct Match {
    pub setup: Setup,
    pub world: World,
    pub scene: Scene,
    bots: Vec<Option<Bot>>,
    pub looks: Vec<CarLook>,
    pub player: Option<usize>,
    pub names: [String; 2],
    pub colors: [u32; 2],
    pub score: [u32; 2],
    /// Seconds left, or seconds of overtime played.
    pub clock: f32,
    pub overtime: bool,
    pub phase: Phase,
    /// Seconds in this phase.
    pub since: f32,
    time: f32,
    last: Snapshot,
    now: Snapshot,
    /// What was drawn last: the world part of the way between two steps.
    pub view: Snapshot,
    carry: f32,
    tape: VecDeque<Snapshot>,
    ticks: u32,
    replay_at: f32,
    goal_at: V3,
    pub input: Controls,
    pub ball_cam: bool,
    cam_yaw: f32,
    eye: V3,
    port: Rect,
    zoom: f32,
    shake: f32,
    counted: i32,
    think: f32,
    dust: f32,
    whoosh: f32,
    pub notes: Vec<Note>,
}

impl Match {
    pub fn new(setup: Setup, layer: &Group, port: Rect) -> Self {
        let arena = &ARENAS[setup.arena % ARENAS.len()];
        let kind = setup.kind;
        let size = match kind {
            Kind::Attract => 2,
            Kind::Showcase | Kind::Free => 1,
            _ => setup.size.clamp(1, 3),
        };
        let mut world = World::new(size, arena.grip, arena.bounce);
        if matches!(kind, Kind::Showcase | Kind::Free) {
            world.cars.truncate(1);
        }
        let rival = &RIVALS[setup.rival % RIVALS.len()];
        let host = &RIVALS[(setup.rival + 3) % RIVALS.len()];
        let home = setup.paint;
        let away = clear_of(rival.color, home);
        let mut looks = Vec::new();
        let mut bots = Vec::new();
        for (index, car) in world.cars.iter().enumerate() {
            let place = index % size;
            let seed = 0x9E37 * (index as u32 + 1) + setup.rival as u32 * 77 + setup.arena as u32;
            let (look, bot) = if car.team == 1 {
                (
                    CarLook {
                        model: rival.cars[place],
                        paint: away,
                        name: rival.drivers[place].into(),
                        team: 1,
                        is_player: false,
                    },
                    Some(Bot::new(setup.skill - 0.05 * place as f32, seed)),
                )
            } else if kind == Kind::Attract {
                (
                    CarLook {
                        model: host.cars[place],
                        paint: home,
                        name: host.drivers[place].into(),
                        team: 0,
                        is_player: false,
                    },
                    Some(Bot::new(setup.skill - 0.05 * place as f32, seed)),
                )
            } else if place == 0 {
                (
                    CarLook {
                        model: setup.model,
                        paint: home,
                        name: if kind == Kind::Showcase { "" } else { "YOU" }.into(),
                        team: 0,
                        is_player: true,
                    },
                    None,
                )
            } else {
                (
                    CarLook {
                        model: (setup.model + place) % 3,
                        paint: home,
                        name: MATES[place - 1].into(),
                        team: 0,
                        is_player: false,
                    },
                    Some(Bot::new(0.3 + 0.45 * setup.skill, seed)),
                )
            };
            looks.push(look);
            bots.push(bot);
        }
        let player = (!matches!(kind, Kind::Attract | Kind::Showcase)).then_some(0);
        if kind == Kind::Showcase {
            world.cars[0].place(v3(-40.0, 30.0, 0.0), 0.6);
            world.ball.pos = v3(-760.0, 380.0, BALL_R);
        }

        let mut scene = Scene::new(arena, layer);
        scene.resize(port);
        scene.set_colors(home, away);
        scene.set_cars(&looks);
        scene.set_pads(&world.pads);
        let now = Snapshot::of(&world);
        let names = if kind == Kind::Attract {
            [host.short.to_string(), rival.short.to_string()]
        } else {
            ["YOU".to_string(), rival.short.to_string()]
        };
        let mut game = Self {
            setup,
            world,
            scene,
            bots,
            looks,
            player,
            names,
            colors: [home, away],
            score: [0, 0],
            clock: setup.length,
            overtime: false,
            phase: Phase::Intro,
            since: 0.0,
            time: 0.0,
            last: now.clone(),
            view: now.clone(),
            now,
            carry: 0.0,
            tape: VecDeque::new(),
            ticks: 0,
            replay_at: 0.0,
            goal_at: V3::ZERO,
            input: Controls::default(),
            ball_cam: true,
            cam_yaw: 0.0,
            eye: V3::ZERO,
            port,
            zoom: 1.0,
            shake: 0.0,
            counted: -1,
            think: 0.0,
            dust: 0.0,
            whoosh: 0.0,
            notes: Vec::new(),
        };
        match kind {
            Kind::Attract => game.phase = Phase::Play,
            Kind::Showcase => game.phase = Phase::Done,
            Kind::Free => game.phase = Phase::Countdown,
            _ => {
                let title = match kind {
                    Kind::Cup(round) => super::data::CUP[round.min(3)].3,
                    _ => "KICKOFF",
                };
                game.notes.push(Note::Banner(
                    arena.name.into(),
                    format!("{title}  -  YOU vs {}", rival.name),
                    0xFFFFFF,
                ));
            }
        }
        game
    }

    pub fn resize(&mut self, port: Rect) {
        self.port = port;
        self.scene.resize(port);
    }

    pub fn destroy(self) {
        self.scene.destroy();
    }

    pub fn arena_map(&self) -> &'static str {
        ARENAS[self.setup.arena % ARENAS.len()].map
    }

    pub fn replaying(&self) -> bool {
        self.phase == Phase::Replay
    }

    /// Whether the player has the wheel.
    pub fn driving(&self) -> bool {
        self.player.is_some() && matches!(self.phase, Phase::Play | Phase::Goal | Phase::Countdown)
    }

    fn enter(&mut self, phase: Phase) {
        self.phase = phase;
        self.since = 0.0;
        self.counted = -1;
    }

    fn sync(&mut self) {
        self.now = Snapshot::of(&self.world);
        self.last = self.now.clone();
        self.carry = 0.0;
    }

    fn kickoff(&mut self) {
        self.world.kickoff();
        self.sync();
    }

    /// A tap or a key that means "get on with it".
    pub fn hurry(&mut self) {
        match self.phase {
            Phase::Intro => self.enter(Phase::Countdown),
            Phase::Replay => self.end_replay(),
            _ => {}
        }
    }

    fn end_replay(&mut self) {
        self.kickoff();
        self.enter(Phase::Countdown);
    }

    fn finish(&mut self, audio: &Audio) {
        self.world.live = false;
        self.enter(Phase::Final);
        audio.play(Cue::Whistle, 0.9, 1.0);
        let words = if self.score[0] == self.score[1] {
            "DRAW"
        } else if self.overtime {
            "GOLDEN GOAL"
        } else {
            "FULL TIME"
        };
        self.notes.push(Note::Banner(
            words.into(),
            format!(
                "{} {} - {} {}",
                self.names[0], self.score[0], self.score[1], self.names[1]
            ),
            0xFFFFFF,
        ));
    }

    fn advance(&mut self, dt: f32, pace: f32, audio: &Audio) {
        self.carry += dt * pace;
        let mut steps = 0;
        while self.carry >= STEP && steps < 4 {
            self.carry -= STEP;
            steps += 1;
            self.think -= STEP;
            if self.think <= 0.0 {
                self.think = 0.25;
                ai::assign(&self.world, &mut self.bots, self.player);
            }
            for index in 0..self.world.cars.len() {
                let controls = match &mut self.bots[index] {
                    Some(bot) => bot.drive(&self.world, index, STEP),
                    None => self.input,
                };
                self.world.cars[index].controls = controls;
            }
            self.world.step(STEP);
            self.last = std::mem::replace(&mut self.now, Snapshot::of(&self.world));
            self.ticks += 1;
            if self.ticks.is_multiple_of(2) {
                if self.tape.len() >= TAPE_LEN {
                    self.tape.pop_front();
                }
                self.tape.push_back(self.now.clone());
            }
            self.react(audio);
        }
        if steps == 4 {
            self.carry = 0.0;
        }
    }

    fn name_of(&self, index: usize) -> &str {
        &self.looks[index].name
    }

    /// Shows and sounds what the last step did.
    fn react(&mut self, audio: &Audio) {
        let events = std::mem::take(&mut self.world.events);
        let ear = self.scene.camera.pos;
        let me = self.player;
        for event in events {
            match event {
                Event::Touch(index, at, power) => {
                    self.scene.fx(FxKind::Hit, at, 70.0 + 90.0 * power, None);
                    let near = Audio::near((at - ear).len());
                    audio.play(Cue::Kick, near * (0.35 + 0.65 * power), 0.9 + 0.3 * power);
                    if Some(index) == me {
                        self.shake = self.shake.max(power * 0.5);
                    }
                }
                Event::Bounce(at, power) => {
                    if power > 0.12 {
                        let near = Audio::near((at - ear).len());
                        audio.play(Cue::Bounce, near * power, 1.0);
                    }
                }
                Event::Thud(at, power) => {
                    let near = Audio::near((at - ear).len());
                    audio.play(Cue::Thud, near * (0.3 + 0.7 * power), 1.0);
                    self.scene
                        .fx(FxKind::Dust, at + v3(0.0, 0.0, 20.0), 90.0, None);
                }
                Event::Pickup(index, big, at) => {
                    let size = if big { 150.0 } else { 90.0 };
                    self.scene
                        .fx(FxKind::Pickup, at + v3(0.0, 0.0, 20.0), size, None);
                    if Some(index) == me {
                        let cue = if big { Cue::Charge } else { Cue::Pickup };
                        audio.play(cue, 0.6, 1.0);
                    }
                }
                Event::Wreck(victim, by, at) => {
                    self.scene
                        .fx(FxKind::Wreck, at + v3(0.0, 0.0, 30.0), 330.0, None);
                    audio.play(Cue::Wreck, Audio::near((at - ear).len()), 1.0);
                    if Some(victim) == me {
                        self.shake = 1.0;
                        let by = self.name_of(by).to_string();
                        self.notes.push(Note::Info(format!("WRECKED BY {by}")));
                    }
                }
                Event::Jump(index) => {
                    if Some(index) == me {
                        audio.play(Cue::Jump, 0.45, 1.0);
                    }
                }
                Event::Dodge(index) => {
                    if Some(index) == me {
                        audio.play(Cue::Dodge, 0.5, 1.0);
                    }
                }
                Event::Land(index) => {
                    let at = self.world.cars[index].pos;
                    self.scene
                        .fx(FxKind::Dust, at + v3(0.0, 0.0, 10.0), 80.0, None);
                    if Some(index) == me {
                        audio.play(Cue::Land, 0.4, 1.0);
                    }
                }
                Event::Feat(index, feat) => {
                    if Some(index) == me {
                        self.notes.push(Note::Feat(feat));
                        if feat != Feat::Goal {
                            audio.play(Cue::Feat, 0.5, 1.0);
                        }
                    }
                }
                Event::Goal(team, at, scorer, helper) => {
                    self.score[team as usize] += 1;
                    self.goal_at = at;
                    let color = self.colors[team as usize];
                    let burst = v3(at.x.clamp(-HALF_LEN, HALF_LEN), at.y, at.z.max(50.0));
                    self.scene.fx(FxKind::Boom, burst, 620.0, Some(color));
                    self.scene.cheer = 1.0;
                    self.shake = 1.0;
                    audio.play(Cue::Horn, 0.9, 1.0);
                    audio.play(Cue::Crowd, 0.8, 1.0);
                    let own = self
                        .world
                        .last_toucher()
                        .is_some_and(|index| self.world.cars[index].team != team);
                    let who = match scorer {
                        Some(index) if Some(index) == me => "YOU SCORE".to_string(),
                        Some(index) => format!("{} SCORES", self.name_of(index)),
                        None if own => "OWN GOAL".to_string(),
                        None => format!("A GOAL FOR {}", self.names[team as usize]),
                    };
                    let who = match helper {
                        Some(index) => format!("{who}  -  ASSIST {}", self.name_of(index)),
                        None => who,
                    };
                    self.notes.push(Note::Banner("GOAL!".into(), who, color));
                    self.enter(Phase::Goal);
                }
            }
        }

        // Tyres that slide throw dust; the player's boost is heard.
        self.dust -= STEP;
        if self.dust <= 0.0 {
            self.dust = 0.07;
            for index in 0..self.world.cars.len() {
                let car = self.world.cars[index];
                if car.alive() && car.on_ground && car.slide > 0.55 && car.vel.len2() > 220.0 {
                    let at = car.pos - car.forward() * 40.0 + v3(0.0, 0.0, 12.0);
                    self.scene.fx(FxKind::Dust, at, 70.0, None);
                }
            }
        }
        self.whoosh -= STEP;
        if let Some(car) = me.map(|index| self.world.cars[index]) {
            if car.boosting && car.alive() && self.whoosh <= 0.0 {
                self.whoosh = 0.26;
                audio.play(Cue::Boost, 0.3, 0.9 + 0.2 * (car.vel.len2() / 1040.0));
            }
        }
    }

    fn after_goal(&mut self, audio: &Audio) {
        if self.overtime {
            self.finish(audio);
            return;
        }
        match self.setup.kind {
            Kind::Attract => {
                self.kickoff();
                self.enter(Phase::Play);
            }
            Kind::Free => {
                self.kickoff();
                self.enter(Phase::Countdown);
            }
            _ => {
                let back = (5.0 * TAPE_RATE) as usize;
                self.replay_at = self.tape.len().saturating_sub(back) as f32;
                self.enter(Phase::Replay);
            }
        }
    }

    pub fn update(&mut self, dt: f32, audio: &Audio) {
        self.time += dt;
        self.since += dt;
        let kind = self.setup.kind;
        match self.phase {
            Phase::Intro => {
                if self.since > 3.0 {
                    self.enter(Phase::Countdown);
                }
            }
            Phase::Countdown => {
                let left = 3 - self.since as i32;
                if left != self.counted && left > 0 {
                    self.counted = left;
                    self.notes.push(Note::Count(left as u8));
                    audio.play(Cue::Beep, 0.6, 1.0);
                }
                if self.since >= 3.0 {
                    self.notes.push(Note::Count(0));
                    audio.play(Cue::Go, 0.7, 1.0);
                    self.enter(Phase::Play);
                }
            }
            Phase::Play => {
                self.advance(dt, 1.0, audio);
                if self.phase == Phase::Play && !matches!(kind, Kind::Attract | Kind::Free) {
                    if self.overtime {
                        self.clock += dt;
                    } else {
                        let before = self.clock;
                        self.clock = (self.clock - dt).max(0.0);
                        if before > 10.0 && self.clock <= 10.0 {
                            self.notes.push(Note::Info("10 SECONDS".into()));
                        }
                        if self.clock < 10.0 && before.ceil() != self.clock.ceil() {
                            audio.play(Cue::Tick, 0.5, 1.0);
                        }
                        if self.clock <= 0.0 {
                            if self.score[0] == self.score[1] {
                                self.overtime = true;
                                audio.play(Cue::Whistle, 0.8, 1.0);
                                self.notes.push(Note::Banner(
                                    "OVERTIME".into(),
                                    "NEXT GOAL WINS".into(),
                                    0xF5C400,
                                ));
                                self.kickoff();
                                self.enter(Phase::Countdown);
                            } else {
                                self.finish(audio);
                            }
                        }
                    }
                }
            }
            Phase::Goal => {
                self.advance(dt, 0.4, audio);
                if self.since > 2.6 {
                    self.after_goal(audio);
                }
            }
            Phase::Replay => {
                self.replay_at += dt * TAPE_RATE * 0.85;
                if self.replay_at >= self.tape.len().saturating_sub(1) as f32 {
                    self.end_replay();
                }
            }
            Phase::Final => {
                self.advance(dt, 0.3, audio);
                if self.since > 3.4 {
                    self.enter(Phase::Done);
                }
            }
            Phase::Done => {}
        }

        self.view = if self.phase == Phase::Replay && self.tape.len() > 1 {
            let at = self.replay_at.clamp(0.0, (self.tape.len() - 2) as f32);
            let index = at as usize;
            self.tape[index].blend(&self.tape[index + 1], at.fract())
        } else {
            self.last
                .blend(&self.now, (self.carry / STEP).clamp(0.0, 1.0))
        };

        let calm = match self.phase {
            Phase::Play
                if self.world.threatens(0).is_some() || self.world.threatens(1).is_some() =>
            {
                0.5
            }
            Phase::Final | Phase::Done => 0.6,
            _ => 0.12,
        };
        self.scene.cheer = approach(self.scene.cheer, calm, 0.4 * dt);
        self.aim(dt);
        self.scene.draw(&self.view, &self.world.pads, dt);
    }

    fn look(&mut self, from: V3, at: V3) {
        let camera = &mut self.scene.camera;
        camera.pos = from;
        let d = at - from;
        camera.yaw = d.y.atan2(d.x);
        camera.pitch = (-d.z).atan2(d.len2().max(1.0));
    }

    fn aim(&mut self, dt: f32) {
        let ball = self.view.ball.pos;
        let ease = 1.0 - (-4.0 * dt).exp();
        let mut zoom = 1.0;
        match (self.setup.kind, self.phase) {
            (Kind::Showcase, _) => {
                let car = self.view.cars[0].pos;
                let turn = self.time * 0.45;
                let (sin, cos) = turn.sin_cos();
                // The menu is on the right, or under it all, and so the car is not in the middle.
                let aside = if self.port.width > self.port.height {
                    v3(sin * 68.0, -cos * 68.0, 24.0)
                } else {
                    v3(0.0, 0.0, -26.0)
                };
                self.look(car + v3(cos * 225.0, sin * 225.0, 84.0), car + aside);
                zoom = 1.12;
            }
            (Kind::Attract, _) => {
                let turn = self.time * 0.09;
                let from = v3(turn.cos() * 840.0, turn.sin() * 500.0, 290.0);
                self.eye = self
                    .eye
                    .lerp(ball.flat() * 0.5 + v3(0.0, 0.0, 30.0), ease * 0.6);
                self.look(from, self.eye);
            }
            (_, Phase::Intro) => {
                let part = (self.since / 3.0).min(1.0);
                let turn = -PI * 0.5 + part * 1.7;
                let from = v3(turn.cos() * 780.0, turn.sin() * 450.0, 350.0 - 160.0 * part);
                self.look(from, v3(0.0, 0.0, 30.0));
                if let Some(me) = self.player {
                    let car = self.view.cars[me];
                    self.cam_yaw = (ball - car.pos).y.atan2((ball - car.pos).x);
                }
            }
            (_, Phase::Replay) => {
                let side = if self.goal_at.x > 0.0 { 1.0 } else { -1.0 };
                let across = if self.goal_at.y > 0.0 { -1.0 } else { 1.0 };
                let from = v3(
                    side * (HALF_LEN - 340.0),
                    across * (HALF_WID - 160.0),
                    205.0,
                );
                self.eye = self.eye.lerp(ball, ease * 1.6);
                self.look(from, self.eye);
                zoom = 1.25;
            }
            (_, Phase::Final | Phase::Done) => {
                let turn = self.time * 0.22;
                let from = v3(turn.cos() * 560.0, turn.sin() * 400.0, 250.0);
                self.eye = self.eye.lerp(v3(0.0, 0.0, 40.0), ease);
                self.look(from, self.eye);
            }
            _ => {
                let me = self.player.unwrap_or(0);
                let car = self.view.cars[me];
                self.eye = ball;
                if car.shown {
                    let to_ball = (ball - car.pos).flat();
                    let far = to_ball.len2();
                    let want = if self.ball_cam && far > 40.0 {
                        to_ball.y.atan2(to_ball.x)
                    } else if self.ball_cam {
                        self.cam_yaw
                    } else {
                        car.heading
                    };
                    let rate = if self.ball_cam { 7.0 } else { 4.5 };
                    self.cam_yaw += turn_to(self.cam_yaw, want) * (1.0 - (-rate * dt).exp());
                    // This may be behind a wall, which is not drawn then.
                    let from = car.pos - heading(self.cam_yaw) * 330.0
                        + v3(0.0, 0.0, 150.0 + car.pos.z * 0.45);
                    let pitch = if self.ball_cam {
                        0.2 - ((ball.z - 60.0) / (far + 320.0)).clamp(-0.1, 0.55) * 0.8
                    } else {
                        0.17
                    };
                    let camera = &mut self.scene.camera;
                    camera.pos = from;
                    camera.yaw = self.cam_yaw;
                    camera.pitch += (pitch - camera.pitch) * (1.0 - (-6.0 * dt).exp());
                    let fast = self.world.cars[me].vel.len2() / 1040.0;
                    zoom = 1.0 - 0.09 * ((fast - 0.62) / 0.38).clamp(0.0, 1.0);
                } else {
                    // Wrecked: watch the ball from where the car was.
                    let from = self.scene.camera.pos;
                    self.look(from, ball);
                }
            }
        }
        self.zoom += (zoom - self.zoom) * (1.0 - (-5.0 * dt).exp());
        self.shake = (self.shake - 2.6 * dt).max(0.0);
        let port = self.port;
        let (cx, cy) = center(&port);
        let jolt = self.shake * self.shake * 9.0;
        let camera = &mut self.scene.camera;
        camera.center = (
            cx + (self.time * 61.0).sin() * jolt,
            cy - port.height * 0.04 + (self.time * 53.0).cos() * jolt,
        );
        camera.focal = (port.height * 0.95).min(port.width * 0.8) * self.zoom;
        camera.frame(port.x, port.y, port.width, port.height);
    }
}
