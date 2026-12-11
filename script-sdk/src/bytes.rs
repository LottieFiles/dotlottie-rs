//! Turns numbers into the bytes jobs and answers are made of, and back.

use alloc::vec::Vec;

/// Types that are plain numbers with no padding.
///
/// # Safety
/// Every bit pattern must be a valid value and the type must have no padding.
pub unsafe trait Plain: Copy + 'static {}

unsafe impl Plain for u8 {}
unsafe impl Plain for i8 {}
unsafe impl Plain for u16 {}
unsafe impl Plain for i16 {}
unsafe impl Plain for u32 {}
unsafe impl Plain for i32 {}
unsafe impl Plain for f32 {}
unsafe impl Plain for u64 {}
unsafe impl Plain for i64 {}
unsafe impl Plain for f64 {}
unsafe impl<T: Plain, const N: usize> Plain for [T; N] {}

/// The bytes of `values`, without copying.
pub fn of<T: Plain>(values: &[T]) -> &[u8] {
    unsafe { core::slice::from_raw_parts(values.as_ptr().cast(), core::mem::size_of_val(values)) }
}

/// The values `bytes` hold. Bytes past the last whole value are ignored.
pub fn to<T: Plain>(bytes: &[u8]) -> Vec<T> {
    let size = core::mem::size_of::<T>();
    if size == 0 {
        return Vec::new();
    }
    let count = bytes.len() / size;
    let mut values = Vec::<T>::with_capacity(count);
    unsafe {
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), values.as_mut_ptr().cast(), count * size);
        values.set_len(count);
    }
    values
}
