//! The windows that players draw on, and the device they share.
//!
//! ThorVG has one `WGPUSurface` for as long as its canvas lives, and what is behind it comes and
//! goes: a phone takes the window away while the player goes on, and what is behind a window can be
//! lost. Only the player asks the system for the next picture of a window, see
//! [`Screen::acquire`], and draws nothing if there is none. ThorVG may ask at any other time too,
//! and then has a texture of one pixel, which it leaves alone.

use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use wgpu::rwh::{
    AndroidDisplayHandle, AndroidNdkWindowHandle, RawDisplayHandle, RawWindowHandle,
    WaylandDisplayHandle, WaylandWindowHandle, Win32WindowHandle, WindowsDisplayHandle,
    XlibDisplayHandle, XlibWindowHandle,
};

use super::h::*;
use super::native::{now, Device, Handle};
use crate::renderer::Window;

/// What all windows are drawn with. It stays when the last one goes, as the next may come soon.
static SHARED: Mutex<Option<Arc<Device>>> = Mutex::new(None);

/// Tests read what is shown.
const SEEN: wgpu::TextureUsages = if cfg!(test) {
    wgpu::TextureUsages::COPY_SRC
} else {
    wgpu::TextureUsages::empty()
};

/// What `WGPUSurface` is.
pub(crate) struct Surface {
    window: Option<Window>,
    raw: Option<wgpu::Surface<'static>>,
    /// What it is drawn on until it is shown.
    now: Option<wgpu::SurfaceTexture>,
    /// As ThorVG last had it.
    config: Option<wgpu::SurfaceConfiguration>,
    /// Whether it took that. If not, the crate panics where it is asked for a texture.
    is_ready: bool,
    /// Whether the device can show the window. If not, another has to be made.
    is_shown_by: bool,
    device: Arc<Device>,
    stand_in: wgpu::Texture,
}

/// A window with a device to draw on it.
fn open(window: Window) -> Option<(Arc<Device>, wgpu::Surface<'static>)> {
    let mut shared = SHARED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(device) = shared.as_ref().filter(|device| !device.is_lost()) {
        let raw = surface(&device.instance, window)?;
        if device.can_show(&raw) {
            return Some((device.clone(), raw));
        }
    }
    // Not with the instance there was: that may know nothing of what the system has now.
    let instance = Device::instance();
    let raw = surface(&instance, window)?;
    let device = Arc::new(Device::new(instance, Some(&raw))?);
    *shared = Some(device.clone());

    Some((device, raw))
}

fn surface(instance: &wgpu::Instance, window: Window) -> Option<wgpu::Surface<'static>> {
    let (window, display): (RawWindowHandle, RawDisplayHandle) = match window {
        #[cfg(target_vendor = "apple")]
        Window::MetalLayer(layer) => {
            let of = wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer.as_ptr());
            // SAFETY: whoever handed it over keeps it alive, and the crate does so too.
            return unsafe { instance.create_surface_unsafe(of) }.ok();
        }
        #[cfg(not(target_vendor = "apple"))]
        Window::MetalLayer(_) => return None,
        Window::Android(window) => (
            AndroidNdkWindowHandle::new(window).into(),
            AndroidDisplayHandle::new().into(),
        ),
        Window::Windows(window) => (
            Win32WindowHandle::new((window.as_ptr() as isize).try_into().ok()?).into(),
            WindowsDisplayHandle::new().into(),
        ),
        Window::Wayland { surface, display } => (
            WaylandWindowHandle::new(surface).into(),
            WaylandDisplayHandle::new(display).into(),
        ),
        Window::Xlib { window, display } => (
            XlibWindowHandle::new(window).into(),
            XlibDisplayHandle::new(Some(display), 0).into(),
        ),
    };
    let of = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(display),
        raw_window_handle: window,
    };

    // SAFETY: whoever handed it over keeps it alive until another takes its place.
    unsafe { instance.create_surface_unsafe(of) }.ok()
}

impl Surface {
    fn new(window: Window, device: Arc<Device>, raw: wgpu::Surface<'static>) -> Self {
        let stand_in = device.raw.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d::default(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: device.screen,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });

        Self {
            window: Some(window),
            raw: Some(raw),
            now: None,
            config: None,
            is_ready: false,
            is_shown_by: true,
            device,
            stand_in,
        }
    }

    /// Lets go of a texture that was never shown.
    fn let_go(&mut self) {
        let Some(texture) = self.now.take() else {
            return;
        };
        if self.device.is_lost() {
            // To give it back the crate panics now, and to show it does nothing.
            texture.present();
        }
    }

    fn configure(&mut self) {
        self.let_go();
        self.is_ready = false;
        let (Some(raw), Some(config)) = (&self.raw, &self.config) else {
            return;
        };
        if self.device.is_lost() || config.width == 0 || config.height == 0 {
            return;
        }
        let device = &self.device.raw;
        let errors = device.push_error_scope(wgpu::ErrorFilter::Validation);
        raw.configure(device, config);
        // That the GPU is gone is in no scope.
        self.is_ready = now(errors.pop()).flatten().is_none() && !self.device.is_lost();
    }

    fn acquire(&mut self) -> bool {
        use wgpu::CurrentSurfaceTexture::*;

        for _ in 0..2 {
            if self.now.is_some() {
                return true;
            }
            let Some(raw) = self.raw.as_ref().filter(|_| self.is_ready) else {
                return false;
            };
            if self.device.is_lost() {
                return false;
            }
            match raw.get_current_texture() {
                Success(it) | Suboptimal(it) => self.now = Some(it),
                Timeout | Occluded | Validation => return false,
                Outdated => self.configure(),
                Lost => {
                    self.raw = None;
                    self.raw = self
                        .window
                        .and_then(|it| surface(&self.device.instance, it));
                    self.configure();
                }
            }
        }

        self.now.is_some()
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // Before what it is of.
        self.let_go();
    }
}

/// What a player draws on. ThorVG has to let go of it first.
pub(crate) struct Screen(WGPUSurface);

impl Screen {
    pub(crate) fn new(window: Window) -> Option<Self> {
        let (device, raw) = open(window)?;

        Some(Self(WGPUSurface::new(Surface::new(window, device, raw))))
    }

    fn surface(&mut self) -> &mut Surface {
        // SAFETY: it is alive until this is dropped, and ThorVG uses it only while it is called.
        unsafe { self.0.get() }
    }

    fn seen(&self) -> &Surface {
        // SAFETY: as above, and all that changes it borrows this for that.
        unsafe { self.0.get() }
    }

    /// Has it be another window, or none. It is drawn on once ThorVG has it as its target again.
    /// False if the system does not have it.
    pub(crate) fn set_window(&mut self, window: Option<Window>) -> bool {
        let it = self.surface();
        if it.window == window {
            return true;
        }
        it.let_go();
        // A window has one of these at a time.
        (it.raw, it.is_ready, it.is_shown_by) = (None, false, true);
        it.window = window;
        let Some(window) = window else {
            return true;
        };
        it.raw = surface(&it.device.instance, window);
        let Some(raw) = &it.raw else {
            it.window = None;
            return false;
        };
        it.is_shown_by = it.device.can_show(raw);

        true
    }

    pub(crate) fn raw(&self) -> *mut c_void {
        self.0.cast()
    }

    /// The `WGPUDevice` that it is drawn on with, which is alive for as long as this.
    pub(crate) fn device(&self) -> *mut c_void {
        Arc::as_ptr(&self.seen().device).cast_mut().cast()
    }

    /// Whether all that was made with its device has to be made anew with another. Not while there is
    /// no window, as that is what a device is chosen for.
    pub(crate) fn is_lost(&self) -> bool {
        let it = self.seen();

        it.window.is_some() && (it.device.is_lost() || !it.is_shown_by)
    }

    /// Whether the window took its size.
    pub(crate) fn is_ready(&self) -> bool {
        self.seen().is_ready
    }

    /// Has the same window with a device that can draw on it, once ThorVG has it as its target
    /// again. Answers the device before, for as long as ThorVG has any of it, and none if there is
    /// no other.
    pub(crate) fn renew(&mut self) -> Option<Arc<Device>> {
        let it = self.surface();
        let window = it.window?;
        it.let_go();
        // A window has one of these at a time.
        (it.raw, it.is_ready) = (None, false);
        let (device, raw) = open(window)?;
        let before = std::mem::replace(it, Surface::new(window, device, raw));

        Some(before.device.clone())
    }

    /// Asks the system for the next picture of the window. There is none while it is hidden, or if
    /// there is no window.
    pub(crate) fn acquire(&mut self) -> bool {
        self.surface().acquire()
    }

    /// Shows what was drawn since.
    pub(crate) fn present(&mut self) {
        let it = self.surface();
        if let Some(texture) = it.now.take() {
            #[cfg(all(test, target_os = "macos"))]
            tests::see(&it.device, &texture.texture);
            texture.present();
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // SAFETY: nobody uses it again.
        unsafe { wgpuSurfaceRelease(self.0) };
    }
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceConfigure(
    it: WGPUSurface,
    of: *const WGPUSurfaceConfiguration,
) {
    // SAFETY: both are alive.
    let (surface, of) = unsafe { (it.get(), &*of) };
    let modes = surface.raw.as_ref().map(|raw| {
        let can = raw.get_capabilities(&surface.device.adapter);
        can.alpha_modes
    });
    surface.config = Some(wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::from_bits_truncate(of.usage as u32) | SEEN,
        format: surface.device.screen,
        width: of.width,
        height: of.height,
        present_mode: if of.presentMode == WGPUPresentMode_Immediate {
            wgpu::PresentMode::AutoNoVsync
        } else {
            wgpu::PresentMode::Fifo
        },
        desired_maximum_frame_latency: 2,
        alpha_mode: alpha_mode(&modes.unwrap_or_default()),
        view_formats: Vec::new(),
    });
    surface.configure();
}

/// What has the system see through a window where nothing was drawn. The colors that ThorVG draws
/// are multiplied by how opaque they are.
fn alpha_mode(can: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    use wgpu::CompositeAlphaMode::*;

    let metal = cfg!(target_vendor = "apple").then_some(PostMultiplied);
    // Metal has but one that is not opaque, which the crate calls so, and in which the system takes
    // them as they are. On Android the window itself says what it is.
    let wanted = [Some(PreMultiplied), metal, Some(Inherit)];
    let mut wanted = wanted.into_iter().flatten();

    wanted.find(|mode| can.contains(mode)).unwrap_or(Auto)
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceUnconfigure(it: WGPUSurface) {
    // SAFETY: it is alive.
    let surface = unsafe { it.get() };
    surface.config = None;
    surface.configure();
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceGetCurrentTexture(
    it: WGPUSurface,
    into: *mut WGPUSurfaceTexture,
) {
    // SAFETY: both are alive.
    let (surface, into) = unsafe { (it.get(), &mut *into) };
    let texture = match &surface.now {
        Some(now) => &now.texture,
        None => &surface.stand_in,
    };
    into.texture = WGPUTexture::new(texture.clone());
    into.status = WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal;
}

/// It is asked with an adapter, which ThorVG is not given.
#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceGetCapabilities(
    _: WGPUSurface,
    _: WGPUAdapter,
    _: *mut WGPUSurfaceCapabilities,
) -> WGPUStatus {
    WGPUStatus_Error
}

#[no_mangle]
pub unsafe extern "C" fn wgpuSurfaceCapabilitiesFreeMembers(_: WGPUSurfaceCapabilities) {}

/// These need a GPU, and draw on layers that are in no window.
#[cfg(all(test, target_os = "macos"))]
pub(crate) mod tests {
    use std::cell::{Cell, RefCell};
    use std::ffi::{c_char, CStr};
    use std::ptr::NonNull;

    use super::*;
    use crate::webgpu::native::bench::read;
    use crate::{ColorSpace, Mode, Player, Rgba};

    extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }

    struct Layer(NonNull<c_void>);

    impl Layer {
        fn new() -> Self {
            Self(NonNull::new(Self::tell(None, c"new")).unwrap())
        }

        /// What it, or its class, answers to a message without anything else.
        fn tell(it: Option<&Self>, message: &CStr) -> *mut c_void {
            type Send = unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void;
            // SAFETY: that is how it is called for one of these.
            unsafe {
                let class = objc_getClass(c"CAMetalLayer".as_ptr());
                let it = it.map_or(class, |it| it.0.as_ptr());
                let send = std::mem::transmute::<unsafe extern "C" fn(), Send>(objc_msgSend);
                send(it, sel_registerName(message.as_ptr()))
            }
        }

        fn window(&self) -> Option<Window> {
            Some(Window::MetalLayer(self.0))
        }

        fn is_opaque(&self) -> bool {
            Self::tell(Some(self), c"isOpaque") as usize & 0xFF != 0
        }
    }

    impl Drop for Layer {
        fn drop(&mut self) {
            Self::tell(Some(self), c"release");
        }
    }

    thread_local! {
        static SHOWN: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
        static COUNT: Cell<u32> = const { Cell::new(0) };
    }

    pub(super) fn see(device: &Arc<Device>, texture: &wgpu::Texture) {
        let texture = WGPUTexture::new(texture.clone());
        // SAFETY: both are alive, and nobody has the second but this.
        unsafe {
            SHOWN.set(read(Arc::as_ptr(device).cast_mut().cast(), texture));
            wgpuTextureRelease(texture);
        }
        COUNT.set(COUNT.get() + 1);
    }

    /// What a player on this thread showed last: blue first.
    pub(crate) fn shown() -> Vec<u32> {
        SHOWN.with_borrow(Clone::clone)
    }

    /// How many frames were shown since this was last asked.
    fn count() -> u32 {
        COUNT.replace(0)
    }

    /// Runs with players that each draw on a layer. One such test at a time, as all of them share
    /// the device that some have be gone.
    pub(crate) fn on_layers<const N: usize>(size: [u32; 2], run: impl FnOnce([Player; N])) {
        static ALONE: Mutex<()> = Mutex::new(());
        let _alone = ALONE.lock().unwrap_or_else(PoisonError::into_inner);
        count();
        let layers = [(); N].map(|()| Layer::new());
        run(std::array::from_fn(|at| {
            let mut player = Player::new();
            set(&mut player, Some(&layers[at]), size).unwrap();
            player
        }));
    }

    fn set(
        player: &mut Player,
        layer: Option<&Layer>,
        [w, h]: [u32; 2],
    ) -> Result<(), crate::player::Error> {
        // SAFETY: the tests drop the player first, or take the layer from it.
        unsafe { player.set_wg_target(layer.and_then(Layer::window), w, h) }
    }

    const SIDE: u32 = 64;
    const SIZE: [u32; 2] = [SIDE; 2];
    /// A square in the middle, half as wide as all, that grows darker over 100 frames.
    const SQUARE: &str = r#"{"v":"5.7.0","fr":50,"ip":0,"op":100,"w":64,"h":64,"slots":{
        "c":{"p":{"a":0,"k":[0,1,0,1]}}},"layers":[{"ty":4,"ip":0,"op":100,"st":0,"ks":{
        "o":{"a":1,"k":[{"t":0,"s":[100],"o":{"x":[0],"y":[0]},"i":{"x":[1],"y":[1]}},{"t":100,"s":[0]}]},
        "p":{"a":0,"k":[32,32]}},"shapes":[{"ty":"gr","it":[
        {"ty":"rc","p":{"a":0,"k":[0,0]},"s":{"a":0,"k":[32,32]},"r":{"a":0,"k":0}},
        {"ty":"fl","c":{"a":0,"k":[0,1,0,1],"sid":"c"},"o":{"a":0,"k":100}},
        {"ty":"tr","p":{"a":0,"k":[0,0]}}]}]}]}"#;

    /// Blue, green, red and alpha in the middle of what was shown.
    fn middle() -> [u8; 4] {
        let pixels = shown();
        let side = pixels.len().isqrt();

        pixels[side * side / 2 + side / 2].to_le_bytes()
    }

    #[test]
    fn it_is_drawn_on_a_layer_of_any_size() {
        on_layers(SIZE, |[mut player]| {
            player.load_animation_data(SQUARE).unwrap();
            count();
            player.set_frame(50.0).unwrap();
            player.tick(0.0).unwrap();
            assert_eq!((count(), shown().len()), (1, 64 * 64));
            // What is behind is seen through it, and in the corner as it is.
            let [b, g, r, a] = middle();
            assert!([b, r] == [0; 2] && g == a && a.abs_diff(128) < 4, "{g} {a}");
            assert_eq!(shown()[0], 0);
            // Nothing changed.
            assert!(!player.tick(0.0).unwrap());
            assert_eq!(count(), 0);

            let layer = Layer::new();
            for size in [SIZE, [128; 2], [32; 2]] {
                set(&mut player, Some(&layer), size).unwrap();
                assert!(player.tick(0.0).unwrap());
                assert_eq!((count(), middle()), (1, [b, g, r, a]));
                assert_eq!(shown().len(), (size[0] * size[1]) as usize);
            }
            assert!(!layer.is_opaque());
            drop(player);
        });
    }

    #[test]
    fn a_size_that_no_window_has_is_refused() {
        on_layers(SIZE, |[mut player]| {
            player.load_animation_data(SQUARE).unwrap();
            let layer = Layer::new();
            for size in [[0, SIDE], [SIDE, 0], [1 << 20, SIDE]] {
                assert!(set(&mut player, Some(&layer), size).is_err());
                player.set_frame(20.0).unwrap();
                player.set_frame(50.0).unwrap();
                let _ = player.tick(0.0);
            }
            count();
            set(&mut player, Some(&layer), SIZE).unwrap();
            player.tick(0.0).unwrap();
            assert_eq!(count(), 1);
            assert!(middle()[3].abs_diff(128) < 4);
            drop(player);
        });

        let mut player = Player::new();
        player
            .set_sw_target(SIDE, SIDE, ColorSpace::ABGR8888)
            .unwrap();
        assert!(set(&mut player, Some(&Layer::new()), SIZE).is_err());
    }

    /// As on a phone, which takes the window away when the app is.
    #[test]
    fn it_goes_on_without_a_window() {
        on_layers(SIZE, |[mut player, mut other]| {
            player.load_animation_data(SQUARE).unwrap();
            player.set_loop(true);
            player.play().unwrap();
            player.tick(200.0).unwrap();
            count();
            set(&mut player, None, [0; 2]).unwrap();
            set(&mut player, None, [0; 2]).unwrap();
            while player.poll_event().is_some() {}
            for _ in 0..3 {
                assert!(!player.tick(100.0).unwrap());
            }
            while let Some(event) = player.poll_event() {
                assert!(!matches!(event, crate::PlayerEvent::Render { .. }));
            }
            assert_eq!((count(), player.current_frame().round()), (0, 25.0));
            player.pause().unwrap();
            let layer = Layer::new();
            set(&mut player, Some(&layer), [128; 2]).unwrap();
            // Though it is paused.
            assert!(player.tick(0.0).unwrap());
            assert_eq!((count(), shown().len()), (1, 128 * 128));
            assert!(middle()[3].abs_diff(191) < 4);

            // The GPU may be gone before there is a window again.
            set(&mut player, None, [0; 2]).unwrap();
            player.lose_gpu();
            player.tick(0.0).unwrap();
            set(&mut player, Some(&layer), SIZE).unwrap();
            assert!(player.tick(0.0).unwrap());
            assert_eq!((count(), shown().len()), (1, 64 * 64));
            assert!(middle()[3].abs_diff(191) < 4);

            // One that never had anything.
            set(&mut other, None, [0; 2]).unwrap();
            assert!(!other.tick(1.0).unwrap());
            drop((player, other));
        });
    }

    #[test]
    fn all_is_there_again_after_the_gpu_was_gone() {
        on_layers(SIZE, |[mut player, mut other]| {
            for player in [&mut player, &mut other] {
                player.set_viewport(0, 0, 48, 64).unwrap();
                player.load_animation_data(SQUARE).unwrap();
                player.set_background(Rgba::new(0, 0, 255, 255)).unwrap();
                player.set_mode(Mode::Reverse);
                player.set_loop(true);
                let segment = crate::Segment {
                    start: 10.0,
                    end: 60.0,
                };
                player.set_segment(Some(segment)).unwrap();
                let red = crate::ColorSlot::new([1.0, 0.0, 0.0]);
                player.set_color_slot("c", red).unwrap();
                player.play().unwrap();
                player.set_frame(50.0).unwrap();
                player.tick(0.0).unwrap();
            }
            while player.poll_event().is_some() {}
            let before = shown();
            let [b, g, r, a] = middle();
            assert!(r.abs_diff(128) < 4 && b.abs_diff(128) < 4 && [g, a] == [0, 255]);
            count();

            player.lose_gpu();
            for player in [&mut player, &mut other] {
                assert!(player.tick(0.0).unwrap());
                assert_eq!(count(), 1);
                assert!(shown() == before);
                assert_eq!(player.current_frame(), 50.0);
                assert_eq!(player.segment().unwrap().end, 60.0);
                assert_eq!(player.status(), crate::Status::Playing);
                player.tick(200.0).unwrap();
                assert_eq!((count(), player.current_frame()), (1, 40.0));
            }
            // An app is told of the frames, and not that anything was loaded.
            while let Some(event) = player.poll_event() {
                assert!(!matches!(event, crate::PlayerEvent::Load));
            }

            // In the middle of a tween.
            other.tween(10.0, 100.0, [0.0, 0.0, 1.0, 1.0]).unwrap();
            other.tick(50.0).unwrap();
            let before = shown();
            other.lose_gpu();
            other.tick(0.0).unwrap();
            assert!(shown() == before);
            other.tick(60.0).unwrap();
            assert_eq!(other.current_frame(), 10.0);
            drop((player, other));
        });
    }

    #[test]
    fn a_gpu_that_goes_while_a_frame_is_drawn_ends_nothing() {
        on_layers(SIZE, |[]: [Player; 0]| {
            let layer = Layer::new();
            for is_given_back in [false, true] {
                let mut screen = Screen::new(layer.window().unwrap()).unwrap();
                let mut of: WGPUSurfaceConfiguration = unsafe { std::mem::zeroed() };
                of.usage = WGPUTextureUsage_RenderAttachment;
                (of.width, of.height) = (SIDE, SIDE);
                // SAFETY: all of it is alive.
                unsafe {
                    wgpuSurfaceConfigure(screen.raw().cast(), &of);
                    assert!(screen.is_ready() && screen.acquire() && screen.acquire());
                    crate::webgpu::native::bench::lose(screen.device().cast());
                }
                assert!(screen.is_lost());
                if is_given_back {
                    assert!(screen.renew().is_some());
                    assert!(!screen.is_lost());
                }
            }
        });
    }
}
