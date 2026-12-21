use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::ptr::NonNull;

pub(crate) struct Frame {
    pixels: NonNull<[u32]>,
}

impl Frame {
    pub(crate) fn new(len: usize) -> Option<Self> {
        let layout = Layout::array::<u32>(len).ok()?;
        if layout.size() == 0 {
            return None;
        }
        let first = NonNull::new(unsafe { alloc_zeroed(layout) })?.cast::<u32>();
        Some(Self {
            pixels: NonNull::slice_from_raw_parts(first, len),
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.pixels.len()
    }

    pub(crate) fn as_ptr(&self) -> *mut [u32] {
        self.pixels.as_ptr()
    }

    pub(crate) fn as_slice(&self) -> &[u32] {
        unsafe { self.pixels.as_ref() }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        unsafe {
            dealloc(
                self.pixels.as_ptr().cast(),
                Layout::array::<u32>(self.pixels.len()).unwrap_unchecked(),
            );
        }
    }
}

unsafe impl Send for Frame {}
unsafe impl Sync for Frame {}

#[cfg(test)]
mod tests {
    use super::Frame;

    #[test]
    fn starts_zeroed_at_the_requested_length() {
        let buffer = Frame::new(64).unwrap();
        assert_eq!(buffer.len(), 64);
        assert_eq!(buffer.as_slice(), &[0u32; 64]);
    }

    #[test]
    fn refuses_a_length_it_cannot_allocate() {
        assert!(Frame::new(0).is_none());
        assert!(Frame::new(usize::MAX / 4).is_none());
    }
}
