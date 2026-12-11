//! Volley: a shooter that is nearly all script.
//!
//! Every bullet, enemy, spark and gem is moved, aimed, collided and culled
//! here, thousands a frame, and what flies is drawn as a few outlines
//! rebuilt each frame: all bullets of a colour are one shape. It is made to
//! load the script, and says how loaded it is: the counts are on screen,
//! with whatever the application sends as `perf:<text>`.
//!
//! Drag to fly; the ship fires itself. Left alone on the title, the ship
//! flies itself too. `stress:<wave>` holds the game at that wave with a
//! ship that cannot die, to measure a steady load, and has it say twice a
//! second how much is flying, as `load:<counts>`.

use dotlottie_script::prelude::*;
use std::f32::consts::{PI, TAU};

const SHOTS: usize = 256;
const HAIL: usize = 4096;
const FOES: usize = 160;
const SPARKS: usize = 2500;
const GEMS: usize = 256;
const STARS: usize = 90;

const DRONE: u8 = 0;
const SPINNER: u8 = 1;
const LANCER: u8 = 2;
const CARRIER: u8 = 3;
const KINDS: usize = 4;
/// How many of each kind there can be, how wide they are, what they take
/// and what they are worth.
const POOL: [usize; KINDS] = [96, 24, 24, 4];
const REACH: [f32; KINDS] = [20.0, 30.0, 26.0, 78.0];
const HULL: [f32; KINDS] = [2.0, 16.0, 9.0, 150.0];
const WORTH: [u32; KINDS] = [10, 60, 30, 600];
const DROPS: [usize; KINDS] = [1, 4, 2, 24];

/// A hail bullet that already passed close to the ship.
const GRAZED: u8 = 0x80;
/// The gems that raise the guns a level.
const LEVELS: [u32; 5] = [0, 10, 34, 80, 150];
const LOUDNESS: f32 = 0.3;

/// A crowd is drawn as this many shapes, one for each band down the
/// screen, and in each from the right to the left by these strips.
const BANDS: usize = 12;
const STRIPS: usize = 32;

/// Lists a crowd band by band down the screen, and in each band from the
/// right to the left, near enough. Returns where each band starts in the
/// list.
///
/// Thousands of small outlines in one shape are drawn far faster so. The
/// renderer goes over a tall shape a strip of rows at a time, and over all
/// of its outline for each strip: a shape no taller than a band is gone
/// over once. And it keeps what crosses a row sorted from the left, looking
/// for the place of a new piece from the left end: a piece left of all
/// before it is placed at once.
fn arrange(xs: &[f32], ys: &[f32], port: Rect, order: &mut Vec<u32>) -> [u32; BANDS + 1] {
    let place_of = |x: f32, y: f32| {
        let across = ((x - port.x) / port.width).clamp(0.0, 0.999);
        let down = ((y - port.y) / port.height).clamp(0.0, 0.999);
        (down * BANDS as f32) as usize * STRIPS + STRIPS - 1 - (across * STRIPS as f32) as usize
    };
    let mut starts = [0u32; BANDS * STRIPS + 1];
    for (&x, &y) in xs.iter().zip(ys) {
        starts[place_of(x, y) + 1] += 1;
    }
    for place in 0..BANDS * STRIPS {
        starts[place + 1] += starts[place];
    }
    let bands = std::array::from_fn(|band| starts[band * STRIPS]);
    order.clear();
    order.resize(xs.len(), 0);
    for (index, (&x, &y)) in xs.iter().zip(ys).enumerate() {
        let place = place_of(x, y);
        order[starts[place] as usize] = index as u32;
        starts[place] += 1;
    }
    bands
}

/// A crowd of things that fly straight: parallel lists, so that moving
/// them all is a few plain loops over numbers.
#[derive(Default)]
struct Flock {
    x: Vec<f32>,
    y: Vec<f32>,
    vx: Vec<f32>,
    vy: Vec<f32>,
    /// Seconds flown, or seconds left for what burns out.
    age: Vec<f32>,
    kind: Vec<u8>,
}

impl Flock {
    fn len(&self) -> usize {
        self.x.len()
    }

    fn push(&mut self, room: usize, at: (f32, f32), speed: (f32, f32), age: f32, kind: u8) {
        if self.len() < room {
            self.x.push(at.0);
            self.y.push(at.1);
            self.vx.push(speed.0);
            self.vy.push(speed.1);
            self.age.push(age);
            self.kind.push(kind);
        }
    }

    fn remove(&mut self, index: usize) {
        self.x.swap_remove(index);
        self.y.swap_remove(index);
        self.vx.swap_remove(index);
        self.vy.swap_remove(index);
        self.age.swap_remove(index);
        self.kind.swap_remove(index);
    }

    fn clear(&mut self) {
        self.x.clear();
        self.y.clear();
        self.vx.clear();
        self.vy.clear();
        self.age.clear();
        self.kind.clear();
    }

    fn fly(&mut self, dt: f32) {
        for (x, vx) in self.x.iter_mut().zip(&self.vx) {
            *x += vx * dt;
        }
        for (y, vy) in self.y.iter_mut().zip(&self.vy) {
            *y += vy * dt;
        }
    }

    /// Drops what left the box.
    fn keep_within(&mut self, left: f32, top: f32, right: f32, bottom: f32) {
        let mut index = 0;
        while index < self.len() {
            let (x, y) = (self.x[index], self.y[index]);
            if x < left || x > right || y < top || y > bottom {
                self.remove(index);
            } else {
                index += 1;
            }
        }
    }
}

struct Foe {
    kind: u8,
    x: f32,
    y: f32,
    /// Where it was sent in from, and where it holds.
    home: (f32, f32),
    hull: f32,
    age: f32,
    cool: f32,
    turn: f32,
    phase: f32,
    /// Which of its kind's shapes draws it.
    slot: usize,
}

/// A foe on its way in.
struct Arrival {
    after: f32,
    kind: u8,
    x: f32,
    hold: f32,
    phase: f32,
}

#[derive(PartialEq)]
enum Mode {
    /// The ship flies itself behind the title.
    Title,
    Play,
    /// Seconds since the last ship was lost.
    Over(f32),
}

struct View {
    port: Rect,
    stars: Shape,
    gems: Shape,
    shots: Shape,
    sparks: [Vec<Shape>; 3],
    hail: [Vec<Shape>; 2],
    cores: Vec<Shape>,
    foes: [Vec<Shape>; KINDS],
    ship: Group,
    flame: Shape,
    ring: Shape,
    score: Text,
    chain: Text,
    lives: Shape,
    banner: Text,
    title: Group,
    prompt: Text,
    counts: Text,
    perf: Text,
}

fn star(points: usize, outer: f32, inner: f32) -> Path {
    let mut path = Path::new();
    for index in 0..points * 2 {
        let angle = index as f32 * PI / points as f32;
        let reach = if index % 2 == 0 { outer } else { inner };
        let (x, y) = (angle.sin() * reach, -angle.cos() * reach);
        if index == 0 {
            path.move_to(x, y);
        } else {
            path.line_to(x, y);
        }
    }
    path.close();
    path
}

fn outline(points: &[(f32, f32)]) -> Path {
    let mut path = Path::new();
    path.polygon(points);
    path
}

/// A foe of each kind, drawn about its middle and facing down the screen.
fn design(kind: u8) -> Shape {
    let (path, fill, edge) = match kind {
        DRONE => (
            outline(&[(0.0, 22.0), (17.0, -14.0), (0.0, -5.0), (-17.0, -14.0)]),
            0xFF3D81,
            0xFFC2DA,
        ),
        SPINNER => (star(8, 32.0, 17.0), 0xFFB347, 0xFFF0C2),
        LANCER => (
            outline(&[
                (0.0, 28.0),
                (27.0, -6.0),
                (13.0, -20.0),
                (0.0, -9.0),
                (-13.0, -20.0),
                (-27.0, -6.0),
            ]),
            0x2ED3A0,
            0xC9FFF0,
        ),
        _ => (star(6, 84.0, 62.0), 0x8B5CF6, 0xE1D4FF),
    };
    Shape::new()
        .path(&path)
        .fill(Color::hex(fill))
        .stroke(3.0, Color::hex(edge))
        .join(Join::Round)
        .visible(false)
}

impl View {
    fn new() -> Self {
        let port = stage::viewport();
        let root = stage::root();
        let (cx, top) = (port.x + port.width / 2.0, port.y);
        Shape::new()
            .rect(port.x, port.y, port.width, port.height, 0.0)
            .fill_gradient(
                &Gradient::linear((0.0, port.y), (0.0, port.y + port.height))
                    .stop(0.0, Color::hex(0x05030F))
                    .stop(0.55, Color::hex(0x0E0A2B))
                    .stop(1.0, Color::hex(0x1E1147)),
            )
            .add_to(root);
        let flat = |color: u32| Shape::new().fill(Color::hex(color)).add_to(root);
        let stars = flat(0x8F86C9);
        let gems = flat(0xFFE066);
        let shots = flat(0x7DF9FF);
        let banded = |color: u32| -> Vec<Shape> { (0..BANDS).map(|_| flat(color)).collect() };
        let sparks = [banded(0xFFFFFF), banded(0xFF9A3D), banded(0xFF5CA8)];
        let foes: [Vec<Shape>; KINDS] = std::array::from_fn(|kind| {
            (0..POOL[kind])
                .map(|_| design(kind as u8).add_to(root))
                .collect()
        });

        let ship = Group::new().add_to(root);
        let flame = Shape::new().fill(Color::hex(0xFF9A3D)).add_to(ship);
        Shape::new()
            .path(&outline(&[
                (0.0, -36.0),
                (11.0, -8.0),
                (32.0, 16.0),
                (11.0, 12.0),
                (0.0, 22.0),
                (-11.0, 12.0),
                (-32.0, 16.0),
                (-11.0, -8.0),
            ]))
            .fill_gradient(
                &Gradient::linear((0.0, -36.0), (0.0, 22.0))
                    .stop(0.0, Color::WHITE)
                    .stop(1.0, Color::hex(0x8FA3FF)),
            )
            .stroke(2.5, Color::hex(0x7DF9FF))
            .join(Join::Round)
            .add_to(ship);
        Shape::new()
            .circle(0.0, 0.0, 5.5)
            .fill(Color::hex(0xFF3D81))
            .stroke(2.0, Color::WHITE)
            .add_to(ship);

        let hail = [banded(0xFF3D81), banded(0xFFB347)];
        let cores = banded(0xFFFFFF);
        let ring = Shape::new()
            .circle(0.0, 0.0, 100.0)
            .stroke(6.0, Color::hex(0x7DF9FF))
            .visible(false)
            .add_to(root);

        let score = Text::new("0")
            .size(54.0)
            .color(Color::WHITE)
            .italic(0.18)
            .at(port.x + 26.0, top + 64.0)
            .add_to(root);
        let chain = Text::new("")
            .size(26.0)
            .color(Color::hex(0xFFE066))
            .at(port.x + 28.0, top + 132.0)
            .add_to(root);
        let lives = flat(0x7DF9FF);
        let banner = Text::new("")
            .size(64.0)
            .color(Color::WHITE)
            .italic(0.18)
            .centered()
            .at(cx, top + port.height * 0.36)
            .add_to(root);
        let title = Group::new().at(cx, top + port.height * 0.27).add_to(root);
        Text::new("VOLLEY")
            .size(150.0)
            .color(Color::WHITE)
            .outline(5.0, Color::hex(0xFF3D81))
            .italic(0.2)
            .centered()
            .add_to(title);
        Text::new("drag to fly   the ship fires itself")
            .size(28.0)
            .color(Color::hex(0xC9C2FF))
            .centered()
            .at(0.0, 112.0)
            .add_to(title);
        let prompt = Text::new("tap to start")
            .size(40.0)
            .color(Color::hex(0xFFE066))
            .centered()
            .at(cx, top + port.height * 0.62)
            .add_to(root);
        let small = |line: f32| {
            Text::new("")
                .size(21.0)
                .color(Color::hex(0xC9C2FF).alpha(0.85))
                .at(port.x + 26.0, top + port.height - 150.0 + line * 28.0)
                .add_to(root)
        };
        let (counts, perf) = (small(0.0), small(1.0));

        Self {
            port,
            stars,
            gems,
            shots,
            sparks,
            hail,
            cores,
            foes,
            ship,
            flame,
            ring,
            score,
            chain,
            lives,
            banner,
            title,
            prompt,
            counts,
            perf,
        }
    }
}

struct Sounds {
    boom: Option<Sound>,
    gem: Option<Sound>,
    hurt: Option<Sound>,
    start: Option<Sound>,
    over: Option<Sound>,
}

fn play(sound: Option<Sound>, volume: f32, rate: f32) {
    if let Some(sound) = sound {
        sound.play_with(volume * LOUDNESS, rate);
    }
}

struct Volley {
    view: View,
    sounds: Sounds,
    random: Random,
    path: Path,
    order: Vec<u32>,
    mode: Mode,
    clock: f32,
    is_paused: bool,
    /// The wave held for a measurement, with a ship that cannot die.
    stress: Option<u32>,

    stars: Vec<(f32, f32, f32)>,
    shots: Flock,
    hail: Flock,
    sparks: Flock,
    gems: Flock,
    foes: Vec<Foe>,
    free: [Vec<usize>; KINDS],
    /// The foes in each upright strip of the screen, to find what a shot
    /// can hit without asking them all.
    strips: Vec<Vec<u16>>,
    arrivals: Vec<Arrival>,

    wave: u32,
    wave_age: f32,
    banner_age: f32,
    x: f32,
    y: f32,
    lean: f32,
    /// Where a finger is, and where the ship was when it came down.
    drag: Option<((f32, f32), (f32, f32))>,
    reload: f32,
    safe: f32,
    ring_age: f32,
    lives: u32,
    gems_held: u32,
    chain: u32,
    score: u32,
    best: u32,
    shown: (u32, u32, u32),
    counted: f32,
    since_boom: f32,
}

impl Volley {
    fn level(&self) -> usize {
        LEVELS
            .iter()
            .rposition(|&needed| self.gems_held >= needed)
            .unwrap_or(0)
    }

    fn heat(&self) -> f32 {
        (1.0 + self.wave as f32 * 0.1).min(3.0)
    }

    fn flies_itself(&self) -> bool {
        self.mode == Mode::Title || self.stress.is_some()
    }

    fn begin(&mut self, mode: Mode) {
        for (kind, pool) in self.view.foes.iter().enumerate() {
            for &shape in pool {
                shape.visible(false);
            }
            self.free[kind] = (0..pool.len()).rev().collect();
        }
        self.foes.clear();
        self.arrivals.clear();
        self.shots.clear();
        self.hail.clear();
        self.gems.clear();
        self.wave = self.stress.unwrap_or(0);
        self.wave_age = 0.0;
        self.lives = 3;
        self.gems_held = 0;
        self.chain = 0;
        self.score = 0;
        self.safe = 1.5;
        self.x = self.view.port.x + self.view.port.width / 2.0;
        self.y = self.view.port.y + self.view.port.height * 0.8;
        self.drag = None;
        self.shown = (u32::MAX, u32::MAX, u32::MAX);
        if mode == Mode::Play {
            play(self.sounds.start, 0.8, 1.0);
        }
        self.mode = mode;
        self.muster();
    }

    /// Sends in the next wave.
    fn muster(&mut self) {
        if self.stress.is_none() {
            self.wave += 1;
        }
        self.wave_age = 0.0;
        self.banner_age = 0.0;
        let wave = self.wave.max(1);
        let port = self.view.port;
        let across = |part: f32| port.x + port.width * part;
        let mut send = |after: f32, kind: u8, x: f32, hold: f32, phase: f32| {
            self.arrivals.push(Arrival {
                after,
                kind,
                x,
                hold,
                phase,
            });
        };

        let strings = (1 + wave / 3).min(4);
        let long = (5 + wave).min(14);
        for string in 0..strings {
            let x = across(self.random.range(0.25, 0.75));
            let phase = self.random.range(0.0, TAU);
            for index in 0..long {
                let after = 0.6 + string as f32 * 2.4 + index as f32 * 0.22;
                send(after, DRONE, x, 0.0, phase - index as f32 * 0.35);
            }
        }
        let is_carrier = wave.is_multiple_of(5);
        let spinners = if is_carrier { 2 } else { (wave / 2).min(5) };
        for index in 0..spinners {
            let x = across((index as f32 + 0.5) / spinners as f32);
            let hold = port.y + port.height * self.random.range(0.14, 0.32);
            send(1.5 + index as f32 * 0.7, SPINNER, x, hold, index as f32);
        }
        for index in 0..((wave + 1) / 3).min(4) {
            let x = across(self.random.range(0.15, 0.85));
            let hold = port.y + port.height * self.random.range(0.1, 0.22);
            send(3.0 + index as f32 * 1.1, LANCER, x, hold, index as f32);
        }
        if is_carrier {
            send(2.0, CARRIER, across(0.5), port.y + port.height * 0.17, 0.0);
        }
    }

    fn admit(&mut self, arrival: &Arrival) {
        let kind = arrival.kind as usize;
        if self.foes.len() >= FOES {
            return;
        }
        let Some(slot) = self.free[kind].pop() else {
            return;
        };
        self.view.foes[kind][slot].visible(true);
        let top = self.view.port.y - 90.0;
        self.foes.push(Foe {
            kind: arrival.kind,
            x: arrival.x,
            y: top,
            home: (arrival.x, arrival.hold),
            hull: HULL[kind]
                + if arrival.kind == CARRIER {
                    self.wave as f32 * 20.0
                } else {
                    0.0
                },
            age: 0.0,
            cool: self.random.range(0.4, 1.6),
            turn: self.random.range(0.0, TAU),
            phase: arrival.phase,
            slot,
        });
    }

    /// Moves the foes and has them fire.
    fn command(&mut self, dt: f32) {
        let heat = self.heat();
        let port = self.view.port;
        let bottom = port.y + port.height + 60.0;
        let mut launches = Vec::new();
        let mut index = 0;
        while index < self.foes.len() {
            let aim_at = (self.x, self.y);
            let wave = self.wave;
            let foe = &mut self.foes[index];
            foe.age += dt;
            foe.cool -= dt * heat;
            let at = (foe.x, foe.y);
            let to_ship = (aim_at.1 - at.1).atan2(aim_at.0 - at.0);
            match foe.kind {
                DRONE => {
                    foe.x = foe.home.0 + (foe.age * 2.2 + foe.phase).sin() * 110.0;
                    foe.y += 150.0 * dt;
                    if foe.cool < 0.0 && foe.y < aim_at.1 - 220.0 {
                        foe.cool = 1.6 + foe.phase.sin().abs() * 1.6;
                        let speed = (to_ship.cos() * 300.0, to_ship.sin() * 300.0);
                        self.hail.push(HAIL, at, speed, 0.0, 0);
                    }
                }
                SPINNER => {
                    foe.y += (foe.home.1 - foe.y) * (dt * 1.4).min(1.0);
                    foe.x = foe.home.0 + (foe.age * 0.6 + foe.phase).sin() * 70.0;
                    if foe.cool < 0.0 && foe.age > 1.2 {
                        foe.cool = 0.09;
                        foe.turn += 0.31;
                        let arms = 2 + u32::from(wave >= 6) + u32::from(wave >= 10);
                        for arm in 0..arms {
                            let angle = foe.turn + arm as f32 * TAU / arms as f32;
                            let speed = (angle.cos() * 210.0, angle.sin() * 210.0);
                            self.hail.push(HAIL, at, speed, 0.0, 0);
                        }
                    }
                }
                LANCER => {
                    foe.y += (foe.home.1 - foe.y) * (dt * 1.8).min(1.0);
                    foe.x += (aim_at.0 - foe.x).clamp(-90.0 * dt, 90.0 * dt);
                    if foe.cool < 0.0 && foe.age > 1.0 {
                        foe.cool = 1.5;
                        let half = if wave >= 7 { 3 } else { 2 };
                        for ray in -half..=half {
                            let angle = to_ship + ray as f32 * 0.17;
                            let speed = (angle.cos() * 340.0, angle.sin() * 340.0);
                            self.hail.push(HAIL, at, speed, 0.0, 1);
                        }
                    }
                }
                _ => {
                    foe.y += (foe.home.1 - foe.y) * (dt * 0.9).min(1.0);
                    foe.x = foe.home.0 + (foe.age * 0.4).sin() * port.width * 0.28;
                    if foe.cool < 0.0 && foe.age > 2.0 {
                        foe.cool = 1.1;
                        foe.turn += 0.11;
                        for ray in 0..30 {
                            let angle = foe.turn + ray as f32 * TAU / 30.0;
                            let speed = (angle.cos() * 170.0, angle.sin() * 170.0);
                            self.hail.push(HAIL, at, speed, 0.0, 1);
                        }
                        if ((foe.age / 1.1) as u32).is_multiple_of(4) {
                            launches.push(at);
                        }
                    }
                }
            }
            if foe.y > bottom {
                self.dismiss(index);
            } else {
                index += 1;
            }
        }
        for (x, y) in launches {
            for side in [-1.0_f32, 1.0] {
                let arrival = Arrival {
                    after: 0.0,
                    kind: DRONE,
                    x: x + side * 70.0,
                    hold: 0.0,
                    phase: side,
                };
                self.admit(&arrival);
                if let Some(drone) = self.foes.last_mut().filter(|foe| foe.age == 0.0) {
                    drone.y = y;
                }
            }
        }
    }

    /// Takes a foe off the screen without a bang.
    fn dismiss(&mut self, index: usize) {
        let foe = self.foes.swap_remove(index);
        self.view.foes[foe.kind as usize][foe.slot].visible(false);
        self.free[foe.kind as usize].push(foe.slot);
    }

    fn burst(&mut self, at: (f32, f32), count: usize, force: f32, tint: u8) {
        for _ in 0..count {
            let angle = self.random.range(0.0, TAU);
            let speed = self.random.range(0.25, 1.0) * force;
            let life = self.random.range(0.35, 0.9);
            self.sparks.push(
                SPARKS,
                at,
                (angle.cos() * speed, angle.sin() * speed),
                life,
                tint,
            );
        }
    }

    fn destroy(&mut self, index: usize) {
        let foe = &self.foes[index];
        let (kind, at) = (foe.kind as usize, (foe.x, foe.y));
        self.dismiss(index);
        self.score += WORTH[kind] * (10 + self.chain.min(90)) / 10;
        self.burst(at, 10 + kind * 10, 180.0 + REACH[kind] * 6.0, 1);
        self.burst(at, 6 + kind * 4, 90.0 + REACH[kind] * 3.0, 0);
        for _ in 0..DROPS[kind] {
            let speed = (
                self.random.range(-90.0, 90.0),
                self.random.range(-160.0, 40.0),
            );
            self.gems.push(GEMS, at, speed, 0.0, 0);
        }
        if self.since_boom > 0.07 {
            self.since_boom = 0.0;
            let pitch = if kind == CARRIER as usize {
                0.6
            } else {
                1.5 - kind as f32 * 0.2
            };
            play(self.sounds.boom, 0.35 + kind as f32 * 0.15, pitch);
        }
    }

    /// The ship's shots against the foes, found by the strip they fly in.
    fn strike(&mut self) {
        let port = self.view.port;
        let wide = 96.0;
        let count = (port.width / wide) as usize + 2;
        self.strips.resize_with(count, Vec::new);
        for strip in &mut self.strips {
            strip.clear();
        }
        for (index, foe) in self.foes.iter().enumerate() {
            let reach = REACH[foe.kind as usize];
            let first = ((foe.x - reach - port.x) / wide).floor().max(0.0) as usize;
            let last = ((foe.x + reach - port.x) / wide).floor().max(0.0) as usize;
            for strip in first..=last.min(count - 1) {
                self.strips[strip].push(index as u16);
            }
        }

        let mut dead: Vec<usize> = Vec::new();
        let mut shot = 0;
        while shot < self.shots.len() {
            let (x, y) = (self.shots.x[shot], self.shots.y[shot]);
            let strip = (((x - port.x) / wide).floor().max(0.0) as usize).min(count - 1);
            let mut hit = None;
            for &index in &self.strips[strip] {
                let foe = &self.foes[index as usize];
                let reach = REACH[foe.kind as usize] + 6.0;
                let (dx, dy) = (foe.x - x, foe.y - y);
                if foe.hull > 0.0 && dx * dx + dy * dy < reach * reach {
                    hit = Some(index as usize);
                    break;
                }
            }
            let Some(index) = hit else {
                shot += 1;
                continue;
            };
            self.shots.remove(shot);
            self.foes[index].hull -= 1.0;
            self.sparks.push(SPARKS, (x, y), (0.0, 140.0), 0.18, 0);
            if self.foes[index].hull <= 0.0 {
                dead.push(index);
            }
        }
        // From the last, so that taking one out moves none still to go.
        dead.sort_unstable();
        dead.dedup();
        for &index in dead.iter().rev() {
            self.destroy(index);
        }
    }

    /// The hail against the ship: what hits it, and what it only brushes.
    fn weather(&mut self) {
        let (x, y) = (self.x, self.y);
        let mut is_hit = false;
        let mut grazes = 0;
        for index in 0..self.hail.len() {
            let (dx, dy) = (self.hail.x[index] - x, self.hail.y[index] - y);
            let apart = dx * dx + dy * dy;
            if apart < 34.0 * 34.0 {
                if apart < 9.0 * 9.0 {
                    is_hit = true;
                } else if self.hail.kind[index] & GRAZED == 0 {
                    self.hail.kind[index] |= GRAZED;
                    grazes += 1;
                }
            }
        }
        if grazes > 0 && self.mode == Mode::Play {
            self.score += grazes * 2;
            self.burst((x, y - 10.0), grazes as usize, 120.0, 0);
        }
        if is_hit && self.safe <= 0.0 {
            self.wreck();
        }
    }

    /// The ship is hit: the hail around it goes with it.
    fn wreck(&mut self) {
        let (x, y) = (self.x, self.y);
        let mut index = 0;
        while index < self.hail.len() {
            let (dx, dy) = (self.hail.x[index] - x, self.hail.y[index] - y);
            if dx * dx + dy * dy < 320.0 * 320.0 {
                let at = (self.hail.x[index], self.hail.y[index]);
                self.sparks.push(SPARKS, at, (dx * 0.8, dy * 0.8), 0.5, 2);
                self.hail.remove(index);
            } else {
                index += 1;
            }
        }
        self.burst((x, y), 60, 420.0, 1);
        self.burst((x, y), 30, 260.0, 0);
        self.ring_age = 0.0;
        self.safe = 2.2;
        self.chain = 0;
        self.gems_held = LEVELS[self.level().saturating_sub(1)];
        play(self.sounds.hurt, 0.9, 1.0);
        if self.stress.is_some() {
            return;
        }
        self.lives = self.lives.saturating_sub(1);
        if self.lives == 0 {
            self.best = self.best.max(self.score);
            if self.mode == Mode::Play {
                emit(&format!("score:{}", self.score));
                play(self.sounds.over, 0.9, 1.0);
                self.mode = Mode::Over(0.0);
            } else {
                self.begin(Mode::Title);
            }
        }
    }

    fn collect(&mut self, dt: f32) {
        let (x, y) = (self.x, self.y);
        let mut index = 0;
        while index < self.gems.len() {
            let (dx, dy) = (x - self.gems.x[index], y - self.gems.y[index]);
            let apart = (dx * dx + dy * dy).sqrt().max(1.0);
            if apart < 34.0 {
                self.gems.remove(index);
                self.gems_held += 1;
                self.chain += 1;
                self.score += 5;
                if self.gems_held.is_multiple_of(4) {
                    play(self.sounds.gem, 0.4, 1.0 + (self.chain % 12) as f32 * 0.05);
                }
                continue;
            }
            if apart < 240.0 {
                let pull = 2400.0 * dt / apart;
                self.gems.vx[index] += dx * pull;
                self.gems.vy[index] += dy * pull;
            } else {
                self.gems.vy[index] += (130.0 - self.gems.vy[index]) * (dt * 2.0).min(1.0);
                self.gems.vx[index] *= 1.0 - (dt * 2.0).min(1.0);
            }
            index += 1;
        }
    }

    /// Where the ship flies itself: the place across the screen with the
    /// least hail coming, not far from a foe to shoot.
    fn steer(&mut self, dt: f32) {
        let port = self.view.port;
        let mut best = (f32::MAX, self.x);
        for step in 0..11 {
            let x = port.x + port.width * (0.08 + 0.084 * step as f32);
            let mut danger = (x - self.x).abs() * 0.0004;
            for index in 0..self.hail.len() {
                let dy = self.y - self.hail.y[index];
                if !(-60.0..360.0).contains(&dy) {
                    continue;
                }
                let dx = self.hail.x[index] - x;
                danger += (1.0 + (360.0 - dy) * 0.004) / (dx * dx * 0.002 + 1.0);
            }
            let near = self
                .foes
                .iter()
                .map(|foe| (foe.x - x).abs())
                .fold(port.width, f32::min);
            danger += near * 0.002;
            if danger < best.0 {
                best = (danger, x);
            }
        }
        let rest = port.y + port.height * 0.8;
        self.x += (best.1 - self.x).clamp(-560.0 * dt, 560.0 * dt);
        self.y += (rest - self.y).clamp(-300.0 * dt, 300.0 * dt);
    }

    fn fire(&mut self, dt: f32) {
        self.reload -= dt;
        if self.reload > 0.0 {
            return;
        }
        self.reload = 0.085;
        let level = self.level();
        let nose = (self.x, self.y - 30.0);
        let mut shoot = |side: f32, angle: f32| {
            let speed = (angle.sin() * 1500.0, -angle.cos() * 1500.0);
            self.shots
                .push(SHOTS, (nose.0 + side, nose.1), speed, 0.0, 0);
        };
        if level == 0 {
            shoot(0.0, 0.0);
        } else {
            shoot(-9.0, 0.0);
            shoot(9.0, 0.0);
        }
        if level >= 2 {
            shoot(-16.0, -0.11);
            shoot(16.0, 0.11);
        }
        if level >= 3 {
            shoot(0.0, 0.0);
        }
        if level >= 4 {
            shoot(-22.0, -0.24);
            shoot(22.0, 0.24);
        }
    }

    fn simulate(&mut self, dt: f32) {
        let port = self.view.port;
        self.wave_age += dt;
        self.since_boom += dt;
        self.safe -= dt;

        let mut due = Vec::new();
        self.arrivals.retain_mut(|arrival| {
            arrival.after -= dt;
            if arrival.after <= 0.0 {
                due.push(Arrival { ..*arrival });
            }
            arrival.after > 0.0
        });
        for arrival in &due {
            self.admit(arrival);
        }
        let is_clear = self.foes.is_empty() && self.arrivals.is_empty();
        if (is_clear && self.wave_age > 1.0) || self.wave_age > 24.0 {
            self.muster();
        }

        if self.mode != Mode::Play || self.stress.is_some() {
            self.steer(dt);
        }
        let alive = !matches!(self.mode, Mode::Over(_));
        if alive {
            self.fire(dt);
        }
        self.command(dt);

        self.shots.fly(dt);
        self.hail.fly(dt);
        self.gems.fly(dt);
        self.sparks.fly(dt);
        let slow = 1.0 - (dt * 2.2).min(1.0);
        for speed in self.sparks.vx.iter_mut().chain(&mut self.sparks.vy) {
            *speed *= slow;
        }
        for left in &mut self.sparks.age {
            *left -= dt;
        }
        let mut index = 0;
        while index < self.sparks.len() {
            if self.sparks.age[index] <= 0.0 {
                self.sparks.remove(index);
            } else {
                index += 1;
            }
        }
        let (left, right) = (port.x, port.x + port.width);
        let (top, bottom) = (port.y, port.y + port.height);
        self.shots.keep_within(left, top - 40.0, right, bottom);
        self.hail
            .keep_within(left - 30.0, top - 120.0, right + 30.0, bottom + 30.0);
        self.gems
            .keep_within(left - 60.0, top - 200.0, right + 60.0, bottom + 20.0);

        self.strike();
        if alive {
            self.weather();
            self.collect(dt);
        }
    }

    fn diamonds(path: &mut Path, flock: &Flock, order: &[u32], kind: Option<u8>, reach: f32) {
        path.clear();
        for &index in order {
            let index = index as usize;
            if kind.is_some_and(|kind| flock.kind[index] & !GRAZED != kind) {
                continue;
            }
            let (x, y) = (flock.x[index], flock.y[index]);
            path.move_to(x, y - reach)
                .line_to(x + reach, y)
                .line_to(x, y + reach)
                .line_to(x - reach, y)
                .close();
        }
    }

    fn draw(&mut self, dt: f32) {
        let view = &self.view;
        let port = view.port;
        let path = &mut self.path;
        let order = &mut self.order;

        path.clear();
        for (x, y, depth) in &mut self.stars {
            *y = (*y + dt * 0.06 * *depth) % 1.0;
            let (sx, sy) = (port.x + *x * port.width, port.y + *y * port.height);
            let size = 1.0 + *depth * 1.6;
            path.move_to(sx, sy)
                .line_to(sx + size, sy)
                .line_to(sx + size, sy + size * 3.0)
                .line_to(sx, sy + size * 3.0)
                .close();
        }
        view.stars.path(path);

        arrange(&self.gems.x, &self.gems.y, port, order);
        Self::diamonds(path, &self.gems, order, None, 9.0);
        view.gems.path(path);

        path.clear();
        for index in 0..self.shots.len() {
            let (x, y) = (self.shots.x[index], self.shots.y[index]);
            let lean = self.shots.vx[index] * 0.02;
            path.move_to(x - 3.0, y)
                .line_to(x + 3.0, y)
                .line_to(x + 3.0 - lean, y + 30.0)
                .line_to(x - 3.0 - lean, y + 30.0)
                .close();
        }
        view.shots.path(path);

        let bands = arrange(&self.sparks.x, &self.sparks.y, port, order);
        for band in 0..BANDS {
            let within = &order[bands[band] as usize..bands[band + 1] as usize];
            for (tint, shapes) in view.sparks.iter().enumerate() {
                path.clear();
                for &index in within {
                    let index = index as usize;
                    if self.sparks.kind[index] as usize != tint {
                        continue;
                    }
                    let (x, y) = (self.sparks.x[index], self.sparks.y[index]);
                    let size = 1.5 + self.sparks.age[index].min(0.6) * 7.0;
                    path.move_to(x - size, y)
                        .line_to(x, y - size)
                        .line_to(x + size, y)
                        .line_to(x, y + size)
                        .close();
                }
                shapes[band].path(path);
            }
        }

        let mut nodes = Vec::with_capacity(self.foes.len());
        let mut places = Vec::with_capacity(self.foes.len());
        for foe in &self.foes {
            let kind = foe.kind as usize;
            nodes.push(Node::from(view.foes[kind][foe.slot]));
            let turn = match foe.kind {
                DRONE => (foe.age * 2.2 + foe.phase).cos() * -28.0,
                SPINNER => foe.age * 140.0,
                LANCER => (self.x - foe.x).clamp(-30.0, 30.0) * -0.6,
                _ => foe.age * 20.0,
            };
            let grow = (foe.age * 3.0).min(1.0);
            places.push(Transform::pose(foe.x, foe.y, turn, grow));
        }
        stage::set_transforms(&nodes, &places);

        let bands = arrange(&self.hail.x, &self.hail.y, port, order);
        for band in 0..BANDS {
            let within = &order[bands[band] as usize..bands[band + 1] as usize];
            Self::diamonds(path, &self.hail, within, Some(0), 8.0);
            view.hail[0][band].path(path);
            path.clear();
            for &index in within {
                let index = index as usize;
                if self.hail.kind[index] & !GRAZED != 1 {
                    continue;
                }
                let (x, y) = (self.hail.x[index], self.hail.y[index]);
                path.move_to(x - 5.5, y - 9.5)
                    .line_to(x + 5.5, y - 9.5)
                    .line_to(x + 11.0, y)
                    .line_to(x + 5.5, y + 9.5)
                    .line_to(x - 5.5, y + 9.5)
                    .line_to(x - 11.0, y)
                    .close();
            }
            view.hail[1][band].path(path);
            Self::diamonds(path, &self.hail, within, None, 3.5);
            view.cores[band].path(path);
        }

        let alive = !matches!(self.mode, Mode::Over(_));
        let blink = self.safe > 0.0 && ((self.clock * 14.0) as u32).is_multiple_of(2);
        view.ship
            .visible(alive)
            .opacity(if blink { 0.35 } else { 1.0 })
            .pose(self.x, self.y, self.lean, 1.0);
        let lick = 20.0 + (self.clock * 40.0).sin() * 7.0;
        path.clear()
            .move_to(-8.0, 16.0)
            .line_to(0.0, 16.0 + lick)
            .line_to(8.0, 16.0)
            .close();
        view.flame.path(path);
        self.ring_age += dt;
        let ring = self.ring_age / 0.45;
        view.ring
            .visible(ring < 1.0)
            .opacity((1.0 - ring).max(0.0))
            .pose(self.x, self.y, 0.0, 0.3 + ring * 3.0);
    }

    fn write(&mut self, dt: f32) {
        let view = &self.view;
        let port = view.port;
        let shown = (self.score, self.chain, self.lives);
        if shown != self.shown {
            self.shown = shown;
            view.score.set(&self.score.to_string());
            let level = self.level() + 1;
            view.chain.set(&format!(
                "x{:.1}   guns {level}",
                1.0 + self.chain.min(90) as f32 / 10.0
            ));
            let path = &mut self.path;
            path.clear();
            for life in 0..self.lives {
                let (x, y) = (
                    port.x + port.width - 40.0 - life as f32 * 44.0,
                    port.y + 70.0,
                );
                path.move_to(x, y - 18.0)
                    .line_to(x + 15.0, y + 12.0)
                    .line_to(x, y + 5.0)
                    .line_to(x - 15.0, y + 12.0)
                    .close();
            }
            view.lives.path(path);
        }

        self.banner_age += dt;
        let is_title = self.mode == Mode::Title && self.stress.is_none();
        let fade = (self.banner_age / 0.25)
            .min(1.0)
            .min((2.2 - self.banner_age) / 0.5);
        match self.mode {
            Mode::Over(age) => {
                view.banner.set("SHOT DOWN").opacity((age / 0.3).min(1.0));
                view.prompt
                    .set(&format!("{} points   best {}", self.score, self.best))
                    .visible(true);
            }
            _ => {
                if self.banner_age - dt <= 0.0 {
                    view.banner.set(&format!("WAVE {}", self.wave));
                }
                view.banner
                    .opacity(if is_title { 0.0 } else { fade.max(0.0) });
                view.prompt.set("tap to start").visible(is_title);
            }
        }
        view.prompt.opacity(0.6 + 0.4 * (self.clock * 3.5).sin());
        view.title.visible(is_title);

        self.counted -= dt;
        if self.counted <= 0.0 {
            self.counted = 0.5;
            let counts = format!(
                "{} bullets   {} foes   {} sparks   {} gems",
                self.hail.len() + self.shots.len(),
                self.foes.len(),
                self.sparks.len(),
                self.gems.len()
            );
            view.counts.set(&counts);
            if self.stress.is_some() {
                emit(&format!("load:{counts}"));
            }
        }
    }
}

impl Script for Volley {
    fn init() -> Self {
        let mut random = Random::new(0x5EED);
        let stars = (0..STARS)
            .map(|_| {
                (
                    random.range(0.0, 1.0),
                    random.range(0.0, 1.0),
                    random.range(0.2, 1.0),
                )
            })
            .collect();
        let mut volley = Self {
            view: View::new(),
            sounds: Sounds {
                boom: Sound::load("crash.wav"),
                gem: Sound::load("light.wav"),
                hurt: Sound::load("close.wav"),
                start: Sound::load("start.wav"),
                over: Sound::load("over.wav"),
            },
            random,
            path: Path::new(),
            order: Vec::new(),
            mode: Mode::Title,
            clock: 0.0,
            is_paused: false,
            stress: None,
            stars,
            shots: Flock::default(),
            hail: Flock::default(),
            sparks: Flock::default(),
            gems: Flock::default(),
            foes: Vec::new(),
            free: std::array::from_fn(|_| Vec::new()),
            strips: Vec::new(),
            arrivals: Vec::new(),
            wave: 0,
            wave_age: 0.0,
            banner_age: 0.0,
            x: 0.0,
            y: 0.0,
            lean: 0.0,
            drag: None,
            reload: 0.0,
            safe: 0.0,
            ring_age: 1.0,
            lives: 3,
            gems_held: 0,
            chain: 0,
            score: 0,
            best: 0,
            shown: (u32::MAX, u32::MAX, u32::MAX),
            counted: 0.0,
            since_boom: 1.0,
        };
        volley.begin(Mode::Title);
        volley
    }

    fn update(&mut self, dt: f32) {
        if self.is_paused {
            return;
        }
        let dt = dt.min(0.05);
        self.clock += dt;
        let before = self.x;
        if let Mode::Over(age) = self.mode {
            self.mode = Mode::Over(age + dt);
            if age > 7.0 {
                self.begin(Mode::Title);
            }
        }
        self.simulate(dt);
        let lean = ((self.x - before) / dt.max(0.001) * 0.05).clamp(-24.0, 24.0);
        self.lean += (lean - self.lean) * (dt * 12.0).min(1.0);
        self.draw(dt);
        self.write(dt);
    }

    fn pointer(&mut self, pointer: Pointer) {
        let at = (pointer.x, pointer.y);
        match pointer.kind {
            PointerKind::Down => match self.mode {
                Mode::Title if self.stress.is_none() => self.begin(Mode::Play),
                Mode::Over(age) if age > 0.8 => self.begin(Mode::Play),
                _ => self.drag = Some((at, (self.x, self.y))),
            },
            PointerKind::Move => {
                let Some((from, ship)) = self.drag else {
                    return;
                };
                if self.flies_itself() {
                    return;
                }
                let port = self.view.port;
                self.x = (ship.0 + (at.0 - from.0) * 1.25)
                    .clamp(port.x + 24.0, port.x + port.width - 24.0);
                self.y = (ship.1 + (at.1 - from.1) * 1.25)
                    .clamp(port.y + 80.0, port.y + port.height - 40.0);
            }
            PointerKind::Up => self.drag = None,
            _ => {}
        }
    }

    fn resize(&mut self, _width: f32, _height: f32) {
        let port = stage::viewport();
        let old = self.view.port;
        if (port.width - old.width).abs() < 0.5 && (port.height - old.height).abs() < 0.5 {
            return;
        }
        stage::clear();
        self.view = View::new();
        let mode = std::mem::replace(&mut self.mode, Mode::Title);
        let keep = (
            self.score,
            self.lives,
            self.gems_held,
            self.chain,
            self.wave,
        );
        self.begin(Mode::Title);
        self.mode = mode;
        (self.score, self.lives, self.gems_held, self.chain) = (keep.0, keep.1, keep.2, keep.3);
        self.wave = keep.4;
    }

    fn message(&mut self, message: &str) {
        if let Some(text) = message.strip_prefix("perf:") {
            self.view.perf.set(text);
        } else if let Some(wave) = message.strip_prefix("stress:") {
            self.stress = wave.trim().parse().ok().filter(|&wave| wave > 0);
            self.begin(Mode::Title);
        } else if message == "pause" {
            self.is_paused = true;
        } else if message == "resume" {
            self.is_paused = false;
        }
    }
}

script!(Volley);
