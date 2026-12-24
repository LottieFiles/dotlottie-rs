//! The runner: what it does next, and how that looks.

use emberline_core::{
    level::Thing,
    math::Vec3,
    moves::{Moves, Name},
};

use crate::{
    course::{Course, Flight},
    figure::{At, Blend, Figure, LEGS, POINTS},
    geo::{ease, mix, p, smooth, P},
    physics::{Physics, STEP},
};

pub const PULL: f32 = 15.0;
/// Metres in a second, to start with.
pub const FAST: f32 = 6.6;
/// And after it ran into something.
const SLOW: f32 = 3.7;
/// How fast the clip of running is as it was filmed.
const FILMED: f32 = 3.48;

#[derive(Clone, Copy, Debug, Default)]
pub struct Wish {
    pub jump: bool,
    pub duck: bool,
    /// Pressed right now.
    pub roll: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum State {
    /// Goes on as the clip does, and then runs.
    Clip(Name),
    Run,
    Air,
    Land,
    Duck,
    Roll,
    Fallen(f32),
    /// Fell off, and is to begin anew.
    Lost(f32),
    /// Is there, and stays.
    Stand,
}

/// What others are to see, hear or shake for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Told {
    Step(P),
    Jumps(P),
    Lands(P, f32),
    Rolls(P),
    Flips,
    Grabs(P),
    /// Ran into something and goes on, slower.
    Stumbles(P),
    /// Rolled as it landed, because that was asked for.
    Clean(P),
    Falls(P, f32),
    Rises,
    Lost,
    Again,
}

pub struct Runner {
    moves: Moves,
    blend: Blend,
    pub state: State,
    name: Name,
    /// Seconds into the move.
    time: f32,
    pub feet: P,
    pub speed: P,
    /// How fast it runs where nothing is in its way.
    pub fast: f32,
    /// It is to stand still.
    stops: bool,
    /// The figure as it was a step before, and is.
    seen: [Figure; 2],
    pub before: [P; POINTS],
    pub now: [P; POINTS],
    /// Seconds in the air, and until it lands.
    flown: f32,
    lands_in: f32,
    fell_from: f32,
    /// How long it was in the air as it began to turn over.
    flips: Option<f32>,
    /// Where a hand goes.
    hold: Option<P>,
    holds: f32,
    /// The edge that it pulls itself up on.
    grabs: Option<P>,
    /// How far the hips are lower than in the clip, and how fast that changes.
    dip: [f32; 2],
    /// For how long a jump that was asked for early is remembered.
    asked: f32,
    /// It is to jump, as soon as that gets it over what is ahead.
    waits: bool,
    /// It is to slide, as soon as it is there.
    slides: bool,
    /// It is to roll as it lands.
    rolls_on: bool,
    /// It ran off an edge, and did not jump.
    is_off: bool,
    stood: [bool; 2],
    /// Where a foot came down, and how far it is kept from where the clip has it.
    locks: [Option<f32>; 2],
    slips: [f32; 2],
    pub told: Vec<Told>,
}

impl Runner {
    pub fn new(at: P) -> Self {
        let moves = Moves::read(include_bytes!("../../moves/moves.bin"));
        let first = Figure::of(&moves.skeleton, &moves.all[Name::Start as usize].at(0.0));
        let points = first.flat(at);

        Self {
            blend: Blend::new(&moves),
            moves,
            state: State::Clip(Name::Start),
            name: Name::Start,
            time: 0.45,
            feet: at,
            speed: P::ZERO,
            fast: FAST,
            stops: false,
            seen: [first; 2],
            before: points,
            now: points,
            flown: 0.0,
            lands_in: 1.0,
            fell_from: at.y,
            flips: None,
            hold: None,
            holds: 0.0,
            grabs: None,
            dip: [0.0; 2],
            asked: 0.0,
            waits: false,
            slides: false,
            rolls_on: false,
            is_off: false,
            stood: [true; 2],
            locks: [None; 2],
            slips: [0.0; 2],
            told: Vec::new(),
        }
    }

    pub fn is_flying(&self) -> bool {
        self.state == State::Air
    }

    pub fn is_down(&self) -> bool {
        matches!(self.state, State::Fallen(_) | State::Lost(_))
    }

    pub fn is_flipping(&self) -> bool {
        self.flips.is_some()
    }

    /// How high it was as it left the ground.
    pub fn left_at(&self) -> f32 {
        self.fell_from
    }

    /// How long until it lands, if it does.
    pub fn lands_in(&self) -> f32 {
        self.lands_in
    }

    fn figure(&self, name: Name, time: f32) -> Figure {
        Figure::of(&self.moves.skeleton, &self.moves.all[name as usize].at(time))
    }

    /// Goes on to another move, from how it is seen now.
    fn go(&mut self, state: State, name: Name, time: f32) {
        let next = [self.figure(name, time), self.figure(name, time + STEP)];
        let [before, now] = &self.seen;
        self.blend.begin([before, now], [&next[0], &next[1]], STEP);
        (self.state, self.name, self.time) = (state, name, time);
    }

    /// The moment of a move that is most like now.
    fn like(&self, name: Name, from: f32, to: f32) -> f32 {
        let now = &self.seen[1];
        let count = ((to - from) * 40.0) as usize;
        let times = (0..=count).map(|nth| from + nth as f32 / 40.0);
        let far = |time: f32| {
            let next = self.figure(name, time + STEP);
            // How it moves counts as well as how it is.
            let first = self.figure(name, time);
            let ahead = self.seen[1].at.iter().zip(&self.seen[0].at).zip(next.at.iter().zip(&first.at));
            let speeds: f32 = ahead.map(|((a, b), (c, d))| (*a - *b - (*c - *d)).dot(*a - *b - (*c - *d))).sum();

            now.apart(&next) + speeds * 40.0
        };

        times.min_by(|one, other| far(*one).total_cmp(&far(*other))).unwrap_or(from)
    }

    fn run(&mut self) {
        let round = self.moves.all[Name::Run as usize].seconds();
        let time = self.like(Name::Run, 0.0, round);
        self.go(State::Run, Name::Run, time);
    }

    pub fn begin_at(&mut self, at: P) {
        self.feet = at;
        self.speed = P::ZERO;
        (self.asked, self.waits, self.slides, self.stops) = (0.0, false, false, false);
        (self.flips, self.grabs, self.hold, self.dip) = (None, None, None, [0.0; 2]);
        self.seen = [self.figure(Name::Start, 0.45); 2];
        self.go(State::Clip(Name::Start), Name::Start, 0.45);
        self.now = self.seen[1].flat(at);
        self.before = self.now;
        self.told.push(Told::Again);
    }

    /// Comes to a stand in a few metres.
    pub fn stop(&mut self) {
        self.stops = true;
    }

    /// The lamp is out, and it falls over as it runs.
    pub fn drops(&mut self, physics: &mut Physics) {
        if !self.is_down() {
            self.falls_over(physics, p(self.speed.x * 0.1, -0.6), 2.5);
        }
    }

    /// Jumps as high as it has to.
    fn jump(&mut self, course: &Course, physics: &Physics) {
        let P { x: along, y: up } = best_jump(course, physics, self.feet, self.speed.x)
            .or_else(|| any_jump(course, physics, self.feet, self.speed.x))
            .unwrap_or(p(self.speed.x.max(3.4), 6.0));
        let over = course.next_solid(self.feet.x).filter(|([left, _, top, foot], thing)| {
            *thing != Thing::Pipe && left - self.feet.x < 3.0 && *foot > self.feet.y - 0.2 && *top > self.feet.y - 1.6
        });
        self.hold = over.map(|([left, right, top, _], _)| p((left + 0.3).min((left + right) * 0.5), top));
        self.holds = 0.0;
        self.speed = p(along, -up);
        let name = if over.is_some() || up < 4.9 { Name::Jump } else { Name::Leap };
        self.fly(name, 0.07);
        self.told.push(Told::Jumps(self.feet));
    }

    /// Whether what is right ahead is low enough to get over with both hands.
    fn climbs(&self, course: &Course) -> bool {
        course.next_solid(self.feet.x).is_some_and(|([left, _, top, foot], _)| {
            left - self.feet.x < 0.6 && self.feet.y - top < 1.5 && foot > self.feet.y - 0.3
        })
    }

    /// Is in the air from now on.
    fn fly(&mut self, name: Name, early: f32) {
        let flight = self.moves.all[name as usize].flight.map_or(0.0, |[off, _]| off);
        self.go(State::Air, name, (flight - early).max(0.0));
        (self.flown, self.lands_in) = (0.0, 0.0);
        self.fell_from = self.feet.y;
        self.flips = None;
        self.grabs = None;
        self.asked = 0.0;
        (self.waits, self.slides, self.rolls_on, self.is_off) = (false, false, false, false);
    }

    /// Runs into something, and goes on.
    fn stumble(&mut self) {
        if self.speed.x > SLOW + 0.5 {
            self.told.push(Told::Stumbles(self.feet));
            self.dip[1] += 2.4;
        }
        self.speed.x = self.speed.x.clamp(2.6, SLOW);
    }

    fn falls_over(&mut self, physics: &mut Physics, push: P, spin: f32) {
        self.told.push(Told::Falls(self.feet, self.speed.length()));
        physics.drop_doll(&self.before, &self.now, push, spin);
        self.state = State::Fallen(0.0);
    }

    pub fn step(&mut self, wish: Wish, course: &Course, physics: &mut Physics) {
        let wish = if self.stops { Wish::default() } else { wish };
        // A roll is over before it jumps, so that long it is remembered.
        let waits = if self.state == State::Roll { 0.0 } else { STEP };
        self.asked = if wish.jump { 0.24 } else { self.asked - waits };
        self.before = self.now;
        match self.state {
            State::Fallen(since) => self.lie(since + STEP, course, physics),
            State::Lost(since) => {
                self.state = State::Lost(since + STEP);
                if let Some((points, _)) = physics.doll() {
                    self.now = points;
                } else {
                    self.speed.y += PULL * STEP;
                    self.now.iter_mut().for_each(|point| *point += self.speed * STEP);
                }
            }
            State::Air => self.soar(wish, course, physics),
            _ => self.stride(wish, course, physics),
        }
        if !self.is_down() {
            self.pose(course, physics);
            physics.move_runner(&self.now);
        }
    }

    /// On the ground.
    fn stride(&mut self, wish: Wish, course: &Course, physics: &mut Physics) {
        let [clip_now, clip_next] = [self.time, self.time + STEP].map(|time| self.moves.all[self.name as usize].at(time).hips.x);
        let length = self.moves.all[self.name as usize].seconds();
        let filmed = (clip_next - clip_now) / STEP;
        let rate = match self.state {
            State::Clip(_) => {
                let rate = if self.name == Name::Rise { 1.25 } else { 1.35 };
                ease(&mut self.speed.x, filmed * rate, 14.0, STEP);
                rate
            }
            State::Stand => {
                ease(&mut self.speed.x, 0.0, 9.0, STEP);
                0.0
            }
            State::Run => {
                ease(&mut self.speed.x, if self.stops { 0.0 } else { self.fast }, if self.stops { 2.4 } else { 1.9 }, STEP);
                self.speed.x / (FILMED * self.stretch())
            }
            State::Land => {
                ease(&mut self.speed.x, self.fast * 0.96, 2.0, STEP);
                1.5
            }
            State::Duck => {
                ease(&mut self.speed.x, self.fast * 0.97, 3.0, STEP);
                1.35
            }
            _ => {
                ease(&mut self.speed.x, self.fast * 0.94, 3.0, STEP);
                1.55
            }
        };
        self.time += rate * STEP;
        self.feet.x += self.speed.x * STEP;

        let is_low = matches!(self.state, State::Duck | State::Roll);
        if course.is_blocked(self.feet.x + 0.12, self.feet.y, if is_low { 1.05 } else { 1.55 }) {
            // It gets over or under by itself, only that costs it its speed.
            if self.climbs(course) {
                self.feet.x -= self.speed.x * STEP;
                self.stumble();
                return self.jump(course, physics);
            }
            if !is_low && !course.is_blocked(self.feet.x + 0.12, self.feet.y, 1.05) {
                self.stumble();
                return self.go(State::Duck, Name::Duck, 0.1);
            }
            let spin = if course.is_blocked(self.feet.x + 0.12, self.feet.y, 0.8) { 5.0 } else { -4.0 };
            self.feet.x -= 0.05;
            return self.falls_over(physics, p(-self.speed.x * 0.45, -1.6), spin);
        }
        match course.floor(self.feet.x, self.feet.y, physics) {
            Some(floor) if floor < self.feet.y + 0.3 => {
                let was = self.feet.y;
                ease(&mut self.feet.y, floor, 22.0, STEP);
                self.speed.y = (self.feet.y - was) / STEP;
            }
            _ => {
                self.speed.y = 0.0;
                let asked = if self.waits { 0.1 } else { self.asked };
                self.fly(Name::Jump, -0.12);
                (self.asked, self.is_off) = (asked, true);
                return;
            }
        }
        self.speed.y = 0.0;
        for roof in &course.roofs {
            if let Some(bridge) = roof.bridge.as_ref().filter(|bridge| (bridge.ends[0].x..bridge.ends[1].x).contains(&self.feet.x)) {
                let stands = self.moves.all[self.name as usize].stands_at(self.time);
                // It comes down with each step.
                let weight = if stands == [false; 2] { 0.0 } else { 1.9 };
                physics.press(bridge, self.feet.x, weight * PULL * STEP);
            }
        }

        if matches!(self.state, State::Clip(Name::Rise)) {
            if self.time >= length - 0.12 {
                self.go(State::Clip(Name::Start), Name::Start, 0.42);
            }
            return;
        }
        if (self.asked > 0.0 || self.waits) && self.state != State::Roll {
            // Too early to get over what is ahead: it crouches, and jumps where it does.
            let is_new = self.asked > 0.0 && !self.waits;
            let near = hazard(course, self.feet) - self.feet.x;
            let speed = self.speed.x.max(3.4);
            let is_near = near < speed * 0.62;
            let jump = best_jump(course, physics, self.feet, self.speed.x);
            let jump = jump.or_else(|| any_jump(course, physics, self.feet, self.speed.x).filter(|_| !is_near));
            if jump.is_some() || near < 0.1 + speed * 0.04 {
                return self.jump(course, physics);
            }
            self.waits = true;
            if is_new {
                self.dip[1] += 2.2;
            }
        }
        // Down is remembered in the same way.
        if self.slides || wish.roll || wish.duck {
            let is_ahead = self.pipe_within(course, self.speed.x.max(3.4) * 0.75);
            self.slides = is_ahead && !self.waits;
        }
        let is_under = course.next_solid(self.feet.x - 0.5).is_some_and(|([left, _, _, foot], _)| foot < self.feet.y - 0.5 && left < self.feet.x + 0.6);
        match self.state {
            State::Run | State::Land if self.slides && self.pipe_within(course, 1.5) => {
                self.slides = false;
                self.go(State::Duck, Name::Duck, 0.1);
            }
            State::Run | State::Land if wish.roll && !self.slides && hazard(course, self.feet) - self.feet.x > 1.0 => self.roll(0.0),
            State::Duck if self.time >= length - 0.05 => {
                if is_under {
                    self.go(State::Duck, Name::Duck, 0.2);
                } else {
                    self.run();
                }
            }
            State::Run if self.stops && self.speed.x < 1.5 => self.go(State::Stand, Name::Start, 0.0),
            State::Duck | State::Run | State::Stand => {}
            State::Land => {
                let [_, on] = self.moves.all[self.name as usize].flight.unwrap_or([0.0; 2]);
                if self.time >= (on + 0.26).min(length - 0.03) {
                    self.run();
                }
            }
            State::Roll if is_under && self.time >= length - 0.05 => self.go(State::Duck, Name::Duck, 0.2),
            _ if self.time >= length - 0.05 => self.run(),
            _ => {}
        }
    }

    fn pipe_within(&self, course: &Course, far: f32) -> bool {
        course.next_solid(self.feet.x).is_some_and(|([left, _, _, foot], _)| foot < self.feet.y - 0.5 && left < self.feet.x + far)
    }

    fn roll(&mut self, from: f32) {
        self.go(State::Roll, Name::Roll, from);
        self.told.push(Told::Rolls(self.feet));
    }

    /// In the air.
    fn soar(&mut self, wish: Wish, course: &Course, physics: &mut Physics) {
        self.flown += STEP;
        self.lands_in = match course.fly(self.feet, self.speed, PULL, physics) {
            Flight::Lands { after, .. } | Flight::Hits { after } => after,
            Flight::Falls => 1.6,
        };
        let was = self.feet;
        self.speed.y += PULL * STEP;
        self.feet += self.speed * STEP;
        // A moment after the edge is still in time.
        if self.is_off && self.flown < 0.16 && self.asked > 0.0 && self.lands_in > 0.25 {
            return self.jump(course, physics);
        }
        self.rolls_on |= wish.roll;
        if wish.jump && self.lands_in <= 0.44 {
            // Too late to turn over, so it is for when it is down.
            self.asked = self.lands_in + 0.12;
        }
        if wish.jump && self.flips.is_none() && self.lands_in > 0.44 && self.flown > 0.08 {
            self.asked = 0.0;
            self.flips = Some(self.flown);
            self.hold = None;
            if self.name != Name::Jump {
                let [off, on] = self.moves.all[Name::Jump as usize].flight.unwrap_or([0.0; 2]);
                self.go(State::Air, Name::Jump, mix(off, on, 0.3));
            }
            self.told.push(Told::Flips);
        }

        // The clip is as far as the flight is.
        let [off, on] = self.moves.all[self.name as usize].flight.unwrap_or([0.0, 1.0]);
        let left = (on - self.time).max(0.0);
        self.time += left / self.lands_in.max(STEP) * STEP;
        self.time = self.time.max(off - 0.07).min(on);

        if course.is_blocked(self.feet.x + 0.1, self.feet.y, 1.1) {
            self.feet = was;
            if let Some(ledge) = course.ledge(self.feet.x + 0.12, self.feet.y) {
                if self.flips.take().is_some() {
                    self.go(State::Air, self.name, self.time);
                }
                // A little late, so it pulls itself up on its hands.
                if self.grabs.is_none() {
                    self.told.push(Told::Grabs(ledge));
                }
                self.grabs = Some(ledge);
                self.hold = Some(ledge + p(0.1, 0.0));
                self.feet.y -= 3.6 * STEP;
                self.speed = p((self.speed.x * 0.97).max(2.8), -2.7);
                return;
            }
            let floor = course.floor(self.feet.x, self.feet.y, physics);
            if floor.is_some_and(|floor| floor - self.feet.y < 3.2) {
                // Jumped where it had to duck: it drops, and goes under.
                self.stumble();
                self.speed = p(0.0, self.speed.y.max(0.0));
                if self.flips.take().is_some() {
                    self.go(State::Air, self.name, self.time);
                }
                return;
            }
            return self.falls_over(physics, p(-self.speed.x * 0.75, -0.5), 3.0);
        }
        if self.speed.y > 0.0 {
            if let Some(floor) = course.floor(self.feet.x, was.y, physics).filter(|floor| self.feet.y >= *floor) {
                let fell = floor - self.fell_from;
                let hard = self.speed.y;
                self.feet.y = floor;
                self.speed.y = 0.0;
                self.told.push(Told::Lands(self.feet, hard));
                self.dip[1] += (hard * 0.40).min(3.6);
                if let Some(bridge) = course.roofs.iter().filter_map(|roof| roof.bridge.as_ref()).find(|bridge| (bridge.ends[0].x..bridge.ends[1].x).contains(&self.feet.x)) {
                    physics.press(bridge, self.feet.x, hard * 0.9);
                }
                let turned = self.flips.is_none() || self.flipped() > 0.8;
                self.flips = None;
                if !turned {
                    return self.falls_over(physics, P::ZERO, 6.0);
                }
                let is_asked = wish.duck || self.rolls_on;
                if fell > 2.2 || is_asked {
                    if fell > 1.0 && is_asked {
                        self.told.push(Told::Clean(self.feet));
                    } else if fell > 2.2 {
                        self.speed.x = self.speed.x.min(4.6);
                    }
                    self.rolls_on = false;
                    // What was asked for as it came down is for after it.
                    return self.roll(0.12);
                }
                self.state = State::Land;
                self.time = on;
                return;
            }
        }
        let lowest = course.roofs.iter().find(|roof| roof.right() > self.feet.x).map_or(0.0, |roof| roof.at.y);
        if self.feet.y > lowest + 7.0 {
            self.is_lost();
        }
    }

    fn is_lost(&mut self) {
        self.state = State::Lost(0.0);
        self.told.push(Told::Lost);
    }

    /// How much of the turn in the air is done, from 0 to 1.
    fn flipped(&self) -> f32 {
        let since = self.flown - self.flips.unwrap_or(0.0);

        since / (since + self.lands_in).max(0.1)
    }

    /// Fallen over, until it lies still.
    fn lie(&mut self, since: f32, course: &Course, physics: &mut Physics) {
        self.state = State::Fallen(since);
        let Some((points, speed)) = physics.doll() else { return self.is_lost() };
        self.now = points;
        let hips = points[At::Hips as usize];
        let floor = course.floor(hips.x, hips.y - 0.2, physics);
        self.feet = p(hips.x, floor.unwrap_or(hips.y));
        self.speed = speed;
        let lowest = course.roofs.iter().find(|roof| roof.right() > hips.x).map_or(0.0, |roof| roof.at.y);
        if hips.y > lowest + 6.0 {
            return self.is_lost();
        }
        let is_still = speed.length() < 0.5 && since > 0.7 || since > 2.4;
        // It may hang over an edge, a little too high to lie. It is not left there.
        let reach = if since > 2.0 { 1.6 } else { 0.7 };
        if since > 5.0 {
            return self.is_lost();
        }
        if is_still && floor.is_some_and(|floor| floor - hips.y < reach) {
            // On from how it lies, as a figure of its own.
            let figure = |points: &[P; POINTS]| {
                let hips = points[0];
                let at = points.map(|point| Vec3::new(point.x - hips.x, hips.y - point.y, 0.0));

                Figure { hips: self.feet.y - hips.y, at }
            };
            self.seen = [figure(&self.before), figure(&self.now)];
            physics.take_doll();
            self.speed = P::ZERO;
            self.go(State::Clip(Name::Rise), Name::Rise, 0.0);
            self.told.push(Told::Rises);
        }
    }

    /// How much longer a step is than it was filmed.
    fn stretch(&self) -> f32 {
        mix(0.8, 1.3, smooth(1.5, 6.5, self.speed.x))
    }

    /// Puts together what is seen of it.
    fn pose(&mut self, course: &Course, physics: &Physics) {
        let mut figure = self.figure(self.name, self.time);
        let moves = &self.moves.all[self.name as usize];
        if self.state == State::Air {
            // The clip leaves the ground as well. Here it is the feet that do.
            let [off, on] = moves.flight.unwrap_or([0.0, 1.0]);
            let t = ((self.time - off) / (on - off)).clamp(0.0, 1.0);
            let hips = |time: f32| moves.at(time).hips.y;
            figure.hips -= (hips((off + on) * 0.5) - (hips(off) + hips(on)) * 0.5) * 4.0 * t * (1.0 - t);
        }
        if self.state == State::Run {
            let by = self.stretch();
            for (side, leg) in LEGS.into_iter().enumerate() {
                let ankle = figure.point(leg[2]);
                figure.step(side, Vec3::new(ankle.x * by, ankle.y, ankle.z));
            }
            lean(&mut figure, 0.12 * smooth(2.0, 6.5, self.speed.x));
        }
        self.blend.put(&mut figure, STEP);
        // A spring that is soft enough to be seen, and stiff enough not to swing back.
        let [low, fast] = &mut self.dip;
        *fast += (-*low * 190.0 - *fast * 24.0) * STEP;
        *low = (*low + *fast * STEP).clamp(-0.02, 0.34);
        let low = if matches!(self.state, State::Air | State::Roll) { 0.0 } else { *low };
        figure.hips -= low;
        lean(&mut figure, low * 0.9);

        if self.state == State::Air {
            if let Some(hold) = self.hold {
                // Both hands on it for as long as it is within reach.
                let hips = self.feet + p(0.0, -figure.hips);
                let far = hold.x - hips.x;
                let is_near = (-0.15..0.62).contains(&far) && hold.y - hips.y < 0.75 && hips.y - hold.y < 0.75;
                ease(&mut self.holds, if is_near { 1.0 } else { 0.0 }, 11.0, STEP);
                for side in 0..2 {
                    let at = hold - hips + p(0.12 * side as f32, -0.05);
                    let z = if side == 0 { -0.12 } else { 0.12 };
                    figure.hold(side, Vec3::new(at.x, -at.y, z), self.holds);
                }
            }
            if self.flips.is_some() {
                let t = smooth(0.0, 0.94, self.flipped());
                let about = figure.point(At::Hips).lerp(figure.point(At::Chest), 0.45);
                figure.turn(about, t * std::f32::consts::TAU);
            }
        } else if self.state != State::Roll {
            // On a bridge or a step each foot is where the ground is, and stays where it came down.
            let stands = moves.stands_at(self.time);
            for (side, leg) in LEGS.into_iter().enumerate() {
                let (ankle, ball) = (figure.point(leg[2]), figure.point(leg[3]).x);
                let at = self.feet.x + ball;
                if stands[side] {
                    let lock = *self.locks[side].get_or_insert(at + self.slips[side]);
                    self.slips[side] = (lock - at).clamp(-0.32, 0.32);
                } else {
                    self.locks[side] = None;
                    ease(&mut self.slips[side], 0.0, 16.0, STEP);
                }
                let floor = course.floor(at, self.feet.y, physics).filter(|floor| (floor - self.feet.y).abs() < 0.3);
                let up = floor.map_or(0.0, |floor| self.feet.y - floor) + low;
                figure.step(side, Vec3::new(ankle.x + self.slips[side], ankle.y + up, ankle.z));
            }
        }
        if matches!(self.state, State::Air | State::Roll) {
            (self.locks, self.slips) = ([None; 2], [0.0; 2]);
        }
        let stands = moves.stands_at(self.time);
        if !matches!(self.state, State::Air | State::Roll) {
            for (side, leg) in LEGS.into_iter().enumerate() {
                if stands[side] && !self.stood[side] {
                    self.told.push(Told::Step(self.feet + p(figure.point(leg[3]).x, 0.0)));
                }
            }
        }
        self.stood = stands;
        let points = figure.flat(self.feet);
        if points.iter().all(|point| point.is_sound()) {
            self.now = points;
        }
        self.seen = [self.seen[1], figure];
    }
}

/// Where the next thing is that it does not get past by running on.
fn hazard(course: &Course, feet: P) -> f32 {
    let low = course.next_solid(feet.x).filter(|([left, _, _, foot], _)| *foot > feet.y - 0.5 && *left > feet.x);
    let edge = course.next_edge(feet.x).unwrap_or(f32::MAX);

    low.map_or(edge, |([left, ..], _)| edge.min(left))
}

/// How fast it goes ahead and up in a jump, the least that is `is_well`. One who was slowed down
/// leaps as far as another, or there would be no way over a street.
fn find_jump(course: &Course, physics: &Physics, feet: P, speed: f32, is_well: impl Fn(P) -> bool) -> Option<P> {
    let speed = speed.max(3.4);
    let alongs = (0..5).map(|nth| speed + 0.7 * nth as f32).filter(|along| *along <= speed.max(FAST + 0.3));

    alongs.flat_map(|along| (0..=15).map(move |nth| p(along, 4.4 + 0.26 * nth as f32))).find(|jump| {
        matches!(course.fly(feet, p(jump.x, -jump.y), PULL, physics), Flight::Lands { at, .. } if is_well(at))
    })
}

/// A jump that comes down on something.
fn any_jump(course: &Course, physics: &Physics, feet: P, speed: f32) -> Option<P> {
    let edge = course.next_edge(feet.x).unwrap_or(f32::MAX);

    find_jump(course, physics, feet, speed, |at| at.x > edge || at.x + 0.5 < edge)
}

/// One that gets over what is ahead, and leaves time for what comes after.
pub fn best_jump(course: &Course, physics: &Physics, feet: P, speed: f32) -> Option<P> {
    let speed = speed.max(3.4);
    let soon = feet.x + speed * 0.62;
    let edge = course.next_edge(feet.x).filter(|edge| *edge < soon);
    let is_well = |at: P| {
        // Not on the very edge, nor back down before what it jumps over.
        let is_wide = course.floor(at.x - 0.45, at.y, physics).is_some_and(|floor| (floor - at.y).abs() < 0.4);
        let is_over = course.next_solid(feet.x).is_none_or(|([left, right, top, foot], _)| {
            left > soon.max(feet.x + 3.4) || at.x > right || (at.y - top).abs() < 0.1 || foot < feet.y - 0.5
        });
        let is_across = edge.is_none_or(|edge| at.x > edge);
        let next = course.next_solid(at.x).filter(|([left, _, _, foot], _)| *left > at.x && *foot > at.y - 1.6);
        let is_free = course.next_edge(at.x).is_none_or(|edge| edge - at.x > speed * 0.28)
            && next.is_none_or(|([left, ..], _)| left - at.x > speed * 0.2);

        is_wide && is_over && is_across && is_free
    };

    find_jump(course, physics, feet, speed, is_well)
}

/// Bends all above the hips forward.
fn lean(figure: &mut Figure, radians: f32) {
    let (sin, cos) = radians.sin_cos();
    let is_leg = |nth: usize| LEGS.iter().flatten().any(|&at| at as usize == nth);
    for (nth, point) in figure.at.iter_mut().enumerate().filter(|(nth, _)| !is_leg(*nth)) {
        if nth != At::Hips as usize {
            let Vec3 { x, y, z } = *point;
            *point = Vec3::new(x * cos + y * sin, y * cos - x * sin, z);
        }
    }
}
