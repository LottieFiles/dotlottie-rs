//! Text by its baseline.

use std::ops::Deref;

use dotlottie_script::*;

use super::Color;

/// How far under the top of its line the letters of the built-in font stand, of its size.
const BASELINE: f32 = 0.992;

/// A line of text, which is laid out only when it says something else.
pub struct Label {
    text: Text,
    size: f32,
    said: String,
}

impl Label {
    /// The letters are made `bold` wider, as the player has one font of its own.
    pub fn new(size: f32, color: Color, bold: f32) -> Self {
        let text = Text::new();
        // The alpha is the node's: an outline that is seen through is all there.
        let solid = color.with_alpha(1.0).rgba();
        text.set_font("", size).fill(solid);
        text.set_opacity(color.alpha);
        if bold > 0.0 {
            text.set_outline(bold, solid);
        }

        Self {
            text,
            size,
            said: String::new(),
        }
    }

    /// Has the point it is put at be its middle.
    pub fn centered(self) -> Self {
        self.text.set_align(0.5, 0.0);

        self
    }

    /// Puts the left end of its baseline there.
    pub fn put(&self, x: f32, y: f32) -> &Self {
        self.text.set_pivot(0.0, BASELINE * self.size);
        self.text.set_position(x, y - BASELINE * self.size);

        self
    }

    pub fn say(&mut self, text: &str) {
        if self.said != text {
            self.text.set_text(text);
            text.clone_into(&mut self.said);
        }
    }
}

impl Deref for Label {
    type Target = Node;

    fn deref(&self) -> &Node {
        &self.text
    }
}
