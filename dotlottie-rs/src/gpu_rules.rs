//! What `gpu` asks of a script. It is the same in a player that has no GPU for it, so that a
//! script that runs in one runs in the other: see `no_gpu.rs`.

use crate::scene::Refused;

pub(crate) const GONE: Refused = "a thing of the GPU that is no more";
pub(crate) const NOT_SHOWN: Refused = "a surface to show that is not of colors";
/// How many numbers a shader reads at most.
#[cfg_attr(not(feature = "script-gpu"), allow(dead_code))]
pub(crate) const MAX_VALUES: usize = 4096;
/// `format.half`. The other is `format.color`, which is 0.
pub(crate) const HALF: u32 = 1;
pub(crate) const MAX_SIDE: u32 = 4096;
/// The most bytes that a script may have on the GPU, but for those on their way back.
pub(crate) const MAX_BYTES: u64 = 256 << 20;
pub(crate) const TOO_LARGE: Refused = "more than 256 MiB for the GPU to keep";
/// What a draw takes of the steps of a frame besides its corners, and how many pixels take one.
pub(crate) const DRAW_WORK: u64 = 1 << 10;
const PIXELS_A_STEP: u64 = 16;

/// Keeps something at the first place that is free, and tells which that is.
pub(crate) fn put<T>(rows: &mut Vec<Option<T>>, row: T) -> u32 {
    let free = rows.iter().position(Option::is_none);
    let at = free.unwrap_or(rows.len());
    if at == rows.len() {
        rows.push(None);
    }
    rows[at] = Some(row);
    at as u32
}

pub(crate) fn pixel_count([w, h]: [u32; 2]) -> u64 {
    u64::from(w) * u64::from(h)
}

/// What a script pays for all pixels of a surface.
pub(crate) fn pixel_bytes(size: [u32; 2], format: u32) -> u64 {
    pixel_count(size) * if format == HALF { 8 } else { 4 }
}

/// The steps it takes to touch every pixel, as often as that.
pub(crate) fn pixel_work(size: [u32; 2], times: u64) -> u64 {
    DRAW_WORK + times * (pixel_count(size) / PIXELS_A_STEP)
}

pub(crate) fn check_surface(size: [u32; 2], format: u32) -> Result<(), Refused> {
    if size.iter().any(|side| !(1..=MAX_SIDE).contains(side)) || format > HALF {
        return Err("a surface with a side of 0, or past 4,096");
    }

    Ok(())
}

pub(crate) fn check_pixels(pixels: &[u8], size: [u32; 2], format: u32) -> Result<(), Refused> {
    if pixels.len() as u64 != pixel_bytes(size, format) {
        return Err("more or fewer pixels than a surface of that size has");
    }

    Ok(())
}

pub(crate) fn check_mesh(layout: &[u8], corners: &[u8], indices: &[u8]) -> Result<(), Refused> {
    let numbers: usize = layout.iter().map(|count| usize::from(*count)).sum();
    let is_right = (1..=8).contains(&layout.len())
        && layout.iter().all(|count| (1..=4).contains(count))
        && corners.len().is_multiple_of(4 * numbers)
        && !corners.is_empty()
        && indices.len().is_multiple_of(12)
        && !indices.is_empty();
    let many = (corners.len() / (4 * numbers.max(1))) as u32;
    let mut each = indices.as_chunks().0.iter();
    if !is_right || each.any(|index| u32::from_le_bytes(*index) >= many) {
        return Err("a mesh whose corners and indices do not fit");
    }

    Ok(())
}

/// How much of [`MAX_BYTES`] there is.
#[derive(Default)]
pub(crate) struct Kept(u64);

impl Kept {
    pub(crate) fn add(&mut self, bytes: u64) -> Result<(), Refused> {
        let all = self.0 + bytes;
        if all > MAX_BYTES {
            return Err(TOO_LARGE);
        }
        self.0 = all;

        Ok(())
    }

    pub(crate) fn end(&mut self, bytes: u64) {
        self.0 -= bytes;
    }

    #[cfg(all(test, feature = "script-gpu"))]
    pub(crate) fn bytes(&self) -> u64 {
        self.0
    }
}
