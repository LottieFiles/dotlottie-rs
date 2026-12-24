//! The cars, as solids made of flat faces.
//!
//! Nothing here has a depth buffer, so what is behind has to be drawn first, from wherever a car
//! is seen. It is cut into cells for that, which planes keep apart: the bumpers, the tub in the
//! middle and the cabin on it, and on each side a fender, a pod and a fender. Of two cells the
//! one on the camera's side of the plane between them is drawn last. In a cell the faces turned
//! away are left out, and the rest cannot hide one another.
//!
//! A wheel is drawn after the dark of its arch and before the fender around it, so it is seen
//! through the arch and is tucked in.

use std::{
    f32::consts::{PI, TAU},
    sync::LazyLock,
};

use super::v3::{v3, V3};

/// What a face is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tint {
    Paint,
    /// The paint where little light gets to.
    Under,
    Stripe,
    Glass,
    /// The sky in the glass.
    Sheen,
    /// A hole.
    Dark,
    Trim,
    Tyre,
    Metal,
    Lamp,
    Tail,
}

#[derive(Clone, Debug)]
pub struct Face {
    pub at: Vec<u16>,
    pub tint: Tint,
    pub normal: V3,
    /// Whether it lies on another, and is not missed from afar.
    pub is_detail: bool,
}

/// A stretch along one side of a car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Front,
    Pod,
    Rear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    /// Before the front plane, and behind the rear one: up to the plane `shelf`, and over it.
    Front,
    Rear,
    Wing,
    Tub,
    Cabin,
    /// On the left, -1, or on the right, 1.
    Side(i8, Slot),
}

/// What turns by itself.
#[derive(Clone, Copy, Debug)]
pub struct Wheel {
    pub middle: V3,
    pub steers: bool,
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub cell: Cell,
    pub wheel: Option<Wheel>,
    pub faces: Vec<Face>,
    /// The points that are this part's alone.
    pub points: (usize, usize),
}

#[derive(Clone, Debug)]
pub struct Model {
    pub name: &'static str,
    pub points: Vec<V3>,
    /// Those of a cell are one after the other, from the inside out. Those of the wing are from
    /// the left to the right.
    pub parts: Vec<Part>,
    /// Between the tub and the cabin.
    deck: f32,
}

/// The planes between the cells: those of the ends and of the sides.
const END: f32 = 54.0;
const SIDE: f32 = 18.0;
/// Between the rear bumper and the wing.
const SHELF: f32 = 33.0;
/// Below this a car is seen from below.
const FLOOR: f32 = 8.0;

impl Model {
    /// The parts, those to draw first at the start, as seen from `eye` in the car's own axes.
    pub fn order(&self, eye: V3, into: &mut Vec<usize>) {
        into.clear();
        let is_below = eye.z < FLOOR;
        let mut add = |cell: Cell| {
            let from = into.len();
            let parts = self.parts.iter().enumerate();
            into.extend(
                parts
                    .filter(|(_, part)| part.cell == cell)
                    .map(|(nth, _)| nth),
            );
            let is_turned = if cell == Cell::Wing {
                eye.y < 0.0
            } else {
                is_below
            };
            if is_turned {
                into[from..].reverse();
            }
        };
        let slots = if eye.x > 0.0 {
            [Slot::Rear, Slot::Pod, Slot::Front]
        } else {
            [Slot::Front, Slot::Pod, Slot::Rear]
        };
        let rear = if eye.z > SHELF {
            [Cell::Rear, Cell::Wing]
        } else {
            [Cell::Wing, Cell::Rear]
        };
        let tub = if eye.z > self.deck {
            [Cell::Tub, Cell::Cabin]
        } else {
            [Cell::Cabin, Cell::Tub]
        };
        let is_near = |way: i8| eye.y * f32::from(way) > SIDE;

        if eye.x > -END {
            rear.into_iter().for_each(&mut add);
        }
        if eye.x < END {
            add(Cell::Front);
        }
        for way in [-1, 1].into_iter().filter(|&way| !is_near(way)) {
            slots
                .into_iter()
                .for_each(|slot| add(Cell::Side(way, slot)));
        }
        tub.into_iter().for_each(&mut add);
        for way in [-1, 1].into_iter().filter(|&way| is_near(way)) {
            slots
                .into_iter()
                .for_each(|slot| add(Cell::Side(way, slot)));
        }
        if eye.x >= END {
            add(Cell::Front);
        }
        if eye.x <= -END {
            rear.into_iter().for_each(&mut add);
        }
    }
}

fn normal_of(points: &[V3]) -> V3 {
    // Newell's method: right for any flat outline, however many corners.
    let mut n = V3::ZERO;
    for (p, q) in points.iter().zip(points.iter().cycle().skip(1)) {
        n.x += (p.y - q.y) * (p.z + q.z);
        n.y += (p.z - q.z) * (p.x + q.x);
        n.z += (p.x - q.x) * (p.y + q.y);
    }
    n.norm()
}

fn middle_of(points: &[V3]) -> V3 {
    let sum = points.iter().fold(V3::ZERO, |sum, &point| sum + point);

    sum * (1.0 / points.len() as f32)
}

/// A part of a four-sided face: `u` goes from its first corner to its second, `v` to its last.
fn on(quad: [V3; 4], u: (f32, f32), v: (f32, f32)) -> [V3; 4] {
    let at = |u: f32, v: f32| quad[0].lerp(quad[1], u).lerp(quad[3].lerp(quad[2], u), v);

    [at(u.0, v.0), at(u.1, v.0), at(u.1, v.1), at(u.0, v.1)]
}

struct Builder {
    points: Vec<V3>,
    parts: Vec<Part>,
    /// A point inside of the part that is being made, which its faces are turned away from.
    core: V3,
}

impl Builder {
    fn new() -> Self {
        Self {
            points: Vec::new(),
            parts: Vec::new(),
            core: V3::ZERO,
        }
    }

    fn part(&mut self, cell: Cell, core: V3) {
        self.core = core;
        let start = self.points.len();
        self.parts.push(Part {
            cell,
            wheel: None,
            faces: Vec::new(),
            points: (start, start),
        });
    }

    fn add(&mut self, points: &[V3], tint: Tint, out: V3, is_detail: bool) {
        let part = self.parts.last_mut().unwrap();
        let normal = normal_of(points);
        let is_back = normal.dot(out) < 0.0;
        // Points that faces share are kept once, as each is worked out in every frame.
        let mut at: Vec<u16> = Vec::with_capacity(points.len());
        for &point in points {
            let own = &self.points[part.points.0..];
            let nth = own.iter().position(|&other| other == point);
            let nth = nth.unwrap_or_else(|| {
                self.points.push(point);
                self.points.len() - 1 - part.points.0
            });
            at.push((part.points.0 + nth) as u16);
        }
        if is_back {
            at.reverse();
        }
        part.points.1 = self.points.len();
        part.faces.push(Face {
            at,
            tint,
            normal: if is_back { -normal } else { normal },
            is_detail,
        });
    }

    fn face(&mut self, points: &[V3], tint: Tint) {
        self.add(points, tint, middle_of(points) - self.core, false);
    }

    /// Lays something on a face that looks that way.
    fn mark(&mut self, points: &[V3], tint: Tint, out: V3) {
        let up = out.norm() * 0.3;
        let points: Vec<V3> = points.iter().map(|&point| point + up).collect();
        self.add(&points, tint, out, true);
    }

    /// Lays something on a part of a face of four corners. See [`on`].
    fn patch(&mut self, quad: [V3; 4], u: (f32, f32), v: (f32, f32), tint: Tint) {
        let out = middle_of(&quad) - self.core;
        let normal = normal_of(&quad);
        let out = if normal.dot(out) < 0.0 {
            -normal
        } else {
            normal
        };
        self.mark(&on(quad, u, v), tint, out);
    }

    /// Two stripes along the car on a face that goes across it.
    fn stripes(&mut self, quad: [V3; 4], inner: f32, outer: f32) {
        for (from, to) in [(0.5 - outer, 0.5 - inner), (0.5 + inner, 0.5 + outer)] {
            self.patch(quad, (0.0, 1.0), (from, to), Tint::Stripe);
        }
    }

    /// A side outline of `(x, z, half width)` corners pushed across the car, each with the tint
    /// of the face after it. Answers the faces, from the left side of the car to the right.
    fn across(&mut self, outline: &[(f32, f32, f32, Tint)], sides: Tint) -> Vec<[V3; 4]> {
        let corner = |nth: usize, way: f32| {
            let (x, z, width, _) = outline[nth % outline.len()];

            v3(x, width * way, z)
        };
        let faces = (0..outline.len()).map(|nth| {
            [
                corner(nth, -1.0),
                corner(nth + 1, -1.0),
                corner(nth + 1, 1.0),
                corner(nth, 1.0),
            ]
        });
        let faces: Vec<[V3; 4]> = faces.collect();
        for (face, &(.., tint)) in faces.iter().zip(outline) {
            self.face(face, tint);
        }
        for way in [-1.0, 1.0] {
            let side: Vec<V3> = (0..outline.len()).map(|nth| corner(nth, way)).collect();
            self.face(&side, sides);
        }

        faces
    }

    fn slab(&mut self, low: V3, high: V3, tint: Tint) {
        let core = std::mem::replace(&mut self.core, low.lerp(high, 0.5));
        let corner = |nth: usize| {
            let pick =
                |bit: usize, low: f32, high: f32| if nth >> bit & 1 == 0 { low } else { high };

            v3(
                pick(0, low.x, high.x),
                pick(1, low.y, high.y),
                pick(2, low.z, high.z),
            )
        };
        for corners in [
            [0, 1, 3, 2],
            [4, 5, 7, 6],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 3, 7, 5],
        ] {
            self.face(&corners.map(corner), tint);
        }
        self.core = core;
    }

    /// What is on one side of the car: `top` goes from its front, at the bottom, over it to its
    /// back. With a wheel there is an arch around that.
    fn side(&mut self, way: i8, slot: Slot, top: &[(f32, f32)], wide: f32, wheel: Option<Wheel>) {
        const BEVEL: f32 = 3.6;

        let cell = Cell::Side(way, slot);
        let sign = f32::from(way);
        let out = v3(0.0, sign, 0.0);
        let middle = (top[0].0 + top[top.len() - 1].0) * 0.5;
        let low = top[0].1;
        let arch = |radius: f32| {
            let wheel = wheel.map_or(V3::ZERO, |wheel| wheel.middle);
            // From the front to the back, starting and ending at the bottom of the fender.
            let start = ((low - wheel.z) / radius).asin();
            (0..=14).map(move |step| {
                let turn = start + (PI - 2.0 * start) * step as f32 / 14.0;

                v3(
                    wheel.x + turn.cos() * radius,
                    sign * wide,
                    wheel.z + turn.sin() * radius,
                )
            })
        };
        if let Some(wheel) = wheel {
            self.part(cell, V3::ZERO);
            let hole: Vec<V3> = arch(wheel.radius + 2.6).collect();
            self.add(&hole, Tint::Dark, out, false);
            self.wheel(cell, sign, wide, wheel);
        }

        self.part(cell, v3(middle, sign * (SIDE + wide) * 0.5, low + 5.0));
        // A little into the tub, so that nothing shows between them.
        let inside = |(x, z): (f32, f32)| v3(x, sign * (SIDE - 0.8), z);
        let edge = |(x, z): (f32, f32)| v3(x, sign * (wide - BEVEL), z);
        // The outer face is a little smaller, which leaves a slanted edge all around it.
        let outer = |(x, z): (f32, f32)| {
            let x = middle + (x - middle) * 0.94;
            let z = if z > low { z - 2.4 } else { z };

            v3(x, sign * wide, z)
        };
        for pair in top.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            self.face(&[inside(a), inside(b), edge(b), edge(a)], Tint::Paint);
            self.face(&[edge(a), edge(b), outer(b), outer(a)], Tint::Paint);
        }
        let inner: Vec<V3> = top.iter().map(|&at| inside(at)).collect();
        self.add(&inner, Tint::Under, -out, false);
        let mut plate: Vec<V3> = top.iter().map(|&at| outer(at)).collect();
        if let Some(wheel) = wheel {
            let radius = wheel.radius + 2.6;
            plate.extend(arch(radius).rev());
            self.add(&plate, Tint::Paint, out, false);
            // The lip of the arch.
            let lip: Vec<V3> = arch(radius + 1.7).chain(arch(radius).rev()).collect();
            self.mark(&lip, Tint::Trim, out);
        } else {
            self.add(&plate, Tint::Paint, out, false);
        }
    }

    fn wheel(&mut self, cell: Cell, sign: f32, wide: f32, wheel: Wheel) {
        const SIDES: usize = 16;
        const SPOKES: usize = 5;

        let radius = wheel.radius;
        let middle = v3(wheel.middle.x, sign * (SIDE + wide) * 0.5, wheel.middle.z);
        let wheel = Wheel { middle, ..wheel };
        self.part(cell, middle);
        self.parts.last_mut().unwrap().wheel = Some(wheel);
        let out = v3(0.0, sign, 0.0);
        let (y_out, y_in) = (sign * (wide - 0.6), sign * (SIDE + 0.5));
        let at = |turn: f32, reach: f32, y: f32| {
            v3(
                middle.x + turn.cos() * reach,
                y,
                middle.z + turn.sin() * reach,
            )
        };
        let ring = |reach: f32, y: f32| {
            (0..SIDES).map(move |step| at(step as f32 / SIDES as f32 * TAU, reach, y))
        };
        let (tread, inner): (Vec<V3>, Vec<V3>) = (
            ring(radius, y_out - sign * 1.6).collect(),
            ring(radius, y_in).collect(),
        );
        for nth in 0..SIDES {
            let next = (nth + 1) % SIDES;
            self.face(
                &[tread[nth], tread[next], inner[next], inner[nth]],
                Tint::Tyre,
            );
        }
        self.add(&inner, Tint::Tyre, -out, false);
        self.add(&tread, Tint::Tyre, out, false);
        let rim = radius * 0.7;
        self.add(
            &ring(rim, y_out).collect::<Vec<_>>(),
            Tint::Metal,
            out,
            false,
        );
        self.mark(
            &ring(rim * 0.86, y_out).collect::<Vec<_>>(),
            Tint::Dark,
            out,
        );
        for spoke in 0..SPOKES {
            let turn = spoke as f32 / SPOKES as f32 * TAU;
            let points = [(-0.62, 0.2), (-0.13, 0.9), (0.13, 0.9), (0.62, 0.2)];
            let points = points.map(|(aside, reach)| at(turn + aside, rim * reach, y_out));
            self.mark(&points, Tint::Metal, out);
        }
        self.mark(
            &ring(rim * 0.26, y_out).collect::<Vec<_>>(),
            Tint::Paint,
            out,
        );
    }

    fn done(self, name: &'static str, deck: f32) -> Model {
        Model {
            name,
            points: self.points,
            parts: self.parts,
            deck,
        }
    }
}

use Tint::{Dark, Glass, Lamp, Metal, Paint, Sheen, Tail, Trim, Under};

/// A low wedge with a wing: quick to look at.
fn dart() -> Model {
    let mut b = Builder::new();
    for way in [-1i8, 1] {
        let wheel = |x: f32| {
            Some(Wheel {
                middle: v3(x, 0.0, 13.0),
                steers: x > 0.0,
                radius: 13.0,
            })
        };
        let front = [
            (54.0, 8.0),
            (54.0, 19.0),
            (49.0, 25.0),
            (41.0, 29.5),
            (32.0, 30.5),
            (22.0, 28.0),
            (15.0, 24.0),
            (15.0, 8.0),
        ];
        b.side(way, Slot::Front, &front, 29.0, wheel(35.0));
        let rear = [
            (-15.0, 8.0),
            (-15.0, 24.5),
            (-23.0, 30.0),
            (-32.0, 33.5),
            (-42.0, 34.0),
            (-50.0, 31.0),
            (-54.0, 26.0),
            (-54.0, 8.0),
        ];
        b.side(way, Slot::Rear, &rear, 30.0, wheel(-35.0));
        let pod = [
            (15.0, 7.0),
            (15.0, 20.0),
            (4.0, 23.0),
            (-15.0, 24.0),
            (-15.0, 7.0),
        ];
        b.side(way, Slot::Pod, &pod, 27.0, None);
        // Air for the engine, and a dark sill.
        let side = f32::from(way);
        let on_side = |x: f32, z: f32| v3(x, side * 27.0, z);
        let out = v3(0.0, side, 0.0);
        let inlet = [(1.0, 18.0), (-12.0, 19.5), (-12.0, 12.0), (-6.0, 12.0)];
        b.mark(&inlet.map(|(x, z)| on_side(x, z)), Dark, out);
        let sill = [(14.0, 7.0), (14.0, 9.5), (-14.0, 9.5), (-14.0, 7.0)];
        b.mark(&sill.map(|(x, z)| on_side(x, z)), Trim, out);
    }

    b.part(Cell::Tub, v3(0.0, 0.0, 16.0));
    let tub = b.across(
        &[
            (54.0, 8.0, SIDE, Paint),
            (54.0, 18.5, SIDE, Paint),
            (41.0, 23.5, SIDE, Paint),
            (22.0, 27.5, SIDE, Paint),
            (-37.0, 29.0, SIDE, Paint),
            (-54.0, 27.0, SIDE, Paint),
            (-54.0, 8.0, SIDE, Under),
        ],
        Under,
    );
    for face in [1, 2, 4] {
        b.stripes(tub[face], 0.09, 0.27);
    }
    b.patch(tub[2], (0.25, 0.6), (0.06, 0.18), Dark);
    b.patch(tub[2], (0.25, 0.6), (0.82, 0.94), Dark);

    b.part(Cell::Cabin, v3(-8.0, 0.0, 30.0));
    let cabin = b.across(
        &[
            (25.0, 27.0, 17.8, Paint),
            (5.0, 41.0, 14.0, Paint),
            (-14.0, 42.0, 13.6, Paint),
            (-39.0, 29.0, 17.0, Under),
        ],
        Paint,
    );
    b.patch(cabin[0], (0.05, 0.93), (0.05, 0.95), Glass);
    b.patch(cabin[0], (0.25, 0.8), (0.14, 0.3), Sheen);
    b.patch(cabin[2], (0.1, 0.8), (0.08, 0.92), Glass);
    b.stripes(cabin[1], 0.1, 0.3);
    for way in [-1.0f32, 1.0] {
        let out = v3(0.0, way, 0.35);
        let at = |(x, z): (f32, f32)| v3(x, way * (18.0 - (z - 27.0) * 0.285), z);
        let front = [(19.0, 28.6), (4.6, 38.8), (-3.0, 39.2), (-3.0, 28.8)];
        b.mark(&front.map(at), Glass, out);
        let rear = [(-5.5, 28.8), (-5.5, 39.3), (-13.5, 39.5), (-31.0, 30.2)];
        b.mark(&rear.map(at), Glass, out);
    }

    b.part(Cell::Front, v3(54.0, 0.0, 13.0));
    let nose = b.across(
        &[
            (52.5, 6.0, 27.0, Trim),
            (61.0, 7.0, 24.0, Paint),
            (62.0, 11.0, 24.0, Paint),
            (59.0, 15.5, 25.0, Paint),
            (52.5, 19.0, 27.0, Under),
        ],
        Paint,
    );
    b.patch(nose[1], (0.0, 1.0), (0.24, 0.76), Dark);
    b.patch(nose[2], (0.1, 0.92), (0.03, 0.27), Lamp);
    b.patch(nose[2], (0.1, 0.92), (0.73, 0.97), Lamp);
    b.patch(nose[2], (0.2, 0.8), (0.34, 0.66), Dark);
    b.stripes(nose[3], 0.06, 0.18);

    b.part(Cell::Rear, v3(-54.0, 0.0, 16.0));
    let tail = b.across(
        &[
            (-52.5, 7.0, 27.0, Under),
            (-52.5, 26.0, 27.0, Paint),
            (-58.5, 22.0, 26.0, Paint),
            (-59.0, 12.0, 26.0, Trim),
        ],
        Paint,
    );
    b.patch(tail[2], (0.12, 0.5), (0.05, 0.36), Tail);
    b.patch(tail[2], (0.12, 0.5), (0.64, 0.95), Tail);
    b.patch(tail[2], (0.12, 0.5), (0.38, 0.62), Dark);
    b.patch(tail[2], (0.62, 1.0), (0.2, 0.8), Trim);
    b.patch(tail[2], (0.68, 0.96), (0.28, 0.36), Metal);
    b.patch(tail[2], (0.68, 0.96), (0.64, 0.72), Metal);

    let plate = |b: &mut Builder, y: f32| {
        let corners = [(-54.5, 39.0), (-55.5, 45.0), (-69.5, 48.0), (-69.5, 41.0)];
        b.part(Cell::Wing, v3(-62.0, y, 43.0));
        for way in [-0.8, 0.8] {
            b.face(&corners.map(|(x, z)| v3(x, y + way, z)), Paint);
        }
        for (nth, &(x0, z0)) in corners.iter().enumerate() {
            let (x1, z1) = corners[(nth + 1) % corners.len()];
            let edge = [(x0, -0.8, z0), (x1, -0.8, z1), (x1, 0.8, z1), (x0, 0.8, z0)];
            b.face(&edge.map(|(x, aside, z)| v3(x, y + aside, z)), Trim);
        }
    };
    plate(&mut b, -27.8);
    b.part(Cell::Wing, V3::ZERO);
    for y in [-16.0, 16.0] {
        b.slab(v3(-60.0, y - 1.2, 25.0), v3(-56.0, y + 1.2, 41.0), Trim);
    }
    b.core = v3(-61.0, 0.0, 41.5);
    let wing = b.across(
        &[
            (-55.0, 40.5, 27.0, Paint),
            (-56.0, 42.2, 27.0, Paint),
            (-68.0, 45.5, 27.0, Paint),
            (-68.0, 43.5, 27.0, Under),
        ],
        Paint,
    );
    b.stripes(wing[1], 0.06, 0.18);
    plate(&mut b, 27.8);

    b.done("DART", 28.0)
}

/// A tall box on big wheels: hard to miss.
fn brick() -> Model {
    let mut b = Builder::new();
    for way in [-1i8, 1] {
        let wheel = |x: f32| {
            Some(Wheel {
                middle: v3(x, 0.0, 15.0),
                steers: x > 0.0,
                radius: 15.0,
            })
        };
        let front = [
            (54.0, 13.0),
            (54.0, 30.0),
            (47.0, 34.0),
            (24.0, 34.5),
            (15.0, 32.0),
            (15.0, 13.0),
        ];
        b.side(way, Slot::Front, &front, 30.0, wheel(34.0));
        let rear = [
            (-15.0, 13.0),
            (-15.0, 32.0),
            (-24.0, 35.0),
            (-46.0, 35.0),
            (-54.0, 32.0),
            (-54.0, 13.0),
        ];
        b.side(way, Slot::Rear, &rear, 30.0, wheel(-35.0));
        let pod = [(15.0, 11.0), (15.0, 31.0), (-15.0, 31.0), (-15.0, 11.0)];
        b.side(way, Slot::Pod, &pod, 28.0, None);
        // A step, the line of a door, and its handle.
        let side = f32::from(way);
        let out = v3(0.0, side, 0.0);
        let bar = |(x0, x1): (f32, f32), (z0, z1): (f32, f32)| {
            [(x0, z0), (x1, z0), (x1, z1), (x0, z1)].map(|(x, z)| v3(x, side * 28.0, z))
        };
        b.mark(&bar((14.0, -14.0), (11.0, 14.5)), Trim, out);
        b.mark(&bar((1.0, 0.0), (15.0, 28.5)), Under, out);
        b.mark(&bar((-3.0, -9.0), (24.0, 26.0)), Trim, out);
    }

    b.part(Cell::Tub, v3(0.0, 0.0, 22.0));
    let tub = b.across(
        &[
            (54.0, 12.0, SIDE, Paint),
            (54.0, 30.0, SIDE, Paint),
            (47.0, 34.0, SIDE, Paint),
            (20.0, 35.5, SIDE, Paint),
            (-54.0, 35.0, SIDE, Paint),
            (-54.0, 12.0, SIDE, Under),
        ],
        Under,
    );
    b.stripes(tub[2], 0.18, 0.36);
    b.patch(tub[2], (0.35, 0.75), (0.38, 0.62), Trim);

    b.part(Cell::Cabin, v3(-20.0, 0.0, 42.0));
    let cabin = b.across(
        &[
            (22.0, 34.5, 17.8, Paint),
            (9.0, 54.0, 16.0, Paint),
            (-49.0, 55.0, 16.0, Paint),
            (-53.5, 34.5, 17.8, Under),
        ],
        Paint,
    );
    b.patch(cabin[0], (0.1, 0.92), (0.06, 0.94), Glass);
    b.patch(cabin[0], (0.25, 0.8), (0.14, 0.3), Sheen);
    b.patch(cabin[2], (0.12, 0.62), (0.1, 0.9), Glass);
    b.stripes(cabin[1], 0.18, 0.36);
    for way in [-1.0f32, 1.0] {
        let out = v3(0.0, way, 0.09);
        let at = |(x, z): (f32, f32)| v3(x, way * (17.8 - (z - 34.5) * 0.09), z);
        let panes = [
            [(16.0, 37.0), (7.5, 51.0), (-6.0, 51.4), (-6.0, 37.0)],
            [(-9.0, 37.0), (-9.0, 51.4), (-27.0, 51.6), (-27.0, 37.0)],
            [(-30.0, 37.0), (-30.0, 51.6), (-46.0, 51.8), (-49.0, 37.0)],
        ];
        for pane in panes {
            b.mark(&pane.map(at), Glass, out);
        }
    }
    // A rack on the roof, with lamps.
    for y in [-13.0, -4.5, 4.5, 13.0] {
        b.slab(v3(-44.0, y - 1.0, 55.0), v3(-4.0, y + 1.0, 58.0), Trim);
    }
    b.slab(v3(0.0, -15.0, 54.5), v3(5.0, 15.0, 60.0), Trim);
    for y in [-11.0, -3.7, 3.7, 11.0] {
        let lamp = [(-2.8, 55.4), (2.8, 55.4), (2.8, 59.2), (-2.8, 59.2)];
        let lamp = lamp.map(|(aside, z)| v3(5.0, y + aside, z));
        b.mark(&lamp, Lamp, v3(1.0, 0.0, 0.0));
    }

    b.part(Cell::Front, v3(54.0, 0.0, 20.0));
    let nose = b.across(
        &[
            (52.5, 11.0, 29.0, Trim),
            (60.0, 12.0, 27.0, Trim),
            (60.0, 18.0, 27.0, Paint),
            (57.0, 19.0, 28.0, Paint),
            (57.0, 30.0, 28.0, Paint),
            (52.5, 31.5, 28.0, Under),
        ],
        Paint,
    );
    b.patch(nose[3], (0.12, 0.88), (0.25, 0.75), Dark);
    for bar in [0.3, 0.6] {
        b.patch(nose[3], (bar, bar + 0.12), (0.25, 0.75), Metal);
    }
    b.patch(nose[3], (0.2, 0.85), (0.05, 0.21), Lamp);
    b.patch(nose[3], (0.2, 0.85), (0.79, 0.95), Lamp);

    b.part(Cell::Rear, v3(-54.0, 0.0, 20.0));
    let tail = b.across(
        &[
            (-52.5, 11.0, 29.0, Under),
            (-52.5, 32.0, 28.0, Paint),
            (-56.5, 31.0, 28.0, Paint),
            (-56.5, 19.0, 28.0, Trim),
            (-60.0, 18.0, 28.0, Trim),
            (-60.0, 12.0, 28.0, Trim),
        ],
        Paint,
    );
    b.patch(tail[2], (0.05, 0.85), (0.04, 0.16), Tail);
    b.patch(tail[2], (0.05, 0.85), (0.84, 0.96), Tail);

    // The spare wheel.
    b.part(Cell::Wing, v3(-54.0, 0.0, 43.0));
    let ring = |x: f32, reach: f32| -> Vec<V3> {
        (0..14)
            .map(|step| step as f32 / 14.0 * TAU)
            .map(|turn| v3(x, turn.cos() * reach, 43.0 + turn.sin() * reach))
            .collect()
    };
    let (near, far) = (ring(-61.0, 11.5), ring(-54.5, 11.5));
    for nth in 0..14 {
        let next = (nth + 1) % 14;
        b.face(&[near[nth], near[next], far[next], far[nth]], Tint::Tyre);
    }
    let back = v3(-1.0, 0.0, 0.0);
    b.add(&near, Tint::Tyre, back, false);
    b.mark(&ring(-61.0, 8.0), Metal, back);
    b.mark(&ring(-61.0, 6.4), Paint, back);

    b.done("BRICK", 35.0)
}

/// A round shell with its wheels out wide.
fn bug() -> Model {
    let mut b = Builder::new();
    for way in [-1i8, 1] {
        let wheel = |x: f32| {
            Some(Wheel {
                middle: v3(x, 0.0, 15.5),
                steers: x > 0.0,
                radius: 15.5,
            })
        };
        // As round as the wheels.
        let round = |middle: f32, high: f32| -> Vec<(f32, f32)> {
            let arc = (1..10).map(|step| {
                let turn = step as f32 / 10.0 * PI;

                (
                    middle + turn.cos() * 19.5,
                    12.0 + turn.sin().powf(0.8) * high,
                )
            });
            let ends = [(middle + 19.5, 12.0), (middle - 19.5, 12.0)];

            std::iter::once(ends[0])
                .chain(arc)
                .chain([ends[1]])
                .collect()
        };
        b.side(way, Slot::Front, &round(34.5, 23.0), 32.0, wheel(34.0));
        b.side(way, Slot::Rear, &round(-34.5, 25.5), 33.0, wheel(-34.0));
        let pod = [
            (15.0, 10.0),
            (15.0, 15.0),
            (13.0, 17.0),
            (-13.0, 17.0),
            (-15.0, 15.0),
            (-15.0, 10.0),
        ];
        b.side(way, Slot::Pod, &pod, 27.0, None);
        let side = f32::from(way);
        // Two chrome strips on the step.
        for y in [20.5, 23.0] {
            let strip = [(12.0, y), (-12.0, y), (-12.0, y + 1.0), (12.0, y + 1.0)];
            let strip = strip.map(|(x, y)| v3(x, side * y, 17.0));
            b.mark(&strip, Metal, v3(0.0, 0.0, 1.0));
        }
    }

    b.part(Cell::Tub, v3(0.0, 0.0, 18.0));
    let tub = b.across(
        &[
            (54.0, 11.0, 15.0, Paint),
            (54.0, 18.0, 15.0, Paint),
            (47.0, 25.5, 16.5, Paint),
            (36.0, 30.0, SIDE, Paint),
            (24.0, 32.0, SIDE, Paint),
            (-40.0, 32.0, SIDE, Paint),
            (-50.0, 28.0, 17.0, Paint),
            (-54.0, 20.0, 16.0, Paint),
            (-54.0, 11.0, 16.0, Under),
        ],
        Paint,
    );
    for &face in &tub[1..4] {
        b.patch(face, (0.0, 1.0), (0.42, 0.58), Tint::Stripe);
    }

    b.part(Cell::Cabin, v3(-8.0, 0.0, 34.0));
    let cabin = b.across(
        &[
            (28.0, 31.5, 17.8, Paint),
            (17.0, 45.0, 15.5, Paint),
            (5.0, 50.5, 14.0, Paint),
            (-10.0, 51.5, 13.6, Paint),
            (-25.0, 47.5, 14.4, Paint),
            (-36.0, 40.0, 16.0, Paint),
            (-43.0, 31.5, 17.6, Under),
        ],
        Paint,
    );
    b.patch(cabin[0], (0.12, 0.95), (0.08, 0.92), Glass);
    b.patch(cabin[0], (0.3, 0.85), (0.16, 0.32), Sheen);
    b.patch(cabin[4], (0.1, 0.95), (0.18, 0.82), Glass);
    for &face in &cabin[1..4] {
        b.patch(face, (0.0, 1.0), (0.4, 0.6), Tint::Stripe);
    }
    for way in [-1.0f32, 1.0] {
        let out = v3(0.0, way, 0.2);
        let at = |(x, z): (f32, f32)| v3(x, way * (17.9 - (z - 31.5) * 0.21), z);
        let front = [
            (21.0, 34.5),
            (14.5, 43.0),
            (4.5, 47.5),
            (-4.0, 48.0),
            (-4.0, 34.5),
        ];
        b.mark(&front.map(at), Glass, out);
        let rear = [
            (-7.0, 34.5),
            (-7.0, 48.0),
            (-23.0, 44.5),
            (-31.5, 38.0),
            (-34.0, 34.5),
        ];
        b.mark(&rear.map(at), Glass, out);
    }

    b.part(Cell::Front, v3(54.0, 0.0, 14.0));
    b.across(
        &[
            (52.5, 10.0, 26.0, Trim),
            (59.0, 11.0, 24.0, Metal),
            (59.0, 15.0, 24.0, Metal),
            (52.5, 16.0, 26.0, Under),
        ],
        Metal,
    );
    // Round lamps on the fenders.
    for y in [-24.5f32, 24.5] {
        let ring = |x: f32, reach: f32| -> Vec<V3> {
            (0..12)
                .map(|step| step as f32 / 12.0 * TAU)
                .map(|turn| v3(x, y + turn.cos() * reach, 23.0 + turn.sin() * reach))
                .collect()
        };
        let ahead = v3(1.0, 0.0, 0.0);
        b.add(&ring(56.0, 5.6), Metal, ahead, false);
        b.mark(&ring(56.0, 4.4), Lamp, ahead);
    }

    b.part(Cell::Rear, v3(-54.0, 0.0, 16.0));
    let tail = b.across(
        &[
            (-52.5, 10.0, 27.0, Under),
            (-52.5, 21.0, 26.0, Metal),
            (-58.0, 19.0, 25.0, Metal),
            (-58.0, 12.0, 25.0, Trim),
        ],
        Metal,
    );
    b.patch(tail[2], (0.1, 0.9), (0.03, 0.2), Tail);
    b.patch(tail[2], (0.1, 0.9), (0.8, 0.97), Tail);

    // The engine, out in the open at the back, with its pipes.
    b.slab(v3(-63.0, -13.0, 20.0), v3(-54.0, 13.0, 27.0), Trim);
    for y in [-9.6, -3.2, 3.2, 9.6] {
        b.part(Cell::Wing, V3::ZERO);
        b.slab(v3(-63.0, y - 2.0, 27.0), v3(-54.5, y + 2.0, 40.0), Metal);
        let top = [(-61.8, -1.1), (-55.7, -1.1), (-55.7, 1.1), (-61.8, 1.1)];
        b.mark(
            &top.map(|(x, aside)| v3(x, y + aside, 40.0)),
            Dark,
            v3(0.0, 0.0, 1.0),
        );
    }

    b.done("BUG", 32.0)
}

pub static MODELS: LazyLock<[Model; 3]> = LazyLock::new(|| [dart(), brick(), bug()]);
