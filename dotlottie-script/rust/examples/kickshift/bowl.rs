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
    marks,
    parts::{downwards, faded, filled, glow, hex, lit, mix, put, Art, WHITE},
    v3::{heading, v3, Camera, Disc, Pen, V3},
    world::{
        half_width_at, Pad, BIG_PADS, CORNER, GOAL_DEPTH, GOAL_HALF, GOAL_HEIGHT, HALF_LEN,
        HALF_WID, WALL_HEIGHT,
    },
};

/// Where the light comes from.
pub const LIGHT: V3 = v3(-0.36, -0.46, 0.81);

/// The skyline is drawn this wide for a full turn, with the horizon this far down it. It ends
/// just under that, as the floor is in front of the rest.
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

/// The tiers of the stands: how far out and how high each starts, and how many steps it has.
const TIERS: [(f32, f32, usize); 2] = [(0.0, WALL_HEIGHT, 5), (210.0, 318.0, 4)];
/// How deep and how high a step is.
const STEP: (f32, f32) = (42.0, 28.0);
/// The wall behind the last step, from its foot to its top, and how far in the roof on it reaches.
const BACK: [(f32, f32); 3] = [(378.0, 430.0), (378.0, 462.0), (276.0, 484.0)];
/// There are stairs at one in so many points of the outline.
const STAIRS: usize = 5;

/// A person in the stands.
#[derive(Clone, Copy, Debug)]
struct Fan {
    foot: V3,
    /// Which stretch of the outline it is at.
    stretch: usize,
    size: f32,
    /// When it jumps.
    phase: f32,
}

/// What people look like, as how far to the right and up: sitting still, with their arms up,
/// and from afar. And their heads, near and far.
const SITTING: [(f32, f32); 6] = [
    (-7.0, 0.0),
    (-9.0, 14.0),
    (-5.0, 20.0),
    (5.0, 20.0),
    (9.0, 14.0),
    (7.0, 0.0),
];
const CHEERING: [(f32, f32); 8] = [
    (-6.5, 0.0),
    (-13.0, 33.0),
    (-9.0, 34.0),
    (-4.0, 20.0),
    (4.0, 20.0),
    (9.0, 34.0),
    (13.0, 33.0),
    (6.5, 0.0),
];
const SMALL: [(f32, f32); 4] = [(-7.5, 0.0), (-7.5, 19.0), (7.5, 19.0), (7.5, 0.0)];
const HEAD: [(f32, f32); 6] = [
    (-5.5, 24.0),
    (-5.5, 29.5),
    (-2.5, 32.5),
    (2.5, 32.5),
    (5.5, 29.5),
    (5.5, 24.0),
];
const SMALL_HEAD: [(f32, f32); 4] = [(-5.0, 22.0), (-5.0, 31.0), (5.0, 31.0), (5.0, 22.0)];

/// How light and how dark the heads are.
const HEADS: [u32; 2] = [0xF0C39B, 0x8A5A3C];

/// A flag in the stands.
#[derive(Clone, Copy, Debug)]
struct Flag {
    foot: V3,
    along: V3,
    /// Whose it is.
    team: usize,
    phase: f32,
}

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
    /// Where the walls meet the floor.
    feet: Vec<Vec<V3>>,
    frames: Vec<Quad>,
    boards: [Vec<Quad>; 3],
    sheens: Vec<Quad>,
    /// What is on the boards that are dark, and on those that are light.
    marks: [Vec<Vec<V3>>; 2],
    rails: Vec<Vec<V3>>,
    goal_backs: Vec<Quad>,
    /// All of the stands at each stretch of the outline.
    blocks: Vec<Quad>,
    steps: Vec<Vec<V3>>,
    seats: Vec<Vec<V3>>,
    stairs: Vec<Quad>,
    stand_shades: [Vec<Vec<V3>>; SHADES],
    roof: Vec<Vec<V3>>,
    lamps: Vec<(V3, usize)>,
    /// What hangs between the tiers, on the side of each team.
    banners: [Vec<Vec<V3>>; 2],
    /// Those for each team, and those for neither.
    crowd: [Vec<Fan>; 4],
    heads: [Vec<Fan>; HEADS.len()],
    flags: Vec<Flag>,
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

    /// How much a stretch faces away from the light, as one of the shades.
    fn level(&self, index: usize) -> usize {
        let next = self.0[(index + 1) % self.0.len()];
        let away = (self.0[index].out + next.out)
            .norm()
            .dot(LIGHT.flat().norm());

        ((away + 1.0) * 0.5 * (SHADES as f32 - 0.01)) as usize
    }

    /// Four corners at a stretch, low and high.
    fn quad(&self, index: usize, low: (f32, f32), high: (f32, f32)) -> Quad {
        [
            self.at(index, low),
            self.at(index + 1, low),
            self.at(index + 1, high),
            self.at(index, high),
        ]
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
    fn new(arena: &Arena) -> Self {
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

        let ends = TIERS.map(|(out, z, rows)| {
            let rows = rows as f32;

            ((out, z), (out + STEP.0 * rows, z + STEP.1 * rows))
        });
        let [lower, upper] = ends;
        let slopes = [lower, upper, (BACK[0], BACK[1])];
        let mut stand_shades: [Vec<Vec<V3>>; SHADES] = Default::default();
        for (from, to, level) in ring.alike(|index| ring.level(index)) {
            let strips = slopes.map(|(low, high)| ring.strip(from, to, low, high));
            stand_shades[level].extend(strips);
        }
        // The backs of the seats, along each step.
        let seats = steps().flat_map(|(out, z)| ring.band((out + 32.0, z), (out + 35.0, z + 13.0)));
        let stairs = (0..count).step_by(STAIRS).flat_map(|index| {
            let along = v3(-ring.0[index].out.y, ring.0[index].out.x, 0.0) * 13.0;
            let at = |place| ring.at(index, place);

            ends.map(|(low, high)| {
                [
                    at(low) - along,
                    at(low) + along,
                    at(high) + along,
                    at(high) - along,
                ]
            })
        });
        let side = |index: usize| {
            let middle = ring.at(index, (0.0, 0.0)) + ring.at(index + 1, (0.0, 0.0));

            usize::from(middle.x > 0.0)
        };
        let mut banners: [Vec<Vec<V3>>; 2] = Default::default();
        for (from, to, side) in ring.alike(side) {
            let (low, high) = ((lower.1).1 + 5.0, (upper.0).1 - 4.0);
            let out = (lower.1).0 - 1.0;
            banners[side].push(ring.strip(from, to, (out, low), (out, high)));
        }
        let lamps = (0..count).step_by(3).map(|index| {
            let (out, z) = BACK[2];

            (ring.at(index, (out + 8.0, z - 5.0)), index)
        });
        let (walls, shades) = Self::walls(&ring);
        let (crowd, heads, flags) = Self::people(&ring);
        let (frames, boards, sheens, marks) = Self::boards(&ring, arena);
        let is_mouth = |index: usize| ring.0[index].is_mouth;

        Self {
            turf,
            stripes: (0..8).map(stripe).collect(),
            edges: EDGES.map(|reach| ring.band((-reach, 0.0), (0.0, 0.0))),
            lines: Self::lines(&ring, LINE),
            halos: Self::lines(&ring, HALO),
            tints: [-1.0, 1.0].map(Self::area),
            walls,
            shades,
            feet: ring
                .alike(is_mouth)
                .into_iter()
                .filter(|&(.., is_mouth)| !is_mouth)
                .map(|(from, to, _)| ring.strip(from, to, (-1.0, 0.0), (-1.0, 11.0)))
                .collect(),
            frames,
            boards,
            sheens,
            marks,
            rails: ring.band((-1.5, WALL_HEIGHT - 13.0), (-1.5, WALL_HEIGHT)),
            goal_backs: Self::goal_backs(),
            blocks: (0..count)
                .map(|index| ring.quad(index, lower.0, BACK[0]))
                .collect(),
            // Steps, what is between the tiers, and the wall at the back, one over the other.
            steps: [lower, (lower.1, upper.0), upper, (BACK[0], BACK[1])]
                .into_iter()
                .flat_map(|(low, high)| ring.band(low, high))
                .collect(),
            seats: seats.collect(),
            stairs: stairs.collect(),
            stand_shades,
            roof: ring.band(BACK[1], BACK[2]),
            lamps: lamps.collect(),
            banners,
            crowd,
            heads,
            flags,
        }
    }

    /// Who is in the stands, by what they wear and again by their heads, and their flags.
    fn people(ring: &Ring) -> ([Vec<Fan>; 4], [Vec<Fan>; HEADS.len()], Vec<Flag>) {
        const APART: f32 = 24.0;

        let mut random = Random::new(0x51AD);
        let mut crowd: [Vec<Fan>; 4] = Default::default();
        let mut heads: [Vec<Fan>; HEADS.len()] = Default::default();
        let mut flags = Vec::new();
        for (nth, (out, z)) in steps().enumerate() {
            for stretch in 0..ring.0.len() {
                let step = (out + 20.0, z);
                let (from, to) = (ring.at(stretch, step), ring.at(stretch + 1, step));
                let long = (to - from).len();
                // Nobody sits on the stairs.
                let stairs = |index: usize| {
                    if index.is_multiple_of(STAIRS) {
                        22.0
                    } else {
                        0.0
                    }
                };
                let start = stairs(stretch);
                let end = long - stairs((stretch + 1) % ring.0.len());
                let seats = ((end - start) / APART).max(0.0) as usize;
                for seat in 0..seats {
                    if random.unit() < 0.16 {
                        continue;
                    }
                    let along = start + (seat as f32 + random.between(0.3, 0.7)) * APART;
                    let foot = from.lerp(to, along / long);
                    let fan = Fan {
                        foot,
                        stretch,
                        size: random.between(0.88, 1.08),
                        phase: random.between(0.0, TAU),
                    };
                    // Each team has more people at its own end.
                    let is_away = random.unit() < 0.5 + foot.x / HALF_LEN * 0.6;
                    let wears = match random.unit() {
                        cut if cut < 0.62 => usize::from(is_away),
                        cut if cut < 0.88 => 2,
                        _ => 3,
                    };
                    crowd[wears].push(fan);
                    heads[usize::from(random.unit() < 0.4)].push(fan);
                }
                if nth % 3 == 1 && random.unit() < 0.16 {
                    flags.push(Flag {
                        foot: from.lerp(to, 0.5),
                        along: (to - from).norm(),
                        team: usize::from(from.x > 0.0),
                        phase: random.between(0.0, TAU),
                    });
                }
            }
        }

        (crowd, heads, flags)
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
        let walls = ring.alike(is_mouth).into_iter().map(strip).collect();
        let mut shades: [Vec<Vec<V3>>; SHADES] = Default::default();
        for (from, to, (level, is_mouth)) in
            ring.alike(|index| (ring.level(index), is_mouth(index)))
        {
            shades[level].push(strip((from, to, is_mouth)));
        }

        (walls, shades)
    }

    /// The boards along the walls: their frames, they by color, what shines on them and what is
    /// on them.
    #[allow(clippy::type_complexity)]
    fn boards(
        ring: &Ring,
        arena: &Arena,
    ) -> (Vec<Quad>, [Vec<Quad>; 3], Vec<Quad>, [Vec<Vec<V3>>; 2]) {
        let (mut frames, mut sheens) = (Vec::new(), Vec::new());
        let mut boards: [Vec<Quad>; 3] = Default::default();
        let mut all: [Vec<Vec<V3>>; 2] = Default::default();
        let mut nth = 0;
        for index in 0..ring.0.len() {
            let (post, next) = (ring.0[index], ring.0[(index + 1) % ring.0.len()]);
            if (post.out - next.out).len() > 1e-3 || post.is_mouth {
                continue;
            }
            let along = (next.at - post.at).norm();
            // So far from the ends and from the floor, and so far before the wall.
            let quad = |aside: f32, low: f32, high: f32, before: f32| {
                let at = |post: Post, aside: f32, z: f32| {
                    post.at + along * aside - post.out * before + v3(0.0, 0.0, z)
                };

                [
                    at(post, aside, low),
                    at(next, -aside, low),
                    at(next, -aside, high),
                    at(post, aside, high),
                ]
            };
            frames.push(quad(5.0, 22.0, 122.0, 1.5));
            let board = quad(10.0, 27.0, 117.0, 2.5);
            boards[nth % 3].push(board);
            let across = |from: f32, to: f32| {
                let (low, high) = ((board[0], board[1]), (board[3], board[2]));

                [
                    low.0.lerp(low.1, from),
                    low.0.lerp(low.1, to),
                    high.0.lerp(high.1, to + 0.12),
                    high.0.lerp(high.1, from + 0.12),
                ]
            };
            sheens.extend([across(0.1, 0.3), across(0.36, 0.42)]);
            let marks = match nth % 4 {
                0 => marks::word("KICKSHIFT", &board),
                2 => marks::word("DRIFT", &board),
                _ => marks::arrows(3, &board),
            };
            let color = arena.boards[nth % 3];
            let [red, green, blue] = [16, 8, 0].map(|shift| (color >> shift & 255) as f32);
            let is_light = red * 0.3 + green * 0.59 + blue * 0.11 > 150.0;
            all[usize::from(is_light)].extend(marks);
            nth += 1;
        }

        (frames, boards, sheens, all)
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

/// Where each step of the stands starts, from the first to the last.
fn steps() -> impl Iterator<Item = (f32, f32)> {
    TIERS.into_iter().flat_map(|(out, z, rows)| {
        (0..rows).map(move |row| (out + STEP.0 * row as f32, z + STEP.1 * row as f32))
    })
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

/// What someone in the stands wears. The light is on the pitch, and so are the eyes.
fn dim(arena: &Arena, color: u32) -> u32 {
    mix(color, arena.stands[0], arena.contrast * 0.8)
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
    roof: Shape,
    steps: Shape,
    seats: Shape,
    stairs: Shape,
    banners: [Shape; 2],
    stand_shades: Vec<Shape>,
    crowd: [Shape; 4],
    heads: [Shape; HEADS.len()],
    poles: Shape,
    flags: [Shape; 2],
    /// The lamps under the roof, from their widest glow to what is brightest.
    lamps: [Shape; 3],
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
    feet: Shape,
    frames: Shape,
    boards: Vec<Shape>,
    sheens: Shape,
    marks: [Shape; 2],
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
            plan: Plan::new(arena),
            arena,
            sky: fill(WHITE),
            skyline: (0..2).filter_map(|_| Art::load(root, arena.sky)).collect(),
            ground: fill(hex(arena.ground)),
            roof: fill(WHITE),
            steps: fill(WHITE),
            seats: fill(WHITE),
            stairs: fill(faded(arena.stands[2], 0.7)),
            banners: [(); 2].map(|()| fill(WHITE)),
            stand_shades: (0..SHADES).map(shade).collect(),
            crowd: [0, 0, arena.crowd[0], arena.crowd[1]].map(|color| fill(hex(dim(arena, color)))),
            heads: HEADS.map(|color| fill(hex(dim(arena, color)))),
            poles: fill(hex(arena.stands[2])),
            flags: [(); 2].map(|()| fill(WHITE)),
            lamps: [0.1, 0.22, 1.0]
                .map(|alpha| fill(faded(0xFFF8E0, alpha * (0.3 + 0.7 * arena.flood)))),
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
            feet: fill(faded(arena.shade, 0.45)),
            frames: fill(hex(mix(arena.shade, 0x0B0F18, 0.65))),
            boards: each(&arena.boards),
            sheens: fill(faded(0xFFFFFF, 0.16)),
            marks: [0xFFFFFF, 0x141A28].map(|color| fill(faded(color, 0.92))),
            rails: fill(hex(arena.rail)),
        }
    }

    pub fn set_colors(&self, colors: [u32; 2]) {
        for (tint, color) in self.tints.iter().zip(colors) {
            tint.fill(faded(color, self.arena.tint));
        }
        for (nth, color) in colors.into_iter().enumerate() {
            self.banners[nth].fill(hex(color));
            self.flags[nth].fill(hex(color));
            self.crowd[nth].fill(hex(dim(self.arena, color)));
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
            let x = left - nth as f32 * wide;
            strip
                .set_visible(x < port.x + port.width && x + wide > port.x)
                .set_scale(scale, scale)
                .set_position(x, horizon - SKY_HORIZON * scale);
        }
    }

    /// `cheer` is how glad the crowd is.
    fn draw_stands(&self, camera: &Camera, pen: &mut Pen, clock: f32, cheer: f32) {
        let plan = &self.plan;
        // What is far away is low on the stage, and has more air before it.
        let horizon = camera.horizon();
        let air = |color: u32| {
            let far = mix(color, self.arena.sky_colors[2], 0.3);
            let stops = [(0.0, hex(color)), (1.0, hex(far))];

            downwards(horizon - camera.focal * 0.5, horizon, &stops)
        };
        let [step, seat, _, roof] = self.arena.stands;
        for (strips, shape, color) in [
            (&plan.roof, &self.roof, roof),
            (&plan.steps, &self.steps, step),
            (&plan.seats, &self.seats, seat),
        ] {
            strips.iter().for_each(|strip| pen.ribbon(camera, strip));
            pen.give_to(shape);
            shape.fill_gradient(&air(color));
        }
        let is_seen = |quad: &&Quad| !camera.is_outside || camera.faces(quad);
        let stairs = plan.stairs.iter().filter(is_seen);
        stairs.for_each(|quad| pen.add(camera, quad));
        pen.give_to(&self.stairs);
        let banners = plan.banners.iter().zip(&self.banners);
        let shades = plan.stand_shades.iter().zip(&self.stand_shades);
        for (strips, shape) in banners.chain(shades) {
            strips.iter().for_each(|strip| pen.ribbon(camera, strip));
            pen.give_to(shape);
        }

        let is_seen = |quad: &Quad| {
            let middle = quad[0].lerp(quad[2], 0.5);
            let reach = (quad[2] - quad[0]).len() * 0.5;

            camera.shows(camera.see(middle), reach) && is_seen(&quad)
        };
        let seen: Vec<bool> = plan.blocks.iter().map(is_seen).collect();
        self.draw_crowd(camera, pen, &seen, clock, cheer);

        for flag in plan.flags.iter() {
            let top = flag.foot + v3(0.0, 0.0, 92.0);
            let side = flag.along * 1.3;
            pen.ribbon(
                camera,
                &[flag.foot - side, flag.foot + side, top + side, top - side],
            );
        }
        pen.give_to(&self.poles);
        for (team, shape) in self.flags.iter().enumerate() {
            for flag in plan.flags.iter().filter(|flag| flag.team == team) {
                let at = |step: usize, z: f32| {
                    let far = step as f32 / 5.0;
                    let wave = (clock * 6.0 + flag.phase - far * 4.5).sin() * far * 7.0;

                    flag.foot + flag.along * (far * 66.0) + v3(0.0, 0.0, z + wave)
                };
                let low = (0..=5).map(|step| at(step, 52.0));
                let high = (0..=5).rev().map(|step| at(step, 92.0));
                pen.ribbon(camera, &low.chain(high).collect::<Vec<_>>());
            }
            pen.give_to(shape);
        }

        for (shape, radius) in self.lamps.iter().zip([44.0, 24.0, 9.0]) {
            for &(at, _) in plan.lamps.iter().filter(|(_, stretch)| seen[*stretch]) {
                pen.ball(camera, at, radius);
            }
            pen.give_to(shape);
        }
    }

    /// Those in the blocks that are seen: all that they wear first, and then their heads, which
    /// are before what those behind them wear.
    fn draw_crowd(&self, camera: &Camera, pen: &mut Pen, seen: &[bool], clock: f32, cheer: f32) {
        let mut add = |fans: &[Fan], shape: &Shape, is_head: bool| {
            for fan in fans.iter().filter(|fan| seen[fan.stretch]) {
                let up = (clock * 11.0 + fan.phase).sin().max(0.0);
                let at = camera.see(fan.foot + v3(0.0, 0.0, up * cheer * 16.0));
                if at.z < 80.0 || !camera.shows(at, 16.0) {
                    continue;
                }
                let is_far = camera.scale_at(at.z) < 0.62;
                let outline: &[(f32, f32)] = match (is_head, is_far) {
                    (true, true) => &SMALL_HEAD,
                    (true, false) => &HEAD,
                    _ if up * cheer > 0.25 => &CHEERING,
                    (false, true) => &SMALL,
                    (false, false) => &SITTING,
                };
                pen.figure(camera, at, fan.size, outline);
            }
            pen.give_to(shape);
        };
        for (fans, shape) in self.plan.crowd.iter().zip(&self.crowd) {
            add(fans, shape, false);
        }
        for (fans, shape) in self.plan.heads.iter().zip(&self.heads) {
            add(fans, shape, true);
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
        plan.feet.iter().for_each(|strip| pen.ribbon(camera, strip));
        pen.give_to(&self.feet);
        let boards = plan.boards.iter().zip(&self.boards);
        for (quads, shape) in [(&plan.frames, &self.frames)]
            .into_iter()
            .chain(boards)
            .chain([(&plan.sheens, &self.sheens)])
        {
            quads
                .iter()
                .filter(|quad| !camera.is_outside || camera.faces(quad))
                .for_each(|quad| pen.add(camera, quad));
            pen.give_to(shape);
        }
        for (marks, shape) in plan.marks.iter().zip(&self.marks) {
            marks
                .iter()
                .filter(|mark| {
                    let out = (mark[1] - mark[0]).cross(mark[2] - mark[0]);

                    !camera.is_outside || out.dot(camera.pos - mark[0]) < 0.0
                })
                .for_each(|mark| pen.add(camera, mark));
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
        self.draw_stands(camera, pen, clock, cheer);
        self.draw_floor(camera, pen, pads);
        self.draw_walls(camera, pen);
    }
}
