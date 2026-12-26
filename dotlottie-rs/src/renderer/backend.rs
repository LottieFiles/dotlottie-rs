use core::error;
use std::ffi::{c_ulong, c_void, CStr, CString};
use std::ptr::{null_mut, NonNull};

// A 2D vector for representing a point
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A frame range within a Lottie animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub start: f32,
    pub end: f32,
}

/// A named marker within a Lottie animation.
#[derive(Debug, Clone)]
pub struct Marker {
    pub name: CString,
    pub segment: Segment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn is_transparent(&self) -> bool {
        self.a == 0
    }
}

/// Layout: 0xRRGGBBAA
impl From<u32> for Rgba {
    fn from(hex: u32) -> Self {
        Self {
            r: ((hex >> 24) & 0xFF) as u8,
            g: ((hex >> 16) & 0xFF) as u8,
            b: ((hex >> 8) & 0xFF) as u8,
            a: (hex & 0xFF) as u8,
        }
    }
}

impl From<Rgba> for u32 {
    fn from(c: Rgba) -> u32 {
        (c.r as u32) << 24 | (c.g as u32) << 16 | (c.b as u32) << 8 | c.a as u32
    }
}

#[derive(Debug, Copy, Clone)]
#[repr(C)]
pub enum ColorSpace {
    ABGR8888,
    ABGR8888S,
    ARGB8888,
    ARGB8888S,
}

/// A window as the system has it, for a player to draw on with WebGPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Window {
    /// The `CAMetalLayer` of a view, on iOS and macOS.
    MetalLayer(NonNull<c_void>),
    /// An `ANativeWindow`. For what is behind it to be seen, its format has to have alpha.
    Android(NonNull<c_void>),
    /// An `HWND`. What is behind it is never seen.
    Windows(NonNull<c_void>),
    /// A `wl_surface`, and its `wl_display`.
    Wayland {
        surface: NonNull<c_void>,
        display: NonNull<c_void>,
    },
    /// A `Window` of X11, which is a number, and its `Display` of Xlib.
    Xlib {
        window: c_ulong,
        display: NonNull<c_void>,
    },
}

/// What a renderer draws on with WebGPU.
#[derive(Clone, Copy, Debug)]
pub enum WgTarget {
    /// A window, or none until there is another.
    Window(Option<Window>),
    /// A `WGPUSurface` of a `WGPUDevice`. A page makes both.
    Surface {
        device: *mut c_void,
        surface: *mut c_void,
    },
    /// A `WGPUTexture` of a `WGPUDevice`.
    Texture {
        device: *mut c_void,
        texture: *mut c_void,
    },
}

/// Trait for OpenGL display types that can be used with the renderer.
///
/// Implement this trait for your platform's display handle
/// (e.g., EGLDisplay on Linux/Android, HDC on Windows).
/// Pass a null pointer when the platform does not require a display handle (e.g., macOS CGL).
pub trait GlDisplay {
    /// Returns the raw display pointer, or null if not applicable.
    ///
    /// # Safety
    /// The returned pointer must be valid for the lifetime of the display.
    fn as_ptr(&self) -> *mut std::ffi::c_void;

    /// Creates a wrapper from a raw pointer.
    ///
    /// # Safety
    /// The pointer must be valid for the lifetime of the resulting wrapper.
    unsafe fn from_ptr(ptr: *mut std::ffi::c_void) -> Self
    where
        Self: Sized;
}

/// Trait for OpenGL surface types that can be used with the renderer.
///
/// Implement this trait for your platform's surface handle
/// (e.g., EGLSurface on Linux/Android).
/// Pass a null pointer when the platform does not require a surface handle (e.g., macOS CGL).
pub trait GlSurface {
    /// Returns the raw surface pointer, or null if not applicable.
    ///
    /// # Safety
    /// The returned pointer must be valid for the lifetime of the surface.
    fn as_ptr(&self) -> *mut std::ffi::c_void;

    /// Creates a wrapper from a raw pointer.
    ///
    /// # Safety
    /// The pointer must be valid for the lifetime of the resulting wrapper.
    unsafe fn from_ptr(ptr: *mut std::ffi::c_void) -> Self
    where
        Self: Sized;
}

/// Trait for OpenGL context types that can be used with the renderer.
///
/// Implement this trait for your windowing library's OpenGL context type
/// (e.g., glutin::Context, sdl2::video::GLContext, etc.)
pub trait GlContext {
    /// Returns the raw OpenGL context pointer.
    ///
    /// # Safety
    /// The returned pointer must be valid for the lifetime of the context
    /// and point to a valid OpenGL context.
    fn as_ptr(&self) -> *mut std::ffi::c_void;

    /// Creates a wrapper from a raw pointer.
    ///
    /// # Safety
    /// The pointer must be valid for the lifetime of the resulting wrapper
    /// and point to a valid OpenGL context.
    unsafe fn from_ptr(ptr: *mut std::ffi::c_void) -> Self
    where
        Self: Sized;
}

pub enum Drawable<'d, R: Renderer> {
    Shape(&'d R::Shape),
    Animation(&'d R::Animation),
    #[cfg(feature = "script")]
    Overlay(Overlay),
}

/// A paint of the renderer's own that is drawn over the animation, by its
/// address. Whoever made it keeps it alive.
#[cfg(feature = "script")]
#[derive(Clone, Copy, Debug)]
pub struct Overlay(pub(crate) *mut std::ffi::c_void);

pub trait Shape: Default {
    type Error: error::Error;

    fn fill(&mut self, color: Rgba) -> Result<(), Self::Error>;

    fn append_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rx: f32,
        ry: f32,
    ) -> Result<(), Self::Error>;

    fn reset(&mut self) -> Result<(), Self::Error>;
}

/// Source of audio data for a Lottie audio layer.
#[cfg(feature = "audio")]
pub enum AudioSource<'a> {
    Embedded {
        bytes: &'a [u8],
        mime: Option<&'a str>,
    },
    External(&'a str),
}

/// A playback-state change for a Lottie audio layer, fired when it enters or
/// leaves its active range.
#[cfg(feature = "audio")]
pub struct AudioEvent<'a> {
    pub source: AudioSource<'a>,
    /// Seek position in seconds; valid when `active`.
    pub offset: f32,
    /// Volume on a 0–100 scale; valid when `active`.
    pub volume: f32,
    pub active: bool,
}

#[cfg(feature = "audio")]
pub type AudioResolver = Box<dyn for<'a> FnMut(AudioEvent<'a>)>;

/// Resolves an asset `src` (container path, URL, data: URI, or `name:<font>`)
/// to raw bytes, or `None` to skip the asset.
pub type AssetResolver = Box<dyn FnMut(&str) -> Option<Vec<u8>>>;

pub trait Animation: Default {
    type Error: error::Error;

    fn load_data(&mut self, data: &str, mimetype: &CStr) -> Result<(), Self::Error>;

    /// Install the asset resolver. Must be called before `load_data`.
    fn install_asset_resolver(&mut self, resolver: AssetResolver) -> Result<(), Self::Error>;

    /// Register a callback for audio layer playback changes, or `None` to disable.
    #[cfg(feature = "audio")]
    fn set_audio_resolver(&mut self, resolver: Option<AudioResolver>) -> Result<(), Self::Error>;

    fn hit_test(&self, point: Point, layer_name: &str) -> Result<bool, Self::Error>;

    fn get_size(&self) -> Result<(f32, f32), Self::Error>;

    fn set_size(&mut self, width: f32, height: f32) -> Result<(), Self::Error>;

    fn get_total_frame(&self) -> Result<f32, Self::Error>;

    fn get_duration(&self) -> Result<f32, Self::Error>;

    fn set_frame(&mut self, frame_no: f32) -> Result<(), Self::Error>;

    /// Generate a slot override from JSON and return its code for later use
    fn gen_slot(&mut self, slot_json: &CStr) -> Result<u32, Self::Error>;

    /// Apply a previously generated slot by its code (0 = reset all slots to defaults)
    fn apply_slot(&mut self, slot_code: u32) -> Result<(), Self::Error>;

    /// Delete a previously generated slot by its code
    fn del_slot(&mut self, slot_code: u32) -> Result<(), Self::Error>;

    fn set_quality(&mut self, quality: u8) -> Result<(), Self::Error>;

    fn tween_to(&mut self, to: f32) -> Result<(), Self::Error>;

    fn tween_go(&mut self, progress: f32) -> Result<(), Self::Error>;

    fn set_transform(&mut self, matrix: &[f32; 9]) -> Result<(), Self::Error>;

    // ── Markers & Segments ───────────────────────────────────────────────

    fn markers(&self) -> &[Marker];

    fn set_segment(&mut self, segment: Option<Segment>);

    fn segment(&self) -> Result<Segment, Self::Error>;
}

pub trait Renderer: Sized + 'static {
    type Shape: Shape<Error = Self::Error>;
    type Animation: Animation<Error = Self::Error>;
    type Error: error::Error + 'static;

    fn set_viewport(&mut self, x: i32, y: i32, w: i32, h: i32) -> Result<(), Self::Error>;

    /// Draws into `buffer` from now on. On `Err` the previous target, if any,
    /// is still the one in use.
    ///
    /// # Safety
    ///
    /// `buffer` must be valid for reads and writes of its whole length until
    /// another target replaces it or the renderer is dropped, and nothing else
    /// may access it while the renderer draws.
    unsafe fn set_sw_target(
        &mut self,
        buffer: *mut [u32],
        stride: u32,
        width: u32,
        height: u32,
        color_space: ColorSpace,
    ) -> Result<(), Self::Error>;

    /// Sets an OpenGL rendering target.
    ///
    /// `display` and `surface` may carry null pointers on platforms that do not require them
    /// (e.g., macOS CGL only needs `context`). On EGL-based platforms (Android, Linux) all
    /// three handles are typically required.
    ///
    /// All non-null handles must remain valid for the lifetime of rendering operations.
    fn set_gl_target(
        &mut self,
        display: &dyn GlDisplay,
        surface: &dyn GlSurface,
        context: &dyn GlContext,
        id: i32,
        width: u32,
        height: u32,
    ) -> Result<(), Self::Error>;

    /// Draws there with WebGPU from now on.
    ///
    /// # Safety
    /// What it points to stays alive until another target replaces it, or until this is dropped.
    unsafe fn set_wg_target(
        &mut self,
        target: WgTarget,
        width: u32,
        height: u32,
    ) -> Result<(), Self::Error>;

    /// The `WGPUDevice` that this draws with, or null if it draws with something else.
    fn wg_device(&self) -> *mut c_void {
        null_mut()
    }

    /// Whether there is something to draw on for the next frame, which a window that is hidden has
    /// not.
    fn acquire(&mut self) -> bool {
        true
    }

    /// Shows the frame that was drawn since.
    fn present(&mut self) {}

    /// Whether the GPU that this draws with is gone, and all that was drawn with it.
    fn is_lost(&self) -> bool {
        false
    }

    /// Has the same target with a GPU that is there. If there is one, it calls `let_go` first, by
    /// which all is dropped that this ever drew.
    fn renew(
        &mut self,
        _let_go: &mut dyn FnMut(),
        _width: u32,
        _height: u32,
    ) -> Result<(), Self::Error> {
        Ok(())
    }

    fn clear(&self) -> Result<(), Self::Error>;

    fn push(&mut self, drawable: Drawable<Self>) -> Result<(), Self::Error>;

    /// Takes `overlay` out of the scene. It is not freed.
    #[cfg(feature = "script")]
    fn remove(&mut self, overlay: Overlay) -> Result<(), Self::Error>;

    /// Insert `drawable` immediately before `at` in the scene.
    fn insert(&mut self, drawable: Drawable<Self>, at: Drawable<Self>) -> Result<(), Self::Error>;

    fn draw(&mut self, clear_buffer: bool) -> Result<(), Self::Error>;

    fn sync(&mut self) -> Result<(), Self::Error>;

    fn update(&mut self) -> Result<(), Self::Error>;

    fn load_font(font_name: &str, font_data: &[u8]) -> Result<(), Self::Error>;

    fn unload_font(font_name: &str) -> Result<(), Self::Error>;
}
