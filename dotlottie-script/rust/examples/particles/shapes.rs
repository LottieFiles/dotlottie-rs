//! The shapes the particles take.

use std::f32::consts::TAU;

use dotlottie_script::*;

use crate::{
    kit::{Random, Vec2},
    letters::{outlines, Segment},
    light::{HEIGHT, WIDTH},
};

const PLACES: usize = 250_000;
/// How many straight lines a curve of a letter is.
const PIECES: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Name,
    Heart,
    Rings,
    Claim,
}

/// From a point to another.
type Line = [Vec2; 2];

impl Shape {
    pub fn next(self) -> Self {
        match self {
            Self::Name => Self::Heart,
            Self::Heart => Self::Rings,
            Self::Rings => Self::Claim,
            Self::Claim => Self::Name,
        }
    }

    /// The outlines of a shape that is letters.
    fn lines(self) -> Vec<Line> {
        let center = WIDTH as f32 / 2.0;
        let texts: &[_] = match self {
            Self::Name => &[("dotLottie", 440.0, 270.0)],
            Self::Claim => &[
                ("every frame,", 320.0, 180.0),
                ("by a plugin", 520.0, 180.0),
            ],
            Self::Heart | Self::Rings => &[],
        };
        let letters = texts
            .iter()
            .flat_map(|&(text, y, size)| outlines(text, Vec2::new(center, y), size));
        let mut lines = Vec::new();
        let (mut at, mut start) = (Vec2::ZERO, Vec2::ZERO);
        for segment in letters {
            match segment {
                Segment::Move(to) => (at, start) = (to, to),
                Segment::Line(to) => {
                    lines.push([at, to]);
                    at = to;
                }
                Segment::Cubic(first, second, to) => {
                    let from = at;
                    for piece in 1..=PIECES {
                        let t = piece as f32 / PIECES as f32;
                        let (a, b, c) = (
                            from.lerp(first, t),
                            first.lerp(second, t),
                            second.lerp(to, t),
                        );
                        let next = a.lerp(b, t).lerp(b.lerp(c, t), t);
                        lines.push([at, next]);
                        at = next;
                    }
                }
                Segment::Close => {
                    lines.push([at, start]);
                    at = start;
                }
            }
        }

        lines
    }

    /// Whether a point from -1.3 to 1.3 is in it.
    fn has(self, Vec2 { x, y }: Vec2) -> bool {
        if matches!(self, Self::Heart) {
            let y = -y * 1.15 + 0.1;
            let round = x * x + y * y - 1.0;

            return round * round * round - x * x * y * y * y < 0.0;
        }
        let far = x.hypot(y);
        let around = (y.atan2(x) / TAU * 24.0).rem_euclid(1.0);

        (1.0..1.2).contains(&far) && around < 0.6
            || (0.82..0.92).contains(&far)
            || (0.5..0.66).contains(&far)
            || far < 0.26
    }
}

/// Places all over a shape, in 32nds of a pixel.
fn places(shape: Shape) -> Vec<[u16; 2]> {
    let lines = &shape.lines()[..];
    let mut random = Random::new(5);
    let mut places = Vec::with_capacity(PLACES);
    let mut add = |at: Vec2| {
        places.push([at.x, at.y].map(|at| (at * 32.0) as u16));

        places.len() < PLACES
    };
    if lines.is_empty() {
        let middle = Vec2::new(WIDTH as f32, HEIGHT as f32) / 2.0;
        loop {
            let at = Vec2::new(random.range(-1.3..1.3), random.range(-1.3..1.3));
            if shape.has(at) && !add(middle + at * HEIGHT as f32 * 0.36) {
                return places;
            }
        }
    }

    // Along thin rows of the letters, from where one begins to where it ends.
    let mut crossings: Vec<(f32, i32)> = Vec::new();
    let mut spans: Vec<(f32, f32, f32)> = Vec::new();
    let mut whole = 0.0;
    for row in 0..HEIGHT * 2 {
        let y = row as f32 / 2.0 + 0.13;
        crossings.clear();
        for &[from, to] in lines {
            if (from.y <= y) != (to.y <= y) {
                let x = from.x + (to.x - from.x) * (y - from.y) / (to.y - from.y);
                crossings.push((x, if from.y < to.y { 1 } else { -1 }));
            }
        }
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut turns = 0;
        for pair in crossings.windows(2) {
            turns += pair[0].1;
            if turns != 0 {
                spans.push((pair[0].0, pair[1].0, y));
                whole += pair[1].0 - pair[0].0;
            }
        }
    }
    let apart = whole / PLACES as f32;
    let mut left = 0.0;
    for (from, to, y) in spans {
        let mut x = from + left;
        while x < to {
            if !add(Vec2::new(
                x + random.range(0.0..apart),
                y + random.range(-0.25..0.25),
            )) {
                return places;
            }
            x += apart;
        }
        left = x - to;
    }
    // Places next to each other go to particles that are not.
    for index in (1..places.len()).rev() {
        places.swap(index, random.bits() as usize % (index + 1));
    }

    places
}

impl Message for Shape {
    fn write(&self, to: &mut Vec<u8>) {
        (*self as u8).write(to);
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        let all = [Self::Name, Self::Heart, Self::Rings, Self::Claim];

        all.get(usize::from(u8::read(from)?)).copied()
    }
}

/// Works out the places of a shape, which takes longer than a frame.
#[derive(Default)]
pub struct Finder;

impl Work for Finder {
    /// With a number, for who asks to tell the answers apart.
    type Message = (u32, Shape);
    type Answer = (u32, Vec<[u16; 2]>);

    fn message(&mut self, (number, shape): Self::Message) -> Self::Answer {
        (number, places(shape))
    }
}
