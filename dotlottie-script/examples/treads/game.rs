//! Treads: hold the yard against waves of tanks.
//!
//! Nothing here is 3D. A tank is a pile of flat slices, tracks under hull
//! under turret, each drawn a little higher than the one below and all
//! turned together, so the pile reads as a solid model from any side. What
//! is lower on the floor is drawn later, so a tank that drives behind a
//! block is hidden by the block's raised top.
//!
//! A slice's animation holds four liveries, a second each: an instance of it
//! is held at the one it wears.

use std::f32::consts::{PI, TAU};

use crate::next::*;

/// The floor, inside the walls.
const LEFT: f32 = 20.0;
const RIGHT: f32 = 940.0;
const TOP: f32 = 44.0;
const BOTTOM: f32 = 616.0;
const CENTER: (f32, f32) = (480.0, 330.0);

/// A block's footprint, and how far over the floor its top is drawn.
const BLOCK: f32 = 72.0;
const BLOCK_RISE: f32 = 26.0;
const BLOCKS: [(f32, f32); 6] = [
    (236.0, 170.0),
    (652.0, 170.0),
    (236.0, 410.0),
    (652.0, 410.0),
    (20.0, 284.0),
    (868.0, 284.0),
];
/// Where enemies come in: the chevrons painted by the far and near walls.
const GATES: [(f32, f32); 6] = [
    (220.0, 96.0),
    (480.0, 96.0),
    (740.0, 96.0),
    (220.0, 564.0),
    (480.0, 564.0),
    (740.0, 564.0),
];

/// A slice is drawn 128 square about its middle, this far above the last.
const HALF: f32 = 64.0;
const GAP: f32 = 2.2;
/// How high over the floor a shell flies: the height of a gun.
const GUN_RISE: f32 = 12.0;
/// The slices from this one up turn with the turret.
const TURRET: usize = 5;
/// The livery of a tank that burned.
const WRECK: f32 = 3.0;

/// Orders: the floor, what lies on it, what stands on it by how low it
/// is, then what is written over the game.
const ON_FLOOR: f32 = 1.0;
const SHADE: f32 = 5.0;
const STANDING: f32 = 10.0;
const HUD: f32 = 2000.0;
const CARD: f32 = 3000.0;

const FULL_HULL: i32 = 5;

#[derive(Clone, Copy)]
struct Art {
    block: Animation,
    block_shade: Animation,
    boom: Animation,
    cap: Animation,
    deck: Animation,
    digits: Animation,
    flash: Animation,
    hull: Animation,
    over: Animation,
    pip: Animation,
    repair: Animation,
    shadow: Animation,
    shell: Animation,
    spark: Animation,
    spawn: Animation,
    title: Animation,
    tracks: Animation,
    turret: Animation,
    wave: Animation,
}

/// What is heard. A file packed without its sounds plays in silence.
#[derive(Clone, Copy)]
struct Sounds {
    boom: Option<Sound>,
    hit: Option<Sound>,
    hurt: Option<Sound>,
    over: Option<Sound>,
    pickup: Option<Sound>,
    shot: Option<Sound>,
    wave: Option<Sound>,
}

/// Plays a sound from where on the floor it is made: one to the left is
/// louder to the left.
fn sound_at(sound: Option<Sound>, x: f32, loudness: f32) {
    let Some(sound) = sound else {
        return;
    };
    let side = ((x - CENTER.0) / (RIGHT - CENTER.0)).clamp(-1.0, 1.0) * 0.6;

    sound.play().set_gain(
        loudness * (1.0 - side.max(0.0)),
        loudness * (1.0 + side.min(0.0)),
    );
}

fn named(id: &str) -> Animation {
    animation(id).unwrap_or_else(|| panic!("the file has no animation `{id}`"))
}

/// An instance held at one of the pictures its animation holds a second each.
fn held(animation: Animation, slot: f32) -> Instance {
    let instance = animation.spawn();
    instance.pause();
    instance.set_time(slot + 0.5);

    instance
}

/// An instance that plays through once.
fn once(animation: Animation) -> Instance {
    let instance = animation.spawn();
    instance.set_looping(false);

    instance
}

fn wrap(angle: f32) -> f32 {
    let angle = angle % TAU;
    if angle > PI {
        angle - TAU
    } else if angle < -PI {
        angle + TAU
    } else {
        angle
    }
}

/// `from` turned toward `to` the short way, by `most` at most.
fn turn(from: f32, to: f32, most: f32) -> f32 {
    from + wrap(to - from).clamp(-most, most)
}

fn is_in_block(x: f32, y: f32, grown: f32) -> bool {
    BLOCKS.iter().any(|&(left, top)| {
        x > left - grown && x < left + BLOCK + grown && y > top - grown && y < top + BLOCK + grown
    })
}

/// Whether nothing stands between two points of the floor.
fn is_clear(from: (f32, f32), to: (f32, f32)) -> bool {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    BLOCKS.iter().all(|&(left, top)| {
        let (mut near, mut far) = (0.0_f32, 1.0_f32);
        for (start, delta, low) in [(from.0, dx, left), (from.1, dy, top)] {
            if delta.abs() < 1e-4 {
                if start < low || start > low + BLOCK {
                    return true;
                }
            } else {
                let (a, b) = ((low - start) / delta, (low + BLOCK - start) / delta);
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
        }

        near > far
    })
}

/// Moves a circle off the walls and the blocks.
fn keep_out(x: &mut f32, y: &mut f32, radius: f32) {
    *x = x.clamp(LEFT + radius, RIGHT - radius);
    *y = y.clamp(TOP + radius, BOTTOM - radius);
    for &(left, top) in &BLOCKS {
        let (near_x, near_y) = (x.clamp(left, left + BLOCK), y.clamp(top, top + BLOCK));
        let (dx, dy) = (*x - near_x, *y - near_y);
        let distance = dx.hypot(dy);
        if distance >= radius {
            continue;
        }
        if distance > 1e-3 {
            *x = near_x + dx / distance * radius;
            *y = near_y + dy / distance * radius;
        } else if (*x - left - BLOCK / 2.0).abs() > (*y - top - BLOCK / 2.0).abs() {
            *x = if *x < left + BLOCK / 2.0 {
                left - radius
            } else {
                left + BLOCK + radius
            };
        } else {
            *y = if *y < top + BLOCK / 2.0 {
                top - radius
            } else {
                top + BLOCK + radius
            };
        }
    }
}

/// Where a tank is drawn, and how.
#[derive(Clone, Copy)]
struct Pose {
    aim: f32,
    hull: f32,
    opacity: f32,
    recoil: f32,
    scale: f32,
    x: f32,
    y: f32,
}

/// The slices a tank is drawn with.
struct Body {
    opacity: f32,
    scale: f32,
    shadow: Instance,
    slices: [Instance; 8],
}

impl Body {
    fn new(art: &Art, livery: f32) -> Self {
        let centered = |instance: Instance| {
            instance.set_anchor(HALF, HALF);
            instance
        };

        Self {
            opacity: f32::NAN,
            scale: f32::NAN,
            shadow: centered(art.shadow.spawn()),
            slices: [
                centered(art.tracks.spawn()),
                centered(art.tracks.spawn()),
                centered(held(art.hull, livery)),
                centered(held(art.hull, livery)),
                centered(held(art.deck, livery)),
                centered(held(art.turret, livery)),
                centered(held(art.turret, livery)),
                centered(held(art.cap, livery)),
            ],
        }
    }

    /// `base` is the order of its lowest slice, `under` that of its shadow.
    fn place(&mut self, at: Pose, base: f32, under: f32) {
        if at.scale.to_bits() != self.scale.to_bits() {
            self.scale = at.scale;
            self.shadow.set_scale(at.scale, at.scale);
            for slice in &self.slices {
                slice.set_scale(at.scale, at.scale);
            }
        }
        if at.opacity.to_bits() != self.opacity.to_bits() {
            self.opacity = at.opacity;
            self.shadow.set_opacity(at.opacity);
            for slice in &self.slices {
                slice.set_opacity(at.opacity);
            }
        }
        self.shadow
            .set_position(at.x + 5.0 * at.scale, at.y + 7.0 * at.scale);
        self.shadow.set_rotation(at.hull);
        self.shadow.set_order(under);
        let (kick_x, kick_y) = (-at.aim.cos() * at.recoil, -at.aim.sin() * at.recoil);
        for (index, slice) in self.slices.iter().enumerate() {
            let rise = index as f32 * GAP * at.scale;
            if index < TURRET {
                slice.set_position(at.x, at.y - rise);
                slice.set_rotation(at.hull);
            } else {
                slice.set_position(at.x + kick_x, at.y - rise + kick_y);
                slice.set_rotation(at.aim);
            }
            slice.set_order(base + index as f32 * 0.002);
        }
    }

    /// Runs the treads as fast as the tank goes: a tick of one moves 16
    /// pixels a second.
    fn roll(&self, speed: f32) {
        let rate = speed.abs() / 16.0;
        self.slices[0].set_rate(rate);
        self.slices[1].set_rate(rate);
    }

    fn burn(&self) {
        self.roll(0.0);
        for slice in &self.slices[2..] {
            slice.set_time(WRECK + 0.5);
        }
    }

    fn remove(self) {
        self.shadow.remove();
        for slice in self.slices {
            slice.remove();
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Player,
    Grunt,
    Scout,
    Elite,
}

impl Kind {
    fn livery(self) -> f32 {
        match self {
            Self::Player => 0.0,
            Self::Grunt | Self::Scout => 1.0,
            Self::Elite => 2.0,
        }
    }

    fn scale(self) -> f32 {
        match self {
            Self::Player => 1.0,
            Self::Grunt => 0.94,
            Self::Scout => 0.76,
            Self::Elite => 1.24,
        }
    }

    fn hull(self) -> i32 {
        match self {
            Self::Player => FULL_HULL,
            Self::Grunt => 2,
            Self::Scout => 1,
            Self::Elite => 6,
        }
    }

    fn speed(self) -> f32 {
        match self {
            Self::Player => 205.0,
            Self::Grunt => 92.0,
            Self::Scout => 150.0,
            Self::Elite => 60.0,
        }
    }

    /// How far from the player it tries to stay.
    fn reach(self) -> f32 {
        match self {
            Self::Player => 0.0,
            Self::Grunt => 230.0,
            Self::Scout => 165.0,
            Self::Elite => 300.0,
        }
    }

    fn reload(self) -> f32 {
        match self {
            Self::Player => 0.24,
            Self::Grunt => 2.1,
            Self::Scout => 1.5,
            Self::Elite => 2.7,
        }
    }

    fn shell_speed(self) -> f32 {
        match self {
            Self::Player => 600.0,
            Self::Grunt => 270.0,
            Self::Scout => 330.0,
            Self::Elite => 250.0,
        }
    }

    fn worth(self) -> u32 {
        match self {
            Self::Player => 0,
            Self::Grunt => 100,
            Self::Scout => 150,
            Self::Elite => 400,
        }
    }
}

struct Tank {
    age: f32,
    aim: f32,
    body: Body,
    heading: f32,
    hull: i32,
    /// Seconds it still blinks for, having been hit.
    hurt: f32,
    kind: Kind,
    /// Seconds until it changes the way it circles.
    mind: f32,
    recoil: f32,
    reload: f32,
    side: f32,
    velocity: (f32, f32),
    x: f32,
    y: f32,
}

impl Tank {
    fn new(art: &Art, kind: Kind, x: f32, y: f32, heading: f32) -> Self {
        Self {
            age: 0.0,
            aim: heading,
            body: Body::new(art, kind.livery()),
            heading,
            hull: kind.hull(),
            hurt: 0.0,
            kind,
            mind: 1.0,
            recoil: 0.0,
            reload: 1.0,
            side: 1.0,
            velocity: (0.0, 0.0),
            x,
            y,
        }
    }

    fn radius(&self) -> f32 {
        25.0 * self.kind.scale()
    }

    fn muzzle(&self) -> (f32, f32) {
        let reach = 48.0 * self.kind.scale();

        (
            self.x + self.aim.cos() * reach,
            self.y + self.aim.sin() * reach,
        )
    }

    fn pose(&self) -> Pose {
        // It grows in as it arrives, and blinks while it is hurt.
        let grown = (self.age / 0.25).min(1.0);
        let is_dim = self.hurt > 0.0 && ((self.hurt * 24.0) as u32).is_multiple_of(2);

        Pose {
            aim: self.aim,
            hull: self.heading,
            opacity: if is_dim { 0.4 } else { 1.0 },
            recoil: self.recoil,
            scale: self.kind.scale() * (0.4 + 0.6 * grown * (2.0 - grown)),
            x: self.x,
            y: self.y,
        }
    }

    fn settle(&mut self, delta: f32) {
        self.age += delta;
        self.hurt = (self.hurt - delta).max(0.0);
        self.recoil = (self.recoil - 40.0 * delta).max(0.0);
        self.reload -= delta;
    }
}

struct Shell {
    is_ours: bool,
    life: f32,
    shade: Instance,
    instance: Instance,
    velocity: (f32, f32),
    x: f32,
    y: f32,
}

/// An animation that plays once where something happened.
struct Effect {
    life: f32,
    instance: Instance,
    x: f32,
    y: f32,
}

struct Wreck {
    body: Body,
    life: f32,
    pose: Pose,
}

struct Arrival {
    kind: Kind,
    left: f32,
    instance: Instance,
    x: f32,
    y: f32,
}

struct Kit {
    life: f32,
    instance: Instance,
    x: f32,
    y: f32,
}

/// A number written in instances of the digits.
struct Number {
    digits: Vec<Instance>,
    shown: Option<u32>,
}

impl Number {
    fn new(art: &Art, count: usize, x: f32, y: f32, scale: f32, order: f32) -> Self {
        let digits = (0..count)
            .map(|index| {
                let digit = held(art.digits, 0.0);
                digit.set_position(x + index as f32 * 14.0 * scale, y);
                digit.set_scale(scale, scale);
                digit.set_order(order);

                digit
            })
            .collect();

        Self {
            digits,
            shown: None,
        }
    }

    fn show(&mut self, value: u32) {
        if self.shown == Some(value) {
            return;
        }
        self.shown = Some(value);
        let mut rest = value;
        for digit in self.digits.iter().rev() {
            digit.set_time((rest % 10) as f32 + 0.5);
            rest /= 10;
        }
    }

    fn set_opacity(&self, opacity: f32) {
        for digit in &self.digits {
            digit.set_opacity(opacity);
        }
    }

    fn remove(self) {
        for digit in self.digits {
            digit.remove();
        }
    }
}

enum Mode {
    Title,
    Play,
    /// The player's tank burns for these seconds more.
    Dying(f32),
    /// The last card has been up for these seconds.
    Over(f32),
}

struct Treads {
    aim: Instance,
    arrivals: Vec<Arrival>,
    art: Art,
    /// The card that names a wave, its number, and how long it has shown.
    banner: Option<(Instance, Number, f32)>,
    blocks: Vec<(Instance, Instance)>,
    card: Option<Instance>,
    card_numbers: Vec<Number>,
    clock: f32,
    demo: Option<Body>,
    effects: Vec<Effect>,
    enemies: Vec<Tank>,
    ground: Instance,
    kits: Vec<Kit>,
    mode: Mode,
    pips: Vec<Instance>,
    player: Option<Tank>,
    pointer: (f32, f32),
    /// The enemies of this wave that have yet to come in.
    queue: Vec<Kind>,
    random: Random,
    score: u32,
    score_shown: Number,
    shake: f32,
    shells: Vec<Shell>,
    shift: (f32, f32),
    sounds: Sounds,
    until_arrival: f32,
    /// Whether a key ever drove the tank: until one does, holding the
    /// pointer drives it, for a screen that is touched.
    uses_keys: bool,
    wave: u32,
    wave_shown: Number,
    wrecks: Vec<Wreck>,
}

impl Treads {
    fn effect(
        &mut self,
        animation: Animation,
        at: (f32, f32),
        anchor: f32,
        scale: f32,
        turned: f32,
    ) {
        let instance = once(animation);
        instance.set_anchor(anchor, anchor);
        instance.set_scale(scale, scale);
        instance.set_rotation(turned);
        instance.set_order(STANDING + at.1 + 60.0);
        self.effects.push(Effect {
            life: animation.duration(),
            instance,
            x: at.0,
            y: at.1,
        });
    }

    fn fire(&mut self, from: (f32, f32), angle: f32, speed: f32, is_ours: bool) {
        let instance = held(self.art.shell, if is_ours { 0.0 } else { 1.0 });
        instance.set_anchor(16.0, 16.0);
        instance.set_rotation(angle);
        let shade = self.art.shadow.spawn();
        shade.set_anchor(HALF, HALF);
        shade.set_scale(0.17, 0.1);
        shade.set_rotation(angle);
        shade.set_order(SHADE + 1.0);
        self.shells.push(Shell {
            is_ours,
            life: 2.4,
            shade,
            instance,
            velocity: (angle.cos() * speed, angle.sin() * speed),
            x: from.0,
            y: from.1,
        });
        sound_at(self.sounds.shot, from.0, if is_ours { 0.7 } else { 0.4 });
        let flash = once(self.art.flash);
        flash.set_anchor(8.0, 32.0);
        flash.set_rotation(angle);
        flash.set_order(STANDING + from.1 + 40.0);
        self.effects.push(Effect {
            life: self.art.flash.duration(),
            instance: flash,
            x: from.0,
            y: from.1 - GUN_RISE,
        });
    }

    fn nearest_enemy(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        self.enemies
            .iter()
            .filter(|enemy| enemy.age > 0.3)
            .map(|enemy| ((enemy.x - x).hypot(enemy.y - y), (enemy.x, enemy.y)))
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, at)| at)
    }

    fn drive(&mut self, delta: f32) {
        let is_down = |keys: [Key; 2]| keys.iter().any(|&code| key(code).is_held());
        let mut steer = (0.0_f32, 0.0_f32);
        if is_down([Key::A, Key::Left]) {
            steer.0 -= 1.0;
        }
        if is_down([Key::D, Key::Right]) {
            steer.0 += 1.0;
        }
        if is_down([Key::W, Key::Up]) {
            steer.1 -= 1.0;
        }
        if is_down([Key::S, Key::Down]) {
            steer.1 += 1.0;
        }
        let is_space = key(Key::Space).is_held();
        if steer != (0.0, 0.0) || is_space {
            self.uses_keys = true;
        }
        let is_pressed = button(Button::Primary).is_held();
        let Some((x, y)) = self.player.as_ref().map(|tank| (tank.x, tank.y)) else {
            return;
        };
        let mut target = self.pointer;
        let mut is_firing = is_pressed || is_space;
        if !self.uses_keys {
            // A held pointer is where to go; the gun finds its own target.
            is_firing = false;
            if is_pressed {
                let (dx, dy) = (self.pointer.0 - x, self.pointer.1 - y);
                let distance = dx.hypot(dy);
                if distance > 30.0 {
                    steer = (dx / distance, dy / distance);
                }
                if let Some(enemy) = self.nearest_enemy(x, y) {
                    target = enemy;
                    is_firing = is_clear((x, y), enemy);
                }
            }
        }
        let Some(tank) = self.player.as_mut() else {
            return;
        };
        tank.settle(delta);
        let length = steer.0.hypot(steer.1);
        let speed = tank.kind.speed();
        let want = if length > 0.0 {
            (steer.0 / length * speed, steer.1 / length * speed)
        } else {
            (0.0, 0.0)
        };
        let ease = (12.0 * delta).min(1.0);
        tank.velocity.0 += (want.0 - tank.velocity.0) * ease;
        tank.velocity.1 += (want.1 - tank.velocity.1) * ease;
        let pace = tank.velocity.0.hypot(tank.velocity.1);
        if pace > 25.0 {
            // A tank goes either way along its treads: it turns to the
            // nearer end.
            let mut along = tank.velocity.1.atan2(tank.velocity.0);
            if wrap(along - tank.heading).abs() > PI / 2.0 {
                along += PI;
            }
            tank.heading = turn(tank.heading, along, 7.0 * delta);
        }
        tank.x += tank.velocity.0 * delta;
        tank.y += tank.velocity.1 * delta;
        let radius = tank.radius();
        keep_out(&mut tank.x, &mut tank.y, radius);
        tank.body.roll(pace);
        let toward = (target.1 - tank.y).atan2(target.0 - tank.x);
        tank.aim = turn(tank.aim, toward, 11.0 * delta);
        if is_firing && tank.reload <= 0.0 {
            tank.reload = tank.kind.reload();
            tank.recoil = 6.0;
            let (from, angle, speed) = (tank.muzzle(), tank.aim, tank.kind.shell_speed());
            self.fire(from, angle, speed, true);
        }
    }

    fn think(&mut self, delta: f32) {
        let target = self.player.as_ref().map(|tank| (tank.x, tank.y));
        let spots: Vec<(f32, f32)> = self.enemies.iter().map(|tank| (tank.x, tank.y)).collect();
        let mut shots = Vec::new();
        for (index, tank) in self.enemies.iter_mut().enumerate() {
            tank.settle(delta);
            let Some(target) = target else {
                tank.body.roll(0.0);
                continue;
            };
            let (dx, dy) = (target.0 - tank.x, target.1 - tank.y);
            let distance = dx.hypot(dy).max(1.0);
            let (toward_x, toward_y) = (dx / distance, dy / distance);
            tank.mind -= delta;
            if tank.mind <= 0.0 {
                tank.side = -tank.side;
                tank.mind = self.random.between(1.4, 3.6);
            }
            // Close in, back off, or circle; and keep off what is near.
            let reach = tank.kind.reach();
            let (closing, circling) = if distance > reach + 40.0 {
                (1.0, 0.45)
            } else if distance < reach - 40.0 {
                (-0.8, 0.45)
            } else {
                (0.0, 1.0)
            };
            let mut steer = (
                toward_x * closing - toward_y * tank.side * circling,
                toward_y * closing + toward_x * tank.side * circling,
            );
            for (other, &(x, y)) in spots.iter().enumerate() {
                let (away_x, away_y) = (tank.x - x, tank.y - y);
                let gap = away_x.hypot(away_y);
                if other != index && gap < 96.0 && gap > 0.01 {
                    let push = (96.0 - gap) / 96.0 * 1.6;
                    steer.0 += away_x / gap * push;
                    steer.1 += away_y / gap * push;
                }
            }
            for &(left, top) in &BLOCKS {
                let (away_x, away_y) = (tank.x - left - BLOCK / 2.0, tank.y - top - BLOCK / 2.0);
                let gap = away_x.hypot(away_y);
                if gap < 104.0 && gap > 0.01 {
                    // Off it, and around it the way the tank circles.
                    let push = (104.0 - gap) / 104.0 * 2.2;
                    steer.0 += (away_x - away_y * tank.side * 0.6) / gap * push;
                    steer.1 += (away_y + away_x * tank.side * 0.6) / gap * push;
                }
            }
            steer.0 += ((LEFT + 60.0 - tank.x).max(0.0) - (tank.x - RIGHT + 60.0).max(0.0)) / 30.0;
            steer.1 += ((TOP + 60.0 - tank.y).max(0.0) - (tank.y - BOTTOM + 60.0).max(0.0)) / 30.0;
            let urge = steer.0.hypot(steer.1);
            let mut pace = 0.0;
            if urge > 0.05 {
                // It goes the way its hull points, so it turns before it
                // gets anywhere.
                let want = steer.1.atan2(steer.0);
                tank.heading = turn(tank.heading, want, 3.2 * delta);
                pace = tank.kind.speed() * wrap(want - tank.heading).cos().max(0.0) * urge.min(1.0);
            }
            tank.velocity = (tank.heading.cos() * pace, tank.heading.sin() * pace);
            tank.x += tank.velocity.0 * delta;
            tank.y += tank.velocity.1 * delta;
            let radius = tank.radius();
            keep_out(&mut tank.x, &mut tank.y, radius);
            tank.body.roll(pace);
            let toward = dy.atan2(dx);
            tank.aim = turn(tank.aim, toward, 2.6 * delta);
            let is_ready = tank.age > 0.5 && tank.reload <= 0.0;
            if is_ready
                && wrap(toward - tank.aim).abs() < 0.1
                && distance < 640.0
                && is_clear((tank.x, tank.y), target)
            {
                tank.reload = tank.kind.reload() * self.random.between(0.85, 1.3);
                tank.recoil = 6.0;
                shots.push((tank.muzzle(), tank.aim, tank.kind));
            }
        }
        for (from, angle, kind) in shots {
            let speed = kind.shell_speed();
            self.fire(from, angle, speed, false);
            if kind == Kind::Elite {
                self.fire(from, angle - 0.22, speed, false);
                self.fire(from, angle + 0.22, speed, false);
            }
        }
    }

    /// Two tanks do not stand in one place.
    fn part(&mut self) {
        for first in 0..self.enemies.len() {
            for second in first + 1..self.enemies.len() {
                let (head, tail) = self.enemies.split_at_mut(second);
                shove(&mut head[first], &mut tail[0]);
            }
        }
        if let Some(player) = self.player.as_mut() {
            for enemy in &mut self.enemies {
                shove(player, enemy);
            }
        }
    }

    fn fly(&mut self, delta: f32) {
        let mut index = 0;
        while index < self.shells.len() {
            let shell = &mut self.shells[index];
            shell.x += shell.velocity.0 * delta;
            shell.y += shell.velocity.1 * delta;
            shell.life -= delta;
            let (x, y, is_ours) = (shell.x, shell.y, shell.is_ours);
            let is_out = x < LEFT || x > RIGHT || y < TOP || y > BOTTOM;
            let mut is_spent = shell.life <= 0.0;
            if is_out || is_in_block(x, y, 3.0) {
                is_spent = true;
                self.effect(self.art.spark, (x, y - GUN_RISE), 24.0, 0.8, 0.0);
            } else if is_ours {
                let struck = self
                    .enemies
                    .iter()
                    .position(|tank| (tank.x - x).hypot(tank.y - y) < tank.radius());
                if let Some(struck) = struck {
                    is_spent = true;
                    self.strike(struck, (x, y));
                }
            } else if self
                .player
                .as_ref()
                .is_some_and(|tank| (tank.x - x).hypot(tank.y - y) < tank.radius() * 0.9)
            {
                is_spent = true;
                self.wound((x, y));
            }
            if is_spent {
                let shell = self.shells.swap_remove(index);
                shell.instance.remove();
                shell.shade.remove();
            } else {
                index += 1;
            }
        }
    }

    /// One of the player's shells met an enemy.
    fn strike(&mut self, index: usize, at: (f32, f32)) {
        self.effect(self.art.spark, (at.0, at.1 - GUN_RISE), 24.0, 1.0, 0.0);
        let tank = &mut self.enemies[index];
        tank.hull -= 1;
        tank.hurt = 0.16;
        if tank.hull > 0 {
            sound_at(self.sounds.hit, at.0, 0.6);

            return;
        }
        let tank = self.enemies.swap_remove(index);
        let size = tank.kind.scale();
        sound_at(self.sounds.boom, tank.x, 0.8);
        self.effect(
            self.art.boom,
            (tank.x, tank.y - 8.0),
            96.0,
            size,
            self.clock * 7.0,
        );
        self.shake = self.shake.max(5.0 * size);
        self.score += tank.kind.worth() * self.wave.max(1);
        emit("score", self.score as f32);
        let hull = self.player.as_ref().map_or(FULL_HULL, |player| player.hull);
        if self.kits.is_empty() && hull < FULL_HULL && self.random.unit() < 0.22 {
            self.drop_kit((tank.x, tank.y));
        }
        tank.body.burn();
        let mut pose = tank.pose();
        pose.opacity = 1.0;
        self.wrecks.push(Wreck {
            body: tank.body,
            life: 1.8,
            pose,
        });
    }

    /// An enemy's shell met the player.
    fn wound(&mut self, at: (f32, f32)) {
        let Some(tank) = self.player.as_mut() else {
            return;
        };
        if tank.hurt > 0.0 || tank.hull <= 0 {
            return;
        }
        tank.hull -= 1;
        tank.hurt = 0.9;
        let (hull, x, y) = (tank.hull, tank.x, tank.y);
        self.shake = self.shake.max(9.0);
        self.effect(self.art.spark, (at.0, at.1 - GUN_RISE), 24.0, 1.3, 0.0);
        emit("hull", hull as f32);
        self.show_hull(hull);
        if hull > 0 {
            sound_at(self.sounds.hurt, x, 0.9);

            return;
        }
        sound_at(self.sounds.boom, x, 1.0);
        self.effect(self.art.boom, (x, y - 8.0), 96.0, 1.5, 0.4);
        self.shake = 14.0;
        if let Some(tank) = self.player.as_mut() {
            tank.body.burn();
            tank.hurt = 0.0;
            tank.velocity = (0.0, 0.0);
        }
        self.mode = Mode::Dying(1.3);
    }

    fn show_hull(&self, hull: i32) {
        for (index, pip) in self.pips.iter().enumerate() {
            pip.set_time(if (index as i32) < hull { 0.5 } else { 1.5 });
        }
    }

    fn drop_kit(&mut self, at: (f32, f32)) {
        let instance = self.art.repair.spawn();
        instance.set_anchor(32.0, 66.0);
        let (mut x, mut y) = at;
        keep_out(&mut x, &mut y, 30.0);
        self.kits.push(Kit {
            life: 11.0,
            instance,
            x,
            y,
        });
    }

    fn collect(&mut self, delta: f32) {
        let player = self.player.as_ref().map(|tank| (tank.x, tank.y));
        let mut index = 0;
        while index < self.kits.len() {
            let kit = &mut self.kits[index];
            kit.life -= delta;
            let is_taken = player.is_some_and(|(x, y)| (kit.x - x).hypot(kit.y - y) < 36.0);
            if is_taken || kit.life <= 0.0 {
                let kit = self.kits.swap_remove(index);
                kit.instance.remove();
                if is_taken {
                    sound_at(self.sounds.pickup, kit.x, 0.7);
                    self.effect(self.art.spark, (kit.x, kit.y - 20.0), 24.0, 1.6, 0.0);
                    if let Some(tank) = self.player.as_mut() {
                        tank.hull = (tank.hull + 2).min(FULL_HULL);
                        let hull = tank.hull;
                        emit("hull", hull as f32);
                        self.show_hull(hull);
                    }
                }
            } else {
                // It blinks before it goes.
                let is_dim = kit.life < 3.0 && ((kit.life * 8.0) as u32).is_multiple_of(2);
                kit.instance.set_opacity(if is_dim { 0.35 } else { 1.0 });
                index += 1;
            }
        }
    }

    /// The enemies of a wave: more each time, then faster ones, then
    /// heavy ones.
    fn muster(&mut self) {
        self.wave += 1;
        emit("wave", self.wave as f32);
        sound_at(self.sounds.wave, CENTER.0, 0.6);
        self.wave_shown.show(self.wave);
        let wave = self.wave;
        self.queue = (0..(2 + wave).min(10))
            .map(|index| {
                if wave >= 3 && index % 4 == 3 {
                    Kind::Elite
                } else if wave >= 2 && index % 3 == 1 {
                    Kind::Scout
                } else {
                    Kind::Grunt
                }
            })
            .collect();
        let card = once(self.art.wave);
        card.set_position(300.0, 236.0);
        card.set_order(CARD - 10.0);
        let mut number = Number::new(&self.art, 2, 522.0, 238.0, 3.0, CARD - 9.0);
        number.show(self.wave);
        number.set_opacity(0.0);
        self.banner = Some((card, number, 0.0));
        self.until_arrival = 1.5;
        if self.wave > 1 && self.kits.is_empty() {
            let at = (
                self.random.between(120.0, 840.0),
                self.random.between(120.0, 540.0),
            );
            self.drop_kit(at);
        }
    }

    fn arrive(&mut self, delta: f32) {
        let mut is_shown = false;
        if let Some((_, number, age)) = self.banner.as_mut() {
            *age += delta;
            number.set_opacity((*age / 0.18).min(1.0).min((1.8 - *age) / 0.4).max(0.0));
            is_shown = *age < 1.8;
        }
        if !is_shown {
            if let Some((card, number, _)) = self.banner.take() {
                card.remove();
                number.remove();
            }
        }
        let mut index = 0;
        while index < self.arrivals.len() {
            self.arrivals[index].left -= delta;
            if self.arrivals[index].left > 0.0 {
                index += 1;
                continue;
            }
            let arrival = self.arrivals.swap_remove(index);
            arrival.instance.remove();
            let toward = (CENTER.1 - arrival.y).atan2(CENTER.0 - arrival.x);
            let mut tank = Tank::new(&self.art, arrival.kind, arrival.x, arrival.y, toward);
            tank.reload = self.random.between(0.9, 1.8);
            tank.side = if self.random.unit() < 0.5 { -1.0 } else { 1.0 };
            self.enemies.push(tank);
        }
        self.until_arrival -= delta;
        let most = (2 + self.wave / 2).min(5) as usize;
        if self.queue.is_empty()
            || self.until_arrival > 0.0
            || self.enemies.len() + self.arrivals.len() >= most
        {
            return;
        }
        // A gate away from the player, with nobody standing in it.
        let player = self.player.as_ref().map_or(CENTER, |tank| (tank.x, tank.y));
        let start = (self.random.unit() * GATES.len() as f32) as usize;
        let gate = (0..GATES.len())
            .map(|step| GATES[(start + step) % GATES.len()])
            .find(|&(x, y)| {
                (player.0 - x).hypot(player.1 - y) > 230.0
                    && self
                        .enemies
                        .iter()
                        .all(|tank| (tank.x - x).hypot(tank.y - y) > 70.0)
                    && self
                        .arrivals
                        .iter()
                        .all(|other| (other.x - x).hypot(other.y - y) > 70.0)
            });
        let (Some((x, y)), Some(kind)) = (gate, self.queue.last().copied()) else {
            return;
        };
        self.queue.pop();
        let instance = once(self.art.spawn);
        instance.set_anchor(HALF, HALF);
        instance.set_scale(kind.scale(), kind.scale());
        instance.set_order(SHADE + 2.0);
        self.arrivals.push(Arrival {
            kind,
            left: self.art.spawn.duration(),
            instance,
            x,
            y,
        });
        self.until_arrival = 0.75;
    }

    fn pass(&mut self, delta: f32) {
        let mut index = 0;
        while index < self.effects.len() {
            self.effects[index].life -= delta;
            if self.effects[index].life <= 0.0 {
                self.effects.swap_remove(index).instance.remove();
            } else {
                index += 1;
            }
        }
        let mut index = 0;
        while index < self.wrecks.len() {
            let wreck = &mut self.wrecks[index];
            wreck.life -= delta;
            wreck.pose.opacity = (wreck.life / 0.6).clamp(0.0, 1.0);
            if wreck.life <= 0.0 {
                self.wrecks.swap_remove(index).body.remove();
            } else {
                index += 1;
            }
        }
        self.shake = (self.shake - self.shake * 9.0 * delta - 2.0 * delta).max(0.0);
        self.shift = if self.shake > 0.0 {
            (
                self.random.between(-1.0, 1.0) * self.shake,
                self.random.between(-1.0, 1.0) * self.shake,
            )
        } else {
            (0.0, 0.0)
        };
    }

    fn begin(&mut self) {
        self.clear();
        if let Some(demo) = self.demo.take() {
            demo.remove();
        }
        // No clock is given a script: how long the player took to start
        // is what makes one game unlike the last.
        self.random = Random::new(value("seed") as u32 ^ (self.clock * 1000.0) as u32);
        self.player = Some(Tank::new(
            &self.art,
            Kind::Player,
            CENTER.0,
            CENTER.1,
            -PI / 2.0,
        ));
        self.score = 0;
        self.wave = 0;
        self.show_hull(FULL_HULL);
        self.mode = Mode::Play;
        emit("start", 1.0);
    }

    /// Takes a game off the stage.
    fn clear(&mut self) {
        if let Some(card) = self.card.take() {
            card.remove();
        }
        for number in self.card_numbers.drain(..) {
            number.remove();
        }
        if let Some((card, number, _)) = self.banner.take() {
            card.remove();
            number.remove();
        }
        if let Some(tank) = self.player.take() {
            tank.body.remove();
        }
        for tank in self.enemies.drain(..) {
            tank.body.remove();
        }
        for wreck in self.wrecks.drain(..) {
            wreck.body.remove();
        }
        for shell in self.shells.drain(..) {
            shell.instance.remove();
            shell.shade.remove();
        }
        for effect in self.effects.drain(..) {
            effect.instance.remove();
        }
        for arrival in self.arrivals.drain(..) {
            arrival.instance.remove();
        }
        for kit in self.kits.drain(..) {
            kit.instance.remove();
        }
        self.queue.clear();
    }

    fn end(&mut self) {
        let card = self.art.over.spawn();
        card.set_order(CARD);
        self.card = Some(card);
        let mut score = Number::new(&self.art, 6, 480.0, 296.0, 2.0, CARD + 1.0);
        score.show(self.score);
        let mut wave = Number::new(&self.art, 2, 480.0, 348.0, 2.0, CARD + 1.0);
        wave.show(self.wave);
        self.card_numbers = vec![score, wave];
        self.mode = Mode::Over(0.0);
        sound_at(self.sounds.over, CENTER.0, 0.7);
        emit("over", self.score as f32);
    }

    fn is_asked(&self) -> bool {
        button(Button::Primary).went_down()
            || key(Key::Space).went_down()
            || key(Key::Enter).went_down()
    }

    fn draw(&mut self) {
        let (shift_x, shift_y) = self.shift;
        self.ground.set_position(shift_x, shift_y);
        for (&(left, top), (block, shade)) in BLOCKS.iter().zip(&self.blocks) {
            block.set_position(left + shift_x, top - BLOCK_RISE + shift_y);
            shade.set_position(left + shift_x, top - 16.0 + shift_y);
        }
        let shifted = |mut pose: Pose| {
            pose.x += shift_x;
            pose.y += shift_y;
            pose
        };
        for tank in self.enemies.iter_mut().chain(&mut self.player) {
            let pose = shifted(tank.pose());
            tank.body.place(pose, STANDING + tank.y, SHADE);
        }
        for wreck in &mut self.wrecks {
            wreck
                .body
                .place(shifted(wreck.pose), STANDING + wreck.pose.y, SHADE);
        }
        for shell in &self.shells {
            shell
                .instance
                .set_position(shell.x + shift_x, shell.y - GUN_RISE + shift_y);
            shell.instance.set_order(STANDING + shell.y + 20.0);
            shell
                .shade
                .set_position(shell.x + 3.0 + shift_x, shell.y + 5.0 + shift_y);
        }
        for effect in &self.effects {
            effect
                .instance
                .set_position(effect.x + shift_x, effect.y + shift_y);
        }
        for arrival in &self.arrivals {
            arrival
                .instance
                .set_position(arrival.x + shift_x, arrival.y + shift_y);
        }
        for kit in &self.kits {
            kit.instance.set_position(kit.x + shift_x, kit.y + shift_y);
            kit.instance.set_order(STANDING + kit.y);
        }
        if let Some(demo) = self.demo.as_mut() {
            let pose = Pose {
                aim: 0.6 - self.clock * 0.9,
                hull: self.clock * 0.5,
                opacity: 1.0,
                recoil: 0.0,
                scale: 1.9,
                x: 480.0,
                y: 300.0,
            };
            demo.place(pose, CARD + 2.0, CARD + 1.0);
            demo.roll(40.0);
        }
        let is_aiming = matches!(self.mode, Mode::Play) && self.uses_keys;
        self.aim.set_opacity(if is_aiming { 1.0 } else { 0.0 });
        self.aim.set_position(self.pointer.0, self.pointer.1);
        self.score_shown.show(self.score);
    }
}

fn shove(first: &mut Tank, second: &mut Tank) {
    let (dx, dy) = (second.x - first.x, second.y - first.y);
    let (distance, room) = (dx.hypot(dy), first.radius() + second.radius());
    if distance >= room || distance < 1e-3 {
        return;
    }
    let (push_x, push_y) = (
        dx / distance * (room - distance) / 2.0,
        dy / distance * (room - distance) / 2.0,
    );
    first.x -= push_x;
    first.y -= push_y;
    second.x += push_x;
    second.y += push_y;
    let (first_radius, second_radius) = (first.radius(), second.radius());
    keep_out(&mut first.x, &mut first.y, first_radius);
    keep_out(&mut second.x, &mut second.y, second_radius);
}

impl Script for Treads {
    fn init() -> Self {
        let art = Art {
            block: named("block"),
            block_shade: named("bshadow"),
            boom: named("boom"),
            cap: named("cap"),
            deck: named("deck"),
            digits: named("digits"),
            flash: named("flash"),
            hull: named("hull"),
            over: named("over"),
            pip: named("pip"),
            repair: named("repair"),
            shadow: named("shadow"),
            shell: named("shell"),
            spark: named("spark"),
            spawn: named("spawn"),
            title: named("title"),
            tracks: named("tracks"),
            turret: named("turret"),
            wave: named("wave"),
        };
        let sounds = Sounds {
            boom: sound("boom.mp3"),
            hit: sound("hit.mp3"),
            hurt: sound("hurt.mp3"),
            over: sound("over.mp3"),
            pickup: sound("pickup.mp3"),
            shot: sound("shot.mp3"),
            wave: sound("wave.mp3"),
        };
        let ground = named("ground").spawn();
        ground.set_order(ON_FLOOR);
        let blocks = BLOCKS
            .iter()
            .map(|&(left, top)| {
                let shade = art.block_shade.spawn();
                shade.set_order(ON_FLOOR + 1.0);
                // One against the wall would shade the wall's top.
                if left + BLOCK >= RIGHT {
                    shade.set_opacity(0.0);
                }
                let block = art.block.spawn();
                block.set_order(STANDING + top + BLOCK);

                (block, shade)
            })
            .collect();
        let hud = named("hud").spawn();
        hud.set_order(HUD);
        let pips = (0..FULL_HULL)
            .map(|index| {
                let pip = held(art.pip, 0.0);
                pip.set_position(92.0 + index as f32 * 20.0, 5.0);
                pip.set_order(HUD + 1.0);

                pip
            })
            .collect();
        let aim = named("aim").spawn();
        aim.set_anchor(32.0, 32.0);
        aim.set_order(CARD + 100.0);
        aim.set_opacity(0.0);
        let card = art.title.spawn();
        card.set_order(CARD);
        let mut score_shown = Number::new(&art, 6, 846.0, 4.0, 1.0, HUD + 1.0);
        score_shown.show(0);
        let mut wave_shown = Number::new(&art, 2, 478.0, 4.0, 1.0, HUD + 1.0);
        wave_shown.show(0);

        Self {
            aim,
            arrivals: Vec::new(),
            art,
            banner: None,
            blocks,
            card: Some(card),
            card_numbers: Vec::new(),
            clock: 0.0,
            demo: Some(Body::new(&art, 0.0)),
            effects: Vec::new(),
            enemies: Vec::new(),
            ground,
            kits: Vec::new(),
            mode: Mode::Title,
            pips,
            player: None,
            pointer: CENTER,
            queue: Vec::new(),
            random: Random::new(1),
            score: 0,
            score_shown,
            shake: 0.0,
            shells: Vec::new(),
            shift: (0.0, 0.0),
            sounds,
            until_arrival: 0.0,
            uses_keys: false,
            wave: 0,
            wave_shown,
            wrecks: Vec::new(),
        }
    }

    fn update(&mut self, delta: f32) {
        // A tab that was hidden comes back with one long frame.
        let delta = delta.min(0.05);
        self.clock += delta;
        let (x, y) = pointer();
        if x.is_finite() && y.is_finite() {
            self.pointer = (x, y);
        }
        match self.mode {
            Mode::Title => {
                if self.is_asked() {
                    self.begin();
                }
            }
            Mode::Play => {
                if self.enemies.is_empty()
                    && self.arrivals.is_empty()
                    && self.queue.is_empty()
                    && self.banner.is_none()
                {
                    self.muster();
                }
                self.arrive(delta);
                self.drive(delta);
                self.think(delta);
                self.part();
                self.fly(delta);
                self.collect(delta);
            }
            Mode::Dying(left) => {
                self.think(delta);
                self.fly(delta);
                if left > delta {
                    self.mode = Mode::Dying(left - delta);
                } else {
                    self.end();
                }
            }
            Mode::Over(age) => {
                self.think(delta);
                self.fly(delta);
                self.mode = Mode::Over(age + delta);
                if age > 0.5 && self.is_asked() {
                    self.begin();
                }
            }
        }
        self.pass(delta);
        self.draw();
    }
}

script!(Treads);
