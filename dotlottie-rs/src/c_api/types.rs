#![allow(clippy::missing_safety_doc)]

use bitflags::bitflags;
use std::ffi::c_char;

#[cfg(feature = "state-machines")]
use crate::state_machine::events::Event;
#[cfg(feature = "state-machines")]
use core::str::FromStr;

use crate::player::Error as PlayerError;
use crate::renderer::Error as LottieRendererError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(C)]
pub enum DotLottieResult {
    Success = 0,
    Error = 1,
    InvalidParameter = 2,
    ManifestNotAvailable = 3,
    AnimationNotLoaded = 4,
    InsufficientCondition = 5,
    FeatureNotEnabled = 6,
    /// The caller's buffer cannot hold the string; `size_out` has the size needed.
    BufferTooSmall = 7,
    /// The data is not a readable .lottie archive.
    InvalidArchive = 8,
    /// The .lottie archive has no animation with that id, or none at all.
    AnimationNotFound = 9,
    /// The animation data is not Lottie JSON the renderer can load.
    InvalidAnimation = 10,
    /// The data is not a script this player can run, or its `init` failed.
    InvalidScript = 11,
    /// The script was built with SIMD, which the engine here does not have. Load its
    /// build without.
    SimdUnsupported = 12,
    /// The .lottie has no script with that id, or none is loaded.
    ScriptNotFound = 13,
}

/// What a [`DotLottieInputEvent`] is of.
///
/// cbindgen:prefix-with-name=true
#[repr(C)]
pub enum DotLottieInputKind {
    PointerMove = 1,
    PointerDown = 2,
    PointerUp = 3,
    /// The mouse left the canvas.
    PointerLeave = 4,
    /// The system took the finger over, for a gesture of its own.
    PointerCancel = 5,
    Wheel = 6,
    KeyDown = 7,
    KeyUp = 8,
    Text = 9,
    /// The app lost the focus: nothing is held any more.
    Blur = 10,
}

/// One thing that happened, for `dotlottie_script_device_event`. What a kind has no use for is
/// ignored. Places and distances are in pixels of the canvas.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct DotLottieInputEvent {
    /// A `DotLottieInputKind`.
    pub kind: u8,
    /// Bits: 1 shift, 2 control, 4 alt, 8 meta, 16 the key repeats.
    pub modifiers: u8,
    /// 0 is the mouse. Any other number is a finger, from when it is put down until it
    /// is lifted.
    pub pointer: u16,
    /// Of a pointer the button: 0 left or a finger, 1 middle, 2 right. Of a key its
    /// number on the USB keyboard page, and of a text the Unicode character.
    pub code: u32,
    pub x: f32,
    pub y: f32,
    /// How far it moved, or was scrolled.
    pub dx: f32,
    pub dy: f32,
    /// 0 to 1.
    pub pressure: f32,
    /// How many seconds before the next `dotlottie_tick` it happened, or 0.
    pub age: f32,
}

#[cfg(feature = "script")]
impl From<DotLottieInputEvent> for crate::InputEvent {
    fn from(event: DotLottieInputEvent) -> Self {
        Self {
            kind: event.kind,
            modifiers: event.modifiers,
            pointer: event.pointer,
            code: event.code,
            x: event.x,
            y: event.y,
            dx: event.dx,
            dy: event.dy,
            pressure: event.pressure,
            age: event.age,
        }
    }
}

/// What a [`DotLottieScriptInput`] is of, and which member of its data is.
///
/// cbindgen:prefix-with-name=true
#[repr(C)]
pub enum DotLottieScriptInputKind {
    Number = 0,
    Boolean = 1,
    Color = 2,
    Choice = 3,
    Text = 4,
    Trigger = 5,
    Numbers = 6,
}

/// Characters in UTF-8, without a null terminator.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DotLottieScriptText {
    pub data: *const c_char,
    /// In bytes.
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DotLottieScriptNumbers {
    pub data: *const f32,
    pub len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union DotLottieScriptInputData {
    pub number: f32,
    pub boolean: bool,
    /// `0xRRGGBBAA`.
    pub color: u32,
    /// The `value` of one of the options.
    pub choice: u32,
    pub text: DotLottieScriptText,
    /// How many times it is fired, or was.
    pub trigger: u32,
    pub numbers: DotLottieScriptNumbers,
}

/// The value of an input of a script.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct DotLottieScriptInput {
    /// A `DotLottieScriptInputKind`.
    pub kind: u32,
    pub data: DotLottieScriptInputData,
}

#[cfg(all(feature = "script", feature = "dotlottie"))]
impl DotLottieScriptInput {
    /// `None` if it is of no kind there is, or not what that has to be.
    ///
    /// # Safety
    /// The member that `kind` names is set, and what it points to outlives the answer.
    pub(crate) unsafe fn read<'a>(&self) -> Option<crate::InputValue<'a>> {
        use crate::InputValue;

        // SAFETY: what is behind the pointer is as the caller says.
        unsafe fn list<'a, T>(data: *const T, len: usize) -> Option<&'a [T]> {
            if len == 0 {
                return Some(&[]);
            }
            let is_there = !data.is_null() && data.is_aligned();
            // SAFETY: see above.
            is_there.then(|| unsafe { std::slice::from_raw_parts(data, len) })
        }

        // SAFETY: as the caller says. A `bool` is read as the byte it is, as in C it could
        // be any.
        unsafe {
            Some(match self.kind {
                0 => InputValue::Number(self.data.number),
                1 => InputValue::Boolean((&raw const self.data.boolean).cast::<u8>().read() != 0),
                2 => InputValue::Color(self.data.color),
                3 => InputValue::Choice(self.data.choice),
                4 => {
                    let text = list(self.data.text.data.cast::<u8>(), self.data.text.len)?;
                    InputValue::Text(std::str::from_utf8(text).ok()?)
                }
                5 => InputValue::Trigger(self.data.trigger),
                6 => InputValue::Numbers(list(self.data.numbers.data, self.data.numbers.len)?),
                _ => return None,
            })
        }
    }
}

#[cfg(all(feature = "script", feature = "dotlottie"))]
impl From<crate::InputValue<'_>> for DotLottieScriptInput {
    fn from(value: crate::InputValue<'_>) -> Self {
        use crate::InputValue;
        use {DotLottieScriptInputData as Data, DotLottieScriptInputKind as Kind};

        let (kind, data) = match value {
            InputValue::Number(number) => (Kind::Number, Data { number }),
            InputValue::Boolean(boolean) => (Kind::Boolean, Data { boolean }),
            InputValue::Color(color) => (Kind::Color, Data { color }),
            InputValue::Choice(choice) => (Kind::Choice, Data { choice }),
            InputValue::Text(text) => {
                let text = DotLottieScriptText {
                    data: text.as_ptr().cast(),
                    len: text.len(),
                };
                (Kind::Text, Data { text })
            }
            InputValue::Trigger(trigger) => (Kind::Trigger, Data { trigger }),
            InputValue::Numbers(numbers) => {
                let numbers = DotLottieScriptNumbers {
                    data: numbers.as_ptr(),
                    len: numbers.len(),
                };
                (Kind::Numbers, Data { numbers })
            }
        };

        Self {
            kind: kind as u32,
            data,
        }
    }
}

#[cfg(feature = "script")]
impl From<crate::ScriptError> for DotLottieResult {
    fn from(err: crate::ScriptError) -> Self {
        use crate::ScriptError;
        match err {
            ScriptError::SimdUnsupported => DotLottieResult::SimdUnsupported,
            ScriptError::NoTarget => DotLottieResult::InsufficientCondition,
            ScriptError::NotFound(_) => DotLottieResult::ScriptNotFound,
            _ => DotLottieResult::InvalidScript,
        }
    }
}

impl From<PlayerError> for DotLottieResult {
    fn from(err: PlayerError) -> Self {
        match err {
            PlayerError::InvalidParameter => DotLottieResult::InvalidParameter,
            PlayerError::AnimationNotLoaded => DotLottieResult::AnimationNotLoaded,
            PlayerError::InsufficientCondition => DotLottieResult::InsufficientCondition,
            PlayerError::InvalidArchive => DotLottieResult::InvalidArchive,
            PlayerError::ManifestNotFound => DotLottieResult::ManifestNotAvailable,
            PlayerError::AnimationNotFound => DotLottieResult::AnimationNotFound,
            PlayerError::InvalidAnimation => DotLottieResult::InvalidAnimation,
            _ => DotLottieResult::Error,
        }
    }
}

#[cfg(feature = "state-machines")]
impl From<crate::state_machine::Error> for DotLottieResult {
    fn from(err: crate::state_machine::Error) -> Self {
        use crate::state_machine::Error;
        match err {
            Error::StateNotFound | Error::FireEventError | Error::InputNotFound => {
                DotLottieResult::InvalidParameter
            }
            Error::NotRunningError | Error::NoInitialState => {
                DotLottieResult::InsufficientCondition
            }
            _ => DotLottieResult::Error,
        }
    }
}

impl From<LottieRendererError> for DotLottieResult {
    fn from(err: LottieRendererError) -> Self {
        PlayerError::from(err).into()
    }
}

impl<E: Into<DotLottieResult>> From<Result<(), E>> for DotLottieResult {
    fn from(result: Result<(), E>) -> Self {
        match result {
            Ok(()) => DotLottieResult::Success,
            Err(e) => e.into(),
        }
    }
}

// This type allows us to work with Interaction Types as bit flags and easily communicate this
// information to the C side
bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    #[repr(C)]
    pub(crate) struct InteractionType: u16 {
        const UNSET = 0;

        const POINTER_UP       = 1 << 0;
        const POINTER_DOWN     = 1 << 1;
        const POINTER_ENTER    = 1 << 2;
        const POINTER_EXIT     = 1 << 3;
        const POINTER_MOVE     = 1 << 4;
        const CLICK            = 1 << 5;
        const ON_COMPLETE      = 1 << 6;
        const ON_LOOP_COMPLETE = 1 << 7;
    }
}

#[derive(Debug, Clone)]
#[cfg(feature = "state-machines")]
pub(crate) struct InteractionTypeParseError;

#[cfg(feature = "state-machines")]
impl InteractionType {
    pub fn new(
        interaction_types: &Vec<String>,
    ) -> Result<InteractionType, InteractionTypeParseError> {
        let mut result: InteractionType = InteractionType::UNSET;
        for interaction_type in interaction_types {
            result |= InteractionType::from_str(interaction_type)?;
        }
        Ok(result)
    }
}

#[cfg(feature = "state-machines")]
impl FromStr for InteractionType {
    type Err = InteractionTypeParseError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "PointerUp" => Ok(InteractionType::POINTER_UP),
            "PointerDown" => Ok(InteractionType::POINTER_DOWN),
            "PointerEnter" => Ok(InteractionType::POINTER_ENTER),
            "PointerExit" => Ok(InteractionType::POINTER_EXIT),
            "PointerMove" => Ok(InteractionType::POINTER_MOVE),
            "Click" => Ok(InteractionType::CLICK),
            "OnComplete" => Ok(InteractionType::ON_COMPLETE),
            "OnLoopComplete" => Ok(InteractionType::ON_LOOP_COMPLETE),
            _ => Err(InteractionTypeParseError),
        }
    }
}

/// Loads bytes for an asset `src` the player cannot resolve itself.
/// Return `true` with `*out_data`/`*out_size` set to supply the asset,
/// `false` to skip it. The buffer is copied before the finalizer runs.
pub type DotLottieAssetResolver = Option<
    unsafe extern "C" fn(
        src: *const c_char,
        out_data: *mut *const u8,
        out_size: *mut usize,
        user_data: *mut std::ffi::c_void,
    ) -> bool,
>;

/// Called after the resolver's buffer has been copied, so the caller can free it.
pub type DotLottieAssetResolverFinalizer =
    Option<unsafe extern "C" fn(data: *const u8, size: usize, user_data: *mut std::ffi::c_void)>;

/// What the `window` of `dotlottie_set_wg_target` is.
///
/// cbindgen:prefix-with-name=true
#[derive(Clone, Copy)]
#[repr(C)]
pub enum DotLottieWindowKind {
    /// The `CAMetalLayer` of a view, on iOS and macOS.
    MetalLayer = 0,
    /// An `ANativeWindow`. For what is behind it to be seen, its format has to have alpha.
    Android = 1,
    /// An `HWND`. What is behind it is never seen.
    Windows = 2,
    /// A `wl_surface`, with its `wl_display`.
    Wayland = 3,
    /// A `Window` of X11, which is a number, with its `Display` of Xlib.
    Xlib = 4,
}

// Input events for state machine (pointer interactions)
#[allow(dead_code)]
#[repr(C)]
pub enum PlayerEvent {
    PointerDown { x: f32, y: f32 },
    PointerUp { x: f32, y: f32 },
    PointerMove { x: f32, y: f32 },
    PointerEnter { x: f32, y: f32 },
    PointerExit { x: f32, y: f32 },
    Click { x: f32, y: f32 },
    OnComplete,
    OnLoopComplete,
}

#[cfg(feature = "state-machines")]
impl PlayerEvent {
    pub unsafe fn to_event(&self) -> Event {
        match self {
            PlayerEvent::PointerDown { x, y } => Event::PointerDown { x: *x, y: *y },
            PlayerEvent::PointerUp { x, y } => Event::PointerUp { x: *x, y: *y },
            PlayerEvent::PointerMove { x, y } => Event::PointerMove { x: *x, y: *y },
            PlayerEvent::PointerEnter { x, y } => Event::PointerEnter { x: *x, y: *y },
            PlayerEvent::PointerExit { x, y } => Event::PointerExit { x: *x, y: *y },
            PlayerEvent::Click { x, y } => Event::Click { x: *x, y: *y },
            PlayerEvent::OnComplete => Event::OnComplete,
            PlayerEvent::OnLoopComplete => Event::OnLoopComplete,
        }
    }
}

// ============================================================================
// Event System
// ============================================================================

// DotLottie Player Events (output events from polling)
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DotLottiePlayerEventType {
    Load = 0,
    LoadError = 1,
    Play = 2,
    Pause = 3,
    Stop = 4,
    Frame = 5,
    Render = 6,
    Loop = 7,
    Complete = 8,
}

#[repr(C)]
pub union DotLottiePlayerEventData {
    pub frame_no: f32,   // For Frame and Render events
    pub loop_count: u32, // For Loop event
}

#[repr(C)]
pub struct DotLottiePlayerEvent {
    pub event_type: DotLottiePlayerEventType,
    pub data: DotLottiePlayerEventData,
}
impl From<crate::PlayerEvent> for DotLottiePlayerEvent {
    fn from(event: crate::PlayerEvent) -> Self {
        match event {
            crate::PlayerEvent::Load => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Load,
                data: DotLottiePlayerEventData { frame_no: 0.0 },
            },
            crate::PlayerEvent::LoadError => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::LoadError,
                data: DotLottiePlayerEventData { frame_no: 0.0 },
            },
            crate::PlayerEvent::Play => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Play,
                data: DotLottiePlayerEventData { frame_no: 0.0 },
            },
            crate::PlayerEvent::Pause => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Pause,
                data: DotLottiePlayerEventData { frame_no: 0.0 },
            },
            crate::PlayerEvent::Stop => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Stop,
                data: DotLottiePlayerEventData { frame_no: 0.0 },
            },
            crate::PlayerEvent::Frame { frame_no } => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Frame,
                data: DotLottiePlayerEventData { frame_no },
            },
            crate::PlayerEvent::Render { frame_no } => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Render,
                data: DotLottiePlayerEventData { frame_no },
            },
            crate::PlayerEvent::Loop { loop_count } => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Loop,
                data: DotLottiePlayerEventData { loop_count },
            },
            crate::PlayerEvent::Complete => DotLottiePlayerEvent {
                event_type: DotLottiePlayerEventType::Complete,
                data: DotLottiePlayerEventData { frame_no: 0.0 },
            },
        }
    }
}

// State Machine Events
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StateMachineEventType {
    StateMachineStart = 0,
    StateMachineStop = 1,
    StateMachineTransition = 2,
    StateMachineStateEntered = 3,
    StateMachineStateExit = 4,
    StateMachineCustomEvent = 5,
    StateMachineError = 6,
    StateMachineStringInputChange = 7,
    StateMachineNumericInputChange = 8,
    StateMachineBooleanInputChange = 9,
    StateMachineInputFired = 10,
}

/// Transition event data with pointers to state names
#[repr(C)]
#[derive(Copy, Clone)]
pub struct StateMachineTransitionData {
    pub previous_state: *const c_char,
    pub new_state: *const c_char,
}

/// State event data (for StateEntered/StateExit)
#[repr(C)]
#[derive(Copy, Clone)]
pub struct StateMachineStateData {
    pub state: *const c_char,
}

/// Message event data (for CustomEvent/Error)
#[repr(C)]
#[derive(Copy, Clone)]
pub struct StateMachineMessageData {
    pub message: *const c_char,
}

/// String input change event data
#[repr(C)]
#[derive(Copy, Clone)]
pub struct StateMachineStringInputData {
    pub name: *const c_char,
    pub old_value: *const c_char,
    pub new_value: *const c_char,
}

/// Numeric input change event data
#[repr(C)]
#[derive(Copy, Clone)]
pub struct StateMachineNumericInputData {
    pub name: *const c_char,
    pub old_value: f32,
    pub new_value: f32,
}

/// Boolean input change event data
#[repr(C)]
#[derive(Copy, Clone)]
pub struct StateMachineBooleanInputData {
    pub name: *const c_char,
    pub old_value: bool,
    pub new_value: bool,
}

/// Input fired event data
#[repr(C)]
#[derive(Copy, Clone)]
pub struct StateMachineInputFiredData {
    pub name: *const c_char,
}

/// Union of all possible state machine event data types
#[repr(C)]
pub union StateMachineEventData {
    pub transition: StateMachineTransitionData,
    pub state: StateMachineStateData,
    pub message: StateMachineMessageData,
    pub string_input: StateMachineStringInputData,
    pub numeric_input: StateMachineNumericInputData,
    pub boolean_input: StateMachineBooleanInputData,
    pub input_fired: StateMachineInputFiredData,
}

/// State machine event with type tag and data union.
/// String pointers are valid until the next poll call.
#[repr(C)]
pub struct StateMachineEvent {
    pub event_type: StateMachineEventType,
    pub data: StateMachineEventData,
}

/// Internal state machine event (for framework use).
/// The message pointer is valid until the next poll call.
#[repr(C)]
pub struct StateMachineInternalEvent {
    pub message: *const c_char,
}

/// Opaque C-facing wrapper for StateMachineEngine.
/// Always present; inner is only populated with state-machines feature.
/// Load functions return null_mut() when state-machines is off, so C callers
/// will never hold a valid (non-null) pointer when the feature is disabled.
pub struct DotLottieStateMachine {
    #[cfg(feature = "state-machines")]
    pub(crate) inner: crate::StateMachineEngine<'static>,
}
