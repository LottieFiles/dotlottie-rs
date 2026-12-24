//! The roofs that are near, made as the runner comes to them.

use std::collections::VecDeque;

use emberline_core::level::{Level, Piece, Thing, BEYOND};
use rapier2d::prelude::ColliderHandle;

use crate::{
    geo::{p, P},
    physics::{Bridge, Physics},
};

/// How much higher than the feet something may be to step on it.
pub const STAIR: f32 = 0.36;
const DEEP: f32 = 16.0;

pub struct Lamp {
    pub at: P,
    pub is_lit: bool,
}

/// A rope between two poles, with lanterns on some of its knots.
pub struct Rope {
    pub poles: [P; 2],
    /// How high the poles are.
    pub high: f32,
    pub lamps: Vec<Lamp>,
}

/// How far below its knot the middle of a lantern is.
const HANGS: f32 = 0.37;

impl Rope {
    fn new(poles: [P; 2], high: f32) -> Self {
        let mut rope = Self { poles, high, lamps: Vec::new() };
        let knots = rope.knots();
        rope.lamps = Self::hung(knots.len()).map(|nth| Lamp { at: knots[nth] + p(0.0, HANGS), is_lit: false }).collect();

        rope
    }

    /// That of a thing, if it is one. `right` is where its roof ends, and `after` comes next.
    fn of(thing: Thing, at: P, right: P, after: Option<&Piece>) -> Option<Self> {
        match thing {
            Thing::Lanterns(long) => Some(Self::new([at, at + p(long, 0.0)], 2.72)),
            Thing::High(long) => Some(Self::new([at, at + p(long, 0.0)], 3.6)),
            Thing::Over => after.map(|next| Self::new([at, right + p(next.gap + 1.1, next.drop)], 3.5)),
            _ => None,
        }
    }

    /// Where its knots are while no wind blows.
    pub fn knots(&self) -> Vec<P> {
        let [left, right] = self.poles.map(|pole| pole + p(0.0, -self.high));
        let long = right.x - left.x;
        // A little more, as it is to be the same number wherever the rope is.
        let count = (long / 0.3 + 0.01) as usize;

        (0..=count).map(|nth| {
            let t = nth as f32 / count as f32;

            left.lerp(right, t) + p(0.0, 0.42 * (long / 5.0).min(1.0) * 4.0 * t * (1.0 - t))
        }).collect()
    }

    /// Which of so many knots have one.
    pub fn hung(knots: usize) -> impl Iterator<Item = usize> {
        (2..knots.saturating_sub(2)).step_by(3)
    }
}

pub struct Stood {
    pub thing: Thing,
    pub at: P,
    pub rope: Option<Rope>,
}

pub struct Roof {
    pub nth: usize,
    pub piece: &'static Piece,
    pub at: P,
    pub things: Vec<Stood>,
    walls: Vec<ColliderHandle>,
    loose: Vec<usize>,
    /// What leads to it.
    pub bridge: Option<Bridge>,
}

impl Roof {
    pub fn right(&self) -> f32 {
        self.at.x + self.piece.house.width()
    }

    /// The boxes that are in the way: left, right, top and foot.
    pub fn solids(&self) -> impl Iterator<Item = ([f32; 4], &Stood)> {
        self.things.iter().filter_map(|stood| {
            let [width, foot, top] = stood.thing.solid()?;
            let Stood { at, .. } = stood;

            Some(([at.x - width * 0.5, at.x + width * 0.5, at.y - top, at.y - foot], stood))
        })
    }
}

/// One lantern was lit.
pub struct Lit {
    pub at: P,
    /// It was the last of its string.
    pub is_whole: bool,
}

pub struct Course {
    pub level: &'static Level,
    pub roofs: VecDeque<Roof>,
    /// The number of the first roof, and of the one that is made next.
    first: usize,
    next: usize,
}

/// How a jump ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Flight {
    Lands { after: f32, at: P },
    Hits { after: f32 },
    Falls,
}

impl Course {
    /// Roofs are counted on from `first`, so that those of another course are told apart.
    pub const fn new(level: &'static Level, first: usize) -> Self {
        Self { level, roofs: VecDeque::new(), first, next: first }
    }

    pub const fn next(&self) -> usize {
        self.next
    }

    /// Where the beacon is, and how far that is from the start.
    pub fn end(&self) -> f32 {
        let pieces = self.level.pieces;
        let last = pieces.len() - 1;
        let long: f32 = pieces.iter().enumerate().map(|(nth, piece)| if nth < last { piece.house.width() } else { 0.0 } + if nth > 0 { piece.gap } else { 0.0 }).sum();
        let beacon = pieces[last].things.iter().find(|(_, thing)| *thing == Thing::Beacon);

        long + beacon.map_or(0.0, |(x, _)| *x)
    }

    /// How many lanterns there are in all.
    pub fn lamps(&self) -> usize {
        let pieces = self.level.pieces;
        let of = |(nth, piece): (usize, &Piece)| -> usize {
            let right = p(piece.house.width(), 0.0);
            let ropes = piece.things.iter().filter_map(|&(x, thing)| Rope::of(thing, p(x, 0.0), right, pieces.get(nth + 1)));

            ropes.map(|rope| rope.lamps.len()).sum()
        };

        pieces.iter().enumerate().map(of).sum()
    }

    /// Lights what the runner comes near to: the middle of the body and the head.
    pub fn light(&mut self, body: P, head: P, is_flipping: bool) -> Vec<Lit> {
        // Turning over throws sparks about.
        let reach = if is_flipping { 1.7 } else { 0.95 };
        let mut lit = Vec::new();
        for rope in self.roofs.iter_mut().flat_map(|roof| &mut roof.things).filter_map(|stood| stood.rope.as_mut()) {
            for nth in 0..rope.lamps.len() {
                let lamp = &mut rope.lamps[nth];
                let near = |point: P| (point - lamp.at).length() < reach;
                if !lamp.is_lit && (near(head) || is_flipping && near(body)) {
                    lamp.is_lit = true;
                    let at = lamp.at;
                    lit.push(Lit { at, is_whole: rope.lamps.iter().all(|lamp| lamp.is_lit) });
                }
            }
        }

        lit
    }

    /// Has there be roofs up to there, and lets go of those far behind.
    pub fn build(&mut self, from: f32, to: f32, physics: &mut Physics) -> bool {
        let mut is_new = false;
        while self.roofs.back().is_none_or(|roof| roof.right() < to) && self.add(physics) {
            is_new = true;
        }
        while self.roofs.front().is_some_and(|roof| roof.right() < from) {
            if let Some(roof) = self.roofs.pop_front() {
                roof.walls.into_iter().for_each(|wall| physics.take_wall(wall));
                roof.loose.into_iter().for_each(|loose| physics.take(loose));
                if let Some(bridge) = &roof.bridge {
                    physics.take_bridge(bridge);
                }
            }
            is_new = true;
        }

        is_new
    }

    fn piece(&self, nth: usize) -> Option<&'static Piece> {
        self.level.pieces.iter().chain(&BEYOND).nth(nth - self.first)
    }

    /// Adds the next roof, if there is one.
    fn add(&mut self, physics: &mut Physics) -> bool {
        let nth = self.next;
        let Some(piece) = self.piece(nth) else { return false };
        self.next += 1;
        let after = self.piece(self.next);
        let edge = self.roofs.back().map(|roof| p(roof.right(), roof.at.y));
        let at = edge.map_or(P::ZERO, |edge| edge + p(piece.gap, piece.drop));
        let right = at + p(piece.house.width(), 0.0);
        let mut walls = vec![physics.wall(at.x, at.y, piece.house.width(), DEEP)];
        let mut loose = Vec::new();
        let mut things = Vec::new();
        for &(x, thing) in piece.things {
            let at = at + p(x, 0.0);
            if let Some([width, foot, top]) = thing.solid() {
                walls.push(physics.wall(at.x - width * 0.5, at.y - top, width, top - foot));
            }
            if let Thing::Crates(wide, high) = thing {
                const SIZE: f32 = 0.52;
                // Each row is one shorter, as somebody would pile them.
                for row in 0..high {
                    let wide = wide.saturating_sub(row / 2).max(1);
                    for column in 0..wide {
                        let slant = if row % 2 == 1 { 0.07 } else { -0.03 };
                        let x = (f32::from(column) - f32::from(wide - 1) * 0.5) * (SIZE + 0.02) + slant;
                        let y = -(f32::from(row) + 0.5) * SIZE;
                        loose.push(physics.put_crate(at + p(x, y), SIZE, (row * 3 + column + nth as u8) % 3));
                    }
                }
            }
            things.push(Stood { thing, at, rope: Rope::of(thing, at, right, after) });
        }
        let bridge = edge.filter(|_| piece.bridge).map(|edge| physics.put_bridge(edge, at));
        self.roofs.push_back(Roof { nth, piece, at, things, walls, loose, bridge });

        true
    }

    /// The highest there is to stand on there that the feet do not have to climb.
    pub fn floor(&self, x: f32, feet: f32, physics: &Physics) -> Option<f32> {
        let mut best: Option<f32> = None;
        let mut see = |top: f32| {
            if top > feet - STAIR && best.map_or(true, |best| top < best) {
                best = Some(top);
            }
        };
        for roof in &self.roofs {
            if (roof.at.x..roof.right()).contains(&x) {
                see(roof.at.y);
                for ([left, right, top, _], _) in roof.solids() {
                    if (left..right).contains(&x) {
                        see(top);
                    }
                }
            }
            if let Some(top) = roof.bridge.as_ref().and_then(|bridge| physics.plank_at(bridge, x)) {
                see(top);
            }
        }

        best
    }

    /// Whether something is in the way of a body there, from the feet up as high as it is.
    pub fn is_blocked(&self, x: f32, feet: f32, tall: f32) -> bool {
        let hits = |[left, right, top, foot]: [f32; 4]| {
            (left - 0.16..right + 0.1).contains(&x) && feet - STAIR > top && feet - tall < foot
        };

        self.roofs.iter().any(|roof| {
            hits([roof.at.x, roof.right(), roof.at.y, roof.at.y + DEEP]) || roof.solids().any(|(solid, _)| hits(solid))
        })
    }

    /// The corner of what is in the way there, if hands reach up to it.
    pub fn ledge(&self, x: f32, feet: f32) -> Option<P> {
        const REACH: f32 = 2.05;

        let corner = |[left, right, top, foot]: [f32; 4]| {
            let is_there = (left - 0.3..right).contains(&x) && feet > top && feet - top < REACH && foot > feet - 0.4;

            is_there.then_some(p(left, top))
        };
        let boxes = self.roofs.iter().flat_map(|roof| {
            std::iter::once([roof.at.x, roof.right(), roof.at.y, roof.at.y + DEEP]).chain(roof.solids().map(|(solid, _)| solid))
        });

        boxes.filter_map(corner).min_by(|one, other| one.y.total_cmp(&other.y))
    }

    /// The next box ahead of there.
    pub fn next_solid(&self, x: f32) -> Option<([f32; 4], Thing)> {
        let ahead = self.roofs.iter().flat_map(Roof::solids).filter(|([_, right, ..], _)| *right > x);

        ahead.min_by(|(one, _), (other, _)| one[0].total_cmp(&other[0])).map(|(solid, stood)| (solid, stood.thing))
    }

    /// The end of what there is to run on, if nothing leads on from there.
    pub fn next_edge(&self, x: f32) -> Option<f32> {
        let mut roofs = self.roofs.iter().skip_while(|roof| roof.right() < x);
        let mut edge = roofs.next()?.right();
        for roof in roofs {
            if roof.bridge.is_none() {
                break;
            }
            edge = roof.right();
        }

        Some(edge)
    }

    pub fn fly(&self, from: P, speed: P, pull: f32, physics: &Physics) -> Flight {
        const STEP: f32 = 1.0 / 60.0;

        let (mut at, mut speed) = (from, speed);
        for nth in 1..150 {
            speed.y += pull * STEP;
            let next = at + speed * STEP;
            let after = nth as f32 * STEP;
            if self.is_blocked(next.x + 0.1, next.y, 1.1) {
                return Flight::Hits { after };
            }
            if speed.y > 0.0 {
                if let Some(top) = self.floor(next.x, at.y, physics) {
                    if next.y >= top {
                        return Flight::Lands { after, at: p(next.x, top) };
                    }
                }
            }
            at = next;
        }

        Flight::Falls
    }
}
