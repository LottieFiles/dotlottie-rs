use super::{tvg, Refused, Scene, NONE, ROOT};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Side {
    Neither,
    Stage,
    Surface,
}

impl Scene {
    #[inline(always)]
    pub(super) fn join(&mut self, into: usize, slot: usize) -> Result<(), Refused> {
        match [into, slot].map(|slot| self.sides[slot]) {
            [a, b] if a == b => Ok(()),
            [Side::Neither, side] => self.spread(into, side),
            [side, Side::Neither] => self.spread(slot, side),
            _ => Err("a node of the stage put together with one that a surface draws"),
        }
    }

    #[inline(never)]
    fn spread(&mut self, slot: usize, side: Side) -> Result<(), Refused> {
        let mut top = slot;
        while self.links[top].parent != NONE {
            top = self.links[top].parent as usize;
        }
        let mut at = top;
        loop {
            self.spend(1)?;
            self.sides[at] = side;
            let first = self.links[at].first_child;
            if first != NONE {
                at = first as usize;
                continue;
            }
            while at != top && self.links[at].next == NONE {
                at = self.links[at].parent as usize;
            }
            if at == top {
                return Ok(());
            }
            at = self.links[at].next as usize;
        }
    }

    pub(crate) fn for_surface(&mut self, id: u32) -> Result<tvg::Tvg_Paint, Refused> {
        let slot = self.slot(id)?;
        if slot == ROOT as usize || self.links[slot].parent != NONE {
            return Err("a node drawn on a surface that is in another");
        }
        match self.sides[slot] {
            Side::Neither => self.spread(slot, Side::Surface)?,
            Side::Stage => return Err("a node of the stage drawn on a surface"),
            Side::Surface => {}
        }
        self.is_changed = self.apply()?;

        Ok(self.nodes[slot].paint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{assets::Assets, script::scene::Kind, Player};

    #[test]
    fn a_node_is_for_the_stage_or_for_surfaces() {
        let _player = Player::new();
        let mut scene = Scene::new(Assets::default()).unwrap();
        let mut made = |kind| {
            let id = scene.reserve().unwrap();
            scene.create(id, kind).unwrap();
            id
        };
        let [group, inner] = [Kind::Group; 2].map(&mut made);
        let [shape, clip, late, copy] = [Kind::Shape; 4].map(&mut made);
        scene.add(group, inner).unwrap();
        scene.add(inner, shape).unwrap();
        scene.set_clip(inner, Some(clip)).unwrap();
        assert!(scene.for_surface(inner).is_err());
        assert!(scene.for_surface(ROOT).is_err());
        scene.for_surface(group).unwrap();
        scene.add(inner, late).unwrap();

        for id in [group, inner, shape, clip, late] {
            assert!(scene.add(ROOT, id).is_err());
        }
        scene.release(copy).unwrap();
        let copy = scene.reserve().unwrap();
        scene.duplicate(group, copy).unwrap();
        scene.add(ROOT, copy).unwrap();
        scene.detach(copy).unwrap();
        assert!(scene.for_surface(copy).is_err());
        assert!(scene.add(copy, shape).is_err());
        scene.for_surface(group).unwrap();
    }
}
