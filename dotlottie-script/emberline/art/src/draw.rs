//! Draws a scene. What is sharp is looked at for every pixel: what stands there, its paint, where
//! the sun is, and what a pane shows. The light that comes from all around changes slowly along a
//! wall, so that is gathered for one pixel of many and spread to those that are of the same wall.

use std::cell::RefCell;

use emberline_core::math::Vec3;

use crate::{
    hour::Hour,
    light::{Tracer, OPEN, SUNNY, SUNS},
    plan::Plan,
    scene::{Beam, Dice, Form, Surface},
};

/// What is seen of a scene: from the left and the top of it, in metres, at so many pixels each.
#[derive(Clone, Copy)]
pub struct Shot {
    pub left: f32,
    pub top: f32,
    pub scale: f32,
    pub wide: usize,
    pub high: usize,
    /// How many times as large as at last the pixels are, each way.
    pub by: usize,
    /// Leaves the ground at y = 0 out, but for the shadows on it. It is so deep.
    pub shadows: Option<[f32; 2]>,
    pub lean: [f32; 2],
    /// Pixels from one to the next of those that light is gathered for.
    pub every: i32,
}

/// A part of a picture, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub wide: usize,
    pub high: usize,
}

/// A part of a picture as light, with how much of it is there.
#[derive(Clone)]
pub struct Image {
    pub area: Area,
    pub pixels: Vec<[f32; 4]>,
}

/// Which thing is seen where nothing is, and which is the ground.
const NONE: u32 = u32::MAX;
const GROUND: u32 = u32::MAX - 1;

#[derive(Clone, Copy)]
struct Seen {
    thing: u32,
    at: Vec3,
    normal: Vec3,
}

const NOTHING: Seen = Seen { thing: NONE, at: Vec3::ZERO, normal: Vec3::Y };

/// From how many sides light is gathered, for each pixel that it is. Each of 16 that are next to each other has others.
const SIDES: usize = 16;
/// The same for a pixel that none of them is like.
const OWN_SIDES: usize = 16;
/// And for a part of the outside of a thing.
const ON_SIDES: u32 = 24;

/// The light from all around on each part of the outside of each thing, as far as it was asked
/// for. It is of one hour and one scene.
#[derive(Default)]
pub struct Sides(RefCell<Table<Vec3>>, RefCell<Table<[Slope; 2]>>);

/// Light that changes evenly with the way that a ball faces.
#[derive(Clone, Copy)]
struct Slope {
    middle: Vec3,
    light: Vec3,
    /// By how much it changes along each axis.
    by: [Vec3; 3],
}

impl Slope {
    /// The one that fits best to what is known at some places.
    fn of(places: &[(Vec3, Vec3)]) -> Self {
        /// How sure it is that it does not change, so that a few places do not tell too much.
        const CALM: f32 = 0.03;

        let each = 1.0 / places.len().max(1) as f32;
        let (middle, light) = places.iter().fold((Vec3::ZERO, Vec3::ZERO), |sum, place| (sum.0 + place.0 * each, sum.1 + place.1 * each));
        // How the ways that they face change together, and how the light does with them.
        let (mut ways, mut by) = ([Vec3::ZERO; 3], [Vec3::ZERO; 3]);
        for (normal, at) in places {
            let (off, change) = (*normal - middle, *at - light);
            for (axis, part) in [off.x, off.y, off.z].into_iter().enumerate() {
                ways[axis] += off * (part * each);
                by[axis] += change * (part * each);
            }
        }
        ways[0].x += CALM;
        ways[1].y += CALM;
        ways[2].z += CALM;
        // It is the same as its own mirror, so its columns are its rows.
        let [a, b, c] = ways;
        let turned = [b.cross(c), c.cross(a), a.cross(b)].map(|row| row * (1.0 / a.dot(b.cross(c))));

        Self { middle, light, by: turned.map(|row| by[0] * row.x + by[1] * row.y + by[2] * row.z) }
    }

    fn at(&self, normal: Vec3) -> Vec3 {
        let off = normal - self.middle;
        let light = self.light + self.by[0] * off.x + self.by[1] * off.y + self.by[2] * off.z;
        let least = self.light * 0.2;

        Vec3::new(light.x.max(least.x), light.y.max(least.y), light.z.max(least.z))
    }
}

/// Things by a number that is not 0. At most half of it is full.
struct Table<T>(Vec<(u64, Option<T>)>, usize);

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self((0..1024).map(|_| (0, None)).collect(), 0)
    }
}

impl<T> Table<T> {
    /// Where that is, or is to be.
    fn place(&self, number: u64) -> usize {
        let last = self.0.len() - 1;
        let mut nth = (number.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as usize & last;
        while self.0[nth].0 != number && self.0[nth].0 != 0 {
            nth = (nth + 1) & last;
        }

        nth
    }

    fn get(&mut self, number: u64) -> Option<&mut T> {
        let place = self.place(number);

        self.0[place].1.as_mut()
    }

    fn set(&mut self, number: u64, one: T) {
        if self.1 * 2 >= self.0.len() {
            let larger = (0..self.0.len() * 2).map(|_| (0, None)).collect();
            for (number, one) in std::mem::replace(&mut self.0, larger).into_iter().filter(|(number, _)| *number != 0) {
                let place = self.place(number);
                self.0[place] = (number, one);
            }
        }
        let place = self.place(number);
        self.1 += usize::from(self.0[place].0 == 0);
        self.0[place] = (number, Some(one));
    }
}

/// What is known of the light at small things: for some pixels of each, by where they are.
type Spots = Table<Spot>;

struct Spot {
    x: i32,
    y: i32,
    seen: Seen,
    /// From all around, and what is seen in it, once that was asked for.
    light: Option<Vec3>,
    mirror: Option<Vec3>,
}

/// One pixel of a square that is so large, as a power of two.
const SPOT: i32 = 2;

fn spot_number(x: i32, y: i32, thing: u32) -> u64 {
    (u64::from(thing) + 1) << 32 | ((x as u64 & 0xFFFF) << 16) | (y as u64 & 0xFFFF)
}

/// Those of a square of 16, not in order.
const PATTERN: [u32; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];

/// What is rougher than that shows no more than a blur.
const ROUGH: f32 = 0.2;

/// Light that some pixels have together: of the last ones of each column.
struct Known(Vec<(i32, i32, u32, Vec3, Vec3)>);

impl Known {
    fn new(area: Area) -> Self {
        Self(vec![(0, i32::MIN, 0, Vec3::ZERO, Vec3::ZERO); 4 * (area.wide / 2 + 2)])
    }

    fn of(&mut self, x: i32, y: i32, seen: &Seen, find: impl FnOnce(&mut Dice) -> Vec3) -> Vec3 {
        let (x, y) = (x >> 1, y >> 1);
        let places = self.0.len() / 4;
        // Four for each, as there may be edges between them.
        let place = 4 * (x.rem_euclid(places as i32) as usize);
        for known in &self.0[place..place + 4] {
            if (known.0, known.1, known.2) == (x, y, seen.thing) && known.3.dot(seen.normal) > 0.9 {
                return known.4;
            }
        }
        let light = find(&mut dice(x, y, 5 + u64::from(seen.thing)));
        self.0.copy_within(place..place + 3, place + 1);
        self.0[place] = (x, y, seen.thing, seen.normal, light);

        light
    }
}

/// Light from all around at a place.
#[derive(Clone, Copy)]
struct Cell {
    seen: Seen,
    light: Vec3,
    /// What is seen in it and 1, if it is a rough mirror.
    mirror: Reflection,
}

type Reflection = (Vec3, f32);

const DARK: Reflection = (Vec3::ZERO, 0.0);

struct Cells {
    left: i32,
    top: i32,
    wide: i32,
    high: i32,
    all: Vec<Cell>,
}

struct Artist<'a> {
    tracer: Tracer<'a>,
    eye: &'a Beam,
    shot: Shot,
    way: Vec3,
    /// What is known of the light on each side of each thing.
    sides: &'a Sides,
}

impl Area {
    pub fn grown(self, by: usize) -> Self {
        Self { left: self.left - by as i32, top: self.top - by as i32, wide: self.wide + 2 * by, high: self.high + 2 * by }
    }

    pub fn places(self) -> impl Iterator<Item = (i32, i32)> {
        (0..self.high as i32).flat_map(move |y| (0..self.wide as i32).map(move |x| (self.left + x, self.top + y)))
    }
}

impl Image {
    pub fn at(&self, x: i32, y: i32) -> [f32; 4] {
        self.pixels[(y - self.area.top) as usize * self.area.wide + (x - self.area.left) as usize]
    }
}

fn dice(x: i32, y: i32, nth: u64) -> Dice {
    let mut dice = Dice((y as u64) << 32 ^ (x as u32 as u64) << 8 ^ nth.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x9E37_79B9);
    dice.roll();
    dice.roll();

    dice
}

/// One of the ways out from a surface, more of them straight up from it.
fn way_out(normal: Vec3, turn: f32, up: f32) -> Vec3 {
    let up = 1.0 - 2.0 * up;
    let flat = (1.0 - up * up).max(0.0).sqrt();
    let turn = turn * std::f32::consts::TAU;

    (normal + Vec3::new(flat * turn.cos(), up, flat * turn.sin()) * 0.999).unit()
}

/// Where the `nth` of evenly spread places is.
fn spread(nth: u32) -> [f32; 2] {
    // Two numbers that never line up: a place moves by them each time.
    let step = |by: u32| (nth.wrapping_mul(by).wrapping_add(0x8000_0000) >> 8) as f32 / 16_777_216.0;

    [step(0xC13F_A9A9), step(0x91E1_0DA6)]
}

impl Artist<'_> {
    /// What is seen at a place in the picture, in pixels.
    fn see(&self, x: f32, y: f32) -> Seen {
        let shot = &self.shot;
        let at = Vec3::new(x / shot.scale + shot.left, shot.top - y / shot.scale, 0.0);
        let from = at - self.way * (60.0 / self.way.z.abs());
        if let Some(hit) = self.eye.hit(self.tracer.scene, from) {
            return Seen { thing: hit.thing as u32, at: hit.at, normal: hit.normal };
        }
        if let Some([near, far]) = shot.shadows {
            let back = at.y / shot.lean[1].max(1e-6);
            if (far..near).contains(&-back) {
                return Seen { thing: GROUND, at: Vec3::new(at.x - shot.lean[0] * back, 0.0, -back), normal: Vec3::Y };
            }
        }

        NOTHING
    }

    /// Whether a part of the sun shines there.
    fn is_sunny(&self, seen: &Seen, nth: usize) -> bool {
        let sun = &self.tracer.suns[nth % SUNS];

        seen.normal.dot(sun.way()) > 0.0 && sun.is_clear(self.tracer.scene, seen.at + seen.normal * 2e-3)
    }

    /// How much of the sun gets there. Four pixels that are next to each other look for a quarter
    /// of its parts each.
    fn sun(&self, seen: &Seen, x: i32, y: i32) -> f32 {
        let first = ((x & 1) + 2 * (y & 1)) as usize;

        (first..SUNS).step_by(4).filter(|&nth| self.is_sunny(seen, nth)).count() as f32 / (SUNS / 4) as f32
    }

    /// What light comes from all around, from so many sides.
    fn gather(&self, seen: &Seen, first: u32, sides: usize) -> Vec3 {
        let from = seen.at + seen.normal * 2e-3;
        let mut sum = Vec3::ZERO;
        for nth in 0..sides as u32 {
            let [turn, up] = spread(first + nth * 16);
            let way = way_out(seen.normal, turn, up);
            if seen.thing == GROUND {
                if self.tracer.scene.hit(from, way, OPEN).is_none() {
                    sum.x += 1.0;
                }
            } else {
                sum += self.from(from, way, nth as usize);
            }
        }

        sum * (1.0 / sides as f32)
    }

    /// The light that comes from there. What it was turned by before is known by the side.
    fn from(&self, from: Vec3, way: Vec3, nth: usize) -> Vec3 {
        let Some(hit) = self.tracer.scene.hit(from, way, 1e4) else { return self.tracer.hour.sky(way) };
        let surface = self.tracer.look(&hit);
        let seen = Seen { thing: hit.thing as u32, at: hit.at, normal: if hit.normal.dot(way) > 0.0 { -hit.normal } else { hit.normal } };
        let sun = if self.is_sunny(&seen, nth) { self.tracer.sun_on(seen.normal) } else { Vec3::ZERO };
        let light = surface.color.times(sun + self.on_side(&seen));
        let shine = Tracer::shine(&surface, way, seen.normal);
        // What is in a mirror that is seen in a mirror is the sky, more or less.
        let light = if shine > 0.0 { light.lerp(self.tracer.hour.sky(way - seen.normal * (2.0 * way.dot(seen.normal))) * 0.6, shine) } else { light };
        let light = light + surface.light * self.tracer.hour.lamps;

        Vec3::new(light.x.min(9.0), light.y.min(9.0), light.z.min(9.0))
    }

    /// The light from all around on a part of the outside of a thing, as it is in the middle of it.
    fn on_side(&self, seen: &Seen) -> Vec3 {
        let scene = self.tracer.scene;
        let (part, places, normal) = scene.things[seen.thing as usize].form.patch(seen.at, seen.normal);
        let number = (u64::from(seen.thing) + 1) << 36 | part;
        if let Some(light) = self.sides.0.borrow_mut().get(number).copied() {
            return light;
        }
        // Not from where something else stands, as there it is dark.
        let from = places.map(|place| place + normal * 2e-3).into_iter().find(|place| !scene.is_within(*place));
        let from = from.unwrap_or(seen.at + seen.normal * 2e-3);
        let mut dice = Dice(number.wrapping_mul(7919));
        dice.roll();
        dice.roll();
        let mut sum = Vec3::ZERO;
        for nth in 0..ON_SIDES {
            let [turn, up] = spread(nth);
            sum += self.tracer.light(from, way_out(normal, turn, up), 2, false, &mut dice).unwrap_or(Vec3::ZERO);
        }
        let light = sum * (1.0 / ON_SIDES as f32);
        self.sides.0.borrow_mut().set(number, light);

        light
    }

    fn cells(&self, area: Area) -> Cells {
        let every = self.shot.every;
        // Two more around those that are next to a pixel, to smooth them with.
        let left = area.left.div_euclid(every) - 3;
        let top = area.top.div_euclid(every) - 3;
        let wide = (area.left + area.wide as i32).div_euclid(every) + 4 - left;
        let high = (area.top + area.high as i32).div_euclid(every) + 4 - top;
        let raw: Vec<Cell> = (0..wide * high)
            .map(|nth| {
                let (x, y) = (left + nth % wide, top + nth / wide);
                let middle = |at: i32| (at * every + every / 2) as f32;
                let seen = self.see(middle(x), middle(y));
                if seen.thing == NONE || self.is_ball(&seen) {
                    return Cell { seen, light: Vec3::ZERO, mirror: DARK };
                }
                // Those of a square of 16 have a pattern each, that is not in order.
                let first = PATTERN[(y & 3) as usize * 4 + (x & 3) as usize];

                let surface = self.paint(&seen);
                let mirror = if surface.shine > 0.0 && surface.rough > ROUGH { (self.mirror(&seen, surface.rough, 8, &mut dice(x, y, 1)), 1.0) } else { DARK };

                Cell { seen, light: self.gather(&seen, first, SIDES), mirror }
            })
            .collect();
        let mut all = raw.clone();
        for y in 2..high - 2 {
            for x in 2..wide - 2 {
                let own = &raw[(y * wide + x) as usize];
                if own.seen.thing == NONE {
                    continue;
                }
                let (mut sum, mut mirror, mut count) = (Vec3::ZERO, DARK, 0.0);
                for dy in -2..=2_i32 {
                    for dx in -2..=2_i32 {
                        let near = &raw[((y + dy) * wide + x + dx) as usize];
                        // Half of those at the edge, so that each pattern counts the same.
                        let by = if dx.abs() == 2 { 0.5 } else { 1.0 } * if dy.abs() == 2 { 0.5 } else { 1.0 };
                        let by = by * alike(&own.seen, &near.seen) * close(&own.seen, &near.seen, 0.5);
                        sum += near.light * by;
                        mirror = (mirror.0 + near.mirror.0 * by, mirror.1 + near.mirror.1 * by);
                        count += by;
                    }
                }
                let own = &mut all[(y * wide + x) as usize];
                (own.light, own.mirror) = (sum * (1.0 / count), if mirror.1 > 0.0 { (mirror.0 * (1.0 / mirror.1), 1.0) } else { DARK });
            }
        }

        Cells { left, top, wide, high, all }
    }

    /// Leaves are balls, and too small to have the light of others that are next to them.
    fn is_ball(&self, seen: &Seen) -> bool {
        seen.thing < GROUND && matches!(self.tracer.scene.things[seen.thing as usize].form, Form::Ball(..))
    }

    /// What is seen in a mirror there, of so many rays.
    fn mirror(&self, seen: &Seen, rough: f32, rays: usize, dice: &mut Dice) -> Vec3 {
        /// The sun is small, so few of them would find it.
        const GLOWS: usize = 12;

        let from = seen.at + seen.normal * 2e-3;
        let glows = if rough > ROUGH { GLOWS } else { 1 };
        let (mut sum, mut glow) = (Vec3::ZERO, 0.0);
        for _ in 0..rays {
            let mut to = Vec3::ZERO;
            for _ in 0..glows {
                to = Tracer::mirrored(self.way, seen.normal, rough, dice);
                glow += self.tracer.glow(to);
            }
            sum += self.from(from, to, (dice.roll() * SUNS as f32) as usize);
        }

        sum * (1.0 / rays as f32) + self.tracer.glint(from, glow / (rays * glows) as f32)
    }

    /// The light from all around at a pixel, and what is seen in it if it is a rough mirror: of
    /// those cells that are like it, or else its own.
    fn around(&self, cells: &Cells, seen: &Seen, paint: &Surface, [x, y]: [i32; 2], spots: &mut Spots) -> (Vec3, Vec3) {
        let by = 1.0 / self.shot.every as f32;
        let (u, v) = ((x as f32 + 0.5) * by - 0.5, (y as f32 + 0.5) * by - 0.5);
        let (cx, cy) = (u.floor(), v.floor());
        let (fx, fy) = (u - cx, v - cy);
        let (cx, cy) = (cx as i32 - cells.left, cy as i32 - cells.top);
        let (mut sum, mut mirror, mut count, mut all) = (Vec3::ZERO, DARK, 0.0, 0.0);
        for (dx, dy, by) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
            let (x, y) = ((cx + dx).clamp(0, cells.wide - 1), (cy + dy).clamp(0, cells.high - 1));
            let near = &cells.all[(y * cells.wide + x) as usize];
            let by = (by + 0.01) * alike(seen, &near.seen);
            all += by;
            let by = by * close(seen, &near.seen, 0.3);
            sum += near.light * by;
            mirror = (mirror.0 + near.mirror.0 * by, mirror.1 + near.mirror.1 * by);
            count += by;
        }
        let is_shiny = paint.shine > 0.0 && paint.rough > ROUGH;
        if self.is_ball(seen) {
            return self.on_ball(seen, paint.rough);
        }
        if all <= 0.03 {
            return self.on_spots(seen, paint.rough, is_shiny, [x, y], spots);
        }
        let mirror = if !is_shiny {
            Vec3::ZERO
        } else if mirror.1 > 0.02 * count {
            mirror.0 * (1.0 / mirror.1)
        } else {
            self.on_spots(seen, paint.rough, is_shiny, [x, y], spots).1
        };

        (sum * (1.0 / count), mirror)
    }

    /// The same for a ball: all that is seen of it is looked at together.
    fn on_ball(&self, seen: &Seen, rough: f32) -> (Vec3, Vec3) {
        /// Where to look from, and how often in all.
        const PLACES: usize = 32;
        const RAYS: usize = 400;

        let known = self.sides.1.borrow_mut().get(u64::from(seen.thing) + 1).copied();
        let [light, mirror] = known.unwrap_or_else(|| {
            let Form::Ball(middle, radius) = self.tracer.scene.things[seen.thing as usize].form else { unreachable!("it is a ball") };
            let front = self.way * -1.0;
            let side = front.cross(Vec3::Y).unit();
            let up = side.cross(front);
            let is_seen = |normal: &Vec3| {
                let at = middle + *normal * radius;
                let shot = &self.shot;
                let there = self.see((at.x - at.z * shot.lean[0] - shot.left) * shot.scale, (shot.top - at.y + at.z * shot.lean[1]) * shot.scale);

                there.thing == seen.thing && there.normal.dot(*normal) > 0.9
            };
            // All over what faces the eye.
            let mut places: Vec<Vec3> = (0..PLACES)
                .map(|nth| {
                    let out = ((nth as f32 + 0.5) / PLACES as f32).sqrt() * 0.98;
                    let (y, x) = (nth as f32 * 2.399_963).sin_cos();

                    side * (x * out) + up * (y * out) + front * (1.0 - out * out).sqrt()
                })
                .filter(is_seen)
                .collect();
            if places.is_empty() {
                places.push(seen.normal);
            }
            let rays = (RAYS / places.len()).max(8);
            let mut dice = dice(seen.thing as i32, 0, 6);
            let of = |light: &mut dyn FnMut(usize, &Seen) -> Vec3| {
                let all: Vec<(Vec3, Vec3)> =
                    places.iter().enumerate().map(|(nth, &normal)| (normal, light(nth, &Seen { at: middle + normal * radius, normal, ..*seen }))).collect();

                Slope::of(&all)
            };
            let slopes = [of(&mut |nth, seen| self.gather(seen, PATTERN[nth % 16] + seen.thing * 7, rays)), of(&mut |_, seen| self.mirror(seen, rough, rays / 4, &mut dice))];
            self.sides.1.borrow_mut().set(u64::from(seen.thing) + 1, slopes);

            slopes
        });

        (light.at(seen.normal), mirror.at(seen.normal))
    }

    /// The same for what is too small for cells: from those pixels of the same thing that are near.
    fn on_spots(&self, seen: &Seen, rough: f32, is_shiny: bool, [x, y]: [i32; 2], spots: &mut Spots) -> (Vec3, Vec3) {
        /// How many pixels away one may be.
        const REACH: f32 = 7.0;

        // How much one counts, and what is known there.
        let look = |spot: &mut Spot| {
            let off = ((spot.x - x) as f32).hypot((spot.y - y) as f32);
            let by = (1.0 - off / REACH).max(0.0) * spot.seen.normal.dot(seen.normal).max(0.0).powi(3);
            if by <= 0.0 {
                return (Vec3::ZERO, Vec3::ZERO, 0.0);
            }
            let first = PATTERN[(spot.y >> SPOT & 3) as usize * 4 + (spot.x >> SPOT & 3) as usize] + spot.seen.thing * 7;
            let light = *spot.light.get_or_insert_with(|| self.gather(&spot.seen, first, OWN_SIDES));
            let mirror = if is_shiny { *spot.mirror.get_or_insert_with(|| self.mirror(&spot.seen, rough, 4, &mut dice(spot.x, spot.y, 5))) } else { Vec3::ZERO };

            (light * by, mirror * by, by)
        };
        let (left, top) = (x >> SPOT, y >> SPOT);
        let (mut sum, mut mirror, mut count) = (Vec3::ZERO, Vec3::ZERO, 0.0);
        for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
            if let Some(spot) = spots.get(spot_number(left + dx, top + dy, seen.thing)) {
                let one = look(spot);
                (sum, mirror, count) = (sum + one.0, mirror + one.1, count + one.2);
            }
        }
        if count < 0.05 {
            let mut spot = Spot { x, y, seen: *seen, light: None, mirror: None };
            let one = look(&mut spot);
            (sum, mirror, count) = (sum + one.0, mirror + one.1, count + one.2);
            spots.set(spot_number(left, top, seen.thing), spot);
        }

        (sum * (1.0 / count), mirror * (1.0 / count))
    }

    /// What it is painted with. How much of a mirror it is, is as seen by the eye.
    fn paint(&self, seen: &Seen) -> Surface {
        let scene = self.tracer.scene;
        if seen.thing >= GROUND {
            return Surface::matte(Vec3::ZERO);
        }
        let paint = scene.paints[scene.things[seen.thing as usize].paint](seen.at, seen.normal);

        Surface { shine: Tracer::shine(&paint, self.way, seen.normal), ..paint }
    }

    /// The paint of all of a pixel, where a line goes through it.
    fn fine_paint(&self, seen: &Seen) -> Surface {
        const PLACES: [[f32; 2]; 4] = [[-0.125, -0.375], [0.375, -0.125], [0.125, 0.375], [-0.375, 0.125]];

        let mut sum = Surface { rough: 0.0, ..Surface::matte(Vec3::ZERO) };
        for [x, y] in PLACES {
            // As far from there along the wall as it is in the picture.
            let off = Vec3::new(x, y, 0.0) * (1.0 / self.shot.scale);
            let back = seen.normal.dot(off) / seen.normal.dot(self.way).min(-0.05);
            let part = self.paint(&Seen { at: seen.at + off - self.way * back, ..*seen });
            sum.color += part.color * 0.25;
            sum.light += part.light * 0.25;
            sum.shine += part.shine * 0.25;
            sum.rough += part.rough * part.shine * 0.25;
        }
        // Only what is a mirror counts for how rough it is.
        sum.rough = if sum.shine > 0.0 { sum.rough / sum.shine } else { 1.0 };

        sum
    }

    /// The light from there to the eye, and how opaque it is.
    fn shade(&self, seen: &Seen, surface: &Surface, sun: f32, (around, mirror): (Vec3, Vec3), own: impl FnOnce() -> Vec3) -> [f32; 4] {
        if seen.thing == NONE {
            return [0.0; 4];
        }
        if seen.thing == GROUND {
            // A shadow is of the violet of the sky.
            let Vec3 { x, y, z } = self.tracer.hour.shade;

            return [x, y, z, (1.0 - SUNNY * sun - (1.0 - SUNNY) * around.x) * 0.72];
        }
        let hour = &self.tracer.hour;
        let mut light = surface.color.times(self.tracer.sun_on(seen.normal) * sun + around);
        if surface.shine > 0.0 {
            light = light.lerp(if surface.rough > ROUGH { mirror } else { own() }, surface.shine);
        }
        light += surface.light * hour.lamps;

        [light.x.min(9.0), light.y.min(9.0), light.z.min(9.0), 1.0]
    }
}

/// How much two places are of the same wall.
fn alike(one: &Seen, other: &Seen) -> f32 {
    if other.thing == NONE || (one.thing == GROUND) != (other.thing == GROUND) {
        return 0.0;
    }
    let faces = one.normal.dot(other.normal).max(0.0);
    let off = one.normal.dot(other.at - one.at).abs();

    faces.powi(8) * (1.0 - off * 18.0).max(0.0)
}

/// How much the light at one counts for the other, as far from it as that is.
fn close(one: &Seen, other: &Seen, reach: f32) -> f32 {
    let off = (other.at - one.at) * (1.0 / reach);

    1.0 / (1.0 + off.dot(off))
}

/// Whether what is seen in two pixels next to each other is not the same.
fn is_edge(one: &Seen, other: &Seen) -> bool {
    one.thing != other.thing || one.normal.dot(other.normal) < 0.8
}

/// Whether no line goes between the paints of two pixels.
fn is_plain(one: &Surface, other: &Surface) -> bool {
    let bright = |surface: &Surface| surface.color.dot(Vec3::ONE) + surface.light.dot(Vec3::ONE);
    let (a, b) = (bright(one), bright(other));

    (a - b).abs() < 0.10 * (a + b) && (one.shine - other.shine).abs() < 0.1
}

impl Plan {
    pub fn sides(&self) -> Sides {
        Sides::default()
    }

    /// Draws a part of it as light.
    pub fn draw(&self, hour: Hour, area: Area, sides: &Sides) -> Image {
        let artist = Artist { tracer: Tracer { scene: &self.scene, suns: &self.suns, hour }, eye: &self.eye, shot: self.shot, way: self.eye.way(), sides };
        let wider = area.grown(3);
        let seen: Vec<Seen> = wider.places().map(|(x, y)| artist.see(x as f32 + 0.5, y as f32 + 0.5)).collect();
        let sun: Vec<u8> = wider
            .places()
            .zip(&seen)
            // Of those that are next to each other each looks for another part of it.
            .map(|((x, y), seen)| if seen.thing != NONE && artist.is_sunny(seen, (x + 5 * y) as usize) { 1 } else { 0 })
            .collect();
        let paints: Vec<Surface> = seen.iter().map(|seen| artist.paint(seen)).collect();
        let wide = wider.wide;
        // How many of the five pixels in a row see it, and so of 25 around.
        let mut rows = vec![0_u8; sun.len()];
        for (row, from) in rows.chunks_mut(wide).zip(sun.chunks(wide)) {
            for (to, near) in row[2..].iter_mut().zip(from.windows(5)) {
                *to = near.iter().sum();
            }
        }
        // Where they do not agree there is the edge of a shadow. It is wide, so few of them would
        // agree by chance. There each pixel looks for a quarter of the parts.
        let place = |x: i32, y: i32| (y - wider.top) as usize * wide + (x - wider.left) as usize;
        let mut shade = vec![0.0_f32; sun.len()];
        let one_more = Area { wide: area.wide + 1, high: area.high + 1, ..area };
        for (x, y) in one_more.places() {
            let nth = place(x, y);
            shade[nth] = match (0..5).map(|y| rows[nth + y * wide - 2 * wide]).sum::<u8>() {
                0 => 0.0,
                25 => 1.0,
                _ if seen[nth].thing == NONE => 0.0,
                _ => artist.sun(&seen[nth], x, y).clamp(1e-3, 1.0 - 1e-3),
            };
        }
        let cells = artist.cells(area);
        let mut panes = Known::new(area);
        let mut spots = Spots::default();
        let mut pixels = Vec::with_capacity(area.wide * area.high);
        for (x, y) in area.places() {
            let nth = place(x, y);
            let mut dice = dice(x, y, 3);
            let own = seen[nth];
            let near = [nth - 1, nth + 1, nth - wide, nth + wide];
            if near.iter().any(|&near| is_edge(&own, &seen[near])) {
                pixels.push(artist.edge(&cells, x, y, &mut spots));
                continue;
            }
            if own.thing == NONE {
                pixels.push([0.0; 4]);
                continue;
            }
            // Four pixels know of all parts of the sun.
            let sun = if shade[nth] > 0.0 && shade[nth] < 1.0 {
                [nth, nth + 1, nth + wide, nth + wide + 1].map(|near| shade[if is_edge(&own, &seen[near]) { nth } else { near }]).iter().sum::<f32>() * 0.25
            } else {
                shade[nth]
            };
            let paint = if near.into_iter().all(|near| is_plain(&paints[nth], &paints[near])) { paints[nth] } else { artist.fine_paint(&own) };
            let light = artist.around(&cells, &own, &paint, [x, y], &mut spots);
            // A window has the sky in it, which is much the same for four pixels. A puddle has more.
            let in_it = || {
                if own.normal.y > 0.5 {
                    return artist.mirror(&own, paint.rough, 3, &mut dice);
                }

                panes.of(x, y, &own, |dice| artist.mirror(&own, paint.rough, 1, dice))
            };
            pixels.push(artist.shade(&own, &paint, sun, light, in_it));
        }

        Image { area, pixels }
    }
}

impl Artist<'_> {
    /// A pixel in which there is more than one thing.
    fn edge(&self, cells: &Cells, x: i32, y: i32, spots: &mut Spots) -> [f32; 4] {
        const SIDE: usize = 4;

        let mut dice = dice(x, y, 4);
        let (mut sum, mut there) = ([0.0; 4], 0.0);
        for nth in 0..SIDE * SIDE {
            // A square that is turned a little, so that no line falls between.
            let (u, v) = ((nth % SIDE) as f32, (nth / SIDE) as f32);
            let at = |along: f32, across: f32| (along + 0.5 + (across - 1.5) * 0.25) / SIDE as f32;
            let seen = self.see(x as f32 + at(u, v), y as f32 + at(v, 3.0 - u));
            if seen.thing < GROUND {
                there += 1.0;
            }
            // Every other one is looked at more closely.
            if seen.thing == NONE || (nth + nth / SIDE) % 2 == 1 {
                continue;
            }
            // Two parts of the sun for each, all over it.
            let part = (x & 1) as usize + 2 * (y & 1) as usize + nth / 2 * 4;
            let sun = [part, part + SUNS / 2 + 2].map(|nth| if self.is_sunny(&seen, nth) { 0.5 } else { 0.0 });
            let paint = self.paint(&seen);
            let around = self.around(cells, &seen, &paint, [x, y], spots);
            let [r, g, b, alpha] = self.shade(&seen, &paint, sun[0] + sun[1], around, || self.mirror(&seen, paint.rough, 1, &mut dice));
            sum = [sum[0] + r * alpha, sum[1] + g * alpha, sum[2] + b * alpha, sum[3] + alpha];
            if seen.thing == GROUND {
                there += 2.0 * alpha;
            }
        }
        if sum[3] <= 0.0 {
            return [0.0; 4];
        }
        let by = 1.0 / sum[3];

        [sum[0] * by, sum[1] * by, sum[2] * by, (there / (SIDE * SIDE) as f32).min(1.0)]
    }
}
