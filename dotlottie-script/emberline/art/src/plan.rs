//! Which pictures there are, how each is looked at, and what is done to it at last.

use emberline_core::{
    level::{row_size, House, HOUSES, ROWS},
    math::Vec3,
};

use crate::{
    city::{self, Prop, HOUSES_SHOT, PROPS},
    draw::{Area, Image, Shot},
    hour::Hour,
    light::{suns, SUNS},
    noise::step,
    scene::{Beam, Scene},
};

/// One metre further back is seen so much further to the right and up. So pictures of any width
/// fit next to each other, and a roof shows its top.
const LEAN: [f32; 2] = [0.16, 0.15];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    House(House),
    Prop(Prop),
    Bush,
    Crate(i32),
    Row(usize),
}

pub struct Plan {
    pub kind: Kind,
    pub scene: Scene,
    pub shot: Shot,
    pub eye: Beam,
    pub suns: [Beam; SUNS],
}

impl Kind {
    pub fn name(self) -> String {
        match self {
            Self::House(house) => format!("house-{house:?}").to_lowercase(),
            Self::Prop(prop) => format!("prop-{prop:?}").to_lowercase(),
            Self::Bush => "bush".into(),
            Self::Crate(kind) => format!("crate-{kind}"),
            Self::Row(nth) => format!("row-{}", ROWS[nth].0),
        }
    }

    pub fn all() -> impl Iterator<Item = Self> {
        let rows = (0..3).map(Self::Row);
        let crates = (0..3).map(Self::Crate);

        rows.chain(HOUSES.map(Self::House)).chain([Self::Bush]).chain(crates).chain(PROPS.map(Self::Prop))
    }

    /// With `by` 1 as it is at last. A rough one has pixels that are `by` times as large each way.
    pub fn shot(self, by: usize) -> Shot {
        let shot = |left: f32, top: f32, scale: f32, wide: f32, high: f32| {
            let scale = scale / by as f32;
            let [wide, high] = [wide, high].map(|side| (side * scale) as usize);

            Shot { left, top, scale, wide, high, by, shadows: None, lean: LEAN, every: 8 }
        };
        match self {
            Self::House(house) => {
                let [left, top, right, foot] = HOUSES_SHOT;

                shot(-left, top, 120.0, left + house.width() + right, top + foot)
            }
            Self::Prop(prop) => {
                let [left, top, right, foot] = prop.shot();
                // It stands on the roof, and its shadow lies there.
                let shadows = Some([city::FRONT - 0.1, city::BACK + 0.4]);

                Shot { shadows, every: 4, ..shot(-left, top, 132.0, left + right, top + foot) }
            }
            // It is out of focus, so there is no more to it.
            Self::Bush => shot(-2.6, 2.9, 36.0, 5.4, 3.1),
            Self::Crate(_) => Shot { lean: [0.0; 2], every: 1, ..shot(-0.26, 0.26, 204.0, 0.52, 0.52) },
            Self::Row(nth) => {
                let (_, wide, [_, high]) = ROWS[nth];
                let [top, foot] = row_size(wide, high);
                let pixels = if nth == 2 { 2560.0 } else { 2048.0 };

                Shot { wide: pixels as usize / by, ..shot(0.0, top, pixels / wide, wide, top + foot) }
            }
        }
    }

    pub fn plan(self, by: usize) -> Plan {
        let scene = match self {
            Self::House(house) => city::house(house),
            Self::Prop(prop) => city::prop(prop),
            Self::Bush => city::bush(),
            Self::Crate(kind) => city::crate_front(kind),
            Self::Row(nth) => city::rows()[nth].scene(),
        };

        let shot = self.shot(by);
        // Some pixels, so that few things are in each.
        let square = 20.0 / shot.scale;
        let eye = Beam::new(&scene, Vec3::new(-shot.lean[0], -shot.lean[1], -1.0).unit(), square, false);
        let suns = suns(&scene, Hour::SUN.unit(), square);

        Plan { kind: self, scene, shot, eye, suns }
    }
}

impl Plan {
    /// How many pixels around a part of it are needed for that part.
    pub fn margin(&self) -> usize {
        match self.kind {
            Kind::House(_) | Kind::Bush => 5,
            Kind::Row(2) => 6,
            Kind::Row(_) => 4,
            Kind::Prop(_) | Kind::Crate(_) => 2,
        }
    }

    /// From light to what is shown: strokes of a brush, the air between, and what is lost in it.
    pub fn finish(&self, image: Image, hour: &Hour) -> Image {
        let Hour { haze, deep, .. } = *hour;
        let Area { left, top, .. } = image.area;
        let shot = &self.shot;
        // Strokes and what is out of focus are as large as they will be.
        let reach = |pixels: usize| pixels.div_ceil(shot.by);
        let blur = |pixels: f32| pixels / shot.by as f32;
        match self.kind {
            Kind::House(_) => {
                let mut image = image.brush(reach(3));
                let (roof, foot, high) = (HOUSES_SHOT[1], HOUSES_SHOT[3], shot.high as f32);
                image.each_row(|y, row| {
                    let y = (y as i32 + top) as f32;
                    let down = (y / shot.scale - roof).max(0.0) / foot;
                    veil(row, 0.03 + 0.84 * down.powf(1.2), deep.lerp(haze, 0.10));
                    // A tall window shows its foot, which is to be lost in the mist and not cut off.
                    let left = ((high - y) / (high * 0.34)).clamp(0.0, 1.0);
                    row.iter_mut().for_each(|pixel| pixel[3] *= left * left * (3.0 - 2.0 * left));
                });

                image
            }
            Kind::Prop(_) => {
                let mut image = image.brush(1);
                // A shadow that goes on beyond the picture is gone before its edge.
                image.each_row(|_, row| {
                    for (x, pixel) in row.iter_mut().enumerate().filter(|(_, pixel)| pixel[3] < 0.97) {
                        pixel[3] *= step(0.0, 0.42, (x as i32 + left) as f32 / shot.wide as f32);
                    }
                });

                image
            }
            Kind::Bush => {
                let mut image = image;
                image.each_row(|_, row| veil(row, 0.72, deep * 0.55));

                image.soften(blur(1.65))
            }
            Kind::Crate(_) => image.brush(1),
            Kind::Row(nth) => {
                let (least, color) = [(0.66, 0.98), (0.48, 0.78), (0.30, 0.42)][nth];
                let mut image = image.brush(reach(2));
                image.each_row(|y, row| {
                    let down = ((y as i32 + top) as f32 / shot.high as f32).clamp(0.0, 1.0);
                    veil(row, least + (1.0 - least) * down.powf(2.2) * 0.94, deep.lerp(haze, color));
                });

                // It is out of focus, a little.
                image.soften(blur(if nth == 2 { 1.5 } else { 0.8 }))
            }
        }
    }
}

/// Puts the air between.
fn veil(row: &mut [[f32; 4]], by: f32, color: Vec3) {
    for [r, g, b, _] in row {
        *r += (color.x - *r) * by;
        *g += (color.y - *g) * by;
        *b += (color.z - *b) * by;
    }
}
