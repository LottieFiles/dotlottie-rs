//! Kickshift: car football in an arena, three a side at most.
//!
//! Drive, boost, jump and flip a car into a ball until it is in the other
//! goal. A quick match, a four round cup, free play and a garage; three
//! arenas that drive differently; bots that play as team mates and rivals.
//!
//! The arena is drawn in perspective by the script, shape by shape; the
//! ball, the effects, the skylines and the menus' drawings are animations
//! packed in the file.

mod ai;
mod data;
mod draw;
mod hud;
mod models;
mod play;
mod sfx;
mod ui;
mod v3;
mod world;

use dotlottie_script::prelude::*;

use data::{ARENAS, CUP, LENGTHS, LEVELS, PAINTS, RIVALS};
use hud::{within, Hud};
use play::{Kind, Match, Phase, Setup};
use sfx::{Audio, Cue};
use ui::{Ui, ACCENT, BLUE, INK, PLATE, SOFT};
use world::Controls;

const GREY: u32 = 0x33445A;
const GOLD: u32 = 0xF5C400;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Title,
    Main,
    Quick,
    Cup,
    Garage,
    Playing,
    Paused,
    Results,
    Champion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Start,
    Quick,
    Cup,
    Free,
    Garage,
    Back,
    Arena(i32),
    Size(i32),
    Length(i32),
    Level(i32),
    Model(i32),
    Paint(i32),
    Go,
    PlayRound,
    Resume,
    Camera,
    Sound,
    Again,
    Menu,
}

#[derive(Clone, Copy, Debug)]
enum Finger {
    Stick { from: (f32, f32), at: (f32, f32) },
    Boost,
    Jump,
    Drift,
}

#[derive(Clone, Copy, Debug, Default)]
struct Keys {
    up: bool,
    down: bool,
    left: bool,
    right: bool,
    boost: bool,
    jump: bool,
    drift: bool,
}

struct Game {
    world_layer: Group,
    hud_layer: Group,
    models: &'static [models::Model],
    game: Option<Match>,
    hud: Option<Hud>,
    ui: Ui<Act>,
    audio: Audio,
    screen: Screen,
    port: Rect,
    time: f32,
    blink: Option<ui::Words>,
    keys: Keys,
    fingers: Vec<(u32, Finger)>,
    // What the player chose.
    model: usize,
    paint: usize,
    arena: usize,
    size: usize,
    length: usize,
    level: usize,
    /// Rounds of the cup won.
    cup: usize,
    spin: usize,
    last: Option<Setup>,
    ball_cam: bool,
    /// What the application last said of its speed.
    perf: String,
}

fn step(value: usize, by: i32, count: usize) -> usize {
    (value as i32 + by).rem_euclid(count as i32) as usize
}

impl Game {
    fn start(&mut self, setup: Setup) {
        if let Some(old) = self.game.take() {
            old.destroy();
        }
        if let Some(hud) = self.hud.take() {
            hud.destroy();
        }
        let mut game = Match::new(setup, self.models, self.world_layer, self.port);
        game.ball_cam = self.ball_cam;
        if game.player.is_some() {
            self.hud = Some(Hud::new(self.hud_layer, &game, self.port));
        }
        self.game = Some(game);
        self.fingers.clear();
        self.keys = Keys::default();
    }

    /// A match between bots, to play behind the menus.
    fn attract(&mut self) {
        self.spin += 1;
        let rival = (self.spin * 2 + 1) % RIVALS.len();
        self.start(Setup {
            kind: Kind::Attract,
            arena: self.spin % ARENAS.len(),
            size: 2,
            length: 0.0,
            skill: 0.8,
            rival,
            model: 0,
            paint: RIVALS[(rival + 3) % RIVALS.len()].color,
        });
    }

    fn setup(&self, kind: Kind) -> Setup {
        let paint = PAINTS[self.paint].1;
        match kind {
            Kind::Cup(round) => {
                let (rival, arena, size, _) = CUP[round.min(CUP.len() - 1)];
                Setup {
                    kind,
                    arena,
                    size,
                    length: 150.0,
                    skill: RIVALS[rival].skill,
                    rival,
                    model: self.model,
                    paint,
                }
            }
            _ => Setup {
                kind,
                arena: if kind == Kind::Showcase { 0 } else { self.arena },
                size: self.size + 1,
                length: LENGTHS[self.length].1,
                skill: LEVELS[self.level].1,
                rival: self.level * 2 + (self.spin & 1),
                model: self.model,
                paint,
            },
        }
    }

    fn play(&mut self, kind: Kind) {
        let setup = self.setup(kind);
        self.last = Some(setup);
        self.start(setup);
        self.screen = Screen::Playing;
        self.ui.reset();
        self.blink = None;
    }

    fn show(&mut self, screen: Screen) {
        self.screen = screen;
        if let Some(hud) = &self.hud {
            hud.show(!matches!(screen, Screen::Results | Screen::Champion));
        }
        self.ui.focus = 0;
        self.build();
    }

    fn pause(&mut self) {
        if self.screen == Screen::Playing {
            self.fingers.clear();
            self.keys = Keys::default();
            self.show(Screen::Paused);
        }
    }

    fn act(&mut self, act: Act) {
        let cue = match act {
            Act::Arena(_) | Act::Size(_) | Act::Length(_) | Act::Level(_) | Act::Model(_) | Act::Paint(_) => {
                Cue::Tick
            }
            _ => Cue::Select,
        };
        self.audio.play(cue, 0.5, 1.0);
        match act {
            Act::Start => self.show(Screen::Main),
            Act::Quick => self.show(Screen::Quick),
            Act::Cup => self.show(Screen::Cup),
            Act::Free => self.play(Kind::Free),
            Act::Garage => {
                let setup = self.setup(Kind::Showcase);
                self.start(setup);
                self.show(Screen::Garage);
            }
            Act::Back => {
                if self.screen == Screen::Garage {
                    self.attract();
                }
                self.show(Screen::Main);
            }
            Act::Arena(by) => {
                self.arena = step(self.arena, by, ARENAS.len());
                self.build();
            }
            Act::Size(by) => {
                self.size = step(self.size, by, 3);
                self.build();
            }
            Act::Length(by) => {
                self.length = step(self.length, by, LENGTHS.len());
                self.build();
            }
            Act::Level(by) => {
                self.level = step(self.level, by, LEVELS.len());
                self.build();
            }
            Act::Model(by) => {
                self.model = step(self.model, by, self.models.len());
                let setup = self.setup(Kind::Showcase);
                self.start(setup);
                self.build();
            }
            Act::Paint(by) => {
                self.paint = step(self.paint, by, PAINTS.len());
                let setup = self.setup(Kind::Showcase);
                self.start(setup);
                self.build();
            }
            Act::Go => self.play(Kind::Quick),
            Act::PlayRound => self.play(Kind::Cup(self.cup.min(CUP.len() - 1))),
            Act::Resume => {
                self.screen = Screen::Playing;
                self.ui.reset();
            }
            Act::Camera => {
                self.ball_cam = !self.ball_cam;
                if let Some(game) = &mut self.game {
                    game.ball_cam = self.ball_cam;
                }
                self.build();
            }
            Act::Sound => {
                self.audio.on = !self.audio.on;
                self.build();
            }
            Act::Again => match self.last {
                Some(setup) => match setup.kind {
                    Kind::Cup(_) => self.play(Kind::Cup(self.cup.min(CUP.len() - 1))),
                    kind => self.play(kind),
                },
                None => self.show(Screen::Main),
            },
            Act::Menu => {
                self.attract();
                self.show(Screen::Main);
            }
        }
    }

    /// Builds the screen that is showing.
    fn build(&mut self) {
        self.ui.reset();
        self.blink = None;
        let port = self.port;
        let (cx, cy) = port.center();
        let (top, bottom) = (port.y, port.y + port.height);
        let white = Color::WHITE;
        let soft = Color::hex(SOFT);
        match self.screen {
            Screen::Playing => {}
            Screen::Title => {
                self.ui.dim(port, INK, 0.3);
                if let Some(logo) = self.ui.art("logo", cx - 340.0, cy - 250.0, 680.0) {
                    logo.looping(true).play();
                }
                self.ui
                    .text("CAR FOOTBALL IN ONE .LOTTIE", cx, cy + 10.0, 22.0, white, 0.5);
                self.blink = Some(self.ui.title("TAP TO KICK OFF", cx, cy + 150.0, 40.0));
                self.ui.text(
                    "ARROWS OR WASD DRIVE    SHIFT BOOST    SPACE JUMP    Z DRIFT    C CAMERA",
                    cx,
                    bottom - 34.0,
                    15.0,
                    soft,
                    0.5,
                );
                self.ui.anywhere(port, Act::Start);
            }
            Screen::Main => {
                self.ui.dim(port, INK, 0.45);
                if let Some(logo) = self.ui.art("logo", cx - 240.0, top + 26.0, 480.0) {
                    logo.looping(true).play();
                }
                let rows = [
                    ("QUICK MATCH", Act::Quick, ACCENT),
                    ("KICKSHIFT CUP", Act::Cup, BLUE),
                    ("FREE PLAY", Act::Free, GREY),
                    ("GARAGE", Act::Garage, GREY),
                ];
                for (index, (label, act, color)) in rows.into_iter().enumerate() {
                    let y = cy - 62.0 + index as f32 * 86.0;
                    self.ui.button(label, cx, y, 400.0, 68.0, act, color);
                }
                let cup = if self.cup == 0 {
                    "Four rounds to the cup. Each rival is better than the last.".to_string()
                } else {
                    format!("Cup: {} of {} rounds won.", self.cup, CUP.len())
                };
                self.ui.text(&cup, cx, bottom - 34.0, 16.0, soft, 0.5);
            }
            Screen::Quick => {
                self.ui.dim(port, INK, 0.55);
                self.ui.title("QUICK MATCH", cx, top + 70.0, 52.0);
                let arena = &ARENAS[self.arena];
                self.ui
                    .button("KICK OFF", cx + 250.0, cy + 250.0, 320.0, 70.0, Act::Go, ACCENT);
                let teams = ["1 v 1", "2 v 2", "3 v 3"][self.size];
                let rows: [(&str, &str, Act, Act); 4] = [
                    ("ARENA", arena.name, Act::Arena(-1), Act::Arena(1)),
                    ("TEAMS", teams, Act::Size(-1), Act::Size(1)),
                    ("LENGTH", LENGTHS[self.length].0, Act::Length(-1), Act::Length(1)),
                    ("RIVALS", LEVELS[self.level].0, Act::Level(-1), Act::Level(1)),
                ];
                for (index, (label, value, prev, next)) in rows.into_iter().enumerate() {
                    let y = cy - 150.0 + index as f32 * 78.0;
                    self.ui
                        .stepper(label, value, cx - 250.0, y, 520.0, 64.0, prev, next);
                }
                self.ui
                    .button("BACK", cx - 250.0, cy + 250.0, 220.0, 64.0, Act::Back, GREY);
                self.ui.panel(
                    cx + 60.0,
                    cy - 182.0,
                    400.0,
                    344.0,
                    18.0,
                    Color::hex(PLATE).alpha(0.92),
                );
                if let Some(map) = self.ui.art(arena.map, cx + 80.0, cy - 166.0, 360.0) {
                    map.pause()
                        .slot_color("home", Color::hex(PAINTS[self.paint].1))
                        .slot_color("away", Color::hex(RIVALS[self.level * 2].color));
                }
                self.ui
                    .text(arena.name, cx + 260.0, cy + 70.0, 26.0, white, 0.5);
                self.ui
                    .text(arena.about, cx + 260.0, cy + 102.0, 15.0, soft, 0.5);
                let facts = format!(
                    "GRIP {}%     BOUNCE {}%",
                    (arena.grip * 100.0).round() as i32,
                    (arena.bounce * 100.0).round() as i32
                );
                self.ui
                    .text(&facts, cx + 260.0, cy + 132.0, 15.0, Color::hex(ACCENT), 0.5);
            }
            Screen::Cup => {
                self.ui.dim(port, INK, 0.55);
                self.ui.title("KICKSHIFT CUP", cx, top + 70.0, 52.0);
                let done = self.cup >= CUP.len();
                if !done {
                    self.ui
                        .button("PLAY ROUND", cx + 200.0, cy + 262.0, 320.0, 70.0, Act::PlayRound, ACCENT);
                }
                self.ui
                    .button("BACK", cx - 200.0, cy + 262.0, 220.0, 64.0, Act::Back, GREY);
                for (round, &(rival, arena, size, title)) in CUP.iter().enumerate() {
                    let y = cy - 178.0 + round as f32 * 88.0;
                    let next = round == self.cup;
                    if next {
                        self.ui
                            .panel(cx - 404.0, y - 4.0, 808.0, 80.0, 18.0, Color::hex(ACCENT));
                    }
                    self.ui
                        .panel(cx - 400.0, y, 800.0, 72.0, 15.0, Color::hex(PLATE).alpha(0.96));
                    self.ui.panel(
                        cx - 400.0,
                        y,
                        14.0,
                        72.0,
                        6.0,
                        Color::hex(RIVALS[rival].color),
                    );
                    self.ui.text(title, cx - 370.0, y + 24.0, 15.0, soft, 0.0);
                    self.ui
                        .text(RIVALS[rival].name, cx - 370.0, y + 48.0, 24.0, white, 0.0);
                    let place = format!("{}   {} v {}", ARENAS[arena].name, size, size);
                    self.ui.text(&place, cx + 40.0, y + 36.0, 17.0, soft, 0.0);
                    let (state, color) = if round < self.cup {
                        ("WON", Color::hex(0x49C25B))
                    } else if next {
                        ("NEXT", Color::hex(ACCENT))
                    } else {
                        ("LOCKED", soft.alpha(0.6))
                    };
                    self.ui.text(state, cx + 376.0, y + 36.0, 20.0, color, 1.0);
                }
            }
            Screen::Garage => {
                self.ui.title("GARAGE", cx, top + 64.0, 52.0);
                self.ui.panel(
                    cx - 300.0,
                    bottom - 262.0,
                    600.0,
                    246.0,
                    20.0,
                    Color::hex(INK).alpha(0.72),
                );
                self.ui
                    .button("DONE", cx, bottom - 58.0, 240.0, 60.0, Act::Back, ACCENT);
                self.ui.stepper(
                    "CAR",
                    self.models[self.model].name,
                    cx,
                    bottom - 212.0,
                    540.0,
                    62.0,
                    Act::Model(-1),
                    Act::Model(1),
                );
                self.ui.stepper(
                    "PAINT",
                    PAINTS[self.paint].0,
                    cx,
                    bottom - 138.0,
                    540.0,
                    62.0,
                    Act::Paint(-1),
                    Act::Paint(1),
                );
                for (index, &(_, color)) in PAINTS.iter().enumerate() {
                    let x = cx - 300.0 + 36.0 + index as f32 * 75.5;
                    let chosen = index == self.paint;
                    let (w, h) = if chosen { (62.0, 16.0) } else { (50.0, 10.0) };
                    self.ui
                        .panel(x - w * 0.5, bottom - 288.0 - h * 0.5, w, h, h * 0.5, Color::hex(color));
                }
            }
            Screen::Paused => {
                self.ui.dim(port, INK, 0.62);
                self.ui.title("PAUSED", cx, cy - 250.0, 56.0);
                let camera = if self.ball_cam {
                    "CAMERA: BALL"
                } else {
                    "CAMERA: CAR"
                };
                let sound = if self.audio.on {
                    "SOUND: ON"
                } else {
                    "SOUND: OFF"
                };
                let rows = [
                    ("RESUME", Act::Resume, ACCENT),
                    (camera, Act::Camera, GREY),
                    (sound, Act::Sound, GREY),
                    ("RESTART", Act::Again, GREY),
                    ("QUIT", Act::Menu, GREY),
                ];
                for (index, (label, act, color)) in rows.into_iter().enumerate() {
                    let y = cy - 150.0 + index as f32 * 80.0;
                    self.ui.button(label, cx, y, 380.0, 64.0, act, color);
                }
                let perf = self.perf.clone();
                self.ui.text(&perf, cx, bottom - 26.0, 14.0, soft, 0.5);
            }
            Screen::Results => self.build_results(),
            Screen::Champion => {
                self.ui.dim(port, INK, 0.6);
                if let Some(confetti) = self.ui.art("confetti", port.x, port.y, port.width) {
                    confetti.looping(true).play();
                }
                if let Some(trophy) = self.ui.art("trophy", cx - 150.0, cy - 300.0, 300.0) {
                    trophy.looping(true).play();
                }
                self.ui
                    .title("CUP CHAMPIONS", cx, cy + 80.0, 64.0)
                    .color(Color::hex(GOLD));
                let last = RIVALS[CUP[CUP.len() - 1].0].name;
                self.ui.text(
                    &format!("{last} had no answer. The cup is yours."),
                    cx,
                    cy + 140.0,
                    20.0,
                    white,
                    0.5,
                );
                self.ui
                    .button("MENU", cx, cy + 230.0, 300.0, 66.0, Act::Menu, ACCENT);
            }
        }
        self.ui.done();
    }

    fn build_results(&mut self) {
        let port = self.port;
        let (cx, cy) = port.center();
        let Some(game) = &self.game else {
            return;
        };
        let won = game.score[0] > game.score[1];
        let kind = game.setup.kind;
        let score = format!(
            "{}  {} - {}  {}",
            game.names[0], game.score[0], game.score[1], game.names[1]
        );
        let mut rows: Vec<(String, u32, world::Stats)> = game
            .world
            .cars
            .iter()
            .zip(&game.looks)
            .map(|(car, look)| (look.name.clone(), look.paint, car.stats))
            .collect();
        let best = rows.iter().map(|row| row.2.points).max().unwrap_or(0);
        let count = rows.len();
        rows.truncate(6);

        self.ui.dim(port, INK, 0.6);
        let (words, color) = if won {
            ("VICTORY", GOLD)
        } else {
            ("DEFEAT", 0xFF5A5F)
        };
        self.ui
            .title(words, cx, port.y + 64.0, 60.0)
            .color(Color::hex(color));
        self.ui
            .text(&score, cx, port.y + 122.0, 30.0, Color::WHITE, 0.5);

        let again = match (kind, won) {
            (Kind::Cup(_), true) => "NEXT ROUND",
            (Kind::Cup(_), false) => "TRY AGAIN",
            _ => "REMATCH",
        };
        let y = port.y + port.height - 62.0;
        self.ui
            .button(again, cx + 180.0, y, 300.0, 66.0, Act::Again, ACCENT);
        self.ui
            .button("MENU", cx - 180.0, y, 240.0, 62.0, Act::Menu, GREY);

        let top = cy - 190.0 + (6 - count) as f32 * 18.0;
        let height = 54.0 + count as f32 * 44.0;
        self.ui.panel(
            cx - 400.0,
            top,
            800.0,
            height,
            18.0,
            Color::hex(PLATE).alpha(0.95),
        );
        let columns = [
            ("GOALS", 40.0),
            ("ASSISTS", 130.0),
            ("SAVES", 220.0),
            ("SHOTS", 300.0),
            ("POINTS", 372.0),
        ];
        let soft = Color::hex(SOFT);
        self.ui
            .text("DRIVER", cx - 350.0, top + 28.0, 14.0, soft, 0.0);
        for (name, x) in columns {
            self.ui.text(name, cx + x, top + 28.0, 14.0, soft, 1.0);
        }
        for (index, (name, paint, stats)) in rows.into_iter().enumerate() {
            let y = top + 74.0 + index as f32 * 44.0;
            self.ui
                .panel(cx - 380.0, y - 13.0, 16.0, 26.0, 5.0, Color::hex(paint));
            let mvp = stats.points == best && best > 0;
            let label = if mvp { format!("{name}   MVP") } else { name };
            let ink = if mvp { Color::hex(GOLD) } else { Color::WHITE };
            self.ui.text(&label, cx - 350.0, y, 22.0, ink, 0.0);
            let numbers = [
                stats.goals,
                stats.assists,
                stats.saves,
                stats.shots,
                stats.points,
            ];
            for (value, (_, x)) in numbers.into_iter().zip(columns) {
                self.ui
                    .text(&value.to_string(), cx + x, y, 22.0, Color::WHITE, 1.0);
            }
        }
    }

    fn controls(&self) -> Controls {
        let k = self.keys;
        let axis = |plus: bool, minus: bool| f32::from(u8::from(plus)) - f32::from(u8::from(minus));
        let mut c = Controls {
            throttle: axis(k.up, k.down),
            steer: axis(k.right, k.left),
            boost: k.boost,
            jump: k.jump,
            drift: k.drift,
        };
        for &(_, finger) in &self.fingers {
            match finger {
                Finger::Stick { from, at } => {
                    let (dx, dy) = Self::push(from, at);
                    c.steer = if dx.abs() < 0.1 {
                        0.0
                    } else {
                        dx.signum() * (dx.abs() - 0.1) / 0.9
                    };
                    c.throttle = if dy > 0.55 { -1.0 } else { 1.0 };
                }
                Finger::Boost => c.boost = true,
                Finger::Jump => c.jump = true,
                Finger::Drift => c.drift = true,
            }
        }
        c
    }

    fn push(from: (f32, f32), at: (f32, f32)) -> (f32, f32) {
        let (dx, dy) = ((at.0 - from.0) / 62.0, (at.1 - from.1) / 62.0);
        let len = dx.hypot(dy).max(1.0);
        (dx / len, dy / len)
    }

    fn touch(&mut self, pointer: Pointer) {
        let (x, y) = (pointer.x, pointer.y);
        match pointer.kind {
            PointerKind::Down => {
                let Some(game) = &mut self.game else {
                    return;
                };
                let zones = self.hud.as_ref().map(|hud| hud.zones).unwrap_or_default();
                if within(zones.pause, x, y, 1.35) {
                    if game.phase != Phase::Done {
                        self.pause();
                    }
                    return;
                }
                if !game.driving() {
                    game.hurry();
                    return;
                }
                let finger = if within(zones.camera, x, y, 1.3) {
                    self.ball_cam = !self.ball_cam;
                    game.ball_cam = self.ball_cam;
                    return;
                } else if within(zones.boost, x, y, 1.25) {
                    Finger::Boost
                } else if within(zones.jump, x, y, 1.25) {
                    Finger::Jump
                } else if within(zones.drift, x, y, 1.3) {
                    Finger::Drift
                } else if x < self.port.x + self.port.width * 0.5
                    && !self
                        .fingers
                        .iter()
                        .any(|(_, finger)| matches!(finger, Finger::Stick { .. }))
                {
                    Finger::Stick {
                        from: (x, y),
                        at: (x, y),
                    }
                } else {
                    return;
                };
                self.fingers.retain(|&(id, _)| id != pointer.id);
                self.fingers.push((pointer.id, finger));
            }
            PointerKind::Move => {
                for (id, finger) in &mut self.fingers {
                    if *id == pointer.id {
                        if let Finger::Stick { at, .. } = finger {
                            *at = (x, y);
                        }
                    }
                }
            }
            PointerKind::Up | PointerKind::Exit => {
                self.fingers.retain(|&(id, _)| id != pointer.id);
            }
            PointerKind::Enter => {}
        }
        self.show_touch();
    }

    fn show_touch(&mut self) {
        let Some(hud) = &mut self.hud else {
            return;
        };
        let stick = self.fingers.iter().find_map(|&(_, finger)| match finger {
            Finger::Stick { from, at } => Some((from, Self::push(from, at))),
            _ => None,
        });
        match stick {
            Some((from, push)) => hud.stick(Some(from), push),
            None => hud.stick(None, (0.0, 0.0)),
        }
    }
}

impl Script for Game {
    fn init() -> Self {
        let root = stage::root();
        let world_layer = Group::new().add_to(root);
        let hud_layer = Group::new().add_to(root);
        let ui_layer = Group::new().add_to(root);
        let models: &'static [models::Model] = Box::leak(models::all().into_boxed_slice());
        let mut game = Self {
            world_layer,
            hud_layer,
            models,
            game: None,
            hud: None,
            ui: Ui::new(ui_layer),
            audio: Audio::new(),
            screen: Screen::Title,
            port: stage::viewport(),
            time: 0.0,
            blink: None,
            keys: Keys::default(),
            fingers: Vec::new(),
            model: 0,
            paint: 0,
            arena: 0,
            size: 1,
            length: 0,
            level: 0,
            cup: 0,
            spin: 0,
            last: None,
            ball_cam: true,
            perf: String::new(),
        };
        game.attract();
        game.show(Screen::Title);
        game
    }

    fn update(&mut self, dt: f32) {
        let dt = dt.min(0.05);
        self.time += dt;
        if let Some(blink) = self.blink {
            blink.opacity(0.55 + 0.45 * (self.time * 3.2).sin());
        }
        if self.screen == Screen::Paused {
            return;
        }
        let controls = self.controls();
        let Some(game) = &mut self.game else {
            return;
        };
        game.input = if self.screen == Screen::Playing {
            controls
        } else {
            Controls::default()
        };
        game.update(dt, &self.audio);
        let notes = std::mem::take(&mut game.notes);
        if let Some(hud) = &mut self.hud {
            for note in notes {
                hud.note(note);
            }
            hud.held(controls.boost, controls.jump, controls.drift);
            hud.update(game, dt);
        }
        if self.screen == Screen::Playing && game.phase == Phase::Done {
            let won = game.score[0] > game.score[1];
            let kind = game.setup.kind;
            self.audio
                .play(if won { Cue::Win } else { Cue::Lose }, 0.8, 1.0);
            if let (Kind::Cup(round), true) = (kind, won) {
                self.cup = round + 1;
            }
            if won && self.cup >= CUP.len() && matches!(kind, Kind::Cup(_)) {
                self.cup = 0;
                self.show(Screen::Champion);
            } else {
                self.show(Screen::Results);
            }
        }
    }

    fn resize(&mut self, _width: f32, _height: f32) {
        self.port = stage::viewport();
        if let Some(game) = &mut self.game {
            game.resize(self.port);
        }
        if let Some(hud) = &mut self.hud {
            hud.layout(self.port);
        }
        self.build();
    }

    fn pointer(&mut self, pointer: Pointer) {
        if self.screen == Screen::Playing {
            self.touch(pointer);
        } else if pointer.kind == PointerKind::Down {
            if let Some(act) = self.ui.tap(pointer.x, pointer.y) {
                self.act(act);
            }
        }
    }

    fn key(&mut self, key: Key) {
        let name = key.name.to_ascii_lowercase();
        if self.screen == Screen::Playing {
            let keys = &mut self.keys;
            match name.as_str() {
                "arrowup" | "w" => keys.up = key.down,
                "arrowdown" | "s" => keys.down = key.down,
                "arrowleft" | "a" => keys.left = key.down,
                "arrowright" | "d" => keys.right = key.down,
                "shift" | "x" => keys.boost = key.down,
                " " => keys.jump = key.down,
                "control" | "z" => keys.drift = key.down,
                _ => {}
            }
            if !key.down {
                return;
            }
            match name.as_str() {
                "escape" | "p" => self.pause(),
                "c" => {
                    self.ball_cam = !self.ball_cam;
                    if let Some(game) = &mut self.game {
                        game.ball_cam = self.ball_cam;
                    }
                }
                "enter" | " " => {
                    if let Some(game) = &mut self.game {
                        game.hurry();
                    }
                }
                _ => {}
            }
            return;
        }
        if !key.down {
            return;
        }
        let act = match (self.screen, name.as_str()) {
            (Screen::Title, _) => Some(Act::Start),
            (Screen::Paused, "escape" | "p") => Some(Act::Resume),
            (Screen::Quick | Screen::Cup | Screen::Garage, "escape") => Some(Act::Back),
            (_, _) => self.ui.key(key.name),
        };
        if let Some(act) = act {
            self.act(act);
        }
    }

    fn message(&mut self, message: &str) {
        match message {
            "pause" => self.pause(),
            _ => {
                if let Some(perf) = message.strip_prefix("perf:") {
                    self.perf = perf.to_string();
                }
            }
        }
    }
}

script!(Game);
