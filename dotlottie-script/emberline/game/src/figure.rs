//! Where the parts of the runner are at one moment, and how it goes from move to move.

use emberline_core::{
    math::Vec3,
    moves::{Joint, Moves, Placed, Pose, Skeleton},
};

use crate::geo::{p, P};

pub const POINTS: usize = 23;

/// What is drawn is hung on these. The left ones are away from who looks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum At {
    Hips,
    Chest,
    Neck,
    Head,
    Crown,
    LeftHip,
    LeftKnee,
    LeftAnkle,
    LeftBall,
    LeftToe,
    RightHip,
    RightKnee,
    RightAnkle,
    RightBall,
    RightToe,
    LeftShoulder,
    LeftElbow,
    LeftWrist,
    LeftFinger,
    RightShoulder,
    RightElbow,
    RightWrist,
    RightFinger,
}

use At::*;

/// Each of them and what it is held by, from the hips outwards.
pub const BONES: [(At, At); POINTS - 1] = [
    (Hips, Chest),
    (Chest, Neck),
    (Neck, Head),
    (Head, Crown),
    (Hips, LeftHip),
    (LeftHip, LeftKnee),
    (LeftKnee, LeftAnkle),
    (LeftAnkle, LeftBall),
    (LeftBall, LeftToe),
    (Hips, RightHip),
    (RightHip, RightKnee),
    (RightKnee, RightAnkle),
    (RightAnkle, RightBall),
    (RightBall, RightToe),
    (Chest, LeftShoulder),
    (LeftShoulder, LeftElbow),
    (LeftElbow, LeftWrist),
    (LeftWrist, LeftFinger),
    (Chest, RightShoulder),
    (RightShoulder, RightElbow),
    (RightElbow, RightWrist),
    (RightWrist, RightFinger),
];

pub const LEGS: [[At; 5]; 2] = [
    [LeftHip, LeftKnee, LeftAnkle, LeftBall, LeftToe],
    [RightHip, RightKnee, RightAnkle, RightBall, RightToe],
];
pub const ARMS: [[At; 4]; 2] = [
    [LeftShoulder, LeftElbow, LeftWrist, LeftFinger],
    [RightShoulder, RightElbow, RightWrist, RightFinger],
];

/// Against the hips, in metres, with y up as in the moves. `hips` is how high those are.
#[derive(Clone, Copy)]
pub struct Figure {
    pub hips: f32,
    pub at: [Vec3; POINTS],
}

fn lengths(skeleton: &Skeleton) -> [f32; POINTS - 1] {
    // In any pose they are the same, but for the way from the chest to a shoulder.
    let pose = Pose { hips: Vec3::ZERO, turns: [emberline_core::math::Quat::ONE; emberline_core::moves::JOINTS] };
    let figure = Figure::of(skeleton, &pose);

    BONES.map(|(from, to)| (figure.at[to as usize] - figure.at[from as usize]).length())
}

impl Figure {
    pub fn of(skeleton: &Skeleton, pose: &Pose) -> Self {
        let Placed { at, turns } = skeleton.place(pose);
        let joint = |joint: Joint| at[joint as usize];
        let tip = |of: Joint, offset: Vec3| at[of as usize] + turns[of as usize].rotate(offset);
        let points = [
            joint(Joint::Hips),
            joint(Joint::Chest),
            joint(Joint::Neck),
            joint(Joint::Head),
            tip(Joint::Head, skeleton.crown),
            joint(Joint::LeftThigh),
            joint(Joint::LeftShin),
            joint(Joint::LeftFoot),
            joint(Joint::LeftToe),
            tip(Joint::LeftToe, skeleton.toe),
            joint(Joint::RightThigh),
            joint(Joint::RightShin),
            joint(Joint::RightFoot),
            joint(Joint::RightToe),
            tip(Joint::RightToe, skeleton.toe),
            joint(Joint::LeftArm),
            joint(Joint::LeftForearm),
            joint(Joint::LeftHand),
            tip(Joint::LeftHand, skeleton.hand),
            joint(Joint::RightArm),
            joint(Joint::RightForearm),
            joint(Joint::RightHand),
            tip(Joint::RightHand, Vec3::new(-skeleton.hand.x, skeleton.hand.y, skeleton.hand.z)),
        ];

        Self { hips: pose.hips.y, at: points.map(|point| point - pose.hips) }
    }

    pub fn point(&self, at: At) -> Vec3 {
        self.at[at as usize]
    }

    /// How unlike another it is.
    pub fn apart(&self, other: &Self) -> f32 {
        self.at.iter().zip(&other.at).map(|(one, other)| (*one - *other).dot(*one - *other)).sum()
    }

    /// Turns all of it about a place, forwards as it is seen.
    pub fn turn(&mut self, about: Vec3, radians: f32) {
        let (sin, cos) = radians.sin_cos();
        for point in &mut self.at {
            let Vec3 { x, y, z } = *point - about;
            *point = about + Vec3::new(x * cos + y * sin, y * cos - x * sin, z);
        }
        // What it is measured from stays where the hips are.
        let hips = self.at[0];
        self.at.iter_mut().for_each(|point| *point = *point - hips);
        self.hips += hips.y;
    }

    /// Bends a leg or an arm so that it ends elsewhere, as far as it reaches.
    fn reach(&mut self, [root, middle, end]: [At; 3], to: Vec3, bends: Vec3) {
        let [from, joint, tip] = [root, middle, end].map(|at| self.at[at as usize]);
        let [upper, lower] = [(joint - from).length(), (tip - joint).length()];
        let way = to - from;
        let far = way.length().clamp((upper - lower).abs() + 1e-3, upper + lower - 1e-3);
        let way = way.unit();
        // It bends the way that it did, off the line that it was on, or as is said where it was
        // straight.
        let line = (tip - from).unit();
        let bulge = joint - from - line * line.dot(joint - from);
        let out = bulge + bends * 0.05;
        let out = (out - way * out.dot(way)).unit();
        let along = (upper * upper - lower * lower + far * far) / (2.0 * far);
        let aside = (upper * upper - along * along).max(0.0).sqrt();
        self.at[middle as usize] = from + way * along + out * aside;
        self.at[end as usize] = from + way * far;
    }

    pub fn step(&mut self, side: usize, to: Vec3) {
        let [hip, knee, ankle, ball, toe] = LEGS[side];
        let foot = [ball, toe].map(|at| self.point(at) - self.point(ankle));
        self.reach([hip, knee, ankle], to, Vec3::X);
        for (at, from) in [ball, toe].into_iter().zip(foot) {
            self.at[at as usize] = self.point(ankle) + from;
        }
    }

    pub fn hold(&mut self, side: usize, to: Vec3, by: f32) {
        let [shoulder, elbow, wrist, finger] = ARMS[side];
        let hand = self.point(finger) - self.point(wrist);
        let to = self.point(wrist).lerp(to, by);
        self.reach([shoulder, elbow, wrist], to, -Vec3::X);
        // Flat on what it is on.
        self.at[finger as usize] = self.point(wrist) + hand.lerp(Vec3::new(hand.length(), 0.0, 0.0), by);
    }

    /// On the screen side: against where the feet are to be.
    pub fn flat(&self, feet: P) -> [P; POINTS] {
        self.at.map(|point| feet + p(point.x, -(point.y + self.hips)))
    }
}

/// What a figure is off by after it went on to another move, and how fast that goes away.
pub struct Blend {
    lengths: [f32; POINTS - 1],
    off: [Vec3; POINTS],
    speed: [Vec3; POINTS],
    hips: [f32; 2],
}

impl Blend {
    /// Half of what it is off by is gone after so many seconds.
    const HALF: f32 = 0.055;

    pub fn new(moves: &Moves) -> Self {
        Self {
            lengths: lengths(&moves.skeleton),
            off: [Vec3::ZERO; POINTS],
            speed: [Vec3::ZERO; POINTS],
            hips: [0.0; 2],
        }
    }

    /// From what was seen, now and a step before, to the first two of the next move.
    pub fn begin(&mut self, seen: [&Figure; 2], next: [&Figure; 2], step: f32) {
        let ([before, now], [first, second]) = (seen, next);
        for nth in 0..POINTS {
            self.off[nth] = now.at[nth] - first.at[nth];
            let speeds = [now.at[nth] - before.at[nth], second.at[nth] - first.at[nth]].map(|far| far * (1.0 / step));
            self.speed[nth] = speeds[0] - speeds[1];
        }
        let speeds = [now.hips - before.hips, second.hips - first.hips].map(|far| far / step);
        self.hips = [now.hips - first.hips, speeds[0] - speeds[1]];
    }

    /// Puts what is left of it on a figure, and goes on.
    pub fn put(&mut self, figure: &mut Figure, step: f32) {
        // A spring that comes to rest as soon as it can without going past.
        let damp = 2.0 * std::f32::consts::LN_2 / Self::HALF;
        let left = (-damp * step).exp();
        for (off, speed) in self.off.iter_mut().zip(&mut self.speed) {
            let pull = *speed + *off * damp;
            *off = (*off + pull * step) * left;
            *speed = (*speed - pull * (damp * step)) * left;
        }
        let [off, speed] = &mut self.hips;
        let pull = *speed + *off * damp;
        *off = (*off + pull * step) * left;
        *speed = (*speed - pull * damp * step) * left;

        let clean = figure.at;
        figure.hips += self.hips[0];
        for (point, off) in figure.at.iter_mut().zip(&self.off).skip(1) {
            *point += *off;
        }
        self.mend(figure, &clean);
    }

    /// Gives each bone its length again, from the hips outwards. `clean` is what it goes to.
    fn mend(&self, figure: &mut Figure, clean: &[Vec3; POINTS]) {
        let was = figure.at;
        for ((from, to), length) in BONES.into_iter().zip(self.lengths) {
            let way = was[to as usize] - was[from as usize];
            // Halfway between two that are opposite there is no way, so it leans to where it goes.
            let short = (1.0 - way.length() / length.max(1e-4)).clamp(0.0, 1.0);
            let way = way + (clean[to as usize] - clean[from as usize]) * (short * short * 1.5);
            let far = way.length();
            // The way to a shoulder is over a joint, so it may be shorter.
            let length = if to == LeftShoulder || to == RightShoulder { far.min(length) } else { length };
            figure.at[to as usize] = figure.at[from as usize] + way * (length / far.max(1e-4));
        }
    }
}
