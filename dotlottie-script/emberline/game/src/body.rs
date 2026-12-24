//! What the runner looks like: dark against the sky, with the sun along one edge.

use dotlottie_script::{Cap, Group, Join, Path, Shape};

use crate::{
    cloth::Tail,
    figure::{At, ARMS, LEGS, POINTS},
    geo::{mix, p, P},
    glow::light,
    hue::Hue,
    PX,
};

/// How thick a part is before and behind the line of its bones, along those bones.
type Profile = [(f32, f32, f32)];

/// From the hip, 0, over the knee, 1, to the ankle, 2: loose trousers, tight at the cuff.
const LEG: &Profile = &[
    (0.0, 0.098, 0.112),
    (0.3, 0.098, 0.100),
    (0.65, 0.079, 0.078),
    (0.95, 0.066, 0.058),
    (1.12, 0.060, 0.066),
    (1.4, 0.051, 0.078),
    (1.7, 0.042, 0.055),
    (1.86, 0.045, 0.048),
    (1.93, 0.036, 0.036),
    (2.0, 0.034, 0.036),
];
/// From the shoulder over the elbow to the wrist: a sleeve that is pushed up.
const ARM: &Profile = &[
    (0.0, 0.062, 0.064),
    (0.35, 0.056, 0.058),
    (0.8, 0.049, 0.048),
    (1.05, 0.048, 0.050),
    (1.25, 0.050, 0.047),
    (1.42, 0.049, 0.044),
    (1.46, 0.036, 0.034),
    (1.8, 0.027, 0.027),
    (2.0, 0.024, 0.024),
];
/// From below the hips over the chest to the neck: a jacket.
const TRUNK: &Profile = &[
    (0.0, 0.118, 0.140),
    (0.16, 0.116, 0.130),
    (0.6, 0.108, 0.112),
    (1.1, 0.124, 0.122),
    (1.5, 0.120, 0.126),
    (1.85, 0.076, 0.094),
    (2.0, 0.055, 0.066),
];

/// The head from the side, x ahead and y up from the middle of the skull, in centimetres:
/// where it starts, and then curves.
const HEAD: [f32; 2] = [7.4, -10.2];
const FACE: [[f32; 6]; 11] = [
    [8.6, -9.6, 9.0, -8.6, 8.7, -7.4],
    [9.4, -6.9, 9.6, -6.0, 9.1, -5.2],
    [9.4, -4.4, 11.4, -3.6, 11.2, -2.6],
    [10.8, -1.4, 9.4, 0.4, 9.2, 2.0],
    // The hair starts, and is blown back.
    [9.9, 3.4, 9.7, 6.4, 7.4, 8.6],
    [4.4, 11.8, -1.6, 12.6, -5.4, 10.8],
    [-8.6, 10.4, -11.8, 8.6, -14.6, 5.6],
    [-12.4, 6.0, -11.6, 5.2, -11.0, 3.6],
    [-12.4, 1.8, -13.4, -0.6, -13.6, -3.4],
    [-11.2, -2.0, -9.6, -4.4, -7.4, -8.6],
    [-3.0, -11.6, 3.0, -12.4, 7.4, -10.2],
];

fn width(profile: &Profile, at: f32) -> [f32; 2] {
    let next = profile.iter().position(|(to, ..)| *to >= at).unwrap_or(profile.len() - 1).max(1);
    let ((from, a, b), (to, c, d)) = (profile[next - 1], profile[next]);
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);

    [mix(a, c, t), mix(b, d, t)]
}

/// The outline of what is around some bones, that go round their joints and not over them.
struct Tube {
    spine: Vec<(f32, P)>,
    back: Vec<P>,
}

impl Tube {
    const fn new() -> Self {
        Self { spine: Vec::new(), back: Vec::new() }
    }

    /// `facing` is 1 where what is ahead is to the left of the way along the bones.
    fn draw(&mut self, path: &mut Path, joints: &[P], profile: &Profile, facing: f32, soft: f32) {
        const EVERY: f32 = 0.1;

        self.spine.clear();
        self.back.clear();
        let last = joints.len() - 1;
        for nth in 0..last {
            let (from, to) = (joints[nth], joints[nth + 1]);
            let start = if nth == 0 { 0.0 } else { soft };
            let end = if nth + 1 == last { 1.0 } else { 1.0 - soft };
            let mut t = start;
            while t < end - 0.01 {
                self.spine.push((nth as f32 + t, from.lerp(to, t)));
                t += EVERY;
            }
            self.spine.push((nth as f32 + end, from.lerp(to, end)));
            if nth + 1 < last {
                // Around the joint.
                let beyond = to.lerp(joints[nth + 2], soft);
                let before = from.lerp(to, 1.0 - soft);
                for step in 1..4 {
                    let t = step as f32 / 4.0;
                    let at = before.lerp(to, t).lerp(to.lerp(beyond, t), t);
                    self.spine.push((nth as f32 + 1.0 - soft + 2.0 * soft * t, at));
                }
            }
        }
        let count = self.spine.len();
        for nth in 0..count {
            let (at, middle) = self.spine[nth];
            let way = (self.spine[(nth + 1).min(count - 1)].1 - self.spine[nth.saturating_sub(1)].1).unit();
            let out = way.side() * -facing;
            let [ahead, behind] = width(profile, at);
            let front = middle + out * ahead;
            if nth == 0 {
                // Round at the start.
                let cap = middle - way * ((ahead + behind) * 0.42);
                let rear = middle - out * behind;
                start(path, rear);
                curve(path, rear - way * (behind * 0.6), cap - out * (behind * 0.5), cap);
                curve(path, cap + out * (ahead * 0.5), front - way * (ahead * 0.6), front);
            } else {
                line(path, front);
            }
            self.back.push(middle - out * behind);
        }
        for nth in (1..count).rev() {
            line(path, self.back[nth]);
        }
        path.close();
    }
}

fn start(path: &mut Path, at: P) {
    path.move_to(at.x * PX, at.y * PX);
}

fn line(path: &mut Path, to: P) {
    path.line_to(to.x * PX, to.y * PX);
}

fn curve(path: &mut Path, one: P, other: P, to: P) {
    path.cubic_to(one.x * PX, one.y * PX, other.x * PX, other.y * PX, to.x * PX, to.y * PX);
}

fn up_of(points: &[P; POINTS]) -> P {
    (points[At::Neck as usize] - points[At::Chest as usize]).unit()
}

/// A part, and under it the same in the light of the sun, which looks out along an edge.
struct Lit {
    light: Shape,
    dark: Shape,
}

impl Lit {
    fn new(group: &Group) -> Self {
        let lit = Self { light: Shape::new(), dark: Shape::new() };
        group.add(&lit.light).add(&lit.dark);

        lit
    }

    fn give(&self, path: &Path, edge: P) {
        path.give_to(&self.light);
        path.give_to(&self.dark);
        self.dark.set_position(-edge.x, -edge.y);
    }
}

pub struct Body {
    pub group: Group,
    /// What it keeps the sun from: legs and arms, and the trunk.
    pub shadow: Group,
    cast: [Shape; 3],
    /// The same upright, for cloth that hangs before the runner.
    pub veil: Group,
    upright: [Shape; 4],
    far_arm: Lit,
    far_leg: Lit,
    near_leg: Lit,
    trunk: Lit,
    head: Lit,
    near_arm: Lit,
    tails: [Shape; 4],
    lamp: [Shape; 2],
    glow: Shape,
    path: Path,
    tube: Tube,
}

impl Body {
    pub fn new() -> Self {
        let group = Group::new();
        let shadow = Group::new();
        let cast = [0.075, 0.135, 0.10].map(|wide| {
            let shape = Shape::new();
            shape.stroke(wide * PX, 0x1C10_2EFF).set_stroke_style(Cap::Round, Join::Round, 4.0);
            shadow.add(&shape);
            shape
        });
        let veil = Group::new();
        let upright = [0.125, 0.235, 0.09, 0.0].map(|wide| {
            let shape = Shape::new();
            if wide > 0.0 {
                shape.stroke(wide * PX, 0x3A12_22FF).set_stroke_style(Cap::Round, Join::Round, 4.0);
            } else {
                shape.ellipse(0.0, 0.0, 0.105 * PX, 0.125 * PX).fill(0x3A12_22FF);
            }
            veil.add(&shape);
            shape
        });
        veil.set_opacity(0.5).set_visible(false);
        let far_arm = Lit::new(&group);
        let far_leg = Lit::new(&group);
        let tails = [0xA824_2EFFu32, 0xE24A_34FF, 0xC933_30FF, 0xFF7A_4AFF].map(|color| {
            let shape = Shape::new();
            shape.fill(color);
            shape
        });
        group.add(&tails[0]).add(&tails[1]);
        let near_leg = Lit::new(&group);
        let trunk = Lit::new(&group);
        let head = Lit::new(&group);
        group.add(&tails[2]).add(&tails[3]);
        let halo = light(0.62 * PX, 0xFFB4_5AFF, 0x90);
        group.add(&halo);
        let near_arm = Lit::new(&group);
        let lamp = [0xFFE3_9CFFu32, 0x2A17_24FF].map(|color| {
            let shape = Shape::new();
            shape.fill(color);
            group.add(&shape);
            shape
        });

        Self { group, shadow, cast, veil, upright, far_arm, far_leg, near_leg, trunk, head, near_arm, tails, lamp, glow: halo, path: Path::new(), tube: Tube::new() }
    }

    pub fn paint(&self, hue: &Hue) {
        let [near, far, sun, dim] = hue.body;
        for (part, light, dark) in [
            (&self.far_arm, dim, far),
            (&self.far_leg, dim, far),
            (&self.near_leg, sun, near),
            (&self.trunk, sun, near),
            (&self.head, sun, near),
            (&self.near_arm, sun, near),
        ] {
            part.light.fill(light);
            part.dark.fill(dark);
        }
    }

    /// Lays the shadow on the ground at that height, from a sun that is low and ahead.
    pub fn cast(&mut self, points: &[P; POINTS], floor: f32) {
        const ALONG: f32 = 3.24;
        const DOWN: f32 = 0.256;

        let lay = |at: At| {
            let P { x, y } = points[at as usize];
            let up = (floor - y).max(0.0);

            p(x - ALONG * up, floor + DOWN * up)
        };
        let mut give = |lines: &[&[At]], shape: &Shape| {
            self.path.clear();
            for joints in lines {
                start(&mut self.path, lay(joints[0]));
                joints[1..].iter().for_each(|&joint| line(&mut self.path, lay(joint)));
            }
            self.path.give_to(shape);
        };
        let [far, near] = LEGS.map(|[hip, knee, ankle, ball, toe]| [toe, ball, ankle, knee, hip]);
        give(&[&far, &near], &self.cast[0]);
        give(&[&[At::Hips, At::Chest, At::Neck, At::Crown]], &self.cast[1]);
        let [far, near] = ARMS.map(|[shoulder, elbow, wrist, _]| [shoulder, elbow, wrist]);
        give(&[&far, &near], &self.cast[2]);
    }

    /// Has it be seen through what hangs before it, or not.
    pub fn shade(&mut self, points: &[P; POINTS], is_seen: bool) {
        self.veil.set_visible(is_seen);
        if !is_seen {
            return;
        }
        let lines: [&[&[At]]; 3] = [
            &[&LEGS[0], &LEGS[1]],
            &[&[At::Hips, At::Chest, At::Neck]],
            &[&ARMS[0], &ARMS[1]],
        ];
        for (joints, shape) in lines.into_iter().zip(&self.upright) {
            self.path.clear();
            for joints in joints {
                start(&mut self.path, points[joints[0] as usize]);
                joints[1..].iter().for_each(|&joint| line(&mut self.path, points[joint as usize]));
            }
            self.path.give_to(shape);
        }
        let skull = points[At::Head as usize].lerp(points[At::Crown as usize], 0.55) * PX;
        self.upright[3].set_position(skull.x, skull.y);
    }

    /// `sun` is where the light comes from, as a way on the screen.
    /// `fire` is how bright the lamp is.
    pub fn draw(&mut self, points: &[P; POINTS], scarf: &[Tail; 2], lamp: P, sun: P, fire: f32) {
        let at = |at: At| points[at as usize];
        let edge = sun * 1.9;
        let up = (at(At::Chest) - at(At::Hips)).unit();
        for (side, leg) in LEGS.into_iter().enumerate() {
            let [hip, knee, ankle, ball, toe] = leg.map(at);
            self.path.clear();
            self.tube.draw(&mut self.path, &[hip + up * 0.03, knee, ankle], LEG, 1.0, 0.2);
            shoe(&mut self.path, knee, ankle, ball, toe);
            [&self.far_leg, &self.near_leg][side].give(&self.path, edge);
        }
        for (side, arm) in ARMS.into_iter().enumerate() {
            let [shoulder, elbow, wrist, finger] = arm.map(at);
            self.path.clear();
            self.tube.draw(&mut self.path, &[shoulder, elbow, wrist], ARM, 1.0, 0.16);
            hand(&mut self.path, elbow, wrist, finger);
            [&self.far_arm, &self.near_arm][side].give(&self.path, edge);
        }
        // The shoulders are not on the line of the back.
        let shoulders = (at(At::LeftShoulder) + at(At::RightShoulder)) * 0.5;
        let neck = at(At::Neck).lerp(shoulders, 0.25);
        self.path.clear();
        self.tube.draw(&mut self.path, &[at(At::Hips) - up * 0.09, at(At::Chest), neck], TRUNK, -1.0, 0.3);
        self.trunk.give(&self.path, edge);

        let skull = at(At::Head).lerp(at(At::Crown), 0.55);
        let up = (at(At::Crown) - at(At::Neck)).unit();
        let ahead = up.side();
        let put = |x: f32, y: f32| skull + ahead * (x * 0.0104) + up * (y * 0.0104);
        self.path.clear();
        start(&mut self.path, put(HEAD[0], HEAD[1]));
        for [a, b, c, d, x, y] in FACE {
            curve(&mut self.path, put(a, b), put(c, d), put(x, y));
        }
        self.path.close();
        let throat = [at(At::Neck) - up * 0.05, skull - up * 0.02];
        self.tube.draw(&mut self.path, &throat, &[(0.0, 0.056, 0.062), (1.0, 0.044, 0.05)], -1.0, 0.0);
        self.head.give(&self.path, edge);

        for (nth, tail) in scarf.iter().enumerate() {
            let [whole, fold] = [2 * nth, 2 * nth + 1];
            self.path.clear();
            tail.outline(&mut self.path, 1.0);
            if nth == 1 {
                // Once around the neck.
                let round = at(At::Neck).lerp(at(At::Head), 0.35);
                let (one, other) = (round - ahead * 0.085 + up * 0.012, round + ahead * 0.088 - up * 0.022);
                self.tube.draw(&mut self.path, &[one, round - up * 0.02, other], &[(0.0, 0.042, 0.042), (1.0, 0.05, 0.05), (2.0, 0.04, 0.04)], 1.0, 0.3);
            }
            self.path.give_to(&self.tails[whole]);
            self.path.clear();
            tail.outline(&mut self.path, 0.42);
            self.path.give_to(&self.tails[fold]);
        }

        let hook = at(At::Hips) - up_of(points).side() * 0.12;
        for (nth, shape) in self.lamp.iter().enumerate() {
            self.path.clear();
            lantern(&mut self.path, hook, lamp, nth == 1);
            self.path.give_to(shape);
        }
        self.glow.set_position(lamp.x * PX, (lamp.y + 0.05) * PX).set_scale(0.8 + 0.5 * fire, 0.8 + 0.5 * fire).set_opacity(fire.min(1.0));
    }
}

/// The glass of the lamp, or the iron about it. It hangs from the hook to where it is.
fn lantern(path: &mut Path, hook: P, at: P, is_iron: bool) {
    let down = (at - hook).unit();
    let side = down.side();
    let put = |x: f32, y: f32| at + side * x + down * y;
    let mut block = |x: f32, top: f32, foot: f32, slant: f32| {
        start(path, put(-x + slant, top));
        line(path, put(x - slant, top));
        line(path, put(x, foot));
        line(path, put(-x, foot));
        path.close();
    };
    if !is_iron {
        return block(0.046, -0.002, 0.112, 0.004);
    }
    block(0.058, -0.030, 0.0, 0.026);
    block(0.056, 0.110, 0.128, 0.0);
    block(0.016, -0.046, -0.028, 0.004);
    for x in [-0.045, -0.002, 0.041] {
        start(path, put(x, 0.0));
        line(path, put(x + 0.007, 0.0));
        line(path, put(x + 0.007, 0.112));
        line(path, put(x, 0.112));
        path.close();
    }
    start(path, hook + side * 0.004);
    line(path, hook - side * 0.004);
    line(path, put(-0.004, -0.04));
    line(path, put(0.004, -0.04));
    path.close();
}

fn shoe(path: &mut Path, knee: P, ankle: P, ball: P, toe: P) {
    let shin = (ankle - knee).unit();
    let along = (ball - ankle).unit();
    // The sole is on the other side of the foot than the shin.
    let mut down = along.side();
    if down.dot(shin) < 0.0 {
        down = -down;
    }
    let tip = (toe - ball).unit();
    let mut sole = tip.side();
    if sole.dot(down) < 0.0 {
        sole = -sole;
    }
    let flat = (along * 0.72 + shin * -0.1 + down * -0.35).unit();
    let heel = ankle - flat * 0.062 + shin * 0.066;
    let front = toe + tip * 0.035;
    start(path, ankle - flat * 0.05 - shin * 0.03);
    curve(path, ankle - flat * 0.075 + shin * 0.02, heel - flat * 0.02 - shin * 0.01, heel + shin * 0.012);
    line(path, heel + flat * 0.05 + shin * 0.014);
    curve(path, ankle + along * 0.07 + down * 0.045, ball + down * 0.03 - along * 0.02, ball + sole * 0.036);
    line(path, front + sole * 0.026);
    curve(path, front + tip * 0.024 + sole * 0.01, front + tip * 0.01 - sole * 0.032, toe - sole * 0.034);
    curve(path, ball - down * 0.045 + along * 0.01, ankle + along * 0.06 - down * 0.055, ankle + flat * 0.046 - shin * 0.035);
    path.close();
}

fn hand(path: &mut Path, elbow: P, wrist: P, finger: P) {
    let along = (finger - wrist).unit();
    let arm = (wrist - elbow).unit();
    let across = along.side();
    let put = |x: f32, y: f32| wrist + along * x + across * y;
    start(path, wrist - arm * 0.03 + across * 0.026);
    curve(path, put(0.03, 0.036), put(0.07, 0.036), put(0.105, 0.022));
    curve(path, put(0.135, 0.014), put(0.135, -0.014), put(0.10, -0.022));
    curve(path, put(0.085, -0.026), put(0.075, -0.05), put(0.055, -0.05));
    curve(path, put(0.035, -0.045), put(0.015, -0.032), wrist - arm * 0.03 - across * 0.026);
    path.close();
}
