//! Motion capture as BVH: a skeleton, and how it is turned in each frame.

use emberline_core::math::{Quat, Vec3};

/// Metres in a unit of the CMU files.
pub const UNIT: f32 = 0.056_444;

pub struct Joint {
    pub name: String,
    pub parent: Option<usize>,
    pub offset: Vec3,
    /// Where its channels start in a frame, and whether it moves as well as turns.
    channel: Option<(usize, bool)>,
}

pub struct Bvh {
    pub joints: Vec<Joint>,
    /// Seconds between frames.
    pub step: f32,
    channels: usize,
    values: Vec<f32>,
}

/// Where the root is, and how each joint is turned against its parent.
#[derive(Clone)]
pub struct Pose {
    pub root: Vec3,
    pub turns: Vec<Quat>,
}

impl Bvh {
    pub fn parse(text: &str) -> Self {
        let mut words = text.split_ascii_whitespace();
        let mut joints: Vec<Joint> = Vec::new();
        let mut stack = Vec::new();
        let mut channels = 0;
        let mut is_end = false;
        let number = |word: Option<&str>| word.and_then(|word| word.parse::<f32>().ok()).expect("a number");
        while let Some(word) = words.next() {
            match word {
                "ROOT" | "JOINT" => {
                    let parent = stack.last().copied();
                    let name = words.next().expect("a name").to_owned();
                    joints.push(Joint { name, parent, offset: Vec3::ZERO, channel: None });
                }
                "End" => {
                    words.next();
                    let parent = stack.last().copied();
                    let name = format!("{}End", joints[parent.expect("it ends a joint")].name);
                    joints.push(Joint { name, parent, offset: Vec3::ZERO, channel: None });
                    is_end = true;
                }
                "{" => stack.push(joints.len() - 1),
                "}" => {
                    stack.pop();
                }
                "OFFSET" => {
                    let [x, y, z] = [(); 3].map(|()| number(words.next()) * UNIT);
                    joints[*stack.last().expect("within a joint")].offset = Vec3::new(x, y, z);
                }
                "CHANNELS" => {
                    let count = number(words.next()) as usize;
                    for _ in 0..count {
                        words.next();
                    }
                    assert!(!std::mem::take(&mut is_end) || count > 0);
                    joints[*stack.last().expect("within a joint")].channel = Some((channels, count == 6));
                    channels += count;
                }
                "Time:" => break,
                _ => {}
            }
        }
        let step = number(words.next());
        let values = words.map(|word| number(Some(word))).collect();

        Self { joints, step, channels, values }
    }

    /// The first is a pose with the arms out, that is no part of the move.
    pub fn frames(&self) -> usize {
        self.values.len() / self.channels - 1
    }

    pub fn pose(&self, frame: usize) -> Pose {
        let values = &self.values[(frame.min(self.frames() - 1) + 1) * self.channels..][..self.channels];
        let mut root = Vec3::ZERO;
        let turns = self.joints.iter().map(|joint| {
            let Some((mut at, moves)) = joint.channel else { return Quat::ONE };
            if moves {
                root = Vec3::new(values[at], values[at + 1], values[at + 2]) * UNIT;
                at += 3;
            }
            let [z, y, x] = [0, 1, 2].map(|nth| values[at + nth].to_radians());

            Quat::about(Vec3::Z, z) * Quat::about(Vec3::Y, y) * Quat::about(Vec3::X, x)
        });
        let turns = turns.collect();

        Pose { root, turns }
    }

    /// Where the joints are.
    pub fn places(&self, pose: &Pose) -> Vec<Vec3> {
        let mut all: Vec<(Vec3, Quat)> = Vec::with_capacity(self.joints.len());
        for (joint, turn) in self.joints.iter().zip(&pose.turns) {
            let (at, by) = match joint.parent {
                Some(parent) => (all[parent].0 + all[parent].1.rotate(joint.offset), all[parent].1),
                None => (pose.root, Quat::ONE),
            };
            all.push((at, by * *turn));
        }

        all.into_iter().map(|(at, _)| at).collect()
    }

    pub fn find(&self, name: &str) -> usize {
        self.joints.iter().position(|joint| joint.name == name).unwrap_or_else(|| panic!("no joint {name}"))
    }
}
