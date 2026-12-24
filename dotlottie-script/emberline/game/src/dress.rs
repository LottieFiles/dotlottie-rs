//! What moves by itself on the roofs: lanterns on their strings, sheets on their lines, glass,
//! birds, and the ropes of the bridges.

use dotlottie_script::{Gradient, Group, Path, Point, Random, Shape};
use emberline_core::level::{Hour, Thing};

use crate::{
    cloth::smooth_line,
    course::{Course, Rope},
    figure::{At, POINTS},
    geo::{mix, p, smooth, P},
    glow::light,
    hue::Hue,
    physics::{Physics, STEP},
    stops, PX,
};

/// A metre further back is so much further to the right and up.
const LEAN: P = p(0.16, -0.15);

const IRON: u32 = 0x2417_2AFF;

#[derive(Clone, Copy)]
struct Knot {
    was: P,
    at: P,
}

impl Knot {
    fn fall(&mut self, push: P) {
        let to = self.at + (self.at - self.was) * 0.988 + push * (STEP * STEP);
        (self.was, self.at) = (self.at, to);
    }
}

pub enum Event {
    Broke(P),
    Flew(P),
    Rustled,
}

struct Lantern {
    on: usize,
    /// How it hangs, from straight down, and how fast that changes.
    turn: [f32; 2],
    /// How bright it is.
    light: f32,
    bright: Shape,
    group: Group,
    glow: Shape,
}

/// Two poles, a rope and lanterns.
struct Strung {
    rope: Vec<Knot>,
    every: f32,
    lanterns: Vec<Lantern>,
    line: Shape,
    poles: Shape,
}

const PAPERS: [[u32; 2]; 4] = [[0x6E3A_36FF, 0xFF9A_3CFF], [0x5C40_48FF, 0xFFC2_62FF], [0x6A2F_38FF, 0xFF6F_3EFF], [0x5A44_3CFF, 0xFFB0_4AFF]];

impl Strung {
    fn new(from: &Rope, iron: u32, behind: &Group, seed: usize) -> Self {
        let rope: Vec<_> = from.knots().into_iter().map(|at| Knot { was: at, at }).collect();
        let count = rope.len() - 1;
        let every = (from.poles[1] - from.poles[0]).length() * 1.035 / count as f32;
        let poles = Shape::new();
        for at in from.poles {
            let (x, y, high) = (at.x * PX, at.y * PX, from.high);
            poles.rect(x - 2.6, y - (high + 0.1) * PX, 5.2, (high + 0.1) * PX, 1.5);
            poles.rect(x - 9.0, y - 5.0, 18.0, 6.0, 2.0);
            poles.ellipse(x, y - (high + 0.13) * PX, 4.6, 4.6);
        }
        poles.fill(iron);
        let line = Shape::new();
        line.stroke(1.9, iron);
        behind.add(&poles).add(&line);
        let halo = light(1.5 * PX, 0xFF9A_40FF, 0x8C);
        let lanterns = Rope::hung(rope.len())
            .enumerate()
            .map(|(nth, on)| {
                let glow = halo.duplicate();
                glow.set_visible(false);
                let (group, [_, bright]) = paper(seed + nth);
                behind.add(&glow).add(&group);

                Lantern { on, turn: [0.0; 2], light: 0.0, bright, group, glow }
            })
            .collect();

        Self { rope, every, lanterns, line, poles }
    }

    fn step(&mut self, from: &Rope, body: P, speed: P, time: f32) {
        let last = self.rope.len() - 1;
        for knot in &mut self.rope[1..last] {
            let near = (1.0 - ((knot.at.x - body.x) / 1.1).abs()).max(0.0) * (1.0 - ((knot.at.y - body.y) / 2.4).abs()).max(0.0);
            let sway = p((time * 1.3 + knot.at.x * 0.7).sin() * 0.7 - 0.5, 0.0);
            knot.fall(p(0.0, 9.0) + sway + speed * (near * 5.0));
        }
        for _ in 0..6 {
            for nth in 1..=last {
                let (one, other) = (self.rope[nth - 1].at, self.rope[nth].at);
                let way = other - one;
                let off = way * ((way.length() - self.every).max(0.0) / way.length().max(1e-4) * 0.5);
                if nth > 1 {
                    self.rope[nth - 1].at += off;
                }
                if nth < last {
                    self.rope[nth].at -= off;
                }
            }
        }
        for (lantern, lamp) in self.lanterns.iter_mut().zip(&from.lamps) {
            let knot = self.rope[lantern.on];
            let pull = (knot.at - knot.was) * (1.0 / STEP);
            let near = (1.0 - ((knot.at.x - body.x) / 0.9).abs()).max(0.0);
            let [turn, fast] = &mut lantern.turn;
            *fast += (-26.0 * turn.sin() - 1.3 * *fast - speed.x * near * 5.0 - pull.x * 2.0) * STEP;
            *turn += *fast * STEP;
            let to = if lamp.is_lit { 1.0 } else { 0.0 };
            // It flares as it catches.
            lantern.light += (to * (1.0 + 0.9 * (-lantern.light * 3.0).exp()) - lantern.light) * (6.0 * STEP);
        }
    }

    fn draw(&self, path: &mut Path, t: f32, time: f32) {
        path.clear();
        smooth_line(path, self.rope.iter().map(|knot| knot.was.lerp(knot.at, t)), true);
        path.give_to(&self.line);
        for lantern in &self.lanterns {
            let knot = self.rope[lantern.on];
            let at = knot.was.lerp(knot.at, t) * PX;
            lantern.group.set_position(at.x, at.y).set_rotation(lantern.turn[0]);
            let flicker = 1.0 + 0.05 * (time * 11.0 + knot.at.x * 7.0).sin() + 0.04 * (time * 17.3 + knot.at.x).sin();
            let light = (lantern.light * flicker).max(0.0);
            lantern.bright.set_opacity(light.min(1.0));
            lantern.glow.set_visible(light > 0.02);
            if light > 0.02 {
                let middle = P { x: at.x, y: at.y } + p(0.0, 27.0).turned(lantern.turn[0]);
                lantern.glow.set_position(middle.x, middle.y).set_scale(0.6 + 0.4 * light, 0.6 + 0.4 * light).set_opacity(light.min(1.0));
            }
        }
    }

    fn take(&self) {
        self.line.detach();
        self.poles.detach();
        for lantern in &self.lanterns {
            lantern.group.detach();
            lantern.glow.detach();
        }
    }
}

/// A lantern of paper that hangs from where it is, and its two papers: dull, and lit over it.
pub fn paper(seed: usize) -> (Group, [Shape; 2]) {
    let [dull, bright] = PAPERS[seed % PAPERS.len()];
    let group = Group::new();
    let high = [15.0, 12.0, 17.0][seed % 3];
    let wide = [11.0, 13.5, 9.5][seed % 3];
    let paper = [dull, bright].map(|color| {
        let shape = Shape::new();
        globe(&shape, wide, high);
        shape.fill(color);
        shape
    });
    let middle = Point::new(0.0, 12.0 + high * 1.1);
    let light = Gradient::radial(middle, high * 1.35, middle, 0.0);
    stops(&light, &[(0.0, 0xFFF6_D8FF), (0.45, bright), (1.0, 0xD850_2AFF)]);
    paper[1].fill_gradient(&light);
    paper[1].set_opacity(0.0);
    let caps = Shape::new();
    caps.rect(-5.0, 9.0, 10.0, 3.4, 1.0).rect(-4.4, 11.0 + 2.0 * high, 8.8, 3.2, 1.0);
    caps.rect(-0.7, 0.0, 1.4, 10.0, 0.0).rect(-0.6, 14.0 + 2.0 * high, 1.2, 9.0, 0.0);
    caps.fill(IRON);
    let ribs = Shape::new();
    for rib in 1..5 {
        let t = rib as f32 / 5.0;
        let half = wide * (1.0 - (2.0 * t - 1.0) * (2.0 * t - 1.0)).sqrt();
        ribs.rect(-half, 12.0 + 2.0 * high * t, 2.0 * half, 0.9, 0.0);
    }
    ribs.fill(0x3A17_1C50);
    group.add(&paper[0]).add(&paper[1]).add(&ribs).add(&caps);

    (group, paper)
}

fn globe(shape: &Shape, wide: f32, high: f32) {
    let (top, foot, middle) = (12.0, 12.0 + 2.0 * high, 12.0 + high);
    shape.move_to(-4.5, top);
    shape.cubic_to(-wide * 0.9, top + high * 0.16, -wide, middle - high * 0.4, -wide, middle);
    shape.cubic_to(-wide, middle + high * 0.4, -wide * 0.9, foot - high * 0.16, -4.5, foot);
    shape.line_to(4.5, foot);
    shape.cubic_to(wide * 0.9, foot - high * 0.16, wide, middle + high * 0.4, wide, middle);
    shape.cubic_to(wide, middle - high * 0.4, wide * 0.9, top + high * 0.16, 4.5, top);
    shape.close();
}

const ACROSS: usize = 8;
const DOWN: usize = 8;

/// A sheet that the sun shines through. It hangs before the runner, who is seen as a shadow
/// on it.
struct Sheet {
    /// Where each knot was, is, and how far it is to the front, with that a step before.
    knots: [[(P, P, f32, f32); DOWN]; ACROSS],
    size: P,
    cloth: Shape,
    folds: [Shape; ACROSS - 1],
    hem: Shape,
    rustled: f32,
}

impl Sheet {
    fn new(corner: P, size: P, [color, hem]: [u32; 2], before: &Group) -> Self {
        let edge = hem;
        let knots = std::array::from_fn(|x| {
            std::array::from_fn(|y| {
                let at = corner + p(size.x * x as f32 / (ACROSS - 1) as f32, size.y * y as f32 / (DOWN - 1) as f32);
                (at, at, 0.0, 0.0)
            })
        });
        let cloth = Shape::new();
        cloth.fill(color);
        before.add(&cloth);
        let folds = std::array::from_fn(|_| {
            let shape = Shape::new();
            shape.fill(0x6A2A_30FF);
            before.add(&shape);
            shape
        });
        let hem = Shape::new();
        hem.stroke(1.6, edge);
        before.add(&hem);

        Self { knots, size, cloth, folds, hem, rustled: 0.0 }
    }

    fn step(&mut self, points: &[P; POINTS], speed: P, time: f32, told: &mut Vec<Event>) {
        let every = p(self.size.x / (ACROSS - 1) as f32, self.size.y / (DOWN - 1) as f32);
        self.rustled -= STEP;
        let body = points[At::Chest as usize];
        for (x, column) in self.knots.iter_mut().enumerate() {
            for (y, (was, at, out, out_was)) in column.iter_mut().enumerate().skip(1) {
                let t = y as f32 / (DOWN - 1) as f32;
                let phase = x as f32 * 0.55 + at.x * 0.9;
                let wind = p(-0.9 + 0.8 * (time * 1.9 + phase).sin(), 0.0) * t;
                // What runs behind it pushes it out and drags it along.
                let near = points[..At::LeftHip as usize].iter().chain(&points[At::LeftKnee as usize..]);
                let near = near.map(|point| (1.0 - (*point - *at).length() / 0.36).max(0.0)).fold(0.0, f32::max);
                let wake = (1.0 - (body - *at).length() / 1.5).max(0.0);
                let push = wind + speed * (wake * 2.6) + p(0.0, 9.5);
                let to = *at + (*at - *was) * 0.975 + push * (STEP * STEP);
                (*was, *at) = (*at, to);
                let force = 5.5 * (time * 2.6 - y as f32 * 0.5 + phase * 1.3).sin() * t + near * 60.0 + wake * 14.0 * (time * 19.0 + phase * 4.0).sin() - *out * 26.0;
                let next = *out + (*out - *out_was) * 0.965 + force * STEP * STEP;
                (*out_was, *out) = (*out, next.clamp(-0.7, 0.7));
                if near > 0.3 && self.rustled < 0.0 {
                    self.rustled = 1.6;
                    told.push(Event::Rustled);
                }
            }
        }
        for _ in 0..5 {
            for x in 0..ACROSS {
                for y in 0..DOWN {
                    if y > 0 {
                        self.pull([x, y - 1], [x, y], every.y, y == 1);
                    }
                    if x > 0 && y > 0 {
                        self.pull([x - 1, y], [x, y], every.x, false);
                    }
                }
            }
        }
    }

    fn pull(&mut self, one: [usize; 2], other: [usize; 2], long: f32, is_held: bool) {
        let (a, b) = (self.knots[one[0]][one[1]], self.knots[other[0]][other[1]]);
        let (way, out) = (b.1 - a.1, b.2 - a.2);
        let far = (way.dot(way) + out * out).sqrt().max(1e-4);
        let by = (far - long) / far * if is_held { 1.0 } else { 0.5 };
        if !is_held {
            self.knots[one[0]][one[1]].1 += way * by;
            self.knots[one[0]][one[1]].2 += out * by;
        }
        self.knots[other[0]][other[1]].1 -= way * by;
        self.knots[other[0]][other[1]].2 -= out * by;
    }

    fn draw(&self, path: &mut Path, t: f32) {
        let seen = |x: usize, y: usize| {
            let (was, at, out, _) = self.knots[x][y];
            // As it is before the runner.
            was.lerp(at, t) - LEAN * (0.55 + out)
        };
        path.clear();
        let last = DOWN - 1;
        smooth_line(path, (0..ACROSS).map(|x| seen(x, 0)), true);
        smooth_line(path, (1..DOWN).map(|y| seen(ACROSS - 1, y)), false);
        smooth_line(path, (0..ACROSS - 1).rev().map(|x| seen(x, last)), false);
        smooth_line(path, (1..last).rev().map(|y| seen(0, y)), false);
        path.close();
        path.give_to(&self.cloth);
        for (x, fold) in self.folds.iter().enumerate() {
            path.clear();
            smooth_line(path, (0..DOWN).map(|y| seen(x, y)), true);
            smooth_line(path, (0..DOWN).rev().map(|y| seen(x + 1, y)), false);
            path.close();
            path.give_to(fold);
            // Darker where it turns away from the light.
            let slope: f32 = (2..DOWN).map(|y| self.knots[x + 1][y].2 - self.knots[x][y].2).sum::<f32>() / (DOWN - 2) as f32;
            let every = self.size.x / (ACROSS - 1) as f32;
            fold.set_opacity((0.10 + 0.34 * slope / every).clamp(0.0, 0.42));
        }
        path.clear();
        smooth_line(path, (0..ACROSS).map(|x| seen(x, last)), true);
        path.give_to(&self.hem);
    }

    fn take(&self) {
        self.cloth.detach();
        self.hem.detach();
        self.folds.iter().for_each(|fold| fold.detach());
    }
}

/// What the sheets hang on.
struct Line {
    sheets: Vec<Sheet>,
    poles: Shape,
}

/// A sheet of glass across the way.
struct Pane {
    at: P,
    glass: Shape,
    shine: Shape,
    back: Shape,
    front: Shape,
    is_broken: bool,
}

const PANE: P = p(1.25, 2.25);

impl Pane {
    fn corner(&self, deep: f32, high: f32) -> P {
        self.at + LEAN * (PANE.x * deep) + p(0.0, -high)
    }

    fn new(at: P, hue: &Hue, behind: &Group, before: &Group) -> Self {
        let [glass, shine, back, front] = std::array::from_fn(|_| Shape::new());
        let pane = Self { at, glass, shine, back, front, is_broken: false };
        let quad = |shape: &Shape, corners: [P; 4]| {
            let [a, b, c, d] = corners.map(|corner| corner * PX);
            shape.move_to(a.x, a.y).line_to(b.x, b.y).line_to(c.x, c.y).line_to(d.x, d.y).close();
        };
        let post = |shape: &Shape, deep: f32| {
            let foot = pane.corner(deep, 0.0);
            quad(shape, [foot + p(-0.035, 0.02), foot + p(-0.035, -PANE.y - 0.06), foot + p(0.035, -PANE.y - 0.06), foot + p(0.035, 0.02)]);
        };
        let beam = |shape: &Shape, high: f32| {
            let (one, other) = (pane.corner(-1.0, high), pane.corner(1.0, high));
            quad(shape, [one + p(0.0, -0.03), other + p(0.0, -0.03), other + p(0.0, 0.03), one + p(0.0, 0.03)]);
        };
        post(&pane.back, 1.0);
        beam(&pane.back, PANE.y);
        beam(&pane.back, 0.04);
        post(&pane.front, -1.0);
        pane.back.fill(hue.iron);
        pane.front.fill(hue.iron);
        quad(&pane.glass, [pane.corner(-1.0, 0.0), pane.corner(-1.0, PANE.y), pane.corner(1.0, PANE.y), pane.corner(1.0, 0.0)]);
        let light = Gradient::linear(Point::new(at.x * PX, (at.y - PANE.y) * PX), Point::new((at.x + 0.2) * PX, at.y * PX));
        stops(&light, &hue.pane);
        pane.glass.fill_gradient(&light);
        pane.glass.stroke(1.3, 0xFFE9_CFC0);
        for (low, high) in [(0.45, 0.75), (0.86, 0.94)] {
            let [a, b] = [low, high].map(|t| pane.corner(-1.0, PANE.y * t));
            let [c, d] = [low, high].map(|t| pane.corner(1.0, PANE.y * (t + 0.12f32).min(1.0)));
            quad(&pane.shine, [a, b, d, c]);
        }
        pane.shine.fill(0xFFF4_E03C);
        behind.add(&pane.back);
        before.add(&pane.glass).add(&pane.shine).add(&pane.front);

        pane
    }

    fn burst(&mut self, physics: &mut Physics, hit: P, speed: P, dice: &mut Random) {
        self.is_broken = true;
        self.glass.set_visible(false);
        self.shine.set_visible(false);
        // Rings about where it was hit, cut by rays: small pieces near, long ones far.
        let hit = hit - self.at;
        let (rays, rings) = (11, [0.0, 0.16, 0.42, 0.85, 1.5]);
        let turns: Vec<f32> = (0..rays).map(|ray| (ray as f32 + dice.between(-0.3, 0.3)) / rays as f32 * std::f32::consts::TAU).collect();
        let inside = |at: P| p(at.x.clamp(-0.20, 0.20), at.y.clamp(-PANE.y, 0.0));
        for ring in 1..rings.len() {
            for ray in 0..rays {
                let next = (ray + 1) % rays;
                let place = |ring: usize, ray: usize| {
                    let (sin, cos) = turns[ray].sin_cos();
                    // The glass is seen nearly from its edge.
                    inside(hit + p(cos * rings[ring] * 0.24, sin * rings[ring]))
                };
                let corners = [place(ring - 1, ray), place(ring, ray), place(ring, next), place(ring - 1, next)];
                let middle = (corners[0] + corners[1] + corners[2] + corners[3]) * 0.25;
                let size: f32 = corners.iter().map(|corner| (*corner - middle).length()).sum::<f32>() * 0.25;
                if size < 0.035 {
                    continue;
                }
                let outline = corners.map(|corner| (corner - middle) * 0.94).to_vec();
                let near = 1.0 / (0.35 + rings[ring]);
                let fly = speed * (0.25 + 0.22 * near) + (middle - hit) * (2.6 * near) + p(dice.between(-0.6, 1.2), dice.between(-1.6, 0.4));
                physics.put_shard(self.at + middle, outline, fly, dice.between(-16.0, 16.0));
            }
        }
    }

    fn take(&self) {
        for shape in [&self.glass, &self.shine, &self.back, &self.front] {
            shape.detach();
        }
    }
}

struct Bird {
    at: P,
    speed: P,
    /// Seconds until it is off, and since.
    waits: f32,
    flies: f32,
    phase: f32,
    size: f32,
    looks: f32,
}

struct Flock {
    birds: Vec<Bird>,
    is_off: bool,
    shape: Shape,
}

impl Flock {
    fn new(at: P, behind: &Group, dice: &mut Random) -> Self {
        let birds = (0..11)
            .map(|nth| Bird {
                at: at + p(nth as f32 * 0.34 - 1.6 + dice.between(-0.1, 0.1), dice.between(-0.22, 0.12)),
                speed: P::ZERO,
                waits: 0.0,
                flies: 0.0,
                phase: dice.between(0.0, 6.0),
                size: dice.between(0.85, 1.2),
                looks: if dice.unit() < 0.5 { -1.0 } else { 1.0 },
            })
            .collect();
        let shape = Shape::new();
        shape.fill(0x2A1A_30FF);
        behind.add(&shape);

        Self { birds, is_off: false, shape }
    }

    fn step(&mut self, body: P, dice: &mut Random, told: &mut Vec<Event>) {
        let first = self.birds[0].at;
        if !self.is_off && body.x > first.x - 4.6 {
            self.is_off = true;
            told.push(Event::Flew(first));
            for bird in &mut self.birds {
                bird.waits = (bird.at.x - first.x) * 0.10 + dice.between(0.0, 0.22);
            }
        }
        if !self.is_off {
            return;
        }
        for bird in &mut self.birds {
            bird.waits -= STEP;
            if bird.waits < 0.0 {
                if bird.flies == 0.0 {
                    bird.speed = p(dice.between(1.5, 5.5), dice.between(-3.6, -2.2));
                    bird.looks = 1.0;
                }
                bird.flies += STEP;
                let to = p(5.0 + 2.5 * (bird.phase * 3.0).sin(), -2.6 - (bird.phase * 2.0).cos());
                bird.speed += (to - bird.speed) * (1.6 * STEP);
                bird.at += bird.speed * STEP;
            }
        }
    }

    fn draw(&self, path: &mut Path, time: f32) {
        path.clear();
        for bird in &self.birds {
            let size = 0.115 * bird.size;
            let put = |x: f32, y: f32| (bird.at + p(x * size * bird.looks, y * size)) * PX;
            if bird.flies == 0.0 {
                // It stands, and pecks now and then.
                let nod = ((time * 1.7 + bird.phase * 5.0).sin() - 0.86).max(0.0) * 6.0;
                outline(path, &[put(-1.7, -0.45), put(-0.2, -1.25), put(0.55, -1.75 + nod), put(0.95, -2.0 + nod), put(1.25, -1.75 + nod), put(1.55, -1.62 + nod), put(1.2, -1.5 + nod), put(0.95, -0.85), put(0.2, -0.45)]);
                let leg = [put(0.0, -0.5), put(0.12, -0.5), put(0.12, 0.0), put(0.0, 0.0)];
                outline(path, &leg);
                continue;
            }
            let flap = (time * 24.0 + bird.phase * 4.0).sin();
            outline(path, &[put(-1.9, 0.15), put(-0.6, -0.35), put(0.7, -0.42), put(1.35, -0.12), put(0.7, 0.22), put(-0.7, 0.28)]);
            for (deep, by) in [(0.35, 1.0), (-0.2, 0.86)] {
                let tip = -2.5 * flap * by;
                outline(path, &[put(0.6 + deep, -0.25), put(0.1 + deep, tip * 0.62 - 0.2), put(-1.0 + deep, tip), put(-0.9 + deep, tip * 0.55), put(-0.6 + deep, -0.1)]);
            }
        }
        path.give_to(&self.shape);
    }
}

fn outline(path: &mut Path, points: &[P]) {
    path.move_to(points[0].x, points[0].y);
    for point in &points[1..] {
        path.line_to(point.x, point.y);
    }
    path.close();
}

/// Planks seen from above, their edges, and ropes on both sides.
struct Deck {
    tops: Shape,
    edges: Shape,
    back: Shape,
    front: Shape,
    posts: [Shape; 2],
}

impl Deck {
    fn new(ends: [P; 2], hue: &Hue, behind: &Group, before: &Group) -> Self {
        let [tops, edges, back, front] = std::array::from_fn(|_| Shape::new());
        tops.fill(hue.bridge[0]);
        edges.fill(hue.bridge[1]);
        back.stroke(2.0, hue.bridge[2]);
        front.stroke(2.4, hue.bridge[3]);
        let posts = [LEAN * 0.6, LEAN * -0.6].map(|side| {
            let shape = Shape::new();
            for end in ends {
                let at = (end + side) * PX;
                shape.rect(at.x - 3.4, at.y - 1.05 * PX, 6.8, 1.12 * PX, 2.0);
            }
            shape.fill(hue.iron);
            shape
        });
        behind.add(&posts[0]).add(&back).add(&edges).add(&tops);
        before.add(&front).add(&posts[1]);

        Self { tops, edges, back, front, posts }
    }

    fn draw(&self, path: &mut Path, planks: &[(P, f32)], ends: [P; 2]) {
        const HALF: f32 = 0.25;

        let side = |at: P, turn: f32, x: f32, deep: f32| (at + p(x, 0.0).turned(turn) + LEAN * deep) * PX;
        path.clear();
        for &(at, turn) in planks {
            outline(path, &[side(at, turn, -HALF, -0.55), side(at, turn, HALF, -0.55), side(at, turn, HALF, 0.55), side(at, turn, -HALF, 0.55)]);
        }
        path.give_to(&self.tops);
        path.clear();
        for &(at, turn) in planks {
            let thick = p(0.0, 0.06 * PX);
            let (one, other) = (side(at, turn, -HALF, -0.55), side(at, turn, HALF, -0.55));
            outline(path, &[one, other, other + thick, one + thick]);
        }
        path.give_to(&self.edges);
        for (shape, deep) in [(&self.back, 0.6), (&self.front, -0.6)] {
            path.clear();
            let rail = |at: P| at + LEAN * deep + p(0.0, -0.92);
            let ropes = std::iter::once(ends[0]).chain(planks.iter().skip(1).step_by(2).map(|(at, _)| *at)).chain([ends[1]]);
            smooth_line(path, ropes.map(rail), true);
            for (at, _) in planks.iter().skip(1).step_by(2) {
                let (top, foot) = (rail(*at) * PX, (*at + LEAN * deep) * PX);
                path.move_to(top.x, top.y);
                path.line_to(foot.x, foot.y);
            }
            path.give_to(shape);
        }
    }

    fn take(&self) {
        for shape in [&self.tops, &self.edges, &self.back, &self.front, &self.posts[0], &self.posts[1]] {
            shape.detach();
        }
    }
}

enum Own {
    Strung(Strung),
    Line(Line),
    Pane(Pane),
    Flock(Flock),
    Deck(Deck),
}

/// What is there, by the number of its roof and where it is on it.
pub struct Dress {
    owns: Vec<(usize, usize, f32, Own)>,
    behind: Group,
    before: Group,
    path: Path,
    dice: Random,
    pub told: Vec<Event>,
    shards: [Shape; 2],
    hue: &'static Hue,
}

impl Dress {
    pub fn new(behind: &Group, before: &Group) -> Self {
        let shards = std::array::from_fn(|_| {
            let shape = Shape::new();
            before.add(&shape);
            shape
        });
        let own = |group: &Group| {
            let own = Group::new();
            group.add(&own);
            own
        };

        Self { owns: Vec::new(), behind: own(behind), before: own(before), path: Path::new(), dice: Random::new(9), told: Vec::new(), shards, hue: Hue::of(Hour::Dusk) }
    }

    /// The colors of what is made from now on.
    pub fn paint(&mut self, hue: &'static Hue) {
        self.hue = hue;
        for (shape, color) in self.shards.iter().zip(hue.shards) {
            shape.fill(color);
        }
    }

    /// Has it be there for the roofs that are, and gone for those that are not.
    pub fn follow(&mut self, course: &Course) {
        self.owns.retain(|(nth, _, _, own)| {
            let is_there = course.roofs.iter().any(|roof| roof.nth == *nth);
            if !is_there {
                match own {
                    Own::Strung(own) => own.take(),
                    Own::Line(own) => {
                        own.poles.detach();
                        own.sheets.iter().for_each(Sheet::take);
                    }
                    Own::Pane(own) => own.take(),
                    Own::Flock(own) => own.shape.detach(),
                    Own::Deck(own) => own.take(),
                }
            }

            is_there
        });
        let last = self.owns.iter().map(|(nth, ..)| *nth + 1).max().unwrap_or(0);
        for roof in course.roofs.iter().filter(|roof| roof.nth >= last) {
            if let Some(bridge) = &roof.bridge {
                self.owns.push((roof.nth, 0, bridge.ends[0].x, Own::Deck(Deck::new(bridge.ends, self.hue, &self.behind, &self.before))));
            }
            for (which, stood) in roof.things.iter().enumerate() {
                let at = stood.at;
                if let Some(rope) = &stood.rope {
                    self.owns.push((roof.nth, which, at.x, Own::Strung(Strung::new(rope, self.hue.iron, &self.behind, roof.nth))));
                    continue;
                }
                let own = match stood.thing {
                    Thing::Sheets(count) => {
                        const WIDE: f32 = 1.45;

                        let poles = Shape::new();
                        let long = WIDE * f32::from(count) + 0.3;
                        for x in [0.0, long] {
                            let foot = (at + p(x, 0.0) - LEAN * 0.55) * PX;
                            poles.rect(foot.x - 3.0, foot.y - 2.25 * PX, 6.0, 2.25 * PX, 2.0);
                        }
                        let top = (at + p(0.0, -2.2) - LEAN * 0.55) * PX;
                        poles.rect(top.x, top.y - 1.0, long * PX, 2.2, 0.0).fill(self.hue.iron);
                        self.before.add(&poles);
                        let sheets = (0..count).map(|nth| {
                            let corner = at + p(0.2 + WIDE * f32::from(nth), -2.2);
                            let size = p(WIDE - 0.14, [1.55, 1.75, 1.4][usize::from(nth) % 3]);
                            Sheet::new(corner, size, [self.hue.cloths[(roof.nth + usize::from(nth)) % 4], self.hue.hem], &self.before)
                        });

                        Own::Line(Line { sheets: sheets.collect(), poles })
                    }
                    Thing::Pane => Own::Pane(Pane::new(at, self.hue, &self.behind, &self.before)),
                    Thing::Birds => Own::Flock(Flock::new(at, &self.behind, &mut self.dice)),
                    _ => continue,
                };
                self.owns.push((roof.nth, which, at.x, own));
            }
        }
    }

    pub fn step(&mut self, course: &Course, points: &[P; POINTS], speed: P, time: f32, physics: &mut Physics) {
        const FAR: f32 = 17.0;

        let body = points[At::Chest as usize];
        for (nth, which, x, own) in &mut self.owns {
            if *x > body.x + FAR || *x < body.x - 2.0 * FAR {
                continue;
            }
            match own {
                Own::Strung(own) => {
                    let roof = course.roofs.iter().find(|roof| roof.nth == *nth);
                    if let Some(rope) = roof.and_then(|roof| roof.things[*which].rope.as_ref()) {
                        own.step(rope, body, speed, time);
                    }
                }
                Own::Line(own) => own.sheets.iter_mut().for_each(|sheet| sheet.step(points, speed, time, &mut self.told)),
                Own::Pane(own) => {
                    let first = points.iter().copied().filter(|point| point.y > own.at.y - PANE.y).max_by(|one, other| one.x.total_cmp(&other.x));
                    if let Some(first) = first.filter(|first| !own.is_broken && first.x > own.at.x - 0.05 && body.x < own.at.x + 1.0) {
                        own.burst(physics, p(own.at.x, first.y.min(own.at.y - 0.5)), speed, &mut self.dice);
                        self.told.push(Event::Broke(first));
                    }
                }
                Own::Flock(own) => own.step(body, &mut self.dice, &mut self.told),
                Own::Deck(_) => {}
            }
        }
    }

    /// Whether a sheet hangs before what is there.
    pub fn is_veiled(&self, x: f32) -> bool {
        self.owns.iter().any(|(_, _, from, own)| match own {
            Own::Line(own) => (*from - 1.5..*from + 2.0 + own.sheets.len() as f32 * 1.45).contains(&x),
            _ => false,
        })
    }

    pub fn draw(&mut self, course: &Course, physics: &Physics, t: f32, time: f32, middle: P) {
        const FAR: f32 = 13.0;

        let path = &mut self.path;
        for (nth, _, x, own) in &self.owns {
            if *x > middle.x + FAR || *x < middle.x - 1.6 * FAR {
                continue;
            }
            match own {
                Own::Strung(own) => own.draw(path, t, time),
                Own::Line(own) => own.sheets.iter().for_each(|sheet| sheet.draw(path, t)),
                Own::Flock(own) => own.draw(path, time),
                Own::Deck(own) => {
                    let bridge = course.roofs.iter().find(|roof| roof.nth == *nth).and_then(|roof| roof.bridge.as_ref());
                    if let Some(bridge) = bridge {
                        let planks: Vec<_> = physics.planks(bridge).map(|plank| plank.before.lerp(plank.now, t)).map(|spot| (spot.at, spot.turn)).collect();
                        own.draw(path, &planks, bridge.ends);
                    }
                }
                Own::Pane(_) => {}
            }
        }
        // Each shard flashes as it turns.
        for (nth, shape) in self.shards.iter().enumerate() {
            path.clear();
            for shard in physics.shards() {
                let spot = shard.before.lerp(shard.now, t);
                let is_bright = (spot.turn * 2.0 + spot.at.x).sin() > 0.45;
                if is_bright != (nth == 1) {
                    continue;
                }
                let left = smooth(4.0, 3.2, shard.age);
                let points: Vec<_> = shard.outline.iter().map(|&corner| spot.put(corner * mix(0.2, 1.0, left)) * PX).collect();
                outline(path, &points);
            }
            path.give_to(shape);
        }
    }
}
