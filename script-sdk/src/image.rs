use crate::node::{node, Group, Node, Shape, NONE};
use crate::{sys, Blend, MaskMode, Rect, Transform};

/// A picture kept in the .lottie, drawn at its own size in pixels until resized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Image(pub(crate) Node);

node!(Image);

impl Image {
    /// Loads the image file `name`, such as `logo.png`.
    pub fn load(name: &str) -> Option<Self> {
        let node = unsafe { sys::image(name.as_ptr(), name.len()) };
        (node != NONE).then_some(Self(Node(node)))
    }

    pub fn size(self) -> (f32, f32) {
        let mut out = [0.0f32; 2];
        unsafe { sys::image_size(self.0 .0, out.as_mut_ptr()) };
        (out[0], out[1])
    }

    /// Stretches the image to `width` by `height` stage units.
    pub fn resize(self, width: f32, height: f32) -> Self {
        unsafe { sys::set_image_size(self.0 .0, width, height) };
        self
    }
}
