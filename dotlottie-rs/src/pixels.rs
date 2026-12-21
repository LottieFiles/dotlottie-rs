use std::alloc::{alloc_zeroed, dealloc, Layout};
use std::ptr::NonNull;

pub(crate) struct Pixels {
    ptr: NonNull<[u32]>,
}

impl Pixels {
    pub(crate) fn new(len: usize) -> Option<Self> {
        let layout = Layout::array::<u32>(len).ok()?;
        if layout.size() == 0 {
            return None;
        }
        let first = NonNull::new(unsafe { alloc_zeroed(layout) })?.cast::<u32>();
        Some(Self {
            ptr: NonNull::slice_from_raw_parts(first, len),
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.ptr.len()
    }

    pub(crate) fn as_ptr(&self) -> *mut [u32] {
        self.ptr.as_ptr()
    }

    pub(crate) fn as_slice(&self) -> &[u32] {
        unsafe { self.ptr.as_ref() }
    }
}

impl Drop for Pixels {
    fn drop(&mut self) {
        unsafe {
            dealloc(
                self.ptr.as_ptr().cast(),
                Layout::array::<u32>(self.ptr.len()).unwrap_unchecked(),
            );
        }
    }
}

unsafe impl Send for Pixels {}
unsafe impl Sync for Pixels {}

#[cfg(test)]
mod tests {
    use super::Pixels;

    #[test]
    fn starts_zeroed_at_the_requested_length() {
        let buffer = Pixels::new(64).unwrap();
        assert_eq!(buffer.len(), 64);
        assert_eq!(buffer.as_slice(), &[0u32; 64]);
    }

    #[test]
    fn refuses_a_length_it_cannot_allocate() {
        assert!(Pixels::new(0).is_none());
        assert!(Pixels::new(usize::MAX / 4).is_none());
    }
}
