//! The moves of the runner: how each joint is turned, frame by frame.
//!
//! The joints stay in 3D, x being ahead, y up and z to whoever looks. They are put on the
//! screen last of all, so that a limb is as long between two moves as it is in each.

use crate::math::{Quat, Vec3};

pub const JOINTS: usize = 23;
/// Frames in a second.
pub const RATE: f32 = 40.0;

macro_rules! joints {
    ($($name:ident = $of:literal)*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[repr(usize)]
        pub enum Joint { $($name),* }
        /// What they are called in the files that the moves are from.
        pub const NAMES: [&str; JOINTS] = [$($of),*];
        pub const ALL: [Joint; JOINTS] = [$(Joint::$name),*];
    };
}

joints! {
    Hips = "Hips"
    LeftThigh = "LeftUpLeg" LeftShin = "LeftLeg" LeftFoot = "LeftFoot" LeftToe = "LeftToeBase"
    RightThigh = "RightUpLeg" RightShin = "RightLeg" RightFoot = "RightFoot" RightToe = "RightToeBase"
    Waist = "LowerBack" Spine = "Spine" Chest = "Spine1"
    Neck = "Neck" Throat = "Neck1" Head = "Head"
    LeftCollar = "LeftShoulder" LeftArm = "LeftArm" LeftForearm = "LeftForeArm" LeftHand = "LeftHand"
    RightCollar = "RightShoulder" RightArm = "RightArm" RightForearm = "RightForeArm" RightHand = "RightHand"
}

/// What each is turned with. It comes before it.
pub const PARENTS: [Option<usize>; JOINTS] = [
    None,
    Some(0), Some(1), Some(2), Some(3),
    Some(0), Some(5), Some(6), Some(7),
    Some(0), Some(9), Some(10),
    Some(11), Some(12), Some(13),
    Some(11), Some(15), Some(16), Some(17),
    Some(11), Some(19), Some(20), Some(21),
];

macro_rules! moves {
    ($($name:ident)*) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq)]
        #[repr(usize)]
        pub enum Name { $($name),* }
        pub const MOVES: [Name; [$(Name::$name),*].len()] = [$(Name::$name),*];
    };
}

moves! { Run Jump Leap Roll Duck Spring Start Rise Stop Idle }

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    /// Where the hips are. x is how far they came since the move began.
    pub hips: Vec3,
    pub turns: [Quat; JOINTS],
}

pub struct Move {
    pub frames: Vec<Pose>,
    /// Whether the left and the right foot stand, for each frame.
    pub stands: Vec<[bool; 2]>,
    /// How far a round of one that goes round takes it. 0 for the others.
    pub round: f32,
    /// Seconds in at which it is off the ground, and on it again.
    pub flight: Option<[f32; 2]>,
}

/// Each joint from the one before, and the tip of each foot, hand and the head.
#[derive(Clone)]
pub struct Skeleton {
    pub offsets: [Vec3; JOINTS],
    pub toe: Vec3,
    pub hand: Vec3,
    pub crown: Vec3,
}

pub struct Moves {
    pub skeleton: Skeleton,
    pub all: Vec<Move>,
}

impl Move {
    pub fn seconds(&self) -> f32 {
        (self.frames.len() - 1) as f32 / RATE
    }

    /// Between two frames. One that goes round starts anew after its end.
    pub fn at(&self, seconds: f32) -> Pose {
        let last = self.frames.len() - 1;
        let mut frame = (seconds * RATE).max(0.0);
        let mut rounds = 0.0;
        if self.round > 0.0 {
            rounds = (frame / last as f32).floor();
            frame -= rounds * last as f32;
        }
        let nth = (frame as usize).min(last);
        let (from, to) = (&self.frames[nth], &self.frames[(nth + 1).min(last)]);
        let t = (frame - nth as f32).clamp(0.0, 1.0);
        let mut pose = *from;
        pose.hips = from.hips.lerp(to.hips, t);
        pose.hips.x += rounds * self.round;
        for (turn, to) in pose.turns.iter_mut().zip(&to.turns) {
            *turn = turn.lerp(*to, t);
        }

        pose
    }

    pub fn stands_at(&self, seconds: f32) -> [bool; 2] {
        let last = self.frames.len() - 1;
        let frame = (seconds * RATE).max(0.0) as usize;

        self.stands[if self.round > 0.0 { frame % last } else { frame.min(last) }]
    }
}

/// Where each joint is, and how it is turned on the whole.
#[derive(Clone, Copy)]
pub struct Placed {
    pub at: [Vec3; JOINTS],
    pub turns: [Quat; JOINTS],
}

impl Skeleton {
    pub fn place(&self, pose: &Pose) -> Placed {
        let mut placed = Placed { at: [pose.hips; JOINTS], turns: pose.turns };
        for (nth, parent) in PARENTS.iter().enumerate() {
            if let Some(parent) = *parent {
                placed.at[nth] = placed.at[parent] + placed.turns[parent].rotate(self.offsets[nth]);
                placed.turns[nth] = placed.turns[parent] * pose.turns[nth];
            }
        }

        placed
    }
}

/// What is written to a file, a number after the other.
#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn float(&mut self, value: f32) {
        self.0.extend(value.to_le_bytes());
    }

    fn vector(&mut self, value: Vec3) {
        [value.x, value.y, value.z].into_iter().for_each(|value| self.float(value));
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> [u8; N] {
        let (first, rest) = self.0.split_first_chunk().expect("the file is whole");
        self.0 = rest;

        *first
    }

    fn float(&mut self) -> f32 {
        f32::from_le_bytes(self.take())
    }

    fn vector(&mut self) -> Vec3 {
        let [x, y, z] = [(); 3].map(|()| self.float());

        Vec3::new(x, y, z)
    }
}

impl Moves {
    pub fn write(&self) -> Vec<u8> {
        let mut out = Writer::default();
        let Skeleton { offsets, toe, hand, crown } = &self.skeleton;
        offsets.iter().chain([toe, hand, crown]).for_each(|offset| out.vector(*offset));
        out.0.push(self.all.len() as u8);
        for each in &self.all {
            out.0.extend((each.frames.len() as u16).to_le_bytes());
            out.float(each.round);
            let [off, on] = each.flight.unwrap_or([-1.0; 2]);
            out.float(off);
            out.float(on);
            for (pose, [left, right]) in each.frames.iter().zip(&each.stands) {
                out.vector(pose.hips);
                out.0.push(u8::from(*left) | u8::from(*right) << 1);
                for turn in &pose.turns {
                    // The fourth part of it is what is left to one.
                    let Vec3 { x, y, z } = turn.unit().short().v;
                    for part in [x, y, z] {
                        out.0.extend(((part * 32_767.0).round() as i16).to_le_bytes());
                    }
                }
            }
        }

        out.0
    }

    pub fn read(bytes: &[u8]) -> Self {
        let mut from = Reader(bytes);
        let offsets = [(); JOINTS].map(|()| from.vector());
        let [toe, hand, crown] = [(); 3].map(|()| from.vector());
        let [count] = from.take();
        let all = (0..count).map(|_| {
            let count = u16::from_le_bytes(from.take());
            let round = from.float();
            let [off, on] = [from.float(), from.float()];
            let mut stands = Vec::new();
            let frames = (0..count).map(|_| {
                let hips = from.vector();
                let [feet] = from.take();
                stands.push([feet & 1 != 0, feet & 2 != 0]);
                let turns = [(); JOINTS].map(|()| {
                    let [x, y, z] = [(); 3].map(|()| f32::from(i16::from_le_bytes(from.take())) / 32_767.0);
                    let v = Vec3::new(x, y, z);

                    Quat { w: (1.0 - v.dot(v)).max(0.0).sqrt(), v }
                });

                Pose { hips, turns }
            });
            let frames = frames.collect();

            Move { frames, stands, round, flight: (off >= 0.0).then_some([off, on]) }
        });
        let all = all.collect();

        Self { skeleton: Skeleton { offsets, toe, hand, crown }, all }
    }
}
