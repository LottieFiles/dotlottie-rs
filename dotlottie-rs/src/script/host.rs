//! The functions a script imports, independent of the engine that runs it.

use std::collections::VecDeque;
use std::ffi::CString;

use super::{MachineCommand, MachineEvent, Mem, ScriptEvent, Workers};
use crate::scene::{
    Affine, BlendMode, ColorStop, Error, FillRule, Gradient, MaskMode, NodeId, Result, Scene,
    Spread, StrokeCap, StrokeJoin, TextWrap,
};
use crate::{ColorSlot, Mode, Player, Rgba, ScalarSlot, Segment, SlotType, Status, VectorSlot};

pub(super) const NONE: u32 = u32::MAX;

const BAD_MEMORY: i32 = -10;
#[cfg(not(feature = "audio"))]
const UNSUPPORTED: i32 = -11;

const MAX_NAME: u32 = 1024;
const MAX_TEXT: u32 = 64 << 10;
const MAX_EVENTS: usize = 64;
const MAX_JOB: u32 = 16 << 20;
const MAX_REPLIES: usize = 256;
const MAX_MACHINE: usize = 256;

// Fuel taken for work the engine cannot meter.
const LOAD_COST: u64 = 2_000_000;
// An animation costs by its size: about what reading it takes the host.
const ANIMATION_COST: u64 = 20_000;
const ANIMATION_BYTE_COST: u64 = 16;

const BLENDS: [BlendMode; 17] = [
    BlendMode::Normal,
    BlendMode::Multiply,
    BlendMode::Screen,
    BlendMode::Overlay,
    BlendMode::Darken,
    BlendMode::Lighten,
    BlendMode::ColorDodge,
    BlendMode::ColorBurn,
    BlendMode::HardLight,
    BlendMode::SoftLight,
    BlendMode::Difference,
    BlendMode::Exclusion,
    BlendMode::Hue,
    BlendMode::Saturation,
    BlendMode::Color,
    BlendMode::Luminosity,
    BlendMode::Add,
];
const MASKS: [MaskMode; 4] = [
    MaskMode::Alpha,
    MaskMode::InverseAlpha,
    MaskMode::Luma,
    MaskMode::InverseLuma,
];
const CAPS: [StrokeCap; 3] = [StrokeCap::Butt, StrokeCap::Round, StrokeCap::Square];
const JOINS: [StrokeJoin; 3] = [StrokeJoin::Miter, StrokeJoin::Round, StrokeJoin::Bevel];
const SPREADS: [Spread; 3] = [Spread::Pad, Spread::Reflect, Spread::Repeat];
const WRAPS: [TextWrap; 5] = [
    TextWrap::None,
    TextWrap::Character,
    TextWrap::Word,
    TextWrap::Smart,
    TextWrap::Ellipsis,
];
const MODES: [Mode; 4] = [
    Mode::Forward,
    Mode::Reverse,
    Mode::Bounce,
    Mode::ReverseBounce,
];

fn pick<T: Copy>(table: &[T], value: u32) -> Result<T> {
    table
        .get(value as usize)
        .copied()
        .ok_or(Error::InvalidArgument)
}

fn id(bits: u32) -> NodeId {
    NodeId::from_bits(bits)
}

fn rgba(bits: u32) -> Rgba {
    Rgba {
        r: (bits >> 24) as u8,
        g: (bits >> 16) as u8,
        b: (bits >> 8) as u8,
        a: bits as u8,
    }
}

fn code(error: Error) -> i32 {
    match error {
        Error::InvalidNode => -1,
        Error::WrongKind => -2,
        Error::InvalidArgument => -3,
        Error::LimitReached => -4,
        Error::InUse => -5,
        Error::Cycle => -6,
        Error::InvalidData => -7,
        Error::InvalidSound => -8,
        Error::Renderer | Error::MainAnimation => -9,
    }
}

impl Mem<'_> {
    fn text(&self, ptr: u32, len: u32, limit: u32) -> Option<&str> {
        if len > limit {
            return None;
        }
        std::str::from_utf8(self.bytes(ptr, len)?).ok()
    }

    fn name(&self, ptr: u32, len: u32) -> Option<&str> {
        self.text(ptr, len, MAX_NAME)
    }

    fn floats(&self, ptr: u32, count: u32, out: &mut Vec<f32>) -> Option<()> {
        let bytes = self.bytes(ptr, count.checked_mul(4)?)?;
        out.clear();
        out.extend(
            bytes
                .as_chunks::<4>()
                .0
                .iter()
                .map(|c| f32::from_le_bytes(*c)),
        );
        Some(())
    }

    fn put_floats(&mut self, ptr: u32, values: &[f32]) -> bool {
        let mut bytes = [0u8; 32];
        let Some(target) = bytes.get_mut(..values.len() * 4) else {
            return false;
        };
        for (chunk, value) in target.as_chunks_mut::<4>().0.iter_mut().zip(values) {
            *chunk = value.to_le_bytes();
        }
        let len = values.len() * 4;
        self.put(ptr, &bytes[..len])
    }
}

/// What the imported functions work on.
pub(crate) struct Host {
    // Set for the length of one call into the script.
    player: *mut Player,
    floats: Vec<f32>,
    inbox: Vec<u8>,
    last_error: i32,
    pub(super) events: VecDeque<ScriptEvent>,
    pub(super) charge: u64,
    pub(super) workers: Workers,
    // What a worker has answered during the job it is running.
    pub(super) replies: Option<Vec<Vec<u8>>>,
    // Asked of the state machine, and heard from it.
    pub(super) machine: Vec<MachineCommand>,
    pub(super) machine_events: VecDeque<(MachineEvent, String)>,
    // The loops and completion of the main animation the script knows of.
    // Loops of the main animation the script has heard of.
    main_loops: u32,
}

/// Something to hand the script before its next update.
pub(super) enum Delivery {
    /// A node, 0 for a loop or 1 for completion, and the loops so far.
    Animation(u32, u32, u32),
    Machine(MachineEvent, String),
}

impl Host {
    pub(super) fn new(workers: Workers) -> Self {
        Self {
            player: std::ptr::null_mut(),
            floats: Vec::new(),
            inbox: Vec::new(),
            last_error: 0,
            events: VecDeque::new(),
            charge: 0,
            workers,
            replies: None,
            machine: Vec::new(),
            machine_events: VecDeque::new(),
            main_loops: 0,
        }
    }

    #[cfg_attr(not(feature = "state-machines"), allow(dead_code))]
    pub(super) fn hear_machine(&mut self, event: MachineEvent, text: &str) {
        if self.machine_events.len() == MAX_MACHINE {
            self.machine_events.pop_front();
        }
        self.machine_events.push_back((event, text.to_owned()));
    }

    /// What happened to the animations and the state machine since the last update.
    pub(super) fn deliveries(&mut self, player: &mut Player) -> Vec<Delivery> {
        use crate::scene::PlaybackEvent;
        let mut out = Vec::new();
        let main_node = player.scene().map_or(NONE, |scene| scene.main().to_bits());
        for event in std::mem::take(&mut player.script_playback) {
            out.push(match event {
                PlaybackEvent::Loop(loops) => {
                    self.main_loops = loops;
                    Delivery::Animation(main_node, 0, loops)
                }
                PlaybackEvent::Complete => Delivery::Animation(main_node, 1, self.main_loops),
            });
        }
        if let Some(scene) = player.scene_mut() {
            while let Some((node, event)) = scene.poll_event() {
                let loops = scene.loops(node).unwrap_or(0);
                out.push(match event {
                    PlaybackEvent::Loop(loops) => Delivery::Animation(node.to_bits(), 0, loops),
                    PlaybackEvent::Complete => Delivery::Animation(node.to_bits(), 1, loops),
                });
            }
        }
        out.extend(
            self.machine_events
                .drain(..)
                .map(|(event, text)| Delivery::Machine(event, text)),
        );
        out
    }

    fn ask_machine(&mut self, command: Option<MachineCommand>) -> i32 {
        match command {
            None => self.fail(BAD_MEMORY),
            Some(_) if self.machine.len() == MAX_MACHINE => self.fail(code(Error::LimitReached)),
            Some(command) => {
                self.machine.push(command);
                0
            }
        }
    }

    /// A host for a worker: it has no player, and it can reply.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn for_worker() -> Self {
        Self {
            replies: Some(Vec::new()),
            ..Self::new(Workers::none())
        }
    }

    /// Gives the imported functions `player` until [`Host::detach`].
    pub(super) fn attach(&mut self, player: &mut Player) {
        self.player = player;
    }

    pub(super) fn detach(&mut self) {
        self.player = std::ptr::null_mut();
    }

    pub(super) fn set_inbox(&mut self, message: &[u8]) {
        self.inbox.clear();
        self.inbox.extend_from_slice(message);
    }

    pub(super) fn report(&mut self, event: ScriptEvent) {
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    fn player(&mut self) -> Result<&mut Player> {
        // SAFETY: `attach` took the pointer from an exclusive borrow that the
        // caller holds, unused, until `detach`.
        unsafe { self.player.as_mut() }.ok_or(Error::Renderer)
    }

    fn scene(&mut self) -> Result<&mut Scene> {
        self.player()?.scene_mut().ok_or(Error::Renderer)
    }

    fn done(&mut self, result: Result<()>) -> i32 {
        match result {
            Ok(()) => 0,
            Err(error) => self.fail(code(error)),
        }
    }

    fn made(&mut self, result: Result<NodeId>) -> u32 {
        match result {
            Ok(node) => node.to_bits(),
            Err(error) => {
                self.fail(code(error));
                NONE
            }
        }
    }

    fn fail(&mut self, code: i32) -> i32 {
        self.last_error = code;
        code
    }

    fn on(&mut self, change: impl FnOnce(&mut Scene) -> Result<()>) -> i32 {
        let result = self.scene().and_then(change);
        self.done(result)
    }

    // Runs `main` when `node` is the main animation, which the player drives,
    // and `other` for every other node.
    fn animation<T>(
        &mut self,
        node: u32,
        main: impl FnOnce(&mut Player) -> Result<T>,
        other: impl FnOnce(&mut Scene, NodeId) -> Result<T>,
    ) -> Result<T> {
        let player = self.player()?;
        let scene = player.scene_mut().ok_or(Error::Renderer)?;
        if scene.main() == id(node) {
            main(player)
        } else {
            other(scene, id(node))
        }
    }

    fn drive(
        &mut self,
        node: u32,
        main: impl FnOnce(&mut Player) -> Result<()>,
        other: impl FnOnce(&mut Scene, NodeId) -> Result<()>,
    ) -> i32 {
        let result = self.animation(node, main, other);
        self.done(result)
    }

    fn slot(&mut self, node: u32, slot_id: Option<&str>, slot: SlotType) -> i32 {
        let Some(slot_id) = slot_id else {
            return self.fail(BAD_MEMORY);
        };
        self.drive(
            node,
            |player| {
                match slot.clone() {
                    SlotType::Color(slot) => player.set_color_slot(slot_id, slot),
                    SlotType::Scalar(slot) => player.set_scalar_slot(slot_id, slot),
                    SlotType::Vector(slot) => player.set_vector_slot(slot_id, slot),
                    _ => return Err(Error::InvalidArgument),
                }
                .map_err(|_| Error::InvalidArgument)
            },
            |scene, id| scene.set_slot(id, slot_id, slot.clone()),
        )
    }
}

// ── Script ───────────────────────────────────────────────────────────────

pub(super) fn last_error(h: &mut Host) -> i32 {
    std::mem::take(&mut h.last_error)
}

pub(super) fn log(h: &mut Host, m: &mut Mem, ptr: u32, len: u32) {
    if let Some(text) = m.text(ptr, len, MAX_TEXT) {
        h.report(ScriptEvent::Log(text.to_owned()));
    }
}

pub(super) fn emit(h: &mut Host, m: &mut Mem, ptr: u32, len: u32) -> i32 {
    match m.text(ptr, len, MAX_TEXT) {
        Some(text) => {
            h.report(ScriptEvent::Message(text.to_owned()));
            0
        }
        None => h.fail(BAD_MEMORY),
    }
}

/// Copies the message announced by `dl_message` and returns its length.
pub(super) fn message(h: &mut Host, m: &mut Mem, ptr: u32, capacity: u32) -> u32 {
    let len = h.inbox.len().min(capacity as usize);
    if m.put(ptr, &h.inbox[..len]) {
        len as u32
    } else {
        h.fail(BAD_MEMORY);
        0
    }
}

/// Writes the width and height of the stage, the space nodes are placed in.
pub(super) fn stage_size(h: &mut Host, m: &mut Mem, out: u32) -> i32 {
    let size = h.player().map(|player| {
        let size = player.animation_size();
        [size[0], size[1]]
    });
    match size {
        Ok(size) if m.put_floats(out, &size) => 0,
        Ok(_) => h.fail(BAD_MEMORY),
        Err(error) => h.fail(code(error)),
    }
}

/// Writes the width and height of the canvas in pixels.
pub(super) fn canvas_size(h: &mut Host, m: &mut Mem, out: u32) -> i32 {
    let size = h.player().map(|player| {
        let (width, height) = player.size();
        [width as f32, height as f32]
    });
    match size {
        Ok(size) if m.put_floats(out, &size) => 0,
        Ok(_) => h.fail(BAD_MEMORY),
        Err(error) => h.fail(code(error)),
    }
}

/// Writes the part of the stage the canvas shows, as `x, y, width, height`.
pub(super) fn viewport(h: &mut Host, m: &mut Mem, out: u32) -> i32 {
    let rect = h.player().and_then(|player| {
        let (width, height) = player.size();
        let to_stage = player
            .scene()
            .and_then(|scene| scene.view().inverse())
            .ok_or(Error::Renderer)?;
        let (x0, y0) = to_stage.apply(0.0, 0.0);
        let (x1, y1) = to_stage.apply(width as f32, height as f32);
        Ok([x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()])
    });
    match rect {
        Ok(rect) if m.put_floats(out, &rect) => 0,
        Ok(_) => h.fail(BAD_MEMORY),
        Err(error) => h.fail(code(error)),
    }
}

// ── Tree ─────────────────────────────────────────────────────────────────

pub(super) fn root(h: &mut Host) -> u32 {
    let node = h.scene().map(|scene| scene.root());
    h.made(node)
}

pub(super) fn main(h: &mut Host) -> u32 {
    let node = h.scene().map(|scene| scene.main());
    h.made(node)
}

pub(super) fn group(h: &mut Host) -> u32 {
    let node = h.scene().and_then(Scene::group);
    h.made(node)
}

pub(super) fn shape(h: &mut Host) -> u32 {
    let node = h.scene().and_then(Scene::shape);
    h.made(node)
}

/// A node showing the animation of the loaded .lottie with this id.
pub(super) fn animation(h: &mut Host, m: &mut Mem, ptr: u32, len: u32) -> u32 {
    let Some(name) = m.name(ptr, len) else {
        h.fail(BAD_MEMORY);
        return NONE;
    };
    let made = h
        .player()
        .and_then(|player| player.scene_animation_sized(name));
    let bytes = made.as_ref().map_or(0, |&(_, bytes)| bytes as u64);
    h.charge += ANIMATION_COST + bytes * ANIMATION_BYTE_COST;
    h.made(made.map(|(node, _)| node))
}

pub(super) fn destroy(h: &mut Host, node: u32) -> i32 {
    h.on(|scene| scene.destroy(id(node)))
}

/// Destroys a node and everything in it.
pub(super) fn destroy_tree(h: &mut Host, node: u32) -> i32 {
    h.on(|scene| scene.destroy_tree(id(node)))
}

pub(super) fn clear(h: &mut Host) -> i32 {
    h.on(|scene| {
        scene.clear();
        Ok(())
    })
}

pub(super) fn add(h: &mut Host, parent: u32, child: u32) -> i32 {
    h.on(|scene| scene.add(id(parent), id(child)))
}

pub(super) fn insert_below(h: &mut Host, child: u32, sibling: u32) -> i32 {
    h.on(|scene| scene.insert_below(id(child), id(sibling)))
}

pub(super) fn detach(h: &mut Host, node: u32) -> i32 {
    h.on(|scene| scene.detach(id(node)))
}

// ── Any node ─────────────────────────────────────────────────────────────

#[allow(clippy::too_many_arguments)]
pub(super) fn set_transform(
    h: &mut Host,
    node: u32,
    e11: f32,
    e12: f32,
    e21: f32,
    e22: f32,
    tx: f32,
    ty: f32,
) -> i32 {
    let transform = Affine {
        e11,
        e12,
        e21,
        e22,
        tx,
        ty,
    };
    h.on(|scene| scene.set_transform(id(node), transform))
}

/// Sets the transforms of `count` nodes at once: `nodes` are handles and
/// `transforms` six floats for each, in the order of `set_transform`.
pub(super) fn set_transforms(
    h: &mut Host,
    m: &mut Mem,
    nodes: u32,
    transforms: u32,
    count: u32,
) -> i32 {
    let mut floats = std::mem::take(&mut h.floats);
    let read = count
        .checked_mul(4)
        .and_then(|len| m.bytes(nodes, len))
        .zip(
            count
                .checked_mul(6)
                .and_then(|n| m.floats(transforms, n, &mut floats)),
        );
    let status = match read {
        Some((nodes, ())) => h.on(|scene| {
            for (node, t) in nodes
                .as_chunks::<4>()
                .0
                .iter()
                .zip(floats.as_chunks::<6>().0)
            {
                let node = u32::from_le_bytes(*node);
                let transform = Affine {
                    e11: t[0],
                    e12: t[1],
                    e21: t[2],
                    e22: t[3],
                    tx: t[4],
                    ty: t[5],
                };
                scene.set_transform(id(node), transform)?;
            }
            Ok(())
        }),
        None => h.fail(BAD_MEMORY),
    };
    h.floats = floats;
    status
}

pub(super) fn set_opacity(h: &mut Host, node: u32, opacity: f32) -> i32 {
    h.on(|scene| scene.set_opacity(id(node), opacity))
}

pub(super) fn set_visible(h: &mut Host, node: u32, visible: u32) -> i32 {
    h.on(|scene| scene.set_visible(id(node), visible != 0))
}

pub(super) fn set_blend(h: &mut Host, node: u32, mode: u32) -> i32 {
    h.on(|scene| scene.set_blend(id(node), pick(&BLENDS, mode)?))
}

/// `clip` is a shape out of the tree, or none to remove the clip.
pub(super) fn set_clip(h: &mut Host, node: u32, clip: u32) -> i32 {
    h.on(|scene| scene.set_clip(id(node), (clip != NONE).then(|| id(clip))))
}

/// `mask` is a node out of the tree, or none to remove the mask.
pub(super) fn set_mask(h: &mut Host, node: u32, mask: u32, mode: u32) -> i32 {
    h.on(|scene| {
        let mask = if mask == NONE {
            None
        } else {
            Some((id(mask), pick(&MASKS, mode)?))
        };
        scene.set_mask(id(node), mask)
    })
}

// ── Shape ────────────────────────────────────────────────────────────────

pub(super) fn path_reset(h: &mut Host, node: u32) -> i32 {
    h.on(|scene| scene.reset_path(id(node)))
}

/// `commands` are bytes: 0 close, 1 move to, 2 line to, 3 cubic to. `points`
/// are the `count` floats they consume, as `x, y` pairs.
pub(super) fn path_append(
    h: &mut Host,
    m: &mut Mem,
    node: u32,
    commands: u32,
    commands_len: u32,
    points: u32,
    count: u32,
) -> i32 {
    let mut floats = std::mem::take(&mut h.floats);
    let read = m
        .bytes(commands, commands_len)
        .zip(m.floats(points, count, &mut floats));
    let status = match read {
        Some((commands, ())) => {
            h.charge += u64::from(count) * 4;
            h.on(|scene| scene.append_path(id(node), commands, &floats))
        }
        None => h.fail(BAD_MEMORY),
    };
    h.floats = floats;
    status
}

pub(super) fn path_rect(
    h: &mut Host,
    node: u32,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    radius: f32,
) -> i32 {
    h.on(|scene| scene.append_rect(id(node), x, y, width, height, radius))
}

pub(super) fn path_ellipse(h: &mut Host, node: u32, cx: f32, cy: f32, rx: f32, ry: f32) -> i32 {
    h.on(|scene| scene.append_ellipse(id(node), cx, cy, rx, ry))
}

pub(super) fn set_fill(h: &mut Host, node: u32, color: u32) -> i32 {
    h.on(|scene| scene.set_fill(id(node), rgba(color)))
}

// `kind` 0 reads `geometry` as `x1, y1, x2, y2`, 1 as `cx, cy, radius, _`.
// Each stop is an offset float followed by a color.
fn gradient(
    h: &mut Host,
    m: &Mem,
    (kind, spread): (u32, u32),
    geometry: u32,
    (stops, count): (u32, u32),
    apply: impl FnOnce(&mut Scene, &Gradient) -> Result<()>,
) -> i32 {
    let mut g = Vec::new();
    let bytes = count
        .checked_mul(8)
        .and_then(|len| m.bytes(stops, len))
        .filter(|_| m.floats(geometry, 4, &mut g).is_some());
    let Some(bytes) = bytes else {
        return h.fail(BAD_MEMORY);
    };
    let stops: Vec<ColorStop> = bytes
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| ColorStop {
            offset: f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
            color: rgba(u32::from_le_bytes([c[4], c[5], c[6], c[7]])),
        })
        .collect();
    h.on(|scene| {
        let spread = pick(&SPREADS, spread)?;
        let gradient = match kind {
            0 => Gradient::Linear {
                start: [g[0], g[1]],
                end: [g[2], g[3]],
                stops: &stops,
                spread,
            },
            1 => Gradient::Radial {
                center: [g[0], g[1]],
                radius: g[2],
                stops: &stops,
                spread,
            },
            _ => return Err(Error::InvalidArgument),
        };
        apply(scene, &gradient)
    })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn set_fill_gradient(
    h: &mut Host,
    m: &mut Mem,
    node: u32,
    kind: u32,
    spread: u32,
    geometry: u32,
    stops: u32,
    count: u32,
) -> i32 {
    gradient(
        h,
        m,
        (kind, spread),
        geometry,
        (stops, count),
        |scene, gradient| scene.set_fill_gradient(id(node), gradient),
    )
}

pub(super) fn set_fill_rule(h: &mut Host, node: u32, even_odd: u32) -> i32 {
    let rule = if even_odd != 0 {
        FillRule::EvenOdd
    } else {
        FillRule::NonZero
    };
    h.on(|scene| scene.set_fill_rule(id(node), rule))
}

pub(super) fn set_stroke(h: &mut Host, node: u32, width: f32, color: u32) -> i32 {
    h.on(|scene| scene.set_stroke(id(node), width, rgba(color)))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn set_stroke_gradient(
    h: &mut Host,
    m: &mut Mem,
    node: u32,
    width: f32,
    kind: u32,
    spread: u32,
    geometry: u32,
    stops: u32,
    count: u32,
) -> i32 {
    gradient(
        h,
        m,
        (kind, spread),
        geometry,
        (stops, count),
        |scene, gradient| scene.set_stroke_gradient(id(node), width, gradient),
    )
}

pub(super) fn set_stroke_cap(h: &mut Host, node: u32, cap: u32) -> i32 {
    h.on(|scene| scene.set_stroke_cap(id(node), pick(&CAPS, cap)?))
}

pub(super) fn set_stroke_join(h: &mut Host, node: u32, join: u32, miter_limit: f32) -> i32 {
    h.on(|scene| scene.set_stroke_join(id(node), pick(&JOINS, join)?, miter_limit))
}

pub(super) fn set_stroke_dash(
    h: &mut Host,
    m: &mut Mem,
    node: u32,
    pattern: u32,
    count: u32,
    offset: f32,
) -> i32 {
    let mut floats = std::mem::take(&mut h.floats);
    let status = match m.floats(pattern, count, &mut floats) {
        Some(()) => h.on(|scene| scene.set_stroke_dash(id(node), &floats, offset)),
        None => h.fail(BAD_MEMORY),
    };
    h.floats = floats;
    status
}

pub(super) fn set_trim(h: &mut Host, node: u32, begin: f32, end: f32) -> i32 {
    h.on(|scene| scene.set_trim(id(node), begin, end))
}

// ── Text ─────────────────────────────────────────────────────────────────

pub(super) fn text(h: &mut Host) -> u32 {
    let node = h.scene().and_then(Scene::text);
    h.made(node)
}

pub(super) fn set_text(h: &mut Host, m: &mut Mem, node: u32, ptr: u32, len: u32) -> i32 {
    let Some(text) = m.text(ptr, len, MAX_TEXT) else {
        return h.fail(BAD_MEMORY);
    };
    h.charge += u64::from(len) * 64;
    h.on(|scene| scene.set_text(id(node), text))
}

/// Uses a font of the loaded .lottie by its file name, with or without the
/// extension; an empty name returns to the default font.
pub(super) fn set_font(h: &mut Host, m: &mut Mem, node: u32, ptr: u32, len: u32) -> i32 {
    let Some(name) = m.name(ptr, len) else {
        return h.fail(BAD_MEMORY);
    };
    if name.is_empty() {
        return h.on(|scene| scene.set_font(id(node), None));
    }
    let known = h
        .scene()
        .and_then(|scene| scene.set_font(id(node), Some(name)));
    if known != Err(Error::InvalidData) {
        return h.done(known);
    }
    h.charge += LOAD_COST;
    let loaded = h.player().and_then(|player| {
        player.scene_font(name)?;
        player
            .scene_mut()
            .ok_or(Error::Renderer)?
            .set_font(id(node), Some(name))
    });
    h.done(loaded)
}

pub(super) fn set_font_size(h: &mut Host, node: u32, size: f32) -> i32 {
    h.on(|scene| scene.set_font_size(id(node), size))
}

pub(super) fn set_text_align(h: &mut Host, node: u32, x: f32, y: f32) -> i32 {
    h.on(|scene| scene.set_text_align(id(node), x, y))
}

pub(super) fn set_text_box(h: &mut Host, node: u32, width: f32, height: f32, wrap: u32) -> i32 {
    h.on(|scene| scene.set_text_box(id(node), width, height, pick(&WRAPS, wrap)?))
}

pub(super) fn set_text_spacing(h: &mut Host, node: u32, letter: f32, line: f32) -> i32 {
    h.on(|scene| scene.set_text_spacing(id(node), letter, line))
}

pub(super) fn set_text_outline(h: &mut Host, node: u32, width: f32, color: u32) -> i32 {
    h.on(|scene| scene.set_text_outline(id(node), width, rgba(color)))
}

pub(super) fn set_text_italic(h: &mut Host, node: u32, shear: f32) -> i32 {
    h.on(|scene| scene.set_text_italic(id(node), shear))
}

// ── Image ────────────────────────────────────────────────────────────────

/// A node showing an image of the loaded .lottie, by name.
pub(super) fn image(h: &mut Host, m: &mut Mem, ptr: u32, len: u32) -> u32 {
    let Some(name) = m.name(ptr, len) else {
        h.fail(BAD_MEMORY);
        return NONE;
    };
    h.charge += LOAD_COST;
    let node = h.player().and_then(|player| player.scene_image(name));
    h.made(node)
}

pub(super) fn image_size(h: &mut Host, m: &mut Mem, node: u32, out: u32) -> i32 {
    let size = h.scene().and_then(|scene| scene.image_size(id(node)));
    match size {
        Ok((width, height)) if m.put_floats(out, &[width, height]) => 0,
        Ok(_) => h.fail(BAD_MEMORY),
        Err(error) => h.fail(code(error)),
    }
}

pub(super) fn set_image_size(h: &mut Host, node: u32, width: f32, height: f32) -> i32 {
    h.on(|scene| scene.set_image_size(id(node), width, height))
}

// ── Measuring ────────────────────────────────────────────────────────────

/// Writes the node's box as `x, y, width, height` and returns 1, or returns
/// 0 for a node with nothing to draw.
pub(super) fn bounds(h: &mut Host, m: &mut Mem, node: u32, out: u32) -> i32 {
    let bounds = h.scene().and_then(|scene| scene.bounds(id(node)));
    match bounds {
        Ok(Some(rect)) if m.put_floats(out, &rect) => 1,
        Ok(Some(_)) => h.fail(BAD_MEMORY),
        Ok(None) => 0,
        Err(error) => h.fail(code(error)),
    }
}

pub(super) fn contains(h: &mut Host, node: u32, x: f32, y: f32) -> u32 {
    h.scene()
        .and_then(|scene| scene.contains(id(node), x, y))
        .unwrap_or(false) as u32
}

/// The topmost visible leaf node at a point, or none.
pub(super) fn hit(h: &mut Host, x: f32, y: f32) -> u32 {
    h.scene()
        .ok()
        .and_then(|scene| scene.hit(x, y))
        .map_or(NONE, NodeId::to_bits)
}

pub(super) fn parent(h: &mut Host, node: u32) -> u32 {
    h.scene()
        .and_then(|scene| scene.parent(id(node)))
        .ok()
        .flatten()
        .map_or(NONE, NodeId::to_bits)
}

// ── Group effects ────────────────────────────────────────────────────────

pub(super) fn clear_effects(h: &mut Host, node: u32) -> i32 {
    h.on(|scene| scene.clear_effects(id(node)))
}

pub(super) fn add_blur(h: &mut Host, node: u32, sigma: f32) -> i32 {
    h.on(|scene| scene.add_blur(id(node), sigma))
}

pub(super) fn add_drop_shadow(
    h: &mut Host,
    node: u32,
    color: u32,
    angle: f32,
    distance: f32,
    sigma: f32,
) -> i32 {
    h.on(|scene| scene.add_drop_shadow(id(node), rgba(color), angle, distance, sigma))
}

pub(super) fn add_fill_effect(h: &mut Host, node: u32, color: u32) -> i32 {
    h.on(|scene| scene.add_fill_effect(id(node), rgba(color)))
}

pub(super) fn add_tint(h: &mut Host, node: u32, black: u32, white: u32, intensity: f32) -> i32 {
    h.on(|scene| scene.add_tint(id(node), rgba(black), rgba(white), intensity))
}

pub(super) fn add_tritone(
    h: &mut Host,
    node: u32,
    shadow: u32,
    midtone: u32,
    highlight: u32,
    blend: f32,
) -> i32 {
    h.on(|scene| {
        scene.add_tritone(
            id(node),
            rgba(shadow),
            rgba(midtone),
            rgba(highlight),
            blend,
        )
    })
}

// ── Animation ────────────────────────────────────────────────────────────

pub(super) fn total_frames(h: &mut Host, node: u32) -> f32 {
    h.animation(
        node,
        |player| Ok(player.total_frames()),
        |scene, id| scene.total_frames(id),
    )
    .unwrap_or(0.0)
}

/// In seconds.
pub(super) fn duration(h: &mut Host, node: u32) -> f32 {
    h.animation(
        node,
        |player| Ok(player.duration()),
        |scene, id| scene.duration(id),
    )
    .unwrap_or(0.0)
        / 1000.0
}

/// Writes the animation's own width and height.
pub(super) fn animation_size(h: &mut Host, m: &mut Mem, node: u32, out: u32) -> i32 {
    let size = h.animation(
        node,
        |player| {
            let size = player.animation_size();
            Ok([size[0], size[1]])
        },
        |scene, id| scene.animation_size(id).map(|(w, h)| [w, h]),
    );
    match size {
        Ok(size) if m.put_floats(out, &size) => 0,
        Ok(_) => h.fail(BAD_MEMORY),
        Err(error) => h.fail(code(error)),
    }
}

pub(super) fn play(h: &mut Host, node: u32) -> i32 {
    h.drive(
        node,
        |player| {
            let _ = player.play();
            Ok(())
        },
        |scene, id| scene.play(id),
    )
}

pub(super) fn pause(h: &mut Host, node: u32) -> i32 {
    h.drive(
        node,
        |player| {
            let _ = player.pause();
            Ok(())
        },
        |scene, id| scene.pause(id),
    )
}

pub(super) fn stop(h: &mut Host, node: u32) -> i32 {
    h.drive(
        node,
        |player| {
            let _ = player.stop();
            Ok(())
        },
        |scene, id| scene.stop(id),
    )
}

pub(super) fn set_frame(h: &mut Host, node: u32, frame: f32) -> i32 {
    h.drive(
        node,
        |player| player.set_frame(frame).map_err(|_| Error::InvalidArgument),
        |scene, id| scene.set_frame(id, frame),
    )
}

pub(super) fn frame(h: &mut Host, node: u32) -> f32 {
    h.animation(
        node,
        |player| Ok(player.current_frame()),
        |scene, id| scene.frame(id),
    )
    .unwrap_or(0.0)
}

pub(super) fn set_mode(h: &mut Host, node: u32, mode: u32) -> i32 {
    let Ok(mode) = pick(&MODES, mode) else {
        return h.fail(code(Error::InvalidArgument));
    };
    h.drive(
        node,
        |player| {
            player.set_mode(mode);
            Ok(())
        },
        |scene, id| scene.set_mode(id, mode),
    )
}

pub(super) fn set_loop(h: &mut Host, node: u32, looping: u32) -> i32 {
    h.drive(
        node,
        |player| {
            player.set_loop(looping != 0);
            Ok(())
        },
        |scene, id| scene.set_loop(id, looping != 0),
    )
}

/// A `count` of 0 loops without end.
pub(super) fn set_loop_count(h: &mut Host, node: u32, count: u32) -> i32 {
    h.drive(
        node,
        |player| {
            player.set_loop_count(count);
            Ok(())
        },
        |scene, id| scene.set_loop_count(id, count),
    )
}

pub(super) fn set_speed(h: &mut Host, node: u32, speed: f32) -> i32 {
    h.drive(
        node,
        |player| {
            player.set_speed(speed);
            Ok(())
        },
        |scene, id| scene.set_speed(id, speed),
    )
}

fn segment(h: &mut Host, node: u32, segment: Option<Segment>) -> i32 {
    h.drive(
        node,
        |player| {
            player
                .set_segment(segment)
                .map_err(|_| Error::InvalidArgument)
        },
        |scene, id| scene.set_segment(id, segment),
    )
}

pub(super) fn set_segment(h: &mut Host, node: u32, start: f32, end: f32) -> i32 {
    segment(h, node, Some(Segment { start, end }))
}

pub(super) fn clear_segment(h: &mut Host, node: u32) -> i32 {
    segment(h, node, None)
}

/// Plays only the marker with this name; an empty name plays everything.
pub(super) fn set_marker(h: &mut Host, m: &mut Mem, node: u32, ptr: u32, len: u32) -> i32 {
    let Some(name) = m.name(ptr, len) else {
        return h.fail(BAD_MEMORY);
    };
    if name.is_empty() {
        return h.drive(
            node,
            |player| {
                player.set_marker(None);
                Ok(())
            },
            |scene, id| scene.set_segment(id, None),
        );
    }
    h.drive(
        node,
        |player| {
            let name = CString::new(name).map_err(|_| Error::InvalidArgument)?;
            if !player.markers().iter().any(|marker| marker.name == name) {
                return Err(Error::InvalidArgument);
            }
            player.set_marker(Some(&name));
            Ok(())
        },
        |scene, id| {
            let segment = scene
                .markers(id)?
                .iter()
                .find(|marker| marker.name.as_bytes() == name.as_bytes())
                .map(|marker| marker.segment)
                .ok_or(Error::InvalidArgument)?;
            scene.set_segment(id, Some(segment))
        },
    )
}

pub(super) fn is_playing(h: &mut Host, node: u32) -> u32 {
    h.animation(
        node,
        |player| Ok(player.status() == Status::Playing),
        |scene, id| scene.is_playing(id),
    )
    .unwrap_or(false) as u32
}

pub(super) fn is_complete(h: &mut Host, node: u32) -> u32 {
    h.animation(
        node,
        // The player also calls the last frame of each loop complete.
        |player| Ok(player.is_complete() && player.status() != Status::Playing),
        |scene, id| scene.is_complete(id),
    )
    .unwrap_or(false) as u32
}

pub(super) fn loops(h: &mut Host, node: u32) -> u32 {
    h.animation(
        node,
        |player| Ok(player.current_loop_count()),
        |scene, id| scene.loops(id),
    )
    .unwrap_or(0)
}

/// The loudness of the animation's own audio, from 0 to 1. The main
/// animation's is set by the application.
pub(super) fn set_volume(h: &mut Host, node: u32, volume: f32) -> i32 {
    #[cfg(feature = "audio")]
    {
        h.drive(
            node,
            |_| Err(Error::MainAnimation),
            |scene, id| scene.set_volume(id, volume),
        )
    }
    #[cfg(not(feature = "audio"))]
    {
        let _ = (node, volume);
        h.fail(UNSUPPORTED)
    }
}

/// Applies the theme of the loaded .lottie with this id; an empty id removes it.
pub(super) fn set_theme(h: &mut Host, m: &mut Mem, node: u32, ptr: u32, len: u32) -> i32 {
    let Some(theme) = m.name(ptr, len) else {
        return h.fail(BAD_MEMORY);
    };
    h.charge += LOAD_COST;
    let result = h.player().and_then(|player| {
        let is_main = player.scene().is_some_and(|scene| scene.main() == id(node));
        if !is_main {
            return player.scene_set_theme(id(node), theme);
        }
        if theme.is_empty() {
            return player.reset_theme().map_err(|_| Error::InvalidArgument);
        }
        let theme = CString::new(theme).map_err(|_| Error::InvalidArgument)?;
        player.set_theme(&theme).map_err(|_| Error::InvalidArgument)
    });
    h.done(result)
}

pub(super) fn set_slot_color(
    h: &mut Host,
    m: &mut Mem,
    node: u32,
    ptr: u32,
    len: u32,
    color: u32,
) -> i32 {
    let color = rgba(color);
    let slot = ColorSlot::new([
        f32::from(color.r) / 255.0,
        f32::from(color.g) / 255.0,
        f32::from(color.b) / 255.0,
    ]);
    h.slot(node, m.name(ptr, len), SlotType::Color(slot))
}

pub(super) fn set_slot_scalar(
    h: &mut Host,
    m: &mut Mem,
    node: u32,
    ptr: u32,
    len: u32,
    value: f32,
) -> i32 {
    h.slot(
        node,
        m.name(ptr, len),
        SlotType::Scalar(ScalarSlot::new(value)),
    )
}

pub(super) fn set_slot_vector(
    h: &mut Host,
    m: &mut Mem,
    node: u32,
    ptr: u32,
    len: u32,
    x: f32,
    y: f32,
) -> i32 {
    h.slot(
        node,
        m.name(ptr, len),
        SlotType::Vector(VectorSlot::static_value([x, y])),
    )
}

pub(super) fn reset_slot(h: &mut Host, m: &mut Mem, node: u32, ptr: u32, len: u32) -> i32 {
    let Some(slot_id) = m.name(ptr, len) else {
        return h.fail(BAD_MEMORY);
    };
    h.drive(
        node,
        |player| {
            player
                .reset_slot(slot_id)
                .map_err(|_| Error::InvalidArgument)
        },
        |scene, id| scene.reset_slot(id, slot_id),
    )
}

pub(super) fn reset_slots(h: &mut Host, node: u32) -> i32 {
    h.drive(
        node,
        |player| {
            player.reset_slots();
            Ok(())
        },
        |scene, id| scene.reset_slots(id),
    )
}

// ── Sound ────────────────────────────────────────────────────────────────

/// An audio file of the loaded .lottie, by name, ready to fire.
pub(super) fn sound(h: &mut Host, m: &mut Mem, ptr: u32, len: u32) -> u32 {
    #[cfg(feature = "audio")]
    {
        let Some(name) = m.name(ptr, len) else {
            h.fail(BAD_MEMORY);
            return NONE;
        };
        h.charge += LOAD_COST;
        match h.player().and_then(|player| player.scene_sound(name)) {
            Ok(sound) => sound.to_bits(),
            Err(error) => {
                h.fail(code(error));
                NONE
            }
        }
    }
    #[cfg(not(feature = "audio"))]
    {
        let _ = (m, ptr, len);
        h.fail(UNSUPPORTED);
        NONE
    }
}

/// `volume` from 0 to 1; `rate` 1 plays at the recorded speed.
pub(super) fn play_sound(h: &mut Host, sound: u32, volume: f32, rate: f32) -> i32 {
    #[cfg(feature = "audio")]
    {
        use crate::scene::SoundId;
        h.on(|scene| scene.play_sound(SoundId::from_bits(sound), volume, rate))
    }
    #[cfg(not(feature = "audio"))]
    {
        let _ = (sound, volume, rate);
        h.fail(UNSUPPORTED)
    }
}

pub(super) fn stop_sound(h: &mut Host, sound: u32) -> i32 {
    #[cfg(feature = "audio")]
    {
        use crate::scene::SoundId;
        h.on(|scene| scene.stop_sound(SoundId::from_bits(sound)))
    }
    #[cfg(not(feature = "audio"))]
    {
        let _ = sound;
        h.fail(UNSUPPORTED)
    }
}

pub(super) fn destroy_sound(h: &mut Host, sound: u32) -> i32 {
    #[cfg(feature = "audio")]
    {
        use crate::scene::SoundId;
        h.on(|scene| scene.destroy_sound(SoundId::from_bits(sound)))
    }
    #[cfg(not(feature = "audio"))]
    {
        let _ = sound;
        h.fail(UNSUPPORTED)
    }
}

// ── State machine ────────────────────────────────────────────────────────
//
// What a script asks reaches the state machine running on the player at its
// next tick; with none running it is dropped.

pub(super) fn machine_set_number(
    h: &mut Host,
    m: &mut Mem,
    name: u32,
    len: u32,
    value: f32,
) -> i32 {
    let command = m
        .name(name, len)
        .map(|name| MachineCommand::Number(name.to_owned(), value));
    h.ask_machine(command)
}

pub(super) fn machine_set_boolean(
    h: &mut Host,
    m: &mut Mem,
    name: u32,
    len: u32,
    value: u32,
) -> i32 {
    let command = m
        .name(name, len)
        .map(|name| MachineCommand::Boolean(name.to_owned(), value != 0));
    h.ask_machine(command)
}

pub(super) fn machine_set_text(
    h: &mut Host,
    m: &mut Mem,
    name: u32,
    len: u32,
    text: u32,
    text_len: u32,
) -> i32 {
    let command = m
        .name(name, len)
        .zip(m.name(text, text_len))
        .map(|(name, text)| MachineCommand::Text(name.to_owned(), text.to_owned()));
    h.ask_machine(command)
}

/// Fires an event input of the state machine.
pub(super) fn machine_fire(h: &mut Host, m: &mut Mem, name: u32, len: u32) -> i32 {
    let command = m
        .name(name, len)
        .map(|name| MachineCommand::Fire(name.to_owned()));
    h.ask_machine(command)
}

// ── Workers ──────────────────────────────────────────────────────────────

/// How many workers can run at once on this device; 0 when there are none.
pub(super) fn worker_count(h: &mut Host) -> u32 {
    h.workers.available()
}

/// Starts another instance of this script on its own thread. It cannot touch
/// the scene; it receives jobs in `dl_work` and answers with `worker_reply`.
pub(super) fn worker_spawn(h: &mut Host) -> u32 {
    h.charge += LOAD_COST;
    match h.workers.spawn() {
        Some(worker) => worker,
        None => {
            h.fail(code(Error::LimitReached));
            NONE
        }
    }
}

/// Queues a copy of `len` bytes as a job for the worker.
pub(super) fn worker_post(h: &mut Host, m: &mut Mem, worker: u32, ptr: u32, len: u32) -> i32 {
    if len > MAX_JOB {
        return h.fail(code(Error::LimitReached));
    }
    let Some(job) = m.bytes(ptr, len) else {
        return h.fail(BAD_MEMORY);
    };
    h.charge += u64::from(len) / 8;
    let result = h.workers.post(worker, job);
    h.done(result)
}

pub(super) fn worker_destroy(h: &mut Host, worker: u32) -> i32 {
    let result = h.workers.destroy(worker);
    h.done(result)
}

/// From a worker, sends `len` bytes back to the script that started it,
/// which receives them in `dl_worker_message` before its next update.
pub(super) fn worker_reply(h: &mut Host, m: &mut Mem, ptr: u32, len: u32) -> i32 {
    if len > MAX_JOB {
        return h.fail(code(Error::LimitReached));
    }
    let Some(reply) = m.bytes(ptr, len) else {
        return h.fail(BAD_MEMORY);
    };
    h.charge += u64::from(len) / 8;
    match &mut h.replies {
        Some(replies) if replies.len() < MAX_REPLIES => {
            replies.push(reply.to_vec());
            0
        }
        Some(_) => h.fail(code(Error::LimitReached)),
        None => h.fail(code(Error::WrongKind)),
    }
}

/// Every imported function: `plain` ones take numbers only, `mem` ones also
/// read or write the script's memory.
macro_rules! imports {
    ($with:ident) => {
        $with! {
            plain last_error() -> i32;
            mem log(ptr: u32, len: u32);
            mem emit(ptr: u32, len: u32) -> i32;
            mem message(ptr: u32, capacity: u32) -> u32;
            mem stage_size(out: u32) -> i32;
            mem canvas_size(out: u32) -> i32;
            mem viewport(out: u32) -> i32;

            plain root() -> u32;
            plain main() -> u32;
            plain group() -> u32;
            plain shape() -> u32;
            mem animation(ptr: u32, len: u32) -> u32;
            plain destroy(node: u32) -> i32;
            plain destroy_tree(node: u32) -> i32;
            plain clear() -> i32;
            plain add(parent: u32, child: u32) -> i32;
            plain insert_below(child: u32, sibling: u32) -> i32;
            plain detach(node: u32) -> i32;

            plain set_transform(node: u32, e11: f32, e12: f32, e21: f32, e22: f32, tx: f32, ty: f32) -> i32;
            mem set_transforms(nodes: u32, transforms: u32, count: u32) -> i32;
            plain set_opacity(node: u32, opacity: f32) -> i32;
            plain set_visible(node: u32, visible: u32) -> i32;
            plain set_blend(node: u32, mode: u32) -> i32;
            plain set_clip(node: u32, clip: u32) -> i32;
            plain set_mask(node: u32, mask: u32, mode: u32) -> i32;

            plain path_reset(node: u32) -> i32;
            mem path_append(node: u32, commands: u32, commands_len: u32, points: u32, count: u32) -> i32;
            plain path_rect(node: u32, x: f32, y: f32, width: f32, height: f32, radius: f32) -> i32;
            plain path_ellipse(node: u32, cx: f32, cy: f32, rx: f32, ry: f32) -> i32;
            plain set_fill(node: u32, color: u32) -> i32;
            mem set_fill_gradient(node: u32, kind: u32, spread: u32, geometry: u32, stops: u32, count: u32) -> i32;
            plain set_fill_rule(node: u32, even_odd: u32) -> i32;
            plain set_stroke(node: u32, width: f32, color: u32) -> i32;
            mem set_stroke_gradient(node: u32, width: f32, kind: u32, spread: u32, geometry: u32, stops: u32, count: u32) -> i32;
            plain set_stroke_cap(node: u32, cap: u32) -> i32;
            plain set_stroke_join(node: u32, join: u32, miter_limit: f32) -> i32;
            mem set_stroke_dash(node: u32, pattern: u32, count: u32, offset: f32) -> i32;
            plain set_trim(node: u32, begin: f32, end: f32) -> i32;

            plain text() -> u32;
            mem set_text(node: u32, ptr: u32, len: u32) -> i32;
            mem set_font(node: u32, ptr: u32, len: u32) -> i32;
            plain set_font_size(node: u32, size: f32) -> i32;
            plain set_text_align(node: u32, x: f32, y: f32) -> i32;
            plain set_text_box(node: u32, width: f32, height: f32, wrap: u32) -> i32;
            plain set_text_spacing(node: u32, letter: f32, line: f32) -> i32;
            plain set_text_outline(node: u32, width: f32, color: u32) -> i32;
            plain set_text_italic(node: u32, shear: f32) -> i32;

            mem image(ptr: u32, len: u32) -> u32;
            mem image_size(node: u32, out: u32) -> i32;
            plain set_image_size(node: u32, width: f32, height: f32) -> i32;

            mem bounds(node: u32, out: u32) -> i32;
            plain contains(node: u32, x: f32, y: f32) -> u32;
            plain hit(x: f32, y: f32) -> u32;
            plain parent(node: u32) -> u32;

            plain clear_effects(node: u32) -> i32;
            plain add_blur(node: u32, sigma: f32) -> i32;
            plain add_drop_shadow(node: u32, color: u32, angle: f32, distance: f32, sigma: f32) -> i32;
            plain add_fill_effect(node: u32, color: u32) -> i32;
            plain add_tint(node: u32, black: u32, white: u32, intensity: f32) -> i32;
            plain add_tritone(node: u32, shadow: u32, midtone: u32, highlight: u32, blend: f32) -> i32;

            plain total_frames(node: u32) -> f32;
            plain duration(node: u32) -> f32;
            mem animation_size(node: u32, out: u32) -> i32;
            plain play(node: u32) -> i32;
            plain pause(node: u32) -> i32;
            plain stop(node: u32) -> i32;
            plain set_frame(node: u32, frame: f32) -> i32;
            plain frame(node: u32) -> f32;
            plain set_mode(node: u32, mode: u32) -> i32;
            plain set_loop(node: u32, looping: u32) -> i32;
            plain set_loop_count(node: u32, count: u32) -> i32;
            plain set_speed(node: u32, speed: f32) -> i32;
            plain set_segment(node: u32, start: f32, end: f32) -> i32;
            plain clear_segment(node: u32) -> i32;
            mem set_marker(node: u32, ptr: u32, len: u32) -> i32;
            plain is_playing(node: u32) -> u32;
            plain is_complete(node: u32) -> u32;
            plain loops(node: u32) -> u32;
            plain set_volume(node: u32, volume: f32) -> i32;
            mem set_theme(node: u32, ptr: u32, len: u32) -> i32;
            mem set_slot_color(node: u32, ptr: u32, len: u32, color: u32) -> i32;
            mem set_slot_scalar(node: u32, ptr: u32, len: u32, value: f32) -> i32;
            mem set_slot_vector(node: u32, ptr: u32, len: u32, x: f32, y: f32) -> i32;
            mem reset_slot(node: u32, ptr: u32, len: u32) -> i32;
            plain reset_slots(node: u32) -> i32;

            mem sound(ptr: u32, len: u32) -> u32;
            plain play_sound(sound: u32, volume: f32, rate: f32) -> i32;
            plain stop_sound(sound: u32) -> i32;
            plain destroy_sound(sound: u32) -> i32;

            mem machine_set_number(name: u32, len: u32, value: f32) -> i32;
            mem machine_set_boolean(name: u32, len: u32, value: u32) -> i32;
            mem machine_set_text(name: u32, len: u32, text: u32, text_len: u32) -> i32;
            mem machine_fire(name: u32, len: u32) -> i32;

            plain worker_count() -> u32;
            plain worker_spawn() -> u32;
            mem worker_post(worker: u32, ptr: u32, len: u32) -> i32;
            plain worker_destroy(worker: u32) -> i32;
            mem worker_reply(ptr: u32, len: u32) -> i32;
        }
    };
}
pub(super) use imports;
