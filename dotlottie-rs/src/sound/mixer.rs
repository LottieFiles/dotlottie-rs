//! Adds up what plays, on the thread of the audio device. It allocates nothing, frees
//! nothing and waits for nothing there: it would be heard.

use std::sync::{
    atomic::{AtomicU32, AtomicUsize, Ordering},
    mpsc::Receiver,
    Arc,
};

use super::{Glide, Record, FASTER, LOOPING, LOUDER, MAX_PLAYING, MAX_SOUNDS, MAX_STEP};
use super::{PAUSED, STARTED, STOPPING};

/// How many frames, of a left and a right sample each, are made at once.
pub(super) const BLOCK: usize = 128;
/// How many playbacks that ended fade out at once, beside those that play.
const MAX_ENDING: usize = 16;
const MAX_LINES: usize = MAX_PLAYING + MAX_ENDING;
/// Seconds it takes to get silent, or back, where nothing longer was asked for. Without it
/// there is a click.
const SOFTLY: f32 = 0.005;

/// What the script's thread and the device's have in common.
pub(super) struct Shared {
    /// Another in each frame of the script.
    pub(super) beat: AtomicU32,
    /// The bits of the app's volume.
    pub(super) volume: AtomicU32,
    /// How many records were taken.
    pub(super) taken: AtomicU32,
    /// How many samples of the script's were freed, since it last looked.
    pub(super) freed: AtomicUsize,
    /// One of those below.
    pub(super) device: AtomicU32,
}

/// What there is of a device. The script's thread writes the last, and the one that opens it
/// the others.
pub(super) const OPENING: u32 = 0;
pub(super) const OPEN: u32 = 1;
pub(super) const NONE: u32 = 2;
pub(super) const LEFT: u32 = 3;

/// A sound that is decoded.
pub(super) struct Whole {
    pub(super) rate: u32,
    pub(super) samples: Samples,
}

pub(super) enum Samples {
    Mono(Vec<[f32; 1]>),
    Stereo(Vec<[f32; 2]>),
}

impl Samples {
    /// How many there are, of both channels together.
    pub(super) fn count(&self) -> usize {
        match self {
            Self::Mono(all) => all.len(),
            Self::Stereo(all) => 2 * all.len(),
        }
    }
}

/// A long sound as it is decoded, a second ahead of what is heard, round after round. One
/// thread writes and one reads.
pub(super) struct Pipe {
    pub(super) rate: u32,
    /// How many there are in a round.
    pub(super) round: u32,
    /// The bits of a left and a right sample each.
    frames: Box<[[AtomicU32; 2]]>,
    /// How many were written and read since the start, whose places are what is left of them
    /// by the length.
    written: AtomicU32,
    read: AtomicU32,
}

impl Pipe {
    pub(super) fn new(rate: u32, round: u32) -> Self {
        let empty = || [AtomicU32::new(0), AtomicU32::new(0)];
        // So that the counts may start over.
        let len = rate.next_power_of_two() as usize;

        Self {
            rate,
            round,
            frames: std::iter::repeat_with(empty).take(len).collect(),
            written: AtomicU32::new(0),
            read: AtomicU32::new(0),
        }
    }

    fn at(&self, nth: u32) -> &[AtomicU32; 2] {
        &self.frames[nth as usize & (self.frames.len() - 1)]
    }

    /// How many can be written.
    pub(super) fn room(&self) -> usize {
        let written = self.written.load(Ordering::Relaxed);
        let read = self.read.load(Ordering::Acquire);
        self.frames.len() - written.wrapping_sub(read) as usize
    }

    /// Writes one, for which there is room.
    pub(super) fn write(&self, frame: [f32; 2]) {
        let written = self.written.load(Ordering::Relaxed);
        for (to, sample) in self.at(written).iter().zip(frame) {
            to.store(sample.to_bits(), Ordering::Relaxed);
        }
        self.written
            .store(written.wrapping_add(1), Ordering::Release);
    }

    fn frame(&self, nth: u32) -> [f32; 2] {
        let bits = self.at(nth).each_ref();
        bits.map(|of| f32::from_bits(of.load(Ordering::Relaxed)))
    }
}

/// What the thread that decodes has for the mixer. Of each, that thread keeps one more, so
/// that the last to go does so there.
pub(super) enum News {
    /// A sound, and its number.
    Sound(u32, Arc<Whole>),
    Gone(u32),
    /// What a playback of a long sound plays, and its tag.
    Pipe(u32, Arc<Pipe>),
}

/// A [`Glide`] in frames of the device.
#[derive(Clone, Copy)]
struct Ramp {
    now: f32,
    to: f32,
    step: f32,
    left: u32,
}

impl Ramp {
    const fn at(now: f32) -> Self {
        Self {
            now,
            to: now,
            step: 0.0,
            left: 0,
        }
    }

    fn of(glide: &Glide, rate: f32) -> Self {
        let mut ramp = Self::at(glide.now);
        ramp.go(glide.to, glide.left, rate);
        ramp
    }

    fn go(&mut self, to: f32, seconds: f32, rate: f32) {
        let frames = (seconds * rate) as u32;
        if frames == 0 {
            *self = Self::at(to);
        } else {
            (self.to, self.left) = (to, frames);
            self.step = (to - self.now) / frames as f32;
        }
    }

    #[inline(always)]
    fn next(&mut self) -> f32 {
        let now = self.now;
        if self.left > 0 {
            self.left -= 1;
            self.now = if self.left == 0 {
                self.to
            } else {
                now + self.step
            };
        }
        now
    }

    /// Goes on by as many, and answers what they come to.
    fn skip(&mut self, frames: u32) -> f32 {
        let within = frames.min(self.left);
        let before = self.now;
        self.left -= within;
        self.now = if self.left == 0 {
            self.to
        } else {
            before + self.step * within as f32
        };
        (before + self.now) / 2.0 * within as f32 + self.to * (frames - within) as f32
    }
}

/// A playback.
#[derive(Clone, Copy)]
struct Line {
    tag: u32,
    sound: u32,
    bits: u32,
    /// Frames of the device until it starts.
    delay: u32,
    /// Where in the sound it is: seconds, until it is known how many frames that is, and
    /// then those.
    at: f64,
    is_placed: bool,
    /// Where it started, in seconds, and of one in a pipe how many frames of the round it is
    /// at were passed.
    from: f32,
    done: u32,
    volume: Ramp,
    speed: Ramp,
    /// What it is silent by as it is paused, or ends.
    gate: Ramp,
}

impl Line {
    const NONE: Self = Self {
        tag: 0,
        sound: 0,
        bits: 0,
        delay: 0,
        at: 0.0,
        is_placed: false,
        from: 0.0,
        done: 0,
        volume: Ramp::at(1.0),
        speed: Ramp::at(1.0),
        gate: Ramp::at(1.0),
    };

    fn is_silent(&self) -> bool {
        self.gate.now == 0.0 && self.gate.left == 0
    }

    /// Adds what plays of `data` to `out`. Whether it is over.
    fn add<const C: usize>(&mut self, data: &[[f32; C]], step: f64, out: &mut [[f32; 2]]) -> bool {
        let len = data.len() as f64;
        let is_looping = self.bits & LOOPING != 0;
        for frame in out {
            let mut at = self.at as usize;
            if at >= data.len() {
                if !is_looping || data.is_empty() {
                    return true;
                }
                self.at %= len;
                at = self.at as usize;
            }
            let past = (self.at - at as f64) as f32;
            let one = data[at];
            let other = match data.get(at + 1) {
                Some(other) => *other,
                None if is_looping => data[0],
                None => [0.0; C],
            };
            let gain = self.volume.next() * self.gate.next();
            for (nth, sample) in frame.iter_mut().enumerate() {
                let of = nth.min(C - 1);
                *sample += (one[of] + (other[of] - one[of]) * past) * gain;
            }
            self.at += f64::from(self.speed.next()) * step;
        }

        false
    }

    /// The same of what is in a pipe.
    fn add_piped(&mut self, pipe: &Pipe, step: f64, out: &mut [[f32; 2]]) -> bool {
        let written = pipe.written.load(Ordering::Acquire);
        let mut read = pipe.read.load(Ordering::Relaxed);
        let mut is_over = false;
        for frame in out {
            // How many were passed since the last of them that was read.
            let whole = self.at as u32;
            let left = written.wrapping_sub(read);
            if whole + 2 > left {
                // The next is yet to be decoded. Those before it are not needed.
                let passed = whole.min(left);
                read = read.wrapping_add(passed);
                self.at -= f64::from(passed);
                break;
            }
            self.at -= f64::from(whole);
            read = read.wrapping_add(whole);
            self.done += whole;
            if self.done >= pipe.round {
                if self.bits & LOOPING == 0 {
                    is_over = true;
                    break;
                }
                self.done %= pipe.round;
            }
            let (one, other) = (pipe.frame(read), pipe.frame(read.wrapping_add(1)));
            let gain = self.volume.next() * self.gate.next();
            let past = self.at as f32;
            for (nth, sample) in frame.iter_mut().enumerate() {
                *sample += (one[nth] + (other[nth] - one[nth]) * past) * gain;
            }
            self.at += f64::from(self.speed.next()) * step;
        }
        pipe.read.store(read, Ordering::Release);

        is_over
    }
}

pub(super) struct Mixer {
    /// Those that play, by slot, and those that fade out.
    lines: [Line; MAX_LINES],
    /// Which of them are.
    playing: u64,
    /// What they play, once there is any. It stays until they are over, whatever becomes of
    /// the sound.
    wholes: [Option<Arc<Whole>>; MAX_LINES],
    /// And of a long sound, with the tag of what plays it.
    pipes: [Option<(u32, Arc<Pipe>)>; MAX_PLAYING],
    sounds: Vec<Option<(u32, Arc<Whole>)>>,
    records: Receiver<Record>,
    news: Receiver<News>,
    shared: Arc<Shared>,
    /// Frames in a second.
    rate: f32,
    beat: u32,
    /// Frames since the script had one.
    still: u32,
    /// What all of it is silent by while the script is.
    gate: Ramp,
    volume: Ramp,
}

impl Mixer {
    pub(super) fn new(
        records: Receiver<Record>,
        news: Receiver<News>,
        shared: Arc<Shared>,
        rate: u32,
    ) -> Self {
        Self {
            lines: [Line::NONE; MAX_LINES],
            playing: 0,
            wholes: [const { None }; MAX_LINES],
            pipes: [const { None }; MAX_PLAYING],
            sounds: vec![None; MAX_SOUNDS],
            records,
            news,
            beat: 0,
            still: u32::MAX,
            gate: Ramp::at(0.0),
            volume: Ramp::at(f32::from_bits(shared.volume.load(Ordering::Relaxed))),
            shared,
            rate: rate as f32,
        }
    }

    /// Has what plays in a slot fade out beside those that do, and the slot be free.
    fn retire(&mut self, slot: usize) {
        if self.playing & (1 << slot) == 0 {
            return;
        }
        self.playing &= !(1 << slot);
        let whole = self.wholes[slot].take();
        let mut line = self.lines[slot];
        let free = (!(self.playing >> MAX_PLAYING)).trailing_zeros() as usize;
        // One in a pipe is cut: what is next there would have to be kept for it.
        if whole.is_some() && line.delay == 0 && !line.is_silent() && free < MAX_ENDING {
            let to = MAX_PLAYING + free;
            line.gate.go(0.0, SOFTLY, self.rate);
            (self.lines[to], self.wholes[to]) = (line, whole);
            self.playing |= 1 << to;
        }
    }

    fn take(&mut self, record: &Record) {
        let (slot, rate) = (record.slot(), self.rate);
        let is_there = self.playing & (1 << slot) != 0 && self.lines[slot].tag == record.tag;
        if !is_there {
            if !record.is(STARTED) {
                return;
            }
            self.retire(slot);
            self.playing |= 1 << slot;
            self.lines[slot] = Line {
                tag: record.tag,
                sound: record.sound,
                bits: record.bits,
                delay: (record.delay * rate) as u32,
                at: f64::from(record.position),
                is_placed: false,
                from: record.position,
                done: 0,
                volume: Ramp::of(&record.volume, rate),
                speed: Ramp::of(&record.speed, rate),
                gate: Ramp::at(if record.is(PAUSED) { 0.0 } else { 1.0 }),
            };
        }
        let line = &mut self.lines[slot];
        let was_paused = line.bits & PAUSED != 0;
        line.bits = record.bits;
        if record.is(PAUSED) != was_paused {
            let to = if record.is(PAUSED) { 0.0 } else { 1.0 };
            line.gate.go(to, SOFTLY, rate);
        }
        if is_there && record.is(LOUDER | STOPPING) {
            let Glide { to, left, .. } = record.volume;
            line.volume.go(to, left.max(SOFTLY), rate);
        }
        if is_there && record.is(FASTER) {
            line.speed.go(record.speed.to, record.speed.left, rate);
        }
    }

    fn hear(&mut self, news: News) {
        let place = |number: u32| number as usize % MAX_SOUNDS;
        match news {
            News::Sound(number, sound) => self.sounds[place(number)] = Some((number, sound)),
            News::Gone(number) => {
                self.sounds[place(number)].take_if(|(known, _)| *known == number);
            }
            News::Pipe(tag, pipe) => {
                let slot = tag as usize % MAX_PLAYING;
                // What it is for may be yet to start, or over by now.
                let is_there = self.playing & (1 << slot) != 0;
                let after = tag.wrapping_sub(self.lines[slot].tag) as i32;
                if after > 0 || after == 0 && is_there {
                    self.pipes[slot] = Some((tag, pipe));
                }
            }
        }
    }

    /// Makes the next of what is heard.
    pub(super) fn render(&mut self, out: &mut [[f32; 2]; BLOCK]) {
        while let Ok(news) = self.news.try_recv() {
            self.hear(news);
        }
        let mut taken = 0;
        while let Ok(record) = self.records.try_recv() {
            self.take(&record);
            taken += 1;
        }
        if taken > 0 {
            self.shared.taken.fetch_add(taken, Ordering::Release);
        }
        *out = [[0.0; 2]; BLOCK];

        let beat = self.shared.beat.load(Ordering::Relaxed);
        if beat != self.beat {
            (self.beat, self.still) = (beat, 0);
        }
        let is_still = self.still as f32 > MAX_STEP * self.rate;
        self.still = self.still.saturating_add(BLOCK as u32);
        let to = if is_still { 0.0 } else { 1.0 };
        if self.gate.to != to {
            self.gate.go(to, SOFTLY, self.rate);
        }
        if is_still && self.gate.left == 0 {
            return;
        }

        let mut left = self.playing;
        while left != 0 {
            let slot = left.trailing_zeros() as usize;
            left &= left - 1;
            if self.add(slot, out) {
                self.playing &= !(1 << slot);
                self.wholes[slot] = None;
                let tag = self.lines[slot].tag;
                if let Some(pipe) = self.pipes.get_mut(slot) {
                    pipe.take_if(|(of, _)| *of == tag);
                }
            }
        }
        let volume = f32::from_bits(self.shared.volume.load(Ordering::Relaxed));
        if self.volume.to != volume {
            self.volume.go(volume, 4.0 * SOFTLY, self.rate);
        }
        for frame in out {
            let gain = self.volume.next() * self.gate.next();
            *frame = frame.map(|sample| (sample * gain).clamp(-1.0, 1.0));
        }
    }

    /// Adds the line of a slot. Whether it is over.
    fn add(&mut self, slot: usize, out: &mut [[f32; 2]; BLOCK]) -> bool {
        let line = &mut self.lines[slot];
        let is_unheard = line.delay > 0 || line.bits & PAUSED != 0 && line.is_silent();
        if is_unheard && line.bits & STOPPING != 0 {
            return true;
        }
        if line.bits & PAUSED != 0 && line.is_silent() {
            return false;
        }
        let waits = line.delay.min(BLOCK as u32);
        line.delay -= waits;
        let out = &mut out[waits as usize..];
        if out.is_empty() {
            return false;
        }
        let rate = f64::from(self.rate);
        let whole = &mut self.wholes[slot];
        if whole.is_none() {
            let known = self.sounds[line.sound as usize % MAX_SOUNDS].as_ref();
            *whole = known
                .filter(|(number, _)| *number == line.sound)
                .map(|(_, sound)| sound.clone());
        }
        let pipe = self.pipes.get(slot).and_then(Option::as_ref);
        let is_over = if let Some(sound) = whole {
            let of = f64::from(sound.rate);
            if !line.is_placed {
                (line.is_placed, line.at) = (true, line.at * of);
            }
            match &sound.samples {
                Samples::Mono(data) => line.add(data, of / rate, out),
                Samples::Stereo(data) => line.add(data, of / rate, out),
            }
        } else if let Some((_, pipe)) = pipe.filter(|(tag, _)| *tag == line.tag) {
            let of = f64::from(pipe.rate);
            if !line.is_placed {
                // The pipe starts where the line did, which has gone on since.
                line.done = (f64::from(line.from) * of) as u32 % pipe.round;
                (line.is_placed, line.at) = (true, (line.at - f64::from(line.from)) * of);
            }
            line.add_piped(pipe, of / rate, out)
        } else {
            // It is yet to be decoded, or cannot be. Time goes on.
            let frames = out.len() as u32;
            line.volume.skip(frames);
            line.gate.skip(frames);
            line.at += f64::from(line.speed.skip(frames)) / rate;
            false
        };
        let is_stopped = line.bits & STOPPING != 0 && line.volume.left == 0;

        is_over || is_stopped || slot >= MAX_PLAYING && line.is_silent()
    }
}

/// A mixer that has as many sounds of a second to play over and over, to time it.
#[cfg(feature = "script-bench")]
pub struct Mixing {
    mixer: Mixer,
    shared: Arc<Shared>,
    block: [[f32; 2]; BLOCK],
}

#[cfg(feature = "script-bench")]
impl Mixing {
    /// How many frames, of 48,000 in a second, a block has.
    pub const FRAMES: usize = BLOCK;

    pub fn new(count: u32, is_stereo: bool) -> Self {
        let shared = Arc::new(Shared {
            beat: AtomicU32::new(0),
            volume: AtomicU32::new(1.0_f32.to_bits()),
            taken: AtomicU32::new(0),
            freed: AtomicUsize::new(0),
            device: AtomicU32::new(OPEN),
        });
        let (tell, records) = std::sync::mpsc::sync_channel(MAX_PLAYING);
        let (bring, news) = std::sync::mpsc::channel();
        let wave = (0..44_100).map(|nth| (nth as f32 * 0.06).sin() / 32.0);
        let samples = if is_stereo {
            Samples::Stereo(wave.map(|of| [of; 2]).collect())
        } else {
            Samples::Mono(wave.map(|of| [of]).collect())
        };
        let whole = Whole {
            rate: 44_100,
            samples,
        };
        let _ = bring.send(News::Sound(0, Arc::new(whole)));
        for slot in 0..count.min(MAX_PLAYING as u32) {
            let _ = tell.try_send(Record {
                bits: slot | STARTED | LOOPING,
                sound: 0,
                tag: slot,
                delay: 0.0,
                position: slot as f32 / 32.0,
                volume: Glide::ONE,
                speed: Glide::ONE,
            });
        }

        Self {
            mixer: Mixer::new(records, news, shared.clone(), 48_000),
            shared,
            block: [[0.0; 2]; BLOCK],
        }
    }

    pub fn render(&mut self) -> f32 {
        self.shared.beat.fetch_add(1, Ordering::Relaxed);
        self.mixer.render(&mut self.block);
        self.block[0][0]
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{channel, sync_channel, Sender, SyncSender};

    use super::*;

    const RATE: u32 = 48_000;

    struct Rig {
        mixer: Mixer,
        records: SyncSender<Record>,
        news: Sender<News>,
        shared: Arc<Shared>,
    }

    impl Rig {
        fn new() -> Self {
            let (records, told) = sync_channel(64);
            let (news, heard) = channel();
            let shared = Arc::new(Shared {
                beat: AtomicU32::new(0),
                volume: AtomicU32::new(1.0_f32.to_bits()),
                taken: AtomicU32::new(0),
                freed: AtomicUsize::new(0),
                device: AtomicU32::new(OPEN),
            });
            let mut mixer = Mixer::new(told, heard, shared.clone(), RATE);
            // As it is once it has played for a while.
            mixer.gate = Ramp::at(1.0);

            Self {
                mixer,
                records,
                news,
                shared,
            }
        }

        fn sound(&self, number: u32, samples: Samples) -> Arc<Whole> {
            let whole = Arc::new(Whole {
                rate: RATE,
                samples,
            });
            self.news.send(News::Sound(number, whole.clone())).unwrap();
            whole
        }

        /// What is heard in so many blocks, with a frame of the script in each.
        fn hear(&mut self, blocks: usize) -> Vec<[f32; 2]> {
            let mut all = Vec::new();
            for _ in 0..blocks {
                self.shared.beat.fetch_add(1, Ordering::Relaxed);
                let mut block = [[9.0; 2]; BLOCK];
                self.mixer.render(&mut block);
                all.extend(block);
            }
            all
        }

        fn tell(&self, record: Record) {
            self.records.send(record).unwrap();
        }
    }

    fn start(tag: u32, bits: u32) -> Record {
        Record {
            bits: (tag % MAX_PLAYING as u32) | STARTED | bits,
            sound: 1,
            tag,
            delay: 0.0,
            position: 0.0,
            volume: Glide::ONE,
            speed: Glide::ONE,
        }
    }

    /// The same playback with something else of it.
    fn then(record: Record, bits: u32) -> Record {
        Record {
            bits: record.slot() as u32 | bits,
            ..record
        }
    }

    fn ramp(len: usize) -> Vec<[f32; 1]> {
        (0..len).map(|nth| [nth as f32 / len as f32]).collect()
    }

    #[test]
    fn a_sound_is_heard_as_it_is() {
        let mut rig = Rig::new();
        rig.sound(1, Samples::Mono(ramp(300)));
        rig.tell(Record {
            delay: 200.0 / RATE as f32,
            ..start(32, 0)
        });
        let heard = rig.hear(5);
        assert_eq!(rig.shared.taken.load(Ordering::Relaxed), 1);
        for (nth, frame) in heard.iter().enumerate() {
            let is = match nth.checked_sub(200) {
                Some(nth @ 0..300) => nth as f32 / 300.0,
                _ => 0.0,
            };
            assert_eq!(*frame, [is; 2], "{nth}");
        }
        assert_eq!(rig.mixer.playing, 0);
        assert!(rig.mixer.wholes[0].is_none());
    }

    #[test]
    fn a_loop_has_no_seam_and_ends_when_told() {
        let mut rig = Rig::new();
        // A whole number of waves.
        let wave = |nth: usize| (nth as f32 / 100.0 * std::f32::consts::TAU).sin() * 0.5;
        rig.sound(
            1,
            Samples::Stereo((0..300).map(|nth| [wave(nth), 0.0]).collect()),
        );
        let mut record = start(32, LOOPING);
        record.speed = Glide {
            now: 0.5,
            to: 0.5,
            left: 0.0,
        };
        rig.tell(record);
        let heard = rig.hear(10);
        for (nth, [left, right]) in heard.iter().enumerate() {
            let is = (nth as f32 / 200.0 * std::f32::consts::TAU).sin() * 0.5;
            assert!(
                (left - is).abs() < 1e-3 && *right == 0.0,
                "{nth}: {left} {is}"
            );
        }
        // To the end of the round it is in: 1,280 frames were 640 of the sound.
        rig.tell(then(record, 0));
        rig.hear(4);
        assert_eq!(rig.mixer.playing, 1);
        rig.hear(1);
        assert_eq!(rig.mixer.playing, 0);
    }

    #[test]
    fn nothing_clicks() {
        let ones = || Samples::Mono(vec![[1.0]; RATE as usize]);
        let steps = |heard: &[[f32; 2]]| {
            let pairs = heard.windows(2);
            pairs
                .map(|of| (of[0][0] - of[1][0]).abs())
                .fold(0.0, f32::max)
        };
        let most = 1.01 / (SOFTLY * RATE as f32);

        // Paused, on again, stopped, and another in its place.
        for (bits, volume) in [
            (PAUSED, Glide::ONE),
            (
                STOPPING | LOUDER,
                Glide {
                    now: 1.0,
                    to: 0.0,
                    left: 0.0,
                },
            ),
        ] {
            let mut rig = Rig::new();
            rig.sound(1, ones());
            let record = start(32, 0);
            rig.tell(record);
            rig.hear(4);
            rig.tell(Record {
                volume,
                ..then(record, bits)
            });
            let heard = rig.hear(4);
            assert!(steps(&heard) <= most, "{}", steps(&heard));
            assert_eq!((heard[0][0], heard[511][0]), (1.0, 0.0));
            if bits & PAUSED == 0 {
                assert_eq!(rig.mixer.playing, 0);
                continue;
            }
            rig.tell(then(record, 0));
            let heard = rig.hear(4);
            assert!(steps(&heard) <= most);
            assert_eq!(heard[511][0], 1.0);
            // One that is paused and then stopped is over.
            rig.tell(then(record, PAUSED));
            rig.hear(4);
            rig.tell(then(record, PAUSED | STOPPING));
            rig.hear(1);
            assert_eq!(rig.mixer.playing, 0);
        }

        let mut rig = Rig::new();
        rig.sound(1, ones());
        rig.sound(2, Samples::Mono(vec![[0.0]; 4_000]));
        rig.tell(start(32, 0));
        rig.hear(2);
        rig.tell(Record {
            sound: 2,
            ..start(64, 0)
        });
        let heard = rig.hear(4);
        assert!(steps(&heard) <= most);
        assert_eq!(heard[511][0], 0.0);

        // The script no longer has frames, and then it does.
        let mut rig = Rig::new();
        rig.sound(1, ones());
        rig.tell(start(32, LOOPING));
        rig.hear(1);
        let mut heard = Vec::new();
        for _ in 0..RATE as usize / 2 / BLOCK {
            let mut block = [[0.0; 2]; BLOCK];
            rig.mixer.render(&mut block);
            heard.extend(block);
        }
        assert!(steps(&heard) <= most);
        assert_eq!(
            (heard[0][0], heard[RATE as usize / 2 - BLOCK][0]),
            (1.0, 0.0)
        );
        let heard = rig.hear(4);
        assert!(steps(&heard) <= most);
        assert_eq!(heard[511][0], 1.0);
        // The app's volume.
        rig.shared
            .volume
            .store(0.25_f32.to_bits(), Ordering::Relaxed);
        let heard = rig.hear(12);
        assert!(steps(&heard) <= most);
        assert_eq!(heard.last(), Some(&[0.25; 2]));
    }

    #[test]
    fn what_was_stopped_before_it_started_is_not_heard() {
        let mut rig = Rig::new();
        rig.sound(1, Samples::Mono(vec![[1.0]; 4_000]));
        let record = Record {
            delay: 0.02,
            ..start(32, 0)
        };
        rig.tell(record);
        rig.hear(1);
        rig.tell(then(record, STOPPING | LOUDER));
        assert!(rig.hear(20).iter().all(|frame| *frame == [0.0; 2]));
        assert_eq!(rig.mixer.playing, 0);
    }

    #[test]
    fn a_sound_that_comes_late_is_heard_from_where_it_is_by_then() {
        let mut rig = Rig::new();
        rig.tell(start(32, 0));
        rig.hear(2);
        let whole = rig.sound(1, Samples::Mono(ramp(600)));
        let heard = rig.hear(1);
        assert!((heard[0][0] - 256.0 / 600.0).abs() < 1e-4, "{:?}", heard[0]);
        // It is heard to its end though the script has no use for it by now.
        rig.news.send(News::Gone(1)).unwrap();
        let heard = rig.hear(1);
        assert!((heard[0][0] - 384.0 / 600.0).abs() < 1e-4);
        assert_eq!(Arc::strong_count(&whole), 2);
        rig.hear(2);
        assert_eq!(Arc::strong_count(&whole), 1);

        // The same of a pipe, which starts where the playback did: at frame 100 of a round.
        let record = Record {
            position: 100.0 / RATE as f32,
            ..start(64, 0)
        };
        rig.tell(record);
        rig.hear(2);
        let pipe = Arc::new(Pipe::new(RATE, 600));
        for nth in 0..2_000 {
            pipe.write([((nth + 100) % 600) as f32 / 600.0; 2]);
        }
        rig.news.send(News::Pipe(64, pipe.clone())).unwrap();
        let heard = rig.hear(4);
        for (nth, [left, _]) in heard.iter().enumerate() {
            let is = match nth + 356 {
                at @ 0..600 => at as f32 / 600.0,
                _ => 0.0,
            };
            assert!((left - is).abs() < 1e-3, "{nth}: {left} {is}");
        }
        assert_eq!((rig.mixer.playing, Arc::strong_count(&pipe)), (0, 1));

        // One for a playback that is over is let go of, and one for the next is kept.
        rig.news.send(News::Pipe(64, pipe.clone())).unwrap();
        rig.hear(1);
        assert_eq!(Arc::strong_count(&pipe), 1);
        rig.news.send(News::Pipe(96, pipe.clone())).unwrap();
        rig.hear(1);
        assert_eq!(Arc::strong_count(&pipe), 2);
    }

    #[test]
    fn a_pipe_waits_for_what_is_yet_to_be_decoded() {
        let mut rig = Rig::new();
        let pipe = Arc::new(Pipe::new(RATE, 1_000));
        for nth in 0..101 {
            pipe.write([nth as f32 / 1_000.0; 2]);
        }
        rig.news.send(News::Pipe(32, pipe.clone())).unwrap();
        rig.tell(start(32, LOOPING));
        let heard = rig.hear(1);
        assert_eq!((heard[99][0], heard[100][0]), (0.099, 0.0));
        for nth in 101..5_000 {
            pipe.write([(nth % 1_000) as f32 / 1_000.0; 2]);
        }
        let heard = rig.hear(20);
        for (nth, [left, _]) in heard.iter().enumerate() {
            let is = ((nth + 100) % 1_000) as f32 / 1_000.0;
            assert!((left - is).abs() < 1e-3, "{nth}: {left} {is}");
        }
    }
}
