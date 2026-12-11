//! The space nodes are placed in: the size of the file's main animation,
//! fitted to the canvas by the application.

use crate::node::{Group, Node, NONE};
use crate::{sys, Rect, Transform};

/// The group every visible node descends from.
pub fn root() -> Group {
    Group(Node(unsafe { sys::root() }))
}

/// Width and height of the stage.
pub fn size() -> (f32, f32) {
    let mut out = [0.0f32; 2];
    unsafe { sys::stage_size(out.as_mut_ptr()) };
    (out[0], out[1])
}

/// The part of the stage the canvas shows. It is wider or taller than the
/// stage when the canvas has another shape.
pub fn viewport() -> Rect {
    let mut out = [0.0f32; 4];
    unsafe { sys::viewport(out.as_mut_ptr()) };
    Rect {
        x: out[0],
        y: out[1],
        width: out[2],
        height: out[3],
    }
}

/// Width and height of the canvas in pixels.
pub fn canvas_size() -> (f32, f32) {
    let mut out = [0.0f32; 2];
    unsafe { sys::canvas_size(out.as_mut_ptr()) };
    (out[0], out[1])
}

/// The topmost visible shape, text, image or animation whose box holds a
/// point of the stage.
pub fn hit(x: f32, y: f32) -> Option<Node> {
    let node = unsafe { sys::hit(x, y) };
    (node != NONE).then_some(Node(node))
}

/// Sets the transforms of many nodes in one call, the fastest way to move a
/// crowd. Pairs past the shorter slice are ignored.
pub fn set_transforms(nodes: &[Node], transforms: &[Transform]) {
    let count = nodes.len().min(transforms.len());
    unsafe { sys::set_transforms(nodes.as_ptr(), transforms.as_ptr(), count) };
}

/// Destroys every node and sound the script made. The main animation returns
/// to its first place and look.
pub fn clear() {
    unsafe { sys::clear() };
}

/// The code of the last call that failed, or 0. Reading it resets it.
pub fn last_error() -> i32 {
    unsafe { sys::last_error() }
}
