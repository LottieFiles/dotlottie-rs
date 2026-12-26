use crate::Layout;
use std::ffi::{c_void, CStr};

mod backend;
pub mod slots;

#[cfg(feature = "tvg")]
mod fallback_font;

#[cfg(feature = "tvg")]
mod thorvg;
#[cfg(feature = "script")]
pub(crate) use thorvg::{tvg, AssetHook};

#[cfg(feature = "script")]
pub use backend::Overlay;
pub(crate) use backend::Point;
pub use backend::{
    Animation, AssetResolver, ColorSpace, Drawable, GlContext, GlDisplay, GlSurface, Marker,
    Renderer, Rgba, Segment, Shape, WgTarget, Window,
};
#[cfg(feature = "audio")]
pub use backend::{AudioEvent, AudioResolver, AudioSource};
pub use slots::{
    slots_from_json_string, Bezier, BezierPath, BezierPathSlot, BezierValue, ColorSlot, ColorValue,
    GradientSlot, GradientStop, ImageSlot, LottieKeyframe, LottieProperty, PositionSlot,
    ScalarSlot, ScalarValue, SlotType, TextCaps, TextDocument, TextJustify, TextKeyframe, TextSlot,
    VectorSlot,
};
#[cfg(feature = "tvg")]
pub use thorvg::{TvgAnimation, TvgError, TvgRenderer, TvgShape};

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    #[error("renderer error")]
    RendererError,
    #[error("invalid color")]
    InvalidColor,
    #[error("invalid argument")]
    InvalidArgument,
    #[error("no animation loaded")]
    AnimationNotLoaded,
    #[error("background shape not initialized")]
    BackgroundShapeNotInitialized,
    #[error("slot not found")]
    SlotNotFound,
    #[error("invalid slot value")]
    InvalidSlotValue,
    #[error("invalid animation data")]
    InvalidAnimation,
}

/// Pixels a software target spans: `stride * (height - 1) + width`. `None` if
/// `width` exceeds `stride` or the span cannot be a `[u32]` slice.
pub(crate) fn sw_target_len(stride: u32, width: u32, height: u32) -> Option<usize> {
    if width > stride {
        return None;
    }
    (stride as usize)
        .checked_mul(height.saturating_sub(1) as usize)?
        .checked_add(width as usize)
        .filter(|len| {
            len.checked_mul(size_of::<u32>())
                .is_some_and(|b| b <= isize::MAX as usize)
        })
}

#[inline]
fn into_lottie<R: Renderer>(_err: R::Error) -> Error {
    Error::RendererError
}

pub trait LottieRenderer {
    /// Draws into `buffer` from now on. On `Err` either the previous target
    /// or `buffer` may be the one in use.
    ///
    /// # Safety
    ///
    /// `buffer` must be valid for reads and writes of its whole length until
    /// another target replaces it or the renderer is dropped, and nothing else
    /// may access it while the renderer draws. That holds even if this
    /// returns `Err`.
    unsafe fn set_sw_target(
        &mut self,
        buffer: *mut [u32],
        stride: u32,
        width: u32,
        height: u32,
        color_space: ColorSpace,
    ) -> Result<(), Error>;

    /// `display` and `surface` may carry null pointers on platforms that do not require them
    /// (e.g., macOS CGL only needs `context`). On EGL-based platforms (Android, Linux) all
    /// three handles are typically required.
    fn set_gl_target(
        &mut self,
        display: &dyn GlDisplay,
        surface: &dyn GlSurface,
        context: &dyn GlContext,
        id: i32,
        width: u32,
        height: u32,
    ) -> Result<(), Error>;

    /// Draws there with WebGPU from now on.
    ///
    /// # Safety
    /// What it points to stays alive until another target replaces it, or until this is dropped.
    unsafe fn set_wg_target(
        &mut self,
        target: WgTarget,
        width: u32,
        height: u32,
    ) -> Result<(), Error>;

    /// The `WGPUDevice` that this draws with, or null if it draws with something else.
    fn wg_device(&self) -> *mut c_void;

    /// Whether the GPU that this draws with is gone, and all that it drew. It draws nothing until
    /// [`Self::renew`].
    fn is_lost(&self) -> bool;

    /// Has all that is loaded be there again as it was, with a GPU that is there. Only if there is
    /// one it calls `let_go`, which drops the overlay, and all else that was drawn with the last.
    fn renew(&mut self, let_go: &mut dyn FnMut()) -> Result<(), Error>;

    /// Lets go of all but the overlay, as before anything was loaded.
    fn let_go(&mut self) -> Result<(), Error>;

    /// Lets the animation go. What is drawn from now on is only the overlay.
    #[cfg(feature = "script")]
    fn unload(&mut self) -> Result<(), Error>;

    fn load_data(&mut self, data: &str, asset_resolver: Option<AssetResolver>)
        -> Result<(), Error>;

    /// Register a callback for audio layer playback changes, or `None` to clear.
    #[cfg(feature = "audio")]
    fn set_audio_resolver(&mut self, resolver: Option<AudioResolver>) -> Result<(), Error>;

    fn picture_width(&self) -> f32;

    fn picture_height(&self) -> f32;

    fn width(&self) -> u32;

    fn height(&self) -> u32;

    fn total_frames(&self) -> Result<f32, Error>;

    fn duration(&self) -> Result<f32, Error>;

    fn current_frame(&self) -> f32;
    fn render(&mut self) -> Result<(), Error>;

    fn set_viewport(&mut self, x: i32, y: i32, w: i32, h: i32) -> Result<(), Error>;

    fn set_frame(&mut self, no: f32) -> Result<(), Error>;

    fn background(&self) -> Rgba;

    fn set_background(&mut self, color: Rgba) -> Result<(), Error>;

    fn set_color_slot(&mut self, slot_id: &str, slot: ColorSlot) -> Result<(), Error>;

    fn set_gradient_slot(&mut self, slot_id: &str, slot: GradientSlot) -> Result<(), Error>;

    fn set_image_slot(&mut self, slot_id: &str, slot: ImageSlot) -> Result<(), Error>;

    fn set_text_slot(&mut self, slot_id: &str, slot: TextSlot) -> Result<(), Error>;

    fn set_scalar_slot(&mut self, slot_id: &str, slot: ScalarSlot) -> Result<(), Error>;

    fn set_vector_slot(&mut self, slot_id: &str, slot: VectorSlot) -> Result<(), Error>;

    fn set_position_slot(&mut self, slot_id: &str, slot: PositionSlot) -> Result<(), Error>;

    fn set_bezier_path_slot(&mut self, slot_id: &str, slot: BezierPathSlot) -> Result<(), Error>;

    fn clear_slots(&mut self) -> Result<(), Error>;

    fn clear_slot(&mut self, slot_id: &str) -> Result<(), Error>;

    fn set_slots(&mut self, slots: BTreeMap<String, SlotType>) -> Result<(), Error>;

    fn get_slot_ids(&self) -> Vec<String>;

    fn get_slot_type(&self, slot_id: &str) -> String;

    fn get_slot_str(&self, slot_id: &str) -> String;

    fn get_slots_str(&self) -> String;

    fn set_slot_str(&mut self, slot_id: &str, json: &str) -> Result<(), Error>;

    fn store_default_slots(&mut self, slots: BTreeMap<String, SlotType>);

    fn default_slot(&self, slot_id: &str) -> Option<SlotType>;

    fn reset_slot(&mut self, slot_id: &str) -> Result<(), Error>;

    fn reset_slots(&mut self) -> bool;

    fn set_quality(&mut self, quality: u8) -> Result<(), Error>;

    fn set_layout(&mut self, layout: &Layout) -> Result<(), Error>;

    fn hit_test(&self, point: Point, layer_name: &str) -> Result<bool, Error>;

    fn updated(&self) -> bool;

    /// Draws `overlay` over the animation from now on, whichever animation that
    /// is, or no longer draws one.
    ///
    /// # Safety
    /// The paint must stay alive until it is replaced.
    #[cfg(feature = "script")]
    unsafe fn set_overlay(&mut self, overlay: Option<Overlay>) -> Result<(), Error>;

    /// Has the next render draw, though the animation did not change.
    #[cfg(feature = "script")]
    fn invalidate(&mut self);

    fn tween_to(&mut self, to: f32) -> Result<(), Error>;

    fn tween_go(&mut self, progress: f32) -> Result<(), Error>;

    fn sync_current_frame(&mut self, frame: f32);

    fn get_transform(&self) -> Result<[f32; 9], Error>;

    fn set_transform(&mut self, transform: &[f32; 9]) -> Result<(), Error>;

    fn load_font(&mut self, name: &str, data: &[u8]) -> Result<(), Error>;

    fn unload_font(&mut self, name: &str) -> Result<(), Error>;

    // ── Markers & Segments ───────────────────────────────────────────────

    fn markers(&self) -> &[Marker];

    fn set_segment(&mut self, segment: Option<Segment>) -> Result<(), Error>;

    fn segment(&self) -> Result<Segment, Error>;
}

impl dyn LottieRenderer {
    pub fn new<R: Renderer>(renderer: R) -> Box<Self> {
        Box::new(LottieRendererImpl {
            animation: None,
            background_shape: None,
            renderer,
            width: 0,
            height: 0,
            picture_width: 0.0,
            picture_height: 0.0,
            current_frame: 0.0,
            updated: false,
            background: Rgba::TRANSPARENT,
            layout: Layout::default(),
            user_transform: [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0],
            batch_slot_code: None,
            slots_dirty: false,
            slot_json_buffer: Vec::with_capacity(512),
            slot_values: BTreeMap::new(),
            default_slots: BTreeMap::new(),
            #[cfg(feature = "script")]
            overlay: None,
            quality: None,
            viewport: None,
            loaded: None,
        })
    }
}

#[derive(Default)]
struct LottieRendererImpl<R: Renderer> {
    animation: Option<R::Animation>,
    background_shape: Option<R::Shape>,
    renderer: R,
    width: u32,
    height: u32,
    picture_width: f32,
    picture_height: f32,
    current_frame: f32,
    updated: bool,
    background: Rgba,
    layout: Layout,
    user_transform: [f32; 9],
    /// ThorVG slot code for the current batch of all active slots
    batch_slot_code: Option<u32>,
    /// Dirty flag: set when slot_values changes, cleared after flush
    slots_dirty: bool,
    /// Reusable buffer for JSON serialization (avoids per-frame allocation)
    slot_json_buffer: Vec<u8>,
    /// Maps slot_id -> SlotType for value retrieval (get operations)
    slot_values: BTreeMap<String, SlotType>,
    default_slots: BTreeMap<String, SlotType>,
    #[cfg(feature = "script")]
    overlay: Option<Overlay>,
    quality: Option<u8>,
    /// The part of the target that is drawn on, if not all of it.
    viewport: Option<[i32; 4]>,
    /// What the animation is of, if it may have to be loaded again.
    loaded: Option<Loaded>,
}

struct Loaded {
    data: Box<str>,
    assets: Rc<RefCell<AssetResolver>>,
}

impl Loaded {
    fn resolver(&self) -> AssetResolver {
        let assets = self.assets.clone();

        Box::new(move |name| (assets.borrow_mut())(name))
    }
}

impl<R: Renderer> LottieRendererImpl<R> {
    fn is_empty(&self) -> bool {
        #[cfg(feature = "script")]
        if self.overlay.is_some() {
            return false;
        }

        self.animation.is_none() && self.background_shape.is_none()
    }

    fn clear(&mut self) -> Result<(), Error> {
        if self.animation.is_some() || self.background_shape.is_some() {
            self.renderer.clear().map_err(into_lottie::<R>)?;
            self.animation = None;
            self.background_shape = None;
            #[cfg(feature = "script")]
            self.push_overlay()?;
        }
        self.current_frame = 0.0;
        self.updated = false;
        self.quality = None;
        self.loaded = None;
        self.batch_slot_code = None;
        self.slots_dirty = false;
        self.slot_json_buffer.clear();
        self.slot_values.clear();
        self.default_slots.clear();
        Ok(())
    }

    /// Updates the animation layout after the canvas dimensions have changed.
    /// Called by `set_*_target` when width/height differ from the previous values.
    fn resize(&mut self) -> Result<(), Error> {
        if self.animation.is_some() {
            let _ = self.renderer.sync();
            self.apply_user_transform()?;
        }

        if self.background_shape.is_some() {
            let w = self.width as f32;
            let h = self.height as f32;
            self.get_background_shape_mut()?
                .append_rect(0.0, 0.0, w, h, 0.0, 0.0)
                .map_err(into_lottie::<R>)?;
        }

        let is_drawn = self.animation.is_some() || self.background_shape.is_some();
        #[cfg(feature = "script")]
        let is_drawn = is_drawn || self.overlay.is_some();
        if is_drawn {
            self.updated = true;
        }

        Ok(())
    }

    fn load_animation(
        &mut self,
        data: &str,
        resolver: AssetResolver,
    ) -> Result<R::Animation, Error> {
        let mut animation = R::Animation::default();

        animation
            .install_asset_resolver(resolver)
            .map_err(into_lottie::<R>)?;

        let mimetype = c"lottie+json";
        animation
            .load_data(data, mimetype)
            .map_err(|_| Error::InvalidAnimation)?;

        let (pw, ph) = animation.get_size().map_err(into_lottie::<R>)?;
        self.picture_width = pw;
        self.picture_height = ph;

        self.apply_layout_transform(&mut animation)?;

        Ok(animation)
    }

    #[inline]
    fn apply_layout_transform(&mut self, animation: &mut R::Animation) -> Result<(), Error> {
        // Set animation to its original size
        animation
            .set_size(self.picture_width, self.picture_height)
            .map_err(into_lottie::<R>)?;

        let layout_matrix = self.layout.to_transform_matrix(
            self.width as f32,
            self.height as f32,
            self.picture_width,
            self.picture_height,
        );

        let combined_matrix = multiply_matrices(&self.user_transform, &layout_matrix);

        animation
            .set_transform(&combined_matrix)
            .map_err(into_lottie::<R>)?;

        self.updated = true;

        Ok(())
    }

    fn create_background_shape(&self) -> Result<R::Shape, Error> {
        let mut background_shape = R::Shape::default();

        background_shape
            .append_rect(0.0, 0.0, self.width as f32, self.height as f32, 0.0, 0.0)
            .map_err(into_lottie::<R>)?;

        background_shape
            .fill(self.background)
            .map_err(into_lottie::<R>)?;

        Ok(background_shape)
    }

    fn show(&mut self, animation: R::Animation) -> Result<(), Error> {
        let background_shape = if !self.background.is_transparent() {
            Some(self.create_background_shape()?)
        } else {
            None
        };

        self.setup_drawables(background_shape.as_ref(), &animation)?;

        self.animation = Some(animation);
        self.background_shape = background_shape;
        self.updated = true;

        Ok(())
    }

    /// Draws the background, if it is to be seen, behind the lowest thing that is drawn.
    fn insert_background(&mut self) -> Result<(), Error> {
        let lowest = self.animation.as_ref().map(Drawable::Animation);
        #[cfg(feature = "script")]
        let lowest = lowest.or(self.overlay.map(Drawable::Overlay));
        let Some(lowest) = lowest.filter(|_| !self.background.is_transparent()) else {
            return Ok(());
        };
        let background_shape = self.create_background_shape()?;
        self.renderer
            .insert(Drawable::Shape(&background_shape), lowest)
            .map_err(into_lottie::<R>)?;
        self.background_shape = Some(background_shape);
        self.updated = true;

        Ok(())
    }

    fn setup_drawables(
        &mut self,
        background_shape: Option<&R::Shape>,
        animation: &R::Animation,
    ) -> Result<(), Error> {
        if let Some(bg) = background_shape {
            self.renderer
                .push(Drawable::Shape(bg))
                .map_err(into_lottie::<R>)?;
        }

        self.renderer
            .push(Drawable::Animation(animation))
            .map_err(into_lottie::<R>)?;

        // Again last: over what was just added.
        #[cfg(feature = "script")]
        if let Some(overlay) = self.overlay {
            self.renderer.remove(overlay).map_err(into_lottie::<R>)?;
            self.push_overlay()?;
        }

        Ok(())
    }

    #[cfg(feature = "script")]
    fn push_overlay(&mut self) -> Result<(), Error> {
        match self.overlay {
            Some(overlay) => self
                .renderer
                .push(Drawable::Overlay(overlay))
                .map_err(into_lottie::<R>),
            None => Ok(()),
        }
    }

    #[inline]
    fn get_animation(&self) -> Result<&R::Animation, Error> {
        self.animation.as_ref().ok_or(Error::AnimationNotLoaded)
    }

    #[inline]
    fn get_animation_mut(&mut self) -> Result<&mut R::Animation, Error> {
        self.animation.as_mut().ok_or(Error::AnimationNotLoaded)
    }

    #[inline]
    fn get_background_shape_mut(&mut self) -> Result<&mut R::Shape, Error> {
        self.background_shape
            .as_mut()
            .ok_or(Error::BackgroundShapeNotInitialized)
    }

    /// Flush all pending slot changes to ThorVG as a single batch.
    /// Called once per render() — reduces 3N FFI calls to 3 constant.
    fn flush_slots(&mut self) -> Result<(), Error> {
        if !self.slots_dirty {
            return Ok(());
        }
        // They are of an animation, and the next to be loaded starts without them.
        let Some(animation) = self.animation.as_mut() else {
            return Ok(());
        };

        // 1. Delete previous batch code if it exists (1 FFI call)
        if let Some(old_code) = self.batch_slot_code.take() {
            let _ = animation.del_slot(old_code);
        }

        // 2. If no slots active, reset to defaults
        if self.slot_values.is_empty() {
            animation.apply_slot(0).map_err(into_lottie::<R>)?;
            self.slots_dirty = false;
            self.updated = true;
            return Ok(());
        }

        // 3. Serialize all slots into the reusable buffer
        slots::slots_to_json_writer(&self.slot_values, &mut self.slot_json_buffer);

        // 4. Append null terminator for CStr
        self.slot_json_buffer.push(0);

        // 5. Create CStr from buffer — zero allocation
        let cstr = CStr::from_bytes_with_nul(&self.slot_json_buffer)
            .map_err(|_| Error::InvalidArgument)?;

        // 6. Generate and apply the new batch (2 FFI calls). Generation fails
        // when none of the slot ids exist in the animation: nothing to override.
        if let Ok(new_code) = animation.gen_slot(cstr) {
            animation.apply_slot(new_code).map_err(into_lottie::<R>)?;
            self.batch_slot_code = Some(new_code);
        }

        self.slots_dirty = false;
        self.updated = true;

        Ok(())
    }

    fn apply_user_transform(&mut self) -> Result<(), Error> {
        if self.animation.is_none() {
            return Ok(());
        }

        let layout_matrix = self.layout.to_transform_matrix(
            self.width as f32,
            self.height as f32,
            self.picture_width,
            self.picture_height,
        );

        let combined_matrix = multiply_matrices(&self.user_transform, &layout_matrix);

        self.get_animation_mut()?
            .set_transform(&combined_matrix)
            .map_err(into_lottie::<R>)?;

        self.updated = true;
        Ok(())
    }
}

impl<R: Renderer> LottieRenderer for LottieRendererImpl<R> {
    fn load_font(&mut self, font_name: &str, font_data: &[u8]) -> Result<(), Error> {
        R::load_font(font_name, font_data).map_err(into_lottie::<R>)
    }

    fn unload_font(&mut self, name: &str) -> Result<(), Error> {
        R::unload_font(name).map_err(into_lottie::<R>)
    }

    unsafe fn set_sw_target(
        &mut self,
        buffer: *mut [u32],
        stride: u32,
        width: u32,
        height: u32,
        color_space: ColorSpace,
    ) -> Result<(), Error> {
        self.renderer
            .set_sw_target(buffer, stride, width, height, color_space)
            .map_err(into_lottie::<R>)?;
        let changed = (self.width, self.height) != (width, height);
        self.width = width;
        self.height = height;
        if changed {
            self.resize()?;
        }
        Ok(())
    }

    fn set_gl_target(
        &mut self,
        display: &dyn GlDisplay,
        surface: &dyn GlSurface,
        context: &dyn GlContext,
        id: i32,
        width: u32,
        height: u32,
    ) -> Result<(), Error> {
        self.renderer
            .set_gl_target(display, surface, context, id, width, height)
            .map_err(into_lottie::<R>)?;
        let changed = (self.width, self.height) != (width, height);
        self.width = width;
        self.height = height;
        if changed {
            self.resize()?;
        }
        Ok(())
    }

    unsafe fn set_wg_target(
        &mut self,
        target: WgTarget,
        width: u32,
        height: u32,
    ) -> Result<(), Error> {
        if let WgTarget::Surface { device, .. } | WgTarget::Texture { device, .. } = target {
            let before = self.renderer.wg_device();
            // What is loaded has something on the last one, which cannot be moved.
            if !before.is_null() && before != device && !self.is_empty() {
                return Err(Error::InvalidArgument);
            }
        }
        // SAFETY: the caller's.
        unsafe { self.renderer.set_wg_target(target, width, height) }.map_err(into_lottie::<R>)?;
        if matches!(target, WgTarget::Window(None)) {
            return Ok(());
        }
        self.viewport = None;
        if matches!(target, WgTarget::Window(_)) {
            // Another has nothing of what was drawn.
            self.updated |= !self.is_empty();
        }
        let changed = (self.width, self.height) != (width, height);
        self.width = width;
        self.height = height;
        if changed {
            self.resize()?;
        }
        Ok(())
    }

    fn wg_device(&self) -> *mut c_void {
        self.renderer.wg_device()
    }

    fn is_lost(&self) -> bool {
        self.renderer.is_lost()
    }

    fn renew(&mut self, let_go: &mut dyn FnMut()) -> Result<(), Error> {
        let segment = self.animation.as_ref().and_then(|it| it.segment().ok());
        let (animation, background) = (&mut self.animation, &mut self.background_shape);
        #[cfg(feature = "script")]
        let overlay = &mut self.overlay;
        let mut let_go = || {
            (*animation, *background) = (None, None);
            #[cfg(feature = "script")]
            {
                *overlay = None;
            }
            let_go();
        };
        self.renderer
            .renew(&mut let_go, self.width, self.height)
            .map_err(into_lottie::<R>)?;
        if let Some([x, y, w, h]) = self.viewport {
            let _ = self.renderer.set_viewport(x, y, w, h);
        }
        let Some(loaded) = self.loaded.take() else {
            return Ok(());
        };

        let animation = self.load_animation(&loaded.data, loaded.resolver());
        self.loaded = Some(loaded);
        self.show(animation?)?;
        if let Some(animation) = &mut self.animation {
            animation.set_segment(segment);
            if let Some(quality) = self.quality {
                let _ = animation.set_quality(quality);
            }
        }
        (self.batch_slot_code, self.slots_dirty) = (None, !self.slot_values.is_empty());
        // Before a tween begins, which takes how things are in its first two updates as its start.
        self.flush_slots()?;
        // ThorVG refuses the one that it has already.
        let _ = self.set_frame(self.current_frame);

        Ok(())
    }

    fn let_go(&mut self) -> Result<(), Error> {
        self.clear()?;
        self.picture_width = 0.0;
        self.picture_height = 0.0;

        Ok(())
    }

    #[cfg(feature = "script")]
    fn unload(&mut self) -> Result<(), Error> {
        self.let_go()?;
        self.insert_background()?;
        self.updated = true;

        Ok(())
    }

    fn load_data(
        &mut self,
        data: &str,
        asset_resolver: Option<AssetResolver>,
    ) -> Result<(), Error> {
        self.clear()?;

        let default_slots = slots::extract_slots_from_animation(data);

        // Always install a resolver so unresolved images render the placeholder.
        let resolver = asset_resolver.unwrap_or_else(|| Box::new(|_: &str| None) as AssetResolver);

        // Only a window's GPU is made anew here. On the web a page does that.
        let is_kept = !cfg!(target_arch = "wasm32") && !self.renderer.wg_device().is_null();
        let (resolver, loaded) = if is_kept {
            let loaded = Loaded {
                data: data.into(),
                assets: Rc::new(RefCell::new(resolver)),
            };
            (loaded.resolver(), Some(loaded))
        } else {
            (resolver, None)
        };

        let animation = self.load_animation(data, resolver)?;
        self.show(animation)?;
        self.loaded = loaded;

        self.store_default_slots(default_slots);

        Ok(())
    }

    #[cfg(feature = "audio")]
    fn set_audio_resolver(&mut self, resolver: Option<AudioResolver>) -> Result<(), Error> {
        match self.animation.as_mut() {
            Some(a) => a.set_audio_resolver(resolver).map_err(into_lottie::<R>),
            None => Ok(()),
        }
    }

    fn picture_width(&self) -> f32 {
        self.picture_width
    }

    fn picture_height(&self) -> f32 {
        self.picture_height
    }

    fn width(&self) -> u32 {
        self.width
    }

    fn height(&self) -> u32 {
        self.height
    }

    fn background(&self) -> Rgba {
        self.background
    }

    fn total_frames(&self) -> Result<f32, Error> {
        self.get_animation()?
            .get_total_frame()
            .map_err(into_lottie::<R>)
    }

    fn duration(&self) -> Result<f32, Error> {
        self.get_animation()?
            .get_duration()
            .map_err(into_lottie::<R>)
    }

    fn current_frame(&self) -> f32 {
        self.current_frame
    }

    fn render(&mut self) -> Result<(), Error> {
        self.flush_slots()?;

        if self.updated {
            // There is none while a window is hidden. It is drawn once that is back.
            if !self.renderer.acquire() {
                return Ok(());
            }
            // Sync before update to ensure previous frame's rendering is complete
            // This is crucial for async renderers like WebGL
            self.renderer.sync().map_err(into_lottie::<R>)?;

            self.renderer.update().map_err(into_lottie::<R>)?;
            self.renderer.draw(true).map_err(into_lottie::<R>)?;
            self.renderer.sync().map_err(into_lottie::<R>)?;
            self.renderer.present();

            self.updated = false;

            return Ok(());
        }

        Err(Error::RendererError)
    }

    #[inline]
    fn set_viewport(&mut self, x: i32, y: i32, w: i32, h: i32) -> Result<(), Error> {
        self.renderer
            .set_viewport(x, y, w, h)
            .map_err(into_lottie::<R>)?;
        self.viewport = Some([x, y, w, h]);

        Ok(())
    }

    fn set_frame(&mut self, no: f32) -> Result<(), Error> {
        self.get_animation_mut()?
            .set_frame(no)
            .map_err(into_lottie::<R>)?;

        self.updated = true;

        self.current_frame = no;

        Ok(())
    }

    fn set_background(&mut self, color: Rgba) -> Result<(), Error> {
        self.background = color;

        if let Some(bg) = self.background_shape.as_mut() {
            bg.fill(color).map_err(into_lottie::<R>)?;
            self.updated = true;
        } else {
            // Background shape was skipped at load (was transparent). Now need it.
            self.insert_background()?;
        }

        Ok(())
    }

    fn set_color_slot(&mut self, slot_id: &str, slot: ColorSlot) -> Result<(), Error> {
        self.slot_values
            .insert(slot_id.to_string(), SlotType::Color(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn set_gradient_slot(&mut self, slot_id: &str, slot: GradientSlot) -> Result<(), Error> {
        self.slot_values
            .insert(slot_id.to_string(), SlotType::Gradient(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn set_image_slot(&mut self, slot_id: &str, slot: ImageSlot) -> Result<(), Error> {
        self.slot_values
            .insert(slot_id.to_string(), SlotType::Image(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn set_text_slot(&mut self, slot_id: &str, slot: TextSlot) -> Result<(), Error> {
        self.slot_values
            .insert(slot_id.to_string(), SlotType::Text(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn set_scalar_slot(&mut self, slot_id: &str, slot: ScalarSlot) -> Result<(), Error> {
        self.slot_values
            .insert(slot_id.to_string(), SlotType::Scalar(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn set_vector_slot(&mut self, slot_id: &str, slot: VectorSlot) -> Result<(), Error> {
        self.slot_values
            .insert(slot_id.to_string(), SlotType::Vector(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn set_position_slot(&mut self, slot_id: &str, slot: PositionSlot) -> Result<(), Error> {
        self.slot_values
            .insert(slot_id.to_string(), SlotType::Position(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn set_bezier_path_slot(&mut self, slot_id: &str, slot: BezierPathSlot) -> Result<(), Error> {
        if !slot.is_valid() {
            return Err(Error::InvalidSlotValue);
        }
        self.slot_values
            .insert(slot_id.to_string(), SlotType::BezierPath(slot));
        self.slots_dirty = true;
        Ok(())
    }

    fn clear_slots(&mut self) -> Result<(), Error> {
        // Delete batch code if it exists
        if let Some(old_code) = self.batch_slot_code.take() {
            let _ = self.get_animation_mut()?.del_slot(old_code);
        }
        self.slot_values.clear();

        // Immediate reset to defaults via ThorVG (0 = reset all)
        self.get_animation_mut()?
            .apply_slot(0)
            .map_err(into_lottie::<R>)?;

        self.slots_dirty = false;
        self.updated = true;
        Ok(())
    }

    fn clear_slot(&mut self, slot_id: &str) -> Result<(), Error> {
        self.slot_values.remove(slot_id);
        self.slots_dirty = true;
        Ok(())
    }

    fn set_slots(&mut self, slots: BTreeMap<String, SlotType>) -> Result<(), Error> {
        self.slot_values = slots;
        self.slots_dirty = true;
        Ok(())
    }

    fn get_slot_ids(&self) -> Vec<String> {
        self.slot_values.keys().cloned().collect()
    }

    fn get_slot_type(&self, slot_id: &str) -> String {
        self.slot_values
            .get(slot_id)
            .map(|s| slots::slot_type_name(s).to_string())
            .unwrap_or_default()
    }

    fn get_slot_str(&self, slot_id: &str) -> String {
        self.slot_values
            .get(slot_id)
            .map(slots::slot_to_json_string)
            .unwrap_or_default()
    }

    fn get_slots_str(&self) -> String {
        slots::slots_to_json_string(&self.slot_values)
    }

    fn set_slot_str(&mut self, slot_id: &str, json: &str) -> Result<(), Error> {
        let slot_type = self.get_slot_type(slot_id);
        if slot_type.is_empty() {
            return Err(Error::SlotNotFound);
        }

        match slots::parse_slot_from_json(&slot_type, json) {
            Some(slot) => {
                self.slot_values.insert(slot_id.to_string(), slot);
                self.slots_dirty = true;
                Ok(())
            }
            None => Err(Error::InvalidSlotValue),
        }
    }

    fn store_default_slots(&mut self, slots: BTreeMap<String, SlotType>) {
        self.default_slots = slots.clone();
        self.slot_values = slots;
    }

    fn default_slot(&self, slot_id: &str) -> Option<SlotType> {
        self.default_slots.get(slot_id).cloned()
    }

    fn reset_slot(&mut self, slot_id: &str) -> Result<(), Error> {
        match self.default_slots.get(slot_id).cloned() {
            Some(default_value) => {
                self.slot_values.insert(slot_id.to_string(), default_value);
                self.slots_dirty = true;
                Ok(())
            }
            None => Err(Error::SlotNotFound),
        }
    }

    fn reset_slots(&mut self) -> bool {
        self.slot_values = self.default_slots.clone();
        self.slots_dirty = true;
        true
    }

    fn set_quality(&mut self, quality: u8) -> Result<(), Error> {
        self.get_animation_mut()?
            .set_quality(quality)
            .map_err(into_lottie::<R>)?;
        self.quality = Some(quality);

        Ok(())
    }

    #[cfg(feature = "script")]
    unsafe fn set_overlay(&mut self, overlay: Option<Overlay>) -> Result<(), Error> {
        if let Some(before) = self.overlay.take() {
            self.renderer.remove(before).map_err(into_lottie::<R>)?;
        }
        self.overlay = overlay;
        let mut drawn = self.push_overlay();
        if drawn.is_ok() && self.background_shape.is_none() {
            drawn = self.insert_background();
        }
        if let Err(error) = drawn {
            // It may be gone once this returns.
            if let Some(overlay) = self.overlay.take() {
                let _ = self.renderer.remove(overlay);
            }
            return Err(error);
        }
        self.updated = true;

        Ok(())
    }

    #[cfg(feature = "script")]
    fn invalidate(&mut self) {
        self.updated = true;
    }

    fn updated(&self) -> bool {
        self.updated || (self.slots_dirty && self.animation.is_some())
    }

    fn tween_to(&mut self, to: f32) -> Result<(), Error> {
        self.get_animation_mut()?
            .tween_to(to)
            .map_err(into_lottie::<R>)
    }

    fn tween_go(&mut self, progress: f32) -> Result<(), Error> {
        self.get_animation_mut()?
            .tween_go(progress)
            .map_err(into_lottie::<R>)?;
        self.updated = true;
        Ok(())
    }

    fn sync_current_frame(&mut self, frame: f32) {
        self.current_frame = frame;
    }

    fn set_layout(&mut self, layout: &Layout) -> Result<(), Error> {
        if self.layout == *layout {
            return Ok(());
        }

        self.layout = *layout;

        if self.animation.is_some() {
            self.apply_user_transform()?;
        }

        Ok(())
    }

    fn hit_test(&self, point: Point, layer_name: &str) -> Result<bool, Error> {
        self.get_animation()?
            .hit_test(point, layer_name)
            .map_err(into_lottie::<R>)
    }

    fn get_transform(&self) -> Result<[f32; 9], Error> {
        Ok(self.user_transform)
    }

    fn set_transform(&mut self, transform: &[f32; 9]) -> Result<(), Error> {
        self.user_transform = *transform;

        if self.animation.is_some() {
            self.apply_user_transform()?;
        }

        Ok(())
    }

    // ── Markers & Segments ───────────────────────────────────────────────

    fn markers(&self) -> &[Marker] {
        static EMPTY: &[Marker] = &[];
        self.animation.as_ref().map_or(EMPTY, |a| a.markers())
    }

    fn set_segment(&mut self, segment: Option<Segment>) -> Result<(), Error> {
        if let Some(Segment { start, end }) = segment {
            if start >= end {
                return Err(Error::InvalidArgument);
            }
        }
        if let Some(a) = self.animation.as_mut() {
            a.set_segment(segment);
        }
        Ok(())
    }

    fn segment(&self) -> Result<Segment, Error> {
        self.get_animation()?.segment().map_err(into_lottie::<R>)
    }
}

pub(crate) fn multiply_matrices(a: &[f32; 9], b: &[f32; 9]) -> [f32; 9] {
    [
        a[0] * b[0] + a[1] * b[3] + a[2] * b[6], // e11
        a[0] * b[1] + a[1] * b[4] + a[2] * b[7], // e12
        a[0] * b[2] + a[1] * b[5] + a[2] * b[8], // e13
        a[3] * b[0] + a[4] * b[3] + a[5] * b[6], // e21
        a[3] * b[1] + a[4] * b[4] + a[5] * b[7], // e22
        a[3] * b[2] + a[4] * b[5] + a[5] * b[8], // e23
        a[6] * b[0] + a[7] * b[3] + a[8] * b[6], // e31
        a[6] * b[1] + a[7] * b[4] + a[8] * b[7], // e32
        a[6] * b[2] + a[7] * b[5] + a[8] * b[8], // e33
    ]
}
