//! What an MP3 or a WAV is, by its first bytes: how long, above all. No sound is decoded for
//! that, so it is known at once and is the same whatever plays it.

use std::ops::Range;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Format {
    Mp3,
    /// Whole numbers of so many bytes. Those of one byte are from 0 to 255, and the others
    /// have a sign.
    Whole(u8),
    /// Numbers of four bytes that have a point.
    Float,
}

/// What a browser makes of each second, at least about.
const PAGE_RATE: u32 = 48_000;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Info {
    pub(crate) format: Format,
    pub(crate) rate: u32,
    pub(crate) channels: u8,
    /// How many samples there are for each channel, without those that an encoder of MP3
    /// adds at both ends. Most write down how many that are.
    pub(crate) frames: u32,
    /// How many seconds there are at most, whatever the file says of itself: browsers do not
    /// all go by that.
    pub(crate) most: f64,
    /// Where the samples of a WAV are, or the frames of an MP3: all that follow each other.
    pub(crate) data: Range<usize>,
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let word = bytes.get(at..)?.first_chunk()?;
    Some(u32::from_be_bytes(*word))
}

impl Info {
    /// `None` for a file that is neither, or that has no sound or more than two channels.
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        let info = if bytes.starts_with(b"RIFF") {
            Self::of_wav(bytes)
        } else {
            Self::of_mp3(bytes)
        }?;
        let is_sound = matches!(info.channels, 1 | 2)
            && (8_000..=192_000).contains(&info.rate)
            && info.frames > 0;

        is_sound.then_some(info)
    }

    pub(crate) fn seconds(&self) -> f64 {
        f64::from(self.frames) / f64::from(self.rate)
    }

    fn of_wav(bytes: &[u8]) -> Option<Self> {
        let half = |at: usize| Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?));
        if bytes.get(8..12)? != b"WAVE" {
            return None;
        }
        let mut read = None;
        let mut at = 12;
        while let Some(len) = number(bytes, at + 4) {
            let len = len.swap_bytes() as usize;
            let start = at + 8;
            match &bytes[at..at + 4] {
                b"fmt " => {
                    // One that has more to say has the kind further on.
                    let kind = match half(start)? {
                        0xFFFE => half(start + 24)?,
                        kind => kind,
                    };
                    let format = match (kind, half(start + 14)?) {
                        (1, bits @ (8 | 16 | 24 | 32)) => Format::Whole((bits / 8) as u8),
                        (3, 32) => Format::Float,
                        _ => return None,
                    };
                    let channels = u8::try_from(half(start + 2)?).ok()?;
                    read = Some((format, channels, number(bytes, start + 4)?.swap_bytes()));
                }
                b"data" => {
                    let (format, channels, rate) = read?;
                    let width = match format {
                        Format::Whole(width) => width,
                        Format::Float | Format::Mp3 => 4,
                    };
                    let of_frame = usize::from(width) * usize::from(channels.max(1));
                    // One that was written as it was recorded may say more than there is.
                    let end = start.saturating_add(len).min(bytes.len());
                    let frames = (end - start) / of_frame;
                    return Some(Self {
                        format,
                        rate,
                        channels,
                        frames: u32::try_from(frames).ok()?,
                        most: frames as f64 / f64::from(rate.min(PAGE_RATE)),
                        data: start..start + frames * of_frame,
                    });
                }
                _ => {}
            }
            at = start.checked_add(len.checked_next_multiple_of(2)?)?;
        }

        None
    }

    fn of_mp3(bytes: &[u8]) -> Option<Self> {
        let mut at = 0;
        // What is said of the music, in seven bits of each byte of the length.
        while bytes.get(at..at + 3) == Some(b"ID3") {
            let len = number(bytes, at + 6)?;
            let len = (0..4).fold(0, |sum, nth| sum | (len >> (8 * nth) & 0x7F) << (7 * nth));
            at = at.checked_add(10 + len as usize)?;
        }
        // Where the first two frames are that follow each other.
        let last = at + (1 << 16);
        let first = loop {
            if at > last {
                return None;
            }
            let frame = Frame::at(bytes, at);
            if let Some(frame) = frame {
                let next = at + frame.len;
                if next >= bytes.len() || Frame::at(bytes, next).is_some() {
                    break frame;
                }
            }
            number(bytes, at)?;
            at += 1;
        };
        let start = at;
        let mut all = 0;
        while let Some(frame) = Frame::at(bytes, at).filter(|frame| frame.is_like(&first)) {
            all += u64::from(frame.samples);
            at += frame.len;
        }
        let said = first.said(&bytes[start..bytes.len().min(start + first.len)]);
        let frames = said.map_or(all, |(count, added)| {
            let all = u64::from(count) * u64::from(first.samples);
            all.saturating_sub(u64::from(added))
        });

        Some(Self {
            format: Format::Mp3,
            rate: first.rate,
            channels: first.channels,
            frames: u32::try_from(frames.min(all)).ok()?,
            most: all as f64 / f64::from(first.rate),
            data: start..at.min(bytes.len()),
        })
    }

    /// The file with nothing but its sound. A page is given that, so that there is nothing
    /// in it for a browser to see that was not seen here.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn alone(&self, mut bytes: Vec<u8>) -> Vec<u8> {
        let (kind, width) = match self.format {
            Format::Mp3 => {
                bytes.truncate(self.data.end);
                bytes.drain(..self.data.start);
                return bytes;
            }
            Format::Whole(width) => (1_u16, u16::from(width)),
            Format::Float => (3, 4),
        };
        let len = self.data.len() as u32;
        let of_frame = width * u16::from(self.channels);
        let mut file = Vec::with_capacity(44 + self.data.len());
        file.extend(b"RIFF");
        file.extend(len.saturating_add(36).to_le_bytes());
        file.extend(b"WAVEfmt \x10\0\0\0");
        file.extend(kind.to_le_bytes());
        file.extend(u16::from(self.channels).to_le_bytes());
        file.extend(self.rate.to_le_bytes());
        file.extend((self.rate * u32::from(of_frame)).to_le_bytes());
        file.extend(of_frame.to_le_bytes());
        file.extend((8 * width).to_le_bytes());
        file.extend(b"data");
        file.extend(len.to_le_bytes());
        file.extend(&bytes[self.data.clone()]);

        file
    }
}

/// What the four bytes a frame of an MP3 starts with say.
struct Frame {
    rate: u32,
    channels: u8,
    /// For each channel.
    samples: u32,
    len: usize,
    is_first_version: bool,
}

impl Frame {
    /// Whether it may be of the same sound.
    fn is_like(&self, other: &Self) -> bool {
        (self.rate, self.samples) == (other.rate, other.samples)
    }

    fn at(bytes: &[u8], at: usize) -> Option<Self> {
        const FIRST: [u32; 14] = [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ];
        const LATER: [u32; 14] = [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160];

        let head = number(bytes, at)?;
        // Eleven bits that are set, and then the version, of which 1 is none, and the layer.
        let (version, layer) = (head >> 19 & 3, head >> 17 & 3);
        if head >> 21 != 0x7FF || version == 1 || layer != 1 {
            return None;
        }
        let is_first_version = version == 3;
        let kilobits = if is_first_version { FIRST } else { LATER };
        let kilobits = kilobits.get((head >> 12 & 15).checked_sub(1)? as usize)?;
        let rate = [44_100, 48_000, 32_000].get((head >> 10 & 3) as usize)?;
        let rate = rate >> [2, 0, 1, 0][version as usize];
        let samples = if is_first_version { 1_152 } else { 576 };

        Some(Self {
            rate,
            channels: if head >> 6 & 3 == 3 { 1 } else { 2 },
            samples,
            len: (samples / 8 * kilobits * 1_000 / rate + (head >> 9 & 1)) as usize,
            is_first_version,
        })
    }

    /// What the first frame says of all of them, if it is one that does: how many there
    /// are, without it, and how many samples were added at both ends.
    fn said(&self, frame: &[u8]) -> Option<(u32, u32)> {
        const HAS_COUNT: u32 = 1;
        const HAS_LEN: u32 = 2;
        const HAS_PLACES: u32 = 4;
        const HAS_QUALITY: u32 = 8;

        let at = match (self.is_first_version, self.channels) {
            (true, 1) | (false, 2) => 21,
            (true, _) => 36,
            (false, _) => 13,
        };
        if !matches!(frame.get(at..at + 4)?, b"Xing" | b"Info") {
            return None;
        }
        let has = number(frame, at + 4)?;
        if has & HAS_COUNT == 0 {
            return None;
        }
        let count = number(frame, at + 8)?;
        let len = |of: u32, len: usize| if has & of == 0 { 0 } else { len };
        let encoder = at + 12 + len(HAS_LEN, 4) + len(HAS_PLACES, 100) + len(HAS_QUALITY, 4);
        // Two numbers of twelve bits.
        let added = match (frame.get(encoder..encoder + 4), number(frame, encoder + 21)) {
            (Some(b"LAME" | b"Lavf" | b"Lavc"), Some(word)) => (word >> 20) + (word >> 8 & 0xFFF),
            _ => 0,
        };

        Some((count, added))
    }
}
