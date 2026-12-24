//! What falls, breaks and swings: Rapier, with y down and in metres.

use rapier2d::prelude::*;

use crate::{
    figure::{At, BONES, POINTS},
    geo::{p, P},
};

/// Seconds in a step.
pub const STEP: f32 = 1.0 / 60.0;
const PULL: f32 = 12.0;

/// How often a step is solved: for ropes that hold, and for somebody who falls limp and not stiff.
/// It is of all there is, and not of the bodies that need it: this Rapier forgets what a body asks
/// for (`additional_solver_iterations`) if another is awake when it is put there.
const TAUT: usize = 10;
const LIMP: usize = 8;

const STILL: Group = Group::GROUP_1;
const LOOSE: Group = Group::GROUP_2;
const RUNNER: Group = Group::GROUP_3;
const DOLL: Group = Group::GROUP_4;
const PLANK: Group = Group::GROUP_5;
const SHARD: Group = Group::GROUP_6;

fn groups(of: Group, with: Group) -> InteractionGroups {
    InteractionGroups::new(of, with, InteractionTestMode::And)
}

fn v(at: P) -> Vector {
    Vector::new(at.x, at.y)
}

/// Where something is and how it is turned.
#[derive(Clone, Copy, Debug, Default)]
pub struct Spot {
    pub at: P,
    pub turn: f32,
}

impl Spot {
    fn of(body: &RigidBody) -> Self {
        let at = body.translation();

        Self { at: p(at.x, at.y), turn: body.rotation().angle() }
    }

    pub fn lerp(self, to: Self, t: f32) -> Self {
        Self { at: self.at.lerp(to.at, t), turn: self.turn + crate::geo::angle_between(self.turn, to.turn) * t }
    }

    pub fn put(self, point: P) -> P {
        self.at + point.turned(self.turn)
    }

    fn take(self, point: P) -> P {
        (point - self.at).turned(-self.turn)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Look {
    /// Which of the pictures of crates.
    Crate(u8),
    Plank,
    Shard,
}

pub struct Loose {
    body: RigidBodyHandle,
    pub look: Look,
    /// Its corners, about its middle.
    pub outline: Vec<P>,
    pub before: Spot,
    pub now: Spot,
    pub age: f32,
    /// How fast it was, to hear what it hits.
    pub speed: f32,
    pub hit: f32,
}

/// The parts of the body, from one place to another: how thick it is, what it hangs on, how it
/// is when standing, how far it turns against that, and what it strives for as it falls.
struct Part {
    from: At,
    to: At,
    thick: f32,
    on: Option<usize>,
    rest: f32,
    limits: [f32; 2],
    brace: f32,
    dense: f32,
}

const UP: f32 = -std::f32::consts::FRAC_PI_2;
const DOWN: f32 = std::f32::consts::FRAC_PI_2;

const fn part(from: At, to: At, thick: f32, on: Option<usize>, rest: f32, limits: [f32; 2], brace: f32, dense: f32) -> Part {
    Part { from, to, thick, on, rest, limits, brace, dense }
}

const PARTS: [Part; 13] = [
    part(At::Hips, At::Chest, 0.12, None, UP, [0.0, 0.0], 0.0, 1.6),
    part(At::Chest, At::Neck, 0.13, Some(0), UP, [-0.35, 0.7], 0.45, 1.4),
    part(At::Neck, At::Crown, 0.095, Some(1), UP, [-0.5, 0.8], 0.45, 1.0),
    part(At::LeftHip, At::LeftKnee, 0.075, Some(0), DOWN, [-2.3, 0.5], -1.1, 1.2),
    part(At::LeftKnee, At::LeftAnkle, 0.055, Some(3), DOWN, [0.02, 2.5], 1.4, 1.1),
    part(At::LeftAnkle, At::LeftBall, 0.04, Some(4), 0.0, [-0.5, 0.8], 0.2, 1.0),
    part(At::RightHip, At::RightKnee, 0.075, Some(0), DOWN, [-2.3, 0.5], -0.7, 1.2),
    part(At::RightKnee, At::RightAnkle, 0.055, Some(6), DOWN, [0.02, 2.5], 1.1, 1.1),
    part(At::RightAnkle, At::RightBall, 0.04, Some(7), 0.0, [-0.5, 0.8], 0.2, 1.0),
    part(At::LeftShoulder, At::LeftElbow, 0.05, Some(1), DOWN, [-3.0, 1.1], -1.9, 1.0),
    part(At::LeftElbow, At::LeftWrist, 0.042, Some(9), DOWN, [-2.5, 0.02], -1.3, 1.0),
    part(At::RightShoulder, At::RightElbow, 0.05, Some(1), DOWN, [-3.0, 1.1], -1.5, 1.0),
    part(At::RightElbow, At::RightWrist, 0.042, Some(11), DOWN, [-2.5, 0.02], -1.1, 1.0),
];

/// Which part each point of the figure moves with.
const ON: [usize; POINTS] = [0, 0, 1, 2, 2, 0, 3, 4, 5, 5, 0, 6, 7, 8, 8, 1, 9, 10, 10, 1, 11, 12, 12];

struct Doll {
    bodies: Vec<RigidBodyHandle>,
    points: [P; POINTS],
    /// How long each bone was seen to be as it fell.
    lengths: [f32; POINTS - 1],
}

pub struct Bridge {
    planks: Vec<usize>,
    pub ends: [P; 2],
    anchors: [RigidBodyHandle; 2],
}

pub struct Physics {
    world: PhysicsWorld,
    pub loose: Vec<Option<Loose>>,
    runner: Vec<(RigidBodyHandle, ColliderHandle)>,
    is_runner_there: bool,
    doll: Option<Doll>,
}

fn spot(part: &Part, points: &[P; POINTS]) -> (Spot, f32) {
    let [from, to] = [part.from, part.to].map(|at| points[at as usize]);
    let way = to - from;

    (Spot { at: (from + to) * 0.5, turn: way.angle() - part.rest }, way.length())
}

impl Physics {
    pub fn new() -> Self {
        let mut world = PhysicsWorld::default();
        world.gravity = Vector::new(0.0, PULL);
        world.integration_parameters.dt = STEP;
        world.integration_parameters.num_solver_iterations = TAUT;

        Self { world, loose: Vec::new(), runner: Vec::new(), is_runner_there: false, doll: None }
    }

    pub fn wall(&mut self, left: f32, top: f32, width: f32, height: f32) -> ColliderHandle {
        let middle = Vector::new(left + width * 0.5, top + height * 0.5);
        let wall = ColliderBuilder::cuboid(width * 0.5, height * 0.5)
            .translation(middle)
            .friction(0.8)
            .collision_groups(groups(STILL, Group::ALL));

        self.world.insert_collider(wall, None)
    }

    pub fn take_wall(&mut self, wall: ColliderHandle) {
        self.world.remove_collider(wall);
    }

    fn keep(&mut self, body: RigidBodyHandle, look: Look, outline: Vec<P>) -> usize {
        let now = Spot::of(&self.world.bodies[body]);
        let loose = Loose { body, look, outline, before: now, now, age: 0.0, speed: 0.0, hit: 0.0 };
        if let Some(free) = self.loose.iter().position(Option::is_none) {
            self.loose[free] = Some(loose);
            return free;
        }
        self.loose.push(Some(loose));

        self.loose.len() - 1
    }

    pub fn put_crate(&mut self, at: P, size: f32, kind: u8) -> usize {
        let half = size * 0.5;
        let body = RigidBodyBuilder::dynamic().translation(v(at)).can_sleep(true).sleeping(true);
        let shape = ColliderBuilder::round_cuboid(half - 0.02, half - 0.02, 0.02)
            .density(0.35)
            .friction(0.7)
            .restitution(0.15)
            .collision_groups(groups(LOOSE, Group::ALL ^ PLANK));
        let (body, _) = self.world.insert(body, shape);
        let corners = [p(-half, -half), p(half, -half), p(half, half), p(-half, half)];

        self.keep(body, Look::Crate(kind), corners.to_vec())
    }

    /// A piece of glass that flies.
    pub fn put_shard(&mut self, at: P, outline: Vec<P>, speed: P, spin: f32) {
        let corners: Vec<_> = outline.iter().map(|&corner| v(corner)).collect();
        let Some(shape) = ColliderBuilder::convex_hull(&corners) else { return };
        let body = RigidBodyBuilder::dynamic().translation(v(at)).linvel(v(speed)).angvel(spin).linear_damping(0.12);
        let shape = shape.density(0.5).friction(0.4).restitution(0.3).collision_groups(groups(SHARD, STILL | LOOSE));
        let (body, _) = self.world.insert(body, shape);
        self.keep(body, Look::Shard, outline);
    }

    /// Planks on ropes, from one edge to another.
    pub fn put_bridge(&mut self, from: P, to: P) -> Bridge {
        const LONG: f32 = 0.56;
        const THICK: f32 = 0.05;

        let way = to - from;
        // A little longer than the way is, so that it hangs.
        let count = (way.length() * 1.012 / LONG).ceil() as usize;
        let every = way.length() * 1.012 / count as f32;
        let anchors = [from, to].map(|at| self.world.insert_body(RigidBodyBuilder::fixed().translation(v(at))));
        let mut planks = Vec::new();
        let mut last = (anchors[0], Vector::ZERO);
        for nth in 0..count {
            let t = (nth as f32 + 0.5) / count as f32;
            let at = from + way * t + p(0.0, 0.5 * 4.0 * t * (1.0 - t) * 0.8);
            let body = RigidBodyBuilder::dynamic()
                .translation(v(at))
                .linear_damping(0.9)
                .angular_damping(2.5);
            let shape = ColliderBuilder::cuboid(LONG * 0.5 - 0.04, THICK * 0.5)
                .density(5.0)
                .friction(0.9)
                .collision_groups(groups(PLANK, LOOSE | DOLL));
            let (body, _) = self.world.insert(body, shape);
            self.tie(last, (body, Vector::new(-every * 0.5, 0.0)));
            last = (body, Vector::new(every * 0.5, 0.0));
            let half = LONG * 0.5 - 0.03;
            let outline = vec![p(-half, -THICK * 0.5), p(half, -THICK * 0.5), p(half, THICK * 0.5), p(-half, THICK * 0.5)];
            planks.push(self.keep(body, Look::Plank, outline));
        }
        self.tie(last, (anchors[1], Vector::ZERO));

        Bridge { planks, ends: [from, to], anchors }
    }

    fn tie(&mut self, (one, at): (RigidBodyHandle, Vector), (other, to): (RigidBodyHandle, Vector)) {
        let joint = RevoluteJointBuilder::new().local_anchor1(at).local_anchor2(to).contacts_enabled(false);
        self.world.insert_impulse_joint(one, other, joint);
    }

    pub fn take_bridge(&mut self, bridge: &Bridge) {
        for &plank in &bridge.planks {
            self.take(plank);
        }
        for anchor in bridge.anchors {
            self.world.remove_body(anchor);
        }
    }

    pub fn take(&mut self, nth: usize) {
        if let Some(loose) = self.loose[nth].take() {
            self.world.remove_body(loose.body);
        }
    }

    /// How high a bridge is there.
    pub fn plank_at(&self, bridge: &Bridge, x: f32) -> Option<f32> {
        if !(bridge.ends[0].x..bridge.ends[1].x).contains(&x) {
            return None;
        }
        // Between the middles of the two that are nearest, so that it is no stair.
        let middle = |&nth: &usize| self.loose[nth].as_ref().map(|plank| plank.now.at);
        let mut before = bridge.ends[0];
        for at in bridge.planks.iter().filter_map(middle).chain([bridge.ends[1]]) {
            if at.x >= x {
                let t = (x - before.x) / (at.x - before.x).max(1e-3);
                return Some(before.lerp(at, t).y);
            }
            before = at;
        }

        Some(bridge.ends[1].y)
    }

    pub fn planks<'a>(&'a self, bridge: &'a Bridge) -> impl Iterator<Item = &'a Loose> + 'a {
        bridge.planks.iter().filter_map(|&nth| self.loose[nth].as_ref())
    }

    /// Has somebody stand there, or come down on it.
    pub fn press(&mut self, bridge: &Bridge, x: f32, impulse: f32) {
        let near = |&&nth: &&usize| self.loose[nth].as_ref().is_some_and(|plank| (plank.now.at.x - x).abs() < 0.5);
        let bodies: Vec<_> = bridge.planks.iter().filter(near).filter_map(|&nth| self.loose[nth].as_ref()).map(|plank| plank.body).collect();
        for body in &bodies {
            let body = &mut self.world.bodies[*body];
            body.apply_impulse(Vector::new(0.0, impulse / bodies.len() as f32), true);
        }
    }

    /// Moves what the runner pushes things with to where the runner is.
    pub fn move_runner(&mut self, points: &[P; POINTS]) {
        if self.runner.is_empty() {
            for part in &PARTS {
                let (_, long) = spot(part, points);
                let body = RigidBodyBuilder::kinematic_position_based();
                let half = (long * 0.5).max(0.05);
                let along = P { x: part.rest.cos(), y: part.rest.sin() } * half;
                let shape = ColliderBuilder::capsule_from_endpoints(v(-along), v(along), part.thick)
                    .friction(0.3)
                    .collision_groups(groups(RUNNER, LOOSE));
                self.runner.push(self.world.insert(body, shape));
            }
        }
        let is_new = !std::mem::replace(&mut self.is_runner_there, true);
        for (&(body, shape), part) in self.runner.iter().zip(&PARTS) {
            let (Spot { at, turn }, _) = spot(part, points);
            if !at.is_sound() {
                continue;
            }
            let to = Pose::new(v(at), turn);
            let body = &mut self.world.bodies[body];
            if is_new {
                self.world.colliders[shape].set_enabled(true);
                body.set_position(to, true);
            }
            body.set_next_kinematic_position(to);
        }
    }

    fn hide_runner(&mut self) {
        self.is_runner_there = false;
        for &(_, shape) in &self.runner {
            self.world.colliders[shape].set_enabled(false);
        }
    }

    /// Has the body fall by itself, from where it was a step ago and is now.
    pub fn drop_doll(&mut self, before: &[P; POINTS], now: &[P; POINTS], push: P, spin: f32) {
        self.hide_runner();
        self.take_doll();
        self.world.integration_parameters.num_solver_iterations = LIMP;
        let mut bodies: Vec<RigidBodyHandle> = Vec::new();
        let mut spots: Vec<Spot> = Vec::new();
        for part in &PARTS {
            let (was, _) = spot(part, before);
            let (now_, long) = spot(part, now);
            let speed = (now_.at - was.at) * (1.0 / STEP) + push;
            let turning = (crate::geo::angle_between(was.turn, now_.turn) / STEP).clamp(-14.0, 14.0) + spin;
            let half = (long * 0.5).max(0.04);
            let along = P { x: part.rest.cos(), y: part.rest.sin() } * half;
            let body = RigidBodyBuilder::dynamic()
                .translation(v(now_.at))
                .rotation(now_.turn)
                .linvel(v(speed))
                .angvel(turning)
                .angular_damping(1.2)
                .ccd_enabled(true);
            let shape = ColliderBuilder::capsule_from_endpoints(v(-along), v(along), part.thick)
                .density(part.dense)
                .friction(0.75)
                .restitution(0.05)
                .collision_groups(groups(DOLL, STILL | LOOSE | PLANK));
            let (body, _) = self.world.insert(body, shape);
            if let Some(on) = part.on {
                let at = now[part.from as usize];
                let joint = RevoluteJointBuilder::new()
                    .local_anchor1(v(spots[on].take(at)))
                    .local_anchor2(v(now_.take(at)))
                    .limits(part.limits)
                    .motor_model(MotorModel::AccelerationBased)
                    .motor_position(part.brace, 90.0, 14.0)
                    .contacts_enabled(false);
                self.world.insert_impulse_joint(bodies[on], body, joint);
            }
            bodies.push(body);
            spots.push(now_);
        }
        let lengths = BONES.map(|(from, to)| (now[to as usize] - now[from as usize]).length());
        let mut points = *now;
        for (nth, point) in points.iter_mut().enumerate() {
            *point = spots[ON[nth]].take(*point);
        }
        self.doll = Some(Doll { bodies, points, lengths });
    }

    pub fn take_doll(&mut self) {
        self.world.integration_parameters.num_solver_iterations = TAUT;
        for body in self.doll.take().into_iter().flat_map(|doll| doll.bodies) {
            self.world.remove_body(body);
        }
    }

    /// Where the points of the body are as it falls, and how fast it is.
    pub fn doll(&self) -> Option<([P; POINTS], P)> {
        let doll = self.doll.as_ref()?;
        let mut points = doll.points;
        for (nth, point) in points.iter_mut().enumerate() {
            *point = Spot::of(&self.world.bodies[doll.bodies[ON[nth]]]).put(*point);
        }
        // A blow may pull a joint apart for a step. That is not to be seen.
        let was = points;
        for ((from, to), length) in BONES.into_iter().zip(doll.lengths) {
            let way = was[to as usize] - was[from as usize];
            points[to as usize] = points[from as usize] + way * (length / way.length().max(length * 0.2).max(1e-4));
        }
        let speed = self.world.bodies[doll.bodies[0]].linvel();

        points.iter().all(|point| point.is_sound()).then_some((points, p(speed.x, speed.y)))
    }

    pub fn step(&mut self) {
        self.world.step();
        for loose in self.loose.iter_mut().flatten() {
            let body = &self.world.bodies[loose.body];
            loose.before = loose.now;
            let now = Spot::of(body);
            if now.at.is_sound() && now.turn.is_finite() {
                loose.now = now;
            }
            let speed = body.linvel();
            let speed = p(speed.x, speed.y).length();
            loose.hit = (loose.speed - speed).max(0.0);
            loose.speed = speed;
            loose.age += STEP;
        }
    }

    pub fn shards(&self) -> impl Iterator<Item = &Loose> {
        self.loose.iter().flatten().filter(|loose| loose.look == Look::Shard)
    }

    /// How hard the hardest blow was that a crate near there got in this step.
    pub fn knock(&self, at: P, near: f32) -> f32 {
        let crates = self.loose.iter().flatten().filter(|loose| matches!(loose.look, Look::Crate(_)));

        crates.filter(|loose| (loose.now.at - at).length() < near).fold(0.0, |most, loose| most.max(loose.hit))
    }

    /// Lets go of pieces that lay there for long.
    pub fn sweep(&mut self) {
        for nth in 0..self.loose.len() {
            if self.loose[nth].as_ref().is_some_and(|loose| loose.look == Look::Shard && loose.age > 4.0) {
                self.take(nth);
            }
        }
    }
}
