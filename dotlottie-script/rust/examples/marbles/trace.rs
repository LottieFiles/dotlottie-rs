//! What every pixel sees: a ray goes out, and on through glass and off
//! mirrors, until the light it finds no longer matters.

use dotlottie_script::{jobs, Picture};

use crate::kit::F32x4;
use crate::space::{vec3, Vec3};

pub const BALLS: usize = 16;
const PACKS: usize = BALLS / 4;
const BOUNCES: usize = 6;
const FAR: f32 = 1e9;
const SUN: Vec3 = vec3(0.426, 0.82, -0.383);
const GLASS: f32 = 1.45;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stuff {
    /// With a white band around it.
    Enamel,
    Metal,
    Glass,
}

#[derive(Clone, Copy)]
pub struct Ball {
    pub at: Vec3,
    pub radius: f32,
    pub color: Vec3,
    pub stuff: Stuff,
    /// What its band goes around.
    pub pole: Vec3,
}

/// The balls, four beside each other for [`F32x4`].
pub struct Scene {
    balls: [Ball; BALLS],
    x: [F32x4; PACKS],
    y: [F32x4; PACKS],
    z: [F32x4; PACKS],
    radius: [F32x4; PACKS],
    /// How much light one keeps from what is behind it.
    solid: [F32x4; PACKS],
    /// A ball around them all: most rays go by it.
    middle: Vec3,
    reach: f32,
}

#[derive(Clone, Copy)]
pub struct Camera {
    pub at: Vec3,
    pub ahead: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    /// How much is seen: half the width of what is one away.
    pub wide: f32,
}

impl Camera {
    pub fn looking(at: Vec3, to: Vec3, wide: f32) -> Self {
        let ahead = (to - at).normalized();
        let right = vec3(0.0, 1.0, 0.0).cross(ahead).normalized();

        Self {
            at,
            ahead,
            right,
            up: ahead.cross(right),
            wide,
        }
    }

    /// The way to a point of the picture, from -1 to 1 across it.
    pub fn way(&self, across: f32, down: f32) -> Vec3 {
        let aside = self.right * (across * self.wide);

        (self.ahead + aside - self.up * (down * self.wide)).normalized()
    }
}

fn smooth(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);

    t * t * (3.0 - 2.0 * t)
}

/// The room without its lamps, as the camera sees it.
fn walls(way: Vec3) -> Vec3 {
    let low = 1.0 - way.y.clamp(0.0, 1.0);

    vec3(0.012, 0.014, 0.035).lerp(vec3(0.085, 0.05, 0.15), low * low * low)
}

/// A studio: a dark room, a wide lamp above and two narrow ones aside.
fn room(way: Vec3) -> Vec3 {
    let mut light = walls(way);
    if way.y > 0.04 {
        let (u, v) = (way.x / way.y, way.z / way.y);
        let lamp = smooth(0.92, 0.78, (u - 0.5).abs()) * smooth(0.5, 0.4, (v + 0.45).abs());
        light += vec3(5.2, 4.9, 4.5) * lamp;
    }
    let tall = smooth(0.72, 0.6, way.y) * smooth(0.03, 0.1, way.y);
    let cold = smooth(0.955, 0.975, way.x * -0.94 + way.z * 0.34);
    let warm = smooth(0.955, 0.975, way.x * 0.8 + way.z * 0.6);
    light += vec3(0.5, 1.5, 3.4) * (cold * tall);

    light + vec3(3.4, 1.1, 0.5) * (warm * tall)
}

/// How much of what comes at a slant is mirrored, after Schlick.
fn mirrored(least: f32, facing: f32) -> f32 {
    let slant = (1.0 - facing).clamp(0.0, 1.0);
    let two = slant * slant;

    least + (1.0 - least) * two * two * slant
}

impl Scene {
    pub fn new(balls: [Ball; BALLS]) -> Self {
        let pack = |of: &dyn Fn(&Ball) -> f32| {
            std::array::from_fn(|nth| {
                let [a, b, c, d] = std::array::from_fn(|lane| of(&balls[nth * 4 + lane]));

                F32x4::new(a, b, c, d)
            })
        };

        let middle =
            balls.iter().fold(Vec3::ZERO, |sum, ball| sum + ball.at) * (1.0 / BALLS as f32);
        let reach = balls
            .iter()
            .map(|ball| (ball.at - middle).length() + ball.radius);

        Self {
            middle,
            reach: reach.fold(0.0, f32::max),
            x: pack(&|ball| ball.at.x),
            y: pack(&|ball| ball.at.y),
            z: pack(&|ball| ball.at.z),
            radius: pack(&|ball| ball.radius),
            solid: pack(&|ball| {
                if ball.stuff == Stuff::Glass {
                    0.45
                } else {
                    1.0
                }
            }),
            balls,
        }
    }

    /// The first ball on the way.
    fn hit(&self, from: Vec3, way: Vec3) -> Option<(f32, usize)> {
        let to = self.middle - from;
        let along = to.dot(way);
        let square = to.dot(to);
        let reach = self.reach * self.reach;
        if square - along * along > reach || (along < 0.0 && square > reach) {
            return None;
        }
        let (dx, dy, dz) = (
            F32x4::splat(way.x),
            F32x4::splat(way.y),
            F32x4::splat(way.z),
        );
        let (fx, fy, fz) = (
            F32x4::splat(from.x),
            F32x4::splat(from.y),
            F32x4::splat(from.z),
        );
        let mut best = (FAR, 0);
        for nth in 0..PACKS {
            let (x, y, z) = (self.x[nth] - fx, self.y[nth] - fy, self.z[nth] - fz);
            let along = x * dx + y * dy + z * dz;
            let inside =
                along * along - (x * x + y * y + z * z) + self.radius[nth] * self.radius[nth];
            let is_met = inside.gt(F32x4::splat(0.0));
            if !is_met.any() {
                continue;
            }
            let far = along - inside.max(F32x4::splat(0.0)).sqrt();
            let far = is_met.select(far, F32x4::splat(FAR));
            let far = far.lt(F32x4::splat(1e-3)).select(F32x4::splat(FAR), far);
            if far.lt(F32x4::splat(best.0)).any() {
                for (lane, far) in far.to_array().into_iter().enumerate() {
                    if far < best.0 {
                        best = (far, nth * 4 + lane);
                    }
                }
            }
        }

        (best.0 < FAR).then_some(best)
    }

    /// How much of the sun and of the room gets to a point.
    fn lit(&self, at: Vec3, normal: Vec3) -> (f32, f32) {
        let to = self.middle - at;
        let along = to.dot(SUN);
        let aside = (to.dot(to) - along * along).max(0.0).sqrt();
        if aside > self.reach + along.max(0.0) * 0.17 && to.dot(to) > self.reach * self.reach * 4.0
        {
            return (1.0, 1.0);
        }
        let (ax, ay, az) = (F32x4::splat(at.x), F32x4::splat(at.y), F32x4::splat(at.z));
        let (none, one) = (F32x4::splat(0.0), F32x4::splat(1.0));
        let mut sun = one;
        let mut dark = none;
        for nth in 0..PACKS {
            let (x, y, z) = (self.x[nth] - ax, self.y[nth] - ay, self.z[nth] - az);
            let square = x * x + y * y + z * z;
            let radius = self.radius[nth];
            let along = x * F32x4::splat(SUN.x) + y * F32x4::splat(SUN.y) + z * F32x4::splat(SUN.z);
            // How far by the ball it goes, against how wide the lamp is there.
            let aside = (square - along * along).max(none).sqrt() - radius;
            let wide = along * F32x4::splat(0.17) + F32x4::splat(0.02);
            let open = (aside / wide * F32x4::splat(0.5) + F32x4::splat(0.5))
                .max(none)
                .min(one);
            let open = open * open * (F32x4::splat(3.0) - open * F32x4::splat(2.0));
            let kept = along.gt(none).select((one - open) * self.solid[nth], none);
            sun *= one - kept;
            // A ball near by takes from the room what it covers.
            let facing = x * F32x4::splat(normal.x)
                + y * F32x4::splat(normal.y)
                + z * F32x4::splat(normal.z);
            let covers =
                facing.max(none) * radius * radius / (square * square.sqrt() + F32x4::splat(1e-4));
            dark += covers * self.solid[nth];
        }
        let [a, b, c, d] = sun.to_array();

        (a * b * c * d, (1.0 - dark.sum()).max(0.06))
    }

    fn floor(at: Vec3) -> Vec3 {
        let far = (at.x * at.x + at.z * at.z).sqrt();
        // Rings let into it.
        let ring = (far * 0.9 - (far * 0.9).floor() - 0.5).abs();
        let line = smooth(0.035, 0.012, ring) * smooth(13.0, 5.0, far);

        vec3(0.02, 0.018, 0.045).lerp(vec3(0.3, 0.2, 0.62), line * 0.6)
    }

    /// The light that comes from `way`, and how many rays that took.
    pub fn look(&self, mut from: Vec3, mut way: Vec3) -> (Vec3, u32) {
        let mut light = Vec3::ZERO;
        let mut through = Vec3::ONE;
        // The lamps are seen in the marbles, and not in the room or on the floor.
        let mut is_plain = true;
        for bounce in 0..BOUNCES {
            let hit = self.hit(from, way);
            let ground = if way.y < -1e-4 { -from.y / way.y } else { FAR };
            let (far, ball) = match hit {
                Some((far, nth)) if far < ground => (far, Some(&self.balls[nth])),
                _ => (ground, None),
            };
            if far >= 90.0 {
                let seen = if is_plain { walls(way) } else { room(way) };

                return (light + through.tinted(seen), bounce as u32 + 1);
            }
            let at = from + way * far;
            let Some(ball) = ball else {
                // It goes over into the room far away.
                let haze = smooth(9.0, 34.0, vec3(at.x, 0.0, at.z).length());
                light += through.tinted(walls(Vec3::ZERO)) * haze;
                through = through * (1.0 - haze);
                let normal = vec3(0.0, 1.0, 0.0);
                let shine = mirrored(0.05, -way.y);
                let (sun, open) = self.lit(at, normal);
                let lit = vec3(3.1, 2.9, 2.7) * (sun * SUN.y) + vec3(0.62, 0.6, 0.95) * open;
                light += through.tinted(Self::floor(at).tinted(lit)) * (1.0 - shine);
                through = through * (shine * (0.4 + 0.6 * open));
                if through.x + through.y + through.z < 0.05 {
                    return (light, bounce as u32 + 1);
                }
                from = vec3(at.x, 1e-3, at.z);
                way = way.reflected(normal);
                continue;
            };

            is_plain = false;
            let normal = (at - ball.at) * (1.0 / ball.radius);
            let facing = -way.dot(normal);
            match ball.stuff {
                Stuff::Enamel => {
                    let shine = mirrored(0.06, facing);
                    let (sun, open) = self.lit(at, normal);
                    let band = smooth(0.4, 0.375, normal.dot(ball.pole).abs());
                    let color = ball.color.lerp(vec3(0.9, 0.88, 0.84), band);
                    // The floor gives back some of what falls on it.
                    let below = vec3(0.16, 0.12, 0.24) * (0.5 - normal.y * 0.5);
                    let above = vec3(0.75, 0.74, 0.95) * (0.5 + normal.y * 0.5) * open;
                    let lit =
                        vec3(2.7, 2.5, 2.3) * (sun * normal.dot(SUN).max(0.0)) + above + below;
                    light += through.tinted(color.tinted(lit)) * (1.0 - shine);
                    through = through * shine;
                    from = at + normal * 1e-3;
                    way = way.reflected(normal);
                }
                Stuff::Metal => {
                    let slant = mirrored(0.0, facing);
                    through = through.tinted(ball.color.lerp(Vec3::ONE, slant));
                    from = at + normal * 1e-3;
                    way = way.reflected(normal);
                }
                Stuff::Glass => {
                    let shine = mirrored(0.04, facing);
                    light += through.tinted(room(way.reflected(normal))) * shine;
                    // In, across and out: a ball lets out what it let in.
                    let bent = bend(way, normal, 1.0 / GLASS);
                    let across = -2.0 * bent.dot(normal) * ball.radius;
                    let out = at + bent * across;
                    let face = (out - ball.at) * (1.0 / ball.radius);
                    let deep = across / (2.0 * ball.radius);
                    let tint = Vec3::ONE.lerp(ball.color, deep * 0.85);
                    through = through.tinted(tint) * (1.0 - shine);
                    way = bend(bent, -face, GLASS);
                    from = out + face * 1e-3;
                }
            }
            if through.x + through.y + through.z < 0.05 {
                return (light, bounce as u32 + 1);
            }
        }

        (light, BOUNCES as u32)
    }
}

/// Into what light is slower in by `by`, through a face to `normal`.
fn bend(way: Vec3, normal: Vec3, by: f32) -> Vec3 {
    let facing = -way.dot(normal);
    let left = (1.0 - by * by * (1.0 - facing * facing)).max(0.0);

    (way * by + normal * (by * facing - left.sqrt())).normalized()
}

/// Light as a screen shows it: bright light goes to white and not over it.
fn shown(light: Vec3) -> [u8; 4] {
    let each = |light: f32| {
        let light = light * 0.92;
        let held = light * (2.51 * light + 0.03) / (light * (2.43 * light + 0.59) + 0.14);

        (held.clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u8
    };

    [each(light.x), each(light.y), each(light.z), 255]
}

/// What a pixel is of the light around it, to tell an edge by.
fn bright(pixel: [u8; 4]) -> i32 {
    i32::from(pixel[0]) * 3 + i32::from(pixel[1]) * 6 + i32::from(pixel[2])
}

struct Band<'a> {
    pixels: &'a mut [[u8; 4]],
    rays: u32,
}

pub struct View {
    width: usize,
    rough: Vec<[u8; 4]>,
    fine: Vec<[u8; 4]>,
    pub rays: u32,
}

const ROWS: usize = 6;

impl View {
    pub fn new(width: usize) -> Self {
        let height = width * 9 / 16;

        Self {
            width,
            rough: vec![[0, 0, 0, 255]; width * height],
            fine: vec![[0, 0, 0, 255]; width * height],
            rays: 0,
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn paint(&mut self, scene: &Scene, camera: &Camera, picture: &Picture) {
        let width = self.width;
        let height = self.rough.len() / width;
        let half = width as f32 / 2.0;
        let look = |x: f32, y: f32| {
            let way = camera.way((x - half) / half, (y - height as f32 / 2.0) / half);

            scene.look(camera.at, way)
        };
        let mut bands: Vec<Band> = self
            .rough
            .chunks_mut(width * ROWS)
            .map(|pixels| Band { pixels, rays: 0 })
            .collect();
        jobs::run(&mut bands, |nth, band| {
            for (index, pixel) in band.pixels.iter_mut().enumerate() {
                let (x, y) = (index % width, index / width + nth * ROWS);
                let (light, rays) = look(x as f32 + 0.5, y as f32 + 0.5);
                *pixel = shown(light);
                band.rays += rays;
            }
        });
        self.rays = bands.iter().map(|band| band.rays).sum();

        // Three rays more where a pixel is unlike the ones beside it.
        let rough = &self.rough;
        let mut bands: Vec<Band> = self
            .fine
            .chunks_mut(width * ROWS)
            .map(|pixels| Band { pixels, rays: 0 })
            .collect();
        jobs::run(&mut bands, |nth, band| {
            for (index, pixel) in band.pixels.iter_mut().enumerate() {
                let at = index + nth * ROWS * width;
                let (x, y) = (at % width, at / width);
                let mine = rough[at];
                let level = bright(mine);
                let is_unlike = |other: usize| (bright(rough[other]) - level).abs() > 150;
                let is_edge = (x > 0 && is_unlike(at - 1))
                    || (x + 1 < width && is_unlike(at + 1))
                    || (y > 0 && is_unlike(at - width))
                    || (y + 1 < height && is_unlike(at + width));
                if !is_edge {
                    *pixel = mine;
                    continue;
                }
                let mut sum = mine.map(u32::from);
                for (dx, dy) in [(0.125, 0.375), (0.875, 0.25), (0.625, 0.875)] {
                    let (light, rays) = look(x as f32 + dx, y as f32 + dy);
                    band.rays += rays;
                    for (sum, part) in sum.iter_mut().zip(shown(light)) {
                        *sum += u32::from(part);
                    }
                }
                *pixel = sum.map(|sum| (sum / 4) as u8);
            }
        });
        self.rays += bands.iter().map(|band| band.rays).sum::<u32>();
        picture.set_pixels(width as u32, height as u32, self.fine.as_flattened());
    }
}
