//! A menu of games: the application names them, a tap picks one.
//!
//! The application sends `games:skimmer,treads` and hears `open:treads`.

use dotlottie_script::prelude::*;

const CARD: (f32, f32) = (560.0, 150.0);
const STEP: f32 = 190.0;
const ACCENTS: [u32; 4] = [0xFF3D81, 0x2ED3A0, 0xFFB347, 0x4DA3FF];
const STARS: usize = 60;

struct Card {
    name: String,
    group: Group,
    y: f32,
    /// From 0 to 1 as it is held down.
    press: f32,
}

struct Arcade {
    back: Shape,
    stars: Vec<Node>,
    /// Where each star is, and how fast it drifts and blinks.
    drifts: Vec<(f32, f32, f32)>,
    title: Group,
    cards: Vec<Card>,
    held: Option<usize>,
    clock: f32,
}

impl Arcade {
    fn lay_out(&mut self) {
        let port = stage::viewport();
        self.back
            .clear()
            .rect(port.x, port.y, port.width, port.height, 0.0)
            .fill_gradient(
                &Gradient::linear((0.0, port.y), (0.0, port.y + port.height))
                    .stop(0.0, Color::hex(0x0B0720))
                    .stop(0.6, Color::hex(0x1D0F45))
                    .stop(1.0, Color::hex(0x3A1458)),
            );
        let (width, _) = stage::size();
        let top = port.y + port.height * 0.16;
        self.title.at(width / 2.0, top);
        let first = top + 250.0;
        for (index, card) in self.cards.iter_mut().enumerate() {
            card.y = first + index as f32 * STEP;
        }
    }

    fn card_at(&self, x: f32, y: f32) -> Option<usize> {
        let (width, _) = stage::size();
        self.cards.iter().position(|card| {
            (x - width / 2.0).abs() < CARD.0 / 2.0 && (y - card.y).abs() < CARD.1 / 2.0
        })
    }

    fn list(&mut self, names: &str) {
        for card in self.cards.drain(..) {
            card.group.destroy_all();
        }
        for (index, name) in names.split(',').filter(|name| !name.is_empty()).enumerate() {
            let accent = Color::hex(ACCENTS[index % ACCENTS.len()]);
            let group = Group::new().add_to(stage::root());
            let (w, h) = CARD;
            Shape::new()
                .rect(-w / 2.0, -h / 2.0, w, h, 30.0)
                .fill(Color::hex(0x120B2E).alpha(0.86))
                .stroke(4.0, accent)
                .add_to(group);
            Shape::new()
                .circle(-w / 2.0 + 70.0, 0.0, 26.0)
                .fill(accent)
                .add_to(group);
            let mut arrow = Path::new();
            arrow.polygon(&[
                (-w / 2.0 + 62.0, -13.0),
                (-w / 2.0 + 84.0, 0.0),
                (-w / 2.0 + 62.0, 13.0),
            ]);
            Shape::new()
                .path(&arrow)
                .fill(Color::hex(0x120B2E))
                .add_to(group);
            Text::new(&name.to_uppercase())
                .size(62.0)
                .color(Color::WHITE)
                .italic(0.18)
                .align(0.0, 0.5)
                .at(-w / 2.0 + 130.0, 0.0)
                .add_to(group);
            self.cards.push(Card {
                name: name.to_owned(),
                group,
                y: 0.0,
                press: 0.0,
            });
        }
        self.lay_out();
    }
}

impl Script for Arcade {
    fn init() -> Self {
        let back = Shape::new().add_to(stage::root());
        let mut random = Random::new(7);
        let (mut stars, mut drifts) = (Vec::new(), Vec::new());
        for _ in 0..STARS {
            let size = random.range(1.5, 4.0);
            let star = Shape::new()
                .circle(0.0, 0.0, size)
                .fill(Color::hex(0xCFC4FF))
                .add_to(stage::root());
            stars.push(star.into());
            drifts.push((
                random.range(0.0, 1.0),
                random.range(0.0, 1.0),
                random.range(0.3, 1.0),
            ));
        }
        let title = Group::new().add_to(stage::root());
        Text::new("dotLottie")
            .size(40.0)
            .color(Color::hex(0xBFB4FF))
            .centered()
            .at(0.0, -84.0)
            .add_to(title);
        Text::new("ARCADE")
            .size(132.0)
            .color(Color::WHITE)
            .outline(5.0, Color::hex(0xFF3D81))
            .italic(0.2)
            .centered()
            .add_to(title);
        Text::new("every game here is one scripted .lottie")
            .size(26.0)
            .color(Color::hex(0xBFB4FF).alpha(0.8))
            .centered()
            .at(0.0, 104.0)
            .add_to(title);

        let mut arcade = Self {
            back,
            stars,
            drifts,
            title,
            cards: Vec::new(),
            held: None,
            clock: 0.0,
        };
        arcade.lay_out();
        arcade
    }

    fn update(&mut self, dt: f32) {
        self.clock += dt;
        let port = stage::viewport();
        let places: Vec<Transform> = self
            .drifts
            .iter()
            .map(|&(x, y, speed)| {
                let fall = (y + self.clock * speed * 0.02) % 1.0;
                let blink = 0.6 + 0.4 * (self.clock * speed * 3.0 + x * 40.0).sin();
                Transform::pose(
                    port.x + x * port.width,
                    port.y + fall * port.height,
                    0.0,
                    blink,
                )
            })
            .collect();
        stage::set_transforms(&self.stars, &places);

        let (width, _) = stage::size();
        for (index, card) in self.cards.iter_mut().enumerate() {
            let target = if self.held == Some(index) { 1.0 } else { 0.0 };
            card.press += (target - card.press) * (dt * 18.0).min(1.0);
            let float = (self.clock * 1.3 + index as f32 * 1.7).sin() * 5.0;
            card.group
                .pose(width / 2.0, card.y + float, 0.0, 1.0 - 0.06 * card.press);
        }
    }

    fn pointer(&mut self, pointer: Pointer) {
        match pointer.kind {
            PointerKind::Down => self.held = self.card_at(pointer.x, pointer.y),
            PointerKind::Up => {
                let lifted = self.card_at(pointer.x, pointer.y);
                if let Some(card) = self.held.take().filter(|&held| lifted == Some(held)) {
                    emit(&format!("open:{}", self.cards[card].name));
                }
            }
            _ => {}
        }
    }

    fn resize(&mut self, _width: f32, _height: f32) {
        self.lay_out();
    }

    fn message(&mut self, message: &str) {
        if let Some(names) = message.strip_prefix("games:") {
            self.list(names);
        }
    }
}

script!(Arcade);
