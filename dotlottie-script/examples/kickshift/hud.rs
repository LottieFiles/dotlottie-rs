//! What lies over a match: the score, the clock, the boost gauge, the
//! radar, the words that come and go, and the touch controls.

use dotlottie_script::prelude::*;

use crate::play::{Kind, Match, Note, Phase};
use crate::ui::{Words, ACCENT, INK};
use crate::world::WRECK_TIME;

const GOLD: u32 = 0xFFC53D;
/// The radar's drawing of the pitch is this big, with the centre spot in
/// its middle and a unit of the arena to a unit of the drawing.
const MAP: (f32, f32) = (2600.0, 1520.0);
const RADAR_W: f32 = 196.0;

/// Where the touch controls are, for the game to test fingers against.
#[derive(Clone, Copy, Debug, Default)]
pub struct Zones {
    pub boost: (f32, f32, f32),
    pub jump: (f32, f32, f32),
    pub drift: (f32, f32, f32),
    pub pause: (f32, f32, f32),
    pub camera: (f32, f32, f32),
}

pub fn within(zone: (f32, f32, f32), x: f32, y: f32, slack: f32) -> bool {
    (x - zone.0).hypot(y - zone.1) < zone.2 * slack
}

struct Pop {
    text: Words,
    left: f32,
}

pub struct Hud {
    root: Group,
    port: Rect,
    board: Shape,
    chips: [Shape; 2],
    names: [Text; 2],
    scores: [Text; 2],
    clock: Text,
    shown_score: [u32; 2],
    shown_clock: i32,
    gauge_back: Shape,
    gauge: Shape,
    gauge_text: Text,
    gauge_label: Text,
    shown_boost: i32,
    jump: Shape,
    jump_label: Text,
    drift: Shape,
    drift_label: Text,
    pause: Shape,
    camera: Shape,
    camera_label: Text,
    stick_base: Shape,
    stick_knob: Shape,
    radar: Group,
    dots: [Shape; 2],
    ball_dot: Shape,
    me_dot: Shape,
    pops: Vec<Pop>,
    banner: Words,
    under: Words,
    strip: Shape,
    banner_life: f32,
    banner_span: f32,
    count: Words,
    count_life: f32,
    tag: Words,
    arrow: Shape,
    path: Path,
    pub zones: Zones,
    time: f32,
    free: bool,
}

fn disc(parent: Group, alpha: f32) -> Shape {
    Shape::new()
        .fill(Color::hex(INK).alpha(alpha))
        .stroke(2.5, Color::WHITE.alpha(0.55))
        .add_to(parent)
}

fn label(parent: Group, words: &str, size: f32) -> Text {
    Text::new(words)
        .size(size)
        .color(Color::WHITE)
        .centered()
        .add_to(parent)
}

fn ring(path: &mut Path, x: f32, y: f32, r: f32) {
    const SIDES: [(f32, f32); 8] = [
        (1.0, 0.0),
        (0.707, 0.707),
        (0.0, 1.0),
        (-0.707, 0.707),
        (-1.0, 0.0),
        (-0.707, -0.707),
        (0.0, -1.0),
        (0.707, -0.707),
    ];
    for (index, (cx, cy)) in SIDES.iter().enumerate() {
        if index == 0 {
            path.move_to(x + cx * r, y + cy * r);
        } else {
            path.line_to(x + cx * r, y + cy * r);
        }
    }
    path.close();
}

impl Hud {
    pub fn new(layer: Group, game: &Match, port: Rect) -> Self {
        let root = Group::new().add_to(layer);
        let colors = game.colors;
        let free = game.setup.kind == Kind::Free;
        let board = Shape::new()
            .fill(Color::hex(INK).alpha(0.8))
            .add_to(root);
        let chips = [0, 1].map(|team| Shape::new().fill(Color::hex(colors[team])).add_to(root));
        let ink = |color: u32| {
            let bright = (color >> 16 & 255) * 3 + (color >> 8 & 255) * 6 + (color & 255);
            if bright > 1900 {
                Color::hex(INK)
            } else {
                Color::WHITE
            }
        };
        let names = [0, 1].map(|team| {
            Text::new(&game.names[team])
                .size(17.0)
                .color(ink(colors[team]))
                .align(if team == 0 { 0.0 } else { 1.0 }, 0.5)
                .add_to(root)
        });
        let scores = [0, 1].map(|team| {
            Text::new("0")
                .size(34.0)
                .color(ink(colors[team]))
                .align(if team == 0 { 1.0 } else { 0.0 }, 0.5)
                .add_to(root)
        });
        let clock = label(root, "", 27.0);

        let gauge_back = Shape::new()
            .fill(Color::hex(INK).alpha(0.5))
            .stroke(11.0, Color::hex(INK).alpha(0.7))
            .add_to(root);
        let gauge = Shape::new()
            .stroke(11.0, Color::hex(ACCENT))
            .cap(Cap::Round)
            .add_to(root);
        let gauge_text = label(root, "34", 34.0);
        let gauge_label = label(root, "BOOST", 12.0).color(Color::WHITE.alpha(0.8));
        let jump = disc(root, 0.42);
        let jump_label = label(root, "JUMP", 17.0);
        let drift = disc(root, 0.42);
        let drift_label = label(root, "DRIFT", 13.0);
        let pause = disc(root, 0.5);
        let camera = disc(root, 0.5);
        let camera_label = label(root, "CAM", 12.0);
        let stick_base = Shape::new()
            .fill(Color::hex(INK).alpha(0.22))
            .stroke(2.5, Color::WHITE.alpha(0.4))
            .add_to(root);
        let stick_knob = Shape::new()
            .fill(Color::WHITE.alpha(0.5))
            .add_to(root);

        let radar = Group::new().add_to(root);
        Shape::new()
            .rect(-6.0, -6.0, RADAR_W + 12.0, RADAR_W * MAP.1 / MAP.0 + 12.0, 10.0)
            .fill(Color::hex(INK).alpha(0.6))
            .add_to(radar);
        if let Some(map) = Animation::load(game.arena_map()) {
            let scale = RADAR_W / MAP.0;
            map.add_to(radar)
                .pause()
                .slot_color("home", Color::hex(colors[0]))
                .slot_color("away", Color::hex(colors[1]))
                .opacity(0.9)
                .transform(Transform::scale(scale, scale));
        }
        let dots = [0, 1].map(|team| {
            Shape::new()
                .fill(Color::hex(colors[team]))
                .stroke(1.5, Color::hex(INK))
                .add_to(radar)
        });
        let ball_dot = Shape::new()
            .fill(Color::WHITE)
            .stroke(1.5, Color::hex(INK))
            .add_to(radar);
        let me_dot = Shape::new().stroke(2.0, Color::WHITE).add_to(radar);

        let pops = (0..4)
            .map(|_| Pop {
                text: Words::new(root, "", 25.0, 0.15).visible(false),
                left: 0.0,
            })
            .collect();
        let banner = Words::new(root, "", 100.0, 0.2).visible(false);
        let strip = Shape::new().add_to(root).visible(false);
        let under = Words::new(root, "", 28.0, 0.0).visible(false);
        let count = Words::new(root, "", 180.0, 0.2).visible(false);
        let tag = Words::new(root, "", 22.0, 0.0)
            .align(0.0, 0.5)
            .visible(false);
        let arrow = Shape::new()
            .fill(Color::WHITE)
            .stroke(2.0, Color::hex(INK))
            .add_to(root)
            .visible(false);
        let mut tip = Path::new();
        tip.polygon(&[(18.0, 0.0), (-10.0, -13.0), (-4.0, 0.0), (-10.0, 13.0)]);
        arrow.path(&tip);

        let mut hud = Self {
            root,
            port,
            board,
            chips,
            names,
            scores,
            clock,
            shown_score: [u32::MAX; 2],
            shown_clock: -1,
            gauge_back,
            gauge,
            gauge_text,
            gauge_label,
            shown_boost: -1,
            jump,
            jump_label,
            drift,
            drift_label,
            pause,
            camera,
            camera_label,
            stick_base,
            stick_knob,
            radar,
            dots,
            ball_dot,
            me_dot,
            pops,
            banner,
            under,
            strip,
            banner_life: 0.0,
            banner_span: 1.0,
            count,
            count_life: 0.0,
            tag,
            arrow,
            path: Path::new(),
            zones: Zones::default(),
            time: 0.0,
            free,
        };
        hud.layout(port);
        hud
    }

    pub fn destroy(self) {
        self.root.destroy_all();
    }

    pub fn show(&self, shown: bool) {
        self.root.visible(shown);
    }

    pub fn layout(&mut self, port: Rect) {
        self.port = port;
        let (cx, _) = port.center();
        let top = port.y + 12.0;
        let (right, bottom) = (port.x + port.width, port.y + port.height);
        self.board.clear().rect(cx - 62.0, top, 124.0, 52.0, 0.0);
        for team in 0..2 {
            let side = if team == 0 { -1.0 } else { 1.0 };
            let x = if team == 0 { cx - 196.0 } else { cx + 62.0 };
            self.chips[team].clear().rect(x, top, 134.0, 52.0, 12.0);
            // Square the inner corners off against the clock.
            let inner = if team == 0 { cx - 82.0 } else { cx + 62.0 };
            self.chips[team].rect(inner, top, 20.0, 52.0, 0.0);
            self.names[team].at(cx + side * 184.0, top + 27.0);
            self.scores[team].at(cx + side * 74.0, top + 27.0);
        }
        self.clock.at(cx, top + 27.0);
        let show = !self.free;
        self.board.visible(show);
        self.clock.visible(show);
        for team in 0..2 {
            self.chips[team].visible(show);
            self.names[team].visible(show);
            self.scores[team].visible(show);
        }

        let boost = (right - 112.0, bottom - 116.0, 60.0);
        let jump = (right - 264.0, bottom - 86.0, 52.0);
        let drift = (right - 98.0, bottom - 268.0, 42.0);
        let pause = (right - 44.0, port.y + 40.0, 25.0);
        let camera = (right - 104.0, port.y + 40.0, 25.0);
        self.zones = Zones {
            boost,
            jump,
            drift,
            pause,
            camera,
        };
        self.gauge_back.clear().circle(boost.0, boost.1, boost.2);
        self.gauge.clear().circle(boost.0, boost.1, boost.2);
        self.gauge_text.at(boost.0, boost.1 - 6.0);
        self.gauge_label.at(boost.0, boost.1 + 24.0);
        self.jump.clear().circle(jump.0, jump.1, jump.2);
        self.jump_label.at(jump.0, jump.1);
        self.drift.clear().circle(drift.0, drift.1, drift.2);
        self.drift_label.at(drift.0, drift.1);
        self.pause
            .clear()
            .circle(pause.0, pause.1, pause.2)
            .rect(pause.0 - 9.0, pause.1 - 10.0, 6.0, 20.0, 1.5)
            .rect(pause.0 + 3.0, pause.1 - 10.0, 6.0, 20.0, 1.5);
        self.camera.clear().circle(camera.0, camera.1, camera.2);
        self.camera_label.at(camera.0, camera.1);
        self.stick(None, (0.0, 0.0));
        self.radar
            .transform(Transform::translate(port.x + 20.0, port.y + 18.0));
        self.tag.at(port.x + 20.0, port.y + 162.0);
    }

    /// Where the stick is held and how far it is pushed, or at rest.
    pub fn stick(&mut self, base: Option<(f32, f32)>, push: (f32, f32)) {
        let rest = (self.port.x + 150.0, self.port.y + self.port.height - 140.0);
        let (x, y) = base.unwrap_or(rest);
        self.stick_base.clear().circle(x, y, 72.0);
        self.stick_knob
            .clear()
            .circle(x + push.0 * 62.0, y + push.1 * 62.0, 30.0);
        let held = base.is_some();
        self.stick_base.opacity(if held { 1.0 } else { 0.55 });
        self.stick_knob.opacity(if held { 1.0 } else { 0.55 });
    }

    pub fn note(&mut self, note: Note) {
        match note {
            Note::Banner(big, small, color) => {
                let (cx, cy) = self.port.center();
                let wide = small.len() as f32 * 17.0 + 70.0;
                self.banner.set(&big).visible(true);
                self.under.set(&small).visible(true);
                self.strip
                    .clear()
                    .rect(cx - wide * 0.5, cy - 68.0, wide, 44.0, 10.0)
                    .fill(if color == 0xFFFFFF {
                        Color::hex(INK).alpha(0.7)
                    } else {
                        Color::hex(color).mix(Color::hex(INK), 0.25)
                    })
                    .visible(true);
                self.banner_life = 2.6;
                self.banner_span = 2.6;
            }
            Note::Count(left) => {
                let words = if left == 0 {
                    "GO!".to_string()
                } else {
                    left.to_string()
                };
                self.count
                    .set(&words)
                    .color(Color::hex(if left == 0 { GOLD } else { 0xFFFFFF }))
                    .visible(true);
                self.count_life = if left == 0 { 0.7 } else { 0.95 };
            }
            Note::Feat(feat) => self.pop(&format!("+{} {}", feat.points(), feat.name()), GOLD),
            Note::Info(words) => self.pop(&words, 0xFFFFFF),
        }
    }

    fn pop(&mut self, words: &str, color: u32) {
        let Some(pop) = self
            .pops
            .iter_mut()
            .min_by(|a, b| a.left.total_cmp(&b.left))
        else {
            return;
        };
        pop.text.set(words).color(Color::hex(color)).visible(true);
        pop.left = 2.2;
    }

    pub fn update(&mut self, game: &Match, dt: f32) {
        self.time += dt;
        let port = self.port;
        let (cx, cy) = port.center();

        for team in 0..2 {
            if self.shown_score[team] != game.score[team] {
                self.shown_score[team] = game.score[team];
                self.scores[team].set(&game.score[team].to_string());
            }
        }
        let seconds = game.clock.ceil() as i32;
        let shown = if game.overtime { -seconds - 2 } else { seconds };
        if shown != self.shown_clock {
            self.shown_clock = shown;
            let seconds = if game.overtime {
                game.clock as i32
            } else {
                seconds
            };
            let sign = if game.overtime { "+" } else { "" };
            self.clock
                .set(&format!("{sign}{}:{:02}", seconds / 60, seconds % 60))
                .color(if game.overtime || seconds <= 10 {
                    Color::hex(0xFF5A5F)
                } else {
                    Color::WHITE
                });
        }

        let me = game.player.map(|index| game.world.cars[index]);
        let driving = game.driving();
        self.show_controls(driving);
        if let Some(car) = me {
            let boost = car.boost.round() as i32;
            if boost != self.shown_boost {
                self.shown_boost = boost;
                self.gauge_text.set(&boost.to_string());
                self.gauge.trim(0.0, (car.boost / 100.0).clamp(0.001, 1.0));
                self.gauge.stroke(
                    11.0,
                    Color::hex(if boost >= 100 { GOLD } else { ACCENT }),
                );
            }
        }

        // The radar.
        let scale = RADAR_W / MAP.0;
        let spot = |x: f32, y: f32| ((x + MAP.0 * 0.5) * scale, (y + MAP.1 * 0.5) * scale);
        for team in 0..2u8 {
            self.path.clear();
            for (index, car) in game.view.cars.iter().enumerate() {
                if game.looks[index].team == team && car.shown {
                    let (x, y) = spot(car.pos.x, car.pos.y);
                    ring(&mut self.path, x, y, 5.0);
                }
            }
            self.dots[team as usize].path(&self.path);
        }
        self.path.clear();
        let (x, y) = spot(game.view.ball.pos.x, game.view.ball.pos.y);
        ring(&mut self.path, x, y, 4.0);
        self.ball_dot.path(&self.path);
        self.path.clear();
        if let Some(index) = game.player {
            let car = game.view.cars[index];
            if car.shown {
                let (x, y) = spot(car.pos.x, car.pos.y);
                ring(&mut self.path, x, y, 8.5);
            }
        }
        self.me_dot.path(&self.path);

        // An arrow to the ball when the camera has lost it.
        let lost = match game.scene.locate(game.view.ball.pos) {
            Some((x, y, _)) => !port.contains(x, y),
            None => true,
        };
        if lost && driving && !game.ball_cam {
            let seen = game.scene.camera.see(game.view.ball.pos);
            let angle = (-seen.y).atan2(seen.x);
            let (rx, ry) = (port.width * 0.5 - 60.0, port.height * 0.5 - 60.0);
            let (sin, cos) = angle.sin_cos();
            let reach = (rx / cos.abs().max(0.01)).min(ry / sin.abs().max(0.01));
            self.arrow
                .visible(true)
                .pose(cx + cos * reach, cy + sin * reach, angle.to_degrees(), 1.3);
        } else {
            self.arrow.visible(false);
        }

        // Words that come and go.
        if self.banner_life > 0.0 {
            self.banner_life -= dt;
            let age = self.banner_span - self.banner_life;
            let grow = 1.0 + (1.0 - (age / 0.22).min(1.0)) * 0.9;
            let fade = (self.banner_life / 0.4).clamp(0.0, 1.0);
            self.banner.pose(cx, cy - 120.0, grow).opacity(fade);
            self.under.at(cx, cy - 46.0).opacity(fade);
            self.strip.opacity(fade);
            if self.banner_life <= 0.0 {
                self.banner.visible(false);
                self.under.visible(false);
                self.strip.visible(false);
            }
        }
        if self.count_life > 0.0 {
            self.count_life -= dt;
            let part = (self.count_life / 0.95).clamp(0.0, 1.0);
            self.count
                .pose(cx, cy - 40.0, 0.7 + 0.5 * part)
                .opacity((part * 2.2).min(1.0));
            if self.count_life <= 0.0 {
                self.count.visible(false);
            }
        }
        let mut row = 0.0;
        for pop in &mut self.pops {
            if pop.left <= 0.0 {
                continue;
            }
            pop.left -= dt;
            let age = 2.2 - pop.left;
            pop.text
                .at(cx, port.y + 104.0 + row * 32.0 - (age * 14.0).min(14.0))
                .opacity((pop.left / 0.5).clamp(0.0, 1.0));
            row += 1.0;
            if pop.left <= 0.0 {
                pop.text.visible(false);
            }
        }

        let wrecked = me.map_or(0.0, |car| car.wrecked);
        if game.replaying() {
            let blink = (self.time * 3.0).fract() < 0.6;
            self.tag
                .set("REPLAY  -  TAP TO SKIP")
                .color(Color::hex(0xFF5A5F))
                .visible(blink);
        } else if wrecked > 0.0 && game.phase == Phase::Play {
            let back = (wrecked.min(WRECK_TIME)).ceil() as i32;
            self.tag
                .set(&format!("WRECKED  -  BACK IN {back}"))
                .color(Color::WHITE)
                .visible(true);
        } else if self.free && game.phase == Phase::Play {
            self.tag
                .set("FREE PLAY")
                .color(Color::WHITE.alpha(0.8))
                .visible(true);
        } else {
            self.tag.visible(false);
        }
    }

    fn show_controls(&mut self, shown: bool) {
        self.gauge_back.visible(shown);
        self.gauge.visible(shown);
        self.gauge_text.visible(shown);
        self.gauge_label.visible(shown);
        self.jump.visible(shown);
        self.jump_label.visible(shown);
        self.drift.visible(shown);
        self.drift_label.visible(shown);
        self.stick_base.visible(shown);
        self.stick_knob.visible(shown);
        self.camera.visible(shown);
        self.camera_label.visible(shown);
    }

    /// Lights the buttons that are held.
    pub fn held(&mut self, boost: bool, jump: bool, drift: bool) {
        let tone = |on: bool| Color::hex(if on { ACCENT } else { INK }).alpha(if on { 0.75 } else { 0.42 });
        self.gauge_back.fill(tone(boost));
        self.jump.fill(tone(jump));
        self.drift.fill(tone(drift));
    }
}
