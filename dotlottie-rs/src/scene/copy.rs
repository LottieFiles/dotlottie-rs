//! Copies of nodes.

use std::ptr;

use super::{done, tvg};
use super::{Kind, Refused, Scene};
use super::{BOXED, CLIP, DASHED, EVEN_ODD, FILLED, FORMED, HELD, HIDDEN, MASK, NONE, OPEN};
use super::{SLOT_MASK, STROKED, STROKE_FIRST, TOO_MANY, TRIMMED_AS_ONE, UNMEASURED};

/// What is as in the node that is copied. The rest is of where a node is, or of
/// what is yet to be done with it.
const KEPT: u16 = FORMED
    | OPEN
    | FILLED
    | STROKED
    | STROKE_FIRST
    | EVEN_ODD
    | TRIMMED_AS_ONE
    | DASHED
    | HIDDEN
    | BOXED;
/// What a copy of one node takes, as steps: ThorVG has it in several allocations.
const COPY_WORK: usize = 256;

impl Scene {
    /// Copies a node with all that is under it, as they are now. `copy` is an id
    /// that was reserved.
    pub(crate) fn duplicate(&mut self, id: u32, copy: u32) -> Result<(), Refused> {
        let from = self.slot(id)? as u32;
        // Those under it are not the script's, but by this one.
        let to = self.copy_one(from, copy)?;
        self.nodes[to as usize].flags |= HELD;
        self.copying.push([from, to]);
        while let Some([from, to]) = self.copying.pop() {
            // From the one drawn last, each goes under those before it.
            let (mut child, mut prev) = (self.links[from as usize].first_child, NONE);
            while child != NONE {
                let id = self.reserve().ok_or(TOO_MANY)?;
                let copy = self.copy_one(child, id)?;
                let covers = self.nodes[child as usize].flags & (CLIP | MASK);
                if covers == 0 {
                    self.put_lowest(to, copy, prev)?;
                } else {
                    let method = self.method_of(from as usize);
                    self.set_cover(to as usize, copy as usize, covers, method)?;
                    self.nodes[copy as usize].flags |= covers;
                    self.note_covered(to as usize);
                }
                self.link(to as usize, copy as usize, prev);
                self.copying.push([child, copy]);
                (child, prev) = (self.links[child as usize].next, copy);
            }
        }

        Ok(())
    }

    /// Has ThorVG draw `copy` first of what is under `to`. `above` is the one that
    /// was, if any is drawn there.
    fn put_lowest(&mut self, to: u32, copy: u32, above: u32) -> Result<(), Refused> {
        let (into, paint) = (
            self.nodes[to as usize].paint,
            self.nodes[copy as usize].paint,
        );
        let above = &self.nodes[above as usize];
        // SAFETY: all are alive, and `copy` has no parent. ThorVG finds the one
        // above first of all.
        let added = unsafe {
            if above.paint.is_null() || above.flags & (CLIP | MASK) != 0 {
                tvg::tvg_scene_add(into, paint)
            } else {
                tvg::tvg_scene_insert(into, paint, above.paint)
            }
        };
        done(added, "a copy could not be added")
    }

    /// Copies a node alone to where `id` says, and answers that slot.
    fn copy_one(&mut self, from: u32, id: u32) -> Result<u32, Refused> {
        self.spend(COPY_WORK)?;
        let paint = match self.nodes[from as usize].kind {
            Kind::Shape => self.copy_shape(from as usize)?,
            // SAFETY: they take nothing.
            Kind::Text(_) => unsafe { tvg::tvg_text_new() },
            Kind::Group | Kind::Filtered(_) | Kind::Picture(_) | Kind::Animation(_) => unsafe {
                tvg::tvg_scene_new()
            },
            Kind::Gradient(_)
            | Kind::Sound
            | Kind::Playback
            | Kind::Worker
            | Kind::Shader
            | Kind::Material
            | Kind::Mesh
            | Kind::Surface => return Err("a copy of what is no node"),
        };
        self.settle(id, paint)?;
        let to = id & SLOT_MASK;
        self.forms[to as usize] = self.forms[from as usize];
        self.looks[to as usize] = self.looks[from as usize];
        self.extents[to as usize] = self.extents[from as usize];
        let of = &self.nodes[from as usize];
        let (kind, position, color) = (of.kind, of.position, of.color);
        let (opacity, blend, flags) = (of.opacity, of.blend, of.flags);
        let node = &mut self.nodes[to as usize];
        (node.position, node.color) = (position, color);
        (node.opacity, node.blend, node.flags) = (opacity, blend, flags & KEPT);
        let slot = to as usize;
        let kind = match kind {
            Kind::Filtered(index) => Kind::Filtered(self.copy_effects(slot, index)?),
            Kind::Text(index) => Kind::Text(self.copy_text(slot, index)?),
            Kind::Picture(index) => Kind::Picture(self.copy_picture(slot, index)?),
            Kind::Animation(index) => Kind::Animation(self.copy_sprite(slot, index)?),
            Kind::Group
            | Kind::Shape
            | Kind::Gradient(_)
            | Kind::Sound
            | Kind::Playback
            | Kind::Worker
            | Kind::Shader
            | Kind::Material
            | Kind::Mesh
            | Kind::Surface => kind,
        };
        self.nodes[slot].kind = kind;
        // The copy ThorVG made of a shape has them.
        if kind != Kind::Shape {
            // SAFETY: both are alive, or null, which is refused.
            unsafe {
                tvg::tvg_paint_set_visible(paint, flags & HIDDEN == 0);
                let seen = self.seen(slot);
                tvg::tvg_paint_set_opacity(seen, opacity);
                tvg::tvg_paint_set_blend_method(seen, blend as _);
            }
        }
        if flags & UNMEASURED != 0 {
            self.measure_later(to as usize);
        }
        // Where it is may not be set on ThorVG yet, for the other neither.
        self.move_anew(to as usize);

        Ok(to)
    }

    /// ThorVG's own copy of a shape, but for its clip and its mask: of those it
    /// would copy all that is under them.
    fn copy_shape(&mut self, slot: usize) -> Result<tvg::Tvg_Paint, Refused> {
        let paint = self.nodes[slot].paint;
        let (mut points, mut verbs) = (0, 0);
        // SAFETY: it is a shape, and alive, and what is not asked for may be null.
        unsafe {
            let (no_verbs, no_points) = (ptr::null_mut(), ptr::null_mut());
            tvg::tvg_shape_get_path(paint, no_verbs, &mut verbs, no_points, &mut points);
        }
        self.spend(points as usize + verbs as usize)?;

        let covers = [CLIP, MASK].map(|covers| (covers, self.cover_of(slot, covers)));
        let mut method = tvg::Tvg_Mask_Method_TVG_MASK_METHOD_NONE;
        for (covers, source) in covers {
            if source != NONE {
                if covers == MASK {
                    method = self.method_of(slot);
                }
                self.uncover(slot, covers)?;
            }
        }
        // SAFETY: it is alive.
        let copy = unsafe { tvg::tvg_paint_duplicate(paint) };
        for (covers, source) in covers {
            if source != NONE {
                self.set_cover(slot, source as usize, covers, method)?;
            }
        }

        Ok(copy)
    }
}
