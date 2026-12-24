//! What is done with nodes that are no shapes.

use crate::dotlottie::script::{
    animation, effects,
    paint::Gradient,
    picture::{self, Filter},
    scene::{self, Kind, Node},
    shape,
    text::{self, Wrap},
};
use crate::{point, rect, size};

/// Has every one of some nodes do one thing, all of which changes what it is but for
/// `SameEffects`.
#[derive(Clone, Copy)]
pub enum Other {
    // Of a group, each after `clear`.
    Blur,
    MotionBlur,
    Shadow,
    Filled,
    Tint,
    Tritone,
    /// Two effects, as they were.
    SameEffects,
    // Of a text.
    /// A number of six figures, as of a score.
    Say,
    FontSize,
    TextFill,
    TextGradient,
    Outline,
    Italic,
    Spacing,
    Align,
    Box,
    /// Another text, and how many lines that has.
    Lines,
    /// The same, and how large it is.
    Measure,
    // Of a picture.
    /// One file in place of another.
    Load,
    /// Eight by eight.
    Pixels,
    Size,
    NaturalSize,
    Filtering,
    // Of an animation.
    LoadAnimation,
    /// Two calls.
    PlayPause,
    /// Asks for the frame it is at.
    Frame,
    SetFrame,
    Speed,
    Looping,
    Segment,
    IsComplete,
    /// None: the player has each go on by itself.
    Playing,
}

pub const OTHERS: [Other; 32] = [
    Other::Blur,
    Other::MotionBlur,
    Other::Shadow,
    Other::Filled,
    Other::Tint,
    Other::Tritone,
    Other::SameEffects,
    Other::Say,
    Other::FontSize,
    Other::TextFill,
    Other::TextGradient,
    Other::Outline,
    Other::Italic,
    Other::Spacing,
    Other::Align,
    Other::Box,
    Other::Lines,
    Other::Measure,
    Other::Load,
    Other::Pixels,
    Other::Size,
    Other::NaturalSize,
    Other::Filtering,
    Other::LoadAnimation,
    Other::PlayPause,
    Other::Frame,
    Other::SetFrame,
    Other::Speed,
    Other::Looping,
    Other::Segment,
    Other::IsComplete,
    Other::Playing,
];

/// The six figures of a number.
fn figures(number: u32) -> [u8; 6] {
    let mut left = number;
    let mut figures = [b'0'; 6];
    for figure in figures.iter_mut().rev() {
        *figure += (left % 10) as u8;
        left /= 10;
    }
    figures
}

fn say(node: &Node, number: u32) {
    let figures = figures(number);
    // They are all of ASCII.
    text::set_text(node, std::str::from_utf8(&figures).unwrap_or_default());
}

impl Other {
    fn kind(self) -> Kind {
        match self as u32 {
            0..7 => Kind::Group,
            7..18 => Kind::Text,
            18..23 => Kind::Picture,
            _ => Kind::Animation,
        }
    }

    /// `count` nodes of the kind it is of, each with something in it.
    pub fn nodes(self, count: usize) -> Vec<Node> {
        let root = scene::root();
        let made = (0..count).map(|nth| {
            let node = Node::new(self.kind());
            match self.kind() {
                Kind::Group => {
                    let square = Node::new(Kind::Shape);
                    shape::rect(&square, rect(0.0, 0.0, 6.0, 6.0), 0.0);
                    shape::fill(&square, 0x3366_CCFF);
                    node.add(&square);
                }
                Kind::Text => {
                    text::set_font(&node, "", 8.0);
                    say(&node, nth as u32);
                }
                Kind::Picture => {
                    picture::load(&node, "picture");
                }
                _ => {
                    animation::load(&node, "animation");
                    if matches!(self, Self::Playing) {
                        animation::set_looping(&node, true);
                        animation::play(&node);
                    }
                }
            }
            node.set_position(point((nth % 100) as f32 * 8.0, (nth / 100) as f32 * 8.0));
            root.add(&node);
            node
        });
        made.collect()
    }

    #[inline(always)]
    pub fn run(self, node: &Node, gradients: &[Gradient; 2], time: f32, is_odd: bool) {
        let w = 6.0 + time % 1.0;
        let color = if is_odd { 0xFF00_00FF } else { 0x3366_CCFF };
        if (self as u32) < 7 {
            effects::clear(node);
        }
        match self {
            Self::Blur => effects::blur(node, w),
            Self::MotionBlur => effects::motion_blur(node, w, 1.0),
            Self::Shadow => effects::drop_shadow(node, 0xFF, 1.0, w, 2.0),
            Self::Filled => effects::fill(node, color),
            Self::Tint => effects::tint(node, 0xFF, color, 0.5),
            Self::Tritone => effects::tritone(node, 0xFF, color, 0xFFFF_FFFF, 0.5),
            Self::SameEffects => {
                effects::blur(node, 2.0);
                effects::drop_shadow(node, 0xFF, 1.0, 2.0, 2.0);
            }
            Self::Say => say(node, (time * 1000.0) as u32),
            Self::FontSize => text::set_font(node, "", w),
            Self::TextFill => text::fill(node, color),
            Self::TextGradient => text::fill_gradient(node, &gradients[usize::from(is_odd)]),
            Self::Outline => text::set_outline(node, w - 5.0, 0xFF),
            Self::Italic => text::set_italic(node, (w - 6.0) / 2.0),
            Self::Spacing => text::set_spacing(node, w - 5.0, 1.0),
            Self::Align => text::set_align(node, w - 6.0, 0.0),
            Self::Box => text::set_box(node, size(w * 3.0, 0.0), Wrap::Character),
            Self::Lines => {
                say(node, (time * 1000.0) as u32);
                node.set_pivot(point(text::line_count(node) as f32, w));
            }
            Self::Measure => {
                say(node, (time * 1000.0) as u32);
                let size = text::measure(node);
                node.set_pivot(point(size.width.round(), size.height.round()));
            }
            Self::Load => {
                picture::load(node, if is_odd { "other" } else { "picture" });
            }
            Self::Pixels => picture::set_pixels(node, 8, 8, &[(w * 20.0) as u8; 256]),
            Self::Size => picture::set_size(node, size(w, w)),
            Self::NaturalSize => {
                let wide = picture::natural_size(node).map_or(0.0, |size| size.width);
                node.set_pivot(point(wide, w));
            }
            Self::Filtering => {
                let filter = if is_odd {
                    Filter::Nearest
                } else {
                    Filter::Smooth
                };
                picture::set_filter(node, filter);
            }
            Self::LoadAnimation => {
                animation::load(node, "animation");
            }
            Self::PlayPause => {
                animation::play(node);
                animation::pause(node);
            }
            Self::Frame => node.set_pivot(point(animation::frame(node).round(), w)),
            Self::SetFrame => animation::set_frame(node, w),
            Self::Speed => animation::set_speed(node, w),
            Self::Looping => animation::set_looping(node, is_odd),
            Self::Segment => animation::set_segment(node, 1.0, w),
            Self::IsComplete => node.set_visible(animation::is_complete(node) != is_odd),
            Self::Playing => {}
        }
    }
}
