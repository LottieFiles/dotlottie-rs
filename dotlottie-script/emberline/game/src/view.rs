//! The city: the sky, three rows of houses that go by slower the farther they are, and the
//! roofs that are run on with what stands on them.

use dotlottie_script::{viewport, Affine, Gradient, Group, Picture, Point, Shape, Size};
use emberline_core::level::{row_size, Hour, House, Thing, HOUSES, ROWS};

use crate::{
    course::Course,
    geo::{p, P},
    glow,
    hue::Hue,
    physics::{Look, Physics},
    stops, PX,
};

/// How far a house is seen to the left of its edge and above its roof, as it was baked.
const HOUSE_AT: P = p(-0.5, -4.4);
const HOUSE_SIZE: P = p(1.8, 12.4);

const fn name(house: House) -> &'static str {
    match house {
        House::Loft => "house-loft.webp",
        House::Brick => "house-brick.webp",
        House::Terrace => "house-terrace.webp",
        House::Tower => "house-tower.webp",
        House::Works => "house-works.webp",
    }
}

/// The picture of what stands there, how far it is seen to the left, up, to the right and down,
/// and whether it is before the runner.
const fn look(thing: Thing) -> Option<(usize, [f32; 4], bool)> {
    Some(match thing {
        Thing::Cooler => (0, [2.6, 1.5, 1.4, 0.5], false),
        Thing::Chimney => (1, [2.6, 1.9, 1.1, 0.5], false),
        Thing::Skylight => (2, [2.6, 1.2, 1.9, 0.5], false),
        Thing::Pipe => (3, [4.2, 3.7, 2.2, 0.5], true),
        Thing::Hut => (4, [4.0, 3.9, 2.9, 0.5], false),
        Thing::Tank => (5, [4.0, 5.2, 2.6, 0.5], false),
        Thing::Mast => (6, [2.6, 4.9, 1.8, 0.5], false),
        Thing::Beacon => (7, [4.4, 4.4, 2.6, 0.5], false),
        _ => return None,
    })
}

const PROPS: [&str; 8] = [
    "prop-cooler.webp",
    "prop-chimney.webp",
    "prop-skylight.webp",
    "prop-pipe.webp",
    "prop-hut.webp",
    "prop-tank.webp",
    "prop-mast.webp",
    "prop-beacon.webp",
];

/// How a row of houses goes by.
struct Row {
    pictures: [Picture; 2],
    name: &'static str,
    /// Pixels of the stage in a metre of it, and how wide it is until it begins anew.
    fine: f32,
    wide: f32,
    /// Where its foot is on the stage, and how high the picture is above that, in metres.
    foot: f32,
    high: f32,
    low: f32,
}

pub struct City {
    pub back: Group,
    /// Before the runner, and as wide as what is seen.
    pub front: Group,
    sky: Picture,
    sun: [Shape; 3],
    rows: [Row; 3],
    fog: [Shape; 3],
    /// What the camera went down by, as far as it is not forgotten.
    slow: f32,
    houses: Vec<Picture>,
    props: Vec<(usize, Picture)>,
    crates: [Vec<Picture>; 3],
    fronts: [Picture; 2],
    /// What is yet to be loaded, one in a frame.
    loads: usize,
    hue: &'static Hue,
}

/// Pixels in a metre of what goes by before the eye.
const FRONT: f32 = 118.0;
/// Where the sun is in the picture of the sky.
const SUN: P = p(0.70, 0.60);
/// Where it is to be on the stage.
const SUN_AT: P = p(0.735, 0.37);

/// From where to where the air changes, for each row of houses.
const FOGS: [[f32; 2]; 3] = [[330.0, 700.0], [360.0, 720.0], [330.0, 760.0]];
/// How large the lights are about the sun.
const LIGHTS: [f32; 3] = [620.0, 190.0, 560.0];

impl City {
    /// `behind` and `before` are in the world, on both sides of the runner.
    pub fn new(behind: &Group, before: &Group) -> Self {
        let back = Group::new();
        let front = Group::new();
        let sky = Picture::new();
        back.add(&sky);
        let sun: [Shape; 3] = std::array::from_fn(|_| Shape::new());
        back.add(&sun[0]).add(&sun[1]);
        let mut places = [(6.0, 585.0), (13.0, 600.0), (30.0, 640.0)].into_iter();
        let mut names = ["row-far.webp", "row-middle.webp", "row-near.webp"].into_iter();
        let rows = ROWS.map(|(_, wide, [_, high])| {
            let ((fine, foot), name) = (places.next().unwrap_or((1.0, 0.0)), names.next().unwrap_or(""));
            let [high, low] = row_size(wide, high);

            Row { pictures: [Picture::new(), Picture::new()], name, fine, wide, foot, high, low }
        });
        // The air between them, that the sun is in.
        let fog = FOGS.map(|[top, _]| {
            let shape = Shape::new();
            shape.rect(-4000.0, top, 9000.0, 3000.0, 0.0);
            shape
        });
        for (row, fog) in rows.iter().zip(&fog) {
            row.pictures.iter().for_each(|picture| {
                back.add(picture);
            });
            back.add(fog);
        }
        // It shines over what is before it as well.
        front.add(&sun[2]);
        let fronts = [Picture::new(), Picture::new()];
        fronts.iter().for_each(|picture| {
            front.add(picture);
        });
        let houses = HOUSES.map(|_| hidden(behind)).into();
        let props = PROPS.iter().enumerate().flat_map(|(nth, _)| [(nth, nth == 3), (nth, nth == 3)]);
        let props = props.map(|(nth, is_front)| (nth, hidden(if is_front { before } else { behind }))).collect();

        let hue = Hue::of(Hour::Dusk);

        Self { back, front, sky, sun, rows, fog, slow: 0.0, houses, props, crates: [const { Vec::new() }; 3], fronts, loads: 0, hue }
    }

    /// Has it be seen in another hour, once `load` has its pictures.
    pub fn paint(&mut self, hue: &'static Hue) {
        (self.hue, self.loads) = (hue, 0);
        for ((light, radius), (color, alpha)) in self.sun.iter().zip(LIGHTS).zip(hue.lights) {
            glow::paint(light, radius, color, alpha);
        }
        for ((fog, [top, foot]), colors) in self.fog.iter().zip(FOGS).zip(&hue.fog) {
            let gradient = Gradient::linear(Point::new(0.0, top), Point::new(0.0, foot));
            stops(&gradient, colors);
            fog.fill_gradient(&gradient);
        }
    }

    /// Loads the next picture. How much of them is there, up to 1.
    pub fn load(&mut self) -> f32 {
        let nth = self.loads;
        let all = 2 + self.rows.len() + self.houses.len() + self.props.len() / 2;
        let of = |name: &str| format!("{}{name}", self.hue.pictures);
        match nth {
            0 => {
                self.sky.load(&of("sky.webp"));
                for (picture, name) in self.fronts.iter().zip(["front-bush.webp"; 2]) {
                    picture.load(&of(name));
                    picture.set_size(5.4 * FRONT, 3.1 * FRONT);
                }
            }
            1..=3 => {
                let row = &self.rows[nth - 1];
                for picture in &row.pictures {
                    picture.load(&of(row.name));
                    picture.set_size(row.wide * row.fine, (row.high + row.low) * row.fine);
                }
            }
            4..=8 => {
                let house = HOUSES[nth - 4];
                self.houses[nth - 4].load(&of(name(house)));
                self.houses[nth - 4].set_size((house.width() + HOUSE_SIZE.x) * PX, HOUSE_SIZE.y * PX);
            }
            9 => {
                for (pictures, name) in self.crates.iter().zip(["crate-0.webp", "crate-1.webp", "crate-2.webp"]) {
                    for picture in pictures {
                        picture.load(&of(name));
                        picture.set_size(0.52 * PX, 0.52 * PX);
                    }
                }
            }
            _ if nth < all => {
                for (kind, picture) in &self.props[2 * (nth - 10)..][..2] {
                    picture.load(&of(PROPS[*kind]));
                }
            }
            _ => {}
        }
        self.loads = (nth + 1).min(all);

        self.loads as f32 / all as f32
    }

    /// Puts all of it where it is seen from the camera.
    /// `lift` is how much lower than on the stage.
    pub fn see(&mut self, stage: Size, camera: P, lift: f32, delta: f32) {
        self.back.set_position(0.0, lift);
        self.slow += (camera.y - self.slow) * (1.0 - (-0.35 * delta).exp());
        let down = (camera.y - self.slow).clamp(-5.0, 5.0);
        let seen = viewport();
        // The sky is as large as it has to be for what the canvas shows.
        let scale = (seen.width / stage.width).max(seen.height / stage.height).max(1.0) * stage.width * 1.18;
        let sun = p(SUN_AT.x * stage.width, SUN_AT.y * stage.height - down * 1.6);
        self.sky.set_size(scale, scale * 0.5625);
        self.sky.set_position(sun.x - SUN.x * scale, sun.y - SUN.y * scale * 0.5625);
        let bright = sun + p((self.hue.light_at.x - SUN.x) * scale, (self.hue.light_at.y - SUN.y) * scale * 0.5625);
        for light in &self.sun {
            light.set_position(bright.x, bright.y);
        }
        // This one is not at the back with the others.
        self.sun[2].set_position(bright.x, bright.y + lift);
        // They go by faster than what is run on, and only now and then.
        for (nth, picture) in self.fronts.iter().enumerate() {
            const APART: f32 = 5200.0;

            let x = (nth as f32 * 2100.0 + 2600.0 - camera.x * PX * 1.7).rem_euclid(APART) - 800.0;
            picture.set_position(x, seen.y + seen.height - [1.05, 1.45][nth] * FRONT - (down * 40.0).min(0.0));
        }
        for (row, fog) in self.rows.iter().zip(&self.fog) {
            let wide = row.wide * row.fine;
            let x = -(camera.x * row.fine).rem_euclid(wide);
            let y = row.foot - row.high * row.fine - down * row.fine;
            // The second is to the right of the first, or to its left where that is seen.
            let left = if x > seen.x { x - wide } else { x };
            row.pictures[0].set_position(left, y);
            row.pictures[1].set_position(left + wide - 1.0, y);
            fog.set_position(0.0, -down * row.fine);
        }
    }

    /// Puts the roofs, and what is on them.
    pub fn stand(&mut self, course: &Course, physics: &Physics, t: f32, middle: P) {
        const FAR: f32 = 12.0;

        let mut is_used = [false; 5];
        let mut used = [0; PROPS.len()];
        for roof in &course.roofs {
            let is_near = roof.right() + 2.0 > middle.x - FAR && roof.at.x - 1.0 < middle.x + FAR;
            let nth = roof.piece.house as usize;
            if is_near && !is_used[nth] {
                is_used[nth] = true;
                let at = (roof.at + HOUSE_AT) * PX;
                self.houses[nth].set_position(at.x, at.y).set_visible(true);
            }
            for stood in &roof.things {
                let Some((kind, [left, top, right, foot], _)) = look(stood.thing) else { continue };
                if (stood.at.x - middle.x).abs() > FAR + 3.0 || used[kind] > 1 {
                    continue;
                }
                let picture = &self.props[2 * kind + used[kind]].1;
                used[kind] += 1;
                picture.set_size((left + right) * PX, (top + foot) * PX);
                picture.set_position((stood.at.x - left) * PX, (stood.at.y - top) * PX).set_visible(true);
            }
        }
        for (nth, _) in is_used.iter().enumerate().filter(|(_, is_used)| !**is_used) {
            self.houses[nth].set_visible(false);
        }
        for (kind, count) in used.into_iter().enumerate() {
            (count..2).for_each(|nth| {
                self.props[2 * kind + nth].1.set_visible(false);
            });
        }

        let mut next = [0; 3];
        for loose in physics.loose.iter().flatten() {
            let Look::Crate(kind) = loose.look else { continue };
            let kind = usize::from(kind) % 3;
            if (loose.now.at.x - middle.x).abs() > FAR {
                continue;
            }
            let Some(picture) = self.crates[kind].get(next[kind]) else { continue };
            next[kind] += 1;
            let spot = loose.before.lerp(loose.now, t);
            let (sin, cos) = spot.turn.sin_cos();
            let half = 0.26 * PX;
            let (x, y) = (spot.at.x * PX, spot.at.y * PX);
            picture.set_transform(Affine { a: cos, b: sin, c: -sin, d: cos, tx: x - half * cos + half * sin, ty: y - half * sin - half * cos });
            picture.set_visible(true);
        }
        for (pictures, next) in self.crates.iter().zip(next) {
            pictures[next..].iter().for_each(|picture| {
                picture.set_visible(false);
            });
        }
    }

    /// Has there be so many crates of each kind to show.
    pub fn stock(&mut self, group: &Group, count: usize) {
        for pictures in &mut self.crates {
            pictures.extend((0..count).map(|_| hidden(group)));
        }
    }
}

fn hidden(group: &Group) -> Picture {
    let picture = Picture::new();
    picture.set_visible(false);
    group.add(&picture);

    picture
}
