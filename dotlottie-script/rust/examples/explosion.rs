//! A bomb under a stack of crates. Its smoke is one outline a puff, drawn anew each
//! frame, and the crates come apart into the boards they are made of.

use std::f32::consts::{PI, TAU};

use dotlottie_script::*;

/// What it is composed in, and fitted to the stage.
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;
const GROUND: f32 = 500.0;
/// Where the bomb is, and when it goes off and starts over.
const BOMB: [f32; 2] = [WIDTH / 2.0, GROUND - 22.0];
const FUSE: f32 = 0.9;
const ROUND: f32 = 4.2;

const CRATE: f32 = 74.0;
/// Each crate from the ground up, by where the middle of it is.
const CRATES: [[f32; 2]; 8] = [
    [-2.1, 0.5],
    [-1.05, 0.5],
    [1.05, 0.5],
    [2.1, 0.5],
    [-1.55, 1.5],
    [0.0, 1.5],
    [1.55, 1.5],
    [0.0, 2.5],
];
const PUFFS: usize = 26;
const LOBES: usize = 9;
const SPARKS: usize = 90;

/// Part of a crate: a board, that flies off by itself.
struct Board {
    shape: Shape,
    shadow: Shape,
    /// Where it is while the crate is whole.
    home: [f32; 2],
    /// Half of its sides.
    half: [f32; 2],
    at: [f32; 2],
    speed: [f32; 2],
    angle: f32,
    spin: f32,
}

struct Puff {
    shape: Shape,
    from: [f32; 2],
    speed: [f32; 2],
    size: f32,
    life: f32,
    /// How far out each lobe is, as a share of the size.
    lobes: [f32; LOBES],
}

struct Spark {
    shape: Shape,
    angle: f32,
    speed: f32,
    life: f32,
}

struct Explosion {
    random: Random,
    time: f32,
    has_gone_off: bool,
    world: Group,
    fit: [f32; 3],
    bomb: Group,
    fuse: Shape,
    glint: Shape,
    boards: Vec<Board>,
    puffs: Vec<Puff>,
    sparks: Vec<Spark>,
    flash: Shape,
    ring: Shape,
    path: Path,
}

/// Fast at first, and then ever slower, from 0 to 1.
fn ease(of: f32) -> f32 {
    let left = 1.0 - of.clamp(0.0, 1.0);
    1.0 - left * left * left
}

fn mix(from: Rgba, to: Rgba, share: f32) -> Rgba {
    let [from, to] = [from, to].map(u32::to_be_bytes);
    let mut mixed = [0; 4];
    for nth in 0..4 {
        let [from, to] = [from[nth], to[nth]].map(f32::from);
        mixed[nth] = (from + (to - from) * share.clamp(0.0, 1.0)) as u8;
    }
    Rgba::from_be_bytes(mixed)
}

/// Wood, some of it darker than other.
fn wood(random: &mut Random, is_frame: bool) -> Rgba {
    let (light, dark) = if is_frame {
        (0xC896_5AFF, 0xB683_4AFF)
    } else {
        (0xB07C_46FF, 0x9A68_38FF)
    };
    mix(light, dark, random.unit())
}

impl Script for Explosion {
    fn init(stage: Size) -> Self {
        let mut random = Random::new(11);
        let sky = Gradient::linear(Point::new(0.0, 0.0), Point::new(0.0, stage.height));
        sky.set_stops(&[
            GradientStop::new(0.0, 0xF3E3_C8FF),
            GradientStop::new(1.0, 0xE2C6_9AFF),
        ]);
        let back = Shape::new();
        back.rect(0.0, 0.0, stage.width, stage.height, 0.0)
            .fill_gradient(&sky);
        root().add(&back);

        let world = Group::new();
        let scale = (stage.width / WIDTH).min(stage.height / HEIGHT);
        let fit = [
            scale,
            (stage.width - WIDTH * scale) / 2.0,
            (stage.height - HEIGHT * scale) / 2.0,
        ];
        root().add(&world);
        // Wider than the stage can be, so that no end of it shows.
        let floor = Shape::new();
        floor
            .rect(-9_000.0, GROUND, 18_000.0 + WIDTH, 9_000.0, 0.0)
            .fill(0xCFAE_7EFF);
        world.add(&floor);

        let shadows = Group::new();
        shadows.set_opacity(0.35);
        world.add(&shadows);

        let bomb = Group::new();
        let ball = Shape::new();
        let shine = Gradient::radial(Point::new(-7.0, -8.0), 26.0, Point::new(-7.0, -8.0), 0.0);
        shine.set_stops(&[
            GradientStop::new(0.0, 0x8C8C_A8FF),
            GradientStop::new(0.35, 0x3A3A_4EFF),
            GradientStop::new(1.0, 0x1B1B_28FF),
        ]);
        ball.ellipse(0.0, 0.0, 22.0, 22.0).fill_gradient(&shine);
        let cap = Shape::new();
        cap.rect(-6.0, -29.0, 12.0, 9.0, 2.0).fill(0x2C2C_3CFF);
        let fuse = Shape::new();
        fuse.move_to(0.0, -29.0)
            .cubic_to(0.0, -46.0, 18.0, -44.0, 22.0, -56.0)
            .stroke(3.0, 0x8A6E_4CFF)
            .set_stroke_style(Cap::Round, Join::Round, 4.0);
        let glint = Shape::new();
        glint.star(8, 11.0, 4.0).fill(0xFFD2_4AFF);
        bomb.add(&fuse).add(&cap).add(&ball).add(&glint);
        bomb.set_position(BOMB[0], BOMB[1]);
        world.add(&bomb);

        let crates = Group::new();
        world.add(&crates);
        let mut boards = Vec::new();
        for [across, up] in CRATES {
            let middle = [WIDTH / 2.0 + across * CRATE, GROUND - up * CRATE];
            let side = CRATE / 2.0;
            let planks = (0..4).map(|nth| {
                let y = (nth as f32 - 1.5) * CRATE / 4.0;
                ([0.0, y], [side - 1.0, CRATE / 8.0 - 0.8], false)
            });
            let frame = [
                ([0.0, 5.5 - side], [side, 5.5], true),
                ([0.0, side - 5.5], [side, 5.5], true),
                ([5.5 - side, 0.0], [5.5, side - 11.0], true),
                ([side - 5.5, 0.0], [5.5, side - 11.0], true),
            ];
            for (at, half, is_frame) in planks.chain(frame) {
                let [w, h] = half;
                let shape = Shape::new();
                shape
                    .rect(-w, -h, 2.0 * w, 2.0 * h, 1.5)
                    .fill(wood(&mut random, is_frame))
                    .stroke(1.2, 0x6E47_22FF);
                crates.add(&shape);
                let shadow = Shape::new();
                shadow.ellipse(0.0, 0.0, 1.0, 0.16).fill(0x5A3A_1CFF);
                shadows.add(&shadow);
                boards.push(Board {
                    shape,
                    shadow,
                    home: [middle[0] + at[0], middle[1] + at[1]],
                    half,
                    at: [0.0; 2],
                    speed: [0.0; 2],
                    angle: 0.0,
                    spin: 0.0,
                });
            }
        }

        let smoke = Group::new();
        world.add(&smoke);
        let puffs = (0..PUFFS)
            .map(|_| {
                let shape = Shape::new();
                smoke.add(&shape);
                Puff {
                    shape,
                    from: [0.0; 2],
                    speed: [0.0; 2],
                    size: 0.0,
                    life: 1.0,
                    lobes: [0.0; LOBES],
                }
            })
            .collect();

        let light = Group::new();
        light.set_blend(Blend::Add);
        world.add(&light);
        let ring = Shape::new();
        light.add(&ring);
        let flash = Shape::new();
        let glare = Gradient::radial(Point::new(0.0, 0.0), 1.0, Point::new(0.0, 0.0), 0.0);
        glare.set_stops(&[
            GradientStop::new(0.0, 0xFFFF_F0FF),
            GradientStop::new(0.3, 0xFFE0_80E0),
            GradientStop::new(0.65, 0xFF90_3060),
            GradientStop::new(1.0, 0xFF60_1000),
        ]);
        flash
            .ellipse(0.0, 0.0, 1.0, 1.0)
            .fill_gradient(&glare)
            .set_position(BOMB[0], BOMB[1]);
        light.add(&flash);
        let sparks = (0..SPARKS)
            .map(|_| {
                let shape = Shape::new();
                shape.rect(-0.5, -1.0, 1.0, 2.0, 0.0).fill(0xFFC8_50FF);
                light.add(&shape);
                Spark {
                    shape,
                    angle: 0.0,
                    speed: 0.0,
                    life: 1.0,
                }
            })
            .collect();

        let mut explosion = Self {
            random,
            time: 0.0,
            has_gone_off: false,
            world,
            fit,
            bomb,
            fuse,
            glint,
            boards,
            puffs,
            sparks,
            flash,
            ring,
            path: Path::new(),
        };
        explosion.start_over();
        explosion.update(0.0);
        explosion
    }

    fn update(&mut self, delta: f32) {
        let delta = delta.min(0.05);
        self.time += delta;
        if self.time >= ROUND {
            self.time -= ROUND;
            self.start_over();
        }
        let since = self.time - FUSE;
        if since < 0.0 {
            self.burn();
        } else {
            if !self.has_gone_off {
                self.go_off();
            }
            // Two steps, or fast boards are through the ground before they hit it.
            for _ in 0..2 {
                self.fall(delta / 2.0);
            }
        }
        self.place(since);
        self.blow(since);
        self.shake(since);
    }
}

impl Explosion {
    fn start_over(&mut self) {
        self.has_gone_off = false;
        self.bomb.set_visible(true);
        for board in &mut self.boards {
            (board.at, board.speed) = (board.home, [0.0; 2]);
            (board.angle, board.spin) = (0.0, 0.0);
        }
    }

    /// The fuse gets shorter, and its end glows there.
    fn burn(&mut self) {
        let left = 1.0 - self.time / FUSE;
        self.fuse.set_trim(0.0, left.max(0.001), false);
        // Where the end is, near enough: along the cubic it is drawn as.
        let (t, s) = (left, 1.0 - left);
        let [b, c, d] = [3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
        let x = c * 18.0 + d * 22.0;
        let y = -29.0 * s * s * s - 46.0 * b - 44.0 * c - 56.0 * d;
        let size = 0.8 + 0.4 * (self.time * 60.0).sin();
        self.glint
            .set_position(x, y)
            .set_scale(size, size)
            .rotate_by(0.7);
        let swell = 1.0 + 0.06 * (self.time * self.time * 40.0).sin() * (1.0 - left);
        self.bomb.set_scale(swell, swell);
    }

    /// Gives all of it its speed.
    fn go_off(&mut self) {
        let random = &mut self.random;
        self.has_gone_off = true;
        self.bomb.set_visible(false);
        for board in &mut self.boards {
            let away = [board.at[0] - BOMB[0], board.at[1] - BOMB[1] - 10.0];
            let far = away[0].hypot(away[1]).max(20.0);
            let push = 68_000.0 / (far + 40.0) * random.between(0.75, 1.25);
            board.speed = [
                away[0] / far * push + random.between(-60.0, 60.0),
                away[1] / far * push - random.between(80.0, 320.0),
            ];
            board.spin = random.between(-14.0, 14.0);
        }
        for (nth, puff) in self.puffs.iter_mut().enumerate() {
            let angle = PI + PI * (nth as f32 + 0.5) / PUFFS as f32 + random.between(-0.2, 0.2);
            let (up, across) = angle.sin_cos();
            let speed = random.between(70.0, 300.0);
            puff.from = [BOMB[0] + across * 14.0, BOMB[1] + up * 14.0];
            puff.speed = [across * speed, up * speed * 0.95];
            puff.size = random.between(34.0, 78.0);
            puff.life = random.between(1.0, 2.3);
            puff.lobes = [(); LOBES].map(|()| random.between(0.86, 1.16));
        }
        for spark in &mut self.sparks {
            spark.angle = PI + random.between(-0.15, 1.15) * PI;
            spark.speed = random.between(260.0, 980.0);
            spark.life = random.between(0.25, 0.85);
        }
    }

    fn fall(&mut self, delta: f32) {
        for board in &mut self.boards {
            board.speed[1] += 1_500.0 * delta;
            board.at[0] += board.speed[0] * delta;
            board.at[1] += board.speed[1] * delta;
            board.angle += board.spin * delta;

            // How far down it reaches, turned as it is.
            let (sin, cos) = board.angle.sin_cos();
            let reach = board.half[0] * sin.abs() + board.half[1] * cos.abs();
            let under = board.at[1] + reach - GROUND;
            if under > 0.0 {
                board.at[1] -= under;
                board.speed[1] = -0.32 * board.speed[1].max(0.0);
                board.speed[0] *= 0.72;
                // It comes to lie on its long side.
                let flat = (board.angle / PI).round() * PI;
                board.spin = board.spin * 0.45 + (flat - board.angle) * 5.0;
            }
        }
    }

    fn place(&self, since: f32) {
        // They fade before it starts over.
        let left = ((ROUND - FUSE - since) / 0.5).clamp(0.0, 1.0);
        let back = (self.time / 0.25).min(1.0);
        for board in &self.boards {
            let [x, y] = board.at;
            board
                .shape
                .set_position(x, y)
                .set_rotation(board.angle)
                .set_opacity(left.min(back));
            let wide = board.half[0].max(board.half[1]) * (1.0 + (GROUND - y) / 400.0);
            board
                .shadow
                .set_position(x, GROUND + 5.0)
                .set_scale(wide, wide)
                .set_opacity(left.min(back) / (1.0 + (GROUND - y) / 60.0));
        }
    }

    /// Smoke, sparks and light, `since` it went off.
    fn blow(&mut self, since: f32) {
        for puff in &self.puffs {
            let age = since / puff.life;
            if !(0.0..1.0).contains(&age) {
                puff.shape.set_visible(false);
                continue;
            }
            let out = ease(age * 1.4) * 0.55;
            let radius = puff.size * (0.35 + 0.95 * ease(age * 2.2)) * (1.0 - 0.5 * age * age);
            scallops(&mut self.path, &puff.lobes, radius, age);
            self.path.give_to(&puff.shape);
            let hot = mix(0xFFF0_A0FF, 0xFF7A_1EFF, age * 7.0);
            let color = mix(hot, mix(0x5C50_4EFF, 0x9A90_8AFF, age), age * 4.5 - 0.35);
            puff.shape
                .fill(color)
                .set_visible(true)
                .set_position(
                    puff.from[0] + puff.speed[0] * out,
                    puff.from[1] + puff.speed[1] * out - 60.0 * age * age,
                )
                .set_rotation(age * (puff.size - 56.0) * 0.03)
                .set_opacity((1.0 - age) * 3.0);
        }

        for spark in &self.sparks {
            let age = since / spark.life;
            if !(0.0..1.0).contains(&age) {
                spark.shape.set_visible(false);
                continue;
            }
            let (sin, cos) = spark.angle.sin_cos();
            let far = spark.speed * spark.life * ease(age) * 0.6;
            let drop = 260.0 * since * since;
            spark
                .shape
                .set_visible(true)
                .set_position(BOMB[0] + cos * far, BOMB[1] + sin * far + drop)
                .set_rotation(spark.angle + PI / 2.0)
                .set_scale(2.4 * (1.0 - age), 16.0 * (1.0 - age) + 1.0);
        }

        let flash = 1.0 - since / 0.32;
        self.flash.set_visible(since >= 0.0 && flash > 0.0);
        if since >= 0.0 && flash > 0.0 {
            let size = 120.0 + 330.0 * ease(1.0 - flash);
            self.flash.set_scale(size, size).set_opacity(flash);
        }
        let ring = 1.0 - since / 0.5;
        self.ring.set_visible(since >= 0.0 && ring > 0.0);
        if since >= 0.0 && ring > 0.0 {
            let size = 40.0 + 420.0 * ease(1.0 - ring);
            self.ring
                .clear()
                .ellipse(BOMB[0], BOMB[1], size, size * 0.92)
                .stroke(16.0 * ring, 0xFFE8_B080);
        }
    }

    fn shake(&self, since: f32) {
        let [scale, x, y] = self.fit;
        let much = if since < 0.0 {
            0.0
        } else {
            10.0 * (-since * 6.0).exp()
        };
        self.world.set_scale(scale, scale).set_position(
            x + scale * much * (since * 91.0).sin(),
            y + scale * much * (since * 73.0).cos(),
        );
    }
}

/// An outline of round lobes about the origin, that turn a little as it gets older.
fn scallops(path: &mut Path, lobes: &[f32; LOBES], radius: f32, age: f32) {
    let step = TAU / LOBES as f32;
    let dent = |nth: usize| {
        let (sin, cos) = (nth as f32 * step + age).sin_cos();
        let out = radius * 0.8 * (lobes[nth % LOBES] + lobes[(nth + LOBES - 1) % LOBES]) / 2.0;
        [out * cos, out * sin]
    };
    let [x, y] = dent(0);
    path.clear().move_to(x, y);
    for (nth, lobe) in lobes.iter().enumerate() {
        let (from, to) = (dent(nth), dent(nth + 1));
        let (sin, cos) = ((nth as f32 + 0.5) * step + age).sin_cos();
        let out = radius * lobe * 0.42;
        path.cubic_to(
            from[0] + out * cos * 1.1,
            from[1] + out * sin * 1.1,
            to[0] + out * cos * 1.1,
            to[1] + out * sin * 1.1,
            to[0],
            to[1],
        );
    }
    path.close();
}

export!(Explosion);
