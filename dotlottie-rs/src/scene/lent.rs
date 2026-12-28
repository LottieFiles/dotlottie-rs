use super::{Kind, Refused, Scene, HELD, SLOT_MASK, TOO_MANY};

impl Scene {
    pub(crate) fn lend(&mut self, id: u32, kind: Kind, number: u32) -> Result<(), Refused> {
        let node = self.vacant(id)?;
        (node.kind, node.flags, node.color) = (kind, HELD, number);

        Ok(())
    }

    pub(crate) fn lend_next(&mut self, kind: Kind, number: u32) -> Result<u32, Refused> {
        let id = self.reserve().ok_or(TOO_MANY)?;
        self.lend(id, kind, number)?;

        Ok(id)
    }

    pub(crate) fn lent(&self, id: u32, kind: Kind) -> Result<u32, Refused> {
        match self.nodes.get((id & SLOT_MASK) as usize) {
            Some(node) if node.id == id && node.kind == kind => Ok(node.color),
            _ => Err(match kind {
                Kind::Sound => "a sound that is no more",
                Kind::Playback => "a playback that was dropped",
                Kind::Worker => "a worker that was dropped",
                Kind::Shader => "a shader that was dropped, or that `shader.load` did not find",
                Kind::Material => "a material that was dropped",
                Kind::Mesh => "a mesh that was dropped",
                Kind::Surface => "a surface that was dropped",
                _ => "what is no more",
            }),
        }
    }

    pub(crate) fn take_back(&mut self, id: u32, kind: Kind) -> Result<u32, Refused> {
        let number = self.lent(id, kind)?;
        self.vacate(id & SLOT_MASK);

        Ok(number)
    }
}
