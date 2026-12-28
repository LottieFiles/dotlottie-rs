use std::sync::atomic::AtomicUsize;

use crate::assets::Assets;
use crate::renderer::{tvg, AssetHook};

mod compose;
mod copy;
mod gradient;
mod held;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod held_tests;
mod image;
mod lent;
mod picture;
mod probe;
mod rows;
mod shape;
mod sides;
mod slots;
mod sprite;
mod text;

pub(crate) use gradient::Along;
use gradient::Gradient;
use held::Length;
use picture::{File, Picture};
use probe::{Extent, Place, Spot, NOWHERE};
pub(crate) use rows::Rows;
use shape::Look;
use sides::Side;
use sprite::{Lottie, Sprite};
use text::{Font, Text};

static GRADIENTS: AtomicUsize = AtomicUsize::new(0);
static TEXTS: AtomicUsize = AtomicUsize::new(0);
static PICTURES: AtomicUsize = AtomicUsize::new(0);
static SPRITES: AtomicUsize = AtomicUsize::new(0);

const MAX_NODES: usize = 1 << 17;
const SLOT_BITS: u32 = 20;
const SLOT_MASK: u32 = (1 << SLOT_BITS) - 1;
const MAX_DEPTH: usize = 256;
const FRAME_WORK: usize = 1 << 27;
const START_WORK: usize = 8 * FRAME_WORK;
const PASS_WORK: usize = 2;
const NONE: u32 = 0;
const ROOT: u32 = 1;

const MAX_PLACE: f32 = 1e6;
const MAX_SIZE: f32 = 1e5;

pub(crate) type Refused = &'static str;

const NO_NODE: Refused = "a node that is no more";
pub(crate) const NOT_FINITE: Refused = "a number that is not finite";
const TOO_FAR: Refused = "a place that is not finite, or past a million";
const TOO_LARGE: Refused = "a size that is not finite, or past a hundred thousand";
const NO_SUCH: Refused = "a choice there is not";
const TOO_DEEP: Refused = "a node more than 256 deep";
const TOO_MUCH: Refused = "more work than there is time for in a frame";
pub(crate) const TOO_MANY: Refused = "more nodes and gradients than a script may have";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    Group,
    Shape,
    Text(u16),
    Picture(u16),
    Animation(u16),
    Gradient(u16),
    Sound,
    Playback,
    Worker,
    Shader,
    Material,
    Mesh,
    Surface,
}

struct Node {
    paint: tvg::Tvg_Paint,
    position: [f32; 2],
    id: u32,
    kind: Kind,
    flags: u16,
    opacity: u8,
    blend: u8,
    color: u32,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(size_of::<Node>() == 32);

const HELD: u16 = 1;
const MOVED: u16 = 1 << 1;
const FORMED: u16 = 1 << 2;
const OPEN: u16 = 1 << 3;
const FILLED: u16 = 1 << 4;
const STROKED: u16 = 1 << 5;
const STROKE_FIRST: u16 = 1 << 6;
const EVEN_ODD: u16 = 1 << 7;
const TRIMMED_AS_ONE: u16 = 1 << 8;
const DASHED: u16 = 1 << 9;
const UNMEASURED: u16 = 1 << 10;
const HIDDEN: u16 = 1 << 11;
const CLIP: u16 = 1 << 12;
const MASK: u16 = 1 << 13;
const COVERED: u16 = 1 << 14;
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

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Parts(Parts),
    Matrix([f32; 4]),
}

impl Form {
    const START: Self = Self::Parts(Parts::START);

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

#[derive(Clone, Copy)]
struct Links {
    parent: u32,
    first_child: u32,
    next: u32,
    prev: u32,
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
    outer: tvg::Tvg_Paint,
    nodes: Vec<Node>,
    forms: Vec<Form>,
    links: Vec<Links>,
    looks: Vec<Look>,
    extents: Vec<Extent>,
    lengths: Vec<Length>,
    sides: Vec<Side>,
    gradients: Rows<Gradient>,
    texts: Rows<Text>,
    pictures: Rows<Picture>,
    sprites: Rows<Sprite>,
    fonts: Vec<Font>,
    files: Vec<File>,
    lotties: Vec<Lottie>,
    assets: Assets,
    hook: Option<AssetHook>,
    ruler: tvg::Tvg_Paint,
    edged: Vec<u8>,
    stamp: u32,
    free: Vec<u32>,
    moved: Vec<u32>,
    dashed: Vec<u32>,
    rewritten: Vec<u32>,
    ending: Vec<u32>,
    covered: Vec<u32>,
    copying: Vec<[u32; 2]>,
    places: Vec<Place>,
    spots: Vec<Spot>,
    work: usize,
    held: usize,
    is_changed: bool,
}

fn done(result: tvg::Tvg_Result, why: Refused) -> Result<(), Refused> {
    if result == tvg::Tvg_Result_TVG_RESULT_SUCCESS {
        Ok(())
    } else {
        Err(why)
    }
}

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

fn are_within(numbers: &[f32], most: f32) -> bool {
    let within = numbers.iter().map(|number| is_within(number, most));
    within.fold(true, |are, is| are & is)
}

fn channels(rgba: u32) -> [u8; 4] {
    rgba.to_be_bytes()
}

impl Scene {
    pub(crate) fn new(assets: Assets) -> Result<Self, Refused> {
        let mut scene = Self {
            outer: unsafe { tvg::tvg_scene_new() },
            nodes: vec![Node::empty(NONE), Node::empty(ROOT)],
            forms: vec![Form::START; 2],
            links: vec![Links::NONE; 2],
            looks: vec![Look::START; 2],
            extents: vec![NOWHERE; 2],
            lengths: vec![Length::default(); 2],
            sides: vec![Side::Neither, Side::Stage],
            gradients: Rows::new(&GRADIENTS),
            texts: Rows::new(&TEXTS),
            pictures: Rows::new(&PICTURES),
            sprites: Rows::new(&SPRITES),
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
            rewritten: Vec::new(),
            ending: Vec::new(),
            covered: Vec::new(),
            copying: Vec::new(),
            places: Vec::new(),
            spots: Vec::new(),
            work: START_WORK,
            held: 0,
            is_changed: true,
        };
        if scene.outer.is_null() {
            return Err("no memory for a scene");
        }
        unsafe { tvg::tvg_paint_ref(scene.outer) };
        scene.create(ROOT, Kind::Group)?;
        let added = unsafe { tvg::tvg_scene_add(scene.outer, scene.nodes[ROOT as usize].paint) };
        done(added, "the root could not be added")?;

        Ok(scene)
    }

    pub(crate) fn paint(&self) -> tvg::Tvg_Paint {
        self.outer
    }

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
        unsafe { set_transform(self.outer, matrix) };
    }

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
        self.lengths.push(Length::default());
        self.sides.push(Side::Neither);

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

    fn vacant(&mut self, id: u32) -> Result<&mut Node, Refused> {
        match self.nodes.get_mut((id & SLOT_MASK) as usize) {
            Some(node) if node.id == id && node.flags & HELD == 0 && node.paint.is_null() => {
                Ok(node)
            }
            _ => Err("an id that is taken"),
        }
    }

    fn vacate(&mut self, slot: u32) {
        let node = &mut self.nodes[slot as usize];
        let used = (node.id >> SLOT_BITS).wrapping_add(1);
        *node = Node::empty(used << SLOT_BITS | slot);
        self.free.push(slot);
    }

    pub(crate) fn create(&mut self, id: u32, kind: Kind) -> Result<(), Refused> {
        self.vacant(id)?;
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

    fn settle(&mut self, id: u32, paint: tvg::Tvg_Paint) -> Result<&mut Node, Refused> {
        if paint.is_null() {
            return Err("no memory for a node");
        }
        let node = self.vacant(id)?;
        unsafe { tvg::tvg_paint_ref(paint) };
        node.paint = paint;

        Ok(node)
    }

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
            self.lengths[slot as usize] = Length::default();
            self.sides[slot as usize] = Side::Neither;
            let node = &self.nodes[slot as usize];
            unsafe { tvg::tvg_paint_unref(node.paint, true) };
            self.end_row(node.kind);
            self.vacate(slot);
        }
        self.is_changed = true;
    }

    fn end_row(&mut self, kind: Kind) {
        match kind {
            Kind::Text(index) => {
                self.texts[index] = Text::START;
                self.texts.end(index);
            }
            Kind::Picture(index) => {
                self.pictures[index] = Picture::START;
                self.pictures.end(index);
            }
            Kind::Animation(index) => {
                unsafe { self.sprites[index].end() };
                self.sprites[index].filled = None;
                self.sprites.end(index);
            }
            _ => {}
        }
    }

    pub(crate) fn spend(&mut self, steps: usize) -> Result<(), Refused> {
        self.work = self.work.checked_sub(steps).ok_or(TOO_MUCH)?;
        Ok(())
    }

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

    fn link(&mut self, into: usize, slot: usize, prev: u32) {
        let next = if prev == NONE {
            std::mem::replace(&mut self.links[into].first_child, slot as u32)
        } else {
            std::mem::replace(&mut self.links[prev as usize].next, slot as u32)
        };
        self.links[next as usize].prev = slot as u32;
        let links = &mut self.links[slot];
        (links.parent, links.next, links.prev) = (into as u32, next, prev);
        self.links[into].count += 1;
        self.is_changed = true;
    }

    pub(crate) fn add(&mut self, parent: u32, child: u32) -> Result<(), Refused> {
        let (into, slot) = (self.slot(parent)?, self.slot(child)?);
        if self.nodes[into].kind != Kind::Group {
            return Err("a node added to one that is not a group");
        }
        let under = self.last_cover(into);
        let links = self.links[slot];
        if links.parent == into as u32 && links.prev == under && under != slot as u32 {
            return Ok(());
        }
        self.may_be_under(into, slot)?;
        self.join(into, slot)?;
        self.take_out(slot)?;
        let added = unsafe { tvg::tvg_scene_add(self.nodes[into].paint, self.nodes[slot].paint) };
        done(added, "a node could not be added")?;
        self.link(into, slot, self.last_cover(into));
        self.cover_as_placed(slot);

        Ok(())
    }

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
        self.join(into, slot)?;
        self.take_out(slot)?;
        self.spend(PASS_WORK * self.links[into].count as usize)?;
        let added = unsafe {
            tvg::tvg_scene_insert(
                self.nodes[into].paint,
                self.nodes[slot].paint,
                self.nodes[at].paint,
            )
        };
        done(added, "a node could not be inserted")?;
        self.link(into, slot, at as u32);
        self.cover_as_placed(slot);

        Ok(())
    }

    fn take_out(&mut self, slot: usize) -> Result<(), Refused> {
        let Links {
            parent, next, prev, ..
        } = self.links[slot];
        if parent == NONE {
            return Ok(());
        }
        let covers = self.nodes[slot].flags & (CLIP | MASK);
        if covers == 0 {
            self.spend(PASS_WORK * self.links[parent as usize].count as usize)?;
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

    fn move_anew(&mut self, slot: usize) {
        let node = &mut self.nodes[slot];
        if node.flags & MOVED == 0 {
            node.flags |= MOVED;
            self.moved.push(slot as u32);
        }
    }

    fn cover_as_placed(&mut self, slot: usize) {
        let mut cover = self.last_cover(slot);
        while cover != NONE {
            self.move_anew(cover as usize);
            self.cover_as_placed(cover as usize);
            cover = self.links[cover as usize].prev;
        }
    }

    pub(crate) fn flush(&mut self) -> Result<bool, Refused> {
        let is_changed = self.apply()?;
        self.work = FRAME_WORK;

        Ok(is_changed)
    }

    fn apply(&mut self) -> Result<bool, Refused> {
        self.count_dashes()?;
        self.set_texts()?;
        self.set_frames();
        if self.is_changed || !self.moved.is_empty() {
            self.cover_anew();
        }
        let mut is_changed = std::mem::take(&mut self.is_changed);
        for slot in self.moved.drain(..) {
            let node = &mut self.nodes[slot as usize];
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
            unsafe { set_transform(node.paint, matrix) };
            is_changed = true;
        }

        Ok(is_changed)
    }
}

#[inline(always)]
pub(crate) unsafe fn set_transform(paint: tvg::Tvg_Paint, matrix: tvg::Tvg_Matrix) {
    #[repr(align(64))]
    struct Line(tvg::Tvg_Matrix);

    unsafe { tvg::tvg_paint_set_transform(paint, &Line(matrix).0) };
}

impl Drop for Scene {
    fn drop(&mut self) {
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
            for file in &mut self.files {
                file.end();
            }
            if !self.ruler.is_null() {
                tvg::tvg_paint_unref(self.ruler, true);
            }
        }
    }
}
