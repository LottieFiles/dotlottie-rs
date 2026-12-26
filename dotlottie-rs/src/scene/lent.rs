//! Ids of what a script has besides its scene, such as sounds. They are of the same slots
//! as those of nodes, so that the script takes all of them from one place.

use super::{Kind, Refused, Scene, HELD, SLOT_MASK, TOO_MANY};

impl Scene {
    /// Has an id that was reserved name something of that kind, whose number is kept with
    /// it.
    pub(crate) fn lend(&mut self, id: u32, kind: Kind, number: u32) -> Result<(), Refused> {
        let node = self.vacant(id)?;
        (node.kind, node.flags, node.color) = (kind, HELD, number);

        Ok(())
    }

    /// The same of an id the script has yet to be told, which this answers.
    pub(crate) fn lend_next(&mut self, kind: Kind, number: u32) -> Result<u32, Refused> {
        let id = self.reserve().ok_or(TOO_MANY)?;
        self.lend(id, kind, number)?;

        Ok(id)
    }

    /// The number of an id of that kind.
    pub(crate) fn lent(&self, id: u32, kind: Kind) -> Result<u32, Refused> {
        match self.nodes.get((id & SLOT_MASK) as usize) {
            Some(node) if node.id == id && node.kind == kind => Ok(node.color),
            _ => Err(match kind {
                Kind::Sound => "a sound that is no more",
                Kind::Worker => "a worker that was dropped",
                Kind::Playback => "a playback that was dropped",
                Kind::Shader => "a shader that was dropped, or that `shader.load` did not find",
                Kind::Material => "a material that was dropped",
                Kind::Mesh => "a mesh that was dropped",
                Kind::Surface => "a surface that was dropped",
                _ => "what is no more",
            }),
        }
    }

    /// The script lets go of an id of that kind. Answers its number.
    pub(crate) fn take_back(&mut self, id: u32, kind: Kind) -> Result<u32, Refused> {
        let number = self.lent(id, kind)?;
        self.vacate(id & SLOT_MASK);

        Ok(number)
    }
}
