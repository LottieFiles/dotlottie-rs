//! A game: steer the jar to catch fireflies and dodge the embers.
//!
//! The application receives `score:<n>` when a round ends.

use dotlottie_script::prelude::*;

const DROPS: usize = 16;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Firefly,
    Ember,
}

struct Drop {
    node: Group,
    firefly: Shape,
    ember: Shape,
    kind: Kind,
    position: (f32, f32),
    speed: f32,
    sway: f32,
    falling: bool,
}

struct Game {
    size: (f32, f32),
    jar: Group,
    jar_x: f32,
    target_x: f32,
    drops: Vec<Drop>,
    hearts: Vec<Shape>,
    score_label: Text,
    banner: Text,
    hint: Text,
    flash: Shape,
    catch: Option<Sound>,
    random: Random,
    score: u32,
    lives: usize,
    until_next: f32,
    time: f32,
    hit: f32,
    over: bool,
    // -1, 0 or 1 while an arrow key is held.
    steer: f32,
}

fn glow(inner: Color, outer: Color, radius: f32) -> Gradient {
    Gradient::radial((0.0, 0.0), radius)
        .stop(0.0, inner)
        .stop(0.35, outer)
        .stop(1.0, outer.alpha(0.0))
}

impl Game {
    fn restart(&mut self) {
        self.score = 0;
        self.lives = self.hearts.len();
        self.until_next = 0.6;
        self.time = 0.0;
        self.over = false;
        for drop in &mut self.drops {
            drop.falling = false;
            drop.node.visible(false);
        }
        for heart in &self.hearts {
            heart.opacity(1.0);
        }
        self.banner.visible(false);
        self.hint.visible(false);
        self.score_label.set("0");
    }

    fn spawn(&mut self) {
        let Some(drop) = self.drops.iter_mut().find(|drop| !drop.falling) else {
            return;
        };
        let ember_odds = (0.2 + self.time * 0.01).min(0.5);
        drop.kind = if self.random.unit() < ember_odds {
            Kind::Ember
        } else {
            Kind::Firefly
        };
        drop.position = (self.random.range(40.0, self.size.0 - 40.0), -30.0);
        drop.speed = self.random.range(140.0, 220.0) + self.time * 4.0;
        drop.sway = self.random.range(0.0, core::f32::consts::TAU);
        drop.falling = true;
        drop.firefly.visible(drop.kind == Kind::Firefly);
        drop.ember.visible(drop.kind == Kind::Ember);
        drop.node.visible(true);
    }

    fn end(&mut self) {
        self.over = true;
        self.banner.visible(true);
        self.hint.visible(true);
        emit(&format!("score:{}", self.score));
    }
}

impl Script for Game {
    fn init() -> Self {
        let size = stage::size();
        let root = stage::root();
        let night = Gradient::linear((0.0, 0.0), (0.0, size.1))
            .stop(0.0, Color::hex(0x0B132B))
            .stop(1.0, Color::hex(0x1C2541));
        Shape::new()
            .rect(0.0, 0.0, size.0, size.1, 0.0)
            .fill_gradient(&night)
            .add_to(root);

        let mut random = Random::new(3);
        for _ in 0..40 {
            Shape::new()
                .circle(
                    random.range(0.0, size.0),
                    random.range(0.0, size.1 * 0.8),
                    random.range(0.6, 1.8),
                )
                .fill(Color::WHITE.alpha(random.range(0.2, 0.7)))
                .add_to(root);
        }

        let drops = (0..DROPS)
            .map(|_| {
                let firefly = Shape::new().circle(0.0, 0.0, 26.0).fill_gradient(&glow(
                    Color::hex(0xFFFDE4),
                    Color::hex(0xB8F2A1),
                    26.0,
                ));
                let ember = Shape::new().circle(0.0, 0.0, 22.0).fill_gradient(&glow(
                    Color::hex(0xFFD6A5),
                    Color::hex(0xE63946),
                    22.0,
                ));
                let node = Group::new()
                    .add(firefly)
                    .add(ember)
                    .blend(Blend::Add)
                    .visible(false)
                    .add_to(root);
                Drop {
                    node,
                    firefly,
                    ember,
                    kind: Kind::Firefly,
                    position: (0.0, 0.0),
                    speed: 0.0,
                    sway: 0.0,
                    falling: false,
                }
            })
            .collect();

        let mut glass = Path::new();
        glass
            .move_to(-46.0, -70.0)
            .line_to(-34.0, -58.0)
            .cubic_to((-64.0, -40.0), (-60.0, 40.0), (-36.0, 48.0))
            .line_to(36.0, 48.0)
            .cubic_to((60.0, 40.0), (64.0, -40.0), (34.0, -58.0))
            .line_to(46.0, -70.0);
        let jar = Group::new()
            .add(
                Shape::new()
                    .path(&glass)
                    .fill(Color::hex(0xA9D6E5).alpha(0.18))
                    .stroke(4.0, Color::hex(0xA9D6E5))
                    .cap(Cap::Round)
                    .join(Join::Round),
            )
            .add_to(root);

        let hearts = (0..3)
            .map(|index| {
                Shape::new()
                    .circle(size.0 - 30.0 - index as f32 * 30.0, 32.0, 9.0)
                    .fill(Color::hex(0xFF6B6B))
                    .add_to(root)
            })
            .collect();
        let score_label = Text::new("0")
            .size(40.0)
            .color(Color::WHITE)
            .at(24.0, 12.0)
            .add_to(root);
        let banner = Text::new("Lights out")
            .size(64.0)
            .color(Color::WHITE)
            .centered()
            .at(size.0 / 2.0, size.1 * 0.4)
            .add_to(root);
        let hint = Text::new("tap to play again")
            .size(24.0)
            .color(Color::hex(0xA9D6E5))
            .centered()
            .at(size.0 / 2.0, size.1 * 0.4 + 60.0)
            .add_to(root);
        let flash = Shape::new()
            .rect(0.0, 0.0, size.0, size.1, 0.0)
            .fill(Color::hex(0xE63946))
            .opacity(0.0)
            .add_to(root);

        let mut game = Self {
            size,
            jar,
            jar_x: size.0 / 2.0,
            target_x: size.0 / 2.0,
            drops,
            hearts,
            score_label,
            banner,
            hint,
            flash,
            catch: Sound::load("catch.mp3"),
            random,
            score: 0,
            lives: 0,
            until_next: 0.0,
            time: 0.0,
            hit: 0.0,
            over: false,
            steer: 0.0,
        };
        game.restart();
        game
    }

    fn update(&mut self, dt: f32) {
        let dt = dt.min(0.05);
        self.hit = (self.hit - dt * 3.0).max(0.0);
        self.flash.opacity(self.hit * 0.35);
        self.target_x = (self.target_x + self.steer * 520.0 * dt).clamp(50.0, self.size.0 - 50.0);
        self.jar_x += (self.target_x - self.jar_x) * (1.0 - (-14.0 * dt).exp());
        let jar_y = self.size.1 - 70.0;
        let lean = (self.target_x - self.jar_x) * 0.12;
        self.jar
            .pose(self.jar_x, jar_y, lean.clamp(-14.0, 14.0), 1.0);
        if self.over {
            return;
        }

        self.time += dt;
        self.until_next -= dt;
        if self.until_next <= 0.0 {
            self.spawn();
            self.until_next = (0.9 - self.time * 0.012).max(0.3);
        }

        let (mut caught, mut burned, mut missed) = (0, 0, 0);
        for drop in self.drops.iter_mut().filter(|drop| drop.falling) {
            drop.position.1 += drop.speed * dt;
            let x = drop.position.0 + (self.time * 2.0 + drop.sway).sin() * 18.0;
            let flicker = 1.0 + 0.12 * (self.time * 9.0 + drop.sway).sin();
            drop.node.pose(x, drop.position.1, 0.0, flicker);

            let in_mouth = (x - self.jar_x).abs() < 46.0
                && drop.position.1 > jar_y - 70.0
                && drop.position.1 < jar_y - 20.0;
            if in_mouth {
                match drop.kind {
                    Kind::Firefly => caught += 1,
                    Kind::Ember => burned += 1,
                }
            } else if drop.position.1 > self.size.1 + 30.0 {
                missed += (drop.kind == Kind::Firefly) as usize;
            } else {
                continue;
            }
            drop.falling = false;
            drop.node.visible(false);
        }

        if caught > 0 {
            self.score += caught;
            self.score_label.set(&format!("{}", self.score));
            if let Some(sound) = self.catch {
                sound.play();
            }
        }
        let lost = burned + missed;
        if lost > 0 {
            self.hit = 1.0;
            self.lives = self.lives.saturating_sub(lost);
            for (index, heart) in self.hearts.iter().enumerate() {
                heart.opacity(if index < self.lives { 1.0 } else { 0.2 });
            }
            if self.lives == 0 {
                self.end();
            }
        }
    }

    fn key(&mut self, key: Key) {
        self.steer(key);
        if self.over && key.down && matches!(key.name, " " | "Enter") {
            self.restart();
        }
    }

    fn pointer(&mut self, pointer: Pointer) {
        self.target_x = pointer.x.clamp(50.0, self.size.0 - 50.0);
        if self.over && pointer.kind == PointerKind::Down {
            self.restart();
        }
    }
}

impl Game {
    fn steer(&mut self, key: Key) {
        let direction = match key.name {
            "ArrowLeft" | "a" => -1.0,
            "ArrowRight" | "d" => 1.0,
            _ => return,
        };
        if key.down {
            self.steer = direction;
        } else if self.steer == direction {
            self.steer = 0.0;
        }
    }
}

script!(Game);
