//! The nodes a script composes, over ThorVG. This is the only part of
//! scripting that knows ThorVG: units, ownership and what may be called when.
//!
//! A node lives while the script holds it or while it is under a node that
//! lives. Its place is set on ThorVG once a frame, by [`Scene::flush`], however
//! often the script moved it.

use crate::assets::Assets;
use crate::renderer::{tvg, AssetHook};

mod compose;
mod copy;
mod effects;
mod gradient;
mod lent;
mod picture;
mod probe;
mod rows;
mod shape;
mod slots;
mod sprite;
mod text;

pub(crate) use effects::Effect;
use effects::Effects;
pub(crate) use gradient::Along;
use gradient::Gradient;
use picture::{File, Picture};
use probe::{Extent, Place, Spot, NOWHERE};
pub(crate) use rows::Rows;
use shape::Look;
use sprite::{Lottie, Sprite};
use text::{Font, Text};

/// The most nodes and gradients a script may have.
const MAX_NODES: usize = 1 << 17;
/// An id is a slot, and above these bits how often the slot was used before:
/// one kept past its node's end names no other.
const SLOT_BITS: u32 = 20;
const SLOT_MASK: u32 = (1 << SLOT_BITS) - 1;
/// How many nodes may be under each other. ThorVG calls itself for each, on a stack
/// that may be small: of 512 KB, some 1,500 groups were too many.
const MAX_DEPTH: usize = 256;
/// What the calls of a frame may have the player do that grows with what there is,
/// and not with what is passed: about as many steps. The script pays for a call
/// alone.
const FRAME_WORK: usize = 1 << 27;
/// The same for all that it does before its first frame, which is when it loads.
const START_WORK: usize = 8 * FRAME_WORK;
/// What it takes ThorVG to go past one node of a group, as it does to find another.
/// Each is wherever the system put it, so it may take ten times that. But a script
/// that lets go of 10,000 at once is not to be stopped.
const PASS_WORK: usize = 2;
/// No node. The first slot is never used.
const NONE: u32 = 0;
const ROOT: u32 = 1;

/// How far from its parent a node may be, either way.
const MAX_PLACE: f32 = 1e6;
/// How far from its node a point of a shape may be, and how wide a stroke. ThorVG
/// has places in pixels as integers. A curve that comes to some millions of them
/// may never end drawing, which is not counted as the script's time. That is of
/// all a point is scaled by, and this is of the point alone: it is for what no
/// one means, and does not stop what someone does.
const MAX_SIZE: f32 = 1e5;

/// Why a call was refused. It stops the script.
pub(crate) type Refused = &'static str;

const NO_NODE: Refused = "a node that is no more";
const NOT_FINITE: Refused = "a number that is not finite";
const TOO_FAR: Refused = "a place that is not finite, or past a million";
const TOO_LARGE: Refused = "a size that is not finite, or past a hundred thousand";
const NO_SUCH: Refused = "a choice there is not";
const TOO_DEEP: Refused = "a node more than 256 deep";
const TOO_MUCH: Refused = "more work than there is time for in a frame";
pub(crate) const TOO_MANY: Refused = "more nodes and gradients than a script may have";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Group,
    /// A group that has effects, or had: where they are among [`Scene::effects`]. Of
    /// the others too, the number is where the rest of it is.
    Filtered(u16),
    Shape,
    Text(u16),
    Picture(u16),
    Animation(u16),
    /// Not a node, though it is in a slot as they are.
    Gradient(u16),
    /// Nor are these, which are not the scene's: see [`Scene::lend`].
    Sound,
    Playback,
    Worker,
    Shader,
    Material,
    Mesh,
    Surface,
}

impl Kind {
    fn is_group(self) -> bool {
        matches!(self, Self::Group | Self::Filtered(_))
    }
}

/// What of a node nearly every call reads, and no more: a script moves many of
/// them a frame. What fewer calls read is in arrays beside, by the same slots.
struct Node {
    /// Null in a slot no node is in, which one of a gradient is too.
    paint: tvg::Tvg_Paint,
    position: [f32; 2],
    /// The id the node in this slot has, or the next one will.
    id: u32,
    kind: Kind,
    flags: u16,
    opacity: u8,
    blend: u8,
    /// What a shape is filled with, but for a gradient.
    color: u32,
}

/// Two of them have a line of the cache.
#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Node>() == 32);

/// The script has it.
const HELD: u16 = 1;
/// It is in [`Scene::moved`].
const MOVED: u16 = 1 << 1;
/// It is more than moved: its [`Form`] counts.
const FORMED: u16 = 1 << 2;
/// The path of the shape has a part that a line can go on from.
const OPEN: u16 = 1 << 3;
/// Its fill is a gradient, that of its [`Look`].
const FILLED: u16 = 1 << 4;
/// Its stroke is.
const STROKED: u16 = 1 << 5;
/// Its stroke is under its fill.
const STROKE_FIRST: u16 = 1 << 6;
/// It is filled by the even-odd rule.
const EVEN_ODD: u16 = 1 << 7;
/// Its path is trimmed as one, not each part of it.
const TRIMMED_AS_ONE: u16 = 1 << 8;
/// Its stroke is dashed.
const DASHED: u16 = 1 << 9;
/// It is in [`Scene::dashed`].
const UNMEASURED: u16 = 1 << 10;
const HIDDEN: u16 = 1 << 11;
/// It is the clip of the node it is under, and not drawn itself.
const CLIP: u16 = 1 << 12;
/// The same, and its mask.
const MASK: u16 = 1 << 13;
/// It is in [`Scene::covered`].
const COVERED: u16 = 1 << 14;
/// What it is in, in [`Scene::extents`], is of its path and stroke as they are.
const BOXED: u16 = 1 << 15;

impl Node {
    const fn empty(id: u32) -> Self {
        Self {
            paint: std::ptr::null_mut(),
            position: [0.0; 2],
            id,
            kind: Kind::Group,
            flags: 0,
            opacity: u8::MAX,
            blend: 0,
            color: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Parts {
    scale: [f32; 2],
    pivot: [f32; 2],
    rotation: f32,
}

impl Parts {
    const START: Self = Self {
        scale: [1.0; 2],
        pivot: [0.0; 2],
        rotation: 0.0,
    };
}

/// Where a node is but for its position.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    Parts(Parts),
    /// `a b c d`.
    Matrix([f32; 4]),
}

impl Form {
    const START: Self = Self::Parts(Parts::START);

    /// The matrix of a node that is at `position`: `a b c d`, and `x y`.
    #[inline(always)]
    fn place(&self, [x, y]: [f32; 2]) -> ([f32; 4], [f32; 2]) {
        match *self {
            Self::Matrix(linear) => (linear, [x, y]),
            Self::Parts(Parts {
                scale,
                pivot,
                rotation,
            }) => {
                let (sin, cos) = rotation.sin_cos();
                let (a, b) = (cos * scale[0], sin * scale[0]);
                let (c, d) = (-sin * scale[1], cos * scale[1]);
                let x = x + pivot[0] - a * pivot[0] - c * pivot[1];
                let y = y + pivot[1] - b * pivot[0] - d * pivot[1];

                ([a, b, c, d], [x, y])
            }
        }
    }
}

#[inline(always)]
fn matrix([a, b, c, d]: [f32; 4], [x, y]: [f32; 2]) -> tvg::Tvg_Matrix {
    tvg::Tvg_Matrix {
        e11: a,
        e12: c,
        e13: x,
        e21: b,
        e22: d,
        e23: y,
        e31: 0.0,
        e32: 0.0,
        e33: 1.0,
    }
}

/// The nodes around a node, by slot. Its clip and its mask are the first of those
/// under it, and after them the one drawn last.
#[derive(Clone, Copy)]
struct Links {
    parent: u32,
    first_child: u32,
    next: u32,
    prev: u32,
    /// How many are under it.
    count: u32,
}

impl Links {
    const NONE: Self = Self {
        parent: NONE,
        first_child: NONE,
        next: NONE,
        prev: NONE,
        count: 0,
    };
}

pub(crate) struct Scene {
    /// What the canvas draws: the root, fitted to the canvas.
    outer: tvg::Tvg_Paint,
    nodes: Vec<Node>,
    forms: Vec<Form>,
    links: Vec<Links>,
    looks: Vec<Look>,
    extents: Vec<Extent>,
    gradients: Rows<Gradient>,
    effects: Rows<Effects>,
    texts: Rows<Text>,
    pictures: Rows<Picture>,
    sprites: Rows<Sprite>,
    /// Those the script named, and first what is there without any.
    fonts: Vec<Font>,
    files: Vec<File>,
    lotties: Vec<Lottie>,
    assets: Assets,
    /// What the animations ask for theirs. It outlives them.
    hook: Option<AssetHook>,
    /// What texts are measured by. Null until one is.
    ruler: tvg::Tvg_Paint,
    /// What is measured with it, for its memory.
    edged: Vec<u8>,
    /// How often a gradient was made or changed.
    stamp: u32,
    /// Slots whose node ended.
    free: Vec<u32>,
    /// Slots of the nodes moved since the last flush.
    moved: Vec<u32>,
    /// Slots of the shapes with dashes yet to be counted.
    dashed: Vec<u32>,
    /// Slots of the groups whose effects, and of the texts that, ThorVG is yet to be
    /// told of.
    refiltered: Vec<u32>,
    rewritten: Vec<u32>,
    /// Slots of the nodes [`Scene::end`] has yet to end.
    ending: Vec<u32>,
    /// Ids of the nodes that have a clip or a mask, and of some that had.
    covered: Vec<u32>,
    /// Slots of nodes to copy what is under, and of their copies.
    copying: Vec<[u32; 2]>,
    /// What the nodes are in that are looked through.
    places: Vec<Place>,
    spots: Vec<Spot>,
    /// What is left of [`FRAME_WORK`].
    work: usize,
    is_changed: bool,
}

fn done(result: tvg::Tvg_Result, why: Refused) -> Result<(), Refused> {
    if result == tvg::Tvg_Result_TVG_RESULT_SUCCESS {
        Ok(())
    } else {
        Err(why)
    }
}

/// Whether it is a number, and no larger than `most`. But for the sign, the bits
/// of numbers are in the order of the numbers, with what is not one past them
/// all.
#[inline(always)]
fn is_within(number: &f32, most: f32) -> bool {
    number.to_bits() & !(1 << 31) <= most.to_bits()
}

#[inline(always)]
fn within<const N: usize>(numbers: [f32; N], most: f32, why: Refused) -> Result<[f32; N], Refused> {
    if numbers.iter().all(|number| is_within(number, most)) {
        Ok(numbers)
    } else {
        Err(why)
    }
}

#[inline(always)]
pub(crate) fn finite<const N: usize>(numbers: [f32; N]) -> Result<[f32; N], Refused> {
    within(numbers, f32::MAX, NOT_FINITE)
}

#[inline(always)]
fn places<const N: usize>(numbers: [f32; N]) -> Result<[f32; N], Refused> {
    within(numbers, MAX_PLACE, TOO_FAR)
}

#[inline(always)]
fn sizes<const N: usize>(numbers: [f32; N]) -> Result<[f32; N], Refused> {
    within(numbers, MAX_SIZE, TOO_LARGE)
}

/// Whether all of a list are within `most`. It looks at each, as that is done
/// many at once.
fn are_within(numbers: &[f32], most: f32) -> bool {
    let within = numbers.iter().map(|number| is_within(number, most));
    within.fold(true, |are, is| are & is)
}

fn channels(rgba: u32) -> [u8; 4] {
    rgba.to_be_bytes()
}

impl Scene {
    /// A scene with nothing in it but its root. ThorVG must be initialized, and
    /// stay so for as long as the scene is.
    pub(crate) fn new(assets: Assets) -> Result<Self, Refused> {
        let mut scene = Self {
            // SAFETY: it takes nothing.
            outer: unsafe { tvg::tvg_scene_new() },
            nodes: vec![Node::empty(NONE), Node::empty(ROOT)],
            forms: vec![Form::START; 2],
            links: vec![Links::NONE; 2],
            looks: vec![Look::START; 2],
            extents: vec![NOWHERE; 2],
            gradients: Rows::new(),
            effects: Rows::new(),
            texts: Rows::new(),
            pictures: Rows::new(),
            sprites: Rows::new(),
            fonts: vec![Font::fallback()],
            files: Vec::new(),
            lotties: Vec::new(),
            assets,
            hook: None,
            ruler: std::ptr::null_mut(),
            edged: Vec::new(),
            stamp: 0,
            free: Vec::new(),
            moved: Vec::new(),
            dashed: Vec::new(),
            refiltered: Vec::new(),
            rewritten: Vec::new(),
            ending: Vec::new(),
            covered: Vec::new(),
            copying: Vec::new(),
            places: Vec::new(),
            spots: Vec::new(),
            work: START_WORK,
            is_changed: true,
        };
        if scene.outer.is_null() {
            return Err("no memory for a scene");
        }
        // SAFETY: `outer` was just made. Referenced, it outlives the canvas
        // that also holds it.
        unsafe { tvg::tvg_paint_ref(scene.outer) };
        scene.create(ROOT, Kind::Group)?;
        // SAFETY: both are alive, and the root has no parent.
        let added = unsafe { tvg::tvg_scene_add(scene.outer, scene.nodes[ROOT as usize].paint) };
        done(added, "the root could not be added")?;

        Ok(scene)
    }

    /// What to add to a canvas. It is the scene's: a canvas may hold it, not
    /// free it.
    pub(crate) fn paint(&self) -> tvg::Tvg_Paint {
        self.outer
    }

    /// Fits the scene to the canvas, by a row-major matrix.
    pub(crate) fn fit(&mut self, matrix: &[f32; 9]) {
        let &[e11, e12, e13, e21, e22, e23, e31, e32, e33] = matrix;
        let matrix = tvg::Tvg_Matrix {
            e11,
            e12,
            e13,
            e21,
            e22,
            e23,
            e31,
            e32,
            e33,
        };
        // SAFETY: `outer` is alive as long as `self`.
        unsafe { set_transform(self.outer, matrix) };
    }

    /// Ids for nodes yet to be made. `None` past the most there may be.
    pub(crate) fn reserve(&mut self) -> Option<u32> {
        if let Some(slot) = self.free.pop() {
            return Some(self.nodes[slot as usize].id);
        }
        let slot = self.nodes.len();
        if slot >= MAX_NODES {
            return None;
        }
        self.nodes.push(Node::empty(slot as u32));
        self.forms.push(Form::START);
        self.links.push(Links::NONE);
        self.looks.push(Look::START);
        self.extents.push(NOWHERE);

        Some(slot as u32)
    }

    fn slot(&self, id: u32) -> Result<usize, Refused> {
        let slot = (id & SLOT_MASK) as usize;
        match self.nodes.get(slot) {
            Some(node) if node.id == id && !node.paint.is_null() => Ok(slot),
            _ => Err(NO_NODE),
        }
    }

    fn node(&mut self, id: u32) -> Result<&mut Node, Refused> {
        let slot = (id & SLOT_MASK) as usize;
        match self.nodes.get_mut(slot) {
            Some(node) if node.id == id && !node.paint.is_null() => Ok(node),
            _ => Err(NO_NODE),
        }
    }

    /// The slot of an id that was reserved, with nothing in it.
    fn vacant(&mut self, id: u32) -> Result<&mut Node, Refused> {
        match self.nodes.get_mut((id & SLOT_MASK) as usize) {
            Some(node) if node.id == id && node.flags & HELD == 0 && node.paint.is_null() => {
                Ok(node)
            }
            _ => Err("an id that is taken"),
        }
    }

    /// Has the slot of what ended be another's, by another id.
    fn vacate(&mut self, slot: u32) {
        let node = &mut self.nodes[slot as usize];
        let used = (node.id >> SLOT_BITS).wrapping_add(1);
        *node = Node::empty(used << SLOT_BITS | slot);
        self.free.push(slot);
    }

    /// Makes the node of an id that was reserved, if it is one of the two kinds that
    /// take no more than that.
    pub(crate) fn create(&mut self, id: u32, kind: Kind) -> Result<(), Refused> {
        self.vacant(id)?;
        // SAFETY: they take nothing.
        let paint = unsafe {
            match kind {
                Kind::Group => tvg::tvg_scene_new(),
                Kind::Shape => tvg::tvg_shape_new(),
                _ => return Err("a kind of node that is made otherwise"),
            }
        };
        let node = self.settle(id, paint)?;
        node.kind = kind;
        node.flags = HELD;

        Ok(())
    }

    /// Has a paint that was just made be the node of an id that was reserved.
    fn settle(&mut self, id: u32, paint: tvg::Tvg_Paint) -> Result<&mut Node, Refused> {
        if paint.is_null() {
            return Err("no memory for a node");
        }
        let node = self.vacant(id)?;
        // SAFETY: it was just made. The reference is the scene's, given up in
        // `end`.
        unsafe { tvg::tvg_paint_ref(paint) };
        node.paint = paint;

        Ok(node)
    }

    /// The script lets go of a node.
    pub(crate) fn release(&mut self, id: u32) -> Result<(), Refused> {
        if id == ROOT {
            return Ok(());
        }
        let node = self.node(id)?;
        node.flags &= !HELD;
        let slot = id & SLOT_MASK;
        if self.links[slot as usize].parent == NONE {
            self.end(slot);
        }

        Ok(())
    }

    /// Ends a node that has no parent and is not held, and those under it that
    /// nothing else keeps.
    fn end(&mut self, slot: u32) {
        self.ending.push(slot);
        while let Some(slot) = self.ending.pop() {
            let of = std::mem::replace(&mut self.links[slot as usize], Links::NONE);
            let mut child = of.first_child;
            while child != NONE {
                let links = &mut self.links[child as usize];
                let next = links.next;
                (links.parent, links.next, links.prev) = (NONE, NONE, NONE);
                let node = &mut self.nodes[child as usize];
                node.flags &= !(CLIP | MASK);
                if node.flags & HELD == 0 {
                    self.ending.push(child);
                }
                child = next;
            }
            self.forms[slot as usize] = Form::START;
            self.looks[slot as usize] = Look::START;
            let node = &self.nodes[slot as usize];
            // SAFETY: the reference is that of `create`. With no parent it is
            // the last, and the paint is not named again.
            unsafe { tvg::tvg_paint_unref(node.paint, true) };
            self.end_row(node.kind);
            self.vacate(slot);
        }
        self.is_changed = true;
    }

    /// Ends what a node had for its kind. Its paint is gone by now.
    fn end_row(&mut self, kind: Kind) {
        match kind {
            Kind::Group
            | Kind::Shape
            | Kind::Gradient(_)
            | Kind::Sound
            | Kind::Playback
            | Kind::Worker
            | Kind::Shader
            | Kind::Material
            | Kind::Mesh
            | Kind::Surface => {}
            Kind::Filtered(index) => self.effects.end(index),
            Kind::Text(index) => {
                self.texts[index] = Text::START;
                self.texts.end(index);
            }
            Kind::Picture(index) => {
                self.pictures[index] = Picture::START;
                self.pictures.end(index);
            }
            Kind::Animation(index) => {
                // SAFETY: the node that showed it is no more.
                unsafe { self.sprites[index].end() };
                self.sprites.end(index);
            }
        }
    }

    /// Has the script pay for `steps` that its call takes.
    pub(crate) fn spend(&mut self, steps: usize) -> Result<(), Refused> {
        self.work = self.work.checked_sub(steps).ok_or(TOO_MUCH)?;
        Ok(())
    }

    /// Refuses to have a node under one it may not be under.
    fn may_be_under(&mut self, into: usize, slot: usize) -> Result<(), Refused> {
        if slot == ROOT as usize {
            return Err("the root added to a node");
        }
        let (mut depth, mut above) = (0, into);
        while above != NONE as usize {
            if above == slot {
                return Err("a node added under itself");
            }
            depth += 1;
            above = self.links[above].parent as usize;
        }
        if depth + self.height(slot)? > MAX_DEPTH {
            return Err(TOO_DEEP);
        }

        Ok(())
    }

    /// How many nodes are under each other from this one down, with it.
    fn height(&mut self, top: usize) -> Result<usize, Refused> {
        let (mut at, mut depth, mut most, mut steps) = (top, 1, 1, 0);
        'down: loop {
            let first = self.links[at].first_child;
            if first != NONE {
                (at, depth, steps) = (first as usize, depth + 1, steps + 1);
                most = most.max(depth);
                continue;
            }
            while at != top {
                let Links { parent, next, .. } = self.links[at];
                if next != NONE {
                    (at, steps) = (next as usize, steps + 1);
                    continue 'down;
                }
                (at, depth) = (parent as usize, depth - 1);
            }
            self.spend(steps)?;
            return Ok(most);
        }
    }

    /// The last of a node's clip and mask, if it has any.
    fn last_cover(&self, slot: usize) -> u32 {
        let mut last = NONE;
        if self.nodes[slot].flags & COVERED != 0 {
            let mut child = self.links[slot].first_child;
            while child != NONE && self.nodes[child as usize].flags & (CLIP | MASK) != 0 {
                last = child;
                child = self.links[child as usize].next;
            }
        }
        last
    }

    /// Links a node under `into`, after `prev`, or first. It is under none.
    fn link(&mut self, into: usize, slot: usize, prev: u32) {
        let next = if prev == NONE {
            std::mem::replace(&mut self.links[into].first_child, slot as u32)
        } else {
            std::mem::replace(&mut self.links[prev as usize].next, slot as u32)
        };
        // The first slot is no node's: what is written there is not read.
        self.links[next as usize].prev = slot as u32;
        let links = &mut self.links[slot];
        (links.parent, links.next, links.prev) = (into as u32, next, prev);
        self.links[into].count += 1;
        self.is_changed = true;
    }

    /// Puts `child` last under `parent`, out of where it was.
    pub(crate) fn add(&mut self, parent: u32, child: u32) -> Result<(), Refused> {
        let (into, slot) = (self.slot(parent)?, self.slot(child)?);
        if !self.nodes[into].kind.is_group() {
            return Err("a node added to one that is not a group");
        }
        let under = self.last_cover(into);
        let links = self.links[slot];
        if links.parent == into as u32 && links.prev == under && under != slot as u32 {
            return Ok(());
        }
        self.may_be_under(into, slot)?;
        self.take_out(slot)?;
        // SAFETY: both are alive, and `child` has no parent.
        let added = unsafe { tvg::tvg_scene_add(self.nodes[into].paint, self.nodes[slot].paint) };
        done(added, "a node could not be added")?;
        // It may have been the clip or the mask.
        self.link(into, slot, self.last_cover(into));

        Ok(())
    }

    /// Puts `child` right under `sibling`, that is, to be drawn before it.
    pub(crate) fn insert_before(
        &mut self,
        parent: u32,
        child: u32,
        sibling: u32,
    ) -> Result<(), Refused> {
        let (into, slot, at) = (self.slot(parent)?, self.slot(child)?, self.slot(sibling)?);
        let is_drawn = self.nodes[at].flags & (CLIP | MASK) == 0;
        if self.links[at].parent != into as u32 || !is_drawn {
            return Err("a node to insert before one that is not there");
        }
        if slot == at || self.links[at].next == slot as u32 {
            return Ok(());
        }
        self.may_be_under(into, slot)?;
        self.take_out(slot)?;
        // ThorVG looks for the sibling.
        self.spend(PASS_WORK * self.links[into].count as usize)?;
        // SAFETY: all are alive, `child` has no parent, and `sibling` has this one.
        let added = unsafe {
            tvg::tvg_scene_insert(
                self.nodes[into].paint,
                self.nodes[slot].paint,
                self.nodes[at].paint,
            )
        };
        done(added, "a node could not be inserted")?;
        self.link(into, slot, at as u32);

        Ok(())
    }

    /// Takes a node out of the one it is under, if any, or from what it covers.
    fn take_out(&mut self, slot: usize) -> Result<(), Refused> {
        let Links {
            parent, next, prev, ..
        } = self.links[slot];
        if parent == NONE {
            return Ok(());
        }
        let covers = self.nodes[slot].flags & (CLIP | MASK);
        if covers == 0 {
            // ThorVG goes over all there are.
            self.spend(PASS_WORK * self.links[parent as usize].count as usize)?;
            // SAFETY: both are alive, and the one is under the other.
            let removed = unsafe {
                tvg::tvg_scene_remove(self.nodes[parent as usize].paint, self.nodes[slot].paint)
            };
            done(removed, "a node could not be taken out")?;
        } else {
            self.uncover(parent as usize, covers)?;
            self.nodes[slot].flags &= !(CLIP | MASK);
        }
        if prev == NONE {
            self.links[parent as usize].first_child = next;
        } else {
            self.links[prev as usize].next = next;
        }
        self.links[next as usize].prev = prev;
        self.links[parent as usize].count -= 1;
        let links = &mut self.links[slot];
        (links.parent, links.next, links.prev) = (NONE, NONE, NONE);
        self.is_changed = true;

        Ok(())
    }

    pub(crate) fn detach(&mut self, id: u32) -> Result<(), Refused> {
        let slot = self.slot(id)?;
        if slot == ROOT as usize {
            return Err("the root taken out");
        }
        self.take_out(slot)?;
        if self.nodes[slot].flags & HELD == 0 {
            self.end(slot as u32);
        }

        Ok(())
    }

    #[inline(always)]
    pub(crate) fn set_position(&mut self, id: u32, to: [f32; 2]) -> Result<(), Refused> {
        let to = places(to)?;
        let slot = id & SLOT_MASK;
        let node = match self.nodes.get_mut(slot as usize) {
            Some(node) if node.id == id && !node.paint.is_null() => node,
            _ => return Err(NO_NODE),
        };
        if node.flags & FORMED != 0 {
            let form = &mut self.forms[slot as usize];
            // The matrix was where it is, all of it.
            if let Form::Matrix(_) = form {
                *form = Form::START;
                node.flags &= !FORMED;
                node.position = [f32::NAN; 2];
            }
        }
        if node.position != to {
            node.position = to;
            if node.flags & MOVED == 0 {
                node.flags |= MOVED;
                self.moved.push(slot);
            }
        }

        Ok(())
    }

    #[inline(always)]
    pub(crate) fn set_transform(&mut self, id: u32, to: [f32; 6]) -> Result<(), Refused> {
        let [a, b, c, d, x, y] = places(to)?;
        let slot = id & SLOT_MASK;
        let node = match self.nodes.get_mut(slot as usize) {
            Some(node) if node.id == id && !node.paint.is_null() => node,
            _ => return Err(NO_NODE),
        };
        let (form, to) = (&mut self.forms[slot as usize], Form::Matrix([a, b, c, d]));
        if node.position != [x, y] || *form != to {
            node.position = [x, y];
            *form = to;
            node.flags |= FORMED;
            if node.flags & MOVED == 0 {
                node.flags |= MOVED;
                self.moved.push(slot);
            }
        }

        Ok(())
    }

    /// Sets one of the parts a node's place is made of. A matrix was where it is,
    /// all of it: after one, the others are as in a new node.
    #[inline(always)]
    fn set_part(&mut self, id: u32, set: impl FnOnce(&mut Parts)) -> Result<(), Refused> {
        let slot = id & SLOT_MASK;
        let node = match self.nodes.get_mut(slot as usize) {
            Some(node) if node.id == id && !node.paint.is_null() => node,
            _ => return Err(NO_NODE),
        };
        let form = &mut self.forms[slot as usize];
        let before = *form;
        let mut parts = match before {
            Form::Parts(parts) => parts,
            Form::Matrix(_) => {
                node.position = [0.0; 2];
                Parts::START
            }
        };
        set(&mut parts);
        *form = Form::Parts(parts);
        if *form != before {
            node.flags |= FORMED;
            if node.flags & MOVED == 0 {
                node.flags |= MOVED;
                self.moved.push(slot);
            }
        }

        Ok(())
    }

    #[inline(always)]
    pub(crate) fn set_rotation(&mut self, id: u32, radians: f32) -> Result<(), Refused> {
        let [radians] = finite([radians])?;
        self.set_part(id, |parts| parts.rotation = radians)
    }

    #[inline(always)]
    pub(crate) fn set_scale(&mut self, id: u32, by: [f32; 2]) -> Result<(), Refused> {
        let by = places(by)?;
        self.set_part(id, |parts| parts.scale = by)
    }

    #[inline(always)]
    pub(crate) fn set_pivot(&mut self, id: u32, at: [f32; 2]) -> Result<(), Refused> {
        let at = places(at)?;
        self.set_part(id, |parts| parts.pivot = at)
    }

    /// Has the next flush set on ThorVG where a node is.
    fn move_anew(&mut self, slot: usize) {
        let node = &mut self.nodes[slot];
        if node.flags & MOVED == 0 {
            node.flags |= MOVED;
            self.moved.push(slot as u32);
        }
    }

    /// Sets on ThorVG where the nodes are that moved. Whether anything is to be
    /// drawn anew since this was last called.
    pub(crate) fn flush(&mut self) -> Result<bool, Refused> {
        self.count_dashes()?;
        self.set_texts()?;
        self.set_effects()?;
        self.set_frames();
        self.work = FRAME_WORK;
        if self.is_changed || !self.moved.is_empty() {
            self.cover_anew();
        }
        let mut is_changed = std::mem::take(&mut self.is_changed);
        for slot in self.moved.drain(..) {
            let node = &mut self.nodes[slot as usize];
            // One that ended since, or its slot is another's by now.
            if node.flags & MOVED == 0 || node.paint.is_null() {
                continue;
            }
            node.flags &= !MOVED;
            let matrix = if node.flags & FORMED == 0 {
                matrix([1.0, 0.0, 0.0, 1.0], node.position)
            } else {
                let (linear, to) = self.forms[slot as usize].place(node.position);
                matrix(linear, to)
            };
            // SAFETY: the paint is alive.
            unsafe { set_transform(node.paint, matrix) };
            is_changed = true;
        }

        Ok(is_changed)
    }
}

/// Moves `paint` to where `matrix` says.
///
/// ThorVG copies the matrix right after it was written. Where that is across two
/// lines of the cache it takes six times as long, and whether it is depends on
/// where the stack starts, which is by chance. So it has a line to itself.
///
/// # Safety
/// `paint` is alive.
#[inline(always)]
pub(crate) unsafe fn set_transform(paint: tvg::Tvg_Paint, matrix: tvg::Tvg_Matrix) {
    #[repr(align(64))]
    struct Line(tvg::Tvg_Matrix);

    // SAFETY: the caller's, and the matrix is copied.
    unsafe { tvg::tvg_paint_set_transform(paint, &Line(matrix).0) };
}

impl Drop for Scene {
    fn drop(&mut self) {
        // SAFETY: the references are those of `new` and `create`. What a
        // canvas or a node above still holds is freed with that.
        unsafe {
            tvg::tvg_paint_unref(self.outer, true);
            for node in &self.nodes {
                if !node.paint.is_null() {
                    tvg::tvg_paint_unref(node.paint, true);
                }
            }
            for sprite in self.sprites.iter_mut() {
                sprite.end();
            }
            for file in &self.files {
                file.end();
            }
            if !self.ruler.is_null() {
                tvg::tvg_paint_unref(self.ruler, true);
            }
        }
    }
}
