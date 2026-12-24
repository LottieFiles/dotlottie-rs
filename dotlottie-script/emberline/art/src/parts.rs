//! The pictures of an hour by their numbers, and in parts, so that several threads can draw one.
//! Each can be had rough first, with pixels that are `by` times as large each way: that takes far
//! less time.

use emberline_core::level::Hour as Name;

use crate::{
    draw::{Area, Sides},
    film::Film,
    hour::Hour,
    plan::{Kind, Plan},
    sky,
};

/// From where on each of a kind is. Those of a kind are in the order of `core`, and of `Prop`.
pub const ROWS: usize = 0;
pub const HOUSES: usize = 3;
pub const BUSH: usize = 8;
pub const CRATES: usize = 9;
pub const PROPS: usize = 12;
pub const SKY: usize = 20;
pub const COUNT: usize = 21;

/// How long each takes to draw against the others.
pub const WORK: [f32; COUNT] = [2.3, 1.8, 1.9, 3.2, 2.0, 4.0, 2.0, 2.7, 0.4, 0.05, 0.05, 0.05, 0.1, 0.1, 0.4, 0.2, 0.2, 0.4, 0.1, 0.4, 3.3];

/// How many rows are a part: some tenths of a second of work, where there is the most in them.
pub const HIGH: usize = 128;
/// What is known of a pixel while it is drawn takes far more room than the pixel, so a part is
/// drawn in pieces that are so wide.
const WIDE: usize = 512;

/// How wide and high a picture is.
pub fn size(what: usize, by: usize) -> [usize; 2] {
    match Kind::all().nth(what) {
        Some(kind) => {
            let shot = kind.shot(by);
            [shot.wide, shot.high]
        }
        None => sky::SIZE.map(|side| side / by),
    }
}

/// How many parts it has.
pub fn count(what: usize, by: usize) -> usize {
    size(what, by)[1].div_ceil(HIGH)
}

/// Draws parts, and knows what it found out for the last one: how a thing is lit is the same in
/// all parts of a picture.
#[derive(Default)]
pub struct Painter {
    film: Film,
    last: Option<([usize; 3], Plan, Sides)>,
}

impl Painter {
    /// The `nth` part of a picture, from above: red, green, blue and how opaque, a byte each.
    pub fn draw(&mut self, hour: Name, what: usize, by: usize, nth: usize) -> Vec<u8> {
        let [wide, high] = size(what, by);
        let top = nth * HIGH;
        let high = HIGH.min(high - top);
        let mut bytes = vec![0; wide * high * 4];
        let own = [hour as usize, what, by];
        let hour = Hour::of(match hour {
            Name::Dusk => "",
            Name::Night => "night-",
            Name::Dawn => "dawn-",
        }).0;
        let kind = Kind::all().nth(what);
        if self.last.as_ref().is_none_or(|(last, ..)| *last != own) {
            self.last = kind.map(|kind| {
                let plan = kind.plan(by);
                let sides = plan.sides();
                (own, plan, sides)
            });
        }
        for left in (0..wide).step_by(WIDE) {
            let area = Area { left: left as i32, top: top as i32, wide: WIDE.min(wide - left), high };
            let image = match self.last.as_ref().filter(|_| kind.is_some()) {
                Some((_, plan, sides)) => plan.finish(plan.draw(hour, area.grown(plan.margin()), sides), &hour),
                None => sky::draw(hour, area, by),
            };
            let piece = self.film.bytes(&image, area);
            for (to, from) in bytes[left * 4..].chunks_mut(wide * 4).zip(piece.chunks(area.wide * 4)) {
                to[..from.len()].copy_from_slice(from);
            }
        }

        bytes
    }
}
