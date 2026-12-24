//! Emberline: runs over the roofs of an old city, from dusk to dawn, to light its beacons.
//!
//! Up, space, or a tap jumps, and once more in the air turns over. Down, or a swipe down, slides
//! and rolls. The dark is behind: each lantern that is lit keeps it away for a while.

mod beacon;
mod body;
mod cloth;
mod course;
mod dark;
mod dress;
mod dust;
mod figure;
mod geo;
mod glow;
mod hue;
mod light;
mod map;
mod physics;
mod pilot;
mod runner;
mod signs;
mod sound;
mod stops;
mod studio;
mod title;
mod view;

use dotlottie_script::*;
use emberline_core::level::{Hour, LEVELS};

use self::{
    beacon::Beacon,
    body::Body,
    cloth::{Swing, Tail},
    course::{Course, Flight},
    dark::Dark,
    dress::{Dress, Event as Seen},
    dust::Dust,
    figure::{At, POINTS},
    geo::{ease, p, smooth, P},
    hue::Hue,
    light::Light,
    map::{Map, COUNT},
    physics::{Look, Physics, STEP},
    pilot::Pilot,
    runner::{Runner, State, Told, Wish, PULL},
    signs::{Lesson, Room, Signs},
    sound::{Heard, Sounds},
    stops::stops,
    studio::Studio,
    title::Title,
    view::City,
};

/// Pixels of the stage in a metre.
pub const PX: f32 = 72.0;
/// Where a run begins.
const START: P = p(2.4, 0.0);

/// What goes on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    /// A level is chosen, and somebody shows how it is run.
    Title,
    Play,
    /// It ended before the beacon, so many seconds ago.
    Out(f32),
    /// The beacon is reached.
    Done(f32),
}

/// Fingers and the mouse: a tap or a swipe up jumps, a swipe down ducks and rolls.
#[derive(Default)]
struct Touch {
    from: Option<(u16, Point)>,
    /// How long it is down.
    since: f32,
    is_done: bool,
    is_low: bool,
}

impl Touch {
    fn wish(&mut self, delta: f32) -> Wish {
        // As far as a finger goes on purpose, on a phone held either way.
        let seen = viewport();
        let far = seen.width.min(seen.height) * 0.04;
        let mut wish = Wish::default();
        for pointer in pointers() {
            if pointer.pressed {
                self.from = Some((pointer.id, pointer.position));
                (self.is_done, self.is_low, self.since) = (false, false, 0.0);
            }
            let Some((_, from)) = self.from.filter(|(id, _)| *id == pointer.id) else { continue };
            let down = pointer.position.y - from.y;
            self.since += delta;
            // One that rests is no swipe, so the jump does not wait until it is lifted.
            let is_tap = pointer.released || self.since > 0.07 && down < far * 0.25;
            if !self.is_done && down > far {
                (self.is_done, self.is_low) = (true, true);
                wish.roll = true;
            } else if !self.is_done && (down < -far || is_tap) {
                self.is_done = true;
                wish.jump = true;
            }
            if !pointer.down {
                self.from = None;
                self.is_low = false;
            }
        }
        wish.duck = self.is_low;

        wish
    }
}

/// The outline of what is about all of them.
fn around(path: &mut Path, mut points: Vec<P>) {
    points.sort_by(|one, other| one.x.total_cmp(&other.x));
    let mut half = |points: &mut dyn Iterator<Item = P>, is_new: bool| {
        let mut kept: Vec<P> = Vec::new();
        for point in points {
            while let [.., a, b] = kept[..] {
                if (b - a).side().dot(point - b) > 0.0 {
                    break;
                }
                kept.pop();
            }
            kept.push(point);
        }
        for (nth, at) in kept.iter().enumerate() {
            if is_new && nth == 0 {
                path.move_to(at.x * PX, at.y * PX);
            } else {
                path.line_to(at.x * PX, at.y * PX);
            }
        }
    };
    half(&mut points.iter().copied(), true);
    half(&mut points.iter().rev().copied(), false);
    path.close();
}

struct Emberline {
    stage: Size,
    world: Group,
    studio: Studio,
    city: City,
    ground: Group,
    clip: Shape,
    /// What the crates keep the sun from.
    shade: Shape,
    body: Body,
    dress: Dress,
    dust: Dust,
    dark: Dark,
    beacon: Beacon,
    title: Title,
    map: Map,
    signs: Signs,
    sounds: Sounds,
    course: Course,
    physics: Physics,
    runner: Runner,
    touch: Touch,
    is_touch: bool,
    wished: Wish,
    scarf: [Tail; 2],
    lamp: Swing,

    scene: Scene,
    /// Which level it is, and how many flames each has: 0 where its beacon is not lit.
    level: usize,
    won: [u8; COUNT],
    hour: Hour,
    light: Light,
    /// How many lanterns are lit, and are there.
    lit: usize,
    lamps: usize,
    end: f32,
    stumbles: u32,
    /// How often each was done that has to be learned.
    learnt: [u8; 5],
    /// How bright the lamp is seen.
    fire: f32,
    /// How many lanterns were lit without a mishap, for how high they sound.
    streak: usize,

    time: f32,
    /// What is left of the last frame that was no whole step.
    left: f32,
    /// How fast time goes, and for how long it is to be slow yet.
    pace: f32,
    slow: f32,
    camera: P,
    shake: f32,
    zoom: f32,
    raise: f32,
    is_there: bool,
    /// How much of it is.
    there: f32,
    path: Path,
    /// Where an app keeps what was won, if it has that.
    save: Option<TextInput>,
    /// To see what goes on while it is made: a text of the manifest, if that has it.
    log: Option<TextInput>,
    says: String,
    /// The pilot plays, as somebody would.
    is_shown: bool,
}

impl Emberline {
    /// Goes to the first roof of a level.
    fn begin(&mut self, level: usize, scene: Scene) {
        self.level = level;
        self.scene = scene;
        let own = &LEVELS[level];
        if own.hour != self.hour {
            self.hour = own.hour;
            (self.is_there, self.there) = (false, 0.0);
            self.paint();
        }
        self.studio.want(level);
        self.physics = Physics::new();
        self.course = Course::new(own, self.course.next());
        self.course.build(-20.0, 30.0, &mut self.physics);
        self.dress.follow(&self.course);
        self.dress.told.clear();
        (self.end, self.lamps) = (self.course.end(), self.course.lamps());
        self.runner.begin_at(START);
        self.runner.fast = own.fast;
        self.runner.told.clear();
        let [neck, hips] = [At::Neck, At::Hips].map(|at| self.runner.now[at as usize]);
        self.scarf = scarf(neck);
        self.lamp = Swing::new(hips, 0.17);
        self.light = Light::new(own.drain);
        (self.lit, self.stumbles, self.streak) = (0, 0, 0);
        (self.wished, self.touch) = (Wish::default(), Touch::default());
        (self.left, self.pace, self.slow, self.shake) = (0.0, 1.0, 0.0, 0.0);
        self.camera = START + p(2.6, -1.5);
        self.dark.far = 7.0;
        self.dust.clear();
        self.beacon.clear();
        self.signs.close();
        self.title.close();
        if self.log.is_some() {
            self.says += &format!("Level {} {scene:?}\n", level + 1);
        }
        if scene == Scene::Play {
            self.signs.announce(own.name, &format!("{}   {} OF {COUNT}", map::hour(own.hour), level + 1));
        }
    }

    /// Gives all the colors of the hour.
    fn paint(&mut self) {
        let hue = Hue::of(self.hour);
        self.city.paint(hue);
        self.body.paint(hue);
        self.dress.paint(hue);
        self.dust.paint(hue);
        self.dark.paint(hue);
    }

    /// What somebody does with keys and fingers.
    fn hands(&mut self, delta: f32) {
        let any = |keys: &[Key]| keys.iter().copied().any(key_pressed);
        let is_jump = any(&[Key::Up, Key::Space, Key::W]);
        let is_roll = any(&[Key::Down, Key::S]);
        let is_low = [Key::Down, Key::S].into_iter().any(key_down);
        let is_away = any(&[Key::Escape, Key::Backspace, Key::M]);
        let step = i32::from(any(&[Key::Right, Key::D])) - i32::from(any(&[Key::Left, Key::A]));
        let tap = pointers().find(|pointer| pointer.pressed).map(|pointer| pointer.position);
        if tap.is_some() {
            self.is_touch = true;
        } else if is_jump || is_roll || step != 0 {
            self.is_touch = false;
        }
        let is_go = is_jump || any(&[Key::Enter]);
        let is_menu = is_away || tap.is_some_and(|at| self.signs.is_menu(at));
        match self.scene {
            Scene::Title => {
                let picked = tap.map(|at| self.map.pick(at));
                let chosen = match picked {
                    Some(Some(level)) => level,
                    _ => (self.level as i32 + step).clamp(0, COUNT as i32 - 1) as usize,
                };
                if chosen != self.level {
                    self.sounds.play(Heard::Tick, 0.5, None);
                    self.begin(chosen, Scene::Title);
                } else if is_go || picked.is_some() {
                    self.sounds.play(Heard::Whole, 0.5, None);
                    self.begin(chosen, Scene::Play);
                }
            }
            Scene::Play if is_menu => self.begin(self.level, Scene::Title),
            Scene::Play => {
                let touch = self.touch.wish(delta);
                let was = self.wished;
                self.wished = Wish { jump: was.jump || is_jump || touch.jump, duck: is_low || touch.duck, roll: was.roll || is_roll || touch.roll };
            }
            Scene::Out(since) if since > 0.3 && is_menu => self.begin(self.level, Scene::Title),
            Scene::Out(since) if since > 0.3 && (is_go || is_roll || tap.is_some()) => self.begin(self.level, Scene::Play),
            Scene::Done(since) if since > 1.7 && is_menu => self.begin(self.level, Scene::Title),
            Scene::Done(since) if since > 1.7 && (is_go || tap.is_some()) => {
                if self.level + 1 < COUNT {
                    self.begin(self.level + 1, Scene::Play);
                } else {
                    self.begin(0, Scene::Title);
                }
            }
            Scene::Out(_) | Scene::Done(_) => {}
        }
    }

    fn step(&mut self) {
        let is_piloted = self.scene == Scene::Title || self.scene == Scene::Play && self.is_shown;
        let wish = if is_piloted { Pilot.play(&self.runner, &self.course, &self.physics) } else { self.wished };
        self.wished = Wish { duck: self.wished.duck, ..Wish::default() };
        self.time += STEP;
        self.course.build(self.camera.x - 26.0, self.camera.x + 30.0, &mut self.physics);
        self.dress.follow(&self.course);
        self.runner.step(wish, &self.course, &mut self.physics);
        self.dress.step(&self.course, &self.runner.now, self.runner.speed, self.time, &mut self.physics);
        self.physics.step();
        self.physics.sweep();
        let knock = self.physics.knock(self.camera, 11.0);
        if knock > 1.1 {
            self.sounds.play(Heard::Knock, (0.12 * knock).min(0.7), None);
        }
        let points = self.runner.now;
        let at = |at: At| points[at as usize];
        if !self.runner.is_down() {
            for lit in self.course.light(at(At::Chest), at(At::Head), self.runner.is_flipping()) {
                self.sounds.play(Heard::Chime, 0.55, Some(self.streak % 8));
                self.streak += 1;
                self.lit += 1;
                self.light.catch(lit.is_whole);
                self.dust.spark(lit.at, 8, p(0.5, -0.6), 1.3);
                if lit.is_whole {
                    self.sounds.play(Heard::Whole, 0.4, None);
                    self.say("string lit");
                }
            }
        }
        for told in std::mem::take(&mut self.runner.told) {
            self.hear(told);
        }
        for seen in std::mem::take(&mut self.dress.told) {
            match seen {
                Seen::Broke(at) => {
                    self.slow = 0.28;
                    self.sounds.play(Heard::Glass, 0.9, None);
                    self.shake = self.shake.max(0.5);
                    self.dust.spark(at, 14, self.runner.speed * 0.5, 2.6);
                    self.light.add(0.05);
                }
                Seen::Flew(at) => {
                    self.sounds.play(Heard::Wings, 0.7, None);
                    for nth in 0..5 {
                        self.dust.leaf(at + p(0.3 * nth as f32, -0.2), p(1.0, -1.5));
                    }
                }
                Seen::Rustled => self.sounds.play(Heard::Flap, 0.6, None),
            }
        }
        self.go_on();

        let up = (at(At::Neck) - at(At::Chest)).unit();
        let air = p(-1.6, -0.3 + 0.5 * (self.time * 1.7).sin());
        let nape = at(At::Neck).lerp(at(At::Head), 0.3) - up.side() * 0.07;
        for (tail, out) in self.scarf.iter_mut().zip([0.5, 0.2]) {
            tail.step(nape, (-up.side() - up * out).unit(), air, self.time, STEP);
        }
        self.lamp.step(at(At::Hips) - up.side() * 0.12, air, STEP);
        let fire = if matches!(self.scene, Scene::Out(_)) { 0.0 } else { 0.28 + 0.72 * smooth(0.0, 0.7, self.light.left) };
        ease(&mut self.fire, fire, 5.0, STEP);
        // The brighter it is, the more it leaves behind.
        let every = 26 - (20.0 * self.light.left) as u32;
        if (self.time / STEP) as u32 % every == 0 && self.fire > 0.1 && self.runner.speed.length() > 2.0 {
            self.dust.spark(self.lamp.at + p(0.0, 0.05), 1, self.runner.speed * 0.25, 0.4);
        }
        if let Some(from) = self.beacon.sparks().filter(|_| (self.time / STEP) as u32 % 2 == 0) {
            self.dust.spark(from - p(0.0, 0.3), 1, p(0.2, -3.4), 1.6);
        }
        let half = p(self.stage.width, self.stage.height) * (0.5 / PX);
        self.dust.step(STEP, self.time, [self.camera, half], (at(At::Chest), self.runner.speed));
    }

    /// Whether it is still on, is over, or got there.
    fn go_on(&mut self) {
        let is_there = self.runner.feet.x > self.end - 3.4 && !self.runner.is_flying() && !self.runner.is_down();
        match &mut self.scene {
            Scene::Title => {
                self.light.left = 0.8;
                if is_there {
                    self.runner.stop();
                    self.scene = Scene::Title;
                }
                let is_over = matches!(self.runner.state, State::Lost(since) if since > 0.8) || self.runner.state == State::Stand;
                if is_over {
                    self.begin(self.level, Scene::Title);
                }
            }
            Scene::Play if self.runner.is_down() => self.goes_out(false),
            Scene::Play => {
                self.light.step();
                if self.light.is_out() {
                    self.runner.drops(&mut self.physics);
                    self.goes_out(true);
                } else if is_there {
                    self.runner.stop();
                    self.scene = Scene::Done(0.0);
                }
            }
            Scene::Out(since) => {
                *since += STEP;
                if *since > 0.55 && *since - STEP <= 0.55 {
                    let far = (self.end - self.runner.feet.x).max(1.0);
                    let hint = if self.is_touch { "TAP  run again" } else { "SPACE  run again        ESC  levels" };
                    let head = if self.light.is_out() { "The dark caught up" } else { "You fell" };
                    self.signs.show(head, &format!("{far:.0} m to the beacon,  {} of {} lanterns lit", self.lit, self.lamps), hint, None);
                }
            }
            Scene::Done(since) => {
                *since += STEP;
                let since = *since;
                if since > 0.75 && since - STEP <= 0.75 {
                    self.arrives();
                }
                if since > 1.7 && since - STEP <= 1.7 {
                    let flames = usize::from(self.won_now());
                    let is_last = self.level + 1 == COUNT;
                    let hint = match (self.is_touch, is_last) {
                        (true, false) => "TAP  next level",
                        (false, false) => "SPACE  next level        ESC  levels",
                        (true, true) => "TAP  levels",
                        (false, true) => "SPACE  levels",
                    };
                    let head = if is_last { "It is morning" } else { "The beacon burns" };
                    self.signs.show(head, &format!("{} of {} lanterns,  {}", self.lit, self.lamps, stumbles(self.stumbles)), hint, Some(flames));
                }
            }
        }
    }

    /// The run is over, by the dark or by a fall.
    fn goes_out(&mut self, is_dark: bool) {
        self.scene = Scene::Out(0.0);
        self.streak = 0;
        self.slow = 0.7;
        if is_dark {
            self.light.left = 0.0;
        } else {
            self.light.left = self.light.left.max(0.01);
        }
        self.sounds.play(Heard::Out, 0.8, None);
    }

    /// One flame for the beacon, one for most of the lanterns, and one for a run without a stumble.
    fn won_now(&self) -> u8 {
        1 + u8::from(self.lit * 10 >= self.lamps * 7) + u8::from(self.stumbles == 0)
    }

    /// Lights the beacon.
    fn arrives(&mut self) {
        let foot = p(self.end, self.runner.feet.y);
        let at = self.beacon.catch(foot);
        self.sounds.play(Heard::Beacon, 1.0, None);
        self.shake = 0.7;
        self.slow = 0.35;
        self.dust.spark(at, 60, p(0.0, -1.5), 5.0);
        self.won[self.level] = self.won[self.level].max(self.won_now());
        if let Some(save) = &self.save {
            save.set(&self.won.map(|won| char::from(b'0' + won)).iter().collect::<String>());
        }
    }

    /// Says a word next to the runner.
    fn say(&mut self, word: &str) {
        if self.scene == Scene::Play {
            self.signs.pop(self.runner.now[At::Head as usize] - p(0.2, 0.7), word);
        }
    }

    fn learns(&mut self, lesson: Lesson) {
        if self.scene == Scene::Play {
            let count = &mut self.learnt[lesson as usize];
            *count = count.saturating_add(1);
        }
    }

    /// What is to be done next, if that is not learned yet, and where it is said.
    fn lesson(&self) -> Option<(Lesson, P)> {
        let is_new = |lesson: Lesson| self.learnt[lesson as usize] < 2;
        let feet = self.runner.feet;
        if self.runner.is_flying() {
            let Flight::Lands { at, .. } = self.course.fly(feet, self.runner.speed, PULL, &self.physics) else { return None };
            let beside = feet + p(1.5, -2.0);
            if self.runner.lands_in() > 0.5 && self.level > 1 && is_new(Lesson::Flip) && !self.runner.is_flipping() {
                return Some((Lesson::Flip, beside));
            }

            return (at.y > self.runner.left_at() + 2.2 && is_new(Lesson::Roll)).then_some((Lesson::Roll, beside));
        }
        let near = 6.8;
        let gap = self.course.next_edge(feet.x).map(|edge| (edge - feet.x, Lesson::Gap, p(edge - 0.3, feet.y - 2.3)));
        let solid = self.course.next_solid(feet.x).map(|([left, right, top, foot], _)| {
            if foot < feet.y - 0.5 {
                (left - feet.x, Lesson::Duct, p(left - 0.9, feet.y - 2.2))
            } else {
                (left - feet.x, Lesson::Low, p((left + right) * 0.5, top - 1.3))
            }
        });
        let next = gap.into_iter().chain(solid).filter(|(far, ..)| (-0.4..near).contains(far)).min_by(|one, other| one.0.total_cmp(&other.0));

        next.filter(|(_, lesson, _)| is_new(*lesson)).map(|(_, lesson, at)| (lesson, at))
    }

    /// What it does is felt, and kicks up dust.
    fn hear(&mut self, told: Told) {
        match told {
            Told::Step(at) => {
                self.sounds.play(Heard::Step, 0.16 + 0.035 * self.runner.speed.x, None);
                self.dust.puff(at, 2, p(self.runner.speed.x * 0.12, -0.1), 0.42);
            }
            Told::Jumps(at) => {
                self.sounds.play(Heard::Jump, 0.45, None);
                self.dust.puff(at, 5, p(self.runner.speed.x * 0.2, 0.1), 0.75);
                let edge = self.course.next_edge(at.x).map_or(9.0, |edge| edge - at.x);
                self.learns(if edge < 2.5 { Lesson::Gap } else { Lesson::Low });
            }
            Told::Lands(at, hard) => {
                let hard = (hard / 11.0).clamp(0.2, 1.1);
                self.sounds.play(Heard::Land, 0.25 + 0.7 * hard, None);
                self.dust.puff(at, 3 + (6.0 * hard) as usize, p(self.runner.speed.x * 0.3, -0.1), 0.5 + 0.7 * hard);
                self.shake = self.shake.max(hard * hard * 0.8);
            }
            Told::Rolls(at) => {
                self.sounds.play(Heard::Roll, 0.7, None);
                self.learns(Lesson::Duct);
                self.dust.puff(at, 7, p(2.2, -0.2), 1.0);
            }
            Told::Grabs(at) => self.dust.puff(at, 4, p(-0.5, 0.1), 0.6),
            Told::Stumbles(at) => {
                self.stumbles += 1;
                self.streak = 0;
                self.sounds.play(Heard::Land, 0.7, None);
                self.sounds.play(Heard::Knock, 0.6, None);
                self.shake = self.shake.max(0.45);
                self.dust.puff(at, 6, p(0.6, -0.4), 0.9);
                self.say("stumble");
            }
            Told::Clean(_) => {
                self.learns(Lesson::Roll);
                self.say("clean roll");
            }
            Told::Falls(at, hard) => {
                self.sounds.play(Heard::Crash, 0.95, None);
                self.shake = self.shake.max((hard / 7.0).min(1.0));
                self.dust.puff(at - p(0.0, 0.6), 8, p(0.4, -0.3), 1.1);
            }
            Told::Flips => {
                self.sounds.play(Heard::Flip, 0.6, None);
                self.learns(Lesson::Flip);
                self.say("flip");
            }
            Told::Lost | Told::Again | Told::Rises => {}
        }
        if self.scene == Scene::Play {
            self.light.hear(&told);
        }
        if self.log.is_some() && !matches!(told, Told::Step(_)) {
            self.says += &format!("{:.2} {told:.1?} at {:.1} v {:.1} light {:.2}\n", self.time, self.runner.feet.x, self.runner.speed.x, self.light.left);
        }
    }

    fn draw(&mut self, t: f32) {
        let mut points = self.runner.before;
        for (point, now) in points.iter_mut().zip(&self.runner.now) {
            *point = point.lerp(*now, t);
        }
        self.scarf.iter_mut().for_each(|tail| tail.see(t));
        let flicker = 1.0 + 0.06 * (self.time * 13.0).sin() + 0.05 * (self.time * 21.0).sin();
        self.body.draw(&points, &self.scarf, self.lamp.see(t), p(0.62, -0.78), self.fire * flicker);
        self.cast(&points);
        self.body.shade(&points, self.dress.is_veiled(points[0].x));
        self.city.stand(&self.course, &self.physics, t, self.camera);
        self.dress.draw(&self.course, &self.physics, t, self.time, self.camera);
        self.dust.draw();
    }

    /// Lays the shadow on the roof: the sun is low, ahead and behind the city.
    fn cast(&mut self, points: &[P; POINTS]) {
        let hips = points[0];
        /// How far the front of a roof is seen below where it is run.
        const FRONT: f32 = 0.25;

        let on = self.course.roofs.iter().find(|roof| (roof.at.x - 3.0..roof.right() + 6.0).contains(&hips.x));
        self.ground.set_visible(on.is_some());
        let Some(roof) = on else { return };
        let floor = roof.at.y;
        self.path.clear();
        let (left, right) = (roof.at.x * PX, roof.right() * PX);
        self.path.move_to(left, (floor - 0.9) * PX).line_to(right, (floor - 0.9) * PX);
        self.path.line_to(right - 0.04 * PX, (floor + FRONT) * PX).line_to(left - 0.27 * PX, (floor + FRONT) * PX).close();
        self.path.give_to(&self.clip);
        self.body.cast(points, floor);
        self.path.clear();
        for loose in self.physics.loose.iter().flatten().filter(|loose| matches!(loose.look, Look::Crate(_))) {
            let at = loose.now.at;
            if !(roof.at.x..roof.right()).contains(&at.x) || at.y > floor || (at.x - hips.x).abs() > 14.0 {
                continue;
            }
            // Where its corners fall, those in front and those behind.
            let mut corners = Vec::with_capacity(8);
            for &corner in &loose.outline {
                let P { x, y } = loose.now.put(corner);
                let up = (floor - y).max(0.0);
                let lies = p(x - 3.24 * up, floor + 0.256 * up);
                corners.extend([lies, lies + p(0.07, -0.066)]);
            }
            around(&mut self.path, corners);
        }
        self.path.give_to(&self.shade);
    }

    fn look(&mut self, delta: f32) {
        let hips = self.runner.before[0].lerp(self.runner.now[0], self.left / STEP);
        let speed = self.runner.speed.x;
        // The faster it goes the more is to be seen of what comes.
        let zoom = match self.scene {
            Scene::Done(_) => 1.46,
            Scene::Out(_) => 1.36,
            _ => 1.40 - 0.13 * smooth(5.8, 8.6, self.runner.fast.min(speed.max(5.8))),
        };
        ease(&mut self.zoom, zoom, 2.4, delta);
        // The runner is at three tenths of what is seen, and comes to the middle at the end.
        let part = match self.scene {
            Scene::Done(_) => 0.04,
            Scene::Out(_) => 0.08,
            _ => 0.20,
        };
        let ahead = part * self.stage.width / (PX * self.zoom);
        self.camera.x += (hips.x + ahead - self.camera.x) * (1.0 - (-7.0 * delta).exp());
        if speed > 1.0 && !self.runner.is_down() {
            // It would lag behind one who runs.
            self.camera.x += speed * delta * self.pace * 0.9;
        }
        let down = if self.runner.is_flying() { 0.35 } else { 0.0 };
        // It does not go after one who falls between the houses.
        let near = self.course.roofs.iter().filter(|roof| roof.at.x < hips.x + 6.0 && roof.right() > hips.x - 6.0);
        let lowest = near.map(|roof| roof.at.y).fold(f32::MIN, f32::max);
        let y = self.runner.feet.y.min(if lowest > f32::MIN { lowest + 0.6 } else { f32::MAX }) - 1.45 + down;
        ease(&mut self.camera.y, y, 4.0, delta);
        ease(&mut self.shake, 0.0, 6.0, delta);
        // In a tall window all of it is a little lower, as there is more to see of the sky than of the streets.
        let seen = viewport();
        let lift = ((seen.height - self.stage.height) * 0.11).max(0.0);
        // Where something is written below, all is higher.
        let raise = if self.scene == Scene::Play { 0.0 } else { 0.075 * self.stage.height * Room::now(self.stage).large };
        ease(&mut self.raise, raise, 3.0, delta);
        let middle = p(self.stage.width * 0.5, self.stage.height * 0.56 + lift - self.raise);
        let shaken = p((self.time * 61.0).sin(), (self.time * 73.0 + 1.0).sin()) * (self.shake * 9.0);
        self.world.set_scale(self.zoom, self.zoom);
        let at = middle - self.camera * (PX * self.zoom) + shaken;
        self.world.set_position(at.x, at.y);
        self.city.see(self.stage, self.camera, lift, delta);

        let (far, rate) = match self.scene {
            Scene::Title => (14.0, 3.0),
            Scene::Play => (self.light.far(), 2.6),
            Scene::Out(since) => (if since > 0.25 { -14.0 } else { 1.0 }, 1.5),
            Scene::Done(since) => (if since > 0.75 { 30.0 } else { 9.0 }, 1.6),
        };
        self.dark.come(far, rate, delta);
        let half = p(seen.width, seen.height) * (0.5 / (PX * self.zoom));
        // The middle of what is seen, which is not where the camera is.
        let eye = self.camera + p(0.0, seen.y + seen.height * 0.5 - middle.y) * (1.0 / (PX * self.zoom));
        self.dark.draw(&mut self.path, eye, half, self.time, hips);
        self.beacon.draw(&mut self.path, delta * self.pace, self.time);
    }

    /// All that is written.
    fn write(&mut self, delta: f32) {
        self.title.see(delta, self.time, self.scene == Scene::Title, self.there);
        self.map.see(delta, self.time, self.scene == Scene::Title, self.level, &self.won, self.is_touch, &mut self.path);
        // The name of a level waits until it can be seen.
        let delta = if self.is_there { delta } else { 0.0 };
        if self.signs.catches(delta) {
            self.sounds.play(Heard::Chime, 0.8, Some(5));
        }
        let ask = if self.scene == Scene::Play { self.lesson() } else { None };
        self.signs.ask(ask, self.is_touch, delta, self.time);
        let (feet, long) = (self.runner.feet.x - START.x, (self.end - START.x).max(1.0));
        self.signs.see(delta, self.time, self.scene == Scene::Play, (self.lit, self.lamps), [(feet - self.dark.far) / long, feet / long]);
    }
}

fn stumbles(count: u32) -> String {
    match count {
        0 => "no stumble".into(),
        1 => "one stumble".into(),
        count => format!("{count} stumbles"),
    }
}

fn scarf(neck: P) -> [Tail; 2] {
    [Tail::new(neck, 15, 1.05, [0.07, 0.13], 0.4), Tail::new(neck, 13, 0.82, [0.075, 0.12], 2.1)]
}

impl Script for Emberline {
    fn init(stage: Size) -> Self {
        let world = Group::new();
        let [behind, crates, ground, before] = std::array::from_fn(|_| Group::new());
        let city = City::new(&behind, &crates, &before);
        let body = Body::new();
        let dress = Dress::new(&behind, &before);
        let beacon = Beacon::new();
        behind.add(&beacon.fire);
        before.add(&body.veil);
        let dust = Dust::new(&crates, &before);
        let dark = Dark::new();
        let clip = Shape::new();
        clip.fill(0xFFFF_FFFF);
        let shade = Shape::new();
        shade.fill(0x1C10_2EFF).set_opacity(0.5);
        ground.add(&shade).add(&body.shadow).set_clip(Some(&clip));
        body.shadow.set_opacity(0.55);
        world.add(&behind).add(&ground).add(&crates).add(&body.group).add(&before).add(&beacon.blaze).add(&dark.group);
        let over = Group::new();
        let above = Group::new();
        // What is said in the world is over the dark.
        root().add(&city.back).add(&world).add(&city.front).add(&beacon.flash).add(&over);
        let signs = Signs::new(stage, &over, &world);
        let title = Title::new(stage, &above);
        // It stays while the next hour loads, to choose on.
        let map = Map::new(stage, &above);
        root().add(&above);

        let physics = Physics::new();
        let course = Course::new(&LEVELS[0], 0);
        let runner = Runner::new(START);
        let neck = runner.now[At::Neck as usize];
        let hips = runner.now[At::Hips as usize];
        let save = TextInput::find("save");
        let mut won = [0; COUNT];
        for (won, saved) in won.iter_mut().zip(save.map(TextInput::get).unwrap_or_default().chars()) {
            *won = saved.to_digit(4).unwrap_or(0) as u8;
        }
        // The first that is not done yet.
        let level = won.iter().position(|won| *won == 0).unwrap_or(0);

        let mut own = Self {
            stage,
            world,
            studio: Studio::new(),
            city,
            ground,
            clip,
            shade,
            body,
            dress,
            dust,
            dark,
            beacon,
            title,
            map,
            signs,
            sounds: Sounds::new(),
            course,
            physics,
            runner,
            touch: Touch::default(),
            is_touch: Room::now(stage).large > 1.3,
            wished: Wish::default(),
            scarf: scarf(neck),
            lamp: Swing::new(hips, 0.17),
            scene: Scene::Title,
            level,
            won,
            hour: LEVELS[level].hour,
            light: Light::new(0.0),
            lit: 0,
            lamps: 0,
            end: 0.0,
            stumbles: 0,
            learnt: [0; 5],
            fire: 0.5,
            streak: 0,
            time: 0.0,
            left: 0.0,
            pace: 1.0,
            slow: 0.0,
            camera: START,
            shake: 0.0,
            zoom: 1.36,
            raise: 0.0,
            is_there: false,
            there: 0.0,
            path: Path::new(),
            save,
            log: TextInput::find("log"),
            says: String::new(),
            is_shown: false,
        };
        own.paint();
        own.begin(level, Scene::Title);

        own
    }

    fn update(&mut self, delta: f32) {
        // After the app was away there is nothing to catch up on.
        let delta = delta.clamp(0.0, 0.1);
        for sound in self.studio.step(delta, self.scene != Scene::Play || !self.is_there) {
            self.sounds.keep(sound);
        }
        self.city.hang(&self.studio);
        // How many seconds of the way are behind.
        let at = (self.runner.feet.x - START.x) / self.runner.fast;
        if self.is_there && self.studio.lacks(at) {
            (self.is_there, self.there) = (false, 0.0);
            self.title.close();
        }
        if !self.is_there {
            let there = self.studio.ready(at);
            self.is_there = there >= 1.0;
            // It never goes back.
            self.there = self.there.max(there);
            if !self.is_there {
                if self.scene == Scene::Title {
                    // A key that is hit now would be lost.
                    self.hands(delta);
                }
                return self.write(delta);
            }
        }
        let shown = NumberInput::find("shown").map_or(0, |shown| shown.get() as usize);
        if (1..=COUNT).contains(&shown) && !self.is_shown {
            self.is_shown = true;
            return self.begin(shown - 1, Scene::Play);
        }
        if let Some(skip) = NumberInput::find("skip").map(|skip| skip.get()).filter(|_| self.time == 0.0) {
            // To look at what comes later.
            for _ in 0..(skip / STEP) as usize {
                self.step();
                self.camera = self.runner.feet + p(3.5, -1.5);
            }
        }
        self.hands(delta);
        if !self.is_there {
            return;
        }
        self.slow -= delta;
        ease(&mut self.pace, if self.slow > 0.0 { 0.4 } else { 1.0 }, 14.0, delta);
        self.left += delta * self.pace;
        while self.left >= STEP {
            self.left -= STEP;
            self.step();
        }
        let near = if self.scene == Scene::Play { smooth(0.55, 0.08, self.light.left) } else { 0.0 };
        self.sounds.step(delta, self.runner.speed.length(), self.pace, near);
        self.look(delta);
        self.draw(self.left / STEP);
        self.write(delta);
        if self.log.is_some() {
            // For who plays by what is said here, and not by what is seen.
            let feet = self.runner.feet;
            let solid = self.course.next_solid(feet.x).map_or((99.0, 0.0), |([left, _, _, foot], _)| (left - feet.x, feet.y - foot));
            let edge = self.course.next_edge(feet.x).map_or(99.0, |edge| edge - feet.x);
            self.says += &format!("@ {:?} {edge:.2} {:.2} {:.2} {:.2} {}\n", self.scene, solid.0, solid.1, self.runner.speed.x, self.runner.is_flying());
        }
        let says = std::mem::take(&mut self.says);
        if let Some(log) = self.log.as_ref().filter(|_| !says.is_empty()) {
            log.set(&says);
        }
    }
}

const _: () = assert!(POINTS == 23);

export!(Emberline);
