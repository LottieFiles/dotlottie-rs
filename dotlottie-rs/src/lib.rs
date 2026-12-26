mod assets;
#[cfg(feature = "audio")]
mod audio;
#[cfg(feature = "dotlottie")]
pub mod dotlottie;
mod event_queue;
#[cfg(feature = "script-gpu")]
mod gpu;
#[cfg(feature = "script")]
mod gpu_rules;
pub(crate) mod json;
mod layout;
#[cfg(all(feature = "script", not(feature = "script-gpu")))]
mod no_gpu;
mod pixels;
pub mod player;
pub mod renderer;
#[cfg(feature = "script")]
mod scene;
/// cbindgen:ignore
#[cfg(feature = "script")]
mod script;
#[cfg(feature = "script")]
mod sound;
#[cfg(all(
    feature = "script-bench",
    feature = "script-gpu",
    not(target_arch = "wasm32")
))]
#[doc(hidden)]
pub use gpu::bench as gpu_bench;
#[cfg(feature = "script-bench")]
#[doc(hidden)]
pub use script::bench as script_bench;
#[cfg(feature = "state-machines")]
pub mod state_machine;
pub mod string;
#[cfg(feature = "theming")]
pub mod theme;
mod tween;
/// cbindgen:ignore
#[cfg(feature = "tvg-wg")]
mod webgpu;

#[cfg(feature = "c_api")]
pub mod c_api;

pub mod tools;

/// cbindgen:ignore
#[cfg(all(feature = "tvg", target_arch = "wasm32", not(target_os = "emscripten")))]
mod wasm;

/// cbindgen:ignore
#[cfg(all(
    feature = "tvg",
    target_arch = "wasm32",
    not(target_os = "emscripten"),
    feature = "wasm-bindgen-api"
))]
pub use wasm::wasm_bindgen_api;

#[cfg(feature = "dotlottie")]
pub use dotlottie::{
    DotLottieManager, Manifest, ManifestAnimation, ManifestInitial, ManifestInput,
    ManifestInputOption, ManifestInputValue, ManifestScript, ManifestStateMachine, ManifestTheme,
};
pub use layout::{Fit, Layout};
#[cfg(feature = "tvg")]
pub use player::{set_threads, threads};
pub use player::{CompletionEvent, Mode, Player, PlayerEvent, Status};
pub use renderer::{
    slots_from_json_string, Animation, Bezier, BezierPath, BezierPathSlot, BezierValue, ColorSlot,
    ColorSpace, ColorValue, Drawable, GlContext, GlDisplay, GlSurface, GradientSlot, GradientStop,
    ImageSlot, LottieKeyframe, LottieProperty, Marker, PositionSlot, Renderer, Rgba, ScalarSlot,
    ScalarValue, Segment, Shape, SlotType, TextCaps, TextDocument, TextJustify, TextKeyframe,
    TextSlot, VectorSlot, WgTarget, Window,
};
#[cfg(feature = "tvg")]
pub use renderer::{TvgAnimation, TvgRenderer, TvgShape};
#[cfg(feature = "script")]
pub use script::{set_script_limit, set_script_threads, InputEvent, InputValue, ScriptError};
#[cfg(feature = "state-machines")]
pub use state_machine::events::{Event, EventKind, StateMachineEvent, StateMachineInternalEvent};
#[cfg(feature = "state-machines")]
pub use state_machine::{InputType, OpenUrlPolicy, StateMachineEngine, StateMachineEngineStatus};
#[cfg(feature = "theming")]
pub use theme::{
    transform_theme_to_lottie_slots, BezierPathKeyframe, BezierPathRule, ColorKeyframe, ColorRule,
    GradientKeyframe, GradientRule, ImageRule, ImageValue, PositionKeyframe, PositionRule,
    ScalarKeyframe, ScalarRule, TextRule, TextRuleKeyframe, TextValue, Theme, ThemeRule,
    VectorKeyframe, VectorRule,
};
pub use tween::TweenStatus;
