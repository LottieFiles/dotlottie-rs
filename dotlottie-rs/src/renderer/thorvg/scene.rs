//! Retained scene graph drawn above the loaded animation, in composition units.

mod instance;
mod playback;
#[cfg(feature = "audio")]
mod sound;

use std::collections::BTreeMap;
use std::ffi::CStr;
#[cfg(feature = "audio")]
use std::sync::Arc;

use super::{tvg, IntoResult};
use crate::player::Mode;
use crate::renderer::{AssetResolver, Marker, Rgba, Segment, SlotType};
use instance::Instance;
#[cfg(feature = "audio")]
pub use sound::SoundId;

/// Resolves the `src` of audio kept outside an animation's data.
#[cfg(feature = "audio")]
pub(crate) type AudioLookup = crate::audio::AudioSourceLookup;
#[cfg(not(feature = "audio"))]
pub(crate) type AudioLookup = std::convert::Infallible;

const ROOT: u16 = 0;
const MAX_NODES: usize = 16_384;
const MAX_ANIMATIONS: usize = 64;
const MAX_DEPTH: usize = 64;
const MAX_PATH_COST: u32 = 65_536;
const MAX_STOPS: usize = 64;
const MAX_DASHES: usize = 32;
const MAX_EFFECTS: u8 = 8;
const EFFECT_QUALITY: i32 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("node does not exist")]
    InvalidNode,
    #[error("wrong node kind")]
    WrongKind,
    #[error("invalid argument")]
    InvalidArgument,
    #[error("limit reached")]
    LimitReached,
    #[error("node is in use as a clip or mask")]
    InUse,
    #[error("would create a cycle")]
    Cycle,
    #[error("invalid data")]
    InvalidData,
    #[error("sound does not exist")]
    InvalidSound,
    #[error("renderer error")]
    Renderer,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Handle to a node. A handle of a destroyed node is rejected, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NodeId(u32);

impl NodeId {
    fn new(index: u16, generation: u16) -> Self {
        Self((generation as u32) << 16 | index as u32)
    }

    fn index(self) -> u16 {
        self.0 as u16
    }

    fn generation(self) -> u16 {
        (self.0 >> 16) as u16
    }

    pub fn to_bits(self) -> u32 {
        self.0
    }

    pub fn from_bits(bits: u32) -> Self {
        Self(bits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Group,
    Shape,
    Animation,
}

/// `x' = e11 * x + e12 * y + tx`, `y' = e21 * x + e22 * y + ty`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine {
    pub e11: f32,
    pub e12: f32,
    pub e21: f32,
    pub e22: f32,
    pub tx: f32,
    pub ty: f32,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        e11: 1.0,
        e12: 0.0,
        e21: 0.0,
        e22: 1.0,
        tx: 0.0,
        ty: 0.0,
    };

    pub fn translation(x: f32, y: f32) -> Self {
        Self {
            tx: x,
            ty: y,
            ..Self::IDENTITY
        }
    }

    pub fn scale(x: f32, y: f32) -> Self {
        Self {
            e11: x,
            e22: y,
            ..Self::IDENTITY
        }
    }

    /// Clockwise on screen, in degrees.
    pub fn rotation(degrees: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        Self {
            e11: cos,
            e12: -sin,
            e21: sin,
            e22: cos,
            tx: 0.0,
            ty: 0.0,
        }
    }

    /// The transform that applies `self` first, then `next`.
    pub fn then(self, next: Self) -> Self {
        Self {
            e11: next.e11 * self.e11 + next.e12 * self.e21,
            e12: next.e11 * self.e12 + next.e12 * self.e22,
            e21: next.e21 * self.e11 + next.e22 * self.e21,
            e22: next.e21 * self.e12 + next.e22 * self.e22,
            tx: next.e11 * self.tx + next.e12 * self.ty + next.tx,
            ty: next.e21 * self.tx + next.e22 * self.ty + next.ty,
        }
    }

    fn to_tvg(self) -> tvg::Tvg_Matrix {
        tvg::Tvg_Matrix {
            e11: self.e11,
            e12: self.e12,
            e13: self.tx,
            e21: self.e21,
            e22: self.e22,
            e23: self.ty,
            e31: 0.0,
            e32: 0.0,
            e33: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum BlendMode {
    Normal = 0,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Add,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum MaskMode {
    Alpha = 1,
    InverseAlpha,
    Luma,
    InverseLuma,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum FillRule {
    NonZero = 0,
    EvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StrokeCap {
    Butt = 0,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum StrokeJoin {
    Miter = 0,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Spread {
    Pad = 0,
    Reflect,
    Repeat,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorStop {
    pub offset: f32,
    pub color: Rgba,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gradient<'a> {
    Linear {
        start: [f32; 2],
        end: [f32; 2],
        stops: &'a [ColorStop],
        spread: Spread,
    },
    Radial {
        center: [f32; 2],
        radius: f32,
        stops: &'a [ColorStop],
        spread: Spread,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Free,
    ClipOf(u16),
    MaskOf(u16),
}

struct Node {
    paint: tvg::Tvg_Paint,
    kind: NodeKind,
    instance: Option<Box<Instance>>,
    parent: Option<u16>,
    children: Vec<u16>,
    clip: Option<u16>,
    mask: Option<u16>,
    role: Role,
    path_cost: u32,
    effects: u8,
}

impl Node {
    fn new(paint: tvg::Tvg_Paint, kind: NodeKind) -> Self {
        Self {
            paint,
            kind,
            instance: None,
            parent: None,
            children: Vec::new(),
            clip: None,
            mask: None,
            role: Role::Free,
            path_cost: 0,
            effects: 0,
        }
    }

    fn owner(&self) -> Option<u16> {
        match self.role {
            Role::Free => self.parent,
            Role::ClipOf(target) | Role::MaskOf(target) => Some(target),
        }
    }
}

struct Slot {
    generation: u16,
    node: Option<Node>,
}

pub struct Scene {
    // Carries the host's layout transform; holds the root group.
    anchor: tvg::Tvg_Paint,
    slots: Vec<Slot>,
    free: Vec<u16>,
    animations: Vec<u16>,
    #[cfg(feature = "audio")]
    master_volume: f32,
    #[cfg(feature = "audio")]
    sounds: sound::SoundBank,
    dirty: bool,
}

fn check(result: tvg::Tvg_Result) -> Result<()> {
    result.into_result().map_err(|_| Error::Renderer)
}

fn finite(values: &[f32]) -> Result<()> {
    if values.iter().all(|v| v.is_finite()) {
        Ok(())
    } else {
        Err(Error::InvalidArgument)
    }
}

/// ThorVG does not schedule a redraw when a paint's clip or mask changes.
fn touch(paint: tvg::Tvg_Paint) {
    let mut matrix = Affine::IDENTITY.to_tvg();
    unsafe {
        tvg::tvg_paint_get_transform(paint, &mut matrix);
        tvg::tvg_paint_set_transform(paint, &matrix);
    }
}

fn new_paint(paint: tvg::Tvg_Paint) -> Result<tvg::Tvg_Paint> {
    if paint.is_null() {
        return Err(Error::Renderer);
    }
    unsafe { tvg::tvg_paint_ref(paint) };
    Ok(paint)
}

impl Scene {
    pub(crate) fn new() -> Result<Self> {
        let anchor = new_paint(unsafe { tvg::tvg_scene_new() })?;
        let root = match new_paint(unsafe { tvg::tvg_scene_new() }) {
            Ok(root) => root,
            Err(e) => {
                unsafe { tvg::tvg_paint_unref(anchor, true) };
                return Err(e);
            }
        };
        unsafe { tvg::tvg_scene_add(anchor, root) };

        Ok(Self {
            anchor,
            slots: vec![Slot {
                generation: 0,
                node: Some(Node::new(root, NodeKind::Group)),
            }],
            free: Vec::new(),
            animations: Vec::new(),
            #[cfg(feature = "audio")]
            master_volume: 1.0,
            #[cfg(feature = "audio")]
            sounds: sound::SoundBank::new(),
            dirty: false,
        })
    }

    pub(super) fn anchor(&self) -> tvg::Tvg_Paint {
        self.anchor
    }

    pub(crate) fn set_anchor_transform(&mut self, m: &[f32; 9]) {
        let matrix = tvg::Tvg_Matrix {
            e11: m[0],
            e12: m[1],
            e13: m[2],
            e21: m[3],
            e22: m[4],
            e23: m[5],
            e31: m[6],
            e32: m[7],
            e33: m[8],
        };
        unsafe { tvg::tvg_paint_set_transform(self.anchor, &matrix) };
    }

    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    /// Moves every playing animation by `dt` milliseconds.
    pub(crate) fn advance(&mut self, dt: f32) {
        for index in 0..self.animations.len() {
            let Some(instance) = self.instance_at(self.animations[index]) else {
                continue;
            };
            self.dirty |= instance.advance(dt);
        }
        #[cfg(feature = "audio")]
        self.sounds.reap();
    }

    /// Applies pending slot changes. Returns whether the scene changed since the last call.
    pub(crate) fn prepare(&mut self) -> bool {
        for index in 0..self.animations.len() {
            let Some(instance) = self.instance_at(self.animations[index]) else {
                continue;
            };
            self.dirty |= instance.flush_slots().unwrap_or(false);
        }
        std::mem::take(&mut self.dirty)
    }

    fn instance_at(&mut self, index: u16) -> Option<&mut Instance> {
        self.at_mut(index).ok()?.instance.as_deref_mut()
    }

    /// The group every visible node descends from. It cannot be destroyed or moved.
    pub fn root(&self) -> NodeId {
        NodeId::new(ROOT, 0)
    }

    /// Live nodes, the root included.
    pub fn len(&self) -> usize {
        self.slots.len() - self.free.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() <= 1
    }

    pub fn kind(&self, id: NodeId) -> Result<NodeKind> {
        Ok(self.get(id)?.kind)
    }

    // ── Lookup ───────────────────────────────────────────────────────────

    fn at(&self, index: u16) -> Result<&Node> {
        self.slots
            .get(index as usize)
            .and_then(|slot| slot.node.as_ref())
            .ok_or(Error::InvalidNode)
    }

    fn at_mut(&mut self, index: u16) -> Result<&mut Node> {
        self.slots
            .get_mut(index as usize)
            .and_then(|slot| slot.node.as_mut())
            .ok_or(Error::InvalidNode)
    }

    fn get(&self, id: NodeId) -> Result<&Node> {
        let slot = self
            .slots
            .get(id.index() as usize)
            .ok_or(Error::InvalidNode)?;
        if slot.generation != id.generation() {
            return Err(Error::InvalidNode);
        }
        slot.node.as_ref().ok_or(Error::InvalidNode)
    }

    fn paint(&self, id: NodeId) -> Result<tvg::Tvg_Paint> {
        Ok(self.get(id)?.paint)
    }

    fn paint_of(&self, id: NodeId, kind: NodeKind) -> Result<tvg::Tvg_Paint> {
        let node = self.get(id)?;
        if node.kind != kind {
            return Err(Error::WrongKind);
        }
        Ok(node.paint)
    }

    fn node_mut(&mut self, id: NodeId) -> Result<&mut Node> {
        self.get(id)?;
        self.at_mut(id.index())
    }

    fn insert(&mut self, node: Node) -> Result<NodeId> {
        if let Some(index) = self.free.pop() {
            let slot = self
                .slots
                .get_mut(index as usize)
                .ok_or(Error::InvalidNode)?;
            slot.node = Some(node);
            return Ok(NodeId::new(index, slot.generation));
        }
        let index = self.slots.len() as u16;
        self.slots.push(Slot {
            generation: 0,
            node: Some(node),
        });
        Ok(NodeId::new(index, 0))
    }

    fn has_room(&self) -> Result<()> {
        if self.len() >= MAX_NODES {
            return Err(Error::LimitReached);
        }
        Ok(())
    }

    // ── Creation ─────────────────────────────────────────────────────────

    pub fn group(&mut self) -> Result<NodeId> {
        self.has_room()?;
        let paint = new_paint(unsafe { tvg::tvg_scene_new() })?;
        self.insert(Node::new(paint, NodeKind::Group))
    }

    pub fn shape(&mut self) -> Result<NodeId> {
        self.has_room()?;
        let paint = new_paint(unsafe { tvg::tvg_shape_new() })?;
        self.insert(Node::new(paint, NodeKind::Shape))
    }

    /// A node showing the Lottie animation `data` at its first frame and natural
    /// size, not playing. Of its audio, only what is embedded in `data` plays.
    pub fn animation(&mut self, data: &CStr, resolver: Option<AssetResolver>) -> Result<NodeId> {
        self.animation_from(data, resolver, None)
    }

    pub(crate) fn animation_from(
        &mut self,
        data: &CStr,
        resolver: Option<AssetResolver>,
        audio: Option<AudioLookup>,
    ) -> Result<NodeId> {
        self.has_room()?;
        if self.animations.len() >= MAX_ANIMATIONS {
            return Err(Error::LimitReached);
        }

        #[cfg_attr(not(feature = "audio"), allow(unused_mut))]
        let mut instance = Instance::load(data, resolver, audio)?;
        #[cfg(feature = "audio")]
        instance.set_volume(None, self.master_volume);
        let mut node = Node::new(instance.paint(), NodeKind::Animation);
        node.instance = Some(Box::new(instance));
        let id = self.insert(node)?;
        self.animations.push(id.index());
        Ok(id)
    }

    /// Destroys one node. Its children are detached and stay alive.
    pub fn destroy(&mut self, id: NodeId) -> Result<()> {
        let index = id.index();
        if index == ROOT {
            return Err(Error::InvalidArgument);
        }
        self.get(id)?;

        match self.at(index)?.role {
            Role::ClipOf(target) => self.clear_clip(target)?,
            Role::MaskOf(target) => self.clear_mask(target)?,
            Role::Free => self.unlink(index)?,
        }
        self.clear_clip(index)?;
        self.clear_mask(index)?;
        for child in self.at(index)?.children.clone() {
            self.unlink(child)?;
        }

        let slot = self
            .slots
            .get_mut(index as usize)
            .ok_or(Error::InvalidNode)?;
        if let Some(node) = slot.node.take() {
            if node.instance.is_some() {
                self.animations.retain(|&animation| animation != index);
            } else {
                unsafe { tvg::tvg_paint_unref(node.paint, true) };
            }
        }
        slot.generation = slot.generation.wrapping_add(1);
        self.free.push(index);
        self.dirty = true;
        Ok(())
    }

    /// Destroys every node but the root, and every sound.
    pub fn clear(&mut self) {
        self.release();
        #[cfg(feature = "audio")]
        self.sounds.clear();
        self.dirty = true;
    }

    // ── Tree ─────────────────────────────────────────────────────────────

    /// Puts `child` on top of `parent`'s children. A child that has a parent is moved.
    pub fn add(&mut self, parent: NodeId, child: NodeId) -> Result<()> {
        self.attach(parent, child, None)
    }

    /// Puts `child` directly below `sibling`, in `sibling`'s parent.
    pub fn insert_below(&mut self, child: NodeId, sibling: NodeId) -> Result<()> {
        let sibling_node = self.get(sibling)?;
        if sibling_node.role != Role::Free || child == sibling {
            return Err(Error::InvalidArgument);
        }
        let parent = sibling_node.parent.ok_or(Error::InvalidArgument)?;
        let parent = NodeId::new(parent, self.generation_of(parent)?);
        self.attach(parent, child, Some(sibling.index()))
    }

    pub fn detach(&mut self, child: NodeId) -> Result<()> {
        if child.index() == ROOT {
            return Err(Error::InvalidArgument);
        }
        self.get(child)?;
        self.unlink(child.index())?;
        self.dirty = true;
        Ok(())
    }

    fn generation_of(&self, index: u16) -> Result<u16> {
        self.slots
            .get(index as usize)
            .map(|slot| slot.generation)
            .ok_or(Error::InvalidNode)
    }

    fn attach(&mut self, parent: NodeId, child: NodeId, below: Option<u16>) -> Result<()> {
        let (p, c) = (parent.index(), child.index());
        let parent_paint = self.paint_of(parent, NodeKind::Group)?;
        let child_node = self.get(child)?;
        let child_paint = child_node.paint;
        if c == ROOT {
            return Err(Error::InvalidArgument);
        }
        if child_node.role != Role::Free {
            return Err(Error::InUse);
        }
        self.check_link(p, c)?;

        self.unlink(c)?;
        match below {
            Some(sibling) => {
                let sibling_paint = self.at(sibling)?.paint;
                check(unsafe { tvg::tvg_scene_insert(parent_paint, child_paint, sibling_paint) })?;
                let children = &mut self.at_mut(p)?.children;
                let position = children.iter().position(|&i| i == sibling).unwrap_or(0);
                children.insert(position, c);
            }
            None => {
                check(unsafe { tvg::tvg_scene_add(parent_paint, child_paint) })?;
                self.at_mut(p)?.children.push(c);
            }
        }
        self.at_mut(c)?.parent = Some(p);
        self.dirty = true;
        Ok(())
    }

    fn unlink(&mut self, index: u16) -> Result<()> {
        let node = self.at(index)?;
        let Some(parent) = node.parent else {
            return Ok(());
        };
        let paint = node.paint;
        let parent_paint = self.at(parent)?.paint;
        check(unsafe { tvg::tvg_scene_remove(parent_paint, paint) })?;
        self.at_mut(parent)?.children.retain(|&i| i != index);
        self.at_mut(index)?.parent = None;
        Ok(())
    }

    /// Rejects a link from `owner` to `owned` that would loop or nest too deep.
    fn check_link(&self, owner: u16, owned: u16) -> Result<()> {
        let mut depth = 1;
        let mut current = Some(owner);
        while let Some(index) = current {
            if index == owned {
                return Err(Error::Cycle);
            }
            depth += 1;
            current = self.at(index)?.owner();
        }
        if depth + self.height(owned)? > MAX_DEPTH {
            return Err(Error::LimitReached);
        }
        Ok(())
    }

    fn height(&self, index: u16) -> Result<usize> {
        let node = self.at(index)?;
        let mut tallest = 0;
        for &below in node.children.iter().chain(&node.clip).chain(&node.mask) {
            tallest = tallest.max(self.height(below)? + 1);
        }
        Ok(tallest)
    }

    // ── Any node ─────────────────────────────────────────────────────────

    pub fn set_transform(&mut self, id: NodeId, transform: Affine) -> Result<()> {
        let paint = self.paint(id)?;
        finite(&[
            transform.e11,
            transform.e12,
            transform.e21,
            transform.e22,
            transform.tx,
            transform.ty,
        ])?;
        check(unsafe { tvg::tvg_paint_set_transform(paint, &transform.to_tvg()) })?;
        self.dirty = true;
        Ok(())
    }

    /// `opacity` from 0 to 1.
    pub fn set_opacity(&mut self, id: NodeId, opacity: f32) -> Result<()> {
        let paint = self.paint(id)?;
        finite(&[opacity])?;
        let opacity = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
        check(unsafe { tvg::tvg_paint_set_opacity(paint, opacity) })?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_visible(&mut self, id: NodeId, visible: bool) -> Result<()> {
        let paint = self.paint(id)?;
        check(unsafe { tvg::tvg_paint_set_visible(paint, visible) })?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_blend(&mut self, id: NodeId, mode: BlendMode) -> Result<()> {
        let paint = self.paint(id)?;
        check(unsafe {
            tvg::tvg_paint_set_blend_method(paint, mode as u8 as tvg::Tvg_Blend_Method)
        })?;
        self.dirty = true;
        Ok(())
    }

    /// Restricts `id` to the outline of the shape `clip`, which must be out of the
    /// tree and is placed in the space of `id`'s parent.
    pub fn set_clip(&mut self, id: NodeId, clip: Option<NodeId>) -> Result<()> {
        let index = id.index();
        let paint = self.paint(id)?;
        let Some(clip) = clip else {
            self.clear_clip(index)?;
            self.dirty = true;
            return Ok(());
        };

        let clip_paint = self.paint_of(clip, NodeKind::Shape)?;
        let helper = clip.index();
        if self.at(index)?.clip == Some(helper) {
            return Ok(());
        }
        self.check_helper(index, helper)?;

        self.clear_clip(index)?;
        check(unsafe { tvg::tvg_paint_set_clip(paint, clip_paint) })?;
        touch(paint);
        self.at_mut(index)?.clip = Some(helper);
        self.at_mut(helper)?.role = Role::ClipOf(index);
        self.dirty = true;
        Ok(())
    }

    /// Shows `id` through `mask`, which must be out of the tree and is placed in
    /// the space of `id`'s parent.
    pub fn set_mask(&mut self, id: NodeId, mask: Option<(NodeId, MaskMode)>) -> Result<()> {
        let index = id.index();
        let paint = self.paint(id)?;
        let Some((mask, mode)) = mask else {
            self.clear_mask(index)?;
            self.dirty = true;
            return Ok(());
        };

        let mask_paint = self.paint(mask)?;
        let helper = mask.index();
        if self.at(index)?.mask != Some(helper) {
            self.check_helper(index, helper)?;
        }
        self.clear_mask(index)?;
        check(unsafe {
            tvg::tvg_paint_set_mask_method(paint, mask_paint, mode as u8 as tvg::Tvg_Mask_Method)
        })?;
        touch(paint);
        self.at_mut(index)?.mask = Some(helper);
        self.at_mut(helper)?.role = Role::MaskOf(index);
        self.dirty = true;
        Ok(())
    }

    fn check_helper(&self, target: u16, helper: u16) -> Result<()> {
        if helper == ROOT {
            return Err(Error::InvalidArgument);
        }
        let node = self.at(helper)?;
        if node.role != Role::Free || node.parent.is_some() {
            return Err(Error::InUse);
        }
        self.check_link(target, helper)
    }

    fn clear_clip(&mut self, index: u16) -> Result<()> {
        let node = self.at_mut(index)?;
        if let Some(helper) = node.clip.take() {
            unsafe { tvg::tvg_paint_set_clip(node.paint, std::ptr::null_mut()) };
            touch(node.paint);
            self.at_mut(helper)?.role = Role::Free;
        }
        Ok(())
    }

    fn clear_mask(&mut self, index: u16) -> Result<()> {
        let node = self.at_mut(index)?;
        if let Some(helper) = node.mask.take() {
            unsafe {
                tvg::tvg_paint_set_mask_method(
                    node.paint,
                    std::ptr::null_mut(),
                    tvg::Tvg_Mask_Method_TVG_MASK_METHOD_NONE,
                )
            };
            touch(node.paint);
            self.at_mut(helper)?.role = Role::Free;
        }
        Ok(())
    }

    // ── Shape ────────────────────────────────────────────────────────────

    fn path(&mut self, id: NodeId, cost: u32, values: &[f32]) -> Result<tvg::Tvg_Paint> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        finite(values)?;
        let node = self.node_mut(id)?;
        if node.path_cost + cost > MAX_PATH_COST {
            return Err(Error::LimitReached);
        }
        node.path_cost += cost;
        self.dirty = true;
        Ok(paint)
    }

    pub fn reset_path(&mut self, id: NodeId) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        check(unsafe { tvg::tvg_shape_reset(paint) })?;
        self.node_mut(id)?.path_cost = 0;
        self.dirty = true;
        Ok(())
    }

    pub fn move_to(&mut self, id: NodeId, x: f32, y: f32) -> Result<()> {
        let paint = self.path(id, 1, &[x, y])?;
        check(unsafe { tvg::tvg_shape_move_to(paint, x, y) })
    }

    pub fn line_to(&mut self, id: NodeId, x: f32, y: f32) -> Result<()> {
        let paint = self.path(id, 1, &[x, y])?;
        check(unsafe { tvg::tvg_shape_line_to(paint, x, y) })
    }

    pub fn cubic_to(&mut self, id: NodeId, c1: [f32; 2], c2: [f32; 2], to: [f32; 2]) -> Result<()> {
        let paint = self.path(id, 3, &[c1[0], c1[1], c2[0], c2[1], to[0], to[1]])?;
        check(unsafe { tvg::tvg_shape_cubic_to(paint, c1[0], c1[1], c2[0], c2[1], to[0], to[1]) })
    }

    pub fn close(&mut self, id: NodeId) -> Result<()> {
        let paint = self.path(id, 1, &[])?;
        check(unsafe { tvg::tvg_shape_close(paint) })
    }

    pub fn append_rect(
        &mut self,
        id: NodeId,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
    ) -> Result<()> {
        let paint = self.path(id, 16, &[x, y, width, height, radius])?;
        check(unsafe {
            tvg::tvg_shape_append_rect(paint, x, y, width, height, radius, radius, true)
        })
    }

    pub fn append_ellipse(&mut self, id: NodeId, cx: f32, cy: f32, rx: f32, ry: f32) -> Result<()> {
        let paint = self.path(id, 16, &[cx, cy, rx, ry])?;
        check(unsafe { tvg::tvg_shape_append_circle(paint, cx, cy, rx, ry, true) })
    }

    pub fn set_fill(&mut self, id: NodeId, color: Rgba) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        check(unsafe { tvg::tvg_shape_set_fill_color(paint, color.r, color.g, color.b, color.a) })?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_fill_gradient(&mut self, id: NodeId, gradient: &Gradient) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        let gradient = build_gradient(gradient)?;
        check(unsafe { tvg::tvg_shape_set_gradient(paint, gradient) })?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_fill_rule(&mut self, id: NodeId, rule: FillRule) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        check(unsafe { tvg::tvg_shape_set_fill_rule(paint, rule as u8 as tvg::Tvg_Fill_Rule) })?;
        self.dirty = true;
        Ok(())
    }

    /// A `width` of 0 removes the stroke.
    pub fn set_stroke(&mut self, id: NodeId, width: f32, color: Rgba) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        finite(&[width])?;
        check(unsafe { tvg::tvg_shape_set_stroke_width(paint, width.max(0.0)) })?;
        check(unsafe {
            tvg::tvg_shape_set_stroke_color(paint, color.r, color.g, color.b, color.a)
        })?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_stroke_gradient(
        &mut self,
        id: NodeId,
        width: f32,
        gradient: &Gradient,
    ) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        finite(&[width])?;
        let gradient = build_gradient(gradient)?;
        check(unsafe { tvg::tvg_shape_set_stroke_width(paint, width.max(0.0)) })?;
        check(unsafe { tvg::tvg_shape_set_stroke_gradient(paint, gradient) })?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_stroke_cap(&mut self, id: NodeId, cap: StrokeCap) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        check(unsafe { tvg::tvg_shape_set_stroke_cap(paint, cap as u8 as tvg::Tvg_Stroke_Cap) })?;
        self.dirty = true;
        Ok(())
    }

    pub fn set_stroke_join(
        &mut self,
        id: NodeId,
        join: StrokeJoin,
        miter_limit: f32,
    ) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        finite(&[miter_limit])?;
        check(unsafe {
            tvg::tvg_shape_set_stroke_join(paint, join as u8 as tvg::Tvg_Stroke_Join)
        })?;
        check(unsafe { tvg::tvg_shape_set_stroke_miterlimit(paint, miter_limit.max(0.0)) })?;
        self.dirty = true;
        Ok(())
    }

    /// An empty `pattern` makes the stroke solid.
    pub fn set_stroke_dash(&mut self, id: NodeId, pattern: &[f32], offset: f32) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        finite(pattern)?;
        finite(&[offset])?;
        if pattern.len() > MAX_DASHES || pattern.iter().any(|&v| v < 0.0) {
            return Err(Error::InvalidArgument);
        }
        let data = if pattern.is_empty() {
            std::ptr::null()
        } else {
            pattern.as_ptr()
        };
        check(unsafe {
            tvg::tvg_shape_set_stroke_dash(paint, data, pattern.len() as u32, offset)
        })?;
        self.dirty = true;
        Ok(())
    }

    /// Keeps the part of each sub-path between `begin` and `end`, both from 0 to 1.
    pub fn set_trim(&mut self, id: NodeId, begin: f32, end: f32) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Shape)?;
        finite(&[begin, end])?;
        check(unsafe { tvg::tvg_shape_set_trimpath(paint, begin, end, true) })?;
        self.dirty = true;
        Ok(())
    }

    // ── Group effects ────────────────────────────────────────────────────

    fn effect(&mut self, id: NodeId) -> Result<tvg::Tvg_Paint> {
        let paint = self.paint_of(id, NodeKind::Group)?;
        let node = self.node_mut(id)?;
        if node.effects >= MAX_EFFECTS {
            return Err(Error::LimitReached);
        }
        node.effects += 1;
        self.dirty = true;
        Ok(paint)
    }

    pub fn clear_effects(&mut self, id: NodeId) -> Result<()> {
        let paint = self.paint_of(id, NodeKind::Group)?;
        check(unsafe { tvg::tvg_scene_clear_effects(paint) })?;
        self.node_mut(id)?.effects = 0;
        self.dirty = true;
        Ok(())
    }

    pub fn add_blur(&mut self, id: NodeId, sigma: f32) -> Result<()> {
        finite(&[sigma])?;
        if sigma < 0.0 {
            return Err(Error::InvalidArgument);
        }
        let paint = self.effect(id)?;
        check(unsafe {
            tvg::tvg_scene_add_effect_gaussian_blur(paint, sigma as f64, 0, 0, EFFECT_QUALITY)
        })
    }

    /// `angle` in degrees.
    pub fn add_drop_shadow(
        &mut self,
        id: NodeId,
        color: Rgba,
        angle: f32,
        distance: f32,
        sigma: f32,
    ) -> Result<()> {
        finite(&[angle, distance, sigma])?;
        if sigma < 0.0 {
            return Err(Error::InvalidArgument);
        }
        let paint = self.effect(id)?;
        check(unsafe {
            tvg::tvg_scene_add_effect_drop_shadow(
                paint,
                color.r as i32,
                color.g as i32,
                color.b as i32,
                color.a as i32,
                angle as f64,
                distance as f64,
                sigma as f64,
                EFFECT_QUALITY,
            )
        })
    }

    pub fn add_fill_effect(&mut self, id: NodeId, color: Rgba) -> Result<()> {
        let paint = self.effect(id)?;
        check(unsafe {
            tvg::tvg_scene_add_effect_fill(
                paint,
                color.r as i32,
                color.g as i32,
                color.b as i32,
                color.a as i32,
            )
        })
    }

    /// Maps black to `black` and white to `white`; `intensity` from 0 to 1.
    pub fn add_tint(&mut self, id: NodeId, black: Rgba, white: Rgba, intensity: f32) -> Result<()> {
        finite(&[intensity])?;
        let paint = self.effect(id)?;
        check(unsafe {
            tvg::tvg_scene_add_effect_tint(
                paint,
                black.r as i32,
                black.g as i32,
                black.b as i32,
                white.r as i32,
                white.g as i32,
                white.b as i32,
                (intensity.clamp(0.0, 1.0) * 100.0) as f64,
            )
        })
    }

    /// `blend` from 0 (tritone only) to 1 (original colors only).
    pub fn add_tritone(
        &mut self,
        id: NodeId,
        shadow: Rgba,
        midtone: Rgba,
        highlight: Rgba,
        blend: f32,
    ) -> Result<()> {
        finite(&[blend])?;
        let paint = self.effect(id)?;
        check(unsafe {
            tvg::tvg_scene_add_effect_tritone(
                paint,
                shadow.r as i32,
                shadow.g as i32,
                shadow.b as i32,
                midtone.r as i32,
                midtone.g as i32,
                midtone.b as i32,
                highlight.r as i32,
                highlight.g as i32,
                highlight.b as i32,
                (blend.clamp(0.0, 1.0) * 255.0).round() as i32,
            )
        })
    }

    // ── Animation ────────────────────────────────────────────────────────

    fn instance(&self, id: NodeId) -> Result<&Instance> {
        self.get(id)?.instance.as_deref().ok_or(Error::WrongKind)
    }

    // Runs `change` on the node's clock, then shows the frame it lands on.
    fn drive(&mut self, id: NodeId, change: impl FnOnce(&mut playback::Playback)) -> Result<()> {
        let instance = self
            .node_mut(id)?
            .instance
            .as_deref_mut()
            .ok_or(Error::WrongKind)?;
        if instance.drive(change)? {
            self.dirty = true;
        }
        Ok(())
    }

    pub fn total_frames(&self, id: NodeId) -> Result<f32> {
        Ok(self.instance(id)?.total_frames())
    }

    /// In milliseconds.
    pub fn duration(&self, id: NodeId) -> Result<f32> {
        Ok(self.instance(id)?.duration())
    }

    /// Width and height in the animation's own units.
    pub fn animation_size(&self, id: NodeId) -> Result<(f32, f32)> {
        self.instance(id)?.size()
    }

    pub fn markers(&self, id: NodeId) -> Result<&[Marker]> {
        Ok(self.instance(id)?.markers())
    }

    /// Resumes from the current frame, or from the beginning when nothing is left to play.
    pub fn play(&mut self, id: NodeId) -> Result<()> {
        self.drive(id, |playback| playback.play())
    }

    pub fn pause(&mut self, id: NodeId) -> Result<()> {
        self.drive(id, |playback| playback.pause())
    }

    /// Pauses on the frame playback starts from.
    pub fn stop(&mut self, id: NodeId) -> Result<()> {
        self.drive(id, |playback| playback.stop())
    }

    /// `frame` is clamped to the segment.
    pub fn set_frame(&mut self, id: NodeId, frame: f32) -> Result<()> {
        finite(&[frame])?;
        self.drive(id, |playback| playback.seek(frame))
    }

    pub fn set_mode(&mut self, id: NodeId, mode: Mode) -> Result<()> {
        self.drive(id, |playback| playback.set_mode(mode))
    }

    pub fn set_loop(&mut self, id: NodeId, looping: bool) -> Result<()> {
        self.drive(id, |playback| playback.set_looping(looping))
    }

    /// How many passes a looping animation plays; `0` loops forever.
    pub fn set_loop_count(&mut self, id: NodeId, count: u32) -> Result<()> {
        self.drive(id, |playback| playback.set_loop_count(count))
    }

    pub fn set_speed(&mut self, id: NodeId, speed: f32) -> Result<()> {
        if !speed.is_finite() || speed <= 0.0 {
            return Err(Error::InvalidArgument);
        }
        self.drive(id, |playback| playback.set_speed(speed))
    }

    /// Limits playback to a frame range; `None` plays the whole animation.
    pub fn set_segment(&mut self, id: NodeId, segment: Option<Segment>) -> Result<()> {
        if let Some(Segment { start, end }) = segment {
            finite(&[start, end])?;
            let last = self.instance(id)?.playback().last_frame();
            if start < 0.0 || start >= end || end > last {
                return Err(Error::InvalidArgument);
            }
        }
        self.drive(id, |playback| playback.set_segment(segment))
    }

    pub fn frame(&self, id: NodeId) -> Result<f32> {
        Ok(self.instance(id)?.playback().frame())
    }

    pub fn is_playing(&self, id: NodeId) -> Result<bool> {
        Ok(self.instance(id)?.playback().is_playing())
    }

    /// Whether playback ran to its end and stopped there.
    pub fn is_complete(&self, id: NodeId) -> Result<bool> {
        Ok(self.instance(id)?.playback().is_complete())
    }

    /// Passes completed since playback last started from the beginning.
    pub fn loops(&self, id: NodeId) -> Result<u32> {
        Ok(self.instance(id)?.playback().loops())
    }

    /// The volume of the animation's audio, from 0 to 1, under the player's volume.
    #[cfg(feature = "audio")]
    pub fn set_volume(&mut self, id: NodeId, volume: f32) -> Result<()> {
        finite(&[volume])?;
        let master = self.master_volume;
        self.instance_mut(id)?.set_volume(Some(volume), master);
        Ok(())
    }

    #[cfg(feature = "audio")]
    pub(crate) fn set_master_volume(&mut self, volume: f32) {
        let master = if volume > 0.0 { volume.min(1.0) } else { 0.0 };
        self.master_volume = master;
        for index in 0..self.animations.len() {
            if let Some(instance) = self.instance_at(self.animations[index]) {
                instance.set_volume(None, master);
            }
        }
        self.sounds.set_volume(master);
    }

    // ── Sounds ───────────────────────────────────────────────────────────

    /// Loads encoded audio (MP3, or another format the build enables) to fire
    /// with [`Self::play_sound`].
    #[cfg(feature = "audio")]
    pub fn sound(&mut self, data: &[u8]) -> Result<SoundId> {
        self.sounds.load(Arc::from(data))
    }

    #[cfg(feature = "audio")]
    pub(crate) fn sound_from(&mut self, data: Arc<[u8]>) -> Result<SoundId> {
        self.sounds.load(data)
    }

    /// Stops the sound's voices and frees it.
    #[cfg(feature = "audio")]
    pub fn destroy_sound(&mut self, sound: SoundId) -> Result<()> {
        self.sounds.destroy(sound)
    }

    /// Plays the sound once from its beginning, over any voices already playing.
    /// `volume` from 0 to 1, under the player's volume; `rate` 1 is the natural
    /// speed and pitch. Past 16 voices, the oldest is cut off.
    #[cfg(feature = "audio")]
    pub fn play_sound(&mut self, sound: SoundId, volume: f32, rate: f32) -> Result<()> {
        finite(&[volume, rate])?;
        if rate <= 0.0 {
            return Err(Error::InvalidArgument);
        }
        self.sounds.play(sound, volume.clamp(0.0, 1.0), rate)
    }

    /// Stops every voice playing the sound.
    #[cfg(feature = "audio")]
    pub fn stop_sound(&mut self, sound: SoundId) -> Result<()> {
        self.sounds.stop(sound)
    }

    #[cfg(all(test, feature = "audio"))]
    fn audio_state(&self, id: NodeId) -> audio_tests::AudioState {
        let instance = self.instance(id).unwrap();
        let audio = instance.audio();
        let mut offsets = audio.layer_offsets();
        offsets.sort_by(f32::total_cmp);
        audio_tests::AudioState {
            active: audio.active_layer_count(),
            started: audio.started_layer_count(),
            offsets,
            rate: audio.rate(),
            volume: audio.volume(),
        }
    }

    // ── Slots ────────────────────────────────────────────────────────────

    fn instance_mut(&mut self, id: NodeId) -> Result<&mut Instance> {
        self.instance(id)?;
        self.dirty = true;
        self.node_mut(id)?
            .instance
            .as_deref_mut()
            .ok_or(Error::WrongKind)
    }

    /// Overrides one slot of the animation, above its theme.
    pub fn set_slot(&mut self, id: NodeId, slot_id: &str, slot: SlotType) -> Result<()> {
        self.instance_mut(id)?.set_slot(slot_id, slot)
    }

    /// Returns one slot to the theme's value, or to the authored one.
    pub fn reset_slot(&mut self, id: NodeId, slot_id: &str) -> Result<()> {
        self.instance_mut(id)?.reset_slot(slot_id);
        Ok(())
    }

    pub fn reset_slots(&mut self, id: NodeId) -> Result<()> {
        self.instance_mut(id)?.reset_slots();
        Ok(())
    }

    /// Replaces the animation's theme; an empty `theme` removes it. Slot overrides stay.
    pub fn set_theme(&mut self, id: NodeId, theme: BTreeMap<String, SlotType>) -> Result<()> {
        self.instance_mut(id)?.set_theme(theme)
    }

    #[cfg(all(feature = "dotlottie", feature = "theming"))]
    pub(crate) fn source(&self, id: NodeId) -> Result<Option<&str>> {
        Ok(self.instance(id)?.source())
    }

    #[cfg(all(feature = "dotlottie", feature = "theming"))]
    pub(crate) fn set_source(&mut self, id: NodeId, source: &str) -> Result<()> {
        self.instance_mut(id)?.set_source(source);
        Ok(())
    }

    // ── Teardown ─────────────────────────────────────────────────────────

    fn release(&mut self) {
        for index in 0..self.slots.len() as u16 {
            let _ = self.clear_clip(index);
            let _ = self.clear_mask(index);
        }
        for index in 0..self.slots.len() as u16 {
            let Ok(node) = self.at_mut(index) else {
                continue;
            };
            let (paint, children) = (node.paint, std::mem::take(&mut node.children));
            for child in children {
                if let Ok(child) = self.at_mut(child) {
                    unsafe { tvg::tvg_scene_remove(paint, child.paint) };
                    child.parent = None;
                }
            }
        }
        for (index, slot) in self.slots.iter_mut().enumerate().skip(1) {
            if let Some(node) = slot.node.take() {
                if node.instance.is_none() {
                    unsafe { tvg::tvg_paint_unref(node.paint, true) };
                }
                slot.generation = slot.generation.wrapping_add(1);
                self.free.push(index as u16);
            }
        }
        self.animations.clear();
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        self.release();
        if let Ok(root) = self.at(ROOT) {
            unsafe {
                tvg::tvg_scene_remove(self.anchor, root.paint);
                tvg::tvg_paint_unref(root.paint, true);
            }
        }
        unsafe { tvg::tvg_paint_unref(self.anchor, true) };
    }
}

fn build_gradient(gradient: &Gradient) -> Result<tvg::Tvg_Gradient> {
    let (stops, spread) = match *gradient {
        Gradient::Linear { stops, spread, .. } | Gradient::Radial { stops, spread, .. } => {
            (stops, spread)
        }
    };
    if stops.is_empty() || stops.len() > MAX_STOPS {
        return Err(Error::InvalidArgument);
    }
    let mut tvg_stops = Vec::with_capacity(stops.len());
    for stop in stops {
        finite(&[stop.offset])?;
        tvg_stops.push(tvg::Tvg_Color_Stop {
            offset: stop.offset.clamp(0.0, 1.0),
            r: stop.color.r,
            g: stop.color.g,
            b: stop.color.b,
            a: stop.color.a,
        });
    }

    let raw = match *gradient {
        Gradient::Linear { start, end, .. } => {
            finite(&[start[0], start[1], end[0], end[1]])?;
            let raw = unsafe { tvg::tvg_linear_gradient_new() };
            if raw.is_null() {
                return Err(Error::Renderer);
            }
            unsafe { tvg::tvg_linear_gradient_set(raw, start[0], start[1], end[0], end[1]) };
            raw
        }
        Gradient::Radial { center, radius, .. } => {
            finite(&[center[0], center[1], radius])?;
            if radius < 0.0 {
                return Err(Error::InvalidArgument);
            }
            let raw = unsafe { tvg::tvg_radial_gradient_new() };
            if raw.is_null() {
                return Err(Error::Renderer);
            }
            unsafe {
                tvg::tvg_radial_gradient_set(
                    raw, center[0], center[1], radius, center[0], center[1], 0.0,
                )
            };
            raw
        }
    };

    let result = unsafe {
        let stops =
            tvg::tvg_gradient_set_color_stops(raw, tvg_stops.as_ptr(), tvg_stops.len() as u32);
        let spread = tvg::tvg_gradient_set_spread(raw, spread as u8 as tvg::Tvg_Stroke_Fill);
        check(stops).and(check(spread))
    };
    if let Err(e) = result {
        unsafe { tvg::tvg_gradient_del(raw) };
        return Err(e);
    }
    Ok(raw)
}

#[cfg(all(test, feature = "audio", feature = "dotlottie"))]
mod audio_tests {
    use super::*;
    use crate::{ColorSpace, Player};

    pub(super) struct AudioState {
        /// Audio layers in their range.
        pub active: usize,
        /// Those handed to the platform.
        pub started: usize,
        pub offsets: Vec<f32>,
        pub rate: f32,
        pub volume: f32,
    }

    const FRAME: f32 = 1000.0 / 30.0;

    struct Stage {
        player: Player,
        node: NodeId,
        _buffer: Vec<u32>,
    }

    impl Stage {
        /// The audio animation as a node; the main animation stays paused.
        fn new() -> Self {
            let mut buffer = vec![0u32; 256 * 256];
            let mut player = Player::new();
            player
                .set_sw_target(&mut buffer, 256, 256, 256, ColorSpace::ABGR8888)
                .unwrap();
            let data = include_bytes!(
                "../../../assets/animations/dotlottie/v2/happy_birthday_audio.lottie"
            );
            player.load_dotlottie_data(data).unwrap();

            let node = player.scene_animation("Main Scene").unwrap();
            let scene = player.scene_mut().unwrap();
            scene.add(scene.root(), node).unwrap();
            Self {
                player,
                node,
                _buffer: buffer,
            }
        }

        fn scene(&mut self) -> &mut Scene {
            self.player.scene_mut().unwrap()
        }

        fn ticks(&mut self, count: usize) -> AudioState {
            for _ in 0..count {
                let _ = self.player.tick(FRAME);
            }
            let node = self.node;
            self.scene().audio_state(node)
        }
    }

    #[test]
    fn audio_follows_the_node_clock() {
        let mut stage = Stage::new();
        let node = stage.node;

        let idle = stage.ticks(3);
        assert_eq!(idle.started, 0, "a paused node is silent");

        stage.scene().play(node).unwrap();
        let playing = stage.ticks(10);
        assert!(playing.active > 0);
        assert_eq!(playing.started, playing.active);
        assert_eq!(
            stage.player.audio_started_count(),
            0,
            "the main animation is paused"
        );

        stage.scene().stop(node).unwrap();
        assert_eq!(stage.ticks(1).started, 0);

        stage.scene().play(node).unwrap();
        let replayed = stage.ticks(10);
        assert_eq!(replayed.started, replayed.active);
        assert!(replayed.started > 0);

        stage.scene().set_mode(node, Mode::Reverse).unwrap();
        assert_eq!(stage.ticks(2).started, 0, "audio is suspended in reverse");
        stage.scene().set_mode(node, Mode::Forward).unwrap();
        let forward = stage.ticks(2);
        assert!(forward.started > 0);
    }

    #[test]
    fn seeking_moves_the_clips() {
        let mut stage = Stage::new();
        let node = stage.node;
        stage.scene().play(node).unwrap();
        stage.ticks(2);

        // The piano_keys layer covers frames 75..254 at 30 fps.
        stage.scene().set_frame(node, 105.0).unwrap();
        let seeked = stage.ticks(1);
        assert!(
            seeked
                .offsets
                .iter()
                .any(|offset| (offset - 1.0).abs() < 0.1),
            "{:?}",
            seeked.offsets
        );
    }

    #[test]
    fn a_loop_restarts_the_clips_at_the_segment_start() {
        let mut stage = Stage::new();
        let node = stage.node;
        let segment = Segment {
            start: 90.0,
            end: 120.0,
        };
        let scene = stage.scene();
        scene.set_segment(node, Some(segment)).unwrap();
        scene.set_loop(node, true).unwrap();
        scene.play(node).unwrap();
        let at_start = stage.ticks(1);
        assert!(!at_start.offsets.is_empty());

        for _ in 0..200 {
            if stage.scene().loops(node) == Ok(1) {
                break;
            }
            stage.ticks(1);
        }
        assert_eq!(stage.scene().loops(node), Ok(1));
        // The clips restart on the first frame of the new pass.
        let wrapped = stage.ticks(1);
        assert_eq!(at_start.offsets.len(), wrapped.offsets.len());
        for (start, wrap) in at_start.offsets.iter().zip(&wrapped.offsets) {
            assert!((start - wrap).abs() < 0.1, "{start} vs {wrap}");
        }
    }

    #[test]
    fn speed_and_volume_reach_the_audio() {
        let mut stage = Stage::new();
        let node = stage.node;
        let scene = stage.scene();
        scene.set_speed(node, 2.0).unwrap();
        scene.set_volume(node, 0.5).unwrap();
        stage.player.set_audio_volume(0.5);

        let state = stage.ticks(1);
        assert_eq!((state.rate, state.volume), (2.0, 0.25));

        let other = stage.player.scene_animation("Main Scene").unwrap();
        assert_eq!(stage.scene().audio_state(other).volume, 0.5);
    }

    #[test]
    fn sounds_of_the_dotlottie_are_fired_by_handle() {
        let mut stage = Stage::new();
        let pop = stage
            .player
            .scene_sound("audio_plugin_1773744781684_uzx6h.mp3")
            .unwrap();
        // The container path works too.
        assert!(stage
            .player
            .scene_sound("u/audio_plugin_1773744781684_uzx6h.mp3")
            .is_ok());
        assert_eq!(
            stage.player.scene_sound("missing.mp3"),
            Err(Error::InvalidData)
        );
        assert_eq!(
            stage.player.scene_sound("manifest.json"),
            Err(Error::InvalidData)
        );

        // Whether a voice starts depends on the machine's audio device;
        // `audio::sounds` tests the voices themselves.
        let scene = stage.scene();
        scene.play_sound(pop, 0.0, 1.0).unwrap();
        scene.play_sound(pop, 0.0, 1.5).unwrap();
        assert_eq!(scene.play_sound(pop, 1.0, 0.0), Err(Error::InvalidArgument));
        assert_eq!(
            scene.play_sound(pop, f32::NAN, 1.0),
            Err(Error::InvalidArgument)
        );
        scene.stop_sound(pop).unwrap();

        scene.play_sound(pop, 0.0, 1.0).unwrap();
        scene.destroy_sound(pop).unwrap();
        assert_eq!(scene.play_sound(pop, 0.0, 1.0), Err(Error::InvalidSound));

        let again = scene.sound(b"not audio").unwrap();
        assert_ne!(again, pop);
        scene.play_sound(again, 0.0, 1.0).unwrap();
        scene.clear();
        assert_eq!(scene.stop_sound(again), Err(Error::InvalidSound));
        assert_eq!(scene.sound(&[]), Err(Error::InvalidData));
    }
}
