//! The city: the sky, three rows of houses that go by slower the farther they are, and the
//! roofs that are run on with what stands on them.

use dotlottie_script::{viewport, Affine, Gradient, Group, Picture, Point, Shape, Size};
use emberline_art::parts::{self, COUNT};
use emberline_core::level::{row_size, Hour, Thing, HOUSES, ROWS};

use crate::{
    course::Course,
    geo::{p, P},
    glow,
    hue::Hue,
    physics::{Look, Physics},
    stops,
    studio::Studio,
    PX,
};

/// How far a house is seen to the left of its edge and above its roof, as it is drawn.
const HOUSE_AT: P = p(-0.5, -4.4);
const HOUSE_SIZE: P = p(1.8, 12.4);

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

/// Which picture that is, of those.
pub fn prop(thing: Thing) -> Option<usize> {
    look(thing).map(|(nth, ..)| nth)
}

const PROPS: usize = 8;
/// The picture of what is before the runner.
const PIPE: usize = parts::PROPS + 3;
/// How many crates of each kind are shown at once.
const CRATES: usize = 9;

/// How a row of houses goes by.
struct Row {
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
    /// By their numbers: what each is within, so that it is where it belongs among the others, and
    /// what is up of it. All that is of one picture has the same pixels.
    slots: [Group; COUNT],
    pictures: [Vec<Picture>; COUNT],
    /// How fine that is.
    fine: [usize; COUNT],
    sun: [Shape; 3],
    rows: [Row; 3],
    fog: [Shape; 3],
    /// What the camera went down by, as far as it is not forgotten.
    slow: f32,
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
    /// `behind` and `before` are in the world, on both sides of the runner, and `crates` between them.
    pub fn new(behind: &Group, crates: &Group, before: &Group) -> Self {
        let back = Group::new();
        let front = Group::new();
        let slots: [Group; COUNT] = std::array::from_fn(|_| Group::new());
        back.add(&slots[parts::SKY]);
        for slot in slots[parts::HOUSES..parts::BUSH].iter().chain(&slots[parts::PROPS..PIPE]).chain(&slots[PIPE + 1..parts::SKY]) {
            behind.add(slot);
        }
        for slot in &slots[parts::CRATES..parts::PROPS] {
            crates.add(slot);
        }
        before.add(&slots[PIPE]);
        let sun: [Shape; 3] = std::array::from_fn(|_| Shape::new());
        back.add(&sun[0]).add(&sun[1]);
        let mut places = [(6.0, 585.0), (13.0, 600.0), (30.0, 640.0)].into_iter();
        let rows = ROWS.map(|(_, wide, [_, high])| {
            let (fine, foot) = places.next().unwrap_or((1.0, 0.0));
            let [high, low] = row_size(wide, high);

            Row { fine, wide, foot, high, low }
        });
        // The air between them, that the sun is in.
        let fog = FOGS.map(|[top, _]| {
            let shape = Shape::new();
            shape.rect(-4000.0, top, 9000.0, 3000.0, 0.0);
            shape
        });
        for (slot, fog) in slots[parts::ROWS..].iter().zip(&fog) {
            back.add(slot).add(fog);
        }
        // It shines over what is before it as well.
        front.add(&sun[2]).add(&slots[parts::BUSH]);

        Self { back, front, slots, pictures: [const { Vec::new() }; COUNT], fine: [0; COUNT], sun, rows, fog, slow: 0.0, hue: Hue::of(Hour::Dusk) }
    }

    /// Has it be seen in another hour. Its pictures are for `hang` to put up.
    pub fn paint(&mut self, hue: &'static Hue) {
        self.hue = hue;
        self.pictures.iter_mut().flat_map(|pictures| pictures.drain(..)).for_each(|picture| picture.detach());
        for ((light, radius), (color, alpha)) in self.sun.iter().zip(LIGHTS).zip(hue.lights) {
            glow::paint(light, radius, color, alpha);
        }
        for ((fog, [top, foot]), colors) in self.fog.iter().zip(FOGS).zip(&hue.fog) {
            let gradient = Gradient::linear(Point::new(0.0, top), Point::new(0.0, foot));
            stops(&gradient, colors);
            fog.fill_gradient(&gradient);
        }
    }

    /// Puts up those pictures that are there and not up yet, or for rougher ones.
    pub fn hang(&mut self, studio: &Studio) {
        for (what, (slot, pictures)) in self.slots.iter().zip(&mut self.pictures).enumerate() {
            let Some((fine, picture)) = studio.picture(what).filter(|(fine, _)| pictures.is_empty() || *fine > self.fine[what]) else { continue };
            self.fine[what] = *fine;
            pictures.drain(..).for_each(|picture| picture.detach());
            let (count, [wide, high]) = match what {
                parts::ROWS..parts::HOUSES => {
                    let row = &self.rows[what - parts::ROWS];
                    (2, [row.wide * row.fine, (row.high + row.low) * row.fine])
                }
                parts::HOUSES..parts::BUSH => (1, [(HOUSES[what - parts::HOUSES].width() + HOUSE_SIZE.x) * PX, HOUSE_SIZE.y * PX]),
                parts::BUSH => (2, [5.4 * FRONT, 3.1 * FRONT]),
                parts::CRATES..parts::PROPS => (CRATES, [0.52 * PX; 2]),
                // These get their size where they are put.
                parts::SKY => (1, [1.0; 2]),
                _ => (2, [1.0; 2]),
            };
            // Of what stands on the roofs `stand` shows as much as there is.
            let is_seen = matches!(what, parts::ROWS..parts::HOUSES | parts::BUSH | parts::SKY);
            for _ in 0..count {
                let one = picture.duplicate();
                one.set_size(wide, high).set_visible(is_seen);
                slot.add(&one);
                pictures.push(one);
            }
        }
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
        for sky in &self.pictures[parts::SKY] {
            sky.set_size(scale, scale * 0.5625);
            sky.set_position(sun.x - SUN.x * scale, sun.y - SUN.y * scale * 0.5625);
        }
        let bright = sun + p((self.hue.light_at.x - SUN.x) * scale, (self.hue.light_at.y - SUN.y) * scale * 0.5625);
        for light in &self.sun {
            light.set_position(bright.x, bright.y);
        }
        // This one is not at the back with the others.
        self.sun[2].set_position(bright.x, bright.y + lift);
        // They go by faster than what is run on, and only now and then.
        for (nth, picture) in self.pictures[parts::BUSH].iter().enumerate() {
            const APART: f32 = 5200.0;

            let x = (nth as f32 * 2100.0 + 2600.0 - camera.x * PX * 1.7).rem_euclid(APART) - 800.0;
            picture.set_position(x, seen.y + seen.height - [1.05, 1.45][nth] * FRONT - (down * 40.0).min(0.0));
        }
        for ((row, fog), pictures) in self.rows.iter().zip(&self.fog).zip(&self.pictures[parts::ROWS..]) {
            let wide = row.wide * row.fine;
            let x = -(camera.x * row.fine).rem_euclid(wide);
            let y = row.foot - row.high * row.fine - down * row.fine;
            // The second is to the right of the first, or to its left where that is seen.
            let left = if x > seen.x { x - wide } else { x };
            for (nth, picture) in pictures.iter().enumerate() {
                picture.set_position(left + nth as f32 * (wide - 1.0), y);
            }
            fog.set_position(0.0, -down * row.fine);
        }
    }

    /// Puts the roofs, and what is on them.
    pub fn stand(&mut self, course: &Course, physics: &Physics, t: f32, middle: P) {
        const FAR: f32 = 12.0;

        let mut is_used = [false; 5];
        let mut used = [0; PROPS];
        for roof in &course.roofs {
            let is_near = roof.right() + 2.0 > middle.x - FAR && roof.at.x - 1.0 < middle.x + FAR;
            let nth = roof.piece.house as usize;
            if is_near && !is_used[nth] {
                is_used[nth] = true;
                let at = (roof.at + HOUSE_AT) * PX;
                for picture in &self.pictures[parts::HOUSES + nth] {
                    picture.set_position(at.x, at.y).set_visible(true);
                }
            }
            for stood in &roof.things {
                let Some((kind, [left, top, right, foot], _)) = look(stood.thing) else { continue };
                if (stood.at.x - middle.x).abs() > FAR + 3.0 || used[kind] > 1 {
                    continue;
                }
                let Some(picture) = self.pictures[parts::PROPS + kind].get(used[kind]) else { continue };
                used[kind] += 1;
                picture.set_size((left + right) * PX, (top + foot) * PX);
                picture.set_position((stood.at.x - left) * PX, (stood.at.y - top) * PX).set_visible(true);
            }
        }
        for (nth, _) in is_used.iter().enumerate().filter(|(_, is_used)| !**is_used) {
            for picture in &self.pictures[parts::HOUSES + nth] {
                picture.set_visible(false);
            }
        }
        for (kind, count) in used.into_iter().enumerate() {
            for picture in self.pictures[parts::PROPS + kind].iter().skip(count) {
                picture.set_visible(false);
            }
        }

        let mut next = [0; 3];
        for loose in physics.loose.iter().flatten() {
            let Look::Crate(kind) = loose.look else { continue };
            let kind = usize::from(kind) % 3;
            if (loose.now.at.x - middle.x).abs() > FAR {
                continue;
            }
            let Some(picture) = self.pictures[parts::CRATES + kind].get(next[kind]) else { continue };
            next[kind] += 1;
            let spot = loose.before.lerp(loose.now, t);
            let (sin, cos) = spot.turn.sin_cos();
            let half = 0.26 * PX;
            let (x, y) = (spot.at.x * PX, spot.at.y * PX);
            picture.set_transform(Affine { a: cos, b: sin, c: -sin, d: cos, tx: x - half * cos + half * sin, ty: y - half * sin - half * cos });
            picture.set_visible(true);
        }
        for (pictures, next) in self.pictures[parts::CRATES..].iter().zip(next) {
            pictures[next..].iter().for_each(|picture| {
                picture.set_visible(false);
            });
        }
    }
}
