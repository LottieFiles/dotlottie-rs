#![allow(clippy::missing_safety_doc)]

use std::ffi::{c_char, CStr};
#[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
use std::ptr::NonNull;
use std::slice;

use crate::player::Error as PlayerError;
use crate::renderer::{
    BezierPath, BezierPathSlot, ColorSlot, ColorValue, GlContext, GlDisplay, GlSurface, ImageSlot,
    PositionSlot, ScalarSlot, ScalarValue, TextDocument, TextSlot, VectorSlot,
};
use crate::{Layout, Mode, Player, Rgba, Segment, Status};

use crate::ColorSpace;

use types::*;

pub mod types;

/// Wrapper for a raw GL display pointer (e.g. EGLDisplay, HDC). Pass null for platforms
/// that do not require a display handle (e.g., macOS CGL).
struct RawGlDisplay(*mut std::ffi::c_void);

impl GlDisplay for RawGlDisplay {
    fn as_ptr(&self) -> *mut std::ffi::c_void {
        self.0
    }

    unsafe fn from_ptr(ptr: *mut std::ffi::c_void) -> Self {
        Self(ptr)
    }
}

/// Wrapper for a raw GL surface pointer (e.g. EGLSurface). Pass null for platforms
/// that do not require a surface handle (e.g., macOS CGL).
struct RawGlSurface(*mut std::ffi::c_void);

impl GlSurface for RawGlSurface {
    fn as_ptr(&self) -> *mut std::ffi::c_void {
        self.0
    }

    unsafe fn from_ptr(ptr: *mut std::ffi::c_void) -> Self {
        Self(ptr)
    }
}

/// Wrapper for raw OpenGL context pointer that implements GlContext trait
struct RawGlContext(*mut std::ffi::c_void);

impl GlContext for RawGlContext {
    fn as_ptr(&self) -> *mut std::ffi::c_void {
        self.0
    }

    unsafe fn from_ptr(ptr: *mut std::ffi::c_void) -> Self {
        Self(ptr)
    }
}

// Helper macro for Player operations - wraps every C API call to check
// if the dotlottie player pointer is valid or not, and converts the body's
// return value to DotLottieResult
macro_rules! exec_dotlottie_player_op {
    ($ptr:expr, |$player:ident| $body:expr) => {{
        match $ptr.as_mut() {
            Some($player) => DotLottieResult::from($body),
            _ => DotLottieResult::InvalidParameter,
        }
    }};
}

// Helper macro for StateMachineEngine operations
#[cfg(feature = "state-machines")]
macro_rules! exec_state_machine_op {
    ($ptr:expr, |$sm:ident| $body:expr) => {{
        match $ptr.as_mut() {
            Some(wrapper) => {
                let $sm = &mut wrapper.inner;
                DotLottieResult::from($body)
            }
            _ => DotLottieResult::InvalidParameter,
        }
    }};
}

unsafe fn write_c_string(
    bytes: &[u8],
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    let size = bytes.len() + 1;

    if !size_out.is_null() {
        *size_out = size;
    }
    if buffer.is_null() {
        return DotLottieResult::Success;
    }
    if capacity < size {
        return DotLottieResult::BufferTooSmall;
    }

    std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer as *mut u8, bytes.len());
    *buffer.add(bytes.len()) = 0;

    DotLottieResult::Success
}

/// Set how many worker threads the rendering engine uses. The engine is shared
/// by every player in the process, so call this before creating the first one.
/// `0`, the default, renders on the calling thread.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InsufficientCondition` if players exist and run on a
///   different count
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_threads(threads: u32) -> DotLottieResult {
    crate::set_threads(threads).into()
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_new_player() -> *mut Player {
    let dotlottie_player = Box::new(Player::new());
    Box::into_raw(dotlottie_player)
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_load_font(
    name: *const c_char,
    data: *const u8,
    size: usize,
) -> DotLottieResult {
    if name.is_null() || data.is_null() || size == 0 {
        return DotLottieResult::InvalidParameter;
    }
    let name = match CStr::from_ptr(name).to_str() {
        Ok(s) => s,
        Err(_) => return DotLottieResult::InvalidParameter,
    };
    let data = slice::from_raw_parts(data, size);
    Player::load_font(name, data).into()
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_unload_font(name: *const c_char) -> DotLottieResult {
    if name.is_null() {
        return DotLottieResult::InvalidParameter;
    }
    let name = match CStr::from_ptr(name).to_str() {
        Ok(s) => s,
        Err(_) => return DotLottieResult::InvalidParameter,
    };
    Player::unload_font(name).into()
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_destroy(ptr: *mut Player) -> DotLottieResult {
    if ptr.is_null() {
        return DotLottieResult::InvalidParameter;
    }

    // Reconstruct the Box from raw pointer and drop it (frees memory)
    let _ = Box::from_raw(ptr);
    DotLottieResult::Success
}

/// Load an animation from Lottie JSON.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidAnimation` if the data is not Lottie JSON the renderer can load
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL
#[no_mangle]
pub unsafe extern "C" fn dotlottie_load_animation_data(
    ptr: *mut Player,
    animation_data: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if animation_data.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let data = CStr::from_ptr(animation_data).to_string_lossy();
        dotlottie_player.load_animation_data(&data)
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_load_animation_path(
    ptr: *mut Player,
    animation_path: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if animation_path.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let path = CStr::from_ptr(animation_path);
        dotlottie_player.load_animation_path(path)
    })
}

/// Load another animation of the loaded .lottie archive by its id.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InsufficientCondition` if no .lottie archive is loaded
/// - `DotLottieResult::AnimationNotFound` if the archive has no animation with that id
/// - `DotLottieResult::InvalidAnimation` if the animation is not Lottie JSON the renderer can load
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL
/// - `DotLottieResult::FeatureNotEnabled` if built without the `dotlottie` feature
#[cfg_attr(not(feature = "dotlottie"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_load_animation(
    ptr: *mut Player,
    animation_id: *const c_char,
) -> DotLottieResult {
    #[cfg(not(feature = "dotlottie"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "dotlottie")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if animation_id.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let id = CStr::from_ptr(animation_id);
            dotlottie_player.load_animation(id)
        })
    }
}

/// Load a .lottie archive and what its manifest says starts with it: an animation, a
/// script over it, or a script alone. That a script failed is not an error here:
/// `dotlottie_get_script_error` has the reason. `dotlottie_set_autoplay_scripts` has none
/// start.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidArchive` if the data is not a readable .lottie archive
/// - `DotLottieResult::ManifestNotAvailable` if the archive has no manifest
/// - `DotLottieResult::AnimationNotFound` if the manifest's animation is not in the archive
/// - `DotLottieResult::InvalidAnimation` if the animation is not Lottie JSON the renderer can load
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL or the size is 0
/// - `DotLottieResult::FeatureNotEnabled` if built without the `dotlottie` feature
#[cfg_attr(not(feature = "dotlottie"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_load_dotlottie_data(
    ptr: *mut Player,
    file_data: *const c_char,
    file_size: usize,
) -> DotLottieResult {
    #[cfg(not(feature = "dotlottie"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "dotlottie")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if file_data.is_null() || file_size == 0 {
                return DotLottieResult::InvalidParameter;
            }
            let file_slice = slice::from_raw_parts(file_data as *const u8, file_size);
            dotlottie_player.load_dotlottie_data(file_slice)
        })
    }
}

/// Start a script of the .lottie that is loaded, by its id. Its stage is as large as the
/// manifest says, or else as the animation that is loaded. It takes the place of the
/// script before it, and runs in each `dotlottie_tick` until other content is loaded. It
/// goes on when `dotlottie_load_animation` loads another animation of the file.
///
/// A render target must be set. If this fails, or a script is stopped later,
/// `dotlottie_get_script_error` has the reason.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::ScriptNotFound` if the .lottie has no script with that id, or if
///   none is loaded
/// - `DotLottieResult::InvalidScript` if it is no script this player can run, if its
///   stage has no size, or if its `init` failed
/// - `DotLottieResult::SimdUnsupported` if it was built with SIMD and this player's
///   engine has none
/// - `DotLottieResult::InsufficientCondition` if no render target is set
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` or the
///   `dotlottie` feature
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_load_script(
    ptr: *mut Player,
    script_id: *const c_char,
) -> DotLottieResult {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if script_id.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            match dotlottie_player.load_script(CStr::from_ptr(script_id)) {
                Ok(()) => DotLottieResult::Success,
                Err(error) => error.into(),
            }
        })
    }
}

/// Have the scripts of all players run their jobs on at most `count` threads, with the one that
/// a player is on, and their workers on one less, but at least on one. Unless this is called it
/// is as many as there are cores, up to 8.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if `count` is 0
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` feature
#[no_mangle]
pub extern "C" fn dotlottie_set_script_threads(count: u32) -> DotLottieResult {
    if count == 0 {
        return DotLottieResult::InvalidParameter;
    }
    #[cfg(not(feature = "script"))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(feature = "script")]
    {
        crate::set_script_threads(count);
        DotLottieResult::Success
    }
}

/// Set whether a .lottie that is loaded from now on starts the script that its manifest
/// says starts with it. It does unless told not to. `dotlottie_load_script` and
/// `dotlottie_load_script_data` start one either way.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if the player pointer is NULL
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` or the
///   `dotlottie` feature
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_autoplay_scripts(
    ptr: *mut Player,
    autoplay: bool,
) -> DotLottieResult {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            dotlottie_player.set_autoplay_scripts(autoplay);
            DotLottieResult::Success
        })
    }
}

/// Returns whether a .lottie starts its script when it is loaded.
///
/// # Returns
/// true if it does, false otherwise, if the pointer is invalid, or if built without the
/// `script` or the `dotlottie` feature
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_autoplay_scripts(ptr: *mut Player) -> bool {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        false
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        ptr.as_ref().is_some_and(Player::autoplay_scripts)
    }
}

/// Load a script, a WebAssembly module built against `wit/script.wit`, and run its
/// `init`. What it composes is drawn over the animation, if one is loaded, on a stage
/// of `width` by `height` that is laid out as an animation of that size is. It takes
/// the place of the script before it, and runs in each `dotlottie_tick` until it is
/// unloaded.
///
/// A render target must be set. The data is not used after this returns. If this fails,
/// or a script is stopped later, `dotlottie_get_script_error` has the reason.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidScript` if it is no script this player can run, if the
///   stage has no size, or if its `init` failed
/// - `DotLottieResult::SimdUnsupported` if it was built with SIMD and this player's
///   engine has none
/// - `DotLottieResult::InsufficientCondition` if no render target is set
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL or the size is 0
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` feature
#[cfg_attr(not(feature = "script"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_load_script_data(
    ptr: *mut Player,
    data: *const u8,
    size: usize,
    width: f32,
    height: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "script"))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(feature = "script")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if data.is_null() || size == 0 {
                return DotLottieResult::InvalidParameter;
            }
            let wasm = slice::from_raw_parts(data, size);
            match dotlottie_player.load_script_data(wasm, width, height) {
                Ok(()) => DotLottieResult::Success,
                Err(error) => error.into(),
            }
        })
    }
}

/// Whether a .lottie has shaders, which its scripts draw with on the GPU. Ask before a render
/// target is set, as a player stays with the kind it was first given, and only one that draws with
/// WebGPU has shaders: see `dotlottie_set_wg_target`.
///
/// # Safety
/// `data` points to `size` bytes.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_has_shaders(data: *const u8, size: usize) -> bool {
    #[cfg(not(feature = "script-gpu"))]
    {
        let _ = (data, size);
        false
    }
    #[cfg(feature = "script-gpu")]
    {
        !data.is_null() && crate::dotlottie::has_shaders(slice::from_raw_parts(data, size))
    }
}

/// Hand the script what happened since the last `dotlottie_tick`, for its next `update`:
/// pointers, keys, text and scrolling, in order. It may be called any number of times
/// between two ticks. Without a script that asks for input this does nothing.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `events`: The events, the oldest first. They are not used after this returns
/// - `count`: How many there are
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL, or if an event is of no
///   kind there is or has a number that is not finite. The others are still handed over
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` feature
#[cfg_attr(not(feature = "script"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_script_device_event(
    ptr: *mut Player,
    events: *const DotLottieInputEvent,
    count: usize,
) -> DotLottieResult {
    #[cfg(not(feature = "script"))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(feature = "script")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if count == 0 {
                return DotLottieResult::Success;
            }
            if events.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let mut result = DotLottieResult::Success;
            for event in slice::from_raw_parts(events, count) {
                if dotlottie_player
                    .script_device_event(&(*event).into())
                    .is_err()
                {
                    result = DotLottieResult::InvalidParameter;
                }
            }
            result
        })
    }
}

/// Set one of the inputs that the manifest lists for the script, or fire it. The script has
/// it in its next `update`, which is in the next `dotlottie_tick`.
///
/// Without a script it is kept for the next that starts, which has it from its start on: set
/// what a script is to start with before the file is loaded, or before `dotlottie_load_script`.
/// An input that the next one does not have is then ignored.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `id`: The input's id, null-terminated
/// - `value`: What it is to be. It is copied
///
/// # Example
/// ```c
/// DotLottieScriptInput value = { .kind = DotLottieScriptInputKind_Number, .data.number = 200 };
/// dotlottie_set_script_input(player, "speed", &value);
/// ```
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL, a number is not finite or a text
///   is not UTF-8. While a script runs, also if that has no such input or one of another kind,
///   if it is `readonly`, or if the texts and lists of all inputs come to more than 16 MiB
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` or `dotlottie` feature
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_script_input(
    ptr: *mut Player,
    id: *const c_char,
    value: *const DotLottieScriptInput,
) -> DotLottieResult {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            let value = value.as_ref().and_then(|value| value.read());
            let (Some(value), false) = (value, id.is_null()) else {
                return DotLottieResult::InvalidParameter;
            };
            dotlottie_player
                .set_script_input(CStr::from_ptr(id), value)
                .map_or_else(DotLottieResult::from, |()| DotLottieResult::Success)
        })
    }
}

/// Get where an input of the script that runs is in its list, to set many of them each frame
/// without having them looked up by their ids.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `id`: The input's id, null-terminated
/// - `index`: Pointer to receive the index
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL, or if no script runs that has it
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` or `dotlottie` feature
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_script_input_index(
    ptr: *mut Player,
    id: *const c_char,
    index: *mut u32,
) -> DotLottieResult {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if id.is_null() || index.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            match dotlottie_player.script_input_index(CStr::from_ptr(id)) {
                Some(found) => {
                    *index = found;
                    DotLottieResult::Success
                }
                None => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// The same as `dotlottie_set_script_input`, by the index of the input. It needs a script that
/// runs.
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_script_input_at(
    ptr: *mut Player,
    index: u32,
    value: *const DotLottieScriptInput,
) -> DotLottieResult {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            match value.as_ref().and_then(|value| value.read()) {
                Some(value) => dotlottie_player
                    .set_script_input_at(index, value)
                    .map_or_else(DotLottieResult::from, |()| DotLottieResult::Success),
                None => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Get what an input of the script that runs is now, whoever set it. Of a trigger that is how
/// often the script fired it since that was last polled.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `id`: The input's id, null-terminated
/// - `value`: Pointer to receive it. A text or a list that it points to is there until an input
///   is set, the player ticks or the script ends
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is NULL, or if no script runs that has it
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` or `dotlottie` feature
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_script_input(
    ptr: *mut Player,
    id: *const c_char,
    value: *mut DotLottieScriptInput,
) -> DotLottieResult {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if id.is_null() || value.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            match dotlottie_player.script_input(CStr::from_ptr(id)) {
                Some(found) => {
                    value.write(found.into());
                    DotLottieResult::Success
                }
                None => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Poll for the next input that the script has set or fired. Call it after each
/// `dotlottie_tick` until it returns 0.
///
/// One that was set many times is there once, as it is by then. Triggers come last, so that all
/// that was set along with them is known.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `id`: Pointer to receive the input's id, null-terminated, which is there until the script
///   ends
/// - `value`: Pointer to receive what it is, or how often it was fired. A text or a list that it
///   points to is there until an input is set, the player ticks or the script ends
///
/// # Returns
/// 1 if there was one, 0 if there is none, or -1 if a pointer is NULL or if built without the
/// `script` or `dotlottie` feature
#[cfg_attr(
    not(all(feature = "script", feature = "dotlottie")),
    allow(unused_variables)
)]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_poll_script_input(
    ptr: *mut Player,
    id: *mut *const c_char,
    value: *mut DotLottieScriptInput,
) -> i32 {
    #[cfg(not(all(feature = "script", feature = "dotlottie")))]
    {
        -1
    }
    #[cfg(all(feature = "script", feature = "dotlottie"))]
    {
        let Some(player) = ptr.as_mut() else {
            return -1;
        };
        if id.is_null() || value.is_null() {
            return -1;
        }
        match player.poll_script_input() {
            Some((of, found)) => {
                id.write(of.as_ptr());
                value.write(found.into());
                1
            }
            None => 0,
        }
    }
}

/// Get the next line that a script logged, for who builds it. Call this after each
/// `dotlottie_tick`, and after a script is loaded, until there is none.
///
/// The last 256 lines are kept, also when the script failed or was unloaded.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `line`: Pointer to receive the line, null-terminated, which is there until this is called
///   again or the player is destroyed
///
/// # Returns
/// 1 if there was one, 0 if there is none, or -1 if a pointer is NULL or if built without the
/// `script` feature
#[cfg_attr(not(feature = "script"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_poll_script_log(
    ptr: *mut Player,
    line: *mut *const c_char,
) -> i32 {
    #[cfg(not(feature = "script"))]
    {
        -1
    }
    #[cfg(feature = "script")]
    {
        let Some(player) = ptr.as_mut() else {
            return -1;
        };
        if line.is_null() {
            return -1;
        }
        match player.poll_script_log() {
            Some(found) => {
                line.write(found.as_ptr());
                1
            }
            None => 0,
        }
    }
}

/// Have the scripts that are loaded from now on start their random numbers from `seed`, so as
/// to have the same run again. Without this it is another number for each.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if the player pointer is NULL
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` feature
#[cfg_attr(not(feature = "script"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_script_seed(ptr: *mut Player, seed: u32) -> DotLottieResult {
    #[cfg(not(feature = "script"))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(feature = "script")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            dotlottie_player.set_script_seed(seed);
            DotLottieResult::Success
        })
    }
}

/// Stop the script, if there is one, and clear what it drew.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if the player pointer is NULL
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` feature
#[cfg_attr(not(feature = "script"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_unload_script(ptr: *mut Player) -> DotLottieResult {
    #[cfg(not(feature = "script"))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(feature = "script")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            dotlottie_player.unload_script();
            DotLottieResult::Success
        })
    }
}

/// Returns whether there is a script, which draws in each `dotlottie_tick` also when no
/// animation plays: go on calling that while there is. It is until it is unloaded, or is
/// stopped as it fails.
///
/// # Returns
/// true if there is one, false otherwise, if the pointer is invalid, or if built without
/// the `script` feature
#[cfg_attr(not(feature = "script"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_is_script_running(ptr: *mut Player) -> bool {
    #[cfg(not(feature = "script"))]
    {
        false
    }
    #[cfg(feature = "script")]
    {
        ptr.as_ref().is_some_and(Player::is_script_running)
    }
}

/// Why the last script was not loaded, or was stopped, for a developer to read. The
/// animation plays on.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `buffer`: Buffer to store the reason, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::InvalidParameter` if nothing went wrong or player pointer is invalid
/// - `DotLottieResult::FeatureNotEnabled` if built without the `script` feature
#[cfg_attr(not(feature = "script"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_script_error(
    ptr: *mut Player,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "script"))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(feature = "script")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            match dotlottie_player.script_error() {
                Some(error) => {
                    write_c_string(error.to_string().as_bytes(), buffer, capacity, size_out)
                }
                None => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Set a resolver for assets outside the dotLottie container (remote URLs,
/// external paths). Called synchronously when ThorVG first needs the asset;
/// takes effect on the next load. Pass a NULL `resolver` to clear. Pass a
/// `finalizer` to free the resolver's buffer after it has been copied, or NULL
/// if the buffer is static.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_asset_resolver(
    ptr: *mut Player,
    resolver: DotLottieAssetResolver,
    finalizer: DotLottieAssetResolverFinalizer,
    user_data: *mut std::ffi::c_void,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        let Some(resolver) = resolver else {
            dotlottie_player.clear_asset_resolver();
            return DotLottieResult::Success;
        };
        dotlottie_player.set_asset_resolver(move |src: &str| {
            let csrc = std::ffi::CString::new(src).ok()?;
            let mut data: *const u8 = std::ptr::null();
            let mut size: usize = 0;
            let ok = unsafe { resolver(csrc.as_ptr(), &mut data, &mut size, user_data) };
            if !ok || data.is_null() || size == 0 {
                return None;
            }
            let bytes = unsafe { slice::from_raw_parts(data, size) }.to_vec();
            if let Some(finalizer) = finalizer {
                unsafe { finalizer(data, size, user_data) };
            }
            Some(bytes)
        });
        DotLottieResult::Success
    })
}

/// Get the manifest as a JSON string.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `buffer`: Buffer to store the JSON, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::ManifestNotAvailable` if no manifest is available
/// - `DotLottieResult::InvalidParameter` if ptr is invalid
/// - `DotLottieResult::FeatureNotEnabled` if built without the `dotlottie` feature
/// - `DotLottieResult::Error` if the manifest cannot be serialized to JSON
#[cfg_attr(not(feature = "dotlottie"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_manifest(
    ptr: *mut Player,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "dotlottie"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "dotlottie")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            match dotlottie_player.manifest() {
                Some(manifest) => {
                    write_c_string(manifest.to_json().as_bytes(), buffer, capacity, size_out)
                }
                None => DotLottieResult::ManifestNotAvailable,
            }
        })
    }
}

// ============================================================================
// INDIVIDUAL CONFIG SETTERS
// ============================================================================

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_mode(ptr: *mut Player, mode: Mode) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_mode(mode);
        DotLottieResult::Success
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_speed(ptr: *mut Player, speed: f32) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_speed(speed);
        DotLottieResult::Success
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_loop(
    ptr: *mut Player,
    loop_animation: bool,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_loop(loop_animation);
        DotLottieResult::Success
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_loop_count(
    ptr: *mut Player,
    loop_count: u32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_loop_count(loop_count);
        DotLottieResult::Success
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_autoplay(
    ptr: *mut Player,
    autoplay: bool,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_autoplay(autoplay);
        DotLottieResult::Success
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_use_frame_interpolation(
    ptr: *mut Player,
    enabled: bool,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_use_frame_interpolation(enabled);
        DotLottieResult::Success
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_background(
    ptr: *mut Player,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_background(Rgba::new(r, g, b, a))
    })
}

/// Sets the playback segment for the animation.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `segment`: Pointer to an array of 2 floats [start_frame, end_frame], or NULL to clear
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if the player pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_segment(
    ptr: *mut Player,
    segment: *const [f32; 2],
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        let segment_opt = if segment.is_null() {
            None
        } else {
            let [start, end] = *segment;
            Some(Segment { start, end })
        };
        dotlottie_player.set_segment(segment_opt)
    })
}

/// Sets the active marker for the animation.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `marker`: Pointer to a null-terminated C string with the marker name, or NULL to clear
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if the player pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_marker(
    ptr: *mut Player,
    marker: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        let marker_cstr = if marker.is_null() {
            None
        } else {
            Some(CStr::from_ptr(marker))
        };
        dotlottie_player.set_marker(marker_cstr);
        DotLottieResult::Success
    })
}

/// Sets the layout configuration for the animation.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `layout`: Layout configuration (fit mode and alignment)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if the player pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_layout(ptr: *mut Player, layout: Layout) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_layout(layout)
    })
}

// ============================================================================
// INDIVIDUAL CONFIG GETTERS
// ============================================================================

/// Returns the current playback mode.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
///
/// # Returns
/// The current Mode, or Mode::Forward if the pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_mode(ptr: *mut Player) -> Mode {
    match ptr.as_mut() {
        Some(p) => p.mode(),
        _ => Mode::Forward,
    }
}

/// Returns the current playback speed.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
///
/// # Returns
/// The current speed multiplier, or 1.0 if the pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_speed(ptr: *mut Player) -> f32 {
    match ptr.as_mut() {
        Some(p) => p.speed(),
        _ => 1.0,
    }
}

/// Returns whether looping is enabled.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
///
/// # Returns
/// true if looping is enabled, false otherwise or if the pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_loop(ptr: *mut Player) -> bool {
    match ptr.as_mut() {
        Some(p) => p.loop_animation(),
        _ => false,
    }
}

/// Returns the configured loop count (0 = infinite).
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
///
/// # Returns
/// The configured loop count, or 0 if the pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_loop_count(ptr: *mut Player) -> u32 {
    match ptr.as_mut() {
        Some(p) => p.loop_count(),
        _ => 0,
    }
}

/// Returns whether autoplay is enabled.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
///
/// # Returns
/// true if autoplay is enabled, false otherwise or if the pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_autoplay(ptr: *mut Player) -> bool {
    match ptr.as_mut() {
        Some(p) => p.autoplay(),
        _ => false,
    }
}

/// Returns whether frame interpolation is enabled.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
///
/// # Returns
/// true if frame interpolation is enabled, false otherwise or if the pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_use_frame_interpolation(ptr: *mut Player) -> bool {
    match ptr.as_mut() {
        Some(p) => p.use_frame_interpolation(),
        _ => false,
    }
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_background(
    ptr: *mut Player,
    r: *mut u8,
    g: *mut u8,
    b: *mut u8,
    a: *mut u8,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if r.is_null() || g.is_null() || b.is_null() || a.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let bg = dotlottie_player.background();
        *r = bg.r;
        *g = bg.g;
        *b = bg.b;
        *a = bg.a;
        DotLottieResult::Success
    })
}

/// Returns the current segment.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `result`: Pointer to a [f32; 2] array to store [start_frame, end_frame]
///
/// # Returns
/// - `DotLottieResult::Success` if segment exists and was copied
/// - `DotLottieResult::InvalidParameter` if pointers are invalid or no segment is set
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_segment(
    ptr: *mut Player,
    result: *mut [f32; 2],
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if result.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        match dotlottie_player.segment() {
            Ok(Segment { start, end }) => {
                *result = [start, end];
                DotLottieResult::Success
            }
            Err(_) => DotLottieResult::InvalidParameter,
        }
    })
}

/// Returns the current marker name.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `buffer`: Buffer to store the marker name, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Usage
/// ```c
/// char name[64];
/// size_t size;
/// if (dotlottie_get_active_marker(player, name, sizeof name, &size) == BufferTooSmall) {
///     char* buf = malloc(size);
///     dotlottie_get_active_marker(player, buf, size, NULL);
/// }
/// ```
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::InvalidParameter` if no marker is set or player pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_active_marker(
    ptr: *mut Player,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        match dotlottie_player.active_marker() {
            Some(marker) => write_c_string(marker.to_bytes(), buffer, capacity, size_out),
            None => DotLottieResult::InvalidParameter,
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_layout(
    ptr: *mut Player,
    result: *mut Layout,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if result.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        *result = dotlottie_player.layout();
        DotLottieResult::Success
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_total_frames(
    ptr: *mut Player,
    result: *mut f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if !result.is_null() {
            *result = dotlottie_player.total_frames();
            DotLottieResult::Success
        } else {
            DotLottieResult::InvalidParameter
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_duration(
    ptr: *mut Player,
    result: *mut f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if !result.is_null() {
            *result = dotlottie_player.duration();
            DotLottieResult::Success
        } else {
            DotLottieResult::InvalidParameter
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_current_frame(
    ptr: *mut Player,
    result: *mut f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if !result.is_null() {
            *result = dotlottie_player.current_frame();
            DotLottieResult::Success
        } else {
            DotLottieResult::InvalidParameter
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_current_loop_count(
    ptr: *mut Player,
    result: *mut u32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if !result.is_null() {
            *result = dotlottie_player.current_loop_count();
            DotLottieResult::Success
        } else {
            DotLottieResult::InvalidParameter
        }
    })
}

/// Returns the current status (Idle, Playing, Paused, Stopped, or Tweening).
/// Returns Idle if the pointer is invalid.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_status(ptr: *mut Player) -> Status {
    match ptr.as_mut() {
        Some(p) => p.status(),
        _ => Status::Idle,
    }
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_play(ptr: *mut Player) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.play())
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_pause(ptr: *mut Player) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.pause())
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_stop(ptr: *mut Player) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.stop())
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_audio_volume(
    ptr: *mut Player,
    volume: f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        #[cfg(feature = "audio")]
        {
            dotlottie_player.set_audio_volume(volume);
            DotLottieResult::Success
        }
        #[cfg(not(feature = "audio"))]
        {
            let _ = (dotlottie_player, volume);
            DotLottieResult::FeatureNotEnabled
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_audio_volume(
    ptr: *mut Player,
    result: *mut f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if result.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        #[cfg(feature = "audio")]
        {
            *result = dotlottie_player.audio_volume();
            DotLottieResult::Success
        }
        #[cfg(not(feature = "audio"))]
        {
            let _ = dotlottie_player;
            DotLottieResult::FeatureNotEnabled
        }
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_frame(ptr: *mut Player, no: f32) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.set_frame(no))
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_render(ptr: *mut Player) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.render())
}

/// Advance the animation by `dt` seconds and render if the frame changed.
///
/// If `rendered` is non-null, writes `true` when a new frame was rendered
/// and `false` when the frame was unchanged.
///
/// Example of the usage
/// ```c
///     double last = get_time_ms();
///     bool rendered;
///     while(true) {
///       double now = get_time_ms();
///       float dt = (float)(now - last);
///       last = now;
///       dotlottie_tick(player, dt, &rendered);
///       if (rendered) display(buffer, width, height);
///     }
/// ```
#[no_mangle]
pub unsafe extern "C" fn dotlottie_tick(
    ptr: *mut Player,
    dt: f32,
    rendered: *mut bool,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.tick(dt).map(
        |did_render| {
            if !rendered.is_null() {
                *rendered = did_render;
            }
        }
    ))
}

/// Returns whether the animation has completed playback.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_is_complete(ptr: *mut Player) -> bool {
    match ptr.as_mut() {
        Some(p) => p.is_complete(),
        _ => false,
    }
}

/// Sets the software rendering target.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `buffer`: Pointer to the first pixel of the target (must hold at least
///   stride * (height - 1) + width pixels)
/// - `stride`: Number of pixels between the start of consecutive rows. Pass
///   `width` unless the target is a region of a wider buffer
/// - `width`: Width of the target in pixels
/// - `height`: Height of the target in pixels
/// - `color_space`: Color space for the buffer
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if width exceeds stride or pointer is invalid
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_sw_target(
    ptr: *mut Player,
    buffer: *mut u32,
    stride: u32,
    width: u32,
    height: u32,
    color_space: ColorSpace,
) -> DotLottieResult {
    let Some(len) = crate::renderer::sw_target_len(stride, width, height) else {
        return DotLottieResult::InvalidParameter;
    };
    if buffer.is_null() {
        return DotLottieResult::InvalidParameter;
    }
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        let buffer = std::ptr::slice_from_raw_parts_mut(buffer, len);
        dotlottie_player.set_sw_target_raw(buffer, stride, width, height, color_space)
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_gl_target(
    ptr: *mut Player,
    display: *mut std::ffi::c_void,
    surface: *mut std::ffi::c_void,
    context: *mut std::ffi::c_void,
    id: i32,
    width: u32,
    height: u32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        let gl_display = RawGlDisplay(display);
        let gl_surface = RawGlSurface(surface);
        let gl_context = RawGlContext(context);
        dotlottie_player.set_gl_target(&gl_display, &gl_surface, &gl_context, id, width, height)
    })
}

/// Draws on a window with WebGPU from now on, at this size in pixels. Set it again when the size
/// changes.
///
/// A NULL `window` lets go of the last one, whatever the kind and the size: call this before it
/// ends, as when a phone puts the app away. All that is loaded stays, and is drawn on the next one.
///
/// The player finds the GPU itself, and all players share it. When that is lost, the next
/// `dotlottie_tick` goes on with another, and a script starts anew with the inputs it had. Of a
/// window that is hidden nothing is drawn, and what changed is drawn once it is back.
///
/// `display` is what the kind has with its window, or NULL if it has nothing.
///
/// # Safety
/// What both point to stays alive until another window is set, or NULL, or until the player is
/// destroyed.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if the player pointer is NULL, or if `display` is and the
///   kind has one
/// - `DotLottieResult::Error` if no GPU can draw on it at that size, or if the player already draws
///   in another way than with WebGPU
/// - `DotLottieResult::FeatureNotEnabled` if built without the `tvg-wg` feature
#[cfg_attr(not(feature = "tvg-wg"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_wg_target(
    ptr: *mut Player,
    kind: DotLottieWindowKind,
    window: *mut std::ffi::c_void,
    display: *mut std::ffi::c_void,
    width: u32,
    height: u32,
) -> DotLottieResult {
    #[cfg(not(all(feature = "tvg-wg", not(target_arch = "wasm32"))))]
    {
        DotLottieResult::FeatureNotEnabled
    }
    #[cfg(all(feature = "tvg-wg", not(target_arch = "wasm32")))]
    {
        use crate::Window;
        use DotLottieWindowKind as Kind;

        let window = match (kind, NonNull::new(window), NonNull::new(display)) {
            (_, None, _) => None,
            (Kind::MetalLayer, Some(layer), _) => Some(Window::MetalLayer(layer)),
            (Kind::Android, Some(window), _) => Some(Window::Android(window)),
            (Kind::Windows, Some(window), _) => Some(Window::Windows(window)),
            (Kind::Wayland, Some(surface), Some(display)) => {
                Some(Window::Wayland { surface, display })
            }
            (Kind::Xlib, Some(window), Some(display)) => Some(Window::Xlib {
                window: window.as_ptr() as std::ffi::c_ulong,
                display,
            }),
            (Kind::Wayland | Kind::Xlib, Some(_), None) => {
                return DotLottieResult::InvalidParameter;
            }
        };
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            dotlottie_player.set_wg_target(window, width, height)
        })
    }
}

#[cfg_attr(not(feature = "theming"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_theme(
    ptr: *mut Player,
    theme_id: *const c_char,
) -> DotLottieResult {
    #[cfg(not(feature = "theming"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "theming")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if theme_id.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let id = CStr::from_ptr(theme_id);
            dotlottie_player.set_theme(id)
        })
    }
}

#[cfg_attr(not(feature = "theming"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_reset_theme(ptr: *mut Player) -> DotLottieResult {
    #[cfg(not(feature = "theming"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "theming")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.reset_theme())
    }
}

/// Sets the theme using raw theme data.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `theme_data`: Null-terminated C string containing the theme JSON data
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::FeatureNotEnabled` if built without the `theming` feature
/// - `DotLottieResult::InvalidParameter` if the data is invalid or pointer is invalid
#[cfg_attr(not(feature = "theming"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_theme_data(
    ptr: *mut Player,
    theme_data: *const c_char,
) -> DotLottieResult {
    #[cfg(not(feature = "theming"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "theming")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            if theme_data.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let data = CStr::from_ptr(theme_data);
            dotlottie_player.set_theme_data(data)
        })
    }
}

// ============================================================================
// SLOTS C API
// Functions for manipulating animation slots
// ============================================================================

/// Set slots using a JSON string
///
/// This is the most flexible way to set slots, supporting all slot types
/// including complex gradients and animated keyframes.
///
/// # Example JSON format
/// ```json
/// {
///     "color_slot_id": {"p": {"a": 0, "k": [1.0, 0.0, 0.0]}},
///     "text_slot_id": {"p": {"k": [{"t": 0, "s": {"t": "Hello"}}]}}
/// }
/// ```
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_slots_str(
    ptr: *mut Player,
    slots_json: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slots_json.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let json = CStr::from_ptr(slots_json);
        match json.to_str() {
            Ok(json_str) => dotlottie_player.set_slots_str(json_str),
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Clear all slots
#[no_mangle]
pub unsafe extern "C" fn dotlottie_clear_slots(ptr: *mut Player) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| dotlottie_player.clear_slots())
}

/// Clear a specific slot by ID
#[no_mangle]
pub unsafe extern "C" fn dotlottie_clear_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => dotlottie_player.clear_slot(id_str),
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Set a color slot with RGB values (0.0 to 1.0)
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_color_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
    r: f32,
    g: f32,
    b: f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => {
                let slot = ColorSlot::static_value(ColorValue([r, g, b]));
                dotlottie_player.set_color_slot(id_str, slot)
            }
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Set a scalar slot with a single float value
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_scalar_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
    value: f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => {
                let slot = ScalarSlot::static_value(ScalarValue(value));
                dotlottie_player.set_scalar_slot(id_str, slot)
            }
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Set a text slot with a text string
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_text_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
    text: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() || text.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        let text_cstr = CStr::from_ptr(text);
        match (id.to_str(), text_cstr.to_str()) {
            (Ok(id_str), Ok(text_str)) => {
                let slot = TextSlot::with_document(TextDocument::new(text_str.to_string()));
                dotlottie_player.set_text_slot(id_str, slot)
            }
            _ => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Set a 2D vector slot
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_vector_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
    x: f32,
    y: f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => {
                let slot = VectorSlot::static_value([x, y]);
                dotlottie_player.set_vector_slot(id_str, slot)
            }
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Set a 2D position slot
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_position_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
    x: f32,
    y: f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => {
                let slot = PositionSlot::static_value([x, y]);
                dotlottie_player.set_position_slot(id_str, slot)
            }
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Set an image slot from a source string (a `data:` URI, an `http(s)://` URL,
/// or a file in the package `i/` folder referenced by name).
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_image_slot_src(
    ptr: *mut Player,
    slot_id: *const c_char,
    src: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() || src.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        let src_cstr = CStr::from_ptr(src);
        match (id.to_str(), src_cstr.to_str()) {
            (Ok(id_str), Ok(src_str)) => {
                let slot = ImageSlot::from_src(src_str.to_string());
                dotlottie_player.set_image_slot(id_str, slot)
            }
            _ => Err(PlayerError::InvalidParameter),
        }
    })
}

unsafe fn points_from_raw(data: *const f32, count: usize) -> Option<Vec<[f32; 2]>> {
    let len = count.checked_mul(2)?;
    let (points, _) = slice::from_raw_parts(data, len).as_chunks::<2>();
    Some(points.to_vec())
}

/// Set a bezier path slot. `vertices`, `in_tangents` and
/// `out_tangents` each hold `count` interleaved `x, y` pairs. Tangents are
/// relative to their vertex; pass NULL for zero tangents.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_bezier_path_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
    vertices: *const f32,
    in_tangents: *const f32,
    out_tangents: *const f32,
    count: usize,
    closed: bool,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() || vertices.is_null() || count == 0 {
            return DotLottieResult::InvalidParameter;
        }
        let tangents = |data: *const f32| {
            if data.is_null() {
                Some(vec![[0.0, 0.0]; count])
            } else {
                points_from_raw(data, count)
            }
        };
        let path = match (
            points_from_raw(vertices, count),
            tangents(in_tangents),
            tangents(out_tangents),
        ) {
            (Some(vertices), Some(in_tangents), Some(out_tangents)) => BezierPath {
                in_tangents,
                out_tangents,
                vertices,
                closed,
            },
            _ => return DotLottieResult::InvalidParameter,
        };
        match CStr::from_ptr(slot_id).to_str() {
            Ok(id_str) => dotlottie_player.set_bezier_path_slot(id_str, BezierPathSlot::new(path)),
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

// ============================================================================
// SLOT GETTERS / RESET C API
// ============================================================================

/// Returns the number of slot IDs in the current animation.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_slot_ids_count(
    ptr: *mut Player,
    count: *mut u32,
) -> DotLottieResult {
    if ptr.is_null() || count.is_null() {
        return DotLottieResult::InvalidParameter;
    }
    let player = &*ptr;
    *count = player.get_slot_ids().len() as u32;
    DotLottieResult::Success
}

/// Returns a slot ID by index.
///
/// Call `dotlottie_get_slot_ids_count` first to know how many IDs exist.
/// `capacity` is the size of `buffer` in bytes. Pass `buffer = NULL` to query the
/// required size via `size_out`; a buffer that is too small returns `BufferTooSmall`.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_slot_id(
    ptr: *mut Player,
    index: u32,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    if ptr.is_null() {
        return DotLottieResult::InvalidParameter;
    }
    let player = &*ptr;
    let ids = player.get_slot_ids();
    let idx = index as usize;
    if idx >= ids.len() {
        return DotLottieResult::InvalidParameter;
    }

    write_c_string(ids[idx].as_bytes(), buffer, capacity, size_out)
}

/// Returns the type name of a slot (e.g., "color", "scalar", "text").
///
/// `capacity` is the size of `buffer` in bytes. Pass `buffer = NULL` to query the
/// required size via `size_out`; a buffer that is too small returns `BufferTooSmall`.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_slot_type(
    ptr: *mut Player,
    slot_id: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => {
                let type_name = dotlottie_player.get_slot_type(id_str);
                write_c_string(type_name.as_bytes(), buffer, capacity, size_out)
            }
            Err(_) => DotLottieResult::InvalidParameter,
        }
    })
}

/// Returns a slot value as a JSON string.
///
/// `capacity` is the size of `buffer` in bytes. Pass `buffer = NULL` to query the
/// required size via `size_out`; a buffer that is too small returns `BufferTooSmall`.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_slot_str(
    ptr: *mut Player,
    slot_id: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => {
                let json = dotlottie_player.get_slot_str(id_str);
                write_c_string(json.as_bytes(), buffer, capacity, size_out)
            }
            Err(_) => DotLottieResult::InvalidParameter,
        }
    })
}

/// Returns all slots as a JSON string.
///
/// `capacity` is the size of `buffer` in bytes. Pass `buffer = NULL` to query the
/// required size via `size_out`; a buffer that is too small returns `BufferTooSmall`.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_slots_str(
    ptr: *mut Player,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        let json = dotlottie_player.get_slots_str();
        write_c_string(json.as_bytes(), buffer, capacity, size_out)
    })
}

/// Set a slot value from a JSON string.
///
/// The slot must already exist (i.e., its ID must be in the current slot values).
/// The JSON should match the format for the slot's type.
#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_slot_str(
    ptr: *mut Player,
    slot_id: *const c_char,
    json: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() || json.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        let json_cstr = CStr::from_ptr(json);
        match (id.to_str(), json_cstr.to_str()) {
            (Ok(id_str), Ok(json_str)) => dotlottie_player.set_slot_str(id_str, json_str),
            _ => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Reset a single slot to its default value (from the animation).
#[no_mangle]
pub unsafe extern "C" fn dotlottie_reset_slot(
    ptr: *mut Player,
    slot_id: *const c_char,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if slot_id.is_null() {
            return DotLottieResult::InvalidParameter;
        }
        let id = CStr::from_ptr(slot_id);
        match id.to_str() {
            Ok(id_str) => dotlottie_player.reset_slot(id_str),
            Err(_) => Err(PlayerError::InvalidParameter),
        }
    })
}

/// Reset all slots to their default values (from the animation).
#[no_mangle]
pub unsafe extern "C" fn dotlottie_reset_slots(ptr: *mut Player) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if dotlottie_player.reset_slots() {
            DotLottieResult::Success
        } else {
            DotLottieResult::Error
        }
    })
}

/// Gets the number of markers in the current animation.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `count`: Pointer to receive the marker count
///
/// # Returns
/// - `DOTLOTTIE_SUCCESS` on success
/// - `DOTLOTTIE_INVALID_PARAMETER` if pointers are null
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_markers_count(
    ptr: *mut Player,
    count: *mut u32,
) -> DotLottieResult {
    if ptr.is_null() || count.is_null() {
        return DotLottieResult::InvalidParameter;
    }
    let player = &*ptr;
    *count = player.markers().len() as u32;
    DotLottieResult::Success
}

/// Gets a marker by index.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `idx`: Index of the marker (0-based)
/// - `name`: Pointer to receive the marker name (library-owned, do not free)
/// - `start`: Pointer to receive the marker start frame, or NULL to skip
/// - `end`: Pointer to receive the marker end frame, or NULL to skip
///
/// # Returns
/// - `DOTLOTTIE_SUCCESS` on success
/// - `DOTLOTTIE_INVALID_PARAMETER` if ptr/name is null or index is out of bounds
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_marker(
    ptr: *mut Player,
    idx: u32,
    name: *mut *const c_char,
    start: *mut f32,
    end: *mut f32,
) -> DotLottieResult {
    if ptr.is_null() || name.is_null() {
        return DotLottieResult::InvalidParameter;
    }
    let player = &*ptr;
    let markers = player.markers();
    let idx = idx as usize;

    if idx >= markers.len() {
        return DotLottieResult::InvalidParameter;
    }

    let marker = &markers[idx];
    *name = marker.name.as_ptr();
    if !start.is_null() {
        *start = marker.segment.start;
    }
    if !end.is_null() {
        *end = marker.segment.end;
    }

    DotLottieResult::Success
}

/// Returns the active animation ID.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `buffer`: Buffer to store the ID, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::FeatureNotEnabled` if built without the `dotlottie` feature
/// - `DotLottieResult::InvalidParameter` if no animation is active or player pointer is invalid
#[cfg_attr(not(feature = "dotlottie"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_animation_id(
    ptr: *mut Player,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "dotlottie"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "dotlottie")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            match dotlottie_player.animation_id() {
                Some(id) => write_c_string(id.to_bytes(), buffer, capacity, size_out),
                None => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Returns the active theme ID.
///
/// # Parameters
/// - `ptr`: Pointer to the Player instance
/// - `buffer`: Buffer to store the ID, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::FeatureNotEnabled` if built without the `theming` feature
/// - `DotLottieResult::InvalidParameter` if no theme is active or player pointer is invalid
#[cfg_attr(not(feature = "theming"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_theme_id(
    ptr: *mut Player,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "theming"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "theming")]
    {
        exec_dotlottie_player_op!(ptr, |dotlottie_player| {
            match dotlottie_player.theme_id() {
                Some(id) => write_c_string(id.to_bytes(), buffer, capacity, size_out),
                None => DotLottieResult::InvalidParameter,
            }
        })
    }
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_set_viewport(
    ptr: *mut Player,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        dotlottie_player.set_viewport(x, y, w, h)
    })
}

#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_animation_size(
    ptr: *mut Player,
    picture_width: *mut f32,
    picture_height: *mut f32,
) -> DotLottieResult {
    exec_dotlottie_player_op!(ptr, |dotlottie_player| {
        if picture_width.is_null() || picture_height.is_null() {
            return DotLottieResult::InvalidParameter;
        }

        (*picture_width, *picture_height) = dotlottie_player.animation_size();

        DotLottieResult::Success
    })
}

/// Poll for the next player event from the event queue
///
/// Returns 1 if an event was retrieved, 0 if no events are available, or -1 on error.
/// The event data is written to the event pointer.
///
/// # Example
/// ```c
/// DotLottiePlayerEvent event;
/// while (dotlottie_poll_event(player, &event) == 1) {
///     switch (event.event_type) {
///         case DotLottiePlayerEventType_Load:
///             printf("Animation loaded\n");
///             break;
///         case DotLottiePlayerEventType_Frame:
///             printf("Frame: %f\n", event.data.frame_no);
///             break;
///     }
/// }
/// ```
#[no_mangle]
pub unsafe extern "C" fn dotlottie_poll_event(
    player: *mut Player,
    event: *mut types::DotLottiePlayerEvent,
) -> i32 {
    if player.is_null() || event.is_null() {
        return -1;
    }

    let player = &mut *player;

    match player.poll_event() {
        Some(rust_event) => {
            let c_event = types::DotLottiePlayerEvent::from(rust_event);
            std::ptr::write(event, c_event);
            1 // Event retrieved
        }
        None => 0, // No events available
    }
}

// ============================================================================
// STATE MACHINE C API
// Separate StateMachineEngine object with lifetime to Player
// ============================================================================

/// Load a state machine by ID from the loaded .lottie file
///
/// Returns a pointer to the StateMachineEngine or NULL on error.
/// The returned state machine borrows the runtime - runtime cannot be destroyed
/// while the state machine exists.
///
/// # Safety
/// - Runtime pointer must be valid
/// - Returned state machine must be destroyed with dotlottie_state_machine_release()
///   BEFORE destroying the runtime
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_load(
    runtime: *mut Player,
    state_machine_id: *const c_char,
) -> *mut DotLottieStateMachine {
    #[cfg(not(feature = "state-machines"))]
    {
        return std::ptr::null_mut();
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::StateMachineEngine;

        if runtime.is_null() || state_machine_id.is_null() {
            return std::ptr::null_mut();
        }

        let runtime_ref = &mut *runtime;
        let sm_id = CStr::from_ptr(state_machine_id);

        match runtime_ref.state_machine_load(sm_id) {
            Ok(sm) => {
                // Transmute lifetime to 'static for FFI boundary
                // Safety: The C caller must ensure SM is destroyed before Runtime
                let sm_static: StateMachineEngine<'static> = std::mem::transmute(sm);
                Box::into_raw(Box::new(DotLottieStateMachine { inner: sm_static }))
            }
            Err(_) => std::ptr::null_mut(),
        }
    }
}

/// Load a state machine from a JSON definition string
///
/// Returns a pointer to the StateMachineEngine or NULL on error.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_load_data(
    runtime: *mut Player,
    state_machine_definition: *const c_char,
) -> *mut DotLottieStateMachine {
    #[cfg(not(feature = "state-machines"))]
    {
        return std::ptr::null_mut();
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::StateMachineEngine;

        if runtime.is_null() || state_machine_definition.is_null() {
            return std::ptr::null_mut();
        }

        let runtime_ref = &mut *runtime;
        let sm_def = CStr::from_ptr(state_machine_definition);

        match sm_def.to_str() {
            Ok(def_str) => match runtime_ref.state_machine_load_data(def_str) {
                Ok(sm) => {
                    // Transmute lifetime to 'static for FFI boundary
                    let sm_static: StateMachineEngine<'static> = std::mem::transmute(sm);
                    Box::into_raw(Box::new(DotLottieStateMachine { inner: sm_static }))
                }
                Err(_) => std::ptr::null_mut(),
            },
            Err(_) => std::ptr::null_mut(),
        }
    }
}

/// Start the state machine with the specified URL policy.
///
/// # Parameters
/// - `sm`: Pointer to the StateMachineEngine instance
/// - `whitelist`: Comma-separated list of allowed URL patterns (or NULL for empty)
/// - `require_user_interaction`: Whether user interaction is required before opening URLs
///
/// # Returns
/// - `DotLottieResult::Success` if started
/// - `DotLottieResult::InsufficientCondition` if the state machine has no
///   states or names no initial state
/// - `DotLottieResult::InvalidParameter` if a pointer is invalid or the initial
///   state the state machine names does not exist
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_start(
    sm: *mut DotLottieStateMachine,
    whitelist: *const c_char,
    require_user_interaction: bool,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::state_machine::actions::OpenUrlPolicy;
        exec_state_machine_op!(sm, |state_machine| {
            let whitelist_vec = if whitelist.is_null() {
                vec![]
            } else {
                let whitelist_cstr = CStr::from_ptr(whitelist);
                match whitelist_cstr.to_str() {
                    Ok("") => vec![],
                    Ok(s) => s.split(',').map(|p| p.trim().to_string()).collect(),
                    Err(_) => return DotLottieResult::InvalidParameter,
                }
            };

            let policy = OpenUrlPolicy::new(whitelist_vec, require_user_interaction);
            state_machine.start(&policy)
        })
    }
}

/// Stop the state machine (does not release the borrow)
///
/// Call dotlottie_state_machine_release() to actually destroy the state machine
/// and release the runtime borrow.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_stop(
    sm: *mut DotLottieStateMachine,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            state_machine.stop();
            DotLottieResult::Success
        })
    }
}

/// Destroy the state machine and release the runtime borrow
///
/// After calling this, the state machine pointer is invalid and the runtime
/// can be used again.
///
/// # Safety
/// - State machine pointer must be valid
/// - Must not use state machine pointer after this call
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_release(sm: *mut DotLottieStateMachine) {
    #[cfg(not(feature = "state-machines"))]
    {
        return;
    }
    #[cfg(feature = "state-machines")]
    {
        if !sm.is_null() {
            let boxed = Box::from_raw(sm);
            boxed.inner.release(); // Calls consuming release()
        }
    }
}

/// Tick the state machine (advances animation by `dt` milliseconds and processes state logic).
///
/// If `rendered` is non-null, writes `true` when a new frame was rendered
/// and `false` when the frame was unchanged.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_tick(
    sm: *mut DotLottieStateMachine,
    dt: f32,
    rendered: *mut bool,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| state_machine.tick(dt).map(
            |did_render| {
                if !rendered.is_null() {
                    *rendered = did_render;
                }
            }
        ))
    }
}

/// Post a pointer/click event to the state machine
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_post_event(
    sm: *mut DotLottieStateMachine,
    event: *const PlayerEvent,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if let Some(event) = event.as_ref() {
                state_machine.post_event(&event.to_event());
                DotLottieResult::Success
            } else {
                DotLottieResult::Error
            }
        })
    }
}

/// Helper functions for posting specific event types
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_post_click(
    sm: *mut DotLottieStateMachine,
    x: f32,
    y: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::state_machine::events::Event;
        exec_state_machine_op!(sm, |state_machine| {
            let event = Event::Click { x, y };
            state_machine.post_event(&event);
            DotLottieResult::Success
        })
    }
}

#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_post_pointer_down(
    sm: *mut DotLottieStateMachine,
    x: f32,
    y: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::state_machine::events::Event;
        exec_state_machine_op!(sm, |state_machine| {
            let event = Event::PointerDown { x, y };
            state_machine.post_event(&event);
            DotLottieResult::Success
        })
    }
}

#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_post_pointer_up(
    sm: *mut DotLottieStateMachine,
    x: f32,
    y: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::state_machine::events::Event;
        exec_state_machine_op!(sm, |state_machine| {
            let event = Event::PointerUp { x, y };
            state_machine.post_event(&event);
            DotLottieResult::Success
        })
    }
}

#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_post_pointer_move(
    sm: *mut DotLottieStateMachine,
    x: f32,
    y: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::state_machine::events::Event;
        exec_state_machine_op!(sm, |state_machine| {
            let event = Event::PointerMove { x, y };
            state_machine.post_event(&event);
            DotLottieResult::Success
        })
    }
}

#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_post_pointer_enter(
    sm: *mut DotLottieStateMachine,
    x: f32,
    y: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::state_machine::events::Event;
        exec_state_machine_op!(sm, |state_machine| {
            let event = Event::PointerEnter { x, y };
            state_machine.post_event(&event);
            DotLottieResult::Success
        })
    }
}

#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_post_pointer_exit(
    sm: *mut DotLottieStateMachine,
    x: f32,
    y: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::state_machine::events::Event;
        exec_state_machine_op!(sm, |state_machine| {
            let event = Event::PointerExit { x, y };
            state_machine.post_event(&event);
            DotLottieResult::Success
        })
    }
}

/// Fire a named event input
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is invalid or the state
///   machine has no event with that name
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_fire_event(
    sm: *mut DotLottieStateMachine,
    event_name: *const c_char,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if event_name.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let event = CStr::from_ptr(event_name);
            match event.to_str() {
                Ok(event_str) => state_machine.fire(event_str, true).into(),
                Err(_) => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Set a numeric input
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is invalid or the state
///   machine has no numeric input with that name
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_set_numeric_input(
    sm: *mut DotLottieStateMachine,
    key: *const c_char,
    value: f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if key.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let key_cstr = CStr::from_ptr(key);
            match key_cstr.to_str() {
                Ok(key_str) => {
                    let result = state_machine.set_numeric_input(key_str, value, true, false);
                    if result.is_some() {
                        DotLottieResult::Success
                    } else {
                        DotLottieResult::InvalidParameter
                    }
                }
                Err(_) => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Seed the state machine's PRNG (used by the SetRandom action).
///
/// Pass fresh entropy per instance for desynchronized randomness, or a fixed
/// value for reproducible runs. Takes effect immediately and is re-applied on
/// every `start()`.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_set_seed(
    sm: *mut DotLottieStateMachine,
    seed: u64,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            state_machine.set_seed(seed);
            DotLottieResult::Success
        })
    }
}

/// Set a string input
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is invalid or the state
///   machine has no string input with that name
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_set_string_input(
    sm: *mut DotLottieStateMachine,
    key: *const c_char,
    value: *const c_char,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if key.is_null() || value.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let key_cstr = CStr::from_ptr(key);
            let value_cstr = CStr::from_ptr(value);
            match (key_cstr.to_str(), value_cstr.to_str()) {
                (Ok(key_str), Ok(value_str)) => {
                    let result = state_machine.set_string_input(key_str, value_str, true, false);
                    if result.is_some() {
                        DotLottieResult::Success
                    } else {
                        DotLottieResult::InvalidParameter
                    }
                }
                _ => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Set a boolean input
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is invalid or the state
///   machine has no boolean input with that name
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_set_boolean_input(
    sm: *mut DotLottieStateMachine,
    key: *const c_char,
    value: bool,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if key.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let key_cstr = CStr::from_ptr(key);
            match key_cstr.to_str() {
                Ok(key_str) => {
                    let result = state_machine.set_boolean_input(key_str, value, true, false);
                    if result.is_some() {
                        DotLottieResult::Success
                    } else {
                        DotLottieResult::InvalidParameter
                    }
                }
                Err(_) => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Get a numeric input value
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_numeric_input(
    sm: *mut DotLottieStateMachine,
    key: *const c_char,
    result: *mut f32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if key.is_null() || result.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let key_cstr = CStr::from_ptr(key);
            match key_cstr.to_str() {
                Ok(key_str) => {
                    if let Some(value) = state_machine.get_numeric_input(key_str) {
                        *result = value;
                        DotLottieResult::Success
                    } else {
                        DotLottieResult::InvalidParameter
                    }
                }
                Err(_) => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Get a string input value.
///
/// # Parameters
/// - `sm`: Pointer to the StateMachineEngine instance
/// - `key`: Null-terminated C string with the input key
/// - `buffer`: Buffer to store the value, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
/// - `DotLottieResult::InvalidParameter` if the input doesn't exist or pointers are invalid
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_string_input(
    sm: *mut DotLottieStateMachine,
    key: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if key.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let key_cstr = CStr::from_ptr(key);
            match key_cstr.to_str() {
                Ok(key_str) => {
                    if let Some(value) = state_machine.get_string_input(key_str) {
                        write_c_string(value.as_bytes(), buffer, capacity, size_out)
                    } else {
                        DotLottieResult::InvalidParameter
                    }
                }
                Err(_) => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Get a boolean input value
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_boolean_input(
    sm: *mut DotLottieStateMachine,
    key: *const c_char,
    result: *mut bool,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if key.is_null() || result.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let key_cstr = CStr::from_ptr(key);
            match key_cstr.to_str() {
                Ok(key_str) => {
                    if let Some(value) = state_machine.get_boolean_input(key_str) {
                        *result = value;
                        DotLottieResult::Success
                    } else {
                        DotLottieResult::InvalidParameter
                    }
                }
                Err(_) => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Get current state name.
///
/// # Parameters
/// - `sm`: Pointer to the StateMachineEngine instance
/// - `buffer`: Buffer to store the state name, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
/// - `DotLottieResult::InvalidParameter` if pointer is invalid
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_current_state(
    sm: *mut DotLottieStateMachine,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            let current_state = state_machine.get_current_state_name();
            write_c_string(current_state.as_bytes(), buffer, capacity, size_out)
        })
    }
}

/// Reset an input to the initial value from the state machine definition.
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::InvalidParameter` if a pointer is invalid or the state
///   machine has no input with that name
/// - `DotLottieResult::InsufficientCondition` if the state machine is stopped
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_reset_input(
    sm: *mut DotLottieStateMachine,
    key: *const c_char,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if key.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            match CStr::from_ptr(key).to_str() {
                Ok(key_str) => state_machine.reset_input(key_str, true, false).into(),
                Err(_) => DotLottieResult::InvalidParameter,
            }
        })
    }
}

/// Get the number of inputs the state machine has, including the built-in ones.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_inputs_count(
    sm: *mut DotLottieStateMachine,
    count: *mut u32,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if count.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            *count = state_machine.get_inputs().len() as u32;
            DotLottieResult::Success
        })
    }
}

#[cfg(feature = "state-machines")]
unsafe fn state_machine_input_field(
    sm: *mut DotLottieStateMachine,
    index: u32,
    field: fn(&(String, crate::InputType)) -> &str,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    exec_state_machine_op!(sm, |state_machine| {
        match state_machine.get_inputs().get(index as usize) {
            Some(input) => write_c_string(field(input).as_bytes(), buffer, capacity, size_out),
            None => DotLottieResult::InvalidParameter,
        }
    })
}

/// Get the name of the input at `index`.
///
/// Call `dotlottie_state_machine_get_inputs_count` first to know how many exist.
/// `capacity` is the size of `buffer` in bytes. Pass `buffer = NULL` to query the
/// required size via `size_out`; a buffer that is too small returns `BufferTooSmall`.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_input_name(
    sm: *mut DotLottieStateMachine,
    index: u32,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        state_machine_input_field(sm, index, |(name, _)| name, buffer, capacity, size_out)
    }
}

/// Get the type of the input at `index`: "Numeric", "Boolean", "String" or "Event".
///
/// `capacity` is the size of `buffer` in bytes. Pass `buffer = NULL` to query the
/// required size via `size_out`; a buffer that is too small returns `BufferTooSmall`.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_input_type(
    sm: *mut DotLottieStateMachine,
    index: u32,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        state_machine_input_field(
            sm,
            index,
            |(_, kind)| kind.as_str(),
            buffer,
            capacity,
            size_out,
        )
    }
}

/// Get state machine status.
///
/// # Parameters
/// - `sm`: Pointer to the StateMachineEngine instance
/// - `buffer`: Buffer to store the status, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
/// - `DotLottieResult::InvalidParameter` if pointer is invalid
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_status(
    sm: *mut DotLottieStateMachine,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            write_c_string(
                state_machine.status().as_bytes(),
                buffer,
                capacity,
                size_out,
            )
        })
    }
}

/// Get interaction types for framework setup
///
/// Returns bit flags indicating which interaction types are needed.
/// Frameworks should register listeners for the returned interaction types.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_get_framework_setup(
    sm: *mut DotLottieStateMachine,
    result: *mut u16,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_state_machine_op!(sm, |state_machine| {
            if result.is_null() {
                return DotLottieResult::InvalidParameter;
            }

            let interaction_types = state_machine.framework_setup();

            // Convert Vec<String> to bit flags using InteractionType
            if let Ok(interaction_type) = InteractionType::new(&interaction_types) {
                *result = interaction_type.bits();
                DotLottieResult::Success
            } else {
                DotLottieResult::Error
            }
        })
    }
}

/// Poll for the next state machine event
///
/// Returns 1 if an event was retrieved, 0 if no events are available, or -1 on error.
/// String pointers in the event struct are valid until the next poll call.
///
/// # Example
/// ```c
/// StateMachineEvent event;
/// while (dotlottie_state_machine_poll_event(sm, &event) == 1) {
///     switch (event.event_type) {
///         case StateMachineEventType_StateMachineTransition:
///             // Pointers valid until next poll
///             printf("Transition: %s -> %s\n",
///                    event.data.transition.previous_state,
///                    event.data.transition.new_state);
///             break;
///         case StateMachineEventType_StateMachineStateEntered:
///             printf("Entered: %s\n", event.data.state.state);
///             break;
///     }
/// }
/// ```
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_poll_event(
    sm: *mut DotLottieStateMachine,
    event: *mut types::StateMachineEvent,
) -> i32 {
    #[cfg(not(feature = "state-machines"))]
    {
        return -1;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::StateMachineEvent;

        if sm.is_null() || event.is_null() {
            return -1;
        }

        let state_machine = &mut (*sm).inner;

        // Poll from queue and store in current_event (keeps CStrings alive)
        match state_machine.event_queue.poll() {
            Some(rust_event) => {
                state_machine.current_event = Some(rust_event);
            }
            None => return 0, // No events available
        }

        // Get reference to stored event
        let e = state_machine.current_event.as_ref().unwrap();

        // Build C event struct with pointers into the stored event
        let c_event = match e {
            StateMachineEvent::Start => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineStart,
                data: types::StateMachineEventData {
                    message: types::StateMachineMessageData {
                        message: std::ptr::null(),
                    },
                },
            },
            StateMachineEvent::Stop => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineStop,
                data: types::StateMachineEventData {
                    message: types::StateMachineMessageData {
                        message: std::ptr::null(),
                    },
                },
            },
            StateMachineEvent::Transition {
                previous_state,
                new_state,
            } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineTransition,
                data: types::StateMachineEventData {
                    transition: types::StateMachineTransitionData {
                        previous_state: previous_state.as_ptr(),
                        new_state: new_state.as_ptr(),
                    },
                },
            },
            StateMachineEvent::StateEntered { state } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineStateEntered,
                data: types::StateMachineEventData {
                    state: types::StateMachineStateData {
                        state: state.as_ptr(),
                    },
                },
            },
            StateMachineEvent::StateExit { state } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineStateExit,
                data: types::StateMachineEventData {
                    state: types::StateMachineStateData {
                        state: state.as_ptr(),
                    },
                },
            },
            StateMachineEvent::CustomEvent { message } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineCustomEvent,
                data: types::StateMachineEventData {
                    message: types::StateMachineMessageData {
                        message: message.as_ptr(),
                    },
                },
            },
            StateMachineEvent::Error { message } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineError,
                data: types::StateMachineEventData {
                    message: types::StateMachineMessageData {
                        message: message.as_ptr(),
                    },
                },
            },
            StateMachineEvent::StringInputChange {
                name,
                old_value,
                new_value,
            } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineStringInputChange,
                data: types::StateMachineEventData {
                    string_input: types::StateMachineStringInputData {
                        name: name.as_ptr(),
                        old_value: old_value.as_ptr(),
                        new_value: new_value.as_ptr(),
                    },
                },
            },
            StateMachineEvent::NumericInputChange {
                name,
                old_value,
                new_value,
            } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineNumericInputChange,
                data: types::StateMachineEventData {
                    numeric_input: types::StateMachineNumericInputData {
                        name: name.as_ptr(),
                        old_value: *old_value,
                        new_value: *new_value,
                    },
                },
            },
            StateMachineEvent::BooleanInputChange {
                name,
                old_value,
                new_value,
            } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineBooleanInputChange,
                data: types::StateMachineEventData {
                    boolean_input: types::StateMachineBooleanInputData {
                        name: name.as_ptr(),
                        old_value: *old_value,
                        new_value: *new_value,
                    },
                },
            },
            StateMachineEvent::InputFired { name } => types::StateMachineEvent {
                event_type: types::StateMachineEventType::StateMachineInputFired,
                data: types::StateMachineEventData {
                    input_fired: types::StateMachineInputFiredData {
                        name: name.as_ptr(),
                    },
                },
            },
        };

        std::ptr::write(event, c_event);
        1 // Event retrieved
    } // end #[cfg(feature = "state-machines")]
}

/// Poll for the next internal state machine event
///
/// Returns 1 if an event was retrieved, 0 if no events are available, or -1 on error.
/// The message pointer is valid until the next poll call.
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_state_machine_poll_internal_event(
    sm: *mut DotLottieStateMachine,
    event: *mut types::StateMachineInternalEvent,
) -> i32 {
    #[cfg(not(feature = "state-machines"))]
    {
        return -1;
    }
    #[cfg(feature = "state-machines")]
    {
        use crate::StateMachineInternalEvent;

        if sm.is_null() || event.is_null() {
            return -1;
        }

        let state_machine = &mut (*sm).inner;

        // Poll from queue and store (keeps CStrings alive)
        match state_machine.internal_event_queue.poll() {
            Some(rust_event) => {
                state_machine.current_internal_event = Some(rust_event);
            }
            None => return 0, // No events available
        }

        // Get reference to stored event
        let e = state_machine.current_internal_event.as_ref().unwrap();

        let c_event = match e {
            StateMachineInternalEvent::Message { message } => types::StateMachineInternalEvent {
                message: message.as_ptr(),
            },
        };

        std::ptr::write(event, c_event);
        1 // Event retrieved
    } // end #[cfg(feature = "state-machines")]
}

/// Get the state machine definition as JSON string.
///
/// # Parameters
/// - `runtime`: Pointer to the Player instance
/// - `state_machine_id`: Null-terminated C string with the state machine ID
/// - `buffer`: Buffer to store the JSON, or NULL to query required size
/// - `capacity`: Size of `buffer` in bytes
/// - `size_out`: Pointer to receive the required buffer size (including null terminator)
///
/// # Returns
/// - `DotLottieResult::Success` on success
/// - `DotLottieResult::BufferTooSmall` if `buffer` is smaller than the size needed
/// - `DotLottieResult::FeatureNotEnabled` if built without the `state-machines` feature
/// - `DotLottieResult::InvalidParameter` if state machine not found or pointers are invalid
#[cfg_attr(not(feature = "state-machines"), allow(unused_variables))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_get_state_machine(
    runtime: *mut Player,
    state_machine_id: *const c_char,
    buffer: *mut c_char,
    capacity: usize,
    size_out: *mut usize,
) -> DotLottieResult {
    #[cfg(not(feature = "state-machines"))]
    {
        return DotLottieResult::FeatureNotEnabled;
    }
    #[cfg(feature = "state-machines")]
    {
        exec_dotlottie_player_op!(runtime, |dotlottie_player| {
            if state_machine_id.is_null() {
                return DotLottieResult::InvalidParameter;
            }
            let sm_id = CStr::from_ptr(state_machine_id);

            match dotlottie_player.get_state_machine(sm_id) {
                Some(sm_json) => write_c_string(sm_json.as_bytes(), buffer, capacity, size_out),
                None => DotLottieResult::InvalidParameter,
            }
        })
    }
}

// ============================================================================
// Android context initialisation (audio support)
// ============================================================================

/// Initialise the Android JVM context required by cpal/rodio for audio output.
///
/// Must be called once before loading any animation that contains audio.
/// Safe to call multiple times — subsequent calls are ignored by ndk-context.
///
/// # Arguments
/// * `vm`  - pointer to the `JavaVM` struct (cast from `JavaVM*`)
/// * `ctx` - JNI global reference to an `android.content.Context` object
#[cfg(all(feature = "audio", target_os = "android"))]
#[no_mangle]
pub unsafe extern "C" fn dotlottie_init_android(
    vm: *mut std::ffi::c_void,
    ctx: *mut std::ffi::c_void,
) {
    ndk_context::initialize_android_context(vm, ctx);
}

#[cfg(test)]
#[cfg(feature = "tvg")]
mod sw_target_tests {
    use super::*;
    use std::ffi::CString;

    const TEST_JSON: &str = include_str!("../../assets/animations/lottie/test.json");

    #[test]
    fn c_set_sw_target_rejects_invalid_buffer() {
        unsafe {
            let player = dotlottie_new_player();
            let mut buffer = vec![0u32; 64 * 64];

            assert_eq!(
                dotlottie_set_sw_target(
                    player,
                    std::ptr::null_mut(),
                    64,
                    64,
                    64,
                    ColorSpace::ABGR8888
                ),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_set_sw_target(
                    player,
                    buffer.as_mut_ptr(),
                    u32::MAX,
                    u32::MAX,
                    u32::MAX,
                    ColorSpace::ABGR8888
                ),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    #[test]
    fn c_set_sw_target_draws_only_inside_region() {
        const STRIDE: usize = 64;
        const SIZE: usize = 32;
        unsafe {
            let player = dotlottie_new_player();
            let mut buffer = vec![0u32; STRIDE * STRIDE];
            let region = buffer.as_mut_ptr().add(16 * STRIDE + 16);

            assert_eq!(
                dotlottie_set_sw_target(
                    player,
                    region,
                    (SIZE - 1) as u32,
                    SIZE as u32,
                    SIZE as u32,
                    ColorSpace::ABGR8888
                ),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_set_sw_target(
                    player,
                    region,
                    STRIDE as u32,
                    SIZE as u32,
                    SIZE as u32,
                    ColorSpace::ABGR8888
                ),
                DotLottieResult::Success
            );
            assert_eq!(
                dotlottie_set_background(player, 255, 0, 0, 255),
                DotLottieResult::Success
            );
            let data = CString::new(TEST_JSON).unwrap();
            assert_eq!(
                dotlottie_load_animation_data(player, data.as_ptr()),
                DotLottieResult::Success
            );
            let _ = dotlottie_set_frame(player, 1.0);
            assert_eq!(dotlottie_render(player), DotLottieResult::Success);

            for (i, pixel) in buffer.iter().enumerate() {
                let (x, y) = (i % STRIDE, i / STRIDE);
                let inside = (16..48).contains(&x) && (16..48).contains(&y);
                assert_eq!(*pixel != 0, inside, "pixel ({x}, {y})");
            }
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }
}

#[cfg(test)]
#[cfg(feature = "tvg")]
mod asset_resolver_tests {
    use super::*;
    use std::ffi::{c_void, CString};

    static RED_PNG: &[u8] = include_bytes!("../../assets/images/red.png");
    const EXTERNAL_ASSETS_JSON: &str =
        include_str!("../../assets/animations/lottie/external_assets.json");

    unsafe extern "C" fn resolver(
        _src: *const c_char,
        out_data: *mut *const u8,
        out_size: *mut usize,
        user_data: *mut c_void,
    ) -> bool {
        *(user_data as *mut u32) += 1;
        *out_data = RED_PNG.as_ptr();
        *out_size = RED_PNG.len();
        true
    }

    unsafe extern "C" fn finalizer(_data: *const u8, _size: usize, user_data: *mut c_void) {
        *(user_data as *mut u32) += 100;
    }

    #[test]
    fn c_asset_resolver_serves_bytes_and_finalizes() {
        unsafe {
            let player = dotlottie_new_player();
            let mut buffer = vec![0u32; 128 * 128];
            assert_eq!(
                dotlottie_set_sw_target(
                    player,
                    buffer.as_mut_ptr(),
                    128,
                    128,
                    128,
                    ColorSpace::ABGR8888
                ),
                DotLottieResult::Success
            );

            let mut calls: u32 = 0;
            assert_eq!(
                dotlottie_set_asset_resolver(
                    player,
                    Some(resolver),
                    Some(finalizer),
                    &mut calls as *mut u32 as *mut c_void,
                ),
                DotLottieResult::Success
            );

            let data = CString::new(EXTERNAL_ASSETS_JSON).unwrap();
            assert_eq!(
                dotlottie_load_animation_data(player, data.as_ptr()),
                DotLottieResult::Success
            );
            let _ = dotlottie_set_frame(player, 0.0);
            let _ = dotlottie_render(player);

            // both image assets served, each followed by one finalizer call
            assert_eq!(calls, 2 + 2 * 100);
            assert!(buffer.iter().any(|&px| px != 0));

            // NULL resolver clears
            assert_eq!(
                dotlottie_set_asset_resolver(player, None, None, std::ptr::null_mut()),
                DotLottieResult::Success
            );
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }
}

#[cfg(test)]
#[cfg(feature = "tvg")]
mod bezier_path_slot_tests {
    use super::*;
    use std::ffi::CString;
    use std::ptr::null;

    const BEZIER_PATH_JSON: &str = include_str!("../../assets/animations/lottie/bezier_path.json");

    #[test]
    fn c_set_bezier_path_slot() {
        unsafe {
            let player = dotlottie_new_player();
            let mut buffer = vec![0u32; 64 * 64];
            let _ = dotlottie_set_sw_target(
                player,
                buffer.as_mut_ptr(),
                64,
                64,
                64,
                ColorSpace::ABGR8888,
            );
            let data = CString::new(BEZIER_PATH_JSON).unwrap();
            assert_eq!(
                dotlottie_load_animation_data(player, data.as_ptr()),
                DotLottieResult::Success
            );
            let id = CString::new("shape_path").unwrap();
            let verts = [-80.0f32, -80.0, 80.0, -80.0, 80.0, 80.0];
            let tangents = [0.0f32, 0.0, 10.0, 10.0, 0.0, 0.0];

            assert_eq!(
                dotlottie_set_bezier_path_slot(
                    player,
                    id.as_ptr(),
                    verts.as_ptr(),
                    null(),
                    null(),
                    3,
                    true
                ),
                DotLottieResult::Success
            );
            let json = (*player).get_slot_str("shape_path");
            assert!(
                json.contains("[-80,-80]") && json.contains("\"c\":true"),
                "{json}"
            );

            assert_eq!(
                dotlottie_set_bezier_path_slot(
                    player,
                    id.as_ptr(),
                    verts.as_ptr(),
                    tangents.as_ptr(),
                    tangents.as_ptr(),
                    3,
                    false
                ),
                DotLottieResult::Success
            );
            let json = (*player).get_slot_str("shape_path");
            assert!(
                json.contains("[10,10]") && json.contains("\"c\":false"),
                "{json}"
            );

            assert_eq!(
                dotlottie_set_bezier_path_slot(
                    player,
                    id.as_ptr(),
                    null(),
                    null(),
                    null(),
                    3,
                    true
                ),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_set_bezier_path_slot(
                    player,
                    id.as_ptr(),
                    verts.as_ptr(),
                    null(),
                    null(),
                    0,
                    true
                ),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }
}

#[cfg(test)]
#[cfg(all(feature = "tvg", feature = "state-machines"))]
mod state_machine_parity_tests {
    use super::*;
    use rustc_hash::FxHashMap;
    use std::ffi::CString;
    use std::ptr::null_mut;

    const ANIMATION_JSON: &str = include_str!("../../assets/animations/lottie/bezier_path.json");
    const STATE_MACHINE_JSON: &str = r#"{
        "initial": "first",
        "states": [
            {"name": "first", "type": "PlaybackState", "animation": "", "transitions": []},
            {"name": "second", "type": "PlaybackState", "animation": "", "transitions": []}
        ],
        "inputs": [
            {"type": "Numeric", "name": "rating", "value": 3.0},
            {"type": "Boolean", "name": "on", "value": false},
            {"type": "String", "name": "label", "value": "hello"},
            {"type": "Event", "name": "tap"}
        ],
        "interactions": []
    }"#;

    unsafe fn read(call: impl Fn(*mut c_char, usize, *mut usize) -> DotLottieResult) -> String {
        let mut size = 0usize;
        assert_eq!(call(null_mut(), 0, &mut size), DotLottieResult::Success);
        let mut buffer = vec![0 as c_char; size];
        assert_eq!(
            call(buffer.as_mut_ptr(), size, null_mut()),
            DotLottieResult::Success
        );
        CStr::from_ptr(buffer.as_ptr()).to_str().unwrap().to_owned()
    }

    unsafe fn started_state_machine() -> (*mut Player, *mut DotLottieStateMachine) {
        let (player, sm) = loaded_state_machine(STATE_MACHINE_JSON);
        assert_eq!(
            dotlottie_state_machine_start(sm, std::ptr::null(), false),
            DotLottieResult::Success
        );
        (player, sm)
    }

    unsafe fn loaded_state_machine(definition: &str) -> (*mut Player, *mut DotLottieStateMachine) {
        let player = dotlottie_new_player();
        // The player keeps this pointer as its render target, so it must outlive the test.
        let buffer = Box::leak(vec![0u32; 64 * 64].into_boxed_slice());
        let _ = dotlottie_set_sw_target(
            player,
            buffer.as_mut_ptr(),
            64,
            64,
            64,
            ColorSpace::ABGR8888,
        );
        let data = CString::new(ANIMATION_JSON).unwrap();
        assert_eq!(
            dotlottie_load_animation_data(player, data.as_ptr()),
            DotLottieResult::Success
        );
        let definition = CString::new(definition).unwrap();
        let sm = dotlottie_state_machine_load_data(player, definition.as_ptr());
        assert!(!sm.is_null());
        (player, sm)
    }

    const COUNTING_JSON: &str = r#"{
        "initial": "global",
        "states": [
            {"name": "global", "type": "GlobalState", "animation": "", "transitions": [
                {"type": "Transition", "toState": "a", "guards": [
                    {"type": "Numeric", "inputName": "rating", "conditionType": "Equal", "compareTo": 1}
                ]}
            ]},
            {"name": "a", "type": "PlaybackState", "animation": "",
             "entryActions": [{"type": "Increment", "inputName": "entered", "value": 1}],
             "transitions": [
                {"type": "Transition", "toState": "b", "guards": [
                    {"type": "Boolean", "inputName": "go", "conditionType": "Equal", "compareTo": true}
                ]},
                {"type": "Transition", "toState": "b", "guards": [
                    {"type": "Event", "inputName": "tap"}
                ]}
             ]},
            {"name": "b", "type": "PlaybackState", "animation": "", "transitions": []}
        ],
        "inputs": [
            {"type": "Numeric", "name": "rating", "value": 0},
            {"type": "Numeric", "name": "entered", "value": 0},
            {"type": "Boolean", "name": "go", "value": false},
            {"type": "Event", "name": "tap"}
        ],
        "interactions": []
    }"#;

    #[test]
    fn c_input_changes_evaluate_transitions_once() {
        unsafe {
            for leave_with_event in [false, true] {
                let (player, sm) = loaded_state_machine(COUNTING_JSON);
                assert_eq!(
                    dotlottie_state_machine_start(sm, std::ptr::null(), false),
                    DotLottieResult::Success
                );
                let current =
                    || read(|b, n, s| dotlottie_state_machine_get_current_state(sm, b, n, s));
                let entered = || {
                    let mut value = 0.0f32;
                    assert_eq!(
                        dotlottie_state_machine_get_numeric_input(
                            sm,
                            c"entered".as_ptr(),
                            &mut value
                        ),
                        DotLottieResult::Success
                    );
                    value
                };

                assert_eq!(
                    dotlottie_state_machine_set_numeric_input(sm, c"rating".as_ptr(), 1.0),
                    DotLottieResult::Success
                );
                assert_eq!(current(), "a");
                assert_eq!(entered(), 1.0);

                let left = if leave_with_event {
                    dotlottie_state_machine_fire_event(sm, c"tap".as_ptr())
                } else {
                    dotlottie_state_machine_set_boolean_input(sm, c"go".as_ptr(), true)
                };
                assert_eq!(left, DotLottieResult::Success);
                assert_eq!(current(), "b");
                assert_eq!(entered(), 1.0, "leave_with_event: {leave_with_event}");

                dotlottie_state_machine_release(sm);
                assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
            }
        }
    }

    #[test]
    fn c_state_machine_says_why_it_did_not_start() {
        const NO_STATES: &str =
            r#"{"initial": "", "states": [], "inputs": [], "interactions": []}"#;
        let missing_initial =
            STATE_MACHINE_JSON.replace(r#""initial": "first""#, r#""initial": "nowhere""#);

        unsafe {
            for (definition, expected) in [
                (NO_STATES, DotLottieResult::InsufficientCondition),
                (missing_initial.as_str(), DotLottieResult::InvalidParameter),
                (STATE_MACHINE_JSON, DotLottieResult::Success),
            ] {
                let (player, sm) = loaded_state_machine(definition);
                assert_eq!(
                    dotlottie_state_machine_reset_input(sm, c"rating".as_ptr()),
                    DotLottieResult::InsufficientCondition
                );
                assert_eq!(
                    dotlottie_state_machine_start(sm, std::ptr::null(), false),
                    expected
                );
                dotlottie_state_machine_release(sm);
                assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
            }
        }
    }

    #[test]
    fn c_state_machine_reset_input() {
        unsafe {
            let (player, sm) = started_state_machine();
            let key = CString::new("rating").unwrap();
            let rating = || {
                let mut value = 0.0f32;
                assert_eq!(
                    dotlottie_state_machine_get_numeric_input(sm, key.as_ptr(), &mut value),
                    DotLottieResult::Success
                );
                value
            };

            assert_eq!(
                dotlottie_state_machine_set_numeric_input(sm, key.as_ptr(), 5.0),
                DotLottieResult::Success
            );
            assert_eq!(rating(), 5.0);

            assert_eq!(
                dotlottie_state_machine_reset_input(sm, key.as_ptr()),
                DotLottieResult::Success
            );
            assert_eq!(rating(), 3.0);

            dotlottie_state_machine_release(sm);
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    #[test]
    fn c_string_getters_stay_inside_the_buffer() {
        const SENTINEL: c_char = 0x7f;
        unsafe {
            let (player, sm) = started_state_machine();
            let mut buffer = [SENTINEL; 8];
            let mut size = 0usize;

            assert_eq!(
                dotlottie_state_machine_get_current_state(sm, buffer.as_mut_ptr(), 5, &mut size),
                DotLottieResult::BufferTooSmall
            );
            assert_eq!(size, 6, "the size to retry with");
            assert_eq!(
                buffer, [SENTINEL; 8],
                "a buffer that is too small is untouched"
            );

            assert_eq!(
                dotlottie_state_machine_get_current_state(sm, buffer.as_mut_ptr(), 6, null_mut()),
                DotLottieResult::Success
            );
            assert_eq!(CStr::from_ptr(buffer.as_ptr()), c"first");
            assert_eq!(
                buffer[6..],
                [SENTINEL; 2],
                "nothing written past the string"
            );

            size = 0;
            assert_eq!(
                dotlottie_state_machine_get_current_state(sm, null_mut(), 0, &mut size),
                DotLottieResult::Success
            );
            assert_eq!(size, 6);

            let mut small = [SENTINEL; 2];
            assert_eq!(
                dotlottie_get_slots_str(player, small.as_mut_ptr(), small.len(), &mut size),
                DotLottieResult::BufferTooSmall
            );
            assert_eq!(small, [SENTINEL; 2]);
            assert_eq!(size, (*player).get_slots_str().len() + 1);

            dotlottie_state_machine_release(sm);
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    #[test]
    fn c_missing_input_is_an_invalid_parameter_for_every_type() {
        unsafe {
            let (player, sm) = started_state_machine();
            let missing = c"missing".as_ptr();
            let (mut number, mut flag, mut size) = (0.0f32, false, 0usize);

            assert_eq!(
                dotlottie_state_machine_get_numeric_input(sm, missing, &mut number),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_state_machine_get_boolean_input(sm, missing, &mut flag),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_state_machine_get_string_input(sm, missing, null_mut(), 0, &mut size),
                DotLottieResult::InvalidParameter
            );

            assert_eq!(
                dotlottie_state_machine_set_numeric_input(sm, missing, 1.0),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_state_machine_set_boolean_input(sm, missing, true),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_state_machine_set_string_input(sm, missing, c"value".as_ptr()),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_state_machine_fire_event(sm, missing),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_state_machine_reset_input(sm, missing),
                DotLottieResult::InvalidParameter
            );

            assert_eq!(
                dotlottie_state_machine_set_numeric_input(sm, c"label".as_ptr(), 1.0),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(
                dotlottie_state_machine_fire_event(sm, c"rating".as_ptr()),
                DotLottieResult::InvalidParameter
            );

            assert_eq!(
                dotlottie_state_machine_set_numeric_input(sm, c"rating".as_ptr(), 4.0),
                DotLottieResult::Success
            );
            assert_eq!(
                dotlottie_state_machine_set_boolean_input(sm, c"on".as_ptr(), true),
                DotLottieResult::Success
            );
            assert_eq!(
                dotlottie_state_machine_set_string_input(sm, c"label".as_ptr(), c"bye".as_ptr()),
                DotLottieResult::Success
            );
            assert_eq!(
                dotlottie_state_machine_fire_event(sm, c"tap".as_ptr()),
                DotLottieResult::Success
            );
            assert_eq!(
                dotlottie_state_machine_get_numeric_input(sm, c"rating".as_ptr(), &mut number),
                DotLottieResult::Success
            );
            assert_eq!(number, 4.0);

            dotlottie_state_machine_release(sm);
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    #[test]
    fn c_state_machine_lists_inputs() {
        unsafe {
            let (player, sm) = started_state_machine();

            let mut count = 0u32;
            assert_eq!(
                dotlottie_state_machine_get_inputs_count(sm, &mut count),
                DotLottieResult::Success
            );

            let inputs: FxHashMap<String, String> = (0..count)
                .map(|i| {
                    (
                        read(|b, n, s| dotlottie_state_machine_get_input_name(sm, i, b, n, s)),
                        read(|b, n, s| dotlottie_state_machine_get_input_type(sm, i, b, n, s)),
                    )
                })
                .collect();

            assert_eq!(inputs.len(), count as usize);
            assert_eq!(inputs["rating"], "Numeric");
            assert_eq!(inputs["on"], "Boolean");
            assert_eq!(inputs["label"], "String");
            assert_eq!(inputs["tap"], "Event");

            let mut size = 0usize;
            assert_eq!(
                dotlottie_state_machine_get_input_name(sm, count, null_mut(), 0, &mut size),
                DotLottieResult::InvalidParameter
            );

            dotlottie_state_machine_release(sm);
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }
}

#[cfg(test)]
#[cfg(feature = "tvg")]
mod load_and_threads_tests {
    use super::*;
    use std::ffi::CString;

    const ANIMATION_JSON: &str = include_str!("../../assets/animations/lottie/bezier_path.json");

    #[test]
    fn c_load_says_what_failed() {
        unsafe {
            let untargeted = dotlottie_new_player();
            let json = CString::new(ANIMATION_JSON).unwrap();
            assert_eq!(
                dotlottie_load_animation_data(untargeted, json.as_ptr()),
                DotLottieResult::InsufficientCondition
            );
            assert_eq!(dotlottie_destroy(untargeted), DotLottieResult::Success);

            let player = dotlottie_new_player();
            let buffer = Box::leak(vec![0u32; 64 * 64].into_boxed_slice());
            let _ = dotlottie_set_sw_target(
                player,
                buffer.as_mut_ptr(),
                64,
                64,
                64,
                ColorSpace::ABGR8888,
            );

            let garbage = c"not a zip";
            assert_eq!(
                dotlottie_load_dotlottie_data(player, garbage.as_ptr(), garbage.count_bytes()),
                DotLottieResult::InvalidArchive
            );
            assert_eq!(
                dotlottie_load_animation_data(player, c"not lottie".as_ptr()),
                DotLottieResult::InvalidAnimation
            );
            assert_eq!(
                dotlottie_load_animation(player, c"anything".as_ptr()),
                DotLottieResult::InsufficientCondition
            );

            let mut json = ANIMATION_JSON
                .replacen(r#""nm":""#, "\"nm\":\"\u{0}", 1)
                .into_bytes();
            let stray = json
                .iter()
                .position(|&byte| byte == 0)
                .expect("a name to patch");
            json[stray] = 0xff;
            let json = CString::new(json).unwrap();
            assert_eq!(
                dotlottie_load_animation_data(player, json.as_ptr()),
                DotLottieResult::Success
            );

            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    #[test]
    fn c_threads_cannot_change_under_a_live_player() {
        unsafe {
            let player = dotlottie_new_player();
            let running = crate::threads();

            assert_eq!(dotlottie_set_threads(running), DotLottieResult::Success);
            assert_eq!(
                dotlottie_set_threads(running + 1),
                DotLottieResult::InsufficientCondition
            );
            assert_eq!(crate::threads(), running);

            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }
}

#[cfg(test)]
#[cfg(feature = "script")]
mod script_tests {
    use super::*;

    /// Draws one square, and is stopped in its second frame.
    const SCRIPT: &str = r#"(module
        (import "dotlottie:script/scene@0.1.0" "root" (func $root (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[constructor]node"
            (func $new (param i32) (result i32)))
        (import "dotlottie:script/scene@0.1.0" "[method]node.add" (func $add (param i32 i32)))
        (import "dotlottie:script/shape@0.1.0" "rect"
            (func $rect (param i32 f32 f32 f32 f32 f32)))
        (import "dotlottie:script/shape@0.1.0" "fill" (func $fill (param i32 i32)))
        (memory (export "memory") 1)
        (global $frame (mut i32) (i32.const 0))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
            (local $node i32)
            (local.set $node (call $new (i32.const 1)))
            (call $rect (local.get $node) (f32.const 0) (f32.const 0) (local.get 0)
                (local.get 1) (f32.const 0))
            (call $fill (local.get $node) (i32.const 0xFF0000FF))
            (call $add (call $root) (local.get $node)))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (if (global.get $frame) (then unreachable))
            (global.set $frame (i32.const 1))))"#;

    unsafe fn error_of(player: *mut Player) -> Result<String, DotLottieResult> {
        let mut size = 0;
        match dotlottie_get_script_error(player, std::ptr::null_mut(), 0, &mut size) {
            DotLottieResult::Success => {}
            other => return Err(other),
        }
        let mut buffer = vec![0_u8; size];
        let written =
            dotlottie_get_script_error(player, buffer.as_mut_ptr().cast(), size, &mut size);
        assert_eq!(written, DotLottieResult::Success);

        Ok(CStr::from_bytes_with_nul(&buffer)
            .unwrap()
            .to_str()
            .unwrap()
            .to_owned())
    }

    #[test]
    fn c_a_script_is_loaded_stopped_and_unloaded() {
        let wasm = wat::parse_str(SCRIPT).unwrap();
        let load = |player, wasm: &[u8], side| unsafe {
            dotlottie_load_script_data(player, wasm.as_ptr(), wasm.len(), side, side)
        };
        unsafe {
            let player = dotlottie_new_player();
            assert_eq!(
                load(player, &wasm, 8.0),
                DotLottieResult::InsufficientCondition
            );
            assert_eq!(error_of(player).unwrap(), "no render target is set");

            let mut pixels = [0_u32; 64];
            dotlottie_set_sw_target(player, pixels.as_mut_ptr(), 8, 8, 8, ColorSpace::ABGR8888);
            assert!(!dotlottie_is_script_running(player));
            assert_eq!(load(player, &wasm, 8.0), DotLottieResult::Success);
            assert_eq!(error_of(player), Err(DotLottieResult::InvalidParameter));
            dotlottie_tick(player, 16.0, std::ptr::null_mut());
            assert_eq!(pixels, [0xFF00_00FF; 64]);
            assert!(dotlottie_is_script_running(player));
            assert!(!dotlottie_is_script_running(std::ptr::null_mut()));

            // It fails.
            dotlottie_tick(player, 16.0, std::ptr::null_mut());
            assert!(!dotlottie_is_script_running(player));
            assert!(error_of(player).unwrap().starts_with("the script failed"));
            assert_eq!(pixels, [0; 64]);

            assert_eq!(load(player, &wasm, 8.0), DotLottieResult::Success);
            assert_eq!(dotlottie_unload_script(player), DotLottieResult::Success);
            assert_eq!(error_of(player), Err(DotLottieResult::InvalidParameter));

            assert_eq!(load(player, b"none", 8.0), DotLottieResult::InvalidScript);
            assert_eq!(load(player, &wasm, 0.0), DotLottieResult::InvalidScript);
            assert_eq!(
                error_of(player).unwrap(),
                "the script has a stage of no size"
            );
            assert_eq!(load(player, b"", 8.0), DotLottieResult::InvalidParameter);
            assert_eq!(
                dotlottie_unload_script(std::ptr::null_mut()),
                DotLottieResult::InvalidParameter
            );
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    #[cfg(feature = "dotlottie")]
    #[test]
    fn c_a_script_of_a_file_is_loaded() {
        let wasm = wat::parse_str(SCRIPT).unwrap();
        let manifest = br#"{"version":"2","animations":[],"initial":{"script":"s"},
            "scripts":[{"id":"s","width":8,"height":8}]}"#;
        let file = crate::dotlottie::build_zip(&[
            ("manifest.json", manifest, true),
            ("w/s.wasm", &wasm, true),
        ]);
        unsafe {
            let player = dotlottie_new_player();
            let mut pixels = [0_u32; 64];
            dotlottie_set_sw_target(player, pixels.as_mut_ptr(), 8, 8, 8, ColorSpace::ABGR8888);
            let load = || dotlottie_load_dotlottie_data(player, file.as_ptr().cast(), file.len());

            assert!(dotlottie_get_autoplay_scripts(player));
            assert_eq!(load(), DotLottieResult::Success);
            dotlottie_tick(player, 16.0, std::ptr::null_mut());
            assert_eq!(pixels, [0xFF00_00FF; 64]);

            let set = dotlottie_set_autoplay_scripts(player, false);
            assert_eq!(set, DotLottieResult::Success);
            assert!(!dotlottie_get_autoplay_scripts(player));
            assert_eq!(load(), DotLottieResult::Success);
            dotlottie_tick(player, 16.0, std::ptr::null_mut());
            assert_eq!(pixels, [0; 64]);

            let start = |id: &CStr| dotlottie_load_script(player, id.as_ptr());
            assert_eq!(start(c"none"), DotLottieResult::ScriptNotFound);
            assert_eq!(error_of(player).unwrap(), "the file has no script `none`");
            assert_eq!(start(c"s"), DotLottieResult::Success);
            dotlottie_tick(player, 16.0, std::ptr::null_mut());
            assert_eq!(pixels, [0xFF00_00FF; 64]);

            let null = std::ptr::null_mut();
            let refused = [
                dotlottie_load_script(player, std::ptr::null()),
                dotlottie_load_script(null, c"s".as_ptr()),
                dotlottie_set_autoplay_scripts(null, true),
            ];
            assert_eq!(refused, [DotLottieResult::InvalidParameter; 3]);
            assert!(!dotlottie_get_autoplay_scripts(null));
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    /// Fails with the code of the third event there is.
    const LISTENER: &str = r#"(module
        (import "dotlottie:script/device@0.1.0" "event-at" (func $event (param i32 i32)))
        (memory (export "memory") 1)
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (call $event (i32.const 2) (i32.const 0))
            (if (i32.eq (i32.load (i32.const 8)) (i32.const 79)) (then unreachable))))"#;

    #[test]
    fn c_a_script_is_handed_input() {
        let wasm = wat::parse_str(LISTENER).unwrap();
        let event = |kind: DotLottieInputKind, code, x| DotLottieInputEvent {
            kind: kind as u8,
            modifiers: 0,
            pointer: 0,
            code,
            x,
            y: 0.0,
            dx: 0.0,
            dy: 0.0,
            pressure: 0.0,
            age: 0.0,
        };
        let events = [
            event(DotLottieInputKind::PointerMove, 0, 1.0),
            event(DotLottieInputKind::PointerMove, 0, f32::NAN),
            event(DotLottieInputKind::PointerDown, 0, 1.0),
            event(DotLottieInputKind::KeyDown, 79, 0.0),
        ];
        unsafe {
            let player = dotlottie_new_player();
            let mut pixels = [0_u32; 64];
            dotlottie_set_sw_target(player, pixels.as_mut_ptr(), 8, 8, 8, ColorSpace::ABGR8888);
            let send = |count| dotlottie_script_device_event(player, events.as_ptr(), count);
            assert_eq!(send(1), DotLottieResult::Success);
            let loaded = dotlottie_load_script_data(player, wasm.as_ptr(), wasm.len(), 8.0, 8.0);
            assert_eq!(loaded, DotLottieResult::Success);
            assert_eq!(send(0), DotLottieResult::Success);
            dotlottie_tick(player, 16.0, std::ptr::null_mut());
            assert_eq!(error_of(player), Err(DotLottieResult::InvalidParameter));

            // The second is none, and the key comes third without it.
            assert_eq!(send(4), DotLottieResult::InvalidParameter);
            dotlottie_tick(player, 16.0, std::ptr::null_mut());
            assert!(error_of(player).unwrap().starts_with("the script failed"));

            for (player, events) in [
                (std::ptr::null_mut(), events.as_ptr()),
                (player, std::ptr::null()),
            ] {
                let sent = dotlottie_script_device_event(player, events, 1);
                assert_eq!(sent, DotLottieResult::InvalidParameter);
            }
            assert_eq!(dotlottie_destroy(player), DotLottieResult::Success);
        }
    }

    #[test]
    fn c_an_app_reads_what_a_script_logs() {
        use DotLottieResult::{InvalidParameter, Success};

        // Logs the lowest byte of its seed, and then fails.
        let wasm = wat::parse_str(
            r#"(module
            (import "dotlottie:script/system@0.1.0" "log" (func $log (param i32 i32)))
            (import "dotlottie:script/system@0.1.0" "seed" (func $seed (result i32)))
            (memory (export "memory") 1)
            (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32)
                (i32.store8 (i32.const 0) (call $seed))
                (call $log (i32.const 0) (i32.const 1)) unreachable)
            (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)))"#,
        )
        .unwrap();
        unsafe {
            let player = dotlottie_new_player();
            let mut pixels = [0_u32; 64];
            dotlottie_set_sw_target(player, pixels.as_mut_ptr(), 8, 8, 8, ColorSpace::ABGR8888);
            let mut line = std::ptr::null();
            assert_eq!(dotlottie_poll_script_log(player, &mut line), 0);
            assert_eq!(dotlottie_set_script_seed(player, 0x4142), Success);
            let (data, len) = (wasm.as_ptr().cast(), wasm.len());
            assert_ne!(
                dotlottie_load_script_data(player, data, len, 8.0, 8.0),
                Success
            );
            assert_eq!(dotlottie_poll_script_log(player, &mut line), 1);
            assert_eq!(CStr::from_ptr(line), c"B");
            assert_eq!(dotlottie_poll_script_log(player, &mut line), 0);

            let null = std::ptr::null_mut();
            assert_eq!(dotlottie_poll_script_log(null, &mut line), -1);
            assert_eq!(dotlottie_poll_script_log(player, null.cast()), -1);
            assert_eq!(dotlottie_set_script_seed(null, 1), InvalidParameter);
            assert_eq!(dotlottie_destroy(player), Success);
        }
    }

    /// Has what it was given in `text` in `out`, and says so with `done`. It goes by what it
    /// knows them by, and does not look them up.
    const ECHO: &str = r#"(module
        (import "dotlottie:script/inputs@0.1.0" "text" (func $text (param i32 i32)))
        (import "dotlottie:script/inputs@0.1.0" "set-text" (func $set (param i32 i32 i32)))
        (import "dotlottie:script/inputs@0.1.0" "fire" (func $fire (param i32)))
        (memory (export "memory") 1)
        (func (export "cabi_realloc") (param i32 i32 i32 i32) (result i32) (i32.const 1024))
        (func (export "dotlottie:script/lifecycle@0.1.0#init") (param f32 f32))
        (func (export "dotlottie:script/lifecycle@0.1.0#update") (param f32)
            (call $text (i32.const 0x500) (i32.const 0))
            (call $set (i32.const 0x501) (i32.load (i32.const 0)) (i32.load (i32.const 4)))
            (call $fire (i32.const 0x602))))"#;

    #[cfg(feature = "dotlottie")]
    #[test]
    fn c_an_app_and_a_script_share_inputs() {
        use DotLottieResult::{InvalidParameter, Success};

        let manifest = br#"{"version":"2","animations":[],"initial":{"script":"s"},"scripts":[
            {"id":"s","width":8,"height":8,"inputs":[{"id":"text","type":"text"},
            {"id":"out","type":"text","readonly":true},{"id":"done","type":"trigger"},
            {"id":"list","type":"numbers"},{"id":"is","type":"boolean"}]}]}"#;
        let wasm = wat::parse_str(ECHO).unwrap();
        let file = crate::dotlottie::build_zip(&[
            ("manifest.json", manifest, true),
            ("w/s.wasm", &wasm, true),
        ]);
        let value = |of: crate::InputValue<'_>| DotLottieScriptInput::from(of);
        use crate::InputValue as Of;

        unsafe {
            let player = dotlottie_new_player();
            let set = |id: &CStr, of| dotlottie_set_script_input(player, id.as_ptr(), &value(of));
            let mut pixels = [0_u32; 64];
            dotlottie_set_sw_target(player, pixels.as_mut_ptr(), 8, 8, 8, ColorSpace::ABGR8888);
            // Kept until there is a script.
            assert_eq!(set(c"text", Of::Text("né")), Success);
            let loaded = dotlottie_load_dotlottie_data(player, file.as_ptr().cast(), file.len());
            assert_eq!(loaded, Success);
            dotlottie_tick(player, 16.0, std::ptr::null_mut());

            let (mut id, mut got) = (std::ptr::null(), value(Of::Number(0.0)));
            let mut poll = || {
                let is_there = dotlottie_poll_script_input(player, &mut id, &mut got);
                (is_there == 1).then(|| (CStr::from_ptr(id), got.read().unwrap()))
            };
            assert_eq!(poll(), Some((c"out", Of::Text("né"))));
            assert_eq!(poll(), Some((c"done", Of::Trigger(1))));
            assert_eq!(poll(), None);

            // What there is to set, for who builds a UI, is in the manifest.
            let mut size = 0;
            let asked = dotlottie_get_manifest(player, std::ptr::null_mut(), 0, &mut size);
            assert_eq!(asked, Success);
            let mut json = vec![0_u8; size];
            dotlottie_get_manifest(player, json.as_mut_ptr().cast(), size, &mut size);
            let json = CStr::from_bytes_until_nul(&json).unwrap().to_str().unwrap();
            assert!(
                json.contains(r#""id":"done","name":null,"type":"trigger""#),
                "{json}"
            );

            assert_eq!(set(c"list", Of::Numbers(&[1.0, 2.0])), Success);
            assert_eq!(set(c"is", Of::Boolean(true)), Success);
            let mut of = |id: &CStr| {
                let found = dotlottie_get_script_input(player, id.as_ptr(), &mut got);
                (found == Success).then(|| got.read().unwrap())
            };
            assert_eq!(of(c"list"), Some(Of::Numbers(&[1.0, 2.0])));
            assert_eq!(of(c"is"), Some(Of::Boolean(true)));
            assert_eq!(of(c"none"), None);

            let mut index = 9;
            let found = dotlottie_get_script_input_index(player, c"is".as_ptr(), &mut index);
            assert_eq!((found, index), (Success, 4));
            let no = value(Of::Boolean(false));
            assert_eq!(dotlottie_set_script_input_at(player, index, &no), Success);
            assert_eq!(of(c"is"), Some(Of::Boolean(false)));

            let mut wrong = value(Of::Text("a"));
            wrong.kind = 7;
            let mut nowhere = value(Of::Numbers(&[1.0]));
            nowhere.data.numbers.data = std::ptr::null();
            let mut cut = value(Of::Text("né"));
            cut.data.text.len = 2;
            for value in [
                &raw const wrong,
                &raw const nowhere,
                &raw const cut,
                std::ptr::null(),
            ] {
                for id in [c"text", c"list"] {
                    let set = dotlottie_set_script_input(player, id.as_ptr(), value);
                    assert_eq!(set, InvalidParameter);
                }
            }
            assert_eq!(set(c"out", Of::Text("a")), InvalidParameter);
            let null = std::ptr::null_mut();
            let refused = [
                dotlottie_set_script_input(null, c"is".as_ptr(), &no),
                dotlottie_set_script_input(player, std::ptr::null(), &no),
                dotlottie_set_script_input_at(player, 5, &no),
                dotlottie_get_script_input(player, std::ptr::null(), &mut got),
                dotlottie_get_script_input(player, c"is".as_ptr(), std::ptr::null_mut()),
                dotlottie_get_script_input_index(player, c"none".as_ptr(), &mut index),
            ];
            assert_eq!(refused, [InvalidParameter; 6]);
            assert_eq!(dotlottie_poll_script_input(null, &mut id, &mut got), -1);
            assert_eq!(dotlottie_destroy(player), Success);
        }
    }
}
