use std::ffi::CStr;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Header {
    pub(super) of_type: &'static CStr,
    pub(super) size: [u32; 2],
}

impl Header {
    pub(super) fn natural(&self) -> [f32; 2] {
        self.size.map(|side| side as f32)
    }

    pub(super) fn bytes(&self) -> usize {
        let [w, h] = self.size.map(u64::from);
        usize::try_from((w * h).saturating_mul(4)).unwrap_or(usize::MAX)
    }
}

pub(super) fn header_of(bytes: &[u8]) -> Option<Header> {
    let (of_type, size) = match bytes {
        [0x89, b'P', b'N', b'G', ..] => (c"png", png(bytes)),
        [0xFF, 0xD8, 0xFF, ..] => (c"jpg", jpeg(bytes)),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', rest @ ..] => {
            (c"webp", webp(rest))
        }
        _ => return None,
    };

    size.filter(|size| !size.contains(&0))
        .map(|size| Header { of_type, size })
}

fn png(bytes: &[u8]) -> Option<[u32; 2]> {
    let chunk = bytes.get(12..24)?.strip_prefix(b"IHDR")?;
    let (w, h) = chunk.split_at(4);

    Some([w, h].map(|side| u32::from_be_bytes(side.try_into().unwrap_or_default())))
}

const MAX_JPEG: u32 = 16_384;

fn jpeg(bytes: &[u8]) -> Option<[u32; 2]> {
    let mut rest = bytes.get(2..)?;
    loop {
        let start = rest.iter().position(|&byte| byte == 0xFF)?;
        rest = &rest[start..];
        let start = rest.iter().position(|&byte| byte != 0xFF)?;
        let marker = rest[start];
        rest = &rest[start + 1..];
        match marker {
            0 => {}
            0x01 | 0xD0..=0xD8 => {}
            0xD9 | 0xDA => return None,
            0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                let &[_, _, _, h0, h1, w0, w1, ..] = rest else {
                    return None;
                };
                let size = [[w0, w1], [h0, h1]].map(|side| u16::from_be_bytes(side).into());
                return Some(size).filter(|size| size.iter().all(|&side| side <= MAX_JPEG));
            }
            _ => {
                let len = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]);
                rest = rest.get(usize::from(len)..)?;
            }
        }
    }
}

fn webp(chunk: &[u8]) -> Option<[u32; 2]> {
    let (kind, rest) = chunk.split_at_checked(8)?;
    match &kind[..4] {
        b"VP8 " => {
            let &[_, _, _, 0x9D, 0x01, 0x2A, w0, w1, h0, h1, ..] = rest else {
                return None;
            };
            Some([[w0, w1], [h0, h1]].map(|side| (u16::from_le_bytes(side) & 0x3FFF).into()))
        }
        b"VP8L" => {
            let &[0x2F, a, b, c, d, ..] = rest else {
                return None;
            };
            let bits = u32::from_le_bytes([a, b, c, d]);
            Some([bits, bits >> 14].map(|side| (side & 0x3FFF) + 1))
        }
        b"VP8X" => {
            let &[_, _, _, _, w0, w1, w2, h0, h1, h2, ..] = rest else {
                return None;
            };
            Some([[w0, w1, w2, 0], [h0, h1, h2, 0]].map(|side| u32::from_le_bytes(side) + 1))
        }
        _ => None,
    }
}

pub(super) fn from_data_url(url: &str) -> Option<Vec<u8>> {
    let (_, encoded) = url.strip_prefix("data:")?.split_once(',')?;
    let mut bytes = Vec::with_capacity(encoded.len() / 4 * 3 + 3);
    let (mut bits, mut count) = (0_u32, 0);
    for byte in encoded.bytes() {
        let six = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => continue,
        };
        (bits, count) = (bits << 6 | u32::from(six), count + 6);
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
        }
    }

    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = include_bytes!("../../../assets/images/red_and_blue.png");

    fn size_of(bytes: &[u8]) -> Option<[u32; 2]> {
        header_of(bytes).map(|header| header.size)
    }

    #[test]
    fn an_image_says_how_large_it_is() {
        assert_eq!(size_of(PNG), Some([8, 4]));

        let jpeg = b"\xFF\xD8\xFF\xFE\0\x0B\xFF\xC0\0\x11\x08\0\x01\0\x02\0\xFF\xFF\xC2\0\x11\x08\x01\x02\x03\x04\x03";
        assert_eq!(size_of(jpeg), Some([0x0304, 0x0102]));
        let large = b"\xFF\xD8\xFF\xC0\0\x11\x08\x40\x01\0\x02\x03";
        assert_eq!(size_of(large), None);
        let table =
            b"\xFF\xD8\xFF\xC4\0\x07\x08\0\x01\0\x02\xFF\xDA\0\x02\xFF\xC0\0\x11\x08\0\x01\0\x02";
        assert_eq!(size_of(table), None);

        let lossy = b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9D\x01\x2A\x02\x41\x03\x80";
        assert_eq!(size_of(lossy), Some([0x0102, 3]));
        let lossless = b"RIFF\0\0\0\0WEBPVP8L\0\0\0\0\x2F\x01\xC0\0\0";
        assert_eq!(size_of(lossless), Some([2, 4]));
        let extended = b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0\x01\x02\0\x03\0\0";
        assert_eq!(size_of(extended), Some([0x0202, 4]));
    }

    #[test]
    fn what_is_cut_or_of_no_size_is_no_image() {
        for len in 0..24 {
            assert_eq!(size_of(&PNG[..len]), None, "{len}");
        }
        let mut flat = PNG[..64].to_vec();
        flat[20..24].fill(0);
        assert_eq!(size_of(&flat), None);
        assert_eq!(size_of(br#"{"v":"5.7.0"}"#), None);
    }

    #[test]
    fn a_data_url_has_the_bytes_it_was_made_of() {
        for (url, bytes) in [
            ("data:image/png;base64,iVBORw==", &b"\x89PNG"[..]),
            ("data:image/png;base64,iVBO\nRw", b"\x89PNG"),
            ("data:,", b""),
        ] {
            assert_eq!(from_data_url(url).as_deref(), Some(bytes), "{url}");
        }
        assert_eq!(from_data_url("images/a.png"), None);
        assert_eq!(from_data_url("data:image/png"), None);
    }
}
