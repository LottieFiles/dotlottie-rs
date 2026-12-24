//! What lies over a match: the score, the clock, the boost gauge, the
//! radar, the words that come and go, and the touch controls.

use dotlottie_script::*;

use super::{
    parts::{
        center, downwards, faded, filled, hex, holds, leaning, loud, mix, polygon, put, ramp,
        rounded, sheen, words, Art, WHITE,
    },
    play::{Kind, Match, Note, Phase},
    ui::{Words, ACCENT, INK},
    world::WRECK_TIME,
};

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
    /// The corners of the view, a little darker.
    corners: Shape,
    board: Shape,
    chips: [Shape; 2],
    chip_colors: [u32; 2],
    shine: Shape,
    names: [Text; 2],
    scores: [Text; 2],
    clock: Text,
    shown_score: [u32; 2],
    shown_clock: i32,
    gauge_back: Shape,
    gauge_track: Shape,
    gauge: Shape,
    gauge_text: Text,
    gauge_label: Text,
    shown_boost: i32,
    jump: Shape,
    jump_label: Text,
    drift: Shape,
    drift_label: Text,
    /// What the buttons do, as pictures.
    icons: Shape,
    skids: Shape,
    pause: Shape,
    camera: Shape,
    camera_icon: Shape,
    pause_icon: Shape,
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

fn disc(on: &Group, alpha: f32) -> Shape {
    let disc = filled(on, faded(INK, alpha));
    disc.stroke(2.5, faded(0xFFFFFF, 0.55));
    disc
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
    pub fn new(layer: &Group, game: &Match, port: Rect) -> Self {
        let root = put(layer, Group::new());
        let on = &root;
        let colors = game.colors;
        let free = game.setup.kind == Kind::Free;
        let corners = put(on, Shape::new());
        let chips = colors.map(|color| filled(on, hex(color)));
        let shine = filled(on, faded(0xFFFFFF, 0.14));
        let board = put(on, Shape::new());
        board.stroke(1.5, faded(0xFFFFFF, 0.2));
        let ink = |color: u32| {
            let bright = (color >> 16 & 255) * 3 + (color >> 8 & 255) * 6 + (color & 255);
            if bright > 1900 {
                hex(INK)
            } else {
                WHITE
            }
        };
        let names = [0, 1].map(|team| {
            let name = words(on, &game.names[team], 17.0, ink(colors[team]));
            name.set_align(team as f32, 0.5);
            name
        });
        let scores = [0, 1].map(|team| {
            let score = loud(on, "0", 42.0, ink(colors[team]));
            score.set_align(1.0 - team as f32, 0.5);
            score
        });
        let clock = loud(on, "", 32.0, WHITE);

        let gauge_back = filled(on, faded(INK, 0.5));
        let gauge_track = put(on, Shape::new());
        gauge_track
            .stroke(15.0, faded(INK, 0.72))
            .set_stroke_style(Cap::Round, Join::Round, 4.0);
        let gauge = put(on, Shape::new());
        gauge
            .stroke(10.0, hex(ACCENT))
            .set_stroke_style(Cap::Round, Join::Round, 4.0);
        let gauge_text = loud(on, "34", 42.0, WHITE);
        let gauge_label = words(on, "BOOST", 13.0, faded(0xFFFFFF, 0.85));
        let jump = disc(on, 0.42);
        let jump_label = words(on, "JUMP", 14.0, WHITE);
        let drift = disc(on, 0.42);
        let drift_label = words(on, "DRIFT", 12.0, WHITE);
        let icons = filled(on, faded(0xFFFFFF, 0.95));
        let skids = put(on, Shape::new());
        skids
            .stroke(4.5, faded(0xFFFFFF, 0.95))
            .set_stroke_style(Cap::Round, Join::Round, 4.0);
        let pause = disc(on, 0.5);
        let camera = disc(on, 0.5);
        let [camera_icon, pause_icon] = [(); 2].map(|()| filled(on, faded(0xFFFFFF, 0.95)));
        let stick_base = filled(on, faded(INK, 0.22));
        stick_base.stroke(2.5, faded(0xFFFFFF, 0.4));
        let stick_knob = filled(on, faded(0xFFFFFF, 0.5));

        let radar = put(on, Group::new());
        let high = RADAR_W * MAP.1 / MAP.0;
        put(&radar, Shape::new())
            .rect(-7.0, -7.0, RADAR_W + 14.0, high + 14.0, 12.0)
            .fill_gradient(&downwards(
                -7.0,
                high + 7.0,
                &[(0.0, faded(0x2A3B50, 0.8)), (1.0, faded(INK, 0.8))],
            ))
            .stroke(1.5, faded(0xFFFFFF, 0.2));
        if let Some(map) = Art::load(&radar, game.arena_map()) {
            let scale = RADAR_W / MAP.0;
            map.paint("home", colors[0]);
            map.paint("away", colors[1]);
            map.set_opacity(0.9).set_scale(scale, scale);
        }
        let dots = colors.map(|color| {
            let dot = filled(&radar, hex(color));
            dot.stroke(1.5, hex(INK));
            dot
        });
        let ball_dot = filled(&radar, WHITE);
        ball_dot.stroke(1.5, hex(INK));
        let me_dot = put(&radar, Shape::new());
        me_dot.stroke(2.0, WHITE);

        let hidden = |size: f32| {
            let words = Words::new(on, "", size);
            words.set_visible(false);
            words
        };
        let pops = (0..4)
            .map(|_| Pop {
                text: hidden(28.0),
                left: 0.0,
            })
            .collect();
        let banner = hidden(112.0);
        let strip = put(on, Shape::new());
        strip.set_visible(false);
        let under = hidden(28.0);
        let count = hidden(210.0);
        let tag = hidden(24.0);
        tag.set_align(0.0, 0.5);
        let arrow = filled(on, WHITE);
        arrow.stroke(2.0, hex(INK)).set_visible(false);
        let mut tip = Path::new();
        polygon(
            &mut tip,
            &[(18.0, 0.0), (-10.0, -13.0), (-4.0, 0.0), (-10.0, 13.0)],
        );
        tip.give_to(&arrow);

        let mut hud = Self {
            root,
            port,
            corners,
            board,
            chips,
            chip_colors: colors,
            shine,
            names,
            scores,
            clock,
            shown_score: [u32::MAX; 2],
            shown_clock: -1,
            gauge_back,
            gauge_track,
            gauge,
            gauge_text,
            gauge_label,
            shown_boost: -1,
            jump,
            jump_label,
            drift,
            drift_label,
            icons,
            skids,
            pause,
            camera,
            camera_icon,
            pause_icon,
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
        self.root.detach();
    }

    pub fn show(&self, shown: bool) {
        self.root.set_visible(shown);
    }

    pub fn layout(&mut self, port: Rect) {
        self.port = port;
        let (cx, _) = center(&port);
        let top = port.y + 12.0;
        let (right, bottom) = (port.x + port.width, port.y + port.height);
        let middle = Point::new(cx, port.y + port.height * 0.5);
        let reach = port.width.hypot(port.height) * 0.5;
        let dark = [(0.0, 0.0), (0.62, 0.0), (1.0, 0.42)].map(|(at, by)| (at, faded(INK, by)));
        self.corners
            .clear()
            .rect(port.x, port.y, port.width, port.height, 0.0)
            .fill_gradient(&ramp(Gradient::radial(middle, reach, middle, 0.0), &dark));

        // The board gets narrower to its foot, and so do the sides of it.
        self.path.clear();
        rounded(
            &mut self.path,
            &[
                (cx - 78.0, top),
                (cx + 78.0, top),
                (cx + 65.0, top + 62.0),
                (cx - 65.0, top + 62.0),
            ],
            9.0,
        );
        self.path.give_to(&self.board);
        let stops = [(0.0, hex(0x24344A)), (1.0, hex(INK))];
        self.board
            .fill_gradient(&downwards(top, top + 62.0, &stops));
        let mut shine = Path::new();
        for (chip, (side, color)) in self
            .chips
            .iter()
            .zip([-1.0, 1.0].into_iter().zip(self.chip_colors))
        {
            let strip = |from: f32, to: f32, outer: f32| {
                let at = |x: f32, y: f32| (cx + side * (x - y * 0.21), top + y);

                [at(66.0, from), at(outer, from), at(outer, to), at(66.0, to)]
            };
            self.path.clear();
            rounded(&mut self.path, &strip(0.0, 50.0, 226.0), 9.0);
            self.path.give_to(chip);
            chip.fill_gradient(&sheen(color, top, top + 50.0));
            rounded(&mut shine, &strip(3.0, 22.0, 222.0), 6.0);
        }
        shine.give_to(&self.shine);
        for team in 0..2 {
            let side = if team == 0 { -1.0 } else { 1.0 };
            self.names[team].set_position(cx + side * 204.0, top + 25.0);
            self.scores[team].set_position(cx + side * 88.0, top + 24.0);
        }
        self.clock.set_position(cx, top + 30.0);
        let show = !self.free;
        self.board.set_visible(show);
        self.shine.set_visible(show);
        self.clock.set_visible(show);
        for team in 0..2 {
            self.chips[team].set_visible(show);
            self.names[team].set_visible(show);
            self.scores[team].set_visible(show);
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
        self.gauge_back
            .clear()
            .ellipse(boost.0, boost.1, boost.2 - 7.0, boost.2 - 7.0);
        // Three quarters of a circle, open at its foot.
        self.path.clear();
        for step in 0..=40 {
            let turn = (0.75 + 1.5 * step as f32 / 40.0) * std::f32::consts::PI;
            let (x, y) = (
                boost.0 + turn.cos() * boost.2,
                boost.1 + turn.sin() * boost.2,
            );
            if step == 0 {
                self.path.move_to(x, y);
            } else {
                self.path.line_to(x, y);
            }
        }
        self.path.give_to(&self.gauge_track);
        self.path.give_to(&self.gauge);
        self.gauge_text.set_position(boost.0 - 2.0, boost.1 - 4.0);
        self.gauge_label.set_position(boost.0, boost.1 + 27.0);
        self.jump.clear().ellipse(jump.0, jump.1, jump.2, jump.2);
        self.jump_label.set_position(jump.0, jump.1 + 25.0);
        self.drift
            .clear()
            .ellipse(drift.0, drift.1, drift.2, drift.2);
        self.drift_label.set_position(drift.0, drift.1 + 20.0);
        self.path.clear();
        // Up, and up again.
        for y in [jump.1 - 24.0, jump.1 - 9.0] {
            let tip = [
                (0.0, 0.0),
                (19.0, 15.0),
                (19.0, 24.0),
                (0.0, 9.0),
                (-19.0, 24.0),
                (-19.0, 15.0),
            ];
            polygon(&mut self.path, &tip.map(|(dx, dy)| (jump.0 + dx, y + dy)));
        }
        self.path.give_to(&self.icons);
        // Two tracks that swing out.
        self.path.clear();
        for x in [drift.0 - 11.0, drift.0 + 6.0] {
            let y = drift.1 - 10.0;
            self.path.move_to(x - 4.0, y + 17.0).cubic_to(
                x - 6.0,
                y + 4.0,
                x + 12.0,
                y + 2.0,
                x + 9.0,
                y - 13.0,
            );
        }
        self.path.give_to(&self.skids);
        self.pause
            .clear()
            .ellipse(pause.0, pause.1, pause.2, pause.2);
        self.camera
            .clear()
            .ellipse(camera.0, camera.1, camera.2, camera.2);
        self.pause_icon
            .clear()
            .rect(pause.0 - 8.5, pause.1 - 9.0, 6.0, 18.0, 1.5)
            .rect(pause.0 + 2.5, pause.1 - 9.0, 6.0, 18.0, 1.5);
        // A box, and before it what lets the light in.
        self.path.clear();
        let body = [(-13.0, -7.5), (4.0, -7.5), (4.0, 7.5), (-13.0, 7.5)];
        let lens = [(6.5, -2.5), (13.0, -7.0), (13.0, 7.0), (6.5, 2.5)];
        for (part, radius) in [(body, 3.0), (lens, 1.0)] {
            let part = part.map(|(dx, dy)| (camera.0 + dx, camera.1 + dy));
            rounded(&mut self.path, &part, radius);
        }
        self.path.give_to(&self.camera_icon);
        self.stick(None, (0.0, 0.0));
        self.radar.set_position(port.x + 20.0, port.y + 18.0);
        self.tag.set_position(port.x + 20.0, port.y + 162.0);
    }

    /// Where the stick is held and how far it is pushed, or at rest.
    pub fn stick(&mut self, base: Option<(f32, f32)>, push: (f32, f32)) {
        let rest = (self.port.x + 150.0, self.port.y + self.port.height - 140.0);
        let (x, y) = base.unwrap_or(rest);
        self.stick_base.clear().ellipse(x, y, 72.0, 72.0);
        self.stick_knob
            .clear()
            .ellipse(x + push.0 * 62.0, y + push.1 * 62.0, 30.0, 30.0);
        let held = base.is_some();
        self.stick_base.set_opacity(if held { 1.0 } else { 0.55 });
        self.stick_knob.set_opacity(if held { 1.0 } else { 0.55 });
    }

    pub fn note(&mut self, note: Note) {
        match note {
            Note::Banner(big, small, color) => {
                let (cx, cy) = center(&self.port);
                self.banner.set_text(&big).set_visible(true);
                self.under.set_text(&small).set_visible(true);
                let wide = self.under.width() + 84.0;
                let strip = Rect {
                    x: cx - wide * 0.5,
                    y: cy - 68.0,
                    width: wide,
                    height: 46.0,
                };
                self.path.clear();
                rounded(&mut self.path, &leaning(&strip, cy - 45.0), 8.0);
                self.path.give_to(&self.strip);
                let color = if color == 0xFFFFFF {
                    0x1D2A3B
                } else {
                    mix(color, INK, 0.25)
                };
                self.strip
                    .fill_gradient(&sheen(color, strip.y, strip.y + strip.height))
                    .set_visible(true);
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
                    .set_text(&words)
                    .fill(hex(if left == 0 { GOLD } else { 0xFFFFFF }))
                    .set_visible(true);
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
        pop.text.set_text(words).fill(hex(color)).set_visible(true);
        pop.left = 2.2;
    }

    pub fn update(&mut self, game: &Match, dt: f32) {
        self.time += dt;
        let port = self.port;
        let (cx, cy) = center(&port);

        for team in 0..2 {
            if self.shown_score[team] != game.score[team] {
                self.shown_score[team] = game.score[team];
                self.scores[team].set_text(&game.score[team].to_string());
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
                .set_text(&format!("{sign}{}:{:02}", seconds / 60, seconds % 60))
                .fill(if game.overtime || seconds <= 10 {
                    hex(0xFF5A5F)
                } else {
                    WHITE
                });
        }

        let me = game.player.map(|index| game.world.cars[index]);
        let driving = game.driving();
        self.show_controls(driving);
        if let Some(car) = me {
            let boost = car.boost.round() as i32;
            if boost != self.shown_boost {
                self.shown_boost = boost;
                self.gauge_text.set_text(&boost.to_string());
                self.gauge
                    .set_trim(0.0, (car.boost / 100.0).clamp(0.001, 1.0), true);
                self.gauge
                    .stroke(10.0, hex(if boost >= 100 { GOLD } else { ACCENT }));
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
            self.path.give_to(&self.dots[team as usize]);
        }
        self.path.clear();
        let (x, y) = spot(game.view.ball.pos.x, game.view.ball.pos.y);
        ring(&mut self.path, x, y, 4.0);
        self.path.give_to(&self.ball_dot);
        self.path.clear();
        if let Some(index) = game.player {
            let car = game.view.cars[index];
            if car.shown {
                let (x, y) = spot(car.pos.x, car.pos.y);
                ring(&mut self.path, x, y, 8.5);
            }
        }
        self.path.give_to(&self.me_dot);

        // An arrow to the ball when the camera has lost it.
        let lost = match game.scene.locate(game.view.ball.pos) {
            Some((x, y, _)) => !holds(&port, x, y),
            None => true,
        };
        if lost && driving && !game.ball_cam {
            let seen = game.scene.camera.see(game.view.ball.pos);
            let angle = (-seen.y).atan2(seen.x);
            let (rx, ry) = (port.width * 0.5 - 60.0, port.height * 0.5 - 60.0);
            let (sin, cos) = angle.sin_cos();
            let reach = (rx / cos.abs().max(0.01)).min(ry / sin.abs().max(0.01));
            self.arrow
                .set_visible(true)
                .set_position(cx + cos * reach, cy + sin * reach)
                .set_rotation(angle)
                .set_scale(1.3, 1.3);
        } else {
            self.arrow.set_visible(false);
        }

        // Words that come and go.
        if self.banner_life > 0.0 {
            self.banner_life -= dt;
            let age = self.banner_span - self.banner_life;
            let grow = 1.0 + (1.0 - (age / 0.22).min(1.0)) * 0.9;
            let fade = (self.banner_life / 0.4).clamp(0.0, 1.0);
            self.banner.place(cx, cy - 120.0, grow).set_opacity(fade);
            self.under.set_position(cx, cy - 45.0).set_opacity(fade);
            self.strip.set_opacity(fade);
            if self.banner_life <= 0.0 {
                self.banner.set_visible(false);
                self.under.set_visible(false);
                self.strip.set_visible(false);
            }
        }
        if self.count_life > 0.0 {
            self.count_life -= dt;
            let part = (self.count_life / 0.95).clamp(0.0, 1.0);
            self.count
                .place(cx, cy - 40.0, 0.7 + 0.5 * part)
                .set_opacity((part * 2.2).min(1.0));
            if self.count_life <= 0.0 {
                self.count.set_visible(false);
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
                .set_position(cx, port.y + 104.0 + row * 32.0 - (age * 14.0).min(14.0))
                .set_opacity((pop.left / 0.5).clamp(0.0, 1.0));
            row += 1.0;
            if pop.left <= 0.0 {
                pop.text.set_visible(false);
            }
        }

        let wrecked = me.map_or(0.0, |car| car.wrecked);
        if game.replaying() {
            let blink = (self.time * 3.0).fract() < 0.6;
            self.tag
                .set_text("REPLAY  -  TAP TO SKIP")
                .fill(hex(0xFF5A5F))
                .set_visible(blink);
        } else if wrecked > 0.0 && game.phase == Phase::Play {
            let back = (wrecked.min(WRECK_TIME)).ceil() as i32;
            self.tag
                .set_text(&format!("WRECKED  -  BACK IN {back}"))
                .fill(WHITE)
                .set_visible(true);
        } else if self.free && game.phase == Phase::Play {
            self.tag
                .set_text("FREE PLAY")
                .fill(faded(0xFFFFFF, 0.8))
                .set_visible(true);
        } else {
            self.tag.set_visible(false);
        }
    }

    fn show_controls(&mut self, shown: bool) {
        self.gauge_back.set_visible(shown);
        self.gauge_track.set_visible(shown);
        self.gauge.set_visible(shown);
        self.icons.set_visible(shown);
        self.skids.set_visible(shown);
        self.gauge_text.set_visible(shown);
        self.gauge_label.set_visible(shown);
        self.jump.set_visible(shown);
        self.jump_label.set_visible(shown);
        self.drift.set_visible(shown);
        self.drift_label.set_visible(shown);
        self.stick_base.set_visible(shown);
        self.stick_knob.set_visible(shown);
        self.camera.set_visible(shown);
        self.camera_icon.set_visible(shown);
    }

    /// Lights the buttons that are held.
    pub fn held(&mut self, boost: bool, jump: bool, drift: bool) {
        let tone = |on: bool| {
            if on {
                faded(ACCENT, 0.75)
            } else {
                faded(INK, 0.42)
            }
        };
        self.gauge_back.fill(tone(boost));
        self.jump.fill(tone(jump));
        self.drift.fill(tone(drift));
    }
}
