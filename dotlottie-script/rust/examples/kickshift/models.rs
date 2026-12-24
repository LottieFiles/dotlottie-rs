//! The cars, as solids made of flat faces.
//!
//! A car is a few convex parts: a body and a cabin, each a side outline
//! pushed across the width of the car, four wheels and perhaps a wing. A
//! convex part needs no sorting: the faces turned away from the camera are
//! left out and the rest cannot hide one another. Only the parts are put
//! in order, by where the camera is around the car.

use std::{f32::consts::TAU, sync::LazyLock};

use super::v3::{v3, V3};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Paint,
    Under,
    Glass,
    Tyre,
    Hub,
    Lamp,
    Tail,
    Stripe,
    Trim,
}

#[derive(Clone, Debug)]
pub struct Face {
    pub at: Vec<u16>,
    pub tint: Tint,
    pub normal: V3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Body,
    Top,
    Wing,
    /// The side it is on, -1 left or 1 right, and whether it steers.
    Wheel(i8, bool),
}

#[derive(Clone, Debug)]
pub struct Part {
    pub role: Role,
    pub faces: Vec<Face>,
    pub center: V3,
    /// The points that are this part's alone.
    pub points: (usize, usize),
}

#[derive(Clone, Debug)]
pub struct Model {
    pub name: &'static str,
    pub points: Vec<V3>,
    pub parts: Vec<Part>,
    /// Half the width of the body, and the height its top starts at.
    pub half_width: f32,
    pub deck: f32,
}

fn normal_of(points: &[V3], at: &[u16]) -> V3 {
    // Newell's method: right for any flat outline, however many corners.
    let mut n = V3::ZERO;
    for (index, &a) in at.iter().enumerate() {
        let (p, q) = (
            points[a as usize],
            points[at[(index + 1) % at.len()] as usize],
        );
        n.x += (p.y - q.y) * (p.z + q.z);
        n.y += (p.z - q.z) * (p.x + q.x);
        n.z += (p.x - q.x) * (p.y + q.y);
    }
    n.norm()
}

struct Builder {
    points: Vec<V3>,
    parts: Vec<Part>,
}

impl Builder {
    fn begin(&mut self, role: Role) {
        let start = self.points.len();
        self.parts.push(Part {
            role,
            faces: Vec::new(),
            center: V3::ZERO,
            points: (start, start),
        });
    }

    /// Closes the part: finds its middle and turns every face outwards.
    fn end(&mut self) {
        let part = self.parts.last_mut().unwrap();
        part.points.1 = self.points.len();
        let own = &self.points[part.points.0..part.points.1];
        let mut center = V3::ZERO;
        for &point in own {
            center += point;
        }
        part.center = center * (1.0 / own.len().max(1) as f32);
        for face in &mut part.faces {
            let mut middle = V3::ZERO;
            for &at in &face.at {
                middle += self.points[at as usize];
            }
            middle = middle * (1.0 / face.at.len() as f32);
            let mut normal = normal_of(&self.points, &face.at);
            if normal.dot(middle - part.center) < 0.0 {
                face.at.reverse();
                normal = -normal;
            }
            face.normal = normal;
        }
    }

    fn point(&mut self, point: V3) -> u16 {
        self.points.push(point);
        (self.points.len() - 1) as u16
    }

    fn face(&mut self, at: Vec<u16>, tint: Tint) {
        self.parts.last_mut().unwrap().faces.push(Face {
            at,
            tint,
            normal: V3::ZERO,
        });
    }

    /// A face laid on another, a hair above it, with that face's normal so
    /// that it shows exactly when the other does.
    fn decal(&mut self, corners: [V3; 4], tint: Tint) {
        let n = (corners[1] - corners[0])
            .cross(corners[3] - corners[0])
            .norm();
        let part = self.parts.last().unwrap();
        let mut middle = V3::ZERO;
        for corner in corners {
            middle += corner;
        }
        // The part's middle is not known yet: its points so far are near enough.
        let own = &self.points[part.points.0..];
        let mut center = V3::ZERO;
        for &point in own {
            center += point;
        }
        center = center * (1.0 / own.len().max(1) as f32);
        let out = if n.dot(middle * 0.25 - center) < 0.0 {
            -n
        } else {
            n
        };
        let at = corners
            .map(|corner| self.point(corner + out * 0.4))
            .to_vec();
        self.face(at, tint);
    }

    /// A side outline of `(x, z, half width)` corners pushed across the car.
    /// `tints` colours the face after each corner; `sides` the two ends.
    fn prism(&mut self, outline: &[(f32, f32, f32)], tints: &[Tint], sides: Tint) -> Vec<[V3; 4]> {
        let count = outline.len();
        let left: Vec<u16> = outline
            .iter()
            .map(|&(x, z, w)| self.point(v3(x, -w, z)))
            .collect();
        let right: Vec<u16> = outline
            .iter()
            .map(|&(x, z, w)| self.point(v3(x, w, z)))
            .collect();
        let mut quads = Vec::new();
        for i in 0..count {
            let j = (i + 1) % count;
            self.face(vec![left[i], left[j], right[j], right[i]], tints[i]);
            quads.push([
                self.points[left[i] as usize],
                self.points[left[j] as usize],
                self.points[right[j] as usize],
                self.points[right[i] as usize],
            ]);
        }
        self.face(left.clone(), sides);
        self.face(right, sides);
        quads
    }

    /// Two stripes along a face of a prism, from its left edge to its right.
    fn stripes(&mut self, quad: [V3; 4], inner: f32, outer: f32) {
        // quad: left start, left end, right end, right start.
        let across = |from: V3, to: V3, y: f32| {
            let t = (y - from.y) / (to.y - from.y);
            from.lerp(to, t)
        };
        for (a, b) in [(-outer, -inner), (inner, outer)] {
            self.decal(
                [
                    across(quad[0], quad[3], a),
                    across(quad[1], quad[2], a),
                    across(quad[1], quad[2], b),
                    across(quad[0], quad[3], b),
                ],
                Tint::Stripe,
            );
        }
    }

    /// Two lamps on a face of a prism, between heights given as parts of it.
    fn lamps(&mut self, quad: [V3; 4], inner: f32, outer: f32, low: f32, high: f32, tint: Tint) {
        let across = |from: V3, to: V3, y: f32| {
            let t = (y - from.y) / (to.y - from.y);
            from.lerp(to, t)
        };
        for (a, b) in [(-outer, -inner), (inner, outer)] {
            let (s0, e0) = (across(quad[0], quad[3], a), across(quad[1], quad[2], a));
            let (s1, e1) = (across(quad[0], quad[3], b), across(quad[1], quad[2], b));
            self.decal(
                [
                    s0.lerp(e0, low),
                    s0.lerp(e0, high),
                    s1.lerp(e1, high),
                    s1.lerp(e1, low),
                ],
                tint,
            );
        }
    }

    fn slab(&mut self, low: V3, high: V3, tint: Tint) {
        let mut at = [0u16; 8];
        for (index, slot) in at.iter_mut().enumerate() {
            let x = if index & 1 == 0 { low.x } else { high.x };
            let y = if index & 2 == 0 { low.y } else { high.y };
            let z = if index & 4 == 0 { low.z } else { high.z };
            *slot = self.point(v3(x, y, z));
        }
        for corners in [
            [0, 1, 3, 2],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 3, 7, 5],
        ] {
            self.face(corners.map(|corner| at[corner]).to_vec(), tint);
        }
    }

    fn wheel(&mut self, x: f32, side: i8, track: f32, radius: f32, width: f32, steers: bool) {
        const SIDES: usize = 10;
        self.begin(Role::Wheel(side, steers));
        let y_out = side as f32 * (track + width * 0.5);
        let y_in = side as f32 * (track - width * 0.5);
        let ring = |builder: &mut Builder, y: f32, r: f32| -> Vec<u16> {
            (0..SIDES)
                .map(|step| {
                    let angle = step as f32 / SIDES as f32 * TAU;
                    builder.point(v3(x + angle.cos() * r, y, radius + angle.sin() * r))
                })
                .collect()
        };
        let outer = ring(self, y_out, radius);
        let inner = ring(self, y_in, radius);
        for i in 0..SIDES {
            let j = (i + 1) % SIDES;
            self.face(vec![outer[i], outer[j], inner[j], inner[i]], Tint::Tyre);
        }
        self.face(outer, Tint::Tyre);
        self.face(inner, Tint::Tyre);
        // The hub is laid on the outer face.
        let hub = ring(self, y_out + side as f32 * 0.5, radius * 0.56);
        self.face(hub, Tint::Hub);
        self.end();
        // The hub faces the way the outer face does.
        let part = self.parts.last_mut().unwrap();
        if let Some(face) = part.faces.last_mut() {
            let wanted = v3(0.0, side as f32, 0.0);
            if face.normal.dot(wanted) < 0.0 {
                face.at.reverse();
                face.normal = wanted;
            }
        }
    }
}

use Tint::{Glass, Lamp, Paint, Tail, Trim, Under};

/// A low wedge with a wing: quick to look at.
fn dart() -> Model {
    let mut b = Builder {
        points: Vec::new(),
        parts: Vec::new(),
    };
    b.begin(Role::Body);
    let quads = b.prism(
        &[
            (-57.0, 9.0, 27.0),
            (-59.0, 25.0, 27.0),
            (-40.0, 28.0, 28.0),
            (14.0, 27.0, 28.0),
            (50.0, 18.0, 26.0),
            (58.0, 12.0, 23.0),
            (55.0, 8.0, 23.0),
        ],
        &[Paint, Paint, Paint, Paint, Paint, Trim, Under],
        Paint,
    );
    b.stripes(quads[1], 3.0, 9.0);
    b.stripes(quads[2], 3.0, 9.0);
    b.stripes(quads[3], 3.0, 9.0);
    b.lamps(quads[0], 12.0, 24.0, 0.45, 0.85, Tail);
    b.lamps(quads[4], 13.0, 23.0, 0.05, 0.6, Lamp);
    b.end();

    b.begin(Role::Top);
    let quads = b.prism(
        &[
            (-32.0, 27.5, 22.0),
            (-21.0, 41.0, 17.0),
            (6.0, 41.0, 17.0),
            (26.0, 27.2, 22.0),
        ],
        &[Glass, Paint, Glass, Under],
        Glass,
    );
    b.stripes(quads[1], 3.0, 9.0);
    b.end();

    b.begin(Role::Wing);
    b.slab(v3(-62.0, -27.0, 38.0), v3(-50.0, 27.0, 41.0), Paint);
    b.slab(v3(-58.0, -22.0, 26.0), v3(-54.0, -19.0, 38.0), Trim);
    b.slab(v3(-58.0, 19.0, 26.0), v3(-54.0, 22.0, 38.0), Trim);
    b.end();

    for (x, steers) in [(35.0, true), (-36.0, false)] {
        for side in [-1i8, 1] {
            b.wheel(x, side, 27.0, 13.0, 11.0, steers);
        }
    }
    Model {
        name: "DART",
        points: b.points,
        parts: b.parts,
        half_width: 28.0,
        deck: 27.0,
    }
}

/// A tall box on big wheels: hard to miss.
fn brick() -> Model {
    let mut b = Builder {
        points: Vec::new(),
        parts: Vec::new(),
    };
    b.begin(Role::Body);
    let quads = b.prism(
        &[
            (-57.0, 12.0, 28.0),
            (-58.0, 32.0, 28.0),
            (22.0, 32.0, 28.0),
            (54.0, 29.0, 27.0),
            (58.0, 14.0, 27.0),
            (54.0, 10.0, 26.0),
        ],
        &[Paint, Paint, Paint, Paint, Trim, Under],
        Paint,
    );
    b.lamps(quads[0], 14.0, 25.0, 0.5, 0.85, Tail);
    b.lamps(quads[3], 13.0, 24.0, 0.25, 0.8, Lamp);
    b.stripes(quads[2], 20.0, 26.0);
    b.end();

    b.begin(Role::Top);
    let quads = b.prism(
        &[
            (-54.0, 32.5, 27.0),
            (-52.0, 54.0, 24.0),
            (8.0, 54.0, 24.0),
            (24.0, 32.2, 27.0),
        ],
        &[Paint, Paint, Glass, Under],
        Glass,
    );
    b.stripes(quads[1], 16.0, 22.0);
    b.end();

    b.begin(Role::Wing);
    // A rack on the roof.
    b.slab(v3(-44.0, -20.0, 55.0), v3(-4.0, 20.0, 58.0), Trim);
    b.end();

    for (x, steers) in [(34.0, true), (-35.0, false)] {
        for side in [-1i8, 1] {
            b.wheel(x, side, 27.0, 15.0, 13.0, steers);
        }
    }
    Model {
        name: "BRICK",
        points: b.points,
        parts: b.parts,
        half_width: 28.0,
        deck: 32.0,
    }
}

/// A round shell with its wheels out wide.
fn bug() -> Model {
    let mut b = Builder {
        points: Vec::new(),
        parts: Vec::new(),
    };
    b.begin(Role::Body);
    let quads = b.prism(
        &[
            (-50.0, 11.0, 24.0),
            (-56.0, 21.0, 25.0),
            (-44.0, 31.0, 25.0),
            (26.0, 31.0, 25.0),
            (50.0, 23.0, 23.0),
            (55.0, 13.0, 21.0),
            (50.0, 9.0, 21.0),
        ],
        &[Paint, Paint, Paint, Paint, Paint, Trim, Under],
        Paint,
    );
    b.lamps(quads[0], 9.0, 20.0, 0.3, 0.8, Tail);
    b.lamps(quads[4], 9.0, 19.0, 0.1, 0.65, Lamp);
    b.stripes(quads[3], 0.0, 5.0);
    b.stripes(quads[2], 0.0, 5.0);
    b.end();

    b.begin(Role::Top);
    b.prism(
        &[
            (-30.0, 31.5, 21.0),
            (-22.0, 43.0, 15.0),
            (-6.0, 47.0, 14.0),
            (10.0, 43.0, 15.0),
            (24.0, 31.2, 21.0),
        ],
        &[Glass, Paint, Paint, Glass, Under],
        Glass,
    );
    b.end();

    b.begin(Role::Wing);
    // The engine, out in the open at the back.
    b.slab(v3(-58.0, -15.0, 31.0), v3(-38.0, 15.0, 39.0), Trim);
    b.end();

    for (x, steers) in [(33.0, true), (-34.0, false)] {
        for side in [-1i8, 1] {
            b.wheel(x, side, 30.0, 16.0, 13.0, steers);
        }
    }
    Model {
        name: "BUG",
        points: b.points,
        parts: b.parts,
        half_width: 25.0,
        deck: 31.0,
    }
}

pub static MODELS: LazyLock<[Model; 3]> = LazyLock::new(|| [dart(), brick(), bug()]);
