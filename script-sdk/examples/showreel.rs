//! Composition: the animations of one .lottie arranged, timed and directed by
//! a script. Written for a file of emoji animations; tap one to put it at the
//! center.

use dotlottie_script::prelude::*;

const CAST: [&str; 6] = ["cool", "party", "star-eyes", "wink", "laughing", "melting"];

struct Member {
    animation: Animation,
    size: f32,
    scale: f32,
}

struct Showreel {
    center: (f32, f32),
    reach: f32,
    members: Vec<Member>,
    star: usize,
    spotlight: Shape,
    caption: Text,
    time: f32,
    pop: f32,
}

impl Showreel {
    fn feature(&mut self, star: usize) {
        self.star = star;
        self.pop = 1.0;
        self.caption.set(CAST[star % CAST.len()]);
        for (index, member) in self.members.iter().enumerate() {
            // The star plays at full speed; the ring idles in slow motion.
            member
                .animation
                .speed(if index == star { 1.0 } else { 0.35 });
        }
    }
}

impl Script for Showreel {
    fn init() -> Self {
        let (width, height) = stage::size();
        let root = stage::root();
        Animation::main().visible(false);

        let stage_light = Gradient::radial((width / 2.0, height / 2.0), width * 0.7)
            .stop(0.0, Color::hex(0x3A0CA3))
            .stop(1.0, Color::hex(0x10002B));
        Shape::new()
            .rect(0.0, 0.0, width, height, 0.0)
            .fill_gradient(&stage_light)
            .add_to(root);
        let spotlight = Shape::new()
            .circle(0.0, 0.0, width * 0.24)
            .fill(Color::WHITE.alpha(0.12))
            .at(width / 2.0, height / 2.0)
            .add_to(root);

        let members = CAST
            .iter()
            .filter_map(|id| Animation::load(id))
            .enumerate()
            .map(|(index, animation)| {
                animation
                    .looping(true)
                    .set_progress(index as f32 / CAST.len() as f32)
                    .play()
                    .add_to(root);
                Member {
                    animation,
                    size: animation.size().0.max(1.0),
                    scale: 0.0,
                }
            })
            .collect();
        let caption = Text::new("")
            .size(height * 0.06)
            .color(Color::WHITE)
            .centered()
            .at(width / 2.0, height * 0.93)
            .add_to(root);

        let mut showreel = Self {
            center: (width / 2.0, height / 2.0),
            reach: width * 0.36,
            members,
            star: 0,
            spotlight,
            caption,
            time: 0.0,
            pop: 0.0,
        };
        if !showreel.members.is_empty() {
            showreel.feature(0);
        }
        showreel
    }

    fn update(&mut self, dt: f32) {
        self.time += dt;
        self.pop = (self.pop - dt * 2.5).max(0.0);
        let ease = 1.0 - (-7.0 * dt).exp();
        let count = self.members.len().max(2) as f32 - 1.0;
        let mut seat = 0.0;
        for (index, member) in self.members.iter_mut().enumerate() {
            let (x, y, wanted) = if index == self.star {
                (self.center.0, self.center.1, 0.42 + 0.1 * self.pop)
            } else {
                let turn = self.time * 0.25 + seat / count * core::f32::consts::TAU;
                seat += 1.0;
                (
                    self.center.0 + turn.cos() * self.reach,
                    self.center.1 + turn.sin() * self.reach,
                    0.17,
                )
            };
            member.scale += (wanted - member.scale) * ease;
            // An animation is drawn from its top left corner: place its middle.
            let side = self.center.0 * 2.0 * member.scale;
            let scale = side / member.size;
            member.animation.transform(
                Transform::scale(scale, scale)
                    .then(Transform::translate(x - side / 2.0, y - side / 2.0)),
            );
        }
        self.spotlight
            .pose(self.center.0, self.center.1, 0.0, 1.0 + 0.3 * self.pop);
    }

    fn animation(&mut self, animation: Animation, event: AnimationEvent) {
        // The star takes a bow every time it finishes a pass.
        let star = self.members.get(self.star).map(|member| member.animation);
        if star == Some(animation) && matches!(event, AnimationEvent::Loop(_)) {
            self.pop = 1.0;
        }
    }

    fn pointer(&mut self, pointer: Pointer) {
        if pointer.kind != PointerKind::Down {
            return;
        }
        let tapped = self
            .members
            .iter()
            .position(|member| member.animation.contains(pointer.x, pointer.y));
        if let Some(index) = tapped {
            self.feature(index);
        }
    }
}

script!(Showreel);
