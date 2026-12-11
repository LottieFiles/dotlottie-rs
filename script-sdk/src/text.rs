use crate::node::{node, Group, Node, Shape};
use crate::{sys, Blend, Color, Gradient, MaskMode, Rect, Transform};

/// How text that does not fit its box breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Wrap {
    None = 0,
    Character,
    Word,
    /// By word, and by character for words wider than the box.
    Smart,
    Ellipsis,
}

/// A piece of text. It starts in the runtime's default font, black, at size 16.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Text(pub(crate) Node);

node!(Text);

impl Text {
    pub fn new(text: &str) -> Self {
        Self(Node(unsafe { sys::text() })).set(text)
    }

    /// Replaces the text; lines are separated by `\n`.
    pub fn set(self, text: &str) -> Self {
        unsafe { sys::set_text(self.0 .0, text.as_ptr(), text.len()) };
        self
    }

    /// Uses a font file of the .lottie by name, such as `Inter-Bold`; an empty
    /// name returns to the default font.
    pub fn font(self, name: &str) -> Self {
        unsafe { sys::set_font(self.0 .0, name.as_ptr(), name.len()) };
        self
    }

    /// The height of the font's em square in stage units.
    pub fn size(self, size: f32) -> Self {
        unsafe { sys::set_font_size(self.0 .0, size) };
        self
    }

    /// The alpha of `color` is ignored; fade text with its opacity.
    pub fn color(self, color: Color) -> Self {
        unsafe { sys::set_fill(self.0 .0, color.0) };
        self
    }

    pub fn gradient(self, gradient: &Gradient) -> Self {
        unsafe {
            sys::set_fill_gradient(
                self.0 .0,
                gradient.kind,
                gradient.spread as u32,
                gradient.geometry.as_ptr(),
                gradient.stops.as_ptr(),
                gradient.stops.len(),
            )
        };
        self
    }

    /// Which point of the text sits at its position, or how it sits in its
    /// box: 0 is left or top, 0.5 the middle, 1 right or bottom.
    pub fn align(self, x: f32, y: f32) -> Self {
        unsafe { sys::set_text_align(self.0 .0, x, y) };
        self
    }

    /// Puts the middle of the text at its position.
    pub fn centered(self) -> Self {
        self.align(0.5, 0.5)
    }

    /// The box the text wraps and aligns in; 0 leaves that side free.
    pub fn layout(self, width: f32, height: f32, wrap: Wrap) -> Self {
        unsafe { sys::set_text_box(self.0 .0, width, height, wrap as u32) };
        self
    }

    /// Scales of the font's own letter and line spacing; 1 is unchanged.
    pub fn spacing(self, letter: f32, line: f32) -> Self {
        unsafe { sys::set_text_spacing(self.0 .0, letter, line) };
        self
    }

    /// A `width` of 0 removes the outline.
    pub fn outline(self, width: f32, color: Color) -> Self {
        unsafe { sys::set_text_outline(self.0 .0, width, color.0) };
        self
    }

    /// Slants the text; `shear` from 0 to 0.5.
    pub fn italic(self, shear: f32) -> Self {
        unsafe { sys::set_text_italic(self.0 .0, shear) };
        self
    }
}
