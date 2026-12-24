//! Cuts the moves of the runner out of motion capture.

use emberline_core::{
    math::{Quat, Vec3},
    moves::{Move, Moves, Name, Pose, Skeleton, JOINTS, MOVES, NAMES, PARENTS, RATE},
};

use crate::{bvh::Bvh, sheet::heading};

/// The file, and the seconds in it.
fn source(name: Name) -> (&'static str, f32, f32) {
    match name {
        Name::Run => ("127_07", 0.0, 9.0),
        Name::Jump => ("127_25", 0.38, 1.62),
        Name::Leap => ("49_05", 0.24, 1.10),
        Name::Roll => ("127_24", 0.42, 1.86),
        Name::Duck => ("128_04", 0.42, 1.13),
        Name::Spring => ("90_11", 0.0, 0.62),
        Name::Start => ("127_03", 1.1, 2.77),
        Name::Rise => ("128_10", 1.30, 2.36),
        Name::Stop => ("127_05", 0.0, 9.0),
        Name::Idle => ("127_03", 0.0, 0.9),
    }
}

/// A joint that is not kept is part of the way to the next that is.
fn kept(bvh: &Bvh) -> ([usize; JOINTS], [Vec3; JOINTS]) {
    let joints = NAMES.map(|name| bvh.find(name));
    let mut offsets = [Vec3::ZERO; JOINTS];
    for (nth, offset) in offsets.iter_mut().enumerate() {
        let Some(parent) = PARENTS[nth] else { continue };
        let mut at = joints[nth];
        while at != joints[parent] {
            *offset += bvh.joints[at].offset;
            at = bvh.joints[at].parent.expect("the parent is above it");
        }
    }

    (joints, offsets)
}

/// How unlike two moments are, by where the joints are and how fast.
fn apart(places: &[Vec<Vec3>], one: usize, other: usize) -> f32 {
    let root = |frame: usize| Vec3::new(places[frame][0].x, 0.0, places[frame][0].z);
    let at = |frame: usize, joint: usize| places[frame][joint] - root(frame);

    (0..places[0].len())
        .map(|joint| {
            let far = at(one, joint) - at(other, joint);
            let speed = |frame: usize| (at(frame + 1, joint) - at(frame, joint)) * RATE;
            let faster = (speed(one) - speed(other)) * 0.12;

            far.dot(far) + faster.dot(faster)
        })
        .sum()
}

/// Frames that a round of running may take.
fn rounds(count: usize) -> impl Iterator<Item = (usize, usize)> {
    let steps = (0.48 * RATE) as usize..(0.95 * RATE) as usize;

    steps.flat_map(move |long| (0..count.saturating_sub(long + 1)).map(move |from| (from, long)))
}

/// The run that has a round which ends most like it began.
fn roundest(from: &str) -> &'static str {
    let of = |file: &str| {
        let bvh = Bvh::parse(&std::fs::read_to_string(format!("{from}/{file}.bvh")).expect("the file is there"));
        let turn = heading(&bvh);
        let every = 1.0 / (RATE * bvh.step);
        let count = (bvh.frames() as f32 / every) as usize;
        let at = |nth: usize| bvh.places(&bvh.pose((nth as f32 * every) as usize)).into_iter().map(|at| turn.rotate(at)).collect();
        let places: Vec<Vec<Vec3>> = (0..count).map(at).collect();
        let best = rounds(count).map(|(from, long)| apart(&places, from, from + long)).fold(f32::MAX, f32::min);
        println!("  {file}: {best:.3}");

        best
    };

    ["127_06", "127_07", "127_08", "09_01", "09_03", "09_05"]
        .into_iter()
        .min_by(|one, other| of(one).total_cmp(&of(other)))
        .expect("there are some")
}

pub fn moves(from: &str, out: &str) {
    let mut skeleton = None;
    let mut all = Vec::new();
    let mut tall = 0.0;
    for name in MOVES {
        let (mut file, start, end) = source(name);
        if name == Name::Run {
            file = roundest(from);
        }
        let text = std::fs::read_to_string(format!("{from}/{file}.bvh")).expect("the file is there");
        let bvh = Bvh::parse(&text);
        let (joints, offsets) = kept(&bvh);
        let leg = |offsets: &[Vec3; JOINTS]| offsets[2].length() + offsets[3].length();
        if skeleton.is_none() {
            tall = leg(&offsets);
            let tip = |name: &str| bvh.joints[bvh.find(name)].offset;
            skeleton = Some(Skeleton {
                offsets,
                toe: tip("LeftToeBaseEnd"),
                hand: tip("LeftFingerBase") + tip("LeftHandIndex1"),
                crown: tip("HeadEnd"),
            });
        }
        // Somebody taller takes larger steps.
        let size = tall / leg(&offsets);
        let turn = heading(&bvh);
        let every = 1.0 / (RATE * bvh.step);
        let count = ((end - start).min(bvh.frames() as f32 * bvh.step - start) * RATE) as usize;
        let frames: Vec<_> = (0..count).map(|nth| ((start / bvh.step) + nth as f32 * every) as usize).collect();
        let mut poses: Vec<_> = frames
            .iter()
            .map(|&frame| {
                let pose = bvh.pose(frame);
                let mut turns = [Quat::ONE; JOINTS];
                for (nth, to) in turns.iter_mut().enumerate() {
                    // Those between that are not kept hardly turn, but are not lost.
                    let mut at = joints[nth];
                    let above = PARENTS[nth].map(|parent| joints[parent]);
                    let mut whole = Quat::ONE;
                    while Some(at) != above {
                        whole = pose.turns[at] * whole;
                        match bvh.joints[at].parent {
                            Some(parent) => at = parent,
                            None => break,
                        }
                    }
                    *to = whole;
                }
                turns[0] = turn * turns[0];

                Pose { hips: turn.rotate(pose.root) * size, turns }
            })
            .collect();
        let mut places: Vec<_> = frames
            .iter()
            .map(|&frame| bvh.places(&bvh.pose(frame)).into_iter().map(|at| turn.rotate(at) * size).collect::<Vec<_>>())
            .collect();

        let mut round = 0.0;
        if name == Name::Run {
            // Two steps that end as they began.
            let (from, long) = rounds(poses.len())
                .min_by(|one, other| {
                    let of = |&(from, long): &(usize, usize)| apart(&places, from, from + long);
                    of(one).total_cmp(&of(other))
                })
                .expect("it runs for longer than that");
            println!("  a round is {long} frames from {from}, {:.4} apart", apart(&places, from, from + long));
            let ends = poses[from + long];
            poses = poses[from..=from + long].to_vec();
            places = places[from..=from + long].to_vec();
            let first = poses[0];
            round = ends.hips.x - first.hips.x;
            // What is left between the ends is spread over all of it.
            for (nth, pose) in poses.iter_mut().enumerate() {
                let t = nth as f32 / long as f32;
                pose.hips.y += (first.hips.y - ends.hips.y) * t;
                for (turn, (first, end)) in pose.turns.iter_mut().zip(first.turns.iter().zip(&ends.turns)) {
                    let left = (*first * end.inverse()).log();
                    *turn = Quat::exp(left * t) * *turn;
                }
            }
        }

        let feet = [["LeftToeBase", "LeftFoot"], ["RightToeBase", "RightFoot"]].map(|names| names.map(|name| bvh.find(name)));
        let last = places.len() - 1;
        let low = |frame: usize, joint: usize| places[frame][joint].y;
        let floor = (0..=last).flat_map(|frame| feet.map(|[toe, _]| low(frame, toe))).fold(f32::MAX, f32::min);
        let stands: Vec<_> = (0..=last)
            .map(|frame| {
                feet.map(|joints| {
                    joints.iter().any(|&joint| {
                        let (one, other) = (places[frame.saturating_sub(1)][joint], places[(frame + 1).min(last)][joint]);
                        let speed = (other - one).length() * RATE * 0.5;

                        speed < 1.3 && low(frame, joint) < floor + 0.16
                    })
                })
            })
            .collect();
        // The longest time without a foot down, if the hips rise in it.
        let mut flight: Option<[usize; 2]> = None;
        let mut since = None;
        for frame in 0..=last {
            if stands[frame] == [false; 2] {
                let from = *since.get_or_insert(frame);
                if flight.map_or(true, |[one, other]| frame - from > other - one) {
                    flight = Some([from, frame]);
                }
            } else {
                since = None;
            }
        }
        let first = poses[0].hips;
        for pose in &mut poses {
            pose.hips = Vec3::new(pose.hips.x - first.x, pose.hips.y - floor, 0.0);
        }
        let flies = matches!(name, Name::Jump | Name::Leap);
        let flight = flight.filter(|_| flies).map(|ends| ends.map(|frame| frame as f32 / RATE));
        let feet: String = stands.iter().map(|feet| match feet {
            [true, true] => 'B',
            [true, false] => 'L',
            [false, true] => 'R',
            _ => '.',
        }).collect();
        println!("{name:?} of {file}: {:.2} s, {:.2} m, flight {flight:.2?}\n  {feet}", last as f32 / RATE, poses[last].hips.x);
        all.push(Move { frames: poses, stands, round, flight });
    }
    let moves = Moves { skeleton: skeleton.expect("there are moves"), all };
    let bytes = moves.write();
    println!("{} KB", bytes.len() / 1024);
    assert_eq!(Moves::read(&bytes).write().len(), bytes.len());
    std::fs::write(out, bytes).expect("it is written");
}
