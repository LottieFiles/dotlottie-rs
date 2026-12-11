//! Procedural art: a garden that grows from a seed. Tap to plant another one.

use dotlottie_script::prelude::*;

const FLOWERS: usize = 9;
const PETALS: usize = 9;

struct Flower {
    plant: Group,
    stem: Shape,
    leaves: [Shape; 2],
    head: Group,
    base: (f32, f32),
    tall: f32,
    delay: f32,
    sway: f32,
    phase: f32,
}

struct Garden {
    plot: Group,
    flowers: Vec<Flower>,
    random: Random,
    time: f32,
}

fn ease_out_back(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * t * t * t + 1.7 * t * t
}

fn ease_out(t: f32) -> f32 {
    let t = 1.0 - t.clamp(0.0, 1.0);
    1.0 - t * t * t
}

impl Garden {
    fn backdrop(width: f32, height: f32) {
        let sky = Gradient::linear((0.0, 0.0), (0.0, height))
            .stop(0.0, Color::hex(0x1B1B3A))
            .stop(0.6, Color::hex(0x693668))
            .stop(1.0, Color::hex(0xF2A65A));
        Shape::new()
            .rect(0.0, 0.0, width, height, 0.0)
            .fill_gradient(&sky)
            .add_to(stage::root());
        let ground = Gradient::linear((0.0, height * 0.82), (0.0, height))
            .stop(0.0, Color::hex(0x2D4739))
            .stop(1.0, Color::hex(0x16261F));
        let mut hill = Path::new();
        hill.move_to(0.0, height * 0.88)
            .quad_to((width * 0.3, height * 0.78), (width * 0.6, height * 0.86))
            .quad_to((width * 0.85, height * 0.92), (width, height * 0.84))
            .line_to(width, height)
            .line_to(0.0, height)
            .close();
        Shape::new()
            .path(&hill)
            .fill_gradient(&ground)
            .add_to(stage::root());
    }

    fn plant(&mut self) {
        self.flowers.clear();
        self.plot.destroy_all();
        self.plot = Group::new().add_to(stage::root());

        let (width, height) = stage::size();
        let random = &mut self.random;
        for index in 0..FLOWERS {
            let slot = (index as f32 + 0.5) / FLOWERS as f32;
            let x = width * (slot + random.range(-0.03, 0.03));
            let base = (x, height * random.range(0.86, 0.9));
            let tall = height * random.range(0.25, 0.55);
            let bend = random.range(-40.0, 40.0);
            let hue = random.range(0.0, 360.0);

            let mut curve = Path::new();
            curve.move_to(0.0, 0.0).cubic_to(
                (bend, -tall * 0.35),
                (-bend, -tall * 0.7),
                (0.0, -tall),
            );
            let stem = Shape::new()
                .path(&curve)
                .stroke(5.0, Color::hex(0x4F9D69))
                .cap(Cap::Round)
                .trim(0.0, 0.0);

            let leaves = [1.0f32, -1.0].map(|side: f32| {
                let mut leaf = Path::new();
                leaf.move_to(0.0, 0.0)
                    .quad_to((side * 22.0, -14.0), (side * 44.0, -4.0))
                    .quad_to((side * 20.0, 6.0), (0.0, 0.0))
                    .close();
                Shape::new().path(&leaf).fill(Color::hex(0x3E8A5A)).pose(
                    0.0,
                    -tall * (0.3 + 0.15 * side),
                    0.0,
                    0.0,
                )
            });

            let head = Group::new();
            let reach = random.range(26.0, 44.0);
            let petal = Gradient::linear((0.0, 0.0), (0.0, -reach))
                .stop(0.0, Color::hsl(hue, 0.9, 0.45))
                .stop(1.0, Color::hsl(hue + 30.0, 0.95, 0.72));
            for turn in 0..PETALS {
                Shape::new()
                    .ellipse(0.0, -reach * 0.55, reach * 0.24, reach * 0.5)
                    .fill_gradient(&petal)
                    .transform(Transform::rotate(turn as f32 * 360.0 / PETALS as f32))
                    .add_to(head);
            }
            Shape::new()
                .circle(0.0, 0.0, reach * 0.26)
                .fill(Color::hsl(hue + 180.0, 0.8, 0.7))
                .add_to(head);

            let plant = Group::new()
                .add(stem)
                .add(leaves[0])
                .add(leaves[1])
                .add(head)
                .at(base.0, base.1)
                .add_to(self.plot);
            head.pose(0.0, -tall, 0.0, 0.0);

            self.flowers.push(Flower {
                plant,
                stem,
                leaves,
                head,
                base,
                tall,
                delay: index as f32 * 0.12 + random.range(0.0, 0.2),
                sway: random.range(1.5, 4.0),
                phase: random.range(0.0, core::f32::consts::TAU),
            });
        }
        self.time = 0.0;
    }
}

impl Script for Garden {
    fn init() -> Self {
        let (width, height) = stage::size();
        Self::backdrop(width, height);
        let mut garden = Self {
            plot: Group::new(),
            flowers: Vec::new(),
            random: Random::new(7),
            time: 0.0,
        };
        garden.plant();
        garden
    }

    fn update(&mut self, dt: f32) {
        self.time += dt;
        for flower in &self.flowers {
            let grown = ((self.time - flower.delay) / 1.4).clamp(0.0, 1.0);
            flower.stem.trim(0.0, ease_out(grown));
            let leaf = ease_out_back((grown - 0.35) / 0.3);
            for (shape, up) in flower.leaves.iter().zip([0.45, 0.15]) {
                shape.pose(0.0, -flower.tall * up, 0.0, leaf);
            }
            let bloom = ease_out_back((grown - 0.75) / 0.25);
            flower.head.pose(0.0, -flower.tall, self.time * 12.0, bloom);
            let lean = (self.time * 1.3 + flower.phase).sin() * flower.sway * grown;
            flower.plant.pose(flower.base.0, flower.base.1, lean, 1.0);
        }
    }

    fn pointer(&mut self, pointer: Pointer) {
        if pointer.kind == PointerKind::Down {
            self.random = Random::new(self.random.next_u32());
            self.plant();
        }
    }
}

script!(Garden);
