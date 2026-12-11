use crate::{sys, Cap, Color, Gradient, Join, Path, Rect, Transform};

pub(crate) const NONE: u32 = u32::MAX;

/// How a node's colors combine with what is under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Blend {
    Normal = 0,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
    Add,
}

/// What of a mask lets the masked node show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum MaskMode {
    Alpha = 0,
    InverseAlpha,
    Luma,
    InverseLuma,
}

/// A handle to anything in the scene. Copying it copies the handle, not the
/// node; a node lives until it is destroyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Node(pub(crate) u32);

impl Node {
    /// The handle the runtime gave, for storing in your own tables.
    pub const fn id(self) -> u32 {
        self.0
    }

    pub fn bounds(self) -> Option<Rect> {
        let mut out = [0.0f32; 4];
        (unsafe { sys::bounds(self.0, out.as_mut_ptr()) } == 1).then_some(Rect {
            x: out[0],
            y: out[1],
            width: out[2],
            height: out[3],
        })
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        unsafe { sys::contains(self.0, x, y) != 0 }
    }

    /// The group holding the node, if it is in one.
    pub fn parent(self) -> Option<Group> {
        let parent = unsafe { sys::parent(self.0) };
        (parent != NONE).then_some(Group(Node(parent)))
    }

    /// Whether `ancestor` is the node or holds it at any depth.
    pub fn is_within(self, ancestor: impl Into<Node>) -> bool {
        let ancestor = ancestor.into();
        let mut current = Some(self);
        while let Some(node) = current {
            if node == ancestor {
                return true;
            }
            current = node.parent().map(Group::node);
        }
        false
    }
}

macro_rules! node {
    ($type:ident) => {
        impl From<$type> for Node {
            fn from(node: $type) -> Node {
                node.0
            }
        }

        impl $type {
            pub const fn node(self) -> Node {
                self.0
            }

            /// Puts the node on top of `parent`'s children.
            pub fn add_to(self, parent: Group) -> Self {
                unsafe { sys::add(parent.0 .0, self.0 .0) };
                self
            }

            /// Puts the node directly below `sibling`, in `sibling`'s parent.
            pub fn below(self, sibling: impl Into<Node>) -> Self {
                unsafe { sys::insert_below(self.0 .0, sibling.into().0) };
                self
            }

            /// Takes the node out of the tree, keeping it for later.
            pub fn detach(self) -> Self {
                unsafe { sys::detach(self.0 .0) };
                self
            }

            /// Frees the node. Its children are detached, not destroyed.
            pub fn destroy(self) {
                unsafe { sys::destroy(self.0 .0) };
            }

            /// Frees the node and everything in it.
            pub fn destroy_all(self) {
                unsafe { sys::destroy_tree(self.0 .0) };
            }

            pub fn transform(self, transform: Transform) -> Self {
                let t = transform;
                unsafe { sys::set_transform(self.0 .0, t.a, t.b, t.c, t.d, t.tx, t.ty) };
                self
            }

            /// Moves the node's origin to `x`, `y` of its parent.
            pub fn at(self, x: f32, y: f32) -> Self {
                unsafe { sys::set_transform(self.0 .0, 1.0, 0.0, 0.0, 1.0, x, y) };
                self
            }

            /// Scales, then turns clockwise by `degrees`, then moves to `x`, `y`.
            pub fn pose(self, x: f32, y: f32, degrees: f32, scale: f32) -> Self {
                self.transform(Transform::pose(x, y, degrees, scale))
            }

            /// From 0, invisible, to 1.
            pub fn opacity(self, opacity: f32) -> Self {
                unsafe { sys::set_opacity(self.0 .0, opacity) };
                self
            }

            pub fn visible(self, visible: bool) -> Self {
                unsafe { sys::set_visible(self.0 .0, visible as u32) };
                self
            }

            pub fn blend(self, blend: Blend) -> Self {
                unsafe { sys::set_blend(self.0 .0, blend as u32) };
                self
            }

            /// Shows the node only inside the outline of `clip`, a shape that
            /// is not in the tree and sits in the space of the node's parent.
            pub fn clip(self, clip: Shape) -> Self {
                unsafe { sys::set_clip(self.0 .0, clip.0 .0) };
                self
            }

            pub fn unclip(self) -> Self {
                unsafe { sys::set_clip(self.0 .0, $crate::node::NONE) };
                self
            }

            /// Shows the node through `mask`, a node that is not in the tree
            /// and sits in the space of the node's parent.
            pub fn mask(self, mask: impl Into<Node>, mode: MaskMode) -> Self {
                unsafe { sys::set_mask(self.0 .0, mask.into().0, mode as u32) };
                self
            }

            pub fn unmask(self) -> Self {
                unsafe { sys::set_mask(self.0 .0, $crate::node::NONE, 0) };
                self
            }

            /// The upright box around the node on the stage, or `None` when
            /// it has nothing to draw.
            pub fn bounds(self) -> Option<Rect> {
                self.0.bounds()
            }

            /// Whether a point of the stage is inside the node's box, which
            /// turns and scales with the node.
            pub fn contains(self, x: f32, y: f32) -> bool {
                self.0.contains(x, y)
            }
        }
    };
}
pub(crate) use node;

/// Holds other nodes; its transform, opacity and effects apply to all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Group(pub(crate) Node);

node!(Group);

impl Group {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Node(unsafe { sys::group() }))
    }

    /// Puts `child` on top of this group's children, moving it if it had a parent.
    #[allow(clippy::should_implement_trait)]
    pub fn add(self, child: impl Into<Node>) -> Self {
        unsafe { sys::add(self.0 .0, child.into().0) };
        self
    }

    pub fn blur(self, sigma: f32) -> Self {
        unsafe { sys::add_blur(self.0 .0, sigma) };
        self
    }

    /// `angle` in degrees.
    pub fn drop_shadow(self, color: Color, angle: f32, distance: f32, sigma: f32) -> Self {
        unsafe { sys::add_drop_shadow(self.0 .0, color.0, angle, distance, sigma) };
        self
    }

    /// Paints everything in the group with one color.
    pub fn fill_effect(self, color: Color) -> Self {
        unsafe { sys::add_fill_effect(self.0 .0, color.0) };
        self
    }

    /// Maps black to `black` and white to `white`; `intensity` from 0 to 1.
    pub fn tint(self, black: Color, white: Color, intensity: f32) -> Self {
        unsafe { sys::add_tint(self.0 .0, black.0, white.0, intensity) };
        self
    }

    /// `blend` from 0, tritone only, to 1, the original colors.
    pub fn tritone(self, shadow: Color, midtone: Color, highlight: Color, blend: f32) -> Self {
        unsafe { sys::add_tritone(self.0 .0, shadow.0, midtone.0, highlight.0, blend) };
        self
    }

    pub fn clear_effects(self) -> Self {
        unsafe { sys::clear_effects(self.0 .0) };
        self
    }
}

/// An outline with a fill and a stroke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct Shape(pub(crate) Node);

node!(Shape);

impl Shape {
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        Self(Node(unsafe { sys::shape() }))
    }

    /// Replaces the outline with `path`.
    pub fn path(self, path: &Path) -> Self {
        unsafe { sys::path_reset(self.0 .0) };
        self.append(path)
    }

    /// Adds `path` to the outline.
    pub fn append(self, path: &Path) -> Self {
        unsafe {
            sys::path_append(
                self.0 .0,
                path.commands.as_ptr(),
                path.commands.len(),
                path.points.as_ptr(),
                path.points.len(),
            )
        };
        self
    }

    /// Removes the outline, keeping fill and stroke.
    pub fn clear(self) -> Self {
        unsafe { sys::path_reset(self.0 .0) };
        self
    }

    /// Adds a rectangle with corners rounded by `radius`.
    pub fn rect(self, x: f32, y: f32, width: f32, height: f32, radius: f32) -> Self {
        unsafe { sys::path_rect(self.0 .0, x, y, width, height, radius) };
        self
    }

    pub fn circle(self, cx: f32, cy: f32, radius: f32) -> Self {
        self.ellipse(cx, cy, radius, radius)
    }

    pub fn ellipse(self, cx: f32, cy: f32, rx: f32, ry: f32) -> Self {
        unsafe { sys::path_ellipse(self.0 .0, cx, cy, rx, ry) };
        self
    }

    pub fn fill(self, color: Color) -> Self {
        unsafe { sys::set_fill(self.0 .0, color.0) };
        self
    }

    pub fn fill_gradient(self, gradient: &Gradient) -> Self {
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

    /// Fills where the outline overlaps itself an odd number of times only.
    pub fn even_odd(self, even_odd: bool) -> Self {
        unsafe { sys::set_fill_rule(self.0 .0, even_odd as u32) };
        self
    }

    /// A `width` of 0 removes the stroke.
    pub fn stroke(self, width: f32, color: Color) -> Self {
        unsafe { sys::set_stroke(self.0 .0, width, color.0) };
        self
    }

    pub fn stroke_gradient(self, width: f32, gradient: &Gradient) -> Self {
        unsafe {
            sys::set_stroke_gradient(
                self.0 .0,
                width,
                gradient.kind,
                gradient.spread as u32,
                gradient.geometry.as_ptr(),
                gradient.stops.as_ptr(),
                gradient.stops.len(),
            )
        };
        self
    }

    pub fn cap(self, cap: Cap) -> Self {
        unsafe { sys::set_stroke_cap(self.0 .0, cap as u32) };
        self
    }

    pub fn join(self, join: Join) -> Self {
        unsafe { sys::set_stroke_join(self.0 .0, join as u32, 4.0) };
        self
    }

    /// Lengths of dashes and gaps in turn; an empty `pattern` is a solid line.
    pub fn dash(self, pattern: &[f32], offset: f32) -> Self {
        unsafe { sys::set_stroke_dash(self.0 .0, pattern.as_ptr(), pattern.len(), offset) };
        self
    }

    /// Keeps the part of the outline between `begin` and `end`, from 0 to 1.
    pub fn trim(self, begin: f32, end: f32) -> Self {
        unsafe { sys::set_trim(self.0 .0, begin, end) };
        self
    }
}
