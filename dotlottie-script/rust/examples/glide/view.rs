//! Draws the land as it is seen: every column of pixels goes from near to far
//! over the map and fills what is higher than all before it.

use dotlottie_script::{jobs, Picture, Size};

use super::{
    kit::Vec2,
    land::{Land, SEA},
};

const FAR: f32 = 980.0;
/// How much farther each step is where nothing shows yet.
const NEAR_STEP: f32 = 1.07;
/// The longest a step is, of how far it is from the camera.
const FAR_STEP: f32 = 0.0085;
/// The rows of the picture a step over flat land takes.
const ROWS: f32 = 1.4;
/// Rows of sky from one that is worked out to the next.
const SKY_ROWS: usize = 4;
/// To where the land has a grain finer than its map.
const GRAIN_FAR: f32 = 200.0;
/// How far away the foam at a shore starts to go: gone at 1.6 times this.
const FOAM_FAR: f32 = 300.0;
/// From where the land is read from a map half as fine, and from twice
/// that from one half as fine again.
const COARSE_FAR: f32 = 320.0;
/// Where the sun is: how far around, and how high.
const SUN: (f32, f32) = (0.0, 0.16);
const HAZE: [f32; 3] = [255.0, 176.0, 132.0];
const ZENITH: [f32; 3] = [46.0, 58.0, 128.0];
const MIDDLE: [f32; 3] = [196.0, 122.0, 150.0];

#[derive(Clone, Copy)]
pub struct Camera {
    pub at: Vec2,
    pub high: f32,
    pub heading: f32,
    /// The horizon, as a part of the height of the picture.
    pub horizon: f32,
    pub roll: f32,
}

/// The player refuses a path that goes on for more than twice this.
const FAR_ASIDE: f32 = 50_000.0;

impl Camera {
    /// Where a point is seen on a picture of a size, and how far it is. None of one that is
    /// behind, or so far aside that nobody sees it: what is steered away from gets there.
    pub fn place(&self, at: Vec2, high: f32, size: Size) -> Option<(Vec2, f32)> {
        let off = (at - self.at).rotated(-self.heading);
        if off.x < 1.0 {
            return None;
        }
        let scale = size.width * 0.62;
        let x = off.y / off.x * scale;
        let y =
            (self.high - high) / off.x * scale + size.height * self.horizon + x * self.roll.tan();

        (x.abs().max(y.abs()) < FAR_ASIDE).then_some((Vec2::new(x + size.width / 2.0, y), off.x))
    }
}

pub struct View {
    width: usize,
    height: usize,
    /// Column after column.
    columns: Vec<[u8; 4]>,
    rows: Vec<[u8; 4]>,
}

fn mix(from: [f32; 3], to: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|nth: usize| from[nth] + (to[nth] - from[nth]) * t)
}

fn pixel(color: [f32; 3]) -> [u8; 4] {
    let [red, green, blue] = color.map(|light| light.clamp(0.0, 255.0) as u8);

    [red, green, blue, 255]
}

/// Fills rows of a column from one color towards another, which the row
/// after the last would have: in whole numbers, 16 bits behind the point,
/// as a row then takes three additions.
fn ramp(rows: &mut [[u8; 4]], from: [f32; 3], to: [f32; 3]) {
    // Not to 0 and 255, which rounding would go past.
    let (from, to) = (
        from.map(|light| light.clamp(0.5, 254.5)),
        to.map(|light| light.clamp(0.5, 254.5)),
    );
    let each = 65536.0 / rows.len().max(1) as f32;
    let mut at = from.map(|light| (light * 65536.0) as i32);
    let step = [0, 1, 2].map(|nth: usize| ((to[nth] - from[nth]) * each) as i32);
    for place in rows {
        *place = [
            (at[0] >> 16) as u8,
            (at[1] >> 16) as u8,
            (at[2] >> 16) as u8,
            255,
        ];
        for (at, step) in at.iter_mut().zip(step) {
            *at += step;
        }
    }
}

impl View {
    pub fn new(width: usize) -> Self {
        let height = width * 9 / 16;

        Self {
            width,
            height,
            columns: vec![[0; 4]; width * height],
            rows: vec![[0; 4]; width * height],
        }
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn paint(&mut self, land: &Land, camera: Camera, time: f32, picture: &Picture) {
        let (width, height) = (self.width, self.height);
        let mut columns: Vec<&mut [[u8; 4]]> = self.columns.chunks_mut(height).collect();
        let scale = width as f32 * 0.62;
        jobs::run(&mut columns, |x, column| {
            let aside = (x as f32 + 0.5 - width as f32 / 2.0) / scale;
            paint_column(column, land, camera, time, aside, scale);
        });

        let columns = &self.columns;
        let mut bands: Vec<&mut [[u8; 4]]> = self.rows.chunks_mut(width * 8).collect();
        jobs::run(&mut bands, |band, rows| {
            let count = rows.len() / width;
            for x in 0..width {
                let column = &columns[x * height + band * 8..][..count];
                for (row, &pixel) in column.iter().enumerate() {
                    rows[row * width + x] = pixel;
                }
            }
        });
        picture.set_pixels(width as u32, height as u32, self.rows.as_flattened());
    }
}

/// The color of the sky up there, `up` of the distance.
fn sky(up: f32, around: f32) -> [f32; 3] {
    let up = up.max(0.0);
    let base = if up < 0.22 {
        mix(HAZE, MIDDLE, up / 0.22)
    } else {
        mix(MIDDLE, ZENITH, ((up - 0.22) / 0.5).min(1.0))
    };
    let (dx, dy) = (around, up - SUN.1);
    let far = dx * dx + dy * dy;
    let glow = 0.012 / (far + 0.012) * 0.75 + 0.25 / (1.0 + far * 9.0);
    // The sun, with a soft edge.
    let disc = 150.0 * (1.0 - ((far - 0.0009) / 0.0004).clamp(0.0, 1.0));

    [
        base[0] + 150.0 * glow + disc,
        base[1] + 110.0 * glow + disc,
        base[2] + 45.0 * glow + disc,
    ]
}

/// What one column of the picture looks along.
struct Sight<'a> {
    land: &'a Land,
    camera: Camera,
    time: f32,
    /// Pixels to one of height at a distance of one.
    scale: f32,
    /// The row of the horizon.
    horizon: f32,
    /// Where it looks on the map, a long way for one ahead.
    way: Vec2,
    /// How far around from the sun it looks.
    around: f32,
}

impl Sight<'_> {
    /// The sky in a row, with its clouds.
    fn sky(&self, row: f32) -> [f32; 3] {
        let up = (self.horizon - row) / self.scale;
        let color = sky(up, self.around);
        if up <= 0.015 {
            return color;
        }
        // Clouds on a flat ceiling.
        let (land, time) = (self.land, self.time);
        let far = 190.0 / up;
        let on = self.camera.at * 0.35 + self.way * far * 0.22;
        let thick = land.soft[Land::index(on.x + time * 2.0, on.y)] * 0.7
            + land.soft[Land::index(on.x * 2.3, on.y * 2.3 + time * 3.0)] * 0.3;
        let cloud = ((thick - 0.5) * 4.2).clamp(0.0, 1.0) * (up * 7.0).min(1.0);
        let warm = 0.5 / (1.0 + self.around * self.around * 3.0);
        let lit = [
            214.0 + 60.0 * warm,
            158.0 + 70.0 * warm,
            170.0 + 20.0 * warm,
        ];

        mix(color, lit, cloud * 0.72)
    }

    /// The sea over a bed at a height, at a place `far` away: the sky in
    /// it, broken by waves, and foam at the shore.
    fn sea(&self, at: Vec2, far: f32, bed: f32) -> [f32; 3] {
        let (land, camera) = (self.land, self.camera);
        let drift = self.time * 5.0;
        // Near, a point of the noise is wider than a pixel.
        let soft = |x: f32, y: f32| {
            if far < self.scale / 5.0 {
                land.soft_at(x, y)
            } else {
                land.soft[Land::index(x, y)]
            }
        };
        let wave =
            soft(at.x * 6.0 + drift, at.y * 6.0) - soft(at.x * 5.0, at.y * 7.0 - drift * 1.3);
        let deep = ((SEA - bed) / 16.0).min(1.0);
        let body = mix([86.0, 156.0, 160.0], [26.0, 54.0, 104.0], deep);
        let flat = (camera.high - SEA) / far;
        let seen = sky((flat + wave * 0.5).abs() * 0.7, self.around + wave * 0.5);
        let shine = (1.0 - flat * 1.6).clamp(0.25, 0.85);
        let foam = 1.0 - ((SEA - bed) / (1.1 + wave * 2.0)).clamp(0.0, 1.0);
        // Far away the foam is narrower than a step, which would find it
        // in one column and not in the next: there is none there.
        let foam = foam * (1.6 - far / FOAM_FAR).clamp(0.0, 1.0);

        mix(mix(body, seen, shine), [255.0, 232.0, 214.0], foam * 0.8)
    }
}

fn paint_column(
    column: &mut [[u8; 4]],
    land: &Land,
    camera: Camera,
    time: f32,
    aside: f32,
    scale: f32,
) {
    let tall = column.len() as f32;
    let ahead = Vec2::from_angle(camera.heading);
    let way = ahead + Vec2::new(-ahead.y, ahead.x) * aside;
    let sight = Sight {
        land,
        camera,
        time,
        scale,
        horizon: tall * camera.horizon + aside * scale * camera.roll.tan(),
        way,
        around: {
            let angle = way.angle() - SUN.0;

            // The short way around.
            angle.sin().atan2(angle.cos())
        },
    };
    let haze = sky(0.0, sight.around);

    // From the bottom up, to `top`, all is painted.
    let mut top = column.len();
    // The step before this one, where it showed: its row, color, height and
    // distance.
    let mut before: Option<(f32, [f32; 3], f32, f32)> = None;
    // The highest the land came, and its color there.
    let mut crest = (tall, haze);
    // What the air between does to a color that far away and that high.
    let hazed = |color: [f32; 3], far: f32, high: f32| {
        let fog = (far / FAR).powi(2) * 0.96;
        let low = (1.0 - (high - SEA) / 130.0).clamp(0.2, 1.0);

        mix(color, haze, (fog * (0.55 + 0.45 * low)).min(1.0))
    };
    // What is nearer than the bottom row shows nothing: long steps to there.
    let mut far = 3.0_f32;
    let mut under = 0.0_f32;
    while far < FAR {
        let at = camera.at + way * far;
        under = camera.high - land.smooth(at.x, at.y)[3].max(SEA);
        if sight.horizon + under / far * scale < tall + 2.0 {
            break;
        }
        far *= NEAR_STEP;
    }
    far = (far / NEAR_STEP).max(3.0);
    // How far under the camera the land is taken to lie, for the length of
    // a step: the first of it on the picture, and no less than half way to
    // the sea. Not each step's own height, which the next would wait for.
    let rows = ROWS / (under.max((camera.high - SEA) / 2.0).max(2.0) * scale);
    while far < FAR && top > 0 {
        let at = camera.at + way * far;
        // A map as fine as the steps are long: finer than that, what is far
        // would be other points in every column and every frame.
        let [red, green, blue, mut high] = if far < COARSE_FAR {
            land.smooth(at.x, at.y)
        } else if far < COARSE_FAR * 2.0 {
            land.coarse(1, at.x, at.y)
        } else {
            land.coarse(2, at.x, at.y)
        };
        let bed = high;
        high = high.max(SEA);
        let y = sight.horizon + (camera.high - high) / far * scale;
        // What is behind the land before it has no color to work out.
        if y >= top as f32 {
            before = None;
        } else {
            let color = if bed < SEA {
                sight.sea(at, far, bed)
            } else if far < GRAIN_FAR && top as f32 - y < 3.0 {
                // Near, the map is coarse: a grain much finer than it is on
                // it. Not on a slope that takes many rows, where a step is
                // too long for it and would draw it out into lines.
                let light = 1.0 + land.grain(at.x, at.y) * 0.3 * (1.0 - far / GRAIN_FAR);

                [red * light, green * light, blue * light]
            } else {
                [red, green, blue]
            };
            let color = hazed(color, far, high);
            let from = y.max(0.0) as usize;
            if let Some((below, last, bed_before, far_before)) = before {
                if (bed_before < SEA) != (bed < SEA) {
                    // The water's edge is between the two steps: where, as
                    // their heights say, and not at one of them, which
                    // would be the same one for many columns.
                    let part = (SEA - bed_before) / (bed - bed_before);
                    let edge_far = far_before + (far - far_before) * part;
                    let edge = sight.horizon + (camera.high - SEA) / edge_far * scale;
                    let foam = sight.sea(camera.at + way * edge_far, edge_far, SEA);
                    let foam = hazed(foam, edge_far, SEA);
                    let (near, beyond) = if bed < SEA {
                        (last, foam)
                    } else {
                        (foam, color)
                    };
                    let split = ((edge - 0.5).ceil().max(0.0) as usize).clamp(from, top);
                    ramp(&mut column[from..split], color, beyond);
                    ramp(&mut column[split..top], near, last);
                    // The row the edge is in is some of both.
                    let row = edge.max(0.0) as usize;
                    if (from..top).contains(&row) {
                        column[row] = pixel(mix(beyond, near, row as f32 + 1.0 - edge));
                    }
                } else if top - from == 1 {
                    column[from] = pixel(color);
                } else {
                    // A slope takes many rows between two steps: its color
                    // goes from the one to the other over them.
                    let rows = (below - y).max(1e-3);
                    let part = |row: usize| ((row as f32 + 0.5 - y) / rows).clamp(0.0, 1.0);
                    ramp(
                        &mut column[from..top],
                        mix(color, last, part(from)),
                        mix(color, last, part(top)),
                    );
                }
            } else {
                // It comes up from behind what is nearer, which ends within
                // a row: the rest of that row is this.
                if top < column.len() {
                    let (edge, near) = crest;
                    let nearer = (top as f32 + 1.0 - edge).clamp(0.0, 1.0);
                    column[top] = pixel(mix(color, near, nearer));
                }
                column[from..top].fill(pixel(color));
            }
            top = from;
            crest = (y, color);
            before = Some((y, color, bed, far));
        }
        // Some rows of flat land at a time, and never far for the distance.
        far += (far * far * rows).max(far * 0.002).min(far * FAR_STEP);
    }

    // The sky is soft: it is worked out every few rows, but for the sun's
    // own columns, and goes from one to the next between them.
    let rows = if sight.around.abs() < 0.05 {
        1
    } else {
        SKY_ROWS
    };
    let mut above = sight.sky(0.5);
    for (nth, some) in column[..top].chunks_mut(rows).enumerate() {
        let below = sight.sky(((nth + 1) * rows) as f32 + 0.5);
        // The last of them may be fewer rows than the others.
        let to = mix(above, below, some.len() as f32 / rows as f32);
        ramp(some, above, to);
        above = below;
    }
    // The land ends within a row, which is as much of the sky as it leaves.
    let (edge, color) = crest;
    if edge > 0.0 && top < column.len() {
        let land = (top as f32 + 1.0 - edge).clamp(0.0, 1.0);
        column[top] = pixel(mix(sight.sky(top as f32 + 0.5), color, land));
    }
}
