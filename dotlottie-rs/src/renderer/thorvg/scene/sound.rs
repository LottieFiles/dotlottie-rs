use std::sync::Arc;

use super::{Error, Result};
use crate::audio::Sounds;

const MAX_SOUNDS: usize = 64;

/// Handle to a loaded sound. A handle of a destroyed sound is rejected, never reused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SoundId(u32);

impl SoundId {
    fn new(index: u16, generation: u16) -> Self {
        Self((generation as u32) << 16 | index as u32)
    }

    fn index(self) -> usize {
        self.0 as u16 as usize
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

struct Slot {
    generation: u16,
    data: Option<Arc<[u8]>>,
}

/// Loaded sounds and the voices playing them.
pub(super) struct SoundBank {
    slots: Vec<Slot>,
    voices: Sounds,
}

impl SoundBank {
    pub(super) fn new() -> Self {
        Self {
            slots: Vec::new(),
            voices: Sounds::new(),
        }
    }

    fn data(&self, id: SoundId) -> Result<&Arc<[u8]>> {
        self.slots
            .get(id.index())
            .filter(|slot| slot.generation == id.generation())
            .and_then(|slot| slot.data.as_ref())
            .ok_or(Error::InvalidSound)
    }

    pub(super) fn load(&mut self, data: Arc<[u8]>) -> Result<SoundId> {
        if data.is_empty() {
            return Err(Error::InvalidData);
        }
        let index = match self.slots.iter().position(|slot| slot.data.is_none()) {
            Some(index) => index,
            None if self.slots.len() < MAX_SOUNDS => {
                self.slots.push(Slot {
                    generation: 0,
                    data: None,
                });
                self.slots.len() - 1
            }
            None => return Err(Error::LimitReached),
        };
        let slot = &mut self.slots[index];
        slot.data = Some(data);
        Ok(SoundId::new(index as u16, slot.generation))
    }

    pub(super) fn destroy(&mut self, id: SoundId) -> Result<()> {
        self.data(id)?;
        self.voices.stop(id.0);
        let slot = &mut self.slots[id.index()];
        slot.data = None;
        slot.generation = slot.generation.wrapping_add(1);
        Ok(())
    }

    pub(super) fn clear(&mut self) {
        self.voices.stop_all();
        for slot in &mut self.slots {
            if slot.data.take().is_some() {
                slot.generation = slot.generation.wrapping_add(1);
            }
        }
    }

    pub(super) fn play(&mut self, id: SoundId, volume: f32, rate: f32) -> Result<()> {
        let data = self.data(id)?.clone();
        self.voices.play(id.0, &data, volume, rate);
        Ok(())
    }

    pub(super) fn stop(&mut self, id: SoundId) -> Result<()> {
        self.data(id)?;
        self.voices.stop(id.0);
        Ok(())
    }

    pub(super) fn reap(&mut self) {
        self.voices.reap();
    }

    pub(super) fn set_volume(&mut self, volume: f32) {
        self.voices.set_volume(volume);
    }
}
