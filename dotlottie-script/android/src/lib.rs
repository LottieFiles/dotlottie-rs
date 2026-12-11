//! A full-screen Android app around scripted .lottie files.
//!
//! The files are the assets under `games`. The app gives the one playing a
//! canvas, the time and the touches; everything on screen is the file's own
//! script. With more than one game, the asset `menu.lottie` is shown first:
//! it is told `games:<name>,<name>` and answers `open:<name>`, and the back
//! button returns to it.

use android_activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent, WindowManagerFlags};
use dotlottie_rs::script::{PointerKind, ScriptEvent};
use dotlottie_rs::{ColorSpace, GlContext, GlDisplay, GlSurface, Player};
use ndk::hardware_buffer_format::HardwareBufferFormat;
use ndk::native_window::NativeWindow;
use std::cell::Cell;
use std::ffi::{c_char, c_long, c_void, CStr, CString};
use std::ptr::null_mut;
use std::time::{Duration, Instant};

/// The canvas's short side is no longer than this, and the canvas is
/// stretched over the window: by the display when it was drawn in software,
/// by the GPU when the GPU drew it.
const MAX_SHORT_SIDE: i32 = 720;
const REPORT_EVERY: u32 = 120;

fn log(text: &str) {
    if let Ok(text) = CString::new(text) {
        unsafe { ndk_sys::__android_log_write(4, c"dotlottie".as_ptr(), text.as_ptr()) };
    }
}

/// A word set with `adb shell setprop debug.dotlottie.<name> <word>`, to
/// try the app another way without building it again.
fn word(name: &str) -> Option<String> {
    extern "C" {
        fn __system_property_get(name: *const c_char, value: *mut c_char) -> i32;
    }
    let name = CString::new(format!("debug.dotlottie.{name}")).ok()?;
    let mut value = [0 as c_char; 92];
    unsafe { __system_property_get(name.as_ptr(), value.as_mut_ptr()) };
    let value = unsafe { CStr::from_ptr(value.as_ptr()) }
        .to_str()
        .ok()?
        .trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// A number set the same way.
fn setting(name: &str) -> Option<i32> {
    word(name)?.parse().ok()
}

#[link(name = "EGL")]
extern "C" {
    fn eglGetDisplay(native: *mut c_void) -> *mut c_void;
    fn eglInitialize(display: *mut c_void, major: *mut i32, minor: *mut i32) -> u32;
    fn eglChooseConfig(
        display: *mut c_void,
        wanted: *const i32,
        configs: *mut *mut c_void,
        room: i32,
        found: *mut i32,
    ) -> u32;
    fn eglCreateContext(
        display: *mut c_void,
        config: *mut c_void,
        shared: *mut c_void,
        wanted: *const i32,
    ) -> *mut c_void;
    fn eglCreateWindowSurface(
        display: *mut c_void,
        config: *mut c_void,
        window: *mut c_void,
        wanted: *const i32,
    ) -> *mut c_void;
    fn eglMakeCurrent(
        display: *mut c_void,
        draw: *mut c_void,
        read: *mut c_void,
        context: *mut c_void,
    ) -> u32;
    fn eglSwapBuffers(display: *mut c_void, surface: *mut c_void) -> u32;
    fn eglSwapInterval(display: *mut c_void, interval: i32) -> u32;
    fn eglGetError() -> i32;
    fn eglDestroySurface(display: *mut c_void, surface: *mut c_void) -> u32;
    fn eglGetProcAddress(name: *const c_char) -> *mut c_void;
}

/// The OpenGL calls the shell makes itself, asked of EGL by name: the
/// renderer keeps variables under these names, so they cannot be linked.
struct Gl {
    finish: unsafe extern "C" fn(),
    gen_framebuffers: unsafe extern "C" fn(i32, *mut u32),
    delete_framebuffers: unsafe extern "C" fn(i32, *const u32),
    bind_framebuffer: unsafe extern "C" fn(u32, u32),
    gen_textures: unsafe extern "C" fn(i32, *mut u32),
    delete_textures: unsafe extern "C" fn(i32, *const u32),
    bind_texture: unsafe extern "C" fn(u32, u32),
    tex_storage: unsafe extern "C" fn(u32, i32, u32, i32, i32),
    framebuffer_texture: unsafe extern "C" fn(u32, u32, u32, u32, i32),
    blit_framebuffer: unsafe extern "C" fn(i32, i32, i32, i32, i32, i32, i32, i32, u32, u32),
}

impl Gl {
    fn load() -> Option<Self> {
        /// `F` is the type of the function of that name.
        unsafe fn find<F>(name: &CStr) -> Option<F> {
            let found = eglGetProcAddress(name.as_ptr());
            (!found.is_null()).then(|| std::mem::transmute_copy::<*mut c_void, F>(&found))
        }
        unsafe {
            Some(Self {
                finish: find(c"glFinish")?,
                gen_framebuffers: find(c"glGenFramebuffers")?,
                delete_framebuffers: find(c"glDeleteFramebuffers")?,
                bind_framebuffer: find(c"glBindFramebuffer")?,
                gen_textures: find(c"glGenTextures")?,
                delete_textures: find(c"glDeleteTextures")?,
                bind_texture: find(c"glBindTexture")?,
                tex_storage: find(c"glTexStorage2D")?,
                framebuffer_texture: find(c"glFramebufferTexture2D")?,
                blit_framebuffer: find(c"glBlitFramebuffer")?,
            })
        }
    }
}

const GL_TEXTURE_2D: u32 = 0x0DE1;
const GL_RGBA8: u32 = 0x8058;
const GL_FRAMEBUFFER: u32 = 0x8D40;
const GL_READ_FRAMEBUFFER: u32 = 0x8CA8;
const GL_DRAW_FRAMEBUFFER: u32 = 0x8CA9;
const GL_COLOR_ATTACHMENT0: u32 = 0x8CE0;
const GL_COLOR_BUFFER_BIT: u32 = 0x4000;
const GL_LINEAR: u32 = 0x2601;

const EGL_NONE: i32 = 0x3038;

/// A display, a surface or a context of EGL.
struct Handle(*mut c_void);

macro_rules! handle {
    ($($kind:ident)*) => {$(
        impl $kind for Handle {
            fn as_ptr(&self) -> *mut c_void {
                self.0
            }

            unsafe fn from_ptr(ptr: *mut c_void) -> Self {
                Self(ptr)
            }
        }
    )*};
}

handle!(GlDisplay GlSurface GlContext);

/// OpenGL ES 3 on the window.
struct Gpu {
    display: Handle,
    config: *mut c_void,
    context: Handle,
    /// Null while there is no window.
    surface: Handle,
    /// What is drawn into when the canvas is smaller than the window, to
    /// be stretched over it: a framebuffer and its texture, or zeros.
    frame: (u32, u32),
    canvas: (i32, i32),
    window: (i32, i32),
    gl: Gl,
}

impl Gpu {
    fn new() -> Option<Self> {
        // Colour sizes, then EGL_RENDERABLE_TYPE = EGL_OPENGL_ES3_BIT and
        // EGL_SURFACE_TYPE = EGL_WINDOW_BIT.
        let wanted = [
            0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3040, 0x40, 0x3033, 4, EGL_NONE,
        ];
        // EGL_CONTEXT_CLIENT_VERSION.
        let version = [0x3098, 3, EGL_NONE];
        unsafe {
            let display = eglGetDisplay(null_mut());
            if display.is_null() || eglInitialize(display, null_mut(), null_mut()) == 0 {
                return None;
            }
            let (mut config, mut found) = (null_mut(), 0);
            if eglChooseConfig(display, wanted.as_ptr(), &mut config, 1, &mut found) == 0
                || found == 0
            {
                return None;
            }
            let context = eglCreateContext(display, config, null_mut(), version.as_ptr());
            let gl = Gl::load()?;
            (!context.is_null()).then_some(Self {
                gl,
                display: Handle(display),
                config,
                context: Handle(context),
                surface: Handle(null_mut()),
                frame: (0, 0),
                canvas: (0, 0),
                window: (0, 0),
            })
        }
    }

    fn attach(&mut self, window: &NativeWindow) -> Option<()> {
        self.detach();
        let none = [EGL_NONE];
        unsafe {
            let surface = eglCreateWindowSurface(
                self.display.0,
                self.config,
                window.ptr().as_ptr().cast(),
                none.as_ptr(),
            );
            if surface.is_null()
                || eglMakeCurrent(self.display.0, surface, surface, self.context.0) == 0
            {
                return None;
            }
            eglSwapInterval(self.display.0, 1);
            self.surface = Handle(surface);
        }
        Some(())
    }

    /// What the player is to draw into for a canvas of that size: the
    /// window, or a smaller picture to stretch over it.
    fn target(&mut self, canvas: (i32, i32), window: (i32, i32)) -> i32 {
        (self.canvas, self.window) = (canvas, window);
        if canvas == window {
            return 0;
        }
        let (mut frame, mut texture) = (0, 0);
        let gl = &self.gl;
        unsafe {
            (gl.gen_textures)(1, &mut texture);
            (gl.bind_texture)(GL_TEXTURE_2D, texture);
            (gl.tex_storage)(GL_TEXTURE_2D, 1, GL_RGBA8, canvas.0, canvas.1);
            (gl.gen_framebuffers)(1, &mut frame);
            (gl.bind_framebuffer)(GL_FRAMEBUFFER, frame);
            (gl.framebuffer_texture)(
                GL_FRAMEBUFFER,
                GL_COLOR_ATTACHMENT0,
                GL_TEXTURE_2D,
                texture,
                0,
            );
            (gl.bind_framebuffer)(GL_FRAMEBUFFER, 0);
        }
        self.frame = (frame, texture);
        frame as i32
    }

    fn detach(&mut self) {
        if self.surface.0.is_null() {
            return;
        }
        unsafe {
            if self.frame.0 != 0 {
                (self.gl.delete_framebuffers)(1, &self.frame.0);
                (self.gl.delete_textures)(1, &self.frame.1);
                self.frame = (0, 0);
            }
            eglMakeCurrent(self.display.0, null_mut(), null_mut(), null_mut());
            eglDestroySurface(self.display.0, self.surface.0);
        }
        self.surface = Handle(null_mut());
    }

    fn show(&self) {
        unsafe {
            if self.frame.0 != 0 {
                (self.gl.bind_framebuffer)(GL_READ_FRAMEBUFFER, self.frame.0);
                (self.gl.bind_framebuffer)(GL_DRAW_FRAMEBUFFER, 0);
                (self.gl.blit_framebuffer)(
                    0,
                    0,
                    self.canvas.0,
                    self.canvas.1,
                    0,
                    0,
                    self.window.0,
                    self.window.1,
                    GL_COLOR_BUFFER_BIT,
                    GL_LINEAR,
                );
            }
            if eglSwapBuffers(self.display.0, self.surface.0) == 0 {
                log(&format!("swap failed: {:#x}", eglGetError()));
            }
        }
    }
}

struct Canvas {
    /// Empty when the GPU draws.
    pixels: Vec<u32>,
    width: i32,
    height: i32,
    /// Canvas pixels for each pixel of the window.
    scale: f32,
}

impl Canvas {
    /// Sizes the canvas for `window` and points the player at it.
    fn fit(window: &NativeWindow, player: &mut Player, gpu: Option<&mut Gpu>) -> Option<Self> {
        let (wide, tall) = (window.width(), window.height());
        if wide <= 0 || tall <= 0 {
            return None;
        }
        let limit = setting("side").filter(|&side| side > 0);
        let limit = limit.unwrap_or(MAX_SHORT_SIDE) as f32;
        let scale = (limit / wide.min(tall) as f32).min(1.0);
        let width = (wide as f32 * scale).round() as i32;
        let height = (tall as f32 * scale).round() as i32;
        let (w, h) = (width as u32, height as u32);
        let mut pixels = Vec::new();
        if let Some(gpu) = gpu {
            gpu.attach(window)?;
            let frame = gpu.target((width, height), (wide, tall));
            player
                .set_gl_target(&gpu.display, &gpu.surface, &gpu.context, frame, w, h)
                .ok()?;
        } else {
            window
                .set_buffers_geometry(width, height, Some(HardwareBufferFormat::R8G8B8X8_UNORM))
                .ok()?;
            pixels = vec![0u32; (width * height) as usize];
            player
                .set_sw_target(&mut pixels, w, w, h, ColorSpace::ABGR8888)
                .ok()?;
        }
        Some(Self {
            pixels,
            width,
            height,
            scale,
        })
    }

    fn show(&self, window: &NativeWindow) {
        let Ok(mut frame) = window.lock(None) else {
            return;
        };
        let rows = (frame.height() as i32).min(self.height) as usize;
        let columns = (frame.width() as i32).min(self.width) as usize;
        let stride = frame.stride();
        let out = frame.bits().cast::<u32>();
        for row in 0..rows {
            let line = &self.pixels[row * self.width as usize..][..columns];
            unsafe { std::ptr::copy_nonoverlapping(line.as_ptr(), out.add(row * stride), columns) };
        }
    }
}

/// Turns the screen the way a stage of that shape fills it.
fn turn(app: &AndroidApp, is_wide: bool) {
    // ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE and _SENSOR_PORTRAIT.
    let way = jni_sys::jvalue {
        i: if is_wide { 6 } else { 7 },
    };
    let vm = app.vm_as_ptr().cast::<jni_sys::JavaVM>();
    let activity = app.activity_as_ptr().cast();
    unsafe {
        let mut env = null_mut();
        let Some(attach) = (**vm).AttachCurrentThread else {
            return;
        };
        if attach(vm, &mut env, null_mut()) != 0 {
            return;
        }
        let env = env.cast::<jni_sys::JNIEnv>();
        let calls = &**env;
        let (Some(class_of), Some(method_of), Some(call), Some(forget)) = (
            calls.GetObjectClass,
            calls.GetMethodID,
            calls.CallVoidMethodA,
            calls.ExceptionClear,
        ) else {
            return;
        };
        let class = class_of(env, activity);
        let method = method_of(
            env,
            class,
            c"setRequestedOrientation".as_ptr(),
            c"(I)V".as_ptr(),
        );
        if !method.is_null() {
            call(env, activity, method, &way);
        }
        forget(env);
    }
}

/// The games among the assets, by name.
fn games(app: &AndroidApp) -> Vec<String> {
    let Some(folder) = app.asset_manager().open_dir(c"games") else {
        return Vec::new();
    };
    let mut names: Vec<String> = folder
        .filter_map(|file| Some(file.to_str().ok()?.strip_suffix(".lottie")?.to_owned()))
        .collect();
    names.sort();
    names
}

/// Opens a game, or the menu when given none, and turns the screen for it.
fn start(app: &AndroidApp, player: &mut Player, game: Option<&str>, names: &[String]) {
    let path = match game {
        Some(name) => format!("games/{name}.lottie"),
        None => "menu.lottie".to_owned(),
    };
    let file = CString::new(path.as_str()).ok().and_then(|path| {
        let mut asset = app.asset_manager().open(&path)?;
        asset.buffer().ok().map(<[u8]>::to_vec)
    });
    let is_loaded = file.is_some_and(|file| player.load_dotlottie_data(&file).is_ok());
    if !is_loaded || !player.script_is_loaded() {
        log(&format!("{path} did not load, or has no script to run"));
        return;
    }
    log(&format!("playing {path}"));
    if game.is_none() {
        player.script_send(&format!("games:{}", names.join(",")));
    }
    // To hold a game that has one at a steady load, for measuring.
    if let Some(stress) = setting("stress").filter(|&stress| stress > 0) {
        player.script_send(&format!("stress:{stress}"));
    }
    let size = player.animation_size();
    turn(app, size[0] > size[1]);
}

/// The display is about to show a frame: `due` is the `Cell` to say so in.
unsafe extern "C" fn frame_due(_time: c_long, due: *mut c_void) {
    (*due.cast::<Cell<bool>>()).set(true);
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    app.set_window_flags(
        WindowManagerFlags::KEEP_SCREEN_ON | WindowManagerFlags::FULLSCREEN,
        WindowManagerFlags::empty(),
    );
    let names = games(&app);
    if names.is_empty() {
        log("no games among the assets");
        return;
    }
    // The one game there is, or the menu.
    let home = (names.len() == 1).then(|| names[0].clone());
    // `setprop debug.dotlottie.open <game>` starts in a game.
    let mut playing = word("open")
        .filter(|game| names.contains(game))
        .or_else(|| home.clone());
    let mut wanted: Option<Option<String>> = None;

    let mut player = Player::new();
    let mut gpu = (setting("gl") == Some(1)).then(Gpu::new).flatten();
    log(if gpu.is_some() {
        "drawing with OpenGL ES"
    } else {
        "drawing in software"
    });
    let mut window: Option<NativeWindow> = None;
    let mut canvas: Option<Canvas> = None;
    let (mut loaded, mut awake, mut open, mut refit) = (false, true, true, false);
    // A swap does not wait for the display on every phone, so the display
    // is asked when it wants each frame.
    let choreographer = unsafe { ndk_sys::AChoreographer_getInstance() };
    let (due, mut asked) = (Cell::new(true), false);
    let mut last = Instant::now();
    // The GPU works after the calls return. To time all of a frame, wait
    // for it: `setprop debug.dotlottie.finish 1`.
    let finishes = gpu.is_some() && setting("finish") == Some(1);
    let (mut frames, mut since) = (0u32, Instant::now());
    let (mut work, mut shown, mut script) = (Duration::ZERO, Duration::ZERO, 0u64);

    while open {
        let wait = if !(awake && window.is_some()) {
            250
        } else if due.get() {
            0
        } else {
            if !asked {
                asked = true;
                let due = std::ptr::from_ref(&due).cast_mut().cast();
                unsafe {
                    ndk_sys::AChoreographer_postFrameCallback(choreographer, Some(frame_due), due);
                }
            }
            100
        };
        app.poll_events(Some(Duration::from_millis(wait)), |event| {
            let PollEvent::Main(event) = event else {
                return;
            };
            match event {
                MainEvent::InitWindow { .. } => {
                    window = app.native_window();
                    refit = true;
                }
                MainEvent::TerminateWindow { .. } => {
                    window = None;
                    canvas = None;
                    if let Some(gpu) = gpu.as_mut() {
                        gpu.detach();
                    }
                }
                MainEvent::WindowResized { .. } | MainEvent::ConfigChanged { .. } => refit = true,
                MainEvent::Resume { .. } | MainEvent::GainedFocus => {
                    awake = true;
                    last = Instant::now();
                    player.script_send("resume");
                }
                MainEvent::Pause | MainEvent::LostFocus => {
                    awake = false;
                    player.script_send("pause");
                }
                MainEvent::Destroy => open = false,
                _ => {}
            }
        });

        let scale = canvas.as_ref().map_or(1.0, |canvas| canvas.scale);
        if let Ok(mut events) = app.input_events_iter() {
            while events.next(|event| {
                let motion = match event {
                    InputEvent::MotionEvent(motion) => motion,
                    // Back leaves a game for the menu, and the menu for home.
                    InputEvent::KeyEvent(key)
                        if key.key_code() == Keycode::Back && playing != home =>
                    {
                        if key.action() == KeyAction::Up {
                            wanted = Some(home.clone());
                        }
                        return InputStatus::Handled;
                    }
                    _ => return InputStatus::Unhandled,
                };
                let kind = match motion.action() {
                    MotionAction::Down | MotionAction::PointerDown => PointerKind::Down,
                    MotionAction::Move => PointerKind::Move,
                    MotionAction::Up | MotionAction::PointerUp | MotionAction::Cancel => {
                        PointerKind::Up
                    }
                    _ => return InputStatus::Unhandled,
                };
                // A move reports every finger; the rest are about one.
                let one = (kind != PointerKind::Move).then(|| motion.pointer_index());
                for (index, pointer) in motion.pointers().enumerate() {
                    if one.is_none_or(|one| one == index) {
                        let (x, y) = (pointer.x() * scale, pointer.y() * scale);
                        player.script_pointer(kind, x, y, pointer.pointer_id() as u32);
                    }
                }
                InputStatus::Handled
            }) {}
        }

        let Some(window) = window.as_ref().filter(|_| awake) else {
            continue;
        };
        if !due.get() {
            continue;
        }
        due.set(false);
        asked = false;
        if refit || canvas.is_none() {
            refit = false;
            canvas = Canvas::fit(window, &mut player, gpu.as_mut());
            if canvas.is_some() && !loaded {
                loaded = true;
                wanted = Some(playing.clone());
            }
        }
        if let Some(game) = wanted.take().filter(|_| loaded) {
            start(&app, &mut player, game.as_deref(), &names);
            playing = game;
            last = Instant::now();
        }
        let Some(canvas) = canvas.as_ref() else {
            continue;
        };

        let now = Instant::now();
        let elapsed = (now - last).as_secs_f32() * 1000.0;
        last = now;
        let _ = player.tick(elapsed.min(100.0));
        if let (true, Some(gpu)) = (finishes, gpu.as_ref()) {
            unsafe { (gpu.gl.finish)() };
        }
        let drawn = Instant::now();
        match gpu.as_ref() {
            Some(gpu) => gpu.show(),
            None => canvas.show(window),
        }
        work += drawn - now;
        shown += drawn.elapsed();
        script += player.script_work();

        while let Some(event) = player.script_poll_event() {
            match event {
                ScriptEvent::Message(text) => {
                    log(&format!("message: {text}"));
                    let game = text.strip_prefix("open:").filter(|_| playing.is_none());
                    if let Some(game) = game.filter(|game| names.iter().any(|name| name == game)) {
                        wanted = Some(Some(game.to_owned()));
                    }
                }
                ScriptEvent::Log(text) => log(&format!("script: {text}")),
                ScriptEvent::Stopped(error) => log(&format!("the script stopped: {error:?}")),
                _ => {}
            }
        }
        frames += 1;
        if frames == REPORT_EVERY {
            let each = since.elapsed().as_secs_f32() * 1000.0 / frames as f32;
            let drawn = work.as_secs_f32() * 1000.0 / frames as f32;
            let presented = shown.as_secs_f32() * 1000.0 / frames as f32;
            let scripted = script / u64::from(frames) / 1000;
            log(&format!(
                "{:.1} fps, {drawn:.2} ms to update and draw {}x{}, {presented:.2} ms to show it, \
                 {scripted}k of script work a frame",
                1000.0 / each,
                canvas.width,
                canvas.height
            ));
            // A game that wants to can show how it is doing.
            player.script_send(&format!(
                "perf:{:.0} fps   {drawn:.1} ms a frame   {scripted}k of script work",
                1000.0 / each
            ));
            (frames, since) = (0, Instant::now());
            (work, shown, script) = (Duration::ZERO, Duration::ZERO, 0);
        }
    }
}
