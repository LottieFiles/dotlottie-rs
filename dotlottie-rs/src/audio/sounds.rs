use std::collections::VecDeque;
use std::sync::Arc;

use super::{AudioClip, Cue, Gain, PlatformClip};

const MAX_VOICES: usize = 16;

struct Voice<C> {
    sound: u32,
    volume: f32,
    clip: C,
}

/// Sounds fired once, outside any animation's timeline.
pub struct Sounds<C: AudioClip = PlatformClip> {
    voices: VecDeque<Voice<C>>,
    // Declared after `voices` so clips drop before their device.
    device: C::Device,
    /// Global volume in [0.0, 1.0].
    volume: f32,
}

impl<C: AudioClip> Sounds<C> {
    /// The audio device opens on the first sound.
    pub fn new() -> Self {
        Self {
            voices: VecDeque::new(),
            device: C::Device::default(),
            volume: 1.0,
        }
    }

    fn gain(&self, volume: f32) -> Gain {
        Gain {
            layer: volume,
            global: self.volume,
        }
    }

    /// Plays `data` from its beginning. `sound` names it for [`Self::stop`].
    /// Past the voice limit, the oldest voice is cut off.
    pub fn play(&mut self, sound: u32, data: &Arc<[u8]>, volume: f32, rate: f32) {
        self.reap();
        if self.voices.len() >= MAX_VOICES {
            self.voices.pop_front();
        }
        let cue = Cue {
            offset: 0.0,
            gain: self.gain(volume),
            rate,
        };
        if let Some(clip) = C::start(&mut self.device, data, cue) {
            self.voices.push_back(Voice {
                sound,
                volume,
                clip,
            });
        }
    }

    pub fn stop(&mut self, sound: u32) {
        self.voices.retain(|voice| voice.sound != sound);
    }

    pub fn stop_all(&mut self) {
        self.voices.clear();
    }

    /// Drops the voices that played to their end.
    pub fn reap(&mut self) {
        self.voices.retain(|voice| !voice.clip.is_finished());
    }

    /// Set the global volume multiplier (clamped to [0.0, 1.0], NaN counts as 0).
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = if volume > 0.0 { volume.min(1.0) } else { 0.0 };
        for voice in &self.voices {
            voice.clip.set_gain(self.gain(voice.volume));
        }
    }

    #[cfg(test)]
    pub(crate) fn voice_count(&self) -> usize {
        self.voices.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    #[derive(Default)]
    struct Log {
        gains: RefCell<Vec<(u8, Gain)>>,
        dropped: RefCell<Vec<u8>>,
        finished: Cell<Option<u8>>,
    }

    #[derive(Default)]
    struct FakeDevice(Rc<Log>);

    // Each clip is named by the first byte of its data.
    struct FakeClip(u8, Rc<Log>);

    impl AudioClip for FakeClip {
        type Device = FakeDevice;

        fn start(device: &mut FakeDevice, data: &Arc<[u8]>, cue: Cue) -> Option<Self> {
            device.0.gains.borrow_mut().push((data[0], cue.gain));
            Some(FakeClip(data[0], device.0.clone()))
        }
        fn pause(&self) {}
        fn resume(&self) {}
        fn set_gain(&self, gain: Gain) {
            self.1.gains.borrow_mut().push((self.0, gain));
        }
        fn set_rate(&self, _: f32) {}
        fn is_finished(&self) -> bool {
            self.1.finished.get() == Some(self.0)
        }
    }

    impl Drop for FakeClip {
        fn drop(&mut self) {
            self.1.dropped.borrow_mut().push(self.0);
        }
    }

    fn play(sounds: &mut Sounds<FakeClip>, sound: u32, name: u8, volume: f32) {
        sounds.play(sound, &Arc::from([name]), volume, 1.0);
    }

    #[test]
    fn finished_and_stopped_voices_are_dropped() {
        let mut sounds = Sounds::<FakeClip>::new();
        let log = sounds.device.0.clone();
        for name in 0..4 {
            play(&mut sounds, (name % 2) as u32, name, 1.0);
        }

        log.finished.set(Some(2));
        sounds.reap();
        assert_eq!(*log.dropped.borrow(), [2]);

        sounds.stop(1);
        assert_eq!(*log.dropped.borrow(), [2, 1, 3]);
        assert_eq!(sounds.voice_count(), 1);

        sounds.stop_all();
        assert_eq!(*log.dropped.borrow(), [2, 1, 3, 0]);
    }

    #[test]
    fn the_oldest_voice_makes_room_for_a_new_one() {
        let mut sounds = Sounds::<FakeClip>::new();
        let log = sounds.device.0.clone();
        for name in 0..MAX_VOICES as u8 + 2 {
            play(&mut sounds, 0, name, 1.0);
        }
        assert_eq!(sounds.voice_count(), MAX_VOICES);
        assert_eq!(*log.dropped.borrow(), [0, 1]);
    }

    #[test]
    fn the_global_volume_reaches_playing_and_new_voices() {
        let mut sounds = Sounds::<FakeClip>::new();
        let log = sounds.device.0.clone();
        play(&mut sounds, 0, 7, 0.5);
        sounds.set_volume(0.25);
        play(&mut sounds, 0, 8, 1.0);

        let gain = |layer, global| Gain { layer, global };
        assert_eq!(
            *log.gains.borrow(),
            [
                (7, gain(0.5, 1.0)),
                (7, gain(0.5, 0.25)),
                (8, gain(1.0, 0.25))
            ]
        );
    }
}
