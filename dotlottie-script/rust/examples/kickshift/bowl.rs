//! The arena: all of it that never moves, as points in it and as the shapes they become.
//!
//! Filling costs by the length of the outlines, far more than by the area inside them, so what
//! lies edge to edge is joined into one outline: a row of the stands is a few long strips, not a
//! face for each stretch of wall.
//!
//! Seen from inside, the walls of a round-cornered box never cover each other, which is why they
//! can be drawn in any order, and why all that has one color can share one shape. A goal mouth is
//! a hole in them: what is in the goal is drawn before the walls, and is seen through it.

use std::f32::consts::{PI, TAU};

use dotlottie_script::*;

use super::{
    data::Arena,
    parts::{downwards, faded, filled, glow, hex, lit, mix, put, Art, WHITE},
    v3::{heading, v3, Camera, Disc, Pen, V3},
    world::{
        half_width_at, Pad, BIG_PADS, CORNER, GOAL_DEPTH, GOAL_HALF, GOAL_HEIGHT, HALF_LEN,
        HALF_WID, WALL_HEIGHT,
    },
};

/// Where the light comes from.
pub const LIGHT: V3 = v3(-0.36, -0.46, 0.81);

/// The skyline is drawn this wide for a full turn, with the horizon this far down it.
const SKY_WIDTH: f32 = 3600.0;
const SKY_HORIZON: f32 = 500.0;
/// How wide the lines on the floor are.
const LINE: f32 = 8.0;
/// And how wide they shine.
const HALO: f32 = 30.0;
/// What lies along the walls on the floor and is darker for it: how far it reaches from them.
const EDGES: [f32; 3] = [18.0, 48.0, 100.0];
/// How deep the floor is where it is cut open.
const DEPTH: f32 = 26.0;
/// How many shades the walls have, by how they face the light.
const SHADES: usize = 6;

type Quad = [V3; 4];

/// How many stretches a round corner is made of.
const CORNER_STEPS: usize = 9;

/// A point of the outline of the pitch.
#[derive(Clone, Copy, Debug)]
struct Post {
    at: V3,
    /// The way out of the arena.
    out: V3,
    /// Whether a goal mouth is between it and the next.
    is_mouth: bool,
}

/// The outline of the pitch without its goals, clockwise on the map from the far left corner.
fn outline() -> Vec<Post> {
    let (cx, cy) = (HALF_LEN - CORNER, HALF_WID - CORNER);
    let post = |at: V3, out: V3| Post {
        at,
        out,
        is_mouth: false,
    };
    // A long side goes one way at the top of the map and the other way at the bottom.
    let side = |way: f32| {
        (0..8).map(move |step| {
            let along = -cx + 2.0 * cx * step as f32 / 8.0;

            post(v3(along * way, -HALF_WID * way, 0.0), v3(0.0, -way, 0.0))
        })
    };
    let corner = |x: f32, y: f32, from: f32| {
        (0..CORNER_STEPS).map(move |step| {
            let out = heading(from + step as f32 / CORNER_STEPS as f32 * (PI / 2.0));

            post(v3(x, y, 0.0) + out * CORNER, out)
        })
    };
    // An end, with the goal mouth in two pieces in its middle.
    let end = |way: f32| {
        [-cy, -GOAL_HALF, 0.0, GOAL_HALF]
            .into_iter()
            .enumerate()
            .map(move |(nth, y)| Post {
                at: v3(HALF_LEN * way, y * way, 0.0),
                out: v3(way, 0.0, 0.0),
                is_mouth: nth == 1 || nth == 2,
            })
    };

    side(1.0)
        .chain(corner(cx, -cy, -PI / 2.0))
        .chain(end(1.0))
        .chain(corner(cx, cy, 0.0))
        .chain(side(-1.0))
        .chain(corner(-cx, cy, PI / 2.0))
        .chain(end(-1.0))
        .chain(corner(-cx, -cy, PI))
        .collect()
}

/// Whether that is not over the pitch.
pub fn is_outside(at: V3) -> bool {
    at.x.abs() > HALF_LEN || at.y.abs() > half_width_at(at.x)
}

/// A line on the floor.
fn thick(a: V3, b: V3, width: f32) -> Quad {
    let along = (b - a).norm();
    let across = v3(-along.y, along.x, 0.0) * (width * 0.5);

    [a - across, b - across, b + across, a + across]
}

/// A stretch of a circle on the floor, as one outline: out along the outside and back along the
/// inside.
fn arc(middle: V3, radius: f32, from: f32, to: f32, width: f32) -> Vec<V3> {
    const STEPS: usize = 18;

    let at = |step: usize, radius: f32| {
        middle + heading(from + (to - from) * step as f32 / STEPS as f32) * radius
    };
    let outside = (0..=STEPS).map(|step| at(step, radius + width * 0.5));
    let inside = (0..=STEPS).rev().map(|step| at(step, radius - width * 0.5));

    outside.chain(inside).collect()
}

/// A person in the stands, and when it jumps.
type Fan = (Quad, f32);

/// The points of the arena.
struct Plan {
    turf: Vec<V3>,
    stripes: Vec<Vec<V3>>,
    edges: [Vec<Vec<V3>>; EDGES.len()],
    lines: Vec<Vec<V3>>,
    /// The lines again and wider, for those that shine.
    halos: Vec<Vec<V3>>,
    /// The part of the floor that is each team's.
    tints: [Vec<V3>; 2],
    walls: Vec<Vec<V3>>,
    /// Stretches of wall by how dark they are.
    shades: [Vec<Vec<V3>>; SHADES],
    boards: [Vec<Quad>; 3],
    rails: Vec<Vec<V3>>,
    goal_backs: Vec<Quad>,
    stands: [Vec<Vec<V3>>; 4],
    crowd: [Vec<Fan>; 3],
}

/// The outline of the pitch, to put strips of wall and stand along.
struct Ring(Vec<Post>);

impl Ring {
    /// So far out of the arena and so high, at a point of the outline.
    fn at(&self, index: usize, (out, z): (f32, f32)) -> V3 {
        let post = self.0[index % self.0.len()];

        post.at + post.out * out + v3(0.0, 0.0, z)
    }

    /// A strip along the low edge of the stretches `from` to `to`, and back along the high one.
    fn strip(&self, from: usize, to: usize, low: (f32, f32), high: (f32, f32)) -> Vec<V3> {
        let there = (from..=to).map(|index| self.at(index, low));
        let back = (from..=to).rev().map(|index| self.at(index, high));

        there.chain(back).collect()
    }

    /// A strip all the way round, in a few pieces.
    fn band(&self, low: (f32, f32), high: (f32, f32)) -> Vec<Vec<V3>> {
        const PIECES: usize = 6;

        let count = self.0.len();
        let piece =
            |nth: usize| self.strip(nth * count / PIECES, (nth + 1) * count / PIECES, low, high);

        (0..PIECES).map(piece).collect()
    }

    /// The stretches that are alike, one after the other, as where each starts and ends.
    fn alike<K: PartialEq>(&self, look: impl Fn(usize) -> K) -> Vec<(usize, usize, K)> {
        let mut runs: Vec<(usize, usize, K)> = Vec::new();
        for index in 0..self.0.len() {
            let now = look(index);
            match runs.last_mut() {
                Some((_, to, last)) if *last == now => *to = index + 1,
                _ => runs.push((index, index + 1, now)),
            }
        }

        runs
    }
}

impl Plan {
    fn new() -> Self {
        let ring = Ring(outline());
        let count = ring.0.len();

        // The floor, goals and all.
        let mut turf = Vec::new();
        for post in &ring.0 {
            turf.push(post.at);
            let V3 { x, y, .. } = post.at;
            if post.is_mouth && y.abs() > 1.0 && y.signum() == -x.signum() {
                // The first post going round: step into the goal and out.
                let back = x + x.signum() * GOAL_DEPTH;
                turf.extend([v3(back, y, 0.0), v3(back, -y, 0.0), v3(x, -y, 0.0)]);
            }
        }
        // The lighter mown bands laid on it.
        let stripe = |nth: usize| {
            let xs = (0..=8).map(|step| -HALF_LEN + nth as f32 * 250.0 + step as f32 * 15.625);
            let far = xs.clone().map(|x| v3(x, -half_width_at(x), 0.0));
            let near = xs.rev().map(|x| v3(x, half_width_at(x), 0.0));

            far.chain(near).collect()
        };

        // The stands climb away from the top of the wall in four rows.
        const ROWS: [(f32, f32); 5] = [
            (0.0, WALL_HEIGHT),
            (110.0, 232.0),
            (220.0, 318.0),
            (315.0, 416.0),
            (410.0, 520.0),
        ];
        let stands = std::array::from_fn(|row| ring.band(ROWS[row], ROWS[row + 1]));
        let mut crowd: [Vec<Fan>; 3] = Default::default();
        let mut random = Random::new(0x51AD);
        for rows in ROWS.windows(2) {
            for index in 0..count {
                let quad = [
                    ring.at(index, rows[0]),
                    ring.at(index + 1, rows[0]),
                    ring.at(index + 1, rows[1]),
                    ring.at(index, rows[1]),
                ];
                let across = quad[1] - quad[0];
                let people = ((across.len() / 95.0) as usize).clamp(1, 3);
                for _ in 0..people {
                    let (u, v) = (random.between(0.08, 0.92), random.between(0.1, 0.75));
                    let low = quad[0].lerp(quad[1], u);
                    let high = quad[3].lerp(quad[2], u);
                    let foot = low.lerp(high, v);
                    let side = across.norm() * 8.0;
                    let rise = (high - low).norm() * 22.0;
                    let person = [
                        foot - side,
                        foot + side,
                        foot + side + rise,
                        foot - side + rise,
                    ];
                    crowd[(random.unit() * 3.0) as usize].push((person, random.between(0.0, TAU)));
                }
            }
        }
        let (walls, shades) = Self::walls(&ring);

        Self {
            turf,
            stripes: (0..8).map(stripe).collect(),
            edges: EDGES.map(|reach| ring.band((-reach, 0.0), (0.0, 0.0))),
            lines: Self::lines(&ring, LINE),
            halos: Self::lines(&ring, HALO),
            tints: [-1.0, 1.0].map(Self::area),
            walls,
            shades,
            boards: Self::boards(&ring),
            rails: ring.band((-1.5, WALL_HEIGHT - 13.0), (-1.5, WALL_HEIGHT)),
            goal_backs: Self::goal_backs(),
            stands,
            crowd,
        }
    }

    /// The lines on the floor, but for those that go all the way round.
    fn lines(ring: &Ring, width: f32) -> Vec<Vec<V3>> {
        let line = |x0: f32, y0: f32, x1: f32, y1: f32| {
            thick(v3(x0, y0, 0.0), v3(x1, y1, 0.0), width).to_vec()
        };
        let mut lines = vec![
            line(0.0, -HALF_WID, 0.0, -CIRCLE),
            line(0.0, -CIRCLE, 0.0, CIRCLE),
            line(0.0, CIRCLE, 0.0, HALF_WID),
        ];
        // And one along the walls.
        lines.extend(ring.band((-10.0 - width, 0.0), (-10.0, 0.0)));
        // The arc before each goal is of a circle that starts behind the line.
        let reach = (150.0f32 / 190.0).asin();
        let inset = (190.0f32 * 190.0 - 150.0 * 150.0).sqrt();
        for s in [-1.0f32, 1.0] {
            let ahead = if s < 0.0 { 0.0 } else { PI };
            let middle = v3(s * (700.0 + inset), 0.0, 0.0);
            lines.push(arc(middle, 190.0, ahead - reach, ahead + reach, width));
            for way in [-1.0f32, 1.0] {
                let turn = way * PI / 2.0;
                let middle = v3(s * 760.0, way * 260.0, 0.0);
                lines.push(arc(middle, 60.0, turn, turn + way * s * PI / 2.0, width));
                lines.push(line(s * HALF_LEN, way * 320.0, s * 760.0, way * 320.0));
            }
            lines.push(line(s * 700.0, -260.0, s * 700.0, 260.0));
            lines.push(line(s * HALF_LEN, -GOAL_HALF, s * HALF_LEN, GOAL_HALF));
        }

        // All the same way round, or they would leave holes where they cross.
        for line in &mut lines {
            let next = line.iter().cycle().skip(1);
            let area: f32 = line.iter().zip(next).map(|(a, b)| a.cross(*b).z).sum();
            if area < 0.0 {
                line.reverse();
            }
        }

        lines
    }

    /// The floor before and in the goal on that side.
    fn area(s: f32) -> Vec<V3> {
        let (front, back) = (s * HALF_LEN, s * (HALF_LEN + GOAL_DEPTH));
        let round = |way: f32| {
            (0..=8).map(move |step| {
                let turn = step as f32 / 8.0 * PI / 2.0;

                v3(
                    s * (760.0 - turn.cos() * 60.0),
                    way * (260.0 + turn.sin() * 60.0),
                    0.0,
                )
            })
        };
        let goal = [
            v3(front, 320.0, 0.0),
            v3(front, GOAL_HALF, 0.0),
            v3(back, GOAL_HALF, 0.0),
            v3(back, -GOAL_HALF, 0.0),
            v3(front, -GOAL_HALF, 0.0),
            v3(front, -320.0, 0.0),
        ];

        round(1.0).chain(goal).chain(round(-1.0).rev()).collect()
    }

    /// The walls, and what makes them darker the more they face away from the light.
    fn walls(ring: &Ring) -> (Vec<Vec<V3>>, [Vec<Vec<V3>>; SHADES]) {
        let foot = |is_mouth: bool| if is_mouth { GOAL_HEIGHT } else { 0.0 };
        let strip = |(from, to, is_mouth): (usize, usize, bool)| {
            ring.strip(from, to, (0.0, foot(is_mouth)), (0.0, WALL_HEIGHT))
        };
        let is_mouth = |index: usize| ring.0[index].is_mouth;
        let light = LIGHT.flat().norm();
        let level = |index: usize| {
            let next = ring.0[(index + 1) % ring.0.len()];
            let away = (ring.0[index].out + next.out).norm().dot(light);

            ((away + 1.0) * 0.5 * (SHADES as f32 - 0.01)) as usize
        };
        let walls = ring.alike(is_mouth).into_iter().map(strip).collect();
        let mut shades: [Vec<Vec<V3>>; SHADES] = Default::default();
        for (from, to, (level, is_mouth)) in ring.alike(|index| (level(index), is_mouth(index))) {
            shades[level].push(strip((from, to, is_mouth)));
        }

        (walls, shades)
    }

    fn boards(ring: &Ring) -> [Vec<Quad>; 3] {
        let mut boards: [Vec<Quad>; 3] = Default::default();
        let mut nth = 0;
        for index in 0..ring.0.len() {
            let (post, next) = (ring.0[index], ring.0[(index + 1) % ring.0.len()]);
            if (post.out - next.out).len() < 1e-3 && !post.is_mouth {
                let inward = post.out * -1.5;
                let (a, b) = (
                    post.at.lerp(next.at, 0.04) + inward,
                    post.at.lerp(next.at, 0.96) + inward,
                );
                let up = |z: f32| v3(0.0, 0.0, z);
                boards[nth % 3].push([a + up(26.0), b + up(26.0), b + up(116.0), a + up(116.0)]);
                nth += 1;
            }
        }

        boards
    }

    fn goal_backs() -> Vec<Quad> {
        let mut quads = Vec::new();
        for s in [-1.0f32, 1.0] {
            let (front, back) = (s * HALF_LEN, s * (HALF_LEN + GOAL_DEPTH));
            let wall = |(x0, y0): (f32, f32), (x1, y1): (f32, f32)| {
                [
                    v3(x0, y0, 0.0),
                    v3(x1, y1, 0.0),
                    v3(x1, y1, GOAL_HEIGHT),
                    v3(x0, y0, GOAL_HEIGHT),
                ]
            };
            quads.push(wall((back, -GOAL_HALF), (back, GOAL_HALF)));
            for y in [-GOAL_HALF, GOAL_HALF] {
                quads.push(wall((front, y), (back, y)));
            }
        }

        quads
    }
}

/// Lays a circle of radius 1 on the floor, with `u` and `v` from its middle to its edge.
pub fn lay(disc: &Shape, camera: &Camera, middle: V3, u: V3, v: V3, opacity: f32) {
    // One that is partly behind the camera is not drawn, and must not be missed at once.
    let nearest = camera.see(middle).z - u.len().max(v.len());
    let opacity = opacity * ((nearest - 24.0) / 80.0).clamp(0.0, 1.0);
    let seen = camera.disc(middle, u, v);
    let is_there = opacity > 0.0 && u != V3::ZERO && matches!(seen, Disc::Whole(_));
    disc.set_visible(is_there);
    if let (true, Disc::Whole(matrix)) = (is_there, seen) {
        disc.set_transform(matrix).set_opacity(opacity);
    }
}

/// Between two colors as the player takes them.
fn mix_of(from: Rgba, to: Rgba, t: f32) -> Rgba {
    hex(mix(from >> 8, to >> 8, t))
}

/// The circle in the middle.
const CIRCLE: f32 = 200.0;
/// The spots on the floor, on both sides.
const SPOTS: [(f32, f32); 3] = [(500.0, 0.0), (500.0, 400.0), (500.0, -400.0)];

/// The shapes the arena is drawn with, back to front.
pub struct Bowl {
    plan: Plan,
    arena: &'static Arena,
    sky: Shape,
    skyline: Vec<Art>,
    ground: Shape,
    stands: Vec<Shape>,
    crowd: Vec<Shape>,
    slab: Shape,
    turf: Shape,
    stripes: Shape,
    lamp: Shape,
    edges: Vec<Shape>,
    tints: [Shape; 2],
    halos: Shape,
    lines: Shape,
    /// The light over each of the big pads.
    glows: Vec<Shape>,
    sockets: Shape,
    pads_off: Shape,
    pads_on: Shape,
    lids: Shape,
    /// For what lies on the floor.
    pub floor: Group,
    goal_backs: Shape,
    /// For what is in the goals, which is seen only through their mouths.
    pub inside: Group,
    walls: Shape,
    shades: Vec<Shape>,
    boards: Vec<Shape>,
    rails: Shape,
}

impl Bowl {
    pub fn new(arena: &'static Arena, root: &Group) -> Self {
        let fill = |color: Rgba| filled(root, color);
        let each = |colors: &[u32]| Vec::from_iter(colors.iter().map(|&color| fill(hex(color))));
        let shade = |level: usize| {
            let dark = level as f32 / (SHADES - 1) as f32;

            fill(faded(arena.shade, dark * arena.contrast))
        };

        // In the order they are drawn in.
        Self {
            plan: Plan::new(),
            arena,
            sky: fill(WHITE),
            skyline: (0..2).filter_map(|_| Art::load(root, arena.sky)).collect(),
            ground: fill(hex(arena.ground)),
            stands: each(&arena.stands),
            crowd: each(&arena.crowd),
            slab: fill(hex(mix(arena.turf[1], arena.shade, 0.62))),
            turf: fill(WHITE),
            stripes: fill(faded(0xFFFFFF, arena.stripe)),
            lamp: glow(root, arena.lamp.0, arena.lamp.1),
            edges: EDGES
                .map(|_| fill(faded(arena.shade, 0.13)))
                .into_iter()
                .collect(),
            tints: [(); 2].map(|()| fill(WHITE)),
            halos: fill(faded(arena.line, 0.2 * arena.shine)),
            lines: fill(faded(arena.line, arena.line_alpha)),
            glows: (0..BIG_PADS).map(|_| glow(root, arena.pad, 0.6)).collect(),
            sockets: fill(faded(arena.shade, 0.5)),
            pads_off: fill(faded(0x000000, 0.25)),
            pads_on: fill(hex(arena.pad)),
            lids: fill(hex(lit(arena.pad, 1.35))),
            floor: put(root, Group::new()),
            goal_backs: fill(hex(arena.goal_back)),
            inside: put(root, Group::new()),
            walls: fill(hex(arena.wall)),
            shades: (0..SHADES).map(shade).collect(),
            boards: each(&arena.boards),
            rails: fill(hex(arena.rail)),
        }
    }

    /// Starts what moves by itself.
    pub fn run(&self) {
        self.skyline.iter().for_each(Art::run);
    }

    pub fn set_colors(&self, colors: [u32; 2]) {
        for (tint, color) in self.tints.iter().zip(colors) {
            tint.fill(faded(color, self.arena.tint));
        }
    }

    /// The skyline turns with the camera, twice over to close the circle.
    fn draw_sky(&self, camera: &Camera, port: Rect) {
        let horizon = camera.horizon();
        // Down to the horizon, and a band of ground under it for what little shows past the walls.
        let sky = (horizon + 2.0 - port.y).clamp(0.0, port.height);
        let [top, middle, low] = self.arena.sky_colors.map(hex);
        self.sky
            .clear()
            .rect(port.x, port.y, port.width, sky, 0.0)
            .fill_gradient(&downwards(
                horizon - camera.focal * 0.75,
                horizon,
                &[(0.0, top), (0.55, middle), (1.0, low)],
            ));
        let below = (horizon - 1.0).clamp(port.y, port.y + port.height);
        let most = if camera.is_outside { 1.0 } else { 0.3 };
        let band = (port.y + port.height - below).min(port.height * most);
        self.ground
            .clear()
            .rect(port.x, below, port.width, band, 0.0);

        let scale = TAU * camera.focal / SKY_WIDTH;
        let wide = SKY_WIDTH * scale;
        let mut left = camera.center.0 - camera.yaw.rem_euclid(TAU) / TAU * wide;
        if left + wide < port.x + port.width {
            left += wide;
        }
        for (nth, strip) in self.skyline.iter().enumerate() {
            strip
                .set_scale(scale, scale)
                .set_position(left - nth as f32 * wide, horizon - SKY_HORIZON * scale);
        }
    }

    /// `hop` is how high the crowd jumps.
    fn draw_stands(&self, camera: &Camera, pen: &mut Pen, clock: f32, hop: f32) {
        for (strips, shape) in self.plan.stands.iter().zip(&self.stands) {
            strips.iter().for_each(|strip| pen.ribbon(camera, strip));
            pen.give_to(shape);
        }
        for (people, shape) in self.plan.crowd.iter().zip(&self.crowd) {
            for (quad, phase) in people {
                if camera.behind(quad[0], 60.0) || camera.is_outside && !camera.faces(quad) {
                    continue;
                }
                let up = v3(0.0, 0.0, (clock * 11.0 + phase).sin().max(0.0) * hop);
                pen.add(camera, &quad.map(|corner| corner + up));
            }
            pen.give_to(shape);
        }
    }

    fn draw_floor(&self, camera: &Camera, pen: &mut Pen, pads: &[Pad]) {
        let plan = &self.plan;
        if camera.is_outside {
            // It is cut open here, and so is seen to be thick.
            let down = v3(0.0, 0.0, -DEPTH);
            let rim = plan.turf.iter().zip(plan.turf.iter().cycle().skip(1));
            for (&a, &b) in rim {
                pen.add(camera, &[a, b, b + down, a + down]);
            }
        }
        pen.give_to(&self.slab);
        // Far away there is more light and air over it.
        let [far, near] = self.arena.turf.map(hex);
        let horizon = camera.horizon();
        let floor = downwards(
            horizon,
            horizon + camera.focal * 0.8,
            &[(0.05, far), (0.32, mix_of(far, near, 0.55)), (1.0, near)],
        );
        pen.add(camera, &plan.turf);
        pen.give_to(&self.turf);
        self.turf.fill_gradient(&floor);
        plan.stripes.iter().for_each(|band| pen.add(camera, band));
        pen.give_to(&self.stripes);
        lay(
            &self.lamp,
            camera,
            V3::ZERO,
            v3(780.0, 0.0, 0.0),
            v3(0.0, 480.0, 0.0),
            1.0,
        );
        for (strips, shape) in plan.edges.iter().zip(&self.edges) {
            strips.iter().for_each(|strip| pen.ribbon(camera, strip));
            pen.give_to(shape);
        }
        for (area, shape) in plan.tints.iter().zip(&self.tints) {
            pen.add(camera, area);
            pen.give_to(shape);
        }

        if self.arena.shine > 0.5 {
            plan.halos.iter().for_each(|line| pen.add(camera, line));
            pen.ring(camera, V3::ZERO, CIRCLE - HALO * 0.5, CIRCLE + HALO * 0.5);
            pen.give_to(&self.halos);
        }
        plan.lines.iter().for_each(|line| pen.add(camera, line));
        pen.ring(camera, V3::ZERO, CIRCLE - LINE * 0.5, CIRCLE + LINE * 0.5);
        pen.disc(camera, V3::ZERO, 16.0);
        for (x, y) in SPOTS {
            pen.disc(camera, v3(x, y, 0.0), 9.0);
            pen.disc(camera, v3(-x, y, 0.0), 9.0);
        }
        pen.give_to(&self.lines);

        for pad in pads {
            pen.disc(camera, pad.pos, if pad.big { 52.0 } else { 23.0 });
        }
        pen.give_to(&self.sockets);
        for (shape, is_full) in [(&self.pads_off, false), (&self.pads_on, true)] {
            for pad in pads.iter().filter(|pad| pad.is_full() == is_full) {
                if pad.big {
                    pen.ring(camera, pad.pos, 37.0, 47.0);
                    pen.disc(camera, pad.pos, 29.0);
                } else {
                    pen.disc(camera, pad.pos, 18.0);
                }
            }
            pen.give_to(shape);
        }
        for pad in pads.iter().filter(|pad| pad.is_full()) {
            pen.disc(camera, pad.pos, if pad.big { 18.0 } else { 10.0 });
        }
        pen.give_to(&self.lids);
        let big = pads.iter().filter(|pad| pad.big);
        for (pad, light) in big.zip(&self.glows) {
            let reach = if pad.is_full() { 120.0 } else { 0.0 };
            lay(
                light,
                camera,
                pad.pos,
                v3(reach, 0.0, 0.0),
                v3(0.0, reach, 0.0),
                1.0,
            );
        }
    }

    fn draw_walls(&self, camera: &Camera, pen: &mut Pen) {
        let plan = &self.plan;
        plan.goal_backs
            .iter()
            .filter(|quad| {
                // From behind a goal it is seen into through its back.
                let middle = quad[0].lerp(quad[2], 0.5);
                let inward = v3(middle.x.signum() * (HALF_LEN + GOAL_DEPTH * 0.5), 0.0, 0.0);

                (inward - middle).flat().dot(camera.pos - middle) > 0.0
            })
            .for_each(|quad| pen.add(camera, quad));
        pen.give_to(&self.goal_backs);
        plan.walls
            .iter()
            .for_each(|strip| pen.ribbon(camera, strip));
        pen.give_to(&self.walls);
        for (strips, shape) in plan.shades.iter().zip(&self.shades) {
            strips.iter().for_each(|strip| pen.ribbon(camera, strip));
            pen.give_to(shape);
        }
        for (quads, shape) in plan.boards.iter().zip(&self.boards) {
            let quads = quads.iter();
            quads
                .filter(|quad| !camera.is_outside || camera.faces(quad))
                .for_each(|quad| pen.add(camera, quad));
            pen.give_to(shape);
        }
        plan.rails
            .iter()
            .for_each(|strip| pen.ribbon(camera, strip));
        pen.give_to(&self.rails);
    }

    /// Draws it all as the camera sees it. `cheer` is from 0 to 1.
    pub fn draw(
        &self,
        camera: &Camera,
        pen: &mut Pen,
        port: Rect,
        pads: &[Pad],
        clock: f32,
        cheer: f32,
    ) {
        self.draw_sky(camera, port);
        self.draw_stands(camera, pen, clock, cheer * 16.0);
        self.draw_floor(camera, pen, pads);
        self.draw_walls(camera, pen);
    }
}
