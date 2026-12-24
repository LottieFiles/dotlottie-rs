//! The name of the game, and what covers all of it while it is not there yet.

use dotlottie_script::{Cap, Gradient, Group, Join, Point, Shape, Size};

use crate::{
    geo::{ease, p, P},
    glow::light,
    signs::{flame, Room, INK},
    stops,
};

/// The letters as lines, on a square. A new line starts at each that is marked.
type Letter = (&'static [(bool, f32, f32)], f32);

const E: Letter = (&[(true, 0.62, 0.0), (false, 0.0, 0.0), (false, 0.0, 1.0), (false, 0.62, 1.0), (true, 0.0, 0.5), (false, 0.5, 0.5)], 0.62);
const M: Letter = (&[(true, 0.0, 1.0), (false, 0.0, 0.0), (false, 0.45, 0.62), (false, 0.9, 0.0), (false, 0.9, 1.0)], 0.9);
const B: Letter = (&[(true, 0.0, 0.0), (false, 0.0, 1.0), (false, 0.46, 1.0), (false, 0.66, 0.86), (false, 0.66, 0.64), (false, 0.46, 0.5), (false, 0.0, 0.5), (true, 0.0, 0.0), (false, 0.42, 0.0), (false, 0.6, 0.12), (false, 0.6, 0.38), (false, 0.44, 0.5)], 0.66);
const R: Letter = (&[(true, 0.0, 1.0), (false, 0.0, 0.0), (false, 0.44, 0.0), (false, 0.64, 0.13), (false, 0.64, 0.38), (false, 0.44, 0.52), (false, 0.0, 0.52), (true, 0.36, 0.52), (false, 0.68, 1.0)], 0.68);
const L: Letter = (&[(true, 0.0, 0.0), (false, 0.0, 1.0), (false, 0.58, 1.0)], 0.58);
const I: Letter = (&[(true, 0.0, 0.44), (false, 0.0, 1.0)], 0.0);
const N: Letter = (&[(true, 0.0, 1.0), (false, 0.0, 0.0), (false, 0.76, 1.0), (false, 0.76, 0.0)], 0.76);
const NAME: [Letter; 9] = [E, M, B, E, R, L, I, N, E];

pub struct Title {
    name: Group,
    flame: [Shape; 2],
    /// Where its light is, in the name.
    fire: P,
    cover: Shape,
    bar: Shape,
    /// How much is seen of the cover and the name.
    seen: [f32; 2],
    stage: Size,
}

impl Title {
    pub fn new(stage: Size, over: &Group) -> Self {
        const HIGH: f32 = 74.0;
        const APART: f32 = 34.0;

        let (middle, line) = (stage.width * 0.5, stage.height * 0.17);
        let name = Group::new();
        // What is behind it may be the brightest of the sky, so it has a shade of its own.
        let shades = [(18.0, 0x5A20_3A1C), (11.0, 0x5A20_3A34)].map(|(wide, color)| {
            let shade = Shape::new();
            shade.stroke(wide, color).set_stroke_style(Cap::Round, Join::Round, 4.0).set_position(0.0, 2.0);
            name.add(&shade);
            shade
        });
        let letters = Shape::new();
        let wide: f32 = NAME.iter().map(|(_, wide)| wide * HIGH + APART).sum::<f32>() - APART;
        let mut x = middle - wide * 0.5;
        let mut fire = x;
        for (nth, (points, wide)) in NAME.iter().enumerate() {
            for &(is_new, px, py) in *points {
                let (px, py) = (x + px * HIGH, line + py * HIGH);
                for shape in shades.iter().chain([&letters]) {
                    if is_new {
                        shape.move_to(px, py);
                    } else {
                        shape.line_to(px, py);
                    }
                }
            }
            if nth == 6 {
                fire = x;
            }
            x += wide * HIGH + APART;
        }
        let shine = Gradient::linear(Point::new(0.0, line), Point::new(0.0, line + HIGH));
        stops(&shine, &[(0.0, 0xFFFB_EFFF), (1.0, 0xFFD5_9CFF)]);
        letters.stroke_gradient(6.2, &shine).set_stroke_style(Cap::Round, Join::Round, 4.0);
        // The I is a candle.
        let halo = light(92.0, 0xFF9A_40FF, 0x90);
        let burning = Shape::new();
        flame(&burning);
        burning.fill(0xFFC9_66FF).set_position(fire, line + 8.0);
        name.add(&letters).add(&burning);

        let cover = Shape::new();
        cover.rect(-4000.0, -4000.0, 9400.0, 8800.0, 0.0).fill(INK);
        let bar = Shape::new();
        bar.rect(0.0, 0.0, 180.0, 2.0, 1.0).fill(0xFFB8_5CFF).set_position(middle - 90.0, stage.height * 0.6);
        over.add(&cover).add(&halo).add(&name).add(&bar);

        Self { name, flame: [burning, halo], fire: p(fire, line + 10.0), cover, bar, seen: [1.0, 1.0], stage }
    }

    /// Covers all, from now on until it is seen.
    pub fn close(&mut self) {
        self.seen[0] = 1.0;
        self.cover.set_opacity(1.0).set_visible(true);
    }

    /// `there` is how much is loaded, and until that is all of it nothing is to be seen but the name.
    pub fn see(&mut self, delta: f32, time: f32, is_named: bool, there: f32) {
        let [cover, name] = &mut self.seen;
        let is_there = there >= 1.0;
        if is_there {
            ease(cover, 0.0, 6.0, delta);
        }
        ease(name, if is_named { 1.0 } else { 0.0 }, 5.0, delta);
        self.bar.set_visible(!is_there).set_scale(there.max(0.01), 1.0);
        for (node, seen) in [(&*self.cover, *cover), (&*self.name, *name)] {
            node.set_opacity(seen).set_visible(seen > 0.004);
        }
        let room = Room::now(self.stage);
        let large = room.large.min(1.6);
        let at = p(room.middle() - self.stage.width * 0.5 * large, room.top + (room.high - self.stage.height * large) * 0.17);
        self.name.set_scale(large, large).set_position(at.x, at.y);
        let fire = at + self.fire * large;
        let flicker = 1.0 + 0.07 * (time * 9.0).sin() + 0.05 * (time * 14.7).sin();
        self.flame[0].set_scale(1.0 + 0.04 * (time * 12.1).sin(), flicker);
        let bright = (0.85 * flicker * self.seen[1]).min(1.0);
        self.flame[1].set_position(fire.x, fire.y).set_scale(large, large).set_opacity(bright).set_visible(bright > 0.004);
    }
}
