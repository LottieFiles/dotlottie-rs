//! Plays nothing, in a player that was built without the `audio` feature.

use super::{file::Info, Record};

#[derive(Default)]
pub(crate) struct Output {
    freed: usize,
    /// What was told since a test last looked.
    #[cfg(test)]
    pub(super) told: Vec<Vec<Record>>,
    #[cfg(test)]
    pub(super) sounds: Vec<u32>,
    #[cfg(test)]
    pub(super) is_full: bool,
    #[cfg(test)]
    pub(super) is_behind: bool,
}

impl Output {
    pub(crate) fn new(_volume: f32) -> Self {
        Self::default()
    }

    pub(crate) fn add_file(&mut self, _sound: u32, _data: Vec<u8>, _info: Info) {
        #[cfg(test)]
        self.sounds.push(_sound);
    }

    pub(crate) fn add_samples(&mut self, _sound: u32, _: &[f32], _rate: u32, _is_stereo: bool) {
        #[cfg(test)]
        self.sounds.push(_sound);
    }

    pub(crate) fn remove(&mut self, _sound: u32, samples: usize) {
        self.freed += samples;
        #[cfg(test)]
        self.sounds.retain(|of| *of != _sound);
    }

    /// How many samples of the script's it no longer has, of those it was told to remove.
    pub(crate) fn freed(&mut self) -> usize {
        std::mem::take(&mut self.freed)
    }

    #[cfg(feature = "audio")]
    pub(crate) fn set_volume(&mut self, _volume: f32) {}

    /// Called once a frame while anything plays, also when none of it is new. Whether it is
    /// to be told all of what plays, as it could not play what it was told of before.
    pub(crate) fn play(&mut self, _records: &[Record]) -> bool {
        #[cfg(test)]
        {
            self.told.push(_records.to_vec());
            std::mem::take(&mut self.is_behind)
        }
        #[cfg(not(test))]
        false
    }

    /// Whether it can be told of all the playbacks there are.
    pub(crate) fn has_room(&self) -> bool {
        #[cfg(test)]
        return !self.is_full;
        #[cfg(not(test))]
        true
    }
}
