//! Plays on the audio device, which has a thread of its own. Another thread opens it, and
//! decodes for it, so that the script waits for neither.

use std::{
    io::Cursor,
    num::NonZero,
    sync::{
        atomic::{AtomicU32, AtomicUsize, Ordering},
        mpsc::{
            channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError,
        },
        Arc,
    },
    thread,
    time::Duration,
};

use rodio::{ChannelCount, Decoder, DeviceSinkBuilder, SampleRate, Source};

use super::{
    file::{Format, Info},
    mixer::{Mixer, News, Pipe, Samples, Shared, Whole, BLOCK, LEFT, NONE, OPEN, OPENING},
    Record, MAX_PLAYING, STARTED,
};

/// Sounds of more seconds than this are decoded as they play. A minute takes 21 MB.
const MAX_WHOLE: f64 = 10.0;
/// How many records there may be that the mixer has yet to take.
const MAX_RECORDS: usize = 8 * MAX_PLAYING;
const MAX_NEWS: usize = 64;
/// How often the pipes are filled. They have a second, which is a quarter of one at the
/// highest speed.
const FILLS: Duration = Duration::from_millis(50);

enum Job {
    File(u32, Vec<u8>, Info),
    Samples(u32, Whole),
    Remove(u32),
    /// A long sound starts to play, by that tag and from that second of it on.
    Start {
        sound: u32,
        tag: u32,
        from: f32,
    },
}

/// What is there from the first sound on.
struct Open {
    jobs: Sender<Job>,
    records: SyncSender<Record>,
    sent: u32,
}

pub(crate) struct Output {
    open: Option<Open>,
    shared: Arc<Shared>,
    /// The long sounds.
    long: Vec<u32>,
    /// How many samples of the script's are to be freed.
    leaving: usize,
}

impl Output {
    pub(crate) fn new(volume: f32) -> Self {
        Self {
            open: None,
            shared: Arc::new(Shared {
                beat: AtomicU32::new(0),
                volume: AtomicU32::new(volume.to_bits()),
                taken: AtomicU32::new(0),
                freed: AtomicUsize::new(0),
                device: AtomicU32::new(OPENING),
            }),
            long: Vec::new(),
            leaving: 0,
        }
    }

    pub(crate) fn set_volume(&mut self, volume: f32) {
        let bits = volume.to_bits();
        self.shared.volume.store(bits, Ordering::Relaxed);
    }

    /// Hands the other thread something to do, for which it is started if need be.
    fn send(&mut self, job: Job) {
        let shared = &self.shared;
        let open = self.open.get_or_insert_with(|| {
            let (jobs, to_do) = channel();
            let (records, told) = sync_channel(MAX_RECORDS);
            let shared = shared.clone();
            // Without a thread there is no sound, as without a device.
            let of_thread = shared.clone();
            let started = thread::Builder::new()
                .name("dotlottie-sound".into())
                .spawn(move || run(&to_do, told, of_thread));
            if started.is_err() {
                shared.device.store(NONE, Ordering::Release);
            }
            Open {
                jobs,
                records,
                sent: 0,
            }
        });
        if open.jobs.send(job).is_err() {
            shared.device.store(NONE, Ordering::Release);
        }
    }

    pub(crate) fn add_file(&mut self, sound: u32, data: Vec<u8>, info: Info) {
        if info.seconds() > MAX_WHOLE {
            self.long.push(sound);
        }
        self.send(Job::File(sound, data, info));
    }

    pub(crate) fn add_samples(&mut self, sound: u32, samples: &[f32], rate: u32, is_stereo: bool) {
        let frames = |sample: &f32| sample.clamp(-1.0, 1.0);
        let samples = if is_stereo {
            let pairs = samples.as_chunks::<2>().0.iter();
            Samples::Stereo(pairs.map(|pair| pair.each_ref().map(frames)).collect())
        } else {
            Samples::Mono(samples.iter().map(|of| [frames(of)]).collect())
        };
        self.send(Job::Samples(sound, Whole { rate, samples }));
    }

    pub(crate) fn remove(&mut self, sound: u32, samples: usize) {
        self.long.retain(|long| *long != sound);
        self.leaving += samples;
        self.send(Job::Remove(sound));
    }

    /// How many samples of the script's it no longer has, of those it was told to remove.
    /// Until then they are in the way of others: the thread that has them may be behind.
    pub(crate) fn freed(&mut self) -> usize {
        // Without a device that thread is gone, with all it had.
        let freed = match self.shared.device.load(Ordering::Acquire) {
            NONE => self.leaving,
            _ => self.shared.freed.swap(0, Ordering::Relaxed),
        };
        self.leaving -= freed;

        freed
    }

    /// Called once a frame while anything plays, also when none of it is new. Whether it is
    /// to be told all of what plays, as it could not play what it was told of before.
    pub(crate) fn play(&mut self, records: &[Record]) -> bool {
        match self.shared.device.load(Ordering::Acquire) {
            // What starts by now is heard from where it is once there is one.
            OPENING => return true,
            OPEN => {}
            _ => return false,
        }
        for record in records {
            if record.is(STARTED) && self.long.contains(&record.sound) {
                self.send(Job::Start {
                    sound: record.sound,
                    tag: record.tag,
                    from: record.position,
                });
            }
            if let Some(open) = &mut self.open {
                if open.records.try_send(*record).is_ok() {
                    open.sent = open.sent.wrapping_add(1);
                }
            }
        }
        self.shared.beat.fetch_add(1, Ordering::Relaxed);

        false
    }

    /// Whether it can be told of all the playbacks there are.
    pub(crate) fn has_room(&self) -> bool {
        self.open.as_ref().is_none_or(|open| {
            let taken = self.shared.taken.load(Ordering::Acquire);
            open.sent.wrapping_sub(taken) as usize <= MAX_RECORDS - MAX_PLAYING
        })
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        self.shared.device.store(LEFT, Ordering::Release);
    }
}

/// What rodio plays.
struct Played {
    mixer: Mixer,
    rate: SampleRate,
    block: [[f32; 2]; BLOCK],
    /// How many samples of it were taken.
    taken: usize,
}

impl Iterator for Played {
    type Item = f32;

    #[inline]
    fn next(&mut self) -> Option<f32> {
        if self.taken == 2 * BLOCK {
            self.mixer.render(&mut self.block);
            self.taken = 0;
        }
        let sample = self.block.as_flattened()[self.taken];
        self.taken += 1;

        Some(sample)
    }
}

impl Source for Played {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        const { NonZero::new(2).unwrap() }
    }

    fn sample_rate(&self) -> SampleRate {
        self.rate
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Decodes the samples of a file, of all channels in turn.
pub(super) enum Decoding {
    Mp3(Box<Decoder<Cursor<Arc<[u8]>>>>),
    Wav(Arc<[u8]>, Format, std::ops::Range<usize>),
}

impl Decoding {
    pub(super) fn new(data: &Arc<[u8]>, info: &Info) -> Option<Self> {
        if info.format != Format::Mp3 {
            return Some(Self::Wav(data.clone(), info.format, info.data.clone()));
        }
        let decoder = Decoder::builder()
            .with_data(Cursor::new(data.clone()))
            .with_byte_len(data.len() as u64)
            .with_hint("mp3")
            .with_gapless(true)
            .build();

        decoder.ok().map(|decoder| Self::Mp3(Box::new(decoder)))
    }

    /// The next frame.
    fn frame(&mut self, channels: u8) -> Option<[f32; 2]> {
        let left = self.next()?;
        let right = if channels == 2 { self.next()? } else { left };
        Some([left, right])
    }
}

impl Iterator for Decoding {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        match self {
            Self::Mp3(decoder) => decoder.next(),
            Self::Wav(data, format, left) => {
                let width = match format {
                    Format::Whole(width) => usize::from(*width),
                    Format::Float | Format::Mp3 => 4,
                };
                let bytes = &data[left.clone()].get(..width)?;
                left.start += width;
                // The bytes there are, as the highest of four.
                let mut word = [0; 4];
                word[4 - width..].copy_from_slice(bytes);
                let word = u32::from_le_bytes(word);
                let sample = match format {
                    Format::Float | Format::Mp3 => f32::from_bits(word),
                    Format::Whole(1) => (word ^ 1 << 31) as i32 as f32 / (1_u32 << 31) as f32,
                    Format::Whole(_) => word as i32 as f32 / (1_u32 << 31) as f32,
                };
                Some(if sample.is_finite() {
                    sample.clamp(-1.0, 1.0)
                } else {
                    0.0
                })
            }
        }
    }
}

/// All of a file. `None` if it cannot be decoded.
pub(super) fn whole(data: &Arc<[u8]>, info: &Info) -> Option<Whole> {
    let mut decoding = Decoding::new(data, info)?;
    let frames = info.frames as usize;
    let samples = if info.channels == 2 {
        let mut samples = Vec::with_capacity(frames);
        samples.extend(std::iter::from_fn(|| decoding.frame(2)).take(frames));
        samples.resize(frames, [0.0; 2]);
        Samples::Stereo(samples)
    } else {
        let mut samples = Vec::with_capacity(frames);
        samples.extend(decoding.map(|sample| [sample]).take(frames));
        samples.resize(frames, [0.0]);
        Samples::Mono(samples)
    };

    Some(Whole {
        rate: info.rate,
        samples,
    })
}

/// A long sound that plays.
struct Stream {
    pipe: Arc<Pipe>,
    data: Arc<[u8]>,
    info: Info,
    decoding: Decoding,
    /// Frames of this round that were decoded.
    done: u32,
}

impl Stream {
    fn start(data: &Arc<[u8]>, info: &Info, from: f32) -> Option<Self> {
        let mut stream = Self {
            pipe: Arc::new(Pipe::new(info.rate, info.frames)),
            data: data.clone(),
            info: info.clone(),
            decoding: Decoding::new(data, info)?,
            done: 0,
        };
        let passed = (f64::from(from) * f64::from(info.rate)) as u32;
        for _ in 0..passed % info.frames {
            stream.frame();
        }

        Some(stream)
    }

    /// The next one, of another round after the last. The mixer ends what does not loop.
    fn frame(&mut self) -> [f32; 2] {
        if self.done == self.info.frames {
            self.done = 0;
            if let Some(decoding) = Decoding::new(&self.data, &self.info) {
                self.decoding = decoding;
            }
        }
        self.done += 1;
        self.decoding.frame(self.info.channels).unwrap_or([0.0; 2])
    }

    /// Decodes as much as there is room for.
    fn fill(&mut self) {
        for _ in 0..self.pipe.room() {
            let frame = self.frame();
            self.pipe.write(frame);
        }
    }
}

/// Tells the mixer, once it has room. `false` if the script is gone before that.
fn tell(news: &SyncSender<News>, shared: &Shared, mut new: News) -> bool {
    while let Err(why) = news.try_send(new) {
        new = match why {
            TrySendError::Full(new) => new,
            TrySendError::Disconnected(_) => return false,
        };
        if shared.device.load(Ordering::Acquire) == LEFT {
            return false;
        }
        thread::sleep(Duration::from_millis(5));
    }

    true
}

/// Opens the device and decodes for it until the script is gone.
fn run(jobs: &Receiver<Job>, records: Receiver<Record>, shared: Arc<Shared>) {
    let now = |is: u32| {
        let was = shared
            .device
            .compare_exchange(OPENING, is, Ordering::AcqRel, Ordering::Relaxed);
        was.is_ok()
    };
    let Ok(mut device) = DeviceSinkBuilder::open_default_sink() else {
        now(NONE);
        return;
    };
    device.log_on_drop(false);
    let rate = device.config().sample_rate();
    let (news, heard) = sync_channel(MAX_NEWS);
    device.mixer().add(Played {
        mixer: Mixer::new(records, heard, shared.clone(), rate.get()),
        rate,
        block: [[0.0; 2]; BLOCK],
        taken: 2 * BLOCK,
    });
    if now(OPEN) {
        serve(jobs, &news, &shared);
    }
}

/// Decodes for the mixer until the script is gone.
fn serve(jobs: &Receiver<Job>, news: &SyncSender<News>, shared: &Shared) {
    // By its number each. What the mixer has too is kept until it has not, as the last to
    // have it frees it.
    let mut wholes: Vec<(u32, Arc<Whole>)> = Vec::new();
    let mut longs: Vec<(u32, Arc<[u8]>, Info)> = Vec::new();
    let mut leaving: Vec<Arc<Whole>> = Vec::new();
    let mut streams: Vec<Stream> = Vec::new();

    loop {
        let job = if streams.is_empty() && leaving.is_empty() {
            jobs.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            jobs.recv_timeout(FILLS)
        };
        let mut add = |sound: u32, whole: Whole| {
            let whole = Arc::new(whole);
            wholes.push((sound, whole.clone()));
            tell(news, shared, News::Sound(sound, whole))
        };
        let is_heard = match job {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => true,
            Ok(Job::Samples(sound, whole)) => add(sound, whole),
            Ok(Job::File(sound, data, info)) => {
                let data = data.into();
                if info.seconds() > MAX_WHOLE {
                    longs.push((sound, data, info));
                    true
                } else {
                    whole(&data, &info).is_none_or(|whole| add(sound, whole))
                }
            }
            Ok(Job::Remove(sound)) => {
                longs.retain(|(long, ..)| *long != sound);
                if let Some(at) = wholes.iter().position(|(known, _)| *known == sound) {
                    leaving.push(wholes.swap_remove(at).1);
                }
                tell(news, shared, News::Gone(sound))
            }
            Ok(Job::Start { sound, tag, from }) => {
                let long = longs.iter().find(|(long, ..)| *long == sound);
                let stream = long.and_then(|(_, data, info)| Stream::start(data, info, from));
                stream.is_none_or(|mut stream| {
                    stream.fill();
                    let pipe = News::Pipe(tag, stream.pipe.clone());
                    streams.push(stream);
                    tell(news, shared, pipe)
                })
            }
        };
        if !is_heard {
            return;
        }
        leaving.retain(|whole| {
            let is_heard = Arc::strong_count(whole) > 1;
            if !is_heard {
                let count = whole.samples.count();
                shared.freed.fetch_add(count, Ordering::Relaxed);
            }
            is_heard
        });
        streams.retain_mut(|stream| {
            let is_wanted = Arc::strong_count(&stream.pipe) > 1;
            if is_wanted {
                stream.fill();
            }
            is_wanted
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{
        super::{Glide, LOOPING},
        *,
    };

    /// How far samples are on average from what they were encoded from: a wave that starts at
    /// zero, and that the encoder made softer by a 20th.
    fn off(samples: impl Iterator<Item = f32>, hertz: f64, rate: u32) -> f32 {
        let wave = |nth: usize| {
            let at = nth as f64 / f64::from(rate) * hertz * std::f64::consts::TAU;
            0.475 * at.sin() as f32
        };
        let all = samples.enumerate().skip(rate as usize / 20);
        let off: Vec<f32> = all.map(|(nth, of)| (of - wave(nth)).abs()).collect();
        off.iter().sum::<f32>() / off.len() as f32
    }

    #[test]
    fn an_mp3_starts_and_ends_where_its_sound_does() {
        let data: Arc<[u8]> = include_bytes!("../../assets/audio/two_tones.mp3")[..].into();
        let info = Info::of(&data).unwrap();
        let count = Decoding::new(&data, &info).unwrap().count();
        assert_eq!(count, 2 * info.frames as usize);
        let Samples::Stereo(samples) = whole(&data, &info).unwrap().samples else {
            panic!("one channel of two");
        };
        assert_eq!(samples.len(), info.frames as usize);
        // By a frame less or more they would be 0.02 and 0.03 off.
        let samples = &samples[..samples.len() - 600];
        let left = off(samples.iter().map(|of| of[0]), 440.0, 44_100);
        let right = off(samples.iter().map(|of| of[1]), 660.0, 44_100);
        assert!(left < 0.005 && right < 0.005, "{left} {right}");
    }

    /// A WAV of 8,000 frames in a second, of one channel.
    fn wav(kind: u16, bits: u16, data: &[u8]) -> Vec<u8> {
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0".to_vec();
        let width = u32::from(bits / 8);
        file.extend([kind, 1].iter().flat_map(|half| half.to_le_bytes()));
        let rates = [8_000, 8_000 * width];
        file.extend(rates.iter().flat_map(|word| word.to_le_bytes()));
        file.extend([bits / 8, bits].iter().flat_map(|half| half.to_le_bytes()));
        file.extend(b"data");
        file.extend((data.len() as u32).to_le_bytes());
        file.extend(data);
        file
    }

    /// Frames of a sound that is decoded as it plays. Each is how far in it is, of 1.
    const LONG: usize = 84_000;

    fn long() -> Vec<u8> {
        let all = (0..LONG).flat_map(|nth| (nth as f32 / LONG as f32).to_le_bytes());
        wav(3, 32, &all.collect::<Vec<u8>>())
    }

    fn start(slot: u32, bits: u32, position: f32) -> Record {
        Record {
            bits: slot | STARTED | bits,
            sound: slot,
            tag: slot,
            delay: 0.0,
            position,
            volume: Glide::ONE,
            speed: Glide::ONE,
        }
    }

    /// All there is but the device: what it would ask for is asked for here.
    struct Rig {
        output: Output,
        mixer: Mixer,
        /// Frames that were heard.
        heard: usize,
    }

    impl Rig {
        fn new(rate: u32) -> Self {
            let mut output = Output::new(1.0);
            let shared = output.shared.clone();
            shared.device.store(OPEN, Ordering::Release);
            let (jobs, to_do) = channel();
            let (records, told) = sync_channel(MAX_RECORDS);
            let (news, new) = sync_channel(MAX_NEWS);
            let mixer = Mixer::new(told, new, shared.clone(), rate);
            thread::spawn(move || serve(&to_do, &news, &shared));
            output.open = Some(Open {
                jobs,
                records,
                sent: 0,
            });

            Self {
                output,
                mixer,
                heard: 0,
            }
        }

        fn block(&mut self) -> [[f32; 2]; BLOCK] {
            let mut block = [[0.0; 2]; BLOCK];
            assert!(!self.output.play(&[]));
            self.mixer.render(&mut block);
            self.heard += BLOCK;
            block
        }

        /// Goes on until something is heard, and then to where it no longer fades in.
        fn wait(&mut self) {
            let start = std::time::Instant::now();
            while self.block() == [[0.0; 2]; BLOCK] {
                assert!(start.elapsed() < Duration::from_secs(5));
                thread::sleep(Duration::from_millis(5));
            }
            self.block();
        }
    }

    #[test]
    fn a_short_file_is_heard_as_it_is() {
        let data = include_bytes!("../../assets/audio/two_tones.mp3").to_vec();
        let info = Info::of(&data).unwrap();
        let Samples::Stereo(all) = whole(&data[..].into(), &info).unwrap().samples else {
            panic!("one channel of two");
        };
        let mut rig = Rig::new(info.rate);
        rig.output.add_file(0, data, info);
        rig.output.play(&[start(0, LOOPING, 0.0)]);
        rig.wait();
        for _ in 0..200 {
            let first = rig.heard;
            for (nth, frame) in rig.block().iter().enumerate() {
                let is = all[(first + nth) % all.len()];
                let off = (frame[0] - is[0]).abs().max((frame[1] - is[1]).abs());
                assert!(off < 1e-3, "{first} {nth}: {frame:?} {is:?}");
            }
        }
    }

    #[test]
    fn a_long_file_is_heard_past_its_end_and_after_a_pause() {
        let mut rig = Rig::new(8_000);
        let data = long();
        let info = Info::of(&data).unwrap();
        assert!(info.seconds() > MAX_WHOLE);
        rig.output.add_file(0, data, info);
        // A quarter of a second before it ends.
        let from = LONG - 2_000;
        let record = start(0, LOOPING, from as f32 / 8_000.0);
        rig.output.play(&[record]);
        rig.wait();
        let of = |frame: [f32; 2]| (frame[0] * LONG as f32).round() as usize;
        for round in 0..3 {
            // Less than the pipe has, and all of them more.
            for _ in 0..40 {
                let first = from + rig.heard;
                for (nth, frame) in rig.block().into_iter().enumerate() {
                    assert_eq!(of(frame), (first + nth) % LONG, "{round}");
                }
            }
            thread::sleep(4 * FILLS);
        }

        let last = of(rig.block()[BLOCK - 1]);
        let bits = LOOPING | super::super::PAUSED;
        rig.output.play(&[Record { bits, ..record }]);
        rig.block();
        assert_eq!(rig.block(), [[0.0; 2]; BLOCK]);
        let bits = LOOPING;
        rig.output.play(&[Record { bits, ..record }]);
        rig.block();
        // It went on only as it faded: a block at most, and the one that it came back in.
        let next = of(rig.block()[0]);
        assert!(
            (last + 1..last + 2 * BLOCK + 2).contains(&next),
            "{last} {next}"
        );
    }

    #[test]
    fn samples_count_until_they_are_freed() {
        let mut rig = Rig::new(8_000);
        rig.output.add_samples(0, &[0.5; 9_000], 8_000, true);
        rig.output.play(&[start(0, LOOPING, 0.0)]);
        rig.wait();
        // What plays keeps them.
        rig.output.remove(0, 9_000);
        thread::sleep(4 * FILLS);
        rig.block();
        assert_eq!(rig.output.freed(), 0);
        let stopped = super::super::STOPPING;
        rig.output.play(&[Record {
            bits: stopped,
            ..start(0, 0, 0.0)
        }]);
        let start = std::time::Instant::now();
        let mut freed = 0;
        while freed == 0 {
            assert!(start.elapsed() < Duration::from_secs(5));
            rig.block();
            thread::sleep(Duration::from_millis(5));
            freed = rig.output.freed();
        }
        assert_eq!((freed, rig.output.leaving), (9_000, 0));

        // Without a device no one has them.
        let mut output = Output::new(0.0);
        output.shared.device.store(NONE, Ordering::Release);
        output.leaving = 5;
        assert_eq!((output.freed(), output.freed()), (5, 0));
    }

    #[test]
    fn a_wav_of_any_width_is_the_same() {
        let sound = [0.0, 0.5, -0.5, 0.25, -1.0, 0.75_f32];
        let whole_of = |bits: u32| {
            let scale = (1_i64 << (bits - 1)) as f64;
            let one = move |of: &f32| {
                let word = (f64::from(*of) * scale) as i64;
                let word = if bits == 8 { word + 128 } else { word };
                word.to_le_bytes()[..bits as usize / 8].to_vec()
            };
            sound.iter().flat_map(one).collect::<Vec<u8>>()
        };
        let floats: Vec<u8> = sound.iter().flat_map(|of| of.to_le_bytes()).collect();
        let mut files: Vec<_> = [8, 16, 24, 32]
            .map(|bits| wav(1, bits as u16, &whole_of(bits)))
            .into();
        files.push(wav(3, 32, &floats));
        for file in files {
            let file: Arc<[u8]> = file.into();
            let info = Info::of(&file).unwrap();
            let decoded: Vec<f32> = Decoding::new(&file, &info).unwrap().collect();
            assert_eq!(decoded, sound, "{:?}", info.format);
        }
    }

    #[test]
    fn a_long_sound_goes_round() {
        let data: Arc<[u8]> = include_bytes!("../../assets/audio/two_tones.mp3")[..].into();
        let info = Info::of(&data).unwrap();
        let all = whole(&data, &info).unwrap();
        let Samples::Stereo(all) = all.samples else {
            panic!("one channel of two");
        };
        let mut stream = Stream::start(&data, &info, 0.1).unwrap();
        for nth in 0..20_000 {
            assert_eq!(stream.frame(), all[(nth + 4_410) % all.len()], "{nth}");
        }
    }

    /// Silence, through the real one: a short sound, and one that is decoded as it plays.
    #[test]
    #[ignore = "needs an audio device"]
    fn the_device_takes_what_it_is_told() {
        let wait = |what: &str, is_done: &mut dyn FnMut() -> bool| {
            let start = std::time::Instant::now();
            while !is_done() {
                assert!(start.elapsed() < Duration::from_secs(5), "{what}");
                thread::sleep(Duration::from_millis(5));
            }
        };
        let mut output = Output::new(0.0);
        output.add_samples(0, &[0.5; 8_000], 8_000, false);
        let data = long();
        let info = Info::of(&data).unwrap();
        output.add_file(1, data, info);
        wait("it opens", &mut || !output.play(&[]));
        let shared = output.shared.clone();
        assert_eq!(shared.device.load(Ordering::Acquire), OPEN);
        output.play(&[0, 1].map(|slot| start(slot, 0, 0.0)));
        wait("it takes them", &mut || {
            output.play(&[]);
            shared.taken.load(Ordering::Acquire) == 2
        });
        drop(output);
        // The mixer and the thread that decodes have it too, until both are gone.
        wait("it closes", &mut || Arc::strong_count(&shared) == 1);
    }

    /// With a device it plays silence, and without one nothing: neither may hold up the
    /// script.
    #[test]
    fn the_script_waits_for_no_device() {
        let start = std::time::Instant::now();
        let mut output = Output::new(0.0);
        output.add_samples(0, &[0.0; 8_000], 8_000, false);
        for _ in 0..100 {
            output.play(&[]);
            assert!(output.has_room());
        }
        output.remove(0, 8_000);
        drop(output);
        assert!(start.elapsed() < Duration::from_millis(500));
    }
}
