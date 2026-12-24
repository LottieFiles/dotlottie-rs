//! What is in the air: dust from the feet, motes in the light, sparks, and leaves.

use dotlottie_script::{Blend, Group, Path, Random, Shape};

use crate::{
    geo::{p, P},
    glow::soft,
    hue::Hue,
    PX,
};

struct Puff {
    shape: Shape,
    at: P,
    speed: P,
    age: f32,
    lasts: f32,
    size: f32,
    dense: f32,
}

#[derive(Clone, Copy)]
struct Speck {
    at: P,
    speed: P,
    age: f32,
    lasts: f32,
    size: f32,
    /// How it turns, and where it is in that.
    spin: f32,
    turn: f32,
}

pub struct Dust {
    puffs: Vec<Puff>,
    next: usize,
    sparks: Vec<Speck>,
    motes: Vec<Speck>,
    leaves: Vec<Speck>,
    hot: Shape,
    faint: Shape,
    dry: Shape,
    path: Path,
    dice: Random,
}

impl Dust {
    pub fn new(behind: &Group, before: &Group) -> Self {
        let puffs = (0..26)
            .map(|_| {
                let shape = Shape::new();
                shape.set_visible(false);
                behind.add(&shape);
                Puff { shape, at: P::ZERO, speed: P::ZERO, age: 1.0, lasts: 0.0, size: 1.0, dense: 1.0 }
            })
            .collect();
        let [dry, faint, hot] = std::array::from_fn(|_| {
            let shape = Shape::new();
            before.add(&shape);
            shape
        });
        hot.fill(0xFFB3_4DFF);
        faint.set_blend(Blend::Add);
        hot.set_blend(Blend::Add);

        Self {
            puffs,
            next: 0,
            sparks: Vec::new(),
            motes: Vec::new(),
            leaves: Vec::new(),
            hot,
            faint,
            dry,
            path: Path::new(),
            dice: Random::new(77),
        }
    }

    pub fn paint(&self, hue: &Hue) {
        for puff in &self.puffs {
            soft(&puff.shape, 24.0, hue.dust, &[(0.0, 0x70), (0.45, 0x38), (1.0, 0)]);
        }
        self.dry.fill(hue.leaf);
        self.faint.fill(hue.mote);
    }

    /// What was in the air of another place is gone.
    pub fn clear(&mut self) {
        self.puffs.iter_mut().for_each(|puff| puff.age = puff.lasts + 1.0);
        self.sparks.clear();
        self.motes.clear();
        self.leaves.clear();
    }

    /// Dust that goes up from the ground there.
    pub fn puff(&mut self, at: P, count: usize, speed: P, size: f32) {
        for _ in 0..count {
            let nth = self.next % self.puffs.len();
            self.next += 1;
            let off = p(self.dice.between(-0.12, 0.12), self.dice.between(-0.05, 0.02));
            let go = p(self.dice.between(-0.9, 0.5), self.dice.between(-0.7, -0.05)) * (0.5 + size);
            let puff = &mut self.puffs[nth];
            (puff.at, puff.speed) = (at + off, speed + go);
            (puff.age, puff.lasts) = (0.0, self.dice.between(0.35, 0.85) * (0.6 + 0.5 * size));
            puff.size = size * self.dice.between(0.6, 1.2);
            puff.dense = (0.35 + 0.4 * size).min(1.0);
        }
    }

    pub fn spark(&mut self, at: P, count: usize, speed: P, wild: f32) {
        for _ in 0..count {
            let angle = self.dice.between(0.0, std::f32::consts::TAU);
            let by = wild * self.dice.unit().sqrt();
            let speed = speed + p(angle.cos(), angle.sin()) * by;
            let (lasts, size) = (self.dice.between(0.35, 1.3), self.dice.between(0.010, 0.026));
            let turn = self.dice.between(0.0, 6.0);
            if self.sparks.len() < 160 {
                self.sparks.push(Speck { at, speed, age: 0.0, lasts, size, spin: 0.0, turn });
            }
        }
    }

    pub fn leaf(&mut self, at: P, speed: P) {
        if self.leaves.len() < 40 {
            let (size, spin) = (self.dice.between(0.05, 0.09), self.dice.between(-9.0, 9.0));
            self.leaves.push(Speck { at, speed, age: 0.0, lasts: self.dice.between(2.0, 4.5), size, spin, turn: spin });
        }
    }

    /// `seen` is the middle of what is seen, and half of its size.
    pub fn step(&mut self, step: f32, time: f32, seen: [P; 2], runner: (P, P)) {
        let [middle, half] = seen;
        for puff in &mut self.puffs {
            puff.age += step;
            puff.speed = puff.speed * (1.0 - 3.4 * step) + p(-0.5, -0.35) * step;
            puff.at += puff.speed * step;
        }
        for spark in &mut self.sparks {
            spark.age += step;
            let sway = p((time * 5.0 + spark.turn).sin(), (time * 4.1 + spark.turn * 2.0).cos()) * 2.2;
            spark.speed = spark.speed * (1.0 - 1.6 * step) + (p(-1.2, -1.6) + sway) * step;
            spark.at += spark.speed * step;
        }
        self.sparks.retain(|spark| spark.age < spark.lasts);

        while self.motes.len() < 46 {
            let at = middle + p(half.x * self.dice.between(-1.1, 1.1), half.y * self.dice.between(-1.0, 1.0));
            let (size, lasts) = (self.dice.between(0.006, 0.019), self.dice.between(3.0, 8.0));
            let turn = self.dice.between(0.0, 9.0);
            self.motes.push(Speck { at, speed: P::ZERO, age: 0.0, lasts, size, spin: self.dice.between(0.5, 1.4), turn });
        }
        let (body, speed) = runner;
        for mote in self.motes.iter_mut().chain(&mut self.leaves) {
            mote.age += step;
            mote.turn += mote.spin * step;
            // What runs by takes them along.
            let near = (1.0 - (mote.at - body).length() / 1.5).max(0.0);
            mote.speed += (speed * 0.75 - mote.speed) * (near * near * 7.0 * step).min(1.0);
        }
        for mote in &mut self.motes {
            let drift = p(-0.55 + 0.3 * (mote.turn * 0.9).sin(), -0.10 + 0.22 * (mote.turn * 1.3).cos());
            mote.speed += (drift - mote.speed) * (1.4 * step);
            mote.at += mote.speed * step;
            if (mote.at.x - middle.x).abs() > half.x * 1.15 {
                mote.age = mote.lasts;
            }
        }
        self.motes.retain(|mote| mote.age < mote.lasts);
        for leaf in &mut self.leaves {
            let way = p(leaf.turn.cos(), 0.6 * (leaf.turn * 0.7).sin());
            leaf.speed += (p(-1.3, 0.8) + way * 0.9 - leaf.speed) * (1.6 * step);
            leaf.at += leaf.speed * step;
        }
        self.leaves.retain(|leaf| leaf.age < leaf.lasts);
    }

    pub fn draw(&mut self) {
        for puff in &self.puffs {
            let t = puff.age / puff.lasts.max(0.01);
            puff.shape.set_visible(t < 1.0);
            if t < 1.0 {
                let size = puff.size * (0.35 + 1.25 * t.sqrt());
                puff.shape.set_position(puff.at.x * PX, puff.at.y * PX).set_scale(size, size * 0.8);
                puff.shape.set_opacity(puff.dense * (1.0 - t) * (1.0 - t));
            }
        }
        self.path.clear();
        for spark in &self.sparks {
            // It is as long as it is fast.
            let left = 1.0 - spark.age / spark.lasts;
            let along = spark.speed * 0.014 + spark.speed.unit() * spark.size;
            let across = along.unit().side() * (spark.size * left);
            diamond(&mut self.path, spark.at, along, across);
        }
        self.path.give_to(&self.hot);
        self.path.clear();
        for mote in &self.motes {
            let t = mote.age / mote.lasts;
            let size = mote.size * (4.0 * t * (1.0 - t)).min(1.0) * (0.75 + 0.25 * (mote.turn * 3.0).sin());
            diamond(&mut self.path, mote.at, p(size, 0.0), p(0.0, size));
        }
        self.path.give_to(&self.faint);
        self.path.clear();
        for leaf in &self.leaves {
            let left = (leaf.lasts - leaf.age).min(1.0);
            let along = p(leaf.size * left, 0.0).turned(leaf.turn);
            diamond(&mut self.path, leaf.at, along, along.side() * (0.45 * (leaf.turn * 1.7).cos()));
        }
        self.path.give_to(&self.dry);
    }
}

fn diamond(path: &mut Path, at: P, along: P, across: P) {
    let corners = [at + along, at + across, at - along, at - across].map(|corner| corner * PX);
    path.move_to(corners[0].x, corners[0].y);
    corners[1..].iter().for_each(|corner| {
        path.line_to(corner.x, corner.y);
    });
    path.close();
}
