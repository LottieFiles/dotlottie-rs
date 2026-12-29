use crate::scene::{Refused, NOT_FINITE};

pub(crate) const GONE: Refused = "a thing of the GPU that is no more";
pub(crate) const NOT_SHOWN: Refused = "a surface to show that is not of colors";
#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
pub(crate) const MAX_VALUES: usize = 4096;
#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
pub(crate) const COLOR: u32 = 0;
pub(crate) const HALF: u32 = 1;
pub(crate) const MAX_SIDE: u32 = 4096;
pub(crate) const MAX_BYTES: u64 = 256 << 20;
pub(crate) const TOO_LARGE: Refused = "more than 256 MiB for the GPU to keep";
pub(crate) const DRAW_WORK: u64 = 1 << 10;
const PIXELS_A_STEP: u64 = 16;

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

pub(crate) fn pixel_bytes(size: [u32; 2], format: u32) -> u64 {
    pixel_count(size) * if format == HALF { 8 } else { 4 }
}

pub(crate) fn pixel_work(size: [u32; 2], times: u64) -> u64 {
    DRAW_WORK + times * (pixel_count(size) / PIXELS_A_STEP)
}

fn check_finite(numbers: &[u8]) -> Result<(), Refused> {
    let mut numbers = numbers.as_chunks().0.iter();
    if numbers.all(|number| f32::from_le_bytes(*number).is_finite()) {
        Ok(())
    } else {
        Err(NOT_FINITE)
    }
}

#[cfg(any(target_arch = "wasm32", feature = "tvg-wg"))]
pub(crate) fn check_values(values: &[u8]) -> Result<(), Refused> {
    if values.len() > 4 * MAX_VALUES {
        return Err("more than 4,096 numbers for a shader");
    }

    check_finite(values)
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

    check_finite(corners)
}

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
}
