//! Draws a match in perspective.
//!
//! The scene graph is flat: shapes, in the order they were added. So the
//! picture is built back to front. The arena is in layers that never need
//! sorting among themselves (`bowl`), and the few things that do move through
//! one another (cars, ball, goals, sparks) are put in order by how far they
//! are, each one a node of its own.

use std::f32::consts::{PI, TAU};

use dotlottie_script::*;

use super::{
    bowl::{is_outside, lay, Bowl, LIGHT},
    data::Arena,
    models::{Tint, MODELS},
    parts::{center, faded, filled, glow, hex, lit, mix, polygon, put, words, Art, WHITE},
    v3::{heading, v3, Camera, Pen, Seen, NEAR, V3},
    world::{
        Pad, World, BALL_R, CAR_HALF_LEN, CAR_HALF_WID, GOAL_DEPTH, GOAL_HALF, GOAL_HEIGHT,
        HALF_LEN,
    },
};

/// The ball is drawn this wide, and its pattern comes round after this much rolling.
const BALL_ART: f32 = 128.0;
const BALL_ART_R: f32 = 60.0;
const BALL_TURN: f32 = 120.0;

/// How far aside a shadow is for each unit that what throws it is above the floor.
const SHADOW: V3 = v3(0.25, 0.31, 0.0);

/// What decides how the faces of a car look.
struct Look {
    paint: u32,
    dark: u32,
    to_eye: V3,
}

impl Look {
    fn shade(&self, tint: Tint, normal: V3) -> u32 {
        // How rough it is, and how much of the light it throws back.
        let (color, gloss) = match tint {
            Tint::Paint => (self.paint, 0.38),
            Tint::Under => (mix(self.paint, 0x000000, 0.5), 0.0),
            Tint::Stripe => (0xF6F8FA, 0.3),
            Tint::Glass => (0x24405C, 0.9),
            Tint::Sheen => (0x6FA3C8, 0.4),
            Tint::Metal => (0xC4CDD6, 0.7),
            Tint::Trim => return 0x23272F,
            Tint::Tyre => return if normal.z > 0.35 { 0x2A2D35 } else { 0x17191E },
            Tint::Dark => return 0x0E1015,
            Tint::Lamp => return 0xFFF6CF,
            Tint::Tail => return 0xFF2E45,
        };
        // Light goes round a corner a little, and what is turned away takes the color of
        // shadows rather than black.
        let facing = normal.dot(LIGHT) * 0.5 + 0.5;
        let shadow = mix(mix(color, 0x000000, 0.38), self.dark, 0.3);
        let lit = mix(shadow, color, facing * 1.35);
        let half = (LIGHT + self.to_eye).norm();
        let shine = normal.dot(half).max(0.0).powi(26) * gloss;
        let sky = normal.z.max(0.0) * 0.035;

        mix(lit, 0xFFFFFF, sky + shine)
    }
}

/// Turns a sprite by `angle` and scales it, with its point `at` put at `(x, y)`.
fn pin(node: &Node, [x, y]: [f32; 2], angle: f32, scale: [f32; 2], at: [f32; 2]) {
    // The pivot stays where it is without the turn and the scale, which is this far from the
    // position.
    node.set_pivot(at[0], at[1])
        .set_rotation(angle)
        .set_scale(scale[0], scale[1])
        .set_position(x - at[0], y - at[1]);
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
                heading: a.heading + super::v3::turn_to(a.heading, b.heading) * t,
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
    art: Art,
    pos: V3,
    /// How wide in the arena.
    size: f32,
    left: f32,
}

/// Shapes handed out one after another each frame, kept from frame to frame.
struct Pool {
    group: Group,
    /// Each with the color it has.
    shapes: Vec<(Shape, Rgba)>,
    used: usize,
    was_used: usize,
}

impl Pool {
    fn new(group: Group) -> Self {
        Self {
            group,
            shapes: Vec::new(),
            used: 0,
            was_used: 0,
        }
    }

    fn begin(&mut self) {
        self.was_used = self.used;
        self.used = 0;
    }

    fn draw(&mut self, path: &Path, color: Rgba) {
        if self.used == self.shapes.len() {
            self.shapes.push((filled(&self.group, color), color));
        }
        let (shape, was) = &mut self.shapes[self.used];
        path.give_to(shape);
        if *was != color {
            shape.fill(color);
            *was = color;
        }
        self.used += 1;
    }

    fn end(&mut self) {
        for (shape, _) in &self.shapes[self.used..self.was_used.max(self.used)] {
            shape.clear();
        }
    }
}

/// What moves through the others, and so has to be put in order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Thing {
    Goal(usize),
    Net(usize),
    Car(usize),
    Flame(usize),
    Ball,
    Gloss,
    Fx(usize),
    Orb(usize),
}

struct CarNode {
    pool: Pool,
    look: CarLook,
    flame: Option<Art>,
    marker: Shape,
    tag: Tag,
    /// Its shadow, its color mirrored in the floor, and the light of its flame there.
    soft: Shape,
    aura: Shape,
    burn: Shape,
    /// Whether it is in a goal, which is seen only through its mouth.
    is_inside: bool,
    world: Vec<V3>,
    seen: Vec<Seen>,
    /// Its parts, those that are drawn first at the start.
    order: Vec<usize>,
    /// How far its wheels are turned, and where it was.
    spin: f32,
    last: V3,
}

/// The name of who drives, on a plate so that it can be read over anything.
struct Tag {
    group: Group,
    width: f32,
}

impl Tag {
    fn new(on: &Group, name: &str, color: u32) -> Self {
        let group = put(on, Group::new());
        let plate = filled(&group, faded(0x0B1220, 0.72));
        let edge = filled(&group, hex(color));
        let text = words(&group, name, 15.0, WHITE);
        let width = text.measure().width + 22.0;
        plate.rect(-width / 2.0, -23.0, width, 22.0, 6.0);
        edge.rect(-width / 2.0 + 5.0, -18.0, 3.0, 12.0, 1.5);
        text.set_position(3.0, -12.0);

        Self { group, width }
    }
}

struct GoalNode {
    net: Shape,
    frame: Group,
    /// The light around the posts, the posts, and where they shine: with how wide each is.
    posts: [(Shape, f32); 3],
    net_lines: Vec<(V3, V3)>,
    frame_lines: Vec<(V3, V3)>,
    center: V3,
    color: u32,
}

pub struct Scene {
    pub camera: Camera,
    root: Group,
    bowl: Bowl,
    /// For the light on the floor, and for the shadows over it.
    lights: Group,
    softs: Group,
    ball_soft: Shape,
    shadows: Shape,
    marks: Shape,
    /// How much the floor mirrors.
    shine: f32,
    /// The color of shadows.
    dark: u32,
    objects: Group,
    overlay: Group,
    goals: Vec<GoalNode>,
    cars: Vec<CarNode>,
    ball: Option<Art>,
    ball_gloss: Option<Art>,
    orbs: Vec<Option<Art>>,
    fx: Vec<Fx>,
    /// What is drawn, far to near, and whether it is in a goal.
    order: Vec<(Thing, bool)>,
    sorting: Vec<(f32, Thing)>,
    pen: Pen,
    port: Rect,
    /// From 0 to 1: how hard the crowd is jumping.
    pub cheer: f32,
    clock: f32,
}

impl Scene {
    pub fn new(arena: &'static Arena, below: &Group) -> Self {
        let root = put(below, Group::new());
        let bowl = Bowl::new(arena, &root);
        bowl.run();
        let [lights, softs] = [(); 2].map(|()| put(&bowl.floor, Group::new()));
        let ball_soft = glow(&softs, arena.shade, 0.75);
        let [shadows, marks] = [faded(arena.shade, 0.34), faded(0xFFFFFF, 0.45)]
            .map(|color| filled(&bowl.floor, color));
        let objects = put(&root, Group::new());
        let overlay = put(&root, Group::new());

        let mut goals = Vec::new();
        for s in [-1.0f32, 1.0] {
            let net = put(&bowl.inside, Shape::new());
            let frame = put(&objects, Group::new());
            let posts = [30.0, 11.0, 3.5].map(|width| {
                let post = put(&frame, Shape::new());
                post.set_stroke_style(Cap::Round, Join::Round, 4.0);

                (post, width)
            });
            net.stroke(1.6, faded(0xFFFFFF, 0.42));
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
                net_lines.push((
                    v3(x, -GOAL_HALF, GOAL_HEIGHT),
                    v3(x, GOAL_HALF, GOAL_HEIGHT),
                ));
                for side in [-GOAL_HALF, GOAL_HALF] {
                    net_lines.push((v3(x, side, 0.0), v3(x, side, GOAL_HEIGHT)));
                }
            }
            let frame_lines = vec![
                (
                    v3(front, -GOAL_HALF, 0.0),
                    v3(front, -GOAL_HALF, GOAL_HEIGHT),
                ),
                (v3(front, GOAL_HALF, 0.0), v3(front, GOAL_HALF, GOAL_HEIGHT)),
                (
                    v3(front, -GOAL_HALF, GOAL_HEIGHT),
                    v3(front, GOAL_HALF, GOAL_HEIGHT),
                ),
            ];
            goals.push(GoalNode {
                net,
                frame,
                posts,
                net_lines,
                frame_lines,
                center: v3(front, 0.0, GOAL_HEIGHT * 0.5),
                color: 0xFFFFFF,
            });
        }

        let [ball, ball_gloss] = ["ball", "ball_gloss"].map(|id| Art::load(&objects, id));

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
                let Some(art) = Art::load(&objects, name) else {
                    break;
                };
                art.set_visible(false);
                fx.push(Fx {
                    kind,
                    art,
                    pos: V3::ZERO,
                    size: 100.0,
                    left: 0.0,
                });
            }
        }

        Self {
            camera: Camera::new(),
            root,
            bowl,
            lights,
            softs,
            ball_soft,
            shadows,
            marks,
            shine: arena.shine,
            dark: arena.shade,
            objects,
            overlay,
            goals,
            cars: Vec::new(),
            ball,
            ball_gloss,
            orbs: Vec::new(),
            fx,
            order: Vec::new(),
            sorting: Vec::new(),
            pen: Pen::default(),
            port: viewport(),
            cheer: 0.0,
            clock: 0.0,
        }
    }

    pub fn destroy(self) {
        self.root.detach();
    }

    /// Fits the view to the part of the stage the canvas shows.
    pub fn resize(&mut self, port: Rect) {
        self.port = port;
        let (cx, cy) = center(&port);
        self.camera.center = (cx, cy - port.height * 0.04);
        self.camera.focal = (port.height * 0.95).min(port.width * 0.8);
        self.camera.frame(port.x, port.y, port.width, port.height);
    }

    pub fn set_colors(&mut self, home: u32, away: u32) {
        self.bowl.set_colors([home, away]);
        self.goals[0].color = lit(home, 1.12);
        self.goals[1].color = lit(away, 1.12);
    }

    pub fn set_cars(&mut self, looks: &[CarLook]) {
        for car in self.cars.drain(..) {
            car.pool.group.detach();
            if let Some(flame) = car.flame {
                flame.detach();
            }
            car.marker.detach();
            car.tag.group.detach();
            for light in [car.soft, car.aura, car.burn] {
                light.detach();
            }
        }
        for look in looks {
            let group = put(&self.objects, Group::new());
            let flame = Art::load(&self.objects, "flame");
            if let Some(flame) = &flame {
                flame.run();
                flame.set_visible(false);
            }
            let color = if look.is_player {
                0xFFFFFF
            } else {
                lit(look.paint, 1.15)
            };
            let marker = filled(&self.overlay, hex(color));
            marker.stroke(2.0, faded(0x0B1220, 0.7));
            let mut arrow = Path::new();
            polygon(&mut arrow, &[(-9.0, -13.0), (9.0, -13.0), (0.0, 0.0)]);
            arrow.give_to(&marker);
            let tag = Tag::new(&self.overlay, &look.name, lit(look.paint, 1.15));
            let points = MODELS[look.model].points.len();
            self.cars.push(CarNode {
                pool: Pool::new(group),
                look: look.clone(),
                flame,
                marker,
                tag,
                soft: glow(&self.softs, self.dark, 0.75),
                aura: glow(&self.lights, look.paint, 0.6),
                burn: glow(&self.lights, 0xFFA23A, 0.62),
                is_inside: false,
                world: vec![V3::ZERO; points],
                seen: vec![V3::ZERO; points],
                order: Vec::new(),
                spin: 0.0,
                last: V3::ZERO,
            });
        }
        self.order.clear();
    }

    /// The big pads carry an orb while they are full.
    pub fn set_pads(&mut self, pads: &[Pad]) {
        for orb in self.orbs.drain(..).flatten() {
            orb.detach();
        }
        for pad in pads {
            let orb = pad.big.then(|| Art::load(&self.objects, "orb")).flatten();
            if let Some(orb) = &orb {
                orb.run();
            }
            self.orbs.push(orb);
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
        fx.left = fx.art.info.seconds.max(0.1);
        if let Some(tint) = tint {
            fx.art.paint("paint", tint);
        }
        fx.art.set_frame(0.0).play().set_visible(true);
    }

    fn draw_goals(&mut self) {
        let (camera, pen) = (&self.camera, &mut self.pen);
        for (index, goal) in self.goals.iter().enumerate() {
            let depth = camera.see(goal.center).z;
            let is_seen = depth > NEAR;
            goal.net.set_visible(is_seen);
            goal.frame.set_visible(is_seen);
            if !is_seen {
                continue;
            }
            for &(a, b) in &goal.net_lines {
                camera.line(a, b, &mut pen.path);
            }
            pen.give_to(&goal.net);
            for &(a, b) in &goal.frame_lines {
                camera.line(a, b, &mut pen.path);
            }
            let scale = camera.scale_at(depth).min(2.7);
            let colors = [
                faded(goal.color, 0.12 + 0.22 * self.shine),
                hex(goal.color),
                hex(mix(goal.color, 0xFFFFFF, 0.7)),
            ];
            for ((post, width), color) in goal.posts.iter().zip(colors) {
                pen.path.give_to(post);
                post.stroke((width * scale).max(0.8), color);
            }
            pen.path.clear();
            self.sorting.push((depth + 40.0, Thing::Goal(index)));
            self.sorting.push((depth, Thing::Net(index)));
        }
    }

    fn draw_car(&mut self, index: usize, pose: &CarPose, ball: Option<(f32, f32, f32)>) {
        let camera = self.camera;
        let car = &mut self.cars[index];
        // The camera may be in the goal as well, and then nothing is in the way.
        car.is_inside = pose.pos.x.abs() > HALF_LEN && camera.pos.x.abs() < HALF_LEN;
        car.pool.begin();
        let model = &MODELS[car.look.model];
        let seen_at = camera.see(pose.pos + v3(0.0, 0.0, 20.0));
        // Beside the view is out of it too. What is near and far aside would be drawn at places
        // that are larger than a path may have.
        if !pose.shown || seen_at.z < NEAR + 60.0 || !camera.shows(seen_at, 160.0) {
            car.pool.end();
            car.pool.group.set_visible(false);
            car.marker.set_visible(false);
            car.tag.group.set_visible(false);
            if let Some(flame) = &car.flame {
                flame.set_visible(false);
            }
            return;
        }
        car.pool.group.set_visible(true);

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
        let (ex, ey, ez) = (
            turn(v3(1.0, 0.0, 0.0)),
            turn(v3(0.0, 1.0, 0.0)),
            turn(v3(0.0, 0.0, 1.0)),
        );
        let origin = pose.pos + pivot;
        let place = |p: V3| -> V3 {
            let p = p - pivot;
            origin + ex * p.x + ey * p.y + ez * p.z
        };
        let to_eye = camera.pos - origin;
        let eye = v3(to_eye.dot(ex), to_eye.dot(ey), to_eye.dot(ez)) + pivot;

        // The wheels turn by how far it went the way it faces.
        let ahead = (pose.pos - car.last).dot(heading(pose.heading));
        car.last = pose.pos;
        if ahead.abs() < 120.0 {
            car.spin = (car.spin - ahead / 14.0) % TAU;
        }
        let steer = (pose.steer * 0.5).sin_cos();
        let still = (0.0, 1.0);
        for part in &model.parts {
            let points = part.points.0..part.points.1;
            let seen = car.world[points.clone()]
                .iter_mut()
                .zip(&mut car.seen[points.clone()]);
            for (&point, (world, seen)) in model.points[points].iter().zip(seen) {
                let point = part.wheel.map_or(point, |wheel| {
                    let (sin, cos) = car.spin.sin_cos();
                    let v = point - wheel.middle;
                    let v = v3(v.x * cos - v.z * sin, v.y, v.x * sin + v.z * cos);
                    let (sin, cos) = if wheel.steers { steer } else { still };

                    wheel.middle + v.turned(sin, cos)
                });
                *world = place(point);
                *seen = camera.see(*world);
            }
        }

        model.order(eye, &mut car.order);
        let look = Look {
            paint: car.look.paint,
            dark: self.dark,
            to_eye: to_eye.norm(),
        };
        let is_near = seen_at.z < 1400.0;
        // What comes out alike one after the other is one shape.
        let path = &mut self.pen.path;
        path.clear();
        let mut color = None;
        for &nth in &car.order {
            let part = &model.parts[nth];
            for face in part.faces.iter().filter(|face| is_near || !face.is_detail) {
                let corner = |at: u16| (car.world[at as usize], car.seen[at as usize]);
                // As a wheel turns so do its faces, so where they look is found anew.
                let normal = match part.wheel {
                    Some(_) => {
                        let [a, b, c] = [0, face.at.len() / 3, face.at.len() * 2 / 3]
                            .map(|nth| corner(face.at[nth]).0);

                        (b - a).cross(c - a).norm()
                    }
                    None => ex * face.normal.x + ey * face.normal.y + ez * face.normal.z,
                };
                if normal.dot(camera.pos - corner(face.at[0]).0) <= 0.0
                    || face.at.iter().any(|&at| corner(at).1.z <= NEAR)
                {
                    continue;
                }
                let new = look.shade(face.tint, normal);
                if let Some(old) = color.filter(|&old| old != new) {
                    car.pool.draw(path, hex(old));
                    path.clear();
                }
                color = Some(new);
                for (nth, &at) in face.at.iter().enumerate() {
                    let (x, y) = camera.place(corner(at).1);
                    if nth == 0 {
                        path.move_to(x, y);
                    } else {
                        path.line_to(x, y);
                    }
                }
                path.close();
            }
        }
        if let Some(color) = color {
            car.pool.draw(path, hex(color));
        }
        path.clear();
        car.pool.end();
        self.sorting.push((seen_at.z, Thing::Car(index)));

        // The flame trails from the tail.
        if let Some(flame) = &car.flame {
            let tail = place(v3(-60.0, 0.0, 17.0));
            let tip = place(v3(-152.0, 0.0, 17.0));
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
                    let scales = [long / 120.0, scale * 44.0 / 48.0];
                    flame.set_visible(true);
                    pin(flame, [tx, ty], angle, scales, [116.0, 24.0]);
                    let toward = (camera.pos - tail).dot(ex);
                    let depth = if toward < 0.0 {
                        depth - 30.0
                    } else {
                        depth + 30.0
                    };
                    self.sorting.push((depth, Thing::Flame(index)));
                }
                _ => {
                    flame.set_visible(false);
                }
            }
        }

        // The name over the roof.
        let top = pose.pos + v3(0.0, 0.0, 78.0);
        match camera.project(top) {
            Some((x, y, depth)) if depth < 2600.0 => {
                let scale = (camera.scale_at(depth) * 1.5).clamp(0.6, 1.5);
                // On show there is nobody in it.
                car.marker
                    .set_visible(!car.look.name.is_empty())
                    .set_position(x, y)
                    .set_scale(scale, scale);
                let y = y - 15.0 * scale;
                // Not under the board with the score, nor over a ball that is nearer.
                let port = self.port;
                let (middle, _) = center(&port);
                let half = car.tag.width / 2.0;
                let is_under = y < port.y + 92.0 && (x - middle).abs() < 226.0 + half;
                let is_behind = ball.is_some_and(|(bx, by, far)| {
                    let reach = BALL_R * camera.scale_at(far) + 6.0;

                    far < depth && (bx - x).abs() < reach + half && (by - y + 12.0).abs() < reach
                });
                let is_told = !car.look.is_player && !is_under && !is_behind;
                let fade = ((1700.0 - depth) / 300.0).clamp(0.0, 1.0);
                car.tag
                    .group
                    .set_visible(is_told && fade > 0.0)
                    .set_opacity(fade)
                    .set_position(x, y);
            }
            _ => {
                car.marker.set_visible(false);
                car.tag.group.set_visible(false);
            }
        }
    }

    fn draw_ball(&mut self, ball: &BallPose) {
        let camera = &self.camera;
        let seen = camera.project(ball.pos);
        for node in [&self.ball, &self.ball_gloss].into_iter().flatten() {
            node.set_visible(seen.is_some());
        }
        let Some((x, y, depth)) = seen else {
            return;
        };
        let scale = camera.scale_at(depth) * BALL_R / BALL_ART_R;
        if let Some(node) = &self.ball {
            // The pattern runs along the way it rolls, as that way looks from here.
            let ahead = camera
                .project(ball.pos + heading(ball.roll_way) * 12.0)
                .map_or(0.0, |(ax, ay, _)| (ay - y).atan2(ax - x));
            let last = (node.info.frames - 1.0).max(0.0);
            node.set_frame((ball.rolled / BALL_TURN).fract() * last);
            pin(node, [x, y], ahead, [scale; 2], [BALL_ART / 2.0; 2]);
            self.sorting.push((depth, Thing::Ball));
        }
        if let Some(gloss) = &self.ball_gloss {
            pin(gloss, [x, y], 0.0, [scale; 2], [BALL_ART / 2.0; 2]);
            self.sorting.push((depth - 0.5, Thing::Gloss));
        }
    }

    fn draw_shadows(&mut self, snapshot: &Snapshot) {
        let (camera, pen) = (&self.camera, &mut self.pen);
        for (pose, car) in snapshot.cars.iter().zip(&self.cars) {
            for light in [&car.aura, &car.burn, &car.soft] {
                light.set_visible(false);
            }
            if !pose.shown {
                continue;
            }
            let fwd = heading(pose.heading) * CAR_HALF_LEN;
            let side = v3(-fwd.y, fwd.x, 0.0) * (CAR_HALF_WID / CAR_HALF_LEN);
            let high = (pose.pos.z / 260.0).min(1.0);
            let at = pose.pos.flat() + SHADOW * pose.pos.z;
            // The higher it is, the wider and the weaker its shadow, and none of it is sharp.
            let wide = 1.45 + high * 0.8;
            lay(
                &car.soft,
                camera,
                at,
                fwd * wide,
                side * (wide + 0.45),
                1.0 - high * 0.6,
            );
            if high < 0.12 {
                let (fwd, side) = (fwd * 0.94, side * 0.9);
                let corners = [fwd + side, fwd - side, -fwd - side, -fwd + side];
                pen.add(camera, &corners.map(|corner| at + corner));
            }
            let under = pose.pos.flat();
            if self.shine > 0.0 {
                let strong = self.shine * (1.0 - high) * 0.8;
                lay(&car.aura, camera, under, fwd * 2.1, side * 3.2, strong);
            }
            if pose.boosting {
                let flicker = 0.8 + 0.2 * (self.clock * 47.0).sin();
                let behind = under - fwd * 1.75;
                lay(
                    &car.burn,
                    camera,
                    behind,
                    fwd * 1.35,
                    side * 3.0,
                    (1.0 - high) * flicker,
                );
            }
        }
        let ball = snapshot.ball.pos;
        let high = ball.z - BALL_R;
        let far = (high / 700.0).min(1.0);
        let under = ball.flat() + SHADOW * high;
        let reach = BALL_R * (1.5 + far * 0.9);
        let (u, v) = (v3(reach, 0.0, 0.0), v3(0.0, reach, 0.0));
        lay(&self.ball_soft, camera, under, u, v, 1.0 - far * 0.65);
        if high < 90.0 {
            pen.disc(camera, under, BALL_R * 0.62);
        }
        pen.give_to(&self.shadows);
        // A ring right under a ball in the air, to judge where it comes down.
        if high > 60.0 {
            let floor = v3(ball.x, ball.y, 0.0);
            let (inner, outer) = (BALL_R * 0.92, BALL_R * 1.18);
            for dash in 0..6 {
                let at = |step: usize, reach: f32| {
                    let turn = (dash as f32 + step as f32 / 8.0) / 6.0 * TAU;

                    floor + heading(turn) * reach
                };
                // Four stretches out of each eight.
                let points: [V3; 10] = std::array::from_fn(|nth| {
                    if nth < 5 {
                        at(nth, outer)
                    } else {
                        at(9 - nth, inner)
                    }
                });
                pen.add(camera, &points);
            }
        }
        pen.give_to(&self.marks);
    }

    fn draw_fx(&mut self, dt: f32, pads: &[Pad]) {
        let camera = &self.camera;
        for (index, fx) in self.fx.iter_mut().enumerate() {
            if fx.left <= 0.0 {
                continue;
            }
            fx.left -= dt;
            let seen = camera.project(fx.pos).filter(|_| fx.left > 0.0);
            fx.art.set_visible(seen.is_some());
            if let Some((x, y, depth)) = seen {
                let Info { width, height, .. } = fx.art.info;
                let scale = camera.scale_at(depth) * fx.size / width;
                pin(
                    &fx.art,
                    [x, y],
                    0.0,
                    [scale; 2],
                    [width / 2.0, height / 2.0],
                );
                self.sorting.push((depth - 20.0, Thing::Fx(index)));
            }
        }
        for (index, (pad, orb)) in pads.iter().zip(&self.orbs).enumerate() {
            let Some(orb) = orb else {
                continue;
            };
            let bob = (self.clock * 2.4 + pad.pos.x * 0.01).sin() * 6.0;
            let seen = camera
                .project(pad.pos + v3(0.0, 0.0, 46.0 + bob))
                .filter(|_| pad.empty <= 0.0);
            orb.set_visible(seen.is_some());
            if let Some((x, y, depth)) = seen {
                // One right before the camera would hide the match.
                orb.set_opacity(((depth - 130.0) / 220.0).clamp(0.0, 1.0));
                let scale = camera.scale_at(depth) * 84.0 / 120.0;
                pin(orb, [x, y], 0.0, [scale; 2], [60.0; 2]);
                self.sorting.push((depth, Thing::Orb(index)));
            }
        }
    }

    fn node(&self, thing: Thing) -> Option<&Node> {
        let art = match thing {
            Thing::Goal(index) => return Some(&self.goals[index].frame),
            Thing::Net(index) => return Some(&self.goals[index].net),
            Thing::Car(index) => return Some(&self.cars[index].pool.group),
            Thing::Flame(index) => &self.cars[index].flame,
            Thing::Ball => &self.ball,
            Thing::Gloss => &self.ball_gloss,
            Thing::Fx(index) => return Some(&self.fx[index].art),
            Thing::Orb(index) => &self.orbs[index],
        };

        art.as_ref().map(|art| &***art)
    }

    pub fn draw(&mut self, snapshot: &Snapshot, pads: &[Pad], dt: f32) {
        self.clock += dt;
        self.camera.aim();
        self.camera.is_outside = is_outside(self.camera.pos);
        self.sorting.clear();
        self.bowl.draw(
            &self.camera,
            &mut self.pen,
            self.port,
            pads,
            self.clock,
            self.cheer,
        );
        self.draw_shadows(snapshot);
        self.draw_goals();
        let ball = self.camera.project(snapshot.ball.pos);
        for (index, pose) in snapshot.cars.iter().enumerate().take(self.cars.len()) {
            self.draw_car(index, pose, ball);
        }
        self.draw_ball(&snapshot.ball);
        self.draw_fx(dt, pads);

        // Put what moves in order, far to near, when the order changed.
        self.sorting.sort_by(|a, b| b.0.total_cmp(&a.0));
        let order = self
            .sorting
            .iter()
            .map(|&(_, thing)| (thing, self.is_inside(thing)));
        if order.clone().ne(self.order.iter().copied()) {
            self.order = order.collect();
            for &(thing, is_inside) in &self.order {
                let on = if is_inside {
                    &self.bowl.inside
                } else {
                    &self.objects
                };
                if let Some(node) = self.node(thing) {
                    on.add(node);
                }
            }
        }
    }

    /// Whether it is in a goal, and so is drawn before the walls.
    fn is_inside(&self, thing: Thing) -> bool {
        match thing {
            Thing::Net(_) => self.camera.pos.x.abs() < HALF_LEN,
            Thing::Car(index) | Thing::Flame(index) => self.cars[index].is_inside,
            _ => false,
        }
    }

    /// Where a point of the arena is on the stage, and how far off.
    pub fn locate(&self, point: V3) -> Option<(f32, f32, f32)> {
        self.camera.project(point)
    }
}
