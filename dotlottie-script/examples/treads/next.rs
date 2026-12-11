//! The script interface Treads was written for, on top of this one.
//!
//! There, a script composes instances of the file's animations: each one
//! placed by a position, an anchor, a scale and a turn, drawn in the order
//! of a number, on a clock of its own; and it asks what the keys and the
//! pointer are doing rather than being told. Here an instance is an
//! [`dl::Animation`] node, and what the game wrote in an update is sent on
//! when the update returns: the transforms in one call, the nodes put in
//! order only when the order changed.
//!
//! Only what Treads uses is here.

use dotlottie_script as dl;
use std::cell::RefCell;

/// How loud the game is, under what it asks for.
const LOUDNESS: f32 = 0.5;

const HELD: u32 = 1;
const WENT_DOWN: u32 = 2;
const CAME_UP: u32 = 4;

/// What is known of an animation of the file.
struct Kind {
    id: String,
    duration: f32,
    frames_a_second: f32,
}

struct Sprite {
    node: dl::Animation,
    frames_a_second: f32,
    position: (f32, f32),
    anchor: (f32, f32),
    scale: (f32, f32),
    rotation: f32,
    opacity: f32,
    rate: f32,
    order: f32,
    /// Counts up: of two with the same order, the later made is above.
    made: u32,
    is_moved: bool,
}

struct World {
    kinds: Vec<Kind>,
    /// By handle; `None` where one was removed.
    sprites: Vec<Option<Sprite>>,
    free: Vec<u32>,
    made: u32,
    layer: Option<dl::Group>,
    /// The handles from the lowest drawn to the highest, as the nodes are.
    stack: Vec<u32>,
    is_reordered: bool,
    /// The sounds asked for in this update, and how loud.
    voices: Vec<(dl::Sound, f32)>,
    pointer: (f32, f32),
    finger: Option<u32>,
    button: u32,
    keys: [u32; Key::COUNT],
}

thread_local! {
    static WORLD: RefCell<World> = const {
        RefCell::new(World {
            kinds: Vec::new(),
            sprites: Vec::new(),
            free: Vec::new(),
            made: 0,
            layer: None,
            stack: Vec::new(),
            is_reordered: false,
            voices: Vec::new(),
            pointer: (f32::NAN, f32::NAN),
            finger: None,
            button: 0,
            keys: [0; Key::COUNT],
        })
    };
}

fn world<T>(run: impl FnOnce(&mut World) -> T) -> T {
    WORLD.with_borrow_mut(run)
}

impl World {
    fn layer(&mut self) -> dl::Group {
        *self
            .layer
            .get_or_insert_with(|| dl::Group::new().add_to(dl::stage::root()))
    }

    fn write(&mut self, handle: u32, write: impl FnOnce(&mut Sprite)) {
        if let Some(Some(sprite)) = self.sprites.get_mut(handle as usize) {
            write(sprite);
        }
    }

    /// Sends on what the update wrote.
    fn flush(&mut self) {
        let (mut nodes, mut transforms) = (Vec::new(), Vec::new());
        for sprite in self.sprites.iter_mut().flatten() {
            if !sprite.is_moved {
                continue;
            }
            sprite.is_moved = false;
            let (sin, cos) = sprite.rotation.sin_cos();
            let (a, b) = (cos * sprite.scale.0, -sin * sprite.scale.1);
            let (c, d) = (sin * sprite.scale.0, cos * sprite.scale.1);
            let (x, y) = sprite.anchor;
            nodes.push(dl::Node::from(sprite.node));
            transforms.push(dl::Transform {
                a,
                b,
                c,
                d,
                tx: sprite.position.0 - (a * x + b * y),
                ty: sprite.position.1 - (c * x + d * y),
            });
        }
        dl::stage::set_transforms(&nodes, &transforms);

        if self.is_reordered {
            self.is_reordered = false;
            self.restack();
        }

        for (sound, loudness) in self.voices.drain(..) {
            sound.play_with(loudness * LOUDNESS, 1.0);
        }

        self.button &= HELD;
        for key in &mut self.keys {
            *key &= HELD;
        }
    }

    /// Puts the nodes in the order of the sprites. Those that stay lowest,
    /// in the order they had, are left alone.
    fn restack(&mut self) {
        let sprites = &self.sprites;
        let key = |handle: &u32| {
            let sprite = sprites[*handle as usize].as_ref();
            sprite.map_or((0.0, 0), |sprite| (sprite.order, sprite.made))
        };
        let mut wanted: Vec<u32> = (0..sprites.len() as u32)
            .filter(|&handle| sprites[handle as usize].is_some())
            .collect();
        wanted.sort_by(|one, other| {
            let ((order, made), (other_order, other_made)) = (key(one), key(other));
            order.total_cmp(&other_order).then(made.cmp(&other_made))
        });

        self.stack
            .retain(|&handle| sprites[handle as usize].is_some());
        let kept = wanted
            .iter()
            .zip(&self.stack)
            .take_while(|(wanted, stacked)| wanted == stacked)
            .count();
        let layer = self.layer();
        for &handle in &wanted[kept..] {
            if let Some(sprite) = &self.sprites[handle as usize] {
                sprite.node.add_to(layer);
            }
        }
        self.stack = wanted;
    }
}

/// An animation of the file: what instances are made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Animation(u32);

/// The animation of that id, as the file's manifest lists it.
pub fn animation(id: &str) -> Option<Animation> {
    world(|world| {
        if let Some(known) = world.kinds.iter().position(|kind| kind.id == id) {
            return Some(Animation(known as u32));
        }
        let probe = dl::Animation::load(id)?;
        let duration = probe.duration();
        let frames_a_second = if duration > 0.0 {
            probe.total_frames() / duration
        } else {
            60.0
        };
        probe.destroy();
        world.kinds.push(Kind {
            id: id.to_owned(),
            duration,
            frames_a_second,
        });

        Some(Animation(world.kinds.len() as u32 - 1))
    })
}

impl Animation {
    /// A new instance of it, over the instances there are, its top left
    /// corner at the stage's, playing in a loop on a clock of its own.
    pub fn spawn(&self) -> Instance {
        world(|world| {
            let kind = &world.kinds[self.0 as usize];
            let frames_a_second = kind.frames_a_second;
            let Some(node) = dl::Animation::load(&kind.id) else {
                return Instance(u32::MAX);
            };
            node.looping(true).play().add_to(world.layer());
            world.made += 1;
            let sprite = Sprite {
                node,
                frames_a_second,
                position: (0.0, 0.0),
                anchor: (0.0, 0.0),
                scale: (1.0, 1.0),
                rotation: 0.0,
                opacity: 1.0,
                rate: 1.0,
                order: 0.0,
                made: world.made,
                is_moved: false,
            };
            world.is_reordered = true;
            let handle = match world.free.pop() {
                Some(handle) => {
                    world.sprites[handle as usize] = Some(sprite);
                    handle
                }
                None => {
                    world.sprites.push(Some(sprite));
                    world.sprites.len() as u32 - 1
                }
            };

            Instance(handle)
        })
    }

    /// How long it is, in seconds.
    pub fn duration(&self) -> f32 {
        world(|world| world.kinds[self.0 as usize].duration)
    }
}

/// An animation on the stage, made by [`Animation::spawn`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Instance(u32);

impl Instance {
    fn write(&self, write: impl FnOnce(&mut Sprite)) {
        world(|world| world.write(self.0, write));
    }

    /// Where its anchor is, in pixels of the stage.
    pub fn set_position(&self, x: f32, y: f32) {
        self.write(|sprite| {
            sprite.position = (x, y);
            sprite.is_moved = true;
        });
    }

    /// The point of it that its position places, and that it turns and
    /// grows about.
    pub fn set_anchor(&self, x: f32, y: f32) {
        self.write(|sprite| {
            sprite.anchor = (x, y);
            sprite.is_moved = true;
        });
    }

    /// 1 is its own size.
    pub fn set_scale(&self, x: f32, y: f32) {
        self.write(|sprite| {
            sprite.scale = (x, y);
            sprite.is_moved = true;
        });
    }

    /// In radians; a positive one turns it with the clock.
    pub fn set_rotation(&self, radians: f32) {
        self.write(|sprite| {
            sprite.rotation = radians;
            sprite.is_moved = true;
        });
    }

    /// From 0, unseen, to 1.
    pub fn set_opacity(&self, opacity: f32) {
        self.write(|sprite| {
            if sprite.opacity != opacity {
                sprite.opacity = opacity;
                sprite.node.opacity(opacity);
            }
        });
    }

    /// The higher is drawn above; ones as high as each other are drawn in
    /// the order they were made.
    pub fn set_order(&self, order: f32) {
        world(|world| {
            let mut is_changed = false;
            world.write(self.0, |sprite| {
                is_changed = sprite.order != order;
                sprite.order = order;
            });
            world.is_reordered |= is_changed;
        });
    }

    /// The second it is at.
    pub fn set_time(&self, seconds: f32) {
        self.write(|sprite| {
            sprite.node.set_frame(seconds * sprite.frames_a_second);
        });
    }

    /// Seconds of it a second: 1 as made, 0 held, negative backwards.
    pub fn set_rate(&self, rate: f32) {
        self.write(|sprite| {
            if sprite.rate == rate {
                return;
            }
            sprite.rate = rate;
            if rate == 0.0 {
                sprite.node.pause();
                return;
            }
            let mode = if rate < 0.0 {
                dl::Mode::Reverse
            } else {
                dl::Mode::Forward
            };
            sprite.node.mode(mode).speed(rate.abs()).play();
        });
    }

    /// Holds it where it is.
    pub fn pause(&self) {
        self.set_rate(0.0);
    }

    /// Whether it starts over at the end.
    pub fn set_looping(&self, is_looping: bool) {
        self.write(|sprite| {
            sprite.node.looping(is_looping);
        });
    }

    /// Takes it off the stage.
    pub fn remove(self) {
        world(|world| {
            let Some(slot) = world.sprites.get_mut(self.0 as usize) else {
                return;
            };
            if let Some(sprite) = slot.take() {
                sprite.node.destroy();
                world.free.push(self.0);
            }
        });
    }
}

/// A sound of the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sound(dl::Sound);

/// The sound of that file name.
pub fn sound(id: &str) -> Option<Sound> {
    dl::Sound::load(id).map(Sound)
}

impl Sound {
    /// Plays it once, when the update returns.
    pub fn play(&self) -> Voice {
        world(|world| {
            world.voices.push((self.0, 1.0));
            Voice(world.voices.len() as u32 - 1)
        })
    }
}

/// A sound about to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Voice(u32);

impl Voice {
    /// How loud it is to the left and to the right. It plays to both as
    /// loud as the louder: there are no sides to a sound here.
    pub fn set_gain(&self, left: f32, right: f32) {
        world(|world| {
            if let Some((_, loudness)) = world.voices.get_mut(self.0 as usize) {
                *loudness = left.max(right);
            }
        });
    }
}

/// Whether a key or a button is held, and what it did since the last
/// update.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Press(u32);

impl Press {
    pub fn is_held(&self) -> bool {
        self.0 & HELD != 0
    }

    /// It went down since the last update.
    pub fn went_down(&self) -> bool {
        self.0 & WENT_DOWN != 0
    }
}

fn pressed(state: &mut u32, is_down: bool) {
    if is_down {
        *state |= HELD | WENT_DOWN;
    } else {
        *state = *state & !HELD | CAME_UP;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    A,
    D,
    S,
    W,
    Left,
    Right,
    Up,
    Down,
    Space,
    Enter,
}

impl Key {
    const COUNT: usize = 10;

    /// The key the web names so.
    fn named(name: &str) -> Option<Self> {
        Some(match name {
            "a" | "A" => Self::A,
            "d" | "D" => Self::D,
            "s" | "S" => Self::S,
            "w" | "W" => Self::W,
            "ArrowLeft" => Self::Left,
            "ArrowRight" => Self::Right,
            "ArrowUp" => Self::Up,
            "ArrowDown" => Self::Down,
            " " => Self::Space,
            "Enter" => Self::Enter,
            _ => return None,
        })
    }
}

pub fn key(key: Key) -> Press {
    world(|world| Press(world.keys[key as usize]))
}

/// A button of the pointer. A touch is the primary one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
}

pub fn button(_button: Button) -> Press {
    world(|world| Press(world.button))
}

/// Where the pointer is on the stage, in its pixels.
pub fn pointer() -> (f32, f32) {
    world(|world| world.pointer)
}

/// Tells the program the player runs in that something happened.
pub fn emit(name: &str, value: f32) {
    dl::emit(&format!("{name}:{value}"));
}

/// A number that program set by name. It can set none here.
pub fn value(_name: &str) -> f32 {
    0.0
}

/// A number from 0 up to 1 that differs each call and is the same each run.
pub struct Random(u32);

impl Random {
    pub fn new(seed: u32) -> Self {
        let mut random = Self(seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B | 1);
        for _ in 0..8 {
            random.unit();
        }

        random
    }

    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;

        (self.0 >> 8) as f32 / (1_u32 << 24) as f32
    }

    /// A number from `low` up to `high`.
    pub fn between(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
}

/// What a script is there: made once, then updated before every frame.
pub trait Script: Sized + 'static {
    fn init() -> Self;

    fn update(&mut self, delta: f32);
}

/// The first finger down is the pointer until it lifts.
pub fn on_pointer(pointer: dl::Pointer) {
    world(|world| {
        match pointer.kind {
            dl::PointerKind::Down if world.finger.is_none() => {
                world.finger = Some(pointer.id);
                pressed(&mut world.button, true);
            }
            dl::PointerKind::Up if world.finger == Some(pointer.id) => {
                world.finger = None;
                pressed(&mut world.button, false);
            }
            dl::PointerKind::Move | dl::PointerKind::Enter => {}
            _ => return,
        }
        if world.finger.is_none_or(|finger| finger == pointer.id) {
            world.pointer = (pointer.x, pointer.y);
        }
    });
}

pub fn on_key(key: dl::Key) {
    if let Some(named) = Key::named(key.name) {
        world(|world| pressed(&mut world.keys[named as usize], key.down));
    }
}

pub fn flush() {
    world(World::flush);
}

/// Makes a [`Script`] of that interface the script of this module.
macro_rules! script {
    ($script:ty) => {
        struct Port($script);

        impl dotlottie_script::Script for Port {
            fn init() -> Self {
                std::panic::set_hook(Box::new(|panic| dotlottie_script::log(&panic.to_string())));
                let game = <$script as $crate::next::Script>::init();
                $crate::next::flush();

                Self(game)
            }

            fn update(&mut self, delta: f32) {
                $crate::next::Script::update(&mut self.0, delta);
                $crate::next::flush();
            }

            fn pointer(&mut self, pointer: dotlottie_script::Pointer) {
                $crate::next::on_pointer(pointer);
            }

            fn key(&mut self, key: dotlottie_script::Key) {
                $crate::next::on_key(key);
            }
        }

        dotlottie_script::script!(Port);
    };
}

pub(crate) use script;
