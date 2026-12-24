//! What is said while it is played: how far it is, what to press, and how it went.

use dotlottie_script::{viewport, Cap, Gradient, Group, Join, Point, Shape, Size, Text};

use crate::{
    geo::{ease, smooth, P},
    stops, PX,
};

pub const INK: u32 = 0x1C10_26FF;
pub const PAPER: u32 = 0xFFF3_E2FF;
const DIM: u32 = 0xE8CD_C0FF;
const FIRE: u32 = 0xFFB8_5CFF;

/// What the canvas shows, and by how much signs are larger where all of the stage is small, as on
/// a phone that is held upright.
#[derive(Clone, Copy)]
pub struct Room {
    pub left: f32,
    pub top: f32,
    pub wide: f32,
    pub high: f32,
    pub large: f32,
}

impl Room {
    pub fn now(stage: Size) -> Self {
        let seen = viewport();
        let large = (seen.height / seen.width.max(1.0) * (stage.width / stage.height)).clamp(1.0, 2.2);

        Self { left: seen.x, top: seen.y, wide: seen.width, high: seen.height, large }
    }

    pub fn middle(&self) -> f32 {
        self.left + self.wide * 0.5
    }
}

/// A line that can be read before anything: under it is the same with an edge that is dark.
pub struct Line {
    pub node: Group,
    texts: [Text; 2],
}

impl Line {
    pub fn new(size: f32, color: u32, align: f32) -> Self {
        let node = Group::new();
        let texts = [INK, color].map(|color| {
            let text = Text::new();
            text.set_font("", size).fill(color).set_align(align, 0.5);
            node.add(&text);
            text
        });
        texts[0].set_outline(size * 0.10 + 1.4, INK).set_opacity(0.72);

        Self { node, texts }
    }

    pub fn space(self, by: f32) -> Self {
        self.texts.iter().for_each(|text| {
            text.set_spacing(by, 1.0);
        });

        self
    }

    pub fn say(&self, words: &str) {
        self.texts.iter().for_each(|text| {
            text.set_text(words);
        });
    }
}

/// A flame that is 34 high, about where it burns.
pub fn flame(shape: &Shape) {
    shape.move_to(0.0, -19.0).cubic_to(3.0, -9.0, 9.5, -3.0, 9.5, 5.5).cubic_to(9.5, 11.5, 5.0, 15.0, 0.0, 15.0);
    shape.cubic_to(-5.0, 15.0, -9.5, 11.5, -9.5, 5.5).cubic_to(-9.5, -1.0, -3.0, -8.0, 0.0, -19.0).close();
}

/// Dark across all that is seen, soft above and below: from `top` to `foot`.
pub fn band(top: f32, foot: f32, soft: [f32; 2], alpha: u32) -> Shape {
    let clear = INK & 0xFFFF_FF00;
    let gradient = Gradient::linear(Point::new(0.0, top), Point::new(0.0, foot));
    stops(&gradient, &[(0.0, clear), (soft[0], clear | alpha), (soft[1], clear | alpha), (1.0, clear)]);
    let shape = Shape::new();
    shape.rect(-3000.0, top, 6000.0, foot - top, 0.0).fill_gradient(&gradient);

    shape
}

/// What somebody has to learn.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Lesson {
    Gap,
    Low,
    Duct,
    Flip,
    Roll,
}

struct Pop {
    text: Line,
    at: P,
    age: f32,
}

struct Prompt {
    group: Group,
    cap: Shape,
    arrow: Shape,
    tap: Text,
    word: Line,
    seen: f32,
    says: Option<(Lesson, bool)>,
}

struct Card {
    group: Group,
    head: Line,
    under: Line,
    hint: Line,
    /// Each as it is not lit, and lit.
    flames: [[Shape; 2]; 3],
    /// How many are, and seconds since it was shown.
    count: usize,
    has_flames: bool,
    since: f32,
    is_shown: bool,
    seen: f32,
}

pub struct Signs {
    stage: Size,
    hud: Group,
    lamp: Shape,
    count: Line,
    way: [Shape; 4],
    way_at: f32,
    menu: Group,
    banner: [Line; 2],
    banner_age: f32,
    pops: Vec<Pop>,
    prompt: Prompt,
    card: Card,
    said: (usize, usize),
    bumps: f32,
    seen: f32,
}

const LONG: f32 = 400.0;

impl Signs {
    /// `world` is what the runner is in.
    pub fn new(stage: Size, over: &Group, world: &Group) -> Self {
        let hud = Group::new();
        let lamp = Shape::new();
        lamp.move_to(-6.0, -10.0).cubic_to(-12.0, -5.0, -12.0, 5.0, -6.0, 10.0).line_to(6.0, 10.0);
        lamp.cubic_to(12.0, 5.0, 12.0, -5.0, 6.0, -10.0).close().rect(-4.0, -13.5, 8.0, 2.4, 1.0).rect(-4.0, 11.2, 8.0, 2.4, 1.0);
        lamp.fill(FIRE).stroke(3.0, INK).set_stroke_first(true).set_position(42.0, 42.0);
        let count = Line::new(23.0, PAPER, 0.0);
        count.node.set_position(64.0, 42.0);
        // The way: all of it, what the dark has, where the runner is and the beacon.
        let way: [Shape; 4] = std::array::from_fn(|_| Shape::new());
        way[0].rect(0.0, -2.0, LONG, 4.0, 2.0).fill(0xFFF3_E2C8).stroke(2.0, 0x1C10_2690).set_stroke_first(true);
        way[1].rect(0.0, -3.5, 1.0, 7.0, 0.0).fill(INK);
        way[2].ellipse(0.0, 0.0, 7.0, 7.0).fill(FIRE).stroke(3.0, INK).set_stroke_first(true);
        flame(&way[3]);
        way[3].fill(0xFFF3_E2C0).stroke(3.0, INK).set_stroke_first(true);
        let menu = Group::new();
        let plate = Shape::new();
        plate.ellipse(0.0, 0.0, 20.0, 20.0).fill(0x1C10_2670);
        let string = Shape::new();
        string.move_to(-12.0, -5.0).cubic_to(-5.0, 1.0, 5.0, 1.0, 12.0, -5.0).stroke(1.6, PAPER).set_stroke_style(Cap::Round, Join::Round, 4.0);
        let globes = Shape::new();
        for (x, y) in [(-7.5, 3.0), (0.0, 5.5), (7.5, 3.0)] {
            globes.ellipse(x, y, 2.9, 3.6);
        }
        globes.fill(FIRE);
        menu.add(&plate).add(&string).add(&globes);
        hud.add(&lamp).add(&count.node).add(&menu);
        way.iter().for_each(|part| {
            hud.add(part);
        });
        let banner = [Line::new(34.0, PAPER, 0.5), Line::new(15.0, DIM, 0.5).space(1.3)];
        over.add(&hud).add(&banner[0].node).add(&banner[1].node);

        let pops = (0..5)
            .map(|_| {
                let text = Line::new(19.0, PAPER, 0.5);
                text.node.set_visible(false);
                world.add(&text.node);

                Pop { text, at: P::ZERO, age: 9.0 }
            })
            .collect();

        let group = Group::new();
        let cap = Shape::new();
        cap.rect(-21.0, -21.0, 42.0, 42.0, 9.0).fill(PAPER).stroke(3.0, INK).set_stroke_first(true);
        let arrow = Shape::new();
        arrow.move_to(0.0, -11.0).line_to(10.0, 1.0).line_to(3.6, 1.0).line_to(3.6, 11.0).line_to(-3.6, 11.0).line_to(-3.6, 1.0).line_to(-10.0, 1.0).close();
        arrow.fill(INK);
        let tap = Text::new();
        tap.set_font("", 15.0).fill(INK).set_align(0.5, 0.5).set_text("TAP");
        let word = Line::new(18.0, PAPER, 0.5);
        word.node.set_position(0.0, 38.0);
        group.add(&cap).add(&arrow).add(&tap).add(&word.node).set_visible(false);
        world.add(&group);
        let prompt = Prompt { group, cap, arrow, tap, word, seen: 0.0, says: None };

        let group = Group::new();
        let shade = band(-150.0, 900.0, [0.12, 0.99], 0xD8);
        let [head, under, hint] = [(36.0, PAPER), (17.0, DIM), (15.0, PAPER)].map(|(size, color)| Line::new(size, color, 0.5));
        group.add(&shade).add(&head.node).add(&under.node).add(&hint.node);
        let flames = std::array::from_fn(|nth| {
            [0xFFF3_E22Cu32, 0xFFC0_62FF].map(|color| {
                let shape = Shape::new();
                flame(&shape);
                shape.fill(color).set_position((nth as f32 - 1.0) * 46.0, -122.0);
                group.add(&shape);
                shape
            })
        });
        group.set_visible(false);
        over.add(&group);
        let card = Card { group, head, under, hint, flames, count: 0, has_flames: false, since: 0.0, is_shown: false, seen: 0.0 };

        Self { stage, hud, lamp, count, way, way_at: 0.0, menu, banner, banner_age: 9.0, pops, prompt, card, said: (99, 0), bumps: 0.0, seen: 0.0 }
    }

    /// The name of a level, as it begins.
    pub fn announce(&mut self, name: &str, under: &str) {
        self.banner[0].say(name);
        self.banner[1].say(under);
        self.banner_age = 0.0;
        self.said = (99, 0);
        self.pops.iter_mut().for_each(|pop| pop.age = 9.0);
    }

    pub fn pop(&mut self, at: P, says: &str) {
        let Some(pop) = self.pops.iter_mut().max_by(|one, other| one.age.total_cmp(&other.age)) else { return };
        pop.text.say(says);
        (pop.at, pop.age) = (at, 0.0);
    }

    /// Who taps with a finger is told so.
    pub fn show(&mut self, head: &str, under: &str, hint: &str, flames: Option<usize>) {
        self.card.head.say(head);
        self.card.under.say(under);
        self.card.hint.say(hint);
        (self.card.count, self.card.has_flames) = (flames.unwrap_or(0), flames.is_some());
        (self.card.is_shown, self.card.since) = (true, 0.0);
        for (line, y) in [&self.card.head, &self.card.under, &self.card.hint].into_iter().zip([-82.0, -50.0, -20.0]) {
            line.node.set_position(0.0, y);
        }
    }

    pub fn close(&mut self) {
        self.card.is_shown = false;
    }

    /// How many flames caught since the last frame, for a sound to each.
    pub fn catches(&self, delta: f32) -> bool {
        let is_new = |nth: usize| {
            let at = 0.45 + 0.4 * nth as f32;

            self.card.since >= at && self.card.since - delta < at
        };

        self.card.is_shown && self.card.has_flames && (0..self.card.count).any(is_new)
    }

    /// Whether the way to the levels is tapped there.
    pub fn is_menu(&self, at: Point) -> bool {
        let room = Room::now(self.stage);
        let far = 74.0 * room.large;

        self.seen > 0.5 && at.x > room.left + room.wide - far && at.y < room.top + far
    }

    /// What is to be pressed, and where: `None` for nothing.
    pub fn ask(&mut self, what: Option<(Lesson, P)>, is_touch: bool, delta: f32, time: f32) {
        let prompt = &mut self.prompt;
        ease(&mut prompt.seen, if what.is_some() { 1.0 } else { 0.0 }, 14.0, delta);
        prompt.group.set_visible(prompt.seen > 0.02).set_opacity(prompt.seen);
        let Some((lesson, at)) = what else { return };
        if prompt.says != Some((lesson, is_touch)) {
            prompt.says = Some((lesson, is_touch));
            let is_down = matches!(lesson, Lesson::Duct | Lesson::Roll);
            let is_tap = is_touch && !is_down;
            prompt.arrow.set_visible(!is_tap).set_rotation(if is_down { std::f32::consts::PI } else { 0.0 });
            prompt.tap.set_visible(is_tap);
            prompt.cap.clear().rect(-21.0, -21.0, 42.0, 42.0, if is_touch { 21.0 } else { 9.0 });
            prompt.word.say(match (lesson, is_touch) {
                (Lesson::Gap | Lesson::Low, _) => "jump",
                (Lesson::Duct, false) => "slide",
                (Lesson::Duct, true) => "swipe down",
                (Lesson::Flip, _) => "again: flip",
                (Lesson::Roll, false) => "roll as you land",
                (Lesson::Roll, true) => "swipe: roll",
            });
        }
        let size = Room::now(self.stage).large * (1.0 + 0.07 * (time * 9.0).sin()) * 0.86;
        prompt.group.set_position(at.x * PX, at.y * PX).set_scale(size, size);
    }

    /// `way` is how far the dark and the runner are, of all.
    pub fn see(&mut self, delta: f32, time: f32, is_played: bool, lit: (usize, usize), way: [f32; 2]) {
        let room = Room::now(self.stage);
        let large = room.large;
        ease(&mut self.seen, if is_played { 1.0 } else { 0.0 }, 6.0, delta);
        self.hud.set_visible(self.seen > 0.01).set_opacity(self.seen);
        self.hud.set_position(room.left, room.top).set_scale(large, large);
        if lit != self.said {
            if lit.0 > self.said.0 {
                self.bumps = 1.0;
            }
            self.said = lit;
            self.count.say(&format!("{} / {}", lit.0, lit.1));
        }
        ease(&mut self.bumps, 0.0, 7.0, delta);
        self.lamp.set_scale(1.0 + 0.4 * self.bumps, 1.0 + 0.4 * self.bumps);
        let wide = room.wide / large;
        self.menu.set_position(wide - 40.0, 42.0);
        let long = LONG.min(wide - 268.0);
        let left = (wide - long) * 0.5 + if long < LONG { 28.0 } else { 0.0 };
        ease(&mut self.way_at, way[1], 12.0, delta);
        self.way[0].set_position(left, 42.0).set_scale(long / LONG, 1.0);
        self.way[1].set_position(left, 42.0).set_scale((long * way[0].clamp(0.0, 1.0)).max(0.01), 1.0);
        self.way[2].set_position(left + long * self.way_at.clamp(0.0, 1.0), 42.0);
        self.way[3].set_position(left + long, 40.0).set_scale(0.72, 0.72 + 0.03 * (time * 8.0).sin());

        self.banner_age += delta;
        let seen = smooth(0.1, 0.5, self.banner_age) * smooth(2.6, 2.0, self.banner_age);
        for (text, y) in self.banner.iter().zip([122.0, 152.0]) {
            text.node.set_visible(seen > 0.01).set_opacity(seen);
            text.node.set_position(room.middle(), room.top + y * large).set_scale(large, large);
        }
        for pop in &mut self.pops {
            pop.age += delta;
            let seen = smooth(0.0, 0.08, pop.age) * smooth(1.1, 0.7, pop.age);
            pop.text.node.set_visible(seen > 0.01).set_opacity(seen);
            let up = 0.75 * (1.0 - (-pop.age * 3.0).exp());
            let size = large * (0.8 + 0.2 * smooth(0.0, 0.14, pop.age)) * 0.86;
            pop.text.node.set_position(pop.at.x * PX, (pop.at.y - up) * PX).set_scale(size, size);
        }

        let card = &mut self.card;
        card.since += delta;
        ease(&mut card.seen, if card.is_shown { 1.0 } else { 0.0 }, if card.is_shown { 7.0 } else { 16.0 }, delta);
        card.group.set_visible(card.seen > 0.01).set_opacity(card.seen);
        card.group.set_position(room.middle(), room.top + room.high).set_scale(large, large);
        card.hint.node.set_opacity(0.62 + 0.38 * (time * 4.0).sin().abs());
        for (nth, [dull, lit]) in card.flames.iter().enumerate() {
            dull.set_visible(card.has_flames);
            let at = card.since - 0.45 - 0.4 * nth as f32;
            let is_lit = card.has_flames && nth < card.count && at > 0.0;
            lit.set_visible(is_lit);
            if is_lit {
                let size = 1.0 + 0.9 * (-at * 7.0).exp() + 0.03 * (time * 11.0 + nth as f32 * 2.0).sin();
                lit.set_scale(size, size * (1.0 + 0.05 * (time * 9.0 + nth as f32).sin()));
            }
        }
    }
}
