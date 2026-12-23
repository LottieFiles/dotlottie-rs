//! How a node goes with what is under it: how much of it shows, and where.

use super::{done, finite, tvg};
use super::{Kind, Refused, Scene};
use super::{CLIP, COVERED, HELD, HIDDEN, MASK, NONE, NO_SUCH, SLOT_MASK};

/// The last of `blend` in the `.wit`, which are as ThorVG has them.
const LAST_BLEND: u32 = 16;
/// The same of `mask`. ThorVG has one before them, for none.
const LAST_MASK: u32 = 9;
const _: () = {
    assert!(tvg::Tvg_Blend_Method_TVG_BLEND_METHOD_MULTIPLY == 1);
    assert!(tvg::Tvg_Blend_Method_TVG_BLEND_METHOD_ADD == 16);
    assert!(tvg::Tvg_Mask_Method_TVG_MASK_METHOD_ALPHA == 1);
    assert!(tvg::Tvg_Mask_Method_TVG_MASK_METHOD_DARKEN == 10);
};

impl Scene {
    /// What of a node has its opacity and how it blends: the node, or the picture alone
    /// in it. A scene that has either is drawn apart first. Null for no picture.
    #[inline(always)]
    pub(super) fn seen(&self, slot: usize) -> tvg::Tvg_Paint {
        let node = &self.nodes[slot];
        match node.kind {
            Kind::Picture(index) => self.pictures[index].paint,
            Kind::Animation(index) => self.sprites[index].paint,
            _ => node.paint,
        }
    }

    /// From 0 to 1, and what is past them is as they are.
    #[inline(always)]
    pub(crate) fn set_opacity(&mut self, id: u32, opacity: f32) -> Result<(), Refused> {
        let [opacity] = finite([opacity])?;
        // One that is negative comes to 0.
        let to = (opacity.min(1.0) * 255.0 + 0.5) as u8;
        let node = self.node(id)?;
        if node.opacity != to {
            node.opacity = to;
            // SAFETY: it is alive, or null, which is refused.
            unsafe { tvg::tvg_paint_set_opacity(self.seen((id & SLOT_MASK) as usize), to) };
            self.is_changed = true;
        }

        Ok(())
    }

    #[inline(always)]
    pub(crate) fn set_visible(&mut self, id: u32, is_visible: bool) -> Result<(), Refused> {
        let node = self.node(id)?;
        if (node.flags & HIDDEN == 0) != is_visible {
            node.flags ^= HIDDEN;
            // SAFETY: it is alive.
            unsafe { tvg::tvg_paint_set_visible(node.paint, is_visible) };
            self.is_changed = true;
        }

        Ok(())
    }

    #[inline(always)]
    pub(crate) fn set_blend(&mut self, id: u32, blend: u32) -> Result<(), Refused> {
        if blend > LAST_BLEND {
            return Err(NO_SUCH);
        }
        let node = self.node(id)?;
        if u32::from(node.blend) != blend {
            node.blend = blend as u8;
            let seen = self.seen((id & SLOT_MASK) as usize);
            // SAFETY: it is alive, or null, which is refused.
            unsafe { tvg::tvg_paint_set_blend_method(seen, blend as _) };
            self.is_changed = true;
        }

        Ok(())
    }

    pub(crate) fn set_clip(&mut self, id: u32, clip: Option<u32>) -> Result<(), Refused> {
        self.cover(id, clip, CLIP, tvg::Tvg_Mask_Method_TVG_MASK_METHOD_NONE)
    }

    pub(crate) fn set_mask(
        &mut self,
        id: u32,
        source: Option<u32>,
        mask: u32,
    ) -> Result<(), Refused> {
        if mask > LAST_MASK {
            return Err(NO_SUCH);
        }
        self.cover(id, source, MASK, (mask + 1) as tvg::Tvg_Mask_Method)
    }

    /// What a node has for a clip or a mask.
    pub(super) fn cover_of(&self, slot: usize, covers: u16) -> u32 {
        let mut child = self.last_cover(slot);
        while child != NONE && self.nodes[child as usize].flags & covers == 0 {
            child = self.links[child as usize].prev;
        }
        child
    }

    /// Gives a node another clip or mask, as `covers` says, or takes it.
    fn cover(
        &mut self,
        id: u32,
        source: Option<u32>,
        covers: u16,
        method: tvg::Tvg_Mask_Method,
    ) -> Result<(), Refused> {
        let slot = self.slot(id)?;
        let before = self.cover_of(slot, covers);
        let source = source.map(|id| self.slot(id)).transpose()?;
        if source == Some(before as usize) {
            if covers == MASK && self.method_of(slot) != method {
                self.uncover(slot, covers)?;
                self.set_cover(slot, before as usize, covers, method)?;
                self.is_changed = true;
            }
            return Ok(());
        }
        if let Some(source) = source {
            // ThorVG takes any for a shape.
            if covers == CLIP && self.nodes[source].kind != Kind::Shape {
                return Err("a clip that is not a shape");
            }
            self.may_be_under(slot, source)?;
            // Before the one there was ends, which it may be under.
            self.take_out(source)?;
        }
        if before != NONE {
            self.take_out(before as usize)?;
            if self.nodes[before as usize].flags & HELD == 0 {
                self.end(before);
            }
        }
        if let Some(source) = source {
            self.set_cover(slot, source, covers, method)?;
            self.nodes[source].flags |= covers;
            self.link(slot, source, NONE);
            self.note_covered(slot);
        }

        Ok(())
    }

    /// How ThorVG has a node masked, by what masks it.
    pub(super) fn method_of(&self, slot: usize) -> tvg::Tvg_Mask_Method {
        let mut method = tvg::Tvg_Mask_Method_TVG_MASK_METHOD_NONE;
        let mut source: tvg::Tvg_Paint = std::ptr::null_mut();
        // SAFETY: it is alive. For the source, ThorVG wants to be told where to
        // write which that is, though the type is that of a source.
        unsafe {
            let to = (&raw mut source).cast();
            tvg::tvg_paint_get_mask_method(self.nodes[slot].paint, to, &mut method);
        }
        method
    }

    /// Has ThorVG clip or mask a node, which has none yet. The source has no
    /// parent.
    pub(super) fn set_cover(
        &mut self,
        slot: usize,
        source: usize,
        covers: u16,
        method: tvg::Tvg_Mask_Method,
    ) -> Result<(), Refused> {
        let (paint, cover) = (self.nodes[slot].paint, self.nodes[source].paint);
        // SAFETY: both are alive, and a clip is a shape.
        let set = unsafe {
            if covers == CLIP {
                tvg::tvg_paint_set_clip(paint, cover)
            } else {
                tvg::tvg_paint_set_mask_method(paint, cover, method)
            }
        };
        done(set, "a clip or a mask not set")?;
        // Of itself that has ThorVG do nothing with a shape that stays as it was.
        self.move_anew(slot);
        // A shape that nothing was ever set of it leaves out, and then clips by it all
        // the same, which is a crash.
        self.move_anew(source);

        Ok(())
    }

    /// Has ThorVG no longer clip or mask a node.
    pub(super) fn uncover(&mut self, slot: usize, covers: u16) -> Result<(), Refused> {
        let paint = self.nodes[slot].paint;
        let none = tvg::Tvg_Mask_Method_TVG_MASK_METHOD_NONE;
        // SAFETY: it is alive, and either is taken with null, a mask with no
        // method.
        let set = unsafe {
            if covers & CLIP != 0 {
                tvg::tvg_paint_set_clip(paint, std::ptr::null_mut())
            } else {
                tvg::tvg_paint_set_mask_method(paint, std::ptr::null_mut(), none)
            }
        };
        done(set, "a clip or a mask not taken")?;
        self.move_anew(slot);

        Ok(())
    }

    /// Keeps in mind that a node has a clip or a mask.
    pub(super) fn note_covered(&mut self, slot: usize) {
        let node = &mut self.nodes[slot];
        if node.flags & COVERED == 0 {
            node.flags |= COVERED;
            self.covered.push(node.id);
        }
    }

    /// Has ThorVG look anew at every node with a clip or a mask. It does not for
    /// one of those that changed alone.
    pub(super) fn cover_anew(&mut self) {
        let mut covered = std::mem::take(&mut self.covered);
        covered.retain(|&id| {
            // One that ended since has no such id.
            let Ok(slot) = self.slot(id) else {
                return false;
            };
            if self.last_cover(slot) == NONE {
                self.nodes[slot].flags &= !COVERED;
                return false;
            }
            self.move_anew(slot);
            true
        });
        self.covered = covered;
    }
}
