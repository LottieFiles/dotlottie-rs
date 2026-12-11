//! Draws the arena in perspective.
//!
//! The scene graph is flat: shapes, in the order they were added. So the
//! picture is built back to front in layers that never need sorting among
//! themselves (sky, stands, floor, markings, shadows, walls), and then the
//! few things that do move through one another (cars, ball, goals, sparks)
//! are put in order by how far they are, each one a node of its own.
//!
//! Seen from inside, the walls of a round-cornered box never cover each
//! other, which is why they can be drawn in any order, and why all the
//! faces lit alike can share one shape.

use std::f32::consts::{PI, TAU};

use dotlottie_script::prelude::*;

use crate::data::Arena;
use crate::models::{Model, Role, Tint};
use crate::v3::{heading, v3, Camera, Clip, Seen, NEAR, V3};
use crate::world::{
    half_width_at, Pad, World, BALL_R, CAR_HALF_LEN, CAR_HALF_WID, CORNER, GOAL_DEPTH, GOAL_HALF,
    GOAL_HEIGHT, HALF_LEN, HALF_WID, WALL_HEIGHT,
};

/// Where the light comes from.
const LIGHT: V3 = v3(-0.36, -0.46, 0.81);

/// The skyline is drawn this wide for a full turn, with the horizon this far down it.
const SKY_WIDTH: f32 = 3600.0;
const SKY_HORIZON: f32 = 500.0;
/// The ball is drawn this wide, and its pattern comes round after this much rolling.
const BALL_ART: f32 = 128.0;
const BALL_ART_R: f32 = 60.0;
const BALL_TURN: f32 = 120.0;

pub fn lit(rgb: u32, light: f32) -> Color {
    let channel = |shift: u32| ((rgb >> shift & 255) as f32 * light).clamp(0.0, 255.0) as u8;
    Color::rgb(channel(16), channel(8), channel(0))
}

fn brightness(normal: V3) -> f32 {
    let facing = normal.dot(LIGHT);
    0.7 + 0.4 * facing.max(0.0) + 0.12 * facing.min(0.0)
}

/// A sprite turned by `angle` and scaled, with its point `(ax, ay)` put at `(x, y)`.
fn sprite(x: f32, y: f32, angle: f32, sx: f32, sy: f32, ax: f32, ay: f32) -> Transform {
    let (sin, cos) = angle.sin_cos();
    let (a, b, c, d) = (cos * sx, -sin * sy, sin * sx, cos * sy);
    Transform {
        a,
        b,
        c,
        d,
        tx: x - (a * ax + b * ay),
        ty: y - (c * ax + d * ay),
    }
}

/// How a car is, for drawing: what a replay keeps of it.
#[derive(Clone, Copy, Debug)]
pub struct CarPose {
    pub pos: V3,
    pub heading: f32,
    pub steer: f32,
    pub flip: f32,
    pub flip_way: (f32, f32),
    pub lean: (f32, f32),
    pub shown: bool,
    pub boosting: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct BallPose {
    pub pos: V3,
    pub rolled: f32,
    pub roll_way: f32,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub cars: Vec<CarPose>,
    pub ball: BallPose,
}

impl Snapshot {
    pub fn of(world: &World) -> Self {
        Self {
            cars: world
                .cars
                .iter()
                .map(|car| CarPose {
                    pos: car.pos,
                    heading: car.heading,
                    steer: car.steer,
                    flip: car.flip,
                    flip_way: car.flip_way,
                    lean: car.lean,
                    shown: car.alive(),
                    boosting: car.boosting,
                })
                .collect(),
            ball: BallPose {
                pos: world.ball.pos,
                rolled: world.ball.rolled,
                roll_way: world.ball.roll_way,
            },
        }
    }

    /// The picture part of the way from this one to `next`.
    pub fn blend(&self, next: &Snapshot, t: f32) -> Snapshot {
        let cars = self
            .cars
            .iter()
            .zip(&next.cars)
            .map(|(a, b)| CarPose {
                pos: a.pos.lerp(b.pos, t),
                heading: a.heading + crate::v3::turn_to(a.heading, b.heading) * t,
                steer: a.steer + (b.steer - a.steer) * t,
                flip: if (a.flip - b.flip).abs() < 0.5 {
                    a.flip + (b.flip - a.flip) * t
                } else {
                    b.flip
                },
                ..*b
            })
            .collect();
        Snapshot {
            cars,
            ball: BallPose {
                pos: self.ball.pos.lerp(next.ball.pos, t),
                rolled: self.ball.rolled + (next.ball.rolled - self.ball.rolled) * t,
                roll_way: next.ball.roll_way,
            },
        }
    }
}

/// How a car looks.
#[derive(Clone, Debug)]
pub struct CarLook {
    pub model: usize,
    pub paint: u32,
    pub name: String,
    pub team: u8,
    pub is_player: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxKind {
    Hit,
    Boom,
    Wreck,
    Pickup,
    Dust,
    Spawn,
}

impl FxKind {
    /// The animation, how many can play at once and how wide it is drawn.
    fn art(self) -> (&'static str, usize) {
        match self {
            FxKind::Hit => ("fx_hit", 4),
            FxKind::Boom => ("fx_goal", 2),
            FxKind::Wreck => ("fx_wreck", 3),
            FxKind::Pickup => ("fx_pickup", 4),
            FxKind::Dust => ("fx_dust", 12),
            FxKind::Spawn => ("fx_spawn", 3),
        }
    }
}

struct Fx {
    kind: FxKind,
    node: Animation,
    pos: V3,
    /// How wide in the arena, and how wide the art is.
    size: f32,
    art: (f32, f32),
    left: f32,
    drift: V3,
}

/// Shapes handed out one after another each frame, kept from frame to frame.
struct Pool {
    parent: Group,
    shapes: Vec<Shape>,
    colors: Vec<u32>,
    used: usize,
    was_used: usize,
}

impl Pool {
    fn new(parent: Group) -> Self {
        Self {
            parent,
            shapes: Vec::new(),
            colors: Vec::new(),
            used: 0,
            was_used: 0,
        }
    }

    fn begin(&mut self) {
        self.was_used = self.used;
        self.used = 0;
    }

    fn draw(&mut self, path: &Path, color: Color) {
        if self.used == self.shapes.len() {
            self.shapes.push(Shape::new().add_to(self.parent));
            self.colors.push(0);
        }
        let shape = self.shapes[self.used].path(path);
        if self.colors[self.used] != color.0 {
            shape.fill(color);
            self.colors[self.used] = color.0;
        }
        self.used += 1;
    }

    fn end(&mut self) {
        for shape in &self.shapes[self.used..self.was_used.max(self.used)] {
            shape.clear();
        }
    }
}

struct CarNode {
    group: Group,
    pool: Pool,
    look: CarLook,
    flame: Option<Animation>,
    marker: Shape,
    tag: Text,
    world: Vec<V3>,
    seen: Vec<Seen>,
    batch: Path,
}

struct GoalNode {
    group: Group,
    net: Shape,
    frame: Shape,
    net_lines: Vec<(V3, V3)>,
    frame_lines: Vec<(V3, V3)>,
    center: V3,
    color: Color,
}

type Quad = [V3; 4];

/// Twelve points round a circle, as cosines and sines.
const ROUND: [(f32, f32); 12] = [
    (1.0, 0.0),
    (0.866, 0.5),
    (0.5, 0.866),
    (0.0, 1.0),
    (-0.5, 0.866),
    (-0.866, 0.5),
    (-1.0, 0.0),
    (-0.866, -0.5),
    (-0.5, -0.866),
    (0.0, -1.0),
    (0.5, -0.866),
    (0.866, -0.5),
];

/// The parts of the arena that never move, as points in it.
///
/// Filling costs by the length of the outlines, far more than by the area
/// inside them, so what lies edge to edge is joined into one outline: a row
/// of the stands is a few long strips, not a face for each stretch of wall.
struct Fixed {
    turf: Vec<V3>,
    stripes: Vec<Vec<V3>>,
    pads: Vec<Vec<V3>>,
    lines: Vec<Vec<V3>>,
    tints: [Vec<Vec<V3>>; 2],
    walls: [Vec<Vec<V3>>; 4],
    boards: [Vec<Quad>; 3],
    rails: Vec<Vec<V3>>,
    goal_backs: Vec<Quad>,
    stands: [Vec<Vec<V3>>; 4],
    crowd: [Vec<(Quad, f32)>; 3],
}

/// The outline of the pitch without its goals, clockwise on the map from
/// the far left corner: each point, the way out of the arena there, and
/// whether a goal mouth starts at it.
fn outline() -> Vec<(V3, V3, bool)> {
    type Ring = Vec<(V3, V3, bool)>;
    let (cx, cy) = (HALF_LEN - CORNER, HALF_WID - CORNER);
    fn corner(points: &mut Ring, center: (f32, f32), from: f32) {
        for step in 0..6 {
            let angle = from + step as f32 / 6.0 * (PI / 2.0);
            let out = v3(angle.cos(), angle.sin(), 0.0);
            points.push((
                v3(center.0 + out.x * CORNER, center.1 + out.y * CORNER, 0.0),
                out,
                false,
            ));
        }
    }
    // An end wall, with the goal mouth in two pieces in its middle.
    fn end(points: &mut Ring, x: f32, way: f32, cy: f32) {
        let out = v3(x.signum(), 0.0, 0.0);
        for (index, y) in [-cy, -GOAL_HALF, 0.0, GOAL_HALF].iter().enumerate() {
            points.push((v3(x, y * way, 0.0), out, index == 1 || index == 2));
        }
    }
    let mut points = Ring::new();
    for step in 0..8 {
        let t = step as f32 / 8.0;
        points.push((v3(-cx + 2.0 * cx * t, -HALF_WID, 0.0), v3(0.0, -1.0, 0.0), false));
    }
    corner(&mut points, (cx, -cy), -PI / 2.0);
    end(&mut points, HALF_LEN, 1.0, cy);
    corner(&mut points, (cx, cy), 0.0);
    for step in 0..8 {
        let t = step as f32 / 8.0;
        points.push((v3(cx - 2.0 * cx * t, HALF_WID, 0.0), v3(0.0, 1.0, 0.0), false));
    }
    corner(&mut points, (-cx, cy), PI / 2.0);
    end(&mut points, -HALF_LEN, -1.0, cy);
    corner(&mut points, (-cx, -cy), PI);
    points
}

fn thick(a: V3, b: V3, width: f32) -> Quad {
    let along = (b - a).norm();
    let across = v3(-along.y, along.x, 0.0) * (width * 0.5);
    [a - across, b - across, b + across, a + across]
}

fn disc(center: V3, radius: f32, sides: usize) -> Vec<V3> {
    (0..sides)
        .map(|step| {
            let angle = step as f32 / sides as f32 * TAU;
            center + v3(angle.cos() * radius, angle.sin() * radius, 0.0)
        })
        .collect()
}

impl Fixed {
    fn new() -> Self {
        let ring = outline();
        let count = ring.len();
        let at = |index: usize, out: f32, z: f32| {
            let (base, normal, _) = ring[index % count];
            base + normal * out + v3(0.0, 0.0, z)
        };

        // The floor, goals and all, with the lighter mown bands laid on it.
        let mut turf = Vec::new();
        for &(base, _, mouth) in &ring {
            turf.push(base);
            if mouth && base.y.abs() > 1.0 && base.y.signum() == -base.x.signum() {
                // The first post going round: step into the goal and out.
                let (x, y) = (base.x, base.y);
                let back = x + x.signum() * GOAL_DEPTH;
                turf.extend([v3(back, y, 0.0), v3(back, -y, 0.0), v3(x, -y, 0.0)]);
            }
        }
        let mut stripes = Vec::new();
        for index in (0..16).step_by(2) {
            let x0 = -HALF_LEN + index as f32 * 125.0;
            let mut xs = Vec::new();
            let mut x = x0;
            while x < x0 + 124.5 {
                xs.push(x);
                x += 25.0;
            }
            xs.push(x0 + 125.0);
            let mut band: Vec<V3> = xs.iter().map(|&x| v3(x, -half_width_at(x), 0.0)).collect();
            band.extend(xs.iter().rev().map(|&x| v3(x, half_width_at(x), 0.0)));
            stripes.push(band);
        }

        let mut lines: Vec<Vec<V3>> = Vec::new();
        let width = 8.0;
        lines.push(thick(v3(0.0, -HALF_WID, 0.0), v3(0.0, -196.0, 0.0), width).to_vec());
        lines.push(thick(v3(0.0, -204.0, 0.0), v3(0.0, 204.0, 0.0), width).to_vec());
        lines.push(thick(v3(0.0, 196.0, 0.0), v3(0.0, HALF_WID, 0.0), width).to_vec());
        // A stretch of a circle, as one outline: out along the outside and
        // back along the inside.
        let mut arc = |center: V3, radius: f32, from: f32, to: f32, steps: usize| {
            let at = |step: usize, r: f32| {
                let a = from + (to - from) * step as f32 / steps as f32;
                center + v3(a.cos() * r, a.sin() * r, 0.0)
            };
            let mut outline: Vec<V3> = (0..=steps).map(|step| at(step, radius + width * 0.5)).collect();
            outline.extend((0..=steps).rev().map(|step| at(step, radius - width * 0.5)));
            lines.push(outline);
        };
        arc(V3::ZERO, 200.0, 0.0, PI, 18);
        arc(V3::ZERO, 200.0, PI, TAU, 18);
        let reach = (150.0f32 / 190.0).asin();
        let inset = (190.0f32 * 190.0 - 150.0 * 150.0).sqrt();
        arc(v3(-700.0 - inset, 0.0, 0.0), 190.0, -reach, reach, 8);
        arc(v3(700.0 + inset, 0.0, 0.0), 190.0, PI - reach, PI + reach, 8);
        for s in [-1.0f32, 1.0] {
            arc(v3(s * 760.0, -260.0, 0.0), 60.0, -PI / 2.0, -PI / 2.0 - s * PI / 2.0, 4);
            arc(v3(s * 760.0, 260.0, 0.0), 60.0, PI / 2.0, PI / 2.0 + s * PI / 2.0, 4);
        }
        let mut tints: [Vec<Vec<V3>>; 2] = [Vec::new(), Vec::new()];
        for (team, s) in [(0usize, -1.0f32), (1, 1.0)] {
            lines.push(thick(v3(s * 1000.0, -320.0, 0.0), v3(s * 760.0, -320.0, 0.0), width).to_vec());
            lines.push(thick(v3(s * 700.0, -260.0, 0.0), v3(s * 700.0, 260.0, 0.0), width).to_vec());
            lines.push(thick(v3(s * 760.0, 320.0, 0.0), v3(s * 1000.0, 320.0, 0.0), width).to_vec());
            lines.push(
                thick(
                    v3(s * 1000.0, -GOAL_HALF, 0.0),
                    v3(s * 1000.0, GOAL_HALF, 0.0),
                    width,
                )
                .to_vec(),
            );
            let back = s * (HALF_LEN + GOAL_DEPTH);
            tints[team].push(vec![
                v3(s * 718.0, -302.0, 0.0),
                v3(s * 700.0, -260.0, 0.0),
                v3(s * 700.0, 260.0, 0.0),
                v3(s * 718.0, 302.0, 0.0),
                v3(s * 760.0, 320.0, 0.0),
                v3(s * 1000.0, 320.0, 0.0),
                v3(s * 1000.0, GOAL_HALF, 0.0),
                v3(back, GOAL_HALF, 0.0),
                v3(back, -GOAL_HALF, 0.0),
                v3(s * 1000.0, -GOAL_HALF, 0.0),
                v3(s * 1000.0, -320.0, 0.0),
                v3(s * 760.0, -320.0, 0.0),
            ]);
        }
        lines.push(disc(V3::ZERO, 16.0, 10));
        for (x, y) in [(500.0, 0.0), (500.0, 400.0), (500.0, -400.0)] {
            lines.push(disc(v3(x, y, 0.0), 9.0, 6));
            lines.push(disc(v3(-x, y, 0.0), 9.0, 6));
        }

        // A strip of wall or stand: along the low edge of stretches `from`
        // to `to`, and back along the high edge.
        let strip = |from: usize, to: usize, low: (f32, f32), high: (f32, f32)| -> Vec<V3> {
            let mut outline: Vec<V3> = (from..=to).map(|index| at(index, low.0, low.1)).collect();
            outline.extend((from..=to).rev().map(|index| at(index, high.0, high.1)));
            outline
        };

        let mut walls: [Vec<Vec<V3>>; 4] = Default::default();
        let mut boards: [Vec<Quad>; 3] = Default::default();
        let mut rails = Vec::new();
        let flat_light = LIGHT.flat().norm();
        let look = |index: usize| -> (usize, bool) {
            let (_, normal, mouth) = ring[index % count];
            let (_, next_normal, _) = ring[(index + 1) % count];
            let facing = -((normal + next_normal).norm()).dot(flat_light);
            ((((facing + 1.0) * 0.5 * 3.99) as usize).min(3), mouth)
        };
        let mut from = 0;
        while from < count {
            let (level, mouth) = look(from);
            let mut to = from + 1;
            while to < count && look(to) == (level, mouth) {
                to += 1;
            }
            let foot = if mouth { GOAL_HEIGHT } else { 0.0 };
            walls[level].push(strip(from, to, (0.0, foot), (0.0, WALL_HEIGHT)));
            from = to;
        }
        for chunk in 0..4 {
            let (from, to) = (chunk * count / 4, (chunk + 1) * count / 4);
            rails.push(strip(from, to, (-1.5, WALL_HEIGHT - 13.0), (-1.5, WALL_HEIGHT)));
        }
        let mut board = 0;
        for index in 0..count {
            let (a, normal, mouth) = ring[index];
            let (b, next_normal, _) = ring[(index + 1) % count];
            let up = |p: V3, z: f32| v3(p.x, p.y, z);
            let inward = -normal * 1.5;
            if (normal - next_normal).len() < 1e-3 && !mouth {
                let (p, q) = (a.lerp(b, 0.08) + inward, a.lerp(b, 0.92) + inward);
                boards[board % 3].push([up(p, 30.0), up(q, 30.0), up(q, 112.0), up(p, 112.0)]);
                board += 1;
            }
        }

        let mut goal_backs = Vec::new();
        for s in [-1.0f32, 1.0] {
            let (front, back) = (s * HALF_LEN, s * (HALF_LEN + GOAL_DEPTH));
            goal_backs.push([
                v3(back, -GOAL_HALF, 0.0),
                v3(back, GOAL_HALF, 0.0),
                v3(back, GOAL_HALF, GOAL_HEIGHT),
                v3(back, -GOAL_HALF, GOAL_HEIGHT),
            ]);
            for y in [-GOAL_HALF, GOAL_HALF] {
                goal_backs.push([
                    v3(front, y, 0.0),
                    v3(back, y, 0.0),
                    v3(back, y, GOAL_HEIGHT),
                    v3(front, y, GOAL_HEIGHT),
                ]);
            }
        }

        // The stands climb away from the top of the wall in four rows.
        const ROWS: [(f32, f32); 5] = [
            (0.0, WALL_HEIGHT),
            (110.0, 232.0),
            (220.0, 318.0),
            (315.0, 416.0),
            (410.0, 520.0),
        ];
        let mut stands: [Vec<Vec<V3>>; 4] = Default::default();
        let mut crowd: [Vec<(Quad, f32)>; 3] = Default::default();
        let mut random = Random::new(0x51AD);
        for row in 0..4 {
            let (low, high) = (ROWS[row], ROWS[row + 1]);
            for chunk in 0..6 {
                let (from, to) = (chunk * count / 6, (chunk + 1) * count / 6);
                stands[row].push(strip(from, to, low, high));
            }
            for index in 0..count {
                let quad = [
                    at(index, low.0, low.1),
                    at(index + 1, low.0, low.1),
                    at(index + 1, high.0, high.1),
                    at(index, high.0, high.1),
                ];
                let across = quad[1] - quad[0];
                let people = ((across.len() / 95.0) as usize).clamp(1, 3);
                for _ in 0..people {
                    let (u, v) = (random.range(0.08, 0.92), random.range(0.1, 0.75));
                    let low = quad[0].lerp(quad[1], u);
                    let high = quad[3].lerp(quad[2], u);
                    let foot = low.lerp(high, v);
                    let side = across.norm() * 8.0;
                    let rise = (high - low).norm() * 22.0;
                    let person = [foot - side, foot + side, foot + side + rise, foot - side + rise];
                    crowd[random.next_u32() as usize % 3].push((person, random.range(0.0, TAU)));
                }
            }
        }

        Self {
            turf,
            stripes,
            pads: Vec::new(),
            lines,
            tints,
            walls,
            boards,
            rails,
            goal_backs,
            stands,
            crowd,
        }
    }
}

pub struct Scene {
    pub camera: Camera,
    root: Group,
    sky: Shape,
    skyline: Vec<Animation>,
    ground: Shape,
    stands: Vec<Shape>,
    crowd: Vec<Shape>,
    turf: Shape,
    stripes: Shape,
    tints: [Shape; 2],
    lines: Shape,
    pads_off: Shape,
    pads_on: Shape,
    shadows: Shape,
    marks: Shape,
    goal_backs: Shape,
    walls: Vec<Shape>,
    boards: Vec<Shape>,
    rails: Shape,
    objects: Group,
    overlay: Group,
    goals: Vec<GoalNode>,
    cars: Vec<CarNode>,
    ball: Option<Animation>,
    ball_gloss: Option<Animation>,
    ball_plain: Shape,
    orbs: Vec<Option<Animation>>,
    fx: Vec<Fx>,
    order: Vec<Node>,
    sorting: Vec<(f32, Node)>,
    fixed: Fixed,
    models: &'static [Model],
    path: Path,
    scratch: Clip,
    port: Rect,
    /// From 0 to 1: how hard the crowd is jumping.
    pub cheer: f32,
    clock: f32,
}

impl Scene {
    pub fn new(arena: &'static Arena, models: &'static [Model], below: Group) -> Self {
        let root = Group::new().add_to(below);
        let shape = |color: Color| Shape::new().fill(color).add_to(root);
        let sky = shape(Color::hex(arena.sky_top));
        let skyline = (0..2)
            .filter_map(|_| Animation::load(arena.sky))
            .map(|node| node.add_to(root).looping(true).play())
            .collect();
        let ground = shape(Color::hex(arena.ground));
        let stands = arena.stands.iter().map(|&c| shape(Color::hex(c))).collect();
        let crowd = arena.crowd.iter().map(|&c| shape(Color::hex(c))).collect();
        let turf = shape(Color::hex(arena.turf));
        let stripes = shape(Color::hex(arena.stripe));
        let tints = [shape(Color::WHITE), shape(Color::WHITE)];
        let lines = shape(Color::hex(arena.line).alpha(arena.line_alpha));
        let pads_off = shape(Color::hex(0x000000).alpha(0.22));
        let pads_on = shape(Color::hex(arena.pad));
        let shadows = shape(Color::hex(0x000000).alpha(0.3));
        let marks = shape(Color::WHITE.alpha(0.3));
        let goal_backs = shape(Color::hex(arena.goal_back).alpha(0.92));
        let walls = (0..4)
            .map(|level| shape(lit(arena.wall, 0.62 + level as f32 * 0.13)))
            .collect();
        let boards = arena.boards.iter().map(|&c| shape(Color::hex(c))).collect();
        let rails = shape(Color::hex(arena.rail));
        let objects = Group::new().add_to(root);
        let overlay = Group::new().add_to(root);

        let mut goals = Vec::new();
        for s in [-1.0f32, 1.0] {
            let group = Group::new().add_to(objects);
            let net = Shape::new()
                .stroke(1.6, Color::WHITE.alpha(0.42))
                .add_to(group);
            let frame = Shape::new()
                .stroke(6.0, Color::WHITE)
                .cap(Cap::Round)
                .add_to(group);
            let (front, back) = (s * HALF_LEN, s * (HALF_LEN + GOAL_DEPTH));
            let mut net_lines = Vec::new();
            let mut y = -GOAL_HALF;
            while y <= GOAL_HALF + 1.0 {
                net_lines.push((v3(back, y, 0.0), v3(back, y, GOAL_HEIGHT)));
                net_lines.push((v3(back, y, GOAL_HEIGHT), v3(front, y, GOAL_HEIGHT)));
                y += 47.5;
            }
            for step in 1..=3 {
                let z = GOAL_HEIGHT * step as f32 / 4.0;
                net_lines.push((v3(back, -GOAL_HALF, z), v3(back, GOAL_HALF, z)));
                for side in [-GOAL_HALF, GOAL_HALF] {
                    net_lines.push((v3(front, side, z), v3(back, side, z)));
                }
            }
            for step in 1..=3 {
                let x = front + (back - front) * step as f32 / 3.0;
                net_lines.push((v3(x, -GOAL_HALF, GOAL_HEIGHT), v3(x, GOAL_HALF, GOAL_HEIGHT)));
                for side in [-GOAL_HALF, GOAL_HALF] {
                    net_lines.push((v3(x, side, 0.0), v3(x, side, GOAL_HEIGHT)));
                }
            }
            let frame_lines = vec![
                (v3(front, -GOAL_HALF, 0.0), v3(front, -GOAL_HALF, GOAL_HEIGHT)),
                (v3(front, GOAL_HALF, 0.0), v3(front, GOAL_HALF, GOAL_HEIGHT)),
                (
                    v3(front, -GOAL_HALF, GOAL_HEIGHT),
                    v3(front, GOAL_HALF, GOAL_HEIGHT),
                ),
            ];
            goals.push(GoalNode {
                group,
                net,
                frame,
                net_lines,
                frame_lines,
                center: v3(front, 0.0, GOAL_HEIGHT * 0.5),
                color: Color::WHITE,
            });
        }

        let ball = Animation::load("ball").map(|node| node.add_to(objects).pause());
        let ball_gloss = Animation::load("ball_gloss").map(|node| node.add_to(objects).pause());
        let ball_plain = Shape::new().fill(Color::WHITE).add_to(objects);

        let mut fx = Vec::new();
        for kind in [
            FxKind::Hit,
            FxKind::Boom,
            FxKind::Wreck,
            FxKind::Pickup,
            FxKind::Dust,
            FxKind::Spawn,
        ] {
            let (name, count) = kind.art();
            for _ in 0..count {
                let Some(node) = Animation::load(name) else {
                    break;
                };
                node.add_to(objects).looping(false).visible(false);
                fx.push(Fx {
                    kind,
                    node,
                    pos: V3::ZERO,
                    size: 100.0,
                    art: node.size(),
                    left: 0.0,
                    drift: V3::ZERO,
                });
            }
        }

        Self {
            camera: Camera::new(),
            root,
            sky,
            skyline,
            ground,
            stands,
            crowd,
            turf,
            stripes,
            tints,
            lines,
            pads_off,
            pads_on,
            shadows,
            marks,
            goal_backs,
            walls,
            boards,
            rails,
            objects,
            overlay,
            goals,
            cars: Vec::new(),
            ball,
            ball_gloss,
            ball_plain,
            orbs: Vec::new(),
            fx,
            order: Vec::new(),
            sorting: Vec::new(),
            fixed: Fixed::new(),
            models,
            path: Path::new(),
            scratch: Clip::default(),
            port: stage::viewport(),
            cheer: 0.0,
            clock: 0.0,
        }
    }

    pub fn destroy(self) {
        self.root.destroy_all();
    }

    /// Fits the view to the part of the stage the canvas shows.
    pub fn resize(&mut self, port: Rect) {
        self.port = port;
        let (cx, cy) = port.center();
        self.camera.center = (cx, cy - port.height * 0.04);
        self.camera.focal = (port.height * 0.95).min(port.width * 0.8);
        self.camera.frame(port.x, port.y, port.width, port.height);
    }

    pub fn set_colors(&mut self, home: u32, away: u32) {
        self.tints[0].fill(Color::hex(home).alpha(0.42));
        self.tints[1].fill(Color::hex(away).alpha(0.42));
        self.goals[0].color = lit(home, 1.25);
        self.goals[1].color = lit(away, 1.25);
    }

    pub fn set_cars(&mut self, looks: &[CarLook]) {
        for car in self.cars.drain(..) {
            car.group.destroy_all();
            if let Some(flame) = car.flame {
                flame.destroy();
            }
            car.marker.destroy();
            car.tag.destroy();
        }
        for look in looks {
            let group = Group::new().add_to(self.objects);
            let flame = Animation::load("flame").map(|node| {
                node.add_to(self.objects)
                    .looping(true)
                    .play()
                    .visible(false)
            });
            let mut arrow = Path::new();
            arrow.polygon(&[(-9.0, -13.0), (9.0, -13.0), (0.0, 0.0)]);
            let color = if look.is_player {
                Color::WHITE
            } else {
                lit(look.paint, 1.15)
            };
            let marker = Shape::new()
                .path(&arrow)
                .fill(color)
                .stroke(2.0, Color::hex(0x0B1220).alpha(0.7))
                .add_to(self.overlay);
            let tag = Text::new(&look.name)
                .size(17.0)
                .color(Color::WHITE)
                .align(0.5, 1.0)
                .add_to(self.overlay);
            let points = self.models[look.model].points.len();
            self.cars.push(CarNode {
                group,
                pool: Pool::new(group),
                look: look.clone(),
                flame,
                marker,
                tag,
                world: vec![V3::ZERO; points],
                seen: vec![V3::ZERO; points],
                batch: Path::new(),
            });
        }
        self.order.clear();
    }

    /// The big pads carry an orb while they are full.
    pub fn set_pads(&mut self, pads: &[Pad]) {
        for orb in self.orbs.drain(..).flatten() {
            orb.destroy();
        }
        self.fixed.pads = pads
            .iter()
            .map(|pad| {
                if pad.big {
                    disc(pad.pos, 44.0, 12)
                } else {
                    disc(pad.pos, 19.0, 8)
                }
            })
            .collect();
        for pad in pads {
            self.orbs.push(if pad.big {
                Animation::load("orb").map(|node| node.add_to(self.objects).looping(true).play())
            } else {
                None
            });
        }
        self.order.clear();
    }

    pub fn fx(&mut self, kind: FxKind, pos: V3, size: f32, tint: Option<u32>) {
        let mut pick = None;
        for (index, fx) in self.fx.iter().enumerate() {
            if fx.kind != kind {
                continue;
            }
            let better = pick.is_none_or(|best: usize| fx.left < self.fx[best].left);
            if better {
                pick = Some(index);
            }
        }
        let Some(index) = pick else {
            return;
        };
        let fx = &mut self.fx[index];
        fx.pos = pos;
        fx.size = size;
        fx.left = fx.node.duration().max(0.1);
        fx.drift = V3::ZERO;
        if let Some(tint) = tint {
            fx.node.slot_color("paint", Color::hex(tint));
        }
        fx.node.stop().play().visible(true);
    }

    /// Fits the outline of a flat polygon into the path being built.
    fn add(&mut self, points: &[V3]) {
        self.camera
            .polygon(points, &mut self.scratch, &mut self.path);
    }

    fn ribbon(&mut self, points: &[V3]) {
        self.camera
            .ribbon(points, &mut self.scratch, &mut self.path);
    }

    fn quad(&mut self, points: &[V3; 4]) {
        self.camera
            .polygon(points, &mut self.scratch, &mut self.path);
    }

    fn fill(&mut self, shape: Shape) {
        shape.path(&self.path);
        self.path.clear();
    }

    fn draw_fixed(&mut self, pads: &[Pad]) {
        let port = self.port;
        let horizon = self.camera.horizon();
        // Sky down to the horizon, and a band of ground under it for what
        // little shows past the walls.
        let sky = (horizon + 2.0 - port.y).clamp(0.0, port.height);
        self.sky.clear().rect(port.x, port.y, port.width, sky, 0.0);
        let below = (horizon - 1.0).clamp(port.y, port.y + port.height);
        let band = (port.y + port.height - below).min(port.height * 0.3);
        self.ground.clear().rect(port.x, below, port.width, band, 0.0);
        // The skyline turns with the camera, twice over to close the circle.
        let scale = TAU * self.camera.focal / SKY_WIDTH;
        let turn = self.camera.yaw.rem_euclid(TAU) / TAU * SKY_WIDTH * scale;
        let wide = SKY_WIDTH * scale;
        let mut left = self.camera.center.0 - turn;
        if left + wide < port.x + port.width {
            left += wide;
        }
        for (index, strip) in self.skyline.iter().enumerate() {
            strip.transform(Transform {
                a: scale,
                b: 0.0,
                c: 0.0,
                d: scale,
                tx: left - index as f32 * wide,
                ty: horizon - SKY_HORIZON * scale,
            });
        }

        let fixed = std::mem::replace(&mut self.fixed, Fixed::empty());
        let camera = self.camera;
        for (row, strips) in fixed.stands.iter().enumerate() {
            for strip in strips.iter() {
                self.ribbon(strip);
            }
            self.fill(self.stands[row]);
        }
        let hop = self.cheer * 16.0;
        for (colour, people) in fixed.crowd.iter().enumerate() {
            for (quad, phase) in people {
                if camera.behind(quad[0], 60.0) {
                    continue;
                }
                if hop > 0.1 {
                    let lift = (self.clock * 11.0 + phase).sin().max(0.0) * hop;
                    let up = v3(0.0, 0.0, lift);
                    self.quad(&[quad[0] + up, quad[1] + up, quad[2] + up, quad[3] + up]);
                } else {
                    self.quad(quad);
                }
            }
            self.fill(self.crowd[colour]);
        }
        self.add(&fixed.turf);
        self.fill(self.turf);
        for stripe in fixed.stripes.iter() {
            self.add(stripe);
        }
        self.fill(self.stripes);
        for team in 0..2 {
            for area in &fixed.tints[team] {
                self.add(area);
            }
            self.fill(self.tints[team]);
        }
        for line in fixed.lines.iter() {
            self.add(line);
        }
        self.fill(self.lines);

        for full in [false, true] {
            for (pad, outline) in pads.iter().zip(&fixed.pads) {
                if (pad.empty <= 0.0) == full && !camera.behind(pad.pos, 60.0) {
                    self.add(outline);
                }
            }
            self.fill(if full { self.pads_on } else { self.pads_off });
        }

        for quad in &fixed.goal_backs {
            self.quad(quad);
        }
        self.fill(self.goal_backs);
        for (level, strips) in fixed.walls.iter().enumerate() {
            for strip in strips.iter() {
                self.ribbon(strip);
            }
            self.fill(self.walls[level]);
        }
        for (colour, quads) in fixed.boards.iter().enumerate() {
            for quad in quads {
                self.quad(quad);
            }
            self.fill(self.boards[colour]);
        }
        for strip in &fixed.rails {
            self.ribbon(strip);
        }
        self.fill(self.rails);
        self.fixed = fixed;
    }

    fn draw_goals(&mut self) {
        for index in 0..self.goals.len() {
            let goal = &self.goals[index];
            let Some((_, _, depth)) = self.camera.project(goal.center) else {
                goal.group.visible(false);
                continue;
            };
            goal.group.visible(true);
            for &(a, b) in &goal.net_lines {
                self.camera.line(a, b, &mut self.path);
            }
            goal.net.path(&self.path);
            self.path.clear();
            for &(a, b) in &goal.frame_lines {
                self.camera.line(a, b, &mut self.path);
            }
            goal.frame.path(&self.path);
            self.path.clear();
            let width = (11.0 * self.camera.scale_at(depth)).clamp(2.0, 30.0);
            goal.frame.stroke(width, goal.color);
            self.sorting.push((depth + 40.0, goal.group.node()));
        }
    }

    fn draw_car(&mut self, index: usize, pose: &CarPose) {
        let camera = self.camera;
        let car = &mut self.cars[index];
        car.pool.begin();
        let model = &self.models[car.look.model];
        let seen_at = camera.see(pose.pos + v3(0.0, 0.0, 20.0));
        if !pose.shown || seen_at.z < NEAR + 60.0 {
            car.pool.end();
            car.group.visible(false);
            car.marker.visible(false);
            car.tag.visible(false);
            if let Some(flame) = car.flame {
                flame.visible(false);
            }
            return;
        }
        car.group.visible(true);

        // The car's own axes in the arena: lean, then flip, then heading.
        let pivot = v3(0.0, 0.0, 20.0);
        let (sin_h, cos_h) = pose.heading.sin_cos();
        let (sin_r, cos_r) = pose.lean.0.sin_cos();
        let (sin_p, cos_p) = pose.lean.1.sin_cos();
        let angle = if pose.flip > 0.0 {
            (1.0 - pose.flip) * TAU
        } else {
            0.0
        };
        let (sin_f, cos_f) = angle.sin_cos();
        let axis = v3(-pose.flip_way.1, pose.flip_way.0, 0.0);
        let turn = |v: V3| -> V3 {
            let v = v3(v.x, v.y * cos_r - v.z * sin_r, v.y * sin_r + v.z * cos_r);
            let v = v3(v.x * cos_p - v.z * sin_p, v.y, v.x * sin_p + v.z * cos_p);
            let v = if angle != 0.0 {
                v * cos_f + axis.cross(v) * sin_f + axis * (axis.dot(v) * (1.0 - cos_f))
            } else {
                v
            };
            v.turned(sin_h, cos_h)
        };
        let (ex, ey, ez) = (turn(v3(1.0, 0.0, 0.0)), turn(v3(0.0, 1.0, 0.0)), turn(v3(0.0, 0.0, 1.0)));
        let origin = pose.pos + pivot;
        let place = |p: V3| -> V3 {
            let p = p - pivot;
            origin + ex * p.x + ey * p.y + ez * p.z
        };
        let to_eye = camera.pos - origin;
        let eye = v3(to_eye.dot(ex), to_eye.dot(ey), to_eye.dot(ez)) + pivot;

        let (sin_s, cos_s) = (pose.steer * 0.5).sin_cos();
        for part in &model.parts {
            let steers = matches!(part.role, Role::Wheel(_, true));
            for at in part.points.0..part.points.1 {
                let mut point = model.points[at];
                if steers {
                    point = part.center + (point - part.center).turned(sin_s, cos_s);
                }
                let world = place(point);
                car.world[at] = world;
                car.seen[at] = camera.see(world);
            }
        }

        // Far parts first.
        let mut parts: [(f32, f32, usize); 8] = [(0.0, 0.0, usize::MAX); 8];
        for (slot, part) in model.parts.iter().enumerate().take(8) {
            let key = match part.role {
                Role::Body => 0.0,
                Role::Top | Role::Wing => {
                    if eye.z > model.deck {
                        1.0
                    } else {
                        -1.0
                    }
                }
                Role::Wheel(side, _) => {
                    if eye.y * side as f32 > model.half_width || eye.z < 8.0 {
                        2.0
                    } else {
                        -2.0
                    }
                }
            };
            parts[slot] = (key, -camera.see(place(part.center)).z, slot);
        }
        let used = model.parts.len().min(8);
        parts[..used].sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));

        let paint = car.look.paint;
        for &(_, _, slot) in &parts[..used] {
            let part = &model.parts[slot];
            let steers = matches!(part.role, Role::Wheel(_, true));
            // Tyres and trim are dark enough to take one shade a part, and
            // so one shape.
            let mut dark: Option<Tint> = None;
            car.batch.clear();
            'faces: for face in &part.faces {
                let mut normal = face.normal;
                if steers {
                    normal = normal.turned(sin_s, cos_s);
                }
                let normal = ex * normal.x + ey * normal.y + ez * normal.z;
                let first = car.world[face.at[0] as usize];
                if normal.dot(camera.pos - first) <= 0.0 {
                    continue;
                }
                let batched = matches!(face.tint, Tint::Tyre | Tint::Trim);
                if face.at.iter().any(|&at| car.seen[at as usize].z <= NEAR) {
                    continue 'faces;
                }
                let path = if batched { &mut car.batch } else { &mut self.path };
                if !batched {
                    path.clear();
                }
                for (corner, &at) in face.at.iter().enumerate() {
                    let (x, y) = camera.place(car.seen[at as usize]);
                    if corner == 0 {
                        path.move_to(x, y);
                    } else {
                        path.line_to(x, y);
                    }
                }
                path.close();
                if batched {
                    dark = Some(face.tint);
                    continue 'faces;
                }
                if let Some(tint) = dark.take() {
                    let color = if tint == Tint::Tyre { 0x1A1C22 } else { 0x2B303A };
                    car.pool.draw(&car.batch, Color::hex(color));
                    car.batch.clear();
                }
                let light = brightness(normal);
                let color = match face.tint {
                    Tint::Paint => lit(paint, light),
                    Tint::Under => lit(paint, light * 0.5),
                    Tint::Glass => lit(0x2C4660, light * 1.12),
                    Tint::Tyre | Tint::Trim => Color::hex(0x1A1C22),
                    Tint::Hub => lit(0xC9D1DA, light),
                    Tint::Lamp => Color::hex(0xFFF4C2),
                    Tint::Tail => Color::hex(0xFF3347),
                    Tint::Stripe => lit(0xF4F6F8, light),
                };
                car.pool.draw(&self.path, color);
            }
            if let Some(tint) = dark {
                let color = if tint == Tint::Tyre { 0x1A1C22 } else { 0x2B303A };
                car.pool.draw(&car.batch, Color::hex(color));
            }
        }
        self.path.clear();
        car.pool.end();
        self.sorting.push((seen_at.z, car.group.node()));

        // The flame trails from the tail.
        if let Some(flame) = car.flame {
            let tail = place(v3(-58.0, 0.0, 19.0));
            let tip = place(v3(-150.0, 0.0, 19.0));
            match (pose.boosting, camera.project(tail), camera.project(tip)) {
                (true, Some((tx, ty, depth)), Some((px, py, _))) => {
                    let (dx, dy) = (tx - px, ty - py);
                    let scale = camera.scale_at(depth);
                    let long = (dx * dx + dy * dy).sqrt().max(34.0 * scale);
                    let angle = if dx.abs() + dy.abs() > 0.5 {
                        dy.atan2(dx)
                    } else {
                        -PI / 2.0
                    };
                    flame.visible(true).transform(sprite(
                        tx,
                        ty,
                        angle,
                        long / 120.0,
                        scale * 44.0 / 48.0,
                        116.0,
                        24.0,
                    ));
                    let toward = (camera.pos - tail).dot(ex);
                    let depth = if toward < 0.0 { depth - 30.0 } else { depth + 30.0 };
                    self.sorting.push((depth, flame.node()));
                }
                _ => {
                    flame.visible(false);
                }
            }
        }

        // The name over the roof.
        let top = pose.pos + v3(0.0, 0.0, 78.0);
        match camera.project(top) {
            Some((x, y, depth)) if depth < 2600.0 => {
                let scale = (camera.scale_at(depth) * 1.5).clamp(0.6, 1.5);
                car.marker.visible(true).pose(x, y, 0.0, scale);
                let near = depth < 1500.0 && !car.look.is_player;
                car.tag.visible(near).at(x, y - 15.0 * scale);
            }
            _ => {
                car.marker.visible(false);
                car.tag.visible(false);
            }
        }
    }

    fn draw_ball(&mut self, ball: &BallPose) {
        let camera = self.camera;
        let Some((x, y, depth)) = camera.project(ball.pos) else {
            if let Some(node) = self.ball {
                node.visible(false);
            }
            if let Some(node) = self.ball_gloss {
                node.visible(false);
            }
            self.ball_plain.clear();
            return;
        };
        let scale = camera.scale_at(depth) * BALL_R / BALL_ART_R;
        match self.ball {
            Some(node) => {
                // The pattern runs along the way it rolls, as that way looks from here.
                let ahead = camera
                    .project(ball.pos + heading(ball.roll_way) * 12.0)
                    .map_or(0.0, |(ax, ay, _)| (ay - y).atan2(ax - x));
                let frames = node.total_frames().max(1.0);
                let frame = (ball.rolled / BALL_TURN).fract() * (frames - 1.0);
                node.visible(true).set_frame(frame).transform(sprite(
                    x,
                    y,
                    ahead,
                    scale,
                    scale,
                    BALL_ART / 2.0,
                    BALL_ART / 2.0,
                ));
                self.sorting.push((depth, node.node()));
                if let Some(gloss) = self.ball_gloss {
                    gloss.visible(true).transform(sprite(
                        x,
                        y,
                        0.0,
                        scale,
                        scale,
                        BALL_ART / 2.0,
                        BALL_ART / 2.0,
                    ));
                    self.sorting.push((depth - 0.5, gloss.node()));
                }
            }
            None => {
                self.ball_plain
                    .clear()
                    .circle(x, y, BALL_R * camera.scale_at(depth));
                self.sorting.push((depth, self.ball_plain.node()));
            }
        }
    }

    fn draw_shadows(&mut self, snapshot: &Snapshot) {
        for pose in snapshot.cars.iter().filter(|pose| pose.shown) {
            let fwd = heading(pose.heading) * CAR_HALF_LEN;
            let side = v3(-fwd.y, fwd.x, 0.0) * (CAR_HALF_WID / CAR_HALF_LEN);
            let at = v3(pose.pos.x + pose.pos.z * 0.2, pose.pos.y + pose.pos.z * 0.25, 0.0);
            self.add(&[at + fwd + side, at + fwd - side, at - fwd - side, at - fwd + side]);
        }
        let ball = snapshot.ball.pos;
        let high = ball.z - BALL_R;
        let radius = BALL_R * (1.0 - (high / 900.0).min(0.45));
        let under = v3(ball.x + high * 0.2, ball.y + high * 0.25, 0.0);
        let mut outline = [V3::ZERO; 12];
        for (corner, &(cos, sin)) in outline.iter_mut().zip(&ROUND) {
            *corner = under + v3(cos * radius, sin * radius, 0.0);
        }
        self.add(&outline);
        self.fill(self.shadows);
        // A ring right under a ball in the air, to judge where it comes down.
        if high > 60.0 {
            let floor = v3(ball.x, ball.y, 0.0);
            let (inner, outer) = (BALL_R * 0.92, BALL_R * 1.18);
            for step in (0..12).step_by(2) {
                let ((ac, a_s), (bc, bs)) = (ROUND[step], ROUND[step + 1]);
                self.quad(&[
                    floor + v3(ac * inner, a_s * inner, 0.0),
                    floor + v3(bc * inner, bs * inner, 0.0),
                    floor + v3(bc * outer, bs * outer, 0.0),
                    floor + v3(ac * outer, a_s * outer, 0.0),
                ]);
            }
        }
        self.fill(self.marks);
    }

    fn draw_fx(&mut self, dt: f32, pads: &[Pad]) {
        let camera = self.camera;
        for fx in &mut self.fx {
            if fx.left <= 0.0 {
                continue;
            }
            fx.left -= dt;
            fx.pos += fx.drift * dt;
            match camera.project(fx.pos) {
                Some((x, y, depth)) if fx.left > 0.0 => {
                    let scale = camera.scale_at(depth) * fx.size / fx.art.0;
                    fx.node.visible(true).transform(sprite(
                        x,
                        y,
                        0.0,
                        scale,
                        scale,
                        fx.art.0 / 2.0,
                        fx.art.1 / 2.0,
                    ));
                    self.sorting.push((depth - 20.0, fx.node.node()));
                }
                _ => {
                    fx.node.visible(false);
                }
            }
        }
        for (pad, orb) in pads.iter().zip(&self.orbs) {
            let Some(orb) = orb else {
                continue;
            };
            let bob = (self.clock * 2.4 + pad.pos.x * 0.01).sin() * 6.0;
            match camera.project(pad.pos + v3(0.0, 0.0, 46.0 + bob)) {
                Some((x, y, depth)) if pad.empty <= 0.0 => {
                    let scale = camera.scale_at(depth) * 84.0 / 120.0;
                    orb.visible(true)
                        .transform(sprite(x, y, 0.0, scale, scale, 60.0, 60.0));
                    self.sorting.push((depth, orb.node()));
                }
                _ => {
                    orb.visible(false);
                }
            }
        }
    }

    pub fn draw(&mut self, snapshot: &Snapshot, pads: &[Pad], dt: f32) {
        self.clock += dt;
        self.camera.aim();
        self.sorting.clear();
        self.draw_fixed(pads);
        self.draw_shadows(snapshot);
        self.draw_goals();
        for (index, pose) in snapshot.cars.iter().enumerate().take(self.cars.len()) {
            self.draw_car(index, pose);
        }
        self.draw_ball(&snapshot.ball);
        self.draw_fx(dt, pads);

        // Put what moves in order, far to near, when the order changed.
        self.sorting.sort_by(|a, b| b.0.total_cmp(&a.0));
        let same = self.sorting.len() == self.order.len()
            && self.sorting.iter().zip(&self.order).all(|(a, b)| a.1 == *b);
        if !same {
            self.order.clear();
            for &(_, node) in &self.sorting {
                self.objects.add(node);
                self.order.push(node);
            }
        }
    }

    /// Where a point of the arena is on the stage, and how far off.
    pub fn locate(&self, point: V3) -> Option<(f32, f32, f32)> {
        self.camera.project(point)
    }
}

impl Fixed {
    fn empty() -> Self {
        Self {
            turf: Vec::new(),
            stripes: Vec::new(),
            pads: Vec::new(),
            lines: Vec::new(),
            tints: Default::default(),
            walls: Default::default(),
            boards: Default::default(),
            rails: Vec::new(),
            goal_backs: Vec::new(),
            stands: Default::default(),
            crowd: Default::default(),
        }
    }
}
